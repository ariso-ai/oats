# macOS native theme — design (supersedes the Classic Mac palette)

Date: 2026-11-21
Status: approved by the user (2026-11-22)
Supersedes: the *look* of `2026-11-21-classic-mac-theme-design.md`. Its plumbing (setting,
live apply, token layer, drift guards, native Settings background) is built on `feat/theme`
and is reused as-is.

## Intent

The Classic Mac theme (Platinum palette over the web layout) "didn't feel like native macOS
UI, not like a Swift-built app". The user chose to drop the Platinum flavor: the second theme
should make oats look and behave like a current native SwiftUI/AppKit macOS app. They saw and
approved a mockup of Settings and Meetings in light and dark mode
(`docs/superpowers/specs/assets/2026-11-21-native-macos-mockup.html`).

## What "native" means here (from the approved mockup)

- **Type:** SF system font, 13px base; 11px secondary/captions; 11px semibold sidebar group
  titles; window/page titles via the native title bar (no big in-page "Settings" heading).
- **Density:** compact rows (~36px min height) in grouped, rounded (10px) containers with
  0.5px inset separators — System Settings "grouped form" style. Sentence-case 13px
  semibold section headers; no uppercase/letter-spaced labels.
- **Controls:** small switches (26×15, white knob), pop-up buttons (~20px tall, 5px radius,
  hairline border, up/down chevron), push buttons (22px tall, 6px radius, hairline + faint
  shadow), default/primary button filled with the accent and white text, segmented controls.
- **Color:** system accent color for selection, primary buttons, switches-on, focus rings;
  system gray neutrals; **follows system light/dark automatically**.
- **Window:** Meetings window gets a real translucent **sidebar material**
  (NSVisualEffectView sidebar) behind the left column; content area opaque. Selected sidebar
  row = accent-filled rounded rect with white text.
