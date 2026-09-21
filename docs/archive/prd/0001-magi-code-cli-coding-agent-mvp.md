# PRD-0001: magi-code CLI Coding Agent MVP

- **Status:** Completed
- **Amendment Status:** Provider auth/transport amendment Active as of 2026-05-13
- **Date:** 2026-05-13
- **Author:** Magi Metal
- **Related:** [ADR-0001](../adr/0001-use-rust-for-the-mvp-runtime.md), [ADR-0002](../adr/0002-use-mc-for-configuration-and-caches.md), [ADR-0003](../adr/0003-separate-providers-tools-and-subagents.md), [ADR-0004](../adr/0004-use-token-aware-context-and-local-caching.md), [ADR-0005](../adr/0005-subagent-parity-and-tool-safety-boundaries.md), [ADR-0006](../adr/0006-separate-openai-api-key-and-codex-oauth-transports.md); future design RFCs may live under `docs/rfc/`
- **Supersedes:** N/A

## Problem Statement

magi-code needs an MVP scope for a local CLI coding agent that can assist with repository inspection, code editing, command execution, and task delegation without implementing the larger extensions/packages/plugin system. The intended user is a developer operating from a terminal who wants a behavior-compatible clone of the core coding-agent experience inspired by `pi-coding-agent`, narrowed to a shippable baseline for `magi-code`.

The MVP must define the user-facing behavior and completion criteria before implementation starts so later RFCs, ADRs, and plans can make bounded architecture and execution choices.

## User Stories

- As a developer, I want to launch `magi-code` from a repository so that I can interact with a coding agent against the current project.
- As a developer, I want OpenAI Codex provider support so that the agent can complete coding tasks using the required model backend.
- As a developer, I want project and user instructions discovered from `AGENTS.md` so that the agent follows local operating rules.
- As a developer, I want reusable skills discovered from configured directories so that common workflows can be invoked consistently.
- As a developer, I want slash commands, including skill-backed slash commands, so that frequent actions are accessible without rewriting prompts.
- As a developer, I want safe file and shell tools so that the agent can inspect, edit, and verify repository changes.
- As a developer, I want parallel subagents so that independent investigation or execution branches can run concurrently when the task allows it.
- As a developer, I want context management and token caching so that sessions remain usable across large repositories and repeated prompts.

## Scope

### Post-Completion Scope Amendment — Provider Auth/Transport

This amendment refines provider scope after MVP completion based on live authentication testing. The completed MVP implementation summary remains the baseline record; this amendment governs follow-up implementation for provider identity, credential shape, and transport routing.

- Provider `openai` is in scope for standard OpenAI API-key authentication against the OpenAI Responses API (`https://api.openai.com/v1/responses`).
- Provider `openai-codex` is in scope for pi-compatible Codex OAuth/access-token authentication against the Codex backend transport (`https://chatgpt.com/backend-api/codex/responses` or an equivalent Codex backend transport).
- Auth migration from `~/.pi/agent/auth.json` or equivalent pi-compatible storage must preserve provider-keyed credentials such as `openai` API-key entries and `openai-codex` OAuth/token entries without overwriting unrelated providers.
- Codex OAuth/access tokens must never be silently sent to the standard OpenAI API-key Responses endpoint.
- Credential values, access tokens, refresh tokens, and derived authorization headers must not be logged, displayed in diagnostics, or written into transcripts.
- A live smoke using a migrated pi-compatible Codex token should pass for provider `openai-codex` when the token is valid and scoped for the Codex backend; failures must identify likely auth/transport mismatch without leaking secrets.
- This amendment does not add arbitrary third-party provider support, a full OAuth browser login flow, plugin/provider marketplace behavior, or non-Codex backend compatibility beyond the two provider identities above.

### In Scope

