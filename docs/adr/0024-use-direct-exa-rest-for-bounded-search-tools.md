# ADR-0024: Use Direct EXA REST for Bounded Search Tools

- **Status:** Accepted
- **Date:** 2026-05-26
- **Decision Maker:** Magi Metal
- **Related:** [PRD-0042](../prd/0042-exa-backed-search-tools.md); [ADR-0005](0005-subagent-parity-and-tool-safety-boundaries.md); [ADR-0008](0008-settings-json-covers-non-secret-environment-configuration.md); [ADR-0021](0021-configurable-tool-call-bash-hooks.md); [`src/tools/`](../../src/tools/); [`src/providers/request.rs`](../../src/providers/request.rs)
- **Supersedes:** None

## Context

[PRD-0042](../prd/0042-exa-backed-search-tools.md) adds provider-callable `web_search` and `code_search` built-in tools so `magi-code` can gather current public web and code-oriented information without routing network search through ad hoc shell commands. The feature introduces a new external service boundary, provider-visible network results, credential handling, output-size policy, hook/session diagnostics, and prompt/tool schema changes.

`magi-code` already has a central built-in tool runtime under `src/tools/`, provider tool-schema exposure in `src/providers/request.rs`, blocking HTTP infrastructure through existing `reqwest` usage, non-secret settings policy from ADR-0008, tool safety boundaries from ADR-0005, and local hook policy from ADR-0021. The EXA search tools should fit those existing boundaries instead of adding a plugin system, new provider type, or generic web-fetch capability.

The reference implementation at `/Users/magimetal/Dev/pi/pi-fetch-tools` demonstrates prior behavior: `web_search` used EXA REST `/answer` and `/search` when an API key existed, otherwise EXA MCP; `code_search` used EXA MCP `web_search_exa` plus optional fetch context. That reference is useful for schemas and formatting patterns, but its Pi-specific config file, MCP fallback, and `fetch_content` behavior are not part of the `magi-code` v1 architecture.

## Decision Drivers

- Keep network search as explicit provider-visible built-in tools, not arbitrary shell HTTP or a general fetch/crawl subsystem.
- Reuse existing synchronous Rust runtime and `reqwest` blocking/json/rustls stack; avoid adding a second HTTP client or async runtime.
- Keep EXA credentials out of durable non-secret settings and out of session/provider-visible payloads.
- Make missing credential behavior deterministic and testable instead of silently switching transports.
- Bound result counts, inline content, error bodies, metadata, and provider-visible tool output.
- Preserve existing `ToolRuntime`, hook, cancellation, display, and session lifecycle paths.
- Keep v1 implementation small enough to verify without paid/network-dependent default tests.

## Options Considered

### Option A: Direct EXA REST tools with `EXA_API_KEY` environment credential

- Pros: Uses fixed EXA REST endpoints; reuses existing blocking HTTP dependency; provides clear auth failure; keeps credentials process-scoped; supports mocked response tests; avoids MCP transport ambiguity.
- Cons: Requires users to provide `EXA_API_KEY`; does not provide unauthenticated fallback; implementation must map EXA response shapes and limits directly.

### Option B: REST when keyed, EXA MCP fallback when no key exists

- Pros: Mirrors part of the Pi reference; may allow some searches without local API-key setup; could reuse MCP tool names such as `web_search_exa` and `web_fetch_exa`.
- Cons: Adds a second network protocol and response parser; makes auth and failure modes less predictable; weakens test matrix; may not honor all filters consistently; creates implicit outbound network behavior when the expected secret is absent.

### Option C: Generic network fetch/search subsystem or plugin-style extension

- Pros: More flexible for future web search, fetch, crawl, and third-party source integrations.
- Cons: Expands scope beyond PRD-0042; increases safety risk around arbitrary URLs, headers, crawling, persistence, and provider-visible content; conflicts with the goal of two bounded EXA-backed tools.

## Decision

Chosen: **Direct EXA REST tools with `EXA_API_KEY` environment credential**.

`magi-code` will add provider-visible built-in tools named exactly `web_search` and `code_search`. Both tools will dispatch through the existing `ToolRuntime` path and share a private EXA helper/client module under `src/tools/` or adjacent tool internals. The helper will use fixed EXA REST endpoints over existing blocking `reqwest` JSON/rustls infrastructure and will not introduce a new HTTP client, async runtime, MCP client, plugin loader, or generic arbitrary-URL fetch tool.

For v1, EXA authentication comes from `EXA_API_KEY` only. The key is process-scoped secret input, not durable non-secret configuration. `settings.json` may later hold non-secret EXA behavior knobs if required, but it must not contain EXA API keys, bearer headers, or credential-like values. Missing `EXA_API_KEY` returns a clear local tool error naming the expected environment variable without echoing any secret material.

There will be no EXA MCP fallback in v1. Transport behavior must be deterministic: if the environment credential is absent, malformed, or rejected, the tool fails through bounded sanitized error handling. A future MCP fallback or alternate EXA credential store would need a new ADR or an ADR update because it changes runtime network/auth policy.

