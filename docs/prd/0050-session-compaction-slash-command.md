# PRD-0050: Session Compaction Slash Command

- **Status:** Completed
- **Date:** 2026-05-27
- **Author:** Magi Metal
- **Related:** [PRD-0013](0013-slash-command-parity-clean-slate.md), [PRD-0018](0018-runtime-prompt-template-files.md), [PRD-0033](0033-ai-generated-friendly-session-titles.md), [PRD-0041](0041-full-structured-conversation-history-replay.md), [ADR-0013](../adr/0013-runtime-markdown-prompt-templates.md), [ADR-0022](../adr/0022-session-title-metadata-and-generation-boundary.md), [ADR-0023](../adr/0023-use-full-structured-conversation-replay-for-session-continuity.md), [ADR-0030](../adr/0030-session-compaction-checkpoints.md)
- **Supersedes:** N/A

## Problem Statement

`magi-code` now replays full structured session history and fails clearly when a request would exceed the configured context window. That preserves correctness, but long coding sessions still need a user-controlled way to continue without starting from a blank session.

Users need a `/compact` slash command that creates an explicit hard cutoff in provider-visible session replay. When invoked, `magi-code` should send a separate AI compaction request using the current session's complete turn history and a dedicated compaction prompt, persist the resulting summary, and make future assistant requests include the compaction summary plus only turns after the compaction point. Older pre-compaction turns remain in durable session history and transcript views, but they are no longer included in newer provider payloads.

## User Stories

- As a coding-agent user in a long session, I want to type `/compact` so that I can keep working after the conversation grows too large for full replay.
- As a user relying on prior plans, decisions, files touched, and tool results, I want the compaction summary to preserve enough operational state that the assistant can continue exactly where it left off.
- As a user who values explicit context boundaries, I want successful compaction to create a visible cutoff so that I know older turns are represented only by the generated summary in future provider requests.
- As a user with model preferences, I want compaction to use the active assistant provider/model by default and optionally use a configured compaction provider/model when set.
- As a maintainer, I want compaction to reuse existing provider/auth/session safety boundaries without adding hidden history truncation, credential logging, or provider-visible local telemetry.

## Scope

### In Scope

- Add `/compact` as a user-facing slash command in both classic interactive shell and Mission Control TUI command surfaces, including registry, help/autocomplete, execution, and unknown-command behavior compatibility.
- When `/compact` is entered with an active persisted session, run a separate AI request dedicated to compaction rather than routing `/compact` as a normal assistant prompt.
- Build the compaction request from the current session's complete provider-visible turn history up to the command invocation point, preserving chronological order and structured user/assistant/tool information as much as current replay data allows.
- Use a dedicated bundled markdown prompt file at `prompts/compact.md` for compaction instructions, with the same user override root behavior as other prompt files if implementation can reuse the existing prompt-template loader safely.
- Instruct the compaction model to produce a concise but complete continuation summary that captures user objectives, hard constraints, repository state, files changed or inspected, decisions made, current plan/status, tool results that matter, blockers, verification state, and next steps.
- Persist a successful compaction as an append-only session event that records the sanitized summary, non-secret provider/model provenance, and the cutoff position needed to separate pre-compaction history from post-compaction replay.
- Change future provider request construction so the latest successful compaction acts as a hard replay boundary: provider payloads include the system prompt, the compaction summary, and only provider-visible turns after that compaction event.
- Keep pre-compaction raw session events on disk and available for transcript/history inspection; compaction affects provider replay, not archival retention.
- Default compaction provider/model selection to the current assistant provider/model for the active run.
- Add optional non-secret settings for compaction provider/model override, mirroring the session-title provider/model pattern while keeping `/compact` itself as the explicit trigger.
- Validate compaction settings with actionable sanitized diagnostics: either both override provider and model are configured and non-blank, or neither is configured and the active assistant provider/model is inherited.
- Run compaction requests without tools and without treating generated summaries as normal assistant output from the main conversation turn.
- Fail clearly and leave the session replay boundary unchanged if compaction provider readiness, auth, cancellation, persistence, prompt loading, output validation, or compaction-request context fitting fails.
- Add focused automated tests for command dispatch, prompt loading, provider/model selection, compaction event persistence, replay cutoff behavior, post-compaction request shape, failure no-op behavior, and telemetry/secret exclusion.
- Update README, feature docs, settings examples, and prompt documentation for `/compact`, `prompts/compact.md`, settings, failure modes, and the hard replay cutoff behavior.

