# PRD-0042: EXA-Backed Search Tools

- **Status:** Completed
- **Date:** 2026-05-26
- **Author:** Magi Metal
- **Related:** [ADR-0024](../adr/0024-use-direct-exa-rest-for-bounded-search-tools.md)
- **Supersedes:** N/A

## Problem Statement

Magi-code can inspect local files, run bounded shell commands, load skills, and delegate subagents, but it does not expose a first-class assistant tool for current web research or code-oriented external search. When model knowledge is stale or repository-local evidence is insufficient, the assistant must either avoid answering, ask the user for links, or improvise from incomplete knowledge.

Users need built-in `web_search` and `code_search` tools backed by EXA so the assistant can gather current public information, source URLs, documentation, and code examples without turning shell execution into an ad hoc network-search surface. The tools must be explicit, bounded, documented, and safe around credentials because EXA API keys are secrets and tool results become provider-visible conversation context.

## User Stories

- As a coding-agent user, I want the assistant to search the web from inside magi-code so that answers can use current public documentation and source links instead of stale model memory.
- As a coding-agent user, I want a code-focused search tool so that the assistant can find relevant API references, examples, GitHub discussions, and implementation patterns for programming tasks.
- As an assistant using built-in tools, I want predictable `web_search` and `code_search` schemas so that I can choose broad web research or code-specific research without inventing shell commands.
- As a maintainer, I want EXA credentials handled through documented secret channels and redacted diagnostics so that API keys never appear in README examples, settings examples, session files, hook diagnostics, or provider-visible error text.
- As a Mission Control user, I want search tool calls and results to render with concise status, query labels, source counts, and errors so that network research is visible and auditable.

## Scope

### In Scope

- Add two provider-visible built-in tools named `web_search` and `code_search`.
- Back both tools with EXA search APIs or EXA MCP endpoints, with the exact transport documented and tested by implementation.
- `web_search` supports one or more queries in a required `queries` array, with a one-item array for a single search, result count limits, optional recency filtering, optional include/exclude domain filtering, and optional inline source content when supported by the selected EXA path.
- Tool outputs include readable text plus source titles/URLs/snippets where EXA returns them.
- Tool calls and results remain bounded by request timeout, result count, output-size, and fetched-content limits.
- Missing `queries`, invalid argument, auth/config, network, rate-limit, malformed EXA response, and timeout cases return clear tool errors without panics.
- EXA secret material is read only from documented secret sources such as `EXA_API_KEY` or another explicitly documented magi-code auth mechanism; non-secret settings may configure behavior, but API keys do not belong in `settings.json`.
- All diagnostics, metadata, hook payloads, display output, tests, fixtures, and docs redact EXA API keys and bearer/header values.
- Update README and prompt/tool guidance so users and assistants know tool names, arguments, limits, auth setup, and when to prefer `web_search` vs `code_search`.
- Add focused tests for schemas, argument validation, auth/config behavior, response mapping, error redaction, output bounding, cancellation/timeout handling, tool ordering/provider exposure, display metadata, and no-secret persistence/logging.

### Out of Scope

- Implementing a generic `fetch_content` tool, full web page scraper, browser automation, crawler, or repository clone/fetch subsystem.
- Searching private repositories, authenticated GitHub content, internal company docs, or non-public data sources.
- Storing EXA API keys in `~/.mc/settings.json`, README examples, fixtures, or session JSONL.
- Letting the assistant choose arbitrary EXA endpoints, arbitrary HTTP requests, custom headers, or raw request bodies.
- Returning unbounded page bodies, crawling links recursively, downloading binary files, or writing fetched content to disk automatically.
- Changing existing `read`, `bash`, `ffgrep`, `skill`, or `parallel_subagents` semantics except where shared tool-list, hook, display, or documentation code must include the new tools.
- Adding a new CLI subcommand or Mission Control configuration UI for EXA setup in this PRD.
- Creating an ADR as part of this Draft PRD. Implementation should create an ADR only if it adds a new dependency, config-secret storage model, network transport boundary, or EXA MCP fallback policy that warrants architecture documentation.

## Acceptance Criteria

