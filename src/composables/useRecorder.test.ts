// @vitest-environment jsdom
import { describe, it, expect, vi, beforeEach, afterEach } from 'vitest';

// Capture every Int16Array passed to encodeBuffer so tests can assert that
// real mic data reached the encoder.  Hoisted so the mock factory can close
// over it before any import resolves.
const encodeCalls = vi.hoisted((): Int16Array[] => []);
// Lets tests control the length and byte value of each encodeBuffer() output,
// so a straddling-entry slice (which needs multi-byte entries to be
// distinguishable from an aligned one) is exercisable. Reset in beforeEach.
const encodeByteLength = vi.hoisted(() => ({ value: 1 }));
const encodeFillByte = vi.hoisted(() => ({ value: 0x01 }));
const platformCapabilities = vi.hoisted((): {
  value: {
    os: 'macos' | 'windows';
    systemAudio: { supported: boolean; settingsUrl: string | null };
  };
} => ({
  value: {
    os: 'macos',
    systemAudio: { supported: false, settingsUrl: null },
  },
}));
const invoke = vi.hoisted(() => vi.fn(async () => undefined));
const resolveAudioInputDeviceId = vi.hoisted(() => vi.fn<() => Promise<string | null>>());

// lamejs does real MP3 work we don't need here; stub the encoder.
// encodeBuffer records its argument and returns a non-empty buffer so that
// blob.size > 0 after stop (and so the recorded samples are inspectable).
vi.mock('@breezystack/lamejs', () => ({
  default: {
    Mp3Encoder: class {
      encodeBuffer(left: Int16Array): Int8Array {
        encodeCalls.push(new Int16Array(left));
        return new Int8Array(encodeByteLength.value).fill(encodeFillByte.value);
      }
      flush(): Int8Array {
        return new Int8Array(0);
      }
    },
  },
}));

vi.mock('@tauri-apps/api/core', () => ({ invoke: (...args: unknown[]) => invoke(...args) }));

// Capture event listeners by name so tests can push synthetic events.
const listeners: Record<string, (e: { payload: string }) => void> = {};
vi.mock('@tauri-apps/api/event', () => ({
  listen: vi.fn(async (name: string, cb: (e: { payload: string }) => void) => {
    listeners[name] = cb;
    return () => { delete listeners[name]; };
  }),
}));

// Mock ../tauri so startMicrophoneCapture / stopMicrophoneCapture are available
// without pulling in the Tauri plugin-store dependency.
vi.mock('../tauri', () => ({
  startMicrophoneCapture: vi.fn(async () => ({ silent: false })),
  stopMicrophoneCapture: vi.fn(async () => {}),
}));
vi.mock('./usePlatformCapabilities', () => ({
  loadPlatformCapabilities: () => Promise.resolve(platformCapabilities.value),
}));
vi.mock('./useAudioInputDevices', () => ({
  resolveAudioInputDeviceId: () => resolveAudioInputDeviceId(),
  SelectedAudioInputUnavailableError: class extends Error {
    name = 'SelectedAudioInputUnavailableError';
  },
}));

import { useRecorder } from './useRecorder';
import { startMicrophoneCapture, stopMicrophoneCapture } from '../tauri';

type AudioProcCb = ((e: unknown) => void) | null;
let lastProcessor: { onaudioprocess: AudioProcCb } | null = null;

class FakeAudioContext {
  destination = {};
  createAnalyser() {
    return {
      frequencyBinCount: 0,
      getByteFrequencyData: () => {},
      connect: () => {},
      disconnect: () => {},
    };
  }
  createMediaStreamSource() {
    return { connect: () => {}, disconnect: () => {} };
  }
  createScriptProcessor() {
    const proc = {
      connect: () => {},
      disconnect: () => {},
      onaudioprocess: null as AudioProcCb,
    };
    lastProcessor = proc;
    return proc;
  }
  createGain() {
    return { gain: { value: 0 }, connect: () => {}, disconnect: () => {} };
  }
  close() {}
}

// Minimal AudioProcessingEvent for the mic-only path.
function fireAudioFrame(): void {
  const samples = new Float32Array(4096);
  lastProcessor?.onaudioprocess?.({
    inputBuffer: { length: 4096, getChannelData: () => samples },
    outputBuffer: { getChannelData: () => new Float32Array(4096) },
  });
}

