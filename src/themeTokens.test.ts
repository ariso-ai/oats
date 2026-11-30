import { describe, expect, it } from 'vitest'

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

const rootBody = blockBody(':root(?!\\[)')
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
const rootTokens = definedTokens(rootBody)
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

  it('every :root token has a [data-theme="macos"] override unless in SHARED_TOKENS', () => {
    expect(rootTokens.length).toBeGreaterThan(0)
    const missing = rootTokens.filter(
      (t) => !SHARED_TOKENS.includes(t) && !macosTokens.includes(t),
    )
    expect(missing).toEqual([])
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
    const rootBlock = MAIN_CSS.match(/(?:^|\n):root\s*\{([\s\S]*?)\n\}/)?.[1] ?? ''
    const tokenValue = (name: string): string => {
      const re = new RegExp(`${name}:\\s*([^;]+);`)
      const layers = mode === 'dark' ? [macosDarkBody, macosBlock, rootBlock] : [macosBlock, rootBlock]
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

  it('no SHARED_TOKENS entry is overridden in the macOS block, and macOS only overrides :root tokens', () => {
    expect(SHARED_TOKENS.filter((t) => macosTokens.includes(t))).toEqual([])
    expect(macosTokens.filter((t) => !rootTokens.includes(t))).toEqual([])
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
