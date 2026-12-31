import { invoke } from '@tauri-apps/api/core';
import { getCurrentWebviewWindow } from '@tauri-apps/api/webviewWindow';
import { load } from '@tauri-apps/plugin-store';
import { open as openDialog, save as saveDialog } from '@tauri-apps/plugin-dialog';
import { parseNotesModel, type NotesModelId, type RemoteProvider, type CustomEndpoint } from './notesModels';
import { parseSpeechModelKey, speechModelIdFromKey, type SpeechModelId } from './modelCatalog';
import { parseTheme, type Theme } from './themeSetting';

export type { SpeechModelId };

export type { NotesModelId, RemoteProvider, CustomEndpoint };

// Broadcast by the backend to every window whenever the stored session changes:
// sign-in or sign-out from any window, or a native path clearing a session the
// server rejected. It carries no payload; listeners re-read via checkSession().
export const AUTH_CHANGED_EVENT = 'auth://changed';

// Broadcast after the session moved to another Ariso workspace: everything
// loaded from the previous one is stale. Follows AUTH_CHANGED_EVENT.
export const WORKSPACE_CHANGED_EVENT = 'workspace://changed';

/** `workspace.switchTo` rejects with this while a recording or upload is running. */
export const WORKSPACE_SWITCH_BUSY = 'workspace-switch-busy';

/** Header carrying the non-binary arguments of a raw-body command. */
const RAW_META_HEADER = 'x-oats-meta';

// Tauri only takes the raw-body fast path when the bytes ARE the whole args
// payload — nesting a Uint8Array inside an object drops back to JSON, which for
// a 48 MB recording costs ~15 s (and `number[]` costs ~30 s) of main-thread
// serialization versus ~44 ms raw. So audio commands send the bytes alone and
// pass everything else through this header, hex-encoded so that a title with
// non-ASCII characters stays a legal header value. Mirrors `raw_ipc.rs`.
function rawMetaOptions(meta: unknown): { headers: Record<string, string> } {
  const json = new TextEncoder().encode(JSON.stringify(meta));
  let hex = '';
  for (const byte of json) hex += byte.toString(16).padStart(2, '0');
  return { headers: { [RAW_META_HEADER]: hex } };
}

export interface SignInResult {
  success?: boolean;
  sessionToken?: string;
  error?: string;
}

interface SessionResult {
  sessionToken: string;
}

interface CalendarConnectResult {
  status?: string;
  error?: string;
}

/** Why the desktop app has no Calendar read access, per the API. */
export type CalendarStatus =
  | { connected: true }
  | { connected: false; reason?: string };

interface ApiResponse {
  status: number;
  data: unknown;
}

// Error emitted by the backend when a pending sign-in is canceled (user gave
// up waiting on the browser). Views treat it as a silent cancel, not a failure.
export const SIGN_IN_CANCELED_ERROR = 'Sign-in canceled';

type SignInCommand = 'google_sign_in' | 'microsoft_sign_in';

/**
 * Run a browser sign-in command and wait for its "oauth-result". The providers
 * share the event name because the backend delivers results only to the window
 * that started the attempt, and tells a superseded attempt it was canceled.
 */
async function browserSignIn(command: SignInCommand): Promise<SignInResult> {
  let resolveResult: (result: SignInResult) => void;
  const resultPromise = new Promise<SignInResult>((resolve) => {
    resolveResult = resolve;
  });

  // Await listener setup before triggering the flow. The backend's
  // "oauth-result" emit is scoped to this webview (it carries the session
  // token), so listen on the current webview window. If setup fails, let
  // it throw here rather than starting a sign-in that can never resolve
  // resultPromise.
  const unlisten = await getCurrentWebviewWindow().listen<SignInResult>(
    'oauth-result',
    (event) => {
      resolveResult(event.payload);
    }
  );

  try {
    // Trigger the OAuth flow — opens the sign-in page in the default browser
    const immediate = await invoke<SignInResult>(command);

    // If the command itself returned an error (e.g. prepare-state failed), return it
    if (immediate.error) {
      return { error: immediate.error };
    }

    // Wait for the browser flow to hit the loopback callback and complete
    return await resultPromise;
  } finally {
    unlisten();
  }
}

