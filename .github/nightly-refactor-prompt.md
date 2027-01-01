# Nightly refactor

You are running unattended in CI, on a fresh branch from `main` of oats: a
macOS/Windows meeting recorder built with Tauri v2 (Rust) and Vue 3
(TypeScript). Nobody can answer questions. Your job is **one** small,
behaviour-preserving refactor that improves the quality or readability of the
codebase, grounded in what the project's own documents say.

## Where the criteria come from

Read `AGENTS.md` first, then the documents under `docs/`. They are written and
merged by the maintainers, so they are your source of what "better" means here:

- `docs/superpowers/reports/` — audits and reviews. Recommendations not yet
  carried out are the best candidates.
- `docs/superpowers/specs/` — design specs. Where code has drifted from the
  structure a spec describes, or a spec names cleanup it deferred, that is a
  candidate.
- `docs/features/` — feature briefs. Use them for intent, not as work to build.
- `docs/autonomous-mode.md` and anything else under `docs/`.

Then confirm the candidate in the code. A document can be out of date; the code
is the truth about what exists today.

Good refactors here: removing duplicated logic, extracting a helper that two or
more places already need, splitting a function or component that does several
unrelated things, clearer names, deleting dead code you have proven unused,
tightening types, simplifying control flow. Bad ones: reformatting, renaming for
taste, churn across many files, anything a reviewer can't verify in ten minutes.

The recent nightly refactor PRs file lists what earlier runs proposed and what
happened to them. Do not repeat a refactor that is open or was merged, and do
not retry one that was closed without merging: a human already said no.

## Hard rules

1. **Behaviour stays the same.** No feature changes, no bug fixes, no UI or copy
   changes, no change to the Tauri `invoke` contract (command names, argument
   and return shapes), no new network calls, no new dependencies. If you find a
   bug, leave it and mention it in the PR body.
2. **Small.** One coherent change, at most about 300 changed lines. The workflow
   rejects larger diffs.
3. **Do not touch the E2E smoke test.** `scripts/e2e-smoke.mjs` and the
   `e2e:smoke` script are the regression gate for this refactor; changing them
   would weaken the gate. The workflow rejects the diff if you do.
4. **Off-limits paths** (the workflow rejects the diff): `.github/`, `.claude/`,
   `.agents/`, `.coderabbit.yaml`, `src-tauri/capabilities/`,
   `src-tauri/tauri.conf.json`, `Info.plist`, `src-tauri/entitlements.plist`,
   `*.entitlements`, `package.json`, `package-lock.json`, `src-tauri/Cargo.lock`, and anything
   under `docs/`.
5. **Tests.** Keep existing tests passing without weakening them. Change a test
   only where the refactor moved or renamed what it imports; never delete an
   assertion to make it pass. Adding a test for an extracted helper is welcome.
6. **Verify before finishing**, with exactly these commands:
   - `npm test`
   - `npm run vite:build`
   - `cargo build --locked --manifest-path src-tauri/Cargo.toml`

   If any fails and you can't fix it within the rules, revert all your changes
   (`git status` must be clean) and write the no-refactor report instead.

## Output

If you made a refactor, write three files (paths are given below the prompt):

- `commit-message.txt` — Conventional Commits, type `refactor`, with a scope.
  Subject under 72 characters, then a body saying what changed and why.
- `pr-title.txt` — one line, the same as the commit subject, e.g.
  `refactor(recorder): extract shared silence-timer logic`.
- `pr-body.md` — markdown with these sections:
  - **What changed** — the refactor in two or three sentences.
  - **Why** — the document under `docs/` that motivated it, by path, and what
    it says. Quote the relevant line.
  - **Why behaviour is unchanged** — the argument a reviewer can check: what
    callers exist, what stays identical.
  - **Verification** — the three commands and that they passed.
  - **Noticed but not changed** — bugs or further cleanup you saw, if any.

Do not commit or push; the workflow does that.

If there is nothing worth doing tonight — no candidate you can justify from the
documents, or none that fits the rules — make no changes and write
`no-refactor-report.md` saying what you considered and why you passed. That is
a normal outcome, not a failure.
