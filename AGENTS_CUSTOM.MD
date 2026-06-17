# Agent Custom Notes

- Ratatui `Paragraph::line_count` in 0.30 requires Cargo feature `unstable-rendered-line-info`; Mission Control transcript row parity depends on this feature plus direct `unicode-segmentation` for byte-offset-preserving grapheme boundaries.
- ffgrep crash prevention: production `src/tools/grep.rs` must stay `rg`-first with bounded Rust fallback only; do not reintroduce an in-process content-search adapter. `fffind` remains local bounded Rust path search via `src/tools/fff.rs`.

- Provider continuation requests can use `ProviderRequest::from_shared_conversation` to reuse base conversation storage; provider body builders must iterate with `conversation_items_iter()` because shared requests do not expose a contiguous `conversation_items()` slice.
- Assistant segment separators inserted between provider tool iterations must flow to `AgentRunOutput.text`, `OutputEvent::AssistantDelta`, and `assistant_chunk` session persistence, but not into `AgentTurnState::current_assistant_segment`; otherwise per-iteration `AssistantComplete` text becomes polluted with the separator.
- Streaming context projection in `src/agent/provider_stream.rs` intentionally tracks pending delta text only, not full assistant text; `force_event_if_changed` flushes pending incremental tokens instead of exact recounting full output.
- Bang-prefixed bash mode lives in `src/bash_mode.rs`, `src/agent/runner.rs`, classic shell routing in `src/cli/interactive.rs`, and Mission Control submit/render paths in `src/tui/mod.rs` + `src/tui/state/mod.rs` + `src/tui/transcript_cards.rs`.
- Bash Mode inline response rendering in `src/tui/transcript_cards.rs` identifies the bash tool response by a linked `bash`/`shell` tool card immediately following a `bash:` transcript entry, so normal assistant-initiated bash tool cards keep the compact preview.
- Bang-mode is intentionally transient: `run_bash_mode_once` emits `OutputEvent::BashCommand` plus normal bash tool display events, but uses `SessionPersistence::new(None, cwd)` so command, tool calls/results, hook lifecycle, and hook diagnostics are not written to JSONL sessions. CLI/TUI outer error branches must also skip diagnostic persistence for bash-mode errors.
- Focused coverage for this feature includes parser tests (`cargo test bash_mode`), shell auth-bypass tests (`cargo test cli::interactive`), TUI prompt render tests (`cargo test tui::render::prompt`), and TUI submit auth-bypass test `bang_prompt_submit_starts_bash_worker_without_provider_auth`.
- Primary-agent prompt title render tests live in `src/tui/render/mod.rs` under `primary_agent_render_tests`; run them by bare test names (`cargo test render_prompt_shows_agent_none_by_default`, `cargo test render_prompt_shows_selected_primary_agent_name`) because `tui::render::tests::...` filters zero tests.
- `src/tui/render/prompt.rs` tests should initialize changed `MissionControlState` fields with struct update syntax; `cargo clippy --all-targets --all-features -- -D warnings` denies `field_reassign_with_default` in test code.

## Reliability repairs

- Shared test process environment mutation guard lives in `src/test_support/env.rs`; tests that call Rust 2024 unsafe `std::env::set_var/remove_var` should hold `crate::test_support::env::env_lock()` and use helper setters/removers or `SavedEnvVar`.
- `tools::tests::ffgrep_rg_with_fake_binary_reports_cleanup_warning_as_failure` verifies cleanup warnings fail via `src/tools/grep.rs::ffgrep_rg_success`; do not require real process cleanup warning on every platform/CI run because process-group cleanup timing is scheduler/OS dependent.
- `src/tui/git.rs::terminate_child_tree` verifies child process group id before group kill and passes `--` to `/bin/kill`; this prevents CI cargo test process-group self-termination (`exit 143`) if cleanup ever observes an unexpected pgid.
- TUI session switching uses tolerant JSONL replay so malformed lines hydrate valid events and surface sanitized warning diagnostics instead of blocking session selection.
- Provider success model-catalog bodies are capped by `MODEL_CATALOG_SUCCESS_BODY_MAX_BYTES`; error bodies remain capped through provider transport redaction helpers.

## Prompt instruction settings

