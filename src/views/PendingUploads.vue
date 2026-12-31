<template>
  <div v-if="items.length > 0" class="pending">
    <div class="group-label">Pending uploads</div>
    <div class="pending-card">
      <!-- Two lines per item: the sidebar is ~250px wide, so Play + Locate on
           the title's line would squeeze the title itself down to nothing. -->
      <div v-for="it in items" :key="it.createdAt" class="pending-item">
        <div class="pi-head">
          <span class="pi-dot" aria-hidden="true" />
          <span class="pi-wave" aria-hidden="true" />
          <span class="pi-title">{{ titleFor(it) }}</span>
          <span class="pi-dur">{{ durationFor(it) }}</span>
        </div>
        <p v-if="isElsewhere(it)" class="pi-elsewhere">{{ elsewhereNote(it) }}</p>
        <!-- Leaving the row disarms this recording's discard confirmation, like
             the "Discard all" row below. -->
        <div class="pi-controls" @mouseleave="disarmItem(it)">
          <span class="pi-play">
            <RecordingAudioPlayer
              :load="() => loadAudio(it)"
              title="Plays the recording buffered on this Mac, not an uploaded copy"
            />
          </span>
          <button
            class="pi-locate"
            title="Show this buffered recording in Finder (~/.ariso/pending-uploads)"
            @click="onLocate(it)"
          >
            Locate
          </button>
          <button
            class="pi-upload"
            type="button"
            :disabled="actionsDisabled || isElsewhere(it)"
            :aria-label="uploadingItem === it.createdAt ? 'Uploading this recording…' : 'Upload this recording now'"
            :title="uploadingItem === it.createdAt ? 'Uploading this recording…' : 'Upload this recording now'"
            @click="onUploadItem(it)"
          >
            <span v-if="uploadingItem === it.createdAt" class="pi-spinner" aria-hidden="true" />
            <svg v-else viewBox="0 0 24 24" class="ic" aria-hidden="true">
              <path d="M21 15v4a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2v-4" />
              <path d="M17 8l-5-5-5 5" />
              <path d="M12 3v12" />
            </svg>
          </button>
          <button
            class="pi-discard"
            type="button"
            :class="{ armed: confirmingItem === it.createdAt }"
            :disabled="actionsDisabled"
            :aria-label="confirmingItem === it.createdAt ? 'Click again to confirm deleting this recording' : 'Delete this buffered recording without uploading it'"
            :title="confirmingItem === it.createdAt ? 'Click again to confirm deleting this recording' : 'Delete this buffered recording without uploading it'"
            @click="onDiscardItem(it)"
          >
            <svg viewBox="0 0 24 24" class="ic" aria-hidden="true">
              <path d="M4 7h16M10 11v6M14 11v6M6 7l1 13h10l1-13M9 7V4h6v3" />
            </svg>
          </button>
        </div>
      </div>
      <!-- Leaving the actions row cancels a pending discard confirmation so the
           destructive second click can't linger armed after the user moves away. -->
      <div class="pending-actions" @mouseleave="confirmingDiscard = false">
        <button
          class="pending-btn upload"
          :disabled="actionsDisabled || uploadable.length === 0"
          @click="onUpload"
        >
          <span v-if="busy" class="spinner" />
          <span v-else>Upload ({{ uploadable.length }})</span>
        </button>
        <button class="pending-btn discard" :disabled="actionsDisabled" @click="onDiscard">
          {{ confirmingDiscard ? 'Confirm discard' : 'Discard all' }}
        </button>
      </div>
    </div>
    <p v-if="error" class="pending-error">{{ error }}</p>
    <!-- A failed retry leaves the buffers untouched (see combineAndUpload), so
         name the recovery path rather than letting the user assume the
         recording is gone. -->
    <p v-if="error" class="pending-recovery">
      Your recording is still saved at {{ bufferPath }}.
    </p>
  </div>
</template>