// Encode n Int16 samples at a fixed peak value as the base64 payload that the
// native backend sends in each 'mic-audio-data' event.
function int16ToBase64(samples: Int16Array): string {
  const bytes = new Uint8Array(samples.buffer);
  let bin = '';
  for (let i = 0; i < bytes.length; i++) bin += String.fromCharCode(bytes[i]);
  return btoa(bin);
}

function pushMicFrame(peak: number, n = 4096): void {
  const s = new Int16Array(n).fill(peak);
  listeners['mic-audio-data']?.({ payload: int16ToBase64(s) });
}

beforeEach(() => {
  lastProcessor = null;
  // Clear captured listeners, encoder call records, and mock call counts.
  for (const k in listeners) delete listeners[k];
  encodeCalls.length = 0;
  encodeByteLength.value = 1;
  encodeFillByte.value = 0x01;
  vi.clearAllMocks();
  resolveAudioInputDeviceId.mockResolvedValue(null);
  platformCapabilities.value = {
    os: 'macos',
    systemAudio: { supported: false, settingsUrl: null },
  };
  Object.defineProperty(window, '__TAURI_INTERNALS__', {
    configurable: true,
    value: {},
  });
  Object.defineProperty(navigator, 'mediaDevices', {
    configurable: true,
    value: {
      getUserMedia: vi.fn(async () => ({
        getTracks: () => [{ stop: vi.fn() }],
      })),
    },
  });
  (globalThis as unknown as { AudioContext: unknown }).AudioContext =
    FakeAudioContext;
});

afterEach(() => {
  delete (window as Window & { __TAURI_INTERNALS__?: unknown }).__TAURI_INTERNALS__;
  vi.useRealTimers();
  vi.restoreAllMocks();
});

describe('useRecorder duration', () => {
  it('rejects system-only capture when it is unsupported', async () => {
    const getUserMedia = vi.mocked(navigator.mediaDevices.getUserMedia);
    const rec = useRecorder();

    await expect(rec.startRecording('system')).rejects.toThrow(
      'System audio recording is not supported',
    );

    expect(getUserMedia).not.toHaveBeenCalled();
    expect(rec.isRecording.value).toBe(false);
  });

  it('tracks wall-clock elapsed time even when interval ticks are throttled', async () => {
    // Fake only the interval; drive Date.now() ourselves to simulate the OS
    // throttling the recorder window's timer in the background.
    vi.useFakeTimers({ toFake: ['setInterval', 'clearInterval'] });
    const t0 = 1_000_000;
    const nowSpy = vi.spyOn(Date, 'now').mockReturnValue(t0);

    const rec = useRecorder();
    await rec.startRecording();

    // 25 minutes of real wall-clock time elapse, but the throttled interval
    // only fires once.
    nowSpy.mockReturnValue(t0 + 25 * 60 * 1000);
    vi.advanceTimersByTime(1000);

    expect(rec.durationSeconds.value).toBe(25 * 60);
  });

  it('advances every second off the audio frame clock without a timer tick', async () => {
    // No fake timers: the interval never fires. The audio callback must keep
    // the display current on its own (it runs even while the window is hidden).
    let now = 1_000_000;
    vi.spyOn(Date, 'now').mockImplementation(() => now);

    const rec = useRecorder();
    await rec.startRecording();

    now += 1_000;
    fireAudioFrame();
    expect(rec.durationSeconds.value).toBe(1);

    now += 1_000;
    fireAudioFrame();
    expect(rec.durationSeconds.value).toBe(2);
  });

  it('excludes paused time from the elapsed duration', async () => {
    vi.useFakeTimers({ toFake: ['setInterval', 'clearInterval'] });
    let now = 1_000_000;
    vi.spyOn(Date, 'now').mockImplementation(() => now);

    const rec = useRecorder();
    await rec.startRecording();

    now += 10_000; // 10s recorded
    rec.pauseRecording();
    now += 60_000; // 60s paused — must not count
    rec.resumeRecording();
    now += 5_000; // 5s more recorded
    vi.advanceTimersByTime(1000);

    expect(rec.durationSeconds.value).toBe(15);
  });

  it('freezes the displayed duration while paused', async () => {
    vi.useFakeTimers({ toFake: ['setInterval', 'clearInterval'] });
    let now = 1_000_000;
    vi.spyOn(Date, 'now').mockImplementation(() => now);

    const rec = useRecorder();
    await rec.startRecording();

    now += 8_000;
    rec.pauseRecording();
    vi.advanceTimersByTime(1000);
    expect(rec.durationSeconds.value).toBe(8);

    now += 30_000; // still paused
    vi.advanceTimersByTime(1000);
    expect(rec.durationSeconds.value).toBe(8);
  });
});

