# EXA-Backed Search Tools Implementation Plan

## Objective
Add two provider-visible built-in tools, `web_search` and `code_search`, backed by direct EXA REST with env-only `EXA_API_KEY`, bounded outputs, sanitized diagnostics, README/prompt guidance, and offline fake-server tests.

## Context Observed
- PRD-0042 requires exact tool names, strict schemas, bounded result/content output, sanitized auth/network errors, display metadata, hooks/session safety, README and prompt guidance, and full Rust verification.
- ADR-0024 selects direct EXA REST, `EXA_API_KEY` only, no MCP fallback, no generic fetch/crawl surface, existing blocking `reqwest`, and private helper/client under `src/tools/`.
- Current tools are centralized in `src/tools/capability.rs`, `src/tools/args.rs`, `src/tools/contract.rs`, and `src/tools/mod.rs`. Provider schemas derive from `MVP_TOOL_CAPABILITIES`; dispatch goes through `ToolRuntime::dispatch_with_context`.
- Display paths use `src/tool_display.rs` and `src/output.rs`; hook payload redaction is in `src/hooks.rs`; prompt tool guidance renders `prompts/tools.md`; README has a tools table, settings/auth rules, hook tool lists, and env-var table.
- Reference Pi extension uses EXA `/answer`, `/search`, and MCP. For magi-code v1, use only `/search` direct REST for deterministic filtering/content behavior. Do not copy Pi `~/.pi/web-search.json`, MCP fallback, `fetch_content`, GitHub clone/API behavior, or credentials.

## Chosen v1 Caps and Defaults

| Surface | Value | Why |
| --- | ---: | --- |
| `web_search.queries` max | 5 queries | Keeps batch calls bounded and readable. |
| `web_search.numResults` default/max | default 5, min 1, max 10 per query | Matches Pi default, caps source count. |
| `web_search.query` length | 1..=512 chars after trim | Rejects empty/oversized prompt payloads before network. |
| `web_search.domainFilter` | max 20 domains, each 1..=253 chars after trim | Supports include/exclude (`-domain`) without unbounded arrays. |
| `web_search.includeContent` | default false; if true cap inline text to 2,000 chars/source and 8,000 chars/query | Allows context without dumping pages. |
| `code_search.maxTokens` | default 5,000, min 1,000, max 10,000 | Preserves Pi default while bounding context request. |
| `code_search` result count | fixed 5 EXA results | Code research stays predictable; no extra public schema field. |
| `code_search` char budget | `maxTokens * 4`, clamped to 4,000..40,000 chars total | Simple token-to-text bound with explicit truncation. |
| EXA timeout | connect 5s, request 20s per HTTP call | Blocking runtime remains responsive; no long network stalls. |
| EXA error body cap | 2,000 chars after redaction | Enough diagnostic signal, no raw body flood. |
| Provider-visible output cap | 48 KiB per tool call | Fits current tool safety posture; truncation marker and metadata required. |
| User-agent | `magi-code/<crate-version>` | EXA diagnostics identify client without secrets. |

## Implementation Tasks

### Task 1 — Add failing schema/validation tests first

#### What
Add focused tests for provider schemas and argument validation before implementation.

#### References
- `src/tools/capability.rs`
- `src/tools/args.rs`
- `src/tools/contract.rs`
- `src/tools/mod.rs` tests near `mvp_tool_specs_define_provider_order_and_bash_alias` and validation tests
- PRD-0042 acceptance criteria: provider definitions, schemas, unknown-property rejection, auth-missing, bounds

#### Acceptance Criteria
- Provider definitions include `web_search` and `code_search` exactly once.
- Tool order test expects existing tools unchanged plus new tools appended after `parallel_subagents` unless implementation deliberately documents another stable order.
- `web_search` schema has `query`, `queries`, `numResults`, `includeContent`, `recencyFilter`, and `domainFilter`, `additionalProperties: false`, `numResults` min/max, `queries.maxItems = 5`, and recency enum values `day|week|month|year`.
- `web_search` runtime rejects: no query, whitespace query, both empty `query` and empty `queries`, too many queries, invalid `numResults`, invalid recency, too many domains, unknown fields.
- `code_search` schema has required `query`, optional `maxTokens`, `additionalProperties: false`, and min/max bounds.
- `code_search` runtime rejects: empty query, invalid `maxTokens`, unknown fields.
- Missing `EXA_API_KEY` returns a tool error naming `EXA_API_KEY` without any secret value.

