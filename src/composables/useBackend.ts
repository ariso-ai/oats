import {
  local,
  auth,
  pending,
  api,
  getBackendSetting,
  type NotesStatus,
  type RecordingSummary,
  type Participant,
} from '../tauri';
import {
  useMeetingApi,
  type AudioSpeaker,
  type ScheduledMeeting,
  type MeetingSearchResult,
  type TranscriptChunk,
  type MeetingAudioClip,
  type MeetingPrep,
  type ActionItemFollowUp,
  parseRowId,
} from './useMeetingApi';
import { indexFollowUps } from './arisoActionItems';
import { arisoTruthy } from './autoJoin';
import { currentWorkspaceId } from './useWorkspaces';
import { reportUploadFailure } from './useDiagnostics';
import { isCanceledMeetingStatus } from './meetingStatus';
import { localDateKey, shortDayLabel } from './groupMeetingsByDate';

export type BackendId = 'ariso' | 'local';

// Cross-window signal that the active backend setting changed. The switch lives
// in the Settings window but only writes the shared store, so windows showing
// backend-specific state (the Library's meeting list/detail) listen for this to
// drop stale selections and reload against the new backend's corpus.
export const BACKEND_CHANGED_EVENT = 'backend://changed';

export interface Readiness {
  ready: boolean;
  reason?: 'signed-out' | 'model-missing' | 'unsupported-platform';
}

export interface RecordingMeta {
  startAt: string | null;
  endAt: string;
  durationSeconds: number;
  meetingId?: number;
  /** Local "Continue this meeting": append into this existing recording id,
   *  bypassing the 5-minute auto-append window. */
  localAppendId?: string;
  /** Local "start fresh": force a brand-new recording, skipping the 5-minute
   *  auto-append. Set when the detail pane was empty at Start. */
  forceNew?: boolean;
}

export interface FinalizeResult {
  backend: BackendId;
  [k: string]: unknown;
}

export interface MeetingListItem {
  id: string;
  title: string;
  /** ISO timestamp: local `createdAt` or ariso `start_at`. View formats it. */
  timestamp: string;
  /** ISO end timestamp (ariso `end_at`); drives "Now" / start–end display. */
  endTimestamp?: string;
  /** Local recordings only. */
  durationSeconds?: number;
  /** Local recordings only. */
  status?: RecordingSummary['status'];
  /** Local recordings only — drives the row's audio/note/transcript controls.
   *  `notesStatus` lets the row tell settled notes from ones still generating. */
  files?: { hasAudio: boolean; hasNote: boolean; hasTranscript: boolean; notesStatus?: NotesStatus };
  /** Remote search only: a short backend-provided match preview when available. */
  snippet?: string | null;
  /** Remote search only: the exact matched text, when the backend returns it. */
  matchedText?: string | null;
  /** Ariso scheduled meetings: Ari is set to auto-join and record server-side. */
  autoJoinScheduled?: boolean;
  /** Ariso: id of this meeting's prep, when one exists (from the list row). */
  prepId?: number;
  /** Ariso: the meeting was canceled (its calendar event was deleted/canceled).
   *  Rows stay in the list but are struck through. */
  canceled?: boolean;
  /** Ariso: raw lifecycle status ('created' | 'joined' | 'done' | 'cancelled' |
   *  …). Kept alongside `canceled` because the Ari chip keys off more of it. */
  arisoStatus?: string;
}

export interface MeetingActionItem {
  /** Owner/assignee name; absent for ungrouped items. */
  name?: string;
  item: string;
  /** Ariso: the persisted action item's id — required to reassign it. Absent
   *  on older meetings whose items live only in the summary blob. */
  id?: string;
  /** Ariso: the owner's meeting_participants row id; null when the owner is a
   *  bare name or nobody (Unassigned). */
  meetingParticipantId?: number | null;
  /** Present ⇒ the item is done. Only the Todos list carries it. */
  completion?: ActionItemCompletion;
  /** How to check this item off (or reopen it) from the Todos view. Absent
   *  when it can't be: a legacy local bullet with no checkbox. */
  ref?: ActionItemRef;
}

/** Who completed a todo and when. `at` is an ISO timestamp (Ariso) or a local
 *  `YYYY-MM-DD` date (an Obsidian `✅` stamp); absent when unknown. `'ari'` is
 *  reserved for Ari-marked completion, which no backend produces yet. */
export interface ActionItemCompletion {
  by: 'user' | 'ari';
  at?: string;
}

/** Everything a backend needs to tick one todo. Ariso completes the
 *  requester's follow-up for the item (created on first check, linked to the
 *  item by its text); local flips the checkbox on one line of the vault note,
 *  guarded by that line's current text. */
