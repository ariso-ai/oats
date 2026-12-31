//! Live draft transcript of the recording in progress (Local backend).
//!
//! The recorder webview streams mono 16 kHz PCM here. A long-running
//! `ariso-stt live` sidecar holds the speech model in memory, so each piece
//! costs only its own inference, not a model load. This module decides *what*
//! to transcribe: finished stretches of speech, cut at pauses, plus a
//! provisional re-read of the stretch still being spoken so text appears within
//! a few seconds.
//!
//! The draft lives in memory only and has no speaker labels. Nothing here
//! touches the recording on disk: checkpoints still make the audio crash-safe,
//! and the full pass after Stop still writes the authoritative transcript. Any
//! failure ends the draft and leaves the recording alone.

use crate::speech_model::SpeechModelId;
use serde::{Deserialize, Serialize};
use std::ffi::OsString;
use std::path::Path;
use std::process::Stdio;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;
use tauri::{Emitter, Manager};
use tokio::io::{AsyncBufRead, AsyncBufReadExt, AsyncWrite, AsyncWriteExt};
use tokio::sync::Notify;

const SAMPLE_RATE: usize = 16_000;
/// Loudness is judged in 100 ms frames.
const FRAME: usize = SAMPLE_RATE / 10;
/// Below this RMS (about -50 dBFS) a frame is silence whatever surrounds it.
const SILENCE_RMS: f32 = 100.0;
/// A frame this much quieter than the loudest pending one counts as a pause,
/// so steady room noise above `SILENCE_RMS` doesn't hide the gaps in speech.
const PAUSE_RATIO: f32 = 0.12;
/// Silence that ends a stretch of speech (0.6 s).
const PAUSE_FRAMES: usize = 6;
/// Frames at or above `SILENCE_RMS` a finished piece needs to count as speech.
/// Not judged by `PAUSE_RATIO`: a click would hide quiet speech beside it.
/// A lone blip is one frame; even a short quiet word ("Yes", "Hi") is three or more.
/// Some models invent text ("The.") for near-silence, so blips aren't sent.
const MIN_SPEECH_FRAMES: usize = 2;
/// Speech without a pause is cut here (12 s), at the quietest recent frame.
/// Also bounds each request inside Parakeet's single 15 s window.
const MAX_FRAMES: usize = 120;
/// How far back from `MAX_FRAMES` to look for that quietest frame (4 s).
const CUT_SEARCH_FRAMES: usize = 40;
/// Silence kept ahead of speech so its first sound isn't clipped (0.3 s).
const LEAD_FRAMES: usize = 3;
/// New audio needed before the unfinished stretch is read again (2 s).
const PARTIAL_STEP: usize = SAMPLE_RATE * 2;
/// Audio held while the model loads or falls behind (2 min). Past this the
/// oldest is dropped: a gap in a draft beats unbounded memory.
const MAX_PENDING: usize = SAMPLE_RATE * 120;
/// One push carries about a second; anything near this is not our recorder.
const MAX_PUSH_BYTES: usize = SAMPLE_RATE * 2 * 60;

/// The first load after an install compiles the CoreML model, which is slow.
const LOAD_TIMEOUT: Duration = Duration::from_secs(300);
const REPLY_TIMEOUT: Duration = Duration::from_secs(60);

/// Tells windows to re-read the draft. Carries only the recording id: the text
/// is fetched by the window that shows it, not broadcast to all of them.
const UPDATED_EVENT: &str = "live-transcript-updated";

fn frame_rms(frame: &[i16]) -> f32 {
    let sum: f64 = frame.iter().map(|&s| f64::from(s) * f64::from(s)).sum();
    (sum / frame.len().max(1) as f64).sqrt() as f32
}

/// A piece of audio to transcribe. `start`/`end` are sample offsets into the
/// recorded audio (pauses in the recording are never sent, so they don't count).
#[derive(Debug, PartialEq)]
struct Piece {
    samples: Vec<i16>,
    start: u64,
    end: u64,
    /// False for a provisional read of speech that is still going on.
    is_final: bool,
}

/// Cuts the incoming stream into pieces.
#[derive(Default)]
struct Segmenter {
    pending: Vec<i16>,
    /// Loudness of each whole frame in `pending`.
    levels: Vec<f32>,
    /// Offset of `pending[0]` in the recorded audio.
    start: u64,
    /// `pending` length at the last provisional read.
    last_partial: usize,
}

