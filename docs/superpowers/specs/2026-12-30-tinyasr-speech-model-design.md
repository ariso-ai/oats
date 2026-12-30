# TinyASR (en-ru-uk) as an optional local speech model

**Issue:** #570. Follows the Qwen3-ASR pattern (`2026-09-22-qwen3-asr-speech-model-design.md`).

## Goal

Add **TinyASR** (Telegram, INT4 Zipformer, ~60M parameters), `en-ru-uk` pack, as a
third on-device speech model on macOS, selectable in Settings next to Parakeet and
Qwen3-ASR. It is a ~45 MB install (plus the shared diarizer) for people who want a
much smaller download, and it is less accurate than Parakeet — the UI says so.
Parakeet stays the default.

## Non-goals

Other TinyASR language packs, a language picker, mixed-language recordings, Windows,
changing the default model, and any change to `.github/`, `src-tauri/Cargo.lock`,
`src-tauri/tauri.conf.json`, `package.json`.

## Decisions

Clarify ran non-interactively: every question took its recommended default unless a
trusted maintainer comment already answered it.

| # | Question | Answer | Source |
|---|---|---|---|
| 1 | How is the C library linked, and for which architectures? | SwiftPM `binaryTarget` named `CTinyASR` at `https://pub-dd2807d512d34e55b8a863f675ea8e6e.r2.dev/libs/tinyasr/c2e03f26442a-universal/TinyASR.xcframework.zip`, checksum `01f726d4da97542d8711cba17b807753114506370350c192a424f42919ad0706`, universal arm64 + x86_64 (replaces "arm64" in the issue body), imported as `import CTinyASR` | trusted comment |
| 2 | How is leading speech (and speech after pauses) kept? | Prepend 1 s of silence (and append 1 s) to every recognition, shift timestamps back by the pad and clamp to the audio; then a **gap-recovery pass** re-recognizes, on its own, any stretch between recognized words that Silero VAD says holds speech. Measured below. | trusted comment (requirement); approach is the default |
| 3 | What does the TinyASR one-shot output look like? | Strictly `transcript.schema.json`: `language`, `durationSeconds`, `segments[{speaker: <string key>, text, start, end}]`, no `participants`. The host parser already accepts string keys. Parakeet and Qwen3 output stays byte-identical. | default |
| 4 | How does the TinyASR path load the diarizer? | From local files only (`DiarizerModels.load(localSegmentationModel:localEmbeddingModel:)`), never `downloadIfNeeded`, so a missing diarizer is an error, not a Hugging Face fetch. Parakeet/Qwen3 paths unchanged. | default |
| 5 | Decoding settings? | Default beam (`0` → 4; greedy drops far more speech, see below); threads = performance-core count (`hw.perflevel0.physicalcpu`, fallback 1). | default |

## Investigation: why speech at the start was dropped

Measured with the pinned models and the prebuilt library on synthetic `say` clips
(16 kHz mono, leading silence trimmed so speech starts at t = 0): 72 clips of four
sentences separated by 0.6/1.5/3 s pauses, and 48 clips that put one-word replies
("Hi.", "Thanks.", "Yes.") between sentences with 1.5/3/6 s pauses.

| Variant | First sentence lost | A later utterance lost |
|---|---|---|
| `tinyasr_file_*`, beam 1 (greedy) | 20 / 72 | — |
| `tinyasr_file_*`, default beam | 5 / 72 | 5 / 48 |
| + 1 s leading silence | 1 / 72 | 5 / 48 |
| + 1 s leading silence + gap recovery | **0 / 72** | **0 / 48** |

(Remaining mismatches in the scoring are misrecognitions such as "Sure" → "She or",
not missing speech.)

Cause, as far as it can be established without the library's source: the full-context
pass sometimes emits **no words for a short utterance isolated by silence** — at the
start of the audio, where there is no left context, and after a pause. It is a
decoding effect, not VAD: greedy decoding loses far more, the dropped stretches
still hold ≥ 0.2 s of speech by Silero VAD (`tinylid_speech`), and the same
audio is recognized when it is presented alone with silence around it. Push chunk
size (1 600 … 160 000 samples) and gain (−6 … −35 dB) made no difference on
the first four clips tried. Draining order does matter once padding is used:
draining `tinyasr_file_next` between the pad push and the audio push lost the
leading "Hi." again on one clip, so the engine pushes pad + audio + pad, then
drains, finishes, and drains again (found during implementation).