<script setup lang="ts">
import { ref, computed, onMounted } from 'vue';
import { auth, pending, workspace, type PendingUploadMeta } from '../tauri';
import { combineAndUpload, discardAll, uploadItem, PartialUploadError } from '../composables/usePendingUploads';
import { fetchWorkspaces } from '../composables/useWorkspaces';
import { useMeetingProcessing } from '../composables/useMeetingProcessing';
import RecordingAudioPlayer from './RecordingAudioPlayer.vue';

const processing = useMeetingProcessing();

const emit = defineEmits<{ uploaded: [] }>();

const items = ref<PendingUploadMeta[]>([]);
// The session's workspace, and names for the ones other recordings belong to.
const currentWorkspace = ref<string | null>(null);
const workspaceNames = ref<Map<string, string>>(new Map());
const busy = ref(false);
const error = ref<string | null>(null);
const confirmingDiscard = ref(false);
// The `createdAt` of the one recording whose Discard is armed, if any.
const confirmingItem = ref<string | null>(null);
// A single-recording discard in flight. Kept apart from `busy` so it doesn't
// put the upload spinner on the Upload button.
const discardingItem = ref(false);
// The `createdAt` of the one recording whose per-row Upload is in flight, if any.
const uploadingItem = ref<string | null>(null);
// Any upload or discard in flight locks every action: discarding a buffer
// mid-retry could pull it out from under the combine/upload.
const actionsDisabled = computed(
  () => busy.value || discardingItem.value || uploadingItem.value !== null
);
// Rust resolves this ($HOME on macOS, %USERPROFILE% on Windows, ARISO_ROOT in
// dev), so the recovery line names a folder the user can actually open. The
// literal is only the pre-IPC placeholder and the fallback when the lookup
// fails — better a shorthand path than none at all.
const bufferPath = ref('~/.ariso/pending-uploads');

// Keep pending-upload failures specific enough to explain auth/session states,
// while preserving a short generic fallback for transient network or S3 errors.
function uploadErrorMessage(err: unknown): string {
  const message = err instanceof Error ? err.message : String(err ?? '');
  if (/\b(401|403)\b|unauthori[sz]ed|forbidden|session|sign(?:ed)? in|login|auth/i.test(message)) {
    return 'Upload failed — sign in to Ari again, then retry.';
  }
  return 'Upload failed — try again.';
}

// Recorded in a workspace other than the session's: uploading it now would put
// the meeting in the wrong place. Untagged (older) buffers upload anywhere.
function isElsewhere(it: PendingUploadMeta): boolean {
  return (
    it.organizationId != null &&
    currentWorkspace.value !== null &&
    it.organizationId !== currentWorkspace.value
  );
}
const uploadable = computed(() => items.value.filter((it) => !isElsewhere(it)));

function elsewhereNote(it: PendingUploadMeta): string {
  const name = workspaceNames.value.get(it.organizationId ?? '');
  return name
    ? `Recorded in ${name}. Switch to it in Settings to upload.`
    : 'Recorded in another workspace.';
}

async function refresh(): Promise<void> {
  try {
    currentWorkspace.value = await workspace.currentId();
  } catch (e) {
    console.error('Failed to read the current workspace', e);
    currentWorkspace.value = null;
  }
  try {
    items.value = await pending.list();
  } catch (e) {
    console.error('Failed to list pending uploads', e);
    items.value = [];
  }
  await loadWorkspaceNames();
}

// Only asked for when a note needs a name it doesn't have.
async function loadWorkspaceNames(): Promise<void> {
  const unnamed = items.value.some(
    (it) => isElsewhere(it) && !workspaceNames.value.has(it.organizationId ?? '')
  );
  if (!unnamed) return;
  try {
    workspaceNames.value = new Map((await fetchWorkspaces()).map((w) => [w.id, w.name]));
  } catch (e) {
    console.warn('Failed to name the workspaces of pending uploads', e);
  }
}
defineExpose({ refresh });

