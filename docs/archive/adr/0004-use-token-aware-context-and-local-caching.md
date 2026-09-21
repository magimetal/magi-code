# ADR-0004: Use Token-Aware Context and Local Caching

- **Status:** Accepted
- **Date:** 2026-05-13
- **Decision Maker:** Magi Metal
- **Related:** Initial MVP direction: context/token-cache strategy
- **Supersedes:** None

## Context

An agentic coding assistant must manage repository context, conversation context, model context-window limits, and repeated expensive inputs. The caller identified context/token-cache strategy as a likely foundational decision. No implementation or provider contract exists yet, so this ADR defines the architecture-level strategy while deferring exact algorithms, cache keys, and file formats.

## Decision Drivers

- Avoid unbounded prompt growth as conversations and repository context expand.
- Make model calls more predictable by estimating and budgeting context before requests.
- Reuse stable context artifacts where safe to reduce repeated work.
- Keep cache state local to the user machine and compatible with the `~/.mc` convention.
- Avoid provider-specific assumptions until providers are implemented.

## Options Considered

### Option A: Token-aware context manager with local cache

- Pros: Establishes explicit context budgeting, supports reuse of stable artifacts, and separates context policy from provider transport.
- Cons: Requires cache invalidation rules and token-estimation discipline.

### Option B: Naive full-context prompting

- Pros: Fast to prototype.
- Cons: Breaks down quickly on real repositories, risks provider context-limit failures, and makes cost/latency less predictable.

### Option C: Provider-owned context management only

- Pros: Less runtime logic in `magi-code`.
- Cons: Couples behavior to provider-specific APIs and weakens portability across providers.

## Decision

Chosen: **Use a token-aware context manager with local caching**.

Rationale: Context selection and budgeting are core runtime responsibilities for a coding assistant. The provider layer should receive prepared request context rather than own repository-context policy. Local caching fits the MVP and aligns with the `~/.mc` configuration/cache root.

## Consequences

- **Positive:** More predictable model calls, clearer context-policy testing, and a path to reuse stable repository/context artifacts.
- **Negative:** The MVP must implement invalidation and freshness checks instead of relying on naive prompts.
- **Follow-on constraints:** Cache entries must include enough metadata to determine whether source inputs changed before reuse.

## Implementation Impact

- **Context manager:** Own context selection, ordering, truncation/summarization policy, and token-budget checks.
- **Token estimation:** Use model-aware estimation when available; otherwise use conservative fallback estimates documented in code.
- **Cache location:** Store local cache data under `~/.mc/cache` or a more specific subdirectory beneath it.
- **Invalidation:** Include source identifiers and modification/fingerprint metadata before reusing cached context artifacts.
- **Provider boundary:** Providers receive prepared context and should not perform repository discovery or cache mutation directly.

## Verification

- **Automated:** Once implementation exists, add tests for budget enforcement, cache hit/miss behavior, invalidation on source changes, and provider-independent context preparation.
- **Manual:** Run repeated assistant flows over the same repository and confirm stable context is reused only when inputs remain unchanged.

## Notes

Exact tokenizer libraries, cache serialization format, and summarization algorithms are deferred. Create later ADRs if those choices become migration-sensitive or provider-locking.

## Status History

- 2026-05-13: Accepted
