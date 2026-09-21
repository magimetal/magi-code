# magi-code MVP Implementation Plan

- **Status:** Completed (implementation reconciled)
- **Date:** 2026-05-13
- **Completion reconciled:** 2026-05-15
- **Objective:** Historical implementation plan for the phased, Rust-based MVP clone of the core `pi-coding-agent` experience for `magi-code`, excluding extensions/packages/plugin system and other deferred surfaces.
- **Primary PRD:** `docs/prd/0001-magi-code-cli-coding-agent-mvp.md`
- **Architectural decisions:**
  - `docs/adr/0001-use-rust-for-the-mvp-runtime.md`
  - `docs/adr/0002-use-mc-for-configuration-and-caches.md`
  - `docs/adr/0004-use-token-aware-context-and-local-caching.md`
  - `docs/adr/0005-subagent-parity-and-tool-safety-boundaries.md`
  - `docs/adr/0006-separate-openai-api-key-and-codex-oauth-transports.md` — post-completion provider auth/transport refinement
  - `docs/adr/0003-separate-providers-tools-and-subagents.md` — superseded history only; implementation follows ADR-0005
- **Reference implementations:**
  - Source coding-agent: `/Users/magimetal/Dev/_third-party/pi-mono/packages/coding-agent`
  - Subagent inspiration: `/Users/magimetal/Dev/pi/pi-gremlins`

## Post-Implementation Reconciliation

The original MVP implementation is complete. This plan is retained as historical execution record and traceability for PRD-0001/RFC-0001 rather than as an active task queue. Final documented verification for the original MVP was `cargo fmt --check`, `cargo check`, `cargo test` (55 tests), `cargo clippy -D warnings`, both binary `--help` checks, and interactive no-session smoke. Live provider smoke remains opt-in and was not proven by the original MVP completion evidence.

Follow-up provider auth/transport work is governed by PRD-0001's post-completion amendment, ADR-0006, and `docs/plans/openai-codex-compatible-auth-transport-plan.md`; it does not reopen the original MVP implementation plan.

## Research Evidence Baseline

Phase -1 implementation-start decisions are closed. The current plan is based on these observed and inferred evidence sources:

- **Observed:** PRD-0001 is Completed and defines the MVP product scope, acceptance criteria, explicit non-goals, resolved decisions, implementation summary, verification caveat, and allowance for future design RFCs under `docs/rfc/`.
- **Observed:** ADR-0001, ADR-0002, ADR-0004, and ADR-0005 establish Rust runtime, `~/.mc` config/cache roots, token-aware context with local caching, and subagent parity/tool safety boundaries.
- **Observed:** ADR-0005 supersedes ADR-0003; ADR-0003 remains historical context only and must not drive implementation where it conflicts with ADR-0005.
- **Observed:** `docs/prd/README.md` indexes PRD-0001 as Completed; `docs/adr/README.md` indexes ADR-0003 as superseded by ADR-0005 and ADR-0001, ADR-0002, ADR-0004, ADR-0005, and ADR-0006 as Accepted.
- **Observed:** The repository now contains the Rust CLI/runtime implementation, so the phase tasks below are historical traceability rather than pending work.
- **Inferred:** `pi-coding-agent` and `pi-gremlins` references should be treated as compatibility/inspiration baselines, not as an instruction to copy extension/package/plugin surfaces excluded by PRD-0001.

## Phase -1 Closure Evidence

Phase -1 is closed. PRD-0001 is Completed, ADR-0005 is Accepted, ADR-0003 is superseded history, and no MVP-blocking open decisions remain. The original MVP implementation proceeded using the resolved decisions in PRD-0001 and ADR-0005.

Closed decisions include dual CLI names (`mc` and `magi-code`), provider configuration precedence, instruction precedence, cwd-scoped transcript-visible tool safety, exact MVP slash command set, functional `/compact`, deterministic context compaction/failure behavior, cache keying/invalidation, `ffgrep` compatibility scope, full-parity subagents, and `docs/rfc/` as an allowed documentation-only surface. Original MVP work is complete; later provider auth/transport refinement is tracked separately.

## Scope Boundary

Build the MVP surfaces accepted by PRD-0001:

- Rust CLI/runtime.
- `~/.mc` configuration, cache, state, and JSONL session artifacts.
- Interactive session launched from the current working directory.
- OpenAI Codex provider streaming/tool loop.
- `AGENTS.md` discovery from `~/.mc/AGENTS.md` and repository root `AGENTS.md`.
- Skill discovery from the three PRD-defined roots and skill-backed slash commands.
- Built-in MVP slash commands: `/model`, `/login`, `/logout`, `/session`, `/new`, `/compact`, `/resume`, `/quit`, and `/skill:<name>`.
- Built-in tools: `read`, `bash`, `edit`, `write`, `ffgrep`.
- Per-file mutation queue for safe serialized writes/edits.
- Token-aware context assembly, deterministic overflow fallback, and local cache diagnostics.
- Parallel subagents modeled after `pi-gremlins`: batch cap 10, default concurrency 4, isolated child sessions, bounded inherited context, same functionality as the main agent, parent-visible result snapshots, cwd scoping, transcript visibility, and per-file mutation coordination.