export type ActionItemRef =
  | { kind: 'ariso'; meetingId: string; meetingTitle: string; text: string; followUpId?: string }
  | { kind: 'local'; oatsId: string; line: number; expected: string };

export interface ListActionItemsOptions {
  /** Also return items completed within this many days (their `completion`
   *  set). Omitted ⇒ open items only. */
  includeCompletedSinceDays?: number;
}

/** One meeting's action items for the signed-in user, with the meeting itself as
 *  a selectable list row. */
export interface ActionItemEntry {
  meeting: MeetingListItem;
  items: MeetingActionItem[];
}

export interface MeetingCoaching {
  strengths?: string[];
  improvements?: string[];
  patterns?: string;
}

export interface MeetingParticipantInfo {
  /** Org-user mapping id; absent for external attendees. See the note on
   *  `MeetingNotesParticipant.id` — compare it as a string, not by `===`. */
  id?: number | string;
  name?: string;
  email?: string;
  role?: string;
  self?: boolean;
  avatarUrl?: string | null;
  /** Ariso: label set when a speaker was assigned by name rather than to an
   *  org member. Preferred over `name` when present. */
  displayName?: string;
  /** Ariso: the diarization index this participant was confirmed as ("Speaker
   *  N" is index N-1). Null/absent for calendar attendees who never spoke. */
  participantId?: number | null;
  /** Ariso: whether a human confirmed this speaker↔person link, as opposed to
   *  it coming from an unreviewed auto-match. */
  manualConfirm?: boolean;
  /** Ariso: the meeting_participants row id — what an action item is
   *  reassigned to. Distinct from `id` (org-user mapping) and `participantId`
   *  (diarization index). */
  meetingParticipantId?: number | null;
}

/** Normalized meeting detail rendered by the library's right-hand panel.
 *  Ariso meetings populate the rich fields (digest/summary/assessment/
 *  coaching); local recordings populate `note`/`transcript` markdown instead. */
export interface MeetingDetail {
  id: string;
  title: string;
  startAt: string;
  endAt?: string;
  visibility?: string;
  external?: boolean;
  shortCode?: string;
  publicShareExpiresAt?: string | null;
  shareMeetingNotesToPublic?: 'attendee_and_host' | 'host_only' | 'off';
  participants: MeetingParticipantInfo[];
  /** Ariso: every diarized voice in the recording, assigned or not. Drives the
   *  speaker-assignment surface; empty for local recordings and for meetings
   *  whose transcript was imported rather than recorded. */
  audioSpeakers: AudioSpeaker[];
  /** Ariso: whether the meeting has recorded audio at all. Speaker assignment
   *  is meaningless without it, so it gates the chip. */
  hasAudioRecording?: boolean;
  // Ariso rich fields (markdown where noted)
  digest?: string;
  summary?: string;
  actionItems: MeetingActionItem[];
  score?: number;
  rationale?: string;
  recommendation?: string;
  coaching?: MeetingCoaching;
  meetingType?: string;
  /** Ariso: Ari is scheduled to auto-join and record this meeting server-side. */
  autoJoinScheduled?: boolean;
  /** Ariso: id of this meeting's prep, when one exists (carried from the list
   *  row — /meeting-notes/:id does not include it). */
  prepId?: number;
  /** Ariso: the meeting was canceled — the detail panel marks it with a chip
   *  and suppresses the "Ari will join" tag. */
  canceled?: boolean;
  /** Ariso: raw lifecycle status — drives the Ari chip ("will join" vs
   *  "has joined" vs nothing once the meeting is done). */
  arisoStatus?: string;
  /** Whether a transcript exists — drives the Live Transcript tab. Content is
   *  loaded lazily via `getMeetingTranscript`. */
  hasTranscript?: boolean;
  /** Whether the requester has an individual note — drives the "My note" tab.
   *  Content is loaded lazily via `getIndividualNote`. */
  hasIndividualNote?: boolean;
  // Local-recording fields
  isLocal: boolean;
  durationSeconds?: number;
  note?: string;
  transcript?: string;
  /** Local: this recording's diarized speakers (id + current label), the source
   *  of the `**Speaker N**` labels in `transcript`. Renaming one rewrites both
   *  on disk. Always empty for Ariso meetings. */
  localSpeakers: Participant[];
  /** Ariso: one entry per recorded clip (oldest-first). Empty for local
   *  recordings and imported-transcript meetings. */
  audioClips: MeetingAudioClip[];
}