impl Segmenter {
    fn push(&mut self, samples: &[i16]) {
        self.pending.extend_from_slice(samples);
        while (self.levels.len() + 1) * FRAME <= self.pending.len() {
            let at = self.levels.len() * FRAME;
            self.levels.push(frame_rms(&self.pending[at..at + FRAME]));
        }
        if self.pending.len() > MAX_PENDING {
            let excess = (self.pending.len() - MAX_PENDING).div_ceil(FRAME);
            self.drop_frames(excess);
        }
    }

    fn drop_frames(&mut self, frames: usize) {
        self.pending.drain(..frames * FRAME);
        self.levels.drain(..frames);
        self.start += (frames * FRAME) as u64;
        self.last_partial = self.last_partial.saturating_sub(frames * FRAME);
    }

    fn take(&mut self, frames: usize) -> Piece {
        let piece = self.peek(frames * FRAME, true);
        self.drop_frames(frames);
        self.last_partial = 0;
        piece
    }

    fn peek(&self, samples: usize, is_final: bool) -> Piece {
        Piece {
            samples: self.pending[..samples].to_vec(),
            start: self.start,
            end: self.start + samples as u64,
            is_final,
        }
    }

    /// Whether the first `frames` frames hold more sound than a lone blip.
    fn has_speech(&self, frames: usize) -> bool {
        let audible = self.levels[..frames].iter().filter(|&&l| l >= SILENCE_RMS).count();
        audible >= MIN_SPEECH_FRAMES
    }