Explicitly do not implement extensions/packages/plugin system, rich TUI, RPC, sharing/export/import, OAuth, themes, session tree/fork/clone, package marketplace behavior, third-party provider support, or IDE/web surfaces. `docs/rfc/` is allowed as a documentation-only area; missing RFCs are non-blocking and RFCs are not runtime extension/package/plugin inputs.

## Dependency Order

-1. Governance and decision closure — closed by Active PRD-0001 and Accepted ADR-0005 before implementation start.
0. Repository/Rust foundation.
1. Config, paths, diagnostics, and session persistence.
2. Instruction and skill discovery.
3. Slash command shell and interactive loop.
4. Provider boundary and OpenAI Codex transport.
5. Tool runtime and mutation queue.
6. AgentSession orchestration and tool-call loop.
7. Context budgeting/cache behavior.
8. Parallel subagent orchestration.
9. MVP hardening, acceptance sweep, and documentation alignment.

The order is intentionally boring. Boring systems tend to survive contact with users.

## Phase -1 — Governance and Decision Closure — Closed

### Task -1.1 — Verify MVP start-blocking decisions are closed

- **What:** Treat Phase -1 as complete and use the governance artifacts as the authoritative implementation source. No source implementation is needed before Phase 0; the closure happened in PRD/ADR documentation.
- **References:**
  - `docs/prd/0001-magi-code-cli-coding-agent-mvp.md` Status, Scope, Acceptance Criteria, Resolved MVP Decisions, Open Questions
  - `docs/adr/0001-use-rust-for-the-mvp-runtime.md`
  - `docs/adr/0002-use-mc-for-configuration-and-caches.md`
  - `docs/adr/0004-use-token-aware-context-and-local-caching.md`
  - `docs/adr/0005-subagent-parity-and-tool-safety-boundaries.md`
  - `docs/adr/0003-separate-providers-tools-and-subagents.md` — superseded by ADR-0005; historical reference only
- **Acceptance criteria:**
  - PRD-0001 status is Active.
  - PRD-0001 Open Questions states no blocking MVP implementation-start questions remain.
  - PRD-0001 Resolved MVP Decisions covers CLI names, provider configuration precedence, instruction precedence, tool safety, subagent capabilities, built-in slash commands, `/compact`, `ffgrep`, context overflow, cache keying/invalidation, `pi-coding-agent` compatibility, and `docs/rfc/`.
  - ADR-0005 is Accepted and supersedes ADR-0003 for subagent parity and tool safety boundaries.
  - Implementation tasks below reference active decisions and do not preserve stale blockers.
- **Guardrails:**
  - Do not reopen Phase -1 decisions in implementation unless a material migration, security, or product-scope issue appears; if that happens, stop and create/update PRD/ADR/RFC documentation before coding the changed behavior.
  - Do not use ADR-0003 as controlling authority where ADR-0005 differs.
  - Do not treat `docs/rfc/` as runtime plugin, package, extension, skill, or command-loading surface.
- **Verification:**
  - Manual: re-read PRD-0001, ADR-0005, `docs/prd/README.md`, and `docs/adr/README.md`; confirm the closure evidence above remains true before Phase 0 starts.

### Task -1.2 — Confirm documentation index and cross-link consistency

- **What:** Verify PRD/ADR indexes and cross-links reflect the final pre-implementation decision set.
- **References:**
  - `docs/prd/README.md`
  - `docs/adr/README.md`
  - `docs/prd/0001-magi-code-cli-coding-agent-mvp.md`
  - `docs/adr/0001-use-rust-for-the-mvp-runtime.md`
  - `docs/adr/0002-use-mc-for-configuration-and-caches.md`
  - `docs/adr/0004-use-token-aware-context-and-local-caching.md`
  - `docs/adr/0005-subagent-parity-and-tool-safety-boundaries.md`
  - `docs/adr/0003-separate-providers-tools-and-subagents.md` — superseded history only; implementation follows ADR-0005
- **Acceptance criteria:**
  - `docs/prd/README.md` lists PRD-0001 with the correct title, status, and date.
  - `docs/adr/README.md` lists ADR-0001, ADR-0002, ADR-0004, and ADR-0005 with correct titles, statuses, and dates.
  - PRD-0001 links the accepted ADRs that govern the MVP, or contains a documented reason why cross-links remain pending.
  - ADR-0003 remains indexed as `Superseded by ADR-0005`; ADR-0005 remains indexed as Accepted.
  - `docs/rfc/` is allowed as a documentation surface, and absence of RFC files is non-blocking for implementation start.
- **Guardrails:**
  - Do not silently leave index tables stale after governance updates.
  - Do not treat this implementation plan as a substitute for PRD/ADR cross-linking.
- **Verification:**
  - Manual: compare `docs/prd/README.md` and `docs/adr/README.md` against files present in `docs/prd/` and `docs/adr/`.
  - Manual: inspect PRD-0001 Technical Surface and ADR Related/Context sections for bidirectional or at least discoverable cross-references.

## Phase 0 — Repository and Runtime Foundation