- **Behavior:** arrow cursor everywhere except text fields (no hand pointer); no hover
  background highlights on buttons/rows (native controls don't hover); UI chrome text is not
  selectable (content — transcripts, notes, summaries, inputs — stays selectable); no hard
  offset shadows; overlay scrollbars.

```
 ┌─────────────┬───────────────────────────────┐
 │ ● ● ●       │ Meetings        [＋ New Meeting]│  ← unified toolbar row
 │ ⌕ Search    │                               │
 │ Today       │ Saturday, November 21         │
 │▌Design sync▐│ ┌───────────────────────────┐ │
 │ 1:1 w/ Alex │ │ Ready for the next…  [Start]│ │
 │ Yesterday   │ └───────────────────────────┘ │
 │ Roadmap     │                               │
 └─────────────┴───────────────────────────────┘
   ↑ translucent sidebar material   ↑ opaque content
```

## Goals

- Rename the option to **"macOS"** (store value `macos`). Existing persisted `classic`
  values migrate to `macos` (parse both).
- Every webview window follows the macOS theme: Settings, Meetings/Library, meeting detail,
  popovers/dialogs, prompts (meeting-detected, silence, meeting picker), Update, Onboarding.
- Light/dark follow the system and switch live when the system appearance changes.
- Accent follows the system accent color when WebKit exposes it; otherwise macOS blue
  `#007aff` (light) / `#0a84ff` (dark).
- **Default stays pixel-identical** (unchanged requirement; the identity script and guards
  stay).

## Non-goals

- Dark mode for the Default theme.
- Replacing custom Vue components with native `<select>`/AppKit controls — restyle them to
  look native; keep behavior/keyboard handling.
- Re-theming the native recorder pill, tray icons, or `RecorderStrip` (unchanged decision).
- Liquid-glass toolbars / custom NSToolbar; a Settings-window sidebar.

## Anti-goals

- Anything that still reads as a web page in the macOS theme: hand cursor, hover tints,
  uppercase tracked headers, oversized controls, flat lavender/brand fills, hard shadows.
- A theme that half-follows (unchanged).
- Breaking text selection where users copy content (transcript, notes, summaries).

## Constraints

- Plumbing on `feat/theme`: `src/themeSetting.ts` (`Theme`, `parseTheme`), `src/theme.ts`
  (`applyTheme` with forced recalc, `initTheme` bounded boot, `syncNativeBackground` via
  window API), tokens in `src/assets/main.css` (`:root` / `:root[data-theme="classic"]`),
  guards in `src/themeTokens.test.ts`, Default-identity script.
- Views use scoped styles; structural overrides can target the theme with
  `:root[data-theme="macos"] .x { … }` inside each view's own `<style scoped>`.
- `tauri` already has `macos-private-api`; `macOSPrivateApi: true` in tauri.conf. Window
  effects (`tauri::window::Effect::Sidebar`) need a transparent window
  (`.transparent(true)`), which is a creation-time property. Library is created on demand
  (`open_library_window`, commands.rs ~2765, `TitleBarStyle::Overlay`); Settings is
  pre-created hidden at startup (Transparent title bar; native background synced from JS).

## Approaches considered (structure/size changes, since colors are already tokens)

1. **Per-view macOS override blocks + color tokens — chosen.** Colors keep flowing through
  the existing tokens (re-valued for macOS, with a dark variant). Structural differences
  (font sizes, paddings, heights, radii, cursor, hover, user-select, uppercase) live in a
  clearly marked `/* macOS theme */` section at the bottom of each view's scoped style using
  `:root[data-theme="macos"]`. Colocated with the component, so changes to a view
  are made next to its macOS variant; Default untouched by construction.
2. Size/spacing tokens for every dimension in every view. Keeps one rule per element, but a
  second ~1000-edit migration and a token set nobody can reason about. Rejected.
3. Separate macOS component variants (`SettingsView.macos.vue`). Total control, but every
  feature change doubles. Rejected.

Global behavior rules (cursor, hover suppression where tokenized, user-select, scrollbars,
base font) go once in `main.css` under `:root[data-theme="macos"]`.

## Design

### Setting
- `Theme = 'default' | 'macos'`; `parseTheme`: `'macos'` and legacy `'classic'` → `'macos'`;
  else `'default'`. Rust `settings_background` accepts both too. Settings picker label
  "macOS" (segmented control, as in the mockup).

### Color tokens
- Replace the `[data-theme="classic"]` block with `[data-theme="macos"]` (light values) plus
  `@media (prefers-color-scheme: dark) { :root[data-theme="macos"] { … } }` (dark values).
  Also `:root[data-theme="macos"] { color-scheme: light dark; }` so form controls and
  scrollbars follow.
- Default is a named theme too, not the implicit base: its tokens live in
  `:root[data-theme="default"]`, a sibling of the macOS block. The bare `:root` holds only
  the theme-independent `SHARED_TOKENS`. Both themes define the same themed-token set
  (enforced by `src/themeTokens.test.ts`), and `index.html` starts on
  `<html data-theme="default">` so the first paint has tokens before `initTheme` runs.
  View styles are unchanged: each view's plain rules are still the Default look, with a
  scoped `/* macOS theme */` section overriding them.
- Values: system grays (light: window `#ececec`, grouped `#ffffff`, separators
  `rgba(0,0,0,.08)`, text `#1d1d1f`, secondary `#86868b`; dark: window `#1e1e1e`, grouped
  `#2a2a2c`, separators `rgba(255,255,255,.08)`, text `#f5f5f7`, secondary `#98989d`) — exact
  per-token values left to the builder within these anchors; brand/lavender tokens map to
  the accent.
- `--accent`: try the system accent (`AccentColor` / `-apple-system-control-accent` — verify
  in the live WKWebView which keyword resolves and tracks System Settings → Appearance →
  Accent color); fall back to `#007aff` / `#0a84ff`.
- Semantic red/green/amber use Apple system colors (`#ff3b30`/`#ff453a`,
  `#34c759`/`#30d158`, `#ff9500`/`#ff9f0a`).

### Native window background & sidebar material
- `syncNativeBackground` / Rust `settings_background`: macOS theme → light `#ececec`, dark
  `#1e1e1e`; must also update when the system appearance flips (listen to
  `matchMedia('(prefers-color-scheme: dark)')`).
- Library window: under the macOS theme, create it `transparent(true)` with
  `Effect::Sidebar` (state followsWindowActiveState) applied; the page makes the sidebar
  column background transparent and keeps the content column opaque. Under Default, create it
  exactly as today. A theme switch while Library is open recreates or re-effects the window
  (builder's call: `set_effects` at runtime if transparency was set at creation; otherwise
  close+reopen Library on switch). If transparent windows cause a problem (e.g. resize
  artifacts, shadow loss), fall back to an opaque `--bg-sidebar` and report it.

### Structure per view (macOS overrides)
- **Settings:** hide the in-page "Settings" title; grouped form rows (36px, 13px, inset
  separators); sentence-case headers; small switches; Backend dropdown → pop-up button look;
  buttons → push buttons; theme picker → segmented control.
- **Meetings/Library:** sidebar (translucent, 11px group titles, accent selected row, 6px
  radius rows, compact meeting items), toolbar row with title + push/default buttons, nav
  tabs (Today/Meetings/Todos) → segmented control style; content uses 13px base, large date
  title 22px bold.
- **Meeting detail & popovers/dialogs:** 13px base, grouped sections, push buttons,
  popovers with 10px radius + system shadow, no hard shadows; transcript/notes stay selectable.
- **Prompts, picker, Update, Onboarding:** native alert/panel feel — 13px, push buttons with
  the accent default button, compact spacing.
- Global: arrow cursor (`cursor: default`) except `input, textarea, [contenteditable]`
  (text) and disabled states; buttons/rows have no hover background in macOS (set hover
  tokens equal to base, and override non-token hovers in view blocks); `user-select: none`
  on `body` in macOS with `user-select: text` restored on content regions (transcript,
  notes editor, summaries, action-item text, inputs).

## Testing
- Unit: `parseTheme` legacy migration; tokens test updated to the `macos` block and its dark
  block (every token overridden in light, dark block only overrides tokens that exist).
- Guard: no hard offset shadows in macOS light or dark; no `cursor: pointer` rule takes
  effect in macOS (assert a global `:root[data-theme="macos"]` cursor rule exists and views
  have no `!important` pointer); Default-identity script still OK for every view.
- Live (oats-debugging MCP): screenshot Settings, Meetings, meeting detail, a prompt, Update
  in macOS light and macOS dark (toggle system appearance or emulate with the media query),
  confirm sidebar translucency, accent follows the system accent, arrow cursor, transcript
  text selectable, live switching across windows; Default unchanged.

## Calls made after the builder check

- **Visual reference:** the approved mockup is committed at
  `docs/superpowers/specs/assets/2026-11-21-native-macos-mockup.html` (open in a browser);
  it is the source of truth for Settings rows, sidebar items, toolbar, controls, and the
  light/dark anchors. Views it doesn't draw follow the same vocabulary.
- **Library on a theme switch:** never close or recreate an open Library window (it may
  hold an unsaved note edit, a recording, or a selection). The sidebar *material* is decided
  when Library is created: created under macOS → `transparent(true)` + `Effect::Sidebar`;
  created under Default → exactly as today. If the theme switches while Library is open, it
  re-themes live via CSS, and an opaque `--bg-sidebar` (system sidebar gray, light/dark)
  stands in for the material until the window is next opened. Default stays pixel-identical.
- **Which windows:** meeting detail is a view inside Library (not its own window). The
  transparent undecorated windows (waveform, meeting-prompt, silence-prompt) get macOS
  styling of their painted card contents only (type, buttons, colors) — no new vibrancy.
  Update, Onboarding, meeting-picker keep their window builders; only page styles change.
- **Hover/cursor:** only hover feedback is removed. Pressed/active states, focus rings
  (accent), disabled and destructive styling all stay. Cursor is the arrow on everything
  except text-entry elements (I-beam); disabled controls keep the arrow.
- **Text selection:** body-level `user-select: none` under macOS with an allowlist of content
  regions restored to `user-select: text` (inputs/textareas/contenteditable, transcript,
  notes editor, summaries, action-item text, any meeting title/text a user may copy). The
  live check includes a copy/paste audit of every view.
- **Dark mode:** the Sidebar material follows the system appearance on its own (AppKit). Only
  JS-set things need a `prefers-color-scheme` listener: the Settings native background and
  any computed values. Verify by flipping System Settings → Appearance during the live check.

## Left to the builder
- Exact per-token light/dark values within the anchors; which accent keyword WebKit honors.
- Runtime effects vs recreate-on-switch for the Library window.
- Exact list of selectable content regions.
- Order of view migration (suggest Settings → Library → detail/popovers → prompts/rest).

## Deviations from the design

- **Dark first-frame flash.** Rust cannot cheaply read the system appearance before the Settings window exists, so `settings_background` always returns the light `#ececec` for the macOS theme. A dark-mode user may see a light native background for one frame on the first Settings open; the frontend then syncs the dark `#1e1e1e` background (and keeps it in step with later appearance changes).
- **Uppercase group labels built in script.** Sidebar and todo group labels whose text is uppercased in JavaScript (not by `text-transform`) stay uppercase under macOS. Making them sentence case needs script changes that would also change the Default theme, so they are left as is.
- **System accent (checked live 2026-11-30).** The accent uses `@supports (color: -apple-system-control-accent)`, falling back to `#007aff` / `#0a84ff`. In the running app (macOS 27 WKWebView), `CSS.supports` is true for both `-apple-system-control-accent` and `AccentColor`. Both resolve to `rgb(0, 122, 255)` with the system accent set to the default (blue). The `color-mix(in srgb, <keyword> N%, transparent)` tokens (`--accent-soft`, `--brand-soft`, `--brand-border`, …) and `--focus-ring` resolve to real colors, so the keyword was kept. Two things are still unverified, because the verification rules didn't allow changing System Settings: whether a non-blue accent (such as purple) changes `--accent` live, and whether the keyword picks the dark variant under a dark appearance.
- **Overlay scrollbars are hover-revealed thumbs.** Views that already style `::-webkit-scrollbar` (Library meeting list, meeting detail cards, meeting picker, update release notes) cannot be reverted to WebKit's native overlay bar once styled. Under macOS their thumb is transparent until the pointer is over the scroller, on the `--scroll-thumb` token, with the track width unchanged; the Settings model table keeps its own script-driven hover-revealed bar.
- **Increased-contrast status text in light mode.** Settings status lines are plain 11px text under macOS (no box). The vivid system colors measure about 2:1 on white, so in light mode `--ok-text`, `--warn-text` and `--err-text` use Apple's increased-contrast variants (`#248a3d`, `#c93400`, `#d70015`), and the update status line uses `--ok-text`. Dark mode keeps `#30d158` / `#ff9f0a` / `#ff453a`.
- **Sidebar material.** Verified live. When Library is opened under macOS, its sidebar is the translucent window material (`data-material="sidebar"`, transparent page backgrounds). When the theme is switched live with Library already open, the sidebar becomes opaque `#e8e8ec` (light) / `#2c2c30` (dark). No see-through or black areas appeared in either direction, and switching to Default restores the Default look. No fallback was needed.
- **Traffic-light alignment.** Verified live. In Library, the panel toggle, the backend pill and Start recording are vertically centered on the traffic lights at their standard Overlay position. Settings, the picker and Update use 32px of top padding under the title bar.
- **Dark segmented control follows the mockup.** In dark mode the selected segment (`--bg-control`, `#3a3a3c`) is darker than its track (`--toggle-off`, `#48484a`), as in the mockup. Native AppKit draws the selected segment lighter than the track, so the current selection is harder to spot. This is left as designed and listed as an open item.
