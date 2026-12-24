// @vitest-environment jsdom
import { describe, it, expect, vi, beforeEach, afterEach, onTestFinished } from 'vitest';
import { mount, flushPromises, type VueWrapper, type DOMWrapper } from '@vue/test-utils';
import { nextTick } from 'vue';
import type { MeetingDetail, MeetingListItem } from '../composables/useBackend';

const getMeetingDetail = vi.fn();
const getMeetingTranscript = vi.fn();
const renameMeeting = vi.fn();
const getMeetingAudio = vi.fn();
const deleteMeetingClip = vi.fn();
const deleteMeeting = vi.fn();
const getMeetingPrep = vi.fn();
const activeBackend = vi.fn();
const notesCanEdit = vi.fn(() => false);
const loadNote = vi.fn();
const saveNote = vi.fn();
const shareTextNative = vi.fn();
const loadPlatformCapabilities = vi.fn();
const recordingStatus = vi.fn();
const readRecordingFile = vi.fn();
const retryTranscription = vi.fn();
const retryNotes = vi.fn();
const apiRequest = vi.fn();
const fetchSpeakerAudio = vi.fn();
const pickMarkdownSavePath = vi.fn();
const copyRecordingFile = vi.fn();
const setVaultTaskDone = vi.fn();
const renameSpeaker = vi.fn();
const openUrl = vi.fn();
const getDesktopConfigMock = vi.fn(() =>
  Promise.resolve({ webAppBaseUrl: 'https://app.test', pusherKey: '', pusherCluster: '' })
);

vi.mock('../composables/useBackend', () => ({
  getActiveBackend: () => activeBackend(),
}));
vi.mock('../composables/useMeetingNotesPersistence', () => ({
  useMeetingNotesPersistence: () => ({
    modeFor: () => 'local',
    canEdit: (meeting: MeetingListItem) => notesCanEdit(meeting),
    load: (meeting: MeetingListItem) => loadNote(meeting),
    save: (meeting: MeetingListItem, note: { content: string; title: string }) =>
      saveNote(meeting, note),
  }),
}));
vi.mock('../composables/usePlatformCapabilities', () => ({
  loadPlatformCapabilities: () => loadPlatformCapabilities(),
}));
// Stand-in for the session-scoped cloud upload tracker. `trackProcessing` /
// `resolveProcessing` play the part of "we just uploaded this" and "the poll
// found content"; the refs live inside the factory, which is hoisted.
const processingMock = vi.hoisted(() => ({
  tracked: null as null | import('vue').Ref<Set<string>>,
  version: null as null | import('vue').Ref<number>,
}));
vi.mock('../composables/useMeetingProcessing', async () => {
  const { ref } = await import('vue');
  const tracked = ref(new Set<string>());
  const version = ref(0);
  processingMock.tracked = tracked;
  processingMock.version = version;
  return {
    useMeetingProcessing: () => ({
      markUploaded: (id: string | number) => {
        tracked.value = new Set(tracked.value).add(String(id));
      },
      isProcessing: (id: string | number) => tracked.value.has(String(id)),
      version,
      reset: () => {
        tracked.value = new Set();
      },
    }),
  };
});
function trackProcessing(id: string): void {
  processingMock.tracked!.value = new Set(processingMock.tracked!.value).add(id);
}
function resolveProcessing(id: string): void {
  const next = new Set(processingMock.tracked!.value);
  next.delete(id);
  processingMock.tracked!.value = next;
  processingMock.version!.value++;
}
const liveTranscriptRead = vi.hoisted(() => vi.fn());
const translateTranscript = vi.hoisted(() => vi.fn());
const isTranslationEnabled = vi.hoisted(() => vi.fn(() => Promise.resolve(false)));
vi.mock('../composables/useTranscriptSettings', () => ({
  isTranslationEnabled: () => isTranslationEnabled(),
  onTranslationEnabledChange: () => Promise.resolve(() => {}),
  getMeetingLanguage: () => Promise.resolve(''),
  setMeetingLanguage: () => Promise.resolve(),
}));
vi.mock('@tauri-apps/api/event', () => ({ listen: () => Promise.resolve(() => {}) }));
vi.mock('../tauri', () => ({
  LIVE_TRANSCRIPT_UPDATED: 'live-transcript-updated',
  api: {
    request: (...a: unknown[]) => apiRequest(...a),
    fetchSpeakerAudio: (...a: unknown[]) => fetchSpeakerAudio(...a),
  },
  shareTextNative: (text: string, anchor: unknown) => shareTextNative(text, anchor),
  pickMarkdownSavePath: (name: string) => pickMarkdownSavePath(name),
  getDesktopConfig: () => getDesktopConfigMock(),
  local: {
    recordingStatus: (id: string) => recordingStatus(id),
    liveTranscriptRead: (...a: unknown[]) => liveTranscriptRead(...a),
    translationLanguages: () => Promise.resolve(['es']),
    translateTranscript: (...a: unknown[]) => translateTranscript(...a),
    readRecordingFile: (id: string, kind: string) => readRecordingFile(id, kind),
    retryTranscription: (id: string) => retryTranscription(id),
    retryNotes: (id: string) => retryNotes(id),
    copyRecordingFile: (id: string, kind: string, dest: string) =>
      copyRecordingFile(id, kind, dest),
    setVaultTaskDone: (...a: unknown[]) => setVaultTaskDone(...a),
    renameSpeaker: (...a: unknown[]) => renameSpeaker(...a),
  },
}));

vi.mock('@tauri-apps/plugin-opener', () => ({ openUrl: (...a: unknown[]) => openUrl(...a) }));

import MeetingDetailView from './MeetingDetailView.vue';
import MeetingNotesEditor from './MeetingNotesEditor.vue';
import RecordingAudioPlayer from './RecordingAudioPlayer.vue';

function detail(over: Partial<MeetingDetail> = {}): MeetingDetail {
  return {
    id: '7',
    title: 'Old title',
    startAt: '2026-06-02T10:00:00Z',
    participants: [],
    audioSpeakers: [],
    actionItems: [],
    isLocal: false,
    audioClips: [],
    localSpeakers: [],
    ...over,
  };
}

const item: MeetingListItem = { id: '7', title: 'Old title', timestamp: '2026-06-02T10:00:00Z' };

async function mountWith(d: MeetingDetail) {
  getMeetingDetail.mockResolvedValue(d);
  const wrapper = mount(MeetingDetailView, { props: { item } });
  await flushPromises();
  return wrapper;
}

beforeEach(() => {
  vi.clearAllMocks();
  // clearAllMocks keeps queued `mockResolvedValueOnce` implementations, so an
  // unconsumed one would answer the next test's first detail load.
  getMeetingDetail.mockReset();
  getDesktopConfigMock.mockReset();
  getDesktopConfigMock.mockImplementation(() =>
    Promise.resolve({ webAppBaseUrl: 'https://app.test', pusherKey: '', pusherCluster: '' })
  );
  openUrl.mockReset();
  processingMock.tracked!.value = new Set();
  processingMock.version!.value = 0;
  renameMeeting.mockResolvedValue(undefined);
  getMeetingTranscript.mockResolvedValue(null);
  getMeetingAudio.mockResolvedValue(null);
  activeBackend.mockResolvedValue({
    getMeetingDetail: (i: MeetingListItem) => getMeetingDetail(i),
    getMeetingTranscript: (i: MeetingListItem) => getMeetingTranscript(i),
    renameMeeting: (...a: unknown[]) => renameMeeting(...a),
    getMeetingAudio: (...a: [MeetingListItem, string?]) => getMeetingAudio(...a),
    deleteMeetingClip: (...a: [MeetingListItem, string]) => deleteMeetingClip(...a),
    deleteMeeting: (...a: [MeetingListItem]) => deleteMeeting(...a),
    getMeetingPrep: (prepId: number) => getMeetingPrep(prepId),
  });
  notesCanEdit.mockReturnValue(false);
  loadNote.mockResolvedValue({ content: '', title: '' });
  saveNote.mockResolvedValue(undefined);
  loadPlatformCapabilities.mockResolvedValue({
    os: 'macos',
    localBackend: { supported: true, engine: 'swift-mlx' },
    systemAudio: { supported: true, settingsUrl: null },
    autoRecord: { supported: true },
    nativeShare: { supported: true },
    notificationSettingsUrl: null,
    microphoneSettingsUrl: null,
  });
  recordingStatus.mockResolvedValue({
    status: 'done',
    hasTranscript: false,
    hasNote: false,
    notesStatus: 'ready',
  });
  readRecordingFile.mockResolvedValue(null);
  pickMarkdownSavePath.mockResolvedValue('/Users/me/Desktop/export.md');
  copyRecordingFile.mockResolvedValue(undefined);
  retryTranscription.mockResolvedValue({ backend: 'local', id: '7', title: 'T', status: 'done' });
  retryNotes.mockResolvedValue(undefined);
  renameSpeaker.mockReset();
  renameSpeaker.mockResolvedValue('---\ntitle: "t"\n---\n\n**Priya** [00:00:05]\nHi back\n');
  deleteMeeting.mockResolvedValue(undefined);
  getMeetingPrep.mockResolvedValue(null);
  apiRequest.mockReset();
  apiRequest.mockResolvedValue({ status: 200, data: {} });
  fetchSpeakerAudio.mockReset();
  fetchSpeakerAudio.mockRejectedValue('404: voice sample fetch failed');
});

