use chrono::{DateTime, Duration, TimeZone, Utc};
use serde::{Deserialize, Serialize};
use std::fs;
use std::path::{Path, PathBuf};

/// A new local recording that starts within this many seconds of the previous
/// one finishing is appended to it rather than started as a separate recording.
pub const APPEND_WINDOW_SECONDS: i64 = 5 * 60;

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "lowercase")]
pub enum RecordingStatus {
    Recording,
    Transcribing,
    Done,
    Failed,
    /// Capture finished and audio is saved, but the on-device STT model isn't
    /// downloaded yet, so transcription hasn't started. Resolved automatically
    /// once the model finishes downloading (`transcribe::retry_recordings_pending_stt`)
    /// — never a manual Retry target.
    #[serde(rename = "pending-models")]
    PendingModels,
}

/// AI-notes generation state, derived from on-disk artifacts. Notes run as a
/// best-effort background task after the transcript completes, so the
/// recording's own `RecordingStatus` stays `Done` regardless; this captures
/// whether the note itself succeeded, is still pending, or failed.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "lowercase")]
pub enum NotesStatus {
    Pending,
    Ready,
    Failed,
    /// Nothing was said in the recording, so notes were deliberately skipped.
    /// Distinct from `Failed`: there is no fault to retry, and the UI names the
    /// empty transcript instead of blaming notes generation.
    #[serde(rename = "empty-transcript")]
    EmptyTranscript,
    /// The transcript exists, but the on-device notes model isn't downloaded
    /// yet. Resolved automatically once it finishes
    /// (`transcribe::retry_recordings_pending_llm`).
    #[serde(rename = "pending-model")]
    PendingModel,
}

/// Reason stored in `meta.notes_error` when a recording carries no speech.
/// `derive_notes_status` recognizes it, so this is the single source of truth
/// linking the skip (in `transcribe`) to the status the UI renders.
pub const NO_SPEECH_NOTES_ERROR: &str =
    "no speech detected in this recording — notes generation skipped";

/// Reason stored in `meta.notes_error` when notes generation was attempted but
/// the on-device notes model isn't downloaded yet. `derive_notes_status`
/// recognizes it and reports `NotesStatus::PendingModel` instead of `Failed`.
pub const MODELS_NOT_READY_NOTES_ERROR: &str =
    "on-device notes model not downloaded yet — notes generation pending";

/// Classify AI-notes generation from the note file's presence, any recorded
/// `notes_error`, and whether a run is currently in flight. An in-flight run
/// outranks a present note: during a checkpointed recording the note on disk is
/// a preview, and the final pass will replace it.
pub fn derive_notes_status(
    has_note: bool,
    notes_error: Option<&str>,
    notes_in_progress: bool,
) -> NotesStatus {
    if notes_in_progress {
        NotesStatus::Pending
    } else if has_note {
        NotesStatus::Ready
    } else if notes_error == Some(NO_SPEECH_NOTES_ERROR) {
        NotesStatus::EmptyTranscript
    } else if notes_error == Some(MODELS_NOT_READY_NOTES_ERROR) {
        NotesStatus::PendingModel
    } else if notes_error.is_some() {
        NotesStatus::Failed
    } else {
        NotesStatus::Pending
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct Participant {
    pub id: u32,
    pub label: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct Segment {
    pub speaker: u32,
    pub text: String,
    pub start: f64,
    pub end: f64,
}

/// Structured transcript persisted alongside `transcript.md`. `transcript.md`
/// is a pure render of this + `meta.json`, so appended clips can be stitched in
/// and the markdown re-rendered cleanly (no markdown surgery).
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct SegmentsFile {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub language: Option<String>,
    #[serde(default)]
    pub participants: Vec<Participant>,
    #[serde(default)]
    pub segments: Vec<Segment>,
}

/// Mid-recording checkpoint state for a Local recording (issue #123). Present
/// only while a recording is being checkpointed; `fresh_recording_core` builds a
/// brand-new `RecordingMeta` at Stop, which drops it, so its absence is exactly
/// "this recording has no preview artifacts to reason about".
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Default)]
#[serde(rename_all = "camelCase")]
pub struct PreviewState {
    /// Bytes of the recorder's mp3 stream already persisted into the vault
    /// attachment. The idempotency key: a chunk ending at or before this is a
    /// duplicate, one starting after it is a gap.
    #[serde(default)]
    pub bytes_ingested: u64,
    /// Duration of those bytes, from `mp3_duration_ms`. The next chunk's segment
    /// time offset.
    #[serde(default)]
    pub duration_ms: u64,
    /// Committed checkpoints. Surfaced to the frontend so an open detail pane
    /// can tell that the transcript grew.
    #[serde(default)]
    pub checkpoints: u32,
    /// Number of segments in `segments.json` already covered by the preview
    /// note. Segments past it are the delta the next preview-notes run merges.
    ///
    /// Paused: preview notes (Task 10) — see issue #123. This field is
    /// written into every checkpointed `meta.json` (always `0`, since nothing
    /// ever advances it) but never read: no preview-notes task exists yet to
    /// consume it. Kept, rather than removed, because it's the seam Task 10
    /// plugs into.
    #[serde(default)]
    pub notes_cursor: usize,
    /// Last checkpoint/preview-notes failure. Deliberately *not* `notes_error`:
    /// a preview failure must not surface as a user-facing "AI Notes failed".
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub last_error: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct RecordingMeta {
    pub id: String,
    pub title: String,
    pub created_at: String,
    pub duration_seconds: u64,
    pub status: RecordingStatus,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub language: Option<String>,
    #[serde(default)]
    pub participants: Vec<Participant>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub model_version: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub notes_error: Option<String>,
    /// Wall-clock end of the most recently appended clip. Set by
    /// `append_recording_core` so that subsequent append-window checks use the
    /// true end instead of the audio-only `created_at + duration_seconds` sum,
    /// which lags behind reality when clips have inter-clip gaps.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub last_clip_end_at: Option<String>,
    /// Basename of this recording's audio attachment in the vault
    /// (`<vault>/Attachments/<audio_file>`). `None` for legacy recordings, whose
    /// audio still lives at `~/.ariso/recordings/<id>/recording.mp3`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub audio_file: Option<String>,
    /// RFC3339 time oats last wrote this recording's note into the vault. `None`
    /// means never generated. Recorded for future use (status refinement / an
    /// auto-regeneration guard); v1 does not branch on it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub notes_written: Option<String>,
    /// True from the moment a notes run is spawned until it writes an outcome.
    /// Without it, a recording that already carries a *preview* note (written
    /// during capture) reads as "notes ready" the instant Stop flips it to
    /// `Done` — the poller stops before the final notes land, and the delete
    /// guard lets the user delete out from under the running pass. A superseded
    /// run leaves the flag to the run that superseded it. Absent on pre-feature
    /// meta.json (migrates to `false`).
    #[serde(default)]
    pub notes_in_progress: bool,
    /// True while `title` is still the auto-generated default (the frontend
    /// timestamp label). Set when a fresh recording is created; cleared when the
    /// user renames it or when AI notes regenerate the title. Absent on
    /// pre-feature meta.json (migrates to `false`, so those are never
    /// auto-retitled).
    #[serde(default)]
    pub title_is_default: bool,
    /// Which model wrote the notes that are on disk, as `local:<id>` or
    /// `<provider>:<id>` (see `notes_model::tag`). `None` for a recording whose
    /// notes failed, are still running, or predate this field.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub notes_model: Option<String>,
    /// Mid-recording checkpoint state (issue #123). `None` for every recording
    /// that was never checkpointed, and for every recording after Stop.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub preview: Option<PreviewState>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct RecordingSummary {
    pub id: String,
    pub title: String,
    pub created_at: String,
    pub duration_seconds: u64,
    pub status: RecordingStatus,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub last_clip_end_at: Option<String>,
    /// Whether this recording's audio exists: for vault recordings, the vault
    /// attachment named by `meta.audio_file`; for legacy recordings, whether
    /// `recording.mp3` exists in the recording's directory. This layer sets
    /// an optimistic value from `meta.audio_file.is_some()` alone (it is
    /// vault-agnostic); the command layer overlays the real vault check.
    pub has_audio: bool,
    /// Whether the recording has a note. This layer only checks the legacy
    /// `ari-note.md` file; the command layer overlays real vault note
    /// presence (a new recording's note lives only in the vault).
    pub has_note: bool,
    /// Whether `transcript.md` exists in the recording's directory.
    pub has_transcript: bool,
    /// AI-notes outcome, derived like [`RecordingStatusView::notes_status`] so
    /// the Library row can tell a settled note-less recording from one still
    /// generating. Like `has_note`, this layer only sees the legacy
    /// `ari-note.md`; the command layer's vault overlay upgrades it to `Ready`.
    pub notes_status: NotesStatus,
    /// Mirrors `RecordingMeta.notes_in_progress`. Not serialized to the
    /// frontend; the command layer's vault overlay reads it to decide whether
    /// a present vault note may upgrade this row to `Ready`.
    #[serde(skip)]
    pub notes_in_progress: bool,
    /// The recording's vault audio attachment name (from meta), used by the
    /// command layer to verify the attachment still exists. Not serialized to
    /// the frontend.
    #[serde(skip)]
    pub audio_file: Option<String>,
}

/// Lightweight per-recording status for the detail panel's generation poller.
/// Cheaper than `list_recordings` (no directory scan) and carries the derived
/// `notes_status` the list summary omits.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct RecordingStatusView {
    pub status: RecordingStatus,
    pub has_transcript: bool,
    pub has_note: bool,
    pub notes_status: NotesStatus,
    /// Preview checkpoints committed so far (0 when the recording was never
    /// checkpointed). A change while `status == Recording` is the frontend's
    /// signal that the transcript grew.
    #[serde(default)]
    pub preview_checkpoints: u32,
    /// RFC3339 time oats last wrote this recording's note. A change while
    /// `status == Recording` means a new preview note landed.
    ///
    /// Deliberately no `skip_serializing_if`: the TS type is
    /// `notesWritten: string | null`, so `None` must reach the frontend as
    /// `null` rather than as a missing key.
    #[serde(default)]
    pub notes_written: Option<String>,
    /// Mirrors `RecordingMeta.error`: the transcription failure detail when
    /// `status == Failed`, so the detail panel can show why, not just that.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
}

/// Metadata persisted next to a buffered pending upload (`<id>.json`), so a
/// failed Ariso upload can be resumed after the recorder window closes or the
/// app restarts. Keyed on disk by `sanitize_iso_to_pending_id(created_at)`,
/// which preserves sub-second precision so distinct recordings stopped in the
/// same second do not collide.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct PendingUploadMeta {
    /// Raw ISO timestamp used as the buffer key (`startAt ?? endAt`).
    pub created_at: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub start_at: Option<String>,
    pub end_at: String,
    pub duration_seconds: u64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub meeting_id: Option<u64>,
    /// The Ariso workspace the recording was made in. Absent on buffers written
    /// before workspaces could be switched.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub organization_id: Option<String>,
}

