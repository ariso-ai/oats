use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::sync::{Arc, Mutex as StdMutex, OnceLock};
use std::time::Duration;
use tokio::process::Command;
use tokio::sync::Mutex as TokioMutex;
use tokio::task::JoinHandle;

#[cfg(windows)]
use windows::Win32::System::Threading::CREATE_NO_WINDOW;

use crate::transcript_normalization::{
    normalize_transcript, SidecarTranscriptResult, TranscriptResult,
};

/// Upper bound on how long the notes sidecar may run before we kill it.
/// Notes generation is best-effort and runs detached from `finalize_core`,
/// so this only bounds the background task's lifetime.
const NOTES_TIMEOUT: Duration = Duration::from_secs(1800);

/// Keeps console-subsystem inference binaries behind the GUI application
/// boundary while preserving their piped output for errors and diagnostics.
#[cfg(windows)]
pub(crate) fn configure_background_process(command: &mut Command) {
    command.creation_flags(CREATE_NO_WINDOW.0);
}

#[cfg(not(windows))]
pub(crate) fn configure_background_process(_command: &mut Command) {}

/// Per-recording mutex table. Serializes every writer that mutates one
/// recording's directory: checkpoints (`checkpoint_core`), both finalize paths,
/// the `process_notes` commit, and `rename_local_recording`. Without it a
/// checkpoint's STT could land on top of a finalize, or a rename could be
/// reverted by a notes commit.
// The live-notes commits (`preview_notes`) take it too.
static RECORDING_LOCKS: OnceLock<StdMutex<HashMap<String, Arc<TokioMutex<()>>>>> =
    OnceLock::new();

pub fn get_recording_lock(id: &str) -> Arc<TokioMutex<()>> {
    let map = RECORDING_LOCKS.get_or_init(|| StdMutex::new(HashMap::new()));
    let mut guard = map.lock().expect("recording lock table poisoned");
    guard
        .entry(id.to_string())
        .or_insert_with(|| Arc::new(TokioMutex::new(())))
        .clone()
}
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct FinalizeResult {
    pub backend: String,
    pub id: String,
    pub title: String,
    pub status: crate::storage::RecordingStatus,
}

/// Outcome of one checkpoint. `ingested_bytes` is the frontend's new
/// `lastCheckpointByte`; it only advances on a committed write, so an error
/// leaves the frontend resending from the same offset.
#[derive(Debug, Clone, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct CheckpointResult {
    pub ingested_bytes: u64,
    pub transcript_updated: bool,
    pub stale: bool,
}

/// Resolve the platform's `ariso-stt` sidecar from Tauri's externalBin layout.
/// The test-only override never changes production process selection.
pub fn sidecar_path() -> Result<PathBuf, String> {
    #[cfg(test)]
    if let Some(p) = std::env::var_os("ARISO_STT_BIN") {
        return Ok(PathBuf::from(p));
    }
    let exe = std::env::current_exe().map_err(|e| format!("current_exe: {e}"))?;
    let dir = exe.parent().ok_or("no parent dir for current_exe")?;
    Ok(dir.join(if cfg!(target_os = "windows") {
        "ariso-stt.exe"
    } else {
        "ariso-stt"
    }))
}

/// Sidecar argv for one transcription. Parakeet passes no `--asr-model`, so its
/// command line — and the Windows sidecar, which only ships Parakeet — is
/// exactly what it was before model selection existed.
fn transcribe_args(audio: &Path, models: &Path, model: crate::speech_model::SpeechModelId) -> Vec<std::ffi::OsString> {
    let mut args: Vec<std::ffi::OsString> = vec![
        "--audio".into(), audio.into(), "--models".into(), models.into(), "--format".into(), "json".into(),
    ];
    if model != crate::speech_model::SpeechModelId::Parakeet {
        args.push("--asr-model".into());
        args.push(model.id().into());
    }
    args
}

/// Run the sidecar in transcribe mode and parse its JSON stdout.
/// `model` is read once by the caller, which stamps that same value on the
/// recording, so a selection change mid-run can't mislabel the transcript.
pub async fn run_transcribe(
    audio: &Path,
    models: &Path,
    model: crate::speech_model::SpeechModelId,
) -> Result<TranscriptResult, String> {
    let bin = sidecar_path()?;
    let mut command = Command::new(&bin);
    command
        .args(transcribe_args(audio, models, model))
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    configure_background_process(&mut command);
    let output = command
        .output()
        .await
        .map_err(|e| format!("spawn {}: {e}", bin.display()))?;

    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr);
        return Err(format!("ariso-stt failed: {}", stderr.trim()));
    }
    let raw = serde_json::from_slice::<SidecarTranscriptResult>(&output.stdout).map_err(|e| {
        // Include a bounded, char-safe preview of stdout for diagnosis.
        let preview: String = String::from_utf8_lossy(&output.stdout)
            .chars()
            .take(200)
            .collect();
        format!("parse transcript json: {e} (stdout: {preview})")
    })?;
    Ok(normalize_transcript(raw))
}

/// Parsed output of `ariso-stt notes`: the Markdown notes plus an optional
/// generated title. `title` is `None` when the sidecar emits no title (blank,
/// or a non-JSON/older binary whose whole stdout is treated as the notes body).
#[derive(Debug, Clone)]
pub struct NotesOutput {
    pub title: Option<String>,
    pub notes: String,
}

/// JSON contract emitted by `ariso-stt notes`: `{ "title": ..., "notes": ... }`.
#[derive(Deserialize)]
struct NotesJson {
    #[serde(default)]
    title: String,
    notes: String,
}

/// Trimmed title, or `None` when empty.
fn normalize_title(raw: &str) -> Option<String> {
    let t = raw.trim();
    if t.is_empty() { None } else { Some(t.to_string()) }
}

/// One notes-model step. `Full` is the whole-meeting note written after a
/// recording stops. The other two make live notes while it is still going
/// (issue #123): each new part of the transcript is summarized once, and the
/// kept summaries are combined into a note after every checkpoint. The notes
/// model can't update an existing note in place, so this is how live notes stay
/// incremental.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NotesTask {
    Full,
    Summarize,
    Combine,
}

/// Sidecar argv for one notes step. `input` is the transcript for `Full`, the
/// transcript part for `Summarize`, and the JSON summaries file for `Combine`.
fn notes_args(task: NotesTask, input: &Path, models: &Path) -> Vec<std::ffi::OsString> {
    let mut args: Vec<std::ffi::OsString> = vec!["notes".into()];
    match task {
        NotesTask::Full => args.extend(["--transcript".into(), input.into()]),
        NotesTask::Summarize => {
            args.extend(["--summarize".into(), "--transcript".into(), input.into()])
        }
        NotesTask::Combine => args.extend(["--summaries".into(), input.into()]),
    }
    args.extend(["--models".into(), models.into()]);
    args
}

/// Run the sidecar in notes mode and return the generated markdown (stdout).
/// Bounded by [`NOTES_TIMEOUT`]; on timeout the child process is killed
/// (via `kill_on_drop`) so a hung sidecar can't keep a caller pending.
#[cfg(test)]
pub async fn run_notes(transcript: &Path, models: &Path) -> Result<NotesOutput, String> {
    run_notes_task(NotesTask::Full, transcript, models).await
}

async fn run_notes_task(task: NotesTask, input: &Path, models: &Path) -> Result<NotesOutput, String> {
    let bin = sidecar_path()?;
    let mut cmd = Command::new(&bin);
    cmd.args(notes_args(task, input, models))
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .kill_on_drop(true);
    configure_background_process(&mut cmd);

    let output = tokio::time::timeout(NOTES_TIMEOUT, cmd.output())
        .await
        .map_err(|_| {
            format!(
                "ariso-stt notes timed out after {}s",
                NOTES_TIMEOUT.as_secs()
            )
        })?
        .map_err(|e| format!("spawn {}: {e}", bin.display()))?;

    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr);
        return Err(format!("ariso-stt notes failed: {}", stderr.trim()));
    }
    let stdout = String::from_utf8_lossy(&output.stdout);
    Ok(parse_notes_payload(&stdout))
}

/// Tolerant parse of whatever produced the notes: prefer the `{title, notes}`
/// JSON contract; fall back to treating the text as the notes body. That
/// covers an older sidecar binary and a remote model that answered in prose
/// despite being asked for JSON — a titleless note beats a failed one.
pub fn parse_notes_payload(raw: &str) -> NotesOutput {
    let trimmed = strip_code_fence(raw.trim());
    match serde_json::from_str::<NotesJson>(trimmed) {
        Ok(j) => NotesOutput {
            title: normalize_title(&j.title),
            notes: j.notes.trim().to_string(),
        },
        Err(_) => NotesOutput {
            title: None,
            notes: trimmed.to_string(),
        },
    }
}

/// Unwrap a ```json … ``` fence, which chat models add even when told not to.
fn strip_code_fence(text: &str) -> &str {
    let Some(rest) = text.strip_prefix("```") else {
        return text;
    };
    let Some(body) = rest.split_once('\n').map(|(_lang, body)| body) else {
        return text;
    };
    body.trim_end()
        .strip_suffix("```")
        .map(str::trim)
        .unwrap_or(text)
}

/// Generate notes with whichever model the user selected: the on-device
/// sidecar, or a provider's API with the user's own key.
///
/// The remote branch is the Local backend's only outbound call, and it exists
/// only because the user chose a remote model and stored a key for it. A
/// missing key fails here rather than sending an unauthenticated request.
async fn generate_notes(
    transcript_path: &Path,
    models: &Path,
    model: &crate::notes_model::NotesModelId,
) -> Result<NotesOutput, String> {
    generate_notes_task(NotesTask::Full, transcript_path, models, model).await
}

/// What a remote model reads for one step. The sidecar takes the summaries as
/// the JSON file itself; a chat model gets them as labelled text, the same
/// labels the sidecars use.
fn remote_input(task: NotesTask, file_text: &str) -> Result<String, String> {
    if task != NotesTask::Combine {
        return Ok(file_text.to_string());
    }
    let summaries: Vec<String> =
        serde_json::from_str(file_text).map_err(|e| format!("read summaries: {e}"))?;
    Ok(summaries
        .iter()
        .enumerate()
        .map(|(i, summary)| format!("Partial summary {}:\n{summary}", i + 1))
        .collect::<Vec<_>>()
        .join("\n\n"))
}

/// [`generate_notes`] for any notes step. `input_path` is what
/// [`notes_args`] names for that step.
pub(crate) async fn generate_notes_task(
    task: NotesTask,
    input_path: &Path,
    models: &Path,
    model: &crate::notes_model::NotesModelId,
) -> Result<NotesOutput, String> {
    let read_input = || {
        std::fs::read_to_string(input_path)
            .map_err(|e| format!("read notes input: {e}"))
            .and_then(|text| remote_input(task, &text))
    };
    match model {
        // One on-device model ships, and the sidecar locates it from `models`;
        // a second one would pass its id through here.
        crate::notes_model::NotesModelId::Local { .. } => {
            run_notes_task(task, input_path, models).await
        }
        crate::notes_model::NotesModelId::Remote { provider, id } => {
            let key = crate::credentials::get_api_key(*provider)?.ok_or_else(|| {
                format!(
                    "No API key stored for {} — add one in Settings.",
                    provider.as_str()
                )
            })?;
            crate::remote_notes::run_remote_notes_task(task, &read_input()?, *provider, id, &key)
                .await
        }
        crate::notes_model::NotesModelId::Custom => {
            let endpoint = crate::notes_model::get_custom_endpoint()
                .ok_or_else(|| "No custom endpoint configured — set one up in Settings.".to_string())?;
            // A missing key is a valid configuration (many self-hosted
            // endpoints run with no auth), so this is not a failure the way a
            // missing key is for the fixed providers above.
            let key = crate::credentials::get_custom_api_key()?;
            crate::remote_notes::run_custom_notes_task(
                task,
                &read_input()?,
                &endpoint.base_url,
                &endpoint.model_id,
                key.as_deref(),
            )
            .await
        }
    }
}


/// Whether the transcript's on-disk bytes differ between two reads. Used to
/// detect that a later append/regeneration superseded an in-flight notes run.
fn transcript_changed(before: &Option<Vec<u8>>, after: &Option<Vec<u8>>) -> bool {
    before != after
}

/// Body of a rendered transcript, with the leading YAML frontmatter removed.
fn transcript_body(md: &str) -> &str {
    let Some(rest) = md.strip_prefix("---\n") else {
        return md;
    };
    match rest.find("\n---\n") {
        Some(i) => &rest[i + "\n---\n".len()..],
        None => md,
    }
}

/// Whether `line` is one of `render_markdown`'s `**Speaker 1** [00:00:00]`
/// headers rather than transcribed speech.
fn is_speaker_header(line: &str) -> bool {
    let line = line.trim();
    let Some(rest) = line.strip_prefix("**") else {
        return false;
    };
    line.ends_with(']') && rest.find("** [").is_some_and(|label_len| label_len > 0)
}

/// Whether a rendered transcript carries any spoken words.
///
/// A recording whose microphone delivered pure silence still produces a
/// well-formed transcript — frontmatter plus a speaker header with an empty
/// body — and the notes model answers that by inventing a meeting that never
/// happened. Everything that is neither frontmatter nor a speaker header counts
/// as speech.
pub(crate) fn transcript_has_speech(md: &str) -> bool {
    transcript_body(md)
        .lines()
        .any(|line| !line.trim().is_empty() && !is_speaker_header(line))
}

/// Current instant as an RFC3339 string.
fn now_rfc3339() -> String {
    chrono::Utc::now().to_rfc3339()
}

/// If the recording still carries its auto-generated default title, replace it
/// with the model-generated `title` and rename the vault artifacts to match.
/// Best-effort: any failure leaves the (already-written) note under the default
/// title. On success updates `meta.title`, `meta.audio_file`, and clears
/// `title_is_default`. No-op when the title is user-set, blank, or unchanged.
fn maybe_apply_generated_title(meta: &mut RecordingMeta, audio_file: &str, title: Option<String>) {
    if !meta.title_is_default {
        return;
    }
    let new_title = match title {
        Some(t) if !t.trim().is_empty() && t.trim() != meta.title => t.trim().to_string(),
        _ => return,
    };
    match crate::vault::rename_recording_artifacts(&meta.id, &meta.created_at, audio_file, &new_title) {
        Ok(new_audio_file) => {
            meta.audio_file = Some(new_audio_file);
            meta.title = new_title;
            meta.title_is_default = false;
        }
        Err(e) => eprintln!("title regeneration: rename artifacts: {e}"),
    }
}

/// Best-effort notes generation: runs the sidecar and writes either the vault
/// note or `meta.notes_error`. Failures here never affect the recording's
/// `Done` status. A third outcome exists: if the transcript changes mid-run
/// (superseded by a later append/regeneration), this writes neither file and
/// silently discards its result.
async fn process_notes(dir: PathBuf, models: PathBuf, meta: RecordingMeta) {
    let transcript_path = dir.join("transcript.md");
    // Capture the transcript this run generates from; if it changes while notes
    // run (a later append/regeneration), a newer run owns the result — discard.
    let before = std::fs::read(&transcript_path).ok();
    // A speechless transcript gives the notes model nothing to summarize, and it
    // fills the gap by fabricating a meeting. Refuse the run rather than write a
    // plausible-looking note about something that was never said.
    if before
        .as_deref()
        .is_some_and(|bytes| !transcript_has_speech(&String::from_utf8_lossy(bytes)))
    {
        // Re-check against the current transcript: an append/regeneration may
        // have raced this branch between the read above and here, and a newer
        // run owns the result — don't clobber it with a stale notes_error.
        if transcript_changed(&before, &std::fs::read(&transcript_path).ok()) {
            return;
        }
        let _guard = get_recording_lock(&meta.id).lock_owned().await;
        let mut meta = match storage::read_meta(&dir) {
            Ok(m) => m,
            Err(_) => return,
        };
        meta.notes_in_progress = false;
        meta.notes_error = Some(storage::NO_SPEECH_NOTES_ERROR.to_string());
        let _ = storage::write_meta(&dir, &meta);
        return;
    }
    // Which model writes these notes is fixed for the whole run: a setting
    // change mid-flight applies to the next recording, not this one.
    let model = crate::notes_model::selected();
    let outcome = generate_notes(&transcript_path, &models, &model).await;
    if transcript_changed(&before, &std::fs::read(&transcript_path).ok()) {
        return;
    }

    // Everything below mutates meta.json, so re-read it under the recording lock
    // and apply only the fields this task owns. The snapshot captured at spawn
    // is stale by now: a rename (#355 makes them routine mid-recording) would be
    // reverted, and `audio_file` would point at a file the rename moved away.
    let _guard = get_recording_lock(&meta.id).lock_owned().await;
    let mut meta = match storage::read_meta(&dir) {
        Ok(m) => m,
        // The recording was deleted while notes ran: nothing to commit.
        Err(e) => {
            eprintln!("notes commit: read meta: {e}");
            return;
        }
    };
    meta.notes_in_progress = false;

    match outcome {
        // Empty output is a silent failure: it would write a blank note with
        // notes_error unset, reading as success. Record it.
        Ok(output) if output.notes.trim().is_empty() => {
            eprintln!("notes generation: empty output");
            meta.notes_error = Some("notes generation produced empty output".to_string());
            meta.notes_model = None;
            let _ = storage::write_meta(&dir, &meta);
        }
        Ok(output) => {
            let audio_file = match &meta.audio_file {
                Some(a) => a.clone(),
                // Legacy recording with no vault audio: keep the old location so
                // its note stays alongside its audio.
                None => {
                    match storage::write_notes(&dir, &output.notes) {
                        Ok(()) => {
                            meta.notes_error = None;
                            meta.notes_model = Some(crate::notes_model::tag(&model));
                        }
                        Err(e) => {
                            eprintln!("write notes: {e}");
                            meta.notes_error = Some(e);
                            meta.notes_model = None;
                        }
                    }
                    let _ = storage::write_meta(&dir, &meta);
                    return;
                }
            };
            let basename = audio_file.strip_suffix(".mp3").unwrap_or(audio_file.as_str());
            // Set before rendering: the note's own frontmatter names the model
            // that wrote it, so a reader need not open meta.json.
            meta.notes_model = Some(crate::notes_model::tag(&model));
            if let Err(e) = crate::vault::write_note(basename, &meta, &audio_file, &output.notes) {
                eprintln!("write vault note: {e}");
                meta.notes_error = Some(e);
                meta.notes_model = None;
                let _ = storage::write_meta(&dir, &meta);
                return;
            }
            // Only while the title is still the auto-generated default — the
            // re-read above is what makes "still default" mean *now*, not at spawn.
            maybe_apply_generated_title(&mut meta, &audio_file, output.title);
            meta.notes_error = None;
            meta.notes_written = Some(now_rfc3339());
            let _ = storage::write_meta(&dir, &meta);
        }
        Err(e) => {
            eprintln!("notes generation: {e}");
            // Only an on-device run can be blocked on the LLM download. A
            // remote model's failure (missing key, provider error) is a real
            // failure no download resolves, so it keeps its own message and
            // the Retry that comes with `NotesStatus::Failed`.
            let pending_on_model = matches!(model, crate::notes_model::NotesModelId::Local { .. })
                && !crate::storage::ariso_root()
                    .is_ok_and(|root| crate::model_manager::llm_is_ready(&root));
            meta.notes_error = Some(if pending_on_model {
                storage::MODELS_NOT_READY_NOTES_ERROR.to_string()
            } else {
                e
            });
            // No notes were written, so no model may claim them.
            meta.notes_model = None;
            let _ = storage::write_meta(&dir, &meta);
        }
    }
}

use crate::storage::{self, RecordingMeta, RecordingStatus};

/// Persist and transcribe the audio captured since the last checkpoint of a
/// still-recording Local recording, merging it into that recording's *preview*
/// transcript (issue #123). Never touches `status`: the recording stays
/// `Recording` until Stop, and `local_finalize_recording` then rewrites every
/// artifact this produced.
///
/// Ordering matters. Audio is persisted and `duration_ms` advanced *before* STT
/// is attempted, so a crash — or a failed chunk — still leaves the audio in the
/// vault and every later chunk correctly offset. A failed chunk costs the
/// preview transcript one 5-minute gap; the final full pass covers it.
///
/// After the checkpoint, a live-notes run ([`crate::preview_notes`]) brings the
/// recording's note up to date. Its handle is returned for tests to await;
/// `None` when the recording was no longer capturing, or a run was already
/// going (the next one covers this part too).
pub async fn checkpoint_core(
    root: &Path,
    id: &str,
    created_at: &str,
    title: &str,
    start_byte: u64,
    chunk: &[u8],
) -> Result<(CheckpointResult, Option<JoinHandle<()>>), String> {
    storage::validate_recording_id(id)?;
    let dir = storage::recordings_dir(root).join(id);
    let result = {
        let _guard = get_recording_lock(id).lock_owned().await;
        checkpoint_locked(&dir, id, created_at, title, start_byte, chunk).await?
    };
    // Spawned once the lock is released: the run takes the same lock to commit.
    let notes = if result.stale {
        None
    } else {
        crate::preview_notes::spawn(dir, id.to_string())
    };
    Ok((result, notes))
}

/// The body of one checkpoint, run with the recording lock held. Split out so
/// the guard's scope is exactly the mutation, and the caller can spawn the
/// preview-notes task after releasing it.
async fn checkpoint_locked(
    dir: &Path,
    id: &str,
    created_at: &str,
    title: &str,
    start_byte: u64,
    chunk: &[u8],
) -> Result<CheckpointResult, String> {
    // 1. Load, or recreate the stub the capture-start write may have missed.
    //
    // If `meta.json` was lost mid-recording (not merely absent from a missed
    // initial write), this recreates it with `preview = None` and
    // `audio_file = None` — i.e. it forgets any audio already ingested. Every
    // later checkpoint in this same recording will then fail the gap check in
    // step 2 (their `start_byte` is ahead of the freshly-reset
    // `bytes_ingested`), and at Stop `fresh_recording_core` mints a brand-new
    // `… (2).mp3` attachment, orphaning whatever was checkpointed under the
    // original `audio_file`. Narrow (requires losing `meta.json` after it was
    // successfully written once), but real; no recovery is attempted here.
    let mut meta = match storage::read_meta(dir) {
        Ok(m) => m,
        Err(_) => {
            crate::commands::write_recording_stub(dir, id, created_at, title)?;
            storage::read_meta(dir)?
        }
    };
    // Already finalized, or an append target: a late checkpoint is harmless, but
    // it must not write anything.
    if meta.status != RecordingStatus::Recording {
        return Ok(CheckpointResult {
            ingested_bytes: meta.preview.as_ref().map(|p| p.bytes_ingested).unwrap_or(0),
            transcript_updated: false,
            stale: true,
        });
    }

    // 2. Idempotency, keyed on how much of the stream is already persisted.
    let mut preview = meta.preview.clone().unwrap_or_default();
    let end_byte = start_byte + chunk.len() as u64;
    if end_byte <= preview.bytes_ingested {
        return Ok(CheckpointResult {
            ingested_bytes: preview.bytes_ingested,
            transcript_updated: false,
            stale: false,
        });
    }
    if start_byte > preview.bytes_ingested {
        return Err(format!(
            "checkpoint gap: chunk starts at {start_byte} but only {} bytes are ingested",
            preview.bytes_ingested
        ));
    }
    // Both ends are encoder-output boundaries, so the remainder starts on an
    // MP3 frame.
    let new_bytes = &chunk[(preview.bytes_ingested - start_byte) as usize..];

    // 3. Persist audio first, so it survives whatever happens next.
    let had_existing_attachment = meta.audio_file.is_some();
    let audio_file = match meta.audio_file.clone() {
        Some(existing) => existing,
        None => {
            // Same derivation as `fresh_recording_core`, so Stop reuses this
            // exact attachment instead of orphaning it.
            let name = format!(
                "{}.mp3",
                crate::vault::unique_basename(
                    &crate::vault::ensure_vault()?,
                    &crate::vault::note_basename(created_at, &meta.title, id),
                )
            );
            meta.audio_file = Some(name.clone());
            name
        }
    };
    // `vault::write_audio` replaces, so read → extend → write, like
    // `append_recording_core`.
    //
    // Guard against a zero-cursor truncation footgun: start a fresh buffer
    // only when there is genuinely no existing attachment to read (the
    // common case, since the stub always writes `audio_file: None`). Gating
    // this on `preview.bytes_ingested == 0` instead would truncate a real
    // attachment on the rare/future path where `audio_file` is `Some` with a
    // zero cursor — read what's there whenever an attachment already exists.
    let mut combined = if had_existing_attachment {
        crate::vault::read_audio(&audio_file)?
    } else {
        Vec::with_capacity(new_bytes.len())
    };
    combined.extend_from_slice(new_bytes);
    crate::vault::write_audio(&audio_file, &combined)?;

    let chunk_start_ms = preview.duration_ms;
    preview.bytes_ingested = end_byte;
    preview.duration_ms += storage::mp3_duration_ms(new_bytes);
    meta.duration_seconds = preview.duration_ms / 1000;
    meta.preview = Some(preview.clone());
    storage::write_meta(dir, &meta)?;

    // 4. Transcribe just this chunk, from a temp file, so a failure can never
    // touch the recording's own audio.
    let models = storage::models_dir(&storage::ariso_root()?);
    let clip_path = dir.join("checkpoint-clip.mp3");
    if let Err(e) = std::fs::write(&clip_path, new_bytes) {
        preview.last_error = Some(format!("write checkpoint clip: {e}"));
        meta.preview = Some(preview.clone());
        let _ = storage::write_meta(dir, &meta);
        return Ok(CheckpointResult {
            ingested_bytes: preview.bytes_ingested,
            transcript_updated: false,
            stale: false,
        });
    }
    let transcribed = run_transcribe(&clip_path, &models, crate::speech_model::selected()).await;
    let _ = std::fs::remove_file(&clip_path);

    let result = match transcribed {
        Ok(r) => r,
        Err(e) => {
            // The audio is persisted and the clock has advanced, so later chunks
            // keep correct timestamps; the preview transcript simply has a gap
            // for this window, and the final full pass covers it.
            eprintln!("checkpoint transcription: {e}");
            preview.last_error = Some(e);
            meta.preview = Some(preview.clone());
            let _ = storage::write_meta(dir, &meta);
            return Ok(CheckpointResult {
                ingested_bytes: preview.bytes_ingested,
                transcript_updated: false,
                stale: false,
            });
        }
    };

    // Stitch the chunk past the existing preview content, exactly as an append
    // does: offset its times by the audio already ingested and its speaker ids
    // past every id in use. Cross-chunk speaker reconciliation is deliberately
    // out of scope — the final full pass is one diarization run and fixes it.
    let mut existing = storage::read_segments(dir)?.unwrap_or(storage::SegmentsFile {
        language: None,
        participants: vec![],
        segments: vec![],
    });
    let speaker_offset = storage::next_speaker_offset(&existing);
    let time_offset = chunk_start_ms as f64 / 1000.0;
    let mut chunk_segments = storage::offset_segments(&result.segments, time_offset, speaker_offset);
    let mut chunk_participants = storage::offset_participants(&result.participants, speaker_offset);
    existing.segments.append(&mut chunk_segments);
    existing.participants.append(&mut chunk_participants);
    if existing.language.is_none() {
        existing.language = Some(result.language.clone());
    }

    meta.participants = existing.participants.clone();
    if meta.language.is_none() {
        meta.language = Some(result.language.clone());
    }
    storage::write_segments(dir, &existing)?;
    let md = storage::render_markdown(&meta, &existing.segments);
    storage::write_transcript(dir, &md)?;

    preview.checkpoints += 1;
    preview.last_error = None;
    meta.preview = Some(preview.clone());
    storage::write_meta(dir, &meta)?;

    Ok(CheckpointResult {
        ingested_bytes: preview.bytes_ingested,
        transcript_updated: true,
        stale: false,
    })
}

/// Pure-ish orchestration over an explicit root, so tests use a tempdir.
///
/// Returns as soon as the audio is durably persisted and an initial
/// `Transcribing` `meta.json` is written — before transcription itself has
/// even started (issue #521: a caller, i.e. the recorder pill, must never
/// block on STT, which can run for as long as the meeting did). The actual
/// transcription, the transcript/`Done` write, and notes generation all run
/// in a detached background task whose `JoinHandle` is returned alongside
/// the result — production callers drop it; tests `.await` it to observe
/// the final `meta.json` status, `segments.json`/`transcript.md`, and
/// `ari-note.md` / `meta.notes_error`.
pub async fn finalize_core(
    root: &Path,
    audio: Vec<u8>,
    title: String,
    created_at: String,
    duration_seconds: u64,
) -> Result<(FinalizeResult, JoinHandle<()>), String> {
    finalize_core_with_target(root, audio, title, created_at, duration_seconds, None, false).await
}