describe('MeetingDetailView inline title editing', () => {
  it('renders an editable title for an Ariso meeting', async () => {
    const wrapper = await mountWith(detail());
    expect(wrapper.find('.head-title--editable').exists()).toBe(true);
    expect(wrapper.find('.head-title').text()).toBe('Old title');
  });

  it('commits a renamed title: calls the API, updates the heading, and emits titleUpdated', async () => {
    const wrapper = await mountWith(detail());

    await wrapper.find('.head-title').trigger('click');
    const input = wrapper.find('input.head-title--input');
    expect(input.exists()).toBe(true);

    await input.setValue('New title');
    await input.trigger('keydown', { key: 'Enter' });
    await flushPromises();

    expect(renameMeeting).toHaveBeenCalledWith('7', 'New title');
    expect(wrapper.emitted('titleUpdated')?.[0]).toEqual([{ id: '7', title: 'New title' }]);
    expect(wrapper.find('.head-title').text()).toBe('New title');
    expect(wrapper.find('input.head-title--input').exists()).toBe(false);
  });

  it('does not call the API for an unchanged or whitespace-only title', async () => {
    const wrapper = await mountWith(detail());
    await wrapper.find('.head-title').trigger('click');
    const input = wrapper.find('input.head-title--input');

    await input.setValue('   ');
    await input.trigger('keydown', { key: 'Enter' });
    await flushPromises();

    expect(renameMeeting).not.toHaveBeenCalled();
    expect(wrapper.find('.head-title').text()).toBe('Old title');
  });

  it('cancels editing on Escape without calling the API', async () => {
    const wrapper = await mountWith(detail());
    await wrapper.find('.head-title').trigger('click');
    const input = wrapper.find('input.head-title--input');

    await input.setValue('Discarded');
    await input.trigger('keydown', { key: 'Escape' });
    await flushPromises();

    expect(renameMeeting).not.toHaveBeenCalled();
    expect(wrapper.find('input.head-title--input').exists()).toBe(false);
    expect(wrapper.find('.head-title').text()).toBe('Old title');
  });

  it('renames a local recording via the backend with the same inline UX', async () => {
    const wrapper = await mountWith(detail({ isLocal: true, note: 'hi' }));
    expect(wrapper.find('.head-title--editable').exists()).toBe(true);

    await wrapper.find('.head-title').trigger('click');
    const input = wrapper.find('input.head-title--input');
    expect(input.exists()).toBe(true);

    await input.setValue('Renamed local');
    await input.trigger('keydown', { key: 'Enter' });
    await flushPromises();

    expect(renameMeeting).toHaveBeenCalledWith('7', 'Renamed local');
    expect(wrapper.emitted('titleUpdated')?.[0]).toEqual([{ id: '7', title: 'Renamed local' }]);
    expect(wrapper.find('.head-title').text()).toBe('Renamed local');
  });

  it('shows a warning and blocks Enter when a local title exceeds 40 characters', async () => {
    const wrapper = await mountWith(detail({ isLocal: true, note: 'hi' }));
    await wrapper.find('.head-title').trigger('click');
    const input = wrapper.find('input.head-title--input');

    await input.setValue('a'.repeat(41));
    expect(wrapper.find('.head-title-error').exists()).toBe(true);
    expect(wrapper.find('.head-title-error').text()).toContain('40 characters or fewer');
    expect(wrapper.find('.head-title-error').text()).toContain('(41/40)');

    await input.trigger('keydown', { key: 'Enter' });
    await flushPromises();

    expect(renameMeeting).not.toHaveBeenCalled();
    // Editor stays open so the user can shorten the title.
    expect(wrapper.find('input.head-title--input').exists()).toBe(true);
  });

  it('reverts on blur while a local title is invalid', async () => {
    const wrapper = await mountWith(detail({ isLocal: true, note: 'hi' }));
    await wrapper.find('.head-title').trigger('click');
    const input = wrapper.find('input.head-title--input');

    await input.setValue('a'.repeat(41));
    await input.trigger('blur');
    await flushPromises();

    expect(renameMeeting).not.toHaveBeenCalled();
    expect(wrapper.find('input.head-title--input').exists()).toBe(false);
    expect(wrapper.find('.head-title').text()).toBe('Old title');
  });

  it('renames through the backend that loaded the detail, not the current setting', async () => {
    // Backend A serves the load; flipping Settings makes later resolutions
    // return backend B. The rename must stay on A.
    const renameA = vi.fn().mockResolvedValue(undefined);
    const renameB = vi.fn().mockResolvedValue(undefined);
    getMeetingDetail.mockResolvedValue(detail({ isLocal: true, note: 'hi' }));
    const backendWith = (rename: typeof renameA) => ({
      getMeetingDetail: (i: MeetingListItem) => getMeetingDetail(i),
      getMeetingTranscript: (i: MeetingListItem) => getMeetingTranscript(i),
      renameMeeting: rename,
    });
    activeBackend.mockResolvedValueOnce(backendWith(renameA));
    activeBackend.mockResolvedValue(backendWith(renameB));

    const wrapper = mount(MeetingDetailView, { props: { item } });
    await flushPromises();

    await wrapper.find('.head-title').trigger('click');
    const input = wrapper.find('input.head-title--input');
    await input.setValue('Renamed after flip');
    await input.trigger('keydown', { key: 'Enter' });
    await flushPromises();

    expect(renameA).toHaveBeenCalledWith('7', 'Renamed after flip');
    expect(renameB).not.toHaveBeenCalled();
  });

  it('commits a valid draft on blur', async () => {
    const wrapper = await mountWith(detail({ isLocal: true, note: 'hi' }));
    await wrapper.find('.head-title').trigger('click');
    const input = wrapper.find('input.head-title--input');

    await input.setValue('Blur saved');
    await input.trigger('blur');
    await flushPromises();

    expect(renameMeeting).toHaveBeenCalledWith('7', 'Blur saved');
    expect(wrapper.emitted('titleUpdated')?.[0]).toEqual([{ id: '7', title: 'Blur saved' }]);
    expect(wrapper.find('.head-title').text()).toBe('Blur saved');
  });

  it('does not length-limit ariso titles (server is the authority)', async () => {
    const wrapper = await mountWith(detail());
    await wrapper.find('.head-title').trigger('click');
    const input = wrapper.find('input.head-title--input');

    const long = 'a'.repeat(41);
    await input.setValue(long);
    expect(wrapper.find('.head-title-error').exists()).toBe(false);

    await input.trigger('keydown', { key: 'Enter' });
    await flushPromises();

    expect(renameMeeting).toHaveBeenCalledWith('7', long);
  });

  it('renders structured transcript chunks with timestamps for an Ariso meeting', async () => {
    getMeetingTranscript.mockResolvedValue([
      { chunk_index: 0, start_ms: 0, content: 'Speaker 1: Five is five bars. Should be' },
      { chunk_index: 1, start_ms: 3120, content: 'Speaker 1: should be three. Anyway' },
    ]);
    const wrapper = await mountWith(detail({ hasTranscript: true }));
    // Transcript is the only available tab, so it loads on mount.
    await flushPromises();

    const lines = wrapper.findAll('.transcript-line');
    expect(lines).toHaveLength(2);
    expect(lines[0].find('.transcript-ts').text()).toBe('0:00');
    expect(lines[0].find('.transcript-content').text()).toBe('Speaker 1: Five is five bars. Should be');
    expect(lines[1].find('.transcript-ts').text()).toBe('0:03');
    expect(lines[1].find('.transcript-content').text()).toBe('Speaker 1: should be three. Anyway');
  });

  it('sets the speaker label in its own element so it reads apart from the segment', async () => {
    getMeetingTranscript.mockResolvedValue([
      { chunk_index: 0, start_ms: 0, content: 'Speaker 1: Five is five bars.' },
      { chunk_index: 1, start_ms: 3120, content: 'Priya: Should be three.' },
    ]);
    const wrapper = await mountWith(detail({ hasTranscript: true }));
    await flushPromises();

    const lines = wrapper.findAll('.transcript-line');
    expect(lines[0].find('.transcript-speaker').text()).toBe('Speaker 1:');
    expect(lines[1].find('.transcript-speaker').text()).toBe('Priya:');
    // The rendered line still reads exactly as before — only its markup changed.
    expect(lines[0].find('.transcript-content').text()).toBe('Speaker 1: Five is five bars.');
  });

  it('leaves a chunk with no speaker prefix as plain text', async () => {
    getMeetingTranscript.mockResolvedValue([
      { chunk_index: 0, start_ms: 0, content: 'Five is five bars.' },
    ]);
    const wrapper = await mountWith(detail({ hasTranscript: true }));
    await flushPromises();

    const line = wrapper.findAll('.transcript-line')[0];
    expect(line.find('.transcript-speaker').exists()).toBe(false);
    expect(line.find('.transcript-content').text()).toBe('Five is five bars.');
  });

  // Parity (#400): a local transcript.md renders through the same transcript
  // list as Ariso chunks, so equivalent data looks identical on both backends.
  function transcriptRows(wrapper: Awaited<ReturnType<typeof mountWith>>) {
    return wrapper.findAll('.transcript-line').map((l) => ({
      ts: l.find('.transcript-ts').text(),
      content: l.find('.transcript-content').text(),
    }));
  }

  it('renders a local transcript with the same rows as the equivalent Ariso transcript', async () => {
    getMeetingTranscript.mockResolvedValue([
      { chunk_index: 0, start_ms: 0, content: 'Speaker 1: Five is five bars.', transcript_id: 'legacy' },
      { chunk_index: 1, start_ms: 63_000, content: 'Speaker 2: Should be three.', transcript_id: 'legacy' },
    ]);
    const ariso = await mountWith(detail({ hasTranscript: true }));
    await flushPromises();

    const local = await mountWith(
      detail({
        isLocal: true,
        hasTranscript: true,
        transcript:
          '---\ntitle: "t"\nparticipants: ["Speaker 1", "Speaker 2"]\n---\n\n' +
          '**Speaker 1** [00:00:00]\nFive is five bars.\n\n' +
          '**Speaker 2** [00:01:03]\nShould be three.\n\n',
      })
    );

    expect(transcriptRows(local)).toEqual([
      { ts: '0:00', content: 'Speaker 1: Five is five bars.' },
      { ts: '1:03', content: 'Speaker 2: Should be three.' },
    ]);
    expect(transcriptRows(local)).toEqual(transcriptRows(ariso));
    expect(local.find('.tab-pane .md').exists()).toBe(false);
  });

  it('falls back to markdown for a local transcript not in the speaker-block format', async () => {
    const wrapper = await mountWith(
      detail({ isLocal: true, hasTranscript: true, transcript: '# Transcript\nImported text' })
    );
    expect(wrapper.find('.transcript-line').exists()).toBe(false);
    expect(wrapper.find('.md').text()).toContain('Imported text');
  });

  it('shows the empty state for a local transcript with no speech', async () => {
    const wrapper = await mountWith(
      detail({ isLocal: true, hasTranscript: true, transcript: '---\ntitle: "t"\n---\n\n**Speaker 1** [00:00:00]\n\n' })
    );
    expect(wrapper.find('.transcript-line').exists()).toBe(false);
    expect(wrapper.find('.content-empty').text()).toBe('No transcript available.');
  });

  it('shows the empty state when an Ariso meeting has no transcript chunks', async () => {
    getMeetingTranscript.mockResolvedValue(null);
    const wrapper = await mountWith(detail({ hasTranscript: true }));
    await flushPromises();
    expect(wrapper.find('.transcript-line').exists()).toBe(false);
    expect(wrapper.find('.content-empty').text()).toBe('No transcript available.');
  });

  it('keeps the editor open and does not emit when the API fails', async () => {
    renameMeeting.mockRejectedValue(new Error('boom'));
    vi.spyOn(console, 'error').mockImplementation(() => {});
    const wrapper = await mountWith(detail());

    await wrapper.find('.head-title').trigger('click');
    const input = wrapper.find('input.head-title--input');
    await input.setValue('New title');
    await input.trigger('keydown', { key: 'Enter' });
    await flushPromises();

    expect(renameMeeting).toHaveBeenCalledOnce();
    expect(wrapper.emitted('titleUpdated')).toBeUndefined();
    expect(wrapper.find('input.head-title--input').exists()).toBe(true);
  });

  it('does not autosave an empty note before the selected note has loaded', async () => {
    vi.useFakeTimers();
    notesCanEdit.mockReturnValue(true);
    loadNote.mockResolvedValue({ content: 'Already saved', title: '' });
    getMeetingDetail.mockResolvedValue(detail({ isLocal: true }));

    const localItem: MeetingListItem = {
      ...item,
      files: { hasAudio: false, hasNote: false, hasTranscript: false },
    };
    mount(MeetingDetailView, { props: { item: localItem } });
    await flushPromises();

    await vi.advanceTimersByTimeAsync(800);
    expect(saveNote).not.toHaveBeenCalled();

    vi.useRealTimers();
  });

  it('edits the My-note title inline and autosaves it with the body', async () => {
    vi.useFakeTimers();
    notesCanEdit.mockReturnValue(true);
    loadNote.mockResolvedValue({ content: 'Body', title: 'Old note title' });
    getMeetingDetail.mockResolvedValue(detail({ isLocal: true }));

    const localItem: MeetingListItem = {
      ...item,
      files: { hasAudio: false, hasNote: false, hasTranscript: false },
    };
    const wrapper = mount(MeetingDetailView, { props: { item: localItem } });
    await flushPromises();

    expect(wrapper.find('.notes-title').text()).toBe('Old note title');
    await wrapper.find('.notes-title').trigger('click');
    const input = wrapper.find('input.notes-title--input');
    expect(input.exists()).toBe(true);
    await input.setValue('New note title');
    await vi.advanceTimersByTimeAsync(800);

    expect(saveNote).toHaveBeenCalledWith(localItem, { content: 'Body', title: 'New note title' });

    vi.useRealTimers();
  });

  it('shows the Untitled note placeholder when a loaded note has no title', async () => {
    notesCanEdit.mockReturnValue(true);
    loadNote.mockResolvedValue({ content: 'Body', title: '' });
    getMeetingDetail.mockResolvedValue(detail({ isLocal: true }));

    const localItem: MeetingListItem = {
      ...item,
      files: { hasAudio: false, hasNote: false, hasTranscript: false },
    };
    const wrapper = mount(MeetingDetailView, { props: { item: localItem } });
    await flushPromises();

    expect(wrapper.find('.notes-title').text()).toBe('Untitled note');
    expect(wrapper.find('.notes-title--placeholder').exists()).toBe(true);
  });

  it('loads My Notes when switching between meetings that keep My Notes selected', async () => {
    notesCanEdit.mockReturnValue(true);
    getMeetingDetail.mockImplementation((meeting: MeetingListItem) =>
      Promise.resolve(detail({ id: meeting.id, title: meeting.title, isLocal: true }))
    );
    loadNote.mockImplementation((meeting: MeetingListItem) =>
      Promise.resolve({ content: `note ${meeting.id}`, title: '' })
    );

    const first: MeetingListItem = {
      id: 'a',
      title: 'First',
      timestamp: '2026-06-02T10:00:00Z',
      files: { hasAudio: false, hasNote: false, hasTranscript: false },
    };
    const second: MeetingListItem = {
      id: 'b',
      title: 'Second',
      timestamp: '2026-06-02T11:00:00Z',
      files: { hasAudio: false, hasNote: false, hasTranscript: false },
    };

    const wrapper = mount(MeetingDetailView, { props: { item: first } });
    await flushPromises();
    expect(loadNote).toHaveBeenCalledWith(first);

    await wrapper.setProps({ item: second });
    await flushPromises();

    expect(loadNote).toHaveBeenCalledWith(second);
  });

  it('flushes a pending My Notes draft before reloading the detail pane', async () => {
    notesCanEdit.mockReturnValue(true);
    getMeetingDetail.mockImplementation((meeting: MeetingListItem) =>
      Promise.resolve(detail({ id: meeting.id, title: meeting.title, isLocal: true }))
    );
    loadNote.mockResolvedValue({ content: '', title: '' });

    const first: MeetingListItem = {
      id: 'a',
      title: 'First',
      timestamp: '2026-06-02T10:00:00Z',
      files: { hasAudio: false, hasNote: false, hasTranscript: false },
    };
    const second: MeetingListItem = {
      id: 'b',
      title: 'Second',
      timestamp: '2026-06-02T11:00:00Z',
      files: { hasAudio: false, hasNote: false, hasTranscript: false },
    };

    const wrapper = mount(MeetingDetailView, { props: { item: first } });
    await flushPromises();

    wrapper.findComponent(MeetingNotesEditor).vm.$emit('update:modelValue', 'draft from call');
    await flushPromises();
    expect(saveNote).not.toHaveBeenCalled();

    await wrapper.setProps({ item: second });
    await flushPromises();

    expect(saveNote).toHaveBeenCalledWith(first, { content: 'draft from call', title: '' });
    expect(loadNote).toHaveBeenCalledWith(second);
  });

  it('ignores stale note save completions after switching meetings', async () => {
    notesCanEdit.mockReturnValue(true);
    getMeetingDetail.mockImplementation((meeting: MeetingListItem) =>
      Promise.resolve(detail({ id: meeting.id, title: meeting.title, isLocal: true }))
    );
    loadNote.mockImplementation((meeting: MeetingListItem) =>
      Promise.resolve({ content: `note ${meeting.id}`, title: '' })
    );

    let resolveFirstSave: (() => void) | null = null;
    saveNote.mockImplementationOnce(
      () =>
        new Promise<void>((resolve) => {
          resolveFirstSave = resolve;
        })
    );

    const first: MeetingListItem = {
      id: 'a',
      title: 'First',
      timestamp: '2026-06-02T10:00:00Z',
      files: { hasAudio: false, hasNote: false, hasTranscript: false },
    };
    const second: MeetingListItem = {
      id: 'b',
      title: 'Second',
      timestamp: '2026-06-02T11:00:00Z',
      files: { hasAudio: false, hasNote: false, hasTranscript: false },
    };

    const wrapper = mount(MeetingDetailView, { props: { item: first } });
    await flushPromises();

    const save = (wrapper.vm as unknown as { saveNotesNow: () => Promise<void> }).saveNotesNow();
    await wrapper.setProps({ item: second });
    await flushPromises();

    resolveFirstSave?.();
    await save;
    await flushPromises();

    expect(saveNote).toHaveBeenCalledWith(first, { content: 'note a', title: '' });
    expect(wrapper.text()).toContain('Second');
    expect(wrapper.text()).not.toContain('First');
  });

  it('shows the Share button for an Ariso host and opens the popover', async () => {
    getMeetingDetail.mockResolvedValue(
      detail({ isLocal: false, participants: [{ role: 'host', self: true }] })
    );
    const wrapper = mount(MeetingDetailView, {
      props: { item },
      global: { stubs: { ShareMeetingPopover: true } },
    });
    await flushPromises();

    expect(wrapper.find('.btn-share').exists()).toBe(true);
    expect(wrapper.findComponent({ name: 'ShareMeetingPopover' }).exists()).toBe(false);

    await wrapper.find('.btn-share').trigger('click');
    await flushPromises();

    expect(wrapper.findComponent({ name: 'ShareMeetingPopover' }).exists()).toBe(true);
  });

  it('shows the Share button for local recordings and shares natively', async () => {
    loadNote.mockResolvedValue({ content: '', title: '' });
    getMeetingDetail.mockResolvedValue(detail({ isLocal: true, note: 'AI body' }));
    const wrapper = mount(MeetingDetailView, { props: { item } });
    await flushPromises();

    expect(wrapper.find('.btn-share').exists()).toBe(true);

    await wrapper.find('.btn-share').trigger('click');
    await flushPromises();

    expect(shareTextNative).toHaveBeenCalled();
  });

  it('hides local Share when the platform has no native share integration', async () => {
    loadPlatformCapabilities.mockResolvedValue({
      os: 'windows',
      localBackend: { supported: true, engine: 'cpp-sidecar' },
      systemAudio: { supported: false, settingsUrl: 'ms-settings:sound' },
      autoRecord: { supported: false },
      nativeShare: { supported: false },
      notificationSettingsUrl: 'ms-settings:notifications',
      microphoneSettingsUrl: 'ms-settings:privacy-microphone',
    });
    getMeetingDetail.mockResolvedValue(detail({ isLocal: true }));

    const wrapper = mount(MeetingDetailView, { props: { item } });
    await flushPromises();

    expect(wrapper.find('.btn-share').exists()).toBe(false);
    expect(shareTextNative).not.toHaveBeenCalled();
  });

  it('hides the Share button for an Ariso non-participant', async () => {
    getMeetingDetail.mockResolvedValue(
      detail({ isLocal: false, participants: [{ role: 'host', self: false }] })
    );
    const wrapper = mount(MeetingDetailView, { props: { item } });
    await flushPromises();

    expect(wrapper.find('.btn-share').exists()).toBe(false);
  });
});

describe('MeetingDetailView attendees dropdown', () => {
  const withParticipants = () =>
    detail({
      participants: [
        { name: 'Ada Lovelace', email: 'ada@example.com', role: 'host', self: true },
        { name: 'Alan Turing', email: 'alan@example.com', role: 'attendee' },
        { name: 'Grace Hopper', email: 'grace@example.com', role: 'attendee' },
        { name: 'Katherine Johnson', email: 'katherine@example.com', role: 'attendee' },
        { name: 'Edsger Dijkstra', email: 'edsger@example.com', role: 'attendee' },
      ],
    });

  it('opens a dropdown listing every attendee when the avatars are clicked', async () => {
    const wrapper = await mountWith(withParticipants());

    // Collapsed: no dropdown yet, and attendees past the visible avatars
    // (here the 5th, behind the "+1" chip) aren't shown by name anywhere.
    expect(wrapper.find('.attendees-menu').exists()).toBe(false);
    expect(wrapper.text()).not.toContain('Edsger Dijkstra');

    await wrapper.find('.attendees-trigger').trigger('click');

    const menu = wrapper.find('.attendees-menu');
    expect(menu.exists()).toBe(true);
    // Every attendee is listed — including the one hidden behind "+1".
    expect(menu.findAll('.attendee-row')).toHaveLength(5);
    expect(menu.text()).toContain('Ada Lovelace');
    expect(menu.text()).toContain('Edsger Dijkstra');
    expect(menu.text()).toContain('ada@example.com');
    expect(menu.text()).toContain('host');
    // The current user is marked.
    expect(menu.text()).toContain('(me)');
  });

  it('closes the dropdown when the overlay is clicked', async () => {
    const wrapper = await mountWith(withParticipants());

    await wrapper.find('.attendees-trigger').trigger('click');
    expect(wrapper.find('.attendees-menu').exists()).toBe(true);

    await wrapper.find('.attendees-overlay').trigger('click');
    expect(wrapper.find('.attendees-menu').exists()).toBe(false);
  });

  it('closes the dropdown when Escape is pressed', async () => {
    const wrapper = await mountWith(withParticipants());

    await wrapper.find('.attendees-trigger').trigger('click');
    expect(wrapper.find('.attendees-menu').exists()).toBe(true);

    window.dispatchEvent(new KeyboardEvent('keydown', { key: 'Escape' }));
    await wrapper.vm.$nextTick();
    expect(wrapper.find('.attendees-menu').exists()).toBe(false);
  });

  it('ignores Escape while the dropdown is closed', async () => {
    const wrapper = await mountWith(withParticipants());
    expect(wrapper.find('.attendees-menu').exists()).toBe(false);

    // No listener is registered while closed, so this is a no-op (and must
    // not throw).
    window.dispatchEvent(new KeyboardEvent('keydown', { key: 'Escape' }));
    await wrapper.vm.$nextTick();
    expect(wrapper.find('.attendees-menu').exists()).toBe(false);
  });
});

