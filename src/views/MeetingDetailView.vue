<template>
  <div ref="cardEl" class="card">
    <div v-if="loading" class="card-state">
      <span class="spinner" />
      <span>Loading meeting…</span>
    </div>
    <div v-else-if="error" class="card-state card-state--error">{{ error }}</div>

    <template v-else-if="detail">
      <!-- Header: title + subtitle, share / link / close -->
      <header class="card-head">
        <div class="head-titles">
          <input
            v-if="editingTitle"
            ref="titleInput"
            v-model="titleDraft"
            class="head-title head-title--input"
            type="text"
            :disabled="savingTitle"
            aria-label="Meeting title"
            @keydown.enter.prevent="commitTitle"
            @keydown.esc.prevent="cancelTitleEdit"
            @blur="onTitleBlur"
          />
          <h1
            v-else
            class="head-title"
            :class="{ 'head-title--editable': canEditTitle }"
            :role="canEditTitle ? 'button' : undefined"
            :tabindex="canEditTitle ? 0 : undefined"
            :title="canEditTitle ? 'Click to rename' : undefined"
            @click="startTitleEdit"
            @keydown.enter="startTitleEdit"
          >{{ detail.title }}</h1>
          <p v-if="editingTitle && titleError" class="head-title-error" role="alert">
            ⚠ {{ titleError }} ({{ titleDraft.trim().length }}/{{ TITLE_MAX_CHARS }})
          </p>
          <p class="head-sub">{{ subtitle }}</p>
        </div>
        <div class="head-actions">
          <button
            v-if="canOpenInAriso"
            class="btn-open-ariso"
            type="button"
            title="Open in Ariso"
            @click="onOpenInArisoClick"
          >
            <svg viewBox="0 0 24 24" class="ic"><path d="M14 4h6v6" /><path d="M20 4L10 14" /><path d="M18 13v6a1 1 0 0 1-1 1H5a1 1 0 0 1-1-1V7a1 1 0 0 1 1-1h6" /></svg>
            Open in Ariso
          </button>
          <button
            v-if="canShare"
            ref="shareBtn"
            class="btn-share"
            type="button"
            title="Share"
            @click="onShareClick"
          >
            <svg viewBox="0 0 24 24" class="ic"><path d="M4 12v7a1 1 0 0 0 1 1h14a1 1 0 0 0 1-1v-7" /><path d="M16 6l-4-4-4 4" /><path d="M12 2v13" /></svg>
            Share
          </button>
          <!-- Local notes only: Ariso meetings are deleted server-side, and
               `ArisoBackend.deleteMeeting` refuses. -->
          <button
            v-if="detail.isLocal"
            class="note-del-btn"
            type="button"
            :disabled="!canDeleteNote"
            :title="deleteDisabledReason ?? 'Delete this note'"
            @click="askDeleteNote"
          >
            <svg viewBox="0 0 24 24" class="ic"><path d="M4 7h16M10 11v6M14 11v6M6 7l1 13h10l1-13M9 7V4h6v3" /></svg>
            Delete
          </button>
          <button class="btn-icon btn-close" type="button" aria-label="Close" title="Close" @click="emit('close')">
            <svg viewBox="0 0 24 24" class="ic"><path d="M6 6l12 12M18 6L6 18" /></svg>
          </button>
        </div>
      </header>

      <p v-if="noteDeleteError" class="note-delete-error" role="alert">⚠ {{ noteDeleteError }}</p>
      <p v-if="openInArisoError" class="note-delete-error open-ariso-error" role="alert">⚠ {{ openInArisoError }}</p>

      <ShareMeetingPopover
        v-if="showShare && detail && !detail.isLocal"
        :detail="detail"
        :meeting-id="detail.id"
        :anchor="shareAnchor"
        @close="showShare = false"
      />

      <!-- Meta band: duration · attendees · category -->
      <div v-if="hasMeta" class="card-meta">
        <div v-if="durationLabel" class="meta-item">
          <svg viewBox="0 0 24 24" class="ic"><path d="M12 8v4l3 2m6-2a9 9 0 1 1-18 0 9 9 0 0 1 18 0z" /></svg>
          <span class="dur">{{ durationLabel }}</span>
        </div>
        <div v-if="detail.participants.length" class="meta-item attendees">
          <button
            ref="attendeesBtn"
            type="button"
            class="attendees-trigger"
            aria-haspopup="true"
            :aria-expanded="showAttendees"
            title="Show attendees"
            @click="onAttendeesClick"
          >
            <span class="avatars">
              <span
                v-for="(p, i) in detail.participants.slice(0, 4)"
                :key="i"
                class="avatar"
                :style="{ background: avatarColor(i) }"
              >{{ initials(p.name || p.email) }}</span>
              <span v-if="detail.participants.length > 4" class="avatar avatar--more">+{{ detail.participants.length - 4 }}</span>
            </span>
            <span class="attendees-label">{{ detail.participants.length }} Attendees</span>
            <svg viewBox="0 0 24 24" class="ic attendees-caret" :class="{ open: showAttendees }" aria-hidden="true"><path d="M19 9l-7 7-7-7" /></svg>
          </button>

          <!-- Attendees dropdown. Fixed-positioned (like the share popover)
               so it escapes the card's `overflow: hidden`; the full-screen
               overlay closes it on any outside click, and Escape closes it
               from the keyboard. -->
          <template v-if="showAttendees">
            <div class="attendees-overlay" @click="showAttendees = false" />
            <div class="attendees-menu" :style="attendeesMenuStyle">
              <div class="attendees-menu-head">Attendees</div>
              <ul class="attendees-list">
                <li
                  v-for="(p, i) in detail.participants"
                  :key="i"
                  class="attendee-row"
                >
                  <span class="avatar avatar--sm" :style="{ background: avatarColor(i) }">{{ initials(p.name || p.email) }}</span>
                  <span class="attendee-info">
                    <span class="attendee-name">{{ p.name || p.email || 'Guest' }}<span v-if="p.self" class="attendee-me"> (me)</span></span>
                    <span v-if="p.email && p.name" class="attendee-email">{{ p.email }}</span>
                  </span>
                  <span
                    v-if="p.role"
                    class="attendee-role"
                    :class="{ 'attendee-role--host': p.role === 'host' }"
                  >{{ p.role }}</span>
                </li>
              </ul>
            </div>
          </template>
        </div>

        <!-- Speakers (host only). Sits with the attendee list because that is
             what it edits, and reads as its pair: both open onto a list of
             people. Microphone glyph for the diarized-voice list, the way the
             clock stands in for duration. -->
        <div v-if="canAssignSpeakers || canRenameLocalSpeakers" class="meta-item speakers">
          <button
            ref="speakersBtn"
            type="button"
            class="speakers-trigger"
            aria-haspopup="true"
            :aria-expanded="speakersOpen"
            :title="canRenameLocalSpeakers ? 'Rename speakers' : 'Assign speakers'"
            @click="onSpeakersClick"
          >
            <svg viewBox="0 0 24 24" class="ic"><path d="M12 1a3 3 0 0 0-3 3v8a3 3 0 0 0 6 0V4a3 3 0 0 0-3-3z" /><path d="M19 10v2a7 7 0 0 1-14 0v-2" /><path d="M12 19v4" /></svg>
            <span class="speakers-label">{{ speakersLabel }}</span>
            <svg viewBox="0 0 24 24" class="ic attendees-caret" :class="{ open: speakersOpen }" aria-hidden="true"><path d="M19 9l-7 7-7-7" /></svg>
          </button>
        </div>

        <span v-if="detail.meetingType" class="chip">
          <span class="chip-hash">#</span>{{ formatType(detail.meetingType) }}
        </span>
        <!-- A canceled meeting is marked as such, and never advertises Ari's
             auto-join: the bot won't join a meeting that isn't happening. -->
        <MeetingCanceledTag v-if="detail?.canceled" class="meta-canceled" />
        <AriWillJoinTag v-else-if="ariChip" :joined="ariChip === 'joined'" class="meta-ari" />
      </div>

      <div v-else class="divider" />

      <SpeakerAssignPopover
        v-if="speakers.open.value"
        :assignment="speakers"
        :anchor="speakersAnchor"
        @close="closeSpeakers"
      />

      <LocalSpeakerRenamePopover
        v-if="localSpeakers.open.value"
        :rename="localSpeakers"
        :anchor="speakersAnchor"
        @close="closeSpeakers"
      />

      <!-- Tabs + generation status. The row also carries the status chip on its
           own: a cloud meeting still being processed has no tabs yet, and the
           chip is the only thing that tells it apart from one that will never
           have notes. -->
      <div v-if="availableTabs.length || showStatusChip" class="card-tabs" :class="{ 'card-tabs--translate': showTranslation }">
        <div class="tab-lead">
        <div class="segment">
          <button
            v-for="t in availableTabs"
            :key="t.key"
            class="seg-btn"
            :class="{ 'seg-btn--active': activeTab === t.key }"
            type="button"
            :disabled="t.disabled"
            @click="onTabClick(t)"
          >{{ t.label }}</button>
        </div>
        <!-- Shares a wrapper with the tabs so it always matches their height. -->
        <div v-if="showTranslation" class="tab-translate" :aria-busy="translation.busy.value">
          <select
            class="translate-select"
            aria-label="Translate to"
            title="Translate to"
            :value="translation.language.value"
            @change="translation.select(($event.target as HTMLSelectElement).value)"
          >
            <option value="">{{ translation.language.value ? 'Off' : 'Translate to…' }}</option>
            <option v-for="l in translation.languages.value" :key="l.id" :value="l.id">{{ l.name }}</option>
          </select>
          <span v-if="translation.busy.value" class="spinner translate-mark" />
          <svg v-else viewBox="0 0 24 24" class="ic translate-mark" aria-hidden="true"><path d="M6 9l6 6 6-6" /></svg>
        </div>
        </div>
        <div v-if="showStatusChip" class="tab-status">
          <span v-if="statusGenerating" class="spinner spinner--sm" />
          <span v-if="statusLabel" class="tab-status-label" :class="{ 'tab-status-label--err': !statusGenerating }">
            {{ statusLabel }}
          </span>
          <button
            v-if="showRetry"
            class="tab-retry"
            type="button"
            :disabled="progress.retrying.value"
            @click="onRetry"
          >Retry</button>
        </div>
        <button
          v-if="showRegenerate"
          class="tab-regen"
          type="button"
          title="Regenerate AI Notes from the transcript"
          @click="onRegenerate"
        >
          <svg viewBox="0 0 24 24" class="ic"><path d="M21 12a9 9 0 1 1-2.64-6.36" /><path d="M21 3v6h-6" /></svg>
          Regenerate notes
        </button>
        <!-- The single-recording play control rides in the tab row ahead of Download.
             Multi-clip recordings keep their per-clip players in the pane below, since
             that is a list rather than one button. -->
        <div v-if="showTabAudio" class="tab-audio">
          <RecordingAudioPlayer :key="detail.id" :load="loadAudio" />
        </div>
        <!-- Download audio = byte-for-byte copy of the recording's audio file.
             Shown only on the Transcript tab for local recordings with audio,
             next to the transcript download button. -->
        <button
          v-if="showDownloadAudio"
          class="tab-download"
          type="button"
          :disabled="downloadingAudio"
          title="Download audio"
          @click="onDownloadAudioClick"
        >
          <svg viewBox="0 0 24 24" class="ic"><path d="M21 15v4a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2v-4" /><path d="M7 10l5 5 5-5" /><path d="M12 15V3" /></svg>
          <span class="tab-download-label" data-short="Audio">Download audio</span>
        </button>
        <!-- Download = copy the recording's existing transcript.md to a path the user
             picks. Sits in the tab row beside Regenerate notes, and like it is shown only
             when usable rather than rendered-and-disabled. Local only: an Ariso transcript
             is structured chunks fetched lazily, not a file on disk. -->
        <button
          v-if="showDownloadTranscript"
          class="tab-download"
          type="button"
          :disabled="downloadingTranscript"
          title="Download transcript"
          @click="onDownloadTranscriptClick"
        >
          <svg viewBox="0 0 24 24" class="ic"><path d="M21 15v4a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2v-4" /><path d="M7 10l5 5 5-5" /><path d="M12 15V3" /></svg>
          <span class="tab-download-label" data-short="Text">Download</span>
        </button>
      </div>

      <!-- Content -->
      <div ref="contentEl" class="card-content">
        <div v-if="!availableTabs.length" class="content-empty">
          {{ detail.isLocal ? 'No notes or transcript yet for this recording.' : 'No notes available for this meeting yet.' }}
        </div>

        <!-- Prep pane. v-if (not v-show) is fine — the pane holds no editor
             state worth preserving. -->
        <div v-if="activeTab === 'prep'" class="tab-pane prep-pane">
          <div v-if="loadingPrep" class="card-state"><span class="spinner" /><span>Loading prep…</span></div>
          <div v-else-if="prepError" class="card-state card-state--error">{{ prepError }}</div>
          <div v-else-if="prepContent" class="md" v-html="renderMarkdown(prepContent)" />
          <div v-else class="content-empty">No prep available.</div>
        </div>

        <div v-show="activeTab === 'note'" class="tab-pane">
          <!-- Local note -->
          <div
            v-if="detail.isLocal && localNoteMarkdown"
            class="md"
            :title="isCapturing ? 'Available after the recording finishes' : undefined"
            @change="onNoteTaskToggle"
            v-html="renderMarkdown(localNoteMarkdown, { interactiveTasks: !isCapturing })"
          />

          <!-- Ariso rich content -->
          <template v-if="!detail.isLocal">
            <section v-if="detail.digest" class="sec">
              <h3 class="sec-h">Quick Digest</h3>
              <div class="md" v-html="renderMarkdown(detail.digest)" />
            </section>

            <section v-if="detail.actionItems.length" class="sec" data-action-items>
              <h3 class="sec-h">Action Items <span class="count">{{ detail.actionItems.length }}</span></h3>
              <ArisoActionItems
                :meeting-id="detail.id"
                :meeting-title="detail.title"
                :items="detail.actionItems"
                :participants="detail.participants"
                :todos-changed="onArisoTodosChanged"
              />
            </section>

            <section v-if="detail.summary" class="sec">
              <div class="acc">
                <button class="acc-btn" type="button" @click="showFullNotes = !showFullNotes">
                  <span>Full Meeting Notes</span>
                  <svg viewBox="0 0 24 24" class="ic chevron" :class="{ open: showFullNotes }"><path d="M19 9l-7 7-7-7" /></svg>
                </button>
                <div v-if="showFullNotes" class="acc-body"><div class="md" v-html="renderMarkdown(detail.summary)" /></div>
              </div>
            </section>
          </template>
        </div>

        <div v-show="activeTab === 'assessment'" class="tab-pane">
          <section v-if="detail.score !== undefined" class="sec">
            <h3 class="sec-h">Meeting Assessment</h3>
            <div class="assess-score">
              <div class="score-circle" :style="{ background: scoreBadge?.bg, color: scoreBadge?.text, boxShadow: `0 0 0 4px ${scoreBadge?.ring}` }">{{ detail.score }}</div>
              <div>
                <div class="score-label">{{ scoreBadge?.label }}</div>
                <div class="score-sub">out of 5</div>
              </div>
            </div>
            <div v-if="detail.rationale" class="assess-block"><div class="assess-h">Why this score</div><p>{{ detail.rationale }}</p></div>
            <div v-if="detail.recommendation" class="assess-block"><div class="assess-h">Recommendation</div><p>{{ detail.recommendation }}</p></div>
          </section>

          <section v-if="hasCoaching" class="sec">
            <div class="coaching">
              <h3 class="sec-h">Your Coaching</h3>
              <div v-if="detail.coaching?.strengths?.length" class="coach-block">
                <div class="coach-h coach-h--green">Strengths</div>
                <ul class="coach-list"><li v-for="(s, i) in detail.coaching!.strengths" :key="i"><span class="bullet bullet--green">•</span>{{ s }}</li></ul>
              </div>
              <div v-if="detail.coaching?.improvements?.length" class="coach-block">
                <div class="coach-h coach-h--amber">Areas to Grow</div>
                <ul class="coach-list"><li v-for="(s, i) in detail.coaching!.improvements" :key="i"><span class="bullet bullet--amber">•</span>{{ s }}</li></ul>
              </div>
              <div v-if="detail.coaching?.patterns" class="coach-block coach-pattern">
                <div class="coach-h coach-h--purple">Pattern Observed</div>
                <p>{{ detail.coaching!.patterns }}</p>
              </div>
            </div>
          </section>
        </div>

        <div v-show="activeTab === 'transcript'" class="tab-pane">
          <p v-if="transcriptDownloadError" class="transcript-download-error" role="alert">
            ⚠ {{ transcriptDownloadError }}
          </p>
          <p v-if="audioDownloadError" class="transcript-download-error" role="alert">
            ⚠ {{ audioDownloadError }}
          </p>
          <!-- Audio playback sits right under the tabs, surfaced only while the
               Transcript tab is active; keyed by meeting id so switching selection
               remounts the player instead of leaking the previous blob URL. Both
               backends resolve their bytes lazily through loadAudio -> the backend's
               getMeetingAudio (Ariso fetches /meeting-notes/{id}/audio, local reads
               read_recording_audio off disk), and the player shows "No audio" when
               that resolves to null. -->
          <div v-if="activeTab === 'transcript' && audioClips.length > 1" class="card-audio">
            <div
              v-for="(clip, i) in audioClips"
              :key="clip.transcript_id"
              class="clip-row"
              :class="{ 'clip-row--active': clip.transcript_id === activeClipId }"
              role="button"
              tabindex="0"
              :aria-pressed="clip.transcript_id === activeClipId"
              @click="activeClipId = clip.transcript_id"
              @keydown.enter="activeClipId = clip.transcript_id"
              @keydown.space.prevent="activeClipId = clip.transcript_id"
            >
              <span class="clip-label">{{ clipLabel(clip, i) }}</span>
              <RecordingAudioPlayer :key="clip.transcript_id" :load="() => loadClipAudio(clip)" />
              <button
                v-if="showPerClipDelete"
                class="clip-del-btn"
                type="button"
                :disabled="deletingClip"
                title="Delete this recording"
                @click.stop="askDeleteClip(clip)"
              >
                Delete
              </button>
            </div>
            <p v-if="clipDeleteError" class="clip-delete-error" role="alert">⚠ {{ clipDeleteError }}</p>
          </div>

          <p v-if="showTranslation && translation.needsDownload.value.length" class="translate-status" role="status">
            To translate from {{ translation.needsDownload.value.join(', ') }}, add both languages in System
            Settings → General → Language &amp; Region → Translation Languages.
            <button class="translate-retry" type="button" @click="translation.retry()">Try again</button>
          </p>
          <p v-else-if="showTranslation && translation.failed.value" class="translate-status translate-status--err" role="status">
            Translation failed.
            <button class="translate-retry" type="button" @click="translation.retry()">Try again</button>
          </p>

          <div v-if="loadingTranscript" class="card-state"><span class="spinner" /><span>Loading transcript…</span></div>
          <div v-else-if="showSavedTranscript && transcriptMarkdown" class="md" v-html="renderMarkdown(transcriptMarkdown)" />
          <ol
            v-else-if="showSavedTranscript && displayedChunks?.length"
            class="transcript"
            :class="{ 'transcript--translated': showTranslation && translation.language.value }"
          >
            <li v-for="r in transcriptRows" :key="r.key" class="transcript-line">
              <span class="transcript-ts">{{ r.ts }}</span>
              <span class="transcript-content"><span v-if="r.speaker" class="transcript-speaker">{{ r.speaker }}:</span> <span class="transcript-words"><span :class="{ 'transcript-original': r.translation }">{{ r.text }}</span><span v-if="r.translation" class="transcript-translation" :lang="translation.language.value">{{ r.translation }}</span></span></span>
            </li>
          </ol>
          <div v-else-if="transcriptFailed" class="content-empty transcript-failure" role="alert">
            <p>Transcript failed.</p>
            <p v-if="transcriptFailureDetail" class="transcript-failure-detail">{{ transcriptFailureDetail }}</p>
          </div>
          <div v-else-if="!showLive && progress.stage.value === 'recording'" class="content-empty">
            No live transcript yet. The transcript is saved as you record and completed after you stop.
          </div>
          <div
            v-else-if="!showLive && (progress.stage.value === 'transcribing' || progress.stage.value === 'pending-models')"
            class="content-empty"
          >
            The transcript is not ready yet.
          </div>
          <div v-else-if="!showLive" class="content-empty">No transcript available.</div>

          <section v-if="showLive" class="live-transcript" aria-label="Live transcript">
            <p class="live-note">{{ live.status.value === 'failed'
              ? 'Live transcription stopped. This draft is incomplete.'
              : 'Live draft. Speaker names are added after the recording ends.' }}</p>
            <ol
              v-if="liveRows.length"
              class="transcript"
              :class="{ 'transcript--translated': showTranslation && translation.language.value }"
            >
              <li v-for="r in liveRows" :key="r.key" class="transcript-line">
                <span class="transcript-ts">{{ r.ts }}</span>
                <span class="transcript-content" :class="{ 'transcript-content--partial': r.partial }"><span class="transcript-words"><span :class="{ 'transcript-original': r.translation }">{{ r.text }}</span><span v-if="r.translation" class="transcript-translation" :lang="translation.language.value">{{ r.translation }}</span></span></span>
              </li>
            </ol>
            <p v-else class="content-empty">{{ live.status.value === 'loading' ? 'Loading the speech model…' : 'Listening…' }}</p>
          </section>
        </div>

        <div v-show="activeTab === 'mynote'" class="tab-pane tab-pane--editor">
          <div class="notes-head">
            <input
              v-if="editingNoteTitle"
              ref="noteTitleInput"
              v-model="noteTitleDraft"
              class="notes-title notes-title--input"
              type="text"
              placeholder="Untitled note"
              aria-label="Note title"
              @keydown.enter.prevent="commitNoteTitle"
              @keydown.esc.prevent="commitNoteTitle"
              @blur="commitNoteTitle"
            />
            <h2
              v-else
              class="notes-title"
              :class="{
                'notes-title--placeholder': !noteTitleDraft.trim(),
                'notes-title--editable': notesCanEdit,
              }"
              :role="notesCanEdit ? 'button' : undefined"
              :tabindex="notesCanEdit ? 0 : undefined"
              :title="notesCanEdit ? 'Click to rename' : undefined"
              @click="startEditNoteTitle"
              @keydown.enter="startEditNoteTitle"
            >{{ noteTitleDraft.trim() || 'Untitled note' }}</h2>
          </div>
          <div v-if="loadingIndividualNote" class="card-state"><span class="spinner" /><span>Loading note…</span></div>
          <MeetingNotesEditor
            v-else
            v-model="notesMarkdown"
            :editable="notesCanEdit && !loadingIndividualNote"
            :placeholder="notesPlaceholder"
            @blur="saveNotesNow"
          />
        </div>
      </div>

      <RecordingDeleteConfirmDialog
        :open="showClipDeleteConfirm"
        @confirm="confirmDeleteClip"
        @cancel="cancelDeleteClip"
      />

      <RecordingDeleteConfirmDialog
        :open="showNoteDeleteConfirm"
        title="Delete this note?"
        :body="noteDeleteBody"
        @confirm="confirmDeleteNote"
        @cancel="cancelDeleteNote"
      />
    </template>
  </div>
