// @vitest-environment jsdom
import { describe, it, expect, vi, beforeEach } from 'vitest';

const storeGet = vi.fn();
const storeSet = vi.fn(() => Promise.resolve());
const onKeyChange = vi.fn();
const load = vi.hoisted(() => vi.fn());

vi.mock('@tauri-apps/plugin-store', () => ({ load: (...a: unknown[]) => load(...a) }));
vi.mock('@tauri-apps/api/core', () => ({ invoke: vi.fn() }));
vi.mock('@tauri-apps/api/webviewWindow', () => ({ getCurrentWebviewWindow: vi.fn() }));
vi.mock('@tauri-apps/plugin-dialog', () => ({ open: vi.fn(), save: vi.fn() }));

import { parseTheme, initTheme } from './theme';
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
    const unlisten = await initTheme();
    expect(document.documentElement.dataset.theme).toBe('default');
    expect(() => unlisten()).not.toThrow();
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

describe('setThemeSetting', () => {
  it('persists the theme key', async () => {
    await setThemeSetting('classic');
    expect(storeSet).toHaveBeenCalledWith('theme', 'classic');
  });
});
