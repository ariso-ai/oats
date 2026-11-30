<template>
  <div class="up-next">
    <!-- Big serif heading for the empty home state: on Ariso, the org's logo
         centered above "<org>'s Notetaker" with the date/time beneath it;
         without an org, just the date/time. -->
    <img
      v-if="orgLogo"
      class="org-logo"
      :src="orgLogo"
      :alt="orgName || 'Organization logo'"
    />
    <p class="greeting" :class="{ 'greeting--org': orgName, 'greeting--below-logo': orgLogo }">{{ orgName ? `${orgName}'s Notetaker` : dateTime }}</p>
    <p v-if="orgName" class="greeting-time">{{ dateTime }}</p>
    <!-- Greeting prompt: oats mark + chat bubble, with the new-meeting CTA
         tucked under the bubble's bottom-right corner. -->
    <div class="prompt">
      <img class="prompt-logo" :src="oatsLogo" alt="oats" />
      <div class="prompt-body">
        <p class="prompt-bubble">Ready for the next meet? Or a new one?</p>
        <button class="new-meeting-btn" type="button" title="Start a new recording" @click="$emit('record')">
          <span class="new-meeting-label">New Meeting</span>
          <span class="new-meeting-icon" aria-hidden="true">
            <svg viewBox="0 0 16 16">
              <circle cx="8" cy="8" r="6.5" fill="none" stroke="#e0443e" stroke-width="1.5" />
              <circle cx="8" cy="8" r="3.5" fill="#e0443e" />
            </svg>
          </span>
        </button>
      </div>
    </div>

    <template v-if="featured">
      <!-- Today is clear — say so, then show the next day's meetings below. -->
      <div v-if="showingNextDay" class="up-next-empty up-next-empty--notice">
        <p>No upcoming meetings today.</p>
      </div>

      <!-- "Up Next • in 22min" label, the day's date, and prev/next navigation
           across the upcoming meetings. -->
      <div class="up-next-head">
        <div class="up-next-head-main">
          <span class="up-next-label">Up Next<template v-if="featuredRel"> • {{ featuredRel }}</template></span>
          <span class="up-next-day">{{ dayLabel }}</span>
        </div>
        <div v-if="upcoming.length > 1" class="up-next-nav">
          <button
            class="nav-chevron"
            type="button"
            aria-label="Previous meeting"
            :disabled="safeIndex === 0"
            @click="step(-1)"
          >
            <svg viewBox="0 0 16 16" aria-hidden="true"><path d="M10 3 5 8l5 5" /></svg>
          </button>
          <button
            class="nav-chevron"
            type="button"
            aria-label="Next meeting"
            :disabled="safeIndex >= upcoming.length - 1"
            @click="step(1)"
          >
            <svg viewBox="0 0 16 16" aria-hidden="true"><path d="M6 3l5 5-5 5" /></svg>
          </button>
        </div>
      </div>

      <div class="card">
        <!-- Featured next meeting: time + title on the left, attendees on the
             right, then the one actionable control we can back with data. -->
        <header class="card-head">
          <div class="head-top">
            <div class="head-titles">
              <p class="head-time">{{ fmtClock(featured.timestamp) }}</p>
              <button
                class="head-title"
                type="button"
                title="Open meeting"
                @click="$emit('select', featured)"
              >{{ featured.title }}</button>
            </div>
            <div
              v-if="attendees.length || ariChip"
              class="head-right"
            >
              <div v-if="attendees.length" class="avatars">
                <template v-for="(p, i) in attendees.slice(0, 3)" :key="i">
                  <img
                    v-if="p.avatarUrl"
                    class="avatar"
                    :src="p.avatarUrl"
                    :alt="p.name || p.email || ''"
                    :title="p.name || p.email || ''"
                  />
                  <span
                    v-else
                    class="avatar"
                    :style="{ background: avatarColor(i) }"
                    :title="p.name || p.email || ''"
                  >{{ initials(p.name || p.email) }}</span>
                </template>
                <span v-if="attendees.length > 3" class="avatar avatar--more">+{{ attendees.length - 3 }}</span>
              </div>
              <AriWillJoinTag v-if="ariChip" :joined="ariChip === 'joined'" />
            </div>
          </div>
          <div class="head-actions">
            <button class="action-btn" type="button" @click="$emit('start', featured)">
              Start Meeting Early
            </button>
          </div>
        </header>

        <!-- Later upcoming meetings, name on the left, time on the right. -->
        <button
          v-for="m in visibleRest"
          :key="m.id"
          class="meeting-row"
          type="button"
          @click="$emit('select', m)"
        >
          <span class="row-title">{{ m.title }}</span>
          <span class="row-sub">{{ rowSub(m) }}</span>
        </button>
        <div v-if="moreCount > 0" class="meeting-row meeting-row--more">
          {{ moreCount }} more…
        </div>
      </div>

      <!-- Compact preview of the next day's meetings, beneath today's card. -->
      <template v-if="nextDayPreview">
        <div class="next-day-head">{{ nextDayPreview.label }}</div>
        <div class="card card--compact">
          <button
            v-for="m in visibleNextDay"
            :key="m.id"
            class="meeting-row"
            type="button"
            @click="$emit('select', m)"
          >
            <span class="row-title">{{ m.title }}</span>
            <span class="row-sub">{{ rowSub(m) }}</span>
          </button>
          <div v-if="nextDayMore > 0" class="meeting-row meeting-row--more">
            {{ nextDayMore }} more…
          </div>
        </div>
      </template>
    </template>

    <div v-else class="up-next-empty">
      <p>No upcoming meetings.</p>
    </div>
  </div>
