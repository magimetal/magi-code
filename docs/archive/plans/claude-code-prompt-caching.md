# Claude Code Prompt Caching Implementation Plan

## Objective
Add Anthropic prompt-cache request support to first-class `claude-code` provider so configured `anthropic_cache_ttl` reduces repeated prompt/API costs for Claude Code API-key and OAuth paths. Keep Claude Code no-cache when setting is absent to avoid surprise cache-write billing and OAuth compatibility risk.

## Evidence Snapshot

- Observed: `src/providers/anthropic.rs` already has cache plumbing: `AnthropicProvider::with_cache_ttl`, `anthropic_headers(..., cache_ttl)`, `anthropic_messages_body_with_system_prefix(..., cache_ttl)`, and `anthropic_cache_control_json`.
- Observed: Anthropic body emits top-level `cache_control`: `{"type":"ephemeral"}` for `5m`, `{"type":"ephemeral","ttl":"1h"}` for `1h`.
- Observed: Anthropic headers emit `anthropic-beta: extended-cache-ttl-2025-04-11` only for `AnthropicCacheTtl::OneHour`.
- Observed: `src/providers/claude_code/body.rs` deliberately calls `anthropic_messages_body_with_system_prefix_without_cache_control`, so no Claude Code request can cache today.
- Observed: `src/providers/claude_code/headers.rs` always sends Claude Code betas but never appends `extended-cache-ttl-2025-04-11`.
- Observed: `src/providers/claude_code/mod.rs::ClaudeCodeProvider::new` stores model/auth/transport only; no cache TTL field exists.
- Observed: `src/agent/runner.rs` reads `settings.anthropic_cache_ttl`, but passes it only to `AnthropicProvider`.
- Observed: `src/providers/claude_code/tests.rs::claude_code_body_includes_system_prefix_and_user_messages` asserts `cache_control` is absent.
- Observed: `src/providers/anthropic.rs` already exposes sibling builders: `anthropic_messages_body_with_system_prefix` with cache and `anthropic_messages_body_with_system_prefix_without_cache_control` without cache.
- Inferred: Reusing `anthropic_messages_body_with_system_prefix` is smallest correct path because Claude Code already uses same Anthropic Messages body shape plus system prefix/model aliasing.

## Documentation Decisions

- PRD: skipped. This extends existing `anthropic_cache_ttl` setting to an existing provider; no new product surface or non-obvious product scope.
- RFC: skipped. One established implementation path exists: reuse existing Anthropic cached body/header pattern.
- ADR: skipped. No new subsystem, dependency, persistence format, or runtime architecture change.

## Scope

### In scope

- Store optional cache TTL in `ClaudeCodeProvider`.
- Build Claude Code bodies with `cache_control` only when `anthropic_cache_ttl` is configured.
- Keep cache off when `anthropic_cache_ttl` is absent; this preserves current Claude Code request behavior and avoids surprise cache-write billing.
- Append `extended-cache-ttl-2025-04-11` to existing Claude Code beta header only for configured `1h` TTL.
- Thread `anthropic_cache_ttl` from settings into Claude Code provider in `src/agent/runner.rs` without defaulting `None` to `5m`.
- Update focused tests and user docs.
- Retain the no-cache body builder because Claude Code still needs it when setting is absent.

### Out of scope

- New config keys, CLI flags, auth flows, or provider ids.
- Async/runtime changes.
- New dependencies.
- Prompt-cache key work for OpenAI/Codex/custom providers.
- Changing Anthropic stream parser usage accounting beyond regression coverage.

## Design

Preferred implementation: add optional cache TTL to Claude Code provider and reuse existing Anthropic body builders.

Decision: for Claude Code only, `anthropic_cache_ttl: None` means no `cache_control` and no extended-cache beta. `Some(FiveMinutes)` emits `cache_control: {"type":"ephemeral"}`. `Some(OneHour)` emits `cache_control: {"type":"ephemeral","ttl":"1h"}` plus `extended-cache-ttl-2025-04-11`. Rationale: user acceptance asks for cache when configured and no cache when not configured; Claude Code OAuth compatibility and cache-write billing should not change for users who did not opt in.

