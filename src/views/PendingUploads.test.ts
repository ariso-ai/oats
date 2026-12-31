// @vitest-environment jsdom
import { describe, it, expect, vi, beforeEach } from 'vitest';
import { mount, flushPromises } from '@vue/test-utils';

const list = vi.fn();
const combine = vi.fn();
const reveal = vi.fn();
const discardAudio = vi.fn();
const bufferPath = vi.fn();
const checkSession = vi.fn();
const combineAndUpload = vi.fn();
const discardAll = vi.fn();
const uploadItem = vi.fn();
const markUploaded = vi.fn();
const currentId = vi.fn();
const beginUpload = vi.fn();
const endUpload = vi.fn();
const fetchWorkspaces = vi.fn();

vi.mock('../tauri', () => ({
  auth: { checkSession: (...a: unknown[]) => checkSession(...a) },
  pending: {
    list: (...a: unknown[]) => list(...a),
    combine: (...a: unknown[]) => combine(...a),
    reveal: (...a: unknown[]) => reveal(...a),
    discardAudio: (...a: unknown[]) => discardAudio(...a),
    bufferPath: (...a: unknown[]) => bufferPath(...a),
    beginUpload: () => beginUpload(),
    endUpload: () => endUpload(),
  },
  workspace: { currentId: () => currentId() },
}));
vi.mock('../composables/usePendingUploads', () => ({
  combineAndUpload: (...a: unknown[]) => combineAndUpload(...a),
  discardAll: (...a: unknown[]) => discardAll(...a),
  uploadItem: (...a: unknown[]) => uploadItem(...a),
  PartialUploadError: class PartialUploadError extends Error {
    constructor(public readonly uploadedMeetingIds: number[], cause: unknown) {
      super(cause instanceof Error ? cause.message : String(cause));
    }
  },
}));
vi.mock('../composables/useWorkspaces', () => ({ fetchWorkspaces: () => fetchWorkspaces() }));
vi.mock('../composables/useMeetingProcessing', () => ({
  useMeetingProcessing: () => ({ markUploaded: (...a: unknown[]) => markUploaded(...a) }),
}));

import PendingUploads from './PendingUploads.vue';
import { PartialUploadError } from '../composables/usePendingUploads';
import RecordingAudioPlayer from './RecordingAudioPlayer.vue';

const items = [
  { createdAt: '2026-06-12T09:00:00Z', startAt: '2026-06-12T09:00:00Z', endAt: '2026-06-12T09:05:00Z', durationSeconds: 300 },
  { createdAt: '2026-06-12T11:00:00Z', startAt: '2026-06-12T11:00:00Z', endAt: '2026-06-12T11:02:00Z', durationSeconds: 120 },
];

beforeEach(() => {
  vi.clearAllMocks();
  checkSession.mockResolvedValue({ user: { email: 'tester@example.com' } });
  bufferPath.mockResolvedValue('/Users/tester/.ariso/pending-uploads');
  currentId.mockResolvedValue('org-a');
  beginUpload.mockResolvedValue('org-a');
  endUpload.mockResolvedValue(undefined);
  fetchWorkspaces.mockResolvedValue([{ id: 'org-b', name: 'Beta', mappingId: '2', isCurrent: false }]);
});

