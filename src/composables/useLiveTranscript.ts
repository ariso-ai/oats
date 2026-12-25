import { onScopeDispose, ref, shallowRef, watch, type Ref } from 'vue';
import { listen, type UnlistenFn } from '@tauri-apps/api/event';
import { LIVE_TRANSCRIPT_UPDATED, local, type LiveTranscriptSegment, type LiveTranscriptView } from '../tauri';

export interface LiveTranscript {
  /** Null when this recording has no live draft. */
  status: Ref<LiveTranscriptView['status'] | null>;
  appended: Ref<boolean>;
  segments: Ref<LiveTranscriptSegment[]>;
  partial: Ref<LiveTranscriptSegment | null>;
}

/**
 * Follows the live draft of the local recording `getId` names. Updates only
 * say "something changed"; each read then asks for the segments after the ones
 * already held, so a missed or repeated event can't lose or duplicate text.
 */
export function useLiveTranscript(getId: () => string | null): LiveTranscript {
  const status = ref<LiveTranscriptView['status'] | null>(null);
  const appended = ref(false);
  const segments = shallowRef<LiveTranscriptSegment[]>([]);
  const partial = shallowRef<LiveTranscriptSegment | null>(null);

  let token = 0;
  let session: number | null = null;
  let reading = false;
  let again = false;

  function reset(): void {
    token++;
    session = null;
    status.value = null;
    appended.value = false;
    segments.value = [];
    partial.value = null;
  }

  async function read(): Promise<void> {
    if (reading) {
      again = true;
      return;
    }
    reading = true;
    try {
      do {
        again = false;
        const id = getId();
        if (!id) break;
        const my = token;
        const view = await local.liveTranscriptRead(id, segments.value.length);
        if (my !== token) continue; // switched recordings: `again` is set
        if (!view) {
          reset();
          continue;
        }
        if (session !== null && view.session !== session) {
          // A new session on the same recording: its segments count from zero.
          reset();
          again = true;
          continue;
        }
        session = view.session;
        status.value = view.status;
        appended.value = view.appended;
        if (view.segments.length) segments.value = [...segments.value, ...view.segments];
        partial.value = view.partial;
      } while (again);
    } catch (e) {
      console.error('Failed to read the live transcript', e);
    } finally {
      reading = false;
    }
  }

  watch(
    getId,
    () => {
      reset();
      void read();
    },
    { immediate: true }
  );

  let disposed = false;
  let unlisten: UnlistenFn | null = null;
  void (async () => {
    try {
      const stop = await listen<string>(LIVE_TRANSCRIPT_UPDATED, (event) => {
        if (event.payload === getId()) void read();
      });
      if (disposed) stop();
      else unlisten = stop;
    } catch (e) {
      console.error('Failed to follow the live transcript', e);
    }
  })();
  onScopeDispose(() => {
    disposed = true;
    token++;
    unlisten?.();
  });

  return { status, appended, segments, partial };
}