### Task 0.1 — Create Rust workspace and CLI crate

- **What:** Initialize the empty repository as a Rust CLI project with dual CLI entrypoints (`mc` and `magi-code`) that invoke the same runtime, plus internal modules for CLI, config, providers, tools, sessions, context, skills, commands, and subagents.
- **References:**
  - `docs/adr/0001-use-rust-for-the-mvp-runtime.md`
  - `docs/prd/0001-magi-code-cli-coding-agent-mvp.md` Technical Surface: CLI application
  - Reference: `/Users/magimetal/Dev/_third-party/pi-mono/packages/coding-agent/src/cli.ts`
  - Reference: `/Users/magimetal/Dev/_third-party/pi-mono/packages/coding-agent/src/main.ts`
- **Acceptance criteria:**
  - `cargo run -- --help` prints usable CLI help.
  - Both binary entrypoints, `mc` and `magi-code`, invoke the same runtime behavior and are documented in help/installation notes.
  - Running from any directory captures and displays the active working directory.
  - Module boundaries exist for providers, tools, subagents, sessions, context, skills, and commands; no plugin loader exists.
- **Guardrails:**
  - Do not add extension/package/plugin APIs.
  - Do not implement rich TUI; keep terminal output simple and inspectable.
  - Do not couple provider transport directly to tool execution.
- **Verification:**
  - `cargo check`
  - `cargo test`
  - `cargo run -- --help`
  - Manual: run from repository root and a nested directory; confirm active cwd is shown.

### Task 0.2 — Add project quality gates

- **What:** Add baseline formatting, linting, and test commands plus a small test fixture structure for CLI/config/tool/session integration tests.
- **References:**
  - `docs/adr/0001-use-rust-for-the-mvp-runtime.md` Verification
  - `docs/prd/0001-magi-code-cli-coding-agent-mvp.md` Acceptance Criteria
- **Acceptance criteria:**
  - `cargo fmt --check`, `cargo clippy --all-targets -- -D warnings`, and `cargo test` are documented as standard checks.
  - Test fixtures can create isolated temporary repositories and isolated temporary `MC_HOME`/home-directory equivalents.
- **Guardrails:**
  - Do not require live provider credentials for default test suite.
  - Do not write tests that depend on developer machine global `~/.mc`.
- **Verification:**
  - `cargo fmt --check`
  - `cargo clippy --all-targets -- -D warnings`
  - `cargo test`

## Phase 1 — Config, Paths, Diagnostics, and JSONL Sessions

### Task 1.1 — Implement `~/.mc` path resolution and configuration loading

- **What:** Implement centralized path resolution for `~/.mc`, optional config loading, cache/state directory creation, and clear missing-provider diagnostics.
- **References:**
  - `docs/adr/0002-use-mc-for-configuration-and-caches.md`
  - PRD acceptance: reads user configuration from `~/.mc`; actionable error when provider config is missing.
  - Reference: `/Users/magimetal/Dev/_third-party/pi-mono/packages/coding-agent/src/config.ts`
  - Reference: `/Users/magimetal/Dev/_third-party/pi-mono/packages/coding-agent/src/core/settings-manager.ts`
- **Acceptance criteria:**
  - Config root defaults to `~/.mc` and can be overridden in tests without touching the real home directory.
  - Missing optional directories do not crash startup.
  - Missing required provider configuration returns an actionable error naming the missing source.
  - Config/cache/state path resolution is covered by unit tests.
- **Guardrails:**
  - Do not store plaintext credentials unless a later decision explicitly accepts it.
  - Keep path resolution centralized to preserve future platform-specific migration options.
- **Verification:**
  - `cargo test config paths diagnostics`
  - Manual: run with no config and confirm a clear provider setup error appears only when a model call is attempted or provider validation is requested.

### Task 1.2 — Implement session artifacts as JSONL under `~/.mc/sessions`

- **What:** Persist session events as append-only JSONL under `~/.mc/sessions` including user input, assistant output, tool requests/results, diagnostics, context-cache stats, and subagent snapshots.
- **References:**
  - PRD Technical Surface: configuration/cache and local session artifact behavior
  - Research baseline: JSONL sessions
  - Reference: `/Users/magimetal/Dev/_third-party/pi-mono/packages/coding-agent/src/core/session-manager.ts`
  - Reference docs: `/Users/magimetal/Dev/_third-party/pi-mono/packages/coding-agent/docs/session-format.md`
- **Acceptance criteria:**
  - New interactive sessions create a JSONL file under `~/.mc/sessions`.
  - Each event has a stable type, timestamp, session id, cwd, and payload.
  - Corrupt session files are reported with path-scoped diagnostics and do not corrupt other sessions.
- **Guardrails:**
  - Do not implement session tree, fork, clone, export, import, or sharing in the MVP.
  - Do not store provider secrets in session artifacts.
- **Verification:**
  - `cargo test session jsonl`
  - Manual: start a session, send one message, exit, inspect JSONL event sequence.

## Phase 2 — Instruction and Skill Discovery

### Task 2.1 — Implement deterministic `AGENTS.md` discovery and ordering

