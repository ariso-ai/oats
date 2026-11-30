<template>
  <div
    v-if="open"
    class="ari-confirm"
    role="dialog"
    aria-modal="true"
    aria-labelledby="ari-confirm-title"
    @click.self="$emit('cancel')"
  >
    <div class="ari-confirm__card">
      <h2 id="ari-confirm-title" class="ari-confirm__title">Ari is joining this meeting</h2>
      <p class="ari-confirm__body">
        Ari is scheduled to join this meeting and take notes. Do you still want to record?
      </p>
      <div class="ari-confirm__actions">
        <button class="secondary-btn" @click="$emit('cancel')">Cancel</button>
        <button class="primary-btn" @click="$emit('confirm')">Record anyway</button>
      </div>
    </div>
  </div>
</template>

<script setup lang="ts">
defineProps<{ open: boolean }>();
defineEmits<{ (e: 'confirm'): void; (e: 'cancel'): void }>();
</script>

<style scoped>
.ari-confirm {
  position: fixed;
  inset: 0;
  z-index: 100;
  display: flex;
  align-items: center;
  justify-content: center;
  background: var(--scrim);
  padding: 24px;
}
.ari-confirm__card {
  background: var(--bg-surface);
  border: 1px solid var(--border-alt);
  border-radius: 12px;
  padding: 20px;
  max-width: 360px;
  box-shadow: var(--shadow-card);
}
.ari-confirm__title {
  font-size: 16px;
  font-weight: 700;
  margin: 0 0 8px;
  color: var(--text);
}
.ari-confirm__body {
  font-size: 13px;
  color: var(--text-secondary);
  margin: 0 0 16px;
  line-height: 1.5;
}
.ari-confirm__actions {
  display: flex;
  justify-content: flex-end;
  gap: 8px;
}

/* macOS theme */
/* Alert: 10px popover card with a system shadow, alert type scale, push
   buttons with the default button in the accent. */
:root[data-theme="macos"] .ari-confirm__card {
  padding: 16px;
  border: none;
  border-radius: 10px;
  background: var(--bg-popover);
  box-shadow: 0 0 0 0.5px var(--border-strong), 0 8px 24px var(--shadow-modal);
}

:root[data-theme="macos"] .ari-confirm__title {
  font-size: 13px;
  font-weight: 600;
  margin: 0 0 6px;
}

:root[data-theme="macos"] .ari-confirm__body {
  font-size: 11px;
  line-height: 1.4;
  margin: 0 0 14px;
  -webkit-user-select: text;
  user-select: text;
}

/* Push buttons: 22px, 6px radius, hairline + faint shadow. */
:root[data-theme="macos"] .ari-confirm .secondary-btn,
:root[data-theme="macos"] .ari-confirm .primary-btn {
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

:root[data-theme="macos"] .ari-confirm .secondary-btn:active {
  background: var(--bg-active);
}

/* Record anyway: the default button. */
:root[data-theme="macos"] .ari-confirm .primary-btn {
  background: var(--accent);
  color: var(--accent-contrast);
  box-shadow: var(--shadow-btn);
}

:root[data-theme="macos"] .ari-confirm .secondary-btn:focus-visible,
:root[data-theme="macos"] .ari-confirm .primary-btn:focus-visible {
  outline: 2px solid var(--focus-ring);
  outline-offset: 1px;
}
</style>