/// Resolve the `~/.ariso` root. `ARISO_ROOT` overrides (used by tests/dev);
/// otherwise `$HOME/.ariso`. Errors if neither is available.
pub fn ariso_root() -> Result<PathBuf, String> {
    if let Some(root) = std::env::var_os("ARISO_ROOT") {
        return Ok(PathBuf::from(root));
    }
    let home = std::env::var_os("HOME")
        .or_else(|| std::env::var_os("USERPROFILE"))
        .ok_or_else(|| "neither HOME nor USERPROFILE is set".to_string())?;
    Ok(PathBuf::from(home).join(".ariso"))
}

pub fn models_dir(root: &Path) -> PathBuf {
    root.join("models")
}

pub fn recordings_dir(root: &Path) -> PathBuf {
    root.join("recordings")
}

/// Where Ariso recordings are buffered between "stop" and a confirmed upload.
/// Files here are plain playable mp3s; an orphan left by a crash can be
/// recovered manually from this folder.
pub fn pending_uploads_dir(root: &Path) -> PathBuf {
    root.join("pending-uploads")
}

/// Reject ids that could escape the pending-uploads dir. Mirrors the guard in
/// `commands::recording_dir`; the sanitizer strips `:` but passes `/` and `\`
/// through, so a hostile timestamp must be caught here.
fn validate_pending_id(id: &str) -> Result<(), String> {
    if id.is_empty()
        || id.contains('/')
        || id.contains('\\')
        || id.contains(':')
        || id.contains("..")
    {
        return Err(format!("invalid pending audio id: {id}"));
    }
    Ok(())
}

pub fn pending_audio_path(root: &Path, created_at: &str) -> Result<PathBuf, String> {
    let id = sanitize_iso_to_pending_id(created_at);
    validate_pending_id(&id)?;
    Ok(pending_uploads_dir(root).join(format!("{id}.mp3")))
}

fn pending_meta_path(root: &Path, created_at: &str) -> Result<PathBuf, String> {
    let id = sanitize_iso_to_pending_id(created_at);
    validate_pending_id(&id)?;
    Ok(pending_uploads_dir(root).join(format!("{id}.json")))
}

/// Delete a file, treating "already gone" as success.
fn remove_if_exists(path: &Path) -> Result<(), String> {
    match fs::remove_file(path) {
        Ok(()) => Ok(()),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(()),
        Err(e) => Err(format!("discard pending file: {e}")),
    }
}

/// Buffer a stopped recording's mp3 under `pending-uploads/<id>.mp3` and its
/// metadata under `pending-uploads/<id>.json`, where the id is the sanitized
/// `meta.created_at`. Audio is written first so a sidecar is never observed
/// without its audio. Returns the id. Re-buffering the same timestamp
/// overwrites both files (the retry path).
pub fn write_pending_audio(
    root: &Path,
    meta: &PendingUploadMeta,
    bytes: &[u8],
) -> Result<String, String> {
    let audio_path = pending_audio_path(root, &meta.created_at)?;
    let meta_path = pending_meta_path(root, &meta.created_at)?;
    fs::create_dir_all(pending_uploads_dir(root))
        .map_err(|e| format!("create pending-uploads dir: {e}"))?;
    write_atomic(&audio_path, bytes)?;
    let json = serde_json::to_vec_pretty(meta).map_err(|e| e.to_string())?;
    write_atomic(&meta_path, &json)?;
    Ok(sanitize_iso_to_pending_id(&meta.created_at))
}

/// Delete the buffered mp3 and its sidecar for `created_at`. Missing files are
/// not an error — the success path and an explicit dismiss both call this
/// unconditionally.
pub fn discard_pending_audio(root: &Path, created_at: &str) -> Result<(), String> {
    remove_if_exists(&pending_audio_path(root, created_at)?)?;
    remove_if_exists(&pending_meta_path(root, created_at)?)?;
    Ok(())
}

/// Read a buffered pending upload's mp3 bytes (used to combine for resume).
fn read_pending_audio_bytes(root: &Path, created_at: &str) -> Result<Vec<u8>, String> {
    let path = pending_audio_path(root, created_at)?;
    fs::read(&path).map_err(|e| format!("read pending audio: {e}"))
}

/// Concatenate the mp3 bytes for `created_at_keys` in the order given (the
/// caller passes them chronologically). Errors if any key has no buffered
/// audio, or if the running total would exceed `max_bytes`. All clips come
/// from the same in-app encoder, so byte concatenation decodes cleanly.
pub fn combine_pending_audio(
    root: &Path,
    created_at_keys: &[String],
    max_bytes: u64,
) -> Result<Vec<u8>, String> {
    let mut combined: Vec<u8> = Vec::new();
    for key in created_at_keys {
        let bytes = read_pending_audio_bytes(root, key)?;
        if combined.len() as u64 + bytes.len() as u64 > max_bytes {
            return Err(format!("combined pending audio exceeds {max_bytes} bytes"));
        }
        combined.extend_from_slice(&bytes);
    }
    Ok(combined)
}

/// List buffered pending uploads, chronological (oldest-first). A sidecar is
/// included only when its sibling `.mp3` still exists; unpaired or unparseable
/// files are skipped (an orphan left by a crash stays for manual recovery).
pub fn list_pending_uploads(root: &Path) -> Result<Vec<PendingUploadMeta>, String> {
    let dir = pending_uploads_dir(root);
    if !dir.exists() {
        return Ok(vec![]);
    }
    let mut out = Vec::new();
    for entry in fs::read_dir(&dir).map_err(|e| format!("read pending-uploads dir: {e}"))? {
        let path = entry.map_err(|e| e.to_string())?.path();
        if path.extension().and_then(|e| e.to_str()) != Some("json") {
            continue;
        }
        let Ok(bytes) = fs::read(&path) else { continue };
        let Ok(meta) = serde_json::from_slice::<PendingUploadMeta>(&bytes) else { continue };
        let has_audio = pending_audio_path(root, &meta.created_at)
            .map(|p| p.is_file())
            .unwrap_or(false);
        if has_audio {
            out.push(meta);
        }
    }
    out.sort_by(|a, b| a.created_at.cmp(&b.created_at));
    Ok(out)
}

/// Turn a UTC ISO-8601 instant into a filesystem-safe, sortable folder id.
/// "2026-06-02T14:30:05.123Z" -> "2026-06-02T14-30-05Z"
///
/// Assumes a UTC (`Z`) timestamp such as `Date.toISOString()` produces. Any
/// `+HH:MM` offset is dropped before sanitizing so it cannot leak `:` into the
/// id (which would corrupt the folder name and the `list_recordings` ordering).
pub fn sanitize_iso_to_id(iso: &str) -> String {
    let iso = iso.split('+').next().unwrap_or(iso);
    let head = match iso.split_once('.') {
        Some((h, _)) => h,
        None => iso.trim_end_matches('Z'),
    };
    format!("{}Z", head.replace(':', "-"))
}