export const auth = {
  googleSignIn(): Promise<SignInResult> {
    return browserSignIn('google_sign_in');
  },

  microsoftSignIn(): Promise<SignInResult> {
    return browserSignIn('microsoft_sign_in');
  },

  /**
   * Abort this window's pending browser flow: either sign-in, or Calendar
   * connect. A flow another window started is left running.
   */
  async cancelSignIn(): Promise<void> {
    await invoke('cancel_sign_in');
  },

  /** Whether the API already holds Calendar read access for this user. */
  async calendarStatus(): Promise<CalendarStatus> {
    const res = await api.request('GET', '/desktop/google-calendar-status');
    if (res.status !== 200) {
      throw new Error(`calendar status: ${res.status}`);
    }
    // api_request falls back to null when the body does not decode as JSON,
    // keeping the real status — so a 200 can still arrive shapeless. Fail with
    // a legible message instead of a TypeError on `.connected` downstream.
    if (typeof res.data !== 'object' || res.data === null) {
      throw new Error('calendar status: malformed response');
    }
    return res.data as CalendarStatus;
  },

  /**
   * Second hop of desktop Google auth. Sign-in cannot widen an existing grant
   * without dropping the scopes already on file, so Calendar is acquired here
   * through the additive Workspace connect flow. Mirrors browserSignIn(), but
   * the loopback carries no token — only a status marker.
   */
  async connectGoogleCalendar(): Promise<CalendarConnectResult> {
    let resolveResult: (result: CalendarConnectResult) => void;
    const resultPromise = new Promise<CalendarConnectResult>((resolve) => {
      resolveResult = resolve;
    });

    const unlisten = await getCurrentWebviewWindow().listen<CalendarConnectResult>(
      'calendar-connect-result',
      (event) => {
        resolveResult(event.payload);
      }
    );

    try {
      const immediate = await invoke<CalendarConnectResult>('connect_google_calendar');
      if (immediate.error) {
        return { error: immediate.error };
      }
      return await resultPromise;
    } finally {
      unlisten();
    }
  },

  /**
   * Run the Calendar hop only when the API says access is missing.
   *
   * Callers invoke this right after a sign-in, never on plain app launch, so a
   * user who declines Calendar on the granular-consent screen is not
   * re-prompted every time they open the app — only next time they sign in.
   */
  async ensureCalendarAccess(): Promise<CalendarStatus> {
    const status = await auth.calendarStatus();
    if (status.connected) {
      return status;
    }
    const result = await auth.connectGoogleCalendar();
    if (result.error) {
      throw new Error(result.error);
    }
    return result.status === 'connected'
      ? { connected: true }
      : { connected: false, reason: result.status };
  },

  async checkSession(): Promise<{ sessionToken: string } | null> {
    return invoke<SessionResult | null>('check_session');
  },

  async signOut(): Promise<void> {
    await invoke('sign_out');
  },
};

export const workspace = {
  /** Move the session to another workspace. The new token stays in Rust. */
  switchTo(orgId: string, mappingId: string): Promise<void> {
    return invoke('switch_workspace', { orgId, mappingId });
  },
  /** The session's workspace id if known. Reads local state only. */
  currentId(): Promise<string | null> {
    return invoke<string | null>('session_workspace_id');
  },
};

export const api = {
  async request(method: string, path: string, body?: unknown): Promise<{ status: number; data: unknown }> {
    return invoke<ApiResponse>('api_request', { method, path, body: body ?? null });
  },

  async uploadFile(
    path: string,
    fileData: number[],
    fileName: string,
    fields?: Record<string, string>
  ): Promise<{ status: number; data: unknown }> {
    return invoke<ApiResponse>('upload_file', {
      path,
      fileData,
      fileName,
      fields: fields ?? {},
    });
  },

  async putPresigned(
    url: string,
    data: number[],
    contentType: string
  ): Promise<number> {
    return invoke<number>('put_presigned', { url, data, contentType });
  },

  /** Raw audio bytes for an Ariso meeting. Rejects with a message prefixed
   *  by the HTTP status (e.g. "404: …") when the server has no audio. */
  async fetchMeetingAudio(
    meetingId: string | number,
    transcriptId?: string
  ): Promise<ArrayBuffer> {
    return invoke<ArrayBuffer>('fetch_meeting_audio', {
      meetingId: String(meetingId),
      transcriptId: transcriptId ?? null,
    });
  },

  /** A diarized speaker's voice sample, addressed by diarization index (the
   *  `Speaker N` → N-1 convention). Samples live per meeting, so one is
   *  playable before the speaker has been assigned to anyone. Rejects with a
   *  status-prefixed message ("404: …") when no sample is stored. */
  async fetchSpeakerAudio(
    meetingId: string | number,
    speakerIndex: number
  ): Promise<ArrayBuffer> {
    return invoke<ArrayBuffer>('fetch_speaker_audio', {
      meetingId: String(meetingId),
      speakerIndex,
    });
  },
};