#### Guardrails
- Tests must not call live EXA.
- Do not add `fetch_content`, MCP tool names, generic HTTP arguments, custom headers, or URL-fetch fields.
- Do not add `EXA_API_KEY` value fixtures.

#### Verification
```bash
cargo test tools::tests::web_search
cargo test tools::tests::code_search
cargo test tools::capability
```
Expected initial result before implementation: new tests fail because tools and validators do not exist.

### Task 2 — Define tool contracts, argument types, and capability exposure

#### What
Add contracts and strict args for both tools, then expose them through existing provider schema generation.

#### References
- `src/tools/contract.rs`
- `src/tools/args.rs`
- `src/tools/capability.rs`
- `src/tools/mod.rs`

#### Acceptance Criteria
- `contract::tool_name` includes `WEB_SEARCH` and `CODE_SEARCH`; `contract::arg_key` includes search-specific keys.
- `ToolCapability` has `WebSearch` and `CodeSearch`; `MVP_TOOL_CAPABILITIES` includes both provider-visible tools.
- Descriptions clearly distinguish current public web research vs programming/API/code examples.
- `WebSearchArgs` uses `#[serde(deny_unknown_fields)]` and validates single/batched query shape.
- `CodeSearchArgs` uses `#[serde(deny_unknown_fields)]` and validates query plus `maxTokens` caps.
- Validation trims query/domain strings before dispatch so metadata and EXA request do not preserve surrounding whitespace.
- Existing tool names and `bash`/`shell` alias behavior remain unchanged.

#### Guardrails
- Keep helper types crate-private unless an external import need exists.
- Do not add config-secret storage or settings fields for EXA API keys.
- Do not make `code_search` accept arbitrary domains, URLs, headers, or endpoints.

#### Verification
```bash
cargo test tools::tests::mvp_tool_specs_define_provider_order_and_bash_alias
cargo test tools::tests::runtime_argument_validation_rejects_unknown_fields
```

### Task 3 — Build private EXA REST helper/client with fake-server injection

#### What
Add a private synchronous EXA module that reads `EXA_API_KEY` from env for production and can target a local fake server in tests.

#### References
- New file: `src/tools/exa.rs`
- Existing blocking HTTP pattern: `src/model_catalog.rs` `reqwest::blocking::Client::builder().connect_timeout().timeout()`
- Existing redaction helpers: `src/output.rs`
- Existing provider transport redaction pattern: `src/providers/transport.rs`
- `Cargo.toml` already has `reqwest` blocking/json/rustls and `tempfile`; no new dependency required for fake server tests.

#### Acceptance Criteria
- Production client uses fixed EXA base URL `https://api.exa.ai` and endpoint `/search`.
- Production auth reads only `std::env::var("EXA_API_KEY")`; absent/blank key produces a local tool error naming `EXA_API_KEY`.
- Requests send `x-api-key` header and JSON body only; headers/key are never put in tool output or metadata.
- Test-only constructor or helper can point at `http://127.0.0.1:<port>` with synthetic key, without user-visible config.
- HTTP status errors read at most 2,000 bytes, redact credential-shaped text, and include status code.
- Network, timeout, malformed JSON, and unexpected response shapes return bounded sanitized errors.
- Response structs parse EXA `results[]` fields: `title`, `url`, `publishedDate`, `author`, `text`, `highlights`, `highlightScores` where present.

#### Guardrails
- No MCP fallback.
- No raw arbitrary URL support.
- No async runtime or alternate HTTP client.
- No logging of request headers/body containing credentials.

#### Verification
```bash
cargo test tools::tests::exa_client
```

### Task 4 — Implement `web_search` dispatch and response mapping

#### What
Route `web_search` through `ToolRuntime`, map arguments to EXA `/search`, format source-first output, and cap all returned text.

