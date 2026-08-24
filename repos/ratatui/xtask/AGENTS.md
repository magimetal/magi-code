<!--THIS IS A GENERATED FILE - DO NOT MODIFY DIRECTLY, FOR MANUAL ADJUSTMENTS UPDATE `../AGENTS_CUSTOM.MD`-->
# xtask

Read [`../AGENTS.md`](../AGENTS.md) first.

## OVERVIEW
`xtask` is a private (`publish = false`) Cargo task runner. It keeps workspace command behavior,
feature matrices, toolchain choices, and package exclusions in one Rust implementation.

## STRUCTURE
- `src/main.rs`: Clap entry point, verbosity, `run_cargo`, nightly runner, and traced execution.
- `src/commands.rs`: `Command` enum and dispatch for build, check, test, lint, docs, README, and
  backend tasks.
- `src/commands/`: command-specific implementations, including `backend.rs`, `rdme.rs`, `docs.rs`,
  `format.rs`, and test/check modules.

## WHERE TO LOOK
| Task | Location | Notes |
|------|----------|-------|
| Add or rename a subcommand | `src/commands.rs` | Clap help, aliases, and `Run` dispatch are coupled. |
| Change backend matrices | `src/main.rs`, `src/commands/backend.rs` | Keep Crossterm 0.28/0.29 coverage aligned. |
| Change README generation | `src/commands/rdme.rs` | `PROJECTS` lists generated packages; main `ratatui` is excluded. |
| Change docs/format toolchain | `src/commands/docs.rs`, `format.rs` | Both intentionally use nightly tooling. |
| Change command execution | `src/main.rs` | Preserve tracing and error propagation through `duct`. |

## COMMAND ROUTING
- Backend checks/tests accept `crossterm`, `termion`, or `termwiz`; backend tests run with and
  without layout cache where the current workaround requires it.
- `readme [--check]` loops the package list in `rdme.rs`; edit each package's `src/lib.rs` first.
- `docs [--open]` runs the docs.rs-style `cargo +nightly hack ... docs-rs` path.
- `ci` composes the task runner's lint, build, and test functions; keep that composition here rather
  than copying shell recipes into workflows or crate guides.

## CONVENTIONS
- Add subcommands through the `Command` enum and `Run` trait; use `run_cargo` or
  `run_cargo_nightly`, not ad-hoc process execution.
- Keep `CROSSTERM_COMMON_FEATURES` and `CROSSTERM_VERSION_FEATURES` authoritative for matrix runs.
- Keep help text and visible aliases accurate; they are part of the contributor-facing interface.
- Preserve errors and traced command output so a failed nested Cargo command remains diagnosable.

## ANTI-PATTERNS
- Do not duplicate the root command list or hide command behavior in unrelated workflows.
- Do not weaken checks, swallow failures, or silently change package exclusions.
- Do not add publishing behavior to this private crate or log sensitive command arguments.