</template>

<script setup lang="ts">
import { computed, ref, watch } from 'vue';
import AriWillJoinTag from './AriWillJoinTag.vue';
import {
  getActiveBackend,
  type MeetingListItem,
  type MeetingParticipantInfo,
} from '../composables/useBackend';
import { ariJoinChip } from '../composables/meetingStatus';
import {
  groupTodaysMeetings,
  nextDaySection,
  todayLabel,
  upcomingRelLabel,
  fmtClock,
} from '../composables/groupMeetingsByDate';
import oatsLogo from '../assets/oats-light.svg';

const props = defineProps<{
  meetings: MeetingListItem[];
  now: Date;
  /** Ariso organization name; brands the heading. Empty/absent in Local mode. */
  orgName?: string;
  /** Ariso organization logo as a `data:image/...` URL; shown above the heading. */
  orgLogo?: string;
}>();

defineEmits<{
  (e: 'select', meeting: MeetingListItem): void;
  (e: 'start', meeting: MeetingListItem): void;
  (e: 'record'): void;
}>();

// How many later meetings to list before collapsing into "N more…".
const MAX_VISIBLE_REST = 4;

// Avatar palette shared with MeetingDetailView so a person keeps the same
// colour across the app.
const AVATAR_COLORS = ['#6c63c0', '#0ea5e9', '#f59e0b', '#ec4899', '#22c55e', '#64748b'];
function avatarColor(i: number): string {
  return AVATAR_COLORS[i % AVATAR_COLORS.length];
}
function initials(name?: string): string {
  if (!name) return '?';
  return name.split(/\s+/).filter(Boolean).map((n) => n[0]).join('').toUpperCase().slice(0, 2) || '?';
}

// "Tuesday June 9 1:42PM" — weekday, month, day, and the current clock with no
// space before AM/PM, matching the Figma heading.
const dateTime = computed(() => {
  const d = props.now;
  const weekday = d.toLocaleDateString(undefined, { weekday: 'long' });
  const month = d.toLocaleDateString(undefined, { month: 'long' });
  const time = d.toLocaleTimeString(undefined, { hour: 'numeric', minute: '2-digit' }).replace(/\s+/g, '');
  return `${weekday} ${month} ${d.getDate()} ${time}`;
});