### Out of Scope

- Automatic compaction triggered by token thresholds or provider errors.
- Deleting, rewriting, or redacting historical session JSONL events during compaction.
- Multi-stage or chunked compaction of histories that cannot fit in one compaction request.
- Manual editing of compaction summaries in v1.
- Multiple named memories, semantic retrieval, vector storage, or provider-side long-term memory.
- Compacting sessions when session persistence is disabled or no current session exists.
- Changing session-title generation semantics, friendly title metadata, or title prompt behavior.
- Changing tool execution semantics or allowing tools inside the compaction request.
- Guaranteeing that a lossy model-generated summary can perfectly preserve every detail from raw history.

## Acceptance Criteria

- [ ] `/compact` appears in the shared command registry and is discoverable in the interactive surfaces where slash-command help or autocomplete is shown.
- [ ] Entering `/compact` in classic shell or Mission Control TUI starts compaction for the active persisted session and does not submit `/compact` as a normal user prompt to the main assistant run.
- [ ] Entering `/compact` without session persistence or without an active session returns a clear local diagnostic and does not call a provider.
- [ ] The compaction request uses a dedicated compaction prompt loaded from bundled `prompts/compact.md`, with documented user override behavior if supported.
- [ ] The compaction request includes all current provider-visible session history before the compaction command, in chronological order, and does not silently omit older turns to fit a token budget.
- [ ] If the compaction request itself exceeds the selected model's configured context threshold, compaction fails locally with an actionable diagnostic and no replay cutoff is written.
- [ ] By default, the compaction request uses the active assistant provider/model selected for the current session/run.
- [ ] When `compaction.provider` and `compaction.model` settings are both configured and non-blank, `/compact` uses that provider/model instead of the active assistant provider/model.
- [ ] When exactly one compaction override field is configured or either override is blank, `/compact` fails with a sanitized configuration diagnostic and does not partially fall back.
- [ ] Compaction provider/auth resolution follows existing provider boundaries, including OpenAI Codex OAuth-only behavior and custom-provider auth configuration; no API keys, OAuth tokens, bearer headers, auth codes, account IDs, or credential bodies are written to session events, logs, docs, prompts, fixtures, or diagnostics.
- [ ] A successful compaction persists an append-only session event containing the sanitized summary, provider id, model id, timestamp/cutoff metadata, and no raw provider response body beyond the accepted summary.
- [ ] Future provider requests after successful compaction include the latest compaction summary as provider-visible continuity context.
- [ ] Future provider requests after successful compaction exclude provider-visible user/assistant/tool events that occurred before the compaction cutoff, while including provider-visible turns after the cutoff in normal structured order.
- [ ] If multiple compactions exist in one session, future replay uses the latest successful compaction boundary and does not include earlier raw turns or older compaction summaries unless they occur after that latest boundary by design.
- [ ] Transcript/session reading still shows historical pre-compaction events; compaction does not delete or rewrite prior JSONL lines.
- [ ] Compaction failure, cancellation, invalid model/provider/auth state, invalid empty summary, and persistence errors leave the previous replay behavior intact.
- [ ] Mission Control shows clear running/success/failure state for compaction without corrupting active transcript, activity tree, focus state, or terminal restoration.
- [ ] README and feature docs explain what `/compact` does, what it does not do, how it differs from `/new`, how provider/model settings work, where the prompt file lives, and why pre-compaction transcript history remains available but not replayed.
- [ ] Automated verification covers command registry/listing, shell dispatch, TUI command execution state, prompt loading/fallback, settings validation, provider request no-tools shape, session event round-trip, replay cutoff, latest-compaction-wins behavior, no-op failure paths, and local-only telemetry exclusion.

## Technical Surface

