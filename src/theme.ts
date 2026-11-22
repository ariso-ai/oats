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

/** How long boot waits for the settings store before mounting with 'default'. */
const BOOT_TIMEOUT_MS = 300;

/** Applies the persisted theme and live-follows changes made from any window.
 *  Never blocks boot for longer than BOOT_TIMEOUT_MS: on timeout it applies
 *  'default', and applies the real theme (and subscribes) if the read lands later.
 *  Resolves to an unlisten function. */
export async function initTheme(): Promise<() => void> {
  let unlisten: () => void = () => {};
  let disposed = false;

  const work = (async () => {
    try {
      applyTheme(await getThemeSetting());
    } catch (e) {
      console.warn('theme: failed to read setting', e);
      applyTheme('default');
      return;
    }
    try {
      const store = await load('settings.json', { autoSave: true });
      const off = await store.onKeyChange('theme', (v) => applyTheme(parseTheme(v)));
      if (disposed) off();
      else unlisten = off;
    } catch (e) {
      console.warn('theme: failed to subscribe to changes', e);
    }
  })();

  let timer: ReturnType<typeof setTimeout> | undefined;
  const timeout = new Promise<void>((resolve) => {
    timer = setTimeout(() => {
      applyTheme('default');
      resolve();
    }, BOOT_TIMEOUT_MS);
  });
  await Promise.race([work, timeout]);
  clearTimeout(timer);

  return () => {
    disposed = true;
    unlisten();
  };
}
