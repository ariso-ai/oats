<template>
  <div v-if="visible" class="strip">
    <template v-if="state.phase === 'success' || state.phase === 'failed'">
      <span class="status-icon" :class="state.phase === 'success' ? 'ok' : 'err'">
        {{ state.phase === 'success' ? '✓' : '✗' }}
      </span>
      <span class="status-label">
        {{ state.phase === 'success' ? 'Recording saved' : 'Upload failed' }}
      </span>
    </template>
    <template v-else-if="state.phase === 'starting'">
      <span class="spinner" />
      <span class="status-label">Starting recording…</span>
    </template>
    <template v-else-if="state.phase === 'uploading'">
      <span class="spinner" />
      <span class="status-label">Saving…</span>
    </template>
    <template v-else>
      <div class="bars">
        <div
          v-for="(level, i) in state.bars"
          :key="i"
          class="bar"
          :class="{ paused: state.isPaused }"
          :style="{ height: `${barHeightPercent(level)}%` }"
        />
      </div>
      <span class="timer">{{ formattedDuration }}</span>
      <div class="controls">
        <button
          class="ctrl-btn pause-btn"
          :aria-label="state.isPaused ? 'Resume recording' : 'Pause recording'"
          @click.stop.prevent="state.isPaused ? control('tray://resume-recording') : control('tray://pause-recording')"
        >
          <svg v-if="!state.isPaused" width="14" height="14" viewBox="0 0 14 14">
            <rect x="2" y="1" width="3.5" height="12" rx="1" fill="currentColor" />
            <rect x="8.5" y="1" width="3.5" height="12" rx="1" fill="currentColor" />
          </svg>
          <svg v-else width="14" height="14" viewBox="0 0 14 14">
            <circle cx="7" cy="7" r="5.5" fill="currentColor" />
          </svg>
        </button>
        <button class="ctrl-btn stop-btn" aria-label="Stop recording" @click.stop.prevent="control('tray://stop-recording')">
          <svg width="12" height="12" viewBox="0 0 12 12">
            <rect x="1" y="1" width="10" height="10" rx="2" fill="currentColor" />
          </svg>
        </button>
      </div>
    </template>
  </div>
</template>

<script setup lang="ts">
import { computed, ref, watch, onMounted, onUnmounted } from 'vue';
import { emit, listen, type UnlistenFn } from '@tauri-apps/api/event';
import { barHeightPercent } from './waveformBars';

/** Mirror of the recording running in the (hidden) waveform window. This
 *  component renders `recorder://state` broadcasts and sends the same tray
 *  control events the tray menu uses — it owns no audio. */
interface RecorderState {
  bars: number[];
  durationSeconds: number;
  isPaused: boolean;
  /** Capturing, but the microphone has sent only digital silence so far. */
  micSilent?: boolean;
  meetingId: number | null;
  /** Deterministic id of an in-progress local recording (null for Ariso). */
  localRecordingId?: string | null;
  phase: 'starting' | 'recording' | 'uploading' | 'success' | 'failed' | 'closed';
}

/** The meeting currently shown in the detail panel (null when none). */
const props = defineProps<{ meetingId: string | null }>();

/** `recording-change` tells the parent which meeting the session belongs to
 *  (null when none) so it can select/pin the row; it persists through the
 *  upload/failed phases. `recording-active` is true only while audio is
 *  actually being captured — it drives the pulsing red dot, which must stop
 *  the moment recording ends even if the failed pill keeps heartbeating. */
const emitToParent = defineEmits<{
  'recording-change': [string | null];
  'recording-active': [boolean];
  'mic-silent': [boolean];
  'recording-phase': [RecorderState['phase'] | null];
}>();

// The recorder heartbeats state about every second; a longer silence means it
// died without broadcasting `closed` (crash / force-close) — clear the strip.
const STALE_MS = 4000;

const state = ref<RecorderState | null>(null);
let unlistenState: UnlistenFn | null = null;
let staleTimer: ReturnType<typeof setTimeout> | null = null;

// The sidebar id of the row being recorded: the Ariso meeting id when one is
// attached, otherwise the local recording's deterministic id.
function recordedMeetingId(s: RecorderState): string | null {
  if (s.meetingId != null) return String(s.meetingId);
  return s.localRecordingId ?? null;
}