describe('useRecorder mic native capture', () => {
  it('drains mic-audio-data events and encodes them as PCM', async () => {
    const rec = useRecorder();
    await rec.startRecording('mic');

    // The native backend was engaged, not getUserMedia.
    expect(startMicrophoneCapture).toHaveBeenCalledOnce();

    // Push a mic audio frame via the native backend event.
    pushMicFrame(8000);

    // Trigger onaudioprocess, which drains micAudioBuffer and feeds the encoder.
    fireAudioFrame();

    // Encoder was fed with the actual mic samples: at least one encodeBuffer
    // call must contain a non-zero value, proving the native event →
    // micAudioBuffer → drainMic → encodeBuffer path carried the 8000-valued
    // samples (not just zero-filled silence).
    expect(encodeCalls.some(buf => buf.some(v => v !== 0))).toBe(true);

    // Blob is also non-empty (encoder returned a byte).
    const blob = await rec.stopRecording();
    expect(blob.size).toBeGreaterThan(0);
    expect(resolveAudioInputDeviceId).not.toHaveBeenCalled();
  });

  it('pauses immediately and preserves captured audio after a native runtime failure', async () => {
    const rec = useRecorder();
    await rec.startRecording('mic');
    pushMicFrame(8000);
    fireAudioFrame();
    expect(encodeCalls).toHaveLength(1);

    listeners['microphone-capture-error']?.({ payload: 'selected microphone disconnected' });

    expect(rec.error.value).toBe('selected microphone disconnected');
    expect(rec.isPaused.value).toBe(true);
    expect(rec.isRecording.value).toBe(true);
    fireAudioFrame();
    expect(encodeCalls).toHaveLength(1);

    const blob = await rec.stopRecording();
    expect(blob.size).toBeGreaterThan(0);
    expect(stopMicrophoneCapture).toHaveBeenCalledOnce();
    expect(listeners['microphone-capture-error']).toBeUndefined();
  });

  it('rejects startup if native capture fails after ready but before setup completes', async () => {
    platformCapabilities.value = {
      os: 'windows',
      systemAudio: { supported: true, settingsUrl: 'ms-settings:sound' },
    };
    vi.mocked(startMicrophoneCapture).mockImplementationOnce(async () => {
      listeners['microphone-capture-error']?.({ payload: 'microphone ended during setup' });
      return { silent: false };
    });
    const rec = useRecorder();

    await expect(rec.startRecording('mic_and_system')).rejects.toThrow(
      'microphone ended during setup',
    );

    expect(rec.isRecording.value).toBe(false);
    expect(stopMicrophoneCapture).toHaveBeenCalledOnce();
    expect(invoke).toHaveBeenCalledWith('stop_system_audio_capture');
  });

  it('uses native WASAPI microphone capture on Windows', async () => {
    platformCapabilities.value = {
      os: 'windows',
      systemAudio: { supported: false, settingsUrl: 'ms-settings:sound' },
    };
    const rec = useRecorder();

    await rec.startRecording('mic');

    expect(startMicrophoneCapture).toHaveBeenCalledWith(undefined);
    expect(navigator.mediaDevices.getUserMedia).not.toHaveBeenCalled();
    await rec.stopRecording();
  });

  it('uses the selected Windows input for a new recording', async () => {
    platformCapabilities.value = {
      os: 'windows',
      systemAudio: { supported: false, settingsUrl: 'ms-settings:sound' },
    };
    resolveAudioInputDeviceId.mockResolvedValue('usb-mic');
    const rec = useRecorder();

    await rec.startRecording('mic');

    expect(startMicrophoneCapture).toHaveBeenCalledWith('usb-mic');
    expect(navigator.mediaDevices.getUserMedia).not.toHaveBeenCalled();
    await rec.stopRecording();
  });

  it('records from a silent microphone and clears the flag once sound arrives', async () => {
    platformCapabilities.value = {
      os: 'windows',
      systemAudio: { supported: false, settingsUrl: 'ms-settings:sound' },
    };
    vi.mocked(startMicrophoneCapture).mockResolvedValueOnce({ silent: true });
    const rec = useRecorder();

    await rec.startRecording('mic');
    expect(rec.isRecording.value).toBe(true);
    expect(rec.micSilent.value).toBe(true);

    pushMicFrame(0);
    expect(rec.micSilent.value).toBe(true);
    pushMicFrame(500);
    expect(rec.micSilent.value).toBe(false);
    await rec.stopRecording();
  });

  it('does not carry the silent flag past the end of a recording', async () => {
    platformCapabilities.value = {
      os: 'windows',
      systemAudio: { supported: false, settingsUrl: 'ms-settings:sound' },
    };
    vi.mocked(startMicrophoneCapture).mockResolvedValueOnce({ silent: true });
    const rec = useRecorder();
    await rec.startRecording('mic');
    await rec.stopRecording();
    expect(rec.micSilent.value).toBe(false);
  });

  it('does not silently fall back if the selected input disconnects during start', async () => {
    platformCapabilities.value = {
      os: 'windows',
      systemAudio: { supported: false, settingsUrl: 'ms-settings:sound' },
    };
    resolveAudioInputDeviceId.mockResolvedValue('usb-mic');
    vi.mocked(startMicrophoneCapture).mockRejectedValueOnce(
      'selected microphone is unavailable',
    );
    const rec = useRecorder();

    await expect(rec.startRecording('mic')).rejects.toBe(
      'selected microphone is unavailable',
    );

    expect(startMicrophoneCapture).toHaveBeenCalledOnce();
    expect(startMicrophoneCapture).toHaveBeenCalledWith('usb-mic');
    expect(navigator.mediaDevices.getUserMedia).not.toHaveBeenCalled();
  });

  it('does not turn microphone permission denial into a default-device fallback', async () => {
    platformCapabilities.value = {
      os: 'windows',
      systemAudio: { supported: false, settingsUrl: 'ms-settings:sound' },
    };
    resolveAudioInputDeviceId.mockResolvedValue('usb-mic');
    vi.mocked(startMicrophoneCapture).mockRejectedValueOnce(
      'initialize Windows microphone capture: access denied',
    );
    const rec = useRecorder();

    await expect(rec.startRecording('mic')).rejects.toContain('access denied');
    expect(startMicrophoneCapture).toHaveBeenCalledOnce();
    expect(navigator.mediaDevices.getUserMedia).not.toHaveBeenCalled();
  });

  it('initializes Windows microphone and system audio concurrently', async () => {
    platformCapabilities.value = {
      os: 'windows',
      systemAudio: { supported: true, settingsUrl: 'ms-settings:sound' },
    };
    let resolveMic!: (start: { silent: boolean }) => void;
    vi.mocked(startMicrophoneCapture).mockImplementationOnce(
      () => new Promise((resolve) => { resolveMic = resolve; }),
    );
    const rec = useRecorder();

    const starting = rec.startRecording('mic_and_system');
    await vi.waitFor(() => {
      expect(startMicrophoneCapture).toHaveBeenCalledOnce();
      expect(invoke).toHaveBeenCalledWith('start_system_audio_capture');
    });

    resolveMic({ silent: false });
    await starting;
    await rec.stopRecording();
  });
});

