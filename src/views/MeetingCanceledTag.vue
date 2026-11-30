<template>
  <span class="canceled-tag" title="This meeting was canceled">
    <svg class="canceled-tag__icon" viewBox="0 0 16 16" fill="none" aria-hidden="true">
      <circle cx="8" cy="8" r="6" stroke="currentColor" stroke-width="1.6" />
      <path d="M4.6 11.4 11.4 4.6" stroke="currentColor" stroke-width="1.6" stroke-linecap="round" />
    </svg>
    <span>Canceled</span>
  </span>
</template>

<script setup lang="ts"></script>

<style scoped>
.canceled-tag {
  display: inline-flex;
  align-items: center;
  gap: 4px;
  padding: 2px 8px;
  border-radius: 999px;
  background: var(--danger-bg-soft);
  color: var(--danger-text);
  font-size: 12px;
  font-weight: 600;
  white-space: nowrap;
}
.canceled-tag__icon {
  width: 12px;
  height: 12px;
}

/* macOS theme */
/* 11px tag. */
:root[data-theme="macos"] .canceled-tag {
  gap: 3px;
  padding: 1px 7px;
  font-size: 11px;
  font-weight: 500;
}

:root[data-theme="macos"] .canceled-tag__icon {
  width: 10px;
  height: 10px;
}
</style>