/// Like [`finalize_core`], but an explicit `append_to` forces the clip to append
/// to that recording id, bypassing the time-window auto-append decision (used by
/// the "Continue this meeting" flow). `append_recording_core` still re-validates
/// the target is `Done` with audio and falls back to a fresh recording otherwise.
///
/// `force_new` lets a caller skip the 5-minute auto-append window entirely and
/// always start a brand-new recording — used by the "force a new recording"
/// affordance so the user can start fresh even right after a recent meeting
/// ended. Precedence: an explicit `append_to` always wins (an explicit
/// "continue this meeting" request is never overridden by `force_new`); then
/// `force_new`; then the default `most_recent_appendable` auto-append check.
pub async fn finalize_core_with_target(
    root: &Path,
    audio: Vec<u8>,
    title: String,
    created_at: String,
    duration_seconds: u64,
    append_to: Option<String>,
    force_new: bool,
) -> Result<(FinalizeResult, JoinHandle<()>), String> {
    if let Some(target_id) = append_to {
        // Defense-in-depth: an explicit append target is externally influenced
        // (round-trips through the recorder window URL). Reject ids that could
        // escape the recordings dir before joining to a path — mirrors
        // validate_recording_id use in retry_transcription_core. Fall back to a
        // fresh recording (audio is never lost) rather than erroring.
        if storage::validate_recording_id(&target_id).is_ok() {
            return append_recording_core(root, &target_id, audio, title, created_at, duration_seconds).await;
        }
        return fresh_recording_core(root, audio, title, created_at, duration_seconds).await;
    }
    if force_new {
        return fresh_recording_core(root, audio, title, created_at, duration_seconds).await;
    }
    match storage::most_recent_appendable(root, &created_at)? {
        Some(target_id) => {
            append_recording_core(root, &target_id, audio, title, created_at, duration_seconds).await
        }
        None => fresh_recording_core(root, audio, title, created_at, duration_seconds).await,
    }
}

/// Create a brand-new recording, in two phases. Synchronously: persist the
/// audio into the vault and write a `meta.json` stamped `Transcribing`, then
/// hand off to a spawned background task ([`finish_fresh_recording`]) before
/// returning — this function never runs STT itself. In the background:
/// transcribe, write `segments.json` + `transcript.md`, mark `Done`, then run
/// notes inline. On STT failure the recording is marked `Failed` (audio
/// retained); both failure paths happen in the background task.
async fn fresh_recording_core(
    root: &Path,
    audio: Vec<u8>,
    title: String,
    created_at: String,
    duration_seconds: u64,
) -> Result<(FinalizeResult, JoinHandle<()>), String> {
    let id = storage::sanitize_iso_to_id(&created_at);
    let dir = storage::create_recording_dir(root, &id)?;

    // Wait out any in-flight checkpoint on this recording (a few seconds of STT
    // at most) so the rewrite below can't interleave with one.
    let _recording_guard = get_recording_lock(&id).lock_owned().await;

    // The final pass owns the note from here on. Stop any live-notes run, so
    // its sidecar doesn't compete with the final transcription, and drop the
    // part summaries it kept.
    crate::preview_notes::cancel(&id);
    crate::preview_notes::discard(&dir);

    // Read the existing meta once: an in-place rewrite (a retry, or the resume
    // path re-finalizing the same created_at) and a stub written at capture
    // start both leave one behind, and two different fields depend on it.
    let existing = storage::read_meta(&dir).ok();

    // A title the user typed *during* capture (issue #355: the stub makes
    // mid-recording rename work) outranks the frontend's timestamp default.
    // `title_is_default: false` is exactly the "the user meant this" marker
    // `rename_local_recording` and the notes auto-retitle already agree on.
    let (title, title_is_default) = match existing.as_ref() {
        Some(m) if !m.title_is_default => (m.title.clone(), false),
        _ => (title, true),
    };

    // Persist the audio into the vault first so it is never lost, even if STT
    // fails. The attachment is this recording's only audio home. On an
    // in-place rewrite (a retry, or a Stop after mid-recording checkpoints),
    // reuse the existing attachment rather than deriving a fresh unique
    // name — otherwise every rewrite would orphan the prior file and repoint
    // an existing note's embed at a duplicate. The name derives from the
    // *effective* title resolved above.
    let audio_file = match existing.and_then(|m| m.audio_file) {
        Some(existing) => existing, // in-place rewrite (retry): keep the same attachment
        None => format!(
            "{}.mp3",
            crate::vault::unique_basename(
                &crate::vault::ensure_vault()?,
                &crate::vault::note_basename(&created_at, &title, &id),
            )
        ),
    };
    crate::vault::write_audio(&audio_file, &audio)?;

    let meta = RecordingMeta {
        id: id.clone(),
        title: title.clone(),
        created_at,
        duration_seconds,
        status: RecordingStatus::Transcribing,
        language: None,
        participants: vec![],
        model_version: None,
        error: None,
        notes_error: None,
        last_clip_end_at: None,
        audio_file: Some(audio_file.clone()),
        notes_written: None,
        notes_in_progress: false,
        title_is_default,
        preview: None,
    notes_model: None,
    };
    storage::write_meta(&dir, &meta)?;

    // Hand off to a background task for the actual transcription: a caller
    // (the recorder pill) must never block on STT, which can run for as long
    // as the meeting did. The per-recording lock guard moves with it — held
    // by a different task than the one that acquired it, but the
    // serialization guarantee against a concurrent checkpoint/rename is
    // unchanged.
    let handle = tokio::spawn(finish_fresh_recording(dir.clone(), id.clone(), meta.clone(), _recording_guard));
    Ok((
        FinalizeResult {
            backend: "local".to_string(),
            id,
            title,
            status: RecordingStatus::Transcribing,
        },
        handle,
    ))
}

/// Background continuation of [`fresh_recording_core`]: runs the actual STT
/// pass and, on success, the notes generation chained inline after it (this
/// whole function already runs detached in a spawned task, so there is no
/// need for a second, inner `tokio::spawn`). Persists every outcome — STT
/// failure, a storage error, or success — to `meta.json` before returning.
///
/// Owns the per-recording lock guard `fresh_recording_core` acquired before
/// spawning this task, so the transcript/`Done` write below still can't
/// interleave with a concurrent checkpoint or rename. The guard is dropped
/// explicitly right after that write: `process_notes` takes the same
/// per-recording lock itself to commit its result, and `tokio::sync::Mutex`
/// is not reentrant, so holding the guard any longer would deadlock this
/// task against itself.
async fn finish_fresh_recording(
    dir: PathBuf,
    // `meta.id` is authoritative (and already carries this value for a fresh
    // recording); kept as its own parameter for signature symmetry with the
    // future append-path continuation, where the two can differ.
    _id: String,
    mut meta: RecordingMeta,
    _guard: tokio::sync::OwnedMutexGuard<()>,
) {
    let root = match storage::ariso_root() {
        Ok(root) => root,
        Err(e) => {
            meta.status = RecordingStatus::Failed;
            meta.error = Some(e);
            let _ = storage::write_meta(&dir, &meta);
            return;
        }
    };
    let models = storage::models_dir(&root);
    let vault_root = match crate::vault::vault_root() {
        Ok(root) => root,
        Err(e) => {
            meta.status = RecordingStatus::Failed;
            meta.error = Some(e);
            let _ = storage::write_meta(&dir, &meta);
            return;
        }
    };
    let audio_file = meta.audio_file.clone().unwrap_or_default();
    let audio_path = crate::vault::audio_path(&vault_root, &audio_file);
    let speech_model = crate::speech_model::selected();
    match run_transcribe(&audio_path, &models, speech_model).await {
        Ok(result) => {
            meta.language = Some(result.language.clone());
            meta.participants = result.participants.clone();
            meta.model_version = Some(crate::model_manager::speech_model_version(speech_model));
            if let Err(e) = storage::write_segments(&dir, &storage::SegmentsFile {
                language: Some(result.language.clone()),
                participants: result.participants.clone(),
                segments: result.segments.clone(),
            }) {
                meta.status = RecordingStatus::Failed;
                meta.error = Some(e);
                let _ = storage::write_meta(&dir, &meta);
                return;
            }
            let md = storage::render_markdown(&meta, &result.segments);
            if let Err(e) = storage::write_transcript(&dir, &md) {
                meta.status = RecordingStatus::Failed;
                meta.error = Some(e);
                let _ = storage::write_meta(&dir, &meta);
                return;
            }
            // Truthful status from the instant the recording reads `Done`: a
            // preview note may already be in the vault, and `derive_notes_status`
            // would otherwise call this ready before the real notes exist.
            meta.notes_in_progress = true;
            meta.status = RecordingStatus::Done;
            if let Err(e) = storage::write_meta(&dir, &meta) {
                meta.status = RecordingStatus::Failed;
                meta.error = Some(e);
                let _ = storage::write_meta(&dir, &meta);
                return;
            }

            // The transcript/`Done` write above is the last mutation that
            // needed this guard's protection. Drop it before running notes:
            // `process_notes` takes the same per-recording lock itself, and
            // this task still holding it would deadlock against itself.
            drop(_guard);

            // Run notes generation inline: it's best-effort and writes its
            // outcome (a vault note or meta.notes_error) directly to disk, and
            // chaining it here (rather than a second detached spawn) is what
            // makes this function's own `JoinHandle` resolve only once notes
            // are also done.
            process_notes(dir.clone(), models, meta.clone()).await;
        }
        Err(e) => {
            if !crate::model_manager::speech_is_ready(&root, speech_model) {
                meta.status = RecordingStatus::PendingModels;
                let _ = storage::write_meta(&dir, &meta);
                return;
            }
            meta.status = RecordingStatus::Failed;
            meta.error = Some(e);
            let _ = storage::write_meta(&dir, &meta);
        }
    }
}

/// Persist a clip that failed to transcribe as its own `Failed` recording so
/// its audio is never lost. Best-effort: logs on error rather than masking the
/// original transcription failure.
fn save_failed_clip(
    root: &Path,
    audio: &[u8],
    title: &str,
    created_at: &str,
    duration_seconds: u64,
    err: &str,
) {
    if let Err(e) = save_untranscribed_clip(
        root, audio, title, created_at, duration_seconds, RecordingStatus::Failed, Some(err),
    ) {
        eprintln!("save failed clip dir: {e}");
    }
}

/// Persist a clip that was not transcribed as its own recording with `status`
/// (`Failed` or `PendingModels`), without running STT. The audio prefers the
/// vault and falls back to the legacy local `recording.mp3` when the vault is
/// unavailable, so the clip is never lost. Returns the new recording's id.
///
/// Never overwrites an existing recording: the id derives from `created_at` to
/// the second, so it can collide with another recording (e.g. an append target
/// started in the same second). Only this clip's own capture-start stub
/// (`status: Recording`, no audio yet) may be replaced. On a collision the
/// existing `meta.json` and audio are left untouched, the clip's audio is still
/// saved under a fresh, non-colliding name, and an error is returned. A
/// suffixed recording id is not an option: `retry_transcription_core` requires
/// the id to match `created_at`, so such a recording could never resume.
fn save_untranscribed_clip(
    root: &Path,
    audio: &[u8],
    title: &str,
    created_at: &str,
    duration_seconds: u64,
    status: RecordingStatus,
    err: Option<&str>,
) -> Result<String, String> {
    let id = storage::sanitize_iso_to_id(created_at);
    // A pending clip is re-finalized in place on resume; mark its frontend
    // timestamp title as the default (as `fresh_recording_core` does) so the
    // notes auto-retitle still applies. Failed clips keep their prior marker.
    let title_is_default = status == RecordingStatus::PendingModels;
    let dir = storage::create_recording_dir(root, &id)?;
    let collides = dir.join("meta.json").exists()
        && !matches!(
            storage::read_meta(&dir),
            Ok(m) if m.status == RecordingStatus::Recording && m.audio_file.is_none()
        );
    if collides {
        return Err(save_colliding_clip_audio(&dir, audio, title, created_at, &id));
    }
    // Persist the audio, preferring the vault. If the vault is unavailable (or
    // the write into it fails), fall back to the legacy local `recording.mp3`
    // (`audio_file: None`) so the clip stays recoverable and — crucially — the
    // record below is still written. Bailing here would drop the whole record,
    // defeating this function's "never lost" guarantee. Audio resolution in
    // commands.rs and `retry_transcription_core` read `recording.mp3` when
    // `audio_file` is `None`.
    let vault_name = match crate::vault::ensure_vault() {
        Ok(vault_root) => {
            let name = format!(
                "{}.mp3",
                crate::vault::unique_basename(
                    &vault_root,
                    &crate::vault::note_basename(created_at, title, &id),
                )
            );
            match crate::vault::write_audio(&name, audio) {
                Ok(()) => Some(name),
                Err(e) => {
                    eprintln!("save clip audio: {e}; falling back to local dir");
                    None
                }
            }
        }
        Err(e) => {
            eprintln!("save clip: ensure vault: {e}; falling back to local dir");
            None
        }
    };
    if vault_name.is_none() {
        if let Err(e) = std::fs::write(dir.join("recording.mp3"), audio) {
            eprintln!("save clip audio (fallback): {e}");
        }
    }
    let meta = RecordingMeta {
        id: id.clone(),
        title: title.to_string(),
        created_at: created_at.to_string(),
        duration_seconds,
        status,
        language: None,
        participants: vec![],
        model_version: None,
        error: err.map(str::to_string),
        notes_error: None,
        last_clip_end_at: None,
        audio_file: vault_name,
        notes_written: None,
        notes_in_progress: false,
        title_is_default,
        preview: None,
        notes_model: None,
    };
    let _ = storage::write_meta(&dir, &meta);
    Ok(id)
}

/// Collision branch of [`save_untranscribed_clip`]: `dir` already holds another
/// recording, so neither its `meta.json` nor its audio (vault attachment or
/// legacy `recording.mp3`) may be touched. Keep the clip's audio anyway — in
/// the vault under a unique name, else in a fresh `unsaved-clip*.mp3` file in
/// `dir` — and return the error message describing where it went.
fn save_colliding_clip_audio(
    dir: &Path,
    audio: &[u8],
    title: &str,
    created_at: &str,
    id: &str,
) -> String {
    let saved = match crate::vault::ensure_vault() {
        Ok(vault_root) => {
            let name = format!(
                "{}.mp3",
                crate::vault::unique_basename(
                    &vault_root,
                    &crate::vault::note_basename(created_at, title, id),
                )
            );
            crate::vault::write_audio(&name, audio)
                .map(|()| format!("vault attachment {name}"))
        }
        Err(e) => Err(e),
    };
    let saved = saved.or_else(|e| {
        eprintln!("save colliding clip audio: {e}; falling back to local dir");
        let mut n = 1;
        let path = loop {
            let name = if n == 1 {
                "unsaved-clip.mp3".to_string()
            } else {
                format!("unsaved-clip-{n}.mp3")
            };
            let p = dir.join(name);
            if !p.exists() {
                break p;
            }
            n += 1;
        };
        std::fs::write(&path, audio)
            .map(|()| path.display().to_string())
            .map_err(|e| format!("save clip audio (fallback): {e}"))
    });
    match saved {
        Ok(at) => format!(
            "recording {id} already exists; clip not saved as a recording (audio kept at {at})"
        ),
        Err(e) => format!("recording {id} already exists; clip audio could not be saved: {e}"),
    }
}

/// Append a clip to existing recording `target_id`, in two phases.
/// Synchronously: re-validate (under the per-recording lock) that the target
/// is still `Done` with audio, write the clip to a temp file, and hand off to
/// a spawned background task ([`finish_append_recording`]) before
/// returning — this function never runs STT itself. If the target lacks
/// `segments.json` (pre-feature recording) or is otherwise no longer
/// suitable, fall back to a fresh recording rather than corrupt it.
///
/// In the background: transcribe just the clip, offset it past the existing
/// content, stitch into `segments.json`, concatenate the audio, update meta,
/// re-render `transcript.md`, mark `Done`, and regenerate notes. On STT
/// failure the target is left untouched and the clip is never re-transcribed:
/// if the on-device STT model is missing, the clip is saved as its own
/// `PendingModels` recording that auto-resumes once the model downloads (see
/// [`retry_recordings_pending_stt`]); any other STT error saves it as its own
/// `Failed` recording via [`save_failed_clip`].
///
/// Crash/IO-error safety: once STT succeeds the background task is committed
/// to merging, so the target is flipped to `Transcribing` and persisted
/// *before* any of its real content files (`recording.mp3`, `segments.json`,
/// `transcript.md`) are touched. A crash or IO error partway through then
/// leaves the target observably incomplete rather than silently `Done` with a
/// stale `duration_seconds` — and `storage::most_recent_appendable` (which
/// requires `Done`) will never pick a mid-append target as the base for a
/// further append, which would otherwise compound the offset bug. The final
/// `write_meta` (status `Done`) is the commit record. `finish_append_recording`
/// holds the per-recording lock guard this function acquired for the entire
/// span this comment describes, so none of it can interleave with a
/// concurrent checkpoint or rename.
async fn append_recording_core(
    root: &Path,
    target_id: &str,
    audio: Vec<u8>,
    title: String,
    created_at: String,
    duration_seconds: u64,
) -> Result<(FinalizeResult, JoinHandle<()>), String> {
    let dir = storage::recordings_dir(root).join(target_id);

    // A previous clip is still being merged into this target in the
    // background, holding its lock for that clip's whole transcription. Don't
    // wait on it: that would keep the recorder pill up and block the next
    // recording (issue #521). Reached only by an explicit `append_to`; the
    // auto-append path already skips such a target in
    // `storage::most_recent_appendable`. Same fallback as an unsuitable target
    // below: a fresh recording, audio never lost.
    if storage::append_in_flight(target_id) {
        return fresh_recording_core(root, audio, title, created_at, duration_seconds).await;
    }

    // Serialize concurrent appends to the same target recording so two
    // simultaneous finalize calls cannot both see Done status and race on
    // writing audio/segments/meta.
    let append_guard = get_recording_lock(target_id).lock_owned().await;

    // Re-read meta/segments inside the lock. A concurrent append may have
    // completed (and changed status) since finalize_core's
    // most_recent_appendable check. Fall back to a fresh recording if the
    // target's state is no longer suitable for an append.
    let (meta, existing) = match (storage::read_meta(&dir), storage::read_segments(&dir)) {
        (Ok(m), Ok(Some(s)))
            if m.status == storage::RecordingStatus::Done && m.audio_file.is_some() =>
        {
            (m, s)
        }
        _ => {
            // The fresh path locks the recording it creates; an explicit
            // append target can name that same id, and the lock is not
            // reentrant. Release before falling back.
            drop(append_guard);
            return fresh_recording_core(root, audio, title, created_at, duration_seconds).await;
        }
    };

    // Capture the pre-append duration as the new clip's time offset before
    // `meta` is mutated any further (in the background continuation below).
    let time_offset = meta.duration_seconds as f64;

    // Transcribe from a temp file so the target's audio is never touched on failure.
    let clip_path = dir.join("append-clip.mp3");
    if let Err(e) = std::fs::write(&clip_path, &audio) {
        save_failed_clip(root, &audio, &title, &created_at, duration_seconds, &format!("write clip: {e}"));
        return Err(format!("write clip: {e}"));
    }

    // Hand off to a background task for the actual clip transcription and
    // merge: a caller (the recorder pill) must never block on STT, which can
    // run for as long as the clip did. The per-recording lock guard moves
    // with it — held by a different task than the one that acquired it, but
    // the serialization guarantee against a concurrent checkpoint/rename is
    // unchanged.
    //
    // Note the target's meta.json is left at `Done` on disk here, even though
    // the `FinalizeResult` returned below reports `Transcribing`: the flip to
    // `Transcribing` happens only inside `finish_append_recording`, once it's
    // committed to merging after the clip's STT succeeds. Flipping it earlier
    // (synchronously here) would risk stranding the target in `Transcribing`
    // forever if the clip's STT then fails.
    let result_title = meta.title.clone();
    // Marked before this returns (and while still holding the lock), so the
    // next recording's start-time resolve already sees the append in flight.
    let in_flight = storage::AppendInFlight::mark(target_id);
    let handle = tokio::spawn(finish_append_recording(
        root.to_path_buf(), dir.clone(), target_id.to_string(), audio, title, created_at, duration_seconds,
        meta, existing, time_offset, clip_path, append_guard, in_flight,
    ));
    Ok((
        FinalizeResult {
            backend: "local".to_string(),
            id: target_id.to_string(),
            title: result_title,
            status: RecordingStatus::Transcribing,
        },
        handle,
    ))
}

/// Background continuation of [`append_recording_core`]: runs the clip's STT
/// pass and, on success, stitches it into the target recording and chains
/// notes generation inline after it (this whole function already runs
/// detached in a spawned task, so there is no need for a second, inner
/// `tokio::spawn`).
///
/// Owns the per-recording lock guard `append_recording_core` acquired before
/// spawning this task, so the merge below still can't interleave with a
/// concurrent checkpoint or rename. The guard is dropped explicitly right
/// after the final `Done` write: `process_notes` takes the same
/// per-recording lock itself to commit its result, and `tokio::sync::Mutex`
/// is not reentrant, so holding the guard any longer would deadlock this
/// task against itself.
///
/// Any failure before the "committed to merging" status flip below leaves
/// the target completely untouched (see the doc comment on
/// `append_recording_core`); there is no caller left here to receive an
/// `Err`, so failures are logged instead. A failure after that point leaves
/// the target observably incomplete rather than silently `Done` — the
/// crash/IO-error safety already documented on `append_recording_core`.
async fn finish_append_recording(
    root: PathBuf,
    dir: PathBuf,
    target_id: String,
    audio: Vec<u8>,
    clip_title: String,
    created_at: String,
    duration_seconds: u64,
    mut meta: RecordingMeta,
    mut existing: storage::SegmentsFile,
    time_offset: f64,
    clip_path: PathBuf,
    _guard: tokio::sync::OwnedMutexGuard<()>,
    // Dropped together with `_guard`, on every exit path.
    in_flight: storage::AppendInFlight,
) {
    let ariso_root = match storage::ariso_root() {
        Ok(r) => r,
        Err(e) => {
            eprintln!("append recording {target_id}: ariso_root: {e}");
            return;
        }
    };
    let models = storage::models_dir(&ariso_root);
    // Transcribe the clip with the model that produced the target recording,
    // not whatever is currently selected: an append must not mix models (and
    // languages/segmentation styles) into one recording's model_version.
    let clip_model = crate::speech_model::SpeechModelId::ALL
        .into_iter()
        .find(|m| {
            meta.model_version.as_deref() == Some(crate::model_manager::speech_model_version(*m).as_str())
        })
        .unwrap_or_else(crate::speech_model::selected);
    let result = match run_transcribe(&clip_path, &models, clip_model).await {
        Ok(r) => r,
        Err(e) => {
            let _ = std::fs::remove_file(&clip_path);
            // A model the user removed mid-use can't transcribe this clip and
            // never will on its own. Save it as its own `PendingModels`
            // recording so it auto-resumes once `download_local_stt` finishes
            // (mirrors `fresh_recording_core`'s STT-failure branch), rather
            // than a `Failed` recording that needs a manual Retry. Persist it
            // directly — no second STT attempt (it would fail the same way,
            // and a transient success would silently split the meeting) — with
            // the same vault/local-dir fallback as `save_failed_clip`, so the
            // audio survives an unavailable vault.
            //
            // The clip intentionally stays a separate recording, even with an
            // explicit `append_to`: on resume, `retry_transcription_core`
            // re-finalizes it in place. Merging it into the target later would
            // mean rewriting a meeting (and deleting a recording) the user may
            // have edited in the meantime; the old Failed-clip path split the
            // meeting the same way.
            //
            // Keep the target's lock guard held while persisting, and also
            // lock the clip's own id (as `fresh_recording_core` does) so
            // nothing else can write that recording mid-save. The lock is not
            // reentrant: take it only when the clip id differs from the target.
            let clip_id = storage::sanitize_iso_to_id(&created_at);
            let _clip_guard = if clip_id != target_id {
                Some(get_recording_lock(&clip_id).lock_owned().await)
            } else {
                None
            };
            if !crate::model_manager::is_ready(&ariso_root) {
                // No caller is left to receive an `Err` (e.g. a clip id that
                // collides with the target; its audio is still kept by
                // `save_colliding_clip_audio`), so log it.
                if let Err(err) = save_untranscribed_clip(
                    &root, &audio, &clip_title, &created_at, duration_seconds,
                    RecordingStatus::PendingModels, None,
                ) {
                    eprintln!("append recording {target_id}: save pending clip: {err}");
                }
                return;
            }
            // Save this clip as its own Failed recording (no re-transcribe: it
            // would deterministically fail again); leave the target intact.
            save_failed_clip(&root, &audio, &clip_title, &created_at, duration_seconds, &e);
            eprintln!("append recording {target_id}: transcribe clip: {e}");
            return;
        }
    };

    // Committed to merging: flip the target to in-progress and persist before
    // touching any of its real content files (see doc comment on
    // `append_recording_core`).
    meta.status = RecordingStatus::Transcribing;
    if let Err(e) = storage::write_meta(&dir, &meta) {
        eprintln!("append recording {target_id}: write meta: {e}");
        return;
    }

    // Stitch the clip past the existing content.
    let speaker_offset = storage::next_speaker_offset(&existing);
    let mut clip_segments = storage::offset_segments(&result.segments, time_offset, speaker_offset);
    let mut clip_participants = storage::offset_participants(&result.participants, speaker_offset);
    existing.segments.append(&mut clip_segments);
    existing.participants.append(&mut clip_participants);

    // Accumulate meta in memory (not yet persisted) so the transcript
    // re-rendered below reflects the merged duration/participants.
    meta.duration_seconds += duration_seconds;
    meta.participants = existing.participants.clone();
    if meta.language.is_none() {
        meta.language = Some(result.language.clone());
    }
    // Record the true wall-clock end of this clip so subsequent append-window
    // checks use it instead of the audio-only duration sum.
    meta.last_clip_end_at = storage::clip_end_timestamp(&created_at, duration_seconds);

    // Content writes, in crash-safe order: audio, then structured segments,
    // then the rendered transcript. The audio lives only in the vault
    // attachment; read it, concatenate the clip, and write it back.
    let audio_file = match meta.audio_file.clone() {
        Some(f) => f,
        None => {
            eprintln!("append recording {target_id}: append target has no vault audio (legacy recording)");
            return;
        }
    };
    let mut combined = match crate::vault::read_audio(&audio_file) {
        Ok(a) => a,
        Err(e) => {
            eprintln!("append recording {target_id}: read audio: {e}");
            return;
        }
    };
    combined.extend_from_slice(&audio);
    if let Err(e) = crate::vault::write_audio(&audio_file, &combined) {
        eprintln!("append recording {target_id}: write audio: {e}");
        return;
    }
    if let Err(e) = storage::write_segments(&dir, &existing) {
        eprintln!("append recording {target_id}: write segments: {e}");
        return;
    }
    let md = storage::render_markdown(&meta, &existing.segments);
    if let Err(e) = storage::write_transcript(&dir, &md) {
        eprintln!("append recording {target_id}: write transcript: {e}");
        return;
    }

    // Clear any stale notes_error from a prior failed attempt (mirrors
    // `retry_notes_core`) and commit: status Done, written last.
    meta.notes_error = None;
    meta.notes_in_progress = true;
    meta.status = RecordingStatus::Done;
    if let Err(e) = storage::write_meta(&dir, &meta) {
        eprintln!("append recording {target_id}: write meta: {e}");
        return;
    }
    let _ = std::fs::remove_file(&clip_path);

    // The `Done` write above is the last mutation that needed this guard's
    // protection. Drop it before running notes: `process_notes` takes the
    // same per-recording lock itself, and this task still holding it would
    // deadlock against itself. The merge is committed, so the target is an
    // append target again: clear the in-flight mark first.
    drop(in_flight);
    drop(_guard);

    // Run notes generation inline: it's best-effort and writes its outcome
    // (a vault note or meta.notes_error) directly to disk, and chaining it
    // here (rather than a second detached spawn) is what makes this
    // function's own `JoinHandle` resolve only once notes are also done.
    process_notes(dir.clone(), models, meta.clone()).await;
}

/// Re-run the full pipeline (transcription + notes) for an existing recording,
/// reusing its saved `recording.mp3`. `finalize_core` derives the recording's
/// dir from `created_at`, which equals the existing folder id, so it rewrites
/// in place and resets `status`/`error`/`notes_error`. The returned
/// `FinalizeResult.status` is `Transcribing` immediately, not `Done`:
/// transcription and notes now run in a detached background continuation
/// (issue #521), and the returned `JoinHandle` spans that whole continuation,
/// not just notes (tests await it; the command drops it).
pub async fn retry_transcription_core(
    root: &Path,
    id: &str,
) -> Result<(FinalizeResult, JoinHandle<()>), String> {
    storage::validate_recording_id(id)?;
    let dir = storage::recordings_dir(root).join(id);
    let meta = storage::read_meta(&dir)?;
    let derived_id = storage::sanitize_iso_to_id(&meta.created_at);
    if meta.id != id || derived_id != id {
        return Err(format!(
            "recording metadata/id mismatch: requested={id}, meta.id={}, derived={derived_id}",
            meta.id
        ));
    }
    // Prefer the vault attachment; fall back to legacy `~/.ariso` audio so old
    // recordings (pre-vault) can still be retried.
    let audio = match &meta.audio_file {
        Some(audio_file) => crate::vault::read_audio(audio_file)?,
        None => std::fs::read(dir.join("recording.mp3"))
            .map_err(|e| format!("read recording audio: {e}"))?,
    };
    finalize_core(root, audio, meta.title, meta.created_at, meta.duration_seconds).await
}

