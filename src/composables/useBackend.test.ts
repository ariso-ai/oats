import { describe, it, expect, vi, beforeEach, afterEach } from 'vitest';

const localFinalize = vi.fn();
const listRecordings = vi.fn();
const listVaultTasks = vi.fn();
const listMeetingsInWindow = vi.fn();
const searchMeetings = vi.fn();
const apiRequest = vi.fn();
const putPresigned = vi.fn();
const checkSession = vi.fn();
const modelStatus = vi.fn();
const getBackendSetting = vi.fn();
const uploadAudio = vi.fn();
const renameRecording = vi.fn();
const deleteRecording = vi.fn();
const updateMeetingNotesTitle = vi.fn();
const bufferPendingAudio = vi.fn();
const discardPendingAudio = vi.fn();
const fetchMeetingAudio = vi.fn();
const readRecordingAudio = vi.fn();
const readRecordingFile = vi.fn();
const listSpeakers = vi.fn();
const getMeetingNotes = vi.fn();
const deleteMeetingRecordingClip = vi.fn();
const getMeetingPrepApi = vi.fn();
const listActionItemsByDay = vi.fn();
const currentWorkspaceId = vi.fn();
const listFollowUpsBySource = vi.fn();
const createActionItemFollowUp = vi.fn();
const setFollowUpCompleted = vi.fn();
const setVaultTaskDone = vi.fn();
const reportUploadFailure = vi.fn(() => Promise.resolve());

vi.mock('./useDiagnostics', () => ({
  reportUploadFailure: (...a: unknown[]) => reportUploadFailure(...a),
}));

vi.mock('../tauri', () => ({
  local: {
    finalizeRecording: (...a: unknown[]) => localFinalize(...a),
    modelStatus: () => modelStatus(),
    listRecordings: () => listRecordings(),
    listVaultTasks: () => listVaultTasks(),
    setVaultTaskDone: (...a: unknown[]) => setVaultTaskDone(...a),
    renameRecording: (...a: unknown[]) => renameRecording(...a),
    deleteRecording: (...a: unknown[]) => deleteRecording(...a),
    readRecordingAudio: (...a: unknown[]) => readRecordingAudio(...a),
    readRecordingFile: (...a: unknown[]) => readRecordingFile(...a),
    listSpeakers: (...a: unknown[]) => listSpeakers(...a),
  },
  auth: { checkSession: () => checkSession() },
  api: {
    request: (...a: unknown[]) => apiRequest(...a),
    putPresigned: (...a: unknown[]) => putPresigned(...a),
    fetchMeetingAudio: (...a: unknown[]) => fetchMeetingAudio(...a),
  },
  pending: {
    bufferAudio: (...a: unknown[]) => bufferPendingAudio(...a),
    discardAudio: (...a: unknown[]) => discardPendingAudio(...a),
  },
  getBackendSetting: () => getBackendSetting(),
}));

vi.mock('./useWorkspaces', () => ({ currentWorkspaceId: () => currentWorkspaceId() }));
// Only the API client is faked; pure helpers (e.g. parseRowId) stay real.
vi.mock('./useMeetingApi', async (importOriginal) => ({
  ...(await importOriginal<typeof import('./useMeetingApi')>()),
  useMeetingApi: () => ({
    uploadAudio: (...a: unknown[]) => uploadAudio(...a),
    listMeetingsInWindow: (...a: unknown[]) => listMeetingsInWindow(...a),
    searchMeetings: (...a: unknown[]) => searchMeetings(...a),
    updateMeetingNotesTitle: (...a: unknown[]) => updateMeetingNotesTitle(...a),
    getMeetingNotes: (...a: unknown[]) => getMeetingNotes(...a),
    deleteMeetingRecordingClip: (...a: unknown[]) => deleteMeetingRecordingClip(...a),
    getMeetingPrep: (...a: unknown[]) => getMeetingPrepApi(...a),
    listActionItemsByDay: (...a: unknown[]) => listActionItemsByDay(...a),
    listFollowUpsBySource: (...a: unknown[]) => listFollowUpsBySource(...a),
    createActionItemFollowUp: (...a: unknown[]) => createActionItemFollowUp(...a),
    setFollowUpCompleted: (...a: unknown[]) => setFollowUpCompleted(...a),
  }),
}));

import {
  ArisoBackend,
  LocalBackend,
  getActiveBackend,
  arisoMeetingWindow,
  timestampTitle,
  recentDayKeys,
} from './useBackend';

beforeEach(() => {
  vi.clearAllMocks();
  getMeetingNotes.mockReset();
  listVaultTasks.mockReset();
  listFollowUpsBySource.mockReset();
  listFollowUpsBySource.mockResolvedValue([]);
  currentWorkspaceId.mockReset();
  currentWorkspaceId.mockResolvedValue('org-a');
});

