//! Translates transcript lines for display (Local backend, macOS only).
//!
//! The work happens in `ariso-stt translate`, which uses Apple's on-device
//! Translation framework, so no transcript text leaves the machine. Nothing is
//! written to disk: the saved transcript stays in the language it was spoken in.

use serde::{Deserialize, Serialize};
use std::path::Path;
use std::process::Stdio;
use std::sync::RwLock;
use std::time::Duration;
use tokio::io::AsyncWriteExt;

/// The window sends far less; these only bound a runaway caller.
const MAX_TEXTS: usize = 50;
const MAX_BYTES: usize = 256 * 1024;
const LANGUAGES_TIMEOUT: Duration = Duration::from_secs(20);
const TRANSLATE_TIMEOUT: Duration = Duration::from_secs(180);

#[derive(Serialize)]
struct Request<'a> {
    target: &'a str,
    texts: &'a [String],
    context: &'a str,
}

#[derive(Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Translation {
    /// Aligned with the request. `None`: already in the target language, or it
    /// could not be translated.
    texts: Vec<Option<String>>,
    /// Source languages to install in System Settings before this can work.
    needs_download: Vec<String>,
}

/// Run one sidecar command to completion. Errors never carry its output, which
/// can hold meeting content.
async fn run<T: serde::de::DeserializeOwned>(
    bin: &Path,
    command: &str,
    input: Vec<u8>,
    timeout: Duration,
) -> Result<T, String> {
    let mut cmd = tokio::process::Command::new(bin);
    cmd.arg(command)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .kill_on_drop(true);
    crate::transcribe::configure_background_process(&mut cmd);
    let work = async {
        let mut child = cmd.spawn().map_err(|e| format!("spawn {command}: {e}"))?;
        let mut stdin = child.stdin.take().ok_or("ariso-stt has no stdin")?;
        // A command that takes no input may exit before reading any.
        let _ = stdin.write_all(&input).await;
        drop(stdin);
        let output = child
            .wait_with_output()
            .await
            .map_err(|e| format!("{command}: {e}"))?;
        if !output.status.success() {
            return Err(format!("ariso-stt {command} failed ({})", output.status));
        }
        serde_json::from_slice(&output.stdout)
            .map_err(|_| format!("ariso-stt {command} gave an unreadable reply"))
    };
    tokio::time::timeout(timeout, work)
        .await
        .map_err(|_| format!("ariso-stt {command} timed out"))?
}

/// The languages last offered, which are the only targets accepted.
static OFFERED: RwLock<Vec<String>> = RwLock::new(Vec::new());

/// Asks every time: Apple Intelligence can be switched on or off while oats runs.
async fn languages() -> Result<Vec<String>, String> {
    if !cfg!(target_os = "macos") {
        return Ok(Vec::new());
    }
    let bin = crate::transcribe::sidecar_path()?;
    let languages: Vec<String> =
        run(&bin, "translate-languages", Vec::new(), LANGUAGES_TIMEOUT).await?;
    *OFFERED.write().unwrap_or_else(|e| e.into_inner()) = languages.clone();
    Ok(languages)
}

fn check_request(
    supported: &[String],
    target: &str,
    texts: &[String],
    context: &str,
) -> Result<(), String> {
    if !supported.iter().any(|l| l == target) {
        return Err("that translation language isn't available".to_string());
    }
    let bytes = context.len() + texts.iter().map(String::len).sum::<usize>();
    if texts.len() > MAX_TEXTS || bytes > MAX_BYTES {
        return Err("too much text to translate at once".to_string());
    }
    Ok(())
}

async fn translate(
    bin: &Path,
    target: &str,
    texts: &[String],
    context: &str,
) -> Result<Translation, String> {
    let input = serde_json::to_vec(&Request { target, texts, context }).map_err(|e| e.to_string())?;
    let reply: Translation = run(bin, "translate", input, TRANSLATE_TIMEOUT).await?;
    if reply.texts.len() != texts.len() {
        return Err("ariso-stt translate gave a mismatched reply".to_string());
    }
    Ok(reply)
}