export interface Backend {
  id: BackendId;
  needsAuth: boolean;
  usesMeetingPicker: boolean;
  /** Whether this backend offers note search through the shared search palette.
   *  Ariso searches its remote note corpus; local does a title-only filter over
   *  its recordings. */
  supportsSearch: boolean;
  /** Whether this backend can list the user's action items (the Todo tab).
   *  Ariso extracts them server-side; local reads the Obsidian tasks in its
   *  vault notes. */
  supportsActionItems: boolean;
  isReady(): Promise<Readiness>;
  finalizeRecording(blob: Blob, meta: RecordingMeta): Promise<FinalizeResult>;
  listMeetings(): Promise<MeetingListItem[]>;
  /** Search the backend's meeting-note corpus and return rows the Library can
   *  select like normal meetings. */
  searchMeetings(query: string): Promise<MeetingListItem[]>;
  /** The user's open action items, grouped by their source meeting. Each
   *  backend decides its own window: Ariso fans out over the recent days its
   *  per-day endpoint serves; local scans the whole vault history. The meeting
   *  comes back as a selectable list row so a Todo row can open it in the
   *  detail pane. Rejects only when nothing at all could be loaded. */
  listActionItems(opts?: ListActionItemsOptions): Promise<ActionItemEntry[]>;
  /** Check a todo off (`done`) or reopen it. Resolves to the ref to use for
   *  the next write on the same item (Undo): a write can change what the
   *  backend keys on — Ariso creates the follow-up, local rewrites the line. */
  setActionItemDone(ref: ActionItemRef, done: boolean): Promise<ActionItemRef>;
  /** Load the detail for a single row (from the list item the user clicked). */
  getMeetingDetail(item: MeetingListItem): Promise<MeetingDetail>;
  /** Lazily load the meeting's transcript (null when none). Ariso meetings
   *  resolve to structured chunks; local recordings resolve to markdown text. */
  getMeetingTranscript(item: MeetingListItem): Promise<string | TranscriptChunk[] | null>;
  /** Lazily load the requester's individual note (null when none). */
  getIndividualNote(item: MeetingListItem): Promise<{ content: string; title: string | null } | null>;
  /** Fetch a meeting prep (markdown content + the meeting it belongs to); null
   *  when absent. Only Ariso meetings ever carry a prepId, so the local backend
   *  always resolves null. */
  getMeetingPrep(prepId: number): Promise<MeetingPrep | null>;
  /** Rename a meeting. Ariso PATCHes the meeting-notes endpoint; local
   *  rewrites the title in the recording's meta.json. */
  renameMeeting(id: string, title: string): Promise<void>;
  /** Fetch a meeting's recorded audio bytes; null when none exists. Pass a
   *  clip's transcript_id for a specific clip (Ariso); omit for the whole
   *  meeting / legacy audio. Local ignores transcriptId. */
  getMeetingAudio(item: MeetingListItem, transcriptId?: string): Promise<ArrayBuffer | null>;
  /** Delete a single recording clip by transcript_id. Ariso only; local throws. */
  deleteMeetingClip(item: MeetingListItem, transcriptId: string): Promise<void>;
  /** Permanently delete a whole meeting note and everything under it. Local
   *  only; Ariso throws (the server owns its own retention). */
  deleteMeeting(item: MeetingListItem): Promise<void>;
}

interface RawMeetingSummary {
  digest?: string;
  summary?: string;
  actionItems?: Array<
    | string
    | { name?: string; item?: string; id?: string; meetingParticipantId?: number | string | null }
  >;
  score?: number;
  rationale?: string;
  recommendation?: string;
  coaching?: MeetingCoaching;
  meetingType?: string;
}

// `summary` arrives as a JSON string, an already-parsed object, or plain prose.
// Normalize all three to a structured object; plain prose becomes the summary.
function parseMeetingSummary(
  summary: string | Record<string, unknown> | null | undefined
): RawMeetingSummary {
  if (!summary) return {};
  if (typeof summary === 'string') {
    try {
      return JSON.parse(summary) as RawMeetingSummary;
    } catch {
      return { summary };
    }
  }
  return summary as RawMeetingSummary;
}