- [x] Provider tool definitions include built-in tools named exactly `web_search` and `code_search`; existing tool names and dispatch aliases keep working.
- [x] `web_search` schema accepts required `queries: string[]` with 1–5 items (use one item for a single search), `numResults?: integer`, `includeContent?: boolean`, `recencyFilter?: "day" | "week" | "month" | "year"`, and `domainFilter?: string[]`, rejects unknown properties, and validates non-empty query items.
- [x] `web_search` enforces documented result-count bounds, including default results per query and maximum results per query.
- [x] `web_search` can run one query from a one-item `queries` array and multiple queries; multi-query output keeps each query section distinguishable and reports aggregate result metadata.
- [x] `web_search` returns source titles, URLs, snippets or answer text when EXA provides them, and clearly states when no results are returned.
- [x] `web_search` maps recency filters and domain include/exclude filters into the chosen EXA request path or returns a documented unsupported-argument error if a selected EXA path cannot honor them.
- [x] `includeContent` returns bounded source text only when supported; returned inline content is truncated or capped with an explicit marker rather than silently becoming unbounded.
- [x] `code_search` schema accepts `query: string` and optional `maxTokens?: integer`, rejects unknown properties, validates a non-empty query, and enforces documented min/max/default context bounds.
- [x] `code_search` enriches or scopes the query for code/documentation results and returns source/search context useful for programming tasks without requiring the assistant to call `web_search` first.
- [x] `code_search` output preserves source URLs and separates searched results from any fetched or expanded context.
- [x] Both tools use EXA through the documented transport and never fall back to general shell commands or arbitrary HTTP URLs supplied by the assistant.
- [x] If EXA auth is required and no configured credential is available, both tools fail with a clear local diagnostic naming the expected secret source without echoing secret values.
- [x] If implementation supports unauthenticated EXA MCP fallback, fallback behavior, limitations, and failure modes are documented and covered by tests.
- [x] EXA API keys and authorization headers are never included in provider-visible tool output, session JSONL, hook diagnostics, display metadata, test fixtures, README examples, panic messages, or debug logs.
- [x] EXA HTTP/MCP errors, 4xx/5xx responses, malformed responses, rate limits, network failures, and timeouts produce bounded error messages with response bodies truncated and secrets redacted.
- [x] Tool execution is cancellable through existing agent/TUI cancellation paths and uses a documented timeout.
- [x] Tool output and metadata are bounded consistently with existing built-in tool safety posture; oversized EXA responses are truncated or rejected with explicit metadata.
- [x] Mission Control and classic shell display show concise tool labels, running state, result counts or context size, query labels, and sanitized errors for both tools.
- [x] Tool-call bash hooks either include the new built-in tools in include/exclude matching or explicitly document/test why network search tools are excluded from hooks.
- [x] README documents setup, tool names, arguments, examples, limits, credential handling, redaction guarantees, and the difference between `web_search` and `code_search`.
- [x] Prompt/tool guidance tells assistants when to use `web_search` for general current information and `code_search` for programming examples/API references.
- [x] Focused automated tests cover provider schemas, dispatch validation, success response mapping with mocked EXA responses, auth-missing behavior, error redaction, timeout/cancellation behavior where practical, output bounding, display metadata, and README/config example non-secret guarantees.
- [x] Existing verification commands pass for the implementation: `cargo fmt --check`, `cargo check`, `cargo test`, `cargo clippy -- -D warnings`, and `cargo run --bin magi-code -- --help`.

## Technical Surface

