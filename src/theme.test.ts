// @vitest-environment jsdom
import { describe, it, expect, vi, beforeEach, afterEach } from 'vitest';

const storeGet = vi.fn();
const storeSet = vi.fn(() => Promise.resolve());
const onKeyChange = vi.fn();
const load = vi.hoisted(() => vi.fn());

vi.mock('@tauri-apps/plugin-store', () => ({ load: (...a: unknown[]) => load(...a) }));
vi.mock('@tauri-apps/api/core', () => ({ invoke: vi.fn() }));
const getCurrentWindow = vi.hoisted(() => vi.fn());
vi.mock('@tauri-apps/api/window', () => ({ getCurrentWindow }));
vi.mock('@tauri-apps/plugin-dialog', () => ({ open: vi.fn(), save: vi.fn() }));

import { parseTheme, initTheme, applyTheme, bootWaitsForTheme } from './theme';
import { setThemeSetting } from './tauri';
// @ts-expect-error -- no @types/node
import { readFileSync } from 'node:fs';

beforeEach(() => {
  vi.clearAllMocks();
  delete document.documentElement.dataset.theme;
  onKeyChange.mockResolvedValue(() => {});
  load.mockResolvedValue({ get: storeGet, set: storeSet, onKeyChange });
});

describe('parseTheme', () => {
  it('accepts known themes', () => {
    expect(parseTheme('macos')).toBe('macos');
    expect(parseTheme('default')).toBe('default');
  });
  it('maps the legacy classic value to macos', () => {
    expect(parseTheme('classic')).toBe('macos');
  });
  it('falls back to default for anything else', () => {
    for (const v of [undefined, 'dark', 'Classic', 42, null]) expect(parseTheme(v)).toBe('default');
  });
});

describe('bootWaitsForTheme', () => {
  // Rust's countdown starts when it opens these windows, so a theme wait before
  // mount would eat into the user's time to answer.
  it('does not hold the timed prompts', () => {
    expect(bootWaitsForTheme('#/meeting-prompt?seconds=10')).toBe(false);
    expect(bootWaitsForTheme('#/silence-prompt?seconds=60')).toBe(false);
  });
  it('holds every other window', () => {
    expect(bootWaitsForTheme('#/settings')).toBe(true);
    expect(bootWaitsForTheme('#/library?material=sidebar')).toBe(true);
    expect(bootWaitsForTheme('#/meeting-picker')).toBe(true);
    expect(bootWaitsForTheme('')).toBe(true);
  });
});

