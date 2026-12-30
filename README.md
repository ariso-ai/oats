<div align="center">

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="src/assets/oats-dark.svg">
  <img src="src/assets/oats-light.svg" width="280" alt="oats">
</picture>

# oats

**Your meetings, written up for you on macOS and Windows.**

*You talk. It listens. You get notes. Free in the cloud, or 100% offline on supported hardware.*

[![Desktop App](https://github.com/ariso-ai/oats/actions/workflows/desktop.yaml/badge.svg)](https://github.com/ariso-ai/oats/actions/workflows/desktop.yaml)
[![Release](https://github.com/ariso-ai/oats/actions/workflows/release.yaml/badge.svg)](https://github.com/ariso-ai/oats/actions/workflows/release.yaml)
[![Latest Release](https://img.shields.io/github/v/release/ariso-ai/oats?label=download&logo=apple&color=000000)](https://pub-dd2807d512d34e55b8a863f675ea8e6e.r2.dev/desktop/oats.dmg)
[![Latest Release](https://img.shields.io/github/v/release/ariso-ai/oats?label=download&color=0078D4&logo=data%3Aimage%2Fsvg%2Bxml%3Bbase64%2CPHN2ZyB4bWxucz0iaHR0cDovL3d3dy53My5vcmcvMjAwMC9zdmciIHZpZXdCb3g9IjAgMCAyNCAyNCI%2BPHBhdGggZmlsbD0iI2ZmZiIgZD0iTTAgMGgxMS4zNzd2MTEuMzcySDB6bTEyLjYyMyAwSDI0djExLjM3MkgxMi42MjN6TTAgMTIuNjIzaDExLjM3N1YyNEgwem0xMi42MjMgMEgyNFYyNEgxMi42MjN6Ii8%2BPC9zdmc%2B)](https://pub-dd2807d512d34e55b8a863f675ea8e6e.r2.dev/desktop/oats-windows-x86_64.exe)

[![macOS Apple Silicon](https://img.shields.io/badge/macOS-Apple%20Silicon-000000?logo=apple&logoColor=white)](https://github.com/ariso-ai/oats/releases/latest)
[![Built with Tauri](https://img.shields.io/badge/Built%20with-Tauri%20v2-24C8DB?logo=tauri&logoColor=white)](https://v2.tauri.app/)
[![Vue 3](https://img.shields.io/badge/Vue-3-4FC08D?logo=vuedotjs&logoColor=white)](https://vuejs.org/)
[![Built with Claude Code](https://img.shields.io/badge/Built%20with-Claude%20Code-D97757?logo=anthropic&logoColor=white)](https://claude.com/claude-code)
[![License: MIT](https://img.shields.io/badge/License-MIT-yellow.svg)](LICENSE)
[![PRs Welcome](https://img.shields.io/badge/PRs-welcome-brightgreen.svg)](CONTRIBUTING.md)
![CodeRabbit Pull Request Reviews](https://img.shields.io/coderabbit/prs/github/ariso-ai/oats?utm_source=oss&utm_medium=github&utm_campaign=ariso-ai%2Foats&labelColor=171717&color=FF570A&link=https%3A%2F%2Fcoderabbit.ai&label=CodeRabbit+Reviews)

<br>

<img src="docs/assets/screenshot-a.png" alt="oats — AI notes, transcript, and a live recording pill, all from the menu bar" width="760">

</div>

---

oats lives in your menu bar and stays out of the way. Hit record, get back to your meeting, forget it's running. When you're done it hands you a clean transcript and a tidy set of notes. No tab to babysit, no bot to invite, no "sorry, can you repeat that?"

You decide where the work happens:

- ☁️ **Free, in the cloud** — sign in and let [Ariso](https://ariso.ai) do the heavy lifting. Real-time transcription, zero setup.
- 🔒 **Private, on-device** — flip one switch and recording, transcription, speaker labels, and notes all run **offline**. No login. No upload. Nothing leaves your machine.

## ✨ Features

- 🎙️ **One-click recording** from the menu bar. Pause, resume, stop — without leaving what you're doing.
- ⚡ **Real-time transcription** that streams in as people talk.
- 🗣️ **Speaker labels** — who said what, sorted out for you.
- 📝 **Automatic notes** — a clean Markdown summary for every recording.
- 📚 **Library** — every recording, transcript, and note in one place.
- 🔗 **Share** — native macOS share sheet, or share to the web (Ariso backend).
- 🔄 **Auto-updates** — signed, notarized, and quietly current.

## 📥 Install

| Platform | Public support | Notes |
| --- | --- | --- |
| macOS 14+ on Apple Silicon | Supported | Full Ariso and Local backend support. |
| Windows 11 | Release preview | Signed x64 NSIS installation and in-app auto-updating are supported. Broader public-support readiness still tracks system-audio capture, auto-record detection, and native sharing. |
| Windows 10 | Planned smoke coverage | Not public-support ready. |

### 🍺 Homebrew

```bash
# Add the tap (the cask lives in this repo, so point Homebrew at it directly)
brew tap ariso-ai/oats https://github.com/ariso-ai/oats

# Trust the cask, then install
brew trust --cask ariso-ai/oats/oats
brew install --cask oats
```

> Homebrew 6.0 introduced [tap trust](https://docs.brew.sh/Tap-Trust): third-party taps must be explicitly trusted before they install. The `brew trust` step grants that once — without it you'll see `Refusing to load cask … from untrusted tap`.

### 📦 Direct download

1. Download the latest `oats.dmg` from the [**Releases page**](https://github.com/ariso-ai/oats/releases/latest).
2. Open the DMG and drag **oats** into your Applications folder.
3. Launch it from Applications. oats lives in your menu bar — look for the <img src="src/assets/oats-dark.png" alt="oats icon" width="16" height="16" valign="middle" /> icon.

The app is **code-signed and notarized by Apple**, and keeps itself up to date as new versions ship.

## 🚀 Getting started

First launch, pick a transcription backend in **Settings → Transcription Backend**:

### ☁️ Ariso — free, in the cloud

The default. Sign in, hit record. Audio streams to the Ariso backend, which transcribes it in real time and keeps your meetings so you can revisit and share them from anywhere. **Free** — pick this if you want zero setup and don't mind your transcripts living in the cloud.

### 🔒 Local — private, 100% offline

Sensitive conversation? Switch the backend to **Local** and oats does *everything* on-device:

- **Recording** is captured and saved locally.
- **Transcription** runs locally: CoreML on Apple Neural Engine for macOS, and Parakeet ONNX on CPU for Windows 11 internal QA.
- **Notes** are written by an on-device language model — no API calls.

No login, no upload — your audio, transcripts, and notes never leave your machine. There's a one-time download for the models: open **Settings → On-device models** and install the **speech model** and **language model** (each shows a green tick when ready). After that, oats works completely offline.

Third-party components used by the on-device speech model are listed in [THIRD_PARTY_NOTICES.md](THIRD_PARTY_NOTICES.md).

Everything is stored locally under `~/.ariso/recordings/`:

| File            | Contents                          |
| --------------- | --------------------------------- |
| `recording.mp3` | The audio of your meeting         |
| `transcript.md` | The full transcript               |
| `ari-note.md`   | The generated meeting summary     |

## 🔐 Privacy at a glance

| | ☁️ Ariso (cloud) | 🔒 Local (on-device) |
| --- | --- | --- |
| **Cost** | Free | Free |
| **Account / login** | Required | None |
| **Audio leaves your device** | Your account (encrypted with your key) | **Never** |
| **Transcription** | Ariso backend (no model training) | Apple Neural Engine on macOS; native CPU sidecar on Windows |
| **Summary notes** | Ariso backend (no model training) | On-device LLM |
| **Works offline** | No | **Yes** |
| **Multi-language** | **Yes** | No |
| **Best for** | Collaboration and sharing | Confidential meetings, air-gapped use |

## 🤝 Contributing

oats is open source, and we'd love your help — a bug report, a feature idea, or a pull request all count.

👉 **[CONTRIBUTING.md](CONTRIBUTING.md)** walks through setting up a dev environment, building the app and the on-device sidecar, running the tests, and cutting a release.

## 📄 License

oats is open source under the [MIT License](LICENSE).

## 🛠️ Built with

[Tauri v2](https://v2.tauri.app/) · [Vue 3](https://vuejs.org/) · [Vite](https://vite.dev/) · [Rust](https://www.rust-lang.org/) · [FluidAudio](https://github.com/FluidInference/FluidAudio) · [MLX](https://github.com/ml-explore/mlx-swift-lm) · and a lot of [Claude Code](https://claude.com/claude-code).

<div align="center">
<sub>Made with <img src="src/assets/oats-dark.png" alt="oats" width="14" height="14" valign="middle" /> by <a href="https://ariso.ai">Ariso</a></sub>
</div>