function normalizeActionItems(
  items: RawMeetingSummary['actionItems']
): MeetingActionItem[] {
  if (!Array.isArray(items)) return [];
  return items
    .map((it) => {
      if (typeof it === 'string') return { item: it };
      const raw =
        it && typeof it === 'object'
          ? (it as { name?: unknown; item?: unknown; id?: unknown; meetingParticipantId?: unknown })
          : {};
      const name = typeof raw.name === 'string' ? raw.name : undefined;
      const item = typeof raw.item === 'string' ? raw.item : '';
      const out: MeetingActionItem = { name, item };
      // Only persisted items carry these; blob-only items stay without them,
      // which is what marks them as not reassignable.
      if (typeof raw.id === 'string' && raw.id) out.id = raw.id;
      if (raw.meetingParticipantId === null) out.meetingParticipantId = null;
      else if (parseRowId(raw.meetingParticipantId) !== null) {
        out.meetingParticipantId = parseRowId(raw.meetingParticipantId);
      }
      return out;
    })
    .filter((it) => it.item.trim().length > 0);
}

// Stays a Uint8Array all the way to `invoke`. Materializing the bytes as a
// `number[]` cost ~2 s of main-thread conversion plus ~30 s of IPC
// serialization for a 50-minute recording; as a raw body the same 48 MB crosses
// in ~44 ms. See `rawMetaOptions` in tauri.ts and `raw_ipc.rs`.
async function blobToBytes(blob: Blob): Promise<Uint8Array> {
  return new Uint8Array(await blob.arrayBuffer());
}

// The remote list/search endpoints return nearly the same meeting shape. Keep
// the mapping in one place so search rows stay selectable like regular rows.
function meetingSummaryToListItem(m: ScheduledMeeting | MeetingSearchResult): MeetingListItem {
  const item: MeetingListItem = {
    id: String(m.id),
    title: m.title || 'Untitled meeting',
    timestamp: m.start_at,
    endTimestamp: m.end_at,
    autoJoinScheduled: arisoTruthy(m.auto_join_scheduled),
    canceled: isCanceledMeetingStatus(m.status),
    arisoStatus: typeof m.status === 'string' ? m.status : undefined,
  };
  if ('snippet' in m && m.snippet) item.snippet = m.snippet;
  if ('matched_text' in m && m.matched_text) item.matchedText = m.matched_text;
  // prep_id may arrive as a number or numeric string; anything else is ignored.
  const prep = Number(m.prep_id);
  if (m.prep_id != null && m.prep_id !== '' && Number.isFinite(prep)) item.prepId = prep;
  return item;
}

// Local recordings map straight onto Library rows; both the full list and the
// title-filtered search reuse this shape so search hits select like normal rows.
function recordingToListItem(r: RecordingSummary): MeetingListItem {
  return {
    id: r.id,
    title: r.title,
    timestamp: r.createdAt,
    durationSeconds: r.durationSeconds,
    status: r.status,
    files: {
      hasAudio: r.hasAudio,
      hasNote: r.hasNote,
      hasTranscript: r.hasTranscript,
      notesStatus: r.notesStatus,
    },
  };
}

// Cap local title-search rows so the palette never has to render an unbounded
// history; mirrors the old search dialog's limit.
const MAX_LOCAL_SEARCH_RESULTS = 50;

export function timestampTitle(iso: string): string {
  const d = new Date(iso);
  if (Number.isNaN(d.getTime())) return `Recording ${iso}`;
  // A friendly LOCAL label like "Sat Jun 17 @ 1PM" — every part reads from the
  // same Date so they can't disagree across a timezone boundary near midnight.
  const day = shortDayLabel(d);
  const hours = d.getHours();
  const minutes = d.getMinutes();
  const meridiem = hours < 12 ? 'AM' : 'PM';
  const hour12 = hours % 12 === 0 ? 12 : hours % 12;
  const time =
    minutes === 0
      ? `${hour12}${meridiem}`
      : `${hour12}:${String(minutes).padStart(2, '0')}${meridiem}`;
  return `${day} @ ${time}`;
}

// Ariso's action-items endpoint serves a single day, so the backend asks for
// the last two weeks one day at a time and concatenates. This is an endpoint
// constraint, not a UI one — the Library just asks for "the action items".
// The Completed window (`includeCompletedSinceDays`) can't reach past this: an
// item whose meeting is older isn't fetched at all, done or not.
const ARISO_TODO_DAY_COUNT = 14;

/** The `YYYY-MM-DD` local calendar days to request: today first, then back. */
export function recentDayKeys(now: Date, count: number): string[] {
  const keys: string[] = [];
  for (let i = 0; i < count; i++) {
    const d = new Date(now);
    d.setDate(d.getDate() - i);
    keys.push(localDateKey(d));
  }
  return keys;
}