describe('initTheme', () => {
  it('applies the persisted theme', async () => {
    storeGet.mockResolvedValue('macos');
    await initTheme();
    expect(document.documentElement.dataset.theme).toBe('macos');
  });

  it('falls back to default when the store fails to load', async () => {
    load.mockRejectedValue(new Error('boom'));
    vi.spyOn(console, 'warn').mockImplementation(() => {});
    const unlisten = await initTheme();
    expect(document.documentElement.dataset.theme).toBe('default');
    expect(() => unlisten()).not.toThrow();
  });

  it('keeps the applied theme when the subscription fails', async () => {
    storeGet.mockResolvedValue('macos');
    onKeyChange.mockRejectedValue(new Error('nope'));
    const warn = vi.spyOn(console, 'warn').mockImplementation(() => {});
    const unlisten = await initTheme();
    expect(document.documentElement.dataset.theme).toBe('macos');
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
      storeGet.mockResolvedValue('macos');
      release({ get: storeGet, set: storeSet, onKeyChange });
      await vi.advanceTimersByTimeAsync(0);
      expect(document.documentElement.dataset.theme).toBe('macos');
      expect(onKeyChange).toHaveBeenCalled();
    } finally {
      vi.useRealTimers();
    }
  });

  it('keeps the persisted theme when the read is fast but the subscription never settles', async () => {
    vi.useFakeTimers();
    try {
      const setBackgroundColor = vi.fn(() => Promise.resolve());
      getCurrentWindow.mockReturnValue({ label: 'settings', setBackgroundColor });
      storeGet.mockResolvedValue('macos');
      // First load() serves the read; the second (subscription) never settles.
      load
        .mockResolvedValueOnce({ get: storeGet, set: storeSet, onKeyChange })
        .mockReturnValueOnce(new Promise(() => {}));
      const p = initTheme();
      await vi.advanceTimersByTimeAsync(300);
      await p;
      expect(document.documentElement.dataset.theme).toBe('macos');
      expect(setBackgroundColor).not.toHaveBeenCalledWith([247, 246, 244, 255]);
    } finally {
      vi.useRealTimers();
    }
  });

  it('still subscribes to live changes when the initial read fails', async () => {
    storeGet.mockResolvedValue('default');
    storeGet.mockRejectedValueOnce(new Error('read failed'));
    vi.spyOn(console, 'warn').mockImplementation(() => {});
    await initTheme();
    expect(document.documentElement.dataset.theme).toBe('default');
    expect(onKeyChange).toHaveBeenCalledWith('theme', expect.any(Function));
    const cb = onKeyChange.mock.calls[0][1] as (v: unknown) => void;
    cb('macos');
    expect(document.documentElement.dataset.theme).toBe('macos');
  });

  it('a change that arrives while the initial read is pending wins over the stale read', async () => {
    let resolveRead!: (v: unknown) => void;
    storeGet.mockReturnValueOnce(new Promise((r) => (resolveRead = r)));
    const p = initTheme();
    await new Promise((r) => setTimeout(r, 0));
    expect(onKeyChange).toHaveBeenCalledWith('theme', expect.any(Function));
    const cb = onKeyChange.mock.calls[0][1] as (v: unknown) => void;
    cb('macos');
    resolveRead('default');
    await p;
    await new Promise((r) => setTimeout(r, 0));
    expect(document.documentElement.dataset.theme).toBe('macos');
  });

  it('re-reads once listening, so a write between the read and the subscription is not lost', async () => {
    storeGet.mockResolvedValueOnce('default').mockResolvedValueOnce('macos');
    await initTheme();
    expect(document.documentElement.dataset.theme).toBe('macos');
  });

  it('follows live changes and sanitizes bogus values', async () => {
    storeGet.mockResolvedValue('default');
    await initTheme();
    expect(onKeyChange).toHaveBeenCalledWith('theme', expect.any(Function));
    const cb = onKeyChange.mock.calls[0][1] as (v: unknown) => void;
    cb('macos');
    expect(document.documentElement.dataset.theme).toBe('macos');
    cb('bogus');
    expect(document.documentElement.dataset.theme).toBe('default');
  });
});

const flush = () => new Promise((r) => setTimeout(r, 0));

// jsdom has no matchMedia; tests that mock it put the original (undefined) back.
const originalMatchMedia = window.matchMedia;
afterEach(() => {
  window.matchMedia = originalMatchMedia;
});

const mockMedia = (dark: boolean) => {
  const listeners = new Set<() => void>();
  const mq = {
    matches: dark,
    addEventListener: vi.fn((_: string, cb: () => void) => listeners.add(cb)),
    removeEventListener: vi.fn((_: string, cb: () => void) => listeners.delete(cb)),
  };
  window.matchMedia = vi.fn(() => mq) as unknown as typeof window.matchMedia;
  return { mq, fire: () => listeners.forEach((cb) => cb()) };
};

describe('native background sync', () => {
  const setBackgroundColor = vi.fn(() => Promise.resolve());

  it('sets the light macos background on the settings window', async () => {
    getCurrentWindow.mockReturnValue({ label: 'settings', setBackgroundColor });
    mockMedia(false);
    applyTheme('macos');
    await flush();
    expect(setBackgroundColor).toHaveBeenCalledWith([236, 236, 236, 255]);
  });

  it('sets the dark macos background on the settings window', async () => {
    getCurrentWindow.mockReturnValue({ label: 'settings', setBackgroundColor });
    mockMedia(true);
    applyTheme('macos');
    await flush();
    expect(setBackgroundColor).toHaveBeenCalledWith([30, 30, 30, 255]);
  });

  it('re-syncs the macos background when the system appearance changes, until unlistened', async () => {
    getCurrentWindow.mockReturnValue({ label: 'settings', setBackgroundColor });
    const media = mockMedia(false);
    storeGet.mockResolvedValue('macos');
    const unlisten = await initTheme();
    await flush();
    setBackgroundColor.mockClear();
    media.mq.matches = true;
    media.fire();
    await flush();
    expect(setBackgroundColor).toHaveBeenCalledWith([30, 30, 30, 255]);
    unlisten();
    setBackgroundColor.mockClear();
    media.fire();
    await flush();
    expect(setBackgroundColor).not.toHaveBeenCalled();
  });

  it('sets the default background on the settings window', async () => {
    getCurrentWindow.mockReturnValue({ label: 'settings', setBackgroundColor });
    applyTheme('default');
    await flush();
    expect(setBackgroundColor).toHaveBeenCalledWith([247, 246, 244, 255]);
  });

  it('leaves other windows alone', async () => {
    getCurrentWindow.mockReturnValue({ label: 'library', setBackgroundColor });
    applyTheme('macos');
    await flush();
    expect(setBackgroundColor).not.toHaveBeenCalled();
  });

  it('swallows errors', async () => {
    const warn = vi.spyOn(console, 'warn').mockImplementation(() => {});
    getCurrentWindow.mockReturnValue({
      label: 'settings',
      setBackgroundColor: vi.fn(() => Promise.reject(new Error('denied'))),
    });
    applyTheme('macos');
    await flush();
    expect(document.documentElement.dataset.theme).toBe('macos');
    warn.mockRestore();
  });
});

