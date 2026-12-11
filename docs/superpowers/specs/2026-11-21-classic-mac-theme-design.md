# Classic Mac theme — design

Date: 2026-11-21
Status: approved approach (option 1); awaiting doc approval

## Intent

Add an **Appearance** setting that switches the whole app between **Default** (today's
look, unchanged) and **Classic Mac**: a Mac OS 8/9 *Platinum* flavor rendered in the
language of current macOS. The user explicitly chose the "modern with a Platinum feel"
direction (mockup C) over a literal OS 8/9 recreation or a heavier Platinum hybrid.

## What Classic Mac looks like

Today's macOS layout and structure — grouped white cards, current spacing, rounded corners,
SF system font, switch toggles — with Platinum's palette and finish:

- **Background:** cool neutral gray (≈ `#f2f2f2` window, `#e3e3e3`–`#f4f4f4` chrome)
  instead of the warm off-white `#f7f6f4`.
- **Surfaces:** white cards with a light gray hairline border (≈ `#d6d6d6`), 10px radius.
- **Accent:** Platinum lavender/periwinkle ≈ `#6666cc` (border/hover ≈ `#5555bb`) wherever
  the default theme uses near-black `#1c1c1c` as an *accent*: toggles on, primary buttons,
  selection, focus rings, active list rows.
- **Chrome:** a subtle top-to-bottom gray gradient (≈ `#f4f4f4 → #e3e3e3`) on each window's
  **in-page** header/title area. *(Builder-check call:)* no window title-bar style changes —
  Settings keeps `TitleBarStyle::Transparent`, so its native title strip is a solid color
  (the Classic background gray under Classic); Overlay windows (Update, Library) get the
  gradient where the page already draws under the traffic lights. The sketch below is
  illustrative, not a requirement to repaint native chrome; dropdown triggers and buttons get a light bevel feel (1px
  border + faint gradient), not OS 8 chunky bevels.
- **Type:** `-apple-system, system-ui` (SF Pro) replaces Polymath. Instrument Serif display
  heading on Up Next → SF Pro too (or the builder's judgment if it looks wrong — keep
  hierarchy).
- **Semantic colors** (danger red, success green, recording/live yellow) keep their meaning;
  they may be retuned slightly to sit well on gray but must stay recognizable.

Reference mockup: `.superpowers/brainstorm/*/content/platinum-direction.html`, card C.

```
┌───────────────────────────────┐ ← light gray title gradient
│ ○ ○ ○      Oats Settings      │
├───────────────────────────────┤
│ ┌───────────────────────────┐ │ ← white cards on cool gray
│ │ Backend     [Ariso Cloud⌄]│ │
│ └───────────────────────────┘ │
│  Recording                    │
│ ┌───────────────────────────┐ │
│ │ Microphone         (●━━)  │ │ ← lavender when on
│ │ Auto-record        (━━○)  │ │
│ └───────────────────────────┘ │
│              [Sign Out][Done] │ ← lavender default button
└───────────────────────────────┘
```

## Goals

- One setting, two themes; every webview window follows it.
- **Default is pixel-identical to today.** This is a refactor for the default theme.
- Changing the setting re-themes all open windows live, no restart.
- New windows open in the right theme with no flash of the other one.
- Future UI work gets both themes for free by using the shared tokens.

## Non-goals

- Dark mode (the token layer makes it cheap later; not now).
- Re-theming the **native recorder pill** (`src-tauri/src/recorder_pill/`, drawn in
  AppKit/Direct2D) or the **tray icons**. They are dark/monochrome and fit both themes.
- Re-theming the in-app **recording strip** (`RecorderStrip.vue`: `#0d0d0d` strip,
  `#1e1e1e`/`#2a2a2a` controls, yellow live bars). User decision: it stays dark in both
  themes as the pill's in-window twin. Its colors stay literal (or theme-independent
  tokens) and are allowlisted in any "no raw hex" check. Note the `#1c1c1c` literal is
  *not* one blanket accent: split it into accent vs. dark-surface vs. primary-text uses.
  The prompt windows' dark primary buttons are accent uses and do go lavender.
- A literal OS 8/9 recreation (Chicago/Charcoal fonts, pinstripes, square windows).
- Exposing the setting in onboarding.
- Windows-specific styling; the theme is the same CSS on Windows.

## Anti-goals

- Any visible change to the Default theme.
- A Classic theme that drifts: a view that half-follows it (some hardcoded color left
  behind that clashes) counts as a bug.
- Duplicated per-view override stylesheets (approach 2, rejected).

## Constraints (from the codebase)

- Styling lives in each view's scoped `<style>` block: ~840 hardcoded hex colors and ~65
  `rgba()` values across `src/views/*.vue`; no CSS variables today except a few local ones
  (`--danger`, layout vars). `src/assets/main.css` imports Tailwind and declares fonts.
- Settings persist in the Tauri store `settings.json` via small getter/setter helpers in
  `src/tauri.ts` (e.g. `getBackendSetting` / `setBackendSetting`).