- **What:** Load user and repo instructions from `~/.mc/AGENTS.md` and repo-root `AGENTS.md` into the agent instruction context.
- **References:**
  - PRD acceptance: both files loaded in deterministic documented order; missing files non-fatal.
  - `docs/adr/0004-use-token-aware-context-and-local-caching.md`
  - Reference: `/Users/magimetal/Dev/_third-party/pi-mono/packages/coding-agent/src/core/resource-loader.ts`
  - Reference: `/Users/magimetal/Dev/_third-party/pi-mono/packages/coding-agent/src/core/system-prompt.ts`
- **Acceptance criteria:**
  - Deterministic order is documented in code and CLI diagnostics. Recommended order: system/developer defaults, user `~/.mc/AGENTS.md`, repo-root `AGENTS.md`, then task/skill instructions.
  - Missing instruction files are skipped without fatal error.
  - Loaded instruction paths are visible in debug/diagnostic output.
  - Tests cover user-only, repo-only, both, neither, and unreadable file cases.
- **Guardrails:**
  - Do not recursively search arbitrary nested `AGENTS.md` files unless a later requirement adds it.
  - Do not silently reorder instructions based on filesystem traversal.
- **Verification:**
  - `cargo test agents instructions`
  - Manual: create user/repo `AGENTS.md`, run diagnostic command, confirm order and content inclusion.

### Task 2.2 — Implement skill discovery and malformed skill diagnostics

- **What:** Discover `SKILL.md` files from the PRD-defined roots and expose valid skills with stable command names derived from directory names.
- **References:**
  - PRD acceptance: skills discovered from all three roots; malformed/unreadable files do not crash startup.
  - Reference: `/Users/magimetal/Dev/_third-party/pi-mono/packages/coding-agent/src/core/skills.ts`
  - Reference docs: `/Users/magimetal/Dev/_third-party/pi-mono/packages/coding-agent/docs/skills.md`
- **Acceptance criteria:**
  - Supported roots: `~/.mc/skills/<skill-name>/SKILL.md`, repo-root `.agents/skills/<skill-name>/SKILL.md`, `~/.agents/skills/<skill-name>/SKILL.md`.
  - Skill names are stable, collision behavior is deterministic and documented.
  - Malformed/unreadable skill files are skipped or reported with path-scoped diagnostics.
  - Valid skills can be listed before provider access is required.
- **Guardrails:**
  - Do not load executable code from skill directories.
  - Do not implement packages/extensions/plugin semantics for skills.
- **Verification:**
  - `cargo test skills discovery malformed collisions`
  - Manual: create one skill in each root; confirm all appear in `/skill:<name>` discovery diagnostics, `/session`, or another supported MVP command output.

## Phase 3 — Slash Commands and Interactive Session Shell

### Task 3.1 — Implement interactive line loop and command parser

- **What:** Implement a simple terminal loop that distinguishes slash commands from normal chat input and routes built-in commands without requiring provider calls.
- **References:**
  - PRD acceptance: built-in slash commands parsed distinctly; unknown-command errors are clear.
  - Reference: `/Users/magimetal/Dev/_third-party/pi-mono/packages/coding-agent/src/core/slash-commands.ts`
  - Reference: `/Users/magimetal/Dev/_third-party/pi-mono/packages/coding-agent/src/modes/print-mode.ts`
- **Acceptance criteria:**
  - Normal chat input is appended to the active session and passed to the agent runtime.
  - Slash input is parsed into command name and arguments.
  - Built-in MVP commands are exactly `/model`, `/login`, `/logout`, `/session`, `/new`, `/compact`, `/resume`, `/quit`, and `/skill:<name>`.
  - `/compact` triggers functional compaction/summarization of active session context and reports a clear hard failure if valid reduced context cannot be produced.
  - Unknown commands return a clear diagnostic and do not become model prompts.
- **Guardrails:**
  - Do not build a rich TUI or theme system.
  - Do not implement import/export/share commands.
- **Verification:**
  - `cargo test slash_commands interactive_parser`
  - Manual: run CLI; verify `/model`, `/login`, `/logout`, `/session`, `/new`, `/compact`, `/resume`, `/quit`, `/skill:<name>`, unknown command, and normal prompt behavior.

### Task 3.2 — Wire skill-backed slash commands

- **What:** Register discovered skills as slash commands that inject the selected `SKILL.md` workflow instructions into the active task context.
- **References:**
  - PRD acceptance: skills exposed as slash commands and inject workflow instructions.
  - Reference: `/Users/magimetal/Dev/_third-party/pi-mono/packages/coding-agent/test/skills.test.ts`
  - Reference: `/Users/magimetal/Dev/_third-party/pi-mono/packages/coding-agent/test/sdk-skills.test.ts`
- **Acceptance criteria:**
  - `/skill:<name> optional user text` creates a task context containing the skill instructions and user arguments.
  - Skill-backed command names remain distinguishable from built-in slash commands.
  - Built-in command names win or collision behavior is explicitly documented and tested.
- **Guardrails:**
  - Do not execute arbitrary scripts from skills.
  - Do not mutate global skill files during invocation.
