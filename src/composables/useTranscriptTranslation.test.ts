import { flushPromises } from '@vue/test-utils';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { effectScope, ref, type EffectScope } from 'vue';

const m = vi.hoisted(() => ({
  languages: vi.fn(),
  translate: vi.fn(),
  enabled: vi.fn(),
  getLanguage: vi.fn(),
  setLanguage: vi.fn(),
  change: { cb: (_: boolean) => {} },
}));
vi.mock('../tauri', () => ({
  local: { translationLanguages: m.languages, translateTranscript: m.translate },
}));
vi.mock('./useTranscriptSettings', () => ({
  isTranslationEnabled: m.enabled,
  getMeetingLanguage: m.getLanguage,
  setMeetingLanguage: m.setLanguage,
  onTranslationEnabledChange: async (cb: (on: boolean) => void) => {
    m.change.cb = cb;
    return () => {};
  },
}));

import { useTranscriptTranslation } from './useTranscriptTranslation';

const id = ref<string | null>('a');
const lines = ref<string[]>([]);
const visible = ref(true);
let scope: EffectScope;

async function setup() {
  scope = effectScope();
  const t = scope.run(() =>
    useTranscriptTranslation({
      id: () => id.value,
      lines: () => lines.value,
      visible: () => visible.value,
    })
  )!;
  await flushPromises();
  return t;
}
const sent = () => m.translate.mock.calls.map((c) => c[1]);

beforeEach(() => {
  vi.resetAllMocks();
  id.value = 'a';
  lines.value = ['one', 'two'];
  visible.value = true;
  m.enabled.mockResolvedValue(true);
  m.languages.mockResolvedValue(['es', 'fr', 'zh-Hans']);
  m.getLanguage.mockResolvedValue('');
  m.setLanguage.mockResolvedValue(undefined);
  m.translate.mockImplementation(async (target: string, texts: string[]) => ({
    texts: texts.map((x) => `${target}:${x}`),
    needsDownload: [],
  }));
});
afterEach(() => scope.stop());

describe('useTranscriptTranslation', () => {
  it('offers nothing while switched off, and follows the setting', async () => {
    m.enabled.mockResolvedValue(false);
    const t = await setup();
    expect(t.available.value).toBe(false);
    expect(m.languages).not.toHaveBeenCalled();
    m.change.cb(true);
    await flushPromises();
    expect(t.available.value).toBe(true);
    expect(t.languages.value.map((l) => l.name)).toEqual(['French', 'Simplified Chinese', 'Spanish']);
  });

  it('offers nothing where there is no language to translate into', async () => {
    m.languages.mockResolvedValue([]);
    expect((await setup()).available.value).toBe(false);
  });

  it('translates once a language is picked, and remembers it', async () => {
    const t = await setup();
    expect(m.translate).not.toHaveBeenCalled();
    t.select('es');
    await flushPromises();
    expect(m.setLanguage).toHaveBeenCalledWith('a', 'es');
    expect(t.textFor('two')).toBe('es:two');
    t.select('');
    await flushPromises();
    expect(t.textFor('two')).toBeNull();
    expect(m.translate).toHaveBeenCalledTimes(1);
  });

  it('restores the language of each meeting', async () => {
    m.getLanguage.mockImplementation(async (x: string) => (x === 'a' ? 'es' : ''));
    const t = await setup();
    expect(t.textFor('one')).toBe('es:one');
    id.value = 'b';
    await flushPromises();
    expect(t.language.value).toBe('');
    id.value = 'a';
    await flushPromises();
    expect(t.language.value).toBe('es');
  });

  it('keeps Off when it is picked while the saved language is still loading', async () => {
    let resolve = (_: string) => {};
    m.getLanguage.mockReturnValue(new Promise<string>((r) => (resolve = r)));
    const t = await setup();
    t.select('fr');
    t.select('');
    resolve('es');
    await flushPromises();
    expect(t.language.value).toBe('');
    expect(m.translate).not.toHaveBeenCalledWith('es', expect.anything(), expect.anything());
  });

  it('sends only lines it has not translated yet', async () => {
    m.getLanguage.mockResolvedValue('es');
    await setup();
    lines.value = ['one', 'two', 'three', ' '];
    await flushPromises();
    expect(sent()).toEqual([['one', 'two'], ['three']]);
  });

  it('splits a long transcript into small batches, one at a time', async () => {
    m.getLanguage.mockResolvedValue('es');
    lines.value = [...Array.from({ length: 9 }, (_, i) => `l${i}`), 'x'.repeat(5000), 'end'];
    await setup();
    expect(sent().map((b) => b.length)).toEqual([8, 1, 1, 1]);
  });

  it('waits until the transcript is on screen', async () => {
    visible.value = false;
    m.getLanguage.mockResolvedValue('es');
    await setup();
    expect(m.translate).not.toHaveBeenCalled();
    visible.value = true;
    await flushPromises();
    expect(m.translate).toHaveBeenCalledTimes(1);
  });

  it('drops a reply for a meeting that is no longer open', async () => {
    m.getLanguage.mockImplementation(async (x: string) => (x === 'a' ? 'es' : ''));
    let reply = (_: unknown) => {};
    m.translate.mockReturnValueOnce(new Promise((r) => { reply = r; }));
    const t = await setup();
    id.value = 'b';
    await flushPromises();
    reply({ texts: ['A', 'B'], needsDownload: ['en'] });
    await flushPromises();
    expect(t.needsDownload.value).toEqual([]);
    t.select('es');
    await flushPromises();
    expect(t.textFor('one')).toBe('es:one');
  });

  it('moves on to a language picked during a request, even if that request fails', async () => {
    const err = vi.spyOn(console, 'error').mockImplementation(() => {});
    let reject = (_: unknown) => {};
    m.translate.mockReturnValueOnce(new Promise((_, r) => { reject = r; }));
    const t = await setup();
    t.select('es');
    t.select('fr');
    reject(new Error('x'));
    await flushPromises();
    expect(t.textFor('one')).toBe('fr:one');
    expect(t.failed.value).toBe(false);
    err.mockRestore();
  });

  it('says what to download, and translates after Try again', async () => {
    m.translate.mockResolvedValueOnce({ texts: [null, null], needsDownload: ['en'] });
    const t = await setup();
    t.select('es');
    await flushPromises();
    expect(t.needsDownload.value).toEqual(['English']);
    expect(m.translate).toHaveBeenCalledTimes(1);
    t.retry();
    await flushPromises();
    expect(t.needsDownload.value).toEqual([]);
    expect(t.textFor('one')).toBe('es:one');
  });

  it('stops after a failure until Try again', async () => {
    const err = vi.spyOn(console, 'error').mockImplementation(() => {});
    m.translate.mockRejectedValueOnce(new Error('x'));
    const t = await setup();
    t.select('es');
    await flushPromises();
    expect(t.failed.value).toBe(true);
    expect(t.busy.value).toBe(false);
    expect(m.translate).toHaveBeenCalledTimes(1);
    t.retry();
    await flushPromises();
    expect(t.failed.value).toBe(false);
    expect(t.textFor('one')).toBe('es:one');
    err.mockRestore();
  });
});
