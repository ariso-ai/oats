# Transcript settings: Live and Translation

Local backend only. Stacked on #554 (live transcript).

## What it does

**Settings → Transcript** (shown only for the Local backend)

- **Live** (on by default): draft the transcript while recording. Off means the
  behavior before #554: text at the 5-minute checkpoints and after Stop. Read
  when a recording starts, so a change applies from the next one.
- **Translation** (off by default): macOS only for now, and absent on Windows.
  Disabled until Apple Intelligence is available and turned on, which the "?"
  beside it explains. Rechecked when the Settings window gets focus.

**Transcript tab**, with Translation on: a "Translate to" menu. It starts on
Off, and each meeting remembers its own language. Each translation appears under
its original line, for live and saved transcripts. The unfinished live line is
not translated until it is final.

Translations are display-only. `transcript.md`, downloads, and notes stay in the
original language.

## Approaches

1. **Apple Translation in the `ariso-stt` sidecar (chosen).** On-device, about 20
   languages, nothing for oats to download or host. Needs macOS 26
   and Apple Intelligence.
2. The Gemma notes model: covers Windows and older macOS, but it is a 1B model
   that is slower and expected to translate worse. Not tested.
3. The user's notes API provider: sends transcripts off the device, which breaks
   Local mode's promise.

## Privacy

Apple documents that all `TranslationSession` translations are processed on the
device. Apple may collect the app's bundle ID and the language pair, but not the
text. Text reaches the sidecar on stdin, never argv, and is never logged.

## How it works

- `ariso-stt translate-languages` prints the target languages as a JSON array.
- `ariso-stt translate` reads one JSON request on stdin and prints one reply. It
  is one process per small batch: starting it costs well under a second.
- `src-tauri/src/translation.rs` validates requests and bounds them in size and
  time.
- `useTranscriptTranslation.ts` sends small batches from the top, so a long
  transcript fills in progressively, and keeps results in memory by text.

Measured on macOS 27 with Apple Intelligence: about 0.5 s for the first line and
350 characters a second after that. `translations(from:)` stalled on degenerate
input (one sentence repeated 20 times), so lines are translated one at a time
with a timeout each, and long speaker turns are split at sentences.

- The source language is detected per line. Lines too short to judge use the
  language of the transcript around them. Lines already in the target language
  get no translation.
- The Apple Intelligence models need no language downloads. macOS 26.0 to 26.3
  can't select them, so there the languages may have to be installed in System
  Settings → General → Language & Region → Translation Languages. The tab says
  so and offers Try again.

## Building

Selecting the Apple Intelligence models needs the macOS 26.4 SDK, so the sidecar
needs Xcode 26.4 or later. CI runs on GitHub's `macos-26` image because
`macos-15` stops at Xcode 26.3, and the `select-xcode` action enforces the
minimum everywhere, including the self-hosted release Mac.