// The day endpoint lists every item the user owns, done or not: checking one
// off completes its follow-up, which the endpoint doesn't consult. So each
// meeting's follow-ups are looked up to mark the completed items (dropped
// unless the caller asked for recent completions) and to carry the follow-up
// id a later check/uncheck writes to. A failed lookup keeps that meeting's
// items as open — a stale todo beats a silently lost one.
async function withFollowUps(
  entries: ActionItemEntry[],
  completedSince: Date | null
): Promise<ActionItemEntry[]> {
  const { listFollowUpsBySource } = useMeetingApi();
  const ids = [...new Set(entries.map((e) => e.meeting.id))];
  const lookups = await Promise.allSettled(ids.map((id) => listFollowUpsBySource(id)));
  const byMeeting = new Map<string, Map<string, ActionItemFollowUp>>();
  lookups.forEach((result, i) => {
    if (result.status === 'fulfilled') byMeeting.set(ids[i], indexFollowUps(result.value));
    else console.error('Failed to load follow-ups for a meeting', result.reason);
  });
  return entries
    .map((e) => {
      const followUps = byMeeting.get(e.meeting.id);
      const items: MeetingActionItem[] = [];
      for (const it of e.items) {
        const f = followUps?.get(it.item);
        const ref: ActionItemRef = {
          kind: 'ariso',
          meetingId: e.meeting.id,
          meetingTitle: e.meeting.title,
          text: it.item,
        };
        if (f) ref.followUpId = f.id;
        if (!f?.completed) {
          items.push({ ...it, ref });
          continue;
        }
        if (!completedSince) continue;
        // Undated completions stay: the item's meeting is inside the fetched
        // window, so it was at least done recently.
        if (f.completedAt && new Date(f.completedAt) < completedSince) continue;
        const completion: ActionItemCompletion = { by: 'user' };
        if (f.completedAt) completion.at = f.completedAt;
        items.push({ ...it, ref, completion });
      }
      return { ...e, items };
    })
    .filter((e) => e.items.length > 0);
}

/** Start of the local day `days` days before `now`: the cutoff of a
 *  "completed in the last N days" window. */
function completedWindowStart(now: Date, days: number): Date {
  const d = new Date(now);
  d.setHours(0, 0, 0, 0);
  d.setDate(d.getDate() - days);
  return d;
}

export class ArisoBackend implements Backend {
  id: BackendId = 'ariso';
  needsAuth = true;
  usesMeetingPicker = true;
  supportsSearch = true;
  supportsActionItems = true;

  async isReady(): Promise<Readiness> {
    const session = await auth.checkSession();
    return session ? { ready: true } : { ready: false, reason: 'signed-out' };
  }

  async finalizeRecording(blob: Blob, meta: RecordingMeta): Promise<FinalizeResult> {
    const createdAt = meta.startAt ?? meta.endAt;
    // Crash-safety net: persist the mp3 + metadata before the upload attempt.
    // A buffering failure must not block the upload — the in-memory blob is
    // still valid.
    try {
      await pending.bufferAudio(await blobToBytes(blob), {
        createdAt,
        startAt: meta.startAt,
        endAt: meta.endAt,
        durationSeconds: meta.durationSeconds,
        meetingId: meta.meetingId,
      });
    } catch (e) {
      console.error('Failed to buffer audio locally; uploading anyway', e);
    }
    const { uploadAudio } = useMeetingApi();
    let meetingId: number;
    try {
      ({ meetingId } = await uploadAudio(blob, {
        startAt: meta.startAt,
        endAt: meta.endAt,
        meetingId: meta.meetingId,
      }));
    } catch (e) {
      // Report, then rethrow unchanged — the caller still shows "Upload
      // failed" and the buffered mp3 above stays on disk for the retry path.
      await reportUploadFailure(e, {
        attempt: 'initial',
        bytes: blob.size,
        durationSeconds: meta.durationSeconds,
        hasMeetingId: meta.meetingId != null,
      });
      throw e;
    }
    try {
      await pending.discardAudio(createdAt);
    } catch (e) {
      console.error('Failed to remove buffered audio after upload', e);
    }
    return { backend: 'ariso', meetingId };
  }

  async listMeetings(): Promise<MeetingListItem[]> {
    const { listMeetingsInWindow } = useMeetingApi();
    const { startDate, endDate } = arisoMeetingWindow(new Date());
    const meetings: ScheduledMeeting[] = await listMeetingsInWindow(startDate, endDate);
    return meetings.map(meetingSummaryToListItem);
  }

  async searchMeetings(query: string): Promise<MeetingListItem[]> {
    const { searchMeetings } = useMeetingApi();
    const meetings = await searchMeetings(query);
    return meetings.map(meetingSummaryToListItem);
  }

