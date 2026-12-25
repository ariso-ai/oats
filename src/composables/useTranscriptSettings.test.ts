import { beforeEach, describe, expect, it, vi } from 'vitest';

const stores: Record<string, Map<string, unknown>> = {};
const listeners: Record<string, (v: unknown) => void> = {};
vi.mock('@tauri-apps/plugin-store', () => ({
  load: (path: string) => {
    const data = (stores[path] ??= new Map());
    return Promise.resolve({
      get: async (k: string) => data.get(k),
      set: async (k: string, v: unknown) => void data.set(k, v),
      delete: async (k: string) => data.delete(k),
      onKeyChange: async (k: string, cb: (v: unknown) => void) => {
        listeners[k] = cb;
        return () => {};
      },
    });
  },
}));

import * as settings from './useTranscriptSettings';

beforeEach(() => Object.values(stores).forEach((s) => s.clear()));

describe('useTranscriptSettings', () => {
  it('has Live on and Translation off until changed', async () => {
    expect(await settings.isLiveTranscriptEnabled()).toBe(true);
    expect(await settings.isTranslationEnabled()).toBe(false);
    await settings.setLiveTranscriptEnabled(false);
    await settings.setTranslationEnabled(true);
    expect(await settings.isLiveTranscriptEnabled()).toBe(false);
    expect(await settings.isTranslationEnabled()).toBe(true);
  });

  it('reports a change made in another window', async () => {
    const changed = vi.fn();
    await settings.onTranslationEnabledChange(changed);
    listeners.transcriptTranslationEnabled(true);
    listeners.transcriptTranslationEnabled(undefined);
    expect(changed.mock.calls).toEqual([[true], [false]]);
  });

  it('remembers a language per meeting, outside settings.json', async () => {
    await settings.setMeetingLanguage('a', 'es');
    expect(await settings.getMeetingLanguage('a')).toBe('es');
    expect(await settings.getMeetingLanguage('b')).toBe('');
    expect(stores['settings.json']?.has('a') ?? false).toBe(false);
    await settings.setMeetingLanguage('a', '');
    expect(stores['transcript-languages.json'].has('a')).toBe(false);
  });
});
