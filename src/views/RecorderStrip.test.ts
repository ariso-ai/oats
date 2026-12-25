// @vitest-environment jsdom
import { describe, it, expect, vi, beforeEach } from 'vitest';
import { mount, flushPromises } from '@vue/test-utils';

// In-test event bus standing in for Tauri's app-wide events.
type EventHandler = (e: { payload: unknown }) => void;
const eventHandlers = new Map<string, EventHandler[]>();
const emitEvent = vi.fn(() => Promise.resolve());
vi.mock('@tauri-apps/api/event', () => ({
  listen: (name: string, cb: EventHandler) => {
    const arr = eventHandlers.get(name) ?? [];
    arr.push(cb);
    eventHandlers.set(name, arr);
    return Promise.resolve(() => {});
  },
  emit: (...a: unknown[]) => emitEvent(...a),
}));

import RecorderStrip from './RecorderStrip.vue';

function sendState(payload: Record<string, unknown>): void {
  for (const cb of eventHandlers.get('recorder://state') ?? []) cb({ payload });
}

const recording = (over: Record<string, unknown> = {}) => ({
  bars: [0.2, 0.8, 0.1],
  durationSeconds: 65,
  isPaused: false,
  phase: 'recording',
  ...over,
});

beforeEach(() => {
  vi.clearAllMocks();
  eventHandlers.clear();
});

