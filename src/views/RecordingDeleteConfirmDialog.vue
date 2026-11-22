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
</style>
