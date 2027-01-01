//! Crash-safe persistence for `settings.json`.
//!
//! `tauri-plugin-store` saves with an in-place `fs::write`, so a crash can leave
//! the file truncated, and it loads an unparseable file as an *empty* store. Every
//! reader then sees "unset" and applies its first-run default, which would undo
//! the user's Local backend, recording opt-outs and vault folder.
//!
//! The plugin has no hook for replacing its write, but it calls the store's
//! serializer right before it. Ours first writes the same bytes durably to a
//! journal next to the file, so at every instant at least one of the two is whole.
//! [`open`] repairs the file from the journal at launch.

use serde_json::{Map, Value};
use std::collections::HashMap;
use std::fs::{self, File};
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use tauri::{AppHandle, Runtime};
use tauri_plugin_store::{Store, StoreExt, resolve_store_path};

const SETTINGS_PATH: &str = "settings.json";

/// Where [`journaling_serialize`] writes. A static because the plugin's
/// serializer is a plain `fn` that isn't told which file it is saving.
static JOURNAL: Mutex<Option<PathBuf>> = Mutex::new(None);

/// How `settings.json` was found at launch.
#[derive(Debug, PartialEq, Eq, Clone, Copy)]
pub enum Opened {
    /// Readable, or absent (a fresh install).
    Intact,
    /// Damaged, and restored in full from the journal.
    Recovered,
    /// Damaged with no usable journal: the user's choices are lost, and the
    /// private option was saved for each one that matters.
    Reset,
}

/// Open `settings.json`, repairing it if needed. Must run before anything else
/// opens it: the plugin hands every later caller, webviews included, this same
/// store, and only this one journals.
pub fn open<R: Runtime>(app: &AppHandle<R>) -> Result<Opened, String> {
    let path = resolve_store_path(app, SETTINGS_PATH).map_err(|e| e.to_string())?;
    open_at(app, &path).map(|(_, opened)| opened)
}

fn open_at<R: Runtime>(app: &AppHandle<R>, path: &Path) -> Result<(Arc<Store<R>>, Opened), String> {
    let journal = sibling(path, "journal");
    let (opened, entries) = inspect(path, &journal);
    *JOURNAL.lock().unwrap_or_else(|e| e.into_inner()) = Some(journal);

    if opened == Opened::Reset {
        // Copied, not moved: a missing settings.json would pass for a fresh install.
        if let Err(e) = fs::copy(path, sibling(path, "corrupt")) {
            eprintln!("keep corrupt settings: {e}");
        }
    }

    let store = app
        .store_builder(path)
        .serialize(journaling_serialize)
        .build()
        .map_err(|e| e.to_string())?;
    if opened != Opened::Intact {
        for (key, value) in entries {
            store.set(key, value);
        }
        // The values above already hold for this session even if this fails.
        if let Err(e) = store.save() {
            eprintln!("save repaired settings: {e}");
        }
    }
    Ok((store, opened))
}

/// Judge the file on disk, with the entries to put back if it is damaged.
fn inspect(path: &Path, journal: &Path) -> (Opened, Map<String, Value>) {
    match read_entries(path) {
        Ok(_) => return (Opened::Intact, Map::new()),
        Err(e) if e.kind() == io::ErrorKind::NotFound => return (Opened::Intact, Map::new()),
        Err(e) => eprintln!("settings.json is unreadable: {e}"),
    }
    match read_entries(journal) {
        Ok(entries) => (Opened::Recovered, entries),
        Err(e) => {
            eprintln!("settings journal is unusable: {e}");
            (Opened::Reset, opted_out())
        }
    }
}

fn read_entries(path: &Path) -> io::Result<Map<String, Value>> {
    Ok(serde_json::from_slice(&fs::read(path)?)?)
}

/// Saved explicitly because an absent key means "on" (or Ariso) to its readers.
fn opted_out() -> Map<String, Value> {
    Map::from_iter([
        ("backend".to_string(), Value::from("local")),
        ("recordMicEnabled".to_string(), Value::from(false)),
        ("recordSystemAudioEnabled".to_string(), Value::from(false)),
        ("autoRecordEnabled".to_string(), Value::from(false)),
    ])
}

/// `settings.json` → `settings.json.<suffix>`, in the same directory.
fn sibling(path: &Path, suffix: &str) -> PathBuf {
    let mut name = path.as_os_str().to_owned();
    name.push(".");
    name.push(suffix);
    PathBuf::from(name)
}

/// Journal the bytes the plugin is about to write. An error here aborts the
/// plugin's save before it touches `settings.json`.
fn journaling_serialize(
    cache: &HashMap<String, Value>,
) -> Result<Vec<u8>, Box<dyn std::error::Error + Send + Sync>> {
    let bytes = serde_json::to_vec_pretty(cache)?;
    let journal = JOURNAL.lock().unwrap_or_else(|e| e.into_inner());
    let journal = journal.as_deref().ok_or("settings journal path is not set")?;
    write_durable(journal, &bytes)?;
    Ok(bytes)
}