describe('MeetingDetailView audio player', () => {
  beforeEach(() => {
    URL.createObjectURL = vi.fn(() => 'blob:test');
    URL.revokeObjectURL = vi.fn();
    vi.spyOn(HTMLMediaElement.prototype, 'play').mockResolvedValue(undefined);
  });

  it('shows the audio player in the Transcript tab for an Ariso meeting', async () => {
    // Transcript is the only content, so it is the active tab on mount.
    const wrapper = await mountWith(detail({ hasTranscript: true }));
    expect(wrapper.find('.tab-audio .play-btn').exists()).toBe(true);
  });

  it('renders the audio player only once the Transcript tab is opened', async () => {
    // Digest makes AI Notes the default tab; the player lives behind Transcript.
    const wrapper = await mountWith(detail({ digest: 'A quick digest', hasTranscript: true }));
    expect(wrapper.find('.tab-audio').exists()).toBe(false);

    const transcriptTab = wrapper.findAll('.seg-btn').find((b) => b.text() === 'Transcript');
    await transcriptTab!.trigger('click');
    await flushPromises();

    expect(wrapper.find('.tab-audio .play-btn').exists()).toBe(true);
  });

  it('shows the audio player for a local recording in the Transcript tab, like Ariso', async () => {
    getMeetingAudio.mockResolvedValue(new ArrayBuffer(4));
    const wrapper = await mountWith(detail({ isLocal: true, note: 'hi', hasTranscript: true }));
    const transcriptTab = wrapper.findAll('.seg-btn').find((b) => b.text() === 'Transcript');
    await transcriptTab!.trigger('click');
    await flushPromises();
    expect(wrapper.find('.tab-audio .play-btn').exists()).toBe(true);

    // Play routes through the same backend.getMeetingAudio path as Ariso (local
    // reads read_recording_audio off disk).
    await wrapper.find('.tab-audio .play-btn').trigger('click');
    await flushPromises();
    expect(getMeetingAudio).toHaveBeenCalledWith(item);
    expect(wrapper.find('.tab-audio audio').exists()).toBe(true);
  });

  it('clicking Play fetches audio through the backend that loaded the detail', async () => {
    getMeetingAudio.mockResolvedValue(new ArrayBuffer(4));
    const wrapper = await mountWith(detail({ hasTranscript: true }));
    await wrapper.find('.tab-audio .play-btn').trigger('click');
    await flushPromises();
    expect(getMeetingAudio).toHaveBeenCalledWith(item);
    expect(wrapper.find('.tab-audio audio').exists()).toBe(true);
  });

  it('shows No audio when the meeting has no recording', async () => {
    getMeetingAudio.mockResolvedValue(null);
    const wrapper = await mountWith(detail({ hasTranscript: true }));
    await wrapper.find('.tab-audio .play-btn').trigger('click');
    await flushPromises();
    expect(wrapper.find('.tab-audio .play-btn').text()).toContain('No audio');
  });

  it('renders one player per clip and filters transcript to the active clip', async () => {
    getMeetingTranscript.mockResolvedValue([
      { chunk_index: 0, start_ms: 0, content: 'from clip one', transcript_id: 'c1' },
      { chunk_index: 1, start_ms: 0, content: 'from clip two', transcript_id: 'c2' },
    ]);
    const wrapper = await mountWith(
      detail({
        hasTranscript: true,
        audioClips: [
          { transcript_id: 'c1', duration_ms: 60000, created_at: 't1', legacy: false },
          { transcript_id: 'c2', duration_ms: 30000, created_at: 't2', legacy: false },
        ],
      })
    );
    await flushPromises();

    expect(wrapper.findAllComponents(RecordingAudioPlayer)).toHaveLength(2);
    // Active defaults to the first clip -> only its chunk shows.
    expect(wrapper.text()).toContain('from clip one');
    expect(wrapper.text()).not.toContain('from clip two');
  });

  it('switches the displayed transcript when a different clip row is clicked', async () => {
    getMeetingTranscript.mockResolvedValue([
      { chunk_index: 0, start_ms: 0, content: 'from clip one', transcript_id: 'c1' },
      { chunk_index: 1, start_ms: 0, content: 'from clip two', transcript_id: 'c2' },
    ]);
    const wrapper = await mountWith(
      detail({
        hasTranscript: true,
        audioClips: [
          { transcript_id: 'c1', duration_ms: 60000, created_at: 't1', legacy: false },
          { transcript_id: 'c2', duration_ms: 30000, created_at: 't2', legacy: false },
        ],
      })
    );
    await flushPromises();

    const rows = wrapper.findAll('.clip-row');
    expect(rows).toHaveLength(2);
    expect(rows[0].classes()).toContain('clip-row--active');

    await rows[1].trigger('click');
    await flushPromises();

    expect(rows[1].classes()).toContain('clip-row--active');
    expect(wrapper.text()).toContain('from clip two');
    expect(wrapper.text()).not.toContain('from clip one');
  });

  it('activates a clip row on Space and reflects the selection via aria-pressed', async () => {
    getMeetingTranscript.mockResolvedValue([
      { chunk_index: 0, start_ms: 0, content: 'from clip one', transcript_id: 'c1' },
      { chunk_index: 1, start_ms: 0, content: 'from clip two', transcript_id: 'c2' },
    ]);
    const wrapper = await mountWith(
      detail({
        hasTranscript: true,
        audioClips: [
          { transcript_id: 'c1', duration_ms: 60000, created_at: 't1', legacy: false },
          { transcript_id: 'c2', duration_ms: 30000, created_at: 't2', legacy: false },
        ],
      })
    );
    await flushPromises();

    const rows = wrapper.findAll('.clip-row');
    // Default: first clip active, and aria-pressed mirrors the active row.
    expect(rows[0].attributes('aria-pressed')).toBe('true');
    expect(rows[1].attributes('aria-pressed')).toBe('false');

    // role="button" must activate on Space, not just Enter/click.
    await rows[1].trigger('keydown', { key: ' ' });
    await flushPromises();

    expect(rows[1].classes()).toContain('clip-row--active');
    expect(rows[1].attributes('aria-pressed')).toBe('true');
    expect(rows[0].attributes('aria-pressed')).toBe('false');
    expect(wrapper.text()).toContain('from clip two');
    expect(wrapper.text()).not.toContain('from clip one');
  });

  it("fetches a clip's audio via its transcript id when Play is clicked", async () => {
    getMeetingAudio.mockResolvedValue(new ArrayBuffer(4));
    const wrapper = await mountWith(
      detail({
        hasTranscript: true,
        audioClips: [
          { transcript_id: 'c1', duration_ms: 60000, created_at: 't1', legacy: false },
          { transcript_id: 'c2', duration_ms: 30000, created_at: 't2', legacy: false },
        ],
      })
    );
    await flushPromises();

    const rows = wrapper.findAll('.clip-row');
    await rows[1].find('.play-btn').trigger('click');
    await flushPromises();

    expect(getMeetingAudio).toHaveBeenCalledWith(item, 'c2');
  });

  it('keeps the single-player fallback and whole-meeting audio for a legacy single clip', async () => {
    getMeetingAudio.mockResolvedValue(new ArrayBuffer(4));
    const wrapper = await mountWith(
      detail({
        hasTranscript: true,
        audioClips: [{ transcript_id: 'legacy', duration_ms: null, created_at: 't0', legacy: true }],
      })
    );
    await flushPromises();

    expect(wrapper.find('.clip-row').exists()).toBe(false);
    expect(wrapper.findAllComponents(RecordingAudioPlayer)).toHaveLength(1);

    await wrapper.find('.tab-audio .play-btn').trigger('click');
    await flushPromises();

    expect(getMeetingAudio).toHaveBeenCalledWith(item);
  });
});

describe('MeetingDetailView AI Assessment tab', () => {
  const tabByLabel = (wrapper: ReturnType<typeof mount>, label: string) =>
    wrapper.findAll('.seg-btn').find((b) => b.text() === label);

  it('shows an "AI Assessment" tab last when the meeting has a score', async () => {
    const wrapper = await mountWith(
      detail({ digest: 'A quick digest', score: 5, rationale: 'Great focus', recommendation: 'Keep it up' })
    );

    const labels = wrapper.findAll('.seg-btn').map((b) => b.text());
    expect(labels).toContain('AI Assessment');
    expect(labels[labels.length - 1]).toBe('AI Assessment');
  });

  it('renders the assessment in its own tab, not in AI Notes', async () => {
    const wrapper = await mountWith(
      detail({ digest: 'A quick digest', score: 4, rationale: 'Solid', recommendation: 'Tighten the agenda' })
    );

    // Defaults to AI Notes (digest present); the assessment lives behind its own tab.
    expect(tabByLabel(wrapper, 'AI Notes')!.classes()).toContain('seg-btn--active');
    expect(tabByLabel(wrapper, 'AI Assessment')!.classes()).not.toContain('seg-btn--active');

    await tabByLabel(wrapper, 'AI Assessment')!.trigger('click');
    await flushPromises();

    const circle = wrapper.find('.score-circle');
    expect(circle.isVisible()).toBe(true);
    expect(circle.text()).toBe('4');
    expect(wrapper.text()).toContain('Tighten the agenda');
  });

  it('shows the tab for a coaching-only assessment (no score)', async () => {
    const wrapper = await mountWith(
      detail({ digest: 'A quick digest', coaching: { strengths: ['Clear ask'] } })
    );
    expect(tabByLabel(wrapper, 'AI Assessment')).toBeTruthy();
  });

  it('hides the tab when the meeting has no score or coaching', async () => {
    const wrapper = await mountWith(detail({ digest: 'A quick digest' }));
    expect(tabByLabel(wrapper, 'AI Assessment')).toBeUndefined();
  });

  it('opens the assessment tab by default when it is the only content', async () => {
    const wrapper = await mountWith(detail({ score: 3, rationale: 'Mixed' }));
    expect(wrapper.find('.score-circle').isVisible()).toBe(true);
    expect(wrapper.find('.score-circle').text()).toBe('3');
  });
});