// Today's still-to-come meetings, matching the sidebar's "today / upcoming"
// split: future meetings and ones in progress, ordered earliest-first.
const todaysUpcoming = computed<MeetingListItem[]>(() => {
  const section = groupTodaysMeetings(props.meetings, props.now).find((s) => s.key === 'upcoming');
  return section?.items ?? [];
});

// The next calendar day that has meetings. Shown either as the main card (when
// today is already done) or as a compact preview beneath today's card.
const nextDay = computed(() => nextDaySection(props.meetings, props.now));
const showingNextDay = computed(() => todaysUpcoming.value.length === 0 && nextDay.value !== null);

// The meetings the main card pages through: today's upcoming, else the next day's.
const upcoming = computed<MeetingListItem[]>(() =>
  todaysUpcoming.value.length ? todaysUpcoming.value : (nextDay.value?.items ?? [])
);

// Date heading for whichever day the main card is showing.
const dayLabel = computed(() =>
  showingNextDay.value ? nextDay.value!.label : todayLabel(props.now)
);

// Next day's meetings as a compact preview below today's card — only when today
// has its own meetings (otherwise the next day already fills the main card).
const nextDayPreview = computed(() =>
  showingNextDay.value ? null : nextDay.value
);
const visibleNextDay = computed(() => nextDayPreview.value?.items.slice(0, MAX_VISIBLE_REST) ?? []);
const nextDayMore = computed(
  () => (nextDayPreview.value?.items.length ?? 0) - visibleNextDay.value.length
);

// Which upcoming meeting is featured in the header; the chevrons page through
// them. Clamp on read so a shrinking list (a meeting starting) never points
// past the end.
const featuredIndex = ref(0);
const safeIndex = computed(() =>
  upcoming.value.length === 0 ? 0 : Math.min(featuredIndex.value, upcoming.value.length - 1)
);
const featured = computed<MeetingListItem | null>(() => upcoming.value[safeIndex.value] ?? null);
const featuredRel = computed(() =>
  featured.value ? upcomingRelLabel(featured.value, props.now).replace(/^in /, '') : ''
);

// Ari's chip for the featured meeting: the scheduled promise until Ari is in
// the meeting, then "Ari has joined", then nothing once the meeting is over.
const ariChip = computed(() =>
  featured.value
    ? ariJoinChip(
        {
          autoJoinScheduled: featured.value.autoJoinScheduled,
          status: featured.value.arisoStatus,
          startAt: featured.value.timestamp,
          endAt: featured.value.endTimestamp,
        },
        props.now
      )
    : null
);

// Everything after the featured meeting fills the list, capped with a "N more…"
// tail so the card never runs away.
const rest = computed(() => upcoming.value.slice(safeIndex.value + 1));
const visibleRest = computed(() => rest.value.slice(0, MAX_VISIBLE_REST));
const moreCount = computed(() => rest.value.length - visibleRest.value.length);

// Attendees aren't on the list item — only on the meeting detail — so fetch the
// featured meeting's detail to surface them. Guarded against races as the
// chevrons page between meetings.
const attendees = ref<MeetingParticipantInfo[]>([]);
let attendeesReq = 0;
watch(
  () => featured.value?.id ?? null,
  async (id) => {
    attendees.value = [];
    const meeting = featured.value;
    if (!id || !meeting) return;
    const my = ++attendeesReq;
    try {
      const backend = await getActiveBackend();
      const detail = await backend.getMeetingDetail(meeting);
      if (my === attendeesReq) attendees.value = detail.participants ?? [];
    } catch (e) {
      if (my === attendeesReq) attendees.value = [];
      console.warn('Up Next: failed to load attendees', e);
    }
  },
  { immediate: true }
);

// Reset paging when the card switches between today and the next day, so the
// chevrons don't start mid-list against a freshly-swapped set of meetings.
watch(
  () => (showingNextDay.value ? nextDay.value?.key ?? null : 'today'),
  () => { featuredIndex.value = 0; }
);

