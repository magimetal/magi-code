# Provider Caching Audit Corrections

## Objective

Correct confirmed provider-cache accounting, capability policy, opt-in behavior, documentation, static-audit, and test gaps. Preserve blocking provider architecture and credential boundaries. Do not claim undocumented Codex backend behavior as verified.

## Pre-correction Evidence

- **Observed:** `src/providers/stream/mod.rs::parse_usage` reads root `usage.cache_write_tokens` only. Current OpenAI prompt-caching documentation reports Chat Completions cache writes at `usage.prompt_tokens_details.cache_write_tokens`; Responses still report cache writes as `cache_write_tokens`.
- **Observed:** `src/agent/provider_stream.rs::provider_usage_input_tokens` applies Anthropic cache-read/write accounting only when provider id is `anthropic`. `claude-code` emits same `Usage` fields through `AnthropicStreamParser`, so its context display/calibration excludes cached input.
- **Observed:** `src/thinking.rs::resolve_capability_levels` treats every custom `gpt-like` provider as supporting generic effort levels despite absent or `supports_reasoning: false` catalog data. `reasoning_protocol` selects body field dialect, not verified model capability.
- **Observed:** `Settings::anthropic_cache_ttl` defaults to `None`, while `provider_from_selection_with_anthropic_cache_ttl` changes `None` to five-minute caching for first-class Anthropic. README/configuration say cache fields are enabled by optional setting.
- **Observed:** `src/providers/anthropic.rs` and `src/providers/claude_code/headers.rs` send `extended-cache-ttl-2025-04-11` for one-hour TTL.
- **Observed via current Anthropic Platform documentation:** one-hour cache TTL is generally available without beta header; top-level `cache_control` is automatic caching, which handles growing conversations and includes ordered `tools`, `system`, then `messages` prefixes.
- **Observed:** `scripts/audit_prompt_cache.py --repo . --strict` currently exits `2`: script requires obsolete `src/providers/stream.rs`; runtime parser moved to `src/providers/stream/mod.rs`. Its feature doc falsely reports a passing 12-finding audit.
- **Observed:** Codex body emits `prompt_cache_key`, but public OpenAI documentation describes public Responses/Chat APIs, not `https://chatgpt.com/backend-api/codex/responses`. Existing plan `docs/plans/prompt-cache-gap-fixes.md` also labels that contract unknown.
- **Observed:** `docs/features/provider-authentication.md` calls `claude-code` a direct Anthropic Messages API provider while its credential route is Claude Code OAuth/API-key fallback. Wording needs to distinguish transport from product/subscription semantics.

## Finding Disposition Matrix

| Audit finding | Disposition | Decision / evidence |
| --- | --- | --- |
| OpenAI nested cache-write parsing | Code fix | Parse root Responses cache writes plus nested `input_tokens_details` and `prompt_tokens_details` values; preserve absent-as-zero behavior. |
| Claude Code cached-token context accounting | Code fix | Treat `claude-code` as Anthropic usage semantics for exact input context calibration/display. |
| Custom OpenAI-compatible capability handling | Code fix + documentation correction | `reasoning_protocol` remains request dialect. Metadata-free and `supports_reasoning: false` custom GPT-like models expose `default` only; non-empty `reasoning_efforts` wins; boolean `true` permits generic levels. Existing persisted unsupported levels retain current non-destructive clamp to `default`. |
| Anthropic default cache policy/docs mismatch | Code fix + documentation correction | `anthropic_cache_ttl: None` means no cache control for both `anthropic` and `claude-code`; explicit `5m`/`1h` opt in. This matches existing setting default and published docs, avoids unrequested cache-write billing. |
| Codex prompt-cache key scope | Deferred with evidence | No public authoritative contract for Codex backend cache-key acceptance/scope. Keep current wire shape unchanged in this correction; static audit and docs must report it unverified, not PASS. Revisit only with authoritative Codex contract or credentialed maintainer capture scrubbed of secrets. |
| Anthropic breakpoint strategy/tool stability | Validated no-change + regression tests | Retain request-wide automatic `cache_control`; it is documented for growing conversations and caches ordered tools/system/messages. Do not add explicit block breakpoints without stable-prefix segmentation policy. Tool-list changes naturally miss rather than reuse incompatible cache. |
| Claude Code terminology | Documentation correction | Describe `claude-code` as direct HTTP Messages transport using Claude Code OAuth credentials or explicit provider-keyed API-key fallback; do not call API-key fallback subscription access. |
| Stale one-hour TTL beta header | Code fix | Remove obsolete extended-TTL beta token but retain `cache_control.ttl: "1h"` body shape. |
| Stale audit claims | Code fix + documentation correction | Repair moved parser path, replace claimed fixed counts with command-derived output, and classify Codex confidence accurately. |
| Missing caching tests | Code fix | Add hermetic tests covering every changed request/accounting/audit behavior; no live credentials. |