describe('LocalBackend', () => {
  it('declares no auth and no picker', () => {
    const b = new LocalBackend();
    expect(b.id).toBe('local');
    expect(b.needsAuth).toBe(false);
    expect(b.usesMeetingPicker).toBe(false);
    expect(b.supportsSearch).toBe(true);
  });

  it('isReady reflects model status', async () => {
    modelStatus.mockResolvedValue({ state: 'not_downloaded' });
    expect(await new LocalBackend().isReady()).toEqual({ ready: false, reason: 'model-missing' });
    modelStatus.mockResolvedValue({ state: 'unsupported' });
    expect(await new LocalBackend().isReady()).toEqual({ ready: false, reason: 'unsupported-platform' });
    modelStatus.mockResolvedValue({ state: 'ready', version: 'v3' });
    expect(await new LocalBackend().isReady()).toEqual({ ready: true });
  });

  it('finalizeRecording forwards bytes + derived title to the command', async () => {
    localFinalize.mockResolvedValue({ backend: 'local', id: 'X', title: 'T', status: 'done' });
    const blob = new Blob([new Uint8Array([1, 2, 3])], { type: 'audio/mpeg' });
    const res = await new LocalBackend().finalizeRecording(blob, {
      startAt: '2026-06-02T14:30:05.000Z',
      endAt: '2026-06-02T15:10:00.000Z',
      durationSeconds: 2400,
    });
    expect(res.backend).toBe('local');
    const [audioArg, titleArg, createdAtArg, durationArg] = localFinalize.mock.calls[0];
    // A Uint8Array, not a number[]: the raw-body IPC path is what keeps a long
    // recording's finalize from freezing the recorder pill for ~30 s.
    expect(audioArg).toEqual(new Uint8Array([1, 2, 3]));
    expect(ArrayBuffer.isView(audioArg)).toBe(true);
    expect(createdAtArg).toBe('2026-06-02T14:30:05.000Z');
    expect(durationArg).toBe(2400);
    // Title is a friendly local "Ddd Mmm D @ h[:mm]A" label (assert format, not
    // a timezone-specific value).
    expect(titleArg).toMatch(
      /^[A-Z][a-z]{2} [A-Z][a-z]{2} \d{1,2} @ \d{1,2}(:\d{2})?(AM|PM)$/
    );
  });

  it('finalizeRecording surfaces the returned id (append reuses existing)', async () => {
    localFinalize.mockResolvedValue({
      backend: 'local',
      id: '2026-06-02T10-00-00Z', // an existing recording's id (append case)
      title: 'T',
      status: 'done',
    });
    const res = await new LocalBackend().finalizeRecording(
      new Blob([new Uint8Array([1, 2, 3])], { type: 'audio/mpeg' }),
      {
        startAt: '2026-06-02T10:01:00.000Z',
        endAt: '2026-06-02T10:01:15.000Z',
        durationSeconds: 15,
      }
    );
    expect(res).toEqual({
      backend: 'local',
      id: '2026-06-02T10-00-00Z',
      title: 'T',
      status: 'done',
    });
  });

  it('renameMeeting forwards to the rename_local_recording bridge', async () => {
    renameRecording.mockResolvedValue(undefined);
    await new LocalBackend().renameMeeting('2026-06-02T14-30-05Z', 'New title');
    expect(renameRecording).toHaveBeenCalledWith('2026-06-02T14-30-05Z', 'New title');
  });

  it('searches local recordings by case-insensitive title substring', async () => {
    listRecordings.mockResolvedValue([
      {
        id: 'a', title: 'Weekly Standup', createdAt: '2026-06-01T09:00:00Z',
        durationSeconds: 600, status: 'done', hasAudio: true, hasNote: true, hasTranscript: false,
      },
      {
        id: 'b', title: 'Design Review', createdAt: '2026-06-02T09:00:00Z',
        durationSeconds: 1800, status: 'done', hasAudio: true, hasNote: false, hasTranscript: true,
      },
    ]);
    const rows = await new LocalBackend().searchMeetings('STANDUP');
    expect(rows).toEqual([
      {
        id: 'a', title: 'Weekly Standup', timestamp: '2026-06-01T09:00:00Z',
        durationSeconds: 600, status: 'done',
        files: { hasAudio: true, hasNote: true, hasTranscript: false },
      },
    ]);
  });

  // The Library row needs it to tell a settled note-less recording from one
  // whose notes are still generating.
  it('carries the derived notes status onto local rows', async () => {
    listRecordings.mockResolvedValue([
      {
        id: 'a', title: 'Silent', createdAt: '2026-06-01T09:00:00Z', durationSeconds: 60,
        status: 'done', hasAudio: true, hasNote: false, hasTranscript: true,
        notesStatus: 'empty-transcript',
      },
    ]);
    const [row] = await new LocalBackend().listMeetings();
    expect(row.files).toEqual({
      hasAudio: true, hasNote: false, hasTranscript: true, notesStatus: 'empty-transcript',
    });
  });

  it('returns nothing for a blank local query without hitting the bridge', async () => {
    const rows = await new LocalBackend().searchMeetings('   ');
    expect(rows).toEqual([]);
    expect(listRecordings).not.toHaveBeenCalled();
  });

  it('getMeetingAudio reads recording.mp3 when present, null otherwise', async () => {
    const b = new LocalBackend();
    const buf = new ArrayBuffer(4);
    readRecordingAudio.mockResolvedValue(buf);
    const withAudio = {
      id: 'a', title: 'T', timestamp: 't',
      files: { hasAudio: true, hasNote: false, hasTranscript: false },
    };
    expect(await b.getMeetingAudio(withAudio)).toBe(buf);
    expect(readRecordingAudio).toHaveBeenCalledWith('a');

    const withoutAudio = { ...withAudio, files: { ...withAudio.files, hasAudio: false } };
    expect(await b.getMeetingAudio(withoutAudio)).toBeNull();
    const noFiles = { id: 'b', title: 'T', timestamp: 't' };
    expect(await b.getMeetingAudio(noFiles)).toBeNull();
  });
});