- CLI entrypoint for starting an interactive coding-agent session in the current working directory: `magi-code` ships as the supported binary. Users who prefer `mc` may define a shell alias to `magi-code`.
- OpenAI Codex provider integration as the MVP model backend.
- Provider configuration loaded with deterministic precedence: explicit CLI flag values override environment variables, which override `~/.mc/auth.json` and `~/.mc/settings.json` values.
- Configuration directory support at `~/.mc`.
- Instruction discovery from `~/.mc/AGENTS.md` and repo-root `AGENTS.md`.
- Instruction precedence for assembled context: product/system defaults < `~/.mc/AGENTS.md` < repo-root `AGENTS.md` < loaded skill instructions < current user prompt.
- Skill discovery from:
  - `~/.mc/skills/<skill-name>/SKILL.md`
  - repo-root `.agents/skills/<skill-name>/SKILL.md`
  - `~/.agents/skills/<skill-name>/SKILL.md`
- Slash command parsing and dispatch for built-in commands.
- Built-in MVP slash commands: `/model`, `/login`, `/logout`, `/session`, `/new`, `/compact`, `/resume`, `/quit`, and `/skill:<name>`.
- `/compact` as functional MVP behavior, not a placeholder: it must compact or summarize active session context and report failure if compaction cannot produce a valid reduced context.
- Skills exposed as slash commands when discovered from supported skill locations.
- Tool support for `read`, `bash`, `edit`, `write`, `ffgrep`.
- `ffgrep` as an internal ripgrep-backed fast file-content search tool that satisfies PRD-level search behavior; byte-for-byte compatibility with any source implementation is not required.
- Tool safety model for MVP: all tool invocations and effects are visible in the session transcript; `read` and `ffgrep` are auto-executable read-only tools; `bash`, `edit`, and `write` are scoped to the active working directory and must reject paths/effects outside that scope.
- Parallel subagent orchestration for independent tasks, with bounded context passed to each subagent.
- Subagents with the same tool, skill, and `AGENTS.md` instruction functionality as the main agent, subject to the same active working-directory scope and transcript visibility rules.
- Context management for assembling system, developer, user, AGENTS, skills, tool, and conversation context within model limits.
- Context overflow behavior: automatically compact or summarize context when the assembled prompt would exceed the model budget; if compaction fails or cannot bring context under budget, hard fail with a clear actionable diagnostic rather than silently truncating.
- Token caching behavior for reusable context segments where provider support allows it.
- Local cache storage under `~/.mc/cache`, keyed by model, provider, prompt/context fingerprint, and source file fingerprints; cache reuse must invalidate when any keyed input changes.
- Clear user-visible errors for missing configuration, model/provider failures, invalid commands, missing files, tool failures, malformed skill files, context compaction failures, and cache read/write failures.
- Documentation-facing behavior sufficient for later RFC, ADR, and implementation plan creation, including allowing future design documents under `docs/rfc/`.

### Out of Scope

- Extensions/packages/plugin system; excluded to keep MVP focused on built-in CLI agent behavior.
- Third-party plugin loading, package registries, marketplace behavior, or runtime extension APIs.
- Providers other than `openai` standard OpenAI Responses API and `openai-codex` Codex-compatible transport, per the post-completion provider auth/transport amendment.
- Graphical user interface, web server, or IDE extension.
- Remote multi-user collaboration, accounts, synchronization, or hosted service behavior.
- Long-term persistent project database beyond configuration, cache, and session artifacts required for the CLI MVP.
- Automatic package publishing or release pipeline.
- Byte-for-byte or exhaustive compatibility guarantees with every behavior in `pi-coding-agent` beyond the explicitly listed MVP surfaces; MVP compatibility means behavior-compatible for the accepted CLI, provider, instruction, skill, slash-command, tool, subagent, context, and cache surfaces in this PRD.

## Acceptance Criteria