export interface DesktopConfig {
  pusherKey: string;
  pusherCluster: string;
  webAppBaseUrl: string;
  /** Empty string when this build ships no diagnostics endpoint. */
  sentryDsn: string;
}

export async function getDesktopConfig(): Promise<DesktopConfig> {
  return invoke<DesktopConfig>('get_desktop_config');
}

/** Product-level OS vocabulary shared with Rust. It intentionally omits target
 * architecture because feature decisions should not parse target triples. */
export type PlatformOs = 'macos' | 'windows' | 'linux';

/** Diagnostic identity of the native Local implementation. Frontend workflows
 * branch on `supported`; they do not dispatch directly on this engine label. */
export type LocalBackendEngine = 'swift-mlx' | 'cpp-sidecar' | null;

/** Compile-time feature support reported by the native host. This does not
 * represent OS permission state or whether local model files are installed. */
export interface PlatformCapabilities {
  os: PlatformOs;
  localBackend: { supported: boolean; engine: LocalBackendEngine };
  systemAudio: { supported: boolean; settingsUrl: string | null };
  autoRecord: { supported: boolean };
  nativeShare: { supported: boolean };
  notificationSettingsUrl: string | null;
  microphoneSettingsUrl: string | null;
}

/** Thin IPC boundary for callers that need the native source of truth. Caching
 * and browser/test fallback policy live in `usePlatformCapabilities`. */
export function getPlatformCapabilities(): Promise<PlatformCapabilities> {
  return invoke<PlatformCapabilities>('platform_capabilities');
}

export interface ShareAnchor {
  x: number;
  y: number;
  width: number;
  height: number;
}

/** Open the native macOS share sheet over `text`, anchored to `anchor`
 *  (the Share button's getBoundingClientRect in CSS px). macOS only. */
export function shareTextNative(text: string, anchor: ShareAnchor): Promise<void> {
  return invoke('share_text_native', { text, anchor });
}

export interface PusherAuthResponse {
  auth: string;
  channel_data?: string;
}

export async function pusherAuth(
  socketId: string,
  channelName: string
): Promise<PusherAuthResponse> {
  const res = await api.request('POST', '/pusher/auth', {
    socketId,
    channelName,
  });
  if (res.status !== 200) {
    throw new Error(`Pusher auth failed (${res.status})`);
  }
  return res.data as PusherAuthResponse;
}

export interface UpdateInfo {
  version: string;
  notes: string;
  mandatory: boolean;
}

export interface UpdateStateSnapshot {
  last_check_unix: number | null;
  latest_known: UpdateInfo | null;
  auto_check_enabled: boolean;
  skipped_version: string | null;
  snoozed_until_unix: number | null;
}

export const updater = {
  check(force = false): Promise<void> {
    return invoke('update_check', { force });
  },
  installAndRelaunch(): Promise<void> {
    return invoke('update_install_and_relaunch');
  },
  skipVersion(version: string): Promise<void> {
    return invoke('update_skip_version', { version });
  },
  snooze(): Promise<void> {
    return invoke('update_snooze');
  },
  setAutoCheck(enabled: boolean): Promise<void> {
    return invoke('update_set_auto_check', { enabled });
  },
  getState(): Promise<UpdateStateSnapshot> {
    return invoke('update_get_state');
  },
};

export interface RecordingSummary {
  id: string;
  title: string;
  createdAt: string;
  durationSeconds: number;
  status: 'recording' | 'transcribing' | 'done' | 'failed' | 'pending-models';
  hasAudio: boolean;
  hasNote: boolean;
  hasTranscript: boolean;
  notesStatus: NotesStatus;
}

/** `empty-transcript`: nothing was said, so notes were deliberately skipped —
 *  not a failure, and nothing a retry can fix. `pending-model`: the transcript
 *  exists but the on-device notes model isn't downloaded yet — also not a
 *  failure, and resolves on its own once the download finishes. */
export type NotesStatus = 'pending' | 'ready' | 'failed' | 'empty-transcript' | 'pending-model';

/** Mirrors the Rust `RecordingStatusView`. Drives the detail panel's local
 *  generation poller (tab enable/disable + the inline status chip). */
export interface RecordingStatusView {
  status: RecordingSummary['status'];
  hasTranscript: boolean;
  hasNote: boolean;
  notesStatus: NotesStatus;
  /** Preview checkpoints committed so far (0 outside a checkpointed recording). */
  previewCheckpoints: number;
  /** RFC3339 time oats last wrote this recording's note, or null. */
  notesWritten: string | null;
  /** Transcription failure detail when `status === 'failed'`, or undefined. */
  error?: string;
}

