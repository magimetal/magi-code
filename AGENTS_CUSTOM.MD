# Agent Custom Notes

- Bang-prefixed bash mode lives in `src/bash_mode.rs`, `src/agent/runner.rs`, classic shell routing in `src/cli/interactive.rs`, and Mission Control submit/render paths in `src/tui/mod.rs` + `src/tui/state/mod.rs` + `src/tui/transcript_cards.rs`.
- Bang-mode is intentionally transient: `run_bash_mode_once` emits `OutputEvent::BashCommand` plus normal bash tool display events, but uses `SessionPersistence::new(None, cwd)` so command, tool calls/results, hook lifecycle, and hook diagnostics are not written to JSONL sessions. CLI/TUI outer error branches must also skip diagnostic persistence for bash-mode errors.
- Focused coverage for this feature includes parser tests (`cargo test bash_mode`), shell auth-bypass tests (`cargo test cli::interactive`), TUI prompt render tests (`cargo test tui::render::prompt`), and TUI submit auth-bypass test `bang_prompt_submit_starts_bash_worker_without_provider_auth`.

## Herdr

- Herdr hook report ordering is keyed by `params.source`. Herdr ignores reports with `seq <= last_seq`, so magi-code Herdr `seq` values must stay process-monotonic across reporter instances that share `custom:magi-code`.
