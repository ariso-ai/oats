import { getCurrentWindow } from '@tauri-apps/api/window';
import { load } from '@tauri-apps/plugin-store';
import { parseTheme, type Theme } from './themeSetting';
import { getThemeSetting } from './tauri';

export { parseTheme, type Theme };

type Rgba = [number, number, number, number];

/** Native window backgrounds, matching `--bg-window` (and Rust `settings_background`).
 *  The macOS theme follows the system appearance. */
const NATIVE_BACKGROUND: { default: Rgba; macosLight: Rgba; macosDark: Rgba } = {
  default: [247, 246, 244, 255],
  macosLight: [236, 236, 236, 255],
  macosDark: [30, 30, 30, 255],
};

const DARK_QUERY = '(prefers-color-scheme: dark)';

function darkQuery(): MediaQueryList | undefined {
  return typeof window.matchMedia === 'function' ? window.matchMedia(DARK_QUERY) : undefined;
}

function nativeBackground(t: Theme): Rgba {
  if (t === 'default') return NATIVE_BACKGROUND.default;
  return darkQuery()?.matches ? NATIVE_BACKGROUND.macosDark : NATIVE_BACKGROUND.macosLight;
}

/** Keeps the Settings window's native background (visible on resize/overscroll)
 *  in step with the theme. Only the settings window holds the capability. */
export async function syncNativeBackground(t: Theme): Promise<void> {
  try {
    const win = getCurrentWindow();
    if (win.label !== 'settings') return;
    await win.setBackgroundColor(nativeBackground(t));
  } catch (e) {
    console.warn('theme: failed to sync native background', e);
  }
}

/** WebKit (WKWebView) fails to invalidate some rules, notably sibling
 *  combinators like `.toggle-input:checked + .toggle-track`, when a custom
 *  property changes at runtime. Hide/reflow/restore forces a full style
 *  recalc; it is synchronous within one task, so nothing paints in between. */
function forceStyleRecalc(): void {
  const root = document.documentElement;
  const prior = root.style.display;
  root.style.display = 'none';
  void root.offsetHeight;
  root.style.display = prior;
}

export function applyTheme(t: Theme): void {
  const root = document.documentElement;
  if (root.dataset.theme !== t) {
    root.dataset.theme = t;
    forceStyleRecalc();
  }
  void syncNativeBackground(t);
}

/** Windows whose answer window is timed by Rust from the moment it opens them:
 *  holding their mount for the theme would shorten the user's time to answer. */
const TIMED_PROMPT_ROUTES = ['/meeting-prompt', '/silence-prompt'];

/** Whether boot should await `initTheme` before mounting the window at `hash`.
 *  Timed prompts mount at once and take the theme as soon as it is read. */
export function bootWaitsForTheme(hash: string): boolean {
  const path = hash.replace(/^#/, '').split('?')[0];
  return !TIMED_PROMPT_ROUTES.includes(path);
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
  let current: Theme = 'default';
  const apply = (t: Theme) => {
    current = t;
    applyTheme(t);
  };

  // The macOS tokens and native background track light/dark, so re-sync when it
  // flips. The Default theme ignores the system appearance.
  const mq = darkQuery();
  const onAppearanceChange = () => {
    if (current === 'default') return;
    forceStyleRecalc();
    void syncNativeBackground(current);
  };
  mq?.addEventListener('change', onAppearanceChange);

  // `settled`: a theme from the store (a read or a live change) has been applied,
  // so the boot timeout must not override it. `changed`: a live change has
  // arrived, so any read still in flight is stale and must not override it.
  let settled = false;
  let changed = false;
  const applyRead = async () => {
    const t = await getThemeSetting();
    if (!changed) apply(t);
    settled = true;
  };

  // The read and the subscription run in parallel so a hung subscription
  // never delays the persisted theme.
  const read = (async () => {
    try {
      await applyRead();
    } catch (e) {
      console.warn('theme: failed to read setting', e);
      if (!changed) apply('default');
      settled = true;
    }
  })();

  const subscribe = (async () => {
    try {
      const store = await load('settings.json', { autoSave: true });
      const off = await store.onKeyChange('theme', (v) => {
        changed = true;
        settled = true;
        apply(parseTheme(v));
      });
      if (disposed) {
        off();
        return;
      }
      unlisten = off;
    } catch (e) {
      console.warn('theme: failed to subscribe to changes', e);
      return;
    }
    // A write that landed after the first read but before the listener was
    // registered fired no event we saw: read once more now that we listen.
    // This also recovers from a failed first read.
    await read;
    if (changed || disposed) return;
    try {
      await applyRead();
    } catch (e) {
      console.warn('theme: failed to re-read setting', e);
    }
  })();
  const work = Promise.all([read, subscribe]);

  let timer: ReturnType<typeof setTimeout> | undefined;
  const timeout = new Promise<void>((resolve) => {
    timer = setTimeout(() => {
      if (!settled) apply('default');
      resolve();
    }, BOOT_TIMEOUT_MS);
  });
  await Promise.race([work, timeout]);
  clearTimeout(timer);

  return () => {
    disposed = true;
    mq?.removeEventListener('change', onAppearanceChange);
    unlisten();
  };
}
