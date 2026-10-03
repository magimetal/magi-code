# Agent runtime guide

Owns run preparation, prompt/replay projection, provider turns, tools, and continuation.

## Where to look

| Task | Path |
| --- | --- |
| Session, output and request types | `session.rs`, `output.rs`, `run_request.rs`; facade: `../agent.rs` |
| Run orchestration and continuation | `turn_run.rs`, `continuation.rs`, `runner.rs` |
| Tool advertising, prompt cache keys and titles | `tool_advertising.rs`, `prompt_cache_key.rs`, `titles.rs` |
| Selection, auth, tools, hooks, title setup | `runner/preparation.rs` |
| Preflight and continuation compaction | `runner/auto_compaction.rs` |
| Optional early-compaction timing and terminal completion checks | `compaction_timing.rs`, `completion.rs`, `completion_verification.rs` |
| Stream acceptance, incremental context projection and turn state | `provider_stream.rs`, `provider_stream/context_projection.rs`, `turn_state.rs` |
| Tool records and continuation | `tool_lifecycle.rs`, `tool_continuation.rs`, `session_persistence.rs`; hook records and directory context: `tool_lifecycle/{hook_records,subdir_context}.rs` |
| Guarded Code Mode host execution | `code_mode.rs`; sandbox contracts: `../code_mode/AGENTS.md` |
| Prompt additions and directory instructions | `prompt.rs`, `prompt_injections.rs`, `subdir_instructions.rs` |
| Opt-in review context | `prompt_injections.rs`, `../agent.rs`; backend: `../diff_review.rs`, `../diff_review/` |
| Steering, recovery, response rules | `steering.rs`, `recovery.rs` |
| Empty failed-search diagnostics | `tool_result_diagnostics.rs` |

## Local rules

- Resolve the normal-run provider in preparation; construct it through `../providers/factory.rs`. Keep automatic compaction around the existing request loop.
- Preflight token projection is a single-use handoff to the first non-compacted execution. Rebuild/validate current replay and compare the complete projection request before reuse; keep fresh diagnostics and invalidate on provider/session/generation changes.
- Keep stream acceptance in `provider_stream.rs` and terminal partial-text recording in `session_persistence.rs`, not renderers. Accepted assistant text must survive cancellation/failure for replay; a rejected sink delta must not enter accumulated output.
- Deliver steering at continuation boundaries; acknowledge it only after required persistence succeeds.
- Review context requires standalone `#diff-changes` in root user input or consumed steering, never implicit loading or subagent/internal prompts. Include unresolved comments once, without bash, changed code or a file list. Reanchor saved paths without scanning the worktree; report tag failures. Persist expanded prompts; resolving/deleting comments cannot rewrite prior messages.
- Preserve tool call/result identities and order through retries and continuation. Flush assistant completion before the tool phase.
- Persist `execution_effects` alongside each dispatched tool result in the same required append, using dispatch mutation evidence even for partially failed edits. Codex turn context is execution-owned and shared only across requests/retries in that run.
- Code Mode host execution reuses guarded tool lifecycle, hooks, cancellation, and nested session persistence. Sandbox budgets, termination, and execution-evidence contracts live in `../code_mode/AGENTS.md`; do not add a parallel dispatch path here.
- Preserve raw tool content in local output and redact it through session storage. Provider-only exceptions include validated skill references (`../providers/skill_projection.rs`), prompt-injection projection, and empty failed grep/ffgrep diagnostics from stderr then stdout. Never rewrite stored results. Persist protected results as pending before network assessment, then append `ToolResultAssessment` with the same unique result id before delivery. Background session events may appear between those records.
- Requests carrying skill-read provenance rebuild whole projected-request counts before budget checks. Anthropic-family usage calibration compares those projections, never raw suffixes. Claude subscription also enforces the uncalibrated local estimate before dispatch so transport overflow reaches automatic compaction.

## Verification landmarks

`tests/session_replay/`, `tests/cancellation.rs`, and `tests/tools_continuation/` cover ordering and interruption. `runner/tests/` separates provider preparation, primary-agent prompts, compaction policy, preflight and continuation.