/** One Obsidian task in a vault note (`vault::NoteTask`). */
export interface VaultTask {
  /** The task's own text, Tasks emoji metadata stripped. */
  text: string;
  /** Index into the note's body lines — `setVaultTaskDone`'s `line`. Null for
   *  a legacy plain bullet, which has no checkbox to tick. */
  line: number | null;
  /** The line as it stands on disk — `setVaultTaskDone`'s `expected` guard. */
  raw: string;
  done: boolean;
  /** The `✅ YYYY-MM-DD` completion date of a done task, when it carries one. */
  doneAt: string | null;
}

export interface VaultTaskGroup {
  oatsId: string;
  tasks: VaultTask[];
}

export interface LocalFinalizeResult {
  backend: 'local';
  id: string;
  title: string;
  status: 'recording' | 'transcribing' | 'done' | 'failed' | 'pending-models';
}

/** Mirrors the Rust `CheckpointResult`. `ingestedBytes` is the recorder's new
 *  `lastCheckpointByte`; it only advances on a committed write, so an error
 *  leaves the next checkpoint resending from the same offset. */
export interface LocalCheckpointResult {
  ingestedBytes: number;
  transcriptUpdated: boolean;
  /** The recording was already finalized (or is an append target): nothing was
   *  written and nothing more will be. */
  stale: boolean;
}

export interface LiveTranscriptSegment {
  /** Offset into this session's recorded audio (pauses excluded). */
  startMs: number;
  text: string;
}

/** Mirrors the Rust `LiveView`. */
export interface LiveTranscriptView {
  /** Changes when a new session starts on the same recording id. */
  session: number;
  status: 'loading' | 'listening' | 'ended' | 'failed';
  /** The session continues a recording whose own transcript still stands. */
  appended: boolean;
  segments: LiveTranscriptSegment[];
  /** Provisional text of the speech still going on; replaced as it grows. */
  partial: LiveTranscriptSegment | null;
}

/** Emitted with the recording id whenever its live draft changes. */
export const LIVE_TRANSCRIPT_UPDATED = 'live-transcript-updated';

/** Which downloadable local model a size/delete call names. Mirrors the Rust
 *  `LocalModelKind` — a closed set, never a path. */
export type LocalModelKind = 'notes' | 'speech';

export interface ModelSizes {
  notes: number | null;
  /** Per speech model available on this platform; absent = not offered here. */
  speech: Partial<Record<SpeechModelId, number | null>>;
}

/** One speech model's own readiness, as reported by `local_model_status`. */
export interface SpeechModelStatus {
  id: SpeechModelId;
  ready: boolean;
}

export interface ModelStatus {
  /** Readiness of the *selected* speech model. */
  state: 'not_downloaded' | 'downloading' | 'ready' | 'error' | 'unsupported';
  version?: string;
  /** Whether the on-device notes LLM (gemma) has been downloaded. */
  llmReady?: boolean;
  /** Every speech model this platform offers, with its own readiness. */
  speech?: SpeechModelStatus[];
}

/** `model://stt/progress` payload: which speech model, and how far along. */
export interface SttProgress {
  model: SpeechModelId;
  fraction: number;
}

/** One diarized voice in a local recording. `id` is stable across clip appends
 *  (an appended clip's ids are offset, never renumbered), so it — not array
 *  position — is what a rename matches on. */
export interface Participant {
  id: number;
  label: string;
}

export interface TranscriptTranslationReply {
  /** Aligned with the request. Null: already in the target language, or it
   *  couldn't be translated. */
  texts: (string | null)[];
  /** Languages to install in System Settings before this can work. */
  needsDownload: string[];
}