describe('ArisoBackend', () => {
  it('declares auth + picker', () => {
    const b = new ArisoBackend();
    expect(b.id).toBe('ariso');
    expect(b.needsAuth).toBe(true);
    expect(b.usesMeetingPicker).toBe(true);
    expect(b.supportsSearch).toBe(true);
  });

  it('isReady reflects session', async () => {
    const b = new ArisoBackend();
    checkSession.mockResolvedValue({ sessionToken: 'tok' });
    expect(await b.isReady()).toEqual({ ready: true });
    checkSession.mockResolvedValue(null);
    expect(await b.isReady()).toEqual({ ready: false, reason: 'signed-out' });
  });

  it('finalizeRecording uploads via useMeetingApi and returns the meetingId', async () => {
    bufferPendingAudio.mockResolvedValue('2026-06-02T14-30-05Z');
    discardPendingAudio.mockResolvedValue(undefined);
    uploadAudio.mockResolvedValue({ meetingId: 7 });
    const blob = new Blob([new Uint8Array([9])], { type: 'audio/mpeg' });
    const res = await new ArisoBackend().finalizeRecording(blob, {
      startAt: '2026-06-02T14:30:05.000Z',
      endAt: '2026-06-02T15:10:00.000Z',
      durationSeconds: 2400,
      meetingId: 7,
    });
    expect(res).toEqual({ backend: 'ariso', meetingId: 7 });
    expect(uploadAudio).toHaveBeenCalledWith(blob, {
      startAt: '2026-06-02T14:30:05.000Z',
      endAt: '2026-06-02T15:10:00.000Z',
      meetingId: 7,
    });
  });

  it('renameMeeting forwards to the meeting-notes PATCH endpoint', async () => {
    updateMeetingNotesTitle.mockResolvedValue(undefined);
    await new ArisoBackend().renameMeeting('7', 'New title');
    expect(updateMeetingNotesTitle).toHaveBeenCalledWith('7', 'New title');
  });

  it('finalizeRecording buffers the audio before upload and discards after success', async () => {
    bufferPendingAudio.mockResolvedValue('2026-06-02T14-30-05Z');
    discardPendingAudio.mockResolvedValue(undefined);
    uploadAudio.mockResolvedValue({ meetingId: 7 });
    const blob = new Blob([new Uint8Array([9])], { type: 'audio/mpeg' });
    await new ArisoBackend().finalizeRecording(blob, {
      startAt: '2026-06-02T14:30:05.000Z',
      endAt: '2026-06-02T15:10:00.000Z',
      durationSeconds: 2400,
    });
    expect(bufferPendingAudio).toHaveBeenCalledWith(new Uint8Array([9]), {
      createdAt: '2026-06-02T14:30:05.000Z',
      startAt: '2026-06-02T14:30:05.000Z',
      endAt: '2026-06-02T15:10:00.000Z',
      durationSeconds: 2400,
      meetingId: undefined,
    });
    expect(bufferPendingAudio.mock.invocationCallOrder[0]).toBeLessThan(
      uploadAudio.mock.invocationCallOrder[0]
    );
    expect(discardPendingAudio).toHaveBeenCalledWith('2026-06-02T14:30:05.000Z');
    expect(uploadAudio.mock.invocationCallOrder[0]).toBeLessThan(
      discardPendingAudio.mock.invocationCallOrder[0]
    );
  });

  it('finalizeRecording keys the buffer by endAt when startAt is null', async () => {
    bufferPendingAudio.mockResolvedValue('id');
    discardPendingAudio.mockResolvedValue(undefined);
    uploadAudio.mockResolvedValue({ meetingId: 7 });
    await new ArisoBackend().finalizeRecording(new Blob(['x']), {
      startAt: null,
      endAt: '2026-06-02T15:10:00.000Z',
      durationSeconds: 10,
    });
    expect(bufferPendingAudio.mock.calls[0][1]).toMatchObject({
      createdAt: '2026-06-02T15:10:00.000Z',
      startAt: null,
      endAt: '2026-06-02T15:10:00.000Z',
    });
    expect(discardPendingAudio).toHaveBeenCalledWith('2026-06-02T15:10:00.000Z');
  });

  it('finalizeRecording leaves the buffer in place when the upload fails', async () => {
    bufferPendingAudio.mockResolvedValue('id');
    uploadAudio.mockRejectedValue(new Error('S3 upload failed (500)'));
    await expect(
      new ArisoBackend().finalizeRecording(new Blob(['x']), {
        startAt: '2026-06-02T14:30:05.000Z',
        endAt: '2026-06-02T15:10:00.000Z',
        durationSeconds: 10,
      })
    ).rejects.toThrow('S3 upload failed');
    expect(bufferPendingAudio).toHaveBeenCalled();
    expect(discardPendingAudio).not.toHaveBeenCalled();
  });

  it('finalizeRecording reports an upload failure as the initial attempt', async () => {
    bufferPendingAudio.mockResolvedValue('id');
    uploadAudio.mockRejectedValue(new Error('S3 upload failed (500)'));
    await expect(
      new ArisoBackend().finalizeRecording(new Blob(['xyz']), {
        startAt: '2026-06-02T14:30:05.000Z',
        endAt: '2026-06-02T15:10:00.000Z',
        durationSeconds: 10,
        meetingId: 42,
      })
    ).rejects.toThrow('S3 upload failed');
    expect(reportUploadFailure).toHaveBeenCalledWith(
      expect.any(Error),
      expect.objectContaining({
        attempt: 'initial',
        bytes: 3,
        durationSeconds: 10,
        hasMeetingId: true,
      })
    );
  });

  it('finalizeRecording still uploads when buffering itself fails', async () => {
    const errorSpy = vi.spyOn(console, 'error').mockImplementation(() => {});
    try {
      bufferPendingAudio.mockRejectedValue(new Error('disk full'));
      uploadAudio.mockResolvedValue({ meetingId: 7 });
      discardPendingAudio.mockResolvedValue(undefined);
      const res = await new ArisoBackend().finalizeRecording(new Blob(['x']), {
        startAt: '2026-06-02T14:30:05.000Z',
        endAt: '2026-06-02T15:10:00.000Z',
        durationSeconds: 10,
      });
      expect(res).toEqual({ backend: 'ariso', meetingId: 7 });
      expect(uploadAudio).toHaveBeenCalled();
    } finally {
      errorSpy.mockRestore();
    }
  });

  it('finalizeRecording succeeds even when the post-upload discard fails', async () => {
    const errorSpy = vi.spyOn(console, 'error').mockImplementation(() => {});
    try {
      bufferPendingAudio.mockResolvedValue('id');
      uploadAudio.mockResolvedValue({ meetingId: 7 });
      discardPendingAudio.mockRejectedValue(new Error('locked'));
      const res = await new ArisoBackend().finalizeRecording(new Blob(['x']), {
        startAt: '2026-06-02T14:30:05.000Z',
        endAt: '2026-06-02T15:10:00.000Z',
        durationSeconds: 10,
      });
      expect(res).toEqual({ backend: 'ariso', meetingId: 7 });
    } finally {
      errorSpy.mockRestore();
    }
  });

  it('getMeetingAudio returns bytes, maps 404 to null, and rethrows other errors', async () => {
    const b = new ArisoBackend();
    const item = { id: '7', title: 'T', timestamp: '2026-06-02T10:00:00Z' };
    const buf = new ArrayBuffer(4);
    fetchMeetingAudio.mockResolvedValue(buf);
    expect(await b.getMeetingAudio(item)).toBe(buf);
    expect(fetchMeetingAudio).toHaveBeenCalledWith('7', undefined);

    fetchMeetingAudio.mockRejectedValue('404: audio fetch failed');
    expect(await b.getMeetingAudio(item)).toBeNull();

    fetchMeetingAudio.mockRejectedValue('500: audio fetch failed');
    await expect(b.getMeetingAudio(item)).rejects.toBeTruthy();
  });

  it('maps share-gating fields and participant ids from getMeetingNotes', async () => {
    getMeetingNotes.mockResolvedValue({
      id: 7,
      title: 'Sync',
      start_at: '2026-06-01T10:00:00Z',
      visibility: 'workspace',
      short_code: 'abc123',
      public_share_expires_at: '2026-07-01T10:00:00Z',
      shareMeetingNotesToPublic: 'host_only',
      participants: [
        { id: 11, name: 'Ana', email: 'ana@x.com', role: 'host', self: true, avatar_url: 'u' },
      ],
      summary: '{}',
    });
    const backend = new ArisoBackend();
    const d = await backend.getMeetingDetail({ id: '7', title: 'Sync', timestamp: '2026-06-01T10:00:00Z' });
    expect(d.shortCode).toBe('abc123');
    expect(d.publicShareExpiresAt).toBe('2026-07-01T10:00:00Z');
    expect(d.shareMeetingNotesToPublic).toBe('host_only');
    expect(d.participants[0].id).toBe(11);
  });

  it('keeps what reassigning an action item needs: item ids and participant rows', async () => {
    getMeetingNotes.mockResolvedValue({
      id: 7,
      title: 'Sync',
      start_at: '2026-06-01T10:00:00Z',
      participants: [{ id: 11, name: 'Ana', self: true, meeting_participant_id: 501 }],
      summary: {
        actionItems: [
          { id: 'a1', name: 'Ana', item: 'Ship it', meetingParticipantId: 501 },
          { id: 'a2', name: 'Unassigned', item: 'Book venue', meetingParticipantId: null },
          { name: 'Bob', item: 'Legacy blob item' },
        ],
      },
    });

    const d = await new ArisoBackend().getMeetingDetail({
      id: '7',
      title: 'Sync',
      timestamp: '2026-06-01T10:00:00Z',
    });

    expect(d.participants[0].meetingParticipantId).toBe(501);
    expect(d.actionItems).toStrictEqual([
      { id: 'a1', name: 'Ana', item: 'Ship it', meetingParticipantId: 501 },
      { id: 'a2', name: 'Unassigned', item: 'Book venue', meetingParticipantId: null },
      { name: 'Bob', item: 'Legacy blob item' },
    ]);
  });

  it('reads participant row ids the server sends as strings', async () => {
    getMeetingNotes.mockResolvedValue({
      id: 650,
      title: 'Blocked time',
      start_at: '2026-09-09T17:00:00-04:00',
      participants: [{ id: '1', name: 'Shawn Zhu', self: true, meeting_participant_id: '1128' }],
      summary: { actionItems: [{ id: 'e7', name: 'Shawn Zhu', item: 'Buy tools', meetingParticipantId: '1128' }] },
    });

    const d = await new ArisoBackend().getMeetingDetail({
      id: '650',
      title: 'Blocked time',
      timestamp: '2026-09-09T17:00:00-04:00',
    });

    expect(d.participants[0].meetingParticipantId).toBe(1128);
    expect(d.actionItems[0].meetingParticipantId).toBe(1128);
  });

  it('marks the detail canceled from the meeting-notes status', async () => {
    getMeetingNotes.mockResolvedValue({
      id: 7,
      title: 'Dropped',
      start_at: '2026-06-01T10:00:00Z',
      status: 'cancelled',
    });
    const d = await new ArisoBackend().getMeetingDetail({
      id: '7',
      title: 'Dropped',
      timestamp: '2026-06-01T10:00:00Z',
    });
    expect(d.canceled).toBe(true);
  });

  it('keeps the list row canceled flag when the notes payload omits status', async () => {
    getMeetingNotes.mockResolvedValue({ id: 7, title: 'Dropped', start_at: '2026-06-01T10:00:00Z' });
    const d = await new ArisoBackend().getMeetingDetail({
      id: '7',
      title: 'Dropped',
      timestamp: '2026-06-01T10:00:00Z',
      canceled: true,
    });
    expect(d.canceled).toBe(true);
  });

  it('is not canceled for a live meeting', async () => {
    getMeetingNotes.mockResolvedValue({
      id: 7,
      title: 'Live',
      start_at: '2026-06-01T10:00:00Z',
      status: 'done',
    });
    const d = await new ArisoBackend().getMeetingDetail({
      id: '7',
      title: 'Live',
      timestamp: '2026-06-01T10:00:00Z',
      canceled: true,
    });
    expect(d.canceled).toBe(false);
  });
});

