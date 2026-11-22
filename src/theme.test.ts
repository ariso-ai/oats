// @vitest-environment jsdom
import { describe, it, expect, vi, beforeEach } from 'vitest';

const storeGet = vi.fn();
const storeSet = vi.fn(() => Promise.resolve());
const onKeyChange = vi.fn();
const load = vi.hoisted(() => vi.fn());

vi.mock('@tauri-apps/plugin-store', () => ({ load: (...a: unknown[]) => load(...a) }));
vi.mock('@tauri-apps/api/core', () => ({ invoke: vi.fn() }));
const getCurrentWebviewWindow = vi.hoisted(() => vi.fn());
vi.mock('@tauri-apps/api/webviewWindow', () => ({ getCurrentWebviewWindow }));
vi.mock('@tauri-apps/plugin-dialog', () => ({ open: vi.fn(), save: vi.fn() }));

import { parseTheme, initTheme, applyTheme } from './theme';
import { setThemeSetting } from './tauri';

beforeEach(() => {
  vi.clearAllMocks();
  delete document.documentElement.dataset.theme;
  onKeyChange.mockResolvedValue(() => {});
  load.mockResolvedValue({ get: storeGet, set: storeSet, onKeyChange });
});

describe('parseTheme', () => {
  it('accepts known themes', () => {
    expect(parseTheme('classic')).toBe('classic');
    expect(parseTheme('default')).toBe('default');
  });
  it('falls back to default for anything else', () => {
    for (const v of [undefined, 'dark', 42, null]) expect(parseTheme(v)).toBe('default');
  });
});

describe('initTheme', () => {
  it('applies the persisted theme', async () => {
    storeGet.mockResolvedValue('classic');
    await initTheme();
    expect(document.documentElement.dataset.theme).toBe('classic');
  });

  it('falls back to default when the store fails to load', async () => {
    load.mockRejectedValue(new Error('boom'));
    vi.spyOn(console, 'warn').mockImplementation(() => {});
    const unlisten = await initTheme();
    expect(document.documentElement.dataset.theme).toBe('default');
    expect(() => unlisten()).not.toThrow();
  });

  it('keeps the applied theme when the subscription fails', async () => {
    storeGet.mockResolvedValue('classic');
    onKeyChange.mockRejectedValue(new Error('nope'));
    const warn = vi.spyOn(console, 'warn').mockImplementation(() => {});
    const unlisten = await initTheme();
    expect(document.documentElement.dataset.theme).toBe('classic');
    expect(() => unlisten()).not.toThrow();
    expect(warn).toHaveBeenCalled();
    warn.mockRestore();
  });

  it('does not block boot when the store hangs, and applies the theme once it resolves', async () => {
    vi.useFakeTimers();
    try {
      let release!: (v: unknown) => void;
      load.mockReturnValue(new Promise((r) => (release = r)));
      const p = initTheme();
      await vi.advanceTimersByTimeAsync(300);
      await p;
      expect(document.documentElement.dataset.theme).toBe('default');
      storeGet.mockResolvedValue('classic');
      release({ get: storeGet, set: storeSet, onKeyChange });
      await vi.advanceTimersByTimeAsync(0);
      expect(document.documentElement.dataset.theme).toBe('classic');
      expect(onKeyChange).toHaveBeenCalled();
    } finally {
      vi.useRealTimers();
    }
  });

  it('follows live changes and sanitizes bogus values', async () => {
    storeGet.mockResolvedValue('default');
    await initTheme();
    expect(onKeyChange).toHaveBeenCalledWith('theme', expect.any(Function));
    const cb = onKeyChange.mock.calls[0][1] as (v: unknown) => void;
    cb('classic');
    expect(document.documentElement.dataset.theme).toBe('classic');
    cb('bogus');
    expect(document.documentElement.dataset.theme).toBe('default');
  });
});

describe('native background sync', () => {
  const setBackgroundColor = vi.fn(() => Promise.resolve());
  const flush = () => new Promise((r) => setTimeout(r, 0));

  it('sets the classic background on the settings window', async () => {
    getCurrentWebviewWindow.mockReturnValue({ label: 'settings', setBackgroundColor });
    applyTheme('classic');
    await flush();
    expect(setBackgroundColor).toHaveBeenCalledWith([242, 242, 242, 255]);
  });

  it('sets the default background on the settings window', async () => {
    getCurrentWebviewWindow.mockReturnValue({ label: 'settings', setBackgroundColor });
    applyTheme('default');
    await flush();
    expect(setBackgroundColor).toHaveBeenCalledWith([247, 246, 244, 255]);
  });

  it('leaves other windows alone', async () => {
    getCurrentWebviewWindow.mockReturnValue({ label: 'library', setBackgroundColor });
    applyTheme('classic');
    await flush();
    expect(setBackgroundColor).not.toHaveBeenCalled();
  });

  it('swallows errors', async () => {
    const warn = vi.spyOn(console, 'warn').mockImplementation(() => {});
    getCurrentWebviewWindow.mockReturnValue({
      label: 'settings',
      setBackgroundColor: vi.fn(() => Promise.reject(new Error('denied'))),
    });
    applyTheme('classic');
    await flush();
    expect(document.documentElement.dataset.theme).toBe('classic');
    warn.mockRestore();
  });
});

describe('setThemeSetting', () => {
  it('persists the theme key', async () => {
    await setThemeSetting('classic');
    expect(storeSet).toHaveBeenCalledWith('theme', 'classic');
  });
});