export const local = {
  finalizeRecording(
    audio: Uint8Array,
    title: string,
    createdAt: string,
    durationSeconds: number,
    appendTo?: string,
    forceNew?: boolean
  ): Promise<LocalFinalizeResult> {
    return invoke<LocalFinalizeResult>(
      'local_finalize_recording',
      audio,
      rawMetaOptions({ title, createdAt, durationSeconds, appendTo, forceNew })
    );
  },
  /** Persist and transcribe the audio captured since `startByte` of a still-
   *  running local recording, merging it into that recording's preview
   *  transcript and notes. Raw-body transport for the same reason as
   *  `finalizeRecording` — see `rawMetaOptions`. */
  checkpointRecording(
    audio: Uint8Array,
    id: string,
    createdAt: string,
    title: string,
    startByte: number
  ): Promise<LocalCheckpointResult> {
    return invoke<LocalCheckpointResult>(
      'local_checkpoint_recording',
      audio,
      rawMetaOptions({ id, createdAt, title, startByte })
    );
  },
  /** Start drafting a live transcript of the recording in progress. Rejects
   *  when the speech model isn't installed. `appended`: the session continues
   *  an existing recording rather than starting its own. */
  liveTranscriptStart(id: string, appended: boolean): Promise<void> {
    return invoke('live_transcript_start', { id, appended });
  },
  /** Mono 16 kHz Int16 PCM, sent in order. Rejects once the draft has ended. */
  liveTranscriptPush(id: string, pcm: Int16Array): Promise<void> {
    return invoke(
      'live_transcript_push',
      new Uint8Array(pcm.buffer, pcm.byteOffset, pcm.byteLength),
      rawMetaOptions({ id })
    );
  },
  liveTranscriptStop(id: string): Promise<void> {
    return invoke('live_transcript_stop', { id });
  },
  /** The draft of `id` from segment `from` on; null when it has none. */
  liveTranscriptRead(id: string, from: number): Promise<LiveTranscriptView | null> {
    return invoke<LiveTranscriptView | null>('live_transcript_read', { id, from });
  },
  /** Languages a transcript can be translated into; empty when this computer
   *  can't translate. */
  translationLanguages(): Promise<string[]> {
    return invoke<string[]>('translation_languages');
  },
  /** Translate transcript lines on this device. `context` only helps tell which
   *  language very short lines are in. */
  translateTranscript(target: string, texts: string[], context: string): Promise<TranscriptTranslationReply> {
    return invoke<TranscriptTranslationReply>('translate_transcript', { target, texts, context });
  },
  listRecordings(): Promise<RecordingSummary[]> {
    return invoke<RecordingSummary[]>('list_local_recordings');
  },
  /** Obsidian tasks (open and done) found in the vault's generated notes,
   *  grouped by the recording each note belongs to. */
  listVaultTasks(): Promise<VaultTaskGroup[]> {
    return invoke<VaultTaskGroup[]>('list_vault_tasks');
  },
  /** Tick (or untick) the task on `line` of a recording's vault notes body.
   *  `expected` is that line as last rendered — the backend rejects the write
   *  when the note has changed since. Resolves to the updated notes body. */
  setVaultTaskDone(id: string, line: number, expected: string, done: boolean): Promise<string> {
    return invoke<string>('set_vault_task_done', { id, line, expected, done });
  },
  /** Resolve the recording id a new local recording (starting at `createdAt`)
   *  will finalize into — the append target if it will merge into the recent
   *  recording, else the new recording's own id. Lets the recorder surface the
   *  right row up front instead of a phantom new note. */
  recordingIdForStart(createdAt: string, forceNew?: boolean): Promise<string> {
    return invoke<string>('local_recording_id_for_start', { createdAt, forceNew });
  },
  /** Create a brand-new local recording's `meta.json` (status `recording`) the
   *  moment capture starts, so rename / status / list work during the recording
   *  instead of only after Stop. Idempotent: an id that already has a
   *  `meta.json` (an append target) is left untouched. `title` must be the same
   *  `timestampTitle(createdAt)` finalize will pass, or the label would change
   *  when the recording stops. */
  beginRecording(id: string, createdAt: string, title: string): Promise<void> {
    return invoke('local_begin_recording', { id, createdAt, title });
  },
  /** Cheap single-recording status for the detail panel's generation poller. */
  recordingStatus(id: string): Promise<RecordingStatusView> {
    return invoke<RecordingStatusView>('local_recording_status', { id });
  },
  /** Re-run transcription (and notes) for a failed recording from saved audio. */
  retryTranscription(id: string): Promise<LocalFinalizeResult> {
    return invoke<LocalFinalizeResult>('retry_local_transcription', { id });
  },
  /** Regenerate AI notes from the existing transcript (no STT re-run). */
  retryNotes(id: string): Promise<void> {
    return invoke('retry_local_notes', { id });
  },
  readRecordingAudio(id: string): Promise<ArrayBuffer> {
    return invoke<ArrayBuffer>('read_recording_audio', { id });
  },
  /** Reads the local `user-note.md` artifact the Library editor autosaves. */
  readRecordingNote(id: string): Promise<string> {
    return invoke<string>('read_recording_note', { id });
  },
  writeRecordingNote(id: string, markdown: string): Promise<void> {
    return invoke('write_recording_note', { id, markdown });
  },
  /** Reads the local `user-note-title.txt` sidecar holding the My-note title. */
  readRecordingNoteTitle(id: string): Promise<string> {
    return invoke<string>('read_recording_note_title', { id });
  },
  writeRecordingNoteTitle(id: string, title: string): Promise<void> {
    return invoke('write_recording_note_title', { id, title });
  },
  openRecordingFile(id: string, kind: 'note' | 'transcript'): Promise<void> {
    return invoke('open_recording_file', { id, kind });
  },
  /** Copy a recording's note/transcript file to a user-picked absolute path.
   *  The export is a byte-for-byte copy of the vault file — nothing is
   *  composed or reformatted on the way out. */
  copyRecordingFile(id: string, kind: 'note' | 'transcript', dest: string): Promise<void> {
    return invoke('copy_recording_file', { id, kind, dest });
  },
  /** Copy a recording's audio file to a user-picked absolute path.
   *  Byte-for-byte copy; works for both vault (new) and legacy recordings. */
  copyRecordingAudio(id: string, dest: string): Promise<void> {
    return invoke('copy_recording_audio', { id, dest });
  },
  /** Read a recording's note/transcript markdown for in-app rendering.
   *  Resolves to null when the file hasn't been generated yet. */
  readRecordingFile(id: string, kind: 'note' | 'transcript'): Promise<string | null> {
    return invoke<string | null>('read_recording_file', { id, kind });
  },
  /** Update a local recording's title in its meta.json (folder id unchanged). */
  renameRecording(id: string, title: string): Promise<void> {
    return invoke('rename_local_recording', { id, title });
  },
  /** List a local recording's diarized speakers (id + current label). Empty for
   *  a recording with no diarized speech. */
  listSpeakers(id: string): Promise<Participant[]> {
    return invoke<Participant[]>('list_local_speakers', { id });
  },
  /** Rename one diarized speaker in a local recording, updating `meta.json`,
   *  `segments.json`, and the re-rendered `transcript.md`. Resolves to that new
   *  transcript markdown so the caller can patch its copy in place. */
  renameSpeaker(id: string, speakerId: number, label: string): Promise<string> {
    return invoke<string>('rename_local_speaker', { id, speakerId, label });
  },
  /** Permanently delete a local recording: its vault note + audio attachment
   *  and its whole `~/.ariso/recordings/<id>/` directory. Rejects while the
   *  recording is still recording or transcribing. */
  deleteRecording(id: string): Promise<void> {
    return invoke('delete_local_recording', { id });
  },
  modelStatus(): Promise<ModelStatus> {
    return invoke<ModelStatus>('local_model_status');
  },
  /** Download a speech model; omitted = the selected one. */
  downloadStt(model?: SpeechModelId): Promise<void> {
    return invoke('download_local_stt', { model: model ?? null });
  },
  downloadLlm(): Promise<void> {
    return invoke('download_local_llm');
  },
  /** Bytes each local model occupies; `null` for one that isn't installed. */
  modelSizes(): Promise<ModelSizes> {
    return invoke<ModelSizes>('local_model_sizes');
  },
  /** Delete a local model's files. Rejects while recording or mid-download. */
  deleteModel(kind: LocalModelKind, speechModel?: SpeechModelId): Promise<void> {
    return invoke('delete_local_model', { kind, speechModel: speechModel ?? null });
  },
  openLibraryWindow(): Promise<void> {
    return invoke('create_library_window');
  },
};

