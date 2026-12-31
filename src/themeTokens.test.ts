import { compileStyle } from '@vue/compiler-sfc'
import { describe, expect, it } from 'vitest'
// @ts-expect-error -- jsdom ships no typings here
import { JSDOM } from 'jsdom'

// Raw view sources via Vite.
const viewSources = import.meta.glob('./views/*.vue', {
  query: '?raw',
  import: 'default',
  eager: true,
}) as Record<string, string>
// Vitest stubs CSS imports (even ?raw), so main.css is read from disk. The project
// has no Node typings; vitest runs in the node environment.
// @ts-expect-error -- no @types/node
import { readFileSync } from 'node:fs'
const MAIN_CSS: string = (readFileSync as (url: URL, enc: 'utf8') => string)(
  new URL('./assets/main.css', import.meta.url),
  'utf8',
)

/** Tokens intentionally identical in both themes (no macOS override needed). */
export const SHARED_TOKENS = [
  '--accent-contrast',
  '--shadow-color',
  '--shadow-thumb',
  '--scrim',
  '--shadow-danger',
  '--shadow-modal',
  '--shadow-toast',
  '--shadow-card-soft',
  '--shadow-dot',
  '--on-accent-divider',
  '--on-accent-spinner-track',
  '--on-dark-soft',
  '--on-dark-hover',
  '--shadow-menu',
  '--shadow-prompt',
  '--shadow-dismiss',
  '--shadow-btn-soft',
  '--on-accent-divider-soft',
  '--font-system',
]

/** macOS-light tokens whose light value already works unchanged on dark. */
export const MACOS_DARK_SHARED: string[] = [
  '--on-accent-text',
  '--on-accent-text-muted',
  '--update-cta-text',
]

/**
 * View files not yet migrated onto the tokens. Tasks 3-6 remove their files;
 * Task 7 asserts the list is empty.
 */
export const PENDING_MIGRATION: string[] = [
]

const sourceOf = (file: string) => viewSources[`./views/${file}`]
const viewFiles = Object.keys(viewSources)
  .map((p) => p.replace('./views/', ''))
  .sort()

/** Lines inside <style> blocks only (template/script are excluded). */
function styleLines(source: string): string[] {
  const lines: string[] = []
  for (const m of source.matchAll(/<style\b[^>]*>([\s\S]*?)<\/style>/g)) {
    lines.push(...m[1].split('\n'))
  }
  return lines
}

function blockBody(selectorPattern: string): string {
  const m = MAIN_CSS.match(new RegExp(`${selectorPattern}\\s*\\{([^}]*)\\}`))
  return m ? m[1] : ''
}

function definedTokens(body: string): string[] {
  return [...body.matchAll(/(--[\w-]+)\s*:/g)].map((m) => m[1])
}

/** Theme-independent tokens: the bare `:root` block. */
const sharedBody = blockBody(':root(?!\\[)')
/** The Default theme: a named block, a sibling of the macOS one. */
const defaultBody = blockBody(':root\\[data-theme="default"\\]')
const macosBody = blockBody(':root\\[data-theme="macos"\\]')

/** Body of the first `{ … }` after `start` in `css`, brace-nesting aware. */
function nestedBody(css: string, start: number): string {
  const open = css.indexOf('{', start)
  if (open === -1) return ''
  let depth = 0
  for (let i = open; i < css.length; i++) {
    if (css[i] === '{') depth++
    else if (css[i] === '}' && --depth === 0) return css.slice(open + 1, i)
  }
  return ''
}
const darkMedia = nestedBody(MAIN_CSS, MAIN_CSS.indexOf('@media (prefers-color-scheme: dark)'))
const macosDarkBody = darkMedia.match(/:root\[data-theme="macos"\]\s*\{([^}]*)\}/)?.[1] ?? ''
const sharedTokens = definedTokens(sharedBody)
const defaultTokens = definedTokens(defaultBody)
/** Every token main.css defines, in any theme. */
const rootTokens = [...sharedTokens, ...defaultTokens]
const macosTokens = definedTokens(macosBody)
const macosDarkTokens = definedTokens(macosDarkBody)

const LITERAL_RE = /#[0-9a-fA-F]{3,8}(?![-\w])|(?<![-\w])rgba?\(|(?<![-\w])(?:white|black)(?![-\w])/