## Documentation Decision

- **PRD:** completed. [PRD-0074](../prd/0074-metadata-gated-custom-gpt-like-reasoning-capability.md) records metadata-gated custom GPT-like reasoning capability, has status `Completed`, and supersedes PRD-0073.
- **RFC:** skipped. No open alternative remains: implementation preserves established request-dialect boundaries while applying accepted capability policy.
- **ADR:** accepted. [ADR-0051](../adr/0051-metadata-gated-custom-gpt-like-reasoning-capability.md) records metadata-gated capability resolution, has status `Accepted`, and supersedes ADR-0049.

## Completion Record

- **Provided completion evidence:** Implementation and review are complete for Tasks 1–9. The working-tree changelog records the corrected policy and governance references.
- **Observed governance reconciliation:** ADR-0051 and PRD-0074 replace ADR-0049 and PRD-0073 respectively; both preserve the unresolved Codex backend cache-key scope.
- **Observed closure status:** `CHANGELOG.md` links PRD-0074 and ADR-0051 and states that `reasoning_protocol` is request dialect, not model capability.
- **Verification completed for this plan update:** readback confirms governance decisions and closure record; `git diff --check` must remain clean.
- **Residual WARN by design:** Codex `prompt_cache_key` acceptance and scope remain unverified. Static audit/docs must retain this as `WARN`, and strict audit therefore remains non-zero unless an explicit documented exclusion is supplied.

## Tasks

### 1. Repair OpenAI cache-write telemetry parsing

**What**

Update `parse_usage` to read cache writes from following compatible locations, using first present numeric value in stated order:

1. `usage.cache_write_tokens` and nested `response.usage.cache_write_tokens` through existing usage selection.
2. `usage.input_tokens_details.cache_write_tokens`.
3. `usage.prompt_tokens_details.cache_write_tokens`.

Keep existing cache-read precedence: `input_tokens_details.cached_tokens` before `prompt_tokens_details.cached_tokens`. Keep missing/non-numeric values at zero and retain current total-token semantics.

**Where**

- `src/providers/stream/mod.rs::{parse_usage, tests}`
- `scripts/check_prompt_cache_live.py::{collect_usage, self-test}` only if its field collector does not already report nested cache-write locations.

**Why**

Chat cache writes are currently invisible despite being reported under prompt-token details. Correct usage drives cost diagnostics and cache audit evidence.

**Acceptance criteria**

- Synthetic Responses root cache-write payload maps to `Usage.cache_write`.
- Synthetic nested Responses and Chat payloads map to `Usage.cache_write`.
- When root and nested values coexist, root wins deterministically.
- Parser still accepts partial usage and does not panic on malformed detail objects.

**Guardrails**

- Do not alter SSE completion, text/tool parsing, total-token accumulation, or public `Usage` shape.
- Do not log raw provider payloads or credentials.

**Verification**

```sh
cargo test prompt_cache_usage_parser
python3 scripts/check_prompt_cache_live.py --self-test
```

### 2. Share Anthropic-family provider usage accounting with Claude Code

**What**

Replace provider-id-only accounting predicate in `provider_usage_input_tokens` with smallest crate-private Anthropic-family classification covering exactly `anthropic` and `claude-code`. Apply cache read/write additions only to those two providers; retain OpenAI/custom accounting behavior.

Add a focused continuation test identical to current Anthropic calibration case but with provider id `claude-code`; assert exact first request `input + cache_read + cache_write` value and second-request `LastProviderUsage` calibration.

**Where**

- `src/agent/provider_stream.rs::{provider_usage_input_tokens, tests}`
- `src/agent/tests/prompt_context.rs`

**Why**

Claude Code uses `AnthropicStreamParser`; displaying only uncached input understates actual request context and makes follow-up projections wrong.

