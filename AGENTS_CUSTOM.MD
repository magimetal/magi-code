# Agent Custom Notes

- Bang-prefixed bash mode lives in `src/bash_mode.rs`, `src/agent/runner.rs`, classic shell routing in `src/cli/interactive.rs`, and Mission Control submit/render paths in `src/tui/mod.rs` + `src/tui/render/prompt.rs`.
- Focused coverage for this feature includes parser tests (`cargo test bash_mode`), shell auth-bypass tests (`cargo test cli::interactive`), TUI prompt render tests (`cargo test tui::render::prompt`), and TUI submit auth-bypass test `bang_prompt_submit_starts_bash_worker_without_provider_auth`.

## Browser Tool Planning

- Browser tool reference implementation lives at `/Users/magimetal/Dev/pi/pi-dev-browser`; key files: `extensions/dev-browser-core.ts` for grammar/script generation, `extensions/dev-browser.ts` for tool schema/runtime, `docs/commands.md` for command contract.

## Herdr

- Herdr hook report ordering is keyed by `params.source`. Herdr ignores reports with `seq <= last_seq`, so magi-code Herdr `seq` values must stay process-monotonic across reporter instances that share `custom:magi-code`.