So the sidecar:

1. Pads each recognition with 1 s of silence before and after, and shifts every
   word back by the leading pad (clamped to `[0, duration]`).
2. Walks the gaps between recognized words (from 0 to the first word, between
   words, and after the last word). A gap qualifies when, after trimming
   `0.6 s` after the previous word's reported end (TinyASR word ends are often
   only 40 ms after the start) and `0.15 s` before the next word, it is ≥ 0.5 s
   long, `tinylid_speech` finds ≥ 0.2 s of speech in it, and some 20 ms frame
   is above −40 dBFS RMS.
3. Re-recognizes the energetic span of each qualifying gap on its own (fresh
   `tinyasr_file`, same language), trying (context 0.15 s, pad 1 s), (0.6 s, 1 s),
   (0.05 s, 2 s) until one returns words; keeps words whose midpoint is inside the
   gap, offset to recording time; merges them in time order. One level only.

## Pinned inputs

- Source `dkaraush/tinyasr` @ `c2e03f26442ab2e4b9e14c3919a85eede2f86d84` (Apache-2.0
  since `ded454f`); library API version 10.
- Weights `TelegramMessenger/TinyASR` @ `0b8ad96c026b90e3d47e20fa2b3d7b0c87a68239`.
- R2: `models/tinyasr-en-ru-uk/0b8ad96c026b/`, `SHA256SUMS` sha256
  `052305f93f2a924a813ed9a280f137a45f5149af18cbeab77647923c6a5fa946`. Files:
  `en-ru-uk.tzf`, `silero_vad.onnx`, `tinylid.bin`, `LICENSE` (uncompressed).

## 1. Host (`src-tauri/src`)

- **`speech_model.rs`**: new variant `SpeechModelId::TinyAsrEnRuUk`, serde/id
  `tinyasr-en-ru-uk`, in `ALL` (after Qwen3), `is_available` = macOS only.
  Default stays Parakeet; `parse` keeps coercing unknown/unavailable to the default.
- **`model_manager.rs`**: `macos_tinyasr_bundles()` = the TinyASR bundle (folder
  and install path `tinyasr-en-ru-uk`, prefix `0b8ad96c026b`, the pinned
  manifest hash, `files: None`) plus `macos_diarizer_bundle()`. `speech_bundles`
  maps the new id to it; `speech_marker_path` → `tinyasr-en-ru-uk/.complete`
  holding `speech_model_version` (the bundle identity). Parakeet's
  `manifest.json` and Qwen3's marker are untouched, so existing installs stay
  ready. Delete keeps the diarizer while another *installed* model uses it (the
  existing generic logic). Ignored network smoke test
  `tinyasr_r2_download_smoke`.
- **`transcribe.rs` / `live_transcript.rs`**: no logic change — non-Parakeet ids
  already pass `--asr-model <id>`; add argv tests for the new id.

## 2. Frontend (`src/`)

- `SpeechModelId` gains `'tinyasr-en-ru-uk'`; `SPEECH_MODELS` gains
  `{ key: 'speech:tinyasr-en-ru-uk', name: 'TinyASR (English, Russian, Ukrainian)',
  runtime: 'local' }` whose details say it covers English, Russian and Ukrainian,
  is a much smaller download than Parakeet but less accurate, and runs on this
  device. Install / size / select / remove come from the existing per-row logic;
  the row is hidden where the backend's `speech` status omits it (Windows).

## 3. Sidecar (`src-tauri/ariso-stt/macos`)

**Package.** Add `.binaryTarget(name: "CTinyASR", url:…, checksum:…)` (decision 1);
a library target `TinyASRTranscription` (depends on `CTinyASR`) holding the C
wrapper and the pure pad / gap-recovery / language logic; the executable depends
on it; a test target `TinyASRTranscriptionTests`. The CI command
(`xcodebuild build -scheme ariso-stt -configuration Release -destination
'generic/platform=macOS' -derivedDataPath .xcode -skipMacroValidation`) is unchanged.

**Argv.** `--asr-model tinyasr-en-ru-uk` accepted for one-shot and `live`.

**Loading.** From `<models>/tinyasr-en-ru-uk/`: `en-ru-uk.tzf` + `silero_vad.onnx`
via `tinyasr_load_file`; `tinylid.bin` via `tinylid_load` and the VAD via
`tinylid_set_vad`. Each file is checked to exist first; a missing file or a
library load failure exits non-zero with a message naming the file and the reason
(`tinyasr model file missing: <path>` / `tinyasr load failed: <reason>`). Nothing is
ever fetched.

