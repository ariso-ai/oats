import { beforeEach, describe, expect, it, vi } from 'vitest';

const { start, push, stop } = vi.hoisted(() => ({
  start: vi.fn((_id: string, _appended: boolean) => Promise.resolve()),
  push: vi.fn((_id: string, _pcm: Int16Array) => Promise.resolve()),
  stop: vi.fn((_id: string) => Promise.resolve()),
}));
vi.mock('../tauri', () => ({
  local: { liveTranscriptStart: start, liveTranscriptPush: push, liveTranscriptStop: stop },
}));

const liveEnabled = vi.hoisted(() => vi.fn());
vi.mock('./useTranscriptSettings', () => ({ isLiveTranscriptEnabled: liveEnabled }));

import { createDownmixer, createLiveTranscriptFeed } from './liveTranscriptFeed';

const flush = () => new Promise((r) => setTimeout(r, 0));
const second = (value = 100) => new Int16Array(44100).fill(value);

beforeEach(() => {
  vi.resetAllMocks();
  liveEnabled.mockResolvedValue(true);
  start.mockResolvedValue(undefined);
  push.mockResolvedValue(undefined);
  stop.mockResolvedValue(undefined);
});

describe('createDownmixer', () => {
  it('yields exactly 16000 samples a second across uneven frames', () => {
    const downmix = createDownmixer();
    let total = 0;
    for (let i = 0; i < 441; i++) total += downmix(new Int16Array(1000), null).length;
    expect(total).toBe(160000);
  });

  it('averages mic and system, and passes a single source through', () => {
    const mic = new Int16Array(100).fill(1000);
    const system = new Int16Array(100).fill(3000);
    expect(new Set(createDownmixer()(mic, system))).toEqual(new Set([2000]));
    expect(new Set(createDownmixer()(null, system))).toEqual(new Set([3000]));
  });
});

describe('createLiveTranscriptFeed', () => {
  it('keeps audio recorded while the session starts, then sends it', async () => {
    let ready = () => {};
    start.mockReturnValueOnce(new Promise((r) => { ready = r; }));
    const feed = createLiveTranscriptFeed('r', true);
    await flush();
    expect(start).toHaveBeenCalledWith('r', true);
    feed.write(second(), null);
    await flush();
    expect(push).not.toHaveBeenCalled();
    ready();
    await flush();
    expect(push.mock.calls[0][1]).toHaveLength(16000);
  });

  it('sends one batch at a time, so audio cannot arrive out of order', async () => {
    const feed = createLiveTranscriptFeed('r', false);
    await flush();
    let release = () => {};
    push.mockReturnValueOnce(new Promise((r) => { release = r; }));
    feed.write(second(1), null);
    feed.write(second(2), null);
    feed.write(second(3), null);
    await flush();
    expect(push).toHaveBeenCalledTimes(1);
    release();
    await flush();
    expect(push).toHaveBeenCalledTimes(2);
    expect(push.mock.calls[1][1]).toHaveLength(32000);
    expect(push.mock.calls[1][1][0]).toBe(2);
  });

  it('does nothing when live transcripts are switched off', async () => {
    liveEnabled.mockResolvedValue(false);
    const feed = createLiveTranscriptFeed('r', false);
    feed.write(second(), null);
    await flush();
    feed.write(second(), null);
    feed.stop();
    await flush();
    expect(start).not.toHaveBeenCalled();
    expect(push).not.toHaveBeenCalled();
    expect(stop).not.toHaveBeenCalled();
  });

  it('stays on when the setting cannot be read', async () => {
    liveEnabled.mockRejectedValue(new Error('no store'));
    createLiveTranscriptFeed('r', false);
    await flush();
    expect(start).toHaveBeenCalled();
  });

  it('sends the remainder before stopping', async () => {
    const feed = createLiveTranscriptFeed('r', false);
    await flush();
    feed.write(new Int16Array(4410), null);
    feed.stop();
    await flush();
    expect(push.mock.calls[0][1]).toHaveLength(1600);
    expect(stop).toHaveBeenCalledWith('r');
    feed.write(second(), null);
    await flush();
    expect(push).toHaveBeenCalledTimes(1);
  });

  it.each([['start', start], ['push', push]])('goes quiet after a failed %s', async (_n, fn) => {
    const err = vi.spyOn(console, 'error').mockImplementation(() => {});
    fn.mockRejectedValueOnce(new Error('no model'));
    const feed = createLiveTranscriptFeed('r', false);
    await flush();
    feed.write(second(), null);
    await flush();
    const calls = push.mock.calls.length;
    feed.write(second(), null);
    feed.stop();
    await flush();
    expect(push).toHaveBeenCalledTimes(calls);
    expect(err).toHaveBeenCalledTimes(1);
    err.mockRestore();
  });
});