/** Declaration-value text of a style line: selectors and property names are not scanned. */
function declarationValues(line: string): string {
  const t = line.trim()
  if (t.endsWith('{') || t.startsWith('}')) return ''
  // Inline rule `.a { color: #fff; }` -> the part after `{`.
  const body = t.includes('{') ? t.slice(t.indexOf('{') + 1) : t
  const colon = body.indexOf(':')
  if (colon === -1) {
    // Continuation of a multi-line value; selector-looking lines are skipped.
    return /^[#.[:*&>~+@]/.test(body) ? '' : body
  }
  return body.slice(colon + 1)
}

/** True when a style line hardcodes a color (named white/black, #hex, rgb()/rgba()). */
export function lineHasColorLiteral(line: string): boolean {
  if (line.includes('/* theme-fixed */')) return false
  return LITERAL_RE.test(declarationValues(line))
}

function hasLiteral(file: string): boolean {
  return styleLines(sourceOf(file)).some(lineHasColorLiteral)
}

describe('lineHasColorLiteral', () => {
  it.each([
    '  color: #fff;',
    '  background: rgba(0,0,0,.1);',
    '  border: 1px solid white;',
    '  .a { color: black; }',
    '    rgba(0, 0, 0, 0.1),',
  ])('flags %s', (line) => expect(lineHasColorLiteral(line)).toBe(true))

  it.each([
    '  white-space: nowrap;',
    '  #add {',
    '  #add,',
    '  .a #add:hover {',
    '  background: transparent;',
    '  color: currentColor;',
    '  color: #fff; /* theme-fixed */',
    '  color: var(--text);',
  ])('does not flag %s', (line) => expect(lineHasColorLiteral(line)).toBe(false))
})

export const isHardOffset = (shadow: string): boolean => {
  // Inset 1px highlight lines are bevel details, not hard drop shadows.
  if (/\binset\b/.test(shadow)) return false
  const lengths = shadow
    .replace(/rgba?\([^)]*\)/g, '')
    .match(/-?\d*\.?\d+(?:px)?(?=\s|$)/g)
  if (!lengths || lengths.length < 2) return false
  const [x, y, blur = 0] = lengths.map((n) => parseFloat(n))
  return (x !== 0 || y !== 0) && blur === 0
}

describe('isHardOffset', () => {
  it.each(['2px 2px var(--c)', '1px 1px 0 #000', '0 2px 0px rgba(0,0,0,.2)'])('flags %s', (v) =>
    expect(isHardOffset(v)).toBe(true))
  it.each(['0 1px 3px rgba(0,0,0,.2)', 'inset 0 1px 0 #fff', '0 0 0 2px #000', '0 0'])(
    'does not flag %s',
    (v) => expect(isHardOffset(v)).toBe(false),
  )
})