- `ClaudeCodeProvider<T>` gains `cache_ttl: Option<AnthropicCacheTtl>`, defaulting to `None` in `new`.
- Add `ClaudeCodeProvider::with_cache_ttl(mut self, cache_ttl: Option<AnthropicCacheTtl>) -> Self`.
- `body::claude_code_messages_body` gains `cache_ttl: Option<AnthropicCacheTtl>`. When `Some(ttl)`, call `anthropic_messages_body_with_system_prefix(&resolved_model, request, Some(system_prefix), ttl)`. When `None`, keep current `anthropic_messages_body_with_system_prefix_without_cache_control(...)` path.
- `headers::claude_code_headers` gains `cache_ttl: Option<AnthropicCacheTtl>` and appends extended-cache beta to existing comma-separated beta list only when value is `Some(AnthropicCacheTtl::OneHour)`.
- Make `ANTHROPIC_EXTENDED_CACHE_TTL_BETA` `pub(crate)` in `src/providers/anthropic.rs` so Claude Code can reuse exact constant. Do not duplicate string unless visibility causes an actual cycle issue.
- Retain `anthropic_messages_body_with_system_prefix_without_cache_control`; Claude Code uses it when no cache TTL is configured.

## Task 1 — Add failure-first Claude Code cache body/header tests

### What
Add/adjust tests proving current gap and desired behavior.

### Where
- `src/providers/claude_code/tests.rs`
- Optional: `src/providers/anthropic.rs` tests only if constant visibility/helper behavior changes need coverage.

### Why
Locks request contract: Claude Code must include cache body/header only when expected and preserve OAuth/API-key header differences.

### Acceptance criteria
- Default provider request with no configured TTL asserts `cache_control` absent.
- Configured `FiveMinutes` provider request asserts `http.body["cache_control"] == json!({"type":"ephemeral"})` and no `ttl` field.
- Configured `OneHour` provider request asserts `http.body["cache_control"] == json!({"type":"ephemeral","ttl":"1h"})`.
- API-key/OAuth, no-cache/5m/1h test matrix validates exact comma-token beta sets: base Claude Code betas preserved exactly once, OAuth-only betas present only on OAuth, extended-cache beta present exactly once only for `1h`.
- Existing OAuth tests still assert bearer auth, `x-app`, Claude Code billing prefix, and no `x-api-key`.

### Guardrails
- Do not use real Claude tokens/API keys in fixtures.
- Do not change auth refresh tests except constructor chaining needed for cache TTL.
- Do not snapshot full secret-bearing headers.

### Verification
- `cargo test claude_code_body`
- `cargo test claude_code_api_key_headers_exclude_oauth_headers`
- `cargo test claude_code_oauth_headers_exclude_api_key_headers`

## Task 2 — Reuse Anthropic cached body builder in Claude Code

### What
Change Claude Code body builder to accept optional cache TTL and choose cached or no-cache Anthropic sibling.

### Where
- `src/providers/claude_code/body.rs`
- `src/providers/anthropic.rs`

### Why
Claude Code request body is Anthropic Messages with model aliasing and Claude Code system prefix. Reusing shared builder keeps cache JSON shape identical to Anthropic provider.

### Acceptance criteria
- `claude_code_messages_body(model, request, is_oauth, cache_ttl)` resolves Claude Code model alias exactly as before.
- API-key system prefix remains `CLAUDE_CODE_SYSTEM_PREFIX`.
- OAuth system prefix remains billing header + Claude Code prefix.
- Body uses `anthropic_messages_body_with_system_prefix(..., ttl)` only when `cache_ttl` is `Some(ttl)`.
- Body uses `anthropic_messages_body_with_system_prefix_without_cache_control(...)` when `cache_ttl` is `None`.
- Existing tool continuation and tool disabling tests still pass.

### Guardrails
- Do not change message ordering, tool result conversion, model alias resolution, or system-prefix text.
- Do not add provider-specific cache JSON in Claude Code when shared Anthropic helper already handles it.

