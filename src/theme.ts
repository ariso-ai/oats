import { load } from '@tauri-apps/plugin-store';
import { parseTheme, type Theme } from './themeSetting';
import { getThemeSetting } from './tauri';

export { parseTheme, type Theme };

/** Placeholder; a later task syncs the native window background with the theme. */
export async function syncNativeBackground(_t: Theme): Promise<void> {}

export function applyTheme(t: Theme): void {
  document.documentElement.dataset.theme = t;
  void syncNativeBackground(t);
}

/** Applies the persisted theme and live-follows changes made from any window.
 *  Resolves to an unlisten function; on any error falls back to 'default'. */
export async function initTheme(): Promise<() => void> {
  try {
    applyTheme(await getThemeSetting());
    const store = await load('settings.json', { autoSave: true });
    return await store.onKeyChange('theme', (v) => applyTheme(parseTheme(v)));
  } catch {
    applyTheme('default');
    return () => {};
  }
}