</template>

<script setup lang="ts">
import { ref, computed, watch, nextTick, onMounted, onBeforeUnmount } from 'vue';
import { renderMarkdown, stripFrontmatter } from '../utils/markdown';
import type { TranscriptChunk, MeetingAudioClip } from '../composables/useMeetingApi';
import { useMeetingNotesPersistence } from '../composables/useMeetingNotesPersistence';
import {
  getActiveBackend,
  type Backend,
  type MeetingListItem,
  type MeetingDetail,
  type MeetingCoaching,
} from '../composables/useBackend';
import AriWillJoinTag from './AriWillJoinTag.vue';
import MeetingCanceledTag from './MeetingCanceledTag.vue';
import MeetingNotesEditor from './MeetingNotesEditor.vue';
import RecordingAudioPlayer from './RecordingAudioPlayer.vue';
import RecordingDeleteConfirmDialog from './RecordingDeleteConfirmDialog.vue';
import ShareMeetingPopover from './ShareMeetingPopover.vue';
import SpeakerAssignPopover from './SpeakerAssignPopover.vue';
import { useSpeakerAssignment } from '../composables/useSpeakerAssignment';
import { splitSpeakerLine } from '../composables/speakerAutoMatch';
import LocalSpeakerRenamePopover from './LocalSpeakerRenamePopover.vue';
import { useLocalSpeakerRename } from '../composables/useLocalSpeakerRename';
import { avatarColor, initials } from './avatarStyle';
import ArisoActionItems from './ArisoActionItems.vue';
import { composeLocalShareText } from './meetingShareText';
import { transcriptFilename, audioFilename } from './transcriptDownloadName';
import { parseLocalTranscript } from './localTranscript';
import { shareTextNative, local, pickMarkdownSavePath, pickAudioSavePath, getDesktopConfig } from '../tauri';
import { openUrl } from '@tauri-apps/plugin-opener';
import { ariJoinChip, isTranscriptionFailedMeetingStatus } from '../composables/meetingStatus';
import { useLiveTranscript } from '../composables/useLiveTranscript';
import { useTranscriptTranslation } from '../composables/useTranscriptTranslation';
import {
  useLocalRecordingProgress,
  type LocalProgressStage,
} from '../composables/useLocalRecordingProgress';
import { useMeetingProcessing } from '../composables/useMeetingProcessing';
import { loadPlatformCapabilities } from '../composables/usePlatformCapabilities';

// `now` is the parent's ticking clock — it lets the Ari chip retire itself when
// the meeting's end time passes. Absent, the chip is evaluated once at render.
const props = defineProps<{ item: MeetingListItem | null; now?: Date }>();
const emit = defineEmits<{
  close: [];
  titleUpdated: [payload: { id: string; title: string }];
  /** A local recording's generation pipeline reached a terminal state while this
   *  panel was open. The Library reloads its list so the row drops its
   *  "Processing…" sub-line and picks up the finished content. */
  contentReady: [payload: { id: string }];
  /** An action item was checked off/reopened (a task in a local recording's
   *  AI notes, or an Ariso item) or an Ariso item was reassigned — any of which
   *  can open or close a todo. The Library refreshes its Todos list. */
  tasksChanged: [payload: { id: string }];
  /** The open local note was permanently deleted. The Library drops its row and
   *  clears the selection — without the usual notes autosave, since there is no
   *  longer anywhere on disk to save into. */
  deleted: [payload: { id: string }];
}>();

const loading = ref(false);
const error = ref<string | null>(null);
const detail = ref<MeetingDetail | null>(null);
const showFullNotes = ref(false);

// "Ari will join" while the meeting is still ahead, "Ari has joined" once the
// bot is in a running meeting, and no chip at all once the meeting is over.
const ariChip = computed(() =>
  ariJoinChip(
    {
      autoJoinScheduled: detail.value?.autoJoinScheduled,
      status: detail.value?.arisoStatus,
      startAt: detail.value?.startAt,
      endAt: detail.value?.endAt,
    },
    props.now ?? new Date()
  )
);
type TabKey = 'note' | 'transcript' | 'mynote' | 'prep' | 'assessment';
const activeTab = ref<TabKey>('note');

// Inline title editing. Both backends rename through Backend.renameMeeting
// (ariso PATCHes the server; local rewrites meta.json). Local titles are
// capped at TITLE_MAX_CHARS with an inline warning that blocks saving.
const TITLE_MAX_CHARS = 40;
const editingTitle = ref(false);
const titleDraft = ref('');
const savingTitle = ref(false);
const titleInput = ref<HTMLInputElement | null>(null);
const canEditTitle = computed(() => !!detail.value);
const titleError = computed<string | null>(() => {
  if (!detail.value?.isLocal) return null;
  return titleDraft.value.trim().length > TITLE_MAX_CHARS
    ? `Title must be ${TITLE_MAX_CHARS} characters or fewer`
    : null;
});

const showShare = ref(false);
const shareBtn = ref<HTMLButtonElement | null>(null);
const shareAnchor = ref<{ bottom: number; right: number } | null>(null);
const nativeShareSupported = ref(false);
const webAppBaseUrl = ref('');

// Attendees dropdown. The card clips overflow, so the menu is fixed-
// positioned and anchored to the trigger's rect (captured on open),
// mirroring the share popover.
const showAttendees = ref(false);
const attendeesBtn = ref<HTMLButtonElement | null>(null);
const attendeesAnchor = ref<{ bottom: number; left: number } | null>(null);

function onAttendeesClick(): void {
  // The speaker panel anchors under the same band; two stacked panels would
  // just fight for the space.
  closeSpeakers();
  const rect = attendeesBtn.value?.getBoundingClientRect();
  attendeesAnchor.value = rect ? { bottom: rect.bottom, left: rect.left } : null;
  showAttendees.value = !showAttendees.value;
}

// Escape closes the dropdown regardless of where focus sits. The window
// listener only lives while the dropdown is open.
function onAttendeesKeydown(e: KeyboardEvent): void {
  if (e.key === 'Escape') showAttendees.value = false;
}
watch(showAttendees, (open) => {
  if (open) window.addEventListener('keydown', onAttendeesKeydown);
  else window.removeEventListener('keydown', onAttendeesKeydown);
});
onBeforeUnmount(() => window.removeEventListener('keydown', onAttendeesKeydown));

const attendeesMenuStyle = computed<Record<string, string>>(() => {
  const a = attendeesAnchor.value;
  const width = 260;
  if (!a) return { position: 'fixed', top: '120px', left: '24px', width: `${width}px` };
  const left = Math.max(8, Math.min(a.left, window.innerWidth - width - 8));
  return { position: 'fixed', top: `${a.bottom + 6}px`, left: `${left}px`, width: `${width}px` };
});

const isHost = computed(() =>
  (detail.value?.participants ?? []).some((p) => p.role === 'host' && p.self)
);
const isAttendee = computed(() =>
  (detail.value?.participants ?? []).some((p) => p.role !== 'host' && p.self)
);
// Cloud sharing is authorization-based; local sharing is an OS integration and
// is only offered when the current native target implements that integration.
const canShare = computed(() => {
  const d = detail.value;
  if (!d) return false;
  return d.isLocal ? nativeShareSupported.value : isHost.value || isAttendee.value;
});

async function onShareClick(): Promise<void> {
  const d = detail.value;
  if (!d) return;
  if (d.isLocal) {
    if (!nativeShareSupported.value) return;
    await shareLocal(d);
    return;
  }
  const rect = shareBtn.value?.getBoundingClientRect();
  shareAnchor.value = rect ? { bottom: rect.bottom, right: rect.right } : null;
  showShare.value = !showShare.value;
}

// The web app routes /meeting-notes/:shortCode (the same link
// ShareMeetingPopover builds for signed-in viewers), not the meeting id, so a
// cloud meeting without a short code has no page to open.
const openInArisoUrl = computed<string | null>(() => {
  const d = detail.value;
  if (!d || d.isLocal || !d.shortCode || !webAppBaseUrl.value) return null;
  return `${webAppBaseUrl.value}/meeting-notes/${encodeURIComponent(d.shortCode)}`;
});
const canOpenInAriso = computed(() => openInArisoUrl.value !== null);
const openInArisoError = ref<string | null>(null);

async function onOpenInArisoClick(): Promise<void> {
  const url = openInArisoUrl.value;
  if (!url) return;
  openInArisoError.value = null;
  try {
    await openUrl(url);
  } catch (error) {
    console.error('Failed to open meeting in Ariso', error);
    openInArisoError.value = 'Could not open this meeting in Ariso. Please try again.';
  }
}

onMounted(async () => {
  try {
    nativeShareSupported.value = (await loadPlatformCapabilities()).nativeShare.supported;
  } catch (error) {
    console.error('Failed to load platform capabilities', error);
  }
  try {
    const cfg = await getDesktopConfig();
    webAppBaseUrl.value = cfg.webAppBaseUrl;
  } catch {
    // Non-fatal: Open in Ariso button just stays hidden without a base URL.
  }
});

