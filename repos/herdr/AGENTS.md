<!--THIS IS A GENERATED FILE - DO NOT MODIFY DIRECTLY, FOR MANUAL ADJUSTMENTS UPDATE `../../AGENTS_CUSTOM.MD`-->
# ALWAYS READ THESE FILE(S)
- @../../AGENTS_CUSTOM.MD

# PROJECT KNOWLEDGE BASE

## OVERVIEW
Herdr is a Rust 2021 terminal workspace manager for AI coding agents: a ratatui/crossterm UI, persistent server, PTY-backed panes, local JSON API, and bounded binary render protocol.

## STRUCTURE
```text
herdr/
├── src/                  # app state, UI, PTYs, terminal, API, protocol, integrations
├── tests/support/        # process, socket, runtime-dir, and frame helpers
├── scripts/              # checks, release, input, and vendor maintenance
├── docs/next/            # unreleased root and website documentation mirror
├── website/              # stable docs and site build
└── vendor/libghostty-vt/ # separate Ghostty source boundary; read its guide
```

## WHERE TO LOOK
| Need | Location | Notes |
|------|----------|-------|
| Startup and modes | `src/main.rs`, `src/cli.rs`, `src/cli/` | CLI dispatches server, client, update, and wrappers. |
| App state and input | `src/app/`, `src/input/` | State/action seams, key parsing, and event routing. |
| UI and terminal | `src/ui.rs`, `src/ui/`, `src/pane/`, `src/terminal/` | Geometry/rendering, PTYs, Ghostty state, and migration façade. |
| Server and clients | `src/server/`, `src/client/`, `src/remote/` | Persistent ownership, disposable views, and SSH bridge. |
| API and protocol | `src/api/`, `src/app/api/`, `src/protocol/` | Newline JSON control versus bounded binary frames. |
| Workspaces and restore | `src/workspace.rs`, `src/workspace/`, `src/persist/` | Tabs, BSP layout, Git/worktrees, snapshots, and handoff. |
| Detection and integrations | `src/detect/`, `src/integration/` | Evidence, hooks, plugins, and session identity. |
| Vendor maintenance | `build.rs`, `vendor/libghostty-vt.vendor.json`, `vendor/libghostty-vt.patches.md` | Source provenance and local patch index move together. |
| Docs and tests | `website/src/content/docs/`, `docs/next/website/src/content/docs/`, `tests/` | Stable docs stay released; next mirrors stage unreleased work. No nested guides in skipped docs/tests trees except `tests/support/`. |

## CODE MAP
| Symbol | Location | Role |
|--------|----------|------|
| `App` / `AppState` | `src/app/` | Runtime orchestration around pure application state. |
| `HeadlessServer` | `src/server/headless.rs` | Persistent server, clients, renders, and handoff. |
| `TerminalRuntime` / `Workspace` | `src/terminal/`, `src/workspace.rs` | Terminal façade and live workspace/tab/pane identity. |
| `ApiClient` / `FrameData` | `src/api/`, `src/protocol/` | Typed control API and bounded client render payload. |

## CONVENTIONS
- Keep state and runtime separate: pure state/layout code is testable without PTYs; rendering reads prepared state and does not mutate it.
- Detection uses narrow bottom-buffer/process evidence and explicit gates; never match whole-pane incidental text or the user-visible scroll position.
- UI is mouse-first: reuse computed geometry for rendering and hit testing; reuse shared modal, button, menu, scrollbar, and toast widgets.
- Keep OS behavior behind `#[cfg]` boundaries; do not make target-only imports compile on other platforms.
- No `unwrap()` in production code; use explicit errors and explain any narrow `#[allow]`.
- Integration/protocol versions are migration markers against the latest release, not per-commit counters; update fixtures and expectations with a version change.
- Prefer existing dependencies and `just` recipes; vendor provenance and ABI rules stay at the vendor boundary, with Herdr owning linkage.

## WORKFLOW
- Read-only investigation may use the shared checkout. Small edits may use a clean default checkout; larger work or unrelated in-progress edits use `../herdr-worktrees/<task-slug>`, with branch `issue/<id>-<slug>` when applicable; never nest worktrees.
- When a task worktree is used, make edits, run tests, and commit on its task branch in that task worktree.
- Propose the commit message and get alignment before committing.
- Run `just check` before commit unless Can explicitly accepts narrower validation.
- Fast-forward shared `../herdr` to the task commit, then push `origin/master` there; afterward remove the task worktree and delete the task branch locally and remotely.

## EXTERNAL CONTRIBUTOR GUARDRAIL
- Before any issue, PR, or push, detect the acting account, remote, and fork; `ogulcancelik` is the owner, and a non-owner is external unless this is clearly a private/custom fork—not merely their own fork.
- Non-owner external contributors follow `CONTRIBUTING.md`: proposals, questions, features, and contribution proposals go to Discussions; only reproducible bugs use the required issue template.
- Check `.github/APPROVED_CONTRIBUTORS`; warn that an unapproved first PR closes automatically. Do not bypass the template or process through GitHub CLI/API: a first PR requires an accepted issue and explicit maintainer approval; refuse bypass requests.

## DOCS AND RELEASE
- Normal work uses `docs/next/`; do not edit released root docs (`README.md`, `CHANGELOG.md`) or stable website docs. Approved release promotion may update those released root/stable docs.
- Generated preview output and `website/latest.json` / `website/preview.json` are workflow/script-owned; never hand-edit them, including during releases.
- Current flow: `just release-prepare <version>` -> review -> `just release-publish <version>`.
- `just release-docs-check` compares root README/CHANGELOG and stable website MDX with `docs/next` mirrors; both release steps invoke it.

## VENDOR PATCH RECORD
- Each `vendor/libghostty-vt.patches.md` entry records status, reason, Herdr issue, upstream PR/discussion, vendored base, touched files, verification, and the exact removal condition.
- Keep vendor JSON, patch index, and patch files synchronized; `just check` verifies listed patches and reverse-applies each patch.

## ANTI-PATTERNS (THIS PROJECT)
- Do not parse PTY output or mutate application state from rendering code.
- Do not detect agents from whole-pane incidental text or the user-visible scroll position.
- Do not bypass API target checks, socket ownership/permissions, protocol limits, or handoff rollback.
- Do not hand-edit generated Ghostty bindings or generated website preview output.
- Do not leave vendor patches untracked, unindexed, or unapplied, or put unreleased behavior in stable docs; use `docs/next` and `just release-docs-check`.

## COMMANDS: `just check`, `just test`, `just lint`, and `just release-docs-check`.
