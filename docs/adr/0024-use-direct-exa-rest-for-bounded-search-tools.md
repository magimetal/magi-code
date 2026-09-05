# ADR-0024: Direct Exa REST for bounded web research

- **Status:** Accepted; updated for the approved web-tool consolidation
- **Original date:** 2026-05-26
- **Decision Maker:** Magi Metal
- **Related:** [PRD-0042](../prd/0042-exa-backed-search-tools.md), [tool contracts](../features/tools-and-safety.md), [security](../features/security.md)

## Context

The original decision introduced separate `web_search` and `code_search` tools using the same Exa `/search` endpoint. Browser and static HTML extraction added separate external executable bridges. Public research needs a smaller, consistent interface without browser state or executable probing.

## Decision

Expose one built-in `web` tool with three operations:

- `search`: one public research query, including programming documentation, through Exa `/search`.
- `open`: a public URL through Exa `/contents`, or a previously returned reference from the runtime cache.
- `find`: case-sensitive literal search of a cached page snapshot, returning bounded passages and match pagination. Never refetch implicitly.

Remove built-in `browser`, `web_extract`, `web_search`, and `code_search`, including browser/ax process integration and extraction settings. Keep direct public HTTP(S) `read` support and skills unchanged. Browser automation is not part of this built-in research contract.

Use existing blocking reqwest and the normal tool dispatch, hooks, cancellation, result-redaction, and session boundaries. No new async runtime or dependency is needed.

Search and URL open authenticate only with process-scoped `EXA_API_KEY`. Missing credentials fail locally and explicitly. Never use provider credentials, store keys in settings, echo provider error bodies, or fall back to MCP. Cache-only operations do not require credentials.

Validate public HTTP(S) URLs, rejecting embedded credentials, sensitive URL parameters, and unsafe resolved addresses before URL submission. Check returned source URLs too. Exa owns page retrieval: local validation does not pin Exa's DNS resolution or redirects. The existing direct `read` transport retains its separate DNS-pinned protections.

## Bounds and cache ownership

- One query: at most 512 characters; URL: 2,048 UTF-8 bytes.
- Search results/find passages: 1–10, default 5.
- Exa text requests: 10,000 characters per page; response: 2 MiB maximum.
- Cached text: 40,000 bytes per page, at most 64 immutable snapshots, oldest-first eviction.
- References identify URL/title/text snapshots by SHA-256 and remain stable while cached.
- Cache belongs to `ToolRuntime`, is shared by runtime clones, and is not persisted or reconstructed from session history.
- Unknown/evicted references return an explicit cache miss. Callers may reopen the URL.
- Output: 48 KiB maximum; connect/request timeout: 5s/20s, with cancellation checks around network work.

Returned text may be an excerpt. Find reports matches only in that cached text, not an exhaustive search of the live page.

## Alternatives rejected

- Keeping two search names: duplicates the same transport and complicates tool selection.
- REST/MCP fallback: makes missing-key behavior and outbound requests unpredictable.
- Browser/CSS extraction inside `web`: adds interaction, process lifecycle, and authentication concerns unrelated to public research.
- Persistent page cache: adds storage and replay policy without a demonstrated need.

## Consequences

Public research has one schema and predictable credentials. Cache-only follow-up calls avoid refetching and preserve the inspected snapshot. Users lose the removed built-ins, old search-specific options, and browser/CSS operations; there are no compatibility aliases. Direct URL reads remain available without Exa.

Live Exa content availability and completeness remain service-dependent. Ordinary tests must use local mock HTTP responses and cache fixtures rather than paid credentials or public network access. Verify schema exposure, disabled-tool routing, request endpoints, failures, redaction, URL safety, cache eviction/misses, bounded Unicode passages, and cancellation.

## Sources

- [Exa search API](https://exa.ai/docs/reference/search.md)
- [Exa contents API](https://exa.ai/docs/reference/get-contents.md)

## Status history

- 2026-05-26: Original direct REST/environment-only/no-MCP decision accepted.
- Approved consolidation: replace the two search tools and browser/extraction bridges with `web` search/open/find.