/// Filesystem-safe id for buffered pending uploads. Differs from
/// `sanitize_iso_to_id` by preserving sub-second precision so two recordings
/// stopped within the same second produce distinct keys, while a retry of the
/// same recording (same `created_at`) stays deterministic.
/// "2026-06-02T14:30:05.123Z" -> "2026-06-02T14-30-05.123Z"
/// "2026-06-02T14:30:05Z"     -> "2026-06-02T14-30-05Z"
pub fn sanitize_iso_to_pending_id(iso: &str) -> String {
    let iso = iso.split('+').next().unwrap_or(iso);
    let trimmed = iso.trim_end_matches('Z');
    format!("{}Z", trimmed.replace(':', "-"))
}

/// Format seconds as HH:MM:SS.
pub fn format_hms(secs: f64) -> String {
    let total = secs.max(0.0) as u64;
    let h = total / 3600;
    let m = (total % 3600) / 60;
    let s = total % 60;
    format!("{h:02}:{m:02}:{s:02}")
}

/// MPEG-1 Layer III bitrates (kbps) by header bitrate index 1..=14.
const MP3_BITRATES_V1: [u32; 15] = [
    0, 32, 40, 48, 56, 64, 80, 96, 112, 128, 160, 192, 224, 256, 320,
];
/// MPEG-2 / 2.5 Layer III bitrates (kbps) by header bitrate index 1..=14.
const MP3_BITRATES_V2: [u32; 15] = [
    0, 8, 16, 24, 32, 40, 48, 56, 64, 80, 96, 112, 128, 144, 160,
];

/// Total duration, in milliseconds, of the MPEG audio frames in `bytes`.
///
/// Checkpoints derive every chunk's time offset from this rather than from the
/// recorder's whole-second UI clock: the offset is cumulative, so a sub-second
/// error per chunk would drift the preview transcript's timestamps further out
/// with every checkpoint. Walks frame headers only — no decoding, no new
/// dependency. Bytes that are not a valid frame header (an ID3 tag, a truncated
/// tail) are skipped one byte at a time, so a chunk that does not start on a
/// frame boundary still measures correctly.
pub fn mp3_duration_ms(bytes: &[u8]) -> u64 {
    // Accumulated in MICROseconds, not milliseconds. A frame is 1152/44100 s =
    // 26.122 ms, so rounding each frame to whole milliseconds would lose
    // 0.122 ms per frame — 1.4 s over a 5-minute chunk — and the error is
    // cumulative across checkpoints, which is the exact drift this function
    // exists to avoid. At microsecond granularity the loss is under 1 µs per
    // frame (~5 µs over five minutes).
    let mut total_us: u64 = 0;
    let mut i = 0usize;
    while i + 4 <= bytes.len() {
        let (h0, h1, h2) = (bytes[i], bytes[i + 1], bytes[i + 2]);
        // Frame sync: 11 set bits.
        if h0 != 0xFF || (h1 & 0xE0) != 0xE0 {
            i += 1;
            continue;
        }
        // Version: 00 = MPEG-2.5, 10 = MPEG-2, 11 = MPEG-1 (01 is reserved).
        let version = (h1 >> 3) & 0x03;
        // Layer: 01 = Layer III (the only layer lamejs emits).
        let layer = (h1 >> 1) & 0x03;
        if version == 0x01 || layer != 0x01 {
            i += 1;
            continue;
        }
        let bitrate_index = (h2 >> 4) as usize;
        let rate_index = ((h2 >> 2) & 0x03) as usize;
        if bitrate_index == 0 || bitrate_index == 15 || rate_index == 3 {
            i += 1;
            continue;
        }
        let is_v1 = version == 0x03;
        let bitrate = if is_v1 {
            MP3_BITRATES_V1[bitrate_index]
        } else {
            MP3_BITRATES_V2[bitrate_index]
        } * 1000;
        let sample_rate = match (version, rate_index) {
            (0x03, 0) => 44_100,
            (0x03, 1) => 48_000,
            (0x03, 2) => 32_000,
            (0x02, 0) => 22_050,
            (0x02, 1) => 24_000,
            (0x02, 2) => 16_000,
            (_, 0) => 11_025,
            (_, 1) => 12_000,
            _ => 8_000,
        };
        let padding = ((h2 >> 1) & 0x01) as u32;
        let samples_per_frame: u32 = if is_v1 { 1152 } else { 576 };
        // Layer III: MPEG-1 packs 144 bytes per kbit-second, MPEG-2/2.5 packs 72.
        let frame_len =
            ((samples_per_frame / 8) * bitrate / sample_rate + padding) as usize;
        if frame_len == 0 || i + frame_len > bytes.len() {
            // Truncated final frame: it carries no complete audio, so stop.
            break;
        }
        total_us += (samples_per_frame as u64) * 1_000_000 / (sample_rate as u64);
        i += frame_len;
    }
    total_us / 1000
}

/// Reject recording ids that could escape the recordings dir. Ids are normally
/// sanitized timestamps (e.g. `2026-06-02T14-30-05Z`); this mirrors the guard
/// in `commands::recording_dir` so retry/status commands can validate ids that
/// arrive from the frontend.
pub fn validate_recording_id(id: &str) -> Result<(), String> {
    if id.is_empty()
        || id.contains('/')
        || id.contains('\\')
        || id.contains(':')
        || id.contains("..")
    {
        return Err(format!("invalid recording id: {id}"));
    }
    Ok(())
}

pub fn create_recording_dir(root: &Path, id: &str) -> Result<PathBuf, String> {
    let dir = recordings_dir(root).join(id);
    fs::create_dir_all(&dir).map_err(|e| format!("create recording dir: {e}"))?;
    Ok(dir)
}

pub fn write_meta(dir: &Path, meta: &RecordingMeta) -> Result<(), String> {
    let json = serde_json::to_string_pretty(meta).map_err(|e| e.to_string())?;
    write_atomic(&dir.join("meta.json"), json.as_bytes())
}

pub fn read_meta(dir: &Path) -> Result<RecordingMeta, String> {
    let bytes = fs::read(dir.join("meta.json")).map_err(|e| format!("read meta: {e}"))?;
    serde_json::from_slice(&bytes).map_err(|e| format!("parse meta: {e}"))
}

/// Write to a sibling temp file then rename, so readers never see a partial file.
///
/// The rename is atomic, but the temp path is fixed, so this assumes a single
/// writer per `path` at a time. Concurrent writers to the same path must be
/// serialized by the caller (e.g. the model download command guards against
/// re-entry).
pub fn write_atomic(path: &Path, bytes: &[u8]) -> Result<(), String> {
    let tmp = path.with_extension("tmp");
    fs::write(&tmp, bytes).map_err(|e| format!("write tmp: {e}"))?;
    fs::rename(&tmp, path).map_err(|e| format!("rename: {e}"))
}

/// Render a speaker-attributed markdown transcript with YAML front-matter.
pub fn render_markdown(meta: &RecordingMeta, segments: &[Segment]) -> String {
    let label_for = |speaker: u32| -> String {
        meta.participants
            .iter()
            .find(|p| p.id == speaker)
            .map(|p| p.label.clone())
            .unwrap_or_else(|| format!("Speaker {}", speaker + 1))
    };

    let esc = |s: &str| s.replace('\\', "\\\\").replace('"', "\\\"");

    let participant_labels: Vec<String> = if meta.participants.is_empty() {
        let mut ids: Vec<u32> = segments.iter().map(|s| s.speaker).collect();
        ids.sort_unstable();
        ids.dedup();
        ids.into_iter().map(label_for).collect()
    } else {
        meta.participants.iter().map(|p| p.label.clone()).collect()
    };
    let participants_yaml = participant_labels
        .iter()
        .map(|l| format!("\"{}\"", esc(l)))
        .collect::<Vec<_>>()
        .join(", ");

    let mut out = String::new();
    out.push_str("---\n");
    out.push_str(&format!("title: \"{}\"\n", esc(&meta.title)));
    out.push_str(&format!("date: \"{}\"\n", esc(&meta.created_at)));
    out.push_str(&format!("duration: \"{}\"\n", format_hms(meta.duration_seconds as f64)));
    out.push_str(&format!("participants: [{participants_yaml}]\n"));
    out.push_str("---\n\n");

    for seg in segments {
        out.push_str(&format!(
            "**{}** [{}]\n{}\n\n",
            label_for(seg.speaker),
            format_hms(seg.start),
            seg.text.trim()
        ));
    }
    out
}