describe('RecorderStrip', () => {
  it('renders nothing until a recorder state event arrives', async () => {
    const wrapper = mount(RecorderStrip);
    await flushPromises();
    expect(wrapper.find('.strip').exists()).toBe(false);
  });

  it('shows 3 bars and the timer while recording', async () => {
    const wrapper = mount(RecorderStrip, { props: { meetingId: '42' } });
    await flushPromises();
    sendState(recording({ meetingId: 42 }));
    await flushPromises();
    expect(wrapper.findAll('.bar')).toHaveLength(3);
    expect(wrapper.find('.timer').text()).toBe('01:05');
  });

  it('pause button emits the tray pause event; resume when paused', async () => {
    const wrapper = mount(RecorderStrip, { props: { meetingId: '42' } });
    await flushPromises();
    sendState(recording({ meetingId: 42 }));
    await flushPromises();
    await wrapper.find('.pause-btn').trigger('click');
    expect(emitEvent).toHaveBeenCalledWith('tray://pause-recording');

    sendState(recording({ meetingId: 42, isPaused: true }));
    await flushPromises();
    await wrapper.find('.pause-btn').trigger('click');
    expect(emitEvent).toHaveBeenCalledWith('tray://resume-recording');
  });

  it('reports a silent microphone only while capturing', async () => {
    const wrapper = mount(RecorderStrip, { props: { meetingId: '42' } });
    await flushPromises();
    sendState(recording({ meetingId: 42, micSilent: true }));
    await flushPromises();
    expect(wrapper.emitted('mic-silent')?.at(-1)).toEqual([true]);

    sendState(recording({ meetingId: 42, micSilent: true, phase: 'uploading' }));
    await flushPromises();
    expect(wrapper.emitted('mic-silent')?.at(-1)).toEqual([false]);
  });

  it('stop button emits the tray stop event', async () => {
    const wrapper = mount(RecorderStrip, { props: { meetingId: '42' } });
    await flushPromises();
    sendState(recording({ meetingId: 42 }));
    await flushPromises();
    await wrapper.find('.stop-btn').trigger('click');
    expect(emitEvent).toHaveBeenCalledWith('tray://stop-recording');
  });

  // An unattached session's upload outcome has no row to dock on and no other
  // place in the library to surface, so it shows wherever the user is — unlike
  // its live phases, which never dock (see the #318 tests below).
  it('shows the uploading spinner, then the success check', async () => {
    const wrapper = mount(RecorderStrip);
    await flushPromises();
    sendState(recording({ phase: 'uploading' }));
    await flushPromises();
    expect(wrapper.find('.spinner').exists()).toBe(true);

    sendState(recording({ phase: 'success' }));
    await flushPromises();
    expect(wrapper.find('.status-icon.ok').exists()).toBe(true);
  });

  it('shows an initializing state before capture becomes active', async () => {
    const wrapper = mount(RecorderStrip, { props: { meetingId: '42' } });
    await flushPromises();

    sendState(recording({ meetingId: 42, phase: 'starting', bars: [], durationSeconds: 0 }));
    await flushPromises();

    expect(wrapper.find('.spinner').exists()).toBe(true);
    expect(wrapper.text()).toContain('Starting recording');
    expect(wrapper.emitted('recording-active')?.at(-1)).toEqual([false]);
    expect(wrapper.emitted('recording-phase')?.at(-1)).toEqual(['starting']);
  });

  it('hides after a closed phase', async () => {
    const wrapper = mount(RecorderStrip, { props: { meetingId: '42' } });
    await flushPromises();
    sendState(recording({ meetingId: 42 }));
    await flushPromises();
    expect(wrapper.find('.strip').exists()).toBe(true);

    sendState(recording({ meetingId: 42, phase: 'closed' }));
    await flushPromises();
    expect(wrapper.find('.strip').exists()).toBe(false);
  });

  it('shows only when the displayed meeting is the one being recorded', async () => {
    const wrapper = mount(RecorderStrip, { props: { meetingId: '42' } });
    await flushPromises();
    sendState(recording({ meetingId: 42 }));
    await flushPromises();
    expect(wrapper.find('.strip').exists()).toBe(true);

    await wrapper.setProps({ meetingId: '7' });
    expect(wrapper.find('.strip').exists()).toBe(false);

    await wrapper.setProps({ meetingId: null });
    expect(wrapper.find('.strip').exists()).toBe(false);
  });

  // #318: a recording that belongs to no meeting (an Ariso auto-recording that
  // matched no calendar event) must never dock — docking it above whichever
  // meeting is on screen reads as "this meeting is being recorded".
  it('never docks a recording with no meeting id at all', async () => {
    const wrapper = mount(RecorderStrip, { props: { meetingId: '7' } });
    await flushPromises();
    sendState(recording({ meetingId: null, localRecordingId: null }));
    await flushPromises();
    expect(wrapper.find('.strip').exists()).toBe(false);

    // Not on any other meeting either, nor on the empty detail pane.
    await wrapper.setProps({ meetingId: '9' });
    expect(wrapper.find('.strip').exists()).toBe(false);

    await wrapper.setProps({ meetingId: null });
    expect(wrapper.find('.strip').exists()).toBe(false);
  });

  // The same unattached state resolves into a real id mid-session (a local
  // recording finishing its append/new decision) — the strip must dock then.
  it('docks as soon as an unattached recording resolves its id', async () => {
    const id = '2026-06-02T14-30-05Z';
    const wrapper = mount(RecorderStrip, { props: { meetingId: id } });
    await flushPromises();
    sendState(recording({ meetingId: null, localRecordingId: null }));
    await flushPromises();
    expect(wrapper.find('.strip').exists()).toBe(false);

    sendState(recording({ meetingId: null, localRecordingId: id }));
    await flushPromises();
    expect(wrapper.find('.strip').exists()).toBe(true);
  });

  it('pins a local recording to its (future) recording row', async () => {
    const id = '2026-06-02T14-30-05Z';
    const wrapper = mount(RecorderStrip, { props: { meetingId: id } });
    await flushPromises();
    sendState(recording({ meetingId: null, localRecordingId: id }));
    await flushPromises();
    expect(wrapper.find('.strip').exists()).toBe(true);

    await wrapper.setProps({ meetingId: '7' });
    expect(wrapper.find('.strip').exists()).toBe(false);

    await wrapper.setProps({ meetingId: null });
    expect(wrapper.find('.strip').exists()).toBe(false);
  });

  it('reports the local recording id to its parent', async () => {
    const id = '2026-06-02T14-30-05Z';
    const wrapper = mount(RecorderStrip, { props: { meetingId: null } });
    await flushPromises();
    sendState(recording({ meetingId: null, localRecordingId: id }));
    await flushPromises();
    expect(wrapper.emitted('recording-change')?.at(-1)).toEqual([id]);
  });

  it('reports the recorded meeting id to its parent, and null when over', async () => {
    const wrapper = mount(RecorderStrip, { props: { meetingId: null } });
    await flushPromises();
    sendState(recording({ meetingId: 42 }));
    await flushPromises();
    expect(wrapper.emitted('recording-change')?.at(-1)).toEqual(['42']);

    sendState(recording({ meetingId: 42, phase: 'closed' }));
    await flushPromises();
    expect(wrapper.emitted('recording-change')?.at(-1)).toEqual([null]);
  });

  it('reports active recording to its parent, and inactive once not recording', async () => {
    const wrapper = mount(RecorderStrip, { props: { meetingId: null } });
    await flushPromises();

    sendState(recording({ meetingId: 42 }));
    await flushPromises();
    expect(wrapper.emitted('recording-active')?.at(-1)).toEqual([true]);

    // Stopped but the failed pill keeps heartbeating — the row must no longer
    // read as actively recording (no lingering red dot).
    sendState(recording({ meetingId: 42, phase: 'failed' }));
    await flushPromises();
    expect(wrapper.emitted('recording-active')?.at(-1)).toEqual([false]);

    // Uploading and success are likewise not "recording".
    sendState(recording({ meetingId: 42, phase: 'uploading' }));
    await flushPromises();
    expect(wrapper.emitted('recording-active')?.at(-1)).toEqual([false]);
  });

  it('clears itself when state broadcasts stop (recorder died without closing)', async () => {
    vi.useFakeTimers();
    const wrapper = mount(RecorderStrip, { props: { meetingId: '42' } });
    await flushPromises();
    sendState(recording({ meetingId: 42 }));
    await vi.advanceTimersByTimeAsync(2000);
    expect(wrapper.find('.strip').exists()).toBe(true);

    // Heartbeats keep it alive…
    sendState(recording({ meetingId: 42 }));
    await vi.advanceTimersByTimeAsync(2000);
    expect(wrapper.find('.strip').exists()).toBe(true);

    // …but silence means the recorder is gone.
    await vi.advanceTimersByTimeAsync(5000);
    expect(wrapper.find('.strip').exists()).toBe(false);
    vi.useRealTimers();
  });
});