/// Regenerate AI notes for a recording from its existing `transcript.md`,
/// without re-running STT. Clears any prior `notes_error`/`notes_written` and
/// removes the existing note first — readiness is signaled by a note's
/// presence, so leaving a stale note in place would make the poller report the
/// recording as "ready" the instant polling resumes, finishing the regeneration
/// silently in the background. Removes the vault note (new recordings, note-only
/// — the audio attachment is preserved) and any legacy `~/.ariso/ari-note.md`
/// (pre-feature recordings), making the regeneration observable (`hasNote`
/// false → generating → true when the new note lands). Then spawns
/// `process_notes` detached (it writes a fresh note or a fresh `notes_error`).
/// Returns the handle so tests can await completion; the command drops it.
///
/// Trade-off: a failed regeneration leaves the recording note-less (surfaced as
/// "AI Notes failed" with a Retry), since the prior note is not restored.
pub async fn retry_notes_core(root: &Path, id: &str) -> Result<JoinHandle<()>, String> {
    storage::validate_recording_id(id)?;
    let dir = storage::recordings_dir(root).join(id);
    if !dir.join("transcript.md").is_file() {
        return Err("no transcript available to generate notes".to_string());
    }
    let mut meta = storage::read_meta(&dir)?;
    meta.notes_error = None;
    meta.notes_written = None;
    meta.notes_in_progress = true;
    storage::write_meta(&dir, &meta)?;
    // Clear the stale note so regeneration is observable. Remove the vault note
    // (new recordings) and any legacy `~/.ariso/ari-note.md` (pre-feature ones).
    crate::vault::delete_recording_artifacts(id, None)?;
    match std::fs::remove_file(dir.join("ari-note.md")) {
        Ok(()) => {}
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
        Err(e) => return Err(format!("remove stale note: {e}")),
    }
    let models = storage::models_dir(&storage::ariso_root()?);
    Ok(tokio::spawn(process_notes(dir, models, meta)))
}

/// Resume every local recording that finished capture but couldn't transcribe
/// because the STT model wasn't downloaded yet. Called after
/// `model_manager::download_local_stt` succeeds (and once at startup — see
/// `main.rs`). Spawns each retry detached so a slow transcription doesn't block
/// the caller.
pub async fn retry_recordings_pending_stt(root: &Path) {
    let Ok(recordings) = storage::list_recordings(root) else { return };
    for r in recordings {
        if r.status == storage::RecordingStatus::PendingModels {
            let root = root.to_path_buf();
            let id = r.id;
            tauri::async_runtime::spawn(async move {
                let _ = retry_transcription_core(&root, &id).await;
            });
        }
    }
}

/// Resume notes generation for every local recording whose transcript exists
/// but whose notes were blocked on the LLM model. Called after
/// `model_manager::download_local_llm` succeeds (and once at startup).
pub async fn retry_recordings_pending_llm(root: &Path) {
    let Ok(recordings) = storage::list_recordings(root) else { return };
    for r in recordings {
        if r.notes_status == storage::NotesStatus::PendingModel {
            let root = root.to_path_buf();
            let id = r.id;
            tauri::async_runtime::spawn(async move {
                let _ = retry_notes_core(&root, &id).await;
            });
        }
    }
}

/// Retry transcription (and notes) for a failed local recording.
#[tauri::command]
pub async fn retry_local_transcription(id: String) -> Result<FinalizeResult, String> {
    let root = crate::vault::meta_root()?;
    // Drop the JoinHandle: it now spans transcription *and* notes (issue
    // #521), both best-effort from this command's point of view — they
    // continue running in the background and write their outcome to
    // meta.json directly, matching `local_finalize_recording`.
    retry_transcription_core(&root, &id)
        .await
        .map(|(res, _notes)| res)
}

/// Retry only AI-notes generation for a recording whose transcript exists.
#[tauri::command]
pub async fn retry_local_notes(id: String) -> Result<(), String> {
    let root = crate::vault::meta_root()?;
    // Drop the JoinHandle: the detached task writes its outcome to disk; the
    // frontend observes completion via `local_recording_status` polling.
    retry_notes_core(&root, &id).await.map(|_handle| ())
}

/// Resolve the recording id a new local recording starting at `created_at` will
/// finalize into — the append target (if it will merge into the recent
/// recording) or the new recording's own id. The recorder calls this at start so
/// the library shows the correct row (the current meeting on a resume, a new row
/// otherwise) instead of a phantom new note that vanishes when the append lands.
///
/// `force_new` (default `false` when omitted) mirrors `finalize_core_with_target`'s
/// `force_new`: when `true`, the append-target resolve is skipped entirely and
/// this returns the new recording's own sanitized id, matching what
/// `finalize_core_with_target(..., None, true)` will actually finalize into.
#[tauri::command]
pub async fn local_recording_id_for_start(
    created_at: String,
    force_new: Option<bool>,
) -> Result<String, String> {
    if force_new.unwrap_or(false) {
        return Ok(storage::sanitize_iso_to_id(&created_at));
    }
    let root = crate::vault::meta_root()?;
    storage::resolve_local_recording_id(&root, &created_at)
}

/// Non-binary arguments of [`local_finalize_recording`], carried in the
/// `x-oats-meta` header because the audio itself occupies the request body.
#[derive(serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FinalizeArgs {
    pub title: String,
    pub created_at: String,
    pub duration_seconds: u64,
    pub append_to: Option<String>,
    pub force_new: Option<bool>,
}

/// Takes the mp3 as a raw IPC body rather than a JSON `number[]`: a 50-minute
/// recording is ~48 MB, which costs ~30 s to serialize as numbers versus ~44 ms
/// as a raw body (see `raw_ipc`). That serialization ran on the webview's main
/// thread, freezing the recorder pill while it worked.
#[tauri::command]
pub async fn local_finalize_recording(
    request: tauri::ipc::Request<'_>,
) -> Result<FinalizeResult, String> {
    // Owned: the finalize chain persists the audio and outlives the request.
    let audio = crate::raw_ipc::body_bytes(&request)?.to_vec();
    let FinalizeArgs {
        title,
        created_at,
        duration_seconds,
        append_to,
        force_new,
    } = crate::raw_ipc::meta(&request)?;
    let root = crate::vault::meta_root()?;
    // Drop the JoinHandle: it now spans transcription *and* notes (issue
    // #521), both best-effort from this command's point of view — they
    // continue running in the background and write their outcome to
    // meta.json directly. The returned `FinalizeResult.status` is therefore
    // `Transcribing` on success, not `Done`; the frontend learns of the
    // eventual `Done`/`Failed` outcome via `local_recording_status` polling.
    finalize_core_with_target(
        &root,
        audio,
        title,
        created_at,
        duration_seconds,
        append_to,
        force_new.unwrap_or(false),
    )
        .await
        .map(|(res, _notes)| res)
}

/// Non-binary arguments of [`local_checkpoint_recording`], carried in the
/// `x-oats-meta` header because the audio chunk occupies the request body.
#[derive(serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CheckpointArgs {
    pub id: String,
    pub created_at: String,
    pub title: String,
    pub start_byte: u64,
}