describe('MeetingDetailView local generation progress', () => {
  const localItem: MeetingListItem = {
    id: '7',
    title: 'Rec',
    timestamp: '2026-06-02T10:00:00Z',
    files: { hasAudio: true, hasNote: false, hasTranscript: false },
  };

  async function mountLocal(d: MeetingDetail) {
    getMeetingDetail.mockResolvedValue(d);
    const wrapper = mount(MeetingDetailView, { props: { item: localItem } });
    await flushPromises();
    return wrapper;
  }

  it('shows AI Notes + Transcript buttons (disabled) while transcribing, with a "Generating Transcript" chip', async () => {
    recordingStatus.mockResolvedValue({
      status: 'transcribing', hasTranscript: false, hasNote: false, notesStatus: 'pending',
    });
    const wrapper = await mountLocal(detail({ isLocal: true }));

    const labels = wrapper.findAll('.seg-btn').map((b) => b.text());
    expect(labels).toContain('AI Notes');
    expect(labels).toContain('Transcript');

    const aiNotes = wrapper.findAll('.seg-btn').find((b) => b.text() === 'AI Notes')!;
    const transcript = wrapper.findAll('.seg-btn').find((b) => b.text() === 'Transcript')!;
    expect(aiNotes.attributes('disabled')).toBeDefined();
    expect(transcript.attributes('disabled')).toBeDefined();

    expect(wrapper.find('.tab-status-label').text()).toBe('Generating Transcript');
    expect(wrapper.find('.tab-status .spinner').exists()).toBe(true);
    expect(wrapper.find('.tab-retry').exists()).toBe(false);
  });

  it('shows a pending-models chip with no Retry while capture finished but STT is not ready', async () => {
    recordingStatus.mockResolvedValue({
      status: 'pending-models', hasTranscript: false, hasNote: false, notesStatus: 'pending',
    });
    const wrapper = await mountLocal(detail({ isLocal: true }));

    expect(wrapper.find('.tab-status-label').text()).toBe(
      'Waiting for on-device models to finish downloading…'
    );
    expect(wrapper.find('.tab-status .spinner').exists()).toBe(true);
    expect(wrapper.find('.tab-retry').exists()).toBe(false);
  });

  it('shows a notes-pending-model chip with no Retry once the transcript exists', async () => {
    recordingStatus.mockResolvedValue({
      status: 'done', hasTranscript: true, hasNote: false, notesStatus: 'pending-model',
    });
    const wrapper = await mountLocal(detail({ isLocal: true, hasTranscript: true }));

    expect(wrapper.find('.tab-status-label').text()).toBe(
      'Waiting for the notes model to finish downloading…'
    );
    expect(wrapper.find('.tab-status .spinner').exists()).toBe(true);
    expect(wrapper.find('.tab-retry').exists()).toBe(false);
  });

  it('shows "Generating AI Notes" with the Transcript tab enabled once the transcript is ready', async () => {
    recordingStatus.mockResolvedValue({
      status: 'done', hasTranscript: true, hasNote: false, notesStatus: 'pending',
    });
    readRecordingFile.mockResolvedValue('# Transcript\nhi');
    const wrapper = await mountLocal(detail({ isLocal: true }));
    await flushPromises();

    const transcript = wrapper.findAll('.seg-btn').find((b) => b.text() === 'Transcript')!;
    expect(transcript.attributes('disabled')).toBeUndefined();
    const aiNotes = wrapper.findAll('.seg-btn').find((b) => b.text() === 'AI Notes')!;
    expect(aiNotes.attributes('disabled')).toBeDefined();
    expect(wrapper.find('.tab-status-label').text()).toBe('Generating AI Notes');
  });

  it('shows a Retry button on AI-notes failure and calls retryNotes', async () => {
    recordingStatus.mockResolvedValue({
      status: 'done', hasTranscript: true, hasNote: false, notesStatus: 'failed',
    });
    const wrapper = await mountLocal(detail({ isLocal: true, hasTranscript: true }));
    await flushPromises();

    expect(wrapper.find('.tab-status-label').text()).toBe('AI Notes failed');
    const retry = wrapper.find('.tab-retry');
    expect(retry.exists()).toBe(true);

    await retry.trigger('click');
    await flushPromises();
    expect(retryNotes).toHaveBeenCalledWith('7');
  });

  it('names an empty transcript instead of blaming notes, with no Retry', async () => {
    recordingStatus.mockResolvedValue({
      status: 'done', hasTranscript: true, hasNote: false, notesStatus: 'empty-transcript',
    });
    const wrapper = await mountLocal(detail({ isLocal: true, hasTranscript: true }));
    await flushPromises();

    expect(wrapper.find('.tab-status-label').text()).toBe('Empty transcript');
    // Nothing was said — regenerating cannot produce notes, so offering a retry
    // would promise a fix that does not exist.
    expect(wrapper.find('.tab-retry').exists()).toBe(false);
  });

  it('shows a Retry button on transcript failure and calls retryTranscription', async () => {
    recordingStatus.mockResolvedValue({
      status: 'failed', hasTranscript: false, hasNote: false, notesStatus: 'pending',
    });
    const wrapper = await mountLocal(detail({ isLocal: true }));
    await flushPromises();

    // On the Transcript tab the pane states the failure; the chip keeps only Retry.
    expect(wrapper.find('.seg-btn--active').text()).toBe('Transcript');
    expect(wrapper.find('.tab-status-label').exists()).toBe(false);
    await wrapper.find('.tab-retry').trigger('click');
    await flushPromises();
    expect(retryTranscription).toHaveBeenCalledWith('7');
  });

  // The reason and the recording's audio live in the Transcript tab, so a
  // failed transcript must leave that tab reachable.
  it('opens a failed recording on an enabled Transcript tab with the reason and audio', async () => {
    recordingStatus.mockResolvedValue({
      status: 'failed', hasTranscript: false, hasNote: false, notesStatus: 'pending',
      error: 'speech model failed to load',
    });
    getMeetingDetail.mockResolvedValue(detail({ isLocal: true }));
    const wrapper = mount(MeetingDetailView, {
      props: { item: { ...localItem, status: 'failed' } },
    });
    await flushPromises();

    const tab = wrapper.findAll('.seg-btn').find((b) => b.text() === 'Transcript')!;
    expect(tab.attributes('disabled')).toBeUndefined();
    expect(tab.classes()).toContain('seg-btn--active');
    expect(wrapper.find('.transcript-failure').attributes('role')).toBe('alert');
    expect(wrapper.find('.transcript-failure-detail').text()).toBe('speech model failed to load');
    expect(wrapper.find('.tab-audio').exists()).toBe(true);
  });

  it('moves off a disabled tab to the Transcript tab when the recording fails while open', async () => {
    recordingStatus.mockResolvedValue({
      status: 'transcribing', hasTranscript: false, hasNote: false, notesStatus: 'pending',
    });
    const wrapper = await mountLocalFaked(detail({ isLocal: true }));
    // Nothing to show yet: the default AI Notes tab is selected but disabled.
    expect(wrapper.find('.seg-btn--active').text()).toBe('AI Notes');

    recordingStatus.mockResolvedValue({
      status: 'failed', hasTranscript: false, hasNote: false, notesStatus: 'pending',
      error: 'speech model failed to load',
    });
    await vi.advanceTimersByTimeAsync(2500);

    expect(wrapper.find('.seg-btn--active').text()).toBe('Transcript');
    expect(wrapper.find('.transcript-failure-detail').text()).toBe('speech model failed to load');
    vi.useRealTimers();
  });

  it('hides the chip and enables both tabs once notes are ready', async () => {
    recordingStatus.mockResolvedValue({
      status: 'done', hasTranscript: true, hasNote: true, notesStatus: 'ready',
    });
    readRecordingFile.mockResolvedValue('AI body');
    const wrapper = await mountLocal(detail({ isLocal: true, note: 'AI body', hasTranscript: true }));
    await flushPromises();

    expect(wrapper.find('.tab-status').exists()).toBe(false);
    const aiNotes = wrapper.findAll('.seg-btn').find((b) => b.text() === 'AI Notes')!;
    expect(aiNotes.attributes('disabled')).toBeUndefined();
  });

  it('shows a Regenerate notes button when local AI Notes are ready and clicking it calls retryNotes', async () => {
    recordingStatus.mockResolvedValue({
      status: 'done', hasTranscript: true, hasNote: true, notesStatus: 'ready',
    });
    readRecordingFile.mockResolvedValue('AI body');
    const wrapper = await mountLocal(detail({ isLocal: true, note: 'AI body', hasTranscript: true }));
    await flushPromises();

    // AI Notes is the default active tab (note present), so the button shows.
    const regen = wrapper.find('.tab-regen');
    expect(regen.exists()).toBe(true);
    expect(regen.text()).toContain('Regenerate notes');

    await regen.trigger('click');
    await flushPromises();
    expect(retryNotes).toHaveBeenCalledWith('7');
  });

  it('does not show the Regenerate notes button when no AI note exists yet', async () => {
    recordingStatus.mockResolvedValue({
      status: 'done', hasTranscript: true, hasNote: false, notesStatus: 'pending',
    });
    const wrapper = await mountLocal(detail({ isLocal: true, hasTranscript: true }));
    await flushPromises();
    expect(wrapper.find('.tab-regen').exists()).toBe(false);
  });

  it('does not show the Regenerate notes button for an Ariso meeting', async () => {
    const wrapper = await mountLocal(detail({ isLocal: false, digest: 'A digest' }));
    await flushPromises();
    expect(wrapper.find('.tab-regen').exists()).toBe(false);
  });

  it('hides the Regenerate notes button while the recording is still capturing, even with a note present', async () => {
    // Guards a latent trap once preview notes land mid-recording: clicking
    // Regenerate while `status === 'recording'` would delete the vault note
    // and set `notes_in_progress` while checkpoints keep rewriting
    // transcript.md underneath it, leaving "Generating AI Notes" stuck
    // forever. See issue #123.
    recordingStatus.mockResolvedValue({
      status: 'recording', hasTranscript: true, hasNote: true, notesStatus: 'ready',
    });
    readRecordingFile.mockResolvedValue('AI body');
    const wrapper = await mountLocal(detail({ isLocal: true, note: 'AI body', hasTranscript: true }));
    await flushPromises();
    expect(wrapper.find('.tab-regen').exists()).toBe(false);
  });

  it('hides the Regenerate notes button while notes are regenerating, showing the chip instead', async () => {
    recordingStatus.mockResolvedValue({
      status: 'done', hasTranscript: true, hasNote: false, notesStatus: 'pending',
    });
    const wrapper = await mountLocal(detail({ isLocal: true, note: 'Old body', hasTranscript: true }));
    await flushPromises();
    // A note exists (old body) but notes are generating -> chip owns the row.
    expect(wrapper.find('.tab-status-label').text()).toBe('Generating AI Notes');
    expect(wrapper.find('.tab-regen').exists()).toBe(false);
  });

  // The Library row reads the pipeline state from the list payload, which only
  // refreshes on a reload — this panel owns the live poll, so it has to say when
  // the recording settles.
  // The poll is on a 2s timer, so these mount under fake timers rather than
  // starting them mid-flight — a timer scheduled for real never fires once the
  // fakes take over.
  async function mountLocalFaked(d: MeetingDetail) {
    vi.useFakeTimers();
    getMeetingDetail.mockResolvedValue(d);
    const wrapper = mount(MeetingDetailView, { props: { item: localItem } });
    await vi.advanceTimersByTimeAsync(0);
    return wrapper;
  }

  it('tells the parent when a local recording finishes generating', async () => {
    recordingStatus.mockResolvedValue({
      status: 'transcribing', hasTranscript: false, hasNote: false, notesStatus: 'pending',
    });
    const wrapper = await mountLocalFaked(detail({ isLocal: true }));
    expect(wrapper.emitted('contentReady')).toBeUndefined();

    recordingStatus.mockResolvedValue({
      status: 'done', hasTranscript: true, hasNote: true, notesStatus: 'ready',
    });
    await vi.advanceTimersByTimeAsync(2000);

    expect(wrapper.emitted('contentReady')).toEqual([[{ id: '7' }]]);
  });

  it('also reports a terminal failure, so the row stops claiming to be processing', async () => {
    recordingStatus.mockResolvedValue({
      status: 'transcribing', hasTranscript: false, hasNote: false, notesStatus: 'pending',
    });
    const wrapper = await mountLocalFaked(detail({ isLocal: true }));

    recordingStatus.mockResolvedValue({
      status: 'failed', hasTranscript: false, hasNote: false, notesStatus: 'pending',
    });
    await vi.advanceTimersByTimeAsync(2000);

    expect(wrapper.emitted('contentReady')).toEqual([[{ id: '7' }]]);
  });

  describe('live draft', () => {
    const saved = '**Speaker 1** [00:00:01]\n\nSaved words.\n';
    const draft = (over = {}) => ({
      session: 1, status: 'listening', appended: false,
      segments: [{ startMs: 5000, text: 'Live words.' }],
      partial: { startMs: 9000, text: 'and more' }, ...over,
    });
    const status = (s: string) => recordingStatus.mockResolvedValue({
      status: s, hasTranscript: false, hasNote: false, notesStatus: 'pending',
    });
    afterEach(() => liveTranscriptRead.mockReset());

    async function openTranscript(d: MeetingDetail) {
      const wrapper = await mountLocal(d);
      await flushPromises();
      const tab = wrapper.findAll('.seg-btn').find((b) => b.text() === 'Transcript')!;
      expect(tab.attributes('disabled')).toBeUndefined();
      await tab.trigger('click');
      return wrapper;
    }

    it('opens the Transcript tab before anything is saved, marking unfinished speech', async () => {
      status('recording');
      liveTranscriptRead.mockResolvedValue(draft());
      const wrapper = await openTranscript(detail({ isLocal: true }));
      expect(wrapper.findAll('.live-transcript .transcript-content').map((e) => e.text()))
        .toEqual(['Live words.', 'and more']);
      expect(wrapper.find('.transcript-content--partial').text()).toBe('and more');
      expect(wrapper.text()).not.toContain('No transcript available.');
    });

    it('keeps the Transcript tab open while recording when there is no live draft', async () => {
      status('recording');
      liveTranscriptRead.mockResolvedValue(null);
      const wrapper = await openTranscript(detail({ isLocal: true }));
      expect(wrapper.find('.live-transcript').exists()).toBe(false);
      expect(wrapper.text()).toContain('No live transcript yet.');
      expect(wrapper.text()).not.toContain('No transcript available.');
    });

    describe('translation', () => {
      beforeEach(() => {
        isTranslationEnabled.mockResolvedValue(true);
        translateTranscript.mockImplementation(async (t: string, texts: string[]) => ({
          texts: texts.map((x) => `${t}:${x}`), needsDownload: [],
        }));
      });
      afterEach(() => {
        isTranslationEnabled.mockResolvedValue(false);
        translateTranscript.mockReset();
      });

      it('has no language menu while switched off', async () => {
        isTranslationEnabled.mockResolvedValue(false);
        status('done');
        const wrapper = await openTranscript(
          detail({ isLocal: true, hasTranscript: true, transcript: saved }));
        expect(wrapper.find('.translate-select').exists()).toBe(false);
      });

      it('shows a saved line, without its speaker label, in the chosen language', async () => {
        status('done');
        const wrapper = await openTranscript(
          detail({ isLocal: true, hasTranscript: true, transcript: saved, note: '## Note' }));
        expect(wrapper.find('.transcript-translation').exists()).toBe(false);
        await wrapper.find('.card-tabs .translate-select').setValue('es');
        await flushPromises();
        // Beside the words, not under the speaker label.
        expect(wrapper.find('.transcript--translated .transcript-words .transcript-translation').text())
          .toBe('es:Saved words.');
        expect(wrapper.text()).toContain('Speaker 1: Saved words.');
        expect(wrapper.find('.transcript-original').text()).toBe('Saved words.');

        // The menu belongs to the Transcript tab alone.
        await wrapper.findAll('.seg-btn').find((b) => b.text() === 'AI Notes')!.trigger('click');
        expect(wrapper.find('.translate-select').exists()).toBe(false);
      });

      it('translates finished live lines but not the one still being spoken', async () => {
        status('recording');
        liveTranscriptRead.mockResolvedValue(draft());
        const wrapper = await openTranscript(detail({ isLocal: true }));
        await wrapper.find('.translate-select').setValue('es');
        await flushPromises();
        expect(translateTranscript.mock.calls.map((c) => c[1])).toEqual([['Live words.']]);
        expect(wrapper.findAll('.transcript-translation').map((e) => e.text()))
          .toEqual(['es:Live words.']);
        // Only a line that has a translation steps back behind it.
        expect(wrapper.findAll('.transcript-original').map((e) => e.text()))
          .toEqual(['Live words.']);
      });
    });

    it('stands in for the checkpointed preview of the same recording', async () => {
      status('recording');
      liveTranscriptRead.mockResolvedValue(draft());
      const wrapper = await openTranscript(
        detail({ isLocal: true, hasTranscript: true, transcript: saved }));
      expect(wrapper.text()).toContain('Live words.');
      expect(wrapper.text()).not.toContain('Saved words.');
    });

    it('follows the saved transcript when continuing a recording', async () => {
      status('done');
      liveTranscriptRead.mockResolvedValue(draft({ appended: true }));
      const wrapper = await openTranscript(
        detail({ isLocal: true, hasTranscript: true, transcript: saved }));
      expect(wrapper.text()).toMatch(/Saved words\.[^]*Live words\./);
    });

    it('stays up during the full pass, then gives way to its result', async () => {
      liveTranscriptRead.mockResolvedValue(draft({ status: 'ended', partial: null }));
      status('transcribing');
      const during = await openTranscript(detail({ isLocal: true }));
      expect(during.text()).toContain('Live words.');

      status('done');
      const after = await openTranscript(
        detail({ isLocal: true, hasTranscript: true, transcript: saved }));
      expect(after.text()).toContain('Saved words.');
      expect(after.text()).not.toContain('Live words.');
    });
  });

  it('re-reads the transcript and note when a checkpoint lands, without reloading the pane', async () => {
    recordingStatus.mockResolvedValue({
      status: 'recording', hasTranscript: true, hasNote: true,
      notesStatus: 'ready', previewCheckpoints: 1, notesWritten: null,
    });
    readRecordingFile.mockResolvedValue('AI body');
    const wrapper = await mountLocalFaked(
      detail({ isLocal: true, note: 'AI body', hasTranscript: true }),
    );
    readRecordingFile.mockClear();
    getMeetingDetail.mockClear();

    // The next poll sees a second checkpoint.
    recordingStatus.mockResolvedValue({
      status: 'recording', hasTranscript: true, hasNote: true,
      notesStatus: 'ready', previewCheckpoints: 2, notesWritten: null,
    });
    await vi.advanceTimersByTimeAsync(2000);

    expect(readRecordingFile.mock.calls.map(([, kind]) => kind).sort()).toEqual([
      'note',
      'transcript',
    ]);
    // Deliberately NOT a full reload: that refetches the list and reloads the
    // pane, which would disrupt the My Note editor mid-meeting.
    expect(getMeetingDetail).not.toHaveBeenCalled();
    expect(wrapper.emitted('contentReady')).toBeUndefined();
  });

  it('does not re-read when nothing changed between polls', async () => {
    recordingStatus.mockResolvedValue({
      status: 'recording', hasTranscript: true, hasNote: true,
      notesStatus: 'ready', previewCheckpoints: 2, notesWritten: null,
    });
    readRecordingFile.mockResolvedValue('AI body');
    await mountLocalFaked(detail({ isLocal: true, note: 'AI body', hasTranscript: true }));
    readRecordingFile.mockClear();

    await vi.advanceTimersByTimeAsync(2000);

    expect(readRecordingFile).not.toHaveBeenCalled();
  });

  it('disables AI-notes task checkboxes while the recording is still capturing', async () => {
    recordingStatus.mockResolvedValue({
      status: 'recording', hasTranscript: true, hasNote: true,
      notesStatus: 'ready', previewCheckpoints: 1, notesWritten: null,
    });
    // The pre-existing hasNote watcher reloads the note the moment it first
    // reports true (matching the local-note pattern elsewhere in this file);
    // give it the same body the fixture already carries.
    readRecordingFile.mockResolvedValue('- [ ] Follow up with Sam');
    const wrapper = await mountLocal(
      detail({ isLocal: true, note: '- [ ] Follow up with Sam', hasTranscript: true }),
    );
    await flushPromises();

    const box = wrapper.find('.tab-pane input[type="checkbox"]');
    expect(box.exists()).toBe(true);
    expect(box.attributes('disabled')).toBeDefined();
    expect(wrapper.find('.tab-pane .md').attributes('title')).toBe(
      'Available after the recording finishes',
    );
  });

  it('leaves them interactive once the recording has finished', async () => {
    recordingStatus.mockResolvedValue({
      status: 'done', hasTranscript: true, hasNote: true,
      notesStatus: 'ready', previewCheckpoints: 0, notesWritten: '2026-09-15T10:30:00Z',
    });
    readRecordingFile.mockResolvedValue('- [ ] Follow up with Sam');
    const wrapper = await mountLocal(
      detail({ isLocal: true, note: '- [ ] Follow up with Sam', hasTranscript: true }),
    );
    await flushPromises();

    const box = wrapper.find('.tab-pane input[type="checkbox"]');
    expect(box.attributes('disabled')).toBeUndefined();
    expect(wrapper.find('.tab-pane .md').attributes('title')).toBeUndefined();
  });

  // Also fires on the very first poll: a row that was listed while the recording
  // was still transcribing is stale the moment it is opened and found finished.
  // The Library ignores the report when its row wasn't claiming to be processing.
  it('reports a recording found already finished on the first poll', async () => {
    recordingStatus.mockResolvedValue({
      status: 'done', hasTranscript: true, hasNote: true, notesStatus: 'ready',
    });
    readRecordingFile.mockResolvedValue('AI body');
    const wrapper = await mountLocal(detail({ isLocal: true, note: 'AI body', hasTranscript: true }));
    await flushPromises();

    expect(wrapper.emitted('contentReady')).toEqual([[{ id: '7' }]]);
  });

  // The Library answers a report by refetching its list and swapping in the
  // fresh row. That row is a new object with the same fields, so reloading on it
  // would restart the poll, re-report the same settled stage, and loop forever.
  it('does not reload or re-report when a list refresh hands it an identical row', async () => {
    recordingStatus.mockResolvedValue({
      status: 'done', hasTranscript: true, hasNote: false, notesStatus: 'empty-transcript',
    });
    const wrapper = await mountLocal(detail({ isLocal: true, hasTranscript: true }));
    expect(wrapper.emitted('contentReady')).toEqual([[{ id: '7' }]]);
    expect(getMeetingDetail).toHaveBeenCalledTimes(1);

    await wrapper.setProps({ item: { ...localItem, files: { ...localItem.files! } } });
    await flushPromises();

    expect(getMeetingDetail).toHaveBeenCalledTimes(1);
    expect(wrapper.emitted('contentReady')).toEqual([[{ id: '7' }]]);
  });

  it('says nothing for an Ariso meeting, which has no local pipeline', async () => {
    const wrapper = await mountLocal(detail({ isLocal: false, digest: 'A digest' }));
    await flushPromises();
    expect(wrapper.emitted('contentReady')).toBeUndefined();
  });
});