describe('checkpoint slicing', () => {
  it('reports the encoded byte length and slices from an offset', async () => {
    const rec = useRecorder();
    await rec.startRecording('mic');
    // The stubbed encoder emits one byte per frame.
    fireAudioFrame();
    fireAudioFrame();
    fireAudioFrame();
    expect(rec.encodedByteLength()).toBe(3);

    const first = rec.sliceFrom(0);
    expect(first.bytes.length).toBe(3);
    expect(first.endByte).toBe(3);

    fireAudioFrame();
    fireAudioFrame();
    const next = rec.sliceFrom(first.endByte);
    expect(next.bytes.length).toBe(2);
    expect(next.endByte).toBe(5);
  });

  // The invariant Rust depends on: consecutive slices partition the encoded
  // stream with no gap and no overlap, so the bytes appended to the vault
  // attachment reconstruct the recording exactly.
  it('partitions the stream across consecutive slices', async () => {
    const rec = useRecorder();
    await rec.startRecording('mic');
    for (let i = 0; i < 4; i++) fireAudioFrame();
    const a = rec.sliceFrom(0);
    for (let i = 0; i < 3; i++) fireAudioFrame();
    const b = rec.sliceFrom(a.endByte);

    expect(a.bytes.length + b.bytes.length).toBe(rec.encodedByteLength());
    expect(b.endByte).toBe(7);
  });

  it('returns an empty slice when nothing new has been encoded', async () => {
    const rec = useRecorder();
    await rec.startRecording('mic');
    fireAudioFrame();
    fireAudioFrame();
    const all = rec.sliceFrom(0);
    const again = rec.sliceFrom(all.endByte);
    expect(again.bytes.length).toBe(0);
    expect(again.endByte).toBe(2);
  });

  // A naive element-wise byte slicer would pass every test above identically,
  // since 1-byte entries make aligned and mid-entry offsets indistinguishable.
  // Multi-byte entries expose the real boundary-respecting behavior.
  it('includes a straddling entry whole, reporting a startByte before the requested offset', async () => {
    encodeByteLength.value = 3;
    const rec = useRecorder();
    await rec.startRecording('mic');
    fireAudioFrame(); // entry 1: bytes [0, 3)
    fireAudioFrame(); // entry 2: bytes [3, 6)
    expect(rec.encodedByteLength()).toBe(6);

    // 4 lands inside entry 2 (3–6): the entry must be returned whole, not
    // split, and the reported startByte must reflect where it truly begins.
    const result = rec.sliceFrom(4);
    expect(result.startByte).toBe(3);
    expect(result.bytes.length).toBe(3);
    expect(result.endByte).toBe(6);
  });

  it('partitions a multi-byte-entry stream across chained aligned calls', async () => {
    encodeByteLength.value = 3;
    const rec = useRecorder();
    await rec.startRecording('mic');
    fireAudioFrame();
    fireAudioFrame();
    const a = rec.sliceFrom(0);
    expect(a.startByte).toBe(0);
    expect(a.bytes.length).toBe(6);
    expect(a.endByte).toBe(6);

    fireAudioFrame();
    const b = rec.sliceFrom(a.endByte);
    expect(b.startByte).toBe(6);
    expect(b.bytes.length).toBe(3);
    expect(b.endByte).toBe(9);

    // No gap, no overlap: the two slices reconstruct the whole stream.
    expect(a.bytes.length + b.bytes.length).toBe(rec.encodedByteLength());
  });

  it('preserves bytes >= 0x80 through the Int8Array -> Uint8Array conversion', async () => {
    // 0xFF is -1 as a signed Int8, and is how real MP3 frame headers start
    // (0xFFFB...). A signed-aware bug would yield 0 or a negative-derived
    // value instead of 255 in the returned Uint8Array.
    encodeFillByte.value = 0xff;
    const rec = useRecorder();
    await rec.startRecording('mic');
    fireAudioFrame();

    const result = rec.sliceFrom(0);
    expect(result.bytes[0]).toBe(255);
  });
});

describe('frame sink', () => {
  it('receives the recorded PCM, and a throwing sink never stops the recording', async () => {
    const err = vi.spyOn(console, 'error').mockImplementation(() => {});
    const r = useRecorder();
    const frames: Array<[Int16Array | null, Int16Array | null]> = [];
    r.setFrameSink((mic, system) => frames.push([mic, system]));
    await r.startRecording('mic');
    pushMicFrame(8000);
    fireAudioFrame();
    expect(frames).toHaveLength(1);
    expect(frames[0][0]![0]).toBe(8000);
    expect(frames[0][1]).toBeNull();

    const sink = vi.fn(() => { throw new Error('boom'); });
    r.setFrameSink(sink);
    fireAudioFrame();
    fireAudioFrame();
    expect(sink).toHaveBeenCalledTimes(1);
    expect(encodeCalls).toHaveLength(3);
    await r.stopRecording();
    err.mockRestore();
  });
});