/// Persist and transcribe the audio captured since the last checkpoint of a
/// still-running Local recording (issue #123).
///
/// Takes the chunk as a raw IPC body for the same reason as
/// `local_finalize_recording` (see `raw_ipc`) — and here it matters more: a
/// 5-minute chunk is ~4.8 MB, and the serialization would run on the webview
/// thread that is encoding the live audio, so the recording itself would drop
/// samples.
#[tauri::command]
pub async fn local_checkpoint_recording(
    request: tauri::ipc::Request<'_>,
) -> Result<CheckpointResult, String> {
    let chunk = crate::raw_ipc::body_bytes(&request)?;
    let CheckpointArgs { id, created_at, title, start_byte } = crate::raw_ipc::meta(&request)?;
    let root = crate::vault::meta_root()?;
    // The live-notes run is detached; its handle is only for tests.
    checkpoint_core(&root, &id, &created_at, &title, start_byte, chunk)
        .await
        .map(|(result, _notes)| result)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[cfg(unix)]
    use std::os::unix::fs::PermissionsExt;

    fn argv(args: Vec<std::ffi::OsString>) -> Vec<String> {
        args.iter().map(|a| a.to_string_lossy().into_owned()).collect()
    }

    #[test]
    fn notes_argv_for_each_step() {
        let (input, models) = (Path::new("/in"), Path::new("/m"));
        assert_eq!(
            argv(notes_args(NotesTask::Full, input, models)),
            ["notes", "--transcript", "/in", "--models", "/m"],
            "whole-meeting notes keep the argv the sidecar has always had"
        );
        assert_eq!(
            argv(notes_args(NotesTask::Summarize, input, models)),
            ["notes", "--summarize", "--transcript", "/in", "--models", "/m"]
        );
        assert_eq!(
            argv(notes_args(NotesTask::Combine, input, models)),
            ["notes", "--summaries", "/in", "--models", "/m"]
        );
    }

    #[test]
    fn combine_input_for_a_remote_model_labels_each_part() {
        let text = remote_input(NotesTask::Combine, r#"["- one", "- two"]"#).unwrap();
        assert_eq!(text, "Partial summary 1:\n- one\n\nPartial summary 2:\n- two");
        assert_eq!(remote_input(NotesTask::Summarize, "Speaker 1: hi").unwrap(), "Speaker 1: hi");
        assert!(remote_input(NotesTask::Combine, "not json").is_err());
    }

    #[test]
    fn parakeet_argv_is_unchanged() {
        let args = transcribe_args(Path::new("/a.mp3"), Path::new("/m"), crate::speech_model::SpeechModelId::Parakeet);
        let args: Vec<_> = args.iter().map(|a| a.to_string_lossy().into_owned()).collect();
        assert_eq!(args, ["--audio", "/a.mp3", "--models", "/m", "--format", "json"]);
    }

    #[test]
    fn tinyasr_argv_names_the_model() {
        let args = transcribe_args(Path::new("/a.mp3"), Path::new("/m"), crate::speech_model::SpeechModelId::TinyAsrEnRuUk);
        let args: Vec<_> = args.iter().map(|a| a.to_string_lossy().into_owned()).collect();
        assert_eq!(args, ["--audio", "/a.mp3", "--models", "/m", "--format", "json", "--asr-model", "tinyasr-en-ru-uk"]);
    }

    #[test]
    fn qwen3_argv_names_the_model() {
        let args = transcribe_args(Path::new("/a.mp3"), Path::new("/m"), crate::speech_model::SpeechModelId::Qwen3Asr);
        let args: Vec<_> = args.iter().map(|a| a.to_string_lossy().into_owned()).collect();
        assert_eq!(args, ["--audio", "/a.mp3", "--models", "/m", "--format", "json", "--asr-model", "qwen3-asr-0.6b-4bit"]);
    }

    #[cfg(windows)]
    const CONSOLE_PROBE_ENV: &str = "OATS_TEST_CONSOLE_PROBE_CHILD";

    /// Exercises the actual Windows process boundary so a later command
    /// refactor cannot silently bring the console flash back.
    #[cfg(windows)]
    #[tokio::test]
    async fn background_sidecar_child_has_no_console_window() {
        if std::env::var_os(CONSOLE_PROBE_ENV).is_some() {
            let has_console = unsafe {
                !windows::Win32::System::Console::GetConsoleWindow()
                    .0
                    .is_null()
            };
            println!("OATS_CONSOLE_WINDOW={has_console}");
            return;
        }

        let mut command = Command::new(std::env::current_exe().unwrap());
        command
            .arg("--exact")
            .arg("transcribe::tests::background_sidecar_child_has_no_console_window")
            .arg("--nocapture")
            .env(CONSOLE_PROBE_ENV, "1")
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        configure_background_process(&mut command);

        let output = command.output().await.unwrap();
        let stdout = String::from_utf8_lossy(&output.stdout);
        let stderr = String::from_utf8_lossy(&output.stderr);
        assert!(output.status.success(), "stdout: {stdout}\nstderr: {stderr}");
        assert!(
            stdout.contains("OATS_CONSOLE_WINDOW=false"),
            "child unexpectedly acquired a console window; stdout: {stdout}\nstderr: {stderr}"
        );
    }

    // SAFETY (all set_var/remove_var below): tests run with `--test-threads=1`,
    // so there is no concurrent env mutation while these calls execute.

    #[derive(Clone)]
    struct StubOutcome {
        stdout: String,
        stderr: String,
        success: bool,
    }

    impl StubOutcome {
        fn success(stdout: impl Into<String>) -> Self {
            Self { stdout: stdout.into(), stderr: String::new(), success: true }
        }

        fn failure(stderr: impl Into<String>) -> Self {
            Self { stdout: String::new(), stderr: stderr.into(), success: false }
        }
    }

    struct StubBehavior {
        transcribe: StubOutcome,
        notes: StubOutcome,
        notes_transcript_replacement: Option<String>,
        gate_transcribe: bool,
    }

    impl StubBehavior {
        fn transcribe_success(stdout: impl Into<String>) -> Self {
            Self {
                transcribe: StubOutcome::success(stdout),
                notes: StubOutcome::success("# Notes"),
                notes_transcript_replacement: None,
                gate_transcribe: false,
            }
        }

        fn transcribe_failure(stderr: impl Into<String>) -> Self {
            Self {
                transcribe: StubOutcome::failure(stderr),
                notes: StubOutcome::success("# Notes"),
                notes_transcript_replacement: None,
                gate_transcribe: false,
            }
        }

        fn notes_only(notes: StubOutcome) -> Self {
            Self {
                transcribe: StubOutcome::failure("unexpected transcription invocation"),
                notes,
                notes_transcript_replacement: None,
                gate_transcribe: false,
            }
        }

        fn with_notes(mut self, notes: StubOutcome) -> Self {
            self.notes = notes;
            self
        }

        fn replacing_transcript(mut self, replacement: impl Into<String>) -> Self {
            self.notes_transcript_replacement = Some(replacement.into());
            self
        }

        /// Park the *transcribe* branch (never the notes branch) until the test
        /// releases it, so a caller can be held inside `run_transcribe` while
        /// something else races it. See [`wait_for_stt_start`]/[`release_stt`].
        fn gating_transcribe(mut self) -> Self {
            self.gate_transcribe = true;
            self
        }
    }

    /// Block until the gated stub announces it has entered its transcribe
    /// branch. A real child process has to spawn first, so this polls rather
    /// than checking once. Fails loudly instead of hanging the suite.
    async fn wait_for_stt_start(stub_dir: &Path) {
        let started = stub_dir.join("stt-started");
        let deadline = std::time::Instant::now() + Duration::from_secs(10);
        while !started.is_file() {
            assert!(
                std::time::Instant::now() < deadline,
                "the gated STT stub never reached its transcribe branch"
            );
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
    }

    /// Block until a detached retry task has moved the recording's meta into
    /// the state `done` accepts. The retry spawns a real stub process (a
    /// `.cmd` on Windows, which is slow to start), so a fixed sleep races it;
    /// poll instead, and fail loudly rather than hang the suite.
    async fn wait_for_meta(dir: &Path, done: impl Fn(&storage::RecordingMeta) -> bool) {
        let deadline = std::time::Instant::now() + Duration::from_secs(10);
        while !storage::read_meta(dir).is_ok_and(|m| done(&m)) {
            assert!(
                std::time::Instant::now() < deadline,
                "the detached retry never settled {}",
                dir.display()
            );
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
    }

    /// Let a gated stub finish, releasing whoever is parked in `run_transcribe`.
    fn release_stt(stub_dir: &Path) {
        std::fs::write(stub_dir.join("stt-release"), b"").unwrap();
    }

    /// Releases a gated stub on drop, so a panic between arming the gate and
    /// the normal `release_stt` call (e.g. a failed assertion on the racing
    /// task) doesn't leave the stubbed child process parked forever — it's
    /// spawned via `tokio::process::Command` without `kill_on_drop(true)`.
    struct SttGateGuard<'a> {
        stub_dir: &'a Path,
        armed: bool,
    }

    impl<'a> SttGateGuard<'a> {
        fn new(stub_dir: &'a Path) -> Self {
            Self {
                stub_dir,
                armed: true,
            }
        }

        fn release(mut self) {
            self.armed = false;
            release_stt(self.stub_dir);
        }
    }

    impl Drop for SttGateGuard<'_> {
        fn drop(&mut self) {
            if self.armed {
                release_stt(self.stub_dir);
            }
        }
    }

    /// Materializes a data-driven sidecar double for either host shell. Payloads
    /// live in files so JSON, Markdown, and shell metacharacters are never parsed
    /// as script source.
    fn write_stub(dir: &Path, behavior: StubBehavior) -> PathBuf {
        std::fs::write(dir.join("transcribe-stdout.txt"), &behavior.transcribe.stdout).unwrap();
        std::fs::write(dir.join("transcribe-stderr.txt"), &behavior.transcribe.stderr).unwrap();
        std::fs::write(dir.join("notes-stdout.txt"), &behavior.notes.stdout).unwrap();
        std::fs::write(dir.join("notes-stderr.txt"), &behavior.notes.stderr).unwrap();
        if let Some(replacement) = behavior.notes_transcript_replacement {
            std::fs::write(dir.join("notes-transcript.txt"), replacement).unwrap();
        }

        let transcribe_exit = i32::from(!behavior.transcribe.success);
        let notes_exit = i32::from(!behavior.notes.success);

        #[cfg(windows)]
        {
            let path = dir.join("stub-stt.cmd");
            let replacement = if dir.join("notes-transcript.txt").is_file() {
                "if exist \"%~dp0notes-transcript.txt\" type \"%~dp0notes-transcript.txt\" > \"%~3\"\r\n"
            } else {
                ""
            };
            let gate = if behavior.gate_transcribe {
                "echo.> \"%~dp0stt-started\"\r\n:oats_stt_gate\r\nif exist \"%~dp0stt-release\" goto oats_stt_go\r\nping -n 2 127.0.0.1 >nul\r\ngoto oats_stt_gate\r\n:oats_stt_go\r\n"
            } else {
                ""
            };
            let script = format!(
                "@echo off\r\nif \"%~1\"==\"notes\" (\r\n{replacement}type \"%~dp0notes-stdout.txt\"\r\ntype \"%~dp0notes-stderr.txt\" 1>&2\r\nexit /b {notes_exit}\r\n)\r\n{gate}type \"%~dp0transcribe-stdout.txt\"\r\ntype \"%~dp0transcribe-stderr.txt\" 1>&2\r\nexit /b {transcribe_exit}\r\n"
            );
            std::fs::write(&path, script).unwrap();
            path
        }

        #[cfg(unix)]
        {
            let path = dir.join("stub-stt.sh");
            let replacement = if dir.join("notes-transcript.txt").is_file() {
                "cat \"$dir/notes-transcript.txt\" > \"$3\"\n"
            } else {
                ""
            };
            let gate = if behavior.gate_transcribe {
                ": > \"$dir/stt-started\"\nwhile [ ! -f \"$dir/stt-release\" ]; do sleep 0.05; done\n"
            } else {
                ""
            };
            let script = format!(
                "#!/bin/sh\ndir=$(CDPATH= cd -- \"$(dirname -- \"$0\")\" && pwd)\nif [ \"$1\" = notes ]; then\n{replacement}cat \"$dir/notes-stdout.txt\"\ncat \"$dir/notes-stderr.txt\" >&2\nexit {notes_exit}\nfi\n{gate}cat \"$dir/transcribe-stdout.txt\"\ncat \"$dir/transcribe-stderr.txt\" >&2\nexit {transcribe_exit}\n"
            );
            std::fs::write(&path, script).unwrap();
            let mut perms = std::fs::metadata(&path).unwrap().permissions();
            perms.set_mode(0o755);
            std::fs::set_permissions(&path, perms).unwrap();
            path
        }
    }

    #[tokio::test]
    async fn run_notes_parses_title_and_notes_json() {
        let tmp = tempfile::tempdir().unwrap();
        let stub = write_stub(
            tmp.path(),
            StubBehavior::notes_only(StubOutcome::success(
                r###"{"title":"Budget Planning","notes":"## Summary body"}"###,
            )),
        );
        unsafe { std::env::set_var("ARISO_STT_BIN", &stub); }
        let transcript = tmp.path().join("transcript.md");
        std::fs::write(&transcript, b"hi").unwrap();
        let out = run_notes(&transcript, tmp.path()).await.unwrap();
        unsafe { std::env::remove_var("ARISO_STT_BIN"); }
        assert_eq!(out.title.as_deref(), Some("Budget Planning"));
        assert_eq!(out.notes, "## Summary body");
    }

    #[tokio::test]
    async fn run_notes_falls_back_to_raw_markdown() {
        let tmp = tempfile::tempdir().unwrap();
        let stub = write_stub(
            tmp.path(),
            StubBehavior::notes_only(StubOutcome::success("# Notes")),
        );
        unsafe { std::env::set_var("ARISO_STT_BIN", &stub); }
        let transcript = tmp.path().join("transcript.md");
        std::fs::write(&transcript, b"hi").unwrap();
        let out = run_notes(&transcript, tmp.path()).await.unwrap();
        unsafe { std::env::remove_var("ARISO_STT_BIN"); }
        assert_eq!(out.title, None);
        assert_eq!(out.notes, "# Notes");
    }

    #[tokio::test]
    async fn run_notes_blank_title_is_none() {
        let tmp = tempfile::tempdir().unwrap();
        let stub = write_stub(
            tmp.path(),
            StubBehavior::notes_only(StubOutcome::success(
                r###"{"title":"   ","notes":"## Summary"}"###,
            )),
        );
        unsafe { std::env::set_var("ARISO_STT_BIN", &stub); }
        let transcript = tmp.path().join("transcript.md");
        std::fs::write(&transcript, b"hi").unwrap();
        let out = run_notes(&transcript, tmp.path()).await.unwrap();
        unsafe { std::env::remove_var("ARISO_STT_BIN"); }
        assert_eq!(out.title, None);
        assert_eq!(out.notes, "## Summary");
    }

    #[tokio::test]
    async fn parses_stub_transcript_json() {
        let tmp = tempfile::tempdir().unwrap();
        let json = r#"{"language":"en","durationSeconds":12.0,"segments":[{"speaker":"model-speaker-0","text":"hi","start":0.0,"end":1.0}]}"#;
        let stub = write_stub(tmp.path(), StubBehavior::transcribe_success(json));
        unsafe { std::env::set_var("ARISO_STT_BIN", &stub); }

        let audio = tmp.path().join("a.mp3");
        std::fs::write(&audio, b"x").unwrap();
        let res = run_transcribe(&audio, tmp.path(), crate::speech_model::SpeechModelId::Parakeet).await.unwrap();

        unsafe { std::env::remove_var("ARISO_STT_BIN"); }
        assert_eq!(res.language, "en");
        assert_eq!(res.segments.len(), 1);
        assert_eq!(res.participants[0].label, "Speaker 1");
    }

    #[tokio::test]
    async fn surfaces_stub_failure() {
        let tmp = tempfile::tempdir().unwrap();
        let stub = write_stub(tmp.path(), StubBehavior::transcribe_failure("boom"));
        unsafe { std::env::set_var("ARISO_STT_BIN", &stub); }
        let audio = tmp.path().join("a.mp3");
        std::fs::write(&audio, b"x").unwrap();
        let err = run_transcribe(&audio, tmp.path(), crate::speech_model::SpeechModelId::Parakeet).await.unwrap_err();
        unsafe { std::env::remove_var("ARISO_STT_BIN"); }
        assert!(err.contains("boom"), "got: {err}");
    }

    use crate::storage::{read_meta, RecordingStatus};

    /// The model is read once per transcription: switching the selection
    /// while the sidecar runs must not stamp the recording with a model that
    /// never touched its audio.
    #[tokio::test(flavor = "multi_thread")]
    async fn the_stamped_model_is_the_one_that_transcribed() {
        use crate::speech_model::{selected, set_selected, SpeechModelId};
        let tmp = tempfile::tempdir().unwrap();
        unsafe { std::env::set_var("ARISO_ROOT", tmp.path()); }
        let gate = tmp.path().join("gate");
        std::fs::create_dir_all(&gate).unwrap();
        let gate_guard = SttGateGuard::new(&gate);
        let json = r#"{"language":"en","durationSeconds":1.0,"segments":[{"speaker":"model-speaker-0","text":"hi","start":0.0,"end":1.0}]}"#;
        let stub = write_stub(&gate, StubBehavior::transcribe_success(json).gating_transcribe());
        unsafe { std::env::set_var("ARISO_STT_BIN", &stub); }

        let previous = selected();
        set_selected(SpeechModelId::Qwen3Asr);
        let root = tmp.path().to_path_buf();
        let finalize = tokio::spawn(async move {
            finalize_core(&root, b"audio".to_vec(), "T".into(), "2026-06-02T14:30:05.000Z".into(), 1).await
        });
        wait_for_stt_start(&gate).await;
        set_selected(SpeechModelId::Parakeet);
        gate_guard.release();

        let result = tokio::time::timeout(Duration::from_secs(10), finalize)
            .await
            .expect("finalize did not complete")
            .expect("finalize task panicked");
        set_selected(previous);
        let (res, notes) = result.unwrap();
        notes.await.unwrap();
        unsafe { std::env::remove_var("ARISO_STT_BIN"); }
        unsafe { std::env::remove_var("ARISO_ROOT"); }

        let meta = read_meta(&crate::storage::recordings_dir(tmp.path()).join(&res.id)).unwrap();
        assert_eq!(
            meta.model_version,
            Some(crate::model_manager::speech_model_version(SpeechModelId::Qwen3Asr))
        );
    }

    /// Issue #521: the recorder pill must be able to close — and the user
    /// must be able to start the next recording — without waiting for a long
    /// meeting's STT pass. `finalize_core` must return as soon as the audio
    /// and an initial `Transcribing` `meta.json` are durably persisted; the
    /// gated stub proves the transcription itself hasn't even started yet
    /// when that happens.
    #[tokio::test(flavor = "multi_thread")]
    async fn fresh_finalize_returns_before_transcription_completes() {
        let tmp = tempfile::tempdir().unwrap();
        unsafe { std::env::set_var("ARISO_ROOT", tmp.path()); }
        let root = tmp.path().to_path_buf();
        let json = r#"{"language":"en","durationSeconds":1.0,"segments":[{"speaker":"model-speaker-0","text":"hi","start":0.0,"end":1.0}]}"#;
        let stub = write_stub(tmp.path(), StubBehavior::transcribe_success(json).gating_transcribe());
        unsafe { std::env::set_var("ARISO_STT_BIN", &stub); }
        let gate_guard = SttGateGuard::new(tmp.path());

        let (res, handle) = tokio::time::timeout(
            Duration::from_secs(5),
            finalize_core(&root, b"audio".to_vec(), "T".into(), "2026-06-02T14:30:05.000Z".into(), 1),
        )
        .await
        .expect("finalize_core must return before the gated transcription is released")
        .unwrap();

        assert_eq!(res.status, RecordingStatus::Transcribing);
        let dir = storage::recordings_dir(&root).join(&res.id);
        assert_eq!(read_meta(&dir).unwrap().status, RecordingStatus::Transcribing);

        gate_guard.release();
        handle.await.unwrap();
        unsafe { std::env::remove_var("ARISO_STT_BIN"); }

        assert_eq!(read_meta(&dir).unwrap().status, RecordingStatus::Done);
        unsafe { std::env::remove_var("ARISO_ROOT"); }
    }

    /// Issue #521, append path: the same fast-return requirement as
    /// `fresh_finalize_returns_before_transcription_completes`, but for a
    /// clip landing within the auto-append window. The target's STT pass
    /// (gated here) must not block `finalize_core`'s return for the second
    /// clip.
    #[tokio::test(flavor = "multi_thread")]
    async fn append_finalize_returns_before_clip_transcription_completes() {
        let tmp = tempfile::tempdir().unwrap();
        unsafe { std::env::set_var("ARISO_ROOT", tmp.path()); }
        let root = tmp.path().to_path_buf();
        let stub = clip_stub(tmp.path());
        unsafe { std::env::set_var("ARISO_STT_BIN", &stub); }

        let (r1, h1) = finalize_core(
            &root, b"aaa".to_vec(), "T".into(), "2026-06-02T10:00:00.000Z".into(), 30,
        ).await.unwrap();
        h1.await.unwrap();
        unsafe { std::env::remove_var("ARISO_STT_BIN"); }

        let json = r#"{"language":"en","durationSeconds":3.0,"segments":[{"speaker":"model-speaker-0","text":"clip","start":0.0,"end":3.0}]}"#;
        let gated_stub = write_stub(tmp.path(), StubBehavior::transcribe_success(json).gating_transcribe());
        unsafe { std::env::set_var("ARISO_STT_BIN", &gated_stub); }
        let gate_guard = SttGateGuard::new(tmp.path());

        let (r2, handle) = tokio::time::timeout(
            Duration::from_secs(5),
            finalize_core(&root, b"bbb".to_vec(), "T2".into(), "2026-06-02T10:01:00.000Z".into(), 15),
        )
        .await
        .expect("appending finalize_core must return before the gated clip transcription is released")
        .unwrap();

        assert_eq!(r2.id, r1.id, "still the same target");
        assert_eq!(r2.status, RecordingStatus::Transcribing);

        gate_guard.release();
        handle.await.unwrap();
        unsafe { std::env::remove_var("ARISO_STT_BIN"); }

        let meta = read_meta(&storage::recordings_dir(&root).join(&r1.id)).unwrap();
        assert_eq!(meta.status, RecordingStatus::Done);
        unsafe { std::env::remove_var("ARISO_ROOT"); }
    }

    /// Sets up the chained-append case from #521: recording A is `Done`, clip B
    /// has auto-appended into it and B's clip transcription is parked on the
    /// STT gate. During that window A still reads `Done` on disk (the flip to
    /// `Transcribing` only happens once B's STT succeeds) while B's background
    /// task holds A's recording lock.
    async fn park_an_append_into<'a>(root: &'a Path) -> (String, JoinHandle<()>, SttGateGuard<'a>) {
        let stub = clip_stub(root);
        unsafe { std::env::set_var("ARISO_STT_BIN", &stub); }
        let (a, h1) = finalize_core(
            root, b"aaa".to_vec(), "A".into(), "2026-06-02T10:00:00.000Z".into(), 30,
        ).await.unwrap();
        h1.await.unwrap();
        let json = r#"{"language":"en","durationSeconds":3.0,"segments":[{"speaker":"model-speaker-0","text":"clip","start":0.0,"end":3.0}]}"#;
        let gated = write_stub(root, StubBehavior::transcribe_success(json).gating_transcribe());
        unsafe { std::env::set_var("ARISO_STT_BIN", &gated); }
        let gate = SttGateGuard::new(root);
        let (b, hb) = finalize_core(
            root, b"bbb".to_vec(), "B".into(), "2026-06-02T10:01:00.000Z".into(), 15,
        ).await.unwrap();
        assert_eq!(b.id, a.id, "B auto-appends into A");
        wait_for_stt_start(root).await;
        (a.id, hb, gate)
    }

    /// Issue #521, chained appends: a third clip C landing in A's append window
    /// while B's append into A is still transcribing must not wait on A's lock
    /// (that would keep the recorder pill up and block the next recording
    /// again). Start-time resolve and finalize must agree that C is a fresh
    /// recording.
    #[tokio::test(flavor = "multi_thread")]
    async fn auto_append_skips_a_target_whose_append_is_still_transcribing() {
        let tmp = tempfile::tempdir().unwrap();
        unsafe { std::env::set_var("ARISO_ROOT", tmp.path()); }
        let root = tmp.path().to_path_buf();
        let (a_id, hb, gate) = park_an_append_into(&root).await;

        let c_start = "2026-06-02T10:02:00.000Z";
        let c_id = storage::sanitize_iso_to_id(c_start);
        assert_eq!(
            storage::resolve_local_recording_id(&root, c_start).unwrap(),
            c_id,
            "start-time resolve must not dock C to A while B's append is in flight"
        );
        let (c, hc) = tokio::time::timeout(
            Duration::from_secs(5),
            finalize_core(&root, b"ccc".to_vec(), "C".into(), c_start.into(), 15),
        )
        .await
        .expect("C's finalize must not wait on B's in-flight append into A")
        .unwrap();
        assert_eq!(c.id, c_id, "C finalizes into the id it resolved at start");

        gate.release();
        hb.await.unwrap();
        hc.await.unwrap();
        unsafe { std::env::remove_var("ARISO_STT_BIN"); }
        let rec = storage::recordings_dir(&root);
        assert_eq!(read_meta(&rec.join(&a_id)).unwrap().status, RecordingStatus::Done);
        assert_eq!(read_meta(&rec.join(&c_id)).unwrap().status, RecordingStatus::Done);
        // Once B's append has committed, A is no longer marked in flight.
        assert!(!storage::append_in_flight(&a_id));
        unsafe { std::env::remove_var("ARISO_ROOT"); }
    }

    /// An explicit "continue this meeting" (`append_to`) into a target whose
    /// previous append is still transcribing takes the existing fall-back-to-
    /// fresh path instead of blocking finalize on that append's lock.
    #[tokio::test(flavor = "multi_thread")]
    async fn explicit_append_to_a_target_mid_append_falls_back_without_blocking() {
        let tmp = tempfile::tempdir().unwrap();
        unsafe { std::env::set_var("ARISO_ROOT", tmp.path()); }
        let root = tmp.path().to_path_buf();
        let (a_id, hb, gate) = park_an_append_into(&root).await;

        let c_start = "2026-06-02T10:30:00.000Z";
        let (c, hc) = tokio::time::timeout(
            Duration::from_secs(5),
            finalize_core_with_target(
                &root, b"ccc".to_vec(), "C".into(), c_start.into(), 15, Some(a_id.clone()), false,
            ),
        )
        .await
        .expect("an explicit append must not wait on the target's in-flight append")
        .unwrap();
        assert_eq!(c.id, storage::sanitize_iso_to_id(c_start), "fell back to a fresh recording");

        gate.release();
        hb.await.unwrap();
        hc.await.unwrap();
        unsafe { std::env::remove_var("ARISO_STT_BIN"); }
        assert_eq!(read_meta(&storage::recordings_dir(&root).join(&a_id)).unwrap().status, RecordingStatus::Done);
        // The in-flight marker is gone once B committed: A is appendable again.
        assert!(!storage::append_in_flight(&a_id));
        unsafe { std::env::remove_var("ARISO_ROOT"); }
    }

    /// Issue #521, the end-to-end regression: a *second, unrelated* recording
    /// must not be blocked by a *first* recording's background transcription
    /// still being gated. `fresh_finalize_returns_before_transcription_completes`
    /// proves one `finalize_core` call returns early; this proves that early
    /// return actually unblocks the next call across recordings — the
    /// behavior the issue is about.
    #[tokio::test(flavor = "multi_thread")]
    async fn starting_a_new_recording_is_not_blocked_by_a_prior_ones_background_transcription() {
        let tmp = tempfile::tempdir().unwrap();
        unsafe { std::env::set_var("ARISO_ROOT", tmp.path()); }
        let root = tmp.path().to_path_buf();
        let json = r#"{"language":"en","durationSeconds":1.0,"segments":[{"speaker":"model-speaker-0","text":"hi","start":0.0,"end":1.0}]}"#;
        let stub = write_stub(tmp.path(), StubBehavior::transcribe_success(json).gating_transcribe());
        unsafe { std::env::set_var("ARISO_STT_BIN", &stub); }
        let gate_guard = SttGateGuard::new(tmp.path());

        // "Previous meeting": returns fast, but its background transcription is
        // now parked on the gate — simulating a long on-device STT pass still in
        // flight.
        let (first, first_handle) = finalize_core(
            &root, b"first".to_vec(), "First".into(), "2026-06-02T10:00:00.000Z".into(), 600,
        ).await.unwrap();
        assert_eq!(first.status, RecordingStatus::Transcribing);
        wait_for_stt_start(tmp.path()).await;

        // "Next meeting": started well outside the 5-minute append window, so it
        // is a brand-new recording — and must not wait on the first one's
        // still-gated transcription at all.
        let (second, second_handle) = tokio::time::timeout(
            Duration::from_secs(5),
            finalize_core(&root, b"second".to_vec(), "Second".into(), "2026-06-02T11:00:00.000Z".into(), 10),
        )
        .await
        .expect("starting the next recording must not wait on the first one's transcription")
        .unwrap();
        assert_ne!(second.id, first.id);
        assert_eq!(second.status, RecordingStatus::Transcribing);

        gate_guard.release();
        first_handle.await.unwrap();
        second_handle.await.unwrap();
        unsafe { std::env::remove_var("ARISO_STT_BIN"); }

        assert_eq!(read_meta(&storage::recordings_dir(&root).join(&first.id)).unwrap().status, RecordingStatus::Done);
        assert_eq!(read_meta(&storage::recordings_dir(&root).join(&second.id)).unwrap().status, RecordingStatus::Done);
        unsafe { std::env::remove_var("ARISO_ROOT"); }
    }

    #[tokio::test]
    async fn finalize_writes_transcript_and_marks_done() {
        let tmp = tempfile::tempdir().unwrap();
        let json = r#"{"language":"en","durationSeconds":12.0,"segments":[{"speaker":"model-speaker-0","text":"hi","start":0.0,"end":1.0}]}"#;
        let stub = write_stub(tmp.path(), StubBehavior::transcribe_success(json));
        unsafe { std::env::set_var("ARISO_STT_BIN", &stub); }
        // Vault resolves via ARISO_ROOT; point it at the same tempdir as `root`
        // so audio writes stay inside this test's sandbox.
        unsafe { std::env::set_var("ARISO_ROOT", tmp.path()); }

        let (res, notes_handle) = finalize_core(
            tmp.path(), b"audio".to_vec(),
            "My Title".into(), "2026-06-02T14:30:05.000Z".into(), 12,
        ).await.unwrap();
        // Drain the notes task before clearing ARISO_STT_BIN, otherwise the
        // detached task would race the env-var teardown.
        notes_handle.await.unwrap();
        unsafe { std::env::remove_var("ARISO_STT_BIN"); }

        assert_eq!(res.status, RecordingStatus::Transcribing);
        assert_eq!(res.id, "2026-06-02T14-30-05Z");
        let dir = crate::storage::recordings_dir(tmp.path()).join(&res.id);
        let meta = read_meta(&dir).unwrap();
        assert_eq!(
            crate::vault::read_audio(meta.audio_file.as_ref().unwrap()).unwrap(),
            b"audio",
            "audio must live in the vault attachment"
        );
        assert!(!dir.join("recording.mp3").exists(), "no ~/.ariso audio copy");
        assert!(dir.join("transcript.md").exists());
        assert_eq!(meta.status, RecordingStatus::Done);
        unsafe { std::env::remove_var("ARISO_ROOT"); }
    }

    #[tokio::test]
    async fn finalize_writes_segments_json() {
        let tmp = tempfile::tempdir().unwrap();
        let json = r#"{"language":"en","durationSeconds":1.0,"segments":[{"speaker":"model-speaker-0","text":"hi","start":0.0,"end":1.0}]}"#;
        let stub = write_stub(tmp.path(), StubBehavior::transcribe_success(json));
        unsafe { std::env::set_var("ARISO_STT_BIN", &stub); }
        unsafe { std::env::set_var("ARISO_ROOT", tmp.path()); }

        let (res, notes_handle) = finalize_core(
            tmp.path(), b"audio".to_vec(),
            "T".into(), "2026-06-02T14:30:05.000Z".into(), 12,
        ).await.unwrap();
        notes_handle.await.unwrap();
        unsafe { std::env::remove_var("ARISO_STT_BIN"); }
        unsafe { std::env::remove_var("ARISO_ROOT"); }

        let dir = crate::storage::recordings_dir(tmp.path()).join(&res.id);
        let seg = crate::storage::read_segments(&dir).unwrap().expect("segments.json written");
        assert_eq!(seg.segments.len(), 1);
        assert_eq!(seg.participants[0].label, "Speaker 1");
    }

    #[tokio::test]
    async fn finalize_clears_notes_in_progress_when_notes_finish() {
        let tmp = tempfile::tempdir().unwrap();
        let json = r#"{"language":"en","durationSeconds":1.0,"segments":[{"speaker":"model-speaker-0","text":"hi","start":0.0,"end":1.0}]}"#;
        let stub = write_stub(tmp.path(), StubBehavior::transcribe_success(json));
        unsafe { std::env::set_var("ARISO_STT_BIN", &stub); }
        unsafe { std::env::set_var("ARISO_ROOT", tmp.path()); }

        let (res, notes_handle) = finalize_core(
            tmp.path(), b"audio".to_vec(),
            "T".into(), "2026-06-02T14:30:05.000Z".into(), 12,
        ).await.unwrap();
        let dir = crate::storage::recordings_dir(tmp.path()).join(&res.id);
        // Set before the detached task is spawned, so the status is honest from
        // the instant the recording flips to Done.
        notes_handle.await.unwrap();
        unsafe { std::env::remove_var("ARISO_STT_BIN"); }
        unsafe { std::env::remove_var("ARISO_ROOT"); }

        assert!(!read_meta(&dir).unwrap().notes_in_progress);
    }

    #[tokio::test]
    async fn failed_notes_also_clear_notes_in_progress() {
        let tmp = tempfile::tempdir().unwrap();
        let json = r#"{"language":"en","durationSeconds":1.0,"segments":[{"speaker":"model-speaker-0","text":"hi","start":0.0,"end":1.0}]}"#;
        let stub = write_stub(
            tmp.path(),
            StubBehavior::transcribe_success(json).with_notes(StubOutcome::failure("boom")),
        );
        unsafe { std::env::set_var("ARISO_STT_BIN", &stub); }
        unsafe { std::env::set_var("ARISO_ROOT", tmp.path()); }

        let (res, notes_handle) = finalize_core(
            tmp.path(), b"audio".to_vec(),
            "T".into(), "2026-06-02T14:30:05.000Z".into(), 12,
        ).await.unwrap();
        notes_handle.await.unwrap();
        unsafe { std::env::remove_var("ARISO_STT_BIN"); }
        unsafe { std::env::remove_var("ARISO_ROOT"); }

        let meta = read_meta(&crate::storage::recordings_dir(tmp.path()).join(&res.id)).unwrap();
        assert!(!meta.notes_in_progress);
        assert!(meta.notes_error.is_some());
    }

    /// Issue #355: a local recording gets a `meta.json` stub at capture start,
    /// so the user can rename it while it is still recording. Finalize must
    /// treat that rename as intentional instead of stamping the frontend's
    /// timestamp default back over it.
    #[tokio::test]
    async fn finalize_keeps_a_title_the_user_set_during_recording() {
        let tmp = tempfile::tempdir().unwrap();
        let json = r#"{"language":"en","durationSeconds":1.0,"segments":[{"speaker":"model-speaker-0","text":"hi","start":0.0,"end":1.0}]}"#;
        let stub = write_stub(tmp.path(), StubBehavior::transcribe_success(json));
        unsafe { std::env::set_var("ARISO_STT_BIN", &stub); }
        unsafe { std::env::set_var("ARISO_ROOT", tmp.path()); }

        // Stand in for `local_begin_recording` + a mid-recording rename.
        let id = "2026-06-02T14-30-05Z";
        let dir = storage::create_recording_dir(tmp.path(), id).unwrap();
        storage::write_meta(&dir, &RecordingMeta {
            id: id.into(),
            title: "Budget sync".into(),
            created_at: "2026-06-02T14:30:05.000Z".into(),
            duration_seconds: 0,
            status: RecordingStatus::Recording,
            language: None,
            participants: vec![],
            model_version: None,
            error: None,
            notes_error: None,
            last_clip_end_at: None,
            audio_file: None,
            notes_written: None,
            notes_in_progress: false,
            title_is_default: false,
            preview: None,
        notes_model: None,
        }).unwrap();

        let (res, notes_handle) = finalize_core(
            tmp.path(), b"audio".to_vec(),
            "Tue Jun 2 @ 2:30PM".into(), "2026-06-02T14:30:05.000Z".into(), 12,
        ).await.unwrap();
        notes_handle.await.unwrap();
        unsafe { std::env::remove_var("ARISO_STT_BIN"); }

        assert_eq!(res.title, "Budget sync");
        let meta = read_meta(&dir).unwrap();
        assert_eq!(meta.title, "Budget sync");
        // A user rename is permanent: notes generation must not auto-retitle it.
        assert!(!meta.title_is_default);
        // The vault attachment is named from the effective (renamed) title.
        assert!(
            meta.audio_file.as_deref().unwrap().contains("Budget sync"),
            "got: {:?}",
            meta.audio_file
        );
        unsafe { std::env::remove_var("ARISO_ROOT"); }
    }

    /// Where the two stub-related rules meet: a recording the user renamed
    /// mid-capture that also already carries an `audio_file` from an earlier
    /// finalize attempt. The rename must still win the title, and the existing
    /// attachment must be reused verbatim rather than re-derived from the new
    /// title — otherwise the retry orphans the old file and repoints an
    /// existing note's embed at a duplicate.
    #[tokio::test]
    async fn finalize_keeps_a_renamed_stubs_existing_attachment() {
        let tmp = tempfile::tempdir().unwrap();
        let json = r#"{"language":"en","durationSeconds":1.0,"segments":[{"speaker":"model-speaker-0","text":"hi","start":0.0,"end":1.0}]}"#;
        let stub = write_stub(tmp.path(), StubBehavior::transcribe_success(json));
        unsafe { std::env::set_var("ARISO_STT_BIN", &stub); }
        unsafe { std::env::set_var("ARISO_ROOT", tmp.path()); }

        // The first attempt wrote the attachment under the then-default title;
        // the user renamed the recording afterwards, while it was still
        // capturing, so the two names disagree.
        let prior_audio = "2026-06-02 Tue Jun 2 @ 2-30PM.mp3";
        let id = "2026-06-02T14-30-05Z";
        let dir = storage::create_recording_dir(tmp.path(), id).unwrap();
        storage::write_meta(&dir, &RecordingMeta {
            id: id.into(),
            title: "Budget sync".into(),
            created_at: "2026-06-02T14:30:05.000Z".into(),
            duration_seconds: 0,
            status: RecordingStatus::Recording,
            language: None,
            participants: vec![],
            model_version: None,
            error: None,
            notes_error: None,
            last_clip_end_at: None,
            audio_file: Some(prior_audio.into()),
            notes_written: None,
            notes_in_progress: false,
            title_is_default: false,
            preview: None,
        notes_model: None,
        }).unwrap();

        let (res, notes_handle) = finalize_core(
            tmp.path(), b"audio".to_vec(),
            "Tue Jun 2 @ 2:30PM".into(), "2026-06-02T14:30:05.000Z".into(), 12,
        ).await.unwrap();
        notes_handle.await.unwrap();
        unsafe { std::env::remove_var("ARISO_STT_BIN"); }

        assert_eq!(res.title, "Budget sync");
        let meta = read_meta(&dir).unwrap();
        assert_eq!(meta.title, "Budget sync");
        assert!(!meta.title_is_default);
        assert_eq!(meta.audio_file.as_deref(), Some(prior_audio));
        assert_eq!(crate::vault::read_audio(prior_audio).unwrap(), b"audio");
        unsafe { std::env::remove_var("ARISO_ROOT"); }
    }

    /// The untouched stub still yields the frontend's default title, and stays
    /// auto-retitleable by notes generation.
    #[tokio::test]
    async fn finalize_uses_the_supplied_title_when_the_stub_was_never_renamed() {
        let tmp = tempfile::tempdir().unwrap();
        let json = r#"{"language":"en","durationSeconds":1.0,"segments":[{"speaker":"model-speaker-0","text":"hi","start":0.0,"end":1.0}]}"#;
        let stub = write_stub(tmp.path(), StubBehavior::transcribe_success(json));
        unsafe { std::env::set_var("ARISO_STT_BIN", &stub); }
        unsafe { std::env::set_var("ARISO_ROOT", tmp.path()); }

        let id = "2026-06-02T14-30-05Z";
        let dir = storage::create_recording_dir(tmp.path(), id).unwrap();
        storage::write_meta(&dir, &RecordingMeta {
            id: id.into(),
            title: "Tue Jun 2 @ 2:30PM".into(),
            created_at: "2026-06-02T14:30:05.000Z".into(),
            duration_seconds: 0,
            status: RecordingStatus::Recording,
            language: None,
            participants: vec![],
            model_version: None,
            error: None,
            notes_error: None,
            last_clip_end_at: None,
            audio_file: None,
            notes_written: None,
            notes_in_progress: false,
            title_is_default: true,
            preview: None,
        notes_model: None,
        }).unwrap();

        let (res, notes_handle) = finalize_core(
            tmp.path(), b"audio".to_vec(),
            "Tue Jun 2 @ 2:30PM".into(), "2026-06-02T14:30:05.000Z".into(), 12,
        ).await.unwrap();
        notes_handle.await.unwrap();
        unsafe { std::env::remove_var("ARISO_STT_BIN"); }
        unsafe { std::env::remove_var("ARISO_ROOT"); }

        assert_eq!(res.status, RecordingStatus::Transcribing);
        // The stub notes payload is raw markdown with no title, so the default
        // survives; what matters is that it stayed flagged as a default.
        let meta = read_meta(&dir).unwrap();
        assert!(meta.title_is_default);
    }

    #[tokio::test]
    async fn finalize_marks_pending_models_when_stt_is_not_ready() {
        let tmp = tempfile::tempdir().unwrap();
        let stub = write_stub(tmp.path(), StubBehavior::transcribe_failure("boom"));
        unsafe { std::env::set_var("ARISO_STT_BIN", &stub); }
        unsafe { std::env::set_var("ARISO_ROOT", tmp.path()); }
        // Deliberately no STT manifest written: models are "not ready".

        let (res, notes_handle) = finalize_core(
            tmp.path(), b"audio".to_vec(),
            "T".into(), "2026-06-02T14:30:05Z".into(), 5,
        ).await.unwrap();
        notes_handle.await.unwrap();
        unsafe { std::env::remove_var("ARISO_STT_BIN"); }

        assert_eq!(res.status, RecordingStatus::Transcribing);
        let dir = crate::storage::recordings_dir(tmp.path()).join(&res.id);
        let meta = read_meta(&dir).unwrap();
        assert_eq!(meta.status, RecordingStatus::PendingModels);
        assert!(!dir.join("transcript.md").exists(), "no transcript when STT never ran");
        assert_eq!(
            crate::vault::read_audio(meta.audio_file.as_ref().unwrap()).unwrap(),
            b"audio",
            "audio must still be saved"
        );
        unsafe { std::env::remove_var("ARISO_ROOT"); }
    }

    #[tokio::test]
    async fn finalize_marks_failed_but_keeps_audio_on_stt_error() {
        let tmp = tempfile::tempdir().unwrap();
        let stub = write_stub(tmp.path(), StubBehavior::transcribe_failure("boom"));
        unsafe { std::env::set_var("ARISO_STT_BIN", &stub); }
        unsafe { std::env::set_var("ARISO_ROOT", tmp.path()); }
        crate::model_manager::mark_stt_ready_for_test(tmp.path());

        let (res, handle) = finalize_core(
            tmp.path(), b"audio".to_vec(),
            "T".into(), "2026-06-02T14:30:05Z".into(), 5,
        ).await.unwrap();
        assert_eq!(res.status, RecordingStatus::Transcribing);
        handle.await.unwrap();
        unsafe { std::env::remove_var("ARISO_STT_BIN"); }

        let dir = crate::storage::recordings_dir(tmp.path()).join("2026-06-02T14-30-05Z");
        // STT fails *after* the vault write, so the attachment is retained even
        // though no ~/.ariso copy exists.
        let meta = read_meta(&dir).unwrap();
        assert_eq!(
            crate::vault::read_audio(meta.audio_file.as_ref().unwrap()).unwrap(),
            b"audio",
            "audio must be retained in the vault"
        );
        assert!(!dir.join("recording.mp3").exists());
        assert_eq!(meta.status, RecordingStatus::Failed);
        assert!(meta.error.is_some());
        assert!(meta.error.as_deref().unwrap_or("").contains("boom"));
        unsafe { std::env::remove_var("ARISO_ROOT"); }
    }

    #[tokio::test]
    async fn finalize_writes_vault_note_when_notes_succeed() {
        let tmp = tempfile::tempdir().unwrap();
        let json = r#"{"language":"en","durationSeconds":12.0,"segments":[{"speaker":"model-speaker-0","text":"hi","start":0.0,"end":1.0}]}"#;
        let stub = write_stub(
            tmp.path(),
            StubBehavior::transcribe_success(json)
                .with_notes(StubOutcome::success("# Notes\n- did a thing")),
        );
        unsafe { std::env::set_var("ARISO_STT_BIN", &stub); }
        unsafe { std::env::set_var("ARISO_ROOT", tmp.path()); }

        let (res, notes_handle) = finalize_core(
            tmp.path(), b"audio".to_vec(),
            "T".into(), "2026-06-02T14:30:05Z".into(), 12,
        ).await.unwrap();
        notes_handle.await.unwrap();
        unsafe { std::env::remove_var("ARISO_STT_BIN"); }

        assert_eq!(res.status, RecordingStatus::Transcribing);
        let dir = crate::storage::recordings_dir(tmp.path()).join(&res.id);
        // Note lands in the vault (resolvable by oats_id), not ~/.ariso.
        let notes = crate::vault::read_note(&res.id).unwrap();
        assert!(notes.as_deref().unwrap_or("").contains("# Notes"), "got: {notes:?}");
        assert!(!dir.join("ari-note.md").exists());
        let meta = crate::storage::read_meta(&dir).unwrap();
        assert!(meta.notes_error.is_none());
        assert!(meta.notes_written.is_some());
        unsafe { std::env::remove_var("ARISO_ROOT"); }
    }

    #[tokio::test]
    async fn finalize_writes_vault_note_not_ari_note_md() {
        let tmp = tempfile::tempdir().unwrap();
        let json = r#"{"language":"en","durationSeconds":12.0,"segments":[{"speaker":"model-speaker-0","text":"hi","start":0.0,"end":1.0}]}"#;
        let stub = write_stub(
            tmp.path(),
            StubBehavior::transcribe_success(json)
                .with_notes(StubOutcome::success("# Vault note")),
        );
        unsafe { std::env::set_var("ARISO_STT_BIN", &stub); }
        unsafe { std::env::set_var("ARISO_ROOT", tmp.path()); }

        let (res, notes_handle) = finalize_core(
            tmp.path(), b"audio".to_vec(),
            "T".into(), "2026-06-02T10:00:00Z".into(), 1,
        ).await.unwrap();
        notes_handle.await.unwrap();
        unsafe { std::env::remove_var("ARISO_STT_BIN"); }

        // Note is in the vault, resolvable by oats_id; NOT in ~/.ariso.
        let id = storage::sanitize_iso_to_id("2026-06-02T10:00:00Z");
        assert_eq!(crate::vault::read_note(&id).unwrap().as_deref(), Some("# Vault note"));
        let dir = storage::recordings_dir(tmp.path()).join(&id);
        assert!(!dir.join("ari-note.md").exists());
        // notes_written stamped.
        assert!(storage::read_meta(&dir).unwrap().notes_written.is_some());
        assert_eq!(res.id, id);
        unsafe { std::env::remove_var("ARISO_ROOT"); }
    }

    #[tokio::test]
    async fn finalize_stays_done_when_notes_fail() {
        let tmp = tempfile::tempdir().unwrap();
        let json = r#"{"language":"en","durationSeconds":12.0,"segments":[{"speaker":"model-speaker-0","text":"hi","start":0.0,"end":1.0}]}"#;
        let stub = write_stub(
            tmp.path(),
            StubBehavior::transcribe_success(json)
                .with_notes(StubOutcome::failure("notes boom")),
        );
        unsafe { std::env::set_var("ARISO_STT_BIN", &stub); }
        unsafe { std::env::set_var("ARISO_ROOT", tmp.path()); }

        let (res, notes_handle) = finalize_core(
            tmp.path(), b"audio".to_vec(),
            "T".into(), "2026-06-02T14:30:05Z".into(), 12,
        ).await.unwrap();
        notes_handle.await.unwrap();
        unsafe { std::env::remove_var("ARISO_STT_BIN"); }

        assert_eq!(res.status, RecordingStatus::Transcribing);
        let dir = crate::storage::recordings_dir(tmp.path()).join(&res.id);
        assert!(dir.join("transcript.md").exists());
        assert!(!dir.join("ari-note.md").exists());
        assert!(crate::vault::read_note(&res.id).unwrap().is_none(), "no vault note on notes failure");
        let meta = crate::storage::read_meta(&dir).unwrap();
        assert_eq!(meta.status, RecordingStatus::Done);
        assert!(meta.notes_error.is_some());
        unsafe { std::env::remove_var("ARISO_ROOT"); }
    }

    #[tokio::test]
    async fn process_notes_reports_pending_model_when_llm_is_not_ready() {
        let tmp = tempfile::tempdir().unwrap();
        let json = r#"{"language":"en","durationSeconds":1.0,"segments":[{"speaker":"model-speaker-0","text":"hi","start":0.0,"end":1.0}]}"#;
        let stub = write_stub(
            tmp.path(),
            StubBehavior::transcribe_success(json).with_notes(StubOutcome::failure("boom")),
        );
        unsafe { std::env::set_var("ARISO_STT_BIN", &stub); }
        unsafe { std::env::set_var("ARISO_ROOT", tmp.path()); }
        crate::model_manager::mark_stt_ready_for_test(tmp.path());
        // Deliberately no LLM marker: the notes model is "not ready".

        let (res, notes_handle) = finalize_core(
            tmp.path(), b"audio".to_vec(),
            "T".into(), "2026-06-02T14:30:05.000Z".into(), 12,
        ).await.unwrap();
        notes_handle.await.unwrap();
        unsafe { std::env::remove_var("ARISO_STT_BIN"); }

        assert_eq!(res.status, RecordingStatus::Transcribing, "transcript still generates");
        let meta = read_meta(&crate::storage::recordings_dir(tmp.path()).join(&res.id)).unwrap();
        assert_eq!(meta.notes_error.as_deref(), Some(crate::storage::MODELS_NOT_READY_NOTES_ERROR));
        assert!(!meta.notes_in_progress);
        unsafe { std::env::remove_var("ARISO_ROOT"); }
    }

    /// A remote notes model can't be blocked on the on-device download, so its
    /// failure must survive as a real (retryable) failure even when the local
    /// LLM happens to be absent — otherwise the user sees "waiting for
    /// on-device models…" with no Retry for something no download can fix.
    #[tokio::test]
    async fn process_notes_keeps_remote_failure_when_only_the_local_model_is_missing() {
        let tmp = tempfile::tempdir().unwrap();
        let json = r#"{"language":"en","durationSeconds":1.0,"segments":[{"speaker":"model-speaker-0","text":"hi","start":0.0,"end":1.0}]}"#;
        let stub = write_stub(tmp.path(), StubBehavior::transcribe_success(json));
        unsafe { std::env::set_var("ARISO_STT_BIN", &stub); }
        unsafe { std::env::set_var("ARISO_ROOT", tmp.path()); }
        crate::model_manager::mark_stt_ready_for_test(tmp.path());
        // Deliberately no LLM marker: the on-device notes model is absent.
        // The remote run then fails on its own terms — no key is stood in, so
        // `generate_notes` errors before any network call.
        crate::notes_model::set_selected(crate::notes_model::NotesModelId::Remote {
            provider: crate::credentials::RemoteProvider::Gemini,
            id: "gemini-3.7-flash".into(),
        });

        let (res, notes_handle) = finalize_core(
            tmp.path(), b"audio".to_vec(),
            "T".into(), "2026-06-02T14:30:05.000Z".into(), 12,
        ).await.unwrap();
        notes_handle.await.unwrap();
        unsafe { std::env::remove_var("ARISO_STT_BIN"); }
        crate::notes_model::set_selected(crate::notes_model::default_model());

        let meta = read_meta(&crate::storage::recordings_dir(tmp.path()).join(&res.id)).unwrap();
        assert_ne!(
            meta.notes_error.as_deref(),
            Some(crate::storage::MODELS_NOT_READY_NOTES_ERROR),
            "a remote model's failure is not pending on the on-device download"
        );
        assert_eq!(
            crate::storage::derive_notes_status(false, meta.notes_error.as_deref(), false),
            crate::storage::NotesStatus::Failed,
            "the user must still be offered a Retry"
        );
        unsafe { std::env::remove_var("ARISO_ROOT"); }
    }

    #[tokio::test]
    async fn generate_notes_fails_fast_when_no_custom_endpoint_is_configured() {
        // STT must actually succeed for notes generation to run at all, so
        // (unlike a literal `/bin/false`) this uses the same working stub +
        // ARISO_ROOT + mark_stt_ready_for_test combination the Remote-arm
        // test above uses, isolating this test from whatever STT models (if
        // any) happen to be installed on the machine running the suite.
        let tmp = tempfile::tempdir().unwrap();
        let json = r#"{"language":"en","durationSeconds":1.0,"segments":[{"speaker":"model-speaker-0","text":"hi","start":0.0,"end":1.0}]}"#;
        let stub = write_stub(tmp.path(), StubBehavior::transcribe_success(json));
        unsafe { std::env::set_var("ARISO_STT_BIN", &stub); }
        unsafe { std::env::set_var("ARISO_ROOT", tmp.path()); }
        crate::model_manager::mark_stt_ready_for_test(tmp.path());
        crate::notes_model::set_selected(crate::notes_model::NotesModelId::Custom);
        // Make sure no endpoint leaks in from another test in this binary.
        // (transcribe.rs tests already run with --test-threads=1 per the
        // documented macOS workaround, so this is safe without extra locking.)

        let (res, notes_handle) = finalize_core(
            tmp.path(), b"audio".to_vec(),
            "T".into(), "2026-06-02T14:30:05.000Z".into(), 12,
        ).await.unwrap();
        notes_handle.await.unwrap();
        unsafe { std::env::remove_var("ARISO_STT_BIN"); }
        unsafe { std::env::remove_var("ARISO_ROOT"); }
        crate::notes_model::set_selected(crate::notes_model::default_model());

        let meta = read_meta(&crate::storage::recordings_dir(tmp.path()).join(&res.id)).unwrap();
        assert!(
            meta.notes_error.as_deref().unwrap_or("").contains("No custom endpoint configured"),
            "{:?}", meta.notes_error
        );
    }

    #[tokio::test]
    async fn generate_notes_custom_arm_runs_with_no_key_stored() {
        // With an endpoint configured but pointed at nothing listening, the
        // Custom arm must reach run_custom_notes (not fail fast on a missing
        // key) and surface a connection-failure error, proving a missing key
        // alone is never treated as "not configured". As above, STT must
        // actually succeed for notes generation to run.
        let tmp = tempfile::tempdir().unwrap();
        let json = r#"{"language":"en","durationSeconds":1.0,"segments":[{"speaker":"model-speaker-0","text":"hi","start":0.0,"end":1.0}]}"#;
        let stub = write_stub(tmp.path(), StubBehavior::transcribe_success(json));
        unsafe { std::env::set_var("ARISO_STT_BIN", &stub); }
        unsafe { std::env::set_var("ARISO_ROOT", tmp.path()); }
        crate::model_manager::mark_stt_ready_for_test(tmp.path());
        crate::notes_model::set_selected(crate::notes_model::NotesModelId::Custom);
        crate::notes_model::testing_set_custom_endpoint(Some(crate::notes_model::CustomEndpoint {
            base_url: "http://127.0.0.1:1/".to_string(),
            model_id: "m".to_string(),
        }));

        let (res, notes_handle) = finalize_core(
            tmp.path(), b"audio".to_vec(),
            "T".into(), "2026-06-02T14:30:05.000Z".into(), 12,
        ).await.unwrap();
        notes_handle.await.unwrap();
        unsafe { std::env::remove_var("ARISO_STT_BIN"); }
        unsafe { std::env::remove_var("ARISO_ROOT"); }
        crate::notes_model::set_selected(crate::notes_model::default_model());
        crate::notes_model::testing_set_custom_endpoint(None);

        let meta = read_meta(&crate::storage::recordings_dir(tmp.path()).join(&res.id)).unwrap();
        let err = meta.notes_error.unwrap_or_default();
        assert!(err.to_lowercase().contains("could not reach"), "{err}");
        assert!(!err.to_lowercase().contains("no api key"), "{err}");
    }

    #[tokio::test]
    async fn finalize_skips_notes_when_transcript_has_no_speech() {
        let tmp = tempfile::tempdir().unwrap();
        // A silent recording (dead mic, nothing playing): STT returns a segment
        // with no text, so the transcript body is only a speaker header. The
        // notes model must not be asked to invent a meeting from that.
        let json = r#"{"language":"en","durationSeconds":45.0,"segments":[{"speaker":"model-speaker-0","text":"","start":0.0,"end":0.0}]}"#;
        let stub = write_stub(
            tmp.path(),
            StubBehavior::transcribe_success(json)
                .with_notes(StubOutcome::success("# Notes\n- fabricated meeting")),
        );
        unsafe { std::env::set_var("ARISO_STT_BIN", &stub); }
        unsafe { std::env::set_var("ARISO_ROOT", tmp.path()); }

        let (res, notes_handle) = finalize_core(
            tmp.path(), b"audio".to_vec(),
            "T".into(), "2026-06-02T14:30:05Z".into(), 45,
        ).await.unwrap();
        notes_handle.await.unwrap();
        unsafe { std::env::remove_var("ARISO_STT_BIN"); }

        assert_eq!(res.status, RecordingStatus::Transcribing);
        assert!(
            crate::vault::read_note(&res.id).unwrap().is_none(),
            "a speechless transcript must not produce AI notes"
        );
        let dir = crate::storage::recordings_dir(tmp.path()).join(&res.id);
        let meta = crate::storage::read_meta(&dir).unwrap();
        assert!(
            meta.notes_error.as_deref().unwrap_or("").contains("no speech"),
            "expected a no-speech reason, got: {:?}",
            meta.notes_error
        );
        unsafe { std::env::remove_var("ARISO_ROOT"); }
    }

    #[tokio::test]
    async fn retry_transcription_reruns_failed_recording_to_done() {
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path();
        // Seed a previously-failed recording: audio on disk, meta=failed.
        let id = "2026-06-02T14-30-05Z";
        let dir = storage::create_recording_dir(root, id).unwrap();
        std::fs::write(dir.join("recording.mp3"), b"audio").unwrap();
        let meta = RecordingMeta {
            id: id.into(),
            title: "T".into(),
            created_at: "2026-06-02T14:30:05Z".into(),
            duration_seconds: 5,
            status: RecordingStatus::Failed,
            language: None,
            participants: vec![],
            model_version: None,
            error: Some("old failure".into()),
            notes_error: None,
            last_clip_end_at: None,
            audio_file: None,
            notes_written: None,
            notes_in_progress: false,
            title_is_default: false,
            preview: None,
        notes_model: None,
        };
        storage::write_meta(&dir, &meta).unwrap();

        let json = r#"{"language":"en","durationSeconds":5.0,"segments":[{"speaker":"model-speaker-0","text":"hi","start":0.0,"end":1.0}]}"#;
        let stub = write_stub(tmp.path(), StubBehavior::transcribe_success(json));
        unsafe { std::env::set_var("ARISO_STT_BIN", &stub); }
        unsafe { std::env::set_var("ARISO_ROOT", tmp.path()); }

        let (res, notes_handle) = retry_transcription_core(root, id).await.unwrap();
        notes_handle.await.unwrap();
        unsafe { std::env::remove_var("ARISO_STT_BIN"); }
        unsafe { std::env::remove_var("ARISO_ROOT"); }

        assert_eq!(res.status, RecordingStatus::Transcribing);
        assert!(dir.join("transcript.md").exists());
        let meta = read_meta(&dir).unwrap();
        assert_eq!(meta.status, RecordingStatus::Done);
        assert!(meta.error.is_none(), "prior transcription error must be cleared");
    }

    #[tokio::test]
    async fn retry_transcription_errors_when_audio_missing() {
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path();
        let id = "2026-06-02T14-30-05Z";
        let dir = storage::create_recording_dir(root, id).unwrap();
        // meta but no recording.mp3
        let meta = RecordingMeta {
            id: id.into(), title: "T".into(), created_at: "2026-06-02T14:30:05Z".into(),
            duration_seconds: 5, status: RecordingStatus::Failed, language: None,
            participants: vec![], model_version: None, error: None, notes_error: None,
            last_clip_end_at: None, audio_file: None, notes_written: None,
            notes_in_progress: false, title_is_default: false, preview: None,
        notes_model: None,
        };
        storage::write_meta(&dir, &meta).unwrap();

        let err = retry_transcription_core(root, id).await.unwrap_err();
        assert!(err.contains("recording audio"), "got: {err}");
    }

    #[tokio::test]
    async fn retry_notes_regenerates_from_existing_transcript() {
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path();
        // Isolate the vault lookup `retry_notes_core` now performs so it can't
        // touch the real ~/.ariso.
        unsafe { std::env::set_var("ARISO_ROOT", root); }
        let id = "2026-06-02T14-30-05Z";
        let dir = storage::create_recording_dir(root, id).unwrap();
        std::fs::write(dir.join("transcript.md"), b"# Transcript\nhi").unwrap();
        let meta = RecordingMeta {
            id: id.into(), title: "T".into(), created_at: "2026-06-02T14:30:05Z".into(),
            duration_seconds: 5, status: RecordingStatus::Done, language: None,
            participants: vec![], model_version: None, error: None,
            notes_error: Some("prior notes failure".into()),
            last_clip_end_at: None, audio_file: None, notes_written: None,
            notes_in_progress: false, title_is_default: false, preview: None,
        notes_model: None,
        };
        storage::write_meta(&dir, &meta).unwrap();

        let stub = write_stub(
            tmp.path(),
            StubBehavior::notes_only(StubOutcome::success("# Notes\n- point")),
        );
        unsafe { std::env::set_var("ARISO_STT_BIN", &stub); }

        let handle = retry_notes_core(root, id).await.unwrap();
        handle.await.unwrap();
        unsafe { std::env::remove_var("ARISO_STT_BIN"); }

        // Legacy recording (no audio_file): the note still lands in ari-note.md.
        let notes = std::fs::read_to_string(dir.join("ari-note.md")).unwrap();
        assert!(notes.contains("# Notes"), "got: {notes}");
        assert!(read_meta(&dir).unwrap().notes_error.is_none(), "notes_error must be cleared");
        unsafe { std::env::remove_var("ARISO_ROOT"); }
    }

    fn test_meta_for(id: &str, created_at: &str) -> RecordingMeta {
        RecordingMeta {
            id: id.into(), title: "T".into(), created_at: created_at.into(),
            duration_seconds: 5, status: RecordingStatus::Recording, language: None,
            participants: vec![], model_version: None, error: None, notes_error: None,
            last_clip_end_at: None, audio_file: None, notes_written: None,
            notes_in_progress: false, title_is_default: true, preview: None,
            notes_model: None,
        }
    }

    #[tokio::test]
    async fn retry_recordings_pending_stt_resumes_only_matching_recordings() {
        let tmp = tempfile::tempdir().unwrap();
        let json = r#"{"language":"en","durationSeconds":1.0,"segments":[{"speaker":"model-speaker-0","text":"hi","start":0.0,"end":1.0}]}"#;
        let stub = write_stub(tmp.path(), StubBehavior::transcribe_success(json));
        unsafe { std::env::set_var("ARISO_STT_BIN", &stub); }
        unsafe { std::env::set_var("ARISO_ROOT", tmp.path()); }
        let root = tmp.path();

        // A recording pending on the STT model.
        let pending_id = "2026-06-05T10-00-00Z";
        let pending_dir = crate::storage::create_recording_dir(root, pending_id).unwrap();
        let mut pending_meta = test_meta_for(pending_id, "2026-06-05T10:00:00Z");
        pending_meta.status = RecordingStatus::PendingModels;
        pending_meta.audio_file = Some("2026-06-05T10-00-00Z.mp3".into());
        crate::vault::write_audio(pending_meta.audio_file.as_ref().unwrap(), b"aud").unwrap();
        storage::write_meta(&pending_dir, &pending_meta).unwrap();

        // A recording already Done, which must be left untouched.
        let done_id = "2026-06-05T11-00-00Z";
        let done_dir = crate::storage::create_recording_dir(root, done_id).unwrap();
        let mut done_meta = test_meta_for(done_id, "2026-06-05T11:00:00Z");
        done_meta.status = RecordingStatus::Done;
        storage::write_meta(&done_dir, &done_meta).unwrap();

        // Models are now ready: seed the marker, then run the scan.
        crate::model_manager::mark_stt_ready_for_test(root);
        retry_recordings_pending_stt(root).await;
        // The scan spawns detached tasks; wait for them to settle.
        wait_for_meta(&pending_dir, |m| m.status == RecordingStatus::Done).await;
        unsafe { std::env::remove_var("ARISO_STT_BIN"); }

        let resumed = read_meta(&pending_dir).unwrap();
        assert_eq!(resumed.status, RecordingStatus::Done, "pending recording resumed");
        assert!(pending_dir.join("transcript.md").exists());

        let untouched = read_meta(&done_dir).unwrap();
        assert_eq!(untouched.status, RecordingStatus::Done, "already-done recording untouched");
        unsafe { std::env::remove_var("ARISO_ROOT"); }
    }

    /// Regression guard for the models-root/recordings-root mix-up: the models
    /// root (`storage::ariso_root()`, holding `manifest.json`) and the
    /// recordings root (`vault::meta_root()`, holding `recordings/<id>/`) are
    /// two genuinely different paths in production — a custom Vault Location
    /// moves the latter anywhere on disk while the former never moves. A caller
    /// that (wrongly) passes the models root to `retry_recordings_pending_stt`
    /// would scan an empty (or unrelated) directory and silently resume
    /// nothing. This test points `ARISO_ROOT` (models root) and the vault
    /// override (recordings root, via `vault::meta_root()`) at two *different*
    /// tempdirs and proves the scan only succeeds when given the recordings
    /// root, the way a correctly-fixed call site does.
    #[tokio::test]
    async fn retry_recordings_pending_stt_resumes_when_given_the_recordings_root() {
        let models_tmp = tempfile::tempdir().unwrap();
        let vault_tmp = tempfile::tempdir().unwrap();
        assert_ne!(
            models_tmp.path(),
            vault_tmp.path(),
            "models root and recordings root must be genuinely different paths"
        );

        unsafe { std::env::set_var("ARISO_ROOT", models_tmp.path()) };
        crate::vault::set_vault_override(vault_tmp.path().to_path_buf());
        let meta_root = crate::vault::meta_root().unwrap();
        assert!(
            meta_root.starts_with(vault_tmp.path()),
            "meta_root must resolve under the vault override, not ARISO_ROOT"
        );

        let json = r#"{"language":"en","durationSeconds":1.0,"segments":[{"speaker":"model-speaker-0","text":"hi","start":0.0,"end":1.0}]}"#;
        let stub = write_stub(models_tmp.path(), StubBehavior::transcribe_success(json));
        unsafe { std::env::set_var("ARISO_STT_BIN", &stub) };

        // Seed a recording pending on the STT model under the *recordings*
        // root — this is where production actually stores it.
        let pending_id = "2026-06-05T10-00-00Z";
        let pending_dir = crate::storage::create_recording_dir(&meta_root, pending_id).unwrap();
        let mut pending_meta = test_meta_for(pending_id, "2026-06-05T10:00:00Z");
        pending_meta.status = RecordingStatus::PendingModels;
        pending_meta.audio_file = Some("2026-06-05T10-00-00Z.mp3".into());
        crate::vault::write_audio(pending_meta.audio_file.as_ref().unwrap(), b"aud").unwrap();
        storage::write_meta(&pending_dir, &pending_meta).unwrap();

        // Seed STT readiness under the *models* root, exactly like the real
        // manifest at `~/.ariso/models/manifest.json`.
        crate::model_manager::mark_stt_ready_for_test(models_tmp.path());

        // The regression guard: call with the recordings root, as a
        // correctly-fixed call site does. Calling this with `models_tmp.path()`
        // instead (the pre-fix bug) would find no recordings at all, since
        // nothing was ever written under the models root.
        retry_recordings_pending_stt(&meta_root).await;
        wait_for_meta(&pending_dir, |m| m.status == RecordingStatus::Done).await;
        unsafe { std::env::remove_var("ARISO_STT_BIN") };

        let resumed = read_meta(&pending_dir).unwrap();
        assert_eq!(
            resumed.status,
            RecordingStatus::Done,
            "pending recording must resume when scanned with the recordings root"
        );
        assert!(pending_dir.join("transcript.md").exists());

        crate::vault::clear_vault_override();
        unsafe { std::env::remove_var("ARISO_ROOT") };
    }

    #[tokio::test]
    async fn retry_recordings_pending_llm_resumes_only_matching_recordings() {
        let tmp = tempfile::tempdir().unwrap();
        let stub = write_stub(
            tmp.path(),
            StubBehavior::notes_only(StubOutcome::success(
                r###"{"title":"T","notes":"## Summary"}"###,
            )),
        );
        unsafe { std::env::set_var("ARISO_STT_BIN", &stub); }
        unsafe { std::env::set_var("ARISO_ROOT", tmp.path()); }
        let root = tmp.path();

        // A recording whose transcript exists but notes are pending on the LLM model.
        let pending_id = "2026-06-05T10-00-00Z";
        let pending_dir = crate::storage::create_recording_dir(root, pending_id).unwrap();
        let mut pending_meta = test_meta_for(pending_id, "2026-06-05T10:00:00Z");
        pending_meta.status = RecordingStatus::Done;
        pending_meta.notes_error = Some(storage::MODELS_NOT_READY_NOTES_ERROR.to_string());
        pending_meta.audio_file = Some("2026-06-05T10-00-00Z.mp3".into());
        crate::vault::write_audio(pending_meta.audio_file.as_ref().unwrap(), b"aud").unwrap();
        storage::write_meta(&pending_dir, &pending_meta).unwrap();
        std::fs::write(pending_dir.join("transcript.md"), "hi").unwrap();

        // A recording already carrying a genuine (non-model) notes failure, which
        // must be left untouched.
        let failed_id = "2026-06-05T11-00-00Z";
        let failed_dir = crate::storage::create_recording_dir(root, failed_id).unwrap();
        let mut failed_meta = test_meta_for(failed_id, "2026-06-05T11:00:00Z");
        failed_meta.status = RecordingStatus::Done;
        failed_meta.notes_error = Some("boom".to_string());
        storage::write_meta(&failed_dir, &failed_meta).unwrap();
        std::fs::write(failed_dir.join("transcript.md"), "hi").unwrap();

        // The LLM model is now ready: seed the marker, then run the scan.
        crate::model_manager::mark_llm_ready_for_test(root);
        retry_recordings_pending_llm(root).await;
        wait_for_meta(&pending_dir, |m| {
            m.notes_written.is_some() && !m.notes_in_progress
        })
        .await;
        unsafe { std::env::remove_var("ARISO_STT_BIN"); }

        let resumed = read_meta(&pending_dir).unwrap();
        assert!(resumed.notes_error.is_none(), "pending-on-model notes resumed and succeeded");

        let untouched = read_meta(&failed_dir).unwrap();
        assert_eq!(untouched.notes_error.as_deref(), Some("boom"), "genuine failure untouched");
        unsafe { std::env::remove_var("ARISO_ROOT"); }
    }

    #[tokio::test]
    async fn retry_notes_removes_stale_note_so_regeneration_is_observable() {
        // Regenerate precondition: a note already exists. The readiness signal is
        // `ari-note.md`'s presence, so retry must remove the stale note up front —
        // otherwise the poller would instantly report the old note as "ready" and
        // the regeneration would finish in the background, never surfacing.
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path();
        // Isolate the vault lookup `retry_notes_core` now performs so it can't
        // touch the real ~/.ariso.
        unsafe { std::env::set_var("ARISO_ROOT", root); }
        let id = "2026-06-02T14-30-05Z";
        let dir = storage::create_recording_dir(root, id).unwrap();
        std::fs::write(dir.join("transcript.md"), b"# Transcript\nhi").unwrap();
        std::fs::write(dir.join("ari-note.md"), b"# Old note").unwrap();
        let meta = RecordingMeta {
            id: id.into(), title: "T".into(), created_at: "2026-06-02T14:30:05Z".into(),
            duration_seconds: 5, status: RecordingStatus::Done, language: None,
            participants: vec![], model_version: None, error: None, notes_error: None,
            last_clip_end_at: None, audio_file: None, notes_written: None,
            notes_in_progress: false, title_is_default: false, preview: None,
        notes_model: None,
        };
        storage::write_meta(&dir, &meta).unwrap();

        // Notes regeneration fails: with the stale note cleared up front, the
        // recording is observably note-less afterwards (rather than still showing
        // the old note), which is what lets the poller track regeneration.
        let stub = write_stub(
            tmp.path(),
            StubBehavior::notes_only(StubOutcome::failure("boom")),
        );
        unsafe { std::env::set_var("ARISO_STT_BIN", &stub); }

        let handle = retry_notes_core(root, id).await.unwrap();
        handle.await.unwrap();
        unsafe { std::env::remove_var("ARISO_STT_BIN"); }

        assert!(
            !dir.join("ari-note.md").exists(),
            "stale note must be removed so regeneration is observable"
        );
        assert!(read_meta(&dir).unwrap().notes_error.is_some());
        unsafe { std::env::remove_var("ARISO_ROOT"); }
    }

    #[tokio::test]
    async fn retry_notes_replaces_vault_note() {
        // For a vault-backed recording (has `meta.audio_file`), regeneration must
        // remove the *vault* note, not just the legacy `ari-note.md`, so
        // `process_notes` observably writes a fresh vault note rather than
        // silently leaving the stale one in place.
        let tmp = tempfile::tempdir().unwrap();
        unsafe { std::env::set_var("ARISO_ROOT", tmp.path()); }
        let root = tmp.path().to_path_buf();

        let json = r#"{"language":"en","durationSeconds":1.0,"segments":[{"speaker":"model-speaker-0","text":"hi","start":0.0,"end":1.0}]}"#;
        let stub = write_stub(
            &root,
            StubBehavior::transcribe_success(json)
                .with_notes(StubOutcome::success("# first")),
        );
        unsafe { std::env::set_var("ARISO_STT_BIN", &stub); }

        let (res, h) = finalize_core(
            &root, b"a".to_vec(), "N".into(), "2026-06-02T10:00:00Z".into(), 1,
        ).await.unwrap();
        h.await.unwrap();
        unsafe { std::env::remove_var("ARISO_STT_BIN"); }
        assert_eq!(crate::vault::read_note(&res.id).unwrap().as_deref(), Some("# first"));

        // Sidecar now emits new notes: re-stub and re-set ARISO_STT_BIN so
        // regeneration sees different output the second time.
        let stub2 = write_stub(
            &root,
            StubBehavior::transcribe_success(json)
                .with_notes(StubOutcome::success("# second")),
        );
        unsafe { std::env::set_var("ARISO_STT_BIN", &stub2); }

        let h2 = retry_notes_core(&root, &res.id).await.unwrap();
        h2.await.unwrap();
        unsafe { std::env::remove_var("ARISO_STT_BIN"); }

        assert_eq!(crate::vault::read_note(&res.id).unwrap().as_deref(), Some("# second"));
        unsafe { std::env::remove_var("ARISO_ROOT"); }
    }

    #[tokio::test]
    async fn retry_notes_failure_leaves_vault_note_removed() {
        // Mirrors `retry_notes_removes_stale_note_so_regeneration_is_observable`
        // but for a vault-backed recording: a *failed* regeneration must not
        // leave the old vault note in place (which `write_note`'s in-place
        // overwrite on success would otherwise mask) — the poller's readiness
        // signal is the vault note's presence.
        let tmp = tempfile::tempdir().unwrap();
        unsafe { std::env::set_var("ARISO_ROOT", tmp.path()); }
        let root = tmp.path().to_path_buf();

        let json = r#"{"language":"en","durationSeconds":1.0,"segments":[{"speaker":"model-speaker-0","text":"hi","start":0.0,"end":1.0}]}"#;
        let stub = write_stub(
            &root,
            StubBehavior::transcribe_success(json)
                .with_notes(StubOutcome::success("# first")),
        );
        unsafe { std::env::set_var("ARISO_STT_BIN", &stub); }

        let (res, h) = finalize_core(
            &root, b"a".to_vec(), "N".into(), "2026-06-02T10:00:00Z".into(), 1,
        ).await.unwrap();
        h.await.unwrap();
        unsafe { std::env::remove_var("ARISO_STT_BIN"); }
        assert_eq!(crate::vault::read_note(&res.id).unwrap().as_deref(), Some("# first"));

        // Regeneration now fails outright.
        let fail_stub = write_stub(
            &root,
            StubBehavior::notes_only(StubOutcome::failure("boom")),
        );
        unsafe { std::env::set_var("ARISO_STT_BIN", &fail_stub); }

        let h2 = retry_notes_core(&root, &res.id).await.unwrap();
        h2.await.unwrap();
        unsafe { std::env::remove_var("ARISO_STT_BIN"); }

        assert!(
            crate::vault::read_note(&res.id).unwrap().is_none(),
            "stale vault note must be removed so a failed regeneration is observable"
        );
        let dir = storage::recordings_dir(&root).join(&res.id);
        assert!(storage::read_meta(&dir).unwrap().notes_error.is_some());
        unsafe { std::env::remove_var("ARISO_ROOT"); }
    }

    // Each append test receives the same deterministic clip and notes payload.
    fn clip_stub(dir: &Path) -> PathBuf {
        let json = r#"{"language":"en","durationSeconds":3.0,"segments":[{"speaker":"model-speaker-0","text":"clip text","start":0.0,"end":3.0}]}"#;
        write_stub(dir, StubBehavior::transcribe_success(json))
    }

    #[tokio::test]
    async fn second_recording_within_window_appends_to_first() {
        let tmp = tempfile::tempdir().unwrap();
        let stub = clip_stub(tmp.path());
        unsafe { std::env::set_var("ARISO_STT_BIN", &stub); }
        unsafe { std::env::set_var("ARISO_ROOT", tmp.path()); }

        // First recording: 30s, ends 10:00:30.
        let (r1, h1) = finalize_core(
            tmp.path(), b"aaa".to_vec(), "T".into(), "2026-06-02T10:00:00.000Z".into(), 30,
        ).await.unwrap();
        h1.await.unwrap();

        // Second recording starts 10:01:00 (30s after end) → appends.
        let (r2, h2) = finalize_core(
            tmp.path(), b"bbb".to_vec(), "T2".into(), "2026-06-02T10:01:00.000Z".into(), 15,
        ).await.unwrap();
        h2.await.unwrap();
        unsafe { std::env::remove_var("ARISO_STT_BIN"); }

        // Same recording id, no second directory.
        assert_eq!(r2.id, r1.id);
        let dir = crate::storage::recordings_dir(tmp.path()).join(&r1.id);
        let seg = crate::storage::read_segments(&dir).unwrap().unwrap();
        assert_eq!(seg.segments.len(), 2, "both clips stitched");
        // Second clip offset past the first: start = prior duration (30s).
        assert_eq!(seg.segments[1].start, 30.0);
        // Speaker ids kept distinct.
        assert_eq!(seg.segments[0].speaker, 0);
        assert_eq!(seg.segments[1].speaker, 1);
        // Meta duration summed; audio concatenated.
        let meta = crate::storage::read_meta(&dir).unwrap();
        assert_eq!(meta.duration_seconds, 45);
        assert_eq!(
            crate::vault::read_audio(meta.audio_file.as_ref().unwrap()).unwrap(),
            b"aaabbb",
            "concatenated audio lives in the vault attachment"
        );
        assert!(!dir.join("recording.mp3").exists());
        // transcript.md re-rendered with both clips.
        let md = std::fs::read_to_string(dir.join("transcript.md")).unwrap();
        assert_eq!(md.matches("clip text").count(), 2);
        // Only one recording directory exists.
        let count = std::fs::read_dir(crate::storage::recordings_dir(tmp.path())).unwrap()
            .filter(|e| e.as_ref().unwrap().path().is_dir()).count();
        assert_eq!(count, 1);
        unsafe { std::env::remove_var("ARISO_ROOT"); }
    }

    #[tokio::test]
    async fn second_recording_outside_window_is_separate() {
        let tmp = tempfile::tempdir().unwrap();
        let stub = clip_stub(tmp.path());
        unsafe { std::env::set_var("ARISO_STT_BIN", &stub); }
        unsafe { std::env::set_var("ARISO_ROOT", tmp.path()); }

        let (r1, h1) = finalize_core(
            tmp.path(), b"aaa".to_vec(), "T".into(), "2026-06-02T10:00:00.000Z".into(), 30,
        ).await.unwrap();
        h1.await.unwrap();
        // 20 minutes later → separate recording.
        let (r2, h2) = finalize_core(
            tmp.path(), b"bbb".to_vec(), "T2".into(), "2026-06-02T10:20:00.000Z".into(), 15,
        ).await.unwrap();
        h2.await.unwrap();
        unsafe { std::env::remove_var("ARISO_STT_BIN"); }
        unsafe { std::env::remove_var("ARISO_ROOT"); }

        assert_ne!(r2.id, r1.id);
        let count = std::fs::read_dir(crate::storage::recordings_dir(tmp.path())).unwrap()
            .filter(|e| e.as_ref().unwrap().path().is_dir()).count();
        assert_eq!(count, 2);
    }

    #[tokio::test]
    async fn forced_append_outside_window_appends_to_target() {
        let tmp = tempfile::tempdir().unwrap();
        let stub = clip_stub(tmp.path());
        unsafe { std::env::set_var("ARISO_STT_BIN", &stub); }
        unsafe { std::env::set_var("ARISO_ROOT", tmp.path()); }

        // First recording: 30s, ends 10:00:30.
        let (r1, h1) = finalize_core(
            tmp.path(), b"aaa".to_vec(), "T".into(), "2026-06-02T10:00:00.000Z".into(), 30,
        ).await.unwrap();
        h1.await.unwrap();

        // Second recording 20 minutes later — WELL outside the 5-min auto window —
        // but with an explicit append target, it must still append to r1.
        let (r2, h2) = finalize_core_with_target(
            tmp.path(), b"bbb".to_vec(), "T2".into(), "2026-06-02T10:20:00.000Z".into(), 15,
            Some(r1.id.clone()), false,
        ).await.unwrap();
        h2.await.unwrap();
        unsafe { std::env::remove_var("ARISO_STT_BIN"); }

        assert_eq!(r2.id, r1.id, "forced append must merge into the target");
        let dir = crate::storage::recordings_dir(tmp.path()).join(&r1.id);
        let seg = crate::storage::read_segments(&dir).unwrap().unwrap();
        assert_eq!(seg.segments.len(), 2, "both clips stitched");
        let meta = crate::storage::read_meta(&dir).unwrap();
        assert_eq!(meta.duration_seconds, 45);
        assert_eq!(
            crate::vault::read_audio(meta.audio_file.as_ref().unwrap()).unwrap(),
            b"aaabbb",
        );
        let count = std::fs::read_dir(crate::storage::recordings_dir(tmp.path())).unwrap()
            .filter(|e| e.as_ref().unwrap().path().is_dir()).count();
        assert_eq!(count, 1, "no second recording directory");
        unsafe { std::env::remove_var("ARISO_ROOT"); }
    }

    #[tokio::test]
    async fn forced_append_to_missing_target_falls_back_to_fresh() {
        let tmp = tempfile::tempdir().unwrap();
        let stub = clip_stub(tmp.path());
        unsafe { std::env::set_var("ARISO_STT_BIN", &stub); }
        unsafe { std::env::set_var("ARISO_ROOT", tmp.path()); }

        // No such target on disk → append_recording_core re-validates and falls
        // back to a fresh recording keyed by the clip's own created_at.
        let (r, h) = finalize_core_with_target(
            tmp.path(), b"bbb".to_vec(), "T".into(), "2026-06-02T10:01:00.000Z".into(), 15,
            Some("2026-01-01T00-00-00Z".into()), false,
        ).await.unwrap();
        h.await.unwrap();
        unsafe { std::env::remove_var("ARISO_STT_BIN"); }

        assert_eq!(r.id, "2026-06-02T10-01-00Z");
        assert_eq!(r.status, RecordingStatus::Transcribing);
        let dir = crate::storage::recordings_dir(tmp.path()).join(&r.id);
        assert_eq!(crate::vault::read_audio(
            crate::storage::read_meta(&dir).unwrap().audio_file.as_ref().unwrap()).unwrap(), b"bbb");
        unsafe { std::env::remove_var("ARISO_ROOT"); }
    }

    #[tokio::test]
    async fn forced_append_rejects_invalid_target_id_and_falls_back_to_fresh() {
        let tmp = tempfile::tempdir().unwrap();
        let stub = clip_stub(tmp.path());
        unsafe { std::env::set_var("ARISO_STT_BIN", &stub); }
        unsafe { std::env::set_var("ARISO_ROOT", tmp.path()); }

        // A traversal-shaped target id must never be joined to a path; it
        // degrades to a fresh recording keyed by the clip's own created_at,
        // same as an explicit target that fails validate_recording_id.
        let (r, h) = finalize_core_with_target(
            tmp.path(), b"bbb".to_vec(), "T".into(), "2026-06-02T10:01:00.000Z".into(), 15,
            Some("../evil".into()), false,
        ).await.unwrap();
        h.await.unwrap();
        unsafe { std::env::remove_var("ARISO_STT_BIN"); }

        assert_eq!(r.id, "2026-06-02T10-01-00Z");
        assert_eq!(r.status, RecordingStatus::Transcribing);
        let dir = crate::storage::recordings_dir(tmp.path()).join(&r.id);
        assert_eq!(crate::vault::read_audio(
            crate::storage::read_meta(&dir).unwrap().audio_file.as_ref().unwrap()).unwrap(), b"bbb");
        unsafe { std::env::remove_var("ARISO_ROOT"); }
    }

    /// Regression for the self-deadlock this scheme has to avoid: an explicit
    /// `append_to` that names the very id the fresh path would derive from
    /// `created_at`. `append_recording_core` takes the recording lock for
    /// `target_id`; when the target isn't actually appendable (no `Done` meta
    /// + segments here) it falls back to `fresh_recording_core`, which takes
    /// the recording lock for the *same* id. `tokio::sync::Mutex` is not
    /// reentrant, so `append_recording_core` must `drop(append_guard)` before
    /// calling the fallback — otherwise this hangs forever waiting on a lock
    /// held by itself.
    ///
    /// Today's UI can never actually produce this state ("Continue this
    /// meeting" always targets a *prior* recording, whose id necessarily
    /// differs from the new session's derived id) — this test is defense in
    /// depth so the `drop(append_guard)` guard survives future refactors
    /// without anyone deleting it as unreachable.
    #[tokio::test]
    async fn append_to_its_own_id_falls_back_without_deadlocking() {
        let tmp = tempfile::tempdir().unwrap();
        let stub = clip_stub(tmp.path());
        unsafe { std::env::set_var("ARISO_STT_BIN", &stub); }
        unsafe { std::env::set_var("ARISO_ROOT", tmp.path()); }

        let created_at = "2026-06-02T10:01:00.000Z";
        let self_id = storage::sanitize_iso_to_id(created_at);

        let result = tokio::time::timeout(
            std::time::Duration::from_secs(10),
            finalize_core_with_target(
                tmp.path(), b"bbb".to_vec(), "T".into(), created_at.into(), 15,
                Some(self_id.clone()), false,
            ),
        )
        .await
        .expect("append-to-self must not deadlock");
        let (r, h) = result.unwrap();
        h.await.unwrap();
        unsafe { std::env::remove_var("ARISO_STT_BIN"); }

        // The fallback must produce a normal finished recording at that id,
        // not silently error out.
        assert_eq!(r.id, self_id);
        assert_eq!(r.status, RecordingStatus::Transcribing);
        let dir = crate::storage::recordings_dir(tmp.path()).join(&self_id);
        let meta = crate::storage::read_meta(&dir).unwrap();
        assert_eq!(meta.status, RecordingStatus::Done);
        assert!(dir.join("transcript.md").exists(), "transcript must have landed");
        assert_eq!(crate::vault::read_audio(meta.audio_file.as_ref().unwrap()).unwrap(), b"bbb");
        unsafe { std::env::remove_var("ARISO_ROOT"); }
    }

    #[tokio::test]
    async fn force_new_starts_fresh_recording_even_within_append_window() {
        let tmp = tempfile::tempdir().unwrap();
        let stub = clip_stub(tmp.path());
        unsafe { std::env::set_var("ARISO_STT_BIN", &stub); }
        unsafe { std::env::set_var("ARISO_ROOT", tmp.path()); }

        // First recording: 30s, ends 10:00:30.
        let (r1, h1) = finalize_core(
            tmp.path(), b"aaa".to_vec(), "T".into(), "2026-06-02T10:00:00.000Z".into(), 30,
        ).await.unwrap();
        h1.await.unwrap();

        // Second clip starts 10:01:00 — well WITHIN the 5-min auto-append
        // window — but force_new=true must skip most_recent_appendable and
        // start its own fresh recording instead of merging into r1.
        let (r2, h2) = finalize_core_with_target(
            tmp.path(), b"bbb".to_vec(), "T2".into(), "2026-06-02T10:01:00.000Z".into(), 15,
            None, true,
        ).await.unwrap();
        h2.await.unwrap();
        unsafe { std::env::remove_var("ARISO_STT_BIN"); }

        assert_ne!(r2.id, r1.id, "force_new must bypass the auto-append target");
        assert_eq!(r2.id, "2026-06-02T10-01-00Z");
        let count = std::fs::read_dir(crate::storage::recordings_dir(tmp.path())).unwrap()
            .filter(|e| e.as_ref().unwrap().path().is_dir()).count();
        assert_eq!(count, 2, "two distinct recording directories, no merge");
        unsafe { std::env::remove_var("ARISO_ROOT"); }
    }

    #[tokio::test]
    async fn force_new_false_still_auto_appends_within_window() {
        // Regression: force_new=false with no explicit append_to must preserve
        // the existing 5-minute auto-append behavior.
        let tmp = tempfile::tempdir().unwrap();
        let stub = clip_stub(tmp.path());
        unsafe { std::env::set_var("ARISO_STT_BIN", &stub); }
        unsafe { std::env::set_var("ARISO_ROOT", tmp.path()); }

        let (r1, h1) = finalize_core_with_target(
            tmp.path(), b"aaa".to_vec(), "T".into(), "2026-06-02T10:00:00.000Z".into(), 30,
            None, false,
        ).await.unwrap();
        h1.await.unwrap();

        let (r2, h2) = finalize_core_with_target(
            tmp.path(), b"bbb".to_vec(), "T2".into(), "2026-06-02T10:01:00.000Z".into(), 15,
            None, false,
        ).await.unwrap();
        h2.await.unwrap();
        unsafe { std::env::remove_var("ARISO_STT_BIN"); }

        assert_eq!(r2.id, r1.id, "force_new=false must still auto-append within the window");
        let count = std::fs::read_dir(crate::storage::recordings_dir(tmp.path())).unwrap()
            .filter(|e| e.as_ref().unwrap().path().is_dir()).count();
        assert_eq!(count, 1);
        unsafe { std::env::remove_var("ARISO_ROOT"); }
    }

    #[tokio::test]
    async fn explicit_append_to_wins_over_force_new() {
        let tmp = tempfile::tempdir().unwrap();
        let stub = clip_stub(tmp.path());
        unsafe { std::env::set_var("ARISO_STT_BIN", &stub); }
        unsafe { std::env::set_var("ARISO_ROOT", tmp.path()); }

        let (r1, h1) = finalize_core(
            tmp.path(), b"aaa".to_vec(), "T".into(), "2026-06-02T10:00:00.000Z".into(), 30,
        ).await.unwrap();
        h1.await.unwrap();

        // force_new=true AND an explicit append_to target: the explicit
        // continue-this-meeting request must win over force_new.
        let (r2, h2) = finalize_core_with_target(
            tmp.path(), b"bbb".to_vec(), "T2".into(), "2026-06-02T10:20:00.000Z".into(), 15,
            Some(r1.id.clone()), true,
        ).await.unwrap();
        h2.await.unwrap();
        unsafe { std::env::remove_var("ARISO_STT_BIN"); }

        assert_eq!(r2.id, r1.id, "explicit append_to must win over force_new");
        let dir = crate::storage::recordings_dir(tmp.path()).join(&r1.id);
        let seg = crate::storage::read_segments(&dir).unwrap().unwrap();
        assert_eq!(seg.segments.len(), 2, "both clips stitched into the explicit target");
        let count = std::fs::read_dir(crate::storage::recordings_dir(tmp.path())).unwrap()
            .filter(|e| e.as_ref().unwrap().path().is_dir()).count();
        assert_eq!(count, 1, "no second recording directory");
        unsafe { std::env::remove_var("ARISO_ROOT"); }
    }

    #[tokio::test]
    async fn local_recording_id_for_start_force_new_returns_own_id_not_append_target() {
        let tmp = tempfile::tempdir().unwrap();
        unsafe { std::env::set_var("ARISO_ROOT", tmp.path()); }
        let root = crate::vault::meta_root().unwrap();

        // Seed a recent Done recording that would normally be the append
        // target: created 10:00:00, ran 60s, so it's "appendable" through
        // 10:06:00 (60s + 300s window).
        let id = "2026-06-02T10-00-00Z";
        let dir = storage::create_recording_dir(&root, id).unwrap();
        let meta = RecordingMeta {
            id: id.into(), title: "T".into(), created_at: "2026-06-02T10:00:00.000Z".into(),
            duration_seconds: 60, status: RecordingStatus::Done, language: None,
            participants: vec![], model_version: None, error: None, notes_error: None,
            last_clip_end_at: None, audio_file: None, notes_written: None,
            notes_in_progress: false, title_is_default: false, preview: None,
        notes_model: None,
        };
        storage::write_meta(&dir, &meta).unwrap();

        // Without force_new: resolves to the append target (regression check,
        // mirrors storage::resolve_local_recording_id_targets_recent_else_new).
        let resolved = local_recording_id_for_start("2026-06-02T10:02:00.000Z".into(), None)
            .await
            .unwrap();
        assert_eq!(resolved, id);

        // With force_new=true: bypasses most_recent_appendable entirely and
        // returns the new recording's own sanitized id.
        let forced = local_recording_id_for_start("2026-06-02T10:02:00.000Z".into(), Some(true))
            .await
            .unwrap();
        assert_eq!(forced, storage::sanitize_iso_to_id("2026-06-02T10:02:00.000Z"));
        assert_ne!(forced, id);

        unsafe { std::env::remove_var("ARISO_ROOT"); }
    }

    #[tokio::test]
    async fn append_stt_failure_leaves_target_untouched_and_saves_failed_clip() {
        let tmp = tempfile::tempdir().unwrap();
        // First: success stub.
        let ok_stub = clip_stub(tmp.path());
        unsafe { std::env::set_var("ARISO_STT_BIN", &ok_stub); }
        unsafe { std::env::set_var("ARISO_ROOT", tmp.path()); }
        let (r1, h1) = finalize_core(
            tmp.path(), b"aaa".to_vec(), "T".into(), "2026-06-02T10:00:00.000Z".into(), 30,
        ).await.unwrap();
        h1.await.unwrap();
        // Models are ready: this failure is a genuine STT error, not a missing
        // model, so it must still land as its own Failed recording (not fall
        // back to the PendingModels path exercised separately below).
        crate::model_manager::mark_stt_ready_for_test(tmp.path());

        // Second: failing stub → append must fall back to a separate Failed recording.
        let fail_stub = write_stub(tmp.path(), StubBehavior::transcribe_failure("boom"));
        unsafe { std::env::set_var("ARISO_STT_BIN", &fail_stub); }
        let (res, handle) = finalize_core(
            tmp.path(), b"bbb".to_vec(), "T2".into(), "2026-06-02T10:01:00.000Z".into(), 15,
        ).await.unwrap();
        assert_eq!(res.status, RecordingStatus::Transcribing);
        assert_eq!(res.id, r1.id, "optimistically targets the append until the clip's STT actually fails");
        handle.await.unwrap();
        unsafe { std::env::remove_var("ARISO_STT_BIN"); }

        // Target untouched: still one segment, 30s, audio "aaa" in the vault.
        let dir1 = crate::storage::recordings_dir(tmp.path()).join(&r1.id);
        assert_eq!(crate::storage::read_segments(&dir1).unwrap().unwrap().segments.len(), 1);
        let meta1 = crate::storage::read_meta(&dir1).unwrap();
        assert_eq!(meta1.duration_seconds, 30);
        assert_eq!(crate::vault::read_audio(meta1.audio_file.as_ref().unwrap()).unwrap(), b"aaa");

        // The failed clip is its own recording, audio retained in the vault, status Failed.
        let dir2 = crate::storage::recordings_dir(tmp.path()).join("2026-06-02T10-01-00Z");
        let meta2 = crate::storage::read_meta(&dir2).unwrap();
        assert_eq!(crate::vault::read_audio(meta2.audio_file.as_ref().unwrap()).unwrap(), b"bbb");
        assert_eq!(meta2.status, RecordingStatus::Failed);
        assert!(meta2.error.as_deref().unwrap().contains("boom"), "got: {:?}", meta2.error);
        assert!(!dir1.join("append-clip.mp3").exists(), "temp clip cleaned up");
        unsafe { std::env::remove_var("ARISO_ROOT"); }
    }

    /// Issue #446: deleting the on-device model(s) and then recording again
    /// within the append window must behave like a first-time recording —
    /// auto-resuming once the model downloads — not end up as an unrecoverable
    /// `Failed` recording.
    #[tokio::test]
    async fn append_with_missing_model_falls_back_to_pending_fresh_recording() {
        let tmp = tempfile::tempdir().unwrap();
        // First: success stub builds a Done target to append into.
        let ok_stub = clip_stub(tmp.path());
        unsafe { std::env::set_var("ARISO_STT_BIN", &ok_stub); }
        unsafe { std::env::set_var("ARISO_ROOT", tmp.path()); }
        let (r1, h1) = finalize_core(
            tmp.path(), b"aaa".to_vec(), "T".into(), "2026-06-02T10:00:00.000Z".into(), 30,
        ).await.unwrap();
        h1.await.unwrap();
        // Deliberately no `mark_stt_ready_for_test`: the model is "missing".

        // Second: failing stub simulates the sidecar rejecting the deleted
        // model. The append must fall back to the fresh path instead of
        // saving a Failed clip.
        let fail_stub = write_stub(tmp.path(), StubBehavior::transcribe_failure("model not found"));
        unsafe { std::env::set_var("ARISO_STT_BIN", &fail_stub); }
        let (r2, h2) = finalize_core(
            tmp.path(), b"bbb".to_vec(), "T2".into(), "2026-06-02T10:01:00.000Z".into(), 15,
        ).await.unwrap();
        // The clip's STT runs in the background, so the synchronous result
        // optimistically targets the append (issue #521).
        assert_eq!(r2.status, RecordingStatus::Transcribing);
        assert_eq!(r2.id, r1.id);
        h2.await.unwrap();
        unsafe { std::env::remove_var("ARISO_STT_BIN"); }

        // The clip becomes its own PendingModels recording, not an append and
        // not a Failed recording.
        let dir2 = crate::storage::recordings_dir(tmp.path()).join("2026-06-02T10-01-00Z");
        let meta2 = crate::storage::read_meta(&dir2).unwrap();
        assert_eq!(meta2.status, RecordingStatus::PendingModels);
        assert_eq!(crate::vault::read_audio(meta2.audio_file.as_ref().unwrap()).unwrap(), b"bbb");

        // The target recording is untouched: still one segment, 30s.
        let dir1 = crate::storage::recordings_dir(tmp.path()).join(&r1.id);
        assert_eq!(crate::storage::read_segments(&dir1).unwrap().unwrap().segments.len(), 1);
        assert_eq!(crate::storage::read_meta(&dir1).unwrap().duration_seconds, 30);

        // No separate Failed recording exists anywhere.
        for entry in std::fs::read_dir(crate::storage::recordings_dir(tmp.path())).unwrap() {
            let dir = entry.unwrap().path();
            if let Ok(meta) = crate::storage::read_meta(&dir) {
                assert_ne!(meta.status, RecordingStatus::Failed, "no Failed recording: {dir:?}");
            }
        }
        unsafe { std::env::remove_var("ARISO_ROOT"); }
    }

    /// A missing model plus an unavailable vault must still keep the append
    /// clip's audio (legacy local `recording.mp3`) and its PendingModels record,
    /// rather than leaving an empty recording dir.
    #[tokio::test]
    async fn append_with_missing_model_keeps_clip_when_vault_unavailable() {
        let tmp = tempfile::tempdir().unwrap();
        let ok_stub = clip_stub(tmp.path());
        unsafe { std::env::set_var("ARISO_STT_BIN", &ok_stub); }
        unsafe { std::env::set_var("ARISO_ROOT", tmp.path()); }
        let (r1, h1) = finalize_core(
            tmp.path(), b"aaa".to_vec(), "T".into(), "2026-06-02T10:00:00.000Z".into(), 30,
        ).await.unwrap();
        h1.await.unwrap();

        // Block the vault: replace `Attachments/` with a file so ensure_vault's
        // create_dir_all fails (the target's audio moves aside, untouched).
        let attachments = crate::vault::attachments_dir(&crate::vault::vault_root().unwrap());
        std::fs::rename(&attachments, tmp.path().join("attachments-aside")).unwrap();
        std::fs::write(&attachments, b"x").unwrap();

        let fail_stub = write_stub(tmp.path(), StubBehavior::transcribe_failure("model not found"));
        unsafe { std::env::set_var("ARISO_STT_BIN", &fail_stub); }
        let (r2, h2) = finalize_core(
            tmp.path(), b"bbb".to_vec(), "T2".into(), "2026-06-02T10:01:00.000Z".into(), 15,
        ).await.unwrap();
        assert_eq!(r2.status, RecordingStatus::Transcribing);
        assert_eq!(r2.id, r1.id);
        h2.await.unwrap();
        unsafe { std::env::remove_var("ARISO_STT_BIN"); }

        let dir2 = crate::storage::recordings_dir(tmp.path()).join("2026-06-02T10-01-00Z");
        let meta2 = crate::storage::read_meta(&dir2).unwrap();
        assert_eq!(meta2.status, RecordingStatus::PendingModels);
        assert!(meta2.audio_file.is_none(), "vault-less clip must use legacy audio path");
        assert_eq!(std::fs::read(dir2.join("recording.mp3")).unwrap(), b"bbb");

        unsafe { std::env::remove_var("ARISO_ROOT"); }
    }

    /// An explicit append whose target id equals the clip's own id (both start
    /// in the same second), with the model missing, must not overwrite the
    /// target: its `meta.json` and audio stay exactly as they were, and the
    /// clip's audio is still kept somewhere new.
    #[tokio::test]
    async fn append_with_missing_model_never_overwrites_same_id_target() {
        let tmp = tempfile::tempdir().unwrap();
        let ok_stub = clip_stub(tmp.path());
        unsafe { std::env::set_var("ARISO_STT_BIN", &ok_stub); }
        unsafe { std::env::set_var("ARISO_ROOT", tmp.path()); }
        let (r1, h1) = finalize_core(
            tmp.path(), b"aaa".to_vec(), "T".into(), "2026-06-02T10:00:00.000Z".into(), 30,
        ).await.unwrap();
        h1.await.unwrap();
        let dir1 = crate::storage::recordings_dir(tmp.path()).join(&r1.id);
        let meta_before = std::fs::read(dir1.join("meta.json")).unwrap();
        let target_audio = crate::storage::read_meta(&dir1).unwrap().audio_file.unwrap();

        let fail_stub = write_stub(tmp.path(), StubBehavior::transcribe_failure("model not found"));
        unsafe { std::env::set_var("ARISO_STT_BIN", &fail_stub); }
        let clip_created_at = "2026-06-02T10:00:00.500Z";
        assert_eq!(crate::storage::sanitize_iso_to_id(clip_created_at), r1.id);
        let res = finalize_core_with_target(
            tmp.path(), b"bbb".to_vec(), "T2".into(), clip_created_at.into(), 15,
            Some(r1.id.clone()), false,
        ).await;
        // The clip's STT runs in the background (issue #521): the collision
        // surfaces there, after the synchronous call already returned.
        let (_, handle) = res.unwrap();
        handle.await.unwrap();
        unsafe { std::env::remove_var("ARISO_STT_BIN"); }

        // Target untouched: same meta bytes, same audio file and contents.
        assert_eq!(std::fs::read(dir1.join("meta.json")).unwrap(), meta_before);
        assert_eq!(crate::vault::read_audio(&target_audio).unwrap(), b"aaa");

        // The clip's audio survives under a new vault attachment.
        let attachments = crate::vault::attachments_dir(&crate::vault::vault_root().unwrap());
        let kept = std::fs::read_dir(&attachments).unwrap().any(|e| {
            let p = e.unwrap().path();
            p.file_name().and_then(|n| n.to_str()) != Some(target_audio.as_str())
                && std::fs::read(&p).map(|b| b == b"bbb").unwrap_or(false)
        });
        assert!(kept, "clip audio must be kept in the vault");

        unsafe { std::env::remove_var("ARISO_ROOT"); }
    }

    #[test]
    fn save_failed_clip_falls_back_to_local_dir_when_vault_unavailable() {
        let tmp = tempfile::tempdir().unwrap();
        unsafe { std::env::set_var("ARISO_ROOT", tmp.path()); }
        // Block the vault: make `<ariso_root>/vault` a file so ensure_vault's
        // create_dir_all(vault/Attachments) fails, while the recording dir (a
        // sibling under recordings/) is still created fine.
        std::fs::write(crate::vault::vault_root().unwrap(), b"x").unwrap();

        save_failed_clip(tmp.path(), b"clipbytes", "T", "2026-06-02T10:00:00.000Z", 15, "boom");

        // The Failed record is still written despite the vault being unavailable
        // — bailing early here would lose the clip entirely.
        let dir = crate::storage::recordings_dir(tmp.path()).join("2026-06-02T10-00-00Z");
        let meta = crate::storage::read_meta(&dir).unwrap();
        assert_eq!(meta.status, RecordingStatus::Failed);
        assert_eq!(meta.error.as_deref(), Some("boom"));
        // Audio falls back to the legacy local path (audio_file: None → read from
        // `<dir>/recording.mp3`).
        assert!(meta.audio_file.is_none(), "vault-less clip must use legacy audio path");
        assert_eq!(std::fs::read(dir.join("recording.mp3")).unwrap(), b"clipbytes");

        unsafe { std::env::remove_var("ARISO_ROOT"); }
    }

    #[tokio::test]
    async fn append_falls_back_to_fresh_when_target_segments_corrupt() {
        let tmp = tempfile::tempdir().unwrap();
        let stub = clip_stub(tmp.path());
        unsafe { std::env::set_var("ARISO_STT_BIN", &stub); }
        unsafe { std::env::set_var("ARISO_ROOT", tmp.path()); }

        // First recording: 30s, ends 10:00:30.
        let (r1, h1) = finalize_core(
            tmp.path(), b"aaa".to_vec(), "T".into(), "2026-06-02T10:00:00.000Z".into(), 30,
        ).await.unwrap();
        h1.await.unwrap();

        // Corrupt the target's segments.json so `read_segments` returns Err,
        // simulating on-disk corruption rather than a missing pre-feature sidecar.
        let dir1 = crate::storage::recordings_dir(tmp.path()).join(&r1.id);
        std::fs::write(dir1.join("segments.json"), b"not json").unwrap();

        // Second clip starts 10:01:00 (within the append window) — should fall
        // back to a fresh recording rather than lose the clip's audio.
        let (r2, h2) = finalize_core(
            tmp.path(), b"bbb".to_vec(), "T2".into(), "2026-06-02T10:01:00.000Z".into(), 15,
        ).await.unwrap();
        h2.await.unwrap();
        unsafe { std::env::remove_var("ARISO_STT_BIN"); }

        // Did NOT append: a second recording directory now exists, keyed by the
        // clip's own created_at.
        assert_ne!(r2.id, r1.id);
        assert_eq!(r2.id, "2026-06-02T10-01-00Z");
        let count = std::fs::read_dir(crate::storage::recordings_dir(tmp.path())).unwrap()
            .filter(|e| e.as_ref().unwrap().path().is_dir()).count();
        assert_eq!(count, 2);

        // The clip's audio is preserved as its own fresh recording in the vault.
        let dir2 = crate::storage::recordings_dir(tmp.path()).join(&r2.id);
        let meta2 = crate::storage::read_meta(&dir2).unwrap();
        assert_eq!(crate::vault::read_audio(meta2.audio_file.as_ref().unwrap()).unwrap(), b"bbb");
        assert_eq!(meta2.status, RecordingStatus::Done);
        unsafe { std::env::remove_var("ARISO_ROOT"); }
    }

    #[tokio::test]
    async fn append_clears_prior_notes_error() {
        let tmp = tempfile::tempdir().unwrap();
        let stub = clip_stub(tmp.path());
        unsafe { std::env::set_var("ARISO_STT_BIN", &stub); }
        unsafe { std::env::set_var("ARISO_ROOT", tmp.path()); }

        // First recording: 30s, ends 10:00:30.
        let (r1, h1) = finalize_core(
            tmp.path(), b"aaa".to_vec(), "T".into(), "2026-06-02T10:00:00.000Z".into(), 30,
        ).await.unwrap();
        h1.await.unwrap();

        // Seed a prior notes failure on the target, as if an earlier notes
        // generation attempt had failed.
        let dir = crate::storage::recordings_dir(tmp.path()).join(&r1.id);
        let mut meta = storage::read_meta(&dir).unwrap();
        meta.notes_error = Some("prior notes failure".into());
        storage::write_meta(&dir, &meta).unwrap();

        // Second recording within window → appends and regenerates notes.
        let (r2, h2) = finalize_core(
            tmp.path(), b"bbb".to_vec(), "T2".into(), "2026-06-02T10:01:00.000Z".into(), 15,
        ).await.unwrap();
        h2.await.unwrap();
        unsafe { std::env::remove_var("ARISO_STT_BIN"); }
        unsafe { std::env::remove_var("ARISO_ROOT"); }

        assert_eq!(r2.id, r1.id);
        let meta = storage::read_meta(&dir).unwrap();
        assert!(meta.notes_error.is_none(), "append must clear a stale notes_error");
    }

    #[tokio::test]
    async fn retry_notes_errors_without_transcript() {
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path();
        let id = "2026-06-02T14-30-05Z";
        let dir = storage::create_recording_dir(root, id).unwrap();
        let meta = RecordingMeta {
            id: id.into(), title: "T".into(), created_at: "2026-06-02T14:30:05Z".into(),
            duration_seconds: 5, status: RecordingStatus::Done, language: None,
            participants: vec![], model_version: None, error: None, notes_error: None,
            last_clip_end_at: None, audio_file: None, notes_written: None,
            notes_in_progress: false, title_is_default: false, preview: None,
        notes_model: None,
        };
        storage::write_meta(&dir, &meta).unwrap();

        let err = retry_notes_core(root, id).await.unwrap_err();
        assert!(err.contains("transcript"), "got: {err}");
    }

    #[test]
    fn transcript_changed_detects_difference() {
        assert!(!transcript_changed(&Some(b"a".to_vec()), &Some(b"a".to_vec())));
        assert!(transcript_changed(&Some(b"a".to_vec()), &Some(b"b".to_vec())));
        assert!(transcript_changed(&Some(b"a".to_vec()), &None));
    }

    #[tokio::test]
    async fn notes_discarded_when_transcript_changes_midflight() {
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path();
        let id = "2026-06-02T10-00-00Z";
        let dir = storage::create_recording_dir(root, id).unwrap();
        std::fs::write(dir.join("transcript.md"), b"original").unwrap();
        let meta = RecordingMeta {
            id: id.into(), title: "T".into(), created_at: "2026-06-02T10:00:00Z".into(),
            duration_seconds: 5, status: RecordingStatus::Done, language: None,
            participants: vec![], model_version: None, error: None, notes_error: None,
            last_clip_end_at: None, audio_file: None, notes_written: None,
            notes_in_progress: false, title_is_default: false, preview: None,
        notes_model: None,
        };
        storage::write_meta(&dir, &meta).unwrap();

        // Simulate an append landing while notes are generating so process_notes
        // must recognize that its output is stale and discard it.
        let stub = write_stub(
            root,
            StubBehavior::notes_only(StubOutcome::success("# Notes"))
                .replacing_transcript("changed"),
        );
        unsafe { std::env::set_var("ARISO_STT_BIN", &stub); }

        // process_notes takes (dir, models, meta). $3 is the --transcript path arg.
        process_notes(dir.clone(), storage::models_dir(root), meta.clone()).await;
        unsafe { std::env::remove_var("ARISO_STT_BIN"); }

        assert!(!dir.join("ari-note.md").exists(), "superseded notes must be discarded");
        assert!(storage::read_meta(&dir).unwrap().notes_error.is_none(), "no stale error written");
    }

    /// A recording directory with a transcript, ready for a notes run.
    fn ready_for_notes(root: &std::path::Path, id: &str) -> (PathBuf, RecordingMeta) {
        let dir = storage::create_recording_dir(root, id).unwrap();
        std::fs::write(dir.join("transcript.md"), b"Alice: ship it.\nBob: agreed.").unwrap();
        let meta = RecordingMeta {
            id: id.into(),
            title: "T".into(),
            created_at: "2026-06-02T10:00:00Z".into(),
            duration_seconds: 5,
            status: RecordingStatus::Done,
            language: None,
            participants: vec![],
            model_version: None,
            error: None,
            notes_error: None,
            last_clip_end_at: None,
            audio_file: None,
            notes_written: None,
            notes_in_progress: true,
            title_is_default: false,
            preview: None,
            notes_model: None,
        };
        storage::write_meta(&dir, &meta).unwrap();
        (dir, meta)
    }

    #[tokio::test]
    async fn notes_from_the_on_device_model_are_tagged_as_local() {
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path();
        let (dir, meta) = ready_for_notes(root, "2026-06-02T10-00-00Z");
        let stub = write_stub(
            root,
            StubBehavior::notes_only(StubOutcome::success("# Notes")),
        );
        unsafe { std::env::set_var("ARISO_STT_BIN", &stub) };
        crate::notes_model::set_selected(crate::notes_model::default_model());

        process_notes(dir.clone(), storage::models_dir(root), meta).await;
        unsafe { std::env::remove_var("ARISO_STT_BIN") };

        let written = storage::read_meta(&dir).unwrap();
        assert_eq!(
            written.notes_model.as_deref(),
            Some("local:gemma-3-1b-it-qat-4bit")
        );
        assert!(written.notes_error.is_none());
    }

    #[tokio::test]
    async fn a_remote_model_writes_the_notes_and_signs_them() {
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path();
        let (dir, meta) = ready_for_notes(root, "2026-06-02T10-00-00Z");
        crate::remote_notes::testing::install_crypto_provider();
        let (base, server) = crate::remote_notes::testing::stub_provider(
            200,
            r###"{"choices":[{"message":{"content":"{\"title\":\"T\",\"notes\":\"## Summary\"}"}}]}"###,
        )
        .await;
        crate::remote_notes::testing::set_base_url(&base);
        crate::credentials::testing::set_key(crate::credentials::RemoteProvider::OpenAi, "sk-test");
        crate::notes_model::set_selected(crate::notes_model::NotesModelId::Remote {
            provider: crate::credentials::RemoteProvider::OpenAi,
            id: "gpt-5.1".into(),
        });

        process_notes(dir.clone(), storage::models_dir(root), meta).await;
        let seen = server.await.unwrap();
        crate::remote_notes::testing::clear_base_url();
        crate::credentials::testing::clear_keys();
        crate::notes_model::set_selected(crate::notes_model::default_model());

        // The transcript went to the provider, and the note records which model
        // wrote it.
        let sent = serde_json::to_string(&seen.body).unwrap();
        assert!(sent.contains("Alice: ship it."), "transcript was not sent");
        let written = storage::read_meta(&dir).unwrap();
        assert_eq!(written.notes_model.as_deref(), Some("openai:gpt-5.1"));
        assert!(written.notes_error.is_none(), "{:?}", written.notes_error);
    }

    #[tokio::test]
    async fn a_remote_model_with_no_key_fails_before_any_request() {
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path();
        let (dir, meta) = ready_for_notes(root, "2026-06-02T10-00-00Z");
        crate::credentials::testing::clear_keys();
        // Point the module at an address nothing is listening on: reaching the
        // network at all would fail the test with a connection error instead.
        crate::remote_notes::testing::set_base_url("http://127.0.0.1:1");
        crate::notes_model::set_selected(crate::notes_model::NotesModelId::Remote {
            provider: crate::credentials::RemoteProvider::Anthropic,
            id: "claude-haiku-4-5".into(),
        });

        process_notes(dir.clone(), storage::models_dir(root), meta).await;
        crate::remote_notes::testing::clear_base_url();
        crate::credentials::testing::clear_keys();
        crate::notes_model::set_selected(crate::notes_model::default_model());

        let written = storage::read_meta(&dir).unwrap();
        let err = written.notes_error.expect("a missing key must be reported");
        assert!(err.to_lowercase().contains("key"), "unhelpful error: {err}");
        assert!(written.notes_model.is_none(), "no model wrote these notes");
        assert!(!written.notes_in_progress);
        // The transcript is the expensive artifact; it survives a notes failure.
        assert!(dir.join("transcript.md").exists());
    }

    #[tokio::test]
    async fn a_failed_remote_run_leaves_no_model_claim() {
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path();
        let (dir, meta) = ready_for_notes(root, "2026-06-02T10-00-00Z");
        crate::remote_notes::testing::install_crypto_provider();
        let (base, server) =
            crate::remote_notes::testing::stub_provider(500, r###"{"error":"boom"}"###).await;
        crate::remote_notes::testing::set_base_url(&base);
        crate::credentials::testing::set_key(crate::credentials::RemoteProvider::OpenAi, "sk-test");
        crate::notes_model::set_selected(crate::notes_model::NotesModelId::Remote {
            provider: crate::credentials::RemoteProvider::OpenAi,
            id: "gpt-5.1".into(),
        });

        process_notes(dir.clone(), storage::models_dir(root), meta).await;
        let _ = server.await;
        crate::remote_notes::testing::clear_base_url();
        crate::credentials::testing::clear_keys();
        crate::notes_model::set_selected(crate::notes_model::default_model());

        let written = storage::read_meta(&dir).unwrap();
        assert!(written.notes_error.is_some());
        assert!(written.notes_model.is_none(), "a failed run wrote no notes");
    }

    #[tokio::test]
    async fn fresh_recording_stores_audio_in_vault_only() {
        let tmp = tempfile::tempdir().unwrap();
        unsafe { std::env::set_var("ARISO_ROOT", tmp.path()); }
        let root = tmp.path().to_path_buf();
        let stub = clip_stub(tmp.path());
        unsafe { std::env::set_var("ARISO_STT_BIN", &stub); }

        let (res, notes_handle) = finalize_core(
            &root, b"audiobytes".to_vec(), "Team Standup".into(), "2026-06-02T10:00:00Z".into(), 1,
        ).await.unwrap();
        notes_handle.await.unwrap();
        unsafe { std::env::remove_var("ARISO_STT_BIN"); }

        let dir = storage::recordings_dir(&root).join(&res.id);
        let meta = storage::read_meta(&dir).unwrap();
        let audio_file = meta.audio_file.clone().expect("audio_file set");
        assert_eq!(audio_file, "2026-06-02 Team Standup.mp3");
        assert_eq!(crate::vault::read_audio(&audio_file).unwrap(), b"audiobytes");
        assert!(!dir.join("recording.mp3").exists(), "no ~/.ariso audio copy");
        unsafe { std::env::remove_var("ARISO_ROOT"); }
    }

    #[tokio::test]
    async fn append_concatenates_audio_in_vault() {
        let tmp = tempfile::tempdir().unwrap();
        unsafe { std::env::set_var("ARISO_ROOT", tmp.path()); }
        let root = tmp.path().to_path_buf();
        let stub = clip_stub(tmp.path());
        unsafe { std::env::set_var("ARISO_STT_BIN", &stub); }
        // First clip → fresh recording.
        let (r1, h1) = finalize_core(
            &root, b"AAAA".to_vec(), "Chat".into(), "2026-06-02T10:00:00Z".into(), 1,
        ).await.unwrap();
        h1.await.unwrap();
        // Second clip within the append window → merges into r1.
        let (r2, h2) = finalize_core(
            &root, b"BBBB".to_vec(), "Chat".into(), "2026-06-02T10:00:30Z".into(), 1,
        ).await.unwrap();
        h2.await.unwrap();
        unsafe { std::env::remove_var("ARISO_STT_BIN"); }
        assert_eq!(r1.id, r2.id, "second clip appended to the first");

        let dir = storage::recordings_dir(&root).join(&r2.id);
        let meta = storage::read_meta(&dir).unwrap();
        assert_eq!(crate::vault::read_audio(meta.audio_file.as_ref().unwrap()).unwrap(), b"AAAABBBB");
        assert!(!dir.join("recording.mp3").exists());
        unsafe { std::env::remove_var("ARISO_ROOT"); }
    }

    #[tokio::test]
    async fn retry_reads_audio_from_vault() {
        let tmp = tempfile::tempdir().unwrap();
        unsafe { std::env::set_var("ARISO_ROOT", tmp.path()); }
        let root = tmp.path().to_path_buf();
        let stub = clip_stub(tmp.path());
        unsafe { std::env::set_var("ARISO_STT_BIN", &stub); }
        let (res, h) = finalize_core(
            &root, b"origaudio".to_vec(), "Sync".into(), "2026-06-02T10:00:00Z".into(), 1,
        ).await.unwrap();
        h.await.unwrap();
        // Retry should re-run using the vault audio without error.
        let (res2, h2) = retry_transcription_core(&root, &res.id).await.unwrap();
        h2.await.unwrap();
        unsafe { std::env::remove_var("ARISO_STT_BIN"); }
        assert_eq!(res2.id, res.id);
        let meta = storage::read_meta(&storage::recordings_dir(&root).join(&res.id)).unwrap();
        assert_eq!(crate::vault::read_audio(meta.audio_file.as_ref().unwrap()).unwrap(), b"origaudio");
        // Retry must REUSE the original attachment, not orphan a duplicate.
        assert_eq!(meta.audio_file.as_deref(), Some("2026-06-02 Sync.mp3"));
        let attachments = crate::vault::attachments_dir(&crate::vault::vault_root().unwrap());
        let count = std::fs::read_dir(&attachments).unwrap().count();
        assert_eq!(count, 1, "retry must not orphan a duplicate attachment");
        unsafe { std::env::remove_var("ARISO_ROOT"); }
    }

    #[test]
    fn generated_title_skipped_when_not_default() {
        let mut meta = RecordingMeta {
            id: "2026-06-02T14-30-05Z".into(),
            title: "User Title".into(),
            created_at: "2026-06-02T14:30:05.000Z".into(),
            duration_seconds: 12,
            status: RecordingStatus::Done,
            language: None,
            participants: vec![],
            model_version: None,
            error: None,
            notes_error: None,
            last_clip_end_at: None,
            audio_file: Some("2026-06-02 User Title.mp3".into()),
            notes_written: None,
            notes_in_progress: false,
            title_is_default: false,
            preview: None,
        notes_model: None,
        };
        maybe_apply_generated_title(&mut meta, "2026-06-02 User Title.mp3", Some("Generated".into()));
        assert_eq!(meta.title, "User Title");
        assert!(!meta.title_is_default);
    }

    #[test]
    fn generated_title_skipped_when_blank() {
        let mut meta = RecordingMeta {
            id: "2026-06-02T14-30-05Z".into(),
            title: "Mon Jul 6 @ 959AM".into(),
            created_at: "2026-06-02T14:30:05.000Z".into(),
            duration_seconds: 12,
            status: RecordingStatus::Done,
            language: None,
            participants: vec![],
            model_version: None,
            error: None,
            notes_error: None,
            last_clip_end_at: None,
            audio_file: Some("2026-06-02 default.mp3".into()),
            notes_written: None,
            notes_in_progress: false,
            title_is_default: true,
            preview: None,
        notes_model: None,
        };
        maybe_apply_generated_title(&mut meta, "2026-06-02 default.mp3", None);
        assert_eq!(meta.title, "Mon Jul 6 @ 959AM");
        assert!(meta.title_is_default);
    }

    #[test]
    fn generated_title_skipped_when_whitespace() {
        let mut meta = RecordingMeta {
            id: "2026-06-02T14-30-05Z".into(),
            title: "Mon Jul 6 @ 959AM".into(),
            created_at: "2026-06-02T14:30:05.000Z".into(),
            duration_seconds: 12,
            status: RecordingStatus::Done,
            language: None,
            participants: vec![],
            model_version: None,
            error: None,
            notes_error: None,
            last_clip_end_at: None,
            audio_file: Some("2026-06-02 default.mp3".into()),
            notes_written: None,
            notes_in_progress: false,
            title_is_default: true,
            preview: None,
        notes_model: None,
        };
        maybe_apply_generated_title(&mut meta, "2026-06-02 default.mp3", Some("   ".to_string()));
        assert_eq!(meta.title, "Mon Jul 6 @ 959AM");
        assert!(meta.title_is_default);
    }

    #[tokio::test]
    async fn notes_regenerate_default_title_and_rename_vault_note() {
        let tmp = tempfile::tempdir().unwrap();
        let asr = r#"{"language":"en","durationSeconds":12.0,"segments":[{"speaker":"model-speaker-0","text":"hi","start":0.0,"end":1.0}]}"#;
        let stub = write_stub(
            tmp.path(),
            StubBehavior::transcribe_success(asr).with_notes(StubOutcome::success(
                r###"{"title":"Budget Planning","notes":"## Summary body"}"###,
            )),
        );
        unsafe { std::env::set_var("ARISO_STT_BIN", &stub); }
        unsafe { std::env::set_var("ARISO_ROOT", tmp.path()); }

        let (res, notes_handle) = finalize_core(
            tmp.path(), b"audio".to_vec(),
            "Mon Jul 6 @ 959AM".into(), "2026-06-02T14:30:05.000Z".into(), 12,
        ).await.unwrap();
        notes_handle.await.unwrap();
        unsafe { std::env::remove_var("ARISO_STT_BIN"); }

        let dir = crate::storage::recordings_dir(tmp.path()).join(&res.id);
        let meta = read_meta(&dir).unwrap();
        assert_eq!(meta.title, "Budget Planning");
        assert!(!meta.title_is_default);
        assert_eq!(meta.audio_file.as_deref(), Some("2026-06-02 Budget Planning.mp3"));
        // The vault note file was renamed to the generated-title basename.
        let vault = crate::vault::vault_root().unwrap();
        assert!(
            vault.join("2026-06-02 Budget Planning.md").exists(),
            "expected renamed vault note; vault had: {:?}",
            std::fs::read_dir(&vault).unwrap().map(|e| e.unwrap().file_name()).collect::<Vec<_>>()
        );
        unsafe { std::env::remove_var("ARISO_ROOT"); }
    }

    /// A rename that lands while notes are running must survive the notes
    /// commit. `process_notes` writes the meta snapshot it captured at spawn, so
    /// without a re-read the rename is reverted and `audio_file` points at a
    /// file the rename already moved.
    ///
    /// Issue #521 moved `finalize_core`'s return point to before transcription
    /// even starts, so this can no longer be raced in against that return the
    /// way it originally was: the per-recording lock now covers the whole
    /// background transcription pass, and a real `rename_local_recording`
    /// call landing in that window would simply block on it (see its own doc
    /// comment) rather than race a half-finished write. The bug this guards
    /// against is specifically in `process_notes`'s own commit, so it's
    /// exercised directly here — with a deliberately stale snapshot — rather
    /// than through `finalize_core`'s timing.
    #[tokio::test]
    async fn notes_commit_keeps_a_rename_that_landed_mid_run() {
        let tmp = tempfile::tempdir().unwrap();
        let json = r#"{"language":"en","durationSeconds":1.0,"segments":[{"speaker":"model-speaker-0","text":"hello there","start":0.0,"end":1.0}]}"#;
        let stub = write_stub(tmp.path(), StubBehavior::transcribe_success(json));
        unsafe { std::env::set_var("ARISO_STT_BIN", &stub); }
        unsafe { std::env::set_var("ARISO_ROOT", tmp.path()); }

        let (res, handle) = finalize_core(
            tmp.path(), b"audio".to_vec(),
            "Original".into(), "2026-06-02T14:30:05.000Z".into(), 12,
        ).await.unwrap();
        handle.await.unwrap();
        let dir = crate::storage::recordings_dir(tmp.path()).join(&res.id);

        // The snapshot a second notes run would have captured at spawn —
        // stale as soon as the rename below lands.
        let stale_meta = read_meta(&dir).unwrap();

        // Rename between that (simulated) spawn and the commit: mutate
        // meta.json directly, exactly as `rename_local_recording` does.
        let mut renamed = stale_meta.clone();
        renamed.title = "User Chosen".into();
        renamed.title_is_default = false;
        crate::storage::write_meta(&dir, &renamed).unwrap();

        let models = crate::storage::models_dir(tmp.path());
        process_notes(dir.clone(), models, stale_meta).await;
        unsafe { std::env::remove_var("ARISO_STT_BIN"); }
        unsafe { std::env::remove_var("ARISO_ROOT"); }

        let meta = read_meta(&dir).unwrap();
        assert_eq!(meta.title, "User Chosen", "the rename must survive");
        assert!(!meta.title_is_default);
        assert!(meta.notes_written.is_some(), "notes still committed");
    }

    /// A synthetic MPEG-1 Layer III chunk of `frames` frames (128 kbps, 44.1 kHz,
    /// mono): 417 bytes and 26.122 ms each. Matches `storage::mp3_duration_ms`.
    fn mp3_chunk(frames: usize) -> Vec<u8> {
        let mut out = Vec::new();
        for _ in 0..frames {
            out.extend_from_slice(&[0xFF, 0xFB, 0x90, 0xC0]);
            out.extend(std::iter::repeat_n(0u8, 417 - 4));
        }
        out
    }

    /// Write the capture-start stub `meta.json` the way `local_begin_recording`
    /// does, so checkpoint tests start from the real on-disk state.
    fn write_stub_meta(root: &Path, id: &str, created_at: &str, title: &str) -> PathBuf {
        let dir = storage::create_recording_dir(root, id).unwrap();
        let meta = RecordingMeta {
            id: id.into(),
            title: title.into(),
            created_at: created_at.into(),
            duration_seconds: 0,
            status: RecordingStatus::Recording,
            language: None,
            participants: vec![],
            model_version: None,
            error: None,
            notes_error: None,
            last_clip_end_at: None,
            audio_file: None,
            notes_written: None,
            title_is_default: true,
            notes_in_progress: false,
            preview: None,
        notes_model: None,
        };
        storage::write_meta(&dir, &meta).unwrap();
        dir
    }

    #[tokio::test]
    async fn first_checkpoint_persists_audio_and_creates_the_attachment() {
        let tmp = tempfile::tempdir().unwrap();
        unsafe { std::env::set_var("ARISO_ROOT", tmp.path()); }
        let dir = write_stub_meta(tmp.path(), "2026-06-02T14-30-05Z", "2026-06-02T14:30:05.000Z", "T");
        let chunk = mp3_chunk(100);

        let (res, _notes) = checkpoint_core(
            tmp.path(), "2026-06-02T14-30-05Z", "2026-06-02T14:30:05.000Z", "T", 0, &chunk,
        ).await.unwrap();

        assert_eq!(res.ingested_bytes, chunk.len() as u64);
        assert!(!res.stale);
        let meta = read_meta(&dir).unwrap();
        assert_eq!(meta.status, RecordingStatus::Recording, "still capturing");
        let audio_file = meta.audio_file.expect("attachment named on first checkpoint");
        // Vault reads resolve via ARISO_ROOT, so it must stay set until every
        // vault-touching assertion below has run.
        assert_eq!(crate::vault::read_audio(&audio_file).unwrap(), chunk);
        unsafe { std::env::remove_var("ARISO_ROOT"); }
        let preview = meta.preview.expect("preview state written");
        assert_eq!(preview.bytes_ingested, chunk.len() as u64);
        assert_eq!(preview.duration_ms, 2612); // 100 frames
        assert_eq!(meta.duration_seconds, 2);
    }

    #[tokio::test]
    async fn checkpoint_creates_the_stub_when_meta_is_missing() {
        let tmp = tempfile::tempdir().unwrap();
        unsafe { std::env::set_var("ARISO_ROOT", tmp.path()); }
        let (res, _notes) = checkpoint_core(
            tmp.path(), "2026-06-02T14-30-05Z", "2026-06-02T14:30:05.000Z", "My Title", 0,
            &mp3_chunk(10),
        ).await.unwrap();
        unsafe { std::env::remove_var("ARISO_ROOT"); }

        assert!(!res.stale);
        let dir = storage::recordings_dir(tmp.path()).join("2026-06-02T14-30-05Z");
        let meta = read_meta(&dir).unwrap();
        assert_eq!(meta.title, "My Title");
        assert_eq!(meta.status, RecordingStatus::Recording);
        assert!(meta.title_is_default);
    }

    #[tokio::test]
    async fn checkpoint_appends_successive_chunks_and_accumulates_duration() {
        let tmp = tempfile::tempdir().unwrap();
        unsafe { std::env::set_var("ARISO_ROOT", tmp.path()); }
        let dir = write_stub_meta(tmp.path(), "2026-06-02T14-30-05Z", "2026-06-02T14:30:05.000Z", "T");
        let a = mp3_chunk(50);
        let b = mp3_chunk(50);

        checkpoint_core(tmp.path(), "2026-06-02T14-30-05Z", "2026-06-02T14:30:05.000Z", "T", 0, &a)
            .await.unwrap();
        let (res, _notes) = checkpoint_core(
            tmp.path(), "2026-06-02T14-30-05Z", "2026-06-02T14:30:05.000Z", "T",
            a.len() as u64, &b,
        ).await.unwrap();

        assert_eq!(res.ingested_bytes, (a.len() + b.len()) as u64);
        let meta = read_meta(&dir).unwrap();
        let mut expected = a.clone();
        expected.extend_from_slice(&b);
        assert_eq!(crate::vault::read_audio(meta.audio_file.as_ref().unwrap()).unwrap(), expected);
        unsafe { std::env::remove_var("ARISO_ROOT"); }
        assert_eq!(meta.preview.unwrap().duration_ms, 2612);
    }

    #[tokio::test]
    async fn a_duplicate_checkpoint_is_a_no_op() {
        let tmp = tempfile::tempdir().unwrap();
        unsafe { std::env::set_var("ARISO_ROOT", tmp.path()); }
        let dir = write_stub_meta(tmp.path(), "2026-06-02T14-30-05Z", "2026-06-02T14:30:05.000Z", "T");
        let a = mp3_chunk(50);
        checkpoint_core(tmp.path(), "2026-06-02T14-30-05Z", "2026-06-02T14:30:05.000Z", "T", 0, &a)
            .await.unwrap();
        // The frontend never saw the reply and resent the same chunk.
        let (res, _notes) = checkpoint_core(
            tmp.path(), "2026-06-02T14-30-05Z", "2026-06-02T14:30:05.000Z", "T", 0, &a,
        ).await.unwrap();

        assert_eq!(res.ingested_bytes, a.len() as u64);
        let meta = read_meta(&dir).unwrap();
        assert_eq!(crate::vault::read_audio(meta.audio_file.as_ref().unwrap()).unwrap(), a);
        unsafe { std::env::remove_var("ARISO_ROOT"); }
        assert_eq!(meta.preview.unwrap().duration_ms, 1306);
    }

    #[tokio::test]
    async fn an_overlapping_checkpoint_appends_only_its_new_suffix() {
        let tmp = tempfile::tempdir().unwrap();
        unsafe { std::env::set_var("ARISO_ROOT", tmp.path()); }
        let dir = write_stub_meta(tmp.path(), "2026-06-02T14-30-05Z", "2026-06-02T14:30:05.000Z", "T");
        let a = mp3_chunk(50);
        checkpoint_core(tmp.path(), "2026-06-02T14-30-05Z", "2026-06-02T14:30:05.000Z", "T", 0, &a)
            .await.unwrap();
        // A resend from 0 that also carries 20 new frames.
        let mut overlapping = a.clone();
        let tail = mp3_chunk(20);
        overlapping.extend_from_slice(&tail);
        let (res, _notes) = checkpoint_core(
            tmp.path(), "2026-06-02T14-30-05Z", "2026-06-02T14:30:05.000Z", "T", 0, &overlapping,
        ).await.unwrap();

        assert_eq!(res.ingested_bytes, overlapping.len() as u64);
        let meta = read_meta(&dir).unwrap();
        assert_eq!(
            crate::vault::read_audio(meta.audio_file.as_ref().unwrap()).unwrap(),
            overlapping,
            "the already-ingested prefix must not be written twice",
        );
        unsafe { std::env::remove_var("ARISO_ROOT"); }
    }

    #[tokio::test]
    async fn a_gap_checkpoint_is_rejected() {
        let tmp = tempfile::tempdir().unwrap();
        unsafe { std::env::set_var("ARISO_ROOT", tmp.path()); }
        write_stub_meta(tmp.path(), "2026-06-02T14-30-05Z", "2026-06-02T14:30:05.000Z", "T");
        let err = checkpoint_core(
            tmp.path(), "2026-06-02T14-30-05Z", "2026-06-02T14:30:05.000Z", "T", 999, &mp3_chunk(5),
        ).await.unwrap_err();
        unsafe { std::env::remove_var("ARISO_ROOT"); }
        assert!(err.contains("gap"), "got: {err}");
    }

    #[tokio::test]
    async fn a_checkpoint_against_a_finalized_recording_is_stale() {
        let tmp = tempfile::tempdir().unwrap();
        unsafe { std::env::set_var("ARISO_ROOT", tmp.path()); }
        let dir = write_stub_meta(tmp.path(), "2026-06-02T14-30-05Z", "2026-06-02T14:30:05.000Z", "T");
        let mut meta = read_meta(&dir).unwrap();
        meta.status = RecordingStatus::Done;
        storage::write_meta(&dir, &meta).unwrap();

        let (res, _notes) = checkpoint_core(
            tmp.path(), "2026-06-02T14-30-05Z", "2026-06-02T14:30:05.000Z", "T", 0, &mp3_chunk(5),
        ).await.unwrap();
        unsafe { std::env::remove_var("ARISO_ROOT"); }

        assert!(res.stale);
        assert!(read_meta(&dir).unwrap().preview.is_none(), "nothing written");
    }

    #[tokio::test]
    async fn checkpoint_rejects_a_traversal_id() {
        let tmp = tempfile::tempdir().unwrap();
        let err = checkpoint_core(tmp.path(), "../escape", "2026-06-02T14:30:05.000Z", "T", 0, b"x")
            .await.unwrap_err();
        assert!(err.contains("invalid recording id"), "got: {err}");
    }

    #[tokio::test]
    async fn checkpoint_offsets_segments_and_renders_the_transcript() {
        let tmp = tempfile::tempdir().unwrap();
        let json = r#"{"language":"en","durationSeconds":1.3,"segments":[{"speaker":"model-speaker-0","text":"first half","start":0.0,"end":1.0}]}"#;
        let stub = write_stub(tmp.path(), StubBehavior::transcribe_success(json));
        unsafe { std::env::set_var("ARISO_STT_BIN", &stub); }
        unsafe { std::env::set_var("ARISO_ROOT", tmp.path()); }
        let dir = write_stub_meta(tmp.path(), "2026-06-02T14-30-05Z", "2026-06-02T14:30:05.000Z", "T");
        let a = mp3_chunk(100); // 2612 ms
        let b = mp3_chunk(100);

        checkpoint_core(tmp.path(), "2026-06-02T14-30-05Z", "2026-06-02T14:30:05.000Z", "T", 0, &a)
            .await.unwrap();
        let (res, _notes) = checkpoint_core(
            tmp.path(), "2026-06-02T14-30-05Z", "2026-06-02T14:30:05.000Z", "T",
            a.len() as u64, &b,
        ).await.unwrap();
        unsafe { std::env::remove_var("ARISO_STT_BIN"); }
        unsafe { std::env::remove_var("ARISO_ROOT"); }

        assert!(res.transcript_updated);
        let seg = storage::read_segments(&dir).unwrap().expect("segments.json");
        assert_eq!(seg.segments.len(), 2);
        assert_eq!(seg.segments[0].speaker, 0);
        assert_eq!(seg.segments[0].start, 0.0);
        // Chunk 2 starts at chunk 1's frame-derived duration, and its speaker
        // ids are offset past chunk 1's so they stay distinct.
        assert_eq!(seg.segments[1].speaker, 1);
        assert!((seg.segments[1].start - 2.612).abs() < 0.001, "{:?}", seg.segments[1]);
        assert_eq!(seg.participants.len(), 2);

        let md = std::fs::read_to_string(dir.join("transcript.md")).unwrap();
        // `offset_participants` shifts ids but COPIES labels, so both chunks
        // render under "Speaker 1" even though their ids differ. That is the
        // spec's accepted preview limitation — cross-checkpoint speaker
        // reconciliation is an explicit non-goal, fixed by the final full pass.
        // Do not "fix" this by relabelling: the append machinery is reused as-is.
        assert_eq!(md.matches("**Speaker 1**").count(), 2, "{md}");
        assert_eq!(md.matches("first half").count(), 2, "{md}");
        let meta = read_meta(&dir).unwrap();
        assert_eq!(meta.preview.unwrap().checkpoints, 2);
        assert_eq!(meta.status, RecordingStatus::Recording);
    }

    #[tokio::test]
    async fn a_failed_chunk_still_persists_audio_and_advances_the_clock() {
        let tmp = tempfile::tempdir().unwrap();
        let stub = write_stub(tmp.path(), StubBehavior::transcribe_failure("chunk boom"));
        unsafe { std::env::set_var("ARISO_STT_BIN", &stub); }
        unsafe { std::env::set_var("ARISO_ROOT", tmp.path()); }
        let dir = write_stub_meta(tmp.path(), "2026-06-02T14-30-05Z", "2026-06-02T14:30:05.000Z", "T");
        let a = mp3_chunk(100);

        let (res, _notes) = checkpoint_core(
            tmp.path(), "2026-06-02T14-30-05Z", "2026-06-02T14:30:05.000Z", "T", 0, &a,
        ).await.unwrap();
        unsafe { std::env::remove_var("ARISO_STT_BIN"); }

        assert!(!res.transcript_updated);
        assert_eq!(res.ingested_bytes, a.len() as u64, "the offset still advances");
        let meta = read_meta(&dir).unwrap();
        // Vault reads resolve via ARISO_ROOT, so it must stay set until every
        // vault-touching assertion below has run.
        assert_eq!(crate::vault::read_audio(meta.audio_file.as_ref().unwrap()).unwrap(), a);
        unsafe { std::env::remove_var("ARISO_ROOT"); }
        let preview = meta.preview.unwrap();
        assert_eq!(preview.duration_ms, 2612);
        assert_eq!(preview.checkpoints, 0);
        assert!(preview.last_error.as_deref().unwrap().contains("chunk boom"));
        assert!(storage::read_segments(&dir).unwrap().is_none(), "segments untouched");
        assert_eq!(meta.status, RecordingStatus::Recording, "never marked Failed");
        assert!(meta.notes_error.is_none(), "a preview failure is not a notes failure");
    }

    #[tokio::test]
    async fn checkpoint_leaves_no_temp_clip_behind() {
        let tmp = tempfile::tempdir().unwrap();
        let json = r#"{"language":"en","durationSeconds":1.0,"segments":[{"speaker":"model-speaker-0","text":"hi","start":0.0,"end":1.0}]}"#;
        let stub = write_stub(tmp.path(), StubBehavior::transcribe_success(json));
        unsafe { std::env::set_var("ARISO_STT_BIN", &stub); }
        unsafe { std::env::set_var("ARISO_ROOT", tmp.path()); }
        let dir = write_stub_meta(tmp.path(), "2026-06-02T14-30-05Z", "2026-06-02T14:30:05.000Z", "T");
        checkpoint_core(tmp.path(), "2026-06-02T14-30-05Z", "2026-06-02T14:30:05.000Z", "T", 0, &mp3_chunk(10))
            .await.unwrap();
        unsafe { std::env::remove_var("ARISO_STT_BIN"); }
        unsafe { std::env::remove_var("ARISO_ROOT"); }
        assert!(!dir.join("checkpoint-clip.mp3").exists());
    }

    /// The end state is unchanged (§ "Goal"): finalizing a checkpointed
    /// recording must produce the same artifacts as finalizing the same full
    /// audio with no checkpoints at all.
    #[tokio::test]
    async fn finalize_after_checkpoints_matches_finalize_without_them() {
        let json = r#"{"language":"en","durationSeconds":5.0,"segments":[{"speaker":"model-speaker-0","text":"hello there","start":0.0,"end":2.0},{"speaker":"model-speaker-1","text":"hi back","start":2.0,"end":4.0}]}"#;
        let a = mp3_chunk(100);
        let b = mp3_chunk(100);
        let mut full = a.clone();
        full.extend_from_slice(&b);

        // (1) Checkpointed, then finalized.
        let checkpointed = tempfile::tempdir().unwrap();
        let stub = write_stub(checkpointed.path(), StubBehavior::transcribe_success(json));
        unsafe { std::env::set_var("ARISO_STT_BIN", &stub); }
        unsafe { std::env::set_var("ARISO_ROOT", checkpointed.path()); }
        write_stub_meta(checkpointed.path(), "2026-06-02T14-30-05Z", "2026-06-02T14:30:05.000Z", "T");
        checkpoint_core(checkpointed.path(), "2026-06-02T14-30-05Z", "2026-06-02T14:30:05.000Z", "T", 0, &a)
            .await.unwrap();
        checkpoint_core(checkpointed.path(), "2026-06-02T14-30-05Z", "2026-06-02T14:30:05.000Z", "T", a.len() as u64, &b)
            .await.unwrap();
        let (res_a, notes_a) = finalize_core(
            checkpointed.path(), full.clone(), "T".into(), "2026-06-02T14:30:05.000Z".into(), 5,
        ).await.unwrap();
        notes_a.await.unwrap();
        let dir_a = storage::recordings_dir(checkpointed.path()).join(&res_a.id);
        let segments_a = std::fs::read_to_string(dir_a.join("segments.json")).unwrap();
        let transcript_a = std::fs::read_to_string(dir_a.join("transcript.md")).unwrap();
        let meta_a = read_meta(&dir_a).unwrap();
        // Vault reads resolve via ARISO_ROOT, so this must run before it is
        // torn down below (and before the second recording repoints it at a
        // different tempdir).
        assert_eq!(
            crate::vault::read_audio(meta_a.audio_file.as_ref().unwrap()).unwrap(),
            full,
            "the checkpoint's attachment is reused, not orphaned",
        );
        unsafe { std::env::remove_var("ARISO_STT_BIN"); }
        unsafe { std::env::remove_var("ARISO_ROOT"); }

        // (2) The same audio, never checkpointed.
        let plain = tempfile::tempdir().unwrap();
        let stub = write_stub(plain.path(), StubBehavior::transcribe_success(json));
        unsafe { std::env::set_var("ARISO_STT_BIN", &stub); }
        unsafe { std::env::set_var("ARISO_ROOT", plain.path()); }
        let (res_b, notes_b) = finalize_core(
            plain.path(), full.clone(), "T".into(), "2026-06-02T14:30:05.000Z".into(), 5,
        ).await.unwrap();
        notes_b.await.unwrap();
        let dir_b = storage::recordings_dir(plain.path()).join(&res_b.id);
        let segments_b = std::fs::read_to_string(dir_b.join("segments.json")).unwrap();
        let transcript_b = std::fs::read_to_string(dir_b.join("transcript.md")).unwrap();
        unsafe { std::env::remove_var("ARISO_STT_BIN"); }
        unsafe { std::env::remove_var("ARISO_ROOT"); }

        assert_eq!(segments_a, segments_b, "segments.json must be byte-identical");
        assert_eq!(transcript_a, transcript_b, "transcript.md must be byte-identical");
        assert!(meta_a.preview.is_none(), "preview state is dropped at Stop");
        assert_eq!(meta_a.status, RecordingStatus::Done);
    }

    #[tokio::test]
    async fn a_checkpoint_refreshes_the_live_notes() {
        let tmp = tempfile::tempdir().unwrap();
        let json = r#"{"language":"en","durationSeconds":1.3,"segments":[{"speaker":"model-speaker-0","text":"ship it friday","start":0.0,"end":1.0}]}"#;
        let stub = write_stub(
            tmp.path(),
            StubBehavior::transcribe_success(json).with_notes(StubOutcome::success("## Summary\nShip Friday.")),
        );
        unsafe { std::env::set_var("ARISO_STT_BIN", &stub); }
        unsafe { std::env::set_var("ARISO_ROOT", tmp.path()); }
        crate::model_manager::mark_llm_ready_for_test(tmp.path());
        let id = "2026-06-02T14-30-05Z";
        let dir = write_stub_meta(tmp.path(), id, "2026-06-02T14:30:05.000Z", "T");

        let (_, notes) = checkpoint_core(tmp.path(), id, "2026-06-02T14:30:05.000Z", "T", 0, &mp3_chunk(50))
            .await
            .unwrap();
        notes.expect("a live-notes run starts after the checkpoint").await.unwrap();
        let note = crate::vault::read_note(id).unwrap();
        unsafe { std::env::remove_var("ARISO_STT_BIN"); }
        unsafe { std::env::remove_var("ARISO_ROOT"); }

        let meta = read_meta(&dir).unwrap();
        assert_eq!(meta.status, RecordingStatus::Recording);
        assert!(meta.notes_written.is_some());
        assert_eq!(note.unwrap().trim(), "## Summary\nShip Friday.");
        assert_eq!(meta.preview.unwrap().notes_cursor, 1);
    }

    #[tokio::test]
    async fn a_stale_checkpoint_starts_no_live_notes() {
        let tmp = tempfile::tempdir().unwrap();
        unsafe { std::env::set_var("ARISO_ROOT", tmp.path()); }
        let id = "2026-06-02T14-30-05Z";
        let dir = write_stub_meta(tmp.path(), id, "2026-06-02T14:30:05.000Z", "T");
        let mut meta = read_meta(&dir).unwrap();
        meta.status = RecordingStatus::Done;
        storage::write_meta(&dir, &meta).unwrap();

        let (res, notes) = checkpoint_core(tmp.path(), id, "2026-06-02T14:30:05.000Z", "T", 0, &mp3_chunk(10))
            .await
            .unwrap();
        unsafe { std::env::remove_var("ARISO_ROOT"); }

        assert!(res.stale);
        assert!(notes.is_none());
    }

    #[tokio::test]
    async fn stop_cancels_live_notes_and_drops_their_summaries() {
        let tmp = tempfile::tempdir().unwrap();
        let json = r#"{"language":"en","durationSeconds":1.0,"segments":[{"speaker":"model-speaker-0","text":"hello","start":0.0,"end":1.0}]}"#;
        let stub = write_stub(tmp.path(), StubBehavior::transcribe_success(json));
        unsafe { std::env::set_var("ARISO_STT_BIN", &stub); }
        unsafe { std::env::set_var("ARISO_ROOT", tmp.path()); }
        let id = "2026-06-02T14-30-05Z";
        let dir = write_stub_meta(tmp.path(), id, "2026-06-02T14:30:05.000Z", "T");
        std::fs::write(dir.join(crate::preview_notes::SUMMARIES_FILE), r#"["- hi"]"#).unwrap();
        // A live-notes run that hasn't finished when the user stops.
        let live = crate::preview_notes::spawn(dir.clone(), id.into()).unwrap();

        let (_, done) = finalize_core(tmp.path(), mp3_chunk(50), "T".into(), "2026-06-02T14:30:05.000Z".into(), 1)
            .await
            .unwrap();
        done.await.unwrap();
        unsafe { std::env::remove_var("ARISO_STT_BIN"); }
        unsafe { std::env::remove_var("ARISO_ROOT"); }

        assert!(live.await.unwrap_err().is_cancelled(), "Stop cancels the live-notes run");
        assert!(!dir.join(crate::preview_notes::SUMMARIES_FILE).exists());
    }

    /// The branch's highest-risk emergent behavior — the recording-lock
    /// ordering between checkpoints and finalize (§2 of the design spec) — is
    /// otherwise never exercised under real contention: every other test drives
    /// checkpoint and finalize strictly sequentially. Here a checkpoint's lock
    /// is held deliberately while Stop (`finalize_core`) runs concurrently, to
    /// prove finalize *blocks* on the lock and then completes correctly,
    /// instead of deadlocking or interleaving with the in-flight checkpoint.
    /// `multi_thread` because a current-thread runtime would only ever advance
    /// the spawned task at the test's own await points, which is too easy to
    /// pass by accident even if the real lock ordering were broken.
    #[tokio::test(flavor = "multi_thread")]
    async fn finalize_blocks_on_a_checkpoint_holding_the_recording_lock() {
        let tmp = tempfile::tempdir().unwrap();
        let json = r#"{"language":"en","durationSeconds":2.0,"segments":[{"speaker":"model-speaker-0","text":"hello there","start":0.0,"end":2.0}]}"#;
        let stub = write_stub(tmp.path(), StubBehavior::transcribe_success(json));
        unsafe { std::env::set_var("ARISO_STT_BIN", &stub); }
        unsafe { std::env::set_var("ARISO_ROOT", tmp.path()); }

        let id = "2026-06-02T14-30-05Z";
        let created_at = "2026-06-02T14:30:05.000Z";
        write_stub_meta(tmp.path(), id, created_at, "T");

        // Simulate a checkpoint in flight: take the exact per-recording lock
        // `fresh_recording_core` waits on, and hold it across the assertions
        // below.
        let guard = get_recording_lock(id).lock_owned().await;

        let root = tmp.path().to_path_buf();
        let full = mp3_chunk(100);
        let mut handle = tokio::spawn(async move {
            finalize_core(&root, full, "T".into(), created_at.into(), 2).await
        });

        // While the lock is held, finalize must be blocked ON the lock — not
        // deadlocked forever, not interleaved with the "checkpoint". A short
        // timeout that is EXPECTED to elapse is how we observe "still blocked"
        // without hanging the test if this assumption is wrong.
        let still_blocked = tokio::time::timeout(Duration::from_millis(300), &mut handle).await;
        assert!(
            still_blocked.is_err(),
            "finalize_core completed while the recording lock was held — \
             it should have been waiting on get_recording_lock"
        );

        // Release the simulated checkpoint's hold on the lock.
        drop(guard);

        // finalize must now actually finish. Wrapped in its own timeout so a
        // real regression (a deadlock, not just slowness) FAILS LOUDLY here
        // instead of hanging the whole suite — a hang reads as CI flake and
        // gets retried instead of fixed.
        let (res, notes) = tokio::time::timeout(Duration::from_secs(10), handle)
            .await
            .expect("finalize_core did not complete after the lock was released — deadlock?")
            .expect("finalize task panicked")
            .expect("finalize_core returned an error");
        notes.await.unwrap();
        unsafe { std::env::remove_var("ARISO_STT_BIN"); }

        let dir = storage::recordings_dir(tmp.path()).join(&res.id);
        let meta = read_meta(&dir).unwrap();
        // Not just "unblocked" — correct: a real finalize, not a truncated or
        // interleaved one.
        assert_eq!(meta.status, RecordingStatus::Done);
        assert!(meta.preview.is_none(), "preview state is dropped at Stop");
        let transcript = std::fs::read_to_string(dir.join("transcript.md")).unwrap();
        assert!(transcript.contains("hello there"), "{transcript}");
        unsafe { std::env::remove_var("ARISO_ROOT"); }
    }

    /// Seed a `Done` recording with one diarized speaker through the real
    /// pipeline, so it has genuine vault audio and `segments.json` for an
    /// append to read back. Returns its id and directory.
    ///
    /// `root` must be `vault::meta_root()`, not the tempdir: these tests also
    /// call `commands::rename_local_speaker`, which resolves the recording
    /// through `meta_root()` rather than taking an explicit root.
    async fn seed_done_recording_with_a_speaker(root: &Path, stub_dir: &Path) -> (String, PathBuf) {
        let stub = clip_stub(stub_dir);
        unsafe { std::env::set_var("ARISO_STT_BIN", &stub); }
        let (res, notes) = finalize_core(
            root, b"aaa".to_vec(), "T".into(), "2026-06-02T10:00:00.000Z".into(), 30,
        ).await.unwrap();
        notes.await.unwrap();
        let dir = storage::recordings_dir(root).join(&res.id);
        assert_eq!(
            read_meta(&dir).unwrap().participants[0].label,
            "Speaker 1",
            "seed should start on the model's default label"
        );
        (res.id, dir)
    }

    /// #420: a local speaker rename issued while a clip append is inside its
    /// STT window was accepted, written to all three files, and then silently
    /// reverted when the append wrote back the `meta`/`segments` it had read
    /// *before* the rename.
    ///
    /// The status guard alone cannot see this: `append_recording_core` flips the
    /// target to `Transcribing` only after STT returns, so it is persisted as
    /// `Done` for the whole window. What closes it is that the append holds
    /// `get_recording_lock(target_id)` across its entire read-STT-write span and
    /// `rename_local_speaker` now takes the same lock before reading `meta` —
    /// which is exactly what this test pins.
    ///
    /// `multi_thread` for the same reason as
    /// `finalize_blocks_on_a_checkpoint_holding_the_recording_lock`: on a
    /// current-thread runtime the spawned tasks only advance at the test's own
    /// await points, which passes too easily even if the locking were broken.
    #[tokio::test(flavor = "multi_thread")]
    async fn rename_during_an_appends_stt_window_is_never_accepted_then_reverted() {
        let tmp = tempfile::tempdir().unwrap();
        unsafe { std::env::set_var("ARISO_ROOT", tmp.path()); }
        let root = crate::vault::meta_root().unwrap();
        let (id, dir) = seed_done_recording_with_a_speaker(&root, tmp.path()).await;

        // A second stub, in its own directory so the seed's payloads are left
        // alone, which parks inside the transcribe branch until released.
        let gate = tmp.path().join("gate");
        std::fs::create_dir_all(&gate).unwrap();
        let gate_guard = SttGateGuard::new(&gate);
        let json = r#"{"language":"en","durationSeconds":3.0,"segments":[{"speaker":"model-speaker-0","text":"second clip","start":0.0,"end":3.0}]}"#;
        let gated = write_stub(&gate, StubBehavior::transcribe_success(json).gating_transcribe());
        unsafe { std::env::set_var("ARISO_STT_BIN", &gated); }

        let target = id.clone();
        let append = tokio::spawn(async move {
            finalize_core_with_target(
                &root, b"bbb".to_vec(), "T2".into(), "2026-06-02T10:01:00.000Z".into(), 15,
                Some(target), false,
            ).await
        });

        // The append is now blocked in STT with the target still `Done` on disk
        // — the exact window the bug lived in.
        wait_for_stt_start(&gate).await;

        let renaming = id.clone();
        let mut rename = tokio::spawn(async move {
            crate::commands::rename_local_speaker(renaming, 0, "Priya".into()).await
        });

        // A short timeout that is EXPECTED to elapse is how we observe "still
        // waiting on the lock" without hanging if that assumption is wrong.
        // Capture the result when it *does* finish, so the handle is never
        // polled twice and the assertions below get to speak for themselves.
        let inside_the_window =
            match tokio::time::timeout(Duration::from_millis(300), &mut rename).await {
                Ok(joined) => Some(joined.expect("rename task panicked")),
                Err(_) => None,
            };

        // The heart of #420. Finishing inside the window is only acceptable as
        // a refusal — an `Ok` here means the rename wrote `meta`/`segments`/
        // `transcript.md` that the append, still holding its pre-rename copies,
        // is about to overwrite. Deliberately phrased as "not Ok" rather than
        // "must block" so a future redesign that refuses outright instead of
        // waiting stays passing; waiting is just what the lock happens to do.
        assert!(
            !matches!(inside_the_window, Some(Ok(_))),
            "rename_local_speaker reported success while an append held the \
             recording lock mid-STT — the append is about to revert it"
        );

        gate_guard.release();

        // Both must finish. Own timeouts so a real deadlock fails loudly here
        // instead of hanging the suite (a hang reads as CI flake, not a bug).
        let (_, notes) = tokio::time::timeout(Duration::from_secs(10), append)
            .await
            .expect("the append did not complete after STT was released — deadlock?")
            .expect("append task panicked")
            .expect("append returned an error");
        let renamed = match inside_the_window {
            Some(result) => result,
            None => tokio::time::timeout(Duration::from_secs(10), rename)
                .await
                .expect("rename did not complete after the append finished — deadlock?")
                .expect("rename task panicked"),
        };
        notes.await.unwrap();
        unsafe { std::env::remove_var("ARISO_STT_BIN"); }

        // Either outcome is legitimate (the issue asks for "blocks, or is
        // refused with a clear message"), and which one happens depends on
        // whether the rename or the append's spawned notes task reaches the
        // released lock first. What must never happen is a reported success
        // that disk then contradicts. Assert the two agree — in all three
        // files the append rewrites.
        let expected = match &renamed {
            Ok(_) => "Priya",
            Err(e) => {
                assert!(
                    e.contains("AI notes are still generating"),
                    "a refusal is fine, but not with this message: {e}"
                );
                "Speaker 1"
            }
        };
        let meta = read_meta(&dir).unwrap();
        assert_eq!(meta.participants[0].label, expected, "meta.json disagrees with the rename's result");
        let seg = storage::read_segments(&dir).unwrap().unwrap();
        assert_eq!(seg.participants[0].label, expected, "segments.json disagrees with the rename's result");
        let md = std::fs::read_to_string(dir.join("transcript.md")).unwrap();
        assert!(md.contains(&format!("**{expected}** [")), "transcript.md disagrees with the rename's result: {md}");

        // And the append itself still landed — serializing must not cost a clip.
        assert_eq!(seg.segments.len(), 2, "both clips stitched into the target");
        assert_eq!(meta.status, RecordingStatus::Done);
        unsafe { std::env::remove_var("ARISO_ROOT"); }
    }

    /// The uncontended half of #420: once a rename has landed, a later clip
    /// append must carry the new label through rather than reverting it to the
    /// model's default. The append rebuilds `meta.participants` from
    /// `segments.json`, so this pins that file as the label's source of truth.
    #[tokio::test]
    async fn a_renamed_speaker_survives_a_later_clip_append() {
        let tmp = tempfile::tempdir().unwrap();
        unsafe { std::env::set_var("ARISO_ROOT", tmp.path()); }
        let root = crate::vault::meta_root().unwrap();
        let (id, dir) = seed_done_recording_with_a_speaker(&root, tmp.path()).await;

        crate::commands::rename_local_speaker(id.clone(), 0, "Priya".into())
            .await
            .unwrap();

        // A second clip inside the append window, stitched onto the renamed target.
        let (res, notes) = finalize_core_with_target(
            &root, b"bbb".to_vec(), "T2".into(), "2026-06-02T10:01:00.000Z".into(), 15,
            Some(id.clone()), false,
        ).await.unwrap();
        notes.await.unwrap();
        unsafe { std::env::remove_var("ARISO_STT_BIN"); }
        assert_eq!(res.id, id, "the clip must have appended, not started a new recording");

        let meta = read_meta(&dir).unwrap();
        assert_eq!(meta.participants[0].label, "Priya", "the rename was reverted in meta.json");
        // The clip's own speaker is offset past the renamed one and keeps its default.
        assert_eq!(meta.participants[1].label, "Speaker 1");
        let seg = storage::read_segments(&dir).unwrap().unwrap();
        assert_eq!(seg.participants[0].label, "Priya", "the rename was reverted in segments.json");
        assert_eq!(seg.segments.len(), 2);
        let md = std::fs::read_to_string(dir.join("transcript.md")).unwrap();
        assert!(md.contains("**Priya** ["), "the rename was reverted in transcript.md: {md}");
        unsafe { std::env::remove_var("ARISO_ROOT"); }
    }
}