async function shareLocal(d: MeetingDetail): Promise<void> {
  if (!props.item) return;
  const rect = shareBtn.value?.getBoundingClientRect();
  let personalNote = '';
  try {
    personalNote = (await notesPersistence.load(props.item))?.content ?? '';
  } catch {
    personalNote = '';
  }
  const text = composeLocalShareText(d, personalNote);
  if (!text) return;
  try {
    await shareTextNative(text, {
      x: rect?.left ?? 0,
      y: rect?.top ?? 0,
      width: rect?.width ?? 0,
      height: rect?.height ?? 0,
    });
  } catch (e) {
    console.error('Native share failed', e);
  }
}

// Transcript is loaded lazily when the Transcript tab is opened (Ariso fetches
// /meeting-notes/{id}/transcript as chunks; local reads transcript.md markdown).
const transcript = ref<string | TranscriptChunk[] | null>(null);
const transcriptLoaded = ref(false);
const loadingTranscript = ref(false);

// Speaker assignment (Ariso audio meetings only). The chip lives in the meta
// band, so the state is owned here rather than inside the popover — the
// unassigned count has to be right while the popover is closed, which is most
// of the time.
const speakersBtn = ref<HTMLButtonElement | null>(null);
const speakersAnchor = ref<{ bottom: number; left: number } | null>(null);
const speakers = useSpeakerAssignment({
  meetingId: computed(() => (detail.value && !detail.value.isLocal ? detail.value.id : null)),
  // A writable computed over the loaded detail: assigning a speaker edits the
  // meeting's attendee list, which the avatars and the share popover render off.
  participants: computed({
    get: () => detail.value?.participants ?? [],
    set: (v) => {
      if (detail.value) detail.value.participants = v;
    },
  }),
  audioSpeakers: computed(() => detail.value?.audioSpeakers ?? []),
  // Empty until the Transcript tab has been opened. `assignable` falls back to
  // the diarized indices, so the surface works before that — which is why the
  // chip doesn't have to wait on a transcript fetch.
  lines: computed(() =>
    Array.isArray(transcript.value) ? transcript.value.map((c) => c.content) : []
  ),
});

// The local counterpart: offline there is no identity to assign, just a label
// to edit. The two never both apply (`isLocal` decides), so they share the chip.
const localSpeakers = useLocalSpeakerRename({
  recordingId: computed(() => (detail.value?.isLocal ? detail.value.id : null)),
  speakers: computed({
    get: () => detail.value?.localSpeakers ?? [],
    set: (v) => {
      if (detail.value) detail.value.localSpeakers = v;
    },
  }),
  // The re-rendered transcript comes back from the command; writing it here is
  // what makes the Transcript tab (which parses this markdown) update at once.
  transcript: computed({
    get: () => detail.value?.transcript,
    set: (v) => {
      if (detail.value) detail.value.transcript = v;
    },
  }),
});

// Local recordings get the chip purely on having diarized speakers to rename —
// there is no host/attendee distinction on a recording made on this machine.
// Diarized speakers alone aren't enough: a recording of pure silence still
// renders a well-formed transcript — frontmatter plus a speaker header with an
// empty body (see `transcript_has_speech` in transcribe.rs) — so it reports a
// "Speaker 1" who never said anything. Gate on the parsed transcript instead,
// which is empty for that case and null for a transcript that isn't a
// `render_markdown` output at all (imported or pre-`segments.json`, which the
// backend refuses to rename anyway).
const canRenameLocalSpeakers = computed(
  () =>
    !!detail.value?.isLocal &&
    localSpeakers.speakers.value.length > 0 &&
    (localTranscriptChunks.value?.length ?? 0) > 0
);

// Whichever surface this backend uses, the chip is one control.
const speakersOpen = computed(() =>
  detail.value?.isLocal ? localSpeakers.open.value : speakers.open.value
);

// Host-only, and only for a cloud meeting that actually has recorded audio —
// there is nothing to diarize otherwise. Deliberately stays visible once every
// speaker is resolved: an assignment is as often a correction as a first draft,
// and auto-match guesses in particular need reviewing.
const canAssignSpeakers = computed(
  () =>
    !!detail.value &&
    !detail.value.isLocal &&
    !!detail.value.hasAudioRecording &&
    isHost.value &&
    speakers.assignable.value.length > 0
);

// Reads like the "N Attendees" label beside it. While any speaker is
// outstanding, that count replaces the total — it is the only number worth
// acting on.
const speakersLabel = computed(() => {
  if (detail.value?.isLocal) {
    const total = localSpeakers.speakers.value.length;
    return `${total} ${total === 1 ? 'Speaker' : 'Speakers'}`;
  }
  const unresolved = speakers.unresolved.value.length;
  if (unresolved > 0) return `${unresolved} unassigned`;
  const total = speakers.assignable.value.length;
  return `${total} ${total === 1 ? 'Speaker' : 'Speakers'}`;
});

// Both dropdowns anchor under the same band, so opening one closes the other
// rather than stacking two panels over each other.
function onSpeakersClick(): void {
  showAttendees.value = false;
  const rect = speakersBtn.value?.getBoundingClientRect();
  speakersAnchor.value = rect ? { bottom: rect.bottom, left: rect.left } : null;
  if (detail.value?.isLocal) localSpeakers.open.value = !localSpeakers.open.value;
  else speakers.open.value = !speakers.open.value;
}

function closeSpeakers(): void {
  speakers.open.value = false;
  speakers.closeAssignment();
  speakers.stopVoiceSample();
  localSpeakers.reset();
}

// Escape backs out one level: the inline field first, then the panel.
function onSpeakersKeydown(e: KeyboardEvent): void {
  if (e.key !== 'Escape') return;
  if (speakers.assigningSpeaker.value) speakers.closeAssignment();
  else if (localSpeakers.editingId.value !== null) localSpeakers.cancelEdit();
  else closeSpeakers();
}
watch(speakersOpen, (open) => {
  if (open) window.addEventListener('keydown', onSpeakersKeydown);
  else window.removeEventListener('keydown', onSpeakersKeydown);
});
onBeforeUnmount(() => {
  window.removeEventListener('keydown', onSpeakersKeydown);
  // Both outlive the component otherwise: the <audio> element is not in the
  // DOM, and a queued search would fire ~300ms after the card closed.
  speakers.reset();
});

// Individual ("My note") — lazily loaded from /meeting-notes/{id}/individual-note.
const individualNote = ref<{ content: string; title: string } | null>(null);
const individualNoteLoaded = ref(false);
const loadingIndividualNote = ref(false);
const notesMarkdown = ref('');
// The My-note title is editable inline (like the meeting title) but autosaves on
// the same debounce as the body rather than committing through renameMeeting.
const noteTitleDraft = ref('');
const editingNoteTitle = ref(false);
const noteTitleInput = ref<HTMLInputElement | null>(null);
const saveState = ref<'idle' | 'saving' | 'saved' | 'error'>('idle');
const notesPersistence = useMeetingNotesPersistence();

let reqId = 0;
let noteReqId = 0;
let saveReqId = 0;
let saveTimer: ReturnType<typeof setTimeout> | null = null;
// Tracks a save currently awaiting `notesPersistence.save()`, so a whole-note
// delete can wait it out instead of racing the folder removal.
let activeSave: Promise<void> | null = null;
let suppressAutoSave = false;
let noteDirty = false;
let loadedNoteItem: MeetingListItem | null = null;

const notesCanEdit = computed(() => !!props.item && notesPersistence.canEdit(props.item));
const notesPlaceholder = computed(() =>
  notesCanEdit.value ? 'Start typing notes.' : 'Notes are read-only for this meeting.'
);

// The backend instance that loaded `detail`. Renames and lazy loads reuse it
// so a backend flip in Settings mid-view can't route a save or fetch through
// the other backend.
let detailBackend: Backend | null = null;

// Local recordings generate their transcript + AI notes asynchronously after
// recording stops. This poller drives the inline status chip and tab enabling.
const progress = useLocalRecordingProgress(() => (detail.value?.isLocal ? detail.value.id : null));

// The draft transcript of the recording in progress, a few seconds behind
// speech. Shown while capturing and until the full pass replaces it.
const live = useLiveTranscript(() => (detail.value?.isLocal ? detail.value.id : null));
const showLive = computed(() => {
  if (!detail.value?.isLocal || live.status.value === null) return false;
  const running = live.status.value === 'loading' || live.status.value === 'listening';
  if (!running && !live.segments.value.length) return false;
  return (
    running ||
    progress.stage.value === 'recording' ||
    progress.stage.value === 'transcribing' ||
    progress.stage.value === 'pending-models'
  );
});

// Cloud meetings have no server-side "processing" status to read, so the chip
// keys off this session's own upload tracking instead (useMeetingProcessing).
// A meeting nobody uploaded this session is never tracked and falls through to
// the plain empty state, unchanged.
const processingMeetings = useMeetingProcessing();
const cloudProcessing = computed(
  () => !!detail.value && !detail.value.isLocal && processingMeetings.isProcessing(detail.value.id)
);

// The server marks a meeting 'error' once its transcription failed for good
// (agents#8473). While this session still tracks the upload, the processing chip
// keeps the slot; the poll settles on 'error' and the refetch lands here.
const cloudTranscriptionFailed = computed(
  () =>
    !!detail.value &&
    !detail.value.isLocal &&
    !cloudProcessing.value &&
    isTranscriptionFailedMeetingStatus(detail.value.arisoStatus)
);

const showStatusChip = computed(
  () =>
    cloudProcessing.value ||
    // On the Transcript tab the pane already says it, and cloud has no Retry
    // to keep the chip for.
    (cloudTranscriptionFailed.value && activeTab.value !== 'transcript') ||
    (!!detail.value?.isLocal &&
      [
        'transcribing', 'pending-models', 'notes-pending', 'notes-pending-model',
        'transcript-failed', 'notes-failed', 'notes-empty-transcript',
      ].includes(progress.stage.value))
);
// Cloud's chip is the spinner while processing and the failed label once the
// server says so — never with a Retry: there is no cloud retry to offer.
const statusGenerating = computed(
  () =>
    cloudProcessing.value ||
    progress.stage.value === 'transcribing' ||
    progress.stage.value === 'pending-models' ||
    progress.stage.value === 'notes-pending' ||
    progress.stage.value === 'notes-pending-model'
);
const statusLabel = computed(() => {
  // One combined stage server-side: no transcript/notes split like local's.
  if (cloudProcessing.value) return 'Uploaded — processing transcript & notes…';
  // The Transcript tab's pane states the failure beside the audio player, so
  // the chip there would only repeat it.
  if (cloudTranscriptionFailed.value) return activeTab.value === 'transcript' ? '' : 'Transcript failed';
  switch (progress.stage.value) {
    case 'transcribing':
      return 'Generating Transcript';
    case 'pending-models':
      return 'Waiting for on-device models to finish downloading…';
    case 'notes-pending':
      return 'Generating AI Notes';
    case 'notes-pending-model':
      return 'Waiting for the notes model to finish downloading…';
    case 'transcript-failed':
      return activeTab.value === 'transcript' ? '' : 'Transcript failed';
    case 'notes-failed':
      return 'AI Notes failed';
    case 'notes-empty-transcript':
      return 'Empty transcript';
    default:
      return '';
  }
});
// An empty transcript is a settled outcome, not a fault: nothing was said, so
// re-running generation would only reach the same conclusion. Every other
// non-generating stage has a real retry to offer.
const showRetry = computed(
  () =>
    !!detail.value?.isLocal &&
    !statusGenerating.value &&
    progress.stage.value !== 'notes-empty-transcript'
);
function onRetry(): void {
  if (progress.stage.value === 'transcript-failed') void progress.retryTranscription();
  else if (progress.stage.value === 'notes-failed') void progress.retryNotes();
}

// The tab chip only ever says "Transcript failed" — the Transcript tab is where
// the user lands to find out why, next to the recording's audio, which still
// plays. Local reads the reason from meta.error via local_recording_status;
// cloud from the open clip's `result` (one failed clip on an otherwise
// transcribed meeting), else the latest clip that kept one.
const openClipFailure = computed(
  () => audioClips.value.find((c) => c.transcript_id === activeClipId.value)?.result ?? undefined
);
const transcriptFailed = computed(() => {
  if (detail.value?.isLocal) return progress.stage.value === 'transcript-failed';
  return cloudTranscriptionFailed.value || !!openClipFailure.value;
});
const transcriptFailureDetail = computed(() => {
  if (!transcriptFailed.value) return undefined;
  if (detail.value?.isLocal) return progress.error.value;
  if (openClipFailure.value) return openClipFailure.value;
  // A failure that kept no reason (e.g. the audio never loaded).
  const clip = [...audioClips.value].reverse().find((c) => c.result);
  return clip?.result ?? 'The recording could not be transcribed.';
});

// A cloud meeting we were tracking just gained content. Nothing about the list
// row changes when a transcript lands (same id, timestamp, prepId), so the
// load() watcher below can't see it — refetch the detail here or the pane keeps
// showing its empty state after the chip goes away.
watch(cloudProcessing, (isProcessing, was) => {
  if (!was || isProcessing) return;
  // It also goes false when load() clears `detail` for a *different* meeting;
  // only the still-open one deserves a refetch.
  const item = props.item;
  if (item && detail.value?.id === item.id) void load(item);
});

// A recording that fails while it's open has the reason surface on its own,
// unless the user is already on a tab that has content.
watch(progress.stage, (next) => {
  if (next !== 'transcript-failed') return;
  if (availableTabs.value.find((t) => t.key === activeTab.value)?.disabled) {
    activeTab.value = 'transcript';
  }
});

const TERMINAL_STAGES: LocalProgressStage[] = [
  'ready',
  'transcript-failed',
  'notes-failed',
  'notes-empty-transcript',
];

// The Library row reads its "Processing…" state from the list payload, which is
// only refetched on a reload. Tell the parent the moment this recording's
// pipeline settles so the row it is showing stops claiming to be in flight.
watch(progress.stage, (next, prev) => {
  const d = detail.value;
  if (!d?.isLocal) return;
  if (!TERMINAL_STAGES.includes(next) || TERMINAL_STAGES.includes(prev)) return;
  emit('contentReady', { id: d.id });
});

// Local AI Notes can be regenerated from the transcript on demand. Shown only on
// the AI Notes tab once a note already exists and nothing is in flight (the
// status chip owns the row's right slot while generating/failed). Clicking
// reuses the notes-retry path, which re-runs generation from transcript.md.
//
// Also gated on `!isCapturing`: no note exists yet during capture today, so this
// is currently a no-op guard, but the moment preview notes land mid-recording,
// clicking Regenerate would delete the vault note and set `notes_in_progress`
// while checkpoints keep rewriting transcript.md underneath it — `process_notes`
// then bails on its `transcript_changed` check without ever clearing the flag,
// and no checkpoint supersedes it, so the recording shows "Generating AI Notes"
// forever until Stop. See issue #123.
const showRegenerate = computed(
  () =>
    !!detail.value?.isLocal &&
    activeTab.value === 'note' &&
    !!detail.value?.note &&
    !!detail.value?.hasTranscript &&
    !showStatusChip.value &&
    !isCapturing.value
);
function onRegenerate(): void {
  void progress.retryNotes();
}

// The transcript's download action, shown in the tab row's right slot like
// Regenerate notes: only on its own tab, and only once there is a transcript to
// copy. Deliberately NOT gated on `showStatusChip` the way `showRegenerate` is —
// a finished transcript stays downloadable while AI notes are still generating,
// which is the most common state right after a recording ends.
const showDownloadTranscript = computed(
  () =>
    !!detail.value?.isLocal &&
    activeTab.value === 'transcript' &&
    !!detail.value?.hasTranscript
);

// The audio download action: shown on the Transcript tab whenever the local
// recording has an audio file. Symmetric with `showDownloadTranscript`.
const showDownloadAudio = computed(
  () =>
    !!detail.value?.isLocal &&
    activeTab.value === 'transcript' &&
    !!detail.value?.hasAudioRecording
);

// The lone play control moves up into the tab row; a multi-clip recording keeps its
// per-clip players in the pane instead. Gated on the Transcript tab like the audio block
// it replaces, so it is created only when that tab is open (and torn down with it, which
// is what revokes the blob URL).
const showTabAudio = computed(
  () => !!detail.value && activeTab.value === 'transcript' && audioClips.value.length <= 1
);

// Meeting prep (Ariso only): the Prep tab renders it, fetched on demand the
// first time that tab opens and then cached for the lifetime of the loaded
// meeting.
const prepContent = ref<string | null>(null);
const prepLoaded = ref(false);
const loadingPrep = ref(false);
const prepError = ref<string | null>(null);