describe('ArisoBackend clips', () => {
  it('getMeetingDetail surfaces audio_clips', async () => {
    getMeetingNotes.mockResolvedValue({
      id: 42,
      title: 'Sync',
      start_at: '2026-06-01T10:00:00Z',
      audio_clips: [
        { transcript_id: 'c1', duration_ms: 1000, created_at: 't', legacy: false },
      ],
    });
    const detail = await new ArisoBackend().getMeetingDetail({
      id: '42',
      title: 'Sync',
      timestamp: '2026-06-01T10:00:00Z',
    });
    expect(detail.audioClips).toEqual([
      { transcript_id: 'c1', duration_ms: 1000, created_at: 't', legacy: false },
    ]);
  });

  it('getMeetingDetail defaults audioClips to an empty array when absent', async () => {
    getMeetingNotes.mockResolvedValue({
      id: 42,
      title: 'Sync',
      start_at: '2026-06-01T10:00:00Z',
    });
    const detail = await new ArisoBackend().getMeetingDetail({
      id: '42',
      title: 'Sync',
      timestamp: '2026-06-01T10:00:00Z',
    });
    expect(detail.audioClips).toEqual([]);
  });

  it('getMeetingAudio forwards a real transcriptId to the per-clip fetch', async () => {
    fetchMeetingAudio.mockResolvedValue(new ArrayBuffer(4));
    const item = { id: '42', title: 'T', timestamp: 't' };
    await new ArisoBackend().getMeetingAudio(item, 'c1');
    expect(fetchMeetingAudio).toHaveBeenCalledWith('42', 'c1');
  });

  it('deleteMeetingClip calls deleteMeetingRecordingClip', async () => {
    deleteMeetingRecordingClip.mockResolvedValue(undefined);
    const item = { id: '42', title: 'T', timestamp: 't' };
    await new ArisoBackend().deleteMeetingClip(item, 'c1');
    expect(deleteMeetingRecordingClip).toHaveBeenCalledWith('42', 'c1');
  });
});

describe('LocalBackend clips', () => {
  it('getMeetingDetail returns empty audioClips', async () => {
    const item = { id: 'a', title: 'T', timestamp: 't' };
    const detail = await new LocalBackend().getMeetingDetail(item);
    expect(detail.audioClips).toEqual([]);
  });

  it('deleteMeetingClip rejects as unsupported', async () => {
    const item = { id: 'a', title: 'T', timestamp: 't' };
    await expect(new LocalBackend().deleteMeetingClip(item, 'x')).rejects.toThrow(/not supported/i);
  });
});

describe('whole-note delete', () => {
  it('LocalBackend.deleteMeeting deletes the local recording', async () => {
    deleteRecording.mockResolvedValue(undefined);
    const item = { id: 'rec-1', title: 'T', timestamp: 't' };
    await new LocalBackend().deleteMeeting(item);
    expect(deleteRecording).toHaveBeenCalledWith('rec-1');
  });

  it('LocalBackend.deleteMeeting propagates a backend failure', async () => {
    deleteRecording.mockRejectedValue(new Error('disk on fire'));
    const item = { id: 'rec-1', title: 'T', timestamp: 't' };
    await expect(new LocalBackend().deleteMeeting(item)).rejects.toThrow('disk on fire');
  });

  it('ArisoBackend.deleteMeeting rejects as unsupported', async () => {
    const item = { id: '42', title: 'T', timestamp: 't' };
    await expect(new ArisoBackend().deleteMeeting(item)).rejects.toThrow(/not supported/i);
  });
});

describe('getActiveBackend', () => {
  it('returns LocalBackend when setting is local, else ArisoBackend', async () => {
    getBackendSetting.mockResolvedValue('local');
    expect((await getActiveBackend()).id).toBe('local');
    getBackendSetting.mockResolvedValue('ariso');
    expect((await getActiveBackend()).id).toBe('ariso');
  });

  it('uses Local, never the cloud, when the setting read throws', async () => {
    getBackendSetting.mockRejectedValue(new Error('store unavailable'));
    expect((await getActiveBackend()).id).toBe('local');
  });
});

describe('arisoMeetingWindow', () => {
  it('spans 7 days back to 7 days forward, date-only', () => {
    // Local midday avoids any tz boundary ambiguity.
    const now = new Date(2026, 5, 9, 12, 0, 0); // 2026-06-09 local
    expect(arisoMeetingWindow(now)).toEqual({
      startDate: '2026-06-02',
      endDate: '2026-06-16',
    });
  });

  it('rolls back across a month/year boundary', () => {
    const now = new Date(2026, 0, 3, 12, 0, 0); // 2026-01-03 local
    expect(arisoMeetingWindow(now)).toEqual({
      startDate: '2025-12-27',
      endDate: '2026-01-10',
    });
  });
});

