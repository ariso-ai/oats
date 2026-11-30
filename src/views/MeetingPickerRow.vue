<template>
  <button
    class="meeting-row"
    :class="{ 'meeting-row--featured': featured }"
    type="button"
    :disabled="disabled"
    @click="emit('choose')"
  >
    <span v-if="badge" class="meeting-badge">
      <span v-if="live" class="live-dot" aria-hidden="true" />
      {{ badge }}
    </span>
    <span class="meeting-title">{{ title || 'Untitled meeting' }}</span>
    <span class="meeting-time">{{ formattedTime }}</span>
  </button>
</template>

<script setup lang="ts">
import { computed } from 'vue';

// One selectable meeting in the picker. `featured` is the picker's recommended
// choice (happening now / up next / the meeting the Library asked us to
// continue) and carries the primary, filled treatment — the plain rows are the
// quieter white cards around it.
const props = withDefaults(
  defineProps<{
    title: string;
    startAt: string;
    badge?: string | null;
    live?: boolean;
    featured?: boolean;
    disabled?: boolean;
  }>(),
  { badge: null, live: false, featured: false, disabled: false }
);

const emit = defineEmits<{ choose: [] }>();

const formattedTime = computed(() => {
  const d = new Date(props.startAt);
  if (Number.isNaN(d.getTime())) return '';
  return d.toLocaleTimeString(undefined, { hour: 'numeric', minute: '2-digit' });
});
</script>

<style scoped>
.meeting-row {
  display: flex;
  flex-direction: column;
  gap: 3px;
  width: 100%;
  box-sizing: border-box;
  padding: 11px 13px;
  border: 1px solid var(--border);
  border-radius: 12px;
  background: var(--bg-surface);
  color: var(--text);
  font-family: inherit;
  text-align: left;
  cursor: pointer;
  transition: transform 0.1s, box-shadow 0.1s, background 0.12s, border-color 0.12s;
}

/* Rest is flat; hover lifts the card off the backdrop so the row reads as a
   target rather than a line of text. */
.meeting-row:not(:disabled):hover {
  border-color: var(--border-strong);
  box-shadow: var(--shadow-card);
  transform: translate(-1px, -1px);
}

.meeting-row:focus-visible {
  outline: 2px solid var(--accent);
  outline-offset: 2px;
}

.meeting-row:disabled {
  opacity: 0.6;
  cursor: not-allowed;
}

/* The recommended meeting takes the primary treatment (same idiom as
   .btn-primary): filled, with the hard shadow that presses in on hover. */
.meeting-row--featured {
  border-color: var(--accent);
  background: var(--accent);
  color: var(--on-accent-text);
  box-shadow: var(--shadow-card);
}

.meeting-row--featured:not(:disabled):hover {
  border-color: var(--accent);
  box-shadow: var(--shadow-card-hover);
  transform: translate(1px, 1px);
}

.meeting-row--featured:focus-visible {
  outline-color: var(--text-secondary);
}

.meeting-badge {
  display: inline-flex;
  align-items: center;
  gap: 5px;
  font-size: 10px;
  font-weight: 600;
  text-transform: uppercase;
  letter-spacing: 1.2px;
  color: var(--text-tertiary);
}

.live-dot {
  width: 6px;
  height: 6px;
  border-radius: 50%;
  background: var(--live-dot);
  animation: live-pulse 1.6s ease-in-out infinite;
}

.meeting-title {
  font-size: 15px;
  font-weight: 500;
  color: inherit;
  line-height: 1.25;
  min-width: 0;
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
}

.meeting-time {
  font-size: 12px;
  color: var(--text-secondary);
}

.meeting-row--featured .meeting-badge,
.meeting-row--featured .meeting-time {
  color: var(--on-accent-text-muted);
}

@keyframes live-pulse {
  0%, 100% { opacity: 1; }
  50% { opacity: 0.35; }
}

@media (prefers-reduced-motion: reduce) {
  .live-dot { animation: none; }
  .meeting-row { transition: none; }
}

/* macOS theme */
/* Sidebar-row look: 6px radius, hairline instead of a card border, accent fill
   for the recommended (selected-looking) meeting; no hover lift. */
:root[data-theme="macos"] .meeting-row {
  gap: 1px;
  padding: 6px 10px;
  border: none;
  border-radius: 6px;
  box-shadow: 0 0 0 0.5px var(--border-alt);
  transition: none;
}

:root[data-theme="macos"] .meeting-row:not(:disabled):hover {
  box-shadow: 0 0 0 0.5px var(--border-alt);
  transform: none;
}

:root[data-theme="macos"] .meeting-row:active:not(:disabled) {
  background: var(--bg-active);
}

:root[data-theme="macos"] .meeting-row:focus-visible {
  outline: 2px solid var(--focus-ring);
  outline-offset: 1px;
}

:root[data-theme="macos"] .meeting-row--featured,
:root[data-theme="macos"] .meeting-row--featured:not(:disabled):hover {
  background: var(--accent);
  box-shadow: none;
  transform: none;
}

:root[data-theme="macos"] .meeting-row--featured:active:not(:disabled) {
  background: var(--accent);
}

:root[data-theme="macos"] .meeting-row--featured:focus-visible {
  outline-color: var(--focus-ring);
  outline-offset: 2px;
}

:root[data-theme="macos"] .meeting-badge {
  font-size: 11px;
  text-transform: none;
  letter-spacing: normal;
}

:root[data-theme="macos"] .meeting-title {
  font-size: 13px;
  font-weight: 400;
  -webkit-user-select: text;
  user-select: text;
}

:root[data-theme="macos"] .meeting-time {
  font-size: 11px;
}
</style>
