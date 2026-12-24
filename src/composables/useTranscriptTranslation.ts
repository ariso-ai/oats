import { computed, onScopeDispose, ref, shallowRef, triggerRef, watch, type ComputedRef, type Ref } from 'vue';
import type { UnlistenFn } from '@tauri-apps/api/event';
import { local } from '../tauri';
import {
  getMeetingLanguage,
  isTranslationEnabled,
  onTranslationEnabledChange,
  setMeetingLanguage,
} from './useTranscriptSettings';

// Small batches, so a long transcript fills in as it goes.
const BATCH_LINES = 8;
const BATCH_CHARS = 1500;
const CONTEXT_CHARS = 2000;

const names = new Intl.DisplayNames(['en'], { type: 'language' });
export function languageName(id: string): string {
  return names.of(id) ?? id;
}

export interface TranscriptTranslation {
  /** Translation is switched on and this computer can do it. */
  available: ComputedRef<boolean>;
  languages: ComputedRef<{ id: string; name: string }[]>;
  /** The meeting's target language; '' when it isn't translated. */
  language: Ref<string>;
  busy: Ref<boolean>;
  failed: Ref<boolean>;
  /** Names of languages the user has to install first. */
  needsDownload: ComputedRef<string[]>;
  select: (language: string) => void;
  retry: () => void;
  /** The translation of a line, once there is one. */
  textFor: (line: string) => string | null;
}

/**
 * Translates the lines of the local meeting `source.id` names, for display
 * only. Results are kept in memory by text, so lines that move or are re-read
 * from disk aren't translated twice.
 */
export function useTranscriptTranslation(source: {
  id: () => string | null;
  lines: () => string[];
  /** Whether the transcript is on screen; nothing is translated otherwise. */
  visible: () => boolean;
}): TranscriptTranslation {
  const enabled = ref(false);
  const targets = ref<string[]>([]);
  const language = ref('');
  const busy = ref(false);
  const failed = ref(false);
  const missing = ref<string[]>([]);
  // Null: looked at, and there is nothing to show for it.
  const done = shallowRef(new Map<string, string | null>());
  // Keys sent during the current run. Cleared when a run starts, on retry, and
  // when the meeting changes, so a reply discarded for another meeting doesn't
  // leave its lines skipped.
  const tried = new Set<string>();
  // Counts picks, Off included, so a saved-language read can tell it is stale.
  let picks = 0;

  const available = computed(() => enabled.value && targets.value.length > 0);
  const languages = computed(() =>
    targets.value
      .map((id) => ({ id, name: languageName(id) }))
      .sort((a, b) => a.name.localeCompare(b.name))
  );
  const needsDownload = computed(() => missing.value.map(languageName));

  const key = (target: string, line: string) => `${target}\n${line}`;

  function nextBatch(target: string): string[] {
    const batch: string[] = [];
    let chars = 0;
    for (const line of new Set(source.lines())) {
      const k = key(target, line);
      if (!line.trim() || done.value.has(k) || tried.has(k)) continue;
      if (batch.length && (batch.length === BATCH_LINES || chars + line.length > BATCH_CHARS)) break;
      batch.push(line);
      chars += line.length;
    }
    return batch;
  }

  // One request at a time. Every round looks at the current meeting, language,
  // and lines again, so changes made meanwhile need no cancelling.
  async function run(): Promise<void> {
    if (busy.value) return;
    busy.value = true;
    tried.clear();
    try {
      for (;;) {
        const target = language.value;
        if (!target || !available.value || !source.visible()) break;
        const batch = nextBatch(target);
        if (!batch.length) break;
        batch.forEach((line) => tried.add(key(target, line)));
        const meeting = source.id();
        const isCurrent = () => source.id() === meeting && language.value === target;
        try {
          const context = source.lines().join('\n').slice(0, CONTEXT_CHARS);
          const reply = await local.translateTranscript(target, batch, context);
          if (source.id() !== meeting) continue;
          batch.forEach((line, i) => {
            const text = reply.texts[i];
            // A line waiting on a download has to be tried again later.
            if (text !== null || !reply.needsDownload.length) done.value.set(key(target, line), text);
          });
          triggerRef(done);
          if (isCurrent()) {
            failed.value = false;
            missing.value = [...new Set([...missing.value, ...reply.needsDownload])];
          }
        } catch (e) {
          console.error('Failed to translate the transcript', e);
          if (!isCurrent()) continue;
          failed.value = true;
          break;
        }
      }
    } finally {
      busy.value = false;
    }
  }

  function retry(): void {
    tried.clear();
    failed.value = false;
    missing.value = [];
    void run();
  }

  function select(next: string): void {
    const id = source.id();
    picks += 1;
    language.value = next;
    retry();
    if (!id) return;
    setMeetingLanguage(id, next).catch((e) =>
      console.error('Failed to remember the transcript language', e)
    );
  }

  watch(
    [source.id, available],
    async ([id, on], [previousId]) => {
      if (id !== previousId) {
        language.value = '';
        tried.clear();
        failed.value = false;
        missing.value = [];
        done.value = new Map();
      }
      if (!id || !on || language.value) return;
      const picked = picks;
      try {
        const saved = await getMeetingLanguage(id);
        // Not if the meeting changed, or a language (Off included) was picked, meanwhile.
        if (source.id() !== id || language.value || picks !== picked) return;
        if (targets.value.includes(saved)) language.value = saved;
      } catch (e) {
        console.error('Failed to read the transcript language', e);
      }
    },
    { immediate: true }
  );
  watch([source.lines, source.visible, language, available], () => void run());

  let disposed = false;
  let unlisten: UnlistenFn | null = null;
  async function apply(on: boolean): Promise<void> {
    enabled.value = on;
    if (!on || targets.value.length) return;
    targets.value = await local.translationLanguages();
  }
  void (async () => {
    try {
      const off = await onTranslationEnabledChange((on) => {
        apply(on).catch((e) => console.error('Failed to list translation languages', e));
      });
      if (disposed) return off();
      unlisten = off;
      await apply(await isTranslationEnabled());
    } catch (e) {
      console.error('Failed to set up transcript translation', e);
    }
  })();
  onScopeDispose(() => {
    disposed = true;
    language.value = ''; // ends a run in progress
    unlisten?.();
  });

  return {
    available,
    languages,
    language,
    busy,
    failed,
    needsDownload,
    select,
    retry,
    // Kept in memory while translation is off, so switching it back on is instant.
    textFor: (line) => (available.value ? (done.value.get(key(language.value, line)) ?? null) : null),
  };
}