- **Verification:**
  - `cargo test skill_slash_commands context_injection`
  - Manual: invoke a fixture skill and inspect diagnostic/session JSONL event showing injected skill path and context marker.

## Phase 4 — Provider Boundary and OpenAI Codex Streaming

### Task 4.1 — Define provider trait and mock provider tests

- **What:** Define provider contracts for prepared requests, streaming events, tool-call requests, errors, token/cache metadata, and model configuration.
- **References:**
  - `docs/adr/0004-use-token-aware-context-and-local-caching.md`
  - `docs/adr/0005-subagent-parity-and-tool-safety-boundaries.md`
  - `docs/adr/0003-separate-providers-tools-and-subagents.md` — superseded history only; implementation follows ADR-0005
  - PRD Technical Surface: Provider layer
  - Reference: `/Users/magimetal/Dev/_third-party/pi-mono/packages/coding-agent/src/core/model-registry.ts`
  - Reference: `/Users/magimetal/Dev/_third-party/pi-mono/packages/coding-agent/src/core/model-resolver.ts`
- **Acceptance criteria:**
  - Agent runtime can use a mock provider without network access.
  - Provider errors map to clear user-facing diagnostics.
  - Provider boundary accepts prepared context and does not perform repository discovery or cache mutation directly.
- **Guardrails:**
  - Do not add providers beyond OpenAI Codex in MVP implementation.
  - Do not let provider implementations directly execute local tools.
- **Verification:**
  - `cargo test providers mock_provider error_mapping`

### Task 4.2 — Implement OpenAI Codex provider streaming/tool-call transport

- **What:** Implement the OpenAI Codex provider client using configuration from `~/.mc` and/or environment variables using the resolved PRD-0001 precedence: CLI flag values > environment variables > `~/.mc/auth.json` / `~/.mc/settings.json`.
- **References:**
  - PRD acceptance: agent sends prompt to OpenAI Codex provider and streams/displays response.
  - Research baseline: OpenAI Codex provider streaming/tool loop.
  - Reference probe: `/Users/magimetal/Dev/_third-party/pi-mono/packages/coding-agent/test/sdk-codex-cache-probe-tool-loop.ts`
  - Reference docs: `/Users/magimetal/Dev/_third-party/pi-mono/packages/coding-agent/docs/providers.md`
- **Acceptance criteria:**
  - A prompt can be sent to the configured provider and streamed/displayed in the terminal.
  - Missing/invalid credentials produce actionable diagnostics without panic.
  - Provider tool-call events are converted into runtime tool requests, not executed inside provider code.
  - Provider cache hit/miss metadata, if exposed, is passed through to diagnostics/session events.
- **Guardrails:**
  - Do not hardcode credentials.
  - Do not require provider access for unit tests; isolate live tests behind an explicit opt-in.
- **Verification:**
  - `cargo test openai_provider -- --ignored` for opt-in live tests.
  - `cargo test providers transport_errors` for mocked HTTP/error cases.
  - Manual: run with valid credentials; send a prompt; confirm streamed output.

## Phase 5 — Tool Runtime and File Mutation Queue

### Task 5.1 — Implement `read`, `bash`, `ffgrep` tools

- **What:** Implement read-only and command-execution tools with path/command-scoped results.
- **References:**
  - PRD acceptance: `read`, `bash`, `ffgrep` behavior.
  - `docs/adr/0005-subagent-parity-and-tool-safety-boundaries.md`
  - `docs/adr/0003-separate-providers-tools-and-subagents.md` — superseded history only
  - Reference: `/Users/magimetal/Dev/_third-party/pi-mono/packages/coding-agent/test/tools.test.ts`
  - Reference: `/Users/magimetal/Dev/_third-party/pi-mono/packages/coding-agent/src/core/bash-executor.ts`
- **Acceptance criteria:**
  - `read` returns text file contents and clear missing/unreadable path errors.
  - `bash` executes in active cwd and returns stdout, stderr, and exit status.
  - `ffgrep` searches from active repo/cwd and returns matching paths with line context.
  - Tool calls and results are recorded in session JSONL.
- **Guardrails:**
  - Do not silently run shell commands outside active cwd unless explicitly configured.
  - Do not implement arbitrary network/browser tools in MVP.
  - Do not hide nonzero shell exits.
- **Verification:**
  - `cargo test tools read bash ffgrep`
  - Manual: ask agent/runtime diagnostic to read a file, run `pwd`, and search fixture content.

### Task 5.2 — Implement `edit`, `write`, and per-file mutation queue

- **What:** Implement exact-replacement editing, file writes with parent directory creation, and serialized per-file mutation to avoid concurrent edit races.
- **References:**
  - PRD acceptance: `edit` rejects non-unique/missing matches without modifying target; `write` creates/overwrites and creates parents.
  - Research baseline: per-file mutation queue.
  - Reference: `/Users/magimetal/Dev/_third-party/pi-mono/packages/coding-agent/test/file-mutation-queue.test.ts`
  - Reference: `/Users/magimetal/Dev/_third-party/pi-mono/packages/coding-agent/test/edit-tool-legacy-input.test.ts`