describe('timestampTitle', () => {
  // Construct local-time instants so the assertions hold regardless of the test
  // machine's timezone (toISOString round-trips the same instant back).
  const at = (h: number, m: number) => new Date(2026, 5, 17, h, m).toISOString();

  it('formats an on-the-hour afternoon time without minutes', () => {
    expect(timestampTitle(at(13, 0))).toBe('Wed Jun 17 @ 1PM');
  });

  it('includes minutes when not on the hour', () => {
    expect(timestampTitle(at(13, 30))).toBe('Wed Jun 17 @ 1:30PM');
  });

  it('renders midnight as 12AM', () => {
    expect(timestampTitle(at(0, 0))).toBe('Wed Jun 17 @ 12AM');
  });

  it('renders noon as 12PM', () => {
    expect(timestampTitle(at(12, 0))).toBe('Wed Jun 17 @ 12PM');
  });

  it('zero-pads minutes but not the hour', () => {
    expect(timestampTitle(at(9, 5))).toBe('Wed Jun 17 @ 9:05AM');
  });

  it('falls back to the raw value for an unparseable timestamp', () => {
    expect(timestampTitle('not-a-date')).toBe('Recording not-a-date');
  });
});

describe('LocalBackend.listMeetings', () => {
  it('maps recordings to list items with file affordances', async () => {
    listRecordings.mockResolvedValue([
      {
        id: 'a',
        title: 'First',
        createdAt: '2026-06-02T10:00:00Z',
        durationSeconds: 75,
        status: 'done',
        hasAudio: true,
        hasNote: false,
        hasTranscript: true,
      },
    ]);
    const items = await new LocalBackend().listMeetings();
    expect(items).toEqual([
      {
        id: 'a',
        title: 'First',
        timestamp: '2026-06-02T10:00:00Z',
        durationSeconds: 75,
        status: 'done',
        files: { hasAudio: true, hasNote: false, hasTranscript: true },
      },
    ]);
  });
});

describe('ArisoBackend.listMeetings', () => {
  it('queries the date window and maps meetings (no file affordances)', async () => {
    listMeetingsInWindow.mockResolvedValue([
      { id: 7, title: 'Standup', start_at: '2026-06-08T09:00:00Z' },
      { id: 8, title: null, start_at: '2026-06-09T09:00:00Z' },
    ]);
    const items = await new ArisoBackend().listMeetings();
    expect(listMeetingsInWindow).toHaveBeenCalledTimes(1);
    expect(listMeetingsInWindow).toHaveBeenCalledWith(
      expect.stringMatching(/^\d{4}-\d{2}-\d{2}$/),
      expect.stringMatching(/^\d{4}-\d{2}-\d{2}$/)
    );
    expect(items).toEqual([
      { id: '7', title: 'Standup', timestamp: '2026-06-08T09:00:00Z', autoJoinScheduled: false, canceled: false },
      { id: '8', title: 'Untitled meeting', timestamp: '2026-06-09T09:00:00Z', autoJoinScheduled: false, canceled: false },
    ]);
  });

  it('flags meetings whose calendar event was canceled', async () => {
    listMeetingsInWindow.mockResolvedValue([
      { id: 7, title: 'Dropped', start_at: '2026-06-08T09:00:00Z', status: 'cancelled' },
      { id: 8, title: 'Live', start_at: '2026-06-09T09:00:00Z', status: 'done' },
    ]);
    const items = await new ArisoBackend().listMeetings();
    expect(items.map((i) => i.canceled)).toEqual([true, false]);
  });
});

describe('ArisoBackend.searchMeetings', () => {
  it('maps remote search results to selectable list items', async () => {
    searchMeetings.mockResolvedValue([
      {
        id: 9,
        title: 'Pipeline Review',
        start_at: '2026-06-11T15:00:00Z',
        end_at: '2026-06-11T15:30:00Z',
        snippet: 'Discussed pipeline notes',
        matched_text: 'pipeline',
      },
    ]);

    const items = await new ArisoBackend().searchMeetings('pipeline');

    expect(searchMeetings).toHaveBeenCalledWith('pipeline');
    expect(items).toEqual([
      {
        id: '9',
        title: 'Pipeline Review',
        timestamp: '2026-06-11T15:00:00Z',
        endTimestamp: '2026-06-11T15:30:00Z',
        snippet: 'Discussed pipeline notes',
        matchedText: 'pipeline',
        autoJoinScheduled: false,
        canceled: false,
      },
    ]);
  });
});

describe('meeting prep plumbing', () => {
  it('maps prep_id from list rows to prepId (number or numeric string)', async () => {
    listMeetingsInWindow.mockResolvedValue([
      { id: 1, title: 'A', start_at: '2026-07-01T09:00:00Z', prep_id: 4339 },
      { id: 2, title: 'B', start_at: '2026-07-02T09:00:00Z', prep_id: '77' },
      { id: 3, title: 'C', start_at: '2026-07-03T09:00:00Z' },
    ]);
    const items = await new ArisoBackend().listMeetings();
    expect(items.map((i) => i.prepId)).toEqual([4339, 77, undefined]);
  });

  it('ignores a non-numeric prep_id', async () => {
    listMeetingsInWindow.mockResolvedValue([
      { id: 1, title: 'A', start_at: '2026-07-01T09:00:00Z', prep_id: 'garbage' },
      { id: 2, title: 'B', start_at: '2026-07-02T09:00:00Z', prep_id: '' },
    ]);
    const items = await new ArisoBackend().listMeetings();
    expect(items.map((i) => i.prepId)).toEqual([undefined, undefined]);
  });

  it('getMeetingDetail carries prepId from the list item', async () => {
    getMeetingNotes.mockResolvedValue({
      id: 7,
      title: 'Sync',
      start_at: '2026-07-01T10:00:00Z',
    });
    const d = await new ArisoBackend().getMeetingDetail({
      id: '7',
      title: 'Sync',
      timestamp: '2026-07-01T10:00:00Z',
      prepId: 4339,
    });
    expect(d.prepId).toBe(4339);
  });

  it('ArisoBackend.getMeetingPrep delegates to the API', async () => {
    getMeetingPrepApi.mockResolvedValue({ content: '## md', meetingId: '45565' });
    await expect(new ArisoBackend().getMeetingPrep(4339)).resolves.toEqual({
      content: '## md',
      meetingId: '45565',
    });
    expect(getMeetingPrepApi).toHaveBeenCalledWith(4339);
  });

  it('LocalBackend.getMeetingPrep always resolves null', async () => {
    await expect(new LocalBackend().getMeetingPrep(4339)).resolves.toBeNull();
  });
});