// The meeting a prep-ready notification asked to open. Keyed by meeting id (not
// a bare flag) because the request races the load the Library's selection just
// started: it can land either side of that load's state reset, and either side
// must reach the right meeting.
//
// It is a standing request, not a one-shot: the same meeting can reload right
// after it lands (a list refresh swaps the selected row for a freshly-fetched
// one), and that reload must not drop the user back on the content default.
// It ends when another meeting is selected or the user picks a tab.
let pendingPrepMeetingId: string | null = null;

// "Open meeting" from the Todos view: once this meeting's detail is up, show
// AI Notes scrolled to its action items. Pending like the prep request above,
// because the Library asks right after selecting — while the detail loads.
let pendingRevealMeetingId: string | null = null;
const cardEl = ref<HTMLElement | null>(null);

function revealActionItems(meetingId: string): void {
  pendingRevealMeetingId = meetingId;
  if (!loading.value) void applyRevealActionItems();
}

async function applyRevealActionItems(): Promise<void> {
  const wanted = pendingRevealMeetingId;
  if (wanted === null || detail.value?.id !== wanted) return;
  pendingRevealMeetingId = null;
  activeTab.value = 'note';
  await nextTick();
  // Ariso: the Action Items section. Local: the note's first task checkbox —
  // the generated note's Action Items, or wherever the user moved them.
  const target =
    cardEl.value?.querySelector('[data-action-items]') ??
    cardEl.value?.querySelector('.md input[type="checkbox"]');
  target?.scrollIntoView?.({ block: 'center' });
}

/** Activate the Prep tab (the notification click target). Called by the Library
 *  right after it selects the prep's meeting, so the detail is usually still
 *  loading — hence the pending id. `meetingId` identifies the meeting the prep
 *  belongs to; omitting it targets the current selection. */
function openPrepTab(meetingId?: string): void {
  const wanted = meetingId ?? props.item?.id ?? null;
  pendingPrepMeetingId = wanted;
  // Answer from `detail` only when it is the wanted meeting's — mid-switch it
  // still holds the *previous* meeting's detail (and its Prep tab). Otherwise
  // `load` applies the request once the tabs exist.
  if (wanted != null && detail.value?.id === wanted && detail.value.prepId != null) {
    activeTab.value = 'prep';
  }
}

function onTabClick(t: { key: TabKey; disabled?: boolean }): void {
  if (t.disabled) return;
  // An explicit tab choice outranks a pending prep request, so a later reload
  // of this meeting can't yank the user back to Prep.
  pendingPrepMeetingId = null;
  activeTab.value = t.key;
}

// Fetch the prep the first time the pane opens. Guarded by reqId (same pattern
// as loadTranscript) so a meeting switch mid-fetch drops the stale result.
async function loadPrep(): Promise<void> {
  const d = detail.value;
  const backend = detailBackend;
  if (!d || d.prepId == null || !backend || prepLoaded.value || loadingPrep.value) return;
  const my = reqId;
  loadingPrep.value = true;
  prepError.value = null;
  try {
    const prep = await backend.getMeetingPrep(d.prepId);
    if (my !== reqId) return;
    prepContent.value = prep?.content ?? null;
    prepLoaded.value = true;
  } catch (e) {
    if (my !== reqId) return;
    console.error('Failed to load meeting prep', e);
    prepError.value = 'Could not load the meeting prep.';
  } finally {
    if (my === reqId) loadingPrep.value = false;
  }
}

// When the poller reports a newly-ready artifact, read it into `detail` so the
// now-enabled tab renders its content. Guarded by reqId so a meeting switch
// mid-read drops the stale result.
async function reloadLocalArtifact(kind: 'note' | 'transcript'): Promise<void> {
  const d = detail.value;
  if (!d?.isLocal) return;
  const my = reqId;
  try {
    const text = await local.readRecordingFile(d.id, kind);
    if (my !== reqId || !detail.value) return;
    if (kind === 'transcript') {
      detail.value.transcript = text ?? undefined;
      detail.value.hasTranscript = !!text;
    } else {
      detail.value.note = text ?? undefined;
    }
  } catch (e) {
    console.error('reload local artifact failed', e);
  }
}

// The local AI-notes body as rendered. Task checkboxes carry their line index
// into this string, which the backend resolves against the same vault note body.
const localNoteMarkdown = computed(() => stripFrontmatter(detail.value?.note ?? ''));

// Ticking a task writes it back to the vault note, which closes (or reopens)
// its todo. The re-read body replaces the rendered note so the item picks up its
// struck-through style. A rejected write (the note changed in Obsidian since it
// was rendered) reverts the box and re-reads the note.
async function onNoteTaskToggle(e: Event): Promise<void> {
  if (isCapturing.value) return;
  const box = e.target;
  const d = detail.value;
  if (!(box instanceof HTMLInputElement) || !box.dataset.taskLine || !d?.isLocal) return;
  const line = Number(box.dataset.taskLine);
  const expected = localNoteMarkdown.value.replace(/\r\n/g, '\n').split('\n')[line];
  if (expected === undefined) return;
  const done = box.checked;
  const my = reqId;
  box.disabled = true;
  try {
    const body = await local.setVaultTaskDone(d.id, line, expected, done);
    if (my === reqId && detail.value?.id === d.id) {
      detail.value.note = body;
    }
    emit('tasksChanged', { id: d.id });
  } catch (err) {
    console.error('Failed to update task', err);
    box.checked = !done;
    void reloadLocalArtifact('note');
  } finally {
    box.disabled = false;
  }
}

watch(
  () => progress.hasTranscript.value,
  (now, prev) => {
    if (now && !prev && detail.value?.isLocal) void reloadLocalArtifact('transcript');
  }
);
watch(
  () => progress.hasNote.value,
  (now, prev) => {
    if (now && !prev && detail.value?.isLocal) void reloadLocalArtifact('note');
  }
);

// A checkpoint (or a preview note) landed while this recording is still
// capturing. Re-read ONLY the two artifacts, preserving transcript scroll
// position — deliberately NOT `load()` or `contentReady`, which refetch the list
// and reload the whole pane, disrupting the My Note editor the user is likely
// typing in during the meeting.
watch(
  () => progress.contentRevision.value,
  () => {
    if (!detail.value?.isLocal) return;
    void reloadLocalArtifact('transcript');
    void reloadLocalArtifact('note');
  }
);

// Previews overwrite the vault note every checkpoint, and the final pass
// overwrites it at Stop — so a tick would be lost. Consistent with the vault
// invariant: oats owns the note body until the recording is finalized.
const isCapturing = computed(() => progress.stage.value === 'recording');

// Lazy audio loader pinned to the backend that loaded the detail (a Settings
// backend flip mid-view must not route the fetch through the other backend).
function loadAudio(): Promise<ArrayBuffer | null> {
  const i = props.item;
  const backend = detailBackend;
  if (!i || !backend) return Promise.resolve(null);
  return backend.getMeetingAudio(i);
}

// Meetings recorded across multiple sessions surface one clip per session
// (oldest-first); legacy and imported-transcript meetings surface none/one.
// A single clip (legacy or not) keeps today's single-player behavior via the
// `loadAudio` fallback below, rather than routing through `loadClipAudio`.
const activeClipId = ref<string | null>(null);
const audioClips = computed<MeetingAudioClip[]>(() => detail.value?.audioClips ?? []);

// Chunks shown in the transcript pane. With <=1 clip we show everything; with
// several, we show only the active clip's chunks (partitioned client-side from
// the already clip-tagged transcript — no extra fetch, no async race). Local
// recordings have no clips, so their parsed chunks always show in full.
const displayedChunks = computed<TranscriptChunk[] | null>(() => {
  const t = detail.value?.isLocal ? localTranscriptChunks.value : transcript.value;
  if (!Array.isArray(t) || t.length === 0) return null;
  if (audioClips.value.length <= 1 || !activeClipId.value) return t;
  return t.filter((c) => c.transcript_id === activeClipId.value);
});

// One row per displayed chunk, with the speaker label split off so it can be
// set apart from the words. Split by the same rule `speakersInTranscript` uses,
// so the label the transcript emphasizes is always the one the rest of the app
// treats as a speaker.
const transcriptRows = computed(() =>
  (displayedChunks.value ?? []).map((c) => {
    const line = splitSpeakerLine(c.content);
    return {
      key: c.chunk_index,
      ts: formatTimestamp(c.start_ms),
      ...line,
      translation: translation.textFor(line.text),
    };
  })
);

const liveRows = computed(() => {
  const rows = live.segments.value.map((s, i) => ({
    key: i,
    ts: formatTimestamp(s.startMs),
    text: s.text,
    partial: false,
    translation: translation.textFor(s.text),
  }));
  const p = live.partial.value;
  // Keyed as the segment it is about to become, so the row is updated in place.
  if (p) rows.push({ key: rows.length, ts: formatTimestamp(p.startMs), text: p.text, partial: true, translation: null });
  return rows;
});
// A draft covers its whole recording, so it stands in for the checkpointed
// preview — except when continuing a recording, whose transcript stays above it,
// or when the draft failed and the checkpoints are the only text still growing.
const showSavedTranscript = computed(
  () => !showLive.value || live.appended.value || live.status.value === 'failed'
);

// Local only, and only the lines on screen. The live line still being spoken
// changes every couple of seconds, so it waits until it is final.
const translation = useTranscriptTranslation({
  id: () => (detail.value?.isLocal ? detail.value.id : null),
  lines: () => [
    ...(showSavedTranscript.value ? (displayedChunks.value ?? []) : []).map(
      (c) => splitSpeakerLine(c.content).text
    ),
    ...(showLive.value ? live.segments.value.map((s) => s.text) : []),
  ],
  visible: () => activeTab.value === 'transcript',
});
const showTranslation = computed(
  () =>
    !!detail.value?.isLocal &&
    activeTab.value === 'transcript' &&
    translation.available.value &&
    !transcriptMarkdown.value
);

// Follow new live text only while the reader is at the bottom; someone who has
// scrolled back to catch up on something must not be yanked away from it.
const contentEl = ref<HTMLElement | null>(null);
watch(
  liveRows,
  async () => {
    const el = contentEl.value;
    if (!el || !showLive.value || activeTab.value !== 'transcript') return;
    const atBottom = el.scrollHeight - el.scrollTop - el.clientHeight < 60;
    await nextTick();
    if (atBottom) el.scrollTop = el.scrollHeight;
  },
  { flush: 'pre' }
);

// Resolve a single clip's audio bytes. Legacy clips use the whole-meeting
// endpoint (no transcript id).
function loadClipAudio(clip: MeetingAudioClip): Promise<ArrayBuffer | null> {
  const i = props.item;
  const backend = detailBackend;
  if (!i || !backend) return Promise.resolve(null);
  return backend.getMeetingAudio(i, clip.legacy ? undefined : clip.transcript_id);
}

// "Recording N · Mm SSs" (drops the duration when unknown).
function clipLabel(clip: MeetingAudioClip, index: number): string {
  const n = index + 1;
  if (clip.duration_ms == null) return `Recording ${n}`;
  const total = Math.round(clip.duration_ms / 1000);
  const m = Math.floor(total / 60);
  const s = total % 60;
  return `Recording ${n} · ${m}m ${String(s).padStart(2, '0')}s`;
}

// Host-only, and only when there are >=2 real (non-legacy) clips to choose
// between — oats has no whole-recording delete, so single-clip (or legacy)
// meetings simply show no delete affordance.
const showPerClipDelete = computed(
  () => isHost.value && audioClips.value.filter((c) => !c.legacy).length > 1
);

const showClipDeleteConfirm = ref(false);
const clipPendingDelete = ref<MeetingAudioClip | null>(null);
const deletingClip = ref(false);
// Surfaced inline near the clip players when a delete fails — the confirm
// dialog has already closed by then, so this is the user's only signal that
// the clip they were told "can't be undone" actually still exists.
const clipDeleteError = ref<string | null>(null);

const transcriptDownloadError = ref<string | null>(null);
// Guards against a second dialog while one is already open (the click handler
// is async), mirroring how `deletingClip` gates the per-clip delete button.
const downloadingTranscript = ref(false);

// Copy the recording's transcript.md to a user-picked path. Nothing is
// composed here: the vault file is already a complete markdown document
// (front-matter + speaker-attributed body), so the export is a byte-for-byte
// copy and no transcript text crosses the IPC boundary.
async function onDownloadTranscriptClick(): Promise<void> {
  const d = detail.value;
  if (!d?.isLocal || !d.hasTranscript || downloadingTranscript.value) return;
  // Guarded by reqId (same pattern as loadPrep/loadTranscript). Both the save
  // dialog and the copy outlive a meeting switch, and `load()` has already
  // reset this state for the new selection by the time a stale export settles
  // — so an unguarded write would blame the wrong meeting for the failure and
  // its `finally` would clear the flag guarding the new meeting's own export.
  const my = reqId;
  transcriptDownloadError.value = null;
  downloadingTranscript.value = true;
  try {
    const dest = await pickMarkdownSavePath(transcriptFilename(d.title, d.startAt));
    if (!dest) return; // canceled — silent no-op
    await local.copyRecordingFile(d.id, 'transcript', dest);
  } catch (e) {
    if (my !== reqId) return;
    transcriptDownloadError.value =
      `Couldn't save the transcript: ${e instanceof Error ? e.message : String(e)}`;
  } finally {
    if (my === reqId) downloadingTranscript.value = false;
  }
}

const audioDownloadError = ref<string | null>(null);
const downloadingAudio = ref(false);

async function onDownloadAudioClick(): Promise<void> {
  const d = detail.value;
  if (!d?.isLocal || !d.hasAudioRecording || downloadingAudio.value) return;
  const my = reqId;
  audioDownloadError.value = null;
  downloadingAudio.value = true;
  try {
    const dest = await pickAudioSavePath(audioFilename(d.title, d.startAt));
    if (!dest) return; // canceled — silent no-op
    await local.copyRecordingAudio(d.id, dest);
  } catch (e) {
    if (my !== reqId) return;
    audioDownloadError.value =
      `Couldn't save the audio: ${e instanceof Error ? e.message : String(e)}`;
  } finally {
    if (my === reqId) downloadingAudio.value = false;
  }
}

// Whole-note delete (local recordings only). Blocked while the pipeline is
// still in flight: both the finalize/STT task and the notes task write into the
// recording's folder AND the vault, and `write_note` targets the vault root,
// which survives the delete — so a mid-flight delete could leave an orphaned
// note in the user's Obsidian vault with no library row pointing at it. The
// Rust command refuses the recording/transcribing cases too (defense in depth);
// `notes-pending` is gated here, where the poller already knows about it.
const showNoteDeleteConfirm = ref(false);
const deletingNote = ref(false);
const noteDeleteError = ref<string | null>(null);
// Set once a delete succeeds, so the parent's `saveNotesNow()` on selection
// change doesn't write `user-note.md` back into the folder we just removed.
const noteDeleted = ref(false);

const deleteDisabledReason = computed<string | null>(() => {
  // A still-capturing recording (issue #355 gives it a real row and a real
  // `meta.json` from the moment it starts) has its own stage. Deleting it
  // mid-capture would remove the folder finalize is about to write into.
  if (progress.stage.value === 'recording') return 'Wait until this recording finishes';
  if (progress.stage.value === 'transcribing')
    return 'Wait until this recording finishes processing';
  if (progress.stage.value === 'notes-pending') return 'Wait until AI notes finish generating';
  if (progress.retrying.value) return 'Wait until the retry finishes';
  return null;
});
const canDeleteNote = computed(
  () => !!detail.value?.isLocal && !deletingNote.value && deleteDisabledReason.value === null
);
const noteDeleteBody = computed(
  () =>
    `This permanently deletes “${detail.value?.title ?? 'this note'}” — its transcript, AI notes, ` +
    `audio, and the note file in your Obsidian vault. This can't be undone.`
);

function askDeleteNote(): void {
  if (!canDeleteNote.value) return;
  noteDeleteError.value = null;
  showNoteDeleteConfirm.value = true;
}

function cancelDeleteNote(): void {
  showNoteDeleteConfirm.value = false;
}

