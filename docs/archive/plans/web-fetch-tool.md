# Web Fetch Builtin Tool Implementation Plan

## Objective

Add built-in `web_fetch` tool. It performs HTTP GET for one public `http`/`https` URL, blocks local/private targets, extracts clean markdown/text with `dom_smoothie` readability first, falls back to `fast_html2md`, returns bounded redacted content and metadata.

## Evidence

- Observed: builtin tools register through `ToolCapability`, `MVP_TOOL_CAPABILITIES`, `tool_name`, `descriptions`, typed args, `dispatch_inner`, module wiring, and prompt files (`src/tools/capability.rs`, `src/tools/contract.rs`, `src/tools/descriptions.rs`, `src/tools/args.rs`, `src/tools/dispatch.rs`, `src/tools/mod.rs`, `prompts/tools/`).
- Observed: `src/tools/exa.rs` already has blocking `reqwest::Client`, connect/request timeouts, user-agent, response byte cap, output cap, redaction, cancellation checks, and truncation helpers to mirror.
- Observed: `src/tool_display.rs` has tool-specific metadata, labels, pending visibility, and summary metadata matches that must include any new `ToolCapability` variant.
- Observed: `redact_sensitive_text(text: &str) -> String` lives at `src/output.rs:20`.
- Observed: `cargo tree | grep html5ever` and `cargo tree | grep lol_html` returned no matches. Neither dependency is currently in tree.
- Observed: `cargo add --dry-run dom_smoothie fast_html2md` selects `dom_smoothie v0.18.0` and `fast_html2md v0.0.62`.
- Observed: `cargo info dom_smoothie` reports MSRV `1.75`; project MSRV is `1.88.0`, compatible.
- Observed: `cargo info fast_html2md` default features are `rewriter`, `stream`, `ignore_cookies`; `stream` pulls `futures-util`, `rewriter` pulls `lol_html`, `scraper` would pull `html5ever` but is off by default.
- Inferred: use `fast_html2md = { version = "0.0.62", default-features = false, features = ["rewriter"] }` to avoid unused stream/futures path.

## Documentation Decisions

- PRD: deferred. New user-facing builtin normally warrants PRD, but this subtask explicitly asks for an implementation plan and supplies complete objective/research/acceptance criteria. Create PRD separately before implementation if governance requires shipped product docs.
- RFC: skipped. Single chosen approach supplied by research; no unsettled technical options.
- ADR: skipped. Existing blocking built-in tool architecture remains unchanged; added dependencies are local to one tool and do not alter runtime architecture.

## Implementation Tasks

### 1. Add dependencies

**What:** Add readability and fallback HTML-to-markdown crates.

**Where:** `Cargo.toml` dependencies.

**Why:** Tool needs local extraction without external API dependency.

**Acceptance criteria:**
- `dom_smoothie = "0.18"` present.
- `fast_html2md = { version = "0.0.62", default-features = false, features = ["rewriter"] }` present.
- `Cargo.lock` updates only from dependency resolution.

**Guardrails:**
- Do not enable `fast_html2md` default `stream` feature.
- Do not add async runtime or Tokio.

**Verification:** `cargo tree | grep -E 'dom_smoothie|fast_html2md|lol_html|futures-util|tokio'` confirms expected deps and no new Tokio from this path.

### 2. Register builtin tool schema

**What:** Add `web_fetch` to canonical builtin registration.

**Where:**
- `src/tools/contract.rs`: add `tool_name::WEB_FETCH`, `arg_key::URL`, metadata/display labels as needed: `url`, `status`, `content_type`, `title`, `bytes`, `truncated`.
- `src/tools/capability.rs`: add `ToolCapability::WebFetch`, extend `MVP_TOOL_CAPABILITIES` from 12 to 13 in stable order near web/code search, add `canonical_name`, `parameters_json`, tests' expected prompt mapping.
- `src/tools/descriptions.rs`: add `WEB_FETCH` include and match arm.
- `prompts/tools/web_fetch.md`: add provider-facing usage description.

**Why:** Providers only see builtins declared through this path.

**Acceptance criteria:**
- `ToolCapability::from_dispatch_name("web_fetch") == Some(WebFetch)`.
- provider definition contains required `url` and optional `maxTokens` only.
- schema caps `maxTokens` with existing `CODE_SEARCH_MIN_MAX_TOKENS`/`CODE_SEARCH_MAX_MAX_TOKENS`, default metadata uses `CODE_SEARCH_DEFAULT_MAX_TOKENS`.
- prompt description test updated and passing.