**Acceptance criteria**

- `anthropic` and `claude-code` produce identical input accounting for same `Usage`.
- Unrelated custom/OpenAI provider input accounting remains `usage_input_tokens(usage)`.
- Existing Anthropic regression continues to pass.

**Guardrails**

- Do not change provider selection/auth routing or session persistence.
- Do not infer provider family from model name.

**Verification**

```sh
cargo test anthropic_context_projection
cargo test claude_code_context_projection
```

### 3. Make custom-provider effort availability evidence-based

**What**

Change `src/thinking.rs::resolve_capability_levels` so `CustomReasoningProtocol::GptLike` controls GPT-like request fields only. Capability resolution order:

1. Non-empty catalog `reasoning_efforts`: normalize and use exact list.
2. `supports_reasoning == Some(true)`: expose existing generic effort list.
3. Missing metadata or `Some(false)`: expose `default` only.

Retain `AnthropicLike` current protocol-specific intersection and retain `resolve_thinking_level` non-destructive clamp of persisted unsupported values to `default`. Update feature docs and README to remove “provider-wide capability assertion” wording and state metadata requirement/fallback.

**Where**

- `src/thinking.rs::{resolve_capability_levels, tests}`
- `README.md` configuration essentials
- `docs/features/configuration.md` custom-provider reasoning section and settings table
- `docs/features/provider-authentication.md` custom-provider capability wording if duplicated

**Why**

A custom endpoint accepting OpenAI-shaped requests does not prove every model accepts reasoning-effort parameters. Current default can send unsupported fields to metadata-free models.

**Acceptance criteria**

- Metadata-free and explicit-false custom GPT-like models offer only `default`.
- Explicit-true custom GPT-like models offer generic levels.
- Exact catalog efforts override boolean/fallback data.
- Existing `anthropic-like` test matrix remains unchanged.
- Persisted `high` on an unsupported metadata-free custom model resolves to `default` without changing settings file.

**Guardrails**

- Do not add configuration keys or dependencies.
- Do not change endpoint selection, body dialect, catalog discovery, or credential lookup.
- Do not advertise capability from model aliases, labels, base URLs, or `extra_models`.

**Verification**

```sh
cargo test custom_gpt_like
cargo test explicit_catalog_efforts
cargo test persisted_unsupported_level
```

### 4. Make Anthropic cache opt-in consistently

**What**

Represent first-class Anthropic cache TTL as optional through provider construction and body/header construction. `None` omits top-level `cache_control`; `Some(FiveMinutes)` emits `{"type":"ephemeral"}`; `Some(OneHour)` emits `{"type":"ephemeral","ttl":"1h"}`. Remove `unwrap_or_default()` from Anthropic runner wiring.

Keep Claude Code existing optional behavior aligned. Update README/configuration/provider docs so both providers state cache fields are absent unless `anthropic_cache_ttl` is explicitly set.

**Where**

- `src/providers/anthropic.rs::{AnthropicProvider, body/header helpers, tests}`
- `src/agent/runner.rs::provider_from_selection_with_anthropic_cache_ttl`
- `README.md`
- `docs/features/configuration.md`
- `docs/features/provider-authentication.md` if caching scope is stated there

**Why**

Current default writes provider cache entries while configuration contract calls caching optional. Explicit opt-in prevents unexpected cache-write billing and aligns first-class Anthropic with Claude Code.

**Acceptance criteria**

- Default `AnthropicProvider::new` body has no `cache_control` and no one-hour-specific header.
- Runner passes `None` unchanged to Anthropic and Claude Code.
- Explicit 5m/1h bodies remain exact and documentation states cost/savings are provider-dependent.
- Settings schema remains compatible: omitted field remains valid; `"5m"` and `"1h"` remain accepted.

**Guardrails**

- Do not add a flag, alter settings serialization, or change API-key/OAuth lanes.
- Do not claim a cache hit or savings guarantee.

**Verification**

```sh
cargo test anthropic_request_default
cargo test anthropic_request_one_hour
cargo test provider_selection_threads_anthropic_cache_ttl
```

### 5. Remove obsolete extended-TTL beta header

**What**

Remove `ANTHROPIC_EXTENDED_CACHE_TTL_BETA` and all conditional header insertion. Simplify helper signatures/callers made unnecessary. Preserve regular Claude Code base/OAuth beta tokens and preserve one-hour cache-control body TTL.