describe('recentDayKeys', () => {
  it('walks back from today, newest first', () => {
    expect(recentDayKeys(new Date(2026, 2, 1, 9, 30), 3)).toEqual([
      '2026-03-01',
      '2026-02-28',
      '2026-02-27',
    ]);
  });

  it('uses local calendar days, not UTC', () => {
    expect(recentDayKeys(new Date(2026, 7, 31, 23, 59), 1)).toEqual(['2026-08-31']);
  });
});

describe('action items', () => {
  // The Ariso window is derived from "now"; pin it so a run that straddles
  // local midnight can't compute two different windows.
  beforeEach(() => {
    vi.useFakeTimers({ toFake: ['Date'] });
    vi.setSystemTime(new Date(2026, 7, 31, 12));
  });
  afterEach(() => {
    vi.useRealTimers();
  });

  it('Ariso fans out over the last two weeks and maps rows', async () => {
    listActionItemsByDay.mockImplementation((day: string) =>
      Promise.resolve(
        day === '2026-08-31'
          ? [
              {
                meetingId: 9,
                meetingTitle: 'Q3 Pricing Review',
                startAt: '2026-08-31T09:00:00Z',
                actionItems: [{ name: 'Dana', item: 'Send pricing deck' }, { item: '  ' }],
              },
            ]
          : []
      )
    );

    const entries = await new ArisoBackend().listActionItems();

    expect(listActionItemsByDay).toHaveBeenCalledTimes(14);
    expect(listActionItemsByDay.mock.calls.map((c) => c[0])).toEqual([
      '2026-08-31',
      '2026-08-30',
      '2026-08-29',
      '2026-08-28',
      '2026-08-27',
      '2026-08-26',
      '2026-08-25',
      '2026-08-24',
      '2026-08-23',
      '2026-08-22',
      '2026-08-21',
      '2026-08-20',
      '2026-08-19',
      '2026-08-18',
    ]);
    expect(entries).toEqual([
      {
        meeting: { id: '9', title: 'Q3 Pricing Review', timestamp: '2026-08-31T09:00:00Z' },
        items: [
          {
            name: 'Dana',
            item: 'Send pricing deck',
            ref: { kind: 'ariso', meetingId: '9', meetingTitle: 'Q3 Pricing Review', text: 'Send pricing deck' },
          },
        ],
      },
    ]);
  });

  it('Ariso titles an untitled meeting so its rows stay readable', async () => {
    listActionItemsByDay.mockResolvedValue([
      {
        meetingId: 12,
        meetingTitle: null,
        startAt: '2026-08-31T09:00:00Z',
        actionItems: [{ item: 'Ship it' }],
      },
    ]);

    const entries = await new ArisoBackend().listActionItems();

    expect(entries[0].meeting.title).toBe('Untitled meeting');
  });

  it('Ariso returns the days that loaded when one day fails', async () => {
    const errorSpy = vi.spyOn(console, 'error').mockImplementation(() => {});
    try {
      listActionItemsByDay.mockImplementation((day: string) => {
        if (day === '2026-08-31') return Promise.reject(new Error('500'));
        if (day === '2026-08-30') {
          return Promise.resolve([
            {
              meetingId: 7,
              meetingTitle: 'Platform Sync',
              startAt: '2026-08-30T09:00:00Z',
              actionItems: [{ item: 'Draft migration plan' }],
            },
          ]);
        }
        return Promise.resolve([]);
      });

      const entries = await new ArisoBackend().listActionItems();

      expect(entries).toHaveLength(1);
      expect(entries[0].items[0].item).toBe('Draft migration plan');
    } finally {
      errorSpy.mockRestore();
    }
  });

  it('Ariso leaves out the items the user has checked off', async () => {
    listActionItemsByDay.mockImplementation((day: string) =>
      Promise.resolve(
        day === '2026-08-31'
          ? [
              {
                meetingId: 9,
                meetingTitle: 'Q3 Pricing Review',
                startAt: '2026-08-31T09:00:00Z',
                actionItems: [
                  { name: 'Me', item: 'Send pricing deck' },
                  { name: 'Me', item: 'Book the venue' },
                ],
              },
              {
                meetingId: 10,
                meetingTitle: 'Retro',
                startAt: '2026-08-31T15:00:00Z',
                actionItems: [{ name: 'Me', item: 'Write the retro doc' }],
              },
            ]
          : []
      )
    );
    listFollowUpsBySource.mockImplementation((meetingId: number | string) =>
      Promise.resolve(
        String(meetingId) === '9'
          ? [
              { id: '1', description: 'Send pricing deck', completed: true },
              { id: '2', description: 'Book the venue', completed: false },
            ]
          : [{ id: '3', description: 'Write the retro doc', completed: true }]
      )
    );

    const entries = await new ArisoBackend().listActionItems();

    expect(listFollowUpsBySource.mock.calls.map((c) => String(c[0])).sort()).toEqual(['10', '9']);
    // A meeting whose every item is done drops out entirely.
    expect(entries).toEqual([
      {
        meeting: { id: '9', title: 'Q3 Pricing Review', timestamp: '2026-08-31T09:00:00Z' },
        items: [
          {
            name: 'Me',
            item: 'Book the venue',
            ref: {
              kind: 'ariso',
              meetingId: '9',
              meetingTitle: 'Q3 Pricing Review',
              text: 'Book the venue',
              followUpId: '2',
            },
          },
        ],
      },
    ]);
  });

  it('Ariso includes checked-off items, marked done by the user, when asked', async () => {
    listActionItemsByDay.mockImplementation((day: string) =>
      Promise.resolve(
        day === '2026-08-31'
          ? [
              {
                meetingId: 9,
                meetingTitle: 'Q3 Pricing Review',
                startAt: '2026-08-31T09:00:00Z',
                actionItems: [{ item: 'Send pricing deck' }, { item: 'Book the venue' }],
              },
            ]
          : []
      )
    );
    listFollowUpsBySource.mockResolvedValue([
      { id: '1', description: 'Send pricing deck', completed: true, completedAt: '2026-08-31T10:00:00Z' },
    ]);

    const entries = await new ArisoBackend().listActionItems({ includeCompletedSinceDays: 14 });

    expect(entries).toHaveLength(1);
    const [done, open] = entries[0].items;
    expect(done.item).toBe('Send pricing deck');
    expect(done.completion).toEqual({ by: 'user', at: '2026-08-31T10:00:00Z' });
    expect(done.ref).toMatchObject({ kind: 'ariso', followUpId: '1' });
    expect(open.item).toBe('Book the venue');
    expect(open.completion).toBeUndefined();
  });

  it('Ariso drops items completed before the window', async () => {
    listActionItemsByDay.mockImplementation((day: string) =>
      Promise.resolve(
        day === '2026-08-31'
          ? [
              {
                meetingId: 9,
                meetingTitle: 'Q3 Pricing Review',
                startAt: '2026-08-31T09:00:00Z',
                actionItems: [{ item: 'Old' }, { item: 'Undated' }],
              },
            ]
          : []
      )
    );
    listFollowUpsBySource.mockResolvedValue([
      { id: '1', description: 'Old', completed: true, completedAt: '2026-08-01T10:00:00Z' },
      { id: '2', description: 'Undated', completed: true },
    ]);

    const entries = await new ArisoBackend().listActionItems({ includeCompletedSinceDays: 14 });

    // Without a completion date the item's own meeting (inside the window)
    // is the best evidence it is recent, so it stays.
    expect(entries[0].items.map((i) => i.item)).toEqual(['Undated']);
    expect(entries[0].items[0].completion).toEqual({ by: 'user' });
  });

  it('Ariso completes an item by creating its follow-up first', async () => {
    createActionItemFollowUp.mockResolvedValue({ id: '77', description: 'Ship it', completed: false });
    setFollowUpCompleted.mockResolvedValue(undefined);

    const next = await new ArisoBackend().setActionItemDone(
      { kind: 'ariso', meetingId: '9', meetingTitle: 'Sync', text: 'Ship it' },
      true
    );

    expect(createActionItemFollowUp).toHaveBeenCalledWith('9', 'Sync', 'Ship it');
    expect(setFollowUpCompleted).toHaveBeenCalledWith('77', true);
    expect(next).toEqual({ kind: 'ariso', meetingId: '9', meetingTitle: 'Sync', text: 'Ship it', followUpId: '77' });
  });

  it('Ariso reopens through the existing follow-up', async () => {
    setFollowUpCompleted.mockResolvedValue(undefined);

    await new ArisoBackend().setActionItemDone(
      { kind: 'ariso', meetingId: '9', meetingTitle: 'Sync', text: 'Ship it', followUpId: '5' },
      false
    );

    expect(createActionItemFollowUp).not.toHaveBeenCalled();
    expect(setFollowUpCompleted).toHaveBeenCalledWith('5', false);
  });

  it('Ariso keeps a meeting’s items when its follow-up lookup fails', async () => {
    const errorSpy = vi.spyOn(console, 'error').mockImplementation(() => {});
    try {
      listActionItemsByDay.mockImplementation((day: string) =>
        Promise.resolve(
          day === '2026-08-31'
            ? [
                {
                  meetingId: 9,
                  meetingTitle: 'Q3 Pricing Review',
                  startAt: '2026-08-31T09:00:00Z',
                  actionItems: [{ item: 'Send pricing deck' }],
                },
              ]
            : []
        )
      );
      listFollowUpsBySource.mockRejectedValue(new Error('500'));

      const entries = await new ArisoBackend().listActionItems();

      expect(entries).toHaveLength(1);
      expect(entries[0].items[0].item).toBe('Send pricing deck');
    } finally {
      errorSpy.mockRestore();
    }
  });

  it("Ariso leaves out action items from the user's other workspaces", async () => {
    const group = (meetingId: number, org_id?: string) => ({
      meetingId,
      meetingTitle: `M${meetingId}`,
      startAt: '2026-08-31T09:00:00Z',
      actionItems: [{ item: 'Do it' }],
      ...(org_id ? { org_id } : {}),
    });
    listActionItemsByDay.mockResolvedValueOnce([group(1, 'org-a'), group(2, 'org-b'), group(3)]);
    listActionItemsByDay.mockResolvedValue([]);
    const entries = await new ArisoBackend().listActionItems();
    // A group with no workspace comes from a server that doesn't merge them.
    expect(entries.map((e) => e.meeting.id)).toEqual(['1', '3']);
  });

  it('Ariso fails rather than mix workspaces when the current one is unknown', async () => {
    currentWorkspaceId.mockRejectedValue(new Error('offline'));
    listActionItemsByDay.mockResolvedValue([]);
    await expect(new ArisoBackend().listActionItems()).rejects.toThrow();
  });

  it('Ariso throws when every day fails', async () => {
    const errorSpy = vi.spyOn(console, 'error').mockImplementation(() => {});
    try {
      listActionItemsByDay.mockRejectedValue(new Error('offline'));
      await expect(new ArisoBackend().listActionItems()).rejects.toThrow();
    } finally {
      errorSpy.mockRestore();
    }
  });

  it('local advertises action items', () => {
    expect(new LocalBackend().supportsActionItems).toBe(true);
  });

  it('local joins vault tasks onto their recordings', async () => {
    listVaultTasks.mockResolvedValue([
      {
        oatsId: '2026-06-02T14-30-05Z',
        tasks: [
          { text: 'Ship the RFC', line: 1, raw: '- [ ] Ship the RFC', done: false, doneAt: null },
          { text: 'Email legal', line: 2, raw: '- [ ] Email legal', done: false, doneAt: null },
        ],
      },
    ]);
    listRecordings.mockResolvedValue([
      {
        id: '2026-06-02T14-30-05Z',
        title: 'Standup',
        createdAt: '2026-06-02T14:30:05Z',
        durationSeconds: 42,
        status: 'done',
        hasAudio: true,
        hasNote: true,
        hasTranscript: true,
      },
    ]);

    const entries = await new LocalBackend().listActionItems();

    expect(entries).toHaveLength(1);
    expect(entries[0].meeting.id).toBe('2026-06-02T14-30-05Z');
    expect(entries[0].meeting.title).toBe('Standup');
    expect(entries[0].meeting.timestamp).toBe('2026-06-02T14:30:05Z');
    // The row must be selectable in the detail pane, so it carries `files`.
    expect(entries[0].meeting.files).toEqual({
      hasAudio: true,
      hasNote: true,
      hasTranscript: true,
    });
    expect(entries[0].items).toEqual([
      {
        item: 'Ship the RFC',
        ref: { kind: 'local', oatsId: '2026-06-02T14-30-05Z', line: 1, expected: '- [ ] Ship the RFC' },
      },
      {
        item: 'Email legal',
        ref: { kind: 'local', oatsId: '2026-06-02T14-30-05Z', line: 2, expected: '- [ ] Email legal' },
      },
    ]);
  });

  it('local trims whitespace-only tasks out of a group', async () => {
    listVaultTasks.mockResolvedValue([
      {
        oatsId: '2026-06-02T14-30-05Z',
        tasks: [
          { text: '  ', line: 0, raw: '- [ ]   ', done: false, doneAt: null },
          { text: 'Real task', line: null, raw: '', done: false, doneAt: null },
        ],
      },
    ]);
    listRecordings.mockResolvedValue([
      {
        id: '2026-06-02T14-30-05Z',
        title: 'Standup',
        createdAt: '2026-06-02T14:30:05Z',
        durationSeconds: 42,
        status: 'done',
        hasAudio: true,
        hasNote: true,
        hasTranscript: true,
      },
    ]);

    const entries = await new LocalBackend().listActionItems();

    expect(entries).toHaveLength(1);
    // A legacy bullet (no line) has nothing to tick, so it carries no ref.
    expect(entries[0].items).toEqual([{ item: 'Real task' }]);
  });

  it('local drops a group whose tasks are all whitespace', async () => {
    listVaultTasks.mockResolvedValue([
      {
        oatsId: '2026-06-02T14-30-05Z',
        tasks: [
          { text: '  ', line: 0, raw: '', done: false, doneAt: null },
          { text: '\t', line: 1, raw: '', done: false, doneAt: null },
        ],
      },
    ]);
    listRecordings.mockResolvedValue([
      {
        id: '2026-06-02T14-30-05Z',
        title: 'Standup',
        createdAt: '2026-06-02T14:30:05Z',
        durationSeconds: 42,
        status: 'done',
        hasAudio: true,
        hasNote: true,
        hasTranscript: true,
      },
    ]);

    await expect(new LocalBackend().listActionItems()).resolves.toEqual([]);
  });

  it('local skips vault notes whose recording is gone', async () => {
    // Nothing to open in the detail pane, so the row would be a dead end.
    listVaultTasks.mockResolvedValue([
      { oatsId: 'orphan', tasks: [{ text: 'Ship the RFC', line: 0, raw: '', done: false, doneAt: null }] },
    ]);
    listRecordings.mockResolvedValue([]);

    await expect(new LocalBackend().listActionItems()).resolves.toEqual([]);
  });

  it('local returns nothing when the vault has no open tasks', async () => {
    listVaultTasks.mockResolvedValue([]);
    listRecordings.mockResolvedValue([]);

    await expect(new LocalBackend().listActionItems()).resolves.toEqual([]);
  });

  const standup = {
    id: '2026-06-02T14-30-05Z',
    title: 'Standup',
    createdAt: '2026-06-02T14:30:05Z',
    durationSeconds: 42,
    status: 'done',
    hasAudio: true,
    hasNote: true,
    hasTranscript: true,
  };

  it('local leaves done tasks out by default', async () => {
    listVaultTasks.mockResolvedValue([
      {
        oatsId: standup.id,
        tasks: [
          { text: 'Open', line: 1, raw: '- [ ] Open', done: false, doneAt: null },
          { text: 'Done', line: 2, raw: '- [x] Done ✅ 2026-08-30', done: true, doneAt: '2026-08-30' },
        ],
      },
    ]);
    listRecordings.mockResolvedValue([standup]);

    const entries = await new LocalBackend().listActionItems();

    expect(entries[0].items.map((i) => i.item)).toEqual(['Open']);
  });

  it('local includes tasks done inside the window, dated by their ✅ stamp', async () => {
    listVaultTasks.mockResolvedValue([
      {
        oatsId: standup.id,
        tasks: [
          { text: 'Recent', line: 1, raw: '- [x] Recent ✅ 2026-08-30', done: true, doneAt: '2026-08-30' },
          { text: 'Edge', line: 2, raw: '- [x] Edge ✅ 2026-08-17', done: true, doneAt: '2026-08-17' },
          { text: 'Stale', line: 3, raw: '- [x] Stale ✅ 2026-08-16', done: true, doneAt: '2026-08-16' },
          { text: 'Undated', line: 4, raw: '- [x] Undated', done: true, doneAt: null },
        ],
      },
    ]);
    listRecordings.mockResolvedValue([standup]);

    const entries = await new LocalBackend().listActionItems({ includeCompletedSinceDays: 14 });

    // "Now" is Aug 31: the last 14 days run back to Aug 17. An undated tick
    // (made in Obsidian without the Tasks plugin) can't be placed in the window.
    expect(entries[0].items.map((i) => i.item)).toEqual(['Recent', 'Edge']);
    expect(entries[0].items[0].completion).toEqual({ by: 'user', at: '2026-08-30' });
  });

  it('local ticks the line it listed and hands back the guard for the next write', async () => {
    setVaultTaskDone.mockResolvedValue('## Action Items\n- [x] Ship it ✅ 2026-08-31\r\n- [ ] Next\n');

    const next = await new LocalBackend().setActionItemDone(
      { kind: 'local', oatsId: 'rec', line: 1, expected: '- [ ] Ship it' },
      true
    );

    expect(setVaultTaskDone).toHaveBeenCalledWith('rec', 1, '- [ ] Ship it', true);
    expect(next).toEqual({ kind: 'local', oatsId: 'rec', line: 1, expected: '- [x] Ship it ✅ 2026-08-31' });
  });

  it('a backend refuses a ref from the other backend', async () => {
    await expect(
      new LocalBackend().setActionItemDone(
        { kind: 'ariso', meetingId: '9', meetingTitle: 'Sync', text: 'Ship it' },
        true
      )
    ).rejects.toThrow();
    await expect(
      new ArisoBackend().setActionItemDone({ kind: 'local', oatsId: 'r', line: 0, expected: '' }, true)
    ).rejects.toThrow();
  });

  it('Ariso advertises action items', () => {
    expect(new ArisoBackend().supportsActionItems).toBe(true);
  });
});

