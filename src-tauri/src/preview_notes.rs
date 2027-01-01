//! Live AI notes for a Local recording that is still going (issue #123).
//!
//! After each checkpoint adds a part to the recording's transcript, one
//! background run brings the note up to date in two steps:
//!
//! 1. **Summarize** the segments no earlier run has covered (everything past
//!    `preview.notes_cursor`) and keep that summary in [`SUMMARIES_FILE`].
//!    Each part is summarized exactly once, however long the meeting runs.
//! 2. **Combine** every kept summary into the note.
//!
//! The notes model can't update an existing note in place, so this is what
//! keeps live notes incremental: a refresh costs one part's summary plus one
//! pass over short summaries, not a pass over the whole transcript.
//!
//! The result is a preview. It never sets a title or `notes_error`, it writes
//! only while the recording is still `Recording`, and Stop replaces it: the
//! final pass regenerates the note from the full transcript, exactly as it did
//! before live notes existed.

use crate::storage::{self, RecordingMeta, RecordingStatus};
use crate::transcribe::{NotesTask, get_recording_lock};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, OnceLock};
use tokio::task::{AbortHandle, JoinHandle};

/// Part summaries, in meeting order, as a JSON array of strings: exactly the
/// input the sidecar's `notes --summaries` mode reads.
pub const SUMMARIES_FILE: &str = "preview-summaries.json";

/// Scratch input for the sidecar, removed after each step.
const STEP_INPUT_FILE: &str = "preview-notes-input.tmp";

/// The one live-notes run per recording, if any. A checkpoint that finds one
/// still going skips its own run: the next run covers both parts, because the
/// cursor only moves when a summary is kept.
struct Running {
    generation: u64,
    abort: AbortHandle,
}

fn running() -> &'static Mutex<(u64, HashMap<String, Running>)> {
    static RUNNING: OnceLock<Mutex<(u64, HashMap<String, Running>)>> = OnceLock::new();
    RUNNING.get_or_init(|| Mutex::new((0, HashMap::new())))
}

/// Start a live-notes run for a recording, unless one is already going.
/// `dir` is the recording's directory and `id` its validated id. Returns the
/// run's handle (tests await it; production drops it).
pub fn spawn(dir: PathBuf, id: String) -> Option<JoinHandle<()>> {
    let mut guard = running().lock().expect("live-notes table poisoned");
    let (next, table) = &mut *guard;
    if table.contains_key(&id) {
        return None;
    }
    *next += 1;
    let generation = *next;
    // The run frees its slot however it ends, abort included. Freeing takes
    // this same lock, so it can't happen before the slot is recorded below.
    let slot = Slot { id: id.clone(), generation };
    let run_id = id.clone();
    let handle = tokio::spawn(async move {
        let _slot = slot;
        run(&dir, &run_id).await;
    });
    table.insert(id, Running { generation, abort: handle.abort_handle() });
    Some(handle)
}

/// Frees a run's slot when the run ends. The generation check keeps a run
/// that was cancelled, and replaced by a newer one, from freeing the newer
/// run's slot.
struct Slot {
    id: String,
    generation: u64,
}

impl Drop for Slot {
    fn drop(&mut self) {
        let Ok(mut guard) = running().lock() else { return };
        if guard.1.get(&self.id).is_some_and(|r| r.generation == self.generation) {
            guard.1.remove(&self.id);
        }
    }
}

/// Stop a recording's live-notes run, if one is going. Stop calls this before
/// the final pass: aborting drops the run's sidecar, which is spawned with
/// `kill_on_drop`, so it stops competing with the final transcription.
pub fn cancel(id: &str) {
    let removed = running().lock().expect("live-notes table poisoned").1.remove(id);
    if let Some(run) = removed {
        run.abort.abort();
    }
}

/// Remove a recording's kept summaries. The final pass owns the note from
/// Stop on, so nothing reads them again.
pub fn discard(dir: &Path) {
    let _ = std::fs::remove_file(dir.join(SUMMARIES_FILE));
    let _ = std::fs::remove_file(dir.join(STEP_INPUT_FILE));
}