- **Command registry and dispatch (`src/commands/mod.rs`, `src/shell/mod.rs`, `src/tui/`):** Add `BuiltInCommand::Compact`, parse `/compact`, expose help/autocomplete, route execution to a compaction workflow, and keep unknown slash-command diagnostics for unsupported variants.
- **Agent/session orchestration (`src/agent/mod.rs`, `src/agent/runner.rs`, CLI/TUI run paths):** Add an explicit compaction path that is separate from normal assistant turns and from session title generation. It should be cancellable, non-tool-enabled, and scoped to the active session.
- **Conversation replay (`src/agent/mod.rs`, `src/context/mod.rs`, `src/sessions/`):** Extend replay construction so the latest successful compaction event defines a provider-visible cutoff. Pre-cutoff raw events are replaced by the compaction summary; post-cutoff events continue to replay as structured items.
- **Session persistence (`src/sessions/mod.rs`):** Add a backward-compatible compaction event kind and helpers to append/read the latest valid compaction summary and cutoff metadata. Existing sessions without compaction events continue full structured replay.
- **Prompt loading (`prompts/compact.md`, `src/agent/prompt.rs` or adjacent prompt loader):** Store default compaction instructions in a bundled markdown file and document any supported `$MC_HOME/prompts/compact.md` override behavior. Keep dynamic turn history supplied by code, not manually embedded in the prompt file.
- **Configuration (`src/config/settings.rs`, `config/example.settings.json`, `docs/features/configuration.md`):** Add optional non-secret `compaction` settings for provider/model override. Default absent settings inherit active assistant provider/model; partial override is invalid.
- **Provider boundary (`src/providers/`, `src/providers/request.rs`):** Build a no-tools provider request for compaction, stream/collect text output, sanitize/validate summary, and reuse existing auth/provider selection rules without credential leakage.
- **Output and TUI state (`src/output.rs`, `src/tui/state/mod.rs`, render/input modules):** Surface compaction running, success, failure, and cancellation states clearly in classic shell and Mission Control without treating the summary as a normal assistant turn unless product UX explicitly chooses to display it.
- **Documentation/tests (`README.md`, `docs/features/commands-and-interfaces.md`, `docs/features/instructions-prompts-skills-and-agents.md`, focused Rust tests):** Document command behavior, settings, prompt location, hard cutoff semantics, and verification coverage.
- **Related ADRs:** [ADR-0030](../adr/0030-session-compaction-checkpoints.md) records the accepted append-only compaction checkpoint and hard replay cutoff architecture. [ADR-0023](../adr/0023-use-full-structured-conversation-replay-for-session-continuity.md) remains the baseline full structured replay contract refined by explicit compaction.

## UX Notes

- `/compact` should feel like an explicit maintenance command, not a chat message. It should show a short status such as `Compacting session…`, then a success message naming that future turns will use the summary boundary.
- Success copy should state the boundary plainly: older turns remain in session history but future provider requests use the compaction summary instead of raw pre-compaction turns.
- Failure copy should be no-drama and actionable: name the failing stage, state that no cutoff was written, and suggest using a larger compaction model, starting a new session, or fixing provider/auth settings.
- The default compaction prompt should prefer operational continuity over prose polish. It should preserve exact user constraints, unresolved tasks, commands run, verification results, file paths, decisions, and current next step.
- The summary may be displayed to the user for auditability, but it should be visually distinct from normal assistant conversation output if shown.

## Open Questions

- Should v1 display the full compaction summary in the transcript by default, or only store it and show a compact success diagnostic?
- Should successful compaction append a synthetic assistant-visible summary message role, a system/developer-style memory item, or a provider-agnostic replay item that serializers map per provider?
- Should implementation require a new ADR for the compaction event and replay cutoff contract before coding starts?
- What exact maximum summary length or token target should the default `prompts/compact.md` request from the model?
- Should `/compact` be allowed while another provider/tool run is active, or should it be blocked until the current run completes?

## Revision History

- 2026-05-27: Status changed to Completed; implementation and execution review passed with `/compact` shipped, documented, and verified.
- 2026-05-27: Status changed to Active; implementation started after plan review PASS.
- 2026-05-27: Draft created.