**Guardrails:**
- Do not add aliases.
- Do not reorder unrelated tools.
- Do not expose unsupported args like `method`, `headers`, or custom body.

**Verification:** focused capability tests in `src/tools/capability.rs`; `cargo test capability`.

### 3. Add validated args

**What:** Add typed `WebFetchArgs`.

**Where:** `src/tools/args.rs`.

**Why:** Dispatch boundary must reject malformed input before network work.

**Acceptance criteria:**
- Struct uses `#[serde(deny_unknown_fields)]`.
- Fields: `url: String`, `#[serde(rename = "maxTokens")] max_tokens: Option<u64>`.
- `validate()` trims URL, rejects empty URL, parses with `reqwest::Url`, requires host, and requires scheme `http` or `https`.
- `maxTokens` must be 1000..=10000 when present; default method returns 5000.

**Guardrails:**
- Do not do DNS/IP safety only in args; args validation is syntactic, network safety belongs in tool implementation directly before fetch.

**Verification:** unit tests for empty URL, non-http scheme, hostless URL, valid max token range, unknown field rejection.

### 4. Implement `src/tools/web_fetch.rs`

**What:** Build HTTP client, public-target validation, bounded fetch, extraction, redaction, output cap, metadata.

**Where:** new `src/tools/web_fetch.rs`; wire with `src/tools/mod.rs`.

**Why:** Keeps tool-specific network/extraction code isolated from dispatch.

**Acceptance criteria:**
- Constants:
  - `WEB_FETCH_CONNECT_TIMEOUT = 5s`
  - `WEB_FETCH_REQUEST_TIMEOUT = 15s`
  - `WEB_FETCH_MAX_BYTES = 512 * 1024`
  - `WEB_FETCH_OUTPUT_MAX_BYTES = 48 * 1024`
  - `WEB_FETCH_READABILITY_MIN_LENGTH = 200`
  - truncation marker consistent with search tools.
- Client uses blocking reqwest and user-agent `magi-code/<version>`.
- DNS safety pins validated resolution into the actual request: resolve host, reject unsafe IPs, then build/use a client for that request with `ClientBuilder::resolve_to_addrs(host, validated_socket_addrs)` or equivalent. Do not validate with one DNS lookup then let reqwest perform an independent lookup.
- Fetch uses `GET`, no caller-controlled headers, follows reqwest defaults unless existing client policy says otherwise.
- Checks `content_length` before read when present, then reads at most `WEB_FETCH_MAX_BYTES + 1` and fails/truncates deterministically if exceeded. Prefer tool failure for body download >512KiB before extraction; output truncation remains separate.
- Non-success HTTP statuses return `success=false` with bounded redacted error body/status metadata.
- Content-Type without `html` returns body text as-is after UTF-8 lossy conversion, redaction, token/output cap.
- HTML path calls `dom_smoothie::Readability::parse(&html, Some(url.as_str()), Some(Config { text_mode: TextMode::Markdown, ..Default::default() }))`; use article text only when `article.length > 200` and text is non-empty.
- Fallback calls `fast_html2md::html2md::rewrite_html(&body, false)`.
- Apply `redact_sensitive_text` before returning and enforce cap again after redaction.
- `ToolResult.metadata` includes `url`, `status`, `content_type`, `title`, `bytes`, `truncated`.
- Cancellation checked before DNS validation, before request, after response read, before extraction, and before return.

**Guardrails:**
- No POST/PUT, cookies, auth headers, arbitrary headers, file reads, or shell calls.
- No fetch to raw IP or hostname resolving to private/loopback/link-local/unspecified/multicast ranges.
- Do not trust only hostname text; check resolved IPs and pin those same validated IPs into reqwest request resolution.
- Do not use a global `OnceLock<Client>` if it prevents per-request DNS pinning.
- Do not expose redirects to private IP unchecked if reqwest auto-follows redirects. Either disable redirects for v1 or add redirect policy that validates each redirect target before following. Simpler v1: `redirect(Policy::none())` and return 3xx body/status as non-success or explicit redirect-not-followed error.

**Verification:** `cargo test web_fetch` plus manual local HTTP tests where safe.

### 5. Add tool display integration

**What:** Add `web_fetch` metadata display, label, pending visibility, pending summary, and completed summary handling.

**Where:** `src/tool_display.rs`.

**Why:** `ToolCapability` matches are tool-specific; missing arms can break compile or hide URL/status/truncation metadata from terminal/TUI activity.