function step(delta: number): void {
  const next = safeIndex.value + delta;
  if (next < 0 || next > upcoming.value.length - 1) return;
  featuredIndex.value = next;
}

// "4:00 PM • 45min" — duration from the explicit field (local recordings) or
// derived from the start/end span (scheduled meetings); omitted when unknown.
function fmtDuration(m: MeetingListItem): string {
  let mins: number | null = null;
  if (m.durationSeconds != null) {
    mins = Math.max(1, Math.round(m.durationSeconds / 60));
  } else if (m.endTimestamp) {
    const span = new Date(m.endTimestamp).getTime() - new Date(m.timestamp).getTime();
    if (!Number.isNaN(span) && span > 0) mins = Math.max(1, Math.round(span / 60_000));
  }
  if (mins == null) return '';
  const hours = Math.floor(mins / 60);
  const rem = mins % 60;
  if (hours && rem) return `${hours}hr ${rem}min`;
  if (hours) return `${hours}hr`;
  return `${mins}min`;
}

function rowSub(m: MeetingListItem): string {
  const dur = fmtDuration(m);
  return dur ? `${fmtClock(m.timestamp)} • ${dur}` : fmtClock(m.timestamp);
}
</script>

<style scoped>
.up-next {
  width: 100%;
  max-width: 560px;
  margin: 0 auto;
  align-self: flex-start;
  max-height: 100%;
  overflow-y: auto;
  display: flex;
  flex-direction: column;
  min-height: 0;
}

/* Display-face date/time heading, centered across the detail area. The top
   padding drops it onto the same line as the sidebar's start-recording button
   (the sidebar has 12px more top padding than the detail area). */
.greeting {
  font-family: var(--font-display);
  font-size: clamp(34px, 3.6vw, 48px);
  font-weight: 400;
  line-height: 1.05;
  color: var(--text);
  text-align: center;
  padding: 14px 16px 8px;
  flex-shrink: 0;
}
/* Org logo centered above the heading, in the heading's top spot. Logos come
   in any aspect ratio; fit them inside the square. */
.org-logo {
  align-self: center;
  width: 56px;
  height: 56px;
  margin-top: 14px;
  object-fit: contain;
  border-radius: 12px;
  flex-shrink: 0;
}
.greeting--below-logo {
  padding-top: 10px;
}
/* With an org, the date/time drops to its own smaller line underneath. */
.greeting--org {
  padding-bottom: 4px;
  overflow-wrap: anywhere;
}
.greeting-time {
  font-size: 15px;
  line-height: 1.3;
  color: var(--text-secondary);
  text-align: center;
  padding: 0 16px 10px;
  flex-shrink: 0;
}

/* Prompt sitting between the date heading and the Up Next card: oats mark on
   the left, a chat bubble, and the record CTA tucked under it. */
.prompt {
  display: flex;
  align-items: flex-start;
  padding: 6px 2px 26px;
  flex-shrink: 0;
}
/* The oats mark overlaps the bubble: its center sits on the bubble's top-left
   corner. The negative right margin and the body's top offset are both half the
   mark's size (26px), and the body's offset is measured from the mark's top. */
.prompt-logo {
  position: relative;
  z-index: 2;
  width: 52px;
  height: 52px;
  flex-shrink: 0;
  margin-top: -10px;
  margin-right: -26px;
}
.prompt-body {
  flex: 1;
  min-width: 0;
  display: flex;
  flex-direction: column;
  margin-top: 16px; /* -10px (mark's top) + 26px (half the mark) */
}
.prompt-bubble {
  background: var(--bg-subtle);
  border-radius: 8px 20px 20px 20px;
  /* Extra left padding so the text clears the mark's overlapping corner. */
  padding: 14px 20px 14px 38px;
  font-size: 15px;
  line-height: 1.4;
  color: var(--text);
}

/* Primary split CTA — dark "New Meeting" label + record-dot segment,
   overlapping the bubble's bottom-right corner. */