- `settings.json` field `instructions.additional_markdown_paths` flows through `src/cli/mod.rs::run` and `src/test_support/profile_harness.rs::startup_discovery_once` into `instructions::discover_agents_with_additional_markdown`; configured files must be absolute readable UTF-8 `.md` files and are appended after user/repo `AGENTS.md` as `InstructionSourceKind::Configured`.
- Primary and subagent prompt inheritance for startup instructions flows through `src/cli/mod.rs::run` loading `instructions`, then `src/agent/runner.rs::run_provider_once_streaming` building both the primary provider agent and subagent `parent_agent` from that same instruction slice; `src/subagents/worker.rs::child_agent_for_task` clones/appends identity prompts later.

## Context workspace organization

- Context replay tests included from `src/context/tests/replay.rs` should be run by bare test names (for example `cargo test conversation_replay_recovers_stream_idle_timeout_turn_as_summary`); `cargo test context::tests::...` can filter zero tests because nested file modules appear under different compiled paths.
- Context budget/token estimation now lives in `src/context/tokens.rs`; context cache key/fingerprint/material logic lives in `src/context/cache.rs`; `src/context/mod.rs` remains facade plus replay/session reconstruction tests.

## Documentation lifecycle

- ADR-0038 supersedes ADR-0034: current `ffgrep` governance is `rg` first with bounded Rust fallback and no `fff-search` dependency or FFF content-search backend; ADR-0034 is historical only.

- Mission Control mouse wheel scroll uses `RedrawIntent::ScrollOnly`; `src/tui/controller/pacing.rs::should_draw_frame` must draw both `Immediate` and `ScrollOnly`, or scroll changes wait for unrelated events.
- Historical implementation plans may record closure with a near-top `## Status update — YYYY-MM-DD` section when implementation completes; examples include `docs/plans/fff-ffgrep-backend-prototype-plan.md` and `docs/plans/tachyonfx-mission-control-effects-plan.md`.

## Runtime invariants

- Subagent runtime split: `src/subagents/mod.rs` is facade/orchestration, DTO/schema contracts live in `dto.rs`, cwd containment in `cwd.rs`, scheduling/thread lifecycle in `scheduler.rs`, child execution/provider/session/hook behavior in `worker.rs`, and parent-visible activity forwarding in `activity.rs`.

- `~/.mc/state` is used by generated settings schema support: startup writes `src/config/settings.rs::ensure_settings_schema_files` output to `McPaths.state/settings.schema.json`, and `settings.json` gets relative `$schema: "./state/settings.schema.json"` only when missing or already valid. Malformed/non-object/invalid settings are left untouched so existing config errors surface unchanged.

- Config/session state single-writer guard lives in `src/persistence.rs::CrossProcessFileLock`; auth/settings read-modify-write and session JSONL append hold it after existing process-local mutexes to prevent cross-process lost updates while preserving JSON formats.

- Bang-prefixed bash mode spans `src/bash_mode.rs`, `src/agent/runner.rs`, classic shell routing in `src/cli/interactive.rs`, and Mission Control submit/render paths in `src/tui/mod.rs`, `src/tui/state/mod.rs`, and `src/tui/transcript_cards.rs`.
- Bang-mode is intentionally transient: `run_bash_mode_once` emits `OutputEvent::BashCommand` plus normal bash tool display events, but uses `SessionPersistence::new(None, cwd)` so command, tool calls/results, hook lifecycle, and hook diagnostics are not written to JSONL sessions. CLI/TUI outer error branches must also skip diagnostic persistence for bash-mode errors.
- Bash Mode inline response rendering in `src/tui/transcript_cards.rs` depends on a linked `bash`/`shell` tool card immediately following a `bash:` transcript entry; normal assistant-initiated bash tool cards keep compact preview.
- Child agent usage flows from `OutputEvent::ContextUsage` through `src/subagents/activity.rs::SubagentActivitySink`, `src/tui/state/transcript_state.rs::merge_context_usage`, `src/agent/provider_stream.rs`, and `SubagentTaskResult.total_tokens`. Final display must use summary metadata only, not raw child output.
- Completed child task results can enlarge `WorkerEvent::TaskFinished`; keep it boxed if clippy reports `large_enum_variant`.

## Provider and tool boundaries