describe('PendingUploads across workspaces', () => {
  const here = { ...items[0], organizationId: 'org-a' };
  const elsewhere = { ...items[1], organizationId: 'org-b' };

  it('holds back a recording from another workspace and says where it belongs', async () => {
    list.mockResolvedValue([here, elsewhere]);
    combineAndUpload.mockResolvedValue([1]);
    const wrapper = mount(PendingUploads);
    await flushPromises();
    const rows = wrapper.findAll('.pending-item');
    expect(rows[0].get('.pi-upload').attributes('disabled')).toBeUndefined();
    expect(rows[1].get('.pi-upload').attributes('disabled')).toBeDefined();
    expect(rows[1].text()).toContain('Recorded in Beta. Switch to it in Settings to upload.');
    expect(rows[1].get('.pi-discard').attributes('disabled')).toBeUndefined();

    expect(wrapper.get('.upload').text()).toContain('Upload (1)');
    await wrapper.get('.upload').trigger('click');
    await flushPromises();
    expect(combineAndUpload).toHaveBeenCalledWith([here]);
  });

  it('goes by the workspace the upload would really land in', async () => {
    list.mockResolvedValue([here]);
    const wrapper = mount(PendingUploads);
    await flushPromises();
    beginUpload.mockResolvedValue('org-b');
    await wrapper.get('.pi-upload').trigger('click');
    await flushPromises();
    expect(uploadItem).not.toHaveBeenCalled();
    expect(endUpload).toHaveBeenCalledTimes(1);
  });

  it('uploads recordings that carry no workspace', async () => {
    list.mockResolvedValue(items);
    combineAndUpload.mockResolvedValue([1]);
    const wrapper = mount(PendingUploads);
    await flushPromises();
    await wrapper.get('.upload').trigger('click');
    await flushPromises();
    expect(combineAndUpload).toHaveBeenCalledWith(items);
    expect(fetchWorkspaces).not.toHaveBeenCalled();
  });

  it('releases the hold on switching when an upload fails', async () => {
    vi.spyOn(console, 'error').mockImplementation(() => {});
    list.mockResolvedValue([here]);
    combineAndUpload.mockRejectedValue(new Error('S3'));
    const wrapper = mount(PendingUploads);
    await flushPromises();
    await wrapper.get('.upload').trigger('click');
    await flushPromises();
    expect(endUpload).toHaveBeenCalledTimes(1);
  });
});