/** The user's own API keys for the remote notes models, kept by the Rust
 *  `credentials` module in the OS keychain.
 *
 *  There is deliberately no read: a key's value never comes back to a webview.
 *  The UI only needs to know which providers have one. */
export const llmKeys = {
  /** Providers with a key stored — everything Settings needs to render
   *  "Connected" without handling a secret. */
  providers(): Promise<RemoteProvider[]> {
    return invoke<RemoteProvider[]>('llm_api_key_providers');
  },
  set(provider: RemoteProvider, key: string): Promise<void> {
    return invoke('set_llm_api_key', { provider, key });
  },
  clear(provider: RemoteProvider): Promise<void> {
    return invoke('clear_llm_api_key', { provider });
  },
};

/** The one configurable custom OpenAI-compatible endpoint's non-secret half
 *  (base URL + model id). The API key lives separately in `customLlmKey`. */
export const customEndpoint = {
  /** `null` when the user hasn't configured one. */
  get(): Promise<CustomEndpoint | null> {
    return invoke<CustomEndpoint | null>('get_custom_endpoint');
  },
  /** Validates before persisting; rejects with an actionable message rather
   *  than silently coercing a bad URL or model id. */
  set(baseUrl: string, modelId: string): Promise<void> {
    return invoke('set_custom_endpoint', { baseUrl, modelId });
  },
  /** Removes the endpoint. Does not touch the stored key — callers that mean
   *  to remove both call `customLlmKey.clear()` too. */
  clear(): Promise<void> {
    return invoke('clear_custom_endpoint');
  },
};

