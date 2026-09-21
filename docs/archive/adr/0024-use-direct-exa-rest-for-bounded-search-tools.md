# ADR-0024: Direct Exa REST for bounded web research

- **Status:** Accepted; updated for web-tool consolidation and provider-aware Codex search
- **Original date:** 2026-05-26
- **Decision Maker:** Magi Metal
- **Related:** [PRD-0042](../prd/0042-exa-backed-search-tools.md), [tool contracts](../features/tools-and-safety.md), [security](../features/security.md)

## Context

The original decision introduced separate `web_search` and `code_search` tools using the same Exa `/search` endpoint. Browser and static HTML extraction added separate external executable bridges. Public research needs a smaller, consistent interface without browser state or executable probing.

## Decision

Expose one built-in `web` tool with two operations:

- `search`: one public research query, including programming documentation. Active `openai-codex` uses its active model and native `web_search` at the normal Codex responses endpoint; other providers use Exa `/search`.
- `open`: a public URL through the existing protected direct HTTP transport, or a previously returned reference from the runtime cache. No Exa key is required.

Remove built-in `browser`, `web_extract`, `web_search`, and `code_search`, including browser/ax process integration and extraction settings. Move direct public HTTP(S) fetching from `read` to `web` open; keep local/internal reads and skills unchanged. Browser automation is not part of this built-in research contract.

Use existing blocking reqwest and the normal tool dispatch, hooks, cancellation, result-redaction, and session boundaries. No new async runtime or dependency is needed.

Exa search authenticates only with process-scoped `EXA_API_KEY`. Codex search uses existing Codex OAuth and session-expiry refresh; credentials never cross backends. Missing credentials and backend errors fail explicitly without fallback to another backend or MCP. Never store keys in settings or echo provider error bodies. Direct URL open and cache-only operations do not require credentials.

Codex returns synthesis with URL citations, not page extracts, so it does not populate the page cache. Domain/date filters are rejected because the reference protocol cannot enforce them. Source count is a prompt target. Require a completed response, bound the stream to 2 MiB, and reuse blocking provider transport/watchdogs. The protocol follows [pi-codex-search](https://github.com/Leechael/pi-codex-search); do not use the experimental `/alpha/search` endpoint.

Validate public HTTP(S) URLs, rejecting embedded credentials, sensitive URL parameters, and unsafe resolved addresses. Check returned source URLs too. Exa owns retrieval of search extracts. Direct URL open reuses `url_fetch.rs` with DNS pinning, no redirects, bounded decoding/readability extraction, redaction, and cancellation. `read` rejects HTTP(S) targets and recommends `web` open; internal issue/PR fetching is unchanged.

## Bounds and cache ownership

- One query: at most 512 characters; URL: 2,048 UTF-8 bytes.
- Search results: 1–10, default 5.
- Exa text requests: 10,000 characters per page; response: 2 MiB maximum.
- Cached text: 40,000 bytes per page, at most 64 immutable snapshots, oldest-first eviction.
- References identify URL/title/text snapshots by SHA-256 and remain stable while cached.
- Cache belongs to `ToolRuntime`, is shared by runtime clones, and is not persisted or reconstructed from session history.
- Unknown/evicted references return an explicit cache miss. Callers may reopen the URL.
- Output: 48 KiB maximum. Exa connect/request timeout: 5s/20s. Direct URL open: 512 KiB download limit, 5,000-token text budget, 5s/15s connect/request timeout. Both paths check cancellation.

Returned text may be an excerpt, not the entire live page.

## Alternatives rejected

- Keeping two search names: duplicates the same transport and complicates tool selection.
- REST/MCP fallback: makes missing-key behavior and outbound requests unpredictable.
- Browser/CSS extraction inside `web`: adds interaction, process lifecycle, and authentication concerns unrelated to public research.
- Persistent page cache: adds storage and replay policy without a demonstrated need.

## Consequences

Public research has one schema and predictable credentials. Cache-only follow-up calls avoid refetching and preserve the inspected snapshot. Users lose the removed built-ins, old search-specific options, and browser/CSS operations; there are no compatibility aliases. Direct URL text remains available without Exa through `web` open instead of `read`.

Live Exa content availability and completeness remain service-dependent. Ordinary tests must use local mock HTTP responses and cache fixtures rather than paid credentials or public network access. Verify schema exposure, disabled-tool routing, request endpoints, failures, redaction, URL safety, cache eviction/misses, bounded Unicode text, and cancellation.

## Sources

- [Exa search API](https://exa.ai/docs/reference/search.md)

## Status history

- 2026-05-26: Original direct REST/environment-only/no-MCP decision accepted.
- Approved consolidation: replace the two search tools and browser/extraction bridges with `web` search/open/find.
- Removed cached `find` and its pagination arguments; `web` now exposes search/open only.
- Moved direct URL fetching from `read` to `web` open and removed the Exa contents endpoint.