.new-meeting-btn {
  align-self: flex-end;
  position: relative;
  z-index: 1;
  margin-top: -16px;
  display: inline-flex;
  align-items: stretch;
  padding: 0;
  border: none;
  border-radius: 12px;
  background: var(--accent);
  box-shadow: var(--shadow-cta);
  overflow: hidden;
  cursor: pointer;
  font-family: inherit;
  transition: transform 0.1s, box-shadow 0.1s;
}
.new-meeting-btn:hover { box-shadow: var(--shadow-cta-hover); transform: translate(1px, 1px); }
.new-meeting-label {
  display: flex;
  align-items: center;
  padding: 8px 12px 8px 16px;
  font-size: 14px;
  font-weight: 600;
  color: var(--accent-contrast);
  white-space: nowrap;
}
.new-meeting-icon {
  display: flex;
  align-items: center;
  justify-content: center;
  padding: 8px;
  border-left: 1px solid var(--on-accent-divider);
}
.new-meeting-icon svg { width: 16px; height: 16px; display: block; }

/* "Up Next • …" label row with the prev/next chevrons. */
.up-next-head {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 12px;
  padding: 0 2px 10px;
  flex-shrink: 0;
}
.up-next-head-main {
  display: flex;
  flex-direction: column;
  gap: 2px;
  min-width: 0;
}
.up-next-label {
  font-size: 14px;
  font-weight: 600;
  color: var(--text-secondary);
}
.up-next-day {
  font-size: 12px;
  font-weight: 600;
  letter-spacing: 0.04em;
  color: var(--text-dim);
}
.up-next-nav {
  display: flex;
  align-items: center;
  gap: 2px;
}
.nav-chevron {
  display: flex;
  align-items: center;
  justify-content: center;
  width: 22px;
  height: 22px;
  padding: 0;
  border: none;
  border-radius: 6px;
  background: transparent;
  color: var(--icon-chevron);
  cursor: pointer;
  transition: background 0.12s, color 0.12s;
}
.nav-chevron:hover:not(:disabled) { background: var(--bg-subtle); color: var(--text); }
.nav-chevron:disabled { opacity: 0.35; cursor: default; }
.nav-chevron svg { width: 15px; height: 15px; fill: none; stroke: currentColor; stroke-width: 1.6; stroke-linecap: round; stroke-linejoin: round; }

/* The card itself. */
.card {
  background: var(--bg-surface);
  border: 1px solid var(--border-alt);
  border-radius: 16px;
  display: flex;
  flex-direction: column;
  flex-shrink: 0;
}

/* Compact preview card for the next day: just rows, with a little breathing
   room so the first/last rows sit clear of the rounded corners. */
.card--compact {
  padding: 6px 0;
  overflow: hidden;
}

/* Date heading above the next day's compact preview. */
.next-day-head {
  font-size: 12px;
  font-weight: 600;
  letter-spacing: 0.04em;
  color: var(--text-dim);
  padding: 0 2px 8px;
  margin-top: 18px;
  flex-shrink: 0;
}

.card-head {
  display: flex;
  flex-direction: column;
  gap: 16px;
  padding: 24px;
  border-bottom: 1px solid var(--border-alt);
}
.head-top {
  display: flex;
  align-items: flex-start;
  justify-content: space-between;
  gap: 12px;
}
.head-titles {
  display: flex;
  flex-direction: column;
  gap: 4px;
  min-width: 0;
}
.head-time {
  font-size: 14px;
  color: var(--text-secondary);
}
.head-title {
  align-self: flex-start;
  max-width: 100%;
  padding: 0;
  border: none;
  background: transparent;
  font-family: inherit;
  font-size: 20px;
  font-weight: 600;
  color: var(--text);
  text-align: left;
  text-decoration: underline;
  text-underline-offset: 2px;
  cursor: pointer;
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
}
.head-title:hover { color: var(--text-emphasis); }