/** The custom endpoint's own API key, optional and stored separately from its
 *  base URL/model id — the same separation `llmKeys` already has from a
 *  `Remote` selection. There is no read: a key's value never comes back to a
 *  webview. */
export const customLlmKey = {
  /** Whether a key is currently stored — everything Settings needs to word
   *  its disclosure and offer "Use no API key" without seeing the key. */
  has(): Promise<boolean> {
    return invoke<boolean>('has_custom_llm_key');
  },
  set(key: string): Promise<void> {
    return invoke('set_custom_llm_key', { key });
  },
  clear(): Promise<void> {
    return invoke('clear_custom_llm_key');
  },
};

/** What Test connection found, mirrors the Rust `EndpointTest`. */
export interface EndpointTest {
  /** The model tested with: the typed one, or the server's first listed. */
  modelId: string;
  /** Every model the server lists via `GET /v1/models`; empty if it doesn't. */
  availableModels: string[];
}

/** Confirm a not-yet-saved custom endpoint actually works, without persisting
 *  anything. A blank `modelId` resolves to the first model the server lists.
 *  `key` is `null` to test with no `Authorization` header at all. */
export function testCustomNotesEndpoint(
  baseUrl: string,
  modelId: string,
  key: string | null,
): Promise<EndpointTest> {
  return invoke('test_custom_notes_endpoint', { baseUrl, modelId, key });
}

/** Metadata persisted next to a buffered Ariso upload, mirrors the Rust
 *  `PendingUploadMeta`. Lets the Library resume a failed upload after restart. */
export interface PendingUploadMeta {
  createdAt: string;
  startAt: string | null;
  endAt: string;
  durationSeconds: number;
  meetingId?: number;
  /** The workspace it was recorded in, stamped by Rust. Absent on older buffers. */
  organizationId?: string;
}

/** Disk buffer for Ariso uploads: audio + metadata are persisted before the
 *  upload attempt and removed once the server confirms (or the user
 *  dismisses). Keyed by the recording's ISO `createdAt`; Rust derives the id. */
export const pending = {
  bufferAudio(audio: Uint8Array, meta: PendingUploadMeta): Promise<string> {
    return invoke<string>('buffer_pending_audio', audio, rawMetaOptions({ meta }));
  },
  /** Idempotent — missing buffer files are not an error. */
  discardAudio(createdAt: string): Promise<void> {
    return invoke('discard_pending_audio', { createdAt });
  },
  /** Buffered uploads awaiting resume, oldest-first. */
  list(): Promise<PendingUploadMeta[]> {
    return invoke<PendingUploadMeta[]>('list_pending_uploads');
  },
  /** Concatenate the given buffers (chronological keys) into one mp3's bytes. */
  combine(createdAtKeys: string[]): Promise<ArrayBuffer> {
    return invoke<ArrayBuffer>('combine_pending_audio', { createdAtKeys });
  },
  /** Block workspace switches during a retry; resolves to the workspace it will
   *  upload to. Always pair with `endUpload`. */
  beginUpload(): Promise<string> {
    return invoke<string>('begin_pending_upload');
  },
  endUpload(): Promise<void> {
    return invoke('end_pending_upload');
  },
  /** Open `~/.ariso/pending-uploads` in Finder/Explorer, selecting this buffer. */
  reveal(createdAt: string): Promise<void> {
    return invoke('reveal_pending_upload', { createdAt });
  },
  /** The buffer folder as Rust resolved it — platform- and `ARISO_ROOT`-aware,
   *  so recovery copy can name a path the user will actually find. */
  bufferPath(): Promise<string> {
    return invoke<string>('pending_uploads_path');
  },
};

export async function getBackendSetting(): Promise<'ariso' | 'local'> {
  const store = await load('settings.json', { autoSave: true });
  const v = await store.get<string>('backend');
  return v === 'local' ? 'local' : 'ariso';
}

export async function setBackendSetting(backend: 'ariso' | 'local'): Promise<void> {
  const store = await load('settings.json', { autoSave: true });
  await store.set('backend', backend);
}

export async function getThemeSetting(): Promise<Theme> {
  const store = await load('settings.json', { autoSave: true });
  return parseTheme(await store.get<string>('theme'));
}

export async function setThemeSetting(t: Theme): Promise<void> {
  const store = await load('settings.json', { autoSave: true });
  await store.set('theme', t);
}