// Ariso exposes no processing status for an uploaded recording, so the chip is
// driven by this session's own upload tracking (#315).
describe('MeetingDetailView cloud processing chip', () => {
  it('shows a spinner chip with no Retry while an uploaded meeting is processing', async () => {
    trackProcessing('7');
    const wrapper = await mountWith(detail({ isLocal: false }));

    expect(wrapper.find('.tab-status-label').text()).toBe(
      'Uploaded — processing transcript & notes…'
    );
    expect(wrapper.find('.tab-status .spinner').exists()).toBe(true);
    expect(wrapper.find('.tab-retry').exists()).toBe(false);
  });

  // A meeting nobody uploaded this session is indistinguishable from one that
  // will never have notes; it keeps the plain empty state it has always had.
  it('leaves an untracked empty meeting unchanged', async () => {
    const wrapper = await mountWith(detail({ isLocal: false }));

    expect(wrapper.find('.tab-status').exists()).toBe(false);
    expect(wrapper.find('.content-empty').text()).toBe('No notes available for this meeting yet.');
  });

  it('drops the chip and refetches the meeting once its content lands', async () => {
    trackProcessing('7');
    const wrapper = await mountWith(detail({ isLocal: false }));
    getMeetingDetail.mockResolvedValue(detail({ isLocal: false, hasTranscript: true }));

    resolveProcessing('7');
    await flushPromises();

    expect(wrapper.find('.tab-status').exists()).toBe(false);
    expect(wrapper.findAll('.seg-btn').map((b) => b.text())).toContain('Transcript');
  });

  // Selecting another meeting also clears the tracked-and-open condition; that
  // must not fire a second fetch on top of the selection's own load.
  it('does not refetch when the tracked meeting is simply closed', async () => {
    // Its own meeting id: wrappers mounted by earlier tests in this file stay
    // alive and would react to tracking changes for the shared id.
    const openItem: MeetingListItem = { id: '99', title: 'Rec', timestamp: '2026-06-02T10:00:00Z' };
    trackProcessing('99');
    getMeetingDetail.mockResolvedValue(detail({ id: '99', isLocal: false }));
    const wrapper = mount(MeetingDetailView, { props: { item: openItem } });
    await flushPromises();
    getMeetingDetail.mockClear();

    await wrapper.setProps({ item: null });
    await flushPromises();
    resolveProcessing('99');
    await flushPromises();

    expect(getMeetingDetail).not.toHaveBeenCalled();
    wrapper.unmount();
  });
});

// The server marks a meeting 'error' when its transcription failed for good and
// keeps the provider's reason on the clip (`audio_clips[].result`).
describe('MeetingDetailView cloud transcription failure', () => {
  const failedClip = {
    transcript_id: 'c1',
    duration_ms: 1000,
    created_at: 't1',
    legacy: false,
    result: 'language_detection cannot be performed on files with no spoken audio.',
  };

  it('opens on the Transcript tab with the reason and no chip beside the audio', async () => {
    const wrapper = await mountWith(
      detail({ isLocal: false, arisoStatus: 'error', audioClips: [failedClip] })
    );

    expect(wrapper.find('.seg-btn--active').text()).toBe('Transcript');
    expect(wrapper.find('.tab-audio').exists()).toBe(true);
    expect(wrapper.find('.tab-status').exists()).toBe(false);
    const failure = wrapper.find('.transcript-failure');
    expect(failure.attributes('role')).toBe('alert');
    expect(failure.find('.transcript-failure-detail').text()).toBe(failedClip.result);
    expect(wrapper.text()).not.toContain('No notes available for this meeting yet.');
  });

  it('shows the latest recorded reason when the open clip kept none', async () => {
    const wrapper = await mountWith(
      detail({
        isLocal: false,
        arisoStatus: 'error',
        audioClips: [
          { ...failedClip, result: null },
          { ...failedClip, transcript_id: 'c2', result: 'older reason' },
          { ...failedClip, transcript_id: 'c3', result: 'newer reason' },
        ],
      })
    );

    expect(wrapper.find('.transcript-failure-detail').text()).toBe('newer reason');
  });

  it('falls back to a generic reason when no clip kept one', async () => {
    const wrapper = await mountWith(
      detail({ isLocal: false, arisoStatus: 'error', audioClips: [{ ...failedClip, result: null }] })
    );

    expect(wrapper.find('.transcript-failure-detail').text()).toBe(
      'The recording could not be transcribed.'
    );
  });

  it('opens on the Transcript tab even when My Notes is available', async () => {
    notesCanEdit.mockReturnValue(true);
    const wrapper = await mountWith(
      detail({ isLocal: false, arisoStatus: 'error', audioClips: [failedClip] })
    );

    expect(wrapper.findAll('.seg-btn').map((b) => b.text())).toEqual(['Transcript', 'My Notes']);
    expect(wrapper.find('.seg-btn--active').text()).toBe('Transcript');

    // Off the Transcript tab, the chip is the only sign of the failure.
    await wrapper.findAll('.seg-btn')[1].trigger('click');
    expect(wrapper.find('.tab-status-label').text()).toBe('Transcript failed');
    expect(wrapper.find('.tab-retry').exists()).toBe(false);
    expect(wrapper.find('.transcript-failure-detail').text()).toBe(failedClip.result);
  });

  it('shows the processing chip, not the failure, while this session is still tracking it', async () => {
    trackProcessing('7');
    const wrapper = await mountWith(
      detail({ isLocal: false, arisoStatus: 'error', audioClips: [failedClip] })
    );

    expect(wrapper.find('.tab-status-label').text()).toBe(
      'Uploaded — processing transcript & notes…'
    );
    expect(wrapper.findAll('.seg-btn').map((b) => b.text())).not.toContain('Transcript');
  });

  it("shows the open clip's reason in the Transcript tab when only that clip failed", async () => {
    getMeetingTranscript.mockResolvedValue([
      { chunk_index: 0, start_ms: 0, content: 'from clip one', transcript_id: 'c1' },
    ]);
    const wrapper = await mountWith(
      detail({
        isLocal: false,
        arisoStatus: 'done',
        hasTranscript: true,
        audioClips: [
          { ...failedClip, result: null },
          { ...failedClip, transcript_id: 'c2', result: 'no spoken audio' },
        ],
      })
    );
    await flushPromises();
    // Not a meeting-level failure: no chip, no top notice.
    expect(wrapper.find('.tab-status').exists()).toBe(false);
    expect(wrapper.find('.transcript-failure').exists()).toBe(false);

    await wrapper.findAll('.clip-row')[1].trigger('click');
    await flushPromises();

    expect(wrapper.find('.transcript-failure-detail').text()).toBe('no spoken audio');
    expect(wrapper.text()).not.toContain('No transcript available.');
  });
});

describe('MeetingDetailView per-clip delete', () => {
  const hostDetail = (over: Partial<MeetingDetail> = {}): MeetingDetail =>
    detail({
      hasTranscript: true,
      participants: [{ role: 'host', self: true }],
      ...over,
    });
  const twoClips = [
    { transcript_id: 'c1', duration_ms: 1000, created_at: 't1', legacy: false },
    { transcript_id: 'c2', duration_ms: 1000, created_at: 't2', legacy: false },
  ];

  it('shows a delete button per clip for a host with >1 clip, and deletes on confirm', async () => {
    getMeetingDetail
      .mockResolvedValueOnce(hostDetail({ audioClips: twoClips }))
      .mockResolvedValueOnce(
        hostDetail({
          audioClips: [{ transcript_id: 'c2', duration_ms: 1000, created_at: 't2', legacy: false }],
        })
      );
    getMeetingTranscript.mockResolvedValue([]);

    const wrapper = mount(MeetingDetailView, { props: { item } });
    await flushPromises();

    const delButtons = wrapper.findAll('.clip-del-btn');
    expect(delButtons).toHaveLength(2);

    await delButtons[0].trigger('click');
    expect(deleteMeetingClip).not.toHaveBeenCalled();
    await wrapper.find('.danger-btn').trigger('click');
    await flushPromises();

    expect(deleteMeetingClip).toHaveBeenCalledWith(item, 'c1');
    // refetched -> one clip left -> per-clip delete no longer shown
    expect(wrapper.findAll('.clip-del-btn')).toHaveLength(0);
  });

  it('cancels without deleting', async () => {
    getMeetingDetail.mockResolvedValue(hostDetail({ audioClips: twoClips }));
    getMeetingTranscript.mockResolvedValue([]);

    const wrapper = mount(MeetingDetailView, { props: { item } });
    await flushPromises();

    await wrapper.findAll('.clip-del-btn')[0].trigger('click');
    await wrapper.find('.secondary-btn').trigger('click');
    await flushPromises();

    expect(deleteMeetingClip).not.toHaveBeenCalled();
    expect(wrapper.findAll('.clip-del-btn')).toHaveLength(2);
  });

  it('shows no per-clip delete for a non-host, even with >1 clip', async () => {
    getMeetingDetail.mockResolvedValue(
      hostDetail({ participants: [{ role: 'host', self: false }], audioClips: twoClips })
    );
    getMeetingTranscript.mockResolvedValue([]);
    const wrapper = mount(MeetingDetailView, { props: { item } });
    await flushPromises();

    expect(wrapper.findAll('.clip-del-btn')).toHaveLength(0);
  });

  it('shows no per-clip delete for a host with a single (or legacy) clip', async () => {
    getMeetingDetail.mockResolvedValue(
      hostDetail({ audioClips: [{ transcript_id: 'legacy', duration_ms: null, created_at: 't0', legacy: true }] })
    );
    getMeetingTranscript.mockResolvedValue([]);
    const wrapper = mount(MeetingDetailView, { props: { item } });
    await flushPromises();

    expect(wrapper.findAll('.clip-del-btn')).toHaveLength(0);
  });

  it('surfaces an inline error and keeps the clip when deleteMeetingClip rejects', async () => {
    getMeetingDetail.mockResolvedValue(hostDetail({ audioClips: twoClips }));
    getMeetingTranscript.mockResolvedValue([]);
    deleteMeetingClip.mockRejectedValue(new Error('network down'));
    vi.spyOn(console, 'error').mockImplementation(() => {});

    const wrapper = mount(MeetingDetailView, { props: { item } });
    await flushPromises();

    await wrapper.findAll('.clip-del-btn')[0].trigger('click');
    await wrapper.find('.danger-btn').trigger('click');
    await flushPromises();

    expect(deleteMeetingClip).toHaveBeenCalledWith(item, 'c1');
    // The dialog closed but the clip was NOT removed, and the failure is surfaced.
    expect(wrapper.findAll('.clip-del-btn')).toHaveLength(2);
    expect(wrapper.find('.clip-delete-error').exists()).toBe(true);
    expect(wrapper.find('.clip-delete-error').text()).toContain('Could not delete this recording');
  });

  it('preserves the active clip and its transcript when a non-active clip is deleted', async () => {
    getMeetingTranscript.mockResolvedValue([
      { chunk_index: 0, start_ms: 0, content: 'from clip one', transcript_id: 'c1' },
      { chunk_index: 1, start_ms: 0, content: 'from clip two', transcript_id: 'c2' },
    ]);
    getMeetingDetail
      .mockResolvedValueOnce(hostDetail({ audioClips: twoClips }))
      .mockResolvedValueOnce(
        hostDetail({
          audioClips: [{ transcript_id: 'c2', duration_ms: 1000, created_at: 't2', legacy: false }],
        })
      );

    const wrapper = mount(MeetingDetailView, { props: { item } });
    await flushPromises();

    // Switch active clip to c2, then delete c1 (the non-active clip).
    const rows = wrapper.findAll('.clip-row');
    await rows[1].trigger('click');
    await flushPromises();
    expect(wrapper.text()).toContain('from clip two');

    await wrapper.findAll('.clip-del-btn')[0].trigger('click');
    await wrapper.find('.danger-btn').trigger('click');
    await flushPromises();

    expect(deleteMeetingClip).toHaveBeenCalledWith(item, 'c1');
    // c2 stays active/showing, rather than snapping back to the (now sole) first clip.
    expect(wrapper.text()).toContain('from clip two');
    expect(wrapper.text()).not.toContain('from clip one');
  });
});

describe('MeetingDetailView whole-note delete', () => {
  const localDetail = (over: Partial<MeetingDetail> = {}): MeetingDetail =>
    detail({ isLocal: true, hasTranscript: true, note: '# notes', ...over });

  it('offers no delete action for an Ariso meeting', async () => {
    const wrapper = await mountWith(detail());
    expect(wrapper.find('.note-del-btn').exists()).toBe(false);
  });

  it('deletes the note on confirm and tells the parent', async () => {
    const wrapper = await mountWith(localDetail());

    await wrapper.find('.note-del-btn').trigger('click');
    // Nothing happens until the confirmation is accepted.
    expect(deleteMeeting).not.toHaveBeenCalled();

    await wrapper.find('.danger-btn').trigger('click');
    await flushPromises();

    expect(deleteMeeting).toHaveBeenCalledWith(item);
    expect(wrapper.emitted('deleted')).toEqual([[{ id: '7' }]]);
  });

  it('names the note in the confirmation so the right one is deleted', async () => {
    const wrapper = await mountWith(localDetail({ title: 'Budget review' }));
    await wrapper.find('.note-del-btn').trigger('click');

    const dialog = wrapper.find('[role="dialog"]');
    expect(dialog.text()).toContain('Budget review');
    // The vault note and audio go too — the copy has to say so.
    expect(dialog.text()).toMatch(/Obsidian vault/i);
  });

  it('leaves the note alone when the confirmation is canceled', async () => {
    const wrapper = await mountWith(localDetail());

    await wrapper.find('.note-del-btn').trigger('click');
    await wrapper.find('.secondary-btn').trigger('click');
    await flushPromises();

    expect(deleteMeeting).not.toHaveBeenCalled();
    expect(wrapper.emitted('deleted')).toBeUndefined();
    expect(wrapper.find('.note-del-btn').exists()).toBe(true);
  });

  it('disables delete while the recording is still being captured', async () => {
    recordingStatus.mockResolvedValue({
      status: 'recording',
      hasTranscript: false,
      hasNote: false,
      notesStatus: 'pending',
    });
    const wrapper = await mountWith(localDetail({ hasTranscript: false, note: undefined }));

    expect(wrapper.find('.note-del-btn').attributes('disabled')).toBeDefined();
  });

  it('disables delete while AI notes are still generating', async () => {
    recordingStatus.mockResolvedValue({
      status: 'done',
      hasTranscript: true,
      hasNote: false,
      notesStatus: 'pending',
    });
    const wrapper = await mountWith(localDetail({ note: undefined }));

    expect(wrapper.find('.note-del-btn').attributes('disabled')).toBeDefined();
  });

  it('allows delete for a recording whose transcription failed', async () => {
    recordingStatus.mockResolvedValue({
      status: 'failed',
      hasTranscript: false,
      hasNote: false,
      notesStatus: 'failed',
    });
    const wrapper = await mountWith(localDetail({ hasTranscript: false, note: undefined }));

    expect(wrapper.find('.note-del-btn').attributes('disabled')).toBeUndefined();
  });

  it('keeps the note and shows an error when the delete fails', async () => {
    deleteMeeting.mockRejectedValue(new Error('disk on fire'));
    vi.spyOn(console, 'error').mockImplementation(() => {});
    const wrapper = await mountWith(localDetail());

    await wrapper.find('.note-del-btn').trigger('click');
    await wrapper.find('.danger-btn').trigger('click');
    await flushPromises();

    expect(wrapper.emitted('deleted')).toBeUndefined();
    expect(wrapper.find('.note-del-btn').exists()).toBe(true);
    expect(wrapper.find('.note-delete-error').text()).toContain('Could not delete this note');
  });

  it('stops autosaving notes into a deleted recording', async () => {
    notesCanEdit.mockReturnValue(true);
    loadNote.mockResolvedValue({ content: 'draft', title: 'T' });
    const wrapper = await mountWith(localDetail());

    await wrapper.find('.note-del-btn').trigger('click');
    await wrapper.find('.danger-btn').trigger('click');
    await flushPromises();

    // The parent calls this while clearing its selection; the recording's
    // folder is gone, so the save must not be attempted.
    saveNote.mockClear();
    await (wrapper.vm as unknown as { saveNotesNow: () => Promise<void> }).saveNotesNow();
    expect(saveNote).not.toHaveBeenCalled();
  });
});

