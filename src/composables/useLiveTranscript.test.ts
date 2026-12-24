import { beforeEach, describe, expect, it, vi } from 'vitest';
import { effectScope, nextTick, ref } from 'vue';

const { read, handler, unlisten } = vi.hoisted(() => ({
  read: vi.fn(),
  handler: { fire: null as null | ((e: { payload: string }) => void) },
  unlisten: vi.fn(),
}));
vi.mock('../tauri', () => ({
  LIVE_TRANSCRIPT_UPDATED: 'live-transcript-updated',
  local: { liveTranscriptRead: read },
}));
vi.mock('@tauri-apps/api/event', () => ({
  listen: vi.fn((_n: string, cb: (e: { payload: string }) => void) => {
    handler.fire = cb;
    return Promise.resolve(unlisten);
  }),
}));

import { useLiveTranscript } from './useLiveTranscript';

const flush = () => new Promise((r) => setTimeout(r, 0));
const seg = (text: string, startMs = 0) => ({ text, startMs });
const view = (over = {}) => ({
  session: 1, status: 'listening', appended: false, segments: [], partial: null, ...over,
});

beforeEach(() => {
  vi.resetAllMocks();
  read.mockResolvedValue(null);
});

function setup(initial: string | null = 'a') {
  const id = ref<string | null>(initial);
  const scope = effectScope();
  const live = scope.run(() => useLiveTranscript(() => id.value))!;
  return { id, scope, live };
}

describe('useLiveTranscript', () => {
  it('catches up on open, then asks only for what is new', async () => {
    read.mockResolvedValueOnce(view({ segments: [seg('one')], partial: seg('tw') }));
    const { live } = setup();
    await flush();
    expect(live.partial.value?.text).toBe('tw');

    read.mockResolvedValueOnce(view({ segments: [seg('two')] }));
    handler.fire!({ payload: 'a' });
    await flush();
    expect(read).toHaveBeenLastCalledWith('a', 1);
    expect(live.segments.value.map((s) => s.text)).toEqual(['one', 'two']);
    expect(live.partial.value).toBeNull();
  });

  it('ignores other recordings', async () => {
    setup();
    await flush();
    handler.fire!({ payload: 'b' });
    await flush();
    expect(read).toHaveBeenCalledTimes(1);
  });

  it('drops a read that resolves after switching recordings', async () => {
    let resolve: (v: unknown) => void = () => {};
    read.mockReturnValueOnce(new Promise((r) => { resolve = r; }));
    const { id, live } = setup();
    id.value = 'b';
    await nextTick();
    resolve(view({ segments: [seg('from a')] }));
    await flush();
    expect(live.segments.value).toEqual([]);
    expect(read).toHaveBeenLastCalledWith('b', 0);
  });

  it('starts over when a new session begins on the same recording', async () => {
    read.mockResolvedValueOnce(view({ segments: [seg('old')] }));
    const { live } = setup();
    await flush();
    read.mockResolvedValueOnce(view({ session: 2 }));
    read.mockResolvedValueOnce(view({ session: 2, segments: [seg('new')] }));
    handler.fire!({ payload: 'a' });
    await flush();
    expect(live.segments.value.map((s) => s.text)).toEqual(['new']);
  });

  it('unlistens with its scope', async () => {
    const { scope } = setup();
    await flush();
    scope.stop();
    expect(unlisten).toHaveBeenCalled();
  });
});