- GLM5.2 live SSE behavior (confirmed 2026-06-19 via raw capture in `/tmp/glm52-sse-*.txt`): emits `delta.reasoning_content` deltas FIRST as a separate phase (no interleaving with `content`), then either `delta.content` (text answer, `finish_reason:"stop"`) or `delta.tool_calls` (tool use, `finish_reason:"tool_calls"`); tool_calls arrive whole per call with standard OpenAI shape `{id,index,type,function:{name,arguments}}`; usage attaches to the final finish chunk (not a separate usage-only chunk) including `completion_tokens_details.reasoning_tokens`; `delta.role:"assistant"` repeats on many chunks; critically, GLM5.2 re-emits `reasoning_content` before EACH tool iteration in a multi-step turn. The `StreamParser` (`src/providers/stream.rs`) handles all of this correctly with per-request isolation (fresh parser per provider stream attempt in `src/providers/openai_stream.rs`).
- Primary Mission Control reasoning summaries are now grouped into one turn-scoped activity per prompt run via `src/tui/events/mod.rs::TuiOutputSink` using a shared helper in `src/tui/activity.rs::ReasoningSummaryGroup` (id `reasoning/1`, namespaced `run-N/reasoning/1`); repeated `ThinkingSummaryComplete` events update the same node with accumulated detail and label `reasoning summaries ×N`, matching the subagent reasoning grouping pattern in `src/subagents/activity.rs`. Session replay groups reasoning per user turn via `history/reasoning/{n}` IDs in `src/tui/sessions/history.rs` WITHOUT changing JSONL schema. This fixed GLM5.2 multi-step turns fragmenting reasoning into N separate activity roots.
- Tool activity `ActivityEvent::Started` now emits BEFORE `OutputEvent::ToolStarted` in `src/agent/tool_lifecycle.rs::emit_tool_started` so the activity tree node exists before the transcript row link/card is created, reducing lazy-fallback pop and ordering churn.
- Z.ai Coding Plan works through the existing OpenAI-compatible custom provider path: provider id `zai`, base URL `https://api.z.ai/api/coding/paas/v4`, model `glm-5.2`, env var name `ZAI_API_KEY`, and Chat Completions mode (`use_responses_endpoint` absent/false). Do not store the secret in settings or route it through built-in OpenAI Codex/Anthropic/Claude Code providers.

- Z.ai custom provider live smoke (2026-06-14) works through existing OpenAI-compatible Chat Completions path with provider id `zai`, base URL `https://api.z.ai/api/coding/paas/v4`, env var `ZAI_API_KEY`, and explicit model `glm-5.2`; `/models` returned HTTP 200 with OpenAI-style data but sampled ids stopped at `glm-5.1`, while direct `glm-5.2` chat and tool-loop still succeeded.
- Custom provider catalog overrides are provider-scoped via non-secret `custom_providers.<id>.extra_models`; entries are model ids only, augment/dedupe `/models`, and participate in custom catalog cache fingerprints. Use `zai.extra_models = ["glm-5.2"]` until Z.ai `/models` lists it.
- Custom provider model-catalog tests can use any valid `base_url` API root; `OpenAiCompatibleProvider::custom` appends `/models` to that root and settings validation rejects known endpoint URLs (`/responses`, `/models`, `/completions`, `/chat/completions`) without requiring `/v1`.
- Claude Code subscription access is not Anthropic API-key billing: API keys spend API credits, while Claude Code/Agent SDK and magi-code `claude-code` direct HTTP flows use user-managed Claude Code OAuth from approved credential sources; third-party subscription auth still needs Anthropic approval, and Claude Code OAuth must never route into Anthropic API-key provider support.
- Implemented `claude-code` provider path lives under `src/providers/claude_code/`; it uses direct Anthropic-compatible HTTP streaming with Claude Code OAuth from macOS Keychain or `~/.claude/.credentials.json`, refreshes file-sourced OAuth credentials in place, and keeps API-key fallback provider-keyed so subscription OAuth never routes through Anthropic API-key billing.
- Planning note for direct Claude Code HTTP migration (2026-06-16): plan path `docs/plans/claude-code-direct-integration.md`; locked decisions keep `ProviderCredential` shape unchanged, use provider-internal `ClaudeCodeAuth`, make Keychain OAuth refresh read-only for v1, restrict API-key fallback to provider-keyed `auth.json`, and map aliases to `claude-sonnet-4-5-20250929`, `claude-opus-4-8`, and `claude-haiku-4-5-20251001`.
- Tools facade keeps schema/test surface in `src/tools/mod.rs`; runtime state/constructors live in `src/tools/runtime.rs`, result DTOs in `src/tools/result.rs`, and JSON dispatch routing in `src/tools/dispatch.rs`.
- OpenAI provider is split under `src/providers/openai/`: `bodies.rs` owns request body builders, `headers.rs` owns SSE/catalog headers, `compatible.rs` owns custom OpenAI-compatible routing, `codex.rs` owns Codex auth/transport, and `catalog.rs` owns model catalog parsing. Prompt-cache audit source checks must track those split files, not deleted `src/providers/openai.rs`.
- Codex Responses replay keeps raw response-item metadata, but `src/providers/openai/bodies.rs` must sanitize replayed chat-completions-style message items with `role` plus `content:null` to `content:" "`; otherwise switched-model sessions can send invalid `input[n].content:null` to ChatGPT Codex Responses.
- OpenAI retry/no-progress/cancellable stream transport loop lives in `src/providers/openai_stream.rs`; `src/providers/openai/` keeps provider structs, auth, request body construction, headers, and model catalog parsing.
- Provider/subagent cancellation ownership repair batch keeps blocking runtime: provider header/stream workers use named `JoinHandle`s and join only when already finished; subagent scheduler owns worker handles and waits a bounded grace after stall cancellation before annotating results as still shutting down.
- First-class Anthropic API-key provider id is `anthropic`; use `ANTHROPIC_API_KEY` or provider-keyed `auth.json` API-key record. Do not route `OPENAI_API_KEY`, `MC_API_KEY`, `--api-key`, Claude Code subscription OAuth, or Claude credential files into Anthropic Messages API support.