- **Acceptance criteria:**
  - `edit` applies exact text replacements only when each match is unique and non-overlapping.
  - `edit` failure leaves target file unchanged.
  - `write` creates parent directories and overwrites only the requested path.
  - Concurrent edits/writes to the same file are serialized; different files may proceed independently.
  - Mutation outcomes are recorded in session JSONL.
- **Guardrails:**
  - Do not use fuzzy edits for MVP.
  - Do not allow partial write success to masquerade as success.
  - Do not bypass the mutation queue from subagents.
- **Verification:**
  - `cargo test tools edit write mutation_queue`
  - Manual: run concurrent edit fixture; confirm deterministic final file content.

## Phase 6 — AgentSession Orchestration and Tool Loop

### Task 6.1 — Implement `AgentSession` lifecycle

- **What:** Build the central runtime path: args/config/resources/session/model/tools -> `AgentSession` -> mode/interactive runner.
- **References:**
  - Research baseline: `args -> settings/resources/session/model/tools -> AgentSession -> mode runner`
  - `docs/adr/0005-subagent-parity-and-tool-safety-boundaries.md`
  - `docs/adr/0003-separate-providers-tools-and-subagents.md` — superseded history only
  - Reference: `/Users/magimetal/Dev/_third-party/pi-mono/packages/coding-agent/src/core/agent-session.ts`
  - Reference: `/Users/magimetal/Dev/_third-party/pi-mono/packages/coding-agent/src/core/agent-session-runtime.ts`
- **Acceptance criteria:**
  - Session startup assembles config, instructions, skills, tools, provider, context manager, and persistence.
  - User prompts produce provider requests using the active context.
  - Provider responses, tool calls, tool results, errors, and final assistant messages are streamed/displayed and persisted.
  - Runtime boundaries allow provider, tool runtime, and subagent orchestrator to be tested independently.
- **Guardrails:**
  - Do not reintroduce monolithic provider/tool coupling.
  - Do not implement session tree/fork/clone.
- **Verification:**
  - `cargo test agent_session lifecycle tool_loop`
  - Manual: run a mock-provider scripted session that requests `read` then returns a final answer.

### Task 6.2 — Add error handling and diagnostic consistency

- **What:** Normalize diagnostics for missing config, provider failures, invalid commands, missing files, tool failures, malformed skills, context overflow, and subagent failures.
- **References:**
  - PRD acceptance: clear user-visible errors for listed failure classes.
  - Reference: `/Users/magimetal/Dev/_third-party/pi-mono/packages/coding-agent/src/core/diagnostics.ts`
- **Acceptance criteria:**
  - Each PRD-listed error class has a stable diagnostic code/category and human-readable message.
  - Diagnostics name the failing path, command, provider operation, slash command, or subagent id when possible.
  - Tests assert both machine category and user-facing message fragments.
- **Guardrails:**
  - Do not expose secrets in diagnostics.
  - Do not swallow errors to preserve a clean-looking terminal.
- **Verification:**
  - `cargo test diagnostics error_mapping`
  - Manual: trigger missing config, unknown command, missing file, and malformed skill errors.

## Phase 7 — Token-Aware Context and Local Cache

### Task 7.1 — Implement deterministic context assembly and budget enforcement

