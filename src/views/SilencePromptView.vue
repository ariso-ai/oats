<!-- src/views/SilencePromptView.vue -->
<script setup lang="ts">
import { ref } from 'vue';
import { invoke } from '@tauri-apps/api/core';
import { getCurrentWebviewWindow } from '@tauri-apps/api/webviewWindow';
import { parseSilencePromptParams } from './meetingPromptParams';
import oatsLogo from '../assets/oats-light.svg';

// Read params straight from the URL (no router dependency, so the view mounts
// bare in tests). The window is opened by Rust with `?seconds=<grace>&subtitle=`.
// The title is fixed; the subtitle (meeting title) is shown only when present.
const search = window.location.hash.includes('?')
  ? window.location.hash.slice(window.location.hash.indexOf('?'))
  : '';
const { seconds, subtitle } = parseSilencePromptParams(search);

// Whether the "more options" menu below the Stop button is open. Rust grows the
// (fixed-size, overflow-hidden) window so the Dismiss button has room to show.
const menuOpen = ref(false);
// The split button, measured so the Dismiss button can match its width.
const splitEl = ref<HTMLElement | null>(null);
const menuWidth = ref('auto');

async function toggleMenu() {
  menuOpen.value = !menuOpen.value;
  if (menuOpen.value && splitEl.value) {
    menuWidth.value = `${splitEl.value.offsetWidth}px`;
  }
  try {
    await invoke('resize_silence_prompt', { expanded: menuOpen.value });
  } catch {
    // No window in unit tests.
  }
}

// Report the choice to Rust, which emits the keep/stop event the recorder window
// is listening for, then close the banner right away for snappy feedback. Rust
// also tears the window down, so this close is a harmless no-op if it wins.
async function resolve(stop: boolean) {
  await invoke('resolve_silence_prompt', { stop });
  try {
    await getCurrentWebviewWindow().close();
  } catch {
    // No window in unit tests, or Rust already closed it.
  }
}
</script>

<template>
  <div class="stage">
    <!-- close button straddling the card's rounded top-left corner; lives in the
         stage (not the card) so it can sit on top of / outside the corner.
         Dismiss = keep recording. -->
    <button data-test="dismiss" class="dismiss" aria-label="Dismiss" @click="resolve(false)">✕</button>

    <div class="prompt">
      <!-- countdown bar: cosmetic, synced to the Rust/frontend grace timer -->
      <div class="countdown-track">
        <div
          data-test="countdown-fill"
          class="countdown-fill"
          :style="{ animationDuration: `${seconds}s` }"
        ></div>
      </div>

      <div class="row">
        <img :src="oatsLogo" alt="oats" class="logo" />
        <div class="copy">
          <div class="title">Meeting is silent</div>
          <div v-if="subtitle" data-test="subtitle" class="subtitle">{{ subtitle }}</div>
        </div>

        <!-- Split button: Stop recording + a chevron that reveals Dismiss. -->
        <div ref="splitEl" class="split">
          <button class="primary-btn split-main" @click="resolve(true)">Stop recording</button>
          <button
            data-test="more-options"
            class="primary-btn split-chevron"
            :class="{ 'split-chevron--open': menuOpen }"
            aria-label="More options"
            :aria-expanded="menuOpen"
            @click="toggleMenu"
          >
            <svg viewBox="0 0 12 12" width="12" height="12" aria-hidden="true">
              <path d="M2.5 4.5 6 8l3.5-3.5" fill="none" stroke="currentColor" stroke-width="1.6" stroke-linecap="round" stroke-linejoin="round" />
            </svg>
          </button>
        </div>
      </div>
    </div>

    <!-- Dismiss, revealed under the Stop button by the chevron. Same shape/size
         as Stop recording, secondary styling. Dismiss = keep recording. -->
    <button
      v-if="menuOpen"
      data-test="menu-dismiss"
      class="secondary-btn"
      :style="{ width: menuWidth }"
      @click="resolve(false)"
    >
      Dismiss
    </button>
  </div>
</template>

<style>
/* Global, intentionally NOT scoped: this view owns a borderless, transparent
   window (like the waveform pill). Kill the default body margin and any opaque
   background so the card fills the window edge-to-edge with no surrounding
   channel, and the rounded corners reveal the desktop instead of a frame. */
html,
body,
#app {
  margin: 0;
  padding: 0;
  background: transparent !important;
  height: 100%;
  overflow: hidden;
}
</style>

<style scoped>
/* Fills the window. Transparent padding insets the floating card so the corner
   dismiss button can straddle its top-left corner without being clipped. */
.stage {
  position: relative;
  box-sizing: border-box;
  display: flex;
  flex-direction: column;
  width: 100vw;
  height: 100vh;
  padding: 13px;
  font-family: var(--font-ui);
}

.prompt {
  position: relative;
  flex: none;
  box-sizing: border-box;
  /* Matches MEETING_PROMPT_H minus the stage padding (top+bottom) so content
     stays centered even when the window grows for the menu. */
  height: 58px;
  display: flex;
  overflow: hidden;
  user-select: none;
  border-radius: 14px;
  background: var(--bg-window); /* Backdrop/Primary — matches the Meetings & Settings windows */
  color: var(--text);
  border: 1px solid var(--border-alt);
  box-shadow: var(--shadow-prompt);
}

/* Dismiss: a bordered surface-colored circle straddling the card's top-left corner, on
   top of it (lives in the stage so it isn't clipped by the card). Always shown. */
