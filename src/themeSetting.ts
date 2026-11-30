export type Theme = 'default' | 'macos';

/** Coerce a persisted value to a known theme; anything unrecognized is 'default'.
 *  The legacy 'classic' value (the theme's former name) maps to 'macos'. */
export function parseTheme(v: unknown): Theme {
  return v === 'macos' || v === 'classic' ? 'macos' : 'default';
}