#### References
- `src/tools/mod.rs` dispatch and `ToolResult` shape
- `src/tools/exa.rs`
- Pi reference formatting: `/Users/magimetal/Dev/pi/pi-fetch-tools/extensions/fetch-tools/search.ts`
- Pi domain/recency mapping: `/Users/magimetal/Dev/pi/pi-fetch-tools/extensions/fetch-tools/exa.ts`
- PRD-0042 acceptance criteria for single/batched queries, filters, includeContent, no results, and metadata

#### Acceptance Criteria
- Single query and multi-query calls work.
- EXA request maps:
  - `query` to each normalized query string.
  - `numResults` to EXA `numResults`.
  - `recencyFilter` to `startPublishedDate` using current UTC date minus day/week/month/year offsets.
  - `domainFilter` entries starting `-` to `excludeDomains`; other entries to `includeDomains`.
  - `includeContent=false` to `contents: { text: { maxCharacters: 3000 }, highlights: true }`.
  - `includeContent=true` to `contents: { text: true, highlights: true }`, with local truncation caps.
- Output format per query:
  - `# <query>` heading.
  - Optional answer/context synthesized from highlights/text.
  - `## Sources` numbered sources with title, URL, published date when present, and snippet.
  - Inline content section only when requested, capped with explicit `[truncated]` marker.
  - `No EXA results returned.` when empty.
- Metadata includes at least `provider: "exa"`, `query_count`, `total_results`, `include_content`, `truncated`, and `timeout`/`rate_limited` booleans when applicable.
- Partial batch failures return a successful tool result if at least one query succeeds and include per-query error sections; all-query failure returns `success=false`.
- Provider-visible output capped at 48 KiB with explicit truncation marker and metadata.

#### Guardrails
- Do not fall back to shell, MCP, browser, or arbitrary fetch.
- Do not include `EXA_API_KEY`, authorization headers, request headers, or raw oversized response bodies in output/metadata.
- Keep batched queries sequential for v1; no new concurrency or worker pool.

#### Verification
```bash
cargo test tools::tests::web_search
```

### Task 5 — Implement `code_search` dispatch and response mapping

#### What
Add programming-focused search built on the same EXA REST helper, with query enrichment and bounded source/context output.

#### References
- `src/tools/mod.rs`
- `src/tools/exa.rs`
- Pi reference: `/Users/magimetal/Dev/pi/pi-fetch-tools/extensions/fetch-tools/code-search.ts`
- PRD-0042 acceptance criteria for code-focused query, `maxTokens`, source URLs, separated results/context

#### Acceptance Criteria
- `code_search` enriches query as: `<query> official documentation code examples GitHub`.
- EXA `/search` request uses `numResults: 5`, `type: "auto"`, and `contents` text/highlights bounded by the requested `maxTokens` char budget.
- Output separates:
  - `# Code search: <query>`.
  - `## Search results` with source title/URL/snippet.
  - `## Context` with bounded code/documentation text when EXA returned text/highlights.
- Metadata includes `provider: "exa"`, normalized `query`, `max_tokens`, `results`, `char_budget`, and `truncated`.
- Missing/invalid `EXA_API_KEY`, status errors, malformed responses, network failures, timeouts, and empty results produce clear sanitized bounded tool results.
- `success=true` only when request completes and response is well-formed, even if zero results; `success=false` for auth/network/status/malformed/timeout errors.

#### Guardrails
- Do not fetch top URLs separately in v1.
- Do not add GitHub API, repo clone, `web_fetch_exa`, or `fetch_content` behavior.
- Do not let `maxTokens` bypass the 48 KiB provider-visible cap.

#### Verification
```bash
cargo test tools::tests::code_search
```

### Task 6 — Add offline fake-server success/error tests

#### What
Cover EXA REST behavior using a local `TcpListener` fake server and no network credentials.

#### References
- `src/tools/exa.rs` tests
- `src/model_catalog.rs` fake timeout/server-style tests
- `src/tools/mod.rs` tool dispatch tests

#### Acceptance Criteria
- Fake server asserts request path `/search`, method `POST`, `Content-Type`, and `x-api-key` presence without recording key value.
- Success tests cover:
  - `web_search` single query maps source title/URL/snippet and metadata count.
  - `web_search` multi-query keeps sections distinct.
  - `web_search` recency and domain filters appear in request JSON.
  - `web_search includeContent=true` truncates inline source text.
  - `code_search` sends enriched query and returns code-oriented context.
