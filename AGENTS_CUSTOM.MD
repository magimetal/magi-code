# Agent Custom Notes

- Bang-prefixed bash mode lives in `src/bash_mode.rs`, `src/agent/runner.rs`, classic shell routing in `src/cli/interactive.rs`, and Mission Control submit/render paths in `src/tui/mod.rs` + `src/tui/state/mod.rs` + `src/tui/transcript_cards.rs`.
- Bash Mode inline response rendering in `src/tui/transcript_cards.rs` identifies the bash tool response by a linked `bash`/`shell` tool card immediately following a `bash:` transcript entry, so normal assistant-initiated bash tool cards keep the compact preview.
- Bang-mode is intentionally transient: `run_bash_mode_once` emits `OutputEvent::BashCommand` plus normal bash tool display events, but uses `SessionPersistence::new(None, cwd)` so command, tool calls/results, hook lifecycle, and hook diagnostics are not written to JSONL sessions. CLI/TUI outer error branches must also skip diagnostic persistence for bash-mode errors.
- Focused coverage for this feature includes parser tests (`cargo test bash_mode`), shell auth-bypass tests (`cargo test cli::interactive`), TUI prompt render tests (`cargo test tui::render::prompt`), and TUI submit auth-bypass test `bang_prompt_submit_starts_bash_worker_without_provider_auth`.
- Primary-agent prompt title render tests live in `src/tui/render/mod.rs` under `primary_agent_render_tests`; run them by bare test names (`cargo test render_prompt_shows_agent_none_by_default`, `cargo test render_prompt_shows_selected_primary_agent_name`) because `tui::render::tests::...` filters zero tests.
- `src/tui/render/prompt.rs` tests should initialize changed `MissionControlState` fields with struct update syntax; `cargo clippy --all-targets --all-features -- -D warnings` denies `field_reassign_with_default` in test code.

## Prompt instruction settings

- `settings.json` field `instructions.additional_markdown_paths` flows through `src/cli/mod.rs::run` and `src/test_support/profile_harness.rs::startup_discovery_once` into `instructions::discover_agents_with_additional_markdown`; configured files must be absolute readable UTF-8 `.md` files and are appended after user/repo `AGENTS.md` as `InstructionSourceKind::Configured`.
- Primary and subagent prompt inheritance for startup instructions flows through `src/cli/mod.rs::run` loading `instructions`, then `src/agent/runner.rs::run_provider_once_streaming` building both the primary provider agent and subagent `parent_agent` from that same instruction slice; `src/subagents/mod.rs::child_agent_for_task` clones/appends identity prompts later.

## Context workspace organization

- Context budget/token estimation now lives in `src/context/tokens.rs`; context cache key/fingerprint/material logic lives in `src/context/cache.rs`; `src/context/mod.rs` remains facade plus replay/session reconstruction tests.

## Documentation lifecycle

- Historical implementation plans may record closure with a near-top `## Status update — YYYY-MM-DD` section when implementation completes; examples include `docs/plans/fff-ffgrep-backend-prototype-plan.md` and `docs/plans/tachyonfx-mission-control-effects-plan.md`.

## Subagent token usage

- Child agent `OutputEvent::ContextUsage` is converted in `src/subagents/mod.rs::SubagentActivitySink` to `ActivityEvent::UsageUpdate` on task activity id; TUI merges it through `src/tui/state/transcript_state.rs::merge_context_usage` and renders compact `ctx %/limit` on `parallel_subagents` live transcript rows.
- Transcript card projection cache tests can use `src/tui/transcript_cards.rs::{reset_project_entry_count_for_test, project_entry_count_for_test}` to prove a cache invalidation reprojects only changed cards.
- Activity-event transcript cache invalidation is targeted in `src/tui/state/activity_state.rs`: linked transcript cards evict only when event id matches linked activity id or related ancestor/descendant id; unrelated activity events must preserve cached transcript cards.
- Completed child agent exact provider usage is summed in `src/agent/provider_stream.rs` into `AgentRunOutput.total_tokens`; `src/subagents/mod.rs` copies it into each `SubagentTaskResult.total_tokens` and aggregate `summary.total_tokens`; final display uses safe summary metadata only, not raw child output.