### Verification
- `cargo test claude_code_body_includes_system_prefix_and_user_messages`
- `cargo test claude_code_body_preserves_tool_continuation`
- `cargo test claude_code_body_omits_tools_when_disabled`

## Task 3 — Add Claude Code cache TTL field and header beta plumbing

### What
Store optional TTL on provider and pass it into headers/body during request construction.

### Where
- `src/providers/claude_code/mod.rs`
- `src/providers/claude_code/headers.rs`
- `src/providers/anthropic.rs`

### Why
Provider construction is the seam where settings become request shape; headers need TTL to emit one-hour beta safely.

### Acceptance criteria
- `ClaudeCodeProvider<T>` includes `cache_ttl: Option<AnthropicCacheTtl>` and `Debug` prints it, not auth secrets.
- `new(...)` defaults `cache_ttl` to `None`.
- `with_cache_ttl(...)` accepts `Option<AnthropicCacheTtl>` and stores it.
- `build_http_request` passes `self.cache_ttl` to `headers::claude_code_headers(access_mode, self.cache_ttl)` and `body::claude_code_messages_body(..., self.cache_ttl)`.
- `headers::claude_code_headers` appends `extended-cache-ttl-2025-04-11` only for `Some(OneHour)`.
- Existing base betas remain unchanged for `None` and `Some(FiveMinutes)`.
- Helper test parses beta header by comma and asserts exact token set; do not rely on substring-only checks.

### Guardrails
- Do not widen auth lock scope or hold auth mutex during blocking refresh.
- Do not alter Claude Code URL `?beta=true` behavior.
- Do not duplicate beta values in header string.

### Verification
- `cargo test claude_code_refresh_releases_auth_mutex_during_blocking_io`
- `cargo test claude_code_concurrent_file_refresh_keeps_newer_persisted_credential`

## Task 4 — Thread settings into Claude Code provider construction

### What
Apply existing `anthropic_cache_ttl` setting to Claude Code provider just like Anthropic provider.

### Where
- `src/agent/runner.rs`
- Optional tests in existing runner/config test module if present.

### Why
User-configured TTL currently stops at Anthropic provider; Claude Code needs same config path to reduce costs.

### Acceptance criteria
- In `provider_from_selection_with_anthropic_cache_ttl`, pass the existing `anthropic_cache_ttl` `Option<AnthropicCacheTtl>` directly for `CLAUDE_CODE_PROVIDER` arms; do not call `unwrap_or_default()` for Claude Code.
- OAuth arm constructs `ClaudeCodeProvider::new(...).with_cache_ttl(anthropic_cache_ttl)`.
- API-key arm constructs `ClaudeCodeProvider::new(...).with_cache_ttl(anthropic_cache_ttl)`.
- NoAuth arm remains rejection-only.
- Anthropic provider behavior remains unchanged and may continue `unwrap_or_default()`.
- Add focused runner/settings wiring coverage. Test must fail if `CLAUDE_CODE_PROVIDER` arms omit `.with_cache_ttl(anthropic_cache_ttl)`. Preferred: introduce smallest test-only seam/factory or concrete provider test path that proves `Some(OneHour)` from `provider_from_selection_with_anthropic_cache_ttl` makes Claude Code request body emit `ttl: "1h"` and beta header include extended-cache token. Do not rely solely on direct `ClaudeCodeProvider::new(...).with_cache_ttl(...)` tests.
- No `src/config/settings.rs` schema/model change needed unless docs/tests reveal missing description; existing enum/settings parse tests remain valid.

### Guardrails
- Do not send OpenAI/Codex credentials to Claude Code.
- Do not change provider selection or auth fallback semantics.
- Do not mutate process environment in tests.

### Verification
- `cargo test provider_selection`
- Focused new runner/settings plumbing test proving Claude Code receives `anthropic_cache_ttl` from `provider_from_selection_with_anthropic_cache_ttl`.

## Task 5 — Verify usage parsing regression surface

### What
Confirm Claude Code still uses `AnthropicStreamParser` and cached-token usage fields remain parsed.

### Where
- `src/providers/claude_code/mod.rs`
- `src/providers/anthropic.rs`
- `src/providers/claude_code/tests.rs`