/// Shift a clip's segments by `time_offset` seconds and `speaker_offset` ids so
/// they stitch onto an existing recording without overlapping timestamps or
/// colliding speaker ids.
pub fn offset_segments(segments: &[Segment], time_offset: f64, speaker_offset: u32) -> Vec<Segment> {
    segments
        .iter()
        .map(|s| Segment {
            speaker: s.speaker + speaker_offset,
            text: s.text.clone(),
            start: s.start + time_offset,
            end: s.end + time_offset,
        })
        .collect()
}

/// Shift a clip's participant ids by `speaker_offset` (labels unchanged).
pub fn offset_participants(participants: &[Participant], speaker_offset: u32) -> Vec<Participant> {
    participants
        .iter()
        .map(|p| Participant { id: p.id + speaker_offset, label: p.label.clone() })
        .collect()
}

/// The next free speaker id (max existing id across participants and segments,
/// plus one; 0 when empty), used to keep an appended clip's speakers distinct.
pub fn next_speaker_offset(existing: &SegmentsFile) -> u32 {
    let max_p = existing.participants.iter().map(|p| p.id).max();
    let max_s = existing.segments.iter().map(|s| s.speaker).max();
    match max_p.max(max_s) {
        Some(m) => m + 1,
        None => 0,
    }
}

/// Write the rendered transcript atomically.
pub fn write_transcript(dir: &Path, markdown: &str) -> Result<(), String> {
    write_atomic(&dir.join("transcript.md"), markdown.as_bytes())
}

/// Write the generated meeting overview atomically.
pub fn write_notes(dir: &Path, markdown: &str) -> Result<(), String> {
    write_atomic(&dir.join("ari-note.md"), markdown.as_bytes())
}

/// Persist the structured transcript atomically.
pub fn write_segments(dir: &Path, seg: &SegmentsFile) -> Result<(), String> {
    let json = serde_json::to_string_pretty(seg).map_err(|e| e.to_string())?;
    write_atomic(&dir.join("segments.json"), json.as_bytes())
}

/// Read the structured transcript. `Ok(None)` when the sidecar is absent
/// (a recording made before this feature), distinct from a read/parse error.
pub fn read_segments(dir: &Path) -> Result<Option<SegmentsFile>, String> {
    let path = dir.join("segments.json");
    match fs::read(&path) {
        Ok(bytes) => serde_json::from_slice(&bytes)
            .map(Some)
            .map_err(|e| format!("parse segments: {e}")),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(e) => Err(format!("read segments: {e}")),
    }
}

/// List all recordings, newest-first by `created_at`. Folders without a
/// readable `meta.json` are skipped. Missing recordings dir => empty list.
pub fn list_recordings(root: &Path) -> Result<Vec<RecordingSummary>, String> {
    let dir = recordings_dir(root);
    if !dir.exists() {
        return Ok(vec![]);
    }
    let mut out = Vec::new();
    for entry in fs::read_dir(&dir).map_err(|e| format!("read recordings dir: {e}"))? {
        let entry = entry.map_err(|e| e.to_string())?;
        if !entry.path().is_dir() {
            continue;
        }
        match read_meta(&entry.path()) {
            Ok(m) => {
                let recording_dir = entry.path();
                let has_note = recording_dir.join("ari-note.md").is_file();
                out.push(RecordingSummary {
                    id: m.id,
                    title: m.title,
                    created_at: m.created_at,
                    duration_seconds: m.duration_seconds,
                    status: m.status,
                    last_clip_end_at: m.last_clip_end_at,
                    has_audio: m.audio_file.is_some()
                        || recording_dir.join("recording.mp3").is_file(),
                    has_note,
                    has_transcript: recording_dir.join("transcript.md").is_file(),
                    notes_status: derive_notes_status(
                        has_note,
                        m.notes_error.as_deref(),
                        m.notes_in_progress,
                    ),
                    notes_in_progress: m.notes_in_progress,
                    audio_file: m.audio_file.clone(),
                });
            }
            Err(_) => continue,
        }
    }
    // Lexical descending == chronological newest-first, because `created_at`
    // is a consistently-formatted UTC ISO-8601 timestamp.
    out.sort_by(|a, b| b.created_at.cmp(&a.created_at));
    Ok(out)
}

/// Message stamped on a recording that oats was still capturing when it quit.
pub const INTERRUPTED_RECORDING_ERROR: &str =
    "oats quit while recording — audio up to the last checkpoint was kept";
/// Message stamped on a recording that oats was still transcribing when it quit.
pub const INTERRUPTED_TRANSCRIBE_ERROR: &str =
    "oats quit while transcribing — the audio was kept, so Retry can transcribe it again";

/// Settle every recording left mid-pipeline by a crash or a quit, at startup.
/// No recorder and no notes task survives a relaunch, so an in-progress status
/// on disk is always a lie.
///
/// `Recording` / `Transcribing` → `Failed` (audio retained). `Failed` is what
/// unlocks the existing affordances: `retry_transcription_core` re-runs the full
/// pipeline over the vault audio — whose `duration_seconds` checkpoints keep
/// current — and `delete_local_recording` accepts it. Without this the recording
/// is stranded: undeletable, un-retryable, and the detail poller never stops.
/// `notes_in_progress` is cleared wherever it is set. Returns how many
/// recordings changed.
pub fn reconcile_interrupted_recordings(root: &Path) -> Result<usize, String> {
    let dir = recordings_dir(root);
    if !dir.exists() {
        return Ok(0);
    }
    let mut changed = 0usize;
    for entry in fs::read_dir(&dir).map_err(|e| format!("read recordings dir: {e}"))? {
        let path = entry.map_err(|e| e.to_string())?.path();
        if !path.is_dir() {
            continue;
        }
        // Unreadable meta.json is skipped with the same tolerance as
        // `list_recordings` — a junk folder must not block startup.
        let Ok(mut meta) = read_meta(&path) else { continue };
        let mut dirty = false;
        match meta.status {
            RecordingStatus::Recording => {
                meta.status = RecordingStatus::Failed;
                meta.error = Some(INTERRUPTED_RECORDING_ERROR.to_string());
                dirty = true;
            }
            RecordingStatus::Transcribing => {
                meta.status = RecordingStatus::Failed;
                meta.error = Some(INTERRUPTED_TRANSCRIBE_ERROR.to_string());
                dirty = true;
            }
            _ => {}
        }
        if meta.notes_in_progress {
            meta.notes_in_progress = false;
            dirty = true;
        }
        if dirty {
            // Best-effort per recording: one unwritable meta.json must not stop
            // the sweep over the rest.
            if let Err(e) = write_meta(&path, &meta) {
                eprintln!("reconcile {}: {e}", path.display());
                continue;
            }
            changed += 1;
        }
    }
    Ok(changed)
}

/// Compute the RFC3339 wall-clock end of a clip given its start timestamp and
/// duration. Returns `None` if `created_at` cannot be parsed or the resulting
/// timestamp is out of range.
pub fn clip_end_timestamp(created_at: &str, duration_seconds: u64) -> Option<String> {
    let dt = DateTime::parse_from_rfc3339(created_at).ok()?;
    let end_ts = dt.timestamp() + duration_seconds as i64;
    Utc.timestamp_opt(end_ts, 0).single().map(|d| d.to_rfc3339())
}

/// Whether a clip starting at `new_created_at` falls inside the append window of
/// a prior recording that started at `prev_created_at` and ran
/// `prev_duration_seconds`. The gap (new_start − prev_end) must be in
/// `[0, window_seconds]`. Unparseable timestamps are never appendable.
pub fn within_append_window(
    prev_created_at: &str,
    prev_duration_seconds: u64,
    new_created_at: &str,
    window_seconds: i64,
) -> bool {
    let (Ok(prev), Ok(new)) = (
        DateTime::parse_from_rfc3339(prev_created_at),
        DateTime::parse_from_rfc3339(new_created_at),
    ) else {
        return false;
    };
    // Compare DateTimes directly so subsecond precision survives: truncating to
    // whole seconds (via timestamp()) could round a slightly-negative gap up to
    // 0s and wrongly append a clip that started before the prior clip's true end
    // (created_at carries millis).
    let prev_end = prev + Duration::seconds(prev_duration_seconds as i64);
    let gap = new.signed_duration_since(prev_end);
    gap >= Duration::zero() && gap <= Duration::seconds(window_seconds)
}

/// Recordings that a clip append is still being merged into. A local append's
/// clip transcription runs in a background task that holds the target's
/// recording lock (issue #521), and the target still reads `Done` on disk until
/// that clip's STT succeeds — so the status check in `most_recent_appendable`
/// alone can't see it. Without this, a further clip would pick the same target
/// and its finalize would wait on that lock for the whole clip transcription,
/// keeping the recorder pill up and blocking the next recording again.
///
/// In memory only, on purpose: an append interrupted by a quit leaves nothing
/// to wait on after restart.
static APPENDS_IN_FLIGHT: std::sync::OnceLock<std::sync::Mutex<std::collections::HashSet<String>>> =
    std::sync::OnceLock::new();