function titleFor(it: PendingUploadMeta): string {
  const d = new Date(it.startAt ?? it.createdAt);
  if (Number.isNaN(d.getTime())) return 'Recording';
  return `Recording ${d.toLocaleTimeString(undefined, { hour: '2-digit', minute: '2-digit' })}`;
}

function durationFor(it: PendingUploadMeta): string {
  const mins = Math.floor(it.durationSeconds / 60).toString().padStart(2, '0');
  const secs = (it.durationSeconds % 60).toString().padStart(2, '0');
  return `${mins}:${secs}`;
}

// Reuses the combine command with a single key to read one buffer's mp3 bytes,
// so playback exercises the exact bytes an upload retry would send.
function loadAudio(it: PendingUploadMeta): Promise<ArrayBuffer> {
  return pending.combine([it.createdAt]);
}

// Opens the buffer folder in the OS file manager so the mp3 can be recovered
// by hand — the backend selects this recording's file when it still exists.
async function onLocate(it: PendingUploadMeta): Promise<void> {
  error.value = null;
  try {
    await pending.reveal(it.createdAt);
  } catch (e) {
    console.error('Failed to reveal pending upload', e);
    error.value = 'Could not open the pending uploads folder.';
  }
}

// Retry is only useful when desktop has an Ari session to attach to the upload
// request. Checking first lets the UI explain a signed-out state before the
// native API proxy collapses it into a generic network/backend failure.
async function onUpload(): Promise<void> {
  busy.value = true;
  error.value = null;
  confirmingDiscard.value = false;
  confirmingItem.value = null;
  let leased = false;
  try {
    if (!(await auth.checkSession())) {
      error.value = 'Upload failed — sign in to Ari again, then retry.';
      return;
    }
    currentWorkspace.value = await pending.beginUpload();
    leased = true;
    const meetingIds = await combineAndUpload(uploadable.value);
    // The audio is in, but the server still has to transcribe it. Track each
    // meeting so its Library row and detail panel say "processing" instead of
    // showing the same empty state as a meeting that will never have notes.
    for (const id of meetingIds) processing.markUploaded(id);
    await refresh();
    emit('uploaded');
  } catch (e) {
    console.error('Pending upload failed', e);
    // A partial failure still uploaded some groups — track those as processing
    // and refresh so they drop off the pending list, even though we surface
    // the failure for the group that didn't make it.
    if (e instanceof PartialUploadError && e.uploadedMeetingIds.length > 0) {
      for (const id of e.uploadedMeetingIds) processing.markUploaded(id);
      await refresh();
    }
    error.value = uploadErrorMessage(e);
  } finally {
    if (leased) await endUpload();
    busy.value = false;
  }
}

// Mirrors onUpload but for exactly one buffered recording: same session check and
// error message, but a full failure here can't be partial (it's one group), so
// there's no PartialUploadError case to handle.
async function onUploadItem(it: PendingUploadMeta): Promise<void> {
  confirmingDiscard.value = false;
  confirmingItem.value = null;
  error.value = null;
  uploadingItem.value = it.createdAt;
  let leased = false;
  try {
    if (!(await auth.checkSession())) {
      error.value = 'Upload failed — sign in to Ari again, then retry.';
      return;
    }
    currentWorkspace.value = await pending.beginUpload();
    leased = true;
    if (isElsewhere(it)) return; // the row now says where it belongs
    const meetingId = await uploadItem(it);
    processing.markUploaded(meetingId);
    await refresh();
    emit('uploaded');
  } catch (e) {
    console.error('Pending upload failed', e);
    error.value = uploadErrorMessage(e);
  } finally {
    if (leased) await endUpload();
    uploadingItem.value = null;
  }
}

async function endUpload(): Promise<void> {
  try {
    await pending.endUpload();
  } catch (e) {
    console.error('Failed to end the pending upload', e);
  }
}

function disarmItem(it: PendingUploadMeta): void {
  if (confirmingItem.value === it.createdAt) confirmingItem.value = null;
}

