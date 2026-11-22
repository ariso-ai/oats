export type Theme = 'default' | 'classic';

/** Coerce a persisted value to a known theme; anything unrecognized is 'default'. */
export function parseTheme(v: unknown): Theme {
  return v === 'classic' ? 'classic' : 'default';
}