**Where**

- `src/providers/anthropic.rs::{ANTHROPIC_EXTENDED_CACHE_TTL_BETA, anthropic_headers}`
- `src/providers/claude_code/headers.rs`
- `src/providers/claude_code/tests.rs`
- `src/providers/anthropic.rs` tests

**Why**

Anthropic release notes state one-hour TTL is generally available and needs no beta header. Leaving obsolete preview signaling increases upstream compatibility risk.

**Acceptance criteria**

- One-hour Anthropic and Claude Code requests retain `cache_control.ttl == "1h"`.
- First-class Anthropic has no `anthropic-beta` header solely due to cache TTL.
- Claude Code API-key/OAuth headers retain their existing required beta token sets exactly, without extended-cache token.
- Obsolete constant and unused header parameters/imports are removed.

**Guardrails**

- Do not remove the `1h` setting/value or regular Claude Code beta tokens.
- Do not alter `?beta=true`, OAuth billing marker, auth refresh, or request body order.

**Verification**

```sh
cargo test anthropic_request_one_hour
cargo test claude_code_body_and_api_key_headers_include_one_hour_cache_when_configured
cargo test claude_code_oauth_headers_exclude_api_key_headers
```

### 6. Lock Anthropic automatic-cache and tool-prefix behavior

**What**

Add focused hermetic body tests documenting intended no-change behavior: configured request-wide automatic cache control, stable conversion/order of tool definitions, top-level system text, and messages; tool disabling removes tools and therefore changes the request prefix instead of reusing an incompatible one. Keep automatic request-wide strategy; do not introduce explicit block-level breakpoints.

**Where**

- `src/providers/anthropic.rs` tests
- `src/providers/claude_code/tests.rs` where shared body behavior needs coverage

**Why**

Current implementation matches provider automatic-cache strategy. Regression tests prevent accidental migration to an invalid or unstable breakpoint shape.

**Acceptance criteria**

- Tests prove configured cache control is top-level, not attached to an arbitrary mutable message/tool block.
- Tests assert tools precede system/messages as distinct body fields and tool conversion remains deterministic.
- Tests assert disabling tools omits only tools and does not fabricate cache markers.

**Guardrails**

- Do not add explicit `cache_control` blocks, duplicate breakpoints, or cache policy abstractions.
- Do not mistake cache misses from changed tools for correctness failures.

**Verification**

```sh
cargo test anthropic_request_converts_tools
cargo test anthropic_request_omits_tools_when_disabled
cargo test claude_code_body_omits_tools_when_disabled
```

### 7. Repair static audit contract and stale cache documentation

**What**

Update `scripts/audit_prompt_cache.py` to use current module layout (`src/providers/stream/mod.rs`) and validate production source, not comments/tests. Extend usage evidence for nested cache-write parsing. Make Codex result explicitly `WARN`/unverified (or `N/A` if separated from supported public endpoint audit) rather than `PASS`; strict mode must fail on that unresolved claim unless exclusion is explicit and documented.

Update fixture generator/self-test for moved stream layout and nested cache-write evidence. Update `docs/features/prompt-cache-audit-scripts.md` with actual result generated after script change, current source paths, and Codex limitation. Remove hard-coded `PASS=12` and any language equating static body evidence with verified Codex cache behavior.

**Where**

- `scripts/audit_prompt_cache.py`
- `scripts/fixtures/prompt_cache_audit/` only files required by revised self-test
- `docs/features/prompt-cache-audit-scripts.md`
- `README.md` only if its cache wording duplicates stale audit claim

**Why**

Current audit is nonfunctional after module move, while docs claim successful strict verification. A passing static check must not overstate unknown backend behavior.

**Acceptance criteria**

- `--self-test` passes using current source layout.
- Default repo audit runs to a result, never errors for obsolete `stream.rs` path.
- Audit reports nested cache-write parsing as production evidence.
- Codex outcome is visibly unverified; docs explain this is not live/cache-hit proof.
- Docs use observed output from final command instead of invented count totals.

**Guardrails**

- Do not make audit pass by comments, fixtures, or `#[cfg(test)]` code.
- Do not use live credentials/network in default verification.
- Do not downgrade confirmed code gaps to passing status.

**Verification**