  async listActionItems(opts: ListActionItemsOptions = {}): Promise<ActionItemEntry[]> {
    const { listActionItemsByDay } = useMeetingApi();
    const workspaceId = await currentWorkspaceId();
    const results = await Promise.allSettled(
      recentDayKeys(new Date(), ARISO_TODO_DAY_COUNT).map((day) => listActionItemsByDay(day))
    );
    const entries: ActionItemEntry[] = [];
    let failures = 0;
    // A day that fails is skipped rather than blanking the tab — only a window
    // that returns nothing at all reads as an error.
    for (const result of results) {
      if (result.status === 'rejected') {
        failures++;
        console.error('Failed to load a day of action items', result.reason);
        continue;
      }
      for (const g of result.value) {
        // The endpoint covers all the user's workspaces and can't be narrowed.
        if (g.org_id != null && String(g.org_id) !== workspaceId) continue;
        const items = normalizeActionItems(g.actionItems);
        if (items.length === 0) continue;
        entries.push({
          meeting: {
            id: String(g.meetingId),
            title: g.meetingTitle || 'Untitled meeting',
            timestamp: g.startAt,
          },
          items,
        });
      }
    }
    if (results.length > 0 && failures === results.length) {
      throw new Error('Could not load action items.');
    }
    const since =
      opts.includeCompletedSinceDays != null
        ? completedWindowStart(new Date(), opts.includeCompletedSinceDays)
        : null;
    return withFollowUps(entries, since);
  }

  async setActionItemDone(ref: ActionItemRef, done: boolean): Promise<ActionItemRef> {
    if (ref.kind !== 'ariso') throw new Error('Not an Ariso action item');
    const api = useMeetingApi();
    let followUpId = ref.followUpId;
    if (!followUpId) {
      followUpId = (await api.createActionItemFollowUp(ref.meetingId, ref.meetingTitle, ref.text)).id;
    }
    await api.setFollowUpCompleted(followUpId, done);
    return { ...ref, followUpId };
  }

  async getMeetingDetail(item: MeetingListItem): Promise<MeetingDetail> {
    const { getMeetingNotes } = useMeetingApi();
    const data = await getMeetingNotes(item.id);
    const s = parseMeetingSummary(data.summary);
    return {
      id: String(data.id ?? item.id),
      title: data.title || item.title || 'Untitled meeting',
      startAt: data.start_at || item.timestamp,
      endAt: data.end_at,
      visibility: data.visibility,
      external: data.external,
      shortCode: data.short_code,
      publicShareExpiresAt: data.public_share_expires_at ?? null,
      shareMeetingNotesToPublic: data.shareMeetingNotesToPublic,
      participants: (data.participants ?? []).map((p) => ({
        id: p.id,
        name: p.name,
        email: p.email,
        role: p.role,
        self: p.self,
        avatarUrl: p.avatar_url ?? null,
        displayName: p.display_name,
        participantId: p.participant_id ?? null,
        manualConfirm: p.manual_confirm ?? false,
        meetingParticipantId: parseRowId(p.meeting_participant_id),
      })),
      // Absent on any response that predates diarized speakers, and always
      // absent on the shared/public view — which never exposes them.
      audioSpeakers: Array.isArray(data.speakers) ? data.speakers : [],
      hasAudioRecording: !!data.hasAudioRecording,
      digest: s.digest,
      summary: typeof s.summary === 'string' ? s.summary : undefined,
      actionItems: normalizeActionItems(s.actionItems),
      score: typeof s.score === 'number' ? s.score : undefined,
      rationale: s.rationale,
      recommendation: s.recommendation,
      coaching: s.coaching,
      meetingType: s.meetingType,
      hasTranscript: !!data.hasTranscript,
      hasIndividualNote: !!data.individual_note?.content,
      isLocal: false,
      // Speaker *renaming* is a local surface; Ariso has speaker assignment instead.
      localSpeakers: [],
      autoJoinScheduled: item.autoJoinScheduled ?? false,
      prepId: item.prepId,
      // The notes payload carries the authoritative status; fall back to the
      // list row when it's absent so a canceled row stays marked once opened.
      canceled: data.status != null ? isCanceledMeetingStatus(data.status) : !!item.canceled,
      arisoStatus: typeof data.status === 'string' ? data.status : item.arisoStatus,
      audioClips: data.audio_clips ?? [],
    };
  }

  async getMeetingTranscript(item: MeetingListItem): Promise<TranscriptChunk[] | null> {
    const { getMeetingTranscript } = useMeetingApi();
    return getMeetingTranscript(item.id);
  }