// Two clicks, like "Discard all": the first arms this recording (disarming any
// other), the second deletes just its buffer.
async function onDiscardItem(it: PendingUploadMeta): Promise<void> {
  confirmingDiscard.value = false;
  if (confirmingItem.value !== it.createdAt) {
    confirmingItem.value = it.createdAt;
    return;
  }
  confirmingItem.value = null;
  discardingItem.value = true;
  error.value = null;
  try {
    await pending.discardAudio(it.createdAt);
    await refresh();
  } catch (e) {
    console.error('Discard pending upload failed', e);
    error.value = 'Could not discard this recording.';
  } finally {
    discardingItem.value = false;
  }
}

async function onDiscard(): Promise<void> {
  confirmingItem.value = null;
  if (!confirmingDiscard.value) {
    confirmingDiscard.value = true;
    return;
  }
  busy.value = true;
  try {
    await discardAll(items.value);
    await refresh();
  } catch (e) {
    console.error('Discard all failed', e);
  } finally {
    confirmingDiscard.value = false;
    busy.value = false;
  }
}

onMounted(async () => {
  await refresh();
  try {
    bufferPath.value = await pending.bufferPath();
  } catch (e) {
    // Keep the placeholder: a missing path must not cost the user the list.
    console.error('Failed to resolve the pending uploads path', e);
  }
});
</script>

<style scoped>
.pending {
  display: flex;
  flex-direction: column;
  gap: 6px;
  padding: 6px;
  flex-shrink: 0;
}
.group-label {
  font-size: 11px;
  font-weight: 600;
  letter-spacing: 1.5px;
  color: var(--text-tertiary);
  padding: 14px 10px 4px;
}
.pending-card {
  width: 100%;
  box-sizing: border-box;
  overflow: hidden;
  border: 1px solid var(--border-soft);
  border-radius: 12px;
  background: var(--bg-card-glass);
  box-shadow: inset 0 1px 0 var(--highlight-card), 0 1px 2px var(--shadow-card-soft);
}
.pending-item {
  display: flex;
  flex-direction: column;
  gap: 6px;
  padding: 10px;
  box-sizing: border-box;
}
.pi-head {
  display: flex;
  align-items: center;
  gap: 7px;
  min-width: 0;
}
.pi-elsewhere {
  margin: 0;
  font-size: 12px;
  line-height: 1.35;
  color: var(--text-secondary);
}
.pi-controls {
  display: flex;
  align-items: center;
  gap: 7px;
  min-width: 0;
}
.pending-item + .pending-item {
  border-top: 1px solid var(--border-section);
}
.pi-dot {
  width: 12px;
  height: 12px;
  flex: 0 0 12px;
  border-radius: 999px;
  background: var(--bg-dot);
  box-shadow: inset 0 1px 1px var(--shadow-dot);
}
.pi-wave {
  width: 20px;
  height: 24px;
  flex: 0 0 20px;
  background:
    linear-gradient(var(--text-faint), var(--text-faint)) 0 50% / 3px 10px no-repeat,
    linear-gradient(var(--text-faint), var(--text-faint)) 6px 50% / 3px 24px no-repeat,
    linear-gradient(var(--text-faint), var(--text-faint)) 12px 50% / 3px 17px no-repeat,
    linear-gradient(var(--text-faint), var(--text-faint)) 18px 50% / 3px 10px no-repeat;
  border-radius: 999px;
}
.pi-title {
  flex: 1;
  min-width: 0;
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
  color: var(--text);
  font-size: 14px;
  font-weight: 500;
  line-height: 1.25;
}
.pi-dur {
  flex-shrink: 0;
  color: var(--text-secondary);
  font-size: 13px;
  font-weight: 600;
  font-variant-numeric: tabular-nums;
}
/* Collapsed, the Play button sits directly beside Locate; expanded, the
   <audio> element claims the rest of the line and pushes Locate to the edge. */
.pi-play {
  display: flex;
  align-items: center;
  flex: 0 1 auto;
  min-width: 0;
}
.pi-play:has(.audio-el) {
  flex: 1 1 auto;
}
/* Once playing, let the native controls fill the controls line beside Locate
   instead of the <audio> element's intrinsic ~300px width overflowing it. */