## Mission Control TUI

- Experimental TUI scaffold lives in `src/tui2/mod.rs` behind `--tui-experimental`; it intentionally reuses `crate::tui::{TuiSessionConfig, TuiEvent}` and `crate::tui::terminal::TerminalGuard` in place instead of extracting neutral contracts during Phase 1.
- `src/tui2/mod.rs` vertical comfy-tabs rendering imports `ratatui_core::widgets::StatefulWidget`, so `Cargo.toml` needs direct `ratatui-core = "0.1.0"` alongside `ratatui-comfy-tabs`; transitive presence through `ratatui` is not enough for source imports.
- `--tui-experimental` validation unit tests in `src/cli/mod.rs` use `tui_experimental` in test names so `cargo test -- --nocapture tui_experimental` and `rg 'fn.*tui_experimental' src/cli/mod.rs` find them.
- `OutputEvent` status matching uses current variants: `UserPrompt { text }`, `AssistantComplete { text }`, `ToolStarted { label, .. }`, and `ToolResult { summary, .. }`; there is no `AssistantFinal` or `ToolStarted.summary` variant.

- Mission Control controller boundaries now live under `src/tui/controller/`: `app.rs` owns app loop/actions, `drain.rs` owns TUI event draining/state application, `pacing.rs` owns redraw/input pacing and visual pacer, `git_refresh.rs` owns Git refresh coalescing, and `app_support.rs` owns modal row helpers/startup support.
- TUI submit tests that call `tui_submit_command` directly should pass `CommandRegistry::mvp()`; `CommandRegistry::default()` has no built-ins and will classify slash commands as unsupported/provider prompts.
- TUI Git refresh in `src/tui/mod.rs::refresh_git_pane` already runs on spawned worker threads and ignores stale `TuiEvent::GitRefresh` results by `pending_git_refresh_request_id`; timeout robustness for git subprocesses lives in `src/tui/git.rs::run_bounded_command`.
- Mission Control Git refresh drain handling must apply every `DrainResult.git_refresh_finished` request id before handling `DrainResult.git_refresh`; otherwise same-drain completion plus new refresh can be dropped as already covered, then active state clears with no follow-up.
- When touching Mission Control submit drain path, use `MissionControlApp::handle_git_refresh_drain` so Git completion ids and refresh triggers are processed in the same order as the main TUI loop.
- When touching detail scrolling, use `MissionControlState::detail_body_viewport_rows(total_detail_rows, wrap_width)` for keyboard and mouse scrolling; renderer uses same helper before `detail_render_scroll`.
- When touching activity-tree scrolling, keep keyboard selection visibility through `src/tui/input/mod.rs::KeyViewports.activity_tree.visible_rows`; mouse wheel uses `src/tui/state/mod.rs::scroll_activity_tree_*_by` as viewport-only scroll and must not reset selected activity detail.
- Primary Mission Control reasoning summaries reach TUI as `OutputEvent::ThinkingSummaryComplete` through `src/tui/events/mod.rs::TuiOutputSink`; subagent reasoning Activity nodes are emitted separately in `src/subagents/activity.rs::SubagentActivitySink::emit_reasoning_summary_lines` as `ActivityKind::Assistant` success nodes labeled `reasoning: ...`.
- Primary-agent prompt title render tests live in `src/tui/render/primary_agent_render_tests.rs`; run bare test names such as `cargo test render_prompt_shows_agent_none_by_default` and `cargo test render_prompt_shows_selected_primary_agent_name`.

