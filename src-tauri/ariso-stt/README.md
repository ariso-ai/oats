# ariso-stt


`ariso-stt` is the local transcription and notes sidecar project for oats. It
contains one shared runtime contract and a native implementation for each
desktop platform:

- `macos/`: Swift, FluidAudio, CoreML, and MLX.
- `windows/`: Rust, sherpa-onnx, and llama.cpp.
- `shared/`: CLI documentation, transcript schema, and contract fixtures.

Both platform targets produce the same runtime command name:

```text
macOS:   ariso-stt
Windows: ariso-stt.exe
```

The Tauri host owns model downloads and launches the target-specific executable
through the shared argv and stdout contract. Platform-native inference remains
separate so each target can use its preferred model runtime and hardware
acceleration without changing the application-facing interface.

## Live mode

`ariso-stt live --models <dir>` keeps the speech model loaded for the length of a
recording. The host (`src-tauri/src/live_transcript.rs`) cuts the audio at pauses
and sends each piece on stdin; the sidecar answers with one line of JSON.

- stdin: `[u32 LE byte count][i16 LE mono 16 kHz samples]`, repeated
- stdout: `{"ready":true}` once loaded, then one `{"text":"..."}` or
  `{"error":"..."}` per piece
- closing stdin ends the process

This text is a draft without speaker labels. The one-shot mode still produces the
saved transcript after the recording stops.

## Translation (macOS)

`ariso-stt translate` translates transcript lines with Apple's on-device
Translation framework (macOS 26 or later). It takes no `--models`.

- stdin: `{"target":"es","texts":["..."],"context":"..."}`
- stdout: `{"texts":["..."],"needsDownload":[]}`, with `texts` in request order. A
  null means the line is already in the target language or couldn't be translated.
  `needsDownload` lists source languages to install in System Settings first.

`ariso-stt translate-languages` prints the target languages as a JSON array. The
Windows sidecar has neither command.

## Model layout and versions

The local Gemma path is identical on both platforms:

```text
<models>/llm/gemma-3-1b-it-qat-4bit/
```

Both implementations use the Gemma 3 1B instruction-tuned QAT 4-bit model family
from Hugging Face (`gemma-3-1b-it-qat-4bit`), but their runtime files are
intentionally different. macOS loads the `mlx-community` safetensors mirror;
Windows loads `gemma-3-1b-it-qat-Q4_0.gguf`. Its pinned llama.cpp runtime is an
installer resource, not a downloaded model file. The shared `.complete` marker
records the expected platform bundle identity instead of putting that version
in the local directory name.

STT distribution has two version layers. macOS download URLs use the upstream
commit-hash prefixes returned by `macos_stt_bundles()` in
`src-tauri/src/model_manager.rs`, while its persisted model identity remains
`parakeet-tdt-0.6b-v3`. Windows resolves source revisions, CDN prefixes,
manifests, install paths, and the llama.cpp release from
`shared/windows-models.json`. The host joins the Windows speech bundle
identities with `+`, so changing either Parakeet or diarization invalidates the
speech installation as a unit.