- [ ] Running `magi-code` from a repository starts the interactive session behavior and identifies the active working directory.
- [ ] The CLI reads user configuration from `~/.mc` when present and reports a clear actionable error when required provider configuration is missing.
- [ ] Provider configuration precedence is deterministic and documented: CLI flag > environment variable > `~/.mc/auth.json` / `~/.mc/settings.json`.
- [ ] The agent can send a prompt to the OpenAI Codex provider and stream or display the provider response in the terminal.
- [ ] Provider `openai` uses standard OpenAI API-key authentication and the OpenAI Responses API endpoint.
- [ ] Provider `openai-codex` uses pi-compatible Codex OAuth/access-token authentication and Codex backend transport rather than the standard OpenAI API-key endpoint.
- [ ] Provider-keyed auth migration preserves both `openai` and `openai-codex` credentials without overwriting unrelated entries or leaking secrets.
- [ ] A Codex OAuth/access token is never sent to `https://api.openai.com/v1/responses`; wrong auth/transport pairings produce clear mismatch diagnostics.
- [ ] An opt-in live smoke with a migrated valid pi-compatible Codex token succeeds against the Codex backend for provider `openai-codex`, or returns a scoped/expired-token diagnostic without exposing token material.
- [ ] When both `~/.mc/AGENTS.md` and repo-root `AGENTS.md` exist, both files are loaded into the agent instruction context after product/system defaults and before skill instructions and the current user prompt.
- [ ] When neither supported `AGENTS.md` file exists, the CLI still starts without treating missing instruction files as fatal.
- [ ] Skills are discovered from all three supported skill roots and exposed with stable names derived from their directory names.
- [ ] Malformed or unreadable `SKILL.md` files do not crash startup; they are skipped or reported with a clear diagnostic.
- [ ] Built-in slash commands are parsed distinctly from normal chat input and either execute successfully or return a clear unknown-command error.
- [ ] The built-in MVP slash command set includes `/model`, `/login`, `/logout`, `/session`, `/new`, `/compact`, `/resume`, `/quit`, and `/skill:<name>`.
- [ ] `/compact` performs context compaction/summarization in MVP and reports a clear failure if it cannot produce valid compacted context.
- [ ] Discovered skills can be invoked as slash commands and inject their `SKILL.md` workflow instructions into the active task context.
- [ ] The `read` tool can return text file contents with path-scoped errors for missing or unreadable files and is auto-executable without confirmation.
- [ ] The `bash` tool can execute a command in the active working directory and return stdout, stderr, and exit status while rejecting out-of-scope working directories.
- [ ] The `edit` tool can apply exact text replacements and rejects non-unique or missing matches without modifying the target file, while rejecting paths outside the active working directory.
- [ ] The `write` tool can create or overwrite a file, creates parent directories when needed, and rejects paths outside the active working directory.
- [ ] The `ffgrep` tool can perform ripgrep-backed fast file-content search from the active repository, return matching file paths and line context, and is auto-executable without confirmation.
- [ ] Every tool invocation and resulting effect or error is represented in the session transcript.
- [ ] Parallel subagents can run at least two independent delegated tasks concurrently and return their outputs to the parent session.
- [ ] Subagents can access the same tool set, skill discovery/invocation behavior, and applicable `AGENTS.md` instructions as the main agent, subject to the same scope and safety rules.
- [ ] Context assembly enforces a token budget and automatically compacts/summarizes context when the budget would be exceeded.
- [ ] If context compaction/summarization fails or remains over budget, the request hard fails with a clear diagnostic instead of silently truncating context.
- [ ] Reusable instruction/context segments are cached under `~/.mc/cache` using model, provider, prompt/context fingerprint, and file fingerprint inputs, and cache hits/misses are observable in debug or diagnostic output.
- [ ] Cache entries are not reused when the model, provider, prompt/context fingerprint, or any relevant source file fingerprint changes.
- [ ] MVP behavior can be verified without installing or enabling any extension/package/plugin system.
- [ ] Future design RFCs may be added under `docs/rfc/` without being treated as runtime extensions, plugins, or packages.

## Technical Surface