describe('PendingUploads', () => {
  it('renders nothing when there are no pending uploads', async () => {
    list.mockResolvedValue([]);
    const wrapper = mount(PendingUploads);
    await flushPromises();
    expect(wrapper.find('.pending').exists()).toBe(false);
  });

  it('lists items and shows the count on the Upload button', async () => {
    list.mockResolvedValue(items);
    const wrapper = mount(PendingUploads);
    await flushPromises();
    expect(wrapper.find('.pending-card').exists()).toBe(true);
    expect(wrapper.findAll('.pending-item')).toHaveLength(2);
    expect(wrapper.findAll('.pi-wave')).toHaveLength(2);
    expect(wrapper.find('.upload').text()).toContain('Upload (2)');
  });

  it('renders a play control for each buffered recording', async () => {
    list.mockResolvedValue(items);
    const wrapper = mount(PendingUploads);
    await flushPromises();
    expect(wrapper.findAllComponents(RecordingAudioPlayer)).toHaveLength(2);
    // Each control says it plays the local buffered copy, not the cloud
    // version — on the focusable button itself so keyboard/AT users get it.
    expect(wrapper.find('.pi-play .play-btn').attributes('title')).toContain('on this Mac');
  });

  it('play loads only that recording\'s buffered audio', async () => {
    list.mockResolvedValue(items);
    const buf = new ArrayBuffer(4);
    combine.mockResolvedValue(buf);
    const wrapper = mount(PendingUploads);
    await flushPromises();

    const players = wrapper.findAllComponents(RecordingAudioPlayer);
    const loaded = await players[1].props('load')();

    expect(combine).toHaveBeenCalledWith(['2026-06-12T11:00:00Z']);
    expect(loaded).toBe(buf);
  });

  it('Locate opens the buffer folder for that recording', async () => {
    list.mockResolvedValue(items);
    reveal.mockResolvedValue(undefined);
    const wrapper = mount(PendingUploads);
    await flushPromises();

    const buttons = wrapper.findAll('.pi-locate');
    expect(buttons).toHaveLength(2);
    await buttons[1].trigger('click');
    await flushPromises();

    expect(reveal).toHaveBeenCalledWith('2026-06-12T11:00:00Z');
    expect(wrapper.find('.pending-error').exists()).toBe(false);
  });

  it('shows an error when the buffer folder cannot be opened', async () => {
    list.mockResolvedValue(items);
    reveal.mockRejectedValue(new Error('no such directory'));
    const wrapper = mount(PendingUploads);
    await flushPromises();

    await wrapper.find('.pi-locate').trigger('click');
    await flushPromises();

    expect(wrapper.find('.pending-error').text()).toBe('Could not open the pending uploads folder.');
  });

  it('Upload combines+uploads, refreshes, and emits uploaded on success', async () => {
    list.mockResolvedValueOnce(items).mockResolvedValueOnce([]);
    combineAndUpload.mockResolvedValue([]);
    const wrapper = mount(PendingUploads);
    await flushPromises();

    await wrapper.find('.upload').trigger('click');
    await flushPromises();

    expect(combineAndUpload).toHaveBeenCalledWith(items);
    expect(wrapper.emitted('uploaded')).toHaveLength(1);
    expect(wrapper.find('.pending').exists()).toBe(false);
  });

  // The retry hands the audio over but the server still has to transcribe it;
  // tracking each meeting is what puts "Processing…" on its Library row.
  it('marks every uploaded meeting as processing', async () => {
    list.mockResolvedValueOnce(items).mockResolvedValueOnce([]);
    combineAndUpload.mockResolvedValue([5, 9]);
    const wrapper = mount(PendingUploads);
    await flushPromises();

    await wrapper.find('.upload').trigger('click');
    await flushPromises();

    expect(markUploaded.mock.calls).toEqual([[5], [9]]);
  });

  it('marks nothing when the upload fails', async () => {
    list.mockResolvedValue(items);
    combineAndUpload.mockRejectedValue(new Error('offline'));
    const wrapper = mount(PendingUploads);
    await flushPromises();

    await wrapper.find('.upload').trigger('click');
    await flushPromises();

    expect(markUploaded).not.toHaveBeenCalled();
  });

  // A partial failure (one group uploaded, another rejected) must not drop
  // the succeeded meeting on the floor — it still needs to show "Processing…".
  it('marks succeeded meetings as processing and still shows an error on a partial failure', async () => {
    list.mockResolvedValueOnce(items).mockResolvedValueOnce([items[1]]);
    combineAndUpload.mockRejectedValue(new PartialUploadError([5], new Error('offline')));
    const wrapper = mount(PendingUploads);
    await flushPromises();

    await wrapper.find('.upload').trigger('click');
    await flushPromises();

    expect(markUploaded).toHaveBeenCalledWith(5);
    expect(wrapper.find('.pending-error').text()).toBe('Upload failed — try again.');
    expect(list).toHaveBeenCalledTimes(2);
  });

  it('shows an error and keeps items when upload fails', async () => {
    list.mockResolvedValue(items);
    combineAndUpload.mockRejectedValue(new Error('offline'));
    const wrapper = mount(PendingUploads);
    await flushPromises();

    await wrapper.find('.upload').trigger('click');
    await flushPromises();

    expect(wrapper.find('.pending-error').exists()).toBe(true);
    expect(wrapper.find('.pending-error').text()).toBe('Upload failed — try again.');
    expect(wrapper.findAll('.pending-item')).toHaveLength(2);
  });

  // The buffer folder is `$HOME/.ariso` on macOS, `%USERPROFILE%\.ariso` on
  // Windows, and whatever `ARISO_ROOT` says in dev — so the recovery line has
  // to name the path Rust actually resolved, not a POSIX-shaped guess.
  it('points at the resolved recovery path only after a failure', async () => {
    list.mockResolvedValue(items);
    combineAndUpload.mockRejectedValue(new Error('offline'));
    const wrapper = mount(PendingUploads);
    await flushPromises();
    expect(wrapper.find('.pending-recovery').exists()).toBe(false);

    await wrapper.find('.upload').trigger('click');
    await flushPromises();

    expect(wrapper.find('.pending-recovery').text()).toContain(
      '/Users/tester/.ariso/pending-uploads'
    );
  });

  it('still names a recovery folder when the path lookup fails', async () => {
    list.mockResolvedValue(items);
    bufferPath.mockRejectedValue(new Error('neither HOME nor USERPROFILE is set'));
    combineAndUpload.mockRejectedValue(new Error('offline'));
    const wrapper = mount(PendingUploads);
    await flushPromises();

    await wrapper.find('.upload').trigger('click');
    await flushPromises();

    expect(wrapper.find('.pending-recovery').text()).toContain('.ariso/pending-uploads');
  });

  it('explains missing session before retrying a pending upload', async () => {
    list.mockResolvedValue(items);
    checkSession.mockResolvedValue(null);
    const wrapper = mount(PendingUploads);
    await flushPromises();

    await wrapper.find('.upload').trigger('click');
    await flushPromises();

    expect(combineAndUpload).not.toHaveBeenCalled();
    expect(wrapper.find('.pending-error').text()).toBe('Upload failed — sign in to Ari again, then retry.');
    expect(wrapper.findAll('.pending-item')).toHaveLength(2);
  });

  it('explains auth failures when retrying a pending upload', async () => {
    list.mockResolvedValue(items);
    combineAndUpload.mockRejectedValue(new Error('Failed to get presigned upload URL (401)'));
    const wrapper = mount(PendingUploads);
    await flushPromises();

    await wrapper.find('.upload').trigger('click');
    await flushPromises();

    expect(wrapper.find('.pending-error').text()).toBe('Upload failed — sign in to Ari again, then retry.');
    expect(wrapper.findAll('.pending-item')).toHaveLength(2);
  });

  it('Discard all confirms then clears', async () => {
    list.mockResolvedValueOnce(items).mockResolvedValueOnce([]);
    discardAll.mockResolvedValue(undefined);
    const wrapper = mount(PendingUploads);
    await flushPromises();

    await wrapper.find('.discard').trigger('click'); // first click → confirm
    expect(wrapper.find('.discard').text()).toContain('Confirm');
    await wrapper.find('.discard').trigger('click'); // second click → run
    await flushPromises();

    expect(discardAll).toHaveBeenCalledWith(items);
    expect(wrapper.find('.pending').exists()).toBe(false);
  });

  it('cancels a pending discard confirmation when the pointer leaves', async () => {
    list.mockResolvedValue(items);
    discardAll.mockResolvedValue(undefined);
    const wrapper = mount(PendingUploads);
    await flushPromises();

    await wrapper.find('.discard').trigger('click'); // arm confirm
    expect(wrapper.find('.discard').text()).toContain('Confirm');
    await wrapper.find('.pending-actions').trigger('mouseleave'); // move away
    expect(wrapper.find('.discard').text()).toContain('Discard all');

    // A subsequent click only re-arms — it must not discard.
    await wrapper.find('.discard').trigger('click');
    expect(discardAll).not.toHaveBeenCalled();
  });

  // Icon controls are cheap enough on space that every row gets its own,
  // even when there is only one pending recording (issue #451).
  it('still shows per-recording Upload and Discard when only one recording is pending', async () => {
    list.mockResolvedValue([items[0]]);
    const wrapper = mount(PendingUploads);
    await flushPromises();
    expect(wrapper.find('.pi-discard').exists()).toBe(true);
    expect(wrapper.find('.pi-upload').exists()).toBe(true);
  });

  it('per-recording Discard confirms then discards only that recording', async () => {
    list.mockResolvedValueOnce(items).mockResolvedValueOnce([items[0]]);
    discardAudio.mockResolvedValue(undefined);
    const wrapper = mount(PendingUploads);
    await flushPromises();

    const buttons = wrapper.findAll('.pi-discard');
    expect(buttons).toHaveLength(2);
    await buttons[1].trigger('click'); // first click → confirm
    expect(wrapper.findAll('.pi-discard')[1].classes()).toContain('armed');
    expect(wrapper.findAll('.pi-discard')[1].attributes('aria-label')).toMatch(/confirm/i);
    expect(wrapper.findAll('.pi-discard')[0].classes()).not.toContain('armed');
    expect(discardAudio).not.toHaveBeenCalled();
    await wrapper.findAll('.pi-discard')[1].trigger('click'); // second click → run
    await flushPromises();

    expect(discardAudio).toHaveBeenCalledTimes(1);
    expect(discardAudio).toHaveBeenCalledWith('2026-06-12T11:00:00Z');
    expect(discardAll).not.toHaveBeenCalled();
    expect(wrapper.findAll('.pending-item')).toHaveLength(1);
  });

  it('arming one recording\'s Discard does not let another recording\'s click discard', async () => {
    list.mockResolvedValue(items);
    const wrapper = mount(PendingUploads);
    await flushPromises();

    await wrapper.findAll('.pi-discard')[0].trigger('click'); // arm the first
    await wrapper.findAll('.pi-discard')[1].trigger('click'); // only arms the second

    expect(discardAudio).not.toHaveBeenCalled();
    expect(wrapper.findAll('.pi-discard')[0].classes()).not.toContain('armed');
    expect(wrapper.findAll('.pi-discard')[1].classes()).toContain('armed');
  });

  it('cancels a per-recording discard confirmation when the pointer leaves its row', async () => {
    list.mockResolvedValue(items);
    const wrapper = mount(PendingUploads);
    await flushPromises();

    await wrapper.findAll('.pi-discard')[0].trigger('click'); // arm confirm
    await wrapper.findAll('.pi-controls')[0].trigger('mouseleave'); // move away
    expect(wrapper.findAll('.pi-discard')[0].classes()).not.toContain('armed');

    await wrapper.findAll('.pi-discard')[0].trigger('click'); // only re-arms
    expect(discardAudio).not.toHaveBeenCalled();
  });

  it('shows an error and keeps the recording when a per-recording discard fails', async () => {
    list.mockResolvedValue(items);
    discardAudio.mockRejectedValue(new Error('permission denied'));
    const wrapper = mount(PendingUploads);
    await flushPromises();

    await wrapper.findAll('.pi-discard')[0].trigger('click');
    await wrapper.findAll('.pi-discard')[0].trigger('click');
    await flushPromises();

    expect(wrapper.find('.pending-error').text()).toBe('Could not discard this recording.');
    expect(wrapper.findAll('.pending-item')).toHaveLength(2);
    expect(wrapper.findAll('.pi-discard')[0].classes()).not.toContain('armed');
  });

  // Discarding a buffer mid-retry could pull it out from under the upload.
  it('disables per-recording Discard and Upload while a bulk upload is in flight', async () => {
    list.mockResolvedValue(items);
    combineAndUpload.mockReturnValue(new Promise(() => {}));
    const wrapper = mount(PendingUploads);
    await flushPromises();

    await wrapper.find('.upload').trigger('click');
    await flushPromises();

    for (const b of wrapper.findAll('.pi-discard')) {
      expect(b.attributes('disabled')).toBeDefined();
    }
    for (const b of wrapper.findAll('.pi-upload')) {
      expect(b.attributes('disabled')).toBeDefined();
    }
  });

  it('exposes refresh() to reload the list', async () => {
    list.mockResolvedValueOnce([]).mockResolvedValueOnce(items);
    const wrapper = mount(PendingUploads);
    await flushPromises();
    expect(wrapper.find('.pending').exists()).toBe(false);

    await (wrapper.vm as unknown as { refresh: () => Promise<void> }).refresh();
    await flushPromises();
    expect(wrapper.findAll('.pending-item')).toHaveLength(2);
  });

  describe('per-item upload', () => {
    it('uploads only that recording, marks it processing, refreshes, and emits uploaded', async () => {
      list.mockResolvedValueOnce(items).mockResolvedValueOnce([items[0]]);
      uploadItem.mockResolvedValue(99);
      const wrapper = mount(PendingUploads);
      await flushPromises();

      await wrapper.findAll('.pi-upload')[1].trigger('click');
      await flushPromises();

      expect(uploadItem).toHaveBeenCalledWith(items[1]);
      expect(combineAndUpload).not.toHaveBeenCalled();
      expect(markUploaded).toHaveBeenCalledWith(99);
      expect(wrapper.emitted('uploaded')).toHaveLength(1);
      expect(wrapper.findAll('.pending-item')).toHaveLength(1);
    });

    it('shows an error and keeps the recording when a per-recording upload fails', async () => {
      list.mockResolvedValue(items);
      uploadItem.mockRejectedValue(new Error('offline'));
      const wrapper = mount(PendingUploads);
      await flushPromises();

      await wrapper.findAll('.pi-upload')[0].trigger('click');
      await flushPromises();

      expect(wrapper.find('.pending-error').text()).toBe('Upload failed — try again.');
      expect(wrapper.findAll('.pending-item')).toHaveLength(2);
      expect(markUploaded).not.toHaveBeenCalled();
      // Review Focus: a failure must not leave the row's buttons stuck disabled.
      expect(wrapper.findAll('.pi-upload')[0].attributes('disabled')).toBeUndefined();
      expect(wrapper.findAll('.pi-discard')[0].attributes('disabled')).toBeUndefined();
    });

    it('explains missing session before retrying a per-recording upload', async () => {
      list.mockResolvedValue(items);
      checkSession.mockResolvedValue(null);
      const wrapper = mount(PendingUploads);
      await flushPromises();

      await wrapper.findAll('.pi-upload')[0].trigger('click');
      await flushPromises();

      expect(uploadItem).not.toHaveBeenCalled();
      expect(wrapper.find('.pending-error').text()).toBe('Upload failed — sign in to Ari again, then retry.');
      expect(wrapper.findAll('.pending-item')).toHaveLength(2);
    });

    // Review Focus: starting an upload on an armed row must disarm its own
    // discard confirmation, so a later click re-arms instead of discarding.
    it('disarms this recording\'s Discard confirmation when its Upload is clicked', async () => {
      list.mockResolvedValue(items);
      uploadItem.mockReturnValue(new Promise(() => {}));
      const wrapper = mount(PendingUploads);
      await flushPromises();

      await wrapper.findAll('.pi-discard')[0].trigger('click'); // arm
      expect(wrapper.findAll('.pi-discard')[0].classes()).toContain('armed');

      await wrapper.findAll('.pi-upload')[0].trigger('click');
      await flushPromises();

      expect(wrapper.findAll('.pi-discard')[0].classes()).not.toContain('armed');
    });

    // Review Focus: only Upload/Discard are locked — Play/Locate on every row
    // stay usable while one row's upload is in flight.
    it('leaves Locate clickable on every row while one recording is uploading', async () => {
      list.mockResolvedValue(items);
      uploadItem.mockReturnValue(new Promise(() => {}));
      reveal.mockResolvedValue(undefined);
      const wrapper = mount(PendingUploads);
      await flushPromises();

      await wrapper.findAll('.pi-upload')[0].trigger('click');
      await flushPromises();

      for (const b of wrapper.findAll('.pi-locate')) {
        expect(b.attributes('disabled')).toBeUndefined();
      }
      await wrapper.findAll('.pi-locate')[1].trigger('click');
      await flushPromises();
      expect(reveal).toHaveBeenCalledWith('2026-06-12T11:00:00Z');
    });

    // Review Focus: icon-only buttons need a real accessible name, not just title.
    it('gives per-recording Upload and Discard buttons an aria-label', async () => {
      list.mockResolvedValue(items);
      const wrapper = mount(PendingUploads);
      await flushPromises();

      for (const b of wrapper.findAll('.pi-upload')) {
        expect(b.attributes('aria-label')).toBeTruthy();
      }
      for (const b of wrapper.findAll('.pi-discard')) {
        expect(b.attributes('aria-label')).toBeTruthy();
      }
    });
  });
});