describe('LocalBackend.getMeetingDetail speakers', () => {
  beforeEach(() => {
    readRecordingFile.mockResolvedValue(null);
    listSpeakers.mockReset();
  });

  it('loads the recording’s diarized speakers when it has a transcript', async () => {
    listSpeakers.mockResolvedValue([
      { id: 0, label: 'Speaker 1' },
      { id: 1, label: 'Priya' },
    ]);
    const d = await new LocalBackend().getMeetingDetail({
      id: '2026-09-15T10-00-00Z',
      title: 'Rec',
      timestamp: '2026-09-15T10:00:00Z',
      files: { hasAudio: true, hasNote: false, hasTranscript: true },
    });
    expect(listSpeakers).toHaveBeenCalledWith('2026-09-15T10-00-00Z');
    expect(d.localSpeakers).toEqual([
      { id: 0, label: 'Speaker 1' },
      { id: 1, label: 'Priya' },
    ]);
  });

  it('skips the speaker read entirely when there is no transcript', async () => {
    const d = await new LocalBackend().getMeetingDetail({
      id: '2026-09-15T10-00-00Z',
      title: 'Rec',
      timestamp: '2026-09-15T10:00:00Z',
      files: { hasAudio: true, hasNote: false, hasTranscript: false },
    });
    expect(listSpeakers).not.toHaveBeenCalled();
    expect(d.localSpeakers).toEqual([]);
  });

  it('degrades to no speakers rather than failing the whole detail load', async () => {
    listSpeakers.mockRejectedValue('read meta: no such file');
    const d = await new LocalBackend().getMeetingDetail({
      id: '2026-09-15T10-00-00Z',
      title: 'Rec',
      timestamp: '2026-09-15T10:00:00Z',
      files: { hasAudio: true, hasNote: false, hasTranscript: true },
    });
    expect(d.localSpeakers).toEqual([]);
  });
});