export async function isOnboarded(): Promise<boolean> {
  const store = await load('settings.json', { autoSave: true });
  return (await store.get<boolean>('onboarded')) === true;
}

export async function setOnboarded(value: boolean): Promise<void> {
  const store = await load('settings.json', { autoSave: true });
  await store.set('onboarded', value);
}

/** Which model generates notes on the Local backend. An unrecognized persisted
 *  value (an older build's entry, hand-edited JSON) falls back to the default
 *  rather than being trusted — the id reaches a model directory path. */
export async function getNotesModelSetting(): Promise<NotesModelId> {
  const store = await load('settings.json', { autoSave: true });
  return parseNotesModel(await store.get<unknown>('notesModel'));
}

/** The backend owns this write. Notes generation runs detached from any window
 *  and reads the selection from a process global that only this command
 *  updates, so writing the store directly here would leave the two disagreeing
 *  until the next launch. */
export async function setNotesModelSetting(model: NotesModelId): Promise<void> {
  return invoke('set_notes_model', { model });
}

/** Which speech model transcribes. Stored as the catalog key; an unrecognized
 *  value falls back to the shipped default, same as the notes model. */
export async function getSpeechModelSetting(): Promise<string> {
  const store = await load('settings.json', { autoSave: true });
  return parseSpeechModelKey(await store.get<unknown>('speechModel'));
}

/** The backend owns this write (same reason as the notes model): transcription
 *  runs detached and reads the selection from a process global, so it persists
 *  `speech:<id>` to settings.json itself rather than racing a webview write. */
export async function setSpeechModelSetting(key: string): Promise<void> {
  return invoke('set_speech_model', { model: speechModelIdFromKey(key) });
}

/** Whether the first-time "download local models?" dialog has been confirmed. */
export async function hasPromptedLocalModels(): Promise<boolean> {
  const store = await load('settings.json', { autoSave: true });
  return (await store.get<boolean>('localModelsPrompted')) === true;
}

export async function setPromptedLocalModels(value: boolean): Promise<void> {
  const store = await load('settings.json', { autoSave: true });
  await store.set('localModelsPrompted', value);
}

/** Open (or focus) the first-run onboarding window. */
export async function openOnboardingWindow(): Promise<void> {
  await invoke('create_onboarding_window');
}

/** Open (or focus) Settings after flows that need the user back in native UI. */
export async function openSettingsWindow(): Promise<void> {
  await invoke('create_settings_window');
}

/** Start native microphone capture. */
export async function startMicrophoneCapture(): Promise<void> {
  await invoke('start_microphone_capture');
}

/** Stop native microphone capture. */
export async function stopMicrophoneCapture(): Promise<void> {
  await invoke('stop_microphone_capture');
}

/** Prompt the user for microphone permission via the native OS dialog. */
export async function requestMicrophonePermission(): Promise<boolean> {
  return invoke<boolean>('request_microphone_permission');
}

/** Return the current microphone permission state without prompting. */
export async function checkMicrophonePermission(): Promise<boolean> {
  return invoke<boolean>('check_microphone_permission');
}

/** The active local vault directory (resolved absolute path). */
export function getVaultDir(): Promise<string> {
  return invoke<string>('get_vault_dir');
}

/** Point the local backend at a new vault directory (fresh store, no copy). */
export function setVaultDir(path: string): Promise<void> {
  return invoke('set_vault_dir', { path });
}

/** Open a native folder picker; returns the chosen absolute path or null. */
export async function pickVaultFolder(current?: string): Promise<string | null> {
  const picked = await openDialog({ directory: true, multiple: false, defaultPath: current });
  return typeof picked === 'string' ? picked : null;
}

/** Open a native save dialog for a markdown export; returns the chosen
 *  absolute path, or null when the user cancels. Mirrors `pickVaultFolder`.
 *  Requires `dialog:allow-save` for the calling window. */
export async function pickMarkdownSavePath(defaultName: string): Promise<string | null> {
  const picked = await saveDialog({
    defaultPath: defaultName,
    filters: [{ name: 'Markdown', extensions: ['md'] }],
  });
  return typeof picked === 'string' ? picked : null;
}

/** Open a native save dialog for an audio export; returns the chosen
 *  absolute path, or null when the user cancels.
 *  Requires `dialog:allow-save` for the calling window. */
export async function pickAudioSavePath(defaultName: string): Promise<string | null> {
  const picked = await saveDialog({
    defaultPath: defaultName,
    filters: [{ name: 'Audio', extensions: ['mp3'] }],
  });
  return typeof picked === 'string' ? picked : null;
}