/// Languages a transcript can be translated into. Empty where translation isn't
/// available: not a Mac, or Apple Intelligence is missing or switched off.
#[tauri::command]
pub async fn translation_languages() -> Result<Vec<String>, String> {
    languages().await
}

/// Translate transcript lines into `target`. `context` is transcript from around
/// them, used only to tell which language very short lines are in.
#[tauri::command]
pub async fn translate_transcript(
    target: String,
    texts: Vec<String>,
    context: String,
) -> Result<Translation, String> {
    let offered = OFFERED.read().unwrap_or_else(|e| e.into_inner()).clone();
    check_request(&offered, &target, &texts, &context)?;
    let bin = crate::transcribe::sidecar_path()?;
    translate(&bin, &target, &texts, &context).await
}

#[cfg(test)]
mod tests {
    use super::*;

    fn strings(values: &[&str]) -> Vec<String> {
        values.iter().map(|s| s.to_string()).collect()
    }

    #[test]
    fn only_offered_languages_and_bounded_text_are_accepted() {
        let supported = strings(&["es", "zh-Hans"]);
        let line = strings(&["hi"]);
        assert!(check_request(&supported, "es", &line, "").is_ok());
        assert!(check_request(&supported, "--models", &line, "").is_err());
        assert!(check_request(&[], "es", &line, "").is_err());
        assert!(check_request(&supported, "es", &vec!["a".into(); MAX_TEXTS + 1], "").is_err());
        assert!(check_request(&supported, "es", &line, &"a".repeat(MAX_BYTES)).is_err());
    }

    #[cfg(unix)]
    mod sidecar {
        use super::*;
        use std::os::unix::fs::PermissionsExt as _;

        fn stub(dir: &tempfile::TempDir, script: &str) -> std::path::PathBuf {
            let path = dir.path().join("ariso-stt");
            std::fs::write(&path, format!("#!/bin/sh\n{script}\n")).unwrap();
            std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o755)).unwrap();
            path
        }

        #[tokio::test]
        async fn text_goes_in_on_stdin_and_never_as_an_argument() {
            let dir = tempfile::tempdir().unwrap();
            let bin = stub(
                &dir,
                r#"cd "$(dirname "$0")"; echo "$@" > args; cat > input
echo '{"texts":["hola",null],"needsDownload":["de"]}'"#,
            );
            let reply = translate(&bin, "es", &strings(&["hello", "ja"]), "around").await.unwrap();
            assert_eq!(reply.texts, [Some("hola".to_string()), None]);
            assert_eq!(reply.needs_download, ["de"]);
            assert_eq!(std::fs::read_to_string(dir.path().join("args")).unwrap(), "translate\n");
            let input: serde_json::Value =
                serde_json::from_slice(&std::fs::read(dir.path().join("input")).unwrap()).unwrap();
            assert_eq!(
                input,
                serde_json::json!({"target": "es", "texts": ["hello", "ja"], "context": "around"})
            );
        }

        #[tokio::test]
        async fn bad_replies_are_errors_that_leak_no_text() {
            let dir = tempfile::tempdir().unwrap();
            for script in [
                "cat >/dev/null; echo secret; exit 1",
                "cat >/dev/null; echo secret",
                r#"cat >/dev/null; echo '{"texts":["secret","secret"],"needsDownload":[]}'"#,
            ] {
                let bin = stub(&dir, script);
                let error = translate(&bin, "es", &strings(&["hello"]), "").await.unwrap_err();
                assert!(!error.contains("secret"), "{error}");
            }
        }

        #[tokio::test]
        async fn a_stuck_sidecar_times_out() {
            let dir = tempfile::tempdir().unwrap();
            let bin = stub(&dir, "exec sleep 30");
            let result: Result<Translation, _> =
                run(&bin, "translate", Vec::new(), Duration::from_millis(200)).await;
            assert!(result.unwrap_err().contains("timed out"));
        }
    }
}
