<template>
  <audio
    v-if="blobUrl"
    ref="audioEl"
    class="audio-el"
    :src="blobUrl"
    :title="title"
    controls
  ></audio>
  <button
    v-else
    class="play-btn"
    :class="{ 'play-btn--error': errored }"
    :disabled="noAudio || loading"
    :title="title"
    @click="onPlay"
  >
    <span v-if="noAudio">▶ No audio</span>
    <span v-else-if="loading">Loading…</span>
    <span v-else-if="errored">Failed</span>
    <span v-else>▶ Play</span>
  </button>
</template>

<script setup lang="ts">
import { ref, onBeforeUnmount, nextTick } from 'vue';

// Generic lazy audio player: `load` resolves the audio bytes on first Play,
// or null when no audio exists (e.g. the server 404s). Local recordings pass
// read_recording_audio; Ariso meetings pass the authenticated
// /meeting-notes/{id}/audio fetch.
const props = defineProps<{
  load: () => Promise<ArrayBuffer | null>;
  title?: string;
}>();

const blobUrl = ref<string | null>(null);
const loading = ref(false);
const errored = ref(false);
const noAudio = ref(false);
const audioEl = ref<HTMLAudioElement | null>(null);

// Tracks whether the component unmounted while a load was in flight, so a
// late result is dropped instead of mutating torn-down state.
let destroyed = false;

async function onPlay() {
  if (noAudio.value || loading.value || blobUrl.value) return;
  loading.value = true;
  errored.value = false;
  try {
    const buf = await props.load();
    if (destroyed) return;
    if (buf === null) {
      noAudio.value = true;
      return;
    }
    const blob = new Blob([buf], { type: 'audio/mpeg' });
    blobUrl.value = URL.createObjectURL(blob);
    // autoplay is unreliable in WKWebView (the user-gesture token is lost across
    // the await), so play programmatically as a best effort; the native
    // <audio controls> remains usable if the webview blocks it.
    await nextTick();
    audioEl.value?.play().catch(() => {});
  } catch (e) {
    if (!destroyed) {
      console.error('Failed to load recording audio', e);
      errored.value = true;
    }
  } finally {
    if (!destroyed) {
      loading.value = false;
    }
  }
}

onBeforeUnmount(() => {
  destroyed = true;
  if (blobUrl.value) {
    URL.revokeObjectURL(blobUrl.value);
  }
});
</script>

<style scoped>
.play-btn {
  font-size: 13px;
  padding: 5px 14px;
  border-radius: 6px;
  border: 1px solid var(--border-locate);
  background: var(--bg-surface);
  color: var(--text-body);
  cursor: pointer;
  flex-shrink: 0;
  white-space: nowrap;
}
.play-btn:disabled {
  opacity: 0.5;
  cursor: not-allowed;
}
.play-btn--error {
  color: var(--danger);
  border-color: var(--danger-border-mid);
}
/* Flex to fill the remaining row width beside the Note/Transcript buttons;
   min-width: 0 lets it shrink instead of pushing the buttons off the line. */
.audio-el {
  height: 32px;
  flex: 1 1 auto;
  min-width: 0;
}

/* macOS theme */
/* Play: a push button (the tab-row copy in MeetingDetailView matches). */
:root[data-theme="macos"] .play-btn {
  display: inline-flex;
  align-items: center;
  height: 22px;
  padding: 0 12px;
  border: none;
  border-radius: 6px;
  background: var(--bg-surface);
  box-shadow: 0 0 0 0.5px var(--border-strong), var(--shadow-btn);
  color: var(--text);
  font-family: inherit;
  font-size: 13px;
  font-weight: 400;
  transform: none;
}

:root[data-theme="macos"] .play-btn:active:not(:disabled) {
  background: var(--bg-active);
}

:root[data-theme="macos"] .play-btn:focus-visible {
  outline: 2px solid var(--focus-ring);
  outline-offset: 1px;
}

:root[data-theme="macos"] .play-btn--error {
  color: var(--danger);
}
</style>