/* Overlapping attendee avatars, mirroring MeetingDetailView. */
.head-right { display: flex; flex-direction: column; align-items: flex-end; gap: 4px; }
.avatars {
  display: flex;
  align-items: center;
  flex-shrink: 0;
}
.avatar {
  width: 23px;
  height: 23px;
  border-radius: 50%;
  display: flex;
  align-items: center;
  justify-content: center;
  color: var(--accent-contrast);
  font-size: 9px;
  font-weight: 600;
  border: 2px solid var(--bg-surface);
  margin-left: -5px;
  object-fit: cover;
  overflow: hidden;
  box-sizing: border-box;
}
.avatar:first-child { margin-left: 0; }
.avatar--more {
  width: 24px;
  height: 24px;
  background: var(--bg-subtle);
  border: 1px solid var(--border-strong);
  color: var(--text-secondary);
  font-size: 10px;
  font-weight: 400;
}

.head-actions {
  display: flex;
  align-items: center;
  gap: 8px;
}
.action-btn {
  display: inline-flex;
  align-items: center;
  padding: 8px 12px;
  border: 1px solid var(--border-strong);
  border-radius: 12px;
  background: var(--bg-surface);
  box-shadow: var(--shadow-card-strong);
  font-family: inherit;
  font-size: 14px;
  font-weight: 600;
  color: var(--text-strong);
  cursor: pointer;
  transition: transform 0.1s, box-shadow 0.1s;
}
.action-btn:hover { box-shadow: var(--shadow-card-strong-hover); transform: translate(1px, 1px); }

/* Later upcoming meetings: title left, time right. */
.meeting-row {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 16px;
  width: 100%;
  padding: 12px 24px;
  border: none;
  background: transparent;
  font-family: inherit;
  text-align: left;
  cursor: pointer;
  transition: background 0.12s;
}
.meeting-row:hover { background: var(--row-hover); }
.row-title {
  font-size: 14px;
  color: var(--text);
  min-width: 0;
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
}
.row-sub {
  flex-shrink: 0;
  font-size: 14px;
  color: var(--text-secondary);
}
.meeting-row--more {
  justify-content: center;
  color: var(--text-secondary);
  cursor: default;
}
.meeting-row--more:hover { background: transparent; }

.up-next-empty {
  flex: 1;
  display: flex;
  align-items: center;
  justify-content: center;
  background: var(--bg-surface);
  border: 1px solid var(--border-alt);
  border-radius: 16px;
  color: var(--text-secondary);
  font-size: 14px;
}
/* Compact variant shown above the next day's card when today is already done. */
.up-next-empty--notice {
  flex: 0 0 auto;
  justify-content: flex-start;
  padding: 14px 16px;
  margin-bottom: 12px;
}

/* macOS theme */
/* Home pane in the opaque content column: a 22px bold date heading, compact
   prompt, and the Up Next list as filled cards with push buttons. */
:root[data-theme="macos"] .up-next {
  padding: 6px 18px 18px;
  box-sizing: border-box;
}

:root[data-theme="macos"] .greeting {
  font-size: 22px;
  font-weight: 700;
  line-height: 1.2;
  letter-spacing: -0.2px;
  text-align: left;
  padding: 4px 0 12px;
}

:root[data-theme="macos"] .greeting--org {
  padding-bottom: 2px;
}

:root[data-theme="macos"] .org-logo {
  align-self: flex-start;
  width: 40px;
  height: 40px;
  margin-top: 4px;
  border-radius: 8px;
}

:root[data-theme="macos"] .greeting-time {
  font-size: 13px;
  text-align: left;
  padding: 0 0 12px;
}

/* Prompt: smaller mark and bubble; the default button sits under the bubble
   instead of overlapping it. */
:root[data-theme="macos"] .prompt {
  padding: 4px 0 18px;
}

:root[data-theme="macos"] .prompt-logo {
  width: 36px;
  height: 36px;
  margin-top: -6px;
  margin-right: -18px;
}

:root[data-theme="macos"] .prompt-body {
  margin-top: 12px;
}