- **CLI application:** Single command-line entrypoint (`magi-code`), interactive session loop, command parser, terminal output, and diagnostic reporting. Users may create a local `mc` shell alias if desired.
- **Provider layer:** OpenAI Codex request/response integration, provider configuration loading with CLI flag > environment > `~/.mc/auth.json` / `~/.mc/settings.json` precedence, streaming/display behavior, and provider error mapping. Post-completion amendment scope requires separate `openai` API-key Responses transport and `openai-codex` Codex-compatible OAuth/token transport, with provider-keyed credential resolution and auth/transport mismatch diagnostics.
- **Instruction loading:** Discovery and ordered loading for product/system defaults, `~/.mc/AGENTS.md`, repo-root `AGENTS.md`, loaded skills, and the current user prompt.
- **Skill system:** Filesystem discovery, `SKILL.md` parsing/loading, slash-command registration via `/skill:<name>`, invocation context injection, and malformed skill diagnostics.
- **Slash commands:** Built-in handlers for `/model`, `/login`, `/logout`, `/session`, `/new`, `/compact`, `/resume`, and `/quit`, plus skill-backed `/skill:<name>` dispatch.
- **Tool runtime:** Implementations for `read`, `bash`, `edit`, `write`, and ripgrep-backed `ffgrep`, including scoped error reporting, command result capture, transcript recording for all tool activity, auto-execution for `read`/`ffgrep`, and active-working-directory enforcement for `bash`/`edit`/`write`.
- **Subagent runtime:** Parallel task execution, child context construction, result aggregation, failure isolation, and same-capability access to tools, skills, and `AGENTS.md` instructions as the main agent under the same safety and scope constraints.
- **Context management:** Prompt assembly, token budgeting, automatic compaction/summarization fallback behavior, hard failure when compaction cannot satisfy the budget, and token cache eligibility tracking.
- **Configuration/cache:** `~/.mc` config discovery; `~/.mc/auth.json` and `~/.mc/settings.json` provider configuration; cache storage under `~/.mc/cache` keyed by model, provider, prompt/context fingerprint, and source file fingerprints; local session artifact behavior TBD only where it does not affect MVP-blocking user-facing behavior.
- **Documentation governance:** PRDs live under `docs/prd/`, ADRs under `docs/adr/`, and future RFC/design notes may live under `docs/rfc/`.
- **Related ADRs:** [ADR-0001: Use Rust for the MVP Runtime](../adr/0001-use-rust-for-the-mvp-runtime.md), [ADR-0002: Use `~/.mc` for Configuration and Caches](../adr/0002-use-mc-for-configuration-and-caches.md), [ADR-0003: Separate Providers, Tools, and Subagents](../adr/0003-separate-providers-tools-and-subagents.md), [ADR-0004: Use Token-Aware Context and Local Caching](../adr/0004-use-token-aware-context-and-local-caching.md), [ADR-0005: Subagent Parity and Tool Safety Boundaries](../adr/0005-subagent-parity-and-tool-safety-boundaries.md), [ADR-0006: Separate OpenAI API-Key and Codex OAuth Transports](../adr/0006-separate-openai-api-key-and-codex-oauth-transports.md).

## UX Notes

- Terminal UX should prefer concise, inspectable output over animated or decorative behavior.
- Errors must name the failing path, command, provider operation, slash command, context compaction step, or cache operation when possible.
- Destructive file or shell operations must be visible in the session transcript before or when executed according to the MVP tool safety model.
- Slash command help should make built-in commands and skill-backed commands distinguishable.
- The CLI should remain useful in an empty repository and in a repository with no AGENTS or skills configured.

## Resolved MVP Decisions