async function confirmDeleteNote(): Promise<void> {
  const item = props.item;
  const backend = detailBackend;
  showNoteDeleteConfirm.value = false;
  if (!item || !backend || deletingNote.value) return;
  // The dialog can sit open long enough for AI notes to start generating or a
  // retry to kick off — recheck eligibility rather than trusting the state
  // from when it was opened. Checked before `deletingNote` flips below, since
  // `canDeleteNote` treats an in-flight delete as ineligible too.
  if (!canDeleteNote.value) {
    noteDeleteError.value = deleteDisabledReason.value ?? 'This note can no longer be deleted right now.';
    return;
  }
  // Guarded by reqId like onDownloadTranscriptClick: the delete outlives a
  // meeting switch, so a late failure must not blame the newly-opened note.
  const my = reqId;
  deletingNote.value = true;
  let failed = false;
  try {
    // Cancel the pending debounce and wait out a save already in flight —
    // otherwise it can recreate `user-note.md` after (or racing) the removal.
    // `scheduleNoteAutoSave`/`saveNotesNow` are gated on `deletingNote` above
    // so nothing new gets scheduled in the meantime.
    if (saveTimer) {
      clearTimeout(saveTimer);
      saveTimer = null;
    }
    if (activeSave) await activeSave;
    await backend.deleteMeeting(item);
    if (my !== reqId) return;
    // Stop the status poller before announcing: its folder is gone, so the next
    // poll would only log a read-meta failure.
    progress.stop();
    noteDeleted.value = true;
    emit('deleted', { id: item.id });
  } catch (e) {
    console.error('Failed to delete local note', e);
    if (my !== reqId) return;
    noteDeleteError.value = `Could not delete this note: ${
      e instanceof Error ? e.message : String(e)
    }`;
    failed = true;
  } finally {
    if (my === reqId) deletingNote.value = false;
  }
  // Deletion failed — the folder is still there, so restore autosave for
  // whatever the cancelled timer would otherwise have written. Deferred until
  // here since scheduleNoteAutoSave is itself gated on `deletingNote`.
  if (failed && noteDirty) scheduleNoteAutoSave();
}

function askDeleteClip(clip: MeetingAudioClip): void {
  clipDeleteError.value = null;
  clipPendingDelete.value = clip;
  showClipDeleteConfirm.value = true;
}

function cancelDeleteClip(): void {
  showClipDeleteConfirm.value = false;
  clipPendingDelete.value = null;
}

async function confirmDeleteClip(): Promise<void> {
  const clip = clipPendingDelete.value;
  const item = props.item;
  const backend = detailBackend;
  showClipDeleteConfirm.value = false;
  if (!clip || !item || !backend || deletingClip.value) return;
  deletingClip.value = true;
  try {
    await backend.deleteMeetingClip(item, clip.transcript_id);
    await refreshAfterClipDelete();
  } catch (e) {
    console.error('Failed to delete recording clip', e);
    clipDeleteError.value = 'Could not delete this recording. Please try again.';
  } finally {
    deletingClip.value = false;
    clipPendingDelete.value = null;
  }
}

// Re-pull the detail so the clip list + transcript reflect the deletion, then
// reload the transcript if that tab is open. Guarded by reqId (same pattern as
// load()/loadTranscript()) so a meeting switch mid-refetch drops the stale
// result instead of clobbering the newly-selected meeting's detail.
async function refreshAfterClipDelete(): Promise<void> {
  const item = props.item;
  const backend = detailBackend;
  if (!item || !backend) return;
  const my = reqId;
  const d = await backend.getMeetingDetail(item);
  if (my !== reqId) return;
  detail.value = d;
  speakers.seedFromParticipants();
  // Keep the currently active clip selected if it survived the delete;
  // otherwise fall back to the first remaining clip (or none).
  activeClipId.value = d.audioClips.some((c) => c.transcript_id === activeClipId.value)
    ? activeClipId.value
    : (d.audioClips[0]?.transcript_id ?? null);
  transcript.value = null;
  transcriptLoaded.value = false;
  if (activeTab.value === 'transcript') void loadTranscript();
}

async function load(item: MeetingListItem | null): Promise<void> {
  showClipDeleteConfirm.value = false;
  clipPendingDelete.value = null;
  clipDeleteError.value = null;
  transcriptDownloadError.value = null;
  downloadingTranscript.value = false;
  audioDownloadError.value = null;
  downloadingAudio.value = false;
  showNoteDeleteConfirm.value = false;
  noteDeleteError.value = null;
  deletingNote.value = false;
  openInArisoError.value = null;
  // Deliberately before the reset below: the flush must still see `noteDeleted`
  // so a pending draft isn't written back into the folder we just removed.
  await flushPendingNoteBeforeReset();
  noteDeleted.value = false;
  // Bump the token first so any in-flight load for the previous selection
  // (including one cleared by item=null) is treated as stale on resolve.
  const my = ++reqId;
  loading.value = false;
  detail.value = null;
  detailBackend = null;
  error.value = null;
  showFullNotes.value = false;
  activeTab.value = 'note';
  editingTitle.value = false;
  savingTitle.value = false;
  showShare.value = false;
  showAttendees.value = false;
  attendeesAnchor.value = null;
  speakers.reset();
  localSpeakers.reset();
  speakersAnchor.value = null;
  transcript.value = null;
  transcriptLoaded.value = false;
  loadingTranscript.value = false;
  activeClipId.value = null;
  // Keep a prep request that names the meeting being loaded — the Library
  // issues it while this load is in flight — and drop one for any other.
  if (pendingPrepMeetingId !== null && pendingPrepMeetingId !== item?.id) {
    pendingPrepMeetingId = null;
  }
  if (pendingRevealMeetingId !== null && pendingRevealMeetingId !== item?.id) {
    pendingRevealMeetingId = null;
  }
  prepContent.value = null;
  prepLoaded.value = false;
  loadingPrep.value = false;
  prepError.value = null;
  progress.reset();
  individualNote.value = null;
  individualNoteLoaded.value = false;
  loadingIndividualNote.value = false;
  saveReqId++;
  // Clearing view state during a meeting switch is not a user edit. Keep
  // autosave suppressed until the selected note has loaded or the user types.
  suppressAutoSave = true;
  loadedNoteItem = null;
  notesMarkdown.value = '';
  noteTitleDraft.value = '';
  editingNoteTitle.value = false;
  saveState.value = 'idle';
  if (saveTimer) {
    clearTimeout(saveTimer);
    saveTimer = null;
  }
  if (!item) return;
  loading.value = true;
  try {
    const backend = await getActiveBackend();
    const d = await backend.getMeetingDetail(item);
    if (my !== reqId) return;
    detail.value = d;
    detailBackend = backend;
    // The payload is authoritative about which speakers a human has already
    // confirmed; seed from it so the chip's count is right on first paint.
    speakers.seedFromParticipants();
    activeClipId.value = d.audioClips[0]?.transcript_id ?? null;
    // A prep-ready notification for this meeting wins over the content-driven
    // default — on this load and on any reload until the user picks a tab.
    activeTab.value =
      pendingPrepMeetingId === item.id && d.prepId != null ? 'prep' : firstTabFor(d, item);
    if (activeTab.value === 'mynote') {
      await loadIndividualNote();
    }
    if (d.isLocal) progress.begin();
  } catch (e) {
    if (my !== reqId) return;
    console.error('Failed to load meeting detail', e);
    error.value = 'Could not load this meeting.';
  } finally {
    if (my === reqId) {
      loading.value = false;
      if (activeTab.value !== 'mynote') suppressAutoSave = false;
      void applyRevealActionItems();
    }
  }
}

// Watch stable detail fields only. User-note autosaves must not reload the
// whole pane or change AI Notes tab visibility while the user switches tabs.
// One source per field, so Vue compares the values: a list refresh swaps in a
// fresh row object with the same fields, and reloading on that would restart
// the progress poll and re-emit `contentReady` into another refresh — a loop.
watch(
  [
    () => props.item?.id,
    () => props.item?.timestamp,
    () => props.item?.durationSeconds,
    () => props.item?.files?.hasTranscript,
    // The detail carries prepId from the row, so a row that gains one (a prep
    // created after the list loaded) must reload for its Prep tab to appear.
    () => props.item?.prepId,
  ],
  () => load(props.item),
  { immediate: true }
);

async function startTitleEdit(): Promise<void> {
  if (!canEditTitle.value || editingTitle.value) return;
  titleDraft.value = detail.value?.title ?? '';
  editingTitle.value = true;
  await nextTick();
  titleInput.value?.focus();
  titleInput.value?.select();
}

function cancelTitleEdit(): void {
  editingTitle.value = false;
  savingTitle.value = false;
}

// Persist the edited title. Enter routes here directly; blur routes through
// onTitleBlur. The savingTitle / editingTitle guards make the second call
// (Enter then blur) a no-op. A no-op or whitespace-only edit just closes the
// editor without persisting; an invalid draft blocks here (warning visible).
async function commitTitle(): Promise<void> {
  if (!editingTitle.value || savingTitle.value) return;
  if (titleError.value) return;
  const d = detail.value;
  const backend = detailBackend;
  if (!d || !backend) {
    editingTitle.value = false;
    return;
  }
  const next = titleDraft.value.trim();
  if (!next || next === d.title) {
    editingTitle.value = false;
    return;
  }
  savingTitle.value = true;
  const my = reqId;
  try {
    await backend.renameMeeting(d.id, next);
    if (my !== reqId) return; // selection changed mid-save — drop the stale result
    d.title = next;
    emit('titleUpdated', { id: d.id, title: next });
    editingTitle.value = false;
  } catch (e) {
    console.error('Failed to update meeting title', e);
    // Keep the editor open so the user's text survives and they can retry.
  } finally {
    if (my === reqId) savingTitle.value = false;
  }
}

// Blur on an invalid draft can't save and the user has moved on — revert
// (same semantics as Escape). A valid draft commits as before.
function onTitleBlur(): void {
  if (titleError.value) {
    cancelTitleEdit();
    return;
  }
  void commitTitle();
}

// Enter edit mode for the My-note title and select the text for quick replace.
async function startEditNoteTitle(): Promise<void> {
  if (!notesCanEdit.value || editingNoteTitle.value) return;
  editingNoteTitle.value = true;
  await nextTick();
  noteTitleInput.value?.focus();
  noteTitleInput.value?.select();
}

// Leave edit mode and flush the current draft now. Autosave already debounced the
// change, but committing on Enter/Esc/blur makes the save feel immediate.
function commitNoteTitle(): void {
  if (!editingNoteTitle.value) return;
  editingNoteTitle.value = false;
  void saveNotesNow();
}

// Local recordings carry their transcript as markdown on the detail; Ariso
// loads structured chunks lazily into `transcript`. The local markdown is parsed
// into the same chunk shape so both backends render through one transcript list
// (null = not in the rendered speaker-block format, [] = no speech).
const localTranscriptChunks = computed<TranscriptChunk[] | null>(() => {
  const md = detail.value?.isLocal ? detail.value.transcript : undefined;
  return md ? parseLocalTranscript(md) : null;
});

// Only a local transcript the parser doesn't recognize falls back to markdown,
// so its text is never dropped.
const transcriptMarkdown = computed<string | null>(() => {
  if (!detail.value?.isLocal || localTranscriptChunks.value) return null;
  const md = detail.value.transcript;
  return md ? stripFrontmatter(md) : null;
});

// Render a chunk's `start_ms` offset as M:SS (or H:MM:SS past an hour).
function formatTimestamp(ms: number): string {
  const total = Math.max(0, Math.floor(ms / 1000));
  const h = Math.floor(total / 3600);
  const m = Math.floor((total % 3600) / 60);
  const s = total % 60;
  const pad = (n: number) => String(n).padStart(2, '0');
  return h > 0 ? `${h}:${pad(m)}:${pad(s)}` : `${m}:${pad(s)}`;
}

function coachingPresent(c?: MeetingCoaching | null): boolean {
  return !!(c && (c.strengths?.length || c.improvements?.length || c.patterns));
}
function notesPresent(d: MeetingDetail): boolean {
  // The assessment (score/coaching) lives in its own "AI Assessment" tab, so it
  // no longer counts toward the AI Notes tab's content.
  return d.isLocal
    ? !!d.note
    : !!(d.digest || d.summary || d.actionItems.length);
}
function assessmentPresent(d: MeetingDetail): boolean {
  return !d.isLocal && (d.score !== undefined || coachingPresent(d.coaching));
}
// The initial tab follows available content, but editable personal notes count
// as available even before the first note has been saved.
function firstTabFor(d: MeetingDetail, item: MeetingListItem): TabKey {
  if (notesPresent(d)) return 'note';
  if (d.hasTranscript) return 'transcript';
  // A failed transcription opens on its reason. The local poll hasn't run yet
  // here, so read the list row's status.
  if (d.isLocal ? item.status === 'failed' : cloudTranscriptionFailed.value) {
    return 'transcript';
  }
  if (d.hasIndividualNote || notesPersistence.canEdit(item)) return 'mynote';
  if (d.prepId != null) return 'prep';
  if (assessmentPresent(d)) return 'assessment';
  return 'note';
}

// Tabs appear when their content exists. For local recordings the AI Notes and
// Transcript tabs are always present (disabled until their content is ready) so
// the row stays stable while generation runs; the inline status chip reports
// progress. Ariso meetings keep the content-gated behavior. The Prep tab sits
// after My Notes and only exists for Ariso meetings that carry a prepId (set on
// the /meetings list row when a meeting prep exists).
const availableTabs = computed<{ key: TabKey; label: string; disabled?: boolean }[]>(() => {
  const d = detail.value;
  if (!d) return [];
  const out: { key: TabKey; label: string; disabled?: boolean }[] = [];
  if (d.isLocal) {
    out.push({ key: 'note', label: 'AI Notes', disabled: !d.note });
    // A failed transcript keeps the tab open: it holds the reason and the audio.
    // So does capture itself, whether or not a live draft could start.
    out.push({
      key: 'transcript',
      label: 'Transcript',
      disabled:
        !d.hasTranscript &&
        !showLive.value &&
        progress.stage.value !== 'recording' &&
        progress.stage.value !== 'transcript-failed',
    });
    if ((props.item && notesPersistence.canEdit(props.item)) || d.hasIndividualNote) {
      out.push({ key: 'mynote', label: 'My Notes' });
    }
    return out;
  }
  if (notesPresent(d)) out.push({ key: 'note', label: 'AI Notes' });
  if (d.hasTranscript || cloudTranscriptionFailed.value) {
    out.push({ key: 'transcript', label: 'Transcript' });
  }
  if ((props.item && notesPersistence.canEdit(props.item)) || d.hasIndividualNote) {
    out.push({ key: 'mynote', label: 'My Notes' });
  }
  if (d.prepId != null) out.push({ key: 'prep', label: 'Prep' });
  if (assessmentPresent(d)) out.push({ key: 'assessment', label: 'AI Assessment' });
  return out;
});

// Fetch the Ariso transcript the first time the tab is opened. Local recordings
// already have their content, so they skip the round trip.
async function loadTranscript(): Promise<void> {
  const d = detail.value;
  const backend = detailBackend;
  if (!props.item || !d || !backend || d.isLocal || transcriptLoaded.value || loadingTranscript.value) return;
  const my = reqId;
  loadingTranscript.value = true;
  try {
    const t = await backend.getMeetingTranscript(props.item);
    if (my !== reqId) return;
    transcript.value = t;
    transcriptLoaded.value = true;
  } catch (e) {
    if (my !== reqId) return;
    console.error('Failed to load transcript', e);
    transcript.value = null;
    transcriptLoaded.value = true;
  } finally {
    if (my === reqId) loadingTranscript.value = false;
  }
}