  async getIndividualNote(
    item: MeetingListItem
  ): Promise<{ content: string; title: string | null } | null> {
    const { getMeetingIndividualNote } = useMeetingApi();
    return getMeetingIndividualNote(item.id);
  }

  async getMeetingPrep(prepId: number): Promise<MeetingPrep | null> {
    const { getMeetingPrep } = useMeetingApi();
    return getMeetingPrep(prepId);
  }

  async renameMeeting(id: string, title: string): Promise<void> {
    const { updateMeetingNotesTitle } = useMeetingApi();
    await updateMeetingNotesTitle(id, title);
  }

  async getMeetingAudio(item: MeetingListItem, transcriptId?: string): Promise<ArrayBuffer | null> {
    try {
      const clipId = transcriptId && transcriptId !== 'legacy' ? transcriptId : undefined;
      return await api.fetchMeetingAudio(item.id, clipId);
    } catch (e) {
      // fetch_meeting_audio prefixes errors with the HTTP status; 404 means
      // the meeting simply has no recorded audio.
      if (String(e).startsWith('404')) return null;
      throw e;
    }
  }

  async deleteMeetingClip(item: MeetingListItem, transcriptId: string): Promise<void> {
    const { deleteMeetingRecordingClip } = useMeetingApi();
    await deleteMeetingRecordingClip(item.id, transcriptId);
  }

  async deleteMeeting(): Promise<void> {
    throw new Error('Deleting a meeting is not supported for Ariso meetings');
  }
}

export class LocalBackend implements Backend {
  id: BackendId = 'local';
  needsAuth = false;
  usesMeetingPicker = false;
  supportsSearch = true;
  // Read from the vault's generated notes: oats writes each meeting's action
  // items as Obsidian Tasks checkboxes, and an unchecked one is a todo.
  supportsActionItems = true;

  async isReady(): Promise<Readiness> {
    const status = await local.modelStatus();
    // 'unsupported' is reserved for a future Rust-side platform check
    // (Apple Silicon / macOS 14+); local_model_status does not emit it yet.
    if (status.state === 'unsupported') return { ready: false, reason: 'unsupported-platform' };
    return status.state === 'ready' ? { ready: true } : { ready: false, reason: 'model-missing' };
  }

  async finalizeRecording(blob: Blob, meta: RecordingMeta): Promise<FinalizeResult> {
    const createdAt = meta.startAt ?? meta.endAt;
    const bytes = await blobToBytes(blob);
    const res = await local.finalizeRecording(
      bytes,
      timestampTitle(createdAt),
      createdAt,
      meta.durationSeconds,
      meta.localAppendId,
      meta.forceNew
    );
    return { backend: 'local', ...res };
  }

  async listMeetings(): Promise<MeetingListItem[]> {
    // No date window: the local library shows the full recording history.
    const recs = await local.listRecordings();
    return recs.map(recordingToListItem);
  }

  // Local search has no note/transcript index yet, so it filters the recording
  // list by a case-insensitive title substring. Routing it through the shared
  // search palette (same UX as Ariso) keeps a single search surface for both
  // backends.
  async searchMeetings(query: string): Promise<MeetingListItem[]> {
    const q = query.trim().toLowerCase();
    if (!q) return [];
    const recs = await local.listRecordings();
    return recs
      .filter((r) => r.title.toLowerCase().includes(q))
      .slice(0, MAX_LOCAL_SEARCH_RESULTS)
      .map(recordingToListItem);
  }

  // The whole vault history, not a date window — the local Meetings list has no
  // window either, and an open action item from three weeks ago is still open.
  // Notes whose recording folder is gone are skipped: a row with no meeting to
  // open would be a dead end.
  async listActionItems(opts: ListActionItemsOptions = {}): Promise<ActionItemEntry[]> {
    const [groups, recordings] = await Promise.all([
      local.listVaultTasks(),
      local.listRecordings(),
    ]);
    const byId = new Map(recordings.map((r) => [r.id, r]));
    // `doneAt` is a local YYYY-MM-DD, so the window compares calendar days.
    const sinceKey =
      opts.includeCompletedSinceDays != null
        ? localDateKey(completedWindowStart(new Date(), opts.includeCompletedSinceDays))
        : null;
    const entries: ActionItemEntry[] = [];
    for (const group of groups) {
      const recording = byId.get(group.oatsId);
      if (!recording) continue;
      const items: MeetingActionItem[] = [];
      for (const task of group.tasks) {
        const text = task.text.trim();
        if (!text) continue;
        // A done task without a ✅ date (ticked outside the Tasks plugin)
        // can't be placed in the window, so it is left out.
        if (task.done && (!sinceKey || !task.doneAt || task.doneAt < sinceKey)) continue;
        const it: MeetingActionItem = { item: text };
        if (task.line != null) {
          it.ref = { kind: 'local', oatsId: group.oatsId, line: task.line, expected: task.raw };
        }
        if (task.done) it.completion = { by: 'user', at: task.doneAt! };
        items.push(it);
      }
      if (items.length === 0) continue;
      entries.push({ meeting: recordingToListItem(recording), items });
    }
    return entries;
  }