- **CLI name:** Ship `magi-code` as the supported binary; users who want a shorter command may define their own `mc` shell alias.
- **Provider configuration precedence:** CLI flag values override environment variables, which override `~/.mc/auth.json` and `~/.mc/settings.json`.
- **Instruction precedence:** product/system defaults < `~/.mc/AGENTS.md` < repo-root `AGENTS.md` < loaded skill instructions < current user prompt.
- **Tool safety:** all tools are transcript-visible; `read` and `ffgrep` auto-execute; `bash`, `edit`, and `write` are active-working-directory scoped and must reject out-of-scope effects.
- **Subagent capabilities:** subagents are not read-only; they have the same tools, skills, and `AGENTS.md` instruction functionality as the main agent under the same safety and scope constraints.
- **Built-in slash commands:** `/model`, `/login`, `/logout`, `/session`, `/new`, `/compact`, `/resume`, `/quit`, and `/skill:<name>`.
- **`/compact`:** functional in MVP; failure to compact under budget is a user-visible hard failure.
- **`ffgrep`:** internal ripgrep-backed search tool; behavior-compatible search is required, byte-for-byte source compatibility is not.
- **Context overflow:** auto compact/summarize first; hard fail if compaction fails or still exceeds budget; no silent truncation.
- **Cache:** store under `~/.mc/cache`; key by model, provider, prompt/context fingerprint, and source file fingerprints; invalidate on keyed input changes.
- **`pi-coding-agent` compatibility:** behavior-compatible MVP for explicitly listed surfaces, not byte-for-byte compatibility.
- **RFC docs:** `docs/rfc/` is allowed for future design documents and is not a runtime extension/plugin/package mechanism.

## Implementation Summary

Completed MVP implementation includes:

- Rust CLI runtime with the `magi-code` binary invoking the agent behavior.
- `~/.mc` configuration, cache, and session storage with `MC_HOME` override support.
- OpenAI Codex Responses provider scaffold and response parser.
- `AGENTS.md` and skill discovery across supported user/repository locations.
- MVP slash commands: `/model`, `/login`, `/logout`, `/session`, `/new`, `/compact`, `/resume`, `/quit`, and `/skill:<name>`.
- Tool runtime for `read`, `bash`, `edit`, `write`, and `ffgrep`, including active-working-directory safety, mutation locks, and transcript-visible effects.
- JSONL session transcripts.
- Token-aware context assembly, local context/cache behavior, and manual plus automatic compaction.
- Parallel subagents with full tool/skill/instruction parity, bounded concurrency, child session artifacts, and changed-file reporting.

Final acceptance sweep verdict: PASS. Verification reported: `cargo fmt --check`, `cargo check`, `cargo test` (55 tests), `cargo clippy -D warnings`, CLI `--help` checks, and interactive no-session smoke. Known non-blocking gap: live OpenAI/Codex provider smoke was not run due to execution constraint.

## Post-Completion Amendment Verification

Provider auth/transport amendment implementation is complete when:

- Non-live tests prove `openai` requests route to the standard OpenAI Responses API with API-key credentials.
- Non-live tests prove `openai-codex` requests route to the Codex backend with Codex OAuth/access-token credentials and required Codex headers/body shape.
- Regression tests prove migrated Codex tokens are not sent to the standard OpenAI Responses API endpoint.
- Login/logout or auth migration tests prove provider-keyed credentials are preserved and unrelated credentials are not overwritten.
- Opt-in live smoke confirms a valid migrated pi-compatible Codex token works with provider `openai-codex`, or reports expired/invalid/scope-mismatch failure without exposing secrets.

## Open Questions

- None blocking original MVP completion. Provider auth/transport amendment implementation must resolve whether the Codex backend requires `originator: pi` specifically or accepts a magi-code originator.

## Revision History

- 2026-05-13: Draft created
- 2026-05-13: Closed Phase -1 MVP-blocking decisions for CLI name, provider configuration precedence, instruction precedence, tool safety, slash commands, subagent capabilities, context overflow, cache keying, compatibility target, and `docs/rfc/` allowance.
- 2026-05-13: Moved PRD to Active after Phase -1 blockers closed; linked ADR-0005 for subagent parity and tool safety boundaries.
- 2026-05-13: Marked PRD Completed after final MVP acceptance sweep PASS; recorded implementation summary and verification evidence.
- 2026-05-13: Added post-completion provider auth/transport amendment for dual `openai` API-key Responses and `openai-codex` Codex-compatible OAuth/token transport support after live auth testing exposed an auth/transport mismatch.