// Fetch the requester's individual note through the persistence seam the first
// time the My-note tab opens. The sequence token prevents stale loads after a
// fast meeting switch from replacing the current draft.
async function loadIndividualNote(): Promise<void> {
  if (!props.item || individualNoteLoaded.value || loadingIndividualNote.value) return;
  const my = ++noteReqId;
  const item = props.item;
  loadingIndividualNote.value = true;
  saveState.value = 'idle';
  suppressAutoSave = true;
  try {
    const note = await notesPersistence.load(item);
    if (my !== noteReqId || props.item?.id !== item.id) return;
    notesMarkdown.value = note.content;
    noteTitleDraft.value = note.title;
    editingNoteTitle.value = false;
    individualNote.value = { content: note.content, title: note.title };
    individualNoteLoaded.value = true;
    loadedNoteItem = item;
    noteDirty = false;
  } catch (e) {
    if (my !== noteReqId) return;
    console.error('Failed to load individual note', e);
    individualNote.value = null;
    notesMarkdown.value = '';
    noteTitleDraft.value = '';
    editingNoteTitle.value = false;
    individualNoteLoaded.value = true;
    loadedNoteItem = item;
    noteDirty = false;
    saveState.value = 'error';
  } finally {
    if (my === noteReqId) {
      // Let watchers consume persistence-driven ref updates while autosave is
      // still suppressed, so loaded content cannot be mistaken for an edit.
      await nextTick();
      if (my === noteReqId) {
        loadingIndividualNote.value = false;
        suppressAutoSave = false;
      }
    }
  }
}

// Save the editable note target currently selected in the detail pane. The
// parent calls this before changing selection, and the editor calls it on blur.
async function saveNotesNow(): Promise<void> {
  const item = loadedNoteItem ?? props.item;
  // The recording's folder no longer exists (or is being removed right now) —
  // saving would either fail or re-create the artifact a delete just removed.
  if (noteDeleted.value || deletingNote.value) return;
  if (!item || loadingIndividualNote.value || !individualNoteLoaded.value || !notesPersistence.canEdit(item)) return;
  const my = ++saveReqId;
  const markdown = notesMarkdown.value;
  const title = noteTitleDraft.value;
  if (saveTimer) {
    clearTimeout(saveTimer);
    saveTimer = null;
  }
  saveState.value = 'saving';
  const run = (async () => {
    try {
      await notesPersistence.save(item, { content: markdown, title });
      const stillViewingSavedItem = props.item?.id === item.id;
      if (my === saveReqId) noteDirty = false;
      if (my !== saveReqId || !stillViewingSavedItem) return;
      if (detail.value) {
        detail.value.hasIndividualNote = markdown.trim().length > 0;
      }
      individualNote.value = { content: markdown, title };
      individualNoteLoaded.value = true;
      saveState.value = 'saved';
    } catch (e) {
      if (my !== saveReqId || props.item?.id !== item.id) return;
      console.error('Failed to save individual note', e);
      saveState.value = 'error';
    }
  })();
  activeSave = run;
  try {
    await run;
  } finally {
    if (activeSave === run) activeSave = null;
  }
}

defineExpose({ saveNotesNow, openPrepTab, revealActionItems });

// Flushes the loaded note before the detail pane clears local draft state.
// This protects quick tab/meeting/window changes where the 700ms debounce has
// not fired yet, while keeping saves attached to the meeting that supplied the draft.
async function flushPendingNoteBeforeReset(): Promise<void> {
  if (!noteDirty) return;
  await saveNotesNow();
}

watch(activeTab, (t) => {
  if (t === 'transcript') void loadTranscript();
  else if (t === 'mynote') void loadIndividualNote();
  else if (t === 'prep') void loadPrep();
});

// Debounced autosave shared by the note body and its title so an edit to either
// persists both together. Suppressed while a meeting switch resets the drafts.
function scheduleNoteAutoSave(): void {
  if (
    suppressAutoSave ||
    deletingNote.value ||
    loadingIndividualNote.value ||
    !individualNoteLoaded.value ||
    !props.item ||
    !notesPersistence.canEdit(props.item)
  ) return;
  noteDirty = true;
  if (saveTimer) clearTimeout(saveTimer);
  saveTimer = setTimeout(() => {
    void saveNotesNow();
  }, 700);
}

watch(notesMarkdown, scheduleNoteAutoSave);
watch(noteTitleDraft, scheduleNoteAutoSave);

onBeforeUnmount(() => {
  if (saveTimer) clearTimeout(saveTimer);
  void flushPendingNoteBeforeReset();
});

const subtitle = computed(() => {
  const d = detail.value;
  if (!d) return '';
  const parts: string[] = [];
  const dt = new Date(d.startAt);
  if (!Number.isNaN(dt.getTime())) {
    parts.push(dt.toLocaleDateString(undefined, { month: 'short', day: 'numeric', year: 'numeric' }));
    parts.push(dt.toLocaleTimeString(undefined, { hour: 'numeric', minute: '2-digit' }));
  }
  if (durationLabel.value) parts.push(durationLabel.value);
  return parts.join(' • ');
});

const hasCoaching = computed(() => {
  const c = detail.value?.coaching;
  return !!(c && (c.strengths?.length || c.improvements?.length || c.patterns));
});

// The meta band (duration · attendees · speakers · category) renders only when
// at least one of its fields is present; otherwise a plain divider separates
// header and tabs.
const hasMeta = computed(
  () =>
    !!(
      durationLabel.value ||
      detail.value?.participants.length ||
      canAssignSpeakers.value ||
      canRenameLocalSpeakers.value ||
      detail.value?.meetingType ||
      detail.value?.autoJoinScheduled ||
      detail.value?.canceled
    )
);

const otesEmpty = computed(() => {
  const d = detail.value;
  if (!d) return false;
  if (d.isLocal) return !d.note;
  return !d.digest && !d.summary && !d.actionItems.length && d.score === undefined && !hasCoaching.value;
});

// An Ariso action item was checked off or reassigned, which can open or close
// one of the user's todos. Reported for the meeting the write was made on, even
// if the panel has moved on since — the Library refreshes its Todos list.
function onArisoTodosChanged(meetingId: string): void {
  emit('tasksChanged', { id: meetingId });
}

const SCORE_BADGES = [
  null,
  { label: 'Poor', bg: '#fee2e2', text: '#b91c1c', ring: '#ef4444' },
  { label: 'Unproductive', bg: '#ffedd5', text: '#c2410c', ring: '#f97316' },
  { label: 'Fair', bg: '#f3f4f6', text: '#374151', ring: '#6b7280' },
  { label: 'Productive', bg: '#dbeafe', text: '#1d4ed8', ring: '#3b82f6' },
  { label: 'Exceptional', bg: '#dcfce7', text: '#15803d', ring: '#22c55e' },
] as const;

const scoreBadge = computed(() => {
  const s = detail.value?.score;
  if (s === undefined || s < 1 || s > 5) return null;
  return SCORE_BADGES[s];
});

function formatType(t: string): string {
  return t.replace(/[_-]+/g, ' ').replace(/\b\w/g, (c) => c.toUpperCase());
}

function formatDateTime(iso: string): string {
  const d = new Date(iso);
  if (Number.isNaN(d.getTime())) return iso;
  return d.toLocaleString(undefined, { month: 'short', day: 'numeric', year: 'numeric', hour: 'numeric', minute: '2-digit' });
}

const durationLabel = computed<string | null>(() => {
  const d = detail.value;
  if (!d) return null;
  let secs: number | null = null;
  if (d.durationSeconds != null) secs = d.durationSeconds;
  else if (d.endAt) {
    const ms = new Date(d.endAt).getTime() - new Date(d.startAt).getTime();
    if (Number.isFinite(ms) && ms > 0 && ms < 24 * 60 * 60 * 1000) secs = ms / 1000;
  }
  if (secs == null) return null;
  const mins = Math.floor(secs / 60);
  const hours = Math.floor(mins / 60);
  const rem = mins % 60;
  return hours > 0 ? `${hours}h ${rem}m` : `${Math.max(1, mins)}m`;
});
</script>

<style scoped>
.card {
  flex: 1;
  min-width: 0;
  display: flex;
  flex-direction: column;
  min-height: 0;
  background: var(--bg-surface);
  border: 1px solid var(--border-alt);
  border-radius: 16px;
  overflow: hidden;
  font-family: var(--font-ui);
  color: var(--text);
}

.card-state { display: flex; align-items: center; justify-content: center; gap: 10px; flex: 1; color: var(--text-secondary); font-size: 14px; }
.card-state--error { color: var(--danger); }
.spinner { width: 18px; height: 18px; border: 2px solid var(--border-alt); border-bottom-color: var(--text); border-radius: 50%; animation: spin 0.7s linear infinite; }
@keyframes spin { to { transform: rotate(360deg); } }

.ic { width: 16px; height: 16px; fill: none; stroke: currentColor; stroke-width: 2; stroke-linecap: round; stroke-linejoin: round; flex-shrink: 0; }

/* Header */
.card-head { display: flex; align-items: flex-start; justify-content: space-between; gap: 12px; padding: 22px 24px 12px; border-bottom: 1px solid var(--border-alt); }
.head-titles { flex: 1; min-width: 0; }
.head-title { margin: 0; font-size: 22px; font-weight: 700; line-height: 1.2; color: var(--text); }
/* Editable heading: a rounded, hoverable box plus a persistent pencil cue so the
   title clearly reads as "click to rename", not just selectable text. */
.head-title--editable {
  cursor: text;
  display: inline-block;
  max-width: 100%;
  box-sizing: border-box;
  padding: 3px 8px;
  margin: -3px -8px;
  border: 1px solid transparent;
  border-radius: 8px;
  transition: background 0.12s, border-color 0.12s;
}
.head-title--editable::after {
  content: "\270E"; /* ✎ */
  margin-left: 8px;
  font-size: 15px;
  font-weight: 400;
  color: var(--text-ghost);
  transition: color 0.12s;
}
.head-title--editable:hover,
.head-title--editable:focus-visible {
  background: var(--bg-ghost-hover);
  border-color: var(--border-alt);
}
/* Keyboard focus needs a clearly visible ring, not just the faint hover tint. */
.head-title--editable:focus-visible {
  border-color: var(--accent);
  box-shadow: 0 0 0 3px var(--accent-soft);
  outline: none;
}
.head-title--editable:hover::after,
.head-title--editable:focus-visible::after { color: var(--text-secondary); }
/* Editing state: a distinctly boxed field (border + solid fill + focus ring) so it
   reads as "I'm editing", not merely highlighted text. Padding is offset by a
   matching negative margin so the title text stays put when toggling edit on/off. */
.head-title--input {
  display: inline-block; width: calc(100% + 16px); height: calc(1.2em + 8px);
  margin: -3px -8px; padding: 3px 8px; box-sizing: border-box; vertical-align: baseline;
  font-family: inherit; font-size: 22px; font-weight: 700; line-height: 1.2; color: var(--text);
  border: 1px solid var(--text-tertiary); border-radius: 8px; background: var(--bg-surface); outline: none; appearance: none;
}
.head-title--input:focus { border-color: var(--accent); box-shadow: 0 0 0 3px var(--accent-soft); }
.head-title--input:disabled { opacity: 0.6; }
.head-title-error { margin: 4px 0 0; font-size: 12px; color: var(--danger); }
.head-sub { margin: 4px 0 0; font-size: 13px; color: var(--text-secondary); }
.head-actions { display: flex; align-items: center; gap: 8px; flex-shrink: 0; }
.btn-share,
.btn-open-ariso {
  display: flex; align-items: center; gap: 6px;
  height: 32px; padding: 0 12px;
  background: var(--bg-surface); border: 1px solid var(--border-strong); border-radius: 8px;
  box-shadow: var(--shadow-card);
  font-family: inherit; font-size: 14px; font-weight: 600; color: var(--text-strong); cursor: pointer;
}
.btn-share:hover,
.btn-open-ariso:hover { background: var(--bg-surface-alt); }
/* Same shape as .btn-share, but it reads destructive only on hover — this sits
   next to Close and must not shout at the user on every local note. */
.note-del-btn {
  display: flex; align-items: center; gap: 6px;
  height: 32px; padding: 0 12px;
  background: var(--bg-surface); border: 1px solid var(--border-strong); border-radius: 8px;
  box-shadow: var(--shadow-card);
  font-family: inherit; font-size: 14px; font-weight: 600; color: var(--text-secondary); cursor: pointer;
}
.note-del-btn:hover:not(:disabled) { background: var(--danger-bg-soft); border-color: var(--danger-border-mid); color: var(--danger); }
.note-del-btn:disabled { opacity: 0.5; cursor: default; }
.note-delete-error { margin: 0; padding: 8px 24px 0; font-size: 12px; color: var(--danger); }
.btn-icon {
  width: 32px; height: 32px; display: flex; align-items: center; justify-content: center;
  background: var(--bg-surface); border: 1px solid var(--border-strong); border-radius: 8px; box-shadow: var(--shadow-card);
  color: var(--text-strong); cursor: pointer;
}
.btn-icon:hover { background: var(--bg-surface-alt); }
.btn-close { border-radius: 50%; }

/* Meta band — full-bleed strip below the header (Figma 2827:34384) */
.card-meta { display: flex; flex-wrap: wrap; align-items: center; gap: 16px; padding: 11px 24px; background: var(--bg-window); border-bottom: 1px solid var(--border-alt); font-size: 14px; }
.meta-ari, .meta-canceled { margin-left: auto; }
.card-audio { display: flex; flex-direction: column; gap: 8px; padding: 0 0 12px; }
.clip-row { display: flex; align-items: center; gap: 12px; padding: 6px 8px; border-radius: 8px; cursor: pointer; }
.clip-row--active { background: var(--bg-window); }
.clip-label { flex-shrink: 0; min-width: 120px; font-size: 13px; font-weight: 500; color: var(--text-muted); }
.clip-del-btn {
  margin-left: auto;
  height: 26px; padding: 0 10px;
  background: transparent; border: 1px solid var(--border-strong); border-radius: 6px;
  font-family: inherit; font-size: 12px; font-weight: 500; color: var(--text-secondary); cursor: pointer;
}
.clip-del-btn:hover:not(:disabled) { background: var(--danger-bg-soft); border-color: var(--danger-border-mid); color: var(--danger); }
.clip-del-btn:disabled { opacity: 0.6; cursor: default; }
.clip-delete-error { margin: 4px 8px 0; font-size: 12px; color: var(--danger); }
.transcript-download-error { margin: 0 0 8px; font-size: 12px; color: var(--danger); }
.meta-item { display: flex; align-items: center; gap: 4px; color: var(--text-secondary); }
.meta-item .ic { width: 15px; height: 15px; }
.dur { color: var(--text); font-size: 14px; }
.attendees { gap: 0; position: relative; }
.attendees-trigger { display: flex; align-items: center; gap: 0; background: none; border: none; padding: 0; margin: 0; font: inherit; color: inherit; cursor: pointer; }
.attendees-trigger:hover { opacity: 0.85; }
.attendees-caret { width: 14px; height: 14px; margin-left: 4px; color: var(--text-hint); transition: transform 0.15s; }
.attendees-caret.open { transform: rotate(180deg); }
.attendees-overlay { position: fixed; inset: 0; z-index: 60; }
.attendees-menu { z-index: 61; background: var(--bg-surface); border: 1px solid var(--border-alt); border-radius: 10px; box-shadow: 0 6px 18px var(--shadow-color); overflow: hidden; }
.attendees-menu-head { padding: 10px 14px; font-size: 12px; font-weight: 600; color: var(--text-secondary); border-bottom: 1px solid var(--border-alt); }
.attendees-list { list-style: none; margin: 0; padding: 6px; max-height: 260px; overflow-y: auto; display: flex; flex-direction: column; gap: 2px; }
.attendee-row { display: flex; align-items: center; gap: 8px; padding: 6px 8px; border-radius: 8px; }
.attendee-row:hover { background: var(--bg-window); }
.attendee-info { display: flex; flex-direction: column; min-width: 0; flex: 1; }
.attendee-name { font-size: 13px; color: var(--text-name); white-space: nowrap; overflow: hidden; text-overflow: ellipsis; }
.attendee-me { color: var(--text-hint); }
.attendee-email { font-size: 11px; color: var(--text-hint); white-space: nowrap; overflow: hidden; text-overflow: ellipsis; }
.attendee-role { font-size: 10px; text-transform: capitalize; color: var(--text-secondary); background: var(--bg-subtle); border-radius: 999px; padding: 2px 8px; flex-shrink: 0; }
.attendee-role--host { color: var(--brand); background: var(--brand-soft); }
.avatars { display: flex; align-items: center; }
.avatar { width: 23px; height: 23px; border-radius: 50%; display: flex; align-items: center; justify-content: center; color: var(--accent-contrast); font-size: 9px; font-weight: 600; border: 2px solid var(--bg-window); margin-left: -5px; }
.avatar:first-child { margin-left: 0; }
.avatar--more { width: 24px; height: 24px; background: var(--bg-subtle); border: 1px solid var(--border-strong); color: var(--text-secondary); font-size: 10px; font-weight: 400; }
.avatar--sm { width: 22px; height: 22px; border: none; margin: 0; font-size: 9px; }
.attendees-label { color: var(--text-secondary); font-size: 12px; padding-left: 8px; }