## Workspace maintenance

- Audit repair planning note: `docs/plans/src-audit-recommended-order-repairs.md` targets Claude Code provider hangs (`src/providers/claude_code/`), provider/subagent cancellation ownership (`src/providers/transport.rs`, `src/subagents/mod.rs`), bounded updater execution (`src/self_update.rs`), stale TUI model catalog status (`src/tui/mod.rs` hardcoded stale false), supply-chain `cargo deny` gate (`docs/adr/0036-add-cargo-deny-supply-chain-ci-gate.md`), session-list cold start (`src/sessions/mod.rs` activity timestamp path), token projection hot paths (`src/agent/provider_stream.rs`, `src/agent/mod.rs`), native/pre-release dependency review, and low pedantic cleanup.
- cargo-deny 0.19.8 has no dedicated lint for native/build-script/proc-macro crates or SemVer pre-release versions; native/pre-release policy is documented in `deny.toml` and `docs/plans/src-audit-recommended-order-repairs.md`, while `cargo deny check --hide-inclusion-graph` enforces advisories, yanked crates, licenses, source registries, wildcards, and duplicate warnings.
- Context budget/token estimation lives in `src/context/tokens.rs`; context cache key/fingerprint/material logic lives in `src/context/cache.rs`; `src/context/mod.rs` remains facade plus replay/session reconstruction tests.
- CPU benchmark history for issue #48 follow-up lives in `docs/features/cpu-benchmark-history.md`; default profiling artifacts stay under `target/profiling/issue-48/`.
- Memory profiling uses `scripts/profile_memory.py`; canonical docs live in `docs/features/memory-usage-profiling.md` and `docs/features/memory-benchmark-history.md`; default artifacts stay under `target/profiling/memory/`.
- Current dependency graph removed the old content-search adapter subtree, so direct dependency duplicate checks should not assume that subtree still exists.
- cargo-deny duplicate hardening uses `multiple-versions = "deny"` plus exact `skip = [{ name = "crate", version = "=x.y.z" }]` entries; cargo-deny 0.19.8 accepts inline TOML comments on skip rows and `cargo deny check --hide-inclusion-graph` stays quiet when stale license allowances are removed.

- Syntect highlighting in `src/rendering/highlight.rs` uses embedded default syntax/theme packdumps only; `Cargo.toml` keeps `syntect` on `default-features = false` with `default-syntaxes`, `default-themes`, and `regex-fancy` to preserve `SyntaxSet::load_defaults_newlines()` / `ThemeSet::load_defaults()` while avoiding `yaml-rust`, plist loaders, and native Oniguruma.
- CI pins Rust toolchain at 1.88.0; `cargo-semver-checks` 0.44.0 has `rust-version: 1.88`, while latest 0.48.0 requires newer rustc, so Public API SemVer install should stay version-pinned unless toolchain policy changes.
- Historical implementation plans may record closure with a near-top `## Status update — YYYY-MM-DD` section when implementation completes.

## Harness and integrations

- Herdr hook report ordering is keyed by `params.source`. Herdr ignores reports with `seq <= last_seq`, so magi-code Herdr `seq` values must stay process-monotonic across reporter instances that share `custom:magi-code`.
- In this harness, full `cargo test --quiet` can consistently fail `subagents::tests::parallel_subagents_stalled_child_returns_failed_result_and_preserves_child_tool_result` at `provider.saw_continuation` while the same test passes in isolation; treat as suite interaction evidence, not proof of session changes.
- Full-suite browser/runtime tests can expose pipe-reader scheduling lag; subprocess pipe-reader timeout lives in `src/tools/process.rs::PIPE_READER_JOIN_TIMEOUT` and affects browser, bash, and hook cleanup warning tolerance.
- In this harness, full `cargo test` can hit broken-pipe output capture while listing many tests; `cargo test --quiet` preserves full-suite verification without truncation failure.
- Claude Code direct HTTP provider now lives under `src/providers/claude_code/`; `MC_CLAUDE_CODE_CREDENTIALS_PATH` is test-only hermetic override that disables Keychain reads and points OAuth-file discovery at a temp credentials file.