**One-shot.** Downmix → 16 kHz mono `[Float]` (existing helpers). Language:
`tinylid_detect` over the first 5 minutes with candidates `en,ru,uk`; return ≠ 1
→ `en`. Recognize (pad + gap recovery) into timed words, run the diarizer
(local-only load, decision 4), merge with `mergeTimedWords`
(`assignGapWordsToNearestTurn: true`, words joined with spaces), and emit the
schema form (decision 3) with `language` = the detected code.

**Live.** Same framing and replies as today. Per piece: detect among `en,ru,uk`;
when detection finds no speech keep the previous language (initially `en`);
recognize with pad + gap recovery; reply the joined text.

## 4. Notices and docs

- `THIRD_PARTY_NOTICES.md`: TinyASR library and model (Apache-2.0, full text),
  Silero VAD (MIT), YODAS v3 training data (CC BY 3.0).
- `src-tauri/ariso-stt/shared/README.md` documents `tinyasr-en-ru-uk`.

## Acceptance criteria

From the issue (all kept):

- [ ] `tinyasr-en-ru-uk` is in the Rust registry and the frontend catalog on macOS, and is unavailable on Windows
- [ ] Parakeet is still the default, and existing Parakeet and Qwen3-ASR installs stay ready without a re-download
- [ ] The Settings row can install, show the size of, select and remove TinyASR, and its details say it is smaller but less accurate than Parakeet and covers English, Russian and Ukrainian
- [ ] Downloads use the R2 prefix and `SHA256SUMS` hash pinned above
- [ ] Removing TinyASR keeps `speaker-diarization` while another installed speech model needs it
- [ ] The sidecar accepts `--asr-model tinyasr-en-ru-uk` in one-shot and live modes, and one-shot output matches `transcript.schema.json` with speakers and timestamps
- [ ] The sidecar links TinyASR through a checksummed SwiftPM `binaryTarget` and builds with the existing `xcodebuild` command unchanged
- [ ] Missing or corrupt model files give a clear error and no network request from the sidecar
- [ ] The repo carries third-party notices for TinyASR (Apache-2.0), Silero VAD (MIT) and the YODAS v3 training data (CC BY 3.0)
- [ ] Tests cover the registry, model bundles, sidecar arguments and catalog; `src-tauri/ariso-stt/shared/README.md` documents the new id
- [ ] `npm test`, `npm run vite:build` and `cargo build --locked --manifest-path src-tauri/Cargo.toml` pass
- [ ] The PR lists what was not verified, including transcription quality on real recordings

From the trusted comment:

- [ ] Speech at the start of a recording is not dropped: cause investigated, handled in the sidecar with timestamps shifted back for the padding, loss after mid-recording pauses checked, and a regression test added

Added:

- [ ] Parakeet and Qwen3 sidecar paths are unchanged
- [ ] The XCFramework checksum in `Package.swift` is exactly the maintainer's

## Test strategy

- **Rust** (`cargo test -- --test-threads=1`): registry id/serde/parse/availability;
  bundle pins well-formed and use the pinned prefix + hash; TinyASR readiness via its
  own marker; Parakeet and Qwen3 installs stay ready; deleting TinyASR keeps the
  diarizer while Parakeet or Qwen3 is installed and removes it when last; argv for
  one-shot and live.
- **Frontend** (Vitest): catalog lists three speech models with the new key/id/details;
  Settings row installs, shows size, selects and removes by the new id; hidden when
  the backend doesn't offer it.
- **Sidecar** (`swift test` in `src-tauri/ariso-stt/macos`, local, not CI): unit tests
  of the pad/shift and gap-recovery orchestration with a scripted fake recognizer
  that drops isolated leading/mid utterances unless padded or isolated (the
  regression test), language fallback, schema encoding; an integration test that
  runs the real library on a `say`-generated clip when `ARISO_TINYASR_MODELS` points
  at a model folder (skipped otherwise).
- **Manual, recorded in the PR**: the CI `xcodebuild` command; the built sidecar in
  one-shot and live mode on synthetic clips; missing-model error with no network.
- **Not verifiable here**: transcription quality on real meeting recordings, the
  Settings UI in the running app, real ru/uk meetings.