/* Styled like the attendees trigger rather than like the chips after it —
   both open a dropdown onto a list of people, so they read as a pair. */
.speakers { position: relative; }
.speakers-trigger { display: flex; align-items: center; gap: 6px; background: none; border: none; padding: 0; margin: 0; font: inherit; color: var(--text-secondary); cursor: pointer; white-space: nowrap; }
.speakers-trigger:hover { opacity: 0.85; }
.speakers-label { font-size: 12px; }
.chip {
  display: inline-flex; align-items: center; gap: 4px;
  padding: 2px 8px; background: var(--bg-subtle); border: 1px solid var(--border-pill); border-radius: 12px;
  font-size: 12px; color: var(--text-secondary);
}
.chip-hash { color: var(--text-secondary); font-weight: 400; }

.divider { height: 1px; background: var(--border-alt); }

/* Tabs */
.card-tabs { display: flex; align-items: center; gap: 12px; padding: 16px 24px; }
.segment { display: inline-flex; gap: 2px; padding: 3px; background: var(--bg-subtle); border-radius: 10px; }
.seg-btn {
  padding: 6px 12px; border: none; background: transparent; border-radius: 7px;
  font-family: inherit; font-size: 14px; font-weight: 500; color: var(--text-secondary); cursor: pointer;
  white-space: nowrap;
}
.seg-btn:disabled { color: var(--text-disabled); cursor: default; }
.seg-btn--active { background: var(--bg-surface); color: var(--text); box-shadow: var(--shadow-card-strong-hover); }
.btn-chat {
  margin-left: auto;
  height: 32px; padding: 0 14px;
  background: var(--bg-btn-primary); color: var(--accent-contrast); border: none; border-radius: 8px;
  box-shadow: var(--shadow-btn);
  font-family: inherit; font-size: 14px; font-weight: 600; cursor: pointer; white-space: nowrap;
}
.btn-chat:hover { background: var(--bg-btn-primary-hover); }
.tab-status { margin-left: auto; display: flex; align-items: center; gap: 8px; font-size: 13px; color: var(--text-secondary); }
.tab-status-label { white-space: nowrap; }
.tab-status-label--err { color: var(--danger); }
.tab-retry {
  height: 28px; padding: 0 12px;
  background: var(--bg-surface); border: 1px solid var(--border-strong); border-radius: 8px; box-shadow: var(--shadow-card);
  font-family: inherit; font-size: 13px; font-weight: 600; color: var(--text-strong); cursor: pointer;
}
.tab-retry:hover:not(:disabled) { background: var(--bg-surface-alt); }
.tab-retry:disabled { opacity: 0.6; cursor: default; }
.spinner--sm { width: 14px; height: 14px; }
.tab-regen {
  margin-left: auto; display: inline-flex; align-items: center; gap: 6px;
  height: 28px; padding: 0 12px;
  background: var(--bg-surface); border: 1px solid var(--border-strong); border-radius: 8px; box-shadow: var(--shadow-card);
  font-family: inherit; font-size: 13px; font-weight: 600; color: var(--text-strong); cursor: pointer;
}
.tab-regen:hover { background: var(--bg-surface-alt); }
.tab-regen .ic { width: 15px; height: 15px; }
.tab-download {
  margin-left: auto; display: inline-flex; align-items: center; gap: 6px;
  height: 28px; padding: 0 12px;
  background: var(--bg-surface); border: 1px solid var(--border-strong); border-radius: 8px; box-shadow: var(--shadow-card);
  font-family: inherit; font-size: 13px; font-weight: 600; color: var(--text-strong); cursor: pointer;
}
.tab-download:hover:not(:disabled) { background: var(--bg-surface-alt); }
.tab-download:disabled { opacity: 0.6; cursor: default; }
.tab-download .ic { width: 15px; height: 15px; }
/* `overflow: hidden` is the hard guarantee that the player can never paint over Download:
   the row is `flex-wrap: nowrap`, so in a narrow window this box shrinks, and without it a
   fixed-width child would spill out of the shrunken box and across its neighbour.
   The padding buys back the 2px the clip would otherwise take off the child's
   `box-shadow: 2px 2px 0` — right for the shadow, top and bottom in a symmetric pair so the
   control stays vertically centred against Download. */
.tab-audio {
  margin-left: auto; display: inline-flex; align-items: center;
  flex: 0 1 auto; min-width: 0; overflow: hidden; padding: 2px 2px 2px 0;
}
/* Play sits next to Download in the tab row, so it wears the same pill rather than the
   pane-row styling RecordingAudioPlayer ships with. Scoped to `.tab-audio` via :deep so the
   per-clip players in the pane below keep their own look. */
.tab-audio :deep(.play-btn) {
  display: inline-flex; align-items: center; gap: 6px;
  height: 28px; padding: 0 12px;
  background: var(--bg-surface); border: 1px solid var(--border-strong); border-radius: 8px; box-shadow: var(--shadow-card);
  font-family: inherit; font-size: 13px; font-weight: 600; color: var(--text-strong); cursor: pointer;
}
.tab-audio :deep(.play-btn:hover:not(:disabled)) { background: var(--bg-surface-alt); }
.tab-audio :deep(.play-btn:disabled) { opacity: 0.6; cursor: default; }
/* Once Play is pressed the child swaps to a native <audio controls>, which is designed to
   fill a pane row (`flex: 1 1 auto`). In this toolbar it takes a fixed 210px at row height
   instead of stretching — but it stays shrinkable (`max-width: 100%`, `min-width: 0`) so a
   narrow window narrows the player rather than pushing it into Download. */
.tab-audio :deep(.audio-el) {
  flex: 1 1 auto; height: 28px; width: 210px; max-width: 100%; min-width: 0;
}
/* The tabs and Download hold their size; the player is the one that gives. Without this the
   browser would shrink whichever flex item it liked, including Download. */
.segment, .tab-download { flex-shrink: 0; }
/* The language menu gives way before the tabs do. */
.tab-lead { display: flex; align-items: stretch; gap: 8px; min-width: 0; }
.tab-translate { position: relative; display: flex; flex: 0 1 132px; min-width: 64px; }
.translate-select {
  width: 100%; min-width: 0; margin: 0; padding: 0 26px 0 10px; appearance: none;
  background: var(--bg-surface); border: 1px solid var(--border-strong); border-radius: 10px;
  font-family: inherit; font-size: 14px; color: var(--text-strong); text-overflow: ellipsis; cursor: pointer;
}
.translate-mark { position: absolute; top: 0; bottom: 0; right: 8px; margin: auto 0; width: 12px; height: 12px; pointer-events: none; }
/* Beside the language menu the full labels only fit in a wide window. */
.card-tabs--translate { container-type: inline-size; gap: 8px; }
@container (max-width: 860px) {
  .card-tabs--translate .tab-download-label { font-size: 0; }
  .card-tabs--translate .tab-download-label::after { content: attr(data-short); font-size: 13px; }
  .card-tabs--translate .tab-download, .card-tabs--translate .tab-audio :deep(.play-btn) { padding: 0 8px; }
}
/* When the generation chip is also present it owns the row's free space; the
   button then sits directly beside it instead of splitting the gap. */
.tab-status ~ .tab-download { margin-left: 0; }
.tab-status ~ .tab-audio, .tab-audio ~ .tab-download { margin-left: 0; }
/* When two download buttons are shown together (audio + transcript), only the
   first gets the auto margin that pushes them to the right end of the row. */
.tab-download ~ .tab-download { margin-left: 0; }

/* Content */
.card-content { flex: 1; min-height: 0; overflow-y: auto; padding: 8px 24px 24px; }
.card-content::-webkit-scrollbar { width: 6px; }
.card-content::-webkit-scrollbar-thumb { background: var(--border-strong); border-radius: 3px; }
.tab-pane { min-height: 100%; }
.tab-pane--editor { display: flex; flex-direction: column; }
.notes-head { margin-bottom: 14px; }
.notes-title { margin: 0; font-size: 20px; font-weight: 700; color: var(--text); line-height: 1.2; }
/* Same click-to-rename affordance as the meeting title (see .head-title--editable). */
.notes-title--editable {
  cursor: text;
  display: inline-block;
  max-width: 100%;
  box-sizing: border-box;
  padding: 3px 8px;
  margin: -3px -8px;
  border: 1px solid transparent;
  border-radius: 8px;
  transition: background 0.12s, border-color 0.12s;
}
.notes-title--editable::after {
  content: "\270E"; /* ✎ */
  margin-left: 8px;
  font-size: 14px;
  font-weight: 400;
  color: var(--text-ghost);
  transition: color 0.12s;
}
.notes-title--editable:hover,
.notes-title--editable:focus-visible {
  background: var(--bg-ghost-hover);
  border-color: var(--border-alt);
}
/* Keyboard focus needs a clearly visible ring, not just the faint hover tint. */
.notes-title--editable:focus-visible {
  border-color: var(--accent);
  box-shadow: 0 0 0 3px var(--accent-soft);
  outline: none;
}
.notes-title--editable:hover::after,
.notes-title--editable:focus-visible::after { color: var(--text-secondary); }
.notes-title--placeholder { color: var(--text-dim); }
.notes-title--input {
  display: inline-block; width: calc(100% + 16px); height: calc(1.2em + 8px);
  margin: -3px -8px; padding: 3px 8px; box-sizing: border-box; vertical-align: baseline;
  font-family: inherit; font-size: 20px; font-weight: 700; line-height: 1.2; color: var(--text);
  border: 1px solid var(--text-tertiary); border-radius: 8px; background: var(--bg-surface); outline: none; appearance: none;
}
.notes-title--input:focus { border-color: var(--accent); box-shadow: 0 0 0 3px var(--accent-soft); }
.notes-title--input::placeholder { color: var(--text-dim); font-weight: 700; }
.notes-date { margin: 4px 0 0; font-size: 13px; color: var(--text-secondary); }
.content-empty { color: var(--text-secondary); font-size: 14px; padding: 8px 0; }
.transcript-failure p { margin: 0 0 4px; }
.transcript-failure-detail { color: var(--danger); font-size: 13px; }

.sec { margin-bottom: 22px; }
.sec:last-child { margin-bottom: 0; }
.sec-h { margin: 0 0 10px; font-size: 15px; font-weight: 600; color: var(--text); display: flex; align-items: center; gap: 8px; }
.count { padding: 1px 8px; background: var(--bg-subtle); color: var(--text-muted); font-size: 12px; font-weight: 500; border-radius: 999px; }

.acc { border: 1px solid var(--border-alt); border-radius: 10px; overflow: hidden; }
.acc-btn { width: 100%; padding: 12px 14px; display: flex; align-items: center; justify-content: space-between; background: var(--bg-surface); border: none; cursor: pointer; font-family: inherit; font-size: 14px; font-weight: 500; color: var(--text); }
.acc-btn:hover { background: var(--bg-surface-alt); }
.chevron { width: 18px; height: 18px; color: var(--text-secondary); transition: transform 0.15s; }
.chevron.open { transform: rotate(180deg); }
.acc-body { padding: 14px; background: var(--bg-popover-alt); border-top: 1px solid var(--border-alt); }

.assess-score { display: flex; align-items: center; gap: 12px; margin-bottom: 14px; }
.score-circle { width: 48px; height: 48px; border-radius: 50%; display: flex; align-items: center; justify-content: center; font-size: 20px; font-weight: 700; }
.score-label { font-weight: 600; color: var(--text); font-size: 14px; }
.score-sub { font-size: 12px; color: var(--text-secondary); }
.assess-block { margin-top: 12px; font-size: 14px; }
.assess-h { font-weight: 500; color: var(--text-muted); margin-bottom: 4px; }
.assess-block p { margin: 0; color: var(--text-secondary); line-height: 1.5; }

.coaching { background: linear-gradient(135deg, var(--brand-tint-start), var(--brand-soft)); border: 1px solid var(--brand-line); border-radius: 10px; padding: 16px; }
.coach-block { margin-top: 14px; }
.coach-block:first-of-type { margin-top: 0; }
.coach-h { font-weight: 500; font-size: 14px; margin-bottom: 6px; }
.coach-h--green { color: var(--success-text); }
.coach-h--amber { color: var(--amber-text); }
.coach-h--purple { color: var(--brand); }
.coach-pattern { padding-top: 12px; border-top: 1px solid var(--brand-line); }
.coach-pattern p { margin: 0; color: var(--text-muted); font-size: 14px; line-height: 1.5; }
.coach-list { margin: 0; padding: 0; list-style: none; display: flex; flex-direction: column; gap: 6px; color: var(--text-muted); font-size: 14px; }
.coach-list li { display: flex; align-items: flex-start; gap: 8px; line-height: 1.45; }
.bullet { flex-shrink: 0; margin-top: 1px; }
.bullet--green { color: var(--success-bright); }
.bullet--amber { color: var(--amber-bullet); }

/* Structured transcript (Ariso chunks and parsed local transcript.md) */
.transcript { margin: 0; padding: 0; list-style: none; display: flex; flex-direction: column; gap: 12px; }
.transcript-line { display: flex; gap: 12px; align-items: baseline; font-size: 14px; line-height: 1.6; }
.transcript-ts { flex-shrink: 0; min-width: 48px; font-variant-numeric: tabular-nums; font-size: 12px; color: var(--text-dim); padding-top: 1px; }
.transcript-content { color: var(--text-muted); }
.transcript-content--partial { opacity: 0.6; }
/* The speaker gets a column of its own, so a translation lines up with the
   words it translates rather than with the label. */
.transcript--translated .transcript-content { flex: 1; display: flex; align-items: baseline; gap: 0.3em; min-width: 0; }
.transcript--translated .transcript-speaker { flex-shrink: 0; max-width: 40%; }
.transcript--translated .transcript-words { min-width: 0; }
/* Most readers follow one language: the translation is the body text, and the
   original recedes above it. Rows sit further apart than the two lines within
   one, so each pair reads as a unit. */
.transcript--translated { gap: 18px; }
.transcript-original { font-size: 12px; color: var(--text-muted); }
.transcript-translation { display: block; color: var(--text); }
.translate-status { margin: 0 0 12px; font-size: 12px; color: var(--text-dim); }
.translate-status--err { color: var(--danger); }
.translate-retry { padding: 0; border: none; background: none; font: inherit; text-decoration: underline; color: var(--text-strong); cursor: pointer; }
.live-note { margin: 0 0 12px; font-size: 12px; color: var(--text-dim); }
.transcript + .live-transcript, .md + .live-transcript { margin-top: 20px; }
/* The label carries the line's structure, so it takes the weight and the
   darker ink; the words stay in the body colour. */
.transcript-speaker { font-weight: 600; color: var(--text-name); }

/* Rendered markdown */
.md { color: var(--text-muted); font-size: 14px; line-height: 1.6; }
.md :deep(h1), .md :deep(h2), .md :deep(h3) { color: var(--text); font-weight: 600; margin: 16px 0 8px; }
.md :deep(h1) { font-size: 16px; }
.md :deep(h2) { font-size: 15px; }
.md :deep(h3) { font-size: 14px; }
.md :deep(p) { margin: 0 0 10px; }
.md :deep(ul), .md :deep(ol) { margin: 0 0 10px; padding-left: 22px; display: flex; flex-direction: column; gap: 4px; }
.md :deep(li) { line-height: 1.5; }
.md :deep(li.task-list-item) { list-style: none; margin-left: -22px; display: flex; align-items: flex-start; gap: 8px; }
.md :deep(li.task-list-item input[type="checkbox"]) { margin: 4px 0 0; flex: none; }
.md :deep(li.task-list-item input[type="checkbox"]:enabled) { cursor: pointer; }
.md :deep(li.task-done) { text-decoration: line-through; color: var(--text-dim); }
.md :deep(strong) { font-weight: 600; color: var(--text); }
.md :deep(code) { background: var(--bg-hover); padding: 1px 5px; border-radius: 4px; font-size: 0.9em; }
.md :deep(a) { color: var(--brand); text-decoration: underline; }
.md :deep(blockquote) { margin: 0 0 10px; padding-left: 12px; border-left: 3px solid var(--border-alt); color: var(--text-secondary); }
.md :deep(*:last-child) { margin-bottom: 0; }