  async setActionItemDone(ref: ActionItemRef, done: boolean): Promise<ActionItemRef> {
    if (ref.kind !== 'local') throw new Error('Not a local action item');
    const body = await local.setVaultTaskDone(ref.oatsId, ref.line, ref.expected, done);
    // The write rewrote the line (checkbox + ✅ stamp); the next write on this
    // task (Undo) must guard on the new text.
    const line = body.split('\n')[ref.line] ?? '';
    return { ...ref, expected: line.replace(/\r$/, '') };
  }

  async getMeetingDetail(item: MeetingListItem): Promise<MeetingDetail> {
    // Local recordings have no rich summary — just the generated note and
    // transcript markdown on disk. Read whichever exist (missing → null).
    const [note, transcript, localSpeakers] = await Promise.all([
      item.files?.hasNote
        ? local.readRecordingFile(item.id, 'note').catch(() => null)
        : Promise.resolve(null),
      item.files?.hasTranscript
        ? local.readRecordingFile(item.id, 'transcript').catch(() => null)
        : Promise.resolve(null),
      // Only a transcribed recording has diarized speakers, and a failure here
      // must not cost the user the whole detail panel — it only hides the chip.
      item.files?.hasTranscript
        ? local.listSpeakers(item.id).catch(() => [])
        : Promise.resolve([]),
    ]);
    return {
      id: item.id,
      title: item.title,
      startAt: item.timestamp,
      participants: [],
      // Speaker assignment is an Ariso surface: it needs the server's voice
      // matching and its org directory, neither of which exists offline.
      audioSpeakers: [],
      hasAudioRecording: !!item.files?.hasAudio,
      actionItems: [],
      isLocal: true,
      durationSeconds: item.durationSeconds,
      note: note ?? undefined,
      transcript: transcript ?? undefined,
      localSpeakers,
      hasTranscript: !!item.files?.hasTranscript,
      autoJoinScheduled: false,
      audioClips: [],
    };
  }

  async getMeetingTranscript(item: MeetingListItem): Promise<string | null> {
    if (!item.files?.hasTranscript) return null;
    return local.readRecordingFile(item.id, 'transcript').catch(() => null);
  }

  // Local recordings have no per-user individual note.
  async getIndividualNote(): Promise<{ content: string; title: string | null } | null> {
    return null;
  }

  async getMeetingPrep(): Promise<MeetingPrep | null> {
    return null; // local recordings never have meeting preps
  }

  async renameMeeting(id: string, title: string): Promise<void> {
    await local.renameRecording(id, title);
  }

  async getMeetingAudio(item: MeetingListItem, _transcriptId?: string): Promise<ArrayBuffer | null> {
    if (!item.files?.hasAudio) return null;
    return local.readRecordingAudio(item.id);
  }

  async deleteMeetingClip(): Promise<void> {
    throw new Error('Deleting individual recordings is not supported for local meetings');
  }

  async deleteMeeting(item: MeetingListItem): Promise<void> {
    await local.deleteRecording(item.id);
  }
}

/** Inclusive day window for the Ariso meetings list: 7 days back … 7 days
 * forward, formatted as local `YYYY-MM-DD`. */
export function arisoMeetingWindow(now: Date): { startDate: string; endDate: string } {
  const pad = (n: number) => String(n).padStart(2, '0');
  const ymd = (d: Date) => `${d.getFullYear()}-${pad(d.getMonth() + 1)}-${pad(d.getDate())}`;
  const start = new Date(now);
  start.setDate(start.getDate() - 7);
  const end = new Date(now);
  end.setDate(end.getDate() + 7);
  return { startDate: ymd(start), endDate: ymd(end) };
}

export async function getActiveBackend(): Promise<Backend> {
  // Never reject: a failed settings read must not break the recording window.
  // Fall back to Local: the user may have chosen it to keep audio on-device.
  let id: BackendId = 'local';
  try {
    id = await getBackendSetting();
  } catch (e) {
    console.error('Failed to read backend setting; using Local', e);
  }
  return id === 'local' ? new LocalBackend() : new ArisoBackend();
}