- **What:** Assemble system/developer defaults, user/repo AGENTS, selected skills, tool definitions, conversation history, and relevant cache/context segments within a configured token budget.
- **References:**
  - `docs/adr/0004-use-token-aware-context-and-local-caching.md`
  - PRD acceptance: context assembly enforces token budget and deterministic fallback when exceeded.
  - Reference: third-party coding-agent compaction design document (historical source path omitted to avoid confusion with this repo's `prompts/compact.md` filename contract)
  - Reference tests: `/Users/magimetal/Dev/_third-party/pi-mono/packages/coding-agent/test/agent-session-compaction.test.ts`
- **Acceptance criteria:**
  - Context order is deterministic and tested.
  - Token estimation is model-aware when available and conservative otherwise.
  - Overflow behavior is deterministic: preserve system/developer/AGENTS/active skill/tool definitions/latest user prompt, compact or summarize older conversation with a recorded diagnostic, and hard fail clearly if the result still exceeds budget. No silent truncation.
  - Context budget stats are recorded in debug/session diagnostics.
- **Guardrails:**
  - Do not let providers own repository/context selection policy.
  - Do not silently drop user-visible instructions without diagnostics.
- **Verification:**
  - `cargo test context budget ordering overflow`
  - Manual: run a fixture session exceeding a low token budget; confirm deterministic compaction/summarization, no silent truncation, and clear diagnostic output.

### Task 7.2 — Implement local reusable context cache

- **What:** Cache stable reusable context segments under `~/.mc/cache` with source identifiers and freshness metadata.
- **References:**
  - `docs/adr/0002-use-mc-for-configuration-and-caches.md`
  - `docs/adr/0004-use-token-aware-context-and-local-caching.md`
  - PRD acceptance: cache hits/misses observable in debug/diagnostic output.
- **Acceptance criteria:**
  - Cache entries include source path/id, fingerprint or mtime metadata, token estimate, provider/model eligibility metadata, and serialized segment content or summary.
  - Cache hits and misses are visible in debug/diagnostics and session JSONL.
  - Source changes invalidate stale entries before reuse.
  - Cache logic is provider-independent; provider-specific cache metadata is attached only at the boundary.
- **Guardrails:**
  - Do not cache secrets or raw credential material.
  - Do not reuse cache entries when source freshness cannot be verified.
- **Verification:**
  - `cargo test context_cache hits misses invalidation`
  - Manual: run repeated prompt over same AGENTS/skill fixture; confirm first miss, second hit, edit source, then miss/invalidate.

## Phase 8 — Parallel Subagents

### Task 8.1 — Implement subagent task contract and isolated child sessions

- **What:** Implement subagent task units with bounded inherited context, isolated child session ids/artifacts, and parent-visible result snapshots.
- **References:**
  - PRD acceptance: at least two independent delegated tasks run concurrently and return outputs.
  - `docs/adr/0005-subagent-parity-and-tool-safety-boundaries.md`
  - `docs/adr/0003-separate-providers-tools-and-subagents.md` — superseded history only
  - Research baseline: pi-gremlins-style isolated sessions/result snapshots.
  - Inspiration: `/Users/magimetal/Dev/pi/pi-gremlins/docs/prd/0002-pi-gremlins-v1-sdk-rewrite.md`
  - Inspiration: `/Users/magimetal/Dev/pi/pi-gremlins/extensions/pi-gremlins/index.ts`
- **Acceptance criteria:**
  - Parent can delegate a list of independent subagent tasks through runtime API/tool-call path.
  - Each child has an isolated session artifact and bounded copied context.
  - Each child uses the same provider/config/context mechanisms, all configured tools, all discoverable skills, and applicable `AGENTS.md` instruction loading as the main agent unless explicitly narrowed by delegated task context.
  - Each child result snapshot includes task id, status, summary/output, diagnostics, artifact references, and changed-file summaries when mutations occur.
  - Child failures do not crash parent session.
- **Guardrails:**
  - Do not share mutable conversation state between child sessions.
  - Do not make subagents read-only or reduced-capability by default; any narrowing must be explicit in delegated task context.
  - Do not give subagents extra tools beyond the approved main-agent runtime tools.
  - Do not implement overlay viewer, side chat UI, or extension-controlled gremlins.
- **Verification:**
  - `cargo test subagents isolated_sessions result_snapshots failure_isolation`
  - Manual: run a mock-provider parent that delegates one inspection and one allowed write; inspect parent and child JSONL files for parity, cwd scoping, transcript visibility, changed-file summary, and result aggregation.

### Task 8.2 — Add bounded concurrency controls

- **What:** Enforce batch cap 10 and default concurrency 4 for subagent batches, with clear diagnostics when limits are hit.
- **References:**
  - Research baseline: batch cap 10/default concurrency 4.
  - PRD acceptance: parallel subagents can run at least two independent tasks concurrently.
  - Inspiration: `/Users/magimetal/Dev/pi/pi-gremlins/docs/plans/pi-gremlins-v1-sdk-rewrite.md`
- **Acceptance criteria:**
  - Default concurrent child execution limit is 4.
  - Batch size above 10 is rejected or truncated by explicit policy with diagnostics; recommended: reject and ask caller to split the batch.
  - Tests prove at least two child tasks run concurrently, full-parity tool access obeys cwd scoping, mutation queue coordination is used for writes/edits, and failures are isolated.
  - Parent transcript shows aggregate progress and final snapshot list.
- **Guardrails:**
  - Do not run unbounded child tasks.
  - Do not bypass file mutation queue for child writes/edits.
- **Verification:**
  - `cargo test subagents concurrency limits batch_cap`
  - Manual: run 2-task, 4-task, and 11-task mock batches; confirm concurrency, limit behavior, parent transcript aggregation, and per-file mutation queue behavior for child writes.

## Phase 9 — MVP Acceptance Sweep and Documentation Alignment

### Task 9.1 — Build PRD acceptance matrix tests

- **What:** Add an automated or semi-automated acceptance matrix mapping every PRD-0001 acceptance criterion to unit, integration, live, or manual verification.
- **References:**
  - `docs/prd/0001-magi-code-cli-coding-agent-mvp.md` Acceptance Criteria
  - Accepted ADRs `docs/adr/0001`, `0002`, `0004`, and `0005`, plus superseded ADR-0003 only as historical context
- **Acceptance criteria:**
  - Every PRD checkbox has a named verification path.
  - Tests cover no-extension/no-plugin assumptions.
  - Live provider checks are isolated and documented separately from default CI/local checks.
- **Guardrails:**
  - Do not mark live-provider criteria as default-test verified unless credentials are actually required and present.
  - Do not broaden MVP scope to close acceptance gaps; update PRD/ADR/plan through governance if scope changes.
- **Verification:**
  - `cargo test`
  - `cargo fmt --check`
  - `cargo clippy --all-targets -- -D warnings`
  - Manual acceptance matrix review against PRD-0001.

### Task 9.2 — End-to-end MVP smoke scenarios

- **What:** Verify representative user flows from empty repo through provider/tool/subagent/context/cache behavior.
- **References:**
  - PRD User Stories and Acceptance Criteria
  - ADR-0001, ADR-0002, ADR-0004, and ADR-0005 Verification sections
- **Acceptance criteria:**
  - Scenario A: start in empty repo with no AGENTS/skills; `/session` or `/model` works without provider access; missing provider config is actionable when provider use is required.
  - Scenario B: load user and repo `AGENTS.md`; list diagnostics showing deterministic order.
  - Scenario C: discover skills from all three roots; invoke one skill as slash command.
  - Scenario D: mock provider requests `read`, `bash`, `edit`, `write`, and `ffgrep`; session records all events.
  - Scenario E: low token budget triggers deterministic overflow fallback and cache diagnostics.
  - Scenario F: two full-parity subagents run concurrently, can use the same approved tools/skills/AGENTS/config/context mechanisms as the main agent, return result snapshots, coordinate writes through the mutation queue, and parent continues after one child failure.
  - Scenario G: live OpenAI Codex provider streams a simple response when explicitly enabled.
- **Guardrails:**
  - Do not require the live provider scenario for offline development success.
  - Do not include extension/package/plugin setup in any smoke scenario.
- **Verification:**
  - `cargo test e2e_mock`
  - `cargo test -- --ignored live_openai` only with credentials.
  - Manual smoke run checklist for scenarios A-G.

## Validation Strategy

- **Default automated checks:** `cargo fmt --check`, `cargo clippy --all-targets -- -D warnings`, `cargo test`.
- **Targeted integration checks:** module-specific `cargo test` filters listed in each phase.
- **Mock-first provider verification:** all agent-session and tool-loop behavior must be testable without network access.
- **Opt-in live verification:** OpenAI Codex streaming is verified only by ignored/explicit tests or manual runs with credentials.
- **Filesystem isolation:** tests must use temporary repositories and temporary config/cache roots rather than the developer's real `~/.mc`.
- **Acceptance matrix:** final MVP cannot be called complete until every PRD-0001 acceptance criterion maps to passing automated evidence, documented manual evidence, or a documented follow-up issue that does not reopen Phase -1 implementation start.
- **ADR conformance:** final sweep must confirm Rust runtime, `~/.mc` path usage, token-aware local cache behavior, ADR-0005 subagent parity/tool safety boundaries, and ADR-0003 supersession handling.

## Phase -1 Closure Evidence for Implementation Start

Original MVP implementation is complete. There are no open MVP decisions blocking or reopening Phase 0. The prior blocker list was closed by PRD-0001 Active status and ADR-0005 Acceptance, and PRD-0001 is now Completed:

1. **CLI names:** ship both `mc` and `magi-code`.
2. **Provider configuration source:** deterministic precedence is CLI flag values > environment variables > `~/.mc/auth.json` / `~/.mc/settings.json`.
3. **Instruction precedence:** product/system defaults < `~/.mc/AGENTS.md` < repo-root `AGENTS.md` < loaded skill instructions < current user prompt.
4. **Tool safety policy:** all tool invocations/effects are transcript-visible; `read` and `ffgrep` auto-execute; `bash`, `edit`, and `write` are active-working-directory scoped and reject out-of-scope effects.
5. **Built-in slash command set:** exact MVP set is `/model`, `/login`, `/logout`, `/session`, `/new`, `/compact`, `/resume`, `/quit`, and `/skill:<name>`.
6. **`/compact`:** functional MVP behavior; it compacts/summarizes active session context and hard-fails with a clear diagnostic if valid reduced context cannot be produced.
7. **Context overflow fallback:** auto compact/summarize first; hard fail if compaction fails or still exceeds budget; no silent truncation.
8. **Cache serialization/keying/invalidation:** cache under `~/.mc/cache`; key by model, provider, prompt/context fingerprint, and source file fingerprints; invalidate on keyed input changes.
9. **Compatibility target:** behavior-compatible MVP for listed surfaces; no byte-for-byte clone requirement.
10. **`ffgrep` compatibility contract:** ripgrep-backed search satisfying PRD-level behavior; exact source syntax/result compatibility is not required.
11. **Subagent model:** same functionality as main agent, including all configured tools, all discoverable skills, AGENTS.md loading, provider/config/context mechanisms, cwd scoping, transcript visibility, isolated sessions, result aggregation, and per-file mutation coordination.
12. **RFC surface:** `docs/rfc/` is allowed for future design documentation; absence of RFC files is non-blocking and RFCs are not runtime extensions/plugins/packages.

## Completion Caveat and Non-Goals Reminder

The original MVP acceptance sweep is documented as PASS, with live OpenAI/Codex provider smoke still opt-in and not claimed as passed by this plan.

The MVP is not a plugin platform. If implementation work starts to require extensions/packages/plugin loading, rich TUI, RPC, OAuth, import/export/share, themes, session tree/fork/clone, or non-OpenAI providers, stop and create new PRD/ADR/plan artifacts before coding. Optionality preserved. Scope creep ejected.
