<template>
  <div
    v-if="open"
    class="rec-del"
    role="dialog"
    aria-modal="true"
    aria-labelledby="rec-del-title"
    @click.self="$emit('cancel')"
  >
    <div class="rec-del__card">
      <h2 id="rec-del-title" class="rec-del__title">{{ title }}</h2>
      <p class="rec-del__body">{{ body }}</p>
      <div class="rec-del__actions">
        <button class="secondary-btn" @click="$emit('cancel')">Cancel</button>
        <button class="danger-btn" @click="$emit('confirm')">Delete</button>
      </div>
    </div>
  </div>
</template>

<script setup lang="ts">
// Shared by the per-clip delete (the defaults) and the whole-note delete, which
// passes its own copy — same modal, same danger styling, different stakes.
withDefaults(defineProps<{ open: boolean; title?: string; body?: string }>(), {
  title: 'Delete this recording?',
  body:
    "This removes the selected recording and its transcript from the meeting. " +
    "The meeting's other recordings and notes are kept. This can't be undone.",
});
defineEmits<{ (e: 'confirm'): void; (e: 'cancel'): void }>();
</script>

<style scoped>
.rec-del {
  position: fixed;
  inset: 0;
  z-index: 100;
  display: flex;
  align-items: center;
  justify-content: center;
  background: var(--scrim);
  padding: 24px;
}
.rec-del__card {
  background: var(--bg-surface);
  border: 1px solid var(--border-alt);
  border-radius: 12px;
  padding: 20px;
  max-width: 360px;
  box-shadow: var(--shadow-card);
}
.rec-del__title {
  font-size: 16px;
  font-weight: 700;
  margin: 0 0 8px;
  color: var(--text);
}
.rec-del__body {
  font-size: 13px;
  color: var(--text-secondary);
  margin: 0 0 16px;
  line-height: 1.5;
}
.rec-del__actions {
  display: flex;
  justify-content: flex-end;
  gap: 8px;
}
.danger-btn {
  font-size: 13px;
  padding: 6px 14px;
  border-radius: 6px;
  border: 1px solid var(--danger-border-mid);
  background: var(--danger);
  color: var(--accent-contrast);
  cursor: pointer;
}

/* macOS theme */
/* Alert: 10px popover card with a system shadow, alert type scale, and plain
   push buttons (no default button: Delete is destructive, so neither is accent-filled). */
:root[data-theme="macos"] .rec-del__card {
  padding: 16px;
  border: none;
  border-radius: 10px;
  background: var(--bg-popover);
  box-shadow: 0 0 0 0.5px var(--border-strong), 0 8px 24px var(--shadow-modal);
}

:root[data-theme="macos"] .rec-del__title {
  font-size: 13px;
  font-weight: 600;
  margin: 0 0 6px;
}

:root[data-theme="macos"] .rec-del__body {
  font-size: 11px;
  line-height: 1.4;
  margin: 0 0 14px;
  -webkit-user-select: text;
  user-select: text;
}

/* Push buttons: 22px, 6px radius, hairline + faint shadow. */
:root[data-theme="macos"] .rec-del .secondary-btn,
:root[data-theme="macos"] .danger-btn {
  display: inline-flex;
  align-items: center;
  height: 22px;
  padding: 0 12px;
  border: none;
  border-radius: 6px;
  background: var(--bg-control);
  box-shadow: 0 0 0 0.5px var(--border-strong), var(--shadow-btn);
  color: var(--text);
  font-family: inherit;
  font-size: 13px;
  font-weight: 400;
  transform: none;
}

/* Delete: destructive push button, red text rather than a red fill. */
:root[data-theme="macos"] .danger-btn {
  color: var(--danger);
}

:root[data-theme="macos"] .rec-del .secondary-btn:active,
:root[data-theme="macos"] .danger-btn:active {
  background: var(--bg-active);
}

:root[data-theme="macos"] .rec-del .secondary-btn:focus-visible,
:root[data-theme="macos"] .danger-btn:focus-visible {
  outline: 2px solid var(--focus-ring);
  outline-offset: 1px;
}
</style>