**Acceptance criteria:**
- `append_metadata_lines` shows URL from args plus status, content type, bytes, title, truncated from metadata.
- `tool_label` renders `web_fetch <url>`.
- `should_show_pending_tool` returns true for `WebFetch`.
- `pending_tool_summary_metadata` includes URL or a safe shortened URL label if existing UI constraints require brevity.
- `tool_summary_metadata` includes status, content type, bytes, truncated.

**Guardrails:**
- Redact displayed URL/metadata through existing display helpers.
- Do not include full fetched content in metadata summaries.

**Verification:** focused `tool_display` tests for label, pending metadata, and summary metadata.

### 6. Wire dispatch

**What:** Dispatch validated args to new implementation.

**Where:**
- `src/tools/dispatch.rs`: import `WebFetchArgs`; add `ToolCapability::WebFetch => self.web_fetch(..., &context.cancellation)`.
- `src/tools/mod.rs`: `mod web_fetch;`.

**Why:** Registration without dispatch leaves provider-visible tool unusable.

**Acceptance criteria:**
- `runtime.dispatch("web_fetch", json!({"url":"https://example.com"}))` reaches web_fetch code path.
- Disabled-tools filtering rejects `web_fetch` before network work.

**Guardrails:**
- Preserve MCP routing and disabled tool behavior.

**Verification:** dispatch unit test with invalid/blocked URL proves match arm active without outbound network.

### 7. Add focused tests

**What:** Cover safety, extraction selection, output shaping, and registration.

**Where:** inline `#[cfg(test)]` in `src/tools/web_fetch.rs`, plus small additions to `capability.rs`/`dispatch.rs` tests if needed.

**Why:** Network tool safety must be regression-protected.

**Acceptance criteria:**
- Registration/schema test for `web_fetch` provider definition.
- Args validation tests for scheme and `maxTokens` bounds.
- SSRF tests reject `127.0.0.1`, `localhost` resolving to loopback, `10.0.0.1`, `169.254.169.254`, `::1`, `fc00::/7`.
- SSRF test proves the same validated socket addresses are pinned into the reqwest request path, not only preflight DNS.
- HTML article fixture returns readability markdown when article length exceeds threshold.
- Short/non-article HTML fixture falls back to `fast_html2md`.
- JSON/plain text content type returns raw body.
- Secret-looking content is redacted.
- Output exceeding 48KiB is truncated at UTF-8 boundary and metadata `truncated=true`.
- Cancellation test returns failure before network/extraction when cancellation is set.

**Guardrails:**
- Avoid external network in tests.
- If local loopback fake server is needed, expose test-only bypass for public-IP validation only at lower helper layer, not production dispatch path; prefer unit-testing extraction helpers without network.
- No snapshots with real secrets or external URLs.

**Verification:** `cargo test web_fetch --quiet`.

### 8. Update user-facing docs

**What:** Document `web_fetch` availability, arguments, caps, and safety behavior.

**Where:** README tool list and focused docs under `docs/features/` if existing tool docs mention web/search/browser safety.

**Why:** New builtin tool changes provider-visible/user-visible CLI capability.

**Acceptance criteria:**
- README mentions `web_fetch` with required `url`, optional `maxTokens`, public HTTP(S)-only behavior, and extraction purpose.
- Safety docs mention blocked local/private targets, no auth/custom headers, no redirects unless implemented with per-hop validation.

**Guardrails:**
- Do not overdocument crate internals in user docs.
- Do not imply browser-like JavaScript rendering; this is plain HTTP GET + HTML/text extraction.

**Verification:** docs read-through plus `cargo test --quiet` if doctest/doc links are relevant.

### 9. Full verification

**What:** Run project checks after implementation.

**Where:** repo root.

**Why:** Tool registration touches provider schemas and runtime compile graph.

**Acceptance criteria:** all commands pass.

**Guardrails:**
- Use `cargo test --quiet` per repo guidance to avoid bounded-output broken pipe.

**Verification commands:**
```bash
cargo fmt --check
cargo check
cargo clippy -- -D warnings
cargo test --quiet
```

## Risks / Unknowns

- Unknown: exact `dom_smoothie` 0.18 API names must be confirmed during implementation against docs/compiler. Research supplied 0.17-style API; compile errors may require small syntax adjustment.
- Risk: DNS rebinding and redirects. Plan requires pinning validated DNS addresses into reqwest for the actual request and disables redirects for v1; future redirect support needs per-hop validation.
- Risk: IDNA/IPv6 host parsing. Use `reqwest::Url` host inspection plus `ToSocketAddrs`; tests must cover IP literals and hostnames.
- Risk: `article.length` semantics may differ from markdown byte length. Fallback threshold should use article field if available, else extracted text length after compile-confirmed API.

## Ready For Implementation

YES
