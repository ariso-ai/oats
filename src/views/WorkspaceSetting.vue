<template>
  <div class="workspace">
    <div class="workspace-row">
      <span id="workspace-label" class="workspace-label">Workspace</span>
      <span v-if="status === 'loading'" class="workspace-note">Loading…</span>
      <span v-else-if="status === 'error'" class="workspace-failed">
        <span class="workspace-note" role="alert">Couldn't load workspaces</span>
        <button type="button" class="workspace-retry" @click="refresh">Retry</button>
      </span>
      <span v-else-if="workspaces.length === 0" class="workspace-note">
        No workspaces available
      </span>
      <span v-else-if="workspaces.length === 1" class="workspace-name">
        {{ workspaces[0].name }}
      </span>
      <span v-else class="workspace-select-wrap">
        <select
          class="workspace-select"
          aria-labelledby="workspace-label"
          :aria-busy="switching"
          :disabled="disabled || switching"
          :value="current?.id ?? ''"
          @change="onChange"
        >
          <option v-if="!current" value="" disabled>Choose a workspace</option>
          <option v-for="w in workspaces" :key="w.id" :value="w.id">{{ w.name }}</option>
        </select>
        <svg class="workspace-chevron" viewBox="0 0 24 24" aria-hidden="true">
          <polyline points="6 9 12 15 18 9" />
        </svg>
      </span>
    </div>
    <p v-if="switchError" class="workspace-hint workspace-hint--err" role="alert">
      {{ switchError }}
    </p>
    <p v-else-if="disabled && workspaces.length > 1" class="workspace-hint">
      Workspace can't be changed while recording.
    </p>
  </div>
</template>

<script setup lang="ts">
import { onMounted } from 'vue';
import { useWorkspaces } from '../composables/useWorkspaces';

// Mount only while signed in on the Ariso backend: it asks the network.
defineProps<{ disabled: boolean }>();

const { workspaces, status, current, switching, switchError, refresh, switchTo } =
  useWorkspaces();
defineExpose({ refresh });

async function onChange(event: Event): Promise<void> {
  const select = event.target as HTMLSelectElement;
  await switchTo(select.value);
  // Vue leaves the DOM value alone when the bound one didn't change, so a
  // failed switch would go on showing the workspace that was picked.
  select.value = current.value?.id ?? '';
}

onMounted(refresh);
</script>

<style scoped>
.workspace {
  margin-top: 12px;
}
.workspace-row {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 12px;
}
.workspace-label {
  flex-shrink: 0;
  font-size: 14px;
  color: var(--text);
}
.workspace-name {
  min-width: 0;
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
  font-size: 13px;
  color: var(--text);
}
.workspace-note {
  font-size: 13px;
  color: var(--text-secondary);
}
.workspace-failed {
  display: flex;
  align-items: center;
  gap: 8px;
}
.workspace-select-wrap {
  position: relative;
  display: flex;
  align-items: center;
  min-width: 0;
}
.workspace-select,
.workspace-retry {
  font-family: inherit;
  font-size: 13px;
  padding: 5px 12px;
  border: 1px solid var(--border-strong);
  border-radius: 999px;
  background: var(--bg-surface);
  box-shadow: var(--shadow-card);
  color: var(--text);
  cursor: pointer;
}
.workspace-select {
  appearance: none;
  max-width: 100%;
  padding-right: 30px;
  text-overflow: ellipsis;
}
.workspace-select:focus-visible,
.workspace-retry:focus-visible {
  outline: 2px solid var(--focus-ring);
  outline-offset: 1px;
}
.workspace-select:disabled {
  opacity: 0.5;
  cursor: not-allowed;
}
.workspace-chevron {
  position: absolute;
  right: 11px;
  width: 14px;
  height: 14px;
  fill: none;
  stroke: var(--text-tertiary);
  stroke-width: 2;
  stroke-linecap: round;
  stroke-linejoin: round;
  pointer-events: none;
}
.workspace-hint {
  margin: 8px 0 0;
  font-size: 12px;
  color: var(--text-secondary);
}
.workspace-hint--err {
  color: var(--danger-text-soft);
}

/* macOS theme */
:root[data-theme="macos"] .workspace {
  position: relative;
  margin-top: 0;
}
:root[data-theme="macos"] .workspace::before {
  content: "";
  position: absolute;
  top: 0;
  left: 0;
  right: -10px;
  height: 0.5px;
  background: var(--border-alt);
}
:root[data-theme="macos"] .workspace-row {
  min-height: 36px;
}
:root[data-theme="macos"] .workspace-label {
  font-size: 13px;
}
:root[data-theme="macos"] .workspace-select,
:root[data-theme="macos"] .workspace-retry {
  height: 20px;
  padding: 0 8px;
  border: none;
  border-radius: 5px;
  background: var(--bg-control);
  box-shadow: 0 0 0 0.5px var(--border-strong), var(--shadow-btn);
}
:root[data-theme="macos"] .workspace-select {
  padding-right: 20px;
}
:root[data-theme="macos"] .workspace-chevron {
  right: 5px;
  width: 10px;
  height: 10px;
  stroke: var(--text-secondary);
}
:root[data-theme="macos"] .workspace-hint {
  margin-top: 0;
  padding-bottom: 8px;
  font-size: 11px;
}
</style>