### Why
Request caching only saves cost if stream usage can still report cache read tokens; Claude Code already routes through Anthropic parser.

### Acceptance criteria
- `ClaudeCodeProvider::stream_cancellable` still constructs `AnthropicStreamParser::default()`.
- Existing or new Claude Code stream test includes Anthropic usage payload with `cache_read_input_tokens` and asserts emitted `Usage.cache_read` value.
- No regression to text/tool/done parsing test.

### Guardrails
- Do not fork Anthropic stream parser for Claude Code.
- Do not change `ProviderEvent` or `Usage` public shape.

### Verification
- `cargo test claude_code_stream_uses_anthropic_parser_for_text_tool_usage_and_done`
- Add/run `cargo test claude_code_stream_reports_cache_read_usage` if new test added.

## Task 6 — Update user documentation

### What
Document that existing `anthropic_cache_ttl` applies to both `anthropic` and `claude-code` providers.

### Where
- `README.md`
- `docs/features/configuration.md`
- Optional provider auth/config docs if they already mention Claude Code billing/cost behavior.

### Why
Behavior of existing user-visible setting expands. Users need to know Claude Code direct HTTP path can cache prompts only when `anthropic_cache_ttl` is configured; cache writes can increase cost and savings are not guaranteed.

### Acceptance criteria
- Docs list accepted values: `"5m"` and `"1h"`.
- Docs state scope: Anthropic Messages provider and Claude Code direct provider.
- Docs state non-secret setting stored in `settings.json`.
- Docs state Claude Code sends no cache control when `anthropic_cache_ttl` is absent.
- Docs state cache writes can increase cost, cache savings depend on provider cache eligibility/minimum cacheable length/repeated prompt shape, and savings are not guaranteed.
- Docs avoid claiming guaranteed savings; phrase as provider prompt-cache request support / can reduce repeat prompt cost.

### Guardrails
- Do not document secrets or OAuth token paths beyond existing docs.
- Do not imply OpenAI/Codex/custom providers use `anthropic_cache_ttl`.

### Verification
- Manual read of changed docs.
- `grep -n "anthropic_cache_ttl" README.md docs/features/configuration.md`

## Task 7 — Dead code cleanup and full verification

### What
Remove unused imports created by switching to optional cached builder and run full project checks.

### Where
- `src/providers/anthropic.rs`
- `src/providers/claude_code/*.rs`
- Any changed docs/tests.

### Why
Dead cache-builder paths and imports obscure request contract and can hide stale no-cache assumptions.

### Acceptance criteria
- No unused imports remain.
- `anthropic_messages_body_with_system_prefix_without_cache_control` is retained because Claude Code no-setting path uses it.
- Verification commands pass.

### Guardrails
- Do not remove Anthropic no-cache behavior if still needed by tests or future explicit no-cache path in Claude Code.
- Do not do broad provider refactors.

### Verification
- `cargo fmt --check`
- `cargo check`
- `cargo test --quiet`
- `cargo clippy -- -D warnings`

## Risks / Unknowns

- Unknown: Claude Code OAuth backend may reject top-level `cache_control` or extended-cache beta despite Anthropic Messages parity. Mitigation: only send cache fields when user configures `anthropic_cache_ttl`; tests cover request shape, and docs explain compatibility/cost caveat.
- Risk: beta header concatenation could drop or duplicate Claude Code required betas. Mitigation: tests assert exact comma-token sets, not substring-only presence.
- Risk: runner plumbing could be omitted while provider constructor tests pass. Mitigation: add focused provider-selection/settings test that fails without `.with_cache_ttl(anthropic_cache_ttl)` on Claude Code arms.
- Risk: cache writes can cost more than no-cache calls for non-reused prompts. Mitigation: default Claude Code no-cache when setting absent and document no guaranteed savings.

## Final Verification Expectations

Run from repo root:

```bash
cargo fmt --check
cargo check
cargo test --quiet
cargo clippy -- -D warnings
```

Use `cargo test --quiet` for full suite because local project guidance says plain `cargo test` can hit bounded-output broken pipe while listing many tests.