describe('theme tokens', () => {
  it('every var(--x) used in src/views/*.vue <style> is defined in main.css :root', () => {
    const missing: string[] = []
    for (const file of viewFiles) {
      const source = sourceOf(file)
      const text = styleLines(source).join('\n')
      // View-local vars may be defined in CSS or via an inline :style binding.
      const local = new Set([
        ...definedTokens(source),
        ...[...source.matchAll(/'(--[\w-]+)'\s*:/g)].map((m) => m[1]),
      ])
      for (const m of text.matchAll(/var\(\s*(--[\w-]+)/g)) {
        if (!local.has(m[1]) && !rootTokens.includes(m[1])) missing.push(`${file}: ${m[1]}`)
      }
    }
    expect(missing).toEqual([])
  })

  it('the bare :root block holds exactly the theme-independent SHARED_TOKENS', () => {
    expect([...sharedTokens].sort()).toEqual([...SHARED_TOKENS].sort())
  })

  it('Default is a named theme block that defines every themed token', () => {
    expect(defaultTokens.length).toBeGreaterThan(0)
    expect(defaultTokens.filter((t) => SHARED_TOKENS.includes(t))).toEqual([])
  })

  it('the Default and macOS themes define the same themed tokens', () => {
    expect(defaultTokens.filter((t) => !macosTokens.includes(t))).toEqual([])
    expect(macosTokens.filter((t) => !defaultTokens.includes(t))).toEqual([])
  })

  it('index.html starts on the Default theme so the first paint has its tokens', () => {
    const html = (readFileSync as (url: URL, enc: 'utf8') => string)(
      new URL('../index.html', import.meta.url),
      'utf8',
    )
    expect(html).toMatch(/<html\b[^>]*\sdata-theme="default"/)
  })

  it('PENDING_MIGRATION lists only existing view files, sorted', () => {
    expect(PENDING_MIGRATION.filter((f) => !viewFiles.includes(f))).toEqual([])
    expect(PENDING_MIGRATION).toEqual([...PENDING_MIGRATION].sort())
  })

  it('no raw color literals in migrated views', () => {
    const offenders = viewFiles.filter((f) => !PENDING_MIGRATION.includes(f) && hasLiteral(f))
    expect(offenders).toEqual([])
  })

  it('PENDING_MIGRATION entries still contain literals (remove files once migrated)', () => {
    expect(PENDING_MIGRATION.filter((f) => !hasLiteral(f))).toEqual([])
  })
  it('PENDING_MIGRATION is empty', () => {
    expect(PENDING_MIGRATION).toEqual([])
  })

  it.each(['light', 'dark'])('no hard offset box-shadow in macOS (%s)', (mode) => {
    const macosBlock = MAIN_CSS.match(/:root\[data-theme="macos"\]\s*\{([\s\S]*?)\n\}/)?.[1] ?? ''
    const tokenValue = (name: string): string => {
      const re = new RegExp(`${name}:\\s*([^;]+);`)
      const layers = mode === 'dark' ? [macosDarkBody, macosBlock, sharedBody] : [macosBlock, sharedBody]
      for (const l of layers) {
        const v = l.match(re)
        if (v) return v[1].trim()
      }
      return ''
    }
    const expand = (v: string): string =>
      v.replace(/var\((--[\w-]+)\)/g, (_, n: string) => tokenValue(n))
    // Split on commas outside parentheses.
    const splitShadows = (v: string): string[] => {
      const out: string[] = []
      let depth = 0
      let cur = ''
      for (const ch of v) {
        if (ch === '(') depth++
        if (ch === ')') depth--
        if (ch === ',' && depth === 0) {
          out.push(cur)
          cur = ''
        } else cur += ch
      }
      out.push(cur)
      return out.map((x) => x.trim()).filter(Boolean)
    }
    const offenders: string[] = []
    for (const f of viewFiles) {
      // Drop prose comments (they may mention box-shadow); keep theme-fixed markers.
      const text = styleLines(sourceOf(f))
        .join('\n')
        .replace(/\/\*(?!\s*theme-fixed\s*\*\/)[\s\S]*?\*\//g, '')
      for (const m of text.matchAll(/box-shadow\s*:\s*([\s\S]+?);/g)) {
        const lineEnd = text.indexOf('\n', m.index! + m[0].length)
        const tail = text.slice(m.index! + m[0].length, lineEnd === -1 ? undefined : lineEnd)
        if (m[0].includes('/* theme-fixed */') || tail.includes('/* theme-fixed */')) continue
        for (const sh of splitShadows(expand(m[1]))) {
          if (isHardOffset(sh)) offenders.push(`${f}: ${m[0].replace(/\s+/g, ' ')} -> ${sh}`)
        }
      }
    }
    expect(offenders).toEqual([])
  })

  it('no SHARED_TOKENS entry is themed in the macOS block', () => {
    expect(SHARED_TOKENS.filter((t) => macosTokens.includes(t))).toEqual([])
  })

  it('the macOS dark block overrides only tokens the macOS light block defines', () => {
    expect(macosDarkTokens.length).toBeGreaterThan(0)
    expect(macosDarkTokens.filter((t) => !macosTokens.includes(t))).toEqual([])
  })

  it('every macOS-light color token is overridden in dark unless in MACOS_DARK_SHARED', () => {
    const colorRe = /#[0-9a-fA-F]{3,8}\b|rgba?\(|-apple-system-control-accent/
    const missing = macosTokens.filter((t) => {
      const v = macosBody.match(new RegExp(`${t}\\s*:\\s*([^;]+);`))?.[1] ?? ''
      return colorRe.test(v) && !macosDarkTokens.includes(t) && !MACOS_DARK_SHARED.includes(t)
    })
    expect(missing).toEqual([])
  })

  it('the macOS block declares color-scheme: light dark', () => {
    expect(macosBody).toMatch(/color-scheme:\s*light dark\s*;/)
  })

  it('--accent is defined in the macOS light block', () => {
    expect(macosBody).toMatch(/--accent:\s*#007aff/i)
  })

  it('no macOS-light token other than --accent hardcodes the accent', () => {
    const offenders = macosTokens.filter((t) => {
      if (t === '--accent') return false
      const v = macosBody.match(new RegExp(`${t}\\s*:\\s*([^;]+);`))?.[1] ?? ''
      return /#007aff|0,\s*122,\s*255/i.test(v)
    })
    expect(offenders).toEqual([])
  })

  it('the system-accent @supports override comes after the dark block so it wins in both modes', () => {
    const sup = MAIN_CSS.indexOf('@supports (color: -apple-system-control-accent)')
    expect(sup).toBeGreaterThan(-1)
    expect(sup).toBeGreaterThan(MAIN_CSS.indexOf('@media (prefers-color-scheme: dark)'))
  })

  it('no classic selector remains', () => {
    expect(MAIN_CSS).not.toContain('data-theme="classic"')
  })

  it('every :root token is used in src/views/*.vue or src/assets/main.css (outside its own definition)', () => {
    const haystack = [...Object.values(viewSources), MAIN_CSS].join('\n')
    const unused = rootTokens.filter((t) => {
      const uses = haystack.match(new RegExp(`var\\(\\s*${t}(?![\\w-])`, 'g'))
      return !uses
    })
    expect(unused).toEqual([])
  })
})

// ---------------------------------------------------------------------------
// macOS overrides: global behavior + per-view convention guards
// ---------------------------------------------------------------------------

/** Views that carry a `/* macOS theme *\/` section. Sorted; each view task adds its files. */
export const MACOS_STYLED_VIEWS: string[] = [
  'AriJoinConfirmDialog.vue',
  'AriWillJoinTag.vue',
  'ArisoActionItems.vue',
  'LibrarySearchPalette.vue',
  'LibraryView.vue',
  'LocalSpeakerRenamePopover.vue',
  'MeetingCanceledTag.vue',
  'MeetingDetailView.vue',
  'MeetingNotesEditor.vue',
  'MeetingPickerRow.vue',
  'MeetingPickerView.vue',
  'MeetingPromptView.vue',
  'OnboardingView.vue',
  'PendingUploads.vue',
  'RecordingAudioPlayer.vue',
  'RecordingDeleteConfirmDialog.vue',
  'RecordingStartChoiceDialog.vue',
  'SettingsView.vue',
  'ShareMeetingPopover.vue',
  'SignInButtons.vue',
  'SilencePromptView.vue',
  'SpeakerAssignPopover.vue',
  'TodosView.vue',
  'UpNextCard.vue',
  'UpdateView.vue',
  'WorkspaceSetting.vue',
]
/** Views intentionally left without macOS rules. */
export const MACOS_EXEMPT_VIEWS = [
  'BootstrapView.vue',
  'RecorderStrip.vue',
  // Only an unscoped <style> with waveform/recorder-pill visuals; no card chrome to theme.
  'WaveformView.vue',
]
const MARKER = '/* macOS theme */'
const MACOS_PREFIX = ':root[data-theme="macos"]'

/** Concatenated <style> block bodies of a .vue source. */
const styleText = (source: string): string =>
  [...source.matchAll(/<style\b[^>]*>([\s\S]*?)<\/style>/g)].map((m) => m[1]).join('\n')

/** Problems with where a view's marker sits: it must be inside a `<style scoped>` block. */
export function markerScopeProblems(source: string): string[] {
  const blocks = [...source.matchAll(/<style\b([^>]*)>([\s\S]*?)<\/style>/g)].filter((m) =>
    m[2].split('\n').some((l) => l.trim() === MARKER),
  )
  if (blocks.length === 0) return ['no marker']
  return blocks.filter((m) => !/(^|\s)scoped(\s|=|$)/.test(m[1])).map(() => 'marker in unscoped <style>')
}

/** Split `<style>` text at the marker line (trimmed content === MARKER). */
export function splitAtMarker(style: string): { before: string; section: string | null } {
  const lines = style.split('\n')
  const i = lines.findIndex((l) => l.trim() === MARKER)
  if (i === -1) return { before: style, section: null }
  return { before: lines.slice(0, i).join('\n'), section: lines.slice(i + 1).join('\n') }
}

/** Split on commas outside parentheses. */
function splitTopLevel(v: string): string[] {
  const out: string[] = []
  let depth = 0
  let cur = ''
  for (const ch of v) {
    if (ch === '(') depth++
    if (ch === ')') depth--
    if (ch === ',' && depth === 0) {
      out.push(cur)
      cur = ''
    } else cur += ch
  }
  out.push(cur)
  return out.map((x) => x.trim()).filter(Boolean)
}

/** Selectors (and keyframe names) of a style section; @media/@supports wrappers are transparent. */
export function parseSection(section: string): { selectors: string[]; keyframes: string[] } {
  const text = section.replace(/\/\*[\s\S]*?\*\//g, '')
  const selectors: string[] = []
  const keyframes: string[] = []
  const stack: boolean[] = [] // true = inside @keyframes
  let prelude = ''
  for (const ch of text) {
    if (ch === '{') {
      const p = prelude.trim()
      prelude = ''
      const inKf = stack[stack.length - 1] === true
      if (/^@keyframes\b/.test(p)) {
        keyframes.push(p.replace(/^@keyframes\s+/, '').trim())
        stack.push(true)
      } else if (p.startsWith('@')) stack.push(inKf)
      else {
        if (!inKf) selectors.push(...splitTopLevel(p))
        stack.push(inKf)
      }
    } else if (ch === '}') {
      stack.pop()
      prelude = ''
    } else if (ch === ';') prelude = ''
    else prelude += ch
  }
  return { selectors, keyframes }
}

/** Problems with a view's macOS section; empty when valid. */
export function sectionProblems(style: string): string[] {
  const { before, section } = splitAtMarker(style)
  const problems: string[] = []
  if (section === null) return ['missing marker']
  if (before.includes('data-theme="macos"')) problems.push('macOS selector above marker')
  const { selectors, keyframes } = parseSection(section)
  for (const s of selectors) if (!s.startsWith(MACOS_PREFIX)) problems.push(`unscoped selector: ${s}`)
  for (const k of keyframes) if (!k.startsWith('macos-')) problems.push(`keyframes not macos- prefixed: ${k}`)
  return problems
}

/** Compiled (scoped) selectors that mention the macOS theme but lack the scope attribute. */
export function unscopedAfterCompile(style: string): string[] {
  const out = compileStyle({ source: style, filename: 'x.vue', id: 'data-v-test', scoped: true })
  return parseSection(out.code).selectors.filter(
    (s) => s.includes('data-theme="macos"') && !s.includes('[data-v-test]'),
  )
}

describe('scoped compilation of macOS rules', () => {
  it('plain form keeps the scope attribute; :global() form loses the element part', () => {
    expect(unscopedAfterCompile('/* macOS theme */\n:root[data-theme="macos"] .a { color: red; }')).toEqual([])
    expect(
      unscopedAfterCompile('/* macOS theme */\n:global(:root[data-theme="macos"]) .a { color: red; }'),
    ).not.toEqual([])
  })
})

describe('macOS section parser', () => {
  const good = `.a { color: red; }
/* macOS theme */
:root[data-theme="macos"] .a,
:root[data-theme="macos"] .b:not(.c, .d) { color: blue; }
@media (prefers-color-scheme: dark) {
  :root[data-theme="macos"] .a { color: green; }
}
@keyframes macos-spin { from { opacity: 0; } to { opacity: 1; } }`
  it('accepts a valid section', () => {
    expect(sectionProblems(good)).toEqual([])
    expect(parseSection(splitAtMarker(good).section!).selectors).toHaveLength(3)
  })
  it('rejects an unscoped selector, bad keyframes, and a missing marker', () => {
    expect(sectionProblems(`/* macOS theme */\n.a { x: y; }`)).toEqual(['unscoped selector: .a'])
    expect(
      sectionProblems(`/* macOS theme */\n:root[data-theme="macos"] .a, .b { x: y; }`),
    ).toEqual(['unscoped selector: .b'])
    expect(sectionProblems(`/* macOS theme */\n@keyframes spin { from { x: y; } }`)).toEqual([
      'keyframes not macos- prefixed: spin',
    ])
    expect(sectionProblems(`:root[data-theme="macos"] .a { x: y; }`)).toEqual(['missing marker'])
    expect(sectionProblems(`:root[data-theme="macos"] .a{}\n/* macOS theme */`)).toEqual([
      'macOS selector above marker',
    ])
  })
})

/** Rule bodies of main.css whose selector list contains `sel` (exact, after trim). */
const rulesFor = (sel: string): string[] => {
  const css = MAIN_CSS.replace(/\/\*[\s\S]*?\*\//g, '')
  const out: string[] = []
  for (const m of css.matchAll(/([^{}]+)\{([^{}]*)\}/g)) {
    if (splitTopLevel(m[1].replace(/\s+/g, ' ')).includes(sel)) out.push(m[2])
  }
  return out
}
const macosRules = (sel: string) => rulesFor(`:root[data-theme="macos"] ${sel}`.trim())

describe('macOS overrides', () => {
  const INPUT = 'input:not([type=checkbox], [type=radio], [type=range], [type=button], [type=submit], [type=reset], [type=color], [type=file])'
  const TEXT_ENTRY = [
    INPUT,
    'textarea',
    '[contenteditable]:not([contenteditable="false"])',
    '[contenteditable]:not([contenteditable="false"]) *',
  ]
  // Disabled/read-only fields and interactive editor descendants keep the arrow.
  const I_BEAM = [
    `${INPUT}:not(:disabled):not([readonly])`,
    'textarea:not(:disabled):not([readonly])',
    '[contenteditable]:not([contenteditable="false"])',
    '[contenteditable]:not([contenteditable="false"]) :not(button, input, a, [contenteditable="false"], [contenteditable="false"] *)',
  ]

  it('main.css applies cursor: default !important under macOS and restores text cursors for text entry', () => {
    expect(macosRules('*').join('\n')).toMatch(/cursor:\s*default\s*!important/)
    for (const s of I_BEAM) expect(macosRules(s).join('\n')).toMatch(/cursor:\s*text\s*!important/)
  })

  it('no main.css rule gives disabled/read-only fields or editor buttons/links the I-beam', () => {
    const css = MAIN_CSS.replace(/\/\*[\s\S]*?\*\//g, '')
    const iBeamSelectors = [...css.matchAll(/([^{}]+)\{([^{}]*)\}/g)]
      .filter((m) => /cursor:\s*text\b/.test(m[2]))
      .flatMap((m) => splitTopLevel(m[1].replace(/\s+/g, ' ')))
      .map((s) => s.replace(`${MACOS_PREFIX} `, ''))
    expect(iBeamSelectors.sort()).toEqual([...I_BEAM].sort())
  })

  it('the I-beam selectors parse in the DOM and match the right elements', () => {
    const { document } = new JSDOM('<!doctype html><html data-theme="macos"><body></body></html>').window
    document.body.innerHTML = `
      <input id="in"><input id="dis" disabled><input id="ro" readonly><input id="cb" type="checkbox">
      <textarea id="ta"></textarea><textarea id="tro" readonly></textarea>
      <div contenteditable="true" id="ed"><p id="p"><strong id="b">x</strong></p>
        <button id="btn">b</button><a id="a" href="#">l</a>
        <div contenteditable="false" id="ro-island"><span id="inner">y</span></div></div>`
    const sel = I_BEAM.map((s) => `${MACOS_PREFIX} ${s}`).join(', ')
    const iBeam = (id: string) => document.getElementById(id)!.matches(sel)
    for (const id of ['in', 'ta', 'ed', 'p', 'b']) expect(iBeam(id), id).toBe(true)
    for (const id of ['dis', 'ro', 'cb', 'tro', 'btn', 'a', 'ro-island', 'inner']) expect(iBeam(id), id).toBe(false)
  })

  it('main.css sets user-select: none on body under macOS and restores text on text entry', () => {
    expect(macosRules('body').join('\n')).toMatch(/user-select:\s*none\b/)
    for (const s of TEXT_ENTRY) expect(macosRules(s).join('\n')).toMatch(/user-select:\s*text\b/)
  })

  it('main.css sets 13px base and the SF font on body under macOS', () => {
    const body = macosRules('body').join('\n')
    expect(body).toMatch(/font-size:\s*13px\b/)
    expect(body).toMatch(/font-family:[^;]*-apple-system/)
  })

  it('the macOS section declares no custom ::-webkit-scrollbar width (native overlay scrollbars)', () => {
    const tail = MAIN_CSS.slice(MAIN_CSS.indexOf('/* macOS theme: behavior'))
    expect(tail).not.toMatch(/::-webkit-scrollbar[^{]*\{[^}]*width/)
  })

  it('every main.css rule from the first macOS block onward is scoped to the macOS theme', () => {
    const tail = MAIN_CSS.slice(MAIN_CSS.indexOf(':root[data-theme="macos"]'))
    const { selectors } = parseSection(tail)
    expect(selectors.length).toBeGreaterThan(0)
    expect(selectors.filter((s) => !s.startsWith(MACOS_PREFIX))).toEqual([])
  })

  it('no view forces cursor: pointer with !important', () => {
    const offenders = viewFiles.filter((f) =>
      /cursor\s*:\s*pointer\s*!important/.test(styleLines(sourceOf(f)).join('\n')),
    )
    expect(offenders).toEqual([])
  })

  it('MACOS_STYLED_VIEWS lists only existing files, sorted, none exempt', () => {
    expect(MACOS_STYLED_VIEWS.filter((f) => !viewFiles.includes(f))).toEqual([])
    expect(MACOS_STYLED_VIEWS).toEqual([...MACOS_STYLED_VIEWS].sort())
    expect(MACOS_STYLED_VIEWS.filter((f) => MACOS_EXEMPT_VIEWS.includes(f))).toEqual([])
    expect(MACOS_EXEMPT_VIEWS.filter((f) => !viewFiles.includes(f))).toEqual([])
  })

  it('macOS view rules are scoped and sectioned', () => {
    const problems = MACOS_STYLED_VIEWS.flatMap((f) =>
      sectionProblems(styleText(sourceOf(f))).map((p) => `${f}: ${p}`),
    )
    expect(problems).toEqual([])
    const unscoped = MACOS_STYLED_VIEWS.flatMap((f) =>
      unscopedAfterCompile(styleText(sourceOf(f))).map((s) => `${f}: ${s}`),
    )
    expect(unscoped).toEqual([])
    // Unlisted, non-exempt views must not carry macOS selectors at all.
    const stray = viewFiles.filter(
      (f) => !MACOS_STYLED_VIEWS.includes(f) && styleText(sourceOf(f)).includes('data-theme="macos"'),
    )
    expect(stray).toEqual([])
  })

  it('every macOS marker sits inside a <style scoped> block', () => {
    const problems = MACOS_STYLED_VIEWS.flatMap((f) => markerScopeProblems(sourceOf(f)).map((p) => `${f}: ${p}`))
    expect(problems).toEqual([])
  })

  it('markerScopeProblems flags a marker in an unscoped <style>', () => {
    expect(markerScopeProblems('<style scoped>\n/* macOS theme */\n</style>')).toEqual([])
    expect(markerScopeProblems('<style lang="css" scoped>\n/* macOS theme */\n</style>')).toEqual([])
    expect(markerScopeProblems('<style scoped></style>\n<style>\n/* macOS theme */\n</style>')).toEqual([
      'marker in unscoped <style>',
    ])
    expect(markerScopeProblems('<style scoped></style>')).toEqual(['no marker'])
  })

  it('every view is macOS-styled or exempt, never both', () => {
    const unclassified = viewFiles.filter(
      (f) => !MACOS_STYLED_VIEWS.includes(f) && !MACOS_EXEMPT_VIEWS.includes(f),
    )
    expect(unclassified).toEqual([])
    expect(MACOS_STYLED_VIEWS.filter((f) => MACOS_EXEMPT_VIEWS.includes(f))).toEqual([])
  })
})

describe('sidebar material transparency', () => {
  it('main.css makes html/body transparent only under the macOS sidebar-material selector', () => {
    const css = MAIN_CSS.replace(/\/\*[\s\S]*?\*\//g, '')
    const SCOPE = ':root[data-theme="macos"][data-material="sidebar"]'
    const rules = [...css.matchAll(/([^{}]+)\{([^}]*)\}/g)]
    const transparentHtmlBody = rules.filter(([, sel, body]) =>
      /background(-color)?\s*:\s*transparent/.test(body) &&
      sel.split(',').some((s) => /(^|\s)(html|body|:root)(\s|$|\[|:)/.test(s.trim())),
    )
    expect(transparentHtmlBody.length).toBe(1)
    const sels = transparentHtmlBody[0][1].split(',').map((s) => s.trim())
    expect(sels).toEqual([SCOPE, `${SCOPE} body`])
  })

  /** Rules of LibraryView's macOS section: selector list + body. */
  const libraryRules = (): { selectors: string[]; body: string }[] => {
    const { section } = splitAtMarker(styleText(sourceOf('LibraryView.vue')))
    const text = (section ?? '').replace(/\/\*[\s\S]*?\*\//g, '')
    return [...text.matchAll(/([^{}]+)\{([^{}]*)\}/g)].map((m) => ({
      selectors: splitTopLevel(m[1].replace(/\s+/g, ' ')),
      body: m[2],
    }))
  }
  const MATERIAL = ':root[data-theme="macos"][data-material="sidebar"]'
  const TRANSPARENT = /background(-color)?\s*:\s*transparent/

  it('LibraryView lets the material show through the sidebar, which otherwise paints --bg-sidebar', () => {
    const rules = libraryRules()
    expect(
      rules.some((r) => r.selectors.includes(`${MATERIAL} .sidebar`) && TRANSPARENT.test(r.body)),
    ).toBe(true)
    expect(
      rules.some(
        (r) =>
          r.selectors.includes(':root[data-theme="macos"] .sidebar') &&
          /background(-color)?\s*:\s*var\(--bg-sidebar\)/.test(r.body),
      ),
    ).toBe(true)
  })

  it('LibraryView makes .library transparent only under the sidebar-material selector', () => {
    const transparentLibrary = libraryRules()
      .filter((r) => TRANSPARENT.test(r.body))
      .flatMap((r) => r.selectors)
      .filter((s) => /\.library(?![-\w])/.test(s))
    expect(transparentLibrary).toEqual([`${MATERIAL} .library`])
  })

  it('LibraryView paints the content column opaque under macOS', () => {
    const rules = libraryRules()
    const detail = rules.filter((r) =>
      r.selectors.includes(':root[data-theme="macos"] .detail-wrap'),
    )
    expect(detail.some((r) => /background(-color)?\s*:\s*var\(--bg-/.test(r.body))).toBe(true)
  })
})

/** Rules of a view's macOS section: selector list + body. */
const sectionRules = (file: string): { selectors: string[]; body: string }[] => {
  const { section } = splitAtMarker(styleText(sourceOf(file)))
  const text = (section ?? '').replace(/\/\*[\s\S]*?\*\//g, '')
  return [...text.matchAll(/([^{}]+)\{([^{}]*)\}/g)].map((m) => ({
    selectors: splitTopLevel(m[1].replace(/\s+/g, ' ')),
    body: m[2],
  }))
}

describe('macOS keeps meeting content selectable', () => {
  const SELECTABLE: Record<string, string[]> = {
    'MeetingDetailView.vue': [
      '.head-title',
      '.head-sub',
      '.notes-title',
      '.md',
      '.transcript',
      '.transcript-ts',
      '.transcript-content',
      '.transcript-speaker',
      '.attendee-name',
      '.attendee-email',
      '.assess-block p',
      '.coach-list',
    ],
    'MeetingNotesEditor.vue': ['.meeting-notes-editor :deep(.meeting-notes-prosemirror)'],
    'ArisoActionItems.vue': ['.ai-text', '.ai-name'],
    'ShareMeetingPopover.vue': ['.avatar-name', '.unshare-text'],
    'SpeakerAssignPopover.vue': ['.sp-speaker', '.sp-name', '.sp-result-name', '.sp-result-email'],
    'LocalSpeakerRenamePopover.vue': ['.lsp-name'],
  }
  it.each(Object.entries(SELECTABLE))('%s restores user-select: text on its content', (file, classes) => {
    const rules = sectionRules(file).filter((r) => /(^|[\s;])user-select:\s*text\b/.test(r.body))
    const covered = new Set(rules.flatMap((r) => r.selectors))
    const missing = classes.filter((c) => !covered.has(`${MACOS_PREFIX} ${c}`))
    expect(missing).toEqual([])
  })
})

/** Value of `name` in a main.css token block body. */
const tokenIn = (body: string, name: string): string =>
  body.match(new RegExp(`${name}\\s*:\\s*([^;]+);`))?.[1].trim() ?? ''

describe('macOS control fills', () => {
  it('--bg-control and --bg-content follow the mockup (--btn, --content) in both modes', () => {
    expect(tokenIn(macosBody, '--bg-control')).toBe('#ffffff')
    expect(tokenIn(macosDarkBody, '--bg-control')).toBe('#3a3a3c')
    expect(tokenIn(macosBody, '--bg-content')).toBe('#ffffff')
    expect(tokenIn(macosDarkBody, '--bg-content')).toBe('#1e1e1e')
  })

  // Push buttons, pop-up buttons and selected segments fill with --bg-control;
  // --bg-surface is the grouped/popover color and is too dark for a control in dark mode.
  const CONTROL = /btn|button|trigger|pill|--active/
  const NOT_CONTROLS = [
    '.acc-btn:hover', // accordion header row inside a grouped box
  ]
  it('no push-button or segment rule in a macOS section fills with --bg-surface', () => {
    const offenders = MACOS_STYLED_VIEWS.flatMap((f) =>
      sectionRules(f)
        .filter((r) => /(^|[\s;])background(-color)?:\s*var\(--bg-surface\)/.test(r.body))
        .flatMap((r) => r.selectors)
        .map((sel) => sel.replace(`${MACOS_PREFIX} `, ''))
        .filter((sel) => CONTROL.test(sel) && !NOT_CONTROLS.includes(sel))
        .map((sel) => `${f}: ${sel}`),
    )
    expect(offenders).toEqual([])
  })

  it.each([
    ['LibraryView.vue', '.nav-pill', '.nav-tab--active'],
    ['MeetingDetailView.vue', '.segment', '.seg-btn--active'],
    ['SettingsView.vue', '.theme-select', '.theme-option--active'],
  ])('%s segmented control: track %s is --toggle-off, selected %s is --bg-control', (f, track, on) => {
    const bg = (sel: string) =>
      sectionRules(f)
        .filter((r) => r.selectors.includes(`${MACOS_PREFIX} ${sel}`))
        .map((r) => r.body.match(/(?:^|[\s;])background:\s*([^;]+);/)?.[1].trim())
        .filter(Boolean)
    expect(bg(track)).toContain('var(--toggle-off)')
    expect(bg(on)).toContain('var(--bg-control)')
  })

  it('no macOS section hand-codes a light/dark split (use a token instead)', () => {
    const offenders = MACOS_STYLED_VIEWS.filter((f) =>
      /@media\s*\(prefers-color-scheme/.test(splitAtMarker(styleText(sourceOf(f))).section ?? ''),
    )
    expect(offenders).toEqual([])
  })
})

describe('macOS overlay scrollbars', () => {
  /** Scrollers whose Default styles paint a custom ::-webkit-scrollbar-thumb. */
  const thumbScrollers = (f: string): string[] => {
    const { before } = splitAtMarker(styleText(sourceOf(f)))
    return parseSection(before)
      .selectors.filter((s) => s.endsWith('::-webkit-scrollbar-thumb'))
      .map((s) => s.replace('::-webkit-scrollbar-thumb', ''))
  }
  const withThumbs = MACOS_STYLED_VIEWS.filter((f) => thumbScrollers(f).length > 0)

  it('the custom-thumb views are the expected ones', () => {
    expect(withThumbs).toEqual([
      'LibraryView.vue',
      'MeetingDetailView.vue',
      'MeetingPickerView.vue',
      'UpdateView.vue',
    ])
  })

  it.each(withThumbs)('%s hides each custom thumb until its scroller is hovered', (f) => {
    const rules = sectionRules(f)
    const bgOf = (sel: string) =>
      rules
        .filter((r) => r.selectors.includes(`${MACOS_PREFIX} ${sel}`))
        .map((r) => r.body.match(/(?:^|[\s;])background:\s*([^;]+);/)?.[1].trim())
    for (const sc of thumbScrollers(f)) {
      expect(bgOf(`${sc}::-webkit-scrollbar-thumb`)).toContain('transparent')
      expect(bgOf(`${sc}:hover::-webkit-scrollbar-thumb`).some((v) => /^var\(--scroll-thumb/.test(v ?? ''))).toBe(true)
    }
    // No gutter/width change: the macOS section never resizes the scrollbar.
    expect(rules.some((r) => r.selectors.some((s) => s.endsWith('::-webkit-scrollbar')))).toBe(false)
  })

  it('UpdateView keeps the thumb hover on a token', () => {
    const rules = sectionRules('UpdateView.vue').filter((r) =>
      r.selectors.includes(`${MACOS_PREFIX} .release-notes-section::-webkit-scrollbar-thumb:hover`),
    )
    expect(rules.map((r) => r.body).join('')).toMatch(/background:\s*var\(--scroll-thumb-hover\)/)
  })
})

describe('macOS focus rings', () => {
  it('SettingsView icon buttons (borderless under macOS) show the focus ring', () => {
    const body = sectionRules('SettingsView.vue')
      .filter((r) => r.selectors.includes(`${MACOS_PREFIX} .icon-btn:focus-visible:not(:disabled)`))
      .map((r) => r.body)
      .join('')
    expect(body).toMatch(/outline:\s*2px solid var\(--focus-ring\)/)
    expect(body).toMatch(/outline-offset:\s*\d/)
  })
})