## Model catalog tests

- Custom provider model-catalog tests must use `base_url` ending in `/v1`; `OpenAiCompatibleProvider::custom` appends `/models` to that API root and settings validation rejects roots without `/v1`.

## Browser Tool Planning

- Browser tool reference implementation lives at `/Users/magimetal/Dev/pi/pi-dev-browser`; key files: `extensions/dev-browser-core.ts` for grammar/script generation, `extensions/dev-browser.ts` for tool schema/runtime, `docs/commands.md` for command contract.

## CPU profiling

- CPU benchmark history for issue #48 follow-up lives in `docs/features/cpu-benchmark-history.md`; default profiling artifacts stay under `target/profiling/issue-48/`.
- Memory profiling parity uses `scripts/profile_memory.py`; canonical docs live in `docs/features/memory-usage-profiling.md` and `docs/features/memory-benchmark-history.md`; default artifacts stay under `target/profiling/memory/`.

## Browser subprocess cleanup

- Full-suite browser/runtime tests can expose pipe-reader scheduling lag; subprocess pipe-reader timeout lives in `src/tools/process.rs::PIPE_READER_JOIN_TIMEOUT` and affects browser, bash, and hook cleanup warning tolerance.

## Herdr

- Herdr hook report ordering is keyed by `params.source`. Herdr ignores reports with `seq <= last_seq`, so magi-code Herdr `seq` values must stay process-monotonic across reporter instances that share `custom:magi-code`.

## Mission Control scroll/input

- Activity detail panel has sticky summary plus scrollable body. Keyboard and mouse detail scrolling must use `MissionControlState::detail_body_viewport_rows(total_detail_rows, wrap_width)`, not full detail text-area rows; renderer uses same helper before `detail_render_scroll`.
- Activity-tree keyboard selection visibility is driven through `src/tui/input/mod.rs::KeyViewports.activity_tree.visible_rows`; mouse-wheel activity scrolling uses `src/tui/state/mod.rs::scroll_activity_tree_*_by` as viewport-only scroll and must not reset selected activity detail.
- In this harness, full `cargo test` can hit broken-pipe output capture while listing many tests; `cargo test --quiet` preserves full-suite verification without truncation failure.

## Release verification

- Subagent tests construct `SubagentTaskResult`/`ParallelSubagentsSummary` directly; when adding fields, update test fixtures and keep `WorkerEvent::TaskFinished` boxed if `cargo clippy -- -D warnings` reports `large_enum_variant` from enlarged result payloads.

## Provider/tool module organization

- Tools facade now keeps schema/test surface in `src/tools/mod.rs`; runtime state/constructors live in `src/tools/runtime.rs`, result DTOs in `src/tools/result.rs`, and JSON dispatch routing in `src/tools/dispatch.rs`.
- OpenAI provider retry/no-progress/cancellable stream transport loop lives in `src/providers/openai_stream.rs`; `src/providers/openai.rs` keeps provider structs, auth, request body construction, headers, and model catalog parsing.

## Source organization maintenance

- Diagnostic profiling harness lives under `src/test_support/profile_harness.rs` and is wired through `#[cfg(test)] mod test_support;`; fixture `include_str!` paths from that directory use `../../scripts/...`.

## Primary reasoning Activity tree

- Primary Mission Control reasoning summaries reach TUI as `OutputEvent::ThinkingSummaryComplete` through `src/tui/events/mod.rs::TuiOutputSink`; subagent reasoning Activity nodes are emitted separately in `src/subagents/mod.rs::SubagentActivitySink::emit_reasoning_summary_lines` as `ActivityKind::Assistant` success nodes labeled `reasoning: ...`.