/// Read `meta.json` under the recording lock, and only if the recording is
/// still capturing with the cursor where this run left it. Anything else means
/// Stop (or a newer state) owns the recording now.
fn still_ours(dir: &Path, cursor: usize) -> Option<RecordingMeta> {
    let meta = storage::read_meta(dir).ok()?;
    let at = meta.preview.as_ref()?.notes_cursor;
    (meta.status == RecordingStatus::Recording && at == cursor).then_some(meta)
}

/// Record a failed step where only diagnostics look. Never `notes_error`: a
/// preview failure is not an AI Notes failure, and Stop's final pass runs
/// regardless.
async fn record_error(dir: &Path, id: &str, cursor: usize, error: String) {
    eprintln!("live notes: {error}");
    let _guard = get_recording_lock(id).lock_owned().await;
    if let Some(mut meta) = still_ours(dir, cursor) {
        if let Some(preview) = meta.preview.as_mut() {
            preview.last_error = Some(error);
        }
        let _ = storage::write_meta(dir, &meta);
    }
}

fn read_summaries(dir: &Path) -> Vec<String> {
    std::fs::read_to_string(dir.join(SUMMARIES_FILE))
        .ok()
        .and_then(|text| serde_json::from_str(&text).ok())
        .unwrap_or_default()
}

/// Run one notes step over the text in `input`, written to a scratch file the
/// sidecar reads.
async fn step(
    dir: &Path,
    task: NotesTask,
    input: &str,
    model: &crate::notes_model::NotesModelId,
) -> Result<String, String> {
    let models = storage::models_dir(&storage::ariso_root()?);
    let path = dir.join(STEP_INPUT_FILE);
    std::fs::write(&path, input).map_err(|e| format!("write live-notes input: {e}"))?;
    let output = crate::transcribe::generate_notes_task(task, &path, &models, model).await;
    let _ = std::fs::remove_file(&path);
    let notes = output?.notes;
    if notes.trim().is_empty() {
        return Err("the notes model returned nothing".into());
    }
    Ok(notes.trim().to_string())
}