- All webview windows share the `default` capability, which already grants `core:default`
  (events) and `store:default` (incl. key-change listening). **No capability changes.**
- Only the Settings window sets a native background color
  (`SETTINGS_BACKGROUND = Color(247, 246, 244)` in `src-tauri/src/window_style.rs`).
- Every window boots through `src/main.ts` + hash router; that is the single place to apply
  the theme before mount.

## Approaches considered

1. **Shared CSS tokens + `data-theme` switch — chosen.** Extract colors/fonts into
   semantic CSS custom properties in `main.css`; default values equal today's colors;
   `:root[data-theme="classic"]` overrides them. Big but mechanical; stays correct as the
   UI evolves; enables dark mode later.
2. Separate `classic.css` overriding each view's selectors. Fast start, zero default risk,
   but fights Vue scoped-style hashing and must be updated in lockstep with every UI change.
   Rejected (drift).
3. Rewrite views on Tailwind's theme utilities. Idiomatic but restyles every view's markup;
   far more churn than needed. Rejected.

## Design

### Setting

- Store key `theme` in `settings.json`, values `'default' | 'classic'`. Unknown/missing →
  `'default'` (parse defensively like `parseNotesModel`).
- `getThemeSetting()` / `setThemeSetting()` in `src/tauri.ts`, same style as the backend
  setting. Webview-owned write (no Rust command needed — nothing in Rust reads it except
  the optional native background, see below).
- Settings UI: new **Appearance** section (placement: near the top, after the Backend card
  — builder's call), one row "Theme" with a Default / Classic Mac picker matching the
  existing Backend select pattern or a segmented control.

### Applying the theme

- A small module (e.g. `src/theme.ts` or `src/composables/useTheme.ts`) that:
  - reads the setting and sets `document.documentElement.dataset.theme`;
  - subscribes to changes (store `onKeyChange('theme')`, or a Tauri event emitted by the
    setter — builder's call, prefer the store listener since it needs no new event name)
    and updates the attribute live in every window.
- Call it in `src/main.ts` **before** `app.mount` (await the read) so the first paint is in
  the right theme. Test environments without Tauri must fall back to default silently.

### Token layer

- Define semantic tokens in `main.css` under `:root` — e.g. `--bg`, `--bg-chrome`,
  `--surface`, `--surface-hover`, `--border`, `--border-strong`, `--text`, `--text-muted`,
  `--text-faint`, `--accent`, `--accent-hover`, `--accent-contrast`, `--focus-ring`,
  `--danger`, `--success`, `--warning`, `--font-ui`, `--font-display`, plus shadow/radius
  tokens where the classic look needs them. Exact names/granularity: builder's call; keep
  the set small (target ~20–35) by mapping near-duplicate grays onto one token **only
  where the default value stays identical** — otherwise add a token or keep the literal.
- Replace literals in every `src/views/*.vue` scoped style with `var(--token)`. Default
  values must reproduce today's exact colors.
- Literals that are genuinely theme-independent (e.g. pill/brand yellow, avatar palette in
  `avatarStyle.ts`, waveform bar colors) may stay literal — note why in a comment if
  non-obvious.
- `:root[data-theme="classic"] { … }` supplies the Platinum values above, including the
  title/header gradient as a token (e.g. `--chrome-gradient`).

### Native window background

- Settings' native background (`window_style.rs`) is visible before/around the webview.
  Under Classic it should match the classic background. Options for the builder: pass the
  theme to the window builder (read `settings.json` via the store plugin in Rust) or set
  the background from JS after load (`getCurrentWebviewWindow().setBackgroundColor`, which
  may need a capability permission — if so, follow `oats-security` and scope it to the
  windows that need it). Pick the least-permission path that avoids a visible flash; if a
  brief flash only on first open is unavoidable, note it.

## Testing

- Unit tests (Vitest) for the setting parse/get/set and the apply/subscribe module
  (attribute set on boot, updated on change, defaults on bad value / no Tauri).
- SettingsView test: Appearance control renders, persists the choice.
- Default-theme regression: a check that no `src/views/*.vue` style block contains raw hex
  colors outside an allowlist would keep Classic from drifting (builder's call whether to
  add as a test or a lint script).
- Manual: drive the app via the `oats-debugging` MCP, screenshot each window in both
  themes; compare Default screenshots against pre-change screenshots of `main`.

## Left to the builder

- Exact token names and the Classic palette values beyond those listed.
- Settings control style (dropdown vs segmented).
- Sync mechanism (store listener vs event).
- Native-background mechanism.
- Ordering of the view-by-view migration (suggest: Settings first to validate tokens, then
  Library/MeetingDetail, then small views and prompts).

## Deviations from the design

- The Update window has no header strip, so its whole-window fill uses `--bg-window`.
  Only Library's transparent title strip uses `--bg-titlebar` (a gradient in Classic).
- `--bg-chrome` (named in the Token layer above) was dropped as unused.
