import { getCurrentWindow } from '@tauri-apps/api/window';
import { load } from '@tauri-apps/plugin-store';
import { parseTheme, type Theme } from './themeSetting';
import { getThemeSetting } from './tauri';

export { parseTheme, type Theme };

/** Native window backgrounds, matching `--bg-window` (and Rust `settings_background`). */
const NATIVE_BACKGROUND: Record<Theme, [number, number, number, number]> = {
  default: [247, 246, 244, 255],
  classic: [242, 242, 242, 255],
};

/** Keeps the Settings window's native background (visible on resize/overscroll)
 *  in step with the theme. Only the settings window holds the capability. */
export async function syncNativeBackground(t: Theme): Promise<void> {
  try {
    const win = getCurrentWindow();
    if (win.label !== 'settings') return;
    await win.setBackgroundColor(NATIVE_BACKGROUND[t]);
  } catch (e) {
    console.warn('theme: failed to sync native background', e);
  }
}

export function applyTheme(t: Theme): void {
  const root = document.documentElement;
  if (root.dataset.theme !== t) {
    root.dataset.theme = t;
    // WebKit (WKWebView) fails to invalidate some rules, notably sibling
    // combinators like `.toggle-input:checked + .toggle-track`, when a custom
    // property changes at runtime. Hide/reflow/restore forces a full style
    // recalc; it is synchronous within one task, so nothing paints in between.
    const prior = root.style.display;
    root.style.display = 'none';
    void root.offsetHeight;
    root.style.display = prior;
  }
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

  let settled = false;
  const work = (async () => {
    try {
      applyTheme(await getThemeSetting());
      settled = true;
    } catch (e) {
      settled = true;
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
      if (!settled) applyTheme('default');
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