fn appends_in_flight() -> std::sync::MutexGuard<'static, std::collections::HashSet<String>> {
    APPENDS_IN_FLIGHT
        .get_or_init(Default::default)
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
}

/// Whether a clip append into recording `id` is still in flight.
pub fn append_in_flight(id: &str) -> bool {
    appends_in_flight().contains(id)
}

/// Marks recording `id` as having an append in flight until dropped. Held by the
/// background append task alongside the target's recording lock, so it clears on
/// every exit path, a panic included.
#[must_use = "the append is only marked in flight while this guard is alive"]
pub struct AppendInFlight(String);

impl AppendInFlight {
    pub fn mark(id: &str) -> Self {
        appends_in_flight().insert(id.to_string());
        Self(id.to_string())
    }
}

impl Drop for AppendInFlight {
    fn drop(&mut self) {
        appends_in_flight().remove(&self.0);
    }
}

/// The id of the recording a clip starting at `new_created_at` should append to,
/// if any. Only the newest recording is eligible, and only when it is a
/// different recording (not a same-id rewrite/retry), is `Done`, has no other
/// append still in flight (see [`APPENDS_IN_FLIGHT`]), and ended within
/// `APPEND_WINDOW_SECONDS` of the new start.
///
/// Both the start-time resolve (`resolve_local_recording_id`) and finalize go
/// through here, so they agree on whether a clip appends.
pub fn most_recent_appendable(root: &Path, new_created_at: &str) -> Result<Option<String>, String> {
    let recs = list_recordings(root)?; // newest-first
    let Some(newest) = recs.first() else { return Ok(None) };
    if newest.id == sanitize_iso_to_id(new_created_at) {
        return Ok(None); // same recording being rewritten (retry), not an append
    }
    if newest.status != RecordingStatus::Done || append_in_flight(&newest.id) {
        return Ok(None);
    }
    // Use the stored last-clip end when available so chained appends with
    // inter-clip gaps don't make the computed end lag behind the true
    // wall-clock time. Passing it as the start with 0 duration gives
    // prev_end = that timestamp exactly.
    let (check_start, check_duration) = match newest.last_clip_end_at.as_deref() {
        Some(end_at) => (end_at, 0u64),
        None => (newest.created_at.as_str(), newest.duration_seconds),
    };
    if within_append_window(check_start, check_duration, new_created_at, APPEND_WINDOW_SECONDS) {
        Ok(Some(newest.id.clone()))
    } else {
        Ok(None)
    }
}

