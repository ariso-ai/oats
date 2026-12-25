import { ref, type Ref } from 'vue';
import lamejs from '@breezystack/lamejs';
import { invoke } from '@tauri-apps/api/core';
import { listen, type UnlistenFn } from '@tauri-apps/api/event';
import { loadPlatformCapabilities } from './usePlatformCapabilities';
import { startMicrophoneCapture, stopMicrophoneCapture } from '../tauri';
import { resolveAudioInputDeviceId } from './useAudioInputDevices';

export type { RecordingMode } from '../views/recordingSettings';
import type { RecordingMode } from '../views/recordingSettings';

function isTauriRuntime(): boolean {
  return (
    typeof window !== 'undefined' &&
    ('__TAURI__' in window || '__TAURI_INTERNALS__' in window)
  );
}

// Peak (absolute Int16) below which a frame counts as "no sound activity".
// ~0.01 of full scale (32768) — above the noise floor, below real speech.
const SILENCE_LEVEL = 300;

export function useRecorder() {
  const isRecording: Ref<boolean> = ref(false);
  const isPaused: Ref<boolean> = ref(false);
  const error: Ref<string | null> = ref(null);
  const durationSeconds: Ref<number> = ref(0);
  const startedAt: Ref<string | null> = ref(null);
  // Starts disabled until the native snapshot arrives so browser previews and
  // failed IPC cannot accidentally enter the privileged system-audio path.
  // Permission state is checked later by the native capture command.
  const systemAudioSupported: Ref<boolean> = ref(false);
  // Wall-clock of the last frame that carried real sound, for the silence
  // backstop. Seeded on start and reset on resume so paused gaps don't count.
  const lastSoundAt: Ref<number> = ref(Date.now());
  // Analyser spectrum (0–1 per bin) sampled once per audio frame (~10/s).
  // Unlike a rAF-driven loop, this keeps updating while the window is hidden,
  // so it can drive waveform mirrors in other windows.
  const frameLevels: Ref<number[]> = ref([]);

  let audioContext: AudioContext | null = null;
  let micStream: MediaStream | null = null;
  let micSource: MediaStreamAudioSourceNode | null = null;
  let processor: ScriptProcessorNode | null = null;
  let analyserNode: AnalyserNode | null = null;
  // Silent sink keeps the Web Audio graph pulling (so the ScriptProcessor fires)
  // without playing the captured audio through the speakers.
  let systemGain: GainNode | null = null;
  let mp3Encoder: lamejs.Mp3Encoder | null = null;
  let mp3Chunks: Int8Array[] = [];
  let timerInterval: ReturnType<typeof setInterval> | null = null;
  // Wall-clock anchors for the elapsed-time display. The duration is derived
  // from these on each tick rather than incremented per tick, so a throttled
  // timer (the recorder window runs in the background while the user is in
  // their meeting app, and the OS slows its JS timers) can't lose real time.
  let recordingStartMs = 0;
  let pausedAccumMs = 0;
  let pausedAtMs: number | null = null;

  // System audio state
  let systemAudioActive = false;
  let systemAudioUnlisten: UnlistenFn | null = null;
  // Ring buffer for incoming system audio (16kHz Int16 PCM)
  let systemAudioBuffer: Int16Array = new Int16Array(0);

  // Mic audio state (native capture, 44.1kHz mono Int16 PCM)
  let micAudioActive = false;
  let micAudioUnlisten: UnlistenFn | null = null;
  let micCaptureErrorUnlisten: UnlistenFn | null = null;
  let pendingMicCaptureError: string | null = null;
  let micUsesNativeCapture = false;
  /** Capturing, but the microphone has sent only digital silence so far. */
  const micSilent = ref(false);
  // Ring buffer for incoming mic audio (already 44.1kHz — no resample needed)
  let micAudioBuffer: Int16Array = new Int16Array(0);

  // Receives each recorded frame's 44.1 kHz PCM (mic and/or system) alongside
  // the encoder, for the live transcript. Null when nothing is listening.
  let frameSink: ((mic: Int16Array | null, system: Int16Array | null) => void) | null = null;

  function setFrameSink(sink: typeof frameSink): void {
    frameSink = sink;
  }

  function getAnalyser(): AnalyserNode | null {
    return analyserNode;
  }

  // Recompute the elapsed-time display from wall-clock, subtracting paused
  // gaps (including any in-progress pause). Called both from the timer and
  // from the audio frame callback — the latter fires ~10/s even while the
  // window is backgrounded, so the display ticks every second even when the
  // OS throttles the JS timer below 1 Hz.
  function recomputeDuration(): void {
    if (!recordingStartMs) return;
    const now = Date.now();
    const pausedSoFar =
      pausedAccumMs + (pausedAtMs !== null ? now - pausedAtMs : 0);
    durationSeconds.value = Math.max(
      0,
      Math.floor((now - recordingStartMs - pausedSoFar) / 1000)
    );
  }

  /**
   * Resample Int16 PCM from srcRate to dstRate using linear interpolation.
   */
  function resampleInt16(
    src: Int16Array,
    srcRate: number,
    dstRate: number
  ): Int16Array {
    if (srcRate === dstRate) return src;
    const ratio = srcRate / dstRate;
    const outLen = Math.round(src.length / ratio);
    const out = new Int16Array(outLen);
    for (let i = 0; i < outLen; i++) {
      const srcIdx = i * ratio;
      const lo = Math.floor(srcIdx);
      const hi = Math.min(lo + 1, src.length - 1);
      const frac = srcIdx - lo;
      out[i] = Math.round(src[lo] * (1 - frac) + src[hi] * frac);
    }
    return out;
  }

  /**
   * Drain system audio buffer and resample to match the requested sample count
   * at 44100Hz. Returns an Int16Array of exactly `sampleCount` samples, or
   * null if no system audio is available.
   */
  function drainSystemAudio(sampleCount: number): Int16Array | null {
    if (systemAudioBuffer.length === 0) return null;

    // How many 16kHz samples correspond to `sampleCount` at 44100Hz
    const needed16k = Math.round(sampleCount * (16000 / 44100));
    const available = Math.min(needed16k, systemAudioBuffer.length);

    // Take what we have
    const chunk = systemAudioBuffer.slice(0, available);
    systemAudioBuffer = systemAudioBuffer.slice(available);

    // Resample from 16kHz to 44100Hz
    return resampleInt16(chunk, 16000, 44100);
  }

  /**
   * Drain mic audio buffer (already 44.1kHz — no resample needed).
   * Returns up to `sampleCount` samples, or null if the buffer is empty.
   */
  function drainMic(sampleCount: number): Int16Array | null {
    if (micAudioBuffer.length === 0) return null;
    const available = Math.min(sampleCount, micAudioBuffer.length);
    const chunk = micAudioBuffer.slice(0, available);
    micAudioBuffer = micAudioBuffer.slice(available);
    return chunk;
  }

  async function startRecording(mode?: RecordingMode): Promise<void> {
    error.value = null;
    durationSeconds.value = 0;
    startedAt.value = null;
    mp3Chunks = [];
    systemAudioBuffer = new Int16Array(0);
    micAudioBuffer = new Int16Array(0);
    pendingMicCaptureError = null;

    // Recording modes come from persisted user choices, but capability support
    // comes from the current binary. Intersecting them here is the final guard
    // before native capture rather than trusting Settings to have been opened.
    const caps = await loadPlatformCapabilities();
    systemAudioSupported.value = isTauriRuntime() && caps.systemAudio.supported;
    const useSystemAudio = mode === 'mic_and_system' || mode === 'system';
    if (useSystemAudio && !systemAudioSupported.value) {
      throw new Error('System audio recording is not supported by this oats installation');
    }
    const useMic = mode !== 'system';
    if (!useMic && !useSystemAudio) {
      throw new Error('No recording source is available');
    }
    micUsesNativeCapture = useMic && (caps.os === 'macos' || caps.os === 'windows');

    try {
      audioContext = new AudioContext({ sampleRate: 44100 });
      analyserNode = audioContext.createAnalyser();

      const startMic = async (): Promise<void> => {
        if (!useMic) return;
        if (micUsesNativeCapture) {
          // Register first so no frames from the native HAL/WASAPI source are lost.
          micAudioUnlisten = await listen<string>('mic-audio-data', (event) => {
            if (isPaused.value) return;
            const binary = atob(event.payload);
            const bytes = new Uint8Array(binary.length);
            for (let i = 0; i < binary.length; i++) bytes[i] = binary.charCodeAt(i);
            const samples = new Int16Array(bytes.buffer);
            const merged = new Int16Array(micAudioBuffer.length + samples.length);
            merged.set(micAudioBuffer);
            merged.set(samples, micAudioBuffer.length);
            micAudioBuffer = merged;
            if (micSilent.value && samples.some((sample) => sample !== 0)) micSilent.value = false;
          });
          micCaptureErrorUnlisten = await listen<string>(
            'microphone-capture-error',
            (event) => {
              const message = event.payload || 'Microphone capture stopped unexpectedly';
              pendingMicCaptureError = message;
              error.value = message;
              // Preserve every encoded frame, but stop the audio clock before
              // it can keep turning an ended native stream into zero-filled
              // MP3 frames. WaveformView observes the error and finalizes the
              // partial recording through the normal stop path.
              pauseRecording();
            },
          );
          const selectedDeviceId = caps.os === 'windows'
            ? await resolveAudioInputDeviceId()
            : null;
          try {
            // macOS uses its HAL default-input path. Windows passes the native
            // endpoint ID selected in Settings, or undefined for System default.
            const { silent } = await startMicrophoneCapture(selectedDeviceId ?? undefined);
            micSilent.value = silent;
            micAudioActive = true;
          } catch (captureError) {
            micAudioUnlisten?.();
            micAudioUnlisten = null;
            micCaptureErrorUnlisten?.();
            micCaptureErrorUnlisten = null;
            throw captureError;
          }
        } else {
          // Unsupported preview targets keep the browser fallback, but both
          // shipped desktop platforms use native microphone capture.
          const audio: MediaTrackConstraints = {
            echoCancellation: false,
            noiseSuppression: false,
            autoGainControl: false,
          };
          micStream = await navigator.mediaDevices.getUserMedia({ audio });
          micSource = audioContext.createMediaStreamSource(micStream);
          micSource.connect(analyserNode);
        }
      };

      const startSystemAudio = async (): Promise<void> => {
        if (!useSystemAudio) return;
        // Subscribe before WASAPI starts so its first PCM frames cannot arrive
        // in the gap between the native command and listener registration.
        systemAudioUnlisten = await listen<string>('system-audio-data', (event) => {
          if (!isRecording.value || isPaused.value) return;

          // Decode base64 → raw bytes → Int16 PCM
          const b64 = event.payload;
          const binary = atob(b64);
          const bytes = new Uint8Array(binary.length);
          for (let i = 0; i < binary.length; i++) {
            bytes[i] = binary.charCodeAt(i);
          }
          const samples = new Int16Array(bytes.buffer);

          // Append to ring buffer
          const merged = new Int16Array(
            systemAudioBuffer.length + samples.length
          );
          merged.set(systemAudioBuffer);
          merged.set(samples, systemAudioBuffer.length);
          systemAudioBuffer = merged;
        });

        try {
          await invoke('start_system_audio_capture');
          systemAudioActive = true;
        } catch (err) {
          systemAudioUnlisten?.();
          systemAudioUnlisten = null;
          throw err;
        }
      };

      if (caps.os === 'windows' && useMic && useSystemAudio) {
        // Windows permission/device setup and WASAPI loopback initialization do
        // not depend on each other. Wait for both to settle so a partial start
        // can always be cleaned up before surfacing either failure.
        const starts = await Promise.allSettled([startMic(), startSystemAudio()]);
        for (const result of starts) {
          if (result.status === 'rejected') throw result.reason;
        }
      } else {
        await startMic();
        await startSystemAudio();
      }

      // A native endpoint can become ready and then fail before a concurrent
      // system-audio start (or this task) finishes. Never publish an active
      // recording backed by an already-ended microphone stream.
      if (pendingMicCaptureError) {
        throw new Error(pendingMicCaptureError);
      }

      // Stereo (ch0 mic, ch1 system) only when mixing both; otherwise mono.
      const channels = useMic && useSystemAudio ? 2 : 1;
      mp3Encoder = new lamejs.Mp3Encoder(channels, 44100, 128);

      // ScriptProcessor to capture PCM samples. Fires whenever it is connected
      // to the destination — even with no input (the system-audio-only case).
      processor = audioContext.createScriptProcessor(4096, 1, 1);
      processor.onaudioprocess = (e: AudioProcessingEvent) => {
        // Sample the analyser before the paused/stopped early-return so the
        // waveform mirrors keep moving (matching the local rAF display, which
        // also keeps reading the analyser while paused).
        if (analyserNode) {
          const bins = new Uint8Array(analyserNode.frequencyBinCount);
          analyserNode.getByteFrequencyData(bins);
          frameLevels.value = Array.from(bins, (v) => v / 255);
        }
        // Advance the elapsed-time display off the (un-throttled) audio clock
        // so it ticks every second even when the window's JS timer is slowed.
        recomputeDuration();
        if (!isRecording.value || isPaused.value || !mp3Encoder) return;
        const frame = e.inputBuffer.length;
        let drainPeakRef: Int16Array = new Int16Array(0);

        // Mic channel: drain from the native ring buffer (zero-filled if the
        // mic hasn't started flowing yet). Write the PCM to the processor
        // output so the analyser (and therefore frameLevels / waveform) sees
        // the live mic signal even though the output gain is 0.
        const micInt16 = new Int16Array(frame);
        if (useMic) {
          if (micUsesNativeCapture) {
            const micRaw = drainMic(frame);
            if (micRaw) micInt16.set(micRaw);
            const out = e.outputBuffer.getChannelData(0);
            for (let i = 0; i < frame; i++) out[i] = micInt16[i] / 0x8000;
          } else {
            const samples = e.inputBuffer.getChannelData(0);
            for (let i = 0; i < samples.length; i++) {
              const sample = Math.max(-1, Math.min(1, samples[i]));
              micInt16[i] = sample < 0 ? sample * 0x8000 : sample * 0x7fff;
            }
          }
        }

        let mp3buf: Int8Array;
        if (useMic && useSystemAudio) {
          // Drain system audio buffer, padded/trimmed to match mic frame size
          const sysRaw = drainSystemAudio(micInt16.length);
          const sysInt16 = new Int16Array(micInt16.length); // zero-filled
          if (sysRaw) {
            sysInt16.set(sysRaw.slice(0, micInt16.length));
          }
          drainPeakRef = sysInt16;
          mp3buf = mp3Encoder.encodeBuffer(micInt16, sysInt16);
        } else if (useSystemAudio) {
          // System-audio-only: mono encode from the ring buffer, and feed the
          // analyser by writing the same samples to the processor output (which
          // routes through analyser → silent gain → destination).
          const sysRaw = drainSystemAudio(frame);
          const sysInt16 = new Int16Array(frame); // zero-filled
          if (sysRaw) {
            sysInt16.set(sysRaw.slice(0, frame));
          }
          drainPeakRef = sysInt16;
          mp3buf = mp3Encoder.encodeBuffer(sysInt16);
          const out = e.outputBuffer.getChannelData(0);
          for (let i = 0; i < frame; i++) out[i] = sysInt16[i] / 0x8000;
        } else {
          // Mic-only mono encode
          mp3buf = mp3Encoder.encodeBuffer(micInt16);
        }

        if (mp3buf.length > 0) {
          mp3Chunks.push(new Int8Array(mp3buf));
        }

        try {
          frameSink?.(useMic ? micInt16 : null, useSystemAudio ? drainPeakRef : null);
        } catch (err) {
          // The recording outranks its live transcript.
          console.error('Live audio sink failed; dropping it', err);
          frameSink = null;
        }

        // Silence backstop: note the time if this frame carried real sound on
        // any active source (mic and/or system).
        let peak = 0;
        for (let i = 0; i < micInt16.length; i++) {
          const a = Math.abs(micInt16[i]);
          if (a > peak) peak = a;
        }
        if (useSystemAudio) {
          const sys = drainPeakRef;
          for (let i = 0; i < sys.length; i++) {
            const a = Math.abs(sys[i]);
            if (a > peak) peak = a;
          }
        }
        if (peak >= SILENCE_LEVEL) {
          lastSoundAt.value = Date.now();
        }
      };

      // Silent graph for all modes: processor → analyser → gain(0) → destination.
      // The zero gain keeps playback silent while the connection to the
      // destination keeps the processor firing. For mic modes the processor's
      // output buffer is written with mic PCM so the analyser sees real signal
      // (drives frameLevels / waveform). For system-only, system PCM is written
      // to the output buffer in onaudioprocess instead.
      systemGain = audioContext.createGain();
      systemGain.gain.value = 0;
      if (useMic && !micUsesNativeCapture) {
        micSource!.connect(processor);
        processor.connect(systemGain);
      } else {
        processor.connect(analyserNode!);
        analyserNode!.connect(systemGain);
      }
      systemGain.connect(audioContext.destination);

      isRecording.value = true;
      isPaused.value = false;
      startedAt.value = new Date().toISOString();
      lastSoundAt.value = Date.now();
      recordingStartMs = Date.now();
      pausedAccumMs = 0;
      pausedAtMs = null;

      // Backstop tick in case audio frames stop flowing; the audio callback
      // drives the per-second updates while recording.
      timerInterval = setInterval(recomputeDuration, 1000);
    } catch (err) {
      error.value = err instanceof Error ? err.message : String(err);
      await cleanup();
      throw err;
    }
  }

  function pauseRecording(): void {
    if (!isRecording.value || isPaused.value) return;
    pausedAtMs = Date.now();
    isPaused.value = true;
  }

  function resumeRecording(): void {
    if (!isRecording.value || !isPaused.value) return;
    // Fold the just-ended pause into the running total so it's excluded from
    // the elapsed duration.
    if (pausedAtMs !== null) {
      pausedAccumMs += Date.now() - pausedAtMs;
      pausedAtMs = null;
    }
    // Reset so the paused interval never counts as silence.
    lastSoundAt.value = Date.now();
    isPaused.value = false;
  }

  async function stopRecording(): Promise<Blob> {
    if (!mp3Encoder) {
      await cleanup();
      return new Blob([], { type: 'audio/mpeg' });
    }

    const remaining = mp3Encoder.flush();
    if (remaining.length > 0) {
      mp3Chunks.push(new Int8Array(remaining));
    }

    const blob = new Blob(mp3Chunks, { type: 'audio/mpeg' });
    await cleanup();
    return blob;
  }

  async function cleanup(): Promise<void> {
    if (timerInterval) {
      clearInterval(timerInterval);
      timerInterval = null;
    }

    // Stop system audio capture
    if (systemAudioActive) {
      try {
        await invoke('stop_system_audio_capture');
      } catch {
        // Already stopped or not available
      }
      systemAudioActive = false;
    }
    if (systemAudioUnlisten) {
      systemAudioUnlisten();
      systemAudioUnlisten = null;
    }
    systemAudioBuffer = new Int16Array(0);

    // Stop native mic capture
    if (micAudioActive) {
      try {
        await stopMicrophoneCapture();
      } catch {
        // Already stopped or not available
      }
      micAudioActive = false;
    }
    if (micAudioUnlisten) {
      micAudioUnlisten();
      micAudioUnlisten = null;
    }
    if (micCaptureErrorUnlisten) {
      micCaptureErrorUnlisten();
      micCaptureErrorUnlisten = null;
    }
    micAudioBuffer = new Int16Array(0);
    pendingMicCaptureError = null;
    micUsesNativeCapture = false;
    micSilent.value = false;

    if (micSource && processor) {
      try {
        micSource.disconnect(processor);
      } catch {
        // Already disconnected
      }
    }
    if (micSource && analyserNode) {
      try {
        micSource.disconnect(analyserNode);
      } catch {
        // Already disconnected
      }
    }

    if (processor) {
      try {
        processor.disconnect();
      } catch {
        // Already disconnected
      }
    }
    if (systemGain) {
      try {
        systemGain.disconnect();
      } catch {
        // Already disconnected
      }
      systemGain = null;
    }
    if (analyserNode) {
      try {
        analyserNode.disconnect();
      } catch {
        // Already disconnected
      }
    }
    processor = null;
    micSource = null;
    analyserNode = null;

    if (micStream) {
      micStream.getTracks().forEach((track) => track.stop());
      micStream = null;
    }

    if (audioContext) {
      try {
        audioContext.close();
      } catch {
        // Already closed
      }
    }
    audioContext = null;

    mp3Encoder = null;
    mp3Chunks = [];
    isRecording.value = false;
    isPaused.value = false;
    frameLevels.value = [];
  }

  /** Total mp3 bytes the encoder has emitted so far this session. */
  function encodedByteLength(): number {
    let total = 0;
    for (const chunk of mp3Chunks) total += chunk.length;
    return total;
  }

  /**
   * The encoded bytes from `startByte` up to the latest WHOLE `mp3Chunks` entry.
   *
   * Slices are cut only at entry boundaries (complete encoder outputs), never at
   * an arbitrary byte, so the bytes handed to `local_checkpoint_recording`
   * always begin on an MP3 frame — which is what lets Rust concatenate them
   * straight onto the vault attachment and measure them with
   * `storage::mp3_duration_ms`. `startByte` normally comes back from Rust as a
   * previous `endByte`, so it is already boundary-aligned, but an entry can
   * straddle it (e.g. Rust reports a partial ingest). Such an entry is included
   * WHOLE rather than split — splitting would hand Rust bytes that don't start
   * on a frame — so the returned `startByte` reflects where the slice actually
   * begins, which may be LESS than the requested `startByte`. Callers must pass
   * the returned `startByte` (not the requested one) on to Rust. When nothing
   * new has been encoded, the requested `startByte` is echoed back unchanged
   * and `endByte` equals the current total, so the caller's offset never
   * regresses.
   */
  function sliceFrom(
    startByte: number
  ): { bytes: Uint8Array; startByte: number; endByte: number } {
    let offset = 0;
    const parts: Int8Array[] = [];
    let resolvedStart = startByte;
    let endByte = startByte;
    let included = false;
    for (const chunk of mp3Chunks) {
      const chunkStart = offset;
      const chunkEnd = offset + chunk.length;
      offset = chunkEnd;
      if (chunkEnd <= startByte) continue; // fully consumed already
      if (!included) {
        resolvedStart = chunkStart;
        included = true;
      }
      parts.push(chunk);
      endByte = chunkEnd;
    }
    if (!included) {
      endByte = offset; // current total — never regress the caller's offset
    }
    let total = 0;
    for (const p of parts) total += p.length;
    const bytes = new Uint8Array(total);
    let written = 0;
    for (const p of parts) {
      bytes.set(new Uint8Array(p.buffer, p.byteOffset, p.length), written);
      written += p.length;
    }
    return { bytes, startByte: resolvedStart, endByte };
  }

  return {
    isRecording,
    isPaused,
    error,
    micSilent,
    durationSeconds,
    startedAt,
    lastSoundAt,
    frameLevels,
    systemAudioSupported,
    getAnalyser,
    setFrameSink,
    startRecording,
    pauseRecording,
    resumeRecording,
    stopRecording,
    encodedByteLength,
    sliceFrom,
  };
}
