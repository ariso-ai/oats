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

/** Tokens intentionally identical in both themes (no Classic override needed). */
export const SHARED_TOKENS = ['--bg-surface', '--accent-contrast', '--shadow-color', '--danger']

/**
 * View files not yet migrated onto the tokens. Tasks 3-6 remove their files;
 * Task 7 asserts the list is empty.
 */
export const PENDING_MIGRATION: string[] = [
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
  'RecorderStrip.vue',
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
const classicBody = blockBody(':root\\[data-theme="classic"\\]')
const rootTokens = definedTokens(rootBody)
const classicTokens = definedTokens(classicBody)

const LITERAL_RE = /#[0-9a-fA-F]{3,8}\b|\brgba?\(|\b(?:white|black)\b/

function hasLiteral(file: string): boolean {
  const source = sourceOf(file)
  return styleLines(source).some((l) => !l.includes('/* theme-fixed */') && LITERAL_RE.test(l))
}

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

  it('every :root token has a [data-theme="classic"] override unless in SHARED_TOKENS', () => {
    expect(rootTokens.length).toBeGreaterThan(0)
    const missing = rootTokens.filter(
      (t) => !SHARED_TOKENS.includes(t) && !classicTokens.includes(t),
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
})