describe('MeetingDetailView meeting prep', () => {
  const tabLabels = (wrapper: VueWrapper): string[] =>
    wrapper.findAll('.seg-btn').map((b) => b.text());
  const prepTab = (wrapper: VueWrapper): DOMWrapper<Element> =>
    wrapper.findAll('.seg-btn').filter((b) => b.text() === 'Prep')[0];

  it('shows no Prep tab when the meeting has no prepId', async () => {
    const wrapper = await mountWith(detail({ digest: 'D' }));
    expect(tabLabels(wrapper)).not.toContain('Prep');
  });

  it('places the Prep tab after My Notes', async () => {
    const wrapper = await mountWith(
      detail({ prepId: 4339, digest: 'D', hasIndividualNote: true, hasTranscript: true })
    );
    expect(tabLabels(wrapper)).toEqual(['AI Notes', 'Transcript', 'My Notes', 'Prep']);
  });

  it('the Prep tab fetches once and renders the markdown', async () => {
    getMeetingPrep.mockResolvedValue({ content: '## Open items', meetingId: '45565' });
    const wrapper = await mountWith(detail({ prepId: 4339, digest: 'D' }));

    await prepTab(wrapper).trigger('click');
    await flushPromises();

    expect(getMeetingPrep).toHaveBeenCalledTimes(1);
    expect(getMeetingPrep).toHaveBeenCalledWith(4339);
    expect(wrapper.find('.prep-pane').text()).toContain('Open items');
    expect(wrapper.find('.seg-btn--active').text()).toBe('Prep');

    // Away and back: the cached prep is reused (no second fetch).
    await wrapper.find('.seg-btn').trigger('click'); // "AI Notes"
    expect(wrapper.find('.prep-pane').exists()).toBe(false);
    await prepTab(wrapper).trigger('click');
    await flushPromises();
    expect(getMeetingPrep).toHaveBeenCalledTimes(1);
  });

  it('clicking another tab leaves the prep pane and activates that tab', async () => {
    getMeetingPrep.mockResolvedValue({ content: '## P', meetingId: '1' });
    const wrapper = await mountWith(detail({ prepId: 4339, digest: 'D' }));
    await prepTab(wrapper).trigger('click');
    await flushPromises();
    expect(wrapper.find('.prep-pane').exists()).toBe(true);

    await wrapper.find('.seg-btn').trigger('click'); // "AI Notes"
    expect(wrapper.find('.prep-pane').exists()).toBe(false);
    expect(wrapper.find('.seg-btn--active').text()).toBe('AI Notes');
  });

  it('openPrepTab activates the Prep tab (the notification click target)', async () => {
    getMeetingPrep.mockResolvedValue({ content: '## From the notification', meetingId: '1' });
    const wrapper = await mountWith(detail({ prepId: 4339, digest: 'D' }));
    expect(wrapper.find('.seg-btn--active').text()).toBe('AI Notes');

    (wrapper.vm as unknown as { openPrepTab: () => void }).openPrepTab();
    await flushPromises();

    expect(wrapper.find('.seg-btn--active').text()).toBe('Prep');
    expect(wrapper.find('.prep-pane').text()).toContain('From the notification');
  });

  it('revealActionItems shows AI Notes scrolled to the Action Items (Todos "Open meeting")', async () => {
    const scrollIntoView = vi.fn();
    const original = Element.prototype.scrollIntoView;
    Element.prototype.scrollIntoView = scrollIntoView;
    onTestFinished(() => {
      Element.prototype.scrollIntoView = original;
    });
    getMeetingDetail.mockResolvedValueOnce(detail({ id: '7', digest: 'D' }));
    const wrapper = mount(MeetingDetailView, { props: { item } });
    await flushPromises();
    await wrapper.findAll('.seg-btn').find((b) => b.text() === 'Transcript')?.trigger('click');

    // Selected and asked in the same tick, as the Library does: the request
    // must wait out the incoming meeting's load.
    getMeetingDetail.mockResolvedValueOnce(
      detail({ id: '8', digest: 'D', actionItems: [{ item: 'Ship it' }] })
    );
    void wrapper.setProps({ item: { ...item, id: '8' } });
    await nextTick();
    (wrapper.vm as unknown as { revealActionItems: (id: string) => void }).revealActionItems('8');
    await flushPromises();

    expect(wrapper.find('.seg-btn--active').text()).toBe('AI Notes');
    expect(scrollIntoView).toHaveBeenCalledTimes(1);
    expect((scrollIntoView.mock.contexts[0] as HTMLElement).hasAttribute('data-action-items')).toBe(true);
  });

  // The Library selects the prep's row and asks for the Prep tab one tick
  // later — that request races the detail load the selection just started.
  async function selectThenOpenPrep(
    wrapper: VueWrapper,
    next: MeetingListItem,
    requestedId: string
  ): Promise<void> {
    void wrapper.setProps({ item: next });
    await nextTick();
    (wrapper.vm as unknown as { openPrepTab: (id?: string) => void }).openPrepTab(requestedId);
    await flushPromises();
  }

  it('opens Prep on a meeting whose detail is still loading', async () => {
    // The previously loaded meeting carries a prep of its own, so its stale
    // detail must not answer a request meant for the incoming meeting.
    getMeetingDetail.mockResolvedValueOnce(detail({ id: '7', prepId: 11, digest: 'D' }));
    const wrapper = mount(MeetingDetailView, { props: { item } });
    await flushPromises();
    expect(wrapper.find('.seg-btn--active').text()).toBe('AI Notes');

    getMeetingPrep.mockResolvedValue({ content: '## Next prep', meetingId: '8' });
    getMeetingDetail.mockResolvedValueOnce(detail({ id: '8', prepId: 4339, digest: 'D' }));
    await selectThenOpenPrep(
      wrapper,
      { id: '8', title: 'Next', timestamp: '2026-06-03T10:00:00Z' },
      '8'
    );

    expect(wrapper.find('.seg-btn--active').text()).toBe('Prep');
    expect(wrapper.find('.prep-pane').text()).toContain('Next prep');
  });

  it('opens Prep even when a pending note save delays the meeting switch', async () => {
    // `load` flushes a dirty draft before resetting its state, so the reset can
    // land *after* the Library has already asked for the Prep tab.
    notesCanEdit.mockReturnValue(true);
    getMeetingDetail.mockImplementation((m: MeetingListItem) =>
      Promise.resolve(detail({ id: m.id, prepId: m.id === '8' ? 4339 : 11, digest: 'D' }))
    );
    getMeetingPrep.mockResolvedValue({ content: '## Next prep', meetingId: '8' });

    const wrapper = mount(MeetingDetailView, { props: { item } });
    await flushPromises();
    // Autosave only arms once the personal note has loaded, i.e. after its tab
    // has been opened — that is what leaves a dirty draft behind.
    await wrapper.findAll('.seg-btn').filter((b) => b.text() === 'My Notes')[0].trigger('click');
    await flushPromises();
    wrapper.findComponent(MeetingNotesEditor).vm.$emit('update:modelValue', 'draft');
    await flushPromises();

    let resolveSave: (() => void) | null = null;
    saveNote.mockImplementationOnce(
      () =>
        new Promise<void>((resolve) => {
          resolveSave = resolve;
        })
    );

    void wrapper.setProps({ item: { id: '8', title: 'Next', timestamp: '2026-06-03T10:00:00Z' } });
    await nextTick();
    (wrapper.vm as unknown as { openPrepTab: (id?: string) => void }).openPrepTab('8');
    resolveSave?.();
    await flushPromises();

    expect(wrapper.find('.seg-btn--active').text()).toBe('Prep');
  });

  it('stays on Prep when the same meeting reloads under it', async () => {
    // A list refresh swaps the selected row for the freshly-fetched one, which
    // reloads the detail. The prep request must survive that reload.
    getMeetingDetail.mockImplementation((m: MeetingListItem) =>
      Promise.resolve(detail({ id: m.id, prepId: 4339, digest: 'D', hasIndividualNote: true }))
    );
    getMeetingPrep.mockResolvedValue({ content: '## Talking points', meetingId: '7' });

    const wrapper = mount(MeetingDetailView, { props: { item } });
    await flushPromises();
    (wrapper.vm as unknown as { openPrepTab: (id?: string) => void }).openPrepTab('7');
    await flushPromises();
    expect(wrapper.find('.seg-btn--active').text()).toBe('Prep');

    // Same meeting, fresh row object (a slightly different timestamp is enough
    // to retrigger the load).
    await wrapper.setProps({ item: { ...item, timestamp: '2026-06-02T10:00:01Z' } });
    await flushPromises();

    expect(wrapper.find('.seg-btn--active').text()).toBe('Prep');
  });

  it('drops the prep request once the user picks another tab', async () => {
    getMeetingDetail.mockImplementation((m: MeetingListItem) =>
      Promise.resolve(detail({ id: m.id, prepId: 4339, digest: 'D', hasIndividualNote: true }))
    );
    getMeetingPrep.mockResolvedValue({ content: '## Talking points', meetingId: '7' });

    const wrapper = mount(MeetingDetailView, { props: { item } });
    await flushPromises();
    (wrapper.vm as unknown as { openPrepTab: (id?: string) => void }).openPrepTab('7');
    await flushPromises();

    await wrapper.findAll('.seg-btn').filter((b) => b.text() === 'My Notes')[0].trigger('click');
    await flushPromises();
    await wrapper.setProps({ item: { ...item, timestamp: '2026-06-02T10:00:01Z' } });
    await flushPromises();

    // The user's choice outranks the notification — a reload must not yank them
    // back to Prep.
    expect(wrapper.find('.seg-btn--active').text()).toBe('AI Notes');
  });

  it('ignores a prep request aimed at a meeting that is no longer selected', async () => {
    getMeetingDetail.mockResolvedValueOnce(detail({ id: '7', prepId: 11, digest: 'D' }));
    const wrapper = mount(MeetingDetailView, { props: { item } });
    await flushPromises();

    getMeetingDetail.mockResolvedValueOnce(detail({ id: '8', prepId: 4339, digest: 'D' }));
    await selectThenOpenPrep(
      wrapper,
      { id: '8', title: 'Next', timestamp: '2026-06-03T10:00:00Z' },
      '7'
    );

    expect(wrapper.find('.seg-btn--active').text()).toBe('AI Notes');
  });

  it('shows an empty state when the prep API resolves null', async () => {
    getMeetingPrep.mockResolvedValue(null);
    const wrapper = await mountWith(detail({ prepId: 4339, digest: 'D' }));
    await prepTab(wrapper).trigger('click');
    await flushPromises();
    expect(wrapper.find('.prep-pane').text()).toContain('No prep available.');
  });

  it('shows an empty state when the prep has no content', async () => {
    getMeetingPrep.mockResolvedValue({ content: null, meetingId: '1' });
    const wrapper = await mountWith(detail({ prepId: 4339, digest: 'D' }));
    await prepTab(wrapper).trigger('click');
    await flushPromises();
    expect(wrapper.find('.prep-pane').text()).toContain('No prep available.');
  });

  it('shows an error state when the prep fetch fails', async () => {
    getMeetingPrep.mockRejectedValue(new Error('boom'));
    const wrapper = await mountWith(detail({ prepId: 4339, digest: 'D' }));
    await prepTab(wrapper).trigger('click');
    await flushPromises();
    expect(wrapper.find('.prep-pane').text()).toContain('Could not load the meeting prep.');
  });
});

describe('MeetingDetailView canceled meetings', () => {
  it('marks a canceled meeting with a chip', async () => {
    const wrapper = await mountWith(detail({ canceled: true }));
    expect(wrapper.find('.canceled-tag').exists()).toBe(true);
    expect(wrapper.find('.canceled-tag').text()).toContain('Canceled');
  });

  it('hides the "Ari will join" tag on a canceled meeting', async () => {
    const wrapper = await mountWith(detail({ canceled: true, autoJoinScheduled: true }));
    expect(wrapper.find('.ari-tag').exists()).toBe(false);
    expect(wrapper.find('.canceled-tag').exists()).toBe(true);
  });

  it('still shows the "Ari will join" tag on a live meeting', async () => {
    const wrapper = await mountWith(detail({ autoJoinScheduled: true }));
    expect(wrapper.find('.ari-tag').exists()).toBe(true);
    expect(wrapper.find('.canceled-tag').exists()).toBe(false);
  });

  it('shows no canceled chip for a normal meeting', async () => {
    const wrapper = await mountWith(detail());
    expect(wrapper.find('.canceled-tag').exists()).toBe(false);
  });
});

describe('MeetingDetailView Ari chip', () => {
  const NOW = new Date('2026-06-16T12:00:00Z');
  // Started at 11:45, ends at 12:30 — running as of NOW.
  const running = {
    autoJoinScheduled: true,
    startAt: '2026-06-16T11:45:00Z',
    endAt: '2026-06-16T12:30:00Z',
  };

  async function mountAt(d: MeetingDetail, now = NOW) {
    getMeetingDetail.mockResolvedValue(d);
    const wrapper = mount(MeetingDetailView, { props: { item, now } });
    await flushPromises();
    return wrapper;
  }

  it('says Ari has joined for a running meeting whose status is joined', async () => {
    const wrapper = await mountAt(detail({ ...running, arisoStatus: 'joined' }));
    expect(wrapper.find('.ari-tag').text()).toContain('Ari has joined');
  });

  it('keeps the promise while the meeting is running but Ari has not joined', async () => {
    const wrapper = await mountAt(detail({ ...running, arisoStatus: 'joining' }));
    expect(wrapper.find('.ari-tag').text()).toContain('Ari will join');
  });

  it('drops the chip once the meeting has ended', async () => {
    const wrapper = await mountAt(
      detail({
        autoJoinScheduled: true,
        arisoStatus: 'joined',
        startAt: '2026-06-16T10:00:00Z',
        endAt: '2026-06-16T11:00:00Z',
      })
    );
    expect(wrapper.find('.ari-tag').exists()).toBe(false);
  });

  it('drops the chip once the meeting is done', async () => {
    const wrapper = await mountAt(detail({ ...running, arisoStatus: 'done' }));
    expect(wrapper.find('.ari-tag').exists()).toBe(false);
  });
});