.pi-play :deep(.audio-el) {
  width: 100%;
  min-width: 0;
  flex: 1 1 auto;
}
/* Matches the player's Play button so the pair reads as one control group. */
.pi-locate {
  flex-shrink: 0;
  font-family: inherit;
  font-size: 13px;
  padding: 5px 10px;
  border-radius: 6px;
  border: 1px solid var(--border-locate);
  background: var(--bg-surface);
  color: var(--text-body);
  cursor: pointer;
  white-space: nowrap;
}
.pi-locate:hover {
  background: var(--bg-window);
  border-color: var(--border-control-hover);
}
/* Icon-only, same footprint as Locate; muted like the old "Discard" text, red
   once armed so the confirming second click reads as destructive. */
.pi-upload,
.pi-discard {
  flex-shrink: 0;
  display: flex;
  align-items: center;
  justify-content: center;
  width: 28px;
  height: 28px;
  padding: 0;
  border-radius: 6px;
  border: 1px solid var(--border-control);
  background: var(--bg-surface);
  color: var(--text-secondary);
  cursor: pointer;
}
.pi-upload:not(:disabled):hover,
.pi-discard:not(:disabled):hover {
  background: var(--bg-window);
  border-color: var(--border-control-hover);
  color: var(--text);
}
.pi-upload .ic,
.pi-discard .ic {
  width: 16px;
  height: 16px;
  fill: none;
  stroke: currentColor;
  stroke-width: 2;
  stroke-linecap: round;
  stroke-linejoin: round;
}
.pi-discard.armed,
.pi-discard.armed:not(:disabled):hover {
  border-color: var(--danger-border-soft);
  color: var(--danger-text-soft);
}
.pi-upload:disabled,
.pi-discard:disabled { opacity: 0.6; cursor: default; }
.pi-spinner {
  width: 14px;
  height: 14px;
  border: 2px solid var(--spinner-track);
  border-top-color: var(--accent);
  border-radius: 50%;
  animation: spin 0.8s linear infinite;
}
.pending-error {
  margin: 0 10px;
  color: var(--danger-text-soft);
  font-size: 12px;
}
.pending-recovery {
  margin: 2px 10px 0;
  color: var(--text-secondary);
  font-size: 11px;
}
.pending-actions {
  display: flex;
  align-items: center;
  justify-content: flex-end;
  gap: 14px;
  min-height: 56px;
  padding: 10px 12px;
  border-top: 1px solid var(--border-section);
  box-sizing: border-box;
}
.pending-btn {
  display: flex;
  align-items: center;
  justify-content: center;
  min-width: 0;
  height: 34px;
  border: 1px solid transparent;
  border-radius: 999px;
  font-family: inherit;
  font-size: 14px;
  font-weight: 600;
  cursor: pointer;
  transition: background 0.12s, border-color 0.12s, color 0.12s;
}
.pending-btn:disabled { opacity: 0.6; cursor: default; }
.upload {
  flex: 0 1 128px;
  background: var(--accent);
  color: var(--accent-contrast);
}
.upload:not(:disabled):hover { background: var(--accent-hover); }
.discard {
  flex: 0 1 126px;
  background: var(--bg-input-glass);
  border-color: var(--border-control);
  color: var(--text-secondary);
}
.discard:not(:disabled):hover {
  background: var(--bg-surface);
  border-color: var(--border-control-hover);
  color: var(--text);
}
.spinner {
  width: 14px;
  height: 14px;
  border: 2px solid var(--on-accent-spinner-track);
  border-top-color: var(--bg-surface);
  border-radius: 50%;
  animation: spin 0.8s linear infinite;
}
@keyframes spin { to { transform: rotate(360deg); } }

/* macOS theme */
/* Sidebar box: a sidebar group title over a hairline-bordered box of compact
   rows with push buttons; Upload is the default button. */