    /// The next piece worth transcribing, or `None` until more audio arrives.
    /// `closed` means no more will: whatever speech is left is final.
    fn next(&mut self, closed: bool) -> Option<Piece> {
        // Each pass either returns or discards a blip too short to be speech,
        // so the audio behind it is still judged in this call.
        'pieces: loop {
            // Judged by the absolute floor only: relative to a loud voice later
            // in the buffer, a quiet one speaking first would be thrown away.
            let Some(first_speech) = self.levels.iter().position(|&l| l >= SILENCE_RMS) else {
                self.drop_frames(self.levels.len().saturating_sub(LEAD_FRAMES));
                return None;
            };
            self.drop_frames(first_speech.saturating_sub(LEAD_FRAMES));

            let window = &self.levels[..self.levels.len().min(MAX_FRAMES)];
            let loudest = window.iter().copied().fold(0.0, f32::max);
            let threshold = SILENCE_RMS.max(loudest * PAUSE_RATIO);
            let mut spoken = false;
            let mut quiet = 0;
            for (i, &level) in window.iter().enumerate() {
                if level >= threshold {
                    spoken = true;
                    quiet = 0;
                } else {
                    quiet += 1;
                    if spoken && quiet == PAUSE_FRAMES {
                        // Cut mid-pause, leaving silence on both sides.
                        let cut = i + 1 - PAUSE_FRAMES / 2;
                        if !self.has_speech(cut) {
                            self.drop_frames(cut);
                            continue 'pieces;
                        }
                        return Some(self.take(cut));
                    }
                }
            }

            if window.len() == MAX_FRAMES {
                let from = MAX_FRAMES - CUT_SEARCH_FRAMES;
                let quietest = (from..MAX_FRAMES)
                    .min_by(|&a, &b| window[a].total_cmp(&window[b]))
                    .unwrap_or(MAX_FRAMES - 1);
                return Some(self.take(quietest + 1));
            }
            if closed {
                let has_speech = self.has_speech(self.levels.len());
                let piece = self.peek(self.pending.len(), true);
                self.start = piece.end;
                self.last_partial = 0;
                self.pending.clear();
                self.levels.clear();
                return has_speech.then_some(piece);
            }
            if self.pending.len() >= self.last_partial + PARTIAL_STEP {
                self.last_partial = self.pending.len();
                return Some(self.peek(self.pending.len(), false));
            }
            return None;
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct LiveSegment {
    pub start_ms: u64,
    pub text: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum LiveStatus {
    /// The speech model is still loading.
    Loading,
    Listening,
    /// The recording stopped; the draft stays readable until the next one.
    Ended,
    Failed,
}

struct State {
    audio: Segmenter,
    closed: bool,
    status: LiveStatus,
    segments: Vec<LiveSegment>,
    partial: Option<LiveSegment>,
}

/// One recording's draft, shared by the commands and its worker.
struct Session {
    id: String,
    /// Tells apart two sessions of one recording ("Continue this meeting"
    /// twice), whose segments both count from zero.
    number: u64,
    appended: bool,
    state: Mutex<State>,
    wake: Notify,
}

impl Session {
    fn new(id: String, appended: bool) -> Self {
        static NEXT: AtomicU64 = AtomicU64::new(1);
        Self {
            id,
            number: NEXT.fetch_add(1, Ordering::Relaxed),
            appended,
            state: Mutex::new(State {
                audio: Segmenter::default(),
                closed: false,
                status: LiveStatus::Loading,
                segments: Vec::new(),
                partial: None,
            }),
            wake: Notify::new(),
        }
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(|e| e.into_inner())
    }

    fn push(&self, samples: &[i16]) -> Result<(), String> {
        {
            let mut state = self.lock();
            if state.closed || state.status == LiveStatus::Failed {
                return Err("the live transcript has ended".to_string());
            }
            state.audio.push(samples);
        }
        self.wake.notify_one();
        Ok(())
    }

    fn close(&self) {
        self.lock().closed = true;
        self.wake.notify_one();
    }

    fn view(&self, from: usize) -> LiveView {
        let state = self.lock();
        LiveView {
            session: self.number,
            status: state.status,
            appended: self.appended,
            segments: state.segments.get(from..).unwrap_or_default().to_vec(),
            partial: state.partial.clone(),
        }
    }
}

/// What a window needs to show the draft: the segments it hasn't seen yet, and
/// the provisional text of the speech in progress.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct LiveView {
    session: u64,
    status: LiveStatus,
    /// This session continues an existing recording, whose own transcript still
    /// stands. Otherwise the draft covers the whole recording.
    appended: bool,
    segments: Vec<LiveSegment>,
    partial: Option<LiveSegment>,
}

/// One JSON line from the sidecar; see `LiveServer.swift` for the protocol.
#[derive(Deserialize, Default)]
#[serde(default)]
struct Reply {
    ready: bool,
    text: Option<String>,
    error: Option<String>,
}

async fn read_reply<R: AsyncBufRead + Unpin>(
    reader: &mut R,
    timeout: Duration,
) -> Result<Reply, String> {
    let mut line = String::new();
    let read = tokio::time::timeout(timeout, reader.read_line(&mut line))
        .await
        .map_err(|_| "ariso-stt live timed out".to_string())?
        .map_err(|e| format!("read ariso-stt live: {e}"))?;
    if read == 0 {
        return Err("ariso-stt live exited".to_string());
    }
    // The line itself stays out of the error: it can hold meeting content.
    serde_json::from_str(&line).map_err(|e| format!("parse ariso-stt live reply: {e}"))
}

async fn write_piece<W: AsyncWrite + Unpin>(writer: &mut W, samples: &[i16]) -> std::io::Result<()> {
    let mut frame = Vec::with_capacity(4 + samples.len() * 2);
    frame.extend_from_slice(&((samples.len() * 2) as u32).to_le_bytes());
    for sample in samples {
        frame.extend_from_slice(&sample.to_le_bytes());
    }
    writer.write_all(&frame).await?;
    writer.flush().await
}

/// Feed pieces to the sidecar until the session closes, recording each result.
async fn run_session<R, W>(
    session: &Session,
    mut reader: R,
    mut writer: W,
    updated: impl Fn(),
) -> Result<(), String>
where
    R: AsyncBufRead + Unpin,
    W: AsyncWrite + Unpin,
{
    if !read_reply(&mut reader, LOAD_TIMEOUT).await?.ready {
        return Err("ariso-stt live did not report ready".to_string());
    }
    session.lock().status = LiveStatus::Listening;
    updated();

    loop {
        let (piece, closed) = {
            let mut state = session.lock();
            let closed = state.closed;
            (state.audio.next(closed), closed)
        };
        let Some(piece) = piece else {
            if closed {
                return Ok(());
            }
            session.wake.notified().await;
            continue;
        };
        write_piece(&mut writer, &piece.samples)
            .await
            .map_err(|e| format!("write ariso-stt live: {e}"))?;
        let reply = read_reply(&mut reader, REPLY_TIMEOUT).await?;
        if let Some(error) = reply.error {
            // One bad piece is a gap in the draft, not the end of it.
            eprintln!("live transcript piece failed: {error}");
        }
        let text = reply.text.unwrap_or_default().trim().to_string();
        let segment = (!text.is_empty()).then(|| LiveSegment {
            start_ms: piece.start * 1000 / SAMPLE_RATE as u64,
            text,
        });
        {
            let mut state = session.lock();
            if piece.is_final {
                state.partial = None;
                state.segments.extend(segment);
            } else {
                state.partial = segment;
            }
        }
        updated();
    }
}

fn live_args(models: &Path, model: SpeechModelId) -> Vec<OsString> {
    let mut args: Vec<OsString> = vec!["live".into(), "--models".into(), models.into()];
    if model != SpeechModelId::Parakeet {
        args.push("--asr-model".into());
        args.push(model.id().into());
    }
    args
}

async fn run_sidecar(
    session: &Session,
    models: &Path,
    model: SpeechModelId,
    updated: impl Fn(),
) -> Result<(), String> {
    let bin = crate::transcribe::sidecar_path()?;
    let mut command = tokio::process::Command::new(&bin);
    command
        .args(live_args(models, model))
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        // Dropping the worker (a newer recording started) ends the sidecar too.
        .kill_on_drop(true);
    crate::transcribe::configure_background_process(&mut command);
    let mut child = command
        .spawn()
        .map_err(|e| format!("spawn {}: {e}", bin.display()))?;
    let stdin = child.stdin.take().ok_or("ariso-stt live has no stdin")?;
    let stdout = child.stdout.take().ok_or("ariso-stt live has no stdout")?;
    run_session(session, tokio::io::BufReader::new(stdout), stdin, updated).await
}

struct Running {
    session: Arc<Session>,
    worker: tauri::async_runtime::JoinHandle<()>,
}

/// The current (or most recent) recording's draft. There is only ever one
/// recorder, so there is only ever one draft.
#[derive(Default)]
pub struct LiveTranscripts(Mutex<Option<Running>>);

impl LiveTranscripts {
    fn lock(&self) -> std::sync::MutexGuard<'_, Option<Running>> {
        self.0.lock().unwrap_or_else(|e| e.into_inner())
    }

    fn get(&self, id: &str) -> Option<Arc<Session>> {
        self.lock()
            .as_ref()
            .filter(|r| r.session.id == id)
            .map(|r| r.session.clone())
    }

    /// End whatever draft is running, e.g. because the recorder window is gone.
    pub fn close(&self) {
        if let Some(running) = self.lock().as_ref() {
            running.session.close();
        }
    }
}

/// Start drafting the recording `id`. Fails when the selected speech model
/// isn't installed; the sidecar must never go looking for it online.
#[tauri::command]
pub async fn live_transcript_start(
    app: tauri::AppHandle,
    id: String,
    appended: bool,
) -> Result<(), String> {
    crate::storage::validate_recording_id(&id)?;
    let root = crate::storage::ariso_root()?;
    let model = crate::speech_model::selected();
    if !crate::model_manager::speech_is_ready(&root, model) {
        return Err("the speech model isn't downloaded".to_string());
    }
    let models = crate::storage::models_dir(&root);
    let session = Arc::new(Session::new(id, appended));

    let transcripts = app.state::<LiveTranscripts>();
    let mut current = transcripts.lock();
    if let Some(previous) = current.take() {
        previous.worker.abort();
    }
    let worker = tauri::async_runtime::spawn({
        let (app, session) = (app.clone(), session.clone());
        async move {
            let updated = || {
                let _ = app.emit(UPDATED_EVENT, &session.id);
            };
            let result = run_sidecar(&session, &models, model, updated).await;
            {
                let mut state = session.lock();
                state.partial = None;
                state.audio = Segmenter::default();
                state.status = match result {
                    Ok(()) => LiveStatus::Ended,
                    Err(e) => {
                        eprintln!("live transcript: {e}");
                        LiveStatus::Failed
                    }
                };
            }
            updated();
        }
    });
    let id = session.id.clone();
    *current = Some(Running { session, worker });
    drop(current);
    let _ = app.emit(UPDATED_EVENT, id);
    Ok(())
}

#[derive(Deserialize)]
struct PushArgs {
    id: String,
}

/// The next stretch of recorded audio, as raw little-endian Int16 mono 16 kHz.
/// Raw body for the reason in `raw_ipc`: the webview thread sending it is the
/// one encoding the recording.
#[tauri::command]
pub async fn live_transcript_push(
    transcripts: tauri::State<'_, LiveTranscripts>,
    request: tauri::ipc::Request<'_>,
) -> Result<(), String> {
    let body = crate::raw_ipc::body_bytes(&request)?;
    let PushArgs { id } = crate::raw_ipc::meta(&request)?;
    if body.len() > MAX_PUSH_BYTES || body.len() % 2 != 0 {
        return Err(format!("invalid live audio of {} bytes", body.len()));
    }
    let samples: Vec<i16> = body
        .chunks_exact(2)
        .map(|b| i16::from_le_bytes([b[0], b[1]]))
        .collect();
    transcripts
        .get(&id)
        .ok_or("no live transcript for this recording")?
        .push(&samples)
}

#[tauri::command]
pub async fn live_transcript_stop(
    transcripts: tauri::State<'_, LiveTranscripts>,
    id: String,
) -> Result<(), String> {
    if let Some(session) = transcripts.get(&id) {
        session.close();
    }
    Ok(())
}

/// The draft of recording `id` from segment `from` on, or `None` if it has none.
#[tauri::command]
pub async fn live_transcript_read(
    transcripts: tauri::State<'_, LiveTranscripts>,
    id: String,
    from: usize,
) -> Result<Option<LiveView>, String> {
    Ok(transcripts.get(&id).map(|session| session.view(from)))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::AtomicUsize;
    use tokio::io::{AsyncReadExt, BufReader};

    fn tone(seconds: f32, amplitude: i16) -> Vec<i16> {
        (0..(seconds * SAMPLE_RATE as f32) as usize)
            .map(|i| if i % 2 == 0 { amplitude } else { -amplitude })
            .collect()
    }

    fn seconds(samples: u64) -> f32 {
        samples as f32 / SAMPLE_RATE as f32
    }

    #[test]
    fn silence_is_never_transcribed_or_kept() {
        let mut s = Segmenter::default();
        s.push(&tone(30.0, 10));
        assert_eq!(s.next(false), None);
        assert_eq!(s.next(true), None);
        assert!(s.pending.len() <= LEAD_FRAMES * FRAME);
    }

    #[test]
    fn a_pause_ends_a_piece_and_time_is_measured_from_the_recording_start() {
        let mut s = Segmenter::default();
        s.push(&tone(5.0, 0));
        s.push(&tone(3.0, 3000));
        s.push(&tone(1.0, 0));
        let piece = s.next(false).unwrap();
        assert!(piece.is_final);
        assert!((seconds(piece.start) - 4.7).abs() < 0.01);
        assert!((seconds(piece.end) - 8.3).abs() < 0.01);
        assert_eq!(s.next(false), None);
    }

    #[test]
    fn ongoing_speech_is_read_provisionally_as_it_grows() {
        let mut s = Segmenter::default();
        s.push(&tone(1.0, 3000));
        assert_eq!(s.next(false), None);
        s.push(&tone(1.0, 3000));
        let first = s.next(false).unwrap();
        assert!(!first.is_final);
        assert_eq!(s.next(false), None, "nothing new to read");
        s.push(&tone(2.0, 3000));
        let second = s.next(false).unwrap();
        assert!(!second.is_final);
        assert_eq!((second.start, seconds(second.end)), (first.start, 4.0));
    }

    #[test]
    fn unbroken_speech_is_cut_at_its_quietest_moment_without_losing_audio() {
        let mut s = Segmenter::default();
        s.push(&tone(10.0, 3000));
        s.push(&tone(0.1, 1000));
        s.push(&tone(4.9, 3000));
        let piece = s.next(false).unwrap();
        assert!(piece.is_final);
        assert!((seconds(piece.end) - 10.1).abs() < 0.01);
        assert_eq!(s.next(true).unwrap().start, piece.end);
    }

    #[test]
    fn a_quiet_speaker_before_a_loud_one_is_kept() {
        let mut s = Segmenter::default();
        s.push(&tone(2.0, 300));
        s.push(&tone(2.0, 20000));
        assert_eq!(s.next(true).unwrap().start, 0);
    }

    #[test]
    fn closing_finishes_the_speech_still_pending() {
        let mut s = Segmenter::default();
        s.push(&tone(1.05, 3000));
        let piece = s.next(true).unwrap();
        assert!(piece.is_final);
        assert_eq!(piece.samples.len(), tone(1.05, 0).len());
        assert_eq!(s.next(true), None);
    }

    fn blip_in_silence() -> Segmenter {
        let mut s = Segmenter::default();
        s.push(&tone(2.0, 0));
        s.push(&tone(0.1, 150));
        s.push(&tone(1.0, 0));
        s
    }

    #[test]
    fn a_lone_blip_in_silence_is_never_transcribed() {
        let mut s = blip_in_silence();
        assert_eq!(s.next(false), None);
        assert_eq!(s.next(true), None);

        let mut s = blip_in_silence();
        assert_eq!(s.next(true), None, "closing doesn't send it either");

        let mut s = Segmenter::default();
        s.push(&tone(2.0, 0));
        s.push(&tone(0.1, 150));
        s.push(&tone(0.3, 0));
        assert_eq!(s.next(false), None);
        assert_eq!(s.next(true), None, "nor a blip cut short by the close");
    }

    #[test]
    fn blips_spread_through_a_long_silence_are_dropped_and_released() {
        let mut s = Segmenter::default();
        for _ in 0..60 {
            s.push(&tone(0.1, 150));
            s.push(&tone(0.9, 0));
        }
        assert_eq!(s.next(false), None);
        assert!(s.pending.len() <= SAMPLE_RATE, "pending kept {}", s.pending.len());
        assert_eq!(s.next(true), None);
    }

    #[test]
    fn speech_after_a_discarded_blip_is_still_returned_in_place() {
        // Quiet enough (threshold stays at SILENCE_RMS) that the blip counts as
        // loud and is discarded, rather than absorbed as lead-in silence.
        let mut s = blip_in_silence();
        s.push(&tone(2.0, 500));
        s.push(&tone(1.0, 0));
        let piece = s.next(false).unwrap();
        assert!(piece.is_final);
        assert!((seconds(piece.start) - 2.8).abs() < 0.01, "start {}", seconds(piece.start));
        assert!((seconds(piece.end) - 5.4).abs() < 0.01, "end {}", seconds(piece.end));
        assert_eq!(s.next(false), None);
    }

    #[test]
    fn a_short_quiet_word_is_still_transcribed() {
        let mut s = Segmenter::default();
        s.push(&tone(2.0, 0));
        s.push(&tone(0.3, 300));
        s.push(&tone(1.0, 0));
        assert!(s.next(false).unwrap().is_final);

        let mut s = Segmenter::default();
        s.push(&tone(2.0, 0));
        s.push(&tone(0.3, 300));
        assert!(s.next(true).unwrap().is_final);
    }

    #[test]
    fn quiet_speech_beside_a_loud_click_is_still_transcribed() {
        // The click lifts the pause threshold to 600, above the speech.
        let mut s = Segmenter::default();
        s.push(&tone(3.0, 300));
        s.push(&tone(0.1, 5000));
        s.push(&tone(1.0, 0));
        let piece = s.next(false).expect("speech before a pause");
        assert!(piece.is_final);
        assert_eq!(piece.start, 0);
        assert!((seconds(piece.end) - 3.4).abs() < 0.01, "end {}", seconds(piece.end));
    }

    #[test]
    fn quiet_speech_beside_a_loud_click_survives_the_close() {
        let mut s = Segmenter::default();
        s.push(&tone(3.0, 300));
        s.push(&tone(0.1, 5000));
        let piece = s.next(true).expect("speech cut short by the close");
        assert!(piece.is_final);
        assert_eq!((piece.start, seconds(piece.end)), (0, 3.1));
    }

    #[test]
    fn a_backlog_is_bounded_and_keeps_its_place_in_time() {
        let mut s = Segmenter::default();
        s.push(&tone(200.0, 3000));
        assert_eq!(s.pending.len(), MAX_PENDING);
        assert_eq!(seconds(s.start), 80.0);
    }

    #[test]
    fn argv_names_only_a_non_default_model() {
        let args = |m| live_args(Path::new("/m"), m);
        assert_eq!(args(SpeechModelId::Parakeet), ["live", "--models", "/m"]);
        assert_eq!(
            args(SpeechModelId::Qwen3Asr),
            ["live", "--models", "/m", "--asr-model", "qwen3-asr-0.6b-4bit"]
        );
        assert_eq!(
            args(SpeechModelId::TinyAsrEnRuUk),
            ["live", "--models", "/m", "--asr-model", "tinyasr-en-ru-uk"]
        );
    }

    /// Runs a session against a scripted sidecar: `replies[i]` answers frame i.
    async fn run_scripted(session: &Session, replies: &[&str]) -> (Result<(), String>, usize) {
        let (host, sidecar) = tokio::io::duplex(1 << 20);
        let (host_read, host_write) = tokio::io::split(host);
        let updates = AtomicUsize::new(0);
        let script = async move {
            let (mut read, mut write) = tokio::io::split(sidecar);
            write.write_all(b"{\"ready\":true}\n").await.unwrap();
            for reply in replies {
                let count = read.read_u32_le().await.unwrap();
                let mut body = vec![0; count as usize];
                read.read_exact(&mut body).await.unwrap();
                write.write_all(format!("{reply}\n").as_bytes()).await.unwrap();
            }
        };
        let run = run_session(session, BufReader::new(host_read), host_write, || {
            updates.fetch_add(1, Ordering::Relaxed);
        });
        let (result, ()) = tokio::join!(run, script);
        (result, updates.into_inner())
    }

    fn two_utterances(session: &Session) {
        for _ in 0..2 {
            session.push(&tone(2.0, 3000)).unwrap();
            session.push(&tone(1.0, 0)).unwrap();
        }
        session.close();
    }

    #[tokio::test]
    async fn a_session_collects_segments_and_skips_empty_and_failed_pieces() {
        let session = Session::new("r".into(), false);
        two_utterances(&session);
        session.lock().closed = false;
        session.push(&tone(2.0, 3000)).unwrap();
        session.close();

        let (result, updates) = run_scripted(
            &session,
            &[r#"{"text":" Hello. "}"#, r#"{"error":"boom"}"#, r#"{"text":"Bye."}"#],
        )
        .await;
        assert_eq!(result, Ok(()));
        assert_eq!(updates, 4);
        let view = session.view(0);
        let got: Vec<_> = view.segments.iter().map(|s| (s.start_ms, s.text.as_str())).collect();
        assert_eq!(got, [(0, "Hello."), (5700, "Bye.")]);
        assert_eq!(view.partial, None);
        assert_eq!(session.view(1).segments.len(), 1);
        assert!(session.view(9).segments.is_empty());
    }

    #[tokio::test]
    async fn a_provisional_read_is_replaced_by_the_finished_one() {
        let session = Session::new("r".into(), false);
        session.push(&tone(2.0, 3000)).unwrap();
        let (host, sidecar) = tokio::io::duplex(1 << 20);
        let (host_read, host_write) = tokio::io::split(host);
        let script = async {
            let (mut read, mut write) = tokio::io::split(sidecar);
            write.write_all(b"{\"ready\":true}\n{\"text\":\"Hel\"}\n").await.unwrap();
            let count = read.read_u32_le().await.unwrap();
            let mut body = vec![0; count as usize];
            read.read_exact(&mut body).await.unwrap();
            while session.view(0).partial.is_none() {
                tokio::task::yield_now().await;
            }
            assert_eq!(session.view(0).partial.unwrap().text, "Hel");
            assert!(session.view(0).segments.is_empty());
            session.close();
            write.write_all(b"{\"text\":\"Hello\"}\n").await.unwrap();
            read
        };
        let run = run_session(&session, BufReader::new(host_read), host_write, || {});
        let (result, _read) = tokio::join!(run, script);
        assert_eq!(result, Ok(()));
        let view = session.view(0);
        assert_eq!(view.partial, None);
        assert_eq!(view.segments[0].text, "Hello");
    }

    #[tokio::test]
    async fn a_dead_sidecar_is_an_error_and_a_closed_session_takes_no_audio() {
        let session = Session::new("r".into(), false);
        two_utterances(&session);
        let (result, _) = run_scripted(&session, &[r#"{"text":"One"}"#]).await;
        assert!(result.is_err());
        assert!(session.push(&[0; 10]).is_err());
    }
}