describe('MeetingDetailView speaker assignment', () => {
  const audioSpeaker = (over: Record<string, unknown> = {}) => ({
    speaker_index: 0,
    auto_matched_profile_id: null,
    auto_match_confidence: null,
    auto_match_name: null,
    auto_match_org_user_mapping_id: null,
    auto_match_email: null,
    ...over,
  });

  const speakerDetail = (over: Partial<MeetingDetail> = {}): MeetingDetail =>
    detail({
      participants: [{ role: 'host', self: true }],
      hasAudioRecording: true,
      audioSpeakers: [audioSpeaker({ speaker_index: 0 }), audioSpeaker({ speaker_index: 1 })],
      ...over,
    });

  // The panel teleports into <body>, so wrapper.find() cannot see it.
  const q = (selector: string) => document.querySelector(selector) as HTMLElement | null;
  const qAll = (selector: string) =>
    Array.from(document.querySelectorAll(selector)) as HTMLElement[];

  let wrapper: VueWrapper | null = null;

  async function openPanel(d: MeetingDetail) {
    getMeetingDetail.mockResolvedValue(d);
    wrapper = mount(MeetingDetailView, { props: { item }, attachTo: document.body });
    await flushPromises();
    await wrapper.find('.speakers-trigger').trigger('click');
    await flushPromises();
    return wrapper;
  }

  afterEach(() => {
    wrapper?.unmount();
    wrapper = null;
    document.body.innerHTML = '';
  });

  it('shows the chip for a host on a cloud meeting with recorded audio', async () => {
    const w = await mountWith(speakerDetail());
    expect(w.find('.speakers-trigger').exists()).toBe(true);
    expect(w.find('.speakers-label').text()).toBe('2 unassigned');
  });

  it('counts down as speakers get resolved, then reads as a total', async () => {
    const w = await mountWith(
      speakerDetail({
        participants: [
          { role: 'host', self: true },
          { participantId: 0, name: 'Ada Lovelace', manualConfirm: true },
        ],
      })
    );
    expect(w.find('.speakers-label').text()).toBe('1 unassigned');
  });

  it('stays visible once every speaker is resolved — a confirm can be wrong', async () => {
    const w = await mountWith(
      speakerDetail({
        audioSpeakers: [audioSpeaker({ speaker_index: 0 })],
        participants: [
          { role: 'host', self: true },
          { participantId: 0, name: 'Ada Lovelace', manualConfirm: true },
        ],
      })
    );
    expect(w.find('.speakers-label').text()).toBe('1 Speaker');
  });

  it('hides the chip from a non-host', async () => {
    const w = await mountWith(speakerDetail({ participants: [{ role: 'attendee', self: true }] }));
    expect(w.find('.speakers-trigger').exists()).toBe(false);
  });

  it('hides the chip when the meeting has no recorded audio', async () => {
    const w = await mountWith(speakerDetail({ hasAudioRecording: false }));
    expect(w.find('.speakers-trigger').exists()).toBe(false);
  });

  it('hides the chip when nothing was diarized', async () => {
    const w = await mountWith(speakerDetail({ audioSpeakers: [] }));
    expect(w.find('.speakers-trigger').exists()).toBe(false);
  });

  it('hides the chip for a local recording', async () => {
    const w = await mountWith(
      speakerDetail({ isLocal: true, participants: [{ role: 'host', self: true }] })
    );
    expect(w.find('.speakers-trigger').exists()).toBe(false);
  });

  it('opens a row per diarized speaker without waiting on the transcript', async () => {
    await openPanel(speakerDetail());
    expect(getMeetingTranscript).not.toHaveBeenCalled();
    expect(qAll('.sp-row')).toHaveLength(2);
    expect(qAll('.sp-speaker').map((el) => el.textContent)).toEqual(['Speaker 1', 'Speaker 2']);
  });

  it('assigns a speaker to a teammate found by search', async () => {
    vi.useFakeTimers();
    try {
      await openPanel(speakerDetail());
      qAll('.sp-btn').find((b) => b.textContent?.trim() === 'Assign')!.click();
      await nextTick();

      const input = q('.sp-input') as HTMLInputElement;
      apiRequest.mockResolvedValue({
        status: 200,
        data: { members: [{ id: 42, email: 'ada@x.com', name: 'Ada Lovelace' }] },
      });
      input.value = 'ada';
      input.dispatchEvent(new Event('input'));
      await vi.runAllTimersAsync();
      await nextTick();

      expect(q('.sp-result-name')?.textContent).toContain('Ada Lovelace');
      apiRequest.mockResolvedValue({ status: 200, data: {} });
      q('.sp-result')!.click();
      await flushPromises();

      expect(apiRequest).toHaveBeenCalledWith('POST', '/meeting-notes/7/speakers/0/assign', {
        orgUserMappingId: 42,
      });
      expect(q('.sp-name')?.textContent).toBe('Ada Lovelace');
      expect(wrapper!.find('.speakers-label').text()).toBe('1 unassigned');
    } finally {
      vi.useRealTimers();
    }
  });

  it('offers a one-click confirm on the strongest match only', async () => {
    const ada = {
      auto_matched_profile_id: 5,
      auto_match_name: 'Ada Lovelace',
      auto_match_org_user_mapping_id: 'oum-1',
      auto_match_email: 'ada@x.com',
    };
    await openPanel(
      speakerDetail({
        audioSpeakers: [
          audioSpeaker({ speaker_index: 0, ...ada, auto_match_confidence: 0.97 }),
          audioSpeaker({ speaker_index: 1, ...ada, auto_match_confidence: 0.8 }),
        ],
      })
    );

    const rows = qAll('.sp-row');
    expect(rows[0].textContent).toContain('97% match');
    expect(rows[0].querySelector('.sp-btn--confirm')).not.toBeNull();
    // The weaker one keeps its row and its score, but not the shortcut.
    expect(rows[1].textContent).toContain('80% match');
    expect(rows[1].querySelector('.sp-btn--confirm')).toBeNull();
    expect(rows[1].textContent).toContain('Speaker 1 is a stronger match');

    rows[0].querySelector<HTMLElement>('.sp-btn--confirm')!.click();
    await flushPromises();
    expect(apiRequest).toHaveBeenCalledWith('POST', '/meeting-notes/7/speakers/0/assign', {
      orgUserMappingId: 'oum-1',
    });
  });

  it('plays a voice sample by diarization index', async () => {
    fetchSpeakerAudio.mockResolvedValue(new ArrayBuffer(8));
    URL.createObjectURL = vi.fn(() => 'blob:sample');
    URL.revokeObjectURL = vi.fn();
    vi.spyOn(window.HTMLMediaElement.prototype, 'play').mockResolvedValue(undefined);
    vi.spyOn(window.HTMLMediaElement.prototype, 'pause').mockImplementation(() => {});

    await openPanel(speakerDetail());
    qAll('.sp-play')[1].click();
    await flushPromises();

    expect(fetchSpeakerAudio).toHaveBeenCalledWith('7', 1);
    expect(qAll('.sp-play')[1].textContent?.trim()).toBe('Stop');
  });

  it('opening the attendees dropdown closes the speaker panel', async () => {
    const w = await openPanel(speakerDetail());
    expect(q('.sp-pop')).not.toBeNull();
    await w.find('.attendees-trigger').trigger('click');
    await nextTick();
    expect(q('.sp-pop')).toBeNull();
  });

  it('clicking the click-catcher closes the panel', async () => {
    await openPanel(speakerDetail());
    q('.sp-overlay')!.click();
    await nextTick();
    expect(q('.sp-pop')).toBeNull();
  });

  it('surfaces a failed assignment instead of showing a name that was never saved', async () => {
    await openPanel(speakerDetail());
    qAll('.sp-btn').find((b) => b.textContent?.trim() === 'Assign')!.click();
    await nextTick();

    const input = q('.sp-input') as HTMLInputElement;
    input.value = 'Ada Lovelace';
    input.dispatchEvent(new Event('input'));
    await nextTick();
    apiRequest.mockResolvedValue({ status: 403, data: { error: 'Only the host can do that' } });
    q('.sp-result')!.click();
    await flushPromises();

    expect(q('.sp-err')?.textContent).toContain('Only the host can do that');
    expect(q('.sp-name')).toBeNull();
    expect(wrapper!.find('.speakers-label').text()).toBe('2 unassigned');
  });
});

describe('MeetingDetailView transcript download', () => {
  it('does not offer download for an Ariso meeting', async () => {
    const wrapper = await mountWith(detail({ hasTranscript: true }));
    expect(wrapper.find('.tab-download').exists()).toBe(false);
  });

  it('does not render the button until the transcript exists', async () => {
    const wrapper = await mountWith(detail({ isLocal: true, hasTranscript: false }));
    expect(wrapper.find('.tab-download').exists()).toBe(false);
  });

  it('shows the button only on the Transcript tab', async () => {
    const wrapper = await mountWith(
      detail({ isLocal: true, hasTranscript: true, note: 'AI notes body' })
    );
    // A local recording with notes opens on the AI Notes tab.
    expect(wrapper.find('.tab-download').exists()).toBe(false);

    const transcriptTab = wrapper
      .findAll('.seg-btn')
      .find((b) => b.text() === 'Transcript');
    await transcriptTab!.trigger('click');
    await flushPromises();

    expect(wrapper.find('.tab-download').exists()).toBe(true);
  });

  it('labels the button Download with the longer tooltip', async () => {
    const wrapper = await mountWith(detail({ isLocal: true, hasTranscript: true }));
    const btn = wrapper.find('.tab-download');
    expect(btn.text()).toBe('Download');
    expect(btn.attributes('title')).toBe('Download transcript');
  });

  it('copies the transcript to the picked path', async () => {
    const wrapper = await mountWith(
      detail({ id: 'rec-1', isLocal: true, hasTranscript: true, title: 'Weekly sync' })
    );
    const btn = wrapper.find('.tab-download');
    expect(btn.attributes('disabled')).toBeUndefined();

    await btn.trigger('click');
    await flushPromises();

    expect(pickMarkdownSavePath).toHaveBeenCalledWith('Weekly sync transcript - 2026-06-02.md');
    expect(copyRecordingFile).toHaveBeenCalledWith('rec-1', 'transcript', '/Users/me/Desktop/export.md');
    expect(wrapper.find('.transcript-download-error').exists()).toBe(false);
  });

  it('does nothing when the user cancels the save dialog', async () => {
    pickMarkdownSavePath.mockResolvedValue(null);
    const wrapper = await mountWith(detail({ isLocal: true, hasTranscript: true }));

    await wrapper.find('.tab-download').trigger('click');
    await flushPromises();

    expect(copyRecordingFile).not.toHaveBeenCalled();
    expect(wrapper.find('.transcript-download-error').exists()).toBe(false);
  });

  it('shows an inline error when the copy fails', async () => {
    copyRecordingFile.mockRejectedValue(new Error('Permission denied'));
    const wrapper = await mountWith(detail({ isLocal: true, hasTranscript: true }));

    await wrapper.find('.tab-download').trigger('click');
    await flushPromises();

    expect(wrapper.find('.transcript-download-error').text()).toContain(
      "Couldn't save the transcript: Permission denied"
    );
    // The failure is inline; the tab stays usable and the button re-enables.
    expect(wrapper.find('.tab-download').attributes('disabled')).toBeUndefined();
  });

  it('shows an inline error when the copy rejects with a bare string', async () => {
    // Tauri's `invoke` rejects with a plain string (e.g. the Rust command's
    // `Err(String)`), not an `Error` instance — cover the `String(e)` branch.
    copyRecordingFile.mockRejectedValue('copy export file: permission denied');
    const wrapper = await mountWith(detail({ isLocal: true, hasTranscript: true }));

    await wrapper.find('.tab-download').trigger('click');
    await flushPromises();

    const text = wrapper.find('.transcript-download-error').text();
    expect(text).toContain("Couldn't save the transcript: copy export file: permission denied");
    expect(text).not.toContain('[object Object]');
    expect(text).not.toContain('undefined');
  });

  it('clears a stale download error when switching to a different meeting', async () => {
    copyRecordingFile.mockRejectedValue(new Error('Permission denied'));
    getMeetingDetail.mockImplementation((meeting: MeetingListItem) =>
      Promise.resolve(
        detail({ id: meeting.id, title: meeting.title, isLocal: true, hasTranscript: true })
      )
    );

    const first: MeetingListItem = {
      id: 'a',
      title: 'First',
      timestamp: '2026-06-02T10:00:00Z',
      files: { hasAudio: false, hasNote: false, hasTranscript: true },
    };
    const second: MeetingListItem = {
      id: 'b',
      title: 'Second',
      timestamp: '2026-06-02T11:00:00Z',
      files: { hasAudio: false, hasNote: false, hasTranscript: true },
    };

    const wrapper = mount(MeetingDetailView, { props: { item: first } });
    await flushPromises();

    await wrapper.find('.tab-download').trigger('click');
    await flushPromises();
    expect(wrapper.find('.transcript-download-error').exists()).toBe(true);

    await wrapper.setProps({ item: second });
    await flushPromises();

    expect(wrapper.find('.transcript-download-error').exists()).toBe(false);
  });

  it('ignores an export that fails after the user switched meetings', async () => {
    // Unlike the test above, this rejection lands *after* the switch, so the
    // reset in `load()` has already run and can't clean up behind it.
    let rejectCopy!: (e: Error) => void;
    copyRecordingFile.mockReturnValue(
      new Promise((_resolve, reject) => {
        rejectCopy = reject;
      })
    );
    getMeetingDetail.mockImplementation((meeting: MeetingListItem) =>
      Promise.resolve(
        detail({ id: meeting.id, title: meeting.title, isLocal: true, hasTranscript: true })
      )
    );

    const first: MeetingListItem = {
      id: 'a',
      title: 'First',
      timestamp: '2026-06-02T10:00:00Z',
      files: { hasAudio: false, hasNote: false, hasTranscript: true },
    };
    const second: MeetingListItem = {
      id: 'b',
      title: 'Second',
      timestamp: '2026-06-02T11:00:00Z',
      files: { hasAudio: false, hasNote: false, hasTranscript: true },
    };

    const wrapper = mount(MeetingDetailView, { props: { item: first } });
    await flushPromises();

    await wrapper.find('.tab-download').trigger('click');
    await flushPromises(); // save dialog resolved; the copy is still in flight

    await wrapper.setProps({ item: second });
    await flushPromises();

    rejectCopy(new Error('Permission denied'));
    await flushPromises();

    // The banner belongs to a meeting the user is no longer looking at.
    expect(wrapper.find('.transcript-download-error').exists()).toBe(false);
  });

  it("does not let a stale export re-enable the new meeting's button", async () => {
    // The `finally` runs unconditionally, so a late rejection from meeting A
    // would clear the flag guarding B's own in-flight export.
    const rejecters: Array<(e: Error) => void> = [];
    copyRecordingFile.mockImplementation(
      () =>
        new Promise((_resolve, reject) => {
          rejecters.push(reject);
        })
    );
    getMeetingDetail.mockImplementation((meeting: MeetingListItem) =>
      Promise.resolve(
        detail({ id: meeting.id, title: meeting.title, isLocal: true, hasTranscript: true })
      )
    );

    const first: MeetingListItem = {
      id: 'a',
      title: 'First',
      timestamp: '2026-06-02T10:00:00Z',
      files: { hasAudio: false, hasNote: false, hasTranscript: true },
    };
    const second: MeetingListItem = {
      id: 'b',
      title: 'Second',
      timestamp: '2026-06-02T11:00:00Z',
      files: { hasAudio: false, hasNote: false, hasTranscript: true },
    };

    const wrapper = mount(MeetingDetailView, { props: { item: first } });
    await flushPromises();
    await wrapper.find('.tab-download').trigger('click');
    await flushPromises();

    await wrapper.setProps({ item: second });
    await flushPromises();

    // B starts its own export, which is still running.
    await wrapper.find('.tab-download').trigger('click');
    await flushPromises();
    expect(wrapper.find('.tab-download').attributes('disabled')).toBeDefined();

    rejecters[0](new Error('Permission denied')); // A's, arriving late
    await flushPromises();

    expect(wrapper.find('.tab-download').attributes('disabled')).toBeDefined();
  });
});