/// Replace `path` atomically, and get it onto disk before returning: the caller
/// truncates the only other copy next.
fn write_durable(path: &Path, bytes: &[u8]) -> io::Result<()> {
    let tmp = sibling(path, "tmp");
    let mut file = File::create(&tmp)?;
    file.write_all(bytes)?;
    file.sync_all()?;
    drop(file);
    fs::rename(&tmp, path)?;
    // The rename itself lives in the directory (which Windows can't sync).
    #[cfg(unix)]
    if let Some(dir) = path.parent() {
        File::open(dir)?.sync_all()?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    use std::fs;
    use std::path::PathBuf;
    use tauri::test::{MockRuntime, mock_builder, mock_context, noop_assets};

    /// A fresh app per call stands in for a relaunch.
    fn launch() -> tauri::App<MockRuntime> {
        mock_builder()
            .plugin(tauri_plugin_store::Builder::default().build())
            .build(mock_context(noop_assets()))
            .unwrap()
    }

    fn settings_path(dir: &tempfile::TempDir) -> PathBuf {
        dir.path().join("settings.json")
    }

    /// What a crash inside the plugin's in-place `fs::write` leaves behind.
    fn tear(path: &Path) {
        let bytes = fs::read(path).unwrap();
        fs::write(path, &bytes[..bytes.len() / 2]).unwrap();
    }

    #[test]
    fn torn_write_keeps_every_setting_including_the_interrupted_change() {
        let dir = tempfile::tempdir().unwrap();
        let path = settings_path(&dir);
        {
            let app = launch();
            let (store, opened) = open_at(app.handle(), &path).unwrap();
            assert_eq!(opened, Opened::Intact);
            store.set("backend", "local");
            store.set("recordMicEnabled", false);
            store.set("autoRecordEnabled", false);
            store.set("vaultDir", "/custom/vault");
            store.save().unwrap();
            store.set("theme", "macos");
            store.save().unwrap();
        }
        tear(&path);

        let app = launch();
        let (store, opened) = open_at(app.handle(), &path).unwrap();
        assert_eq!(opened, Opened::Recovered);
        assert_eq!(store.get("backend"), Some(json!("local")));
        assert_eq!(store.get("recordMicEnabled"), Some(json!(false)));
        assert_eq!(store.get("autoRecordEnabled"), Some(json!(false)));
        assert_eq!(store.get("vaultDir"), Some(json!("/custom/vault")));
        assert_eq!(store.get("theme"), Some(json!("macos")));
        // The file itself is repaired, not just the in-memory copy.
        let on_disk: serde_json::Value = serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
        assert_eq!(on_disk["vaultDir"], "/custom/vault");
    }

    /// The webviews open the store through the plugin's own `load`, so a later
    /// plain open must return the journaled store rather than a second one.
    #[test]
    fn saves_through_a_plain_open_are_journaled() {
        let dir = tempfile::tempdir().unwrap();
        let path = settings_path(&dir);
        {
            let app = launch();
            open_at(app.handle(), &path).unwrap();
            let store = app.handle().store(&path).unwrap();
            store.set("backend", "local");
            store.save().unwrap();
        }
        fs::write(&path, b"").unwrap();

        let app = launch();
        let (store, opened) = open_at(app.handle(), &path).unwrap();
        assert_eq!(opened, Opened::Recovered);
        assert_eq!(store.get("backend"), Some(json!("local")));
    }

    #[test]
    fn failed_journal_write_leaves_the_old_file_intact() {
        let dir = tempfile::tempdir().unwrap();
        let path = settings_path(&dir);
        let before = br#"{"backend":"local"}"#;
        fs::write(&path, before).unwrap();
        // A directory where the journal goes makes writing it fail.
        fs::create_dir(dir.path().join("settings.json.journal")).unwrap();

        let app = launch();
        let (store, _) = open_at(app.handle(), &path).unwrap();
        store.set("theme", "macos");
        assert!(store.save().is_err());
        assert_eq!(fs::read(&path).unwrap(), before);
    }

    #[test]
    fn unrecoverable_file_opts_out_and_is_kept_aside() {
        let dir = tempfile::tempdir().unwrap();
        let path = settings_path(&dir);
        let torn = br#"{"backend":"local","vaultDir":"/cus"#;
        fs::write(&path, torn).unwrap();
        {
            let app = launch();
            let (store, opened) = open_at(app.handle(), &path).unwrap();
            assert_eq!(opened, Opened::Reset);
            assert_eq!(store.get("backend"), Some(json!("local")));
        }
        assert_eq!(fs::read(dir.path().join("settings.json.corrupt")).unwrap(), torn);

        // The opt-outs outlive the launch that noticed the damage.
        let app = launch();
        let (store, opened) = open_at(app.handle(), &path).unwrap();
        assert_eq!(opened, Opened::Intact);
        for key in ["recordMicEnabled", "recordSystemAudioEnabled", "autoRecordEnabled"] {
            assert_eq!(store.get(key), Some(json!(false)), "{key}");
        }
        assert_eq!(store.get("backend"), Some(json!("local")));
    }

    #[test]
    fn fresh_install_is_not_treated_as_damage() {
        let dir = tempfile::tempdir().unwrap();
        let app = launch();
        let (store, opened) = open_at(app.handle(), &settings_path(&dir)).unwrap();
        assert_eq!(opened, Opened::Intact);
        assert!(store.is_empty());
    }
}