/* macOS theme */
/* Meeting detail: flat in the opaque content column (no floating card), 13px
   type, push buttons, a segmented control for the tabs, grouped boxes for the
   accordion and coaching, popover-style attendees menu, no hover fills. */
:root[data-theme="macos"] .card {
  border: none;
  border-radius: 0;
  background: transparent;
  box-shadow: none;
}

:root[data-theme="macos"] .card-state,
:root[data-theme="macos"] .content-empty {
  font-size: 13px;
}

/* Header. */
:root[data-theme="macos"] .card-head {
  padding: 4px 18px 10px;
  border-bottom-width: 0.5px;
}

:root[data-theme="macos"] .head-title {
  letter-spacing: -0.2px;
}

:root[data-theme="macos"] .head-title--editable:hover {
  background: transparent;
  border-color: transparent;
}

:root[data-theme="macos"] .head-title--editable:hover::after {
  color: var(--text-ghost);
}

:root[data-theme="macos"] .head-title--editable:focus-visible,
:root[data-theme="macos"] .notes-title--editable:focus-visible {
  background: transparent;
  border-color: transparent;
  box-shadow: none;
  outline: 2px solid var(--focus-ring);
  outline-offset: 0;
}

:root[data-theme="macos"] .head-title--input,
:root[data-theme="macos"] .notes-title--input {
  border-width: 0.5px;
  border-color: var(--border-strong);
  border-radius: 5px;
}

:root[data-theme="macos"] .head-title--input:focus,
:root[data-theme="macos"] .notes-title--input:focus {
  border-color: var(--border-strong);
  box-shadow: none;
  outline: 2px solid var(--focus-ring);
  outline-offset: 0;
}

:root[data-theme="macos"] .head-title-error,
:root[data-theme="macos"] .note-delete-error,
:root[data-theme="macos"] .clip-delete-error,
:root[data-theme="macos"] .transcript-download-error {
  font-size: 11px;
}

:root[data-theme="macos"] .note-delete-error {
  padding: 6px 18px 0;
}

:root[data-theme="macos"] .head-actions {
  gap: 6px;
}

/* Push buttons: 22px, 6px radius, hairline + faint shadow. Delete keeps red
   text as the destructive action. */
:root[data-theme="macos"] .btn-share,
:root[data-theme="macos"] .btn-open-ariso,
:root[data-theme="macos"] .note-del-btn,
:root[data-theme="macos"] .clip-del-btn,
:root[data-theme="macos"] .tab-retry,
:root[data-theme="macos"] .tab-regen,
:root[data-theme="macos"] .tab-download,
:root[data-theme="macos"] .tab-audio :deep(.play-btn) {
  gap: 4px;
  height: 22px;
  padding: 0 10px;
  border: none;
  border-radius: 6px;
  background: var(--bg-control);
  box-shadow: 0 0 0 0.5px var(--border-strong), var(--shadow-btn);
  color: var(--text);
  font-size: 13px;
  font-weight: 400;
}

:root[data-theme="macos"] .note-del-btn,
:root[data-theme="macos"] .clip-del-btn,
:root[data-theme="macos"] .note-del-btn:hover:not(:disabled),
:root[data-theme="macos"] .clip-del-btn:hover:not(:disabled) {
  background: var(--bg-control);
  box-shadow: 0 0 0 0.5px var(--border-strong), var(--shadow-btn);
  color: var(--danger);
}

:root[data-theme="macos"] .btn-share:hover,
:root[data-theme="macos"] .btn-open-ariso:hover,
:root[data-theme="macos"] .btn-icon:hover,
:root[data-theme="macos"] .tab-retry:hover:not(:disabled),
:root[data-theme="macos"] .tab-regen:hover,
:root[data-theme="macos"] .tab-download:hover:not(:disabled),
:root[data-theme="macos"] .tab-audio :deep(.play-btn:hover:not(:disabled)) {
  background: var(--bg-control);
}

:root[data-theme="macos"] .btn-share:active,
:root[data-theme="macos"] .btn-open-ariso:active,
:root[data-theme="macos"] .btn-icon:active,
:root[data-theme="macos"] .note-del-btn:active:not(:disabled),
:root[data-theme="macos"] .clip-del-btn:active:not(:disabled),
:root[data-theme="macos"] .tab-retry:active:not(:disabled),
:root[data-theme="macos"] .tab-regen:active,
:root[data-theme="macos"] .tab-download:active:not(:disabled),
:root[data-theme="macos"] .tab-audio :deep(.play-btn:active:not(:disabled)) {
  background: var(--bg-active);
}

:root[data-theme="macos"] .btn-share:focus-visible,
:root[data-theme="macos"] .btn-open-ariso:focus-visible,
:root[data-theme="macos"] .btn-icon:focus-visible,
:root[data-theme="macos"] .note-del-btn:focus-visible,
:root[data-theme="macos"] .clip-del-btn:focus-visible,
:root[data-theme="macos"] .tab-retry:focus-visible,
:root[data-theme="macos"] .tab-regen:focus-visible,
:root[data-theme="macos"] .tab-download:focus-visible,
:root[data-theme="macos"] .tab-audio :deep(.play-btn:focus-visible) {
  outline: 2px solid var(--focus-ring);
  outline-offset: 1px;
}

/* Close: an icon-only push button. */
:root[data-theme="macos"] .btn-icon {
  width: 22px;
  height: 22px;
  border: none;
  border-radius: 6px;
  background: var(--bg-control);
  box-shadow: 0 0 0 0.5px var(--border-strong), var(--shadow-btn);
  color: var(--text-secondary);
}

:root[data-theme="macos"] .head-actions .ic,
:root[data-theme="macos"] .tab-regen .ic,
:root[data-theme="macos"] .tab-download .ic {
  width: 13px;
  height: 13px;
}

/* Native audio controls at push-button height beside Download. */
:root[data-theme="macos"] .tab-audio :deep(.audio-el) {
  height: 24px;
}

/* Meta band: no window-colored strip, just a hairline under the row. */
:root[data-theme="macos"] .card-meta {
  gap: 14px;
  padding: 7px 18px;
  background: transparent;
  border-bottom-width: 0.5px;
  font-size: 13px;
}

:root[data-theme="macos"] .meta-item .ic {
  width: 13px;
  height: 13px;
}

:root[data-theme="macos"] .dur {
  font-size: 13px;
}

/* Avatar rings take the content column color they sit on. */
:root[data-theme="macos"] .avatar {
  border-color: var(--bg-content);
}

:root[data-theme="macos"] .avatar--more {
  border-width: 0.5px;
  border-color: var(--border-strong);
}

:root[data-theme="macos"] .attendees-label,
:root[data-theme="macos"] .speakers-label {
  font-size: 11px;
}

:root[data-theme="macos"] .attendees-trigger:hover,
:root[data-theme="macos"] .speakers-trigger:hover {
  opacity: 1;
}

:root[data-theme="macos"] .attendees-trigger:focus-visible,
:root[data-theme="macos"] .speakers-trigger:focus-visible {
  outline: 2px solid var(--focus-ring);
  outline-offset: 2px;
  border-radius: 4px;
}

:root[data-theme="macos"] .attendees-caret {
  width: 11px;
  height: 11px;
}

/* Attendees menu: a popover. */
:root[data-theme="macos"] .attendees-menu {
  border: none;
  border-radius: 10px;
  background: var(--bg-popover);
  box-shadow: 0 0 0 0.5px var(--border-strong), 0 8px 24px var(--shadow-modal);
}

:root[data-theme="macos"] .attendees-menu-head {
  padding: 8px 12px;
  font-size: 11px;
  border-bottom-width: 0.5px;
}

:root[data-theme="macos"] .attendees-list {
  padding: 5px;
  gap: 0;
}

:root[data-theme="macos"] .attendee-row {
  padding: 4px 7px;
  border-radius: 5px;
}

:root[data-theme="macos"] .attendee-row:hover {
  background: transparent;
}

:root[data-theme="macos"] .attendee-role {
  font-size: 11px;
}

/* Tags: 11px. */
:root[data-theme="macos"] .chip {
  padding: 1px 7px;
  border-width: 0.5px;
  font-size: 11px;
}

:root[data-theme="macos"] .divider {
  height: 0.5px;
}

/* Tabs: segmented control. */
:root[data-theme="macos"] .card-tabs {
  gap: 8px;
  padding: 10px 18px;
  /* Fits the tallest control, the 24px audio player in its 2px-padded box, so
     the tabs stay put when the Transcript tab's controls come and go. */
  min-height: 48px;
}

:root[data-theme="macos"] .segment {
  gap: 0;
  padding: 1px;
  border-radius: 6px;
  background: var(--toggle-off);
}

:root[data-theme="macos"] .translate-select {
  padding: 0 22px 0 8px;
  border: none;
  border-radius: 6px;
  background: var(--bg-control);
  box-shadow: 0 0 0 0.5px var(--border-strong), var(--shadow-btn);
  color: var(--text);
  font-size: 12px;
}

:root[data-theme="macos"] .translate-select:focus-visible {
  outline: 2px solid var(--focus-ring);
  outline-offset: 1px;
}

:root[data-theme="macos"] .translate-mark {
  right: 6px;
}

:root[data-theme="macos"] .seg-btn {
  padding: 1px 10px;
  border-radius: 5px;
  font-size: 12px;
  font-weight: 400;
  color: var(--text);
}

:root[data-theme="macos"] .seg-btn:disabled {
  color: var(--text-disabled);
}

:root[data-theme="macos"] .seg-btn--active {
  background: var(--bg-control);
  color: var(--text);
  box-shadow: var(--shadow-btn);
}

:root[data-theme="macos"] .seg-btn:focus-visible {
  outline: 2px solid var(--focus-ring);
  outline-offset: 0;
}

:root[data-theme="macos"] .tab-status {
  gap: 6px;
  font-size: 11px;
}

/* Content. */
:root[data-theme="macos"] .card-content {
  padding: 6px 18px 24px;
}

:root[data-theme="macos"] .notes-head {
  margin-bottom: 6px;
}

:root[data-theme="macos"] .notes-title--editable:hover {
  background: transparent;
  border-color: transparent;
}

:root[data-theme="macos"] .notes-title--editable:hover::after {
  color: var(--text-ghost);
}

:root[data-theme="macos"] .sec {
  margin-bottom: 18px;
}

:root[data-theme="macos"] .sec-h {
  margin: 0 0 8px;
  font-size: 13px;
  font-weight: 600;
}

:root[data-theme="macos"] .count {
  padding: 0 6px;
  font-size: 11px;
  font-weight: 400;
}

/* Full notes: a grouped box with a disclosure row. */
:root[data-theme="macos"] .acc {
  border-width: 0.5px;
  border-radius: 10px;
}

:root[data-theme="macos"] .acc-btn {
  min-height: 36px;
  padding: 0 12px;
  font-size: 13px;
  font-weight: 400;
}

:root[data-theme="macos"] .acc-btn:hover {
  background: var(--bg-surface);
}

:root[data-theme="macos"] .acc-btn:active {
  background: var(--bg-active);
}

:root[data-theme="macos"] .acc-btn:focus-visible {
  outline: 2px solid var(--focus-ring);
  outline-offset: -2px;
}

:root[data-theme="macos"] .chevron {
  width: 13px;
  height: 13px;
}

:root[data-theme="macos"] .acc-body {
  padding: 12px;
  border-top-width: 0.5px;
}

/* Assessment and coaching. */
:root[data-theme="macos"] .score-circle {
  width: 40px;
  height: 40px;
  font-size: 17px;
}

:root[data-theme="macos"] .score-label,
:root[data-theme="macos"] .assess-block,
:root[data-theme="macos"] .coach-h,
:root[data-theme="macos"] .coach-list,
:root[data-theme="macos"] .coach-pattern p {
  font-size: 13px;
}

:root[data-theme="macos"] .score-sub {
  font-size: 11px;
}

:root[data-theme="macos"] .coaching {
  padding: 12px;
  border-width: 0.5px;
}

:root[data-theme="macos"] .coach-pattern {
  border-top-width: 0.5px;
}

/* Section labels in body ink; the colored bullets carry the meaning (green and
   amber text are too faint in macOS). */
:root[data-theme="macos"] .coach-h {
  font-weight: 600;
}

:root[data-theme="macos"] .coach-h--green,
:root[data-theme="macos"] .coach-h--amber {
  color: var(--text);
}

/* Recordings list. */
:root[data-theme="macos"] .clip-row {
  gap: 10px;
  padding: 4px 8px;
  border-radius: 6px;
}

:root[data-theme="macos"] .clip-row--active {
  background: var(--bg-active);
}

:root[data-theme="macos"] .clip-row:focus-visible {
  outline: 2px solid var(--focus-ring);
  outline-offset: -2px;
}

:root[data-theme="macos"] .clip-label {
  font-weight: 400;
  color: var(--text);
}

/* Transcript and rendered notes: 13px body. */
:root[data-theme="macos"] .transcript {
  gap: 8px;
}

:root[data-theme="macos"] .transcript--translated {
  gap: 16px;
}

/* Lighter than the translation, but still above 4.5:1; --text-secondary is not. */
:root[data-theme="macos"] .transcript-original {
  color: color-mix(in srgb, var(--text-body) 65%, transparent);
}

:root[data-theme="macos"] .transcript-line {
  gap: 10px;
  font-size: 13px;
  line-height: 1.5;
}

:root[data-theme="macos"] .transcript-ts {
  min-width: 42px;
  font-size: 11px;
  color: var(--text-secondary);
}

/* Body text in label color: --text-muted measures only ~3.6:1 on the content column. */
:root[data-theme="macos"] .transcript-content {
  color: var(--text-body);
}

:root[data-theme="macos"] .md {
  font-size: 13px;
  line-height: 1.5;
  color: var(--text-body);
}

:root[data-theme="macos"] .md :deep(h1) {
  font-size: 15px;
}

:root[data-theme="macos"] .md :deep(h2) {
  font-size: 14px;
}

:root[data-theme="macos"] .md :deep(h3) {
  font-size: 13px;
}

:root[data-theme="macos"] .md :deep(h1),
:root[data-theme="macos"] .md :deep(h2),
:root[data-theme="macos"] .md :deep(h3) {
  margin: 14px 0 6px;
}

:root[data-theme="macos"] .md :deep(p) {
  margin: 0 0 8px;
}

:root[data-theme="macos"] .md :deep(a) {
  color: var(--accent);
}

:root[data-theme="macos"] .md :deep(blockquote) {
  border-left-width: 2px;
}

/* Content people copy: title, date line, rendered notes/summary/prep, the
   transcript (timestamps and speakers too), attendees, assessment, coaching,
   clip labels and errors. */
:root[data-theme="macos"] .head-title,
:root[data-theme="macos"] .head-sub,
:root[data-theme="macos"] .notes-title,
:root[data-theme="macos"] .dur,
:root[data-theme="macos"] .md,
:root[data-theme="macos"] .transcript,
:root[data-theme="macos"] .transcript-ts,
:root[data-theme="macos"] .transcript-content,
:root[data-theme="macos"] .transcript-speaker,
:root[data-theme="macos"] .attendee-name,
:root[data-theme="macos"] .attendee-email,
:root[data-theme="macos"] .score-label,
:root[data-theme="macos"] .assess-block p,
:root[data-theme="macos"] .coach-list,
:root[data-theme="macos"] .coach-pattern p,
:root[data-theme="macos"] .clip-label,
:root[data-theme="macos"] .card-state--error,
:root[data-theme="macos"] .transcript-failure,
:root[data-theme="macos"] .head-title-error,
:root[data-theme="macos"] .note-delete-error,
:root[data-theme="macos"] .clip-delete-error,
:root[data-theme="macos"] .transcript-download-error {
  -webkit-user-select: text;
  user-select: text;
}

/* Overlay-style scrollbar: WebKit can't revert a styled scroller to the native
   overlay bar, so the thumb stays hidden until the pointer is over the scroller.
   The track width is unchanged, so revealing it never shifts the content. */
:root[data-theme="macos"] .card-content::-webkit-scrollbar-thumb {
  background: transparent;
}

:root[data-theme="macos"] .card-content:hover::-webkit-scrollbar-thumb {
  background: var(--scroll-thumb);
}
</style>
