<template>
  <div
    v-if="open"
    class="rec-choice"
    role="dialog"
    aria-modal="true"
    aria-labelledby="rec-choice-title"
    @click.self="$emit('cancel')"
  >
    <div class="rec-choice__card">
      <h2 id="rec-choice-title" class="rec-choice__title">Start recording</h2>
      <p class="rec-choice__body">
        Continue recording "{{ meetingTitle || 'this meeting' }}", or start a new recording?
      </p>
      <div class="rec-choice__actions">
        <button class="secondary-btn rec-choice__cancel" @click="$emit('cancel')">Cancel</button>
        <button class="secondary-btn rec-choice__new" @click="$emit('new')">Start new</button>
        <button class="primary-btn rec-choice__continue" @click="$emit('continue')">
          Continue
        </button>
      </div>
    </div>
  </div>
</template>

<script setup lang="ts">
defineProps<{ open: boolean; meetingTitle: string }>();
defineEmits<{ (e: 'continue'): void; (e: 'new'): void; (e: 'cancel'): void }>();
</script>

<style scoped>
.rec-choice {
  position: fixed;
  inset: 0;
  z-index: 100;
  display: flex;
  align-items: center;
  justify-content: center;
  background: var(--scrim);
  padding: 24px;
}
.rec-choice__card {
  background: var(--bg-surface);
  border: 1px solid var(--border-alt);
  border-radius: 12px;
  padding: 20px;
  max-width: 380px;
  box-shadow: var(--shadow-card);
}
.rec-choice__title {
  font-size: 16px;
  font-weight: 700;
  margin: 0 0 8px;
  color: var(--text);
}
.rec-choice__body {
  font-size: 13px;
  color: var(--text-secondary);
  margin: 0 0 16px;
  line-height: 1.5;
}
.rec-choice__actions {
  display: flex;
  justify-content: flex-end;
  gap: 8px;
}

/* Button design mirrors Settings' `.primary-btn` / `.secondary-btn` — the app's
   canonical pill buttons. These classes are scoped per-view in this codebase, so
   they must be (re)defined here rather than inherited globally. */
.primary-btn {
  font-size: 13px;
  padding: 6px 14px;
  border-radius: 999px;
  border: none;
  background: var(--accent);
  color: var(--accent-contrast);
  font-weight: 500;
  font-family: inherit;
  cursor: pointer;
}
.secondary-btn {
  font-size: 13px;
  padding: 5px 14px;
  border-radius: 999px;
  border: 1px solid var(--border-strong);
  background: var(--bg-surface);
  box-shadow: var(--shadow-card);
  color: var(--text);
  font-family: inherit;
  cursor: pointer;
  transition: transform 0.1s, box-shadow 0.1s;
}
.secondary-btn:hover:not(:disabled) {
  box-shadow: var(--shadow-card-hover);
  transform: translate(1px, 1px);
}
.secondary-btn:disabled {
  opacity: 0.5;
  cursor: not-allowed;
}
</style>