async fn run(dir: &Path, id: &str) {
    // Fixed for the whole run, like the final pass: a settings change applies
    // to the next run.
    let model = crate::notes_model::selected();
    // With the on-device model not installed there is nothing to run. Stop's
    // final pass is what reports that, so stay quiet here.
    if matches!(model, crate::notes_model::NotesModelId::Local { .. })
        && !storage::ariso_root().is_ok_and(|root| crate::model_manager::llm_is_ready(&root))
    {
        return;
    }

    // 1. What's new since the last kept summary.
    let (meta, cursor, part) = {
        let _guard = get_recording_lock(id).lock_owned().await;
        let Ok(meta) = storage::read_meta(dir) else { return };
        if meta.status != RecordingStatus::Recording {
            return;
        }
        let cursor = meta.preview.as_ref().map_or(0, |p| p.notes_cursor);
        let Ok(Some(segments)) = storage::read_segments(dir) else { return };
        if segments.segments.len() <= cursor {
            return;
        }
        let part = segments.segments[cursor..].to_vec();
        (meta, cursor, part)
    };
    let end = cursor + part.len();
    let part_md = storage::render_markdown(&meta, &part);

    // 2. Summarize it, unless it holds no speech: the model would invent a
    //    meeting to fill a silent stretch.
    let summary = if crate::transcribe::transcript_has_speech(&part_md) {
        match step(dir, NotesTask::Summarize, &part_md, &model).await {
            Ok(summary) => Some(summary),
            Err(e) => return record_error(dir, id, cursor, e).await,
        }
    } else {
        None
    };

    // 3. Keep it, and move the cursor past the part, together.
    let summaries = {
        let _guard = get_recording_lock(id).lock_owned().await;
        let Some(mut meta) = still_ours(dir, cursor) else { return };
        let mut summaries = read_summaries(dir);
        if let Some(summary) = summary {
            summaries.push(summary);
            let json = serde_json::to_string(&summaries).expect("strings serialize");
            if let Err(e) = storage::write_atomic(&dir.join(SUMMARIES_FILE), json.as_bytes()) {
                drop(_guard);
                return record_error(dir, id, cursor, e).await;
            }
        }
        if let Some(preview) = meta.preview.as_mut() {
            preview.notes_cursor = end;
        }
        let _ = storage::write_meta(dir, &meta);
        summaries
    };
    if summaries.is_empty() {
        return;
    }

    // 4. Combine every kept summary into the note.
    let json = serde_json::to_string(&summaries).expect("strings serialize");
    let notes = match step(dir, NotesTask::Combine, &json, &model).await {
        Ok(notes) => notes,
        Err(e) => return record_error(dir, id, end, e).await,
    };

    let _guard = get_recording_lock(id).lock_owned().await;
    let Some(mut meta) = still_ours(dir, end) else { return };
    let Some(audio_file) = meta.audio_file.clone() else { return };
    let basename = audio_file.strip_suffix(".mp3").unwrap_or(&audio_file).to_string();
    // The note's front-matter names the model that wrote it.
    meta.notes_model = Some(crate::notes_model::tag(&model));
    if let Err(e) = crate::vault::write_note(&basename, &meta, &audio_file, &notes) {
        drop(_guard);
        return record_error(dir, id, end, format!("write live note: {e}")).await;
    }
    // The open meeting reloads its note when this changes.
    meta.notes_written = Some(chrono::Utc::now().to_rfc3339());
    if let Some(preview) = meta.preview.as_mut() {
        preview.last_error = None;
    }
    let _ = storage::write_meta(dir, &meta);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::storage::{Segment, SegmentsFile, read_meta};
    use std::time::Duration;

    const ID: &str = "2026-06-02T14-30-05Z";

    /// A sidecar double for the two live-notes steps. It keeps what each step
    /// was given, so a test can assert on the real input. Argument positions
    /// are fixed by `notes_args`: `notes --summarize --transcript <part> …`
    /// and `notes --summaries <file> …`.
    fn write_stub(dir: &Path, summarize: Result<&str, &str>, combine: Result<&str, &str>) -> PathBuf {
        let write = |name: &str, r: Result<&str, &str>| {
            std::fs::write(dir.join(format!("{name}-stdout.txt")), r.unwrap_or("")).unwrap();
            std::fs::write(dir.join(format!("{name}-stderr.txt")), r.err().unwrap_or("")).unwrap();
        };
        write("summarize", summarize);
        write("combine", combine);
        let (s_exit, c_exit) = (i32::from(summarize.is_err()), i32::from(combine.is_err()));

        #[cfg(windows)]
        {
            let path = dir.join("stub-stt.cmd");
            let script = format!(
                "@echo off\r\n\
                 if \"%~2\"==\"--summarize\" (\r\n\
                 type \"%~4\" >> \"%~dp0summarize-inputs.txt\"\r\n\
                 echo ----->> \"%~dp0summarize-inputs.txt\"\r\n\
                 type \"%~dp0summarize-stdout.txt\"\r\n\
                 type \"%~dp0summarize-stderr.txt\" 1>&2\r\n\
                 exit /b {s_exit}\r\n)\r\n\
                 if \"%~2\"==\"--summaries\" (\r\n\
                 copy /y \"%~3\" \"%~dp0combine-input.json\" >nul\r\n\
                 type \"%~dp0combine-stdout.txt\"\r\n\
                 type \"%~dp0combine-stderr.txt\" 1>&2\r\n\
                 exit /b {c_exit}\r\n)\r\n\
                 echo unexpected sidecar call 1>&2\r\nexit /b 1\r\n"
            );
            std::fs::write(&path, script).unwrap();
            path
        }

        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let path = dir.join("stub-stt.sh");
            let script = format!(
                "#!/bin/sh\ndir=$(CDPATH= cd -- \"$(dirname -- \"$0\")\" && pwd)\n\
                 if [ \"$2\" = --summarize ]; then\n\
                 cat \"$4\" >> \"$dir/summarize-inputs.txt\"\n\
                 echo ----- >> \"$dir/summarize-inputs.txt\"\n\
                 cat \"$dir/summarize-stdout.txt\"\ncat \"$dir/summarize-stderr.txt\" >&2\nexit {s_exit}\nfi\n\
                 if [ \"$2\" = --summaries ]; then\n\
                 cp \"$3\" \"$dir/combine-input.json\"\n\
                 cat \"$dir/combine-stdout.txt\"\ncat \"$dir/combine-stderr.txt\" >&2\nexit {c_exit}\nfi\n\
                 echo unexpected sidecar call >&2\nexit 1\n"
            );
            std::fs::write(&path, script).unwrap();
            let mut perms = std::fs::metadata(&path).unwrap().permissions();
            perms.set_mode(0o755);
            std::fs::set_permissions(&path, perms).unwrap();
            path
        }
    }

    fn segment(text: &str, start: f64) -> Segment {
        Segment { speaker: 0, text: text.into(), start, end: start + 1.0 }
    }

    /// A checkpointed recording still capturing, with `texts` as its segments
    /// and `cursor` of them already summarized.
    fn recording(root: &Path, texts: &[&str], cursor: usize) -> PathBuf {
        let dir = storage::create_recording_dir(root, ID).unwrap();
        let meta = RecordingMeta {
            id: ID.into(),
            title: "2026-06-02 14:30".into(),
            created_at: "2026-06-02T14:30:05.000Z".into(),
            duration_seconds: 600,
            status: RecordingStatus::Recording,
            language: Some("en".into()),
            participants: vec![],
            model_version: None,
            error: None,
            notes_error: None,
            last_clip_end_at: None,
            audio_file: Some("2026-06-02 14.30.mp3".into()),
            notes_written: None,
            title_is_default: true,
            notes_in_progress: false,
            preview: Some(storage::PreviewState {
                checkpoints: 1,
                notes_cursor: cursor,
                ..Default::default()
            }),
            notes_model: None,
        };
        storage::write_meta(&dir, &meta).unwrap();
        let segments = texts.iter().enumerate().map(|(i, t)| segment(t, i as f64 * 10.0)).collect();
        storage::write_segments(&dir, &SegmentsFile { language: Some("en".into()), participants: vec![], segments })
            .unwrap();
        dir
    }

    fn summaries(dir: &Path) -> Option<Vec<String>> {
        let text = std::fs::read_to_string(dir.join(SUMMARIES_FILE)).ok()?;
        Some(serde_json::from_str(&text).unwrap())
    }

    fn set_summaries(dir: &Path, list: &[&str]) {
        std::fs::write(dir.join(SUMMARIES_FILE), serde_json::to_string(list).unwrap()).unwrap();
    }

    /// Environment for one test: a root with the notes model installed, and
    /// the stub sidecar. Dropping it restores the process-wide state.
    struct Env {
        root: tempfile::TempDir,
        stub: tempfile::TempDir,
    }

    impl Env {
        fn new(summarize: Result<&str, &str>, combine: Result<&str, &str>) -> Self {
            let root = tempfile::tempdir().unwrap();
            let stub = tempfile::tempdir().unwrap();
            let bin = write_stub(stub.path(), summarize, combine);
            crate::model_manager::mark_llm_ready_for_test(root.path());
            crate::notes_model::set_selected(crate::notes_model::default_model());
            // SAFETY: tests run with `--test-threads=1`.
            unsafe {
                std::env::set_var("ARISO_ROOT", root.path());
                std::env::set_var("ARISO_STT_BIN", bin);
            }
            Self { root, stub }
        }

        fn summarize_inputs(&self) -> Option<String> {
            std::fs::read_to_string(self.stub.path().join("summarize-inputs.txt")).ok()
        }

        fn combine_input(&self) -> Option<Vec<String>> {
            let text = std::fs::read_to_string(self.stub.path().join("combine-input.json")).ok()?;
            Some(serde_json::from_str(&text).unwrap())
        }
    }

    impl Drop for Env {
        fn drop(&mut self) {
            unsafe {
                std::env::remove_var("ARISO_ROOT");
                std::env::remove_var("ARISO_STT_BIN");
            }
        }
    }

    async fn run_once(dir: &Path) {
        spawn(dir.to_path_buf(), ID.into()).expect("no run was already going").await.unwrap();
    }

    const SUMMARY: &str = r#"{"title":"","notes":"- Speaker 1 proposed shipping Friday."}"#;
    const NOTE: &str = r###"{"title":"","notes":"## Summary\nShipping was discussed."}"###;

    #[tokio::test]
    async fn the_first_run_summarizes_the_transcript_and_writes_a_live_note() {
        let env = Env::new(Ok(SUMMARY), Ok(NOTE));
        let dir = recording(env.root.path(), &["Let's ship Friday.", "Sounds good."], 0);

        run_once(&dir).await;

        let inputs = env.summarize_inputs().expect("the part was summarized");
        assert!(inputs.contains("Let's ship Friday.") && inputs.contains("Sounds good."), "{inputs}");
        assert_eq!(summaries(&dir).unwrap(), ["- Speaker 1 proposed shipping Friday."]);
        assert_eq!(env.combine_input().unwrap(), ["- Speaker 1 proposed shipping Friday."]);

        let meta = read_meta(&dir).unwrap();
        assert_eq!(meta.preview.as_ref().unwrap().notes_cursor, 2);
        assert!(meta.notes_written.is_some(), "the open meeting reloads on this");
        assert!(meta.notes_model.is_some());
        assert_eq!(crate::vault::read_note(ID).unwrap().unwrap().trim(), "## Summary\nShipping was discussed.");
        // A preview: no title, no failure state, still recording.
        assert_eq!(meta.title, "2026-06-02 14:30");
        assert!(meta.title_is_default);
        assert_eq!(meta.notes_error, None);
        assert!(!meta.notes_in_progress);
        assert_eq!(meta.status, RecordingStatus::Recording);
        assert!(!dir.join(STEP_INPUT_FILE).exists(), "scratch input cleaned up");
    }

    #[tokio::test]
    async fn a_later_run_summarizes_only_the_new_part_and_combines_every_summary() {
        let env = Env::new(Ok(r#"{"title":"","notes":"- Friday confirmed."}"#), Ok(NOTE));
        let dir = recording(env.root.path(), &["Old words.", "Older words.", "Friday it is."], 2);
        set_summaries(&dir, &["- Earlier part."]);

        run_once(&dir).await;

        let inputs = env.summarize_inputs().unwrap();
        assert!(inputs.contains("Friday it is."), "{inputs}");
        assert!(!inputs.contains("Old words."), "an earlier part is never summarized again: {inputs}");
        assert_eq!(env.combine_input().unwrap(), ["- Earlier part.", "- Friday confirmed."]);
        assert_eq!(read_meta(&dir).unwrap().preview.unwrap().notes_cursor, 3);
    }

    #[tokio::test]
    async fn nothing_new_runs_no_model() {
        let env = Env::new(Ok(SUMMARY), Ok(NOTE));
        let dir = recording(env.root.path(), &["Said before."], 1);
        set_summaries(&dir, &["- Before."]);

        run_once(&dir).await;

        assert_eq!(env.summarize_inputs(), None);
        assert_eq!(env.combine_input(), None);
        assert_eq!(read_meta(&dir).unwrap().notes_written, None);
    }

    #[tokio::test]
    async fn a_part_with_no_speech_is_skipped_without_a_summary() {
        // A silent stretch gives the model nothing, and it would invent a
        // meeting to fill the gap. Move past it instead.
        let env = Env::new(Ok(SUMMARY), Ok(NOTE));
        let dir = recording(env.root.path(), &["Hello.", "   "], 1);
        set_summaries(&dir, &["- Greeting."]);

        run_once(&dir).await;

        assert_eq!(env.summarize_inputs(), None);
        assert_eq!(summaries(&dir).unwrap(), ["- Greeting."]);
        assert_eq!(read_meta(&dir).unwrap().preview.unwrap().notes_cursor, 2);
    }

    #[tokio::test]
    async fn a_failed_summary_leaves_the_part_for_the_next_run() {
        let env = Env::new(Err("model crashed"), Ok(NOTE));
        let dir = recording(env.root.path(), &["Let's ship Friday."], 0);

        run_once(&dir).await;

        let meta = read_meta(&dir).unwrap();
        let preview = meta.preview.unwrap();
        assert_eq!(preview.notes_cursor, 0, "the next run retries this part");
        assert!(preview.last_error.unwrap().contains("model crashed"));
        assert_eq!(meta.notes_error, None, "a preview failure is not an AI Notes failure");
        assert_eq!(summaries(&dir), None);
        assert_eq!(env.combine_input(), None);
    }

    #[tokio::test]
    async fn a_failed_combine_keeps_the_summary() {
        let env = Env::new(Ok(SUMMARY), Err("combine crashed"));
        let dir = recording(env.root.path(), &["Let's ship Friday."], 0);

        run_once(&dir).await;

        let meta = read_meta(&dir).unwrap();
        assert_eq!(summaries(&dir).unwrap(), ["- Speaker 1 proposed shipping Friday."]);
        let preview = meta.preview.unwrap();
        assert_eq!(preview.notes_cursor, 1, "the part is not summarized twice");
        assert!(preview.last_error.unwrap().contains("combine crashed"));
        assert_eq!(meta.notes_written, None);
        assert_eq!(meta.notes_error, None);
        assert_eq!(crate::vault::read_note(ID).unwrap(), None);
    }

    #[tokio::test]
    async fn a_stopped_recording_is_left_alone() {
        let env = Env::new(Ok(SUMMARY), Ok(NOTE));
        let dir = recording(env.root.path(), &["Let's ship Friday."], 0);
        let mut meta = read_meta(&dir).unwrap();
        meta.status = RecordingStatus::Transcribing;
        storage::write_meta(&dir, &meta).unwrap();

        run_once(&dir).await;

        assert_eq!(env.summarize_inputs(), None);
        assert_eq!(read_meta(&dir).unwrap(), meta);
    }

    #[tokio::test]
    async fn no_run_without_the_notes_model() {
        let env = Env::new(Ok(SUMMARY), Ok(NOTE));
        std::fs::remove_dir_all(crate::storage::models_dir(env.root.path())).unwrap();
        let dir = recording(env.root.path(), &["Let's ship Friday."], 0);

        run_once(&dir).await;

        assert_eq!(env.summarize_inputs(), None);
        let meta = read_meta(&dir).unwrap();
        assert_eq!(meta.preview.unwrap().notes_cursor, 0);
        assert_eq!(meta.notes_error, None, "Stop's final pass reports a missing model, not this");
    }

    #[tokio::test]
    async fn a_user_rename_during_the_run_is_kept() {
        let env = Env::new(Ok(SUMMARY), Ok(NOTE));
        let dir = recording(env.root.path(), &["Let's ship Friday."], 0);
        let handle = spawn(dir.clone(), ID.into()).unwrap();
        let mut renamed = read_meta(&dir).unwrap();
        renamed.title = "Launch sync".into();
        renamed.title_is_default = false;
        storage::write_meta(&dir, &renamed).unwrap();

        handle.await.unwrap();

        let meta = read_meta(&dir).unwrap();
        assert_eq!(meta.title, "Launch sync");
        assert!(!meta.title_is_default);
        assert!(meta.notes_written.is_some());
    }

    #[tokio::test]
    async fn one_run_per_recording_at_a_time() {
        let env = Env::new(Ok(SUMMARY), Ok(NOTE));
        let dir = recording(env.root.path(), &["Let's ship Friday."], 0);

        let first = spawn(dir.clone(), ID.into()).expect("first run starts");
        assert!(spawn(dir.clone(), ID.into()).is_none(), "a second run waits for the next checkpoint");
        first.await.unwrap();

        assert!(spawn(dir.clone(), ID.into()).is_some(), "free again once the run ends");
    }

    #[tokio::test]
    async fn cancel_stops_the_run_and_frees_the_slot() {
        let env = Env::new(Ok(SUMMARY), Ok(NOTE));
        let dir = recording(env.root.path(), &["Let's ship Friday."], 0);

        let run = spawn(dir.clone(), ID.into()).unwrap();
        cancel(ID);
        assert!(run.await.unwrap_err().is_cancelled());

        assert_eq!(read_meta(&dir).unwrap().notes_written, None);
        let next = spawn(dir.clone(), ID.into()).expect("cancel frees the slot");
        tokio::time::timeout(Duration::from_secs(10), next).await.unwrap().unwrap();
    }

    #[test]
    fn discard_removes_the_kept_summaries() {
        let tmp = tempfile::tempdir().unwrap();
        set_summaries(tmp.path(), &["- A."]);
        discard(tmp.path());
        assert!(!tmp.path().join(SUMMARIES_FILE).exists());
        discard(tmp.path()); // already gone: fine
    }
}
