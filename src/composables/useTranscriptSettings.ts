import { load } from '@tauri-apps/plugin-store';
import type { UnlistenFn } from '@tauri-apps/api/event';

// The Transcript section of Settings (Local backend only).

const SETTINGS_PATH = 'settings.json';
const LIVE_KEY = 'liveTranscriptEnabled';
const TRANSLATION_KEY = 'transcriptTranslationEnabled';
// One entry per meeting, so it is kept apart from the app's settings.
const LANGUAGES_PATH = 'transcript-languages.json';

const settings = () => load(SETTINGS_PATH, { autoSave: true, defaults: {} });
const meetingLanguages = () => load(LANGUAGES_PATH, { autoSave: true, defaults: {} });

/** Whether to draft the transcript while recording (defaults to true). Read
 *  when a recording starts, so a change applies from the next one. */
export async function isLiveTranscriptEnabled(): Promise<boolean> {
  return (await (await settings()).get<boolean>(LIVE_KEY)) !== false;
}

export async function setLiveTranscriptEnabled(enabled: boolean): Promise<void> {
  await (await settings()).set(LIVE_KEY, enabled);
}

/** Whether meetings offer to translate their transcript (defaults to false). */
export async function isTranslationEnabled(): Promise<boolean> {
  return (await (await settings()).get<boolean>(TRANSLATION_KEY)) === true;
}

export async function setTranslationEnabled(enabled: boolean): Promise<void> {
  await (await settings()).set(TRANSLATION_KEY, enabled);
}

/** Follows the setting when another window changes it. */
export async function onTranslationEnabledChange(
  callback: (enabled: boolean) => void
): Promise<UnlistenFn> {
  return (await settings()).onKeyChange<boolean>(TRANSLATION_KEY, (v) => callback(v === true));
}

/** The language a meeting's transcript is translated into, or '' for none. */
export async function getMeetingLanguage(id: string): Promise<string> {
  return (await (await meetingLanguages()).get<string>(id)) ?? '';
}

export async function setMeetingLanguage(id: string, language: string): Promise<void> {
  const store = await meetingLanguages();
  if (language) await store.set(id, language);
  else await store.delete(id);
}