.dismiss {
  position: absolute;
  left: 1px;
  top: 1px;
  z-index: 10;
  display: flex;
  align-items: center;
  justify-content: center;
  width: 24px;
  height: 24px;
  border: 1px solid var(--border-dismiss);
  border-radius: 999px;
  background: var(--bg-surface);
  color: var(--text-secondary);
  font-size: 12px;
  line-height: 1;
  cursor: pointer;
  box-shadow: var(--shadow-dismiss);
  transition: background 0.15s, color 0.15s;
}
.dismiss:hover {
  background: var(--bg-dismiss-hover);
  color: var(--text);
}

/* Overlay at the very top edge so it doesn't consume layout height — keeps the
   content row's top and bottom padding symmetric. */
.countdown-track {
  position: absolute;
  top: 0;
  left: 0;
  right: 0;
  z-index: 1;
  height: 3px;
  background: var(--bg-track-soft);
}
/* Animate `width` (not `transform`) so the bar is clipped correctly by the
   card's rounded corners — WebKit fails to clip a transformed child against a
   rounded `overflow: hidden` parent, which left a square nub in the corner. */
.countdown-fill {
  height: 100%;
  width: 100%;
  background: var(--accent); /* design-system accent — matches the primary button */
  animation-name: countdown-drain;
  animation-timing-function: linear;
  animation-fill-mode: forwards;
}
@keyframes countdown-drain {
  from {
    width: 100%;
  }
  to {
    width: 0%;
  }
}

.row {
  flex: 1;
  display: flex;
  align-items: center;
  gap: 12px;
  /* Horizontal padding only; the row fills the card height and centers its
     content, so top/bottom spacing stays equal and follows the window height. */
  padding: 0 12px;
}

.logo {
  flex: none;
  width: 38px;
  height: 38px;
  object-fit: contain;
}

.copy {
  min-width: 0;
  flex: 1;
}

.title {
  font-size: 14px;
  font-weight: 600;
  color: var(--text);
}

.subtitle {
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
  font-size: 13px;
  color: var(--text-secondary);
}

/* Split button — "Stop recording" joined to a chevron, both mirror Settings'
   `.primary-btn`. */
.split {
  flex: none;
  display: flex;
  align-items: stretch;
}
.primary-btn {
  font-size: 13px;
  border: none;
  background: var(--accent);
  color: var(--accent-contrast);
  font-weight: 500;
  font-family: inherit;
  cursor: pointer;
}
.split-main {
  padding: 6px 10px 6px 14px;
  border-radius: 8px 0 0 8px;
}
.split-chevron {
  display: flex;
  align-items: center;
  justify-content: center;
  padding: 0 10px 0 8px;
  border-radius: 0 8px 8px 0;
  border-left: 1px solid var(--on-accent-divider-soft);
}
.split-chevron svg {
  transition: transform 0.15s;
}
.split-chevron--open svg {
  transform: rotate(180deg);
}

/* Dismiss — a secondary button mirroring Settings' `.secondary-btn`, same
   pill shape/size as Stop recording. Anchored directly under the split button
   (overlapping the empty bottom of the card so it reads as a dropdown). */
.secondary-btn {
  position: absolute;
  top: 56px;
  right: 25px;
  box-sizing: border-box;
  text-align: center;
  font-size: 13px;
  font-weight: 500;
  font-family: inherit;
  padding: 6px 14px;
  border-radius: 8px;
  border: 1px solid var(--border-strong);
  background: var(--bg-surface);
  box-shadow: var(--shadow-card);
  color: var(--text);
  cursor: pointer;
  transition: transform 0.1s, box-shadow 0.1s;
}
.secondary-btn:hover {
  box-shadow: var(--shadow-card-hover);
  transform: translate(1px, 1px);
}

/* macOS theme */
/* Alert-style card: the painted contents only; the transparent window is untouched. */
:root[data-theme="macos"] .prompt {
  border: 0.5px solid var(--border-strong);
  border-radius: 12px;
}

:root[data-theme="macos"] .title {
  font-size: 13px;
  font-weight: 600;
  -webkit-user-select: text;
  user-select: text;
}

:root[data-theme="macos"] .subtitle {
  font-size: 11px;
  -webkit-user-select: text;
  user-select: text;
}

/* Corner dismiss: same circle, no hover change. */
:root[data-theme="macos"] .dismiss:hover {
  background: var(--bg-surface);
  color: var(--text-secondary);
}

/* Default button: accent push button, split into main + chevron. */
:root[data-theme="macos"] .primary-btn {
  height: 22px;
  box-sizing: border-box;
  font-weight: 400;
  box-shadow: var(--shadow-btn);
}

:root[data-theme="macos"] .split-main {
  padding: 0 10px 0 12px;
  border-radius: 6px 0 0 6px;
}

:root[data-theme="macos"] .split-chevron {
  padding: 0 8px 0 6px;
  border-radius: 0 6px 6px 0;
}

:root[data-theme="macos"] .primary-btn:focus-visible,
:root[data-theme="macos"] .secondary-btn:focus-visible {
  outline: 2px solid var(--focus-ring);
  outline-offset: 1px;
}

/* Revealed action: secondary push button under the split. */
:root[data-theme="macos"] .secondary-btn,
:root[data-theme="macos"] .secondary-btn:hover {
  height: 22px;
  padding: 0 12px;
  border: none;
  border-radius: 6px;
  background: var(--bg-surface);
  box-shadow: 0 0 0 0.5px var(--border-strong), var(--shadow-btn);
  font-weight: 400;
  transform: none;
}

:root[data-theme="macos"] .secondary-btn:active {
  background: var(--bg-active);
}
</style>