:root[data-theme="macos"] .pending {
  gap: 4px;
  padding: 0 0 6px;
}

:root[data-theme="macos"] .group-label {
  font-size: 11px;
  font-weight: 600;
  letter-spacing: normal;
  color: var(--text-secondary);
  padding: 10px 8px 4px;
}

:root[data-theme="macos"] .pending-card {
  border: none;
  border-radius: 8px;
  box-shadow: 0 0 0 0.5px var(--border-soft);
}

:root[data-theme="macos"] .pending-item {
  gap: 6px;
  padding: 8px;
}

:root[data-theme="macos"] .pending-item + .pending-item,
:root[data-theme="macos"] .pending-actions {
  border-top-width: 0.5px;
}

:root[data-theme="macos"] .pi-dot {
  width: 10px;
  height: 10px;
  flex-basis: 10px;
}

:root[data-theme="macos"] .pi-title {
  font-size: 13px;
  font-weight: 400;
}

:root[data-theme="macos"] .pi-dur {
  font-size: 11px;
  font-weight: 400;
}

/* Push buttons. */
:root[data-theme="macos"] .pi-locate,
:root[data-theme="macos"] .pi-locate:hover,
:root[data-theme="macos"] .pi-upload,
:root[data-theme="macos"] .pi-discard,
:root[data-theme="macos"] .pi-upload:not(:disabled):hover,
:root[data-theme="macos"] .pi-discard:not(:disabled):hover {
  height: 22px;
  border: none;
  border-radius: 6px;
  background: var(--bg-control);
  box-shadow: 0 0 0 0.5px var(--border-strong), var(--shadow-btn);
}

:root[data-theme="macos"] .pi-locate,
:root[data-theme="macos"] .pi-locate:hover {
  display: inline-flex;
  align-items: center;
  padding: 0 8px;
  color: var(--text);
}

:root[data-theme="macos"] .pi-upload,
:root[data-theme="macos"] .pi-discard,
:root[data-theme="macos"] .pi-upload:not(:disabled):hover,
:root[data-theme="macos"] .pi-discard:not(:disabled):hover {
  width: 26px;
  color: var(--text-secondary);
}

:root[data-theme="macos"] .pi-upload .ic,
:root[data-theme="macos"] .pi-discard .ic {
  width: 13px;
  height: 13px;
}

/* Armed discard keeps its destructive red. */
:root[data-theme="macos"] .pi-discard.armed,
:root[data-theme="macos"] .pi-discard.armed:not(:disabled):hover {
  box-shadow: 0 0 0 0.5px var(--danger-border-soft), var(--shadow-btn);
  color: var(--danger-text-soft);
}

:root[data-theme="macos"] .pending-actions {
  gap: 8px;
  min-height: 0;
  padding: 8px;
}

:root[data-theme="macos"] .pending-btn {
  height: 22px;
  border: none;
  border-radius: 6px;
  font-size: 13px;
  font-weight: 400;
}

:root[data-theme="macos"] .upload,
:root[data-theme="macos"] .upload:not(:disabled):hover {
  background: var(--accent);
  box-shadow: var(--shadow-btn);
}

:root[data-theme="macos"] .discard,
:root[data-theme="macos"] .discard:not(:disabled):hover {
  background: var(--bg-control);
  box-shadow: 0 0 0 0.5px var(--border-strong), var(--shadow-btn);
  color: var(--text);
}

:root[data-theme="macos"] .spinner {
  border-top-color: var(--accent-contrast);
}

:root[data-theme="macos"] .pending-error {
  margin: 0 8px;
  font-size: 11px;
}

:root[data-theme="macos"] .pending-recovery {
  margin: 2px 8px 0;
}

/* Recording titles, the error and the saved-at path are content people copy. */
:root[data-theme="macos"] .pi-title,
:root[data-theme="macos"] .pending-error,
:root[data-theme="macos"] .pending-recovery {
  -webkit-user-select: text;
  user-select: text;
}
</style>