:root[data-theme="macos"] .prompt-bubble {
  padding: 10px 14px 10px 30px;
  border-radius: 6px 10px 10px 10px;
  font-size: 13px;
}

:root[data-theme="macos"] .new-meeting-btn,
:root[data-theme="macos"] .new-meeting-btn:hover {
  height: 22px;
  margin-top: 8px;
  border-radius: 6px;
  box-shadow: var(--shadow-btn);
  transform: none;
}

:root[data-theme="macos"] .new-meeting-label {
  padding: 0 8px 0 12px;
  font-size: 13px;
  font-weight: 400;
}

:root[data-theme="macos"] .new-meeting-icon {
  padding: 0 6px;
  border-left-width: 0.5px;
}

:root[data-theme="macos"] .new-meeting-icon svg {
  width: 12px;
  height: 12px;
}

/* "Up Next" header and the next day's heading. */
:root[data-theme="macos"] .up-next-head {
  padding: 0 0 8px;
}

:root[data-theme="macos"] .up-next-label {
  font-size: 13px;
  color: var(--text);
}

:root[data-theme="macos"] .up-next-day,
:root[data-theme="macos"] .next-day-head {
  font-size: 11px;
  font-weight: 600;
  letter-spacing: normal;
  color: var(--text-secondary);
}

:root[data-theme="macos"] .next-day-head {
  padding: 0 0 6px;
}

:root[data-theme="macos"] .nav-chevron,
:root[data-theme="macos"] .nav-chevron:hover:not(:disabled) {
  background: transparent;
  color: var(--icon-chevron);
}

:root[data-theme="macos"] .nav-chevron:active:not(:disabled) {
  background: var(--bg-active);
}

/* Cards: filled, borderless, 10px radius. */
:root[data-theme="macos"] .card,
:root[data-theme="macos"] .up-next-empty {
  border: none;
  border-radius: 10px;
  background: var(--bg-subtle);
}

:root[data-theme="macos"] .card--compact {
  padding: 4px 0;
}

:root[data-theme="macos"] .card-head {
  gap: 10px;
  padding: 12px;
  border-bottom-width: 0.5px;
}

:root[data-theme="macos"] .head-time {
  font-size: 11px;
}

:root[data-theme="macos"] .head-title,
:root[data-theme="macos"] .head-title:hover {
  font-size: 13px;
  font-weight: 600;
  color: var(--text);
  text-decoration: none;
}

/* Avatar rings match the card they sit on: --bg-subtle is a translucent tint over
   the content column, so approximate its opaque composite (a solid ring is needed
   to separate overlapping avatars). */
:root[data-theme="macos"] .avatar {
  border-color: color-mix(in srgb, var(--bg-content) 93%, var(--text));
}

/* Start Meeting Early: a push button. */
:root[data-theme="macos"] .action-btn,
:root[data-theme="macos"] .action-btn:hover {
  height: 22px;
  padding: 0 12px;
  border: none;
  border-radius: 6px;
  background: var(--bg-control);
  box-shadow: 0 0 0 0.5px var(--border-strong), var(--shadow-btn);
  color: var(--text);
  font-size: 13px;
  font-weight: 400;
  transform: none;
}

:root[data-theme="macos"] .meeting-row,
:root[data-theme="macos"] .meeting-row:hover {
  padding: 6px 12px;
  background: transparent;
}

:root[data-theme="macos"] .row-title {
  font-size: 13px;
}

:root[data-theme="macos"] .row-sub,
:root[data-theme="macos"] .meeting-row--more {
  font-size: 11px;
}

:root[data-theme="macos"] .up-next-empty {
  font-size: 13px;
}

:root[data-theme="macos"] .up-next-empty--notice {
  padding: 10px 12px;
}

/* Meeting names are content people copy. */
:root[data-theme="macos"] .head-title,
:root[data-theme="macos"] .row-title {
  -webkit-user-select: text;
  user-select: text;
}
</style>