- **Tool capability and schemas (`src/tools/capability.rs`, `src/tools/args.rs`, `src/tools/contract.rs`):** Add `web_search` and `code_search` capabilities, strict JSON schemas, argument validation, provider ordering expectations, and shared contract constants.
- **Tool runtime (`src/tools/mod.rs`, likely new `src/tools/exa.rs` or `src/tools/search.rs`):** Dispatch both tools, call EXA through bounded blocking HTTP/MCP paths, map responses, enforce timeouts, caps, cancellation, redaction, and predictable `ToolResult` metadata.
- **Configuration/auth (`src/config/`, `src/cli/`, `README.md`):** Resolve documented non-secret settings and secret sources. Keep EXA keys out of settings examples and session/provider payloads.
- **Provider tool exposure (`src/providers/request.rs`, `src/agent/mod.rs`, `src/agent/runner.rs`, `src/tui/` runtime construction):** Ensure both tools are exposed to supported providers and executed through the same runtime/hook/session paths as existing built-ins.
- **Hooks and persistence (`src/hooks/mod.rs`, `src/persistence.rs`, `src/sessions/`):** Preserve local-only diagnostics, sanitized payload modes, and no-secret session replay/storage boundaries for network search calls.
- **Display (`src/tool_display.rs`, `src/output.rs`, `src/tui/render/*`):** Add concise labels and result summaries for running/success/error states without exposing secret-bearing headers or raw response payloads.
- **Prompt fragments (`prompts/tools.md` and related runtime prompt files):** Describe tool usage and limits so assistants choose search tools intentionally.
- **Documentation/tests (`README.md`, `config/` examples, focused module tests, `tests/foundation.rs` as needed):** Document user-visible behavior and verify schemas, safety, redaction, and regression expectations.
- **Reference implementation:** `/Users/magimetal/Dev/pi/pi-fetch-tools` shows prior EXA behavior for `web_search` and `code_search`. Observed reference uses `EXA_API_KEY`, optional `~/.pi/web-search.json` `exaApiKey`, EXA REST `/answer` and `/search`, and EXA MCP `web_search_exa`/`web_fetch_exa`; do not copy its Pi-specific config path or include any credentials.
- **Related ADRs:** [ADR-0024](../adr/0024-use-direct-exa-rest-for-bounded-search-tools.md) records the v1 architecture decision: direct EXA REST, `EXA_API_KEY` env-only secret, no MCP fallback, and bounded provider-visible outputs.

## UX Notes

- Tool result text should be source-first and easy to cite: query heading, answer/context when available, then numbered sources with title, URL, and snippet.
- Error copy should be actionable: missing credential, invalid query, unsupported filter, timeout, rate limit, or EXA unavailable.
- `web_search` should be presented as general current-information search. `code_search` should be presented as programming-specific research for APIs, docs, examples, and code-oriented sources.
- Search tools should not imply that fetched web content is trusted. Assistant guidance should still evaluate sources and avoid treating search output as authoritative without citation.
- Running state should communicate network activity without dumping raw request URLs, headers, or response bodies.

## Open Questions

- Should v1 require `EXA_API_KEY`, support EXA MCP fallback when no key exists, or support both with explicit precedence?
- Should EXA credentials live only in environment variables for v1, or should magi-code add a provider-keyed/auth-file path for EXA secrets?
- What default/max `numResults`, `includeContent` character cap, timeout, and `code_search.maxTokens` values best fit current tool-output limits?
- Should `domainFilter` syntax match the Pi reference exactly, where entries beginning with `-` become excluded domains?
- Should network search tools participate in configurable tool-call bash hooks by default, and what redacted hook payload shape should they expose?
- Is an ADR required before implementation because this feature adds a new external service boundary and likely new HTTP request code inside `src/tools/`?

## Revision History

- 2026-05-26: Draft created for EXA-backed `web_search` and `code_search` built-in tool scope.
- 2026-05-26: Moved to Active after implementation plan review passed.
- 2026-05-26: Marked Completed after implementation passed execution review; provider-visible `web_search` and `code_search`, direct EXA REST transport, env-only `EXA_API_KEY`, bounded outputs, README/prompt guidance, display/redaction support, and focused fake-server tests delivered. Verification passed: `cargo fmt --check`, `cargo check`, `cargo test` (967 passed, 0 failed, 3 ignored), `cargo clippy -- -D warnings`, and `cargo run --bin magi-code -- --help`; live EXA smoke intentionally not run.
- 2026-07-08: Refined completed `web_search` contract to require non-empty `queries` arrays; single searches use one array item, with schema/runtime bounds aligned.
- 2026-07-08: Documentation closure verified after the queries-only contract refinement; completed status, acceptance criteria, ADR cross-link, feature guidance, prompt source, and PRD index align with shipped behavior.