/// The recording id a new local recording starting at `created_at` will finalize
/// into: the append target when it will merge into the recent recording, else
/// the new recording's own id. Lets the recorder/library surface the correct row
/// from the moment recording starts, matching what `finalize_core` will do.
pub fn resolve_local_recording_id(root: &Path, created_at: &str) -> Result<String, String> {
    Ok(most_recent_appendable(root, created_at)?.unwrap_or_else(|| sanitize_iso_to_id(created_at)))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pmeta(created_at: &str) -> PendingUploadMeta {
        PendingUploadMeta {
            created_at: created_at.into(),
            start_at: Some(created_at.into()),
            end_at: created_at.into(),
            duration_seconds: 1,
            meeting_id: None,
            organization_id: None,
        }
    }

    #[test]
    fn pending_upload_keeps_its_workspace_and_reads_untagged_metadata() {
        let tmp = tempfile::tempdir().unwrap();
        let meta = PendingUploadMeta {
            organization_id: Some("org-a".into()),
            ..pmeta("2026-06-02T14:30:05.123Z")
        };
        write_pending_audio(tmp.path(), &meta, b"mp3").unwrap();
        assert_eq!(list_pending_uploads(tmp.path()).unwrap(), vec![meta]);

        let old = r#"{"createdAt":"x","endAt":"x","durationSeconds":1}"#;
        let old: PendingUploadMeta = serde_json::from_str(old).unwrap();
        assert_eq!(old.organization_id, None);
    }

    #[test]
    fn dirs_derive_from_root() {
        let root = Path::new("/tmp/dotariso");
        assert_eq!(models_dir(root), Path::new("/tmp/dotariso/models"));
        assert_eq!(recordings_dir(root), Path::new("/tmp/dotariso/recordings"));
    }

    #[test]
    fn sanitizes_iso_with_millis() {
        assert_eq!(sanitize_iso_to_id("2026-06-02T14:30:05.123Z"), "2026-06-02T14-30-05Z");
    }

    #[test]
    fn sanitizes_iso_without_millis() {
        assert_eq!(sanitize_iso_to_id("2026-06-02T14:30:05Z"), "2026-06-02T14-30-05Z");
    }

    #[test]
    fn sanitizes_iso_drops_offset() {
        assert_eq!(sanitize_iso_to_id("2026-06-02T14:30:05+00:00"), "2026-06-02T14-30-05Z");
    }

    #[test]
    fn formats_hms() {
        assert_eq!(format_hms(0.0), "00:00:00");
        assert_eq!(format_hms(3.4), "00:00:03");
        assert_eq!(format_hms(2533.0), "00:42:13");
    }

    #[test]
    fn title_is_default_defaults_false_when_absent() {
        // A pre-feature meta.json has no titleIsDefault field; it must migrate to false
        // so existing recordings are never auto-retitled.
        let json = r#"{"id":"x","title":"Old Title","createdAt":"2026-06-02T14:30:05.000Z","durationSeconds":12,"status":"done"}"#;
        let meta: RecordingMeta = serde_json::from_str(json).unwrap();
        assert!(!meta.title_is_default);
    }

    fn meta_with(id: &str, created: &str) -> RecordingMeta {
        RecordingMeta {
            id: id.into(), title: format!("T {id}"), created_at: created.into(),
            duration_seconds: 1, status: RecordingStatus::Done, language: None,
            participants: vec![], model_version: None, error: None, notes_error: None,
            last_clip_end_at: None, audio_file: None, notes_written: None,
            notes_in_progress: false, title_is_default: false, preview: None,
        notes_model: None,
        }
    }

    #[test]
    fn meta_carries_the_model_that_wrote_the_notes() {
        let tmp = tempfile::tempdir().unwrap();
        let dir = create_recording_dir(tmp.path(), "2026-06-01T10-00-00Z").unwrap();
        let mut meta = meta_with("2026-06-01T10-00-00Z", "2026-06-01T10:00:00Z");
        meta.notes_model = Some("openai:gpt-5.1".into());
        write_meta(&dir, &meta).unwrap();

        assert_eq!(
            read_meta(&dir).unwrap().notes_model.as_deref(),
            Some("openai:gpt-5.1")
        );
        let raw = std::fs::read_to_string(dir.join("meta.json")).unwrap();
        assert!(
            raw.contains("\"notesModel\": \"openai:gpt-5.1\""),
            "meta.json was: {raw}"
        );
    }

    #[test]
    fn meta_written_before_the_field_existed_still_loads() {
        let tmp = tempfile::tempdir().unwrap();
        let dir = create_recording_dir(tmp.path(), "2026-06-01T10-00-00Z").unwrap();
        let legacy = r#"{"id":"2026-06-01T10-00-00Z","title":"T","createdAt":"2026-06-01T10:00:00Z",
            "durationSeconds":1,"status":"done"}"#;
        std::fs::write(dir.join("meta.json"), legacy).unwrap();

        assert_eq!(read_meta(&dir).unwrap().notes_model, None);
    }

    #[test]
    fn meta_without_a_model_writes_no_key_for_it() {
        let tmp = tempfile::tempdir().unwrap();
        let dir = create_recording_dir(tmp.path(), "2026-06-01T10-00-00Z").unwrap();
        write_meta(
            &dir,
            &meta_with("2026-06-01T10-00-00Z", "2026-06-01T10:00:00Z"),
        )
        .unwrap();

        let raw = std::fs::read_to_string(dir.join("meta.json")).unwrap();
        assert!(!raw.contains("notesModel"), "meta.json was: {raw}");
    }

    #[test]
    fn lists_recordings_newest_first_and_skips_junk() {
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path();
        for (id, created) in [
            ("2026-06-01T10-00-00Z", "2026-06-01T10:00:00Z"),
            ("2026-06-02T10-00-00Z", "2026-06-02T10:00:00Z"),
        ] {
            let dir = create_recording_dir(root, id).unwrap();
            write_meta(&dir, &meta_with(id, created)).unwrap();
        }
        std::fs::create_dir_all(recordings_dir(root).join("garbage")).unwrap();

        let list = list_recordings(root).unwrap();
        assert_eq!(list.len(), 2);
        assert_eq!(list[0].id, "2026-06-02T10-00-00Z");
        assert_eq!(list[1].id, "2026-06-01T10-00-00Z");
        // Artifact files absent — all flags should be false.
        assert!(!list[0].has_audio);
        assert!(!list[0].has_note);
        assert!(!list[0].has_transcript);
        assert!(!list[1].has_audio);
        assert!(!list[1].has_note);
        assert!(!list[1].has_transcript);
    }

    #[test]
    fn lists_recordings_artifact_flags_reflect_file_existence() {
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path();

        // Recording with all three artifact files present.
        let id_full = "2026-06-03T10-00-00Z";
        let dir_full = create_recording_dir(root, id_full).unwrap();
        write_meta(&dir_full, &meta_with(id_full, "2026-06-03T10:00:00Z")).unwrap();
        std::fs::write(dir_full.join("recording.mp3"), b"audio").unwrap();
        std::fs::write(dir_full.join("ari-note.md"), b"notes").unwrap();
        std::fs::write(dir_full.join("transcript.md"), b"transcript").unwrap();

        // Recording with no artifact files.
        let id_empty = "2026-06-02T10-00-00Z";
        let dir_empty = create_recording_dir(root, id_empty).unwrap();
        write_meta(&dir_empty, &meta_with(id_empty, "2026-06-02T10:00:00Z")).unwrap();

        let list = list_recordings(root).unwrap();
        assert_eq!(list.len(), 2);
        // Newest first: id_full at index 0.
        assert_eq!(list[0].id, id_full);
        assert!(list[0].has_audio);
        assert!(list[0].has_note);
        assert!(list[0].has_transcript);

        assert_eq!(list[1].id, id_empty);
        assert!(!list[1].has_audio);
        assert!(!list[1].has_note);
        assert!(!list[1].has_transcript);
    }

    #[test]
    fn lists_recordings_carry_derived_notes_status() {
        // The Library row can only stop claiming "Processing…" for a recording
        // whose notes settled without a note if the list says so.
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path();
        let cases = [
            ("2026-06-01T10-00-00Z", None, false, NotesStatus::Pending),
            ("2026-06-02T10-00-00Z", Some(NO_SPEECH_NOTES_ERROR), false, NotesStatus::EmptyTranscript),
            ("2026-06-03T10-00-00Z", Some("boom"), false, NotesStatus::Failed),
            ("2026-06-04T10-00-00Z", Some("boom"), true, NotesStatus::Ready),
        ];
        for (id, notes_error, has_note, _) in &cases {
            let dir = create_recording_dir(root, id).unwrap();
            let mut m = meta_with(id, &id.replace("-00-00Z", ":00:00Z"));
            m.notes_error = notes_error.map(str::to_string);
            write_meta(&dir, &m).unwrap();
            if *has_note {
                std::fs::write(dir.join("ari-note.md"), b"notes").unwrap();
            }
        }

        let list = list_recordings(root).unwrap();
        for (id, _, _, expected) in &cases {
            let s = list.iter().find(|s| s.id == *id).unwrap();
            assert_eq!(s.notes_status, *expected, "{id}");
        }
    }

    #[test]
    fn list_has_audio_true_when_audio_file_set() {
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path();
        let id = "2026-06-02T10-00-00Z";
        let dir = create_recording_dir(root, id).unwrap();
        let mut m = meta_with(id, "2026-06-02T10:00:00Z");
        m.audio_file = Some("clip.mp3".into()); // audio lives in the vault, not here
        write_meta(&dir, &m).unwrap();
        let list = list_recordings(root).unwrap();
        assert!(list[0].has_audio, "audio_file set ⇒ has_audio");
    }

    #[test]
    fn lists_empty_when_no_recordings_dir() {
        let tmp = tempfile::tempdir().unwrap();
        let list = list_recordings(tmp.path()).unwrap();
        assert!(list.is_empty());
    }

    #[test]
    fn within_append_window_bounds() {
        // prev started 10:00:00, ran 60s → ends 10:01:00. Window 300s.
        let prev = "2026-06-02T10:00:00.000Z";
        assert!(within_append_window(prev, 60, "2026-06-02T10:01:30.000Z", 300)); // +30s
        assert!(within_append_window(prev, 60, "2026-06-02T10:01:00.000Z", 300)); // exactly at end (0s)
        assert!(within_append_window(prev, 60, "2026-06-02T10:06:00.000Z", 300)); // +300s edge
        assert!(!within_append_window(prev, 60, "2026-06-02T10:06:01.000Z", 300)); // +301s → out
        assert!(!within_append_window(prev, 60, "2026-06-02T10:00:30.000Z", 300)); // before end → negative
        assert!(!within_append_window("nonsense", 60, "2026-06-02T10:01:30.000Z", 300)); // unparseable
    }

    #[test]
    fn most_recent_appendable_picks_recent_done_only() {
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path();

        // No recordings → None.
        assert_eq!(most_recent_appendable(root, "2026-06-02T10:10:00.000Z").unwrap(), None);

        // Newest is Done, ended 10:01:00; a clip at 10:02:00 → append to it.
        let id = "2026-06-02T10-00-00Z";
        let dir = create_recording_dir(root, id).unwrap();
        let mut m = meta_with(id, "2026-06-02T10:00:00.000Z");
        m.duration_seconds = 60;
        m.status = RecordingStatus::Done;
        write_meta(&dir, &m).unwrap();
        assert_eq!(
            most_recent_appendable(root, "2026-06-02T10:02:00.000Z").unwrap(),
            Some(id.to_string())
        );

        // Same clip 10 min later → outside window → None.
        assert_eq!(most_recent_appendable(root, "2026-06-02T10:12:00.000Z").unwrap(), None);

        // A same-id rewrite (retry) of the newest is not an append.
        assert_eq!(most_recent_appendable(root, "2026-06-02T10:00:00.000Z").unwrap(), None);

        // Newest not Done → None.
        let mut failed = m.clone();
        failed.status = RecordingStatus::Failed;
        write_meta(&dir, &failed).unwrap();
        assert_eq!(most_recent_appendable(root, "2026-06-02T10:02:00.000Z").unwrap(), None);
    }

    #[test]
    fn resolve_local_recording_id_targets_recent_else_new() {
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path();

        // No recordings → the new recording's own sanitized id.
        assert_eq!(
            resolve_local_recording_id(root, "2026-06-02T10:00:00.000Z").unwrap(),
            "2026-06-02T10-00-00Z"
        );

        // A recent Done recording (ended 10:01:00) → its id (append target).
        let id = "2026-06-02T10-00-00Z";
        let dir = create_recording_dir(root, id).unwrap();
        let mut m = meta_with(id, "2026-06-02T10:00:00.000Z");
        m.duration_seconds = 60;
        m.status = RecordingStatus::Done;
        write_meta(&dir, &m).unwrap();
        assert_eq!(
            resolve_local_recording_id(root, "2026-06-02T10:02:00.000Z").unwrap(),
            id
        );

        // Outside the window → a fresh id, not the target.
        assert_eq!(
            resolve_local_recording_id(root, "2026-06-02T10:20:00.000Z").unwrap(),
            "2026-06-02T10-20-00Z"
        );
    }

    #[test]
    fn renders_markdown_with_speaker_blocks() {
        let meta = RecordingMeta {
            id: "x".into(),
            title: "Recording 2026-06-02 14:30".into(),
            created_at: "2026-06-02T14:30:05Z".into(),
            duration_seconds: 2533,
            status: RecordingStatus::Done,
            language: Some("en".into()),
            participants: vec![
                Participant { id: 0, label: "Speaker 1".into() },
                Participant { id: 1, label: "Speaker 2".into() },
            ],
            model_version: Some("parakeet-tdt-0.6b-v3".into()),
            error: None,
            notes_error: None,
            last_clip_end_at: None,
            audio_file: None,
            notes_written: None,
            notes_in_progress: false,
            title_is_default: false,
            preview: None,
        notes_model: None,
        };
        let segments = vec![
            Segment { speaker: 0, text: "Hello there".into(), start: 3.0, end: 9.0 },
            Segment { speaker: 1, text: "Hi back".into(), start: 9.0, end: 12.0 },
        ];
        let md = render_markdown(&meta, &segments);

        assert!(md.starts_with("---\n"));
        assert!(md.contains("title: \"Recording 2026-06-02 14:30\""));
        assert!(md.contains("duration: \"00:42:13\""));
        assert!(md.contains("**Speaker 1** [00:00:03]\nHello there"));
        assert!(md.contains("**Speaker 2** [00:00:09]\nHi back"));
    }

    #[test]
    fn unknown_speaker_falls_back_to_label() {
        let meta = RecordingMeta {
            id: "x".into(), title: "t".into(), created_at: "c".into(),
            duration_seconds: 0, status: RecordingStatus::Done, language: None,
            participants: vec![], model_version: None, error: None, notes_error: None,
            last_clip_end_at: None, audio_file: None, notes_written: None,
            notes_in_progress: false, title_is_default: false, preview: None,
        notes_model: None,
        };
        let segments = vec![Segment { speaker: 5, text: "hi".into(), start: 0.0, end: 1.0 }];
        let md = render_markdown(&meta, &segments);
        assert!(md.contains("**Speaker 6** [00:00:00]\nhi"));
    }

    #[test]
    fn write_notes_creates_ari_note_md() {
        let tmp = tempfile::tempdir().unwrap();
        let dir = tmp.path();
        write_notes(dir, "# Notes\n- point").unwrap();
        let body = std::fs::read_to_string(dir.join("ari-note.md")).unwrap();
        assert_eq!(body, "# Notes\n- point");
    }

    #[test]
    fn pending_audio_write_and_discard_roundtrip() {
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path();
        let id = write_pending_audio(root, &pmeta("2026-06-12T10:00:00.000Z"), b"mp3bytes").unwrap();
        assert_eq!(id, "2026-06-12T10-00-00.000Z");
        let audio = pending_uploads_dir(root).join("2026-06-12T10-00-00.000Z.mp3");
        let sidecar = pending_uploads_dir(root).join("2026-06-12T10-00-00.000Z.json");
        assert_eq!(std::fs::read(&audio).unwrap(), b"mp3bytes");
        assert!(sidecar.is_file());

        discard_pending_audio(root, "2026-06-12T10:00:00.000Z").unwrap();
        assert!(!audio.exists());
        assert!(!sidecar.exists());
    }

    #[test]
    fn pending_audio_distinct_subsecond_keys_do_not_collide() {
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path();
        // Two distinct recordings within the same wall-clock second must not
        // overwrite each other.
        write_pending_audio(root, &pmeta("2026-06-12T10:00:00.123Z"), b"first").unwrap();
        write_pending_audio(root, &pmeta("2026-06-12T10:00:00.456Z"), b"second").unwrap();
        let a = pending_uploads_dir(root).join("2026-06-12T10-00-00.123Z.mp3");
        let b = pending_uploads_dir(root).join("2026-06-12T10-00-00.456Z.mp3");
        assert_eq!(std::fs::read(&a).unwrap(), b"first");
        assert_eq!(std::fs::read(&b).unwrap(), b"second");
    }

    #[test]
    fn pending_audio_overwrite_is_allowed() {
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path();
        write_pending_audio(root, &pmeta("2026-06-12T10:00:00Z"), b"first").unwrap();
        write_pending_audio(root, &pmeta("2026-06-12T10:00:00Z"), b"second").unwrap();
        let path = pending_uploads_dir(root).join("2026-06-12T10-00-00Z.mp3");
        assert_eq!(std::fs::read(&path).unwrap(), b"second");
    }

    #[test]
    fn discard_pending_audio_is_idempotent() {
        let tmp = tempfile::tempdir().unwrap();
        // No pending-uploads dir, no file — still Ok.
        discard_pending_audio(tmp.path(), "2026-06-12T10:00:00.000Z").unwrap();
    }

    #[test]
    fn pending_audio_rejects_traversal_ids() {
        let tmp = tempfile::tempdir().unwrap();
        assert!(write_pending_audio(tmp.path(), &pmeta("a/b"), b"x").is_err());
        assert!(write_pending_audio(tmp.path(), &pmeta("\\evil"), b"x").is_err());
        assert!(discard_pending_audio(tmp.path(), "a/b").is_err());
    }

    #[test]
    fn lists_pending_uploads_paired_sorted_and_skips_orphans() {
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path();
        // Two well-formed pending uploads (written out of order).
        write_pending_audio(root, &pmeta("2026-06-12T11:00:00Z"), b"b").unwrap();
        write_pending_audio(root, &pmeta("2026-06-12T09:00:00Z"), b"a").unwrap();
        // Orphan mp3 with no sidecar — must be skipped.
        std::fs::write(pending_uploads_dir(root).join("2026-06-12T08-00-00Z.mp3"), b"x").unwrap();
        // Orphan sidecar with no mp3 — must be skipped.
        std::fs::write(pending_uploads_dir(root).join("2026-06-12T07-00-00Z.json"), b"{}").unwrap();

        let list = list_pending_uploads(root).unwrap();
        assert_eq!(list.len(), 2);
        // Chronological ascending.
        assert_eq!(list[0].created_at, "2026-06-12T09:00:00Z");
        assert_eq!(list[1].created_at, "2026-06-12T11:00:00Z");
    }

    #[test]
    fn lists_pending_uploads_empty_when_no_dir() {
        let tmp = tempfile::tempdir().unwrap();
        assert!(list_pending_uploads(tmp.path()).unwrap().is_empty());
    }

    #[test]
    fn combines_pending_audio_in_key_order() {
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path();
        write_pending_audio(root, &pmeta("2026-06-12T09:00:00Z"), b"AAA").unwrap();
        write_pending_audio(root, &pmeta("2026-06-12T11:00:00Z"), b"BB").unwrap();

        let keys = vec![
            "2026-06-12T09:00:00Z".to_string(),
            "2026-06-12T11:00:00Z".to_string(),
        ];
        let combined = combine_pending_audio(root, &keys, 1024).unwrap();
        assert_eq!(combined, b"AAABB");
    }

    #[test]
    fn combine_pending_audio_errors_on_missing_key() {
        let tmp = tempfile::tempdir().unwrap();
        let keys = vec!["2026-06-12T09:00:00Z".to_string()];
        assert!(combine_pending_audio(tmp.path(), &keys, 1024).is_err());
    }

    #[test]
    fn combine_pending_audio_rejects_over_max() {
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path();
        write_pending_audio(root, &pmeta("2026-06-12T09:00:00Z"), b"toolong").unwrap();
        let keys = vec!["2026-06-12T09:00:00Z".to_string()];
        assert!(combine_pending_audio(root, &keys, 3).is_err());
    }

    #[test]
    fn derive_notes_status_ready_when_note_present() {
        assert_eq!(derive_notes_status(true, None, false), NotesStatus::Ready);
        // A present note wins even if a stale error lingers.
        assert_eq!(derive_notes_status(true, Some("boom"), false), NotesStatus::Ready);
    }

    #[test]
    fn derive_notes_status_failed_when_error_and_no_note() {
        assert_eq!(derive_notes_status(false, Some("boom"), false), NotesStatus::Failed);
    }

    #[test]
    fn derive_notes_status_pending_when_no_note_no_error() {
        assert_eq!(derive_notes_status(false, None, false), NotesStatus::Pending);
    }

    #[test]
    fn derive_notes_status_empty_transcript_for_the_no_speech_reason() {
        // A recording with nothing said isn't a failure to report and retry —
        // the UI names it for what it is.
        assert_eq!(
            derive_notes_status(false, Some(NO_SPEECH_NOTES_ERROR), false),
            NotesStatus::EmptyTranscript
        );
    }

    #[test]
    fn notes_in_progress_wins_over_a_present_note() {
        // The final pass is still running over the full audio while a preview
        // note sits in the vault: the UI must keep polling, not call it ready.
        assert_eq!(
            derive_notes_status(true, None, true),
            NotesStatus::Pending
        );
        assert_eq!(
            derive_notes_status(true, None, false),
            NotesStatus::Ready
        );
    }

    #[test]
    fn notes_in_progress_defaults_false_when_absent() {
        let json = r#"{"id":"x","title":"T","createdAt":"2026-06-02T14:30:05.000Z","durationSeconds":12,"status":"done"}"#;
        let meta: RecordingMeta = serde_json::from_str(json).unwrap();
        assert!(!meta.notes_in_progress);
    }

    #[test]
    fn a_recording_with_notes_in_flight_reads_as_pending_for_the_delete_guard() {
        // `delete_local_recording` refuses a `Done` recording whose notes are
        // Pending, precisely so a detached notes task cannot re-create a vault
        // note after the delete. A preview note being present must not defeat it.
        let tmp = tempfile::tempdir().unwrap();
        let dir = create_recording_dir(tmp.path(), "2026-06-02T14-30-05Z").unwrap();
        let mut meta = meta_with("2026-06-02T14-30-05Z", "2026-06-02T14:30:05Z");
        meta.status = RecordingStatus::Done;
        meta.notes_in_progress = true;
        write_meta(&dir, &meta).unwrap();

        let m = read_meta(&dir).unwrap();
        assert_eq!(
            derive_notes_status(/* has_note */ true, m.notes_error.as_deref(), m.notes_in_progress),
            NotesStatus::Pending,
        );
    }

    #[test]
    fn notes_status_empty_transcript_serializes_kebab_case() {
        assert_eq!(
            serde_json::to_string(&NotesStatus::EmptyTranscript).unwrap(),
            r#""empty-transcript""#
        );
    }

    #[test]
    fn derive_notes_status_reports_pending_model_before_generic_failed() {
        assert_eq!(
            derive_notes_status(false, Some(MODELS_NOT_READY_NOTES_ERROR), false),
            NotesStatus::PendingModel
        );
    }

    #[test]
    fn reconcile_leaves_pending_models_untouched() {
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path();
        let id = "2026-06-05T10-00-00Z";
        let dir = create_recording_dir(root, id).unwrap();
        let mut meta = RecordingMeta {
            id: id.into(), title: "T".into(), created_at: "2026-06-05T10:00:00Z".into(),
            duration_seconds: 5, status: RecordingStatus::PendingModels, language: None,
            participants: vec![], model_version: None, error: None, notes_error: None,
            last_clip_end_at: None, audio_file: None, notes_written: None,
            notes_in_progress: false, title_is_default: true, preview: None, notes_model: None,
        };
        write_meta(&dir, &meta).unwrap();

        assert_eq!(reconcile_interrupted_recordings(root).unwrap(), 0);

        meta = read_meta(&dir).unwrap();
        assert_eq!(meta.status, RecordingStatus::PendingModels, "not treated as interrupted");
    }

    #[test]
    fn validate_recording_id_accepts_sanitized_timestamp() {
        assert!(validate_recording_id("2026-06-02T14-30-05Z").is_ok());
    }

    #[test]
    fn validate_recording_id_rejects_traversal() {
        assert!(validate_recording_id("").is_err());
        assert!(validate_recording_id("../etc").is_err());
        assert!(validate_recording_id("a/b").is_err());
        assert!(validate_recording_id("a\\b").is_err());
        assert!(validate_recording_id("C:foo").is_err());
    }

    #[test]
    fn create_dir_and_roundtrip_meta() {
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path();
        let id = "2026-06-02T14-30-05Z";
        let dir = create_recording_dir(root, id).unwrap();
        assert!(dir.is_dir());
        assert_eq!(dir, recordings_dir(root).join(id));

        let meta = RecordingMeta {
            id: id.to_string(),
            title: "Recording 2026-06-02 14:30".to_string(),
            created_at: "2026-06-02T14:30:05Z".to_string(),
            duration_seconds: 42,
            status: RecordingStatus::Transcribing,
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
        };
        write_meta(&dir, &meta).unwrap();
        let read = read_meta(&dir).unwrap();
        assert_eq!(read, meta);
    }

    #[test]
    fn segments_write_read_roundtrip_and_absent_is_none() {
        let tmp = tempfile::tempdir().unwrap();
        let dir = tmp.path();
        // Absent → Ok(None)
        assert_eq!(read_segments(dir).unwrap(), None);
        let sf = SegmentsFile {
            language: Some("en".into()),
            participants: vec![Participant { id: 0, label: "Speaker 1".into() }],
            segments: vec![Segment { speaker: 0, text: "hi".into(), start: 0.0, end: 1.0 }],
        };
        write_segments(dir, &sf).unwrap();
        assert_eq!(read_segments(dir).unwrap(), Some(sf));
    }

    #[test]
    fn offsets_segments_and_participants_and_next_id() {
        let existing = SegmentsFile {
            language: Some("en".into()),
            participants: vec![
                Participant { id: 0, label: "Speaker 1".into() },
                Participant { id: 1, label: "Speaker 2".into() },
            ],
            segments: vec![Segment { speaker: 1, text: "a".into(), start: 0.0, end: 2.0 }],
        };
        assert_eq!(next_speaker_offset(&existing), 2);

        let clip = vec![Segment { speaker: 0, text: "b".into(), start: 0.0, end: 1.0 }];
        let shifted = offset_segments(&clip, 10.0, 2);
        assert_eq!(shifted[0].speaker, 2);
        assert_eq!(shifted[0].start, 10.0);
        assert_eq!(shifted[0].end, 11.0);

        let parts = vec![Participant { id: 0, label: "Speaker 1".into() }];
        let shifted_p = offset_participants(&parts, 2);
        assert_eq!(shifted_p[0].id, 2);
        assert_eq!(shifted_p[0].label, "Speaker 1");
    }

    #[test]
    fn next_speaker_offset_zero_when_empty() {
        let empty = SegmentsFile { language: None, participants: vec![], segments: vec![] };
        assert_eq!(next_speaker_offset(&empty), 0);
    }

    /// Build `count` MPEG-1 Layer III frames at 128 kbps / 44.1 kHz.
    /// Frame length = 144 * 128000 / 44100 = 417 bytes (no padding).
    fn mp3_frames(count: usize, stereo: bool) -> Vec<u8> {
        let mut out = Vec::new();
        for _ in 0..count {
            // 0xFF 0xFB = sync + MPEG-1 + Layer III + no CRC.
            // 0x90 = bitrate index 9 (128 kbps), sample-rate index 0 (44.1 kHz).
            // 0x00 = stereo, 0xC0 = mono (channel mode in the top two bits).
            out.extend_from_slice(&[0xFF, 0xFB, 0x90, if stereo { 0x00 } else { 0xC0 }]);
            out.extend(std::iter::repeat_n(0u8, 417 - 4));
        }
        out
    }

    #[test]
    fn mp3_duration_counts_mono_frames() {
        // 10 frames * 1152 samples / 44100 Hz = 261.2 ms
        assert_eq!(mp3_duration_ms(&mp3_frames(10, false)), 261);
    }

    #[test]
    fn mp3_duration_is_channel_mode_independent() {
        assert_eq!(
            mp3_duration_ms(&mp3_frames(10, true)),
            mp3_duration_ms(&mp3_frames(10, false)),
        );
    }

    #[test]
    fn mp3_duration_of_a_long_chunk_matches_the_frame_count() {
        // ~5 minutes at 128 kbps: 11 490 frames.
        let ms = mp3_duration_ms(&mp3_frames(11_490, false));
        assert!((299_000..=301_000).contains(&ms), "got {ms} ms");
    }

    #[test]
    fn mp3_duration_ignores_leading_garbage_and_trailing_partial_frames() {
        let mut bytes = vec![b'I', b'D', b'3', 0, 0, 0, 0, 0];
        bytes.extend(mp3_frames(4, false));
        bytes.extend_from_slice(&[0xFF, 0xFB]); // truncated final header
        assert_eq!(mp3_duration_ms(&bytes), 104); // 4 frames
    }

    #[test]
    fn mp3_duration_of_non_audio_is_zero() {
        assert_eq!(mp3_duration_ms(b"not audio at all"), 0);
    }

    #[test]
    fn reconcile_fails_recordings_interrupted_by_a_quit() {
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path();
        for (id, status) in [
            ("2026-06-01T10-00-00Z", RecordingStatus::Recording),
            ("2026-06-02T10-00-00Z", RecordingStatus::Transcribing),
            ("2026-06-03T10-00-00Z", RecordingStatus::Done),
            ("2026-06-04T10-00-00Z", RecordingStatus::Failed),
        ] {
            let dir = create_recording_dir(root, id).unwrap();
            let mut meta = meta_with(id, "2026-06-01T10:00:00Z");
            meta.status = status;
            write_meta(&dir, &meta).unwrap();
        }

        assert_eq!(reconcile_interrupted_recordings(root).unwrap(), 2);

        let read = |id: &str| read_meta(&recordings_dir(root).join(id)).unwrap();
        assert_eq!(read("2026-06-01T10-00-00Z").status, RecordingStatus::Failed);
        assert!(read("2026-06-01T10-00-00Z").error.unwrap().contains("quit while recording"));
        assert_eq!(read("2026-06-02T10-00-00Z").status, RecordingStatus::Failed);
        assert_eq!(read("2026-06-03T10-00-00Z").status, RecordingStatus::Done, "untouched");
        assert_eq!(read("2026-06-04T10-00-00Z").status, RecordingStatus::Failed);
        assert!(read("2026-06-04T10-00-00Z").error.is_none(), "not re-stamped");
    }

    #[test]
    fn reconcile_clears_a_stranded_notes_in_progress_flag() {
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path();
        let dir = create_recording_dir(root, "2026-06-03T10-00-00Z").unwrap();
        let mut meta = meta_with("2026-06-03T10-00-00Z", "2026-06-03T10:00:00Z");
        meta.status = RecordingStatus::Done;
        meta.notes_in_progress = true;
        write_meta(&dir, &meta).unwrap();

        assert_eq!(reconcile_interrupted_recordings(root).unwrap(), 1);
        let after = read_meta(&dir).unwrap();
        assert!(!after.notes_in_progress, "no notes task survives a restart");
        assert_eq!(after.status, RecordingStatus::Done, "status is not touched");
    }

    #[test]
    fn reconcile_on_a_missing_recordings_dir_is_a_no_op() {
        let tmp = tempfile::tempdir().unwrap();
        assert_eq!(reconcile_interrupted_recordings(tmp.path()).unwrap(), 0);
    }
}