Both tools must enforce strict request and output bounds before provider continuation. `web_search` may support single or batched queries, result limits, recency filters, domain filters, and optional bounded inline content. `code_search` may enrich a programming-focused query and return bounded code/documentation context, but it remains an EXA REST search mapping rather than a crawler or repository clone/fetch feature. Tool outputs, metadata, display summaries, hook payloads, session records, and error messages must redact secret-like values and truncate oversized EXA bodies explicitly.

Existing lifecycle boundaries remain in force: provider schemas expose the two built-ins, `ToolRuntime` executes them, cancellation and timeouts use established tool mechanisms, configurable hooks observe the calls according to ADR-0021 redaction policy, and provider-visible continuation receives only the sanitized bounded tool result.

## Consequences

- **Positive:** Search tool architecture stays aligned with existing built-in tool dispatch and provider schema boundaries.
- **Positive:** Credential policy is simple: `EXA_API_KEY` in environment, never `settings.json`, never copied into session/provider-visible output.
- **Positive:** Direct REST is easier to mock, cap, redact, and test than a mixed REST/MCP transport.
- **Positive:** No new async runtime, HTTP client crate, plugin layer, or generic fetch/crawler subsystem is required.
- **Negative:** Users without an EXA API key cannot use the tools in v1.
- **Negative:** `code_search` cannot rely on MCP `web_fetch_exa` expansion from the Pi reference; it must produce useful bounded output from REST search results or defer richer fetch behavior.
- **Negative:** Filter/content behavior is constrained by EXA REST endpoint capabilities and must fail clearly when unsupported.
- **Follow-on constraints:** Any future credential store, MCP fallback, generic fetch tool, private-source search, or crawler behavior requires explicit design review because it changes the network and secret boundary.

## Implementation Impact

- **Tool schemas and contracts:** Add strict provider schemas for `web_search` and `code_search` in the existing tool capability/argument/contract modules. Reject unknown properties and invalid query shapes before network calls.
- **Tool runtime:** Add dispatch arms and a private EXA helper/client module for fixed REST requests, response mapping, timeout/cancellation, output caps, and secret redaction. Keep helpers crate-private unless an external import need exists.
- **Configuration/auth:** Resolve `EXA_API_KEY` from process environment only for v1. Do not add EXA secret fields to `settings.json`, config examples, auth fixtures, sessions, or README snippets.
- **Provider exposure:** Include both tools in provider-visible tool definitions without changing existing tool names, aliases, or provider continuation semantics.
- **Hooks/session/display:** Route calls through existing lifecycle and hook paths. Ensure hook payloads, session JSONL, shell output, and Mission Control display contain query/result summaries and sanitized errors, not headers or keys.
- **Prompt/documentation:** Update runtime tool guidance and README so assistants know when to use `web_search` for current public information and `code_search` for programming/API examples.
- **Reference migration:** Use `/Users/magimetal/Dev/pi/pi-fetch-tools` only as behavior reference for arguments and result formatting. Do not copy Pi-specific config path, MCP fallback, `fetch_content`, GitHub clone/API behavior, or any credential material.

## Verification

- **Automated:** Add schema and validation tests for both tools, including unknown-property rejection, empty-query errors, result-count bounds, `includeContent` caps, recency/domain filters, and `code_search.maxTokens` bounds.
- **Automated:** Add mocked EXA REST success tests proving response mapping preserves source titles, URLs, snippets/context, query sectioning, and result metadata.
- **Automated:** Add auth-missing and EXA error tests proving diagnostics name `EXA_API_KEY` when absent, truncate response bodies, and redact API-key-like strings and authorization/header values.
- **Automated:** Add output-bound tests proving provider-visible tool output, metadata, hook diagnostics, display summaries, and session JSONL remain capped and sanitized.
- **Automated:** Add lifecycle tests proving the tools are exposed to providers, dispatch through `ToolRuntime`, respect cancellation/timeout where practical, and do not bypass existing hook/session paths.
- **Automated:** Run implementation verification from PRD-0042: `cargo fmt --check`, `cargo check`, `cargo test`, `cargo clippy -- -D warnings`, and `cargo run --bin magi-code -- --help`.
- **Manual:** With a real `EXA_API_KEY` in an isolated environment, run one `web_search` and one `code_search`; confirm concise display, source URLs, bounded output, and no secret echo.

## Notes

This ADR intentionally does not decide exact numeric defaults for result count, content character caps, timeout length, or `code_search.maxTokens`. Those values should be selected during implementation planning against current tool-output limits and covered by tests. The architecture decision is the boundary: two bounded built-in tools, direct EXA REST, environment-only secret, no MCP fallback, no generic fetch/crawl surface.

No EXA API key, bearer token, or credential value was copied into this ADR.

## Status History

- 2026-05-26: Accepted