```sh
python3 scripts/audit_prompt_cache.py --self-test
python3 scripts/audit_prompt_cache.py --repo .
python3 scripts/audit_prompt_cache.py --repo . --strict
```

### 8. Correct Claude Code terminology and complete documentation reconciliation

**What**

Revise provider/auth/config documentation to distinguish:

- direct HTTP Anthropic Messages transport from spawning Claude CLI;
- Claude Code OAuth credentials from Anthropic API-key fallback;
- API-key fallback billing from Claude Code subscription access;
- cache request opt-in from guaranteed reuse/savings;
- evidence-based custom capability availability from `reasoning_protocol` wire dialect.

State Codex cache-scope evidence remains unresolved; remove any statement that static audit verifies the backend cache contract.

**Where**

- `README.md`
- `docs/features/provider-authentication.md`
- `docs/features/configuration.md`
- `docs/features/prompt-cache-audit-scripts.md`
- `docs/features/sessions-context-cache.md` only if provider-cache wording needs the Codex limitation

**Why**

User-facing docs currently mix credential/product terminology and report cache guarantees not supported by current evidence.

**Acceptance criteria**

- No doc says `reasoning_protocol: gpt-like` proves all configured models support generic effort levels.
- No doc says absent `anthropic_cache_ttl` enables caching.
- No doc calls API-key fallback Claude Code subscription access.
- Cache text keeps eligibility, minimum-length, request-shape, and repeated-prefix caveats.
- Examples are secret-free and align with runtime settings.

**Guardrails**

- Do not edit PRD/ADR/RFC artifacts.
- Do not document secret paths beyond existing credential safety guidance.
- Do not claim live validation without it.

**Verification**

```sh
rg -n "provider-wide capability assertion|metadata-free GPT-like|PASS=12|WARN=0 FAIL=0|extended-cache-ttl-2025-04-11" README.md docs/features
rg -n "anthropic_cache_ttl|Claude Code|prompt_cache_key|reasoning_protocol" README.md docs/features
```

### 9. Dead-code cleanup and final credential-free verification

**What**

Remove obsolete header constants, unused optional-TTL/header parameters, imports, test names/assertions, stale fixture paths, and superseded documentation claims introduced by preceding tasks. Run focused tests before required project checks.

**Where**

All files changed by Tasks 1–8 only.

**Why**

Cache behavior is provider contract code. Dead compatibility scaffolding and stale docs obscure enabled/default behavior and mislead later audits.

**Acceptance criteria**

- No unused imports, dead helpers, or obsolete extended-TTL symbols remain.
- Every disposition marked code fix has a focused regression test.
- Default verification is fully offline/credential-free.
- Deferred Codex behavior remains named as unresolved in audit/docs/final report.

**Guardrails**

- Do not modify unrelated providers, lockfiles, dependencies, or synchronous architecture.
- Do not run live provider smoke tests by default.
- Do not commit, push, or change branch.

**Verification**

```sh
cargo fmt --check
cargo test prompt_cache
cargo test claude_code
cargo test anthropic
cargo test custom_gpt_like
cargo check
cargo test --quiet
cargo clippy -- -D warnings
```

## Risks / Unknowns

- **Deferred / Unknown:** Public OpenAI documentation does not establish `prompt_cache_key` behavior for Codex backend. Static audit must communicate uncertainty, not delete or alter Codex request shape without authority.
- **Observed compatibility effect:** Removing implicit Anthropic five-minute caching stops unconfigured cache writes. It is intentional contract alignment; explicit existing `"5m"`/`"1h"` configurations preserve behavior.
- **Observed compatibility effect:** Metadata-free custom GPT-like models no longer receive effort parameters. Persisted settings clamp to `default`, preventing unsupported request fields rather than failing configuration load.
- **Observed upstream change:** Anthropic one-hour TTL no longer requires beta header. Retaining obsolete header is higher risk than removing it; keep body TTL and focused request tests.
- **Unknown:** Claude Code OAuth service may have additional undocumented cache constraints. Existing explicit opt-in and request-shape tests remain; no credentialed test is part of default gate.

## Final Closure

Historical sequencing in Tasks 1–9 remains intact. Implementation is complete per supplied implementation/review evidence. Governance reconciliation is complete through PRD-0074 and ADR-0051. Codex cache scope remains deliberate unresolved `WARN`, not an implementation failure or a verified backend contract.