describe('MeetingDetailView local AI-notes tasks', () => {
  const NOTE = '## Action Items\n- [ ] Ship the RFC ➕ 2026-09-09\n- [ ] Email legal ➕ 2026-09-09\n';

  it('ticks a task in the vault note, strikes it through, and tells the parent', async () => {
    const ticked = NOTE.replace('- [ ] Ship the RFC ➕ 2026-09-09', '- [x] Ship the RFC ➕ 2026-09-09 ✅ 2026-09-10');
    setVaultTaskDone.mockResolvedValue(ticked);
    const wrapper = await mountWith(detail({ isLocal: true, note: NOTE }));

    const box = wrapper.find('.md input[data-task-line="1"]');
    expect(box.attributes('disabled')).toBeUndefined();
    await box.setValue(true);
    await flushPromises();

    expect(setVaultTaskDone).toHaveBeenCalledWith('7', 1, '- [ ] Ship the RFC ➕ 2026-09-09', true);
    const done = wrapper.findAll('.md li.task-done');
    expect(done).toHaveLength(1);
    expect(done[0].text()).toBe('Ship the RFC');
    expect(wrapper.emitted('tasksChanged')).toEqual([[{ id: '7' }]]);
  });

  it('unticks a done task', async () => {
    const doneNote = '- [x] Ship the RFC ✅ 2026-09-10\n';
    setVaultTaskDone.mockResolvedValue('- [ ] Ship the RFC\n');
    const wrapper = await mountWith(detail({ isLocal: true, note: doneNote }));

    await wrapper.find('.md input[data-task-line="0"]').setValue(false);
    await flushPromises();

    expect(setVaultTaskDone).toHaveBeenCalledWith('7', 0, '- [x] Ship the RFC ✅ 2026-09-10', false);
    expect(wrapper.find('.md li.task-done').exists()).toBe(false);
    expect(wrapper.emitted('tasksChanged')).toHaveLength(1);
  });

  it('reverts the checkbox and re-reads the note when the write is rejected', async () => {
    setVaultTaskDone.mockRejectedValue('the note changed since it was loaded');
    readRecordingFile.mockResolvedValue(NOTE);
    const wrapper = await mountWith(detail({ isLocal: true, note: NOTE }));
    const err = vi.spyOn(console, 'error').mockImplementation(() => {});

    const box = wrapper.find('.md input[data-task-line="1"]');
    await box.setValue(true);
    await flushPromises();

    expect((box.element as HTMLInputElement).checked).toBe(false);
    expect(readRecordingFile).toHaveBeenCalledWith('7', 'note');
    expect(wrapper.emitted('tasksChanged')).toBeUndefined();
    err.mockRestore();
  });

  it('still emits tasksChanged when the write resolves after the user switched meetings', async () => {
    // The vault write succeeded, so the Library's Todos view must be told to
    // refresh even though the panel has since moved on to a different
    // meeting — only the (now stale) local note update should be skipped.
    let resolveToggle!: (body: string) => void;
    setVaultTaskDone.mockReturnValue(
      new Promise<string>((resolve) => {
        resolveToggle = resolve;
      })
    );
    getMeetingDetail.mockImplementation((meeting: MeetingListItem) =>
      Promise.resolve(
        meeting.id === '7'
          ? detail({ id: '7', isLocal: true, note: NOTE })
          : detail({ id: meeting.id, isLocal: true, note: 'Other note' })
      )
    );
    const second: MeetingListItem = { id: 'b', title: 'Second', timestamp: '2026-06-02T11:00:00Z' };

    const wrapper = mount(MeetingDetailView, { props: { item } });
    await flushPromises();

    const box = wrapper.find('.md input[data-task-line="1"]');
    await box.setValue(true);
    await flushPromises();

    await wrapper.setProps({ item: second });
    await flushPromises();

    resolveToggle(
      NOTE.replace('- [ ] Ship the RFC ➕ 2026-09-09', '- [x] Ship the RFC ➕ 2026-09-09 ✅ 2026-09-10')
    );
    await flushPromises();

    expect(wrapper.emitted('tasksChanged')).toEqual([[{ id: '7' }]]);
    expect(wrapper.find('.md').text()).not.toContain('Ship the RFC');
  });
});

describe('MeetingDetailView Ariso action items', () => {
  const mine = { id: 'a1', name: 'Me', item: 'Ship the RFC', meetingParticipantId: 1 };

  function serveFollowUps() {
    apiRequest.mockImplementation(async (method: string, url: string) => {
      if (method === 'GET' && url.startsWith('/follow-ups/by-source')) {
        return { status: 200, data: { followUps: [] } };
      }
      if (method === 'POST' && url === '/follow-ups') {
        return { status: 201, data: { followUp: { id: 11, raw: { description: 'Ship the RFC' } } } };
      }
      if (method === 'PATCH' && url === '/follow-ups/11/complete') return { status: 200, data: {} };
      throw new Error(`unexpected ${method} ${url}`);
    });
  }

  it('lists the meeting’s action items with their follow-up and reassign actions', async () => {
    serveFollowUps();
    const wrapper = await mountWith(
      detail({
        actionItems: [mine, { id: 'a2', name: 'Dana', item: 'Book the venue', meetingParticipantId: 2 }],
        participants: [
          { name: 'Me', self: true, meetingParticipantId: 1 },
          { name: 'Dana', meetingParticipantId: 2 },
        ],
      })
    );

    const rows = wrapper.findAll('.ai-row');
    expect(rows.map((r) => r.find('.ai-text').text())).toEqual(['Ship the RFC', 'Book the venue']);
    expect(rows[0].find('input[type="checkbox"]').exists()).toBe(true);
    expect(rows[1].findAll('button').map((b) => b.text())).toEqual(['Follow-up', 'Reassign']);
  });

  it('tells the parent the Todo list changed when an action item is checked off', async () => {
    serveFollowUps();
    const wrapper = await mountWith(
      detail({ actionItems: [mine], participants: [{ name: 'Me', self: true, meetingParticipantId: 1 }] })
    );

    await wrapper.find('.ai-row input[type="checkbox"]').setValue(true);
    await flushPromises();

    expect(wrapper.emitted('tasksChanged')).toEqual([[{ id: '7' }]]);
  });
});

describe('MeetingDetailView local speaker rename', () => {
  const localItem: MeetingListItem = {
    id: '7',
    title: 'Rec',
    timestamp: '2026-06-02T10:00:00Z',
    files: { hasAudio: true, hasNote: false, hasTranscript: true },
  };

  const TRANSCRIPT =
    '---\ntitle: "t"\n---\n\n**Speaker 1** [00:00:00]\nHello there\n\n**Speaker 2** [00:00:05]\nHi back\n';

  const localSpeakerDetail = (over: Partial<MeetingDetail> = {}): MeetingDetail =>
    detail({
      isLocal: true,
      hasTranscript: true,
      transcript: TRANSCRIPT,
      localSpeakers: [
        { id: 0, label: 'Speaker 1' },
        { id: 1, label: 'Speaker 2' },
      ],
      ...over,
    });

  // The panel teleports into <body>, so wrapper.find() cannot see it.
  const q = (selector: string) => document.querySelector(selector) as HTMLElement | null;
  const qAll = (selector: string) =>
    Array.from(document.querySelectorAll(selector)) as HTMLElement[];

  let wrapper: VueWrapper | null = null;

  async function openPanel(d: MeetingDetail) {
    getMeetingDetail.mockResolvedValue(d);
    wrapper = mount(MeetingDetailView, { props: { item: localItem }, attachTo: document.body });
    await flushPromises();
    await wrapper.find('.speakers-trigger').trigger('click');
    await flushPromises();
    return wrapper;
  }

  afterEach(() => {
    wrapper?.unmount();
    wrapper = null;
    document.body.innerHTML = '';
  });

  it('shows the speakers chip for a local recording with diarized speakers', async () => {
    getMeetingDetail.mockResolvedValue(localSpeakerDetail());
    const w = mount(MeetingDetailView, { props: { item: localItem } });
    await flushPromises();
    expect(w.find('.speakers-trigger').exists()).toBe(true);
    expect(w.find('.speakers-label').text()).toBe('2 Speakers');
  });

  it('hides the chip for a local recording with nothing diarized', async () => {
    getMeetingDetail.mockResolvedValue(localSpeakerDetail({ localSpeakers: [] }));
    const w = mount(MeetingDetailView, { props: { item: localItem } });
    await flushPromises();
    expect(w.find('.speakers-trigger').exists()).toBe(false);
  });

  it('hides the chip when the transcript has no speech, even though a speaker was diarized', async () => {
    // A recording of pure silence still renders a well-formed transcript —
    // frontmatter plus a speaker header with an empty body (see
    // `transcript_has_speech` in transcribe.rs) — so `localSpeakers` is not
    // empty. There is nothing attributed to that speaker to rename.
    getMeetingDetail.mockResolvedValue(
      localSpeakerDetail({
        localSpeakers: [{ id: 0, label: 'Speaker 1' }],
        transcript: '---\ntitle: "t"\n---\n\n**Speaker 1** [00:00:00]\n\n',
      })
    );
    const w = mount(MeetingDetailView, { props: { item: localItem } });
    await flushPromises();
    expect(w.find('.speakers-trigger').exists()).toBe(false);
  });

  it('hides the chip when a local transcript is not in the rendered speaker-block format', async () => {
    // An imported/legacy transcript has no `segments.json` behind it, so the
    // backend would refuse the rename anyway — don't offer it.
    getMeetingDetail.mockResolvedValue(
      localSpeakerDetail({
        localSpeakers: [{ id: 0, label: 'Speaker 1' }],
        transcript: '# Transcript\nImported text',
      })
    );
    const w = mount(MeetingDetailView, { props: { item: localItem } });
    await flushPromises();
    expect(w.find('.speakers-trigger').exists()).toBe(false);
  });

  it('opens the rename panel listing every diarized speaker', async () => {
    await openPanel(localSpeakerDetail());
    expect(q('.lsp-pop')).not.toBeNull();
    // The Ariso assignment panel must not be what opened.
    expect(q('.sp-pop')).toBeNull();
    expect(qAll('.lsp-name').map((el) => el.textContent?.trim())).toEqual([
      'Speaker 1',
      'Speaker 2',
    ]);
  });

  it('warns that existing AI Notes keep the old name until regenerated', async () => {
    // A rename never rewrites generated note prose (spec non-goal), so without
    // this line the transcript saying "Priya" while the note still says
    // "Speaker 2" just reads as a bug.
    await openPanel(localSpeakerDetail());
    expect(q('.lsp-foot')?.textContent).toContain(
      'Existing AI Notes keep the old name until you regenerate them.'
    );
  });

  it('renames on Enter and updates the panel and the Transcript tab', async () => {
    const w = await openPanel(localSpeakerDetail());

    await qAll('.lsp-edit')[1].click();
    await flushPromises();
    const input = q('.lsp-input') as HTMLInputElement;
    input.value = 'Priya';
    input.dispatchEvent(new Event('input'));
    await flushPromises();
    input.dispatchEvent(new KeyboardEvent('keydown', { key: 'Enter', bubbles: true }));
    await flushPromises();

    expect(renameSpeaker).toHaveBeenCalledWith('7', 1, 'Priya');
    expect(qAll('.lsp-name').map((el) => el.textContent?.trim())).toEqual(['Speaker 1', 'Priya']);

    // The Transcript tab re-parses `detail.transcript`, which the rename replaced.
    const transcriptTab = w.findAll('.seg-btn').find((b) => b.text() === 'Transcript')!;
    await transcriptTab.trigger('click');
    await flushPromises();
    expect(w.text()).toContain('Priya');
    expect(w.text()).not.toContain('Speaker 2');
  });

  it('shows a rejected rename inline and leaves the field open', async () => {
    renameSpeaker.mockRejectedValue(
      "this recording predates structured transcripts and can't be renamed"
    );
    await openPanel(localSpeakerDetail());

    await qAll('.lsp-edit')[0].click();
    await flushPromises();
    const input = q('.lsp-input') as HTMLInputElement;
    input.value = 'Priya';
    input.dispatchEvent(new Event('input'));
    await flushPromises();
    input.dispatchEvent(new KeyboardEvent('keydown', { key: 'Enter', bubbles: true }));
    await flushPromises();

    expect(q('.lsp-err')?.textContent).toContain('predates structured transcripts');
    expect(q('.lsp-input')).not.toBeNull();
    expect(qAll('.lsp-name').map((el) => el.textContent?.trim())).toEqual([
      'Speaker 1',
      'Speaker 2',
    ]);
  });

  it('abandons the edit on Escape without calling the backend', async () => {
    await openPanel(localSpeakerDetail());

    await qAll('.lsp-edit')[0].click();
    await flushPromises();
    const input = q('.lsp-input') as HTMLInputElement;
    input.value = 'Priya';
    input.dispatchEvent(new Event('input'));
    input.dispatchEvent(new KeyboardEvent('keydown', { key: 'Escape', bubbles: true }));
    await flushPromises();

    expect(renameSpeaker).not.toHaveBeenCalled();
    expect(q('.lsp-input')).toBeNull();
    // Escape backs out of the field first, not the whole panel.
    expect(q('.lsp-pop')).not.toBeNull();
  });

  it('closes the panel when the selected meeting changes', async () => {
    await openPanel(localSpeakerDetail());
    expect(q('.lsp-pop')).not.toBeNull();

    // MeetingDetailView is reused across selections (no :key in LibraryView),
    // so `load()` — driven by this prop change — must reset the local panel
    // the same way it already resets the Ariso one, or it would stay mounted
    // showing a stale/empty list at the old anchor position.
    const otherItem: MeetingListItem = {
      id: '9',
      title: 'Other',
      timestamp: '2026-06-03T10:00:00Z',
      files: { hasAudio: true, hasNote: false, hasTranscript: true },
    };
    getMeetingDetail.mockResolvedValue(localSpeakerDetail({ id: '9' }));
    await wrapper!.setProps({ item: otherItem });
    await flushPromises();

    expect(q('.lsp-pop')).toBeNull();
  });
});

describe('Open in Ariso button', () => {
  // Same route ShareMeetingPopover's `existingShareUrl` uses for a signed-in
  // viewer: the web app resolves /meeting-notes/:shortCode, not the meeting id.
  it('renders for a cloud meeting and opens the web meeting-notes URL by short code', async () => {
    const wrapper = await mountWith(detail({ id: '7', shortCode: 'abc123', isLocal: false }));
    const btn = wrapper.find('.btn-open-ariso');
    expect(btn.exists()).toBe(true);
    expect(btn.text()).toContain('Open in Ariso');
    await btn.trigger('click');
    expect(openUrl).toHaveBeenCalledWith('https://app.test/meeting-notes/abc123');
  });

  it('does not render for a cloud meeting without a short code', async () => {
    const wrapper = await mountWith(detail({ id: '7', shortCode: undefined, isLocal: false }));
    expect(wrapper.find('.btn-open-ariso').exists()).toBe(false);
  });

  it('does not render for a local recording', async () => {
    const wrapper = await mountWith(detail({ id: '7', shortCode: 'abc123', isLocal: true }));
    expect(wrapper.find('.btn-open-ariso').exists()).toBe(false);
  });

  it('URL-encodes a short code with special characters', async () => {
    const wrapper = await mountWith(detail({ id: '7', shortCode: 'a/b c', isLocal: false }));
    await wrapper.find('.btn-open-ariso').trigger('click');
    expect(openUrl).toHaveBeenCalledWith('https://app.test/meeting-notes/a%2Fb%20c');
  });

  it('stays absent when getDesktopConfig rejects', async () => {
    getDesktopConfigMock.mockRejectedValueOnce(new Error('offline'));
    const wrapper = await mountWith(detail({ id: '7', shortCode: 'abc123', isLocal: false }));
    expect(wrapper.find('.btn-open-ariso').exists()).toBe(false);
  });

  it('shows an error when the browser cannot be opened', async () => {
    const errSpy = vi.spyOn(console, 'error').mockImplementation(() => {});
    openUrl.mockRejectedValueOnce(new Error('denied'));
    const wrapper = await mountWith(detail({ id: '7', shortCode: 'abc123', isLocal: false }));
    await wrapper.find('.btn-open-ariso').trigger('click');
    await flushPromises();
    const alert = wrapper.find('.open-ariso-error');
    expect(alert.exists()).toBe(true);
    expect(alert.attributes('role')).toBe('alert');
    expect(alert.text()).toContain('Could not open this meeting in Ariso');
    expect(errSpy).toHaveBeenCalled();
    errSpy.mockRestore();
  });
});
