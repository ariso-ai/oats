import { local } from '../tauri';
import { isLiveTranscriptEnabled } from './useTranscriptSettings';

const SOURCE_RATE = 44100;
const TARGET_RATE = 16000;
// One second per IPC call.
const BATCH_SAMPLES = TARGET_RATE;

/**
 * Mixes recorded frames to mono and reduces them to the 16 kHz the speech
 * models take. Each output sample averages the 2-3 source samples it covers,
 * and the position carries across frames so no drift builds up over a meeting.
 */
export function createDownmixer(): (
  mic: Int16Array | null,
  system: Int16Array | null
) => Int16Array {
  let phase = 0;
  let sum = 0;
  let count = 0;
  return (mic, system) => {
    const length = mic?.length ?? system?.length ?? 0;
    const channels = (mic ? 1 : 0) + (system ? 1 : 0);
    const out: number[] = [];
    for (let i = 0; i < length; i++) {
      sum += ((mic?.[i] ?? 0) + (system?.[i] ?? 0)) / channels;
      count++;
      phase += TARGET_RATE;
      if (phase >= SOURCE_RATE) {
        phase -= SOURCE_RATE;
        out.push(Math.round(sum / count));
        sum = 0;
        count = 0;
      }
    }
    return Int16Array.from(out);
  };
}

export interface LiveTranscriptFeed {
  write: (mic: Int16Array | null, system: Int16Array | null) => void;
  /** Send what is left and end the draft. */
  stop: () => void;
}

/**
 * Streams the recording to the on-device live transcript. Never throws and
 * never blocks: sends are strictly one at a time (concurrent IPC calls could
 * arrive out of order), and the first failure ends the feed for good. Does
 * nothing when live transcripts are switched off in Settings.
 */
export function createLiveTranscriptFeed(id: string, appended: boolean): LiveTranscriptFeed {
  const downmix = createDownmixer();
  let queue: Int16Array[] = [];
  let queued = 0;
  let sending = true; // until the session exists
  let stopping = false;
  let dead = false;

  function fail(e: unknown): void {
    dead = true;
    queue = [];
    console.error('Live transcript unavailable for this recording', e);
  }

  async function pump(): Promise<void> {
    if (sending || dead) return;
    sending = true;
    try {
      while (queued >= BATCH_SAMPLES || (stopping && queued > 0)) {
        const batch = new Int16Array(queued);
        let at = 0;
        for (const part of queue) {
          batch.set(part, at);
          at += part.length;
        }
        queue = [];
        queued = 0;
        await local.liveTranscriptPush(id, batch);
      }
      if (stopping) {
        dead = true;
        await local.liveTranscriptStop(id);
      }
    } catch (e) {
      fail(e);
    } finally {
      sending = false;
    }
  }

  void (async () => {
    // On by default, so an unreadable setting doesn't turn it off.
    if (!(await isLiveTranscriptEnabled().catch(() => true))) {
      dead = true;
      queue = [];
      return;
    }
    try {
      await local.liveTranscriptStart(id, appended);
    } catch (e) {
      fail(e);
    }
    sending = false;
    void pump();
  })();

  return {
    write(mic, system) {
      if (dead || stopping) return;
      const samples = downmix(mic, system);
      queue.push(samples);
      queued += samples.length;
      if (queued >= BATCH_SAMPLES) void pump();
    },
    stop() {
      stopping = true;
      void pump();
    },
  };
}