// The strip belongs to the recorded meeting: render it only while the detail
// panel shows that meeting. A recording with no id at all belongs to no row —
// an Ariso auto-recording that matched no calendar event stays that way for
// the whole session, a local one only until it resolves its id — so while it
// is capturing it never docks (#318): a live strip above a meeting reads as
// "this meeting is being recorded". The library shows its titlebar "In
// recording" badge instead. Its upload outcome still shows wherever the user
// is, because a homeless "Upload failed" has nowhere else to surface.
const visible = computed(() => {
  if (!state.value) return false;
  const id = recordedMeetingId(state.value);
  if (id != null) return id === props.meetingId;
  return state.value.phase !== 'starting' && state.value.phase !== 'recording';
});

watch(state, (s) => {
  emitToParent('recording-change', s ? recordedMeetingId(s) : null);
  emitToParent('recording-active', s?.phase === 'recording');
  emitToParent('mic-silent', s?.phase === 'recording' && s.micSilent === true);
  emitToParent('recording-phase', s?.phase ?? null);
});

const formattedDuration = computed(() => {
  const s = state.value?.durationSeconds ?? 0;
  const mins = Math.floor(s / 60).toString().padStart(2, '0');
  const secs = (s % 60).toString().padStart(2, '0');
  return `${mins}:${secs}`;
});

function control(event: string): void {
  emit(event).catch((e) => console.error('Recorder control failed', e));
}

onMounted(async () => {
  unlistenState = await listen<RecorderState | boolean>('recorder://state', (e) => {
    // Treat the waveform's structured heartbeat as this component's only
    // contract. Library consumes native lifecycle booleans on the separate
    // `recording://state` channel, so malformed/crossed payloads stay harmless.
    if (typeof e.payload !== 'object' || e.payload === null || !('phase' in e.payload)) return;
    if (staleTimer) clearTimeout(staleTimer);
    if (e.payload.phase === 'closed') {
      emitToParent('recording-phase', 'closed');
      state.value = null;
      return;
    }
    state.value = e.payload;
    staleTimer = setTimeout(() => {
      state.value = null;
    }, STALE_MS);
  });
});

onUnmounted(() => {
  unlistenState?.();
  if (staleTimer) clearTimeout(staleTimer);
});
</script>

<style scoped>
/* Horizontal sibling of the floating pill: same dark surface, yellow bars,
   and control colors. Floats as a compact overlay bottom-centered over the
   detail card (the positioning context is .detail-wrap). */
.strip {
  position: absolute;
  bottom: 18px;
  left: 50%;
  transform: translateX(-50%);
  z-index: 10;
  display: flex;
  align-items: center;
  justify-content: center;
  gap: 14px;
  height: 44px;
  padding: 0 18px;
  border-radius: 22px;
  background: #0d0d0d; /* theme-fixed */
  box-shadow: 0 6px 20px rgba(0, 0, 0, 0.35); /* theme-fixed */
}

.bars {
  display: flex;
  align-items: center;
  gap: 4px;
  height: 20px;
}

.bar {
  width: 3px;
  border-radius: 2px;
  background: #f9d852; /* theme-fixed */
  transition: height 75ms, background 150ms;
}

.bar.paused {
  background: #4b5563; /* theme-fixed */
}

.timer {
  font-size: 12px;
  font-weight: 600;
  color: #e5e5e5; /* theme-fixed */
  font-variant-numeric: tabular-nums;
}

.controls {
  display: flex;
  align-items: center;
  gap: 6px;
}

.ctrl-btn {
  width: 26px;
  height: 26px;
  border-radius: 50%;
  border: none;
  background: #1e1e1e; /* theme-fixed */
  display: flex;
  align-items: center;
  justify-content: center;
  cursor: pointer;
  transition: background 0.15s;
}
.ctrl-btn:hover { background: #2a2a2a; } /* theme-fixed */
.pause-btn { color: #ffffff; } /* theme-fixed */
.stop-btn { color: #f87171; } /* theme-fixed */

.spinner {
  width: 14px;
  height: 14px;
  border: 2px solid #4b5563; /* theme-fixed */
  border-top-color: #f9d852; /* theme-fixed */
  border-radius: 50%;
  animation: spin 0.8s linear infinite;
}

.status-label {
  font-size: 12px;
  font-weight: 600;
  color: #e5e5e5; /* theme-fixed */
}
.status-icon { font-size: 14px; font-weight: 700; }
.status-icon.ok { color: #34d399; } /* theme-fixed */
.status-icon.err { color: #f87171; } /* theme-fixed */

@keyframes spin {
  to { transform: rotate(360deg); }
}
</style>