describe('applyTheme style recalc', () => {
  let reads: string[];
  beforeEach(() => {
    reads = [];
    getCurrentWindow.mockReturnValue({ label: 'library', setBackgroundColor: vi.fn() });
    document.documentElement.style.display = '';
    Object.defineProperty(document.documentElement, 'offsetHeight', {
      configurable: true,
      get: () => {
        reads.push(document.documentElement.style.display);
        return 0;
      },
    });
  });
  afterEach(() => {
    delete (document.documentElement as unknown as Record<string, unknown>).offsetHeight;
    document.documentElement.style.display = '';
  });

  it('forces a reflow while hidden when the theme changes', () => {
    applyTheme('macos');
    expect(reads).toEqual(['none']);
    expect(document.documentElement.style.display).toBe('');
  });

  it('does not reflow when the theme is unchanged', () => {
    applyTheme('macos');
    reads.length = 0;
    applyTheme('macos');
    expect(reads).toEqual([]);
  });

  it('restores a prior inline display value', () => {
    document.documentElement.style.display = 'block';
    applyTheme('macos');
    expect(reads).toEqual(['none']);
    expect(document.documentElement.style.display).toBe('block');
  });
});

describe('system appearance change', () => {
  let reads: string[];
  const setBackgroundColor = vi.fn(() => Promise.resolve());
  beforeEach(() => {
    reads = [];
    getCurrentWindow.mockReturnValue({ label: 'settings', setBackgroundColor });
    Object.defineProperty(document.documentElement, 'offsetHeight', {
      configurable: true,
      get: () => {
        reads.push(document.documentElement.style.display);
        return 0;
      },
    });
  });
  afterEach(() => {
    delete (document.documentElement as unknown as Record<string, unknown>).offsetHeight;
    document.documentElement.style.display = '';
  });

  it('forces the style recalc under the macos theme (tokens flip with the appearance)', async () => {
    const media = mockMedia(false);
    storeGet.mockResolvedValue('macos');
    const unlisten = await initTheme();
    await flush();
    reads.length = 0;
    media.mq.matches = true;
    media.fire();
    expect(reads).toEqual(['none']);
    expect(document.documentElement.style.display).toBe('');
    unlisten();
  });

  it('does nothing under the default theme', async () => {
    const media = mockMedia(false);
    storeGet.mockResolvedValue('default');
    const unlisten = await initTheme();
    await flush();
    reads.length = 0;
    setBackgroundColor.mockClear();
    media.mq.matches = true;
    media.fire();
    await flush();
    expect(reads).toEqual([]);
    expect(setBackgroundColor).not.toHaveBeenCalled();
    unlisten();
  });
});

describe('matchMedia isolation', () => {
  it('a previous test that mocked matchMedia has been restored', () => {
    expect(window.matchMedia).toBe(originalMatchMedia);
  });
});

describe('setThemeSetting', () => {
  it('persists the theme key', async () => {
    await setThemeSetting('macos');
    expect(storeSet).toHaveBeenCalledWith('theme', 'macos');
  });
});

describe('settings capability', () => {
  it('grants the window (not webview) background permission', () => {
    const raw = (readFileSync as (path: string, enc: 'utf8') => string)(
      'src-tauri/capabilities/settings.json', // vitest runs from the repo root
      'utf8',
    );
    const perms: string[] = JSON.parse(raw).permissions;
    expect(perms).toContain('core:window:allow-set-background-color');
    expect(perms).not.toContain('core:webview:allow-set-webview-background-color');
  });
});