- Error tests cover:
  - missing env var.
  - HTTP 401/429/500 with body containing fake secret text; output redacts it.
  - malformed JSON.
  - delayed response timeout with short test timeout via helper injection.
  - oversized response/output truncation.
- Tests restore/remove `EXA_API_KEY` using scoped env helpers so no test leaks process state.

#### Guardrails
- Tests must be deterministic and credential-free.
- Do not bind fixed ports.
- Do not add live EXA tests to default suite.

#### Verification
```bash
cargo test tools::tests::exa
cargo test tools::tests::web_search
cargo test tools::tests::code_search
```

### Task 7 — Update display summaries and tool blocks

#### What
Make search activity visible in classic output and Mission Control summaries without leaking secrets.

#### References
- `src/tool_display.rs`
- `src/output.rs`
- `src/agent/tool_continuation.rs` if activity metadata needs richer selected-activity labels
- `src/tui/render_*` only if tests reveal missing display data

#### Acceptance Criteria
- Pending/running display can show `web_search <query>` and `code_search <query>` labels.
- Finished summaries show query count/result count/truncated/timeout as available.
- Tool detail block prints sanitized `QUERY`, `QUERY_COUNT`, `RESULTS`, `INCLUDE_CONTENT`, and `TRUNCATED` fields.
- Output redaction tests prove fake `sk-...`, `Bearer ...`, `x-api-key`, and `EXA_API_KEY=<value>` strings are redacted in content and metadata.
- Existing display tests for current tools remain unchanged.

#### Guardrails
- Do not show request headers or raw EXA response bodies in display metadata.
- Do not serialize display-only additions beyond existing `ToolResult` content/metadata rules.

#### Verification
```bash
cargo test tool_display
cargo test output
```

### Task 8 — Update hooks/session redaction coverage

#### What
Ensure hooks match new built-in tool names and redacted hook payloads never expose EXA secrets or large result bodies.

#### References
- `src/hooks.rs`
- `src/config/hooks.rs`
- `README.md` hook docs
- ADR-0021 through ADR-0024 policy in docs

#### Acceptance Criteria
- `include_tools` / `exclude_tools` docs include `web_search` and `code_search` as canonical built-ins.
- Hook redacted payloads summarize or redact large/sensitive search result fields. If search result content is only in `result.content`, existing `<redacted:tool-output>` path is enough and covered by tests.
- Session JSONL tests or focused serialization tests prove no fake EXA API key/header appears in tool result content/metadata or hook diagnostics.
- Full hook payload behavior stays documented as local trusted opt-in; no provider-visible leakage.

#### Guardrails
- Do not exclude search tools from hooks unless explicitly documented and tested; v1 should let hooks match them like other built-ins.
- Do not change hook failure policy semantics.

#### Verification
```bash
cargo test hooks
cargo test sessions
```

### Task 9 — Update README, config examples, and prompt/tool guidance

#### What
Document user-visible tool contracts, credential setup, limits, examples, and assistant guidance.

#### References
- `README.md`
- `prompts/tools.md` or tool description source if generated from capability list only
- `config/example.settings.json`
- PRD-0042 acceptance criteria for docs and prompt guidance

#### Acceptance Criteria
- README tools table includes `web_search` and `code_search`.
- README documents `EXA_API_KEY` under env vars as secret process credential, with no example value beyond placeholder `<EXA_API_KEY>`.
- README states EXA keys do not belong in `settings.json`, `auth.json`, sessions, hooks, fixtures, or prompts.
- README lists schemas, defaults, caps, timeout, no MCP fallback, no `fetch_content`, and difference between web vs code search.
- README hook docs list canonical tool names including new tools.
- `config/example.settings.json` remains non-secret and contains no EXA key field.
- Prompt/tool guidance tells assistants use `web_search` for current public information and `code_search` for APIs/docs/examples/code-oriented research.

#### Guardrails
- Do not document `mc` as a Cargo binary; binary is `magi-code`.
- Do not add real API keys, bearer tokens, or copied EXA response secrets.

