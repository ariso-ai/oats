# oats

Menu-bar meeting recorder and notetaker for macOS (Apple Silicon) and Windows. Tauri v2
(Rust) + Vue 3 (TypeScript). It runs against the Ariso cloud or fully offline; offline
mode must never send meeting data off the device.

Before changing code, use the matching `oats-*` skill in `.agents/skills/`. Start with
`oats-architecture` for cross-cutting work, and use `oats-security` for anything touching
auth, tokens, capabilities, file paths, URLs, the sidecar, or network calls.

## Workflow

- Features: agree on the problem, scope, and what "done" looks like before building. Don't
  commit design specs or plans; only `/shape` adds briefs, in `docs/features/`.
- Bugs: reproduce with a failing test first.

## Before calling work done

```bash
# Frontend changes
npm test && npm run vite:build
# Rust changes (serial: tests share process-wide state)
cargo test --manifest-path src-tauri/Cargo.toml -- --test-threads=1
```

A fresh worktree can't build until it's bootstrapped; see `oats-tauri`.