#### Verification
```bash
rg -n "EXA_API_KEY|web_search|code_search|exaApiKey|Bearer" README.md prompts config docs src tests
cargo test foundation
```
Expected grep review: only placeholder/documented `EXA_API_KEY` references; no secret-looking values. Any `exaApiKey`, `mcp.exa.ai`, `web_search_exa`, or `web_fetch_exa` hits must be historical docs/reference notes, not magi-code v1 runtime behavior.

### Task 10 — Add acceptance mapping tests and final verification

#### What
Run targeted and broad checks, then close PRD/ADR compliance gaps before considering implementation done.

#### References
- PRD-0042 acceptance criteria
- ADR-0024 implementation impact and verification sections
- `tests/foundation.rs` if public behavior/export coverage changes
- `Cargo.toml`

#### Acceptance Criteria Mapping
- **Provider exposure:** `cargo test tools::capability` proves exact names and schema fields.
- **Validation:** separate `cargo test tools::tests::web_search` and `cargo test tools::tests::code_search` runs prove required/optional args, unknown-field rejection, query and bounds errors.
- **Direct REST / no MCP:** tests assert `/search` fake-server path and source contains no `mcp.exa.ai`, `web_search_exa`, or `web_fetch_exa` v1 behavior outside historical docs/reference mentions.
- **Auth policy:** tests prove `EXA_API_KEY` env-only and no settings key.
- **Output/source mapping:** fake-server success tests prove titles, URLs, snippets/context, query sectioning, no-results text.
- **Bounds:** tests prove result caps, inline content caps, 48 KiB output cap, error body cap, timeout.
- **Redaction:** tests prove fake keys/authorization/header values are redacted from tool output, display, hooks, and session-like serialization.
- **Display:** `cargo test tool_display output` proves visible labels and metadata.
- **Docs:** grep plus README review proves setup, examples, limits, and no secret examples.

#### Guardrails
- Do not claim live EXA behavior from mocked tests.
- Do not run network-dependent smoke in default verification.
- Do not commit, branch, stash, or run destructive operations.

#### Verification Commands
Minimum required:
```bash
cargo fmt --check
cargo check
cargo test
cargo clippy -- -D warnings
cargo run --bin magi-code -- --help
```
Optional manual smoke with real credential, outside default suite:
```bash
EXA_API_KEY=<EXA_API_KEY> cargo run --bin magi-code -- --print "Use web_search for one current Rust 2024 docs source, then answer with URL only."
EXA_API_KEY=<EXA_API_KEY> cargo run --bin magi-code -- --print "Use code_search for reqwest blocking timeout example, then summarize sources."
```
Manual smoke acceptance: concise display, source URLs present, output bounded, no secret echoed.

## Rollback Plan
- Revert `src/tools/exa.rs` and search args/capability/dispatch additions.
- Remove `web_search` and `code_search` from `MVP_TOOL_CAPABILITIES`, contract constants, display summaries, README, and prompt guidance.
- Remove associated tests or mark them pending only if feature is intentionally deferred.
- Keep PRD/ADR documents as historical governance unless product decision changes; if architecture changes (MCP fallback, auth store, generic fetch), create/update ADR before reimplementation.

## Risks / Unknowns
- **Observed:** Current cancellation stops before/after blocking tool calls, not inside arbitrary blocking tool work. Mitigation: enforce 20s HTTP timeout and sequential batch checks; do not promise instant cancellation of an in-flight HTTP request.
- **Observed:** `reqwest` has no fake-server dependency in dev-deps. Mitigation: use `std::net::TcpListener` test server like existing model-catalog timeout tests.
- **Inferred:** EXA REST response shape may vary by account/endpoint. Mitigation: serde optional fields, malformed-response tests, and manual smoke after mocked suite.
- **Inferred:** 48 KiB output cap may truncate useful code context. Mitigation: explicit metadata and `maxTokens` cap; adjust only with tests if product feedback requires.
- **Unknown:** Exact EXA support for all domain/recency combinations. Mitigation: map documented fields; if EXA rejects, surface sanitized status/body instead of silently ignoring filters.

## Out of Scope
- EXA MCP fallback.
- `fetch_content`, browser automation, crawler, GitHub API, repo clone/fetch.
- Private/authenticated repository search.
- Storing EXA credentials in `settings.json`, `auth.json`, sessions, fixtures, or README examples.
- New CLI subcommands, TUI config UI, or generic network tool.
