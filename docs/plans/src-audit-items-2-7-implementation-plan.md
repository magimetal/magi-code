# Src Audit Items 2-7 Implementation Plan

## Objective
Implement the approved `src/` Rust code-quality audit repairs for items 2-7 while explicitly preserving item 1: the unbounded provider/tool continuation loop is intentional and must not be changed.

## Scope and Constraints
- Repository: `/Users/magimetal/Dev/magi-code`.
- Approved items only:
  2. Provider/network timeout and cancellation behavior.
  3. Model catalog diagnostics.
  4. Custom provider URL credential sanitization/rejection.
  5. Public API surface containment.
  6. Maintainability hotspots.
  7. Cargo/dependency posture.
- Do not modify the provider/tool continuation loop, continuation limits, or loop termination semantics.
- Keep the blocking/synchronous runtime; do not add async casually.
- Preserve credential secrecy; do not route `OPENAI_API_KEY`, `MC_API_KEY`, or `--api-key` into `openai-codex`.
- Do not widen cwd/root/tool/shell/subagent/provider access.
- Public API contraction requires integration-test evidence or a deprecation path.
- Cargo feature/dependency changes require feature-matrix verification.

## Observed Starting Evidence
- `src/providers/transport.rs` bounds connect time and caller idle wait, but the spawned blocking reader thread can remain blocked after an idle timeout until the read returns.
- `src/model_catalog.rs` enriches from `https://models.dev/api.json` using `reqwest::blocking::Client::new()` without explicit timeout and silently ignores enrichment failures.
- `src/model_catalog.rs` uses `read_settings(paths).unwrap_or_default()` and `read_auth(paths).unwrap_or_default()` in aggregated catalog loading, reducing diagnostic quality.
- `src/providers/transport.rs` includes the full `request.url` in HTTP-status errors; `src/config/mod.rs` normalizes custom provider base URLs with string checks and does not reject URL userinfo explicitly.
- `src/lib.rs` publicly exposes `commands`, `config`, `context`, `instructions`, `sessions`, `skills`, plus provider types; only `tests/foundation.rs` covers a small part of this surface.
- Large modules include `src/tui/mod.rs`, `src/tui/state.rs`, `src/agent.rs`, and `src/config/mod.rs`; splits should follow existing documented seams only when they reduce risk.
- `Cargo.toml` has no feature gates and uses unconditional TUI/rendering/developer dependencies; provider headers also include hardcoded version/user-agent assumptions in `src/providers/openai.rs`.

## Recommended Repair Batches
1. **Security/resource boundary batch:** Tasks 1-3. Fix timeout/cancellation diagnostics and URL/credential exposure first.
2. **Diagnostics/API batch:** Tasks 4-5. Make failures observable, then contain public API with compatibility evidence.
3. **Maintainability/dependency batch:** Tasks 6-7. Only split modules or feature-gate dependencies where tests prove behavior is preserved.
4. **Final verification batch:** Task 8.

## Ordered Tasks

### Task 1 — Add targeted regression tests and seams for approved items only
**What**
Add focused tests before implementation for items 2-7. For hard-to-test network paths, introduce the smallest private injectable helpers/seams needed for tests, without changing runtime behavior yet.

**References**
- `src/providers/transport.rs`
- `src/providers/openai.rs`
- `src/config/mod.rs`
- `src/model_catalog.rs`
- `src/lib.rs`
- `tests/foundation.rs`
- `Cargo.toml`

**Acceptance criteria**
- Tests cover custom provider base URLs containing userinfo, e.g. `https://user:pass@example.com/v1`, and expect rejection before persistence/use.
- Tests cover provider HTTP-status error rendering with a credential-bearing URL and expect redacted/sanitized endpoint output.
- Tests cover model catalog settings/auth read failures producing notices or typed diagnostics instead of silent defaults.
- Tests cover `models.dev` enrichment failure/timeout using an injectable fetch helper and assert base catalog entries still load with a non-secret diagnostic path if diagnostics are exposed.
- Tests document existing public imports from `magi_code` in `tests/foundation.rs` before any API contraction.
- Tests do not exercise or assert any provider/tool continuation loop limit changes.

**Guardrails**
- Do not add real network-dependent tests; use fake transports/helpers.
- Do not add secrets to fixtures or snapshots.
- Do not make public APIs public only to test private internals; prefer module tests.

**Verification**
- Pre-fix targeted commands expected to fail for the audited behavior, not compile errors:
  - `cargo test custom_provider -- --nocapture`
  - `cargo test provider_http_error -- --nocapture`
  - `cargo test model_catalog -- --nocapture`
  - `cargo test context_public_api_exposes_message_and_usage_types -- --nocapture`

### Task 2 — Bound provider/model-catalog network waits without changing continuation semantics
**What**
Harden blocking network calls and cancellation-adjacent behavior for provider streams and model catalog discovery while preserving the intentionally unbounded continuation loop.

**References**
- `src/providers/transport.rs`: `stream_reader_with_idle_timeout`, `provider_client_builder`, HTTP-status errors.
- `src/providers/openai.rs`: `OpenAiCompatibleProvider::discover_model_catalog`, `OpenAiCodexProvider::discover_model_catalog`.
- `src/model_catalog.rs`: `fetch_live_openai_codex_catalog`, `enrich_with_models_dev`, `load_aggregated_catalog`.
- TUI/subagent cancellation call sites only if diagnostics currently misrepresent cancellation; do not widen cancellation semantics.

**Acceptance criteria**
- All model-catalog HTTP clients use explicit connect and total/read timeouts.
- `models.dev` enrichment cannot block model catalog loading indefinitely; on timeout/failure, base provider entries remain usable.
- Provider stream idle timeout still returns promptly to the caller and emits the existing idle-timeout class of error.
- Code comments accurately state the residual blocked-reader-thread limitation if `reqwest::blocking` cannot be force-cancelled safely.
- No changes are made to continuation-loop bounds, tool-call continuation order, or provider retry attempt count unless separately justified by tests for item 2.

**Guardrails**
- Do not introduce async runtime machinery.
- Do not abort threads unsafely.
- Do not change OpenAI/Codex auth routing or request-body semantics.

**Verification**
- `cargo test provider_stream_idle_timeout_returns_error_with_stalled_reader -- --nocapture`
- `cargo test provider_client_uses_connect_and_read_idle_timeouts -- --nocapture`
- `cargo test model_catalog -- --nocapture`
- `cargo test providers -- --nocapture`

### Task 3 — Sanitize provider URLs and reject credential-bearing custom provider URLs
**What**
Prevent credentials in configured provider URLs and sanitize URLs shown in provider errors.

**References**
- `src/config/mod.rs`: `normalize_custom_provider_base_url`, `make_custom_provider_config`, custom-provider tests.
- `src/providers/transport.rs`: HTTP-status error construction.
- `src/providers/openai.rs`: `OpenAiCompatibleProvider::custom`, `build_http_request`, `build_model_catalog_request`.
- `README.md` only if custom-provider URL examples or error contracts change.

**Acceptance criteria**
- `normalize_custom_provider_base_url` rejects any URL with username or password/userinfo.
- URL validation uses structured parsing or equivalently strict checks for scheme, host, path, and userinfo; localhost HTTP allowance remains limited to loopback.
- Provider HTTP errors never include URL userinfo, query secrets, bearer tokens, API keys, or account ids.
- Custom provider request URLs remain `{base}/chat/completions` and `{base}/models` for valid base URLs.
- Existing custom no-auth and env-backed provider behavior remains unchanged.

**Guardrails**
- Do not allow standard OpenAI/Codex credentials to satisfy custom provider auth.
- Do not weaken failed-body redaction.
- Do not expand allowed URL schemes or remote `http://` hosts.

**Verification**
- `cargo test custom_provider -- --nocapture`
- `cargo test redact_response_body_removes_failed_response_secrets -- --nocapture`
- `cargo test providers -- --nocapture`
- Structural check: `grep -R "provider request failed for" -n src/providers src/model_catalog.rs` and inspect URL sanitization.

### Task 4 — Improve model catalog diagnostics without leaking secrets
**What**
Replace silent catalog fallbacks with user-actionable notices while preserving stale-cache behavior and credential secrecy.

**References**
- `src/model_catalog.rs`: `load_aggregated_catalog`, `load_openai_codex_catalog`, `fetch_live_openai_codex_catalog`, `enrich_with_models_dev`, cache helpers/tests.
- `src/config/mod.rs`: `read_settings`, `read_auth`, `resolve_provider_credential` error surfaces.
- CLI/TUI model display call sites if notices are already surfaced there.

**Acceptance criteria**
- Settings/auth read failures produce notices or returned diagnostics instead of `unwrap_or_default()` masking.
- Catalog cache parse/schema failures remain non-fatal where appropriate but are distinguishable from “no cache exists” in diagnostics when user action is useful.
- `models.dev` enrichment failure does not fail the main catalog but can be diagnosed in tests/logical notices if surfaced.
- Diagnostics name providers and remediation steps but never include tokens, auth headers, account ids, or credential body text.
- Existing stale-cache acceptance remains: usable stale entries may be returned with an explicit stale/live-refresh-failed notice.

**Guardrails**
- Do not make `/model` unusable when optional enrichment fails.
- Do not convert every internal parse miss into noisy UI output; prefer actionable diagnostics.
- Do not change catalog cache file locations or credential-free cache contents.

**Verification**
- `cargo test model_catalog -- --nocapture`
- `cargo test custom_provider_missing_env_is_not_selectable_from_stale_cache -- --nocapture`
- `cargo test model_catalog_cache_round_trips_under_mc_cache_without_secrets -- --nocapture`

### Task 5 — Contain the public crate API surface with evidence or deprecation path
**What**
Audit `src/lib.rs` public exports, add integration coverage for intentionally supported APIs, and make any contraction conservative.

**References**
- `src/lib.rs`
- `tests/foundation.rs`
- Public modules currently exported: `commands`, `config`, `context`, `instructions`, `sessions`, `skills`.
- Provider re-exports: `ChatMessage`, `MessageRole`, `Usage`.

**Acceptance criteria**
- Every remaining public export has at least one of: documented compatibility reason in `src/lib.rs`, integration-test import in `tests/foundation.rs`, or clear external-use/deprecation note.
- Any removal is limited to exports with no in-repo integration evidence and no documented compatibility rationale, or is staged with deprecation if external compatibility is uncertain.
- Provider/agent/shell/subagent/TUI/tool internals remain private.
- No new broad public modules are added.

**Guardrails**
- Do not break the shipped binary entrypoint `run_from_env()`.
- Do not rename the binary or add an `mc` Cargo bin.
- Do not expose internals to make tests easier.

**Verification**
- `cargo test --test foundation -- --nocapture`
- `cargo check`
- Structural check: `sed -n '1,120p' src/lib.rs` and inspect public export rationale.

### Task 6 — Split maintainability hotspots only along documented seams
**What**
Reduce risk in large modules with small, behavior-preserving extractions only where the seam is already clear and test coverage exists.

**References**
- `src/agent.rs` and `src/agent/` existing directory.
- `src/tui/mod.rs`, `src/tui/state.rs`, and `src/tui/AGENTS.md` before TUI edits.
- `src/config/mod.rs` for custom-provider validation helpers.
- Existing module tests near extracted functions.

**Acceptance criteria**
- If splitting `src/config/mod.rs`, move custom-provider validation/normalization helpers into a private child module without changing serialized settings/auth formats.
- If splitting `src/agent.rs`, prefer moving cohesive helper/test groups into existing `src/agent/` modules; do not alter agent turn ordering.
- If splitting TUI files, preserve display-only state and avoid serializing focus/layout/render state into sessions/provider payloads.
- Diffs are mechanical where possible; behavior changes must be covered by existing or new tests from Tasks 1-4.
- If a split creates more indirection than clarity, leave the module intact and document the decision in implementation notes rather than forcing churn.

**Guardrails**
- Do not perform broad refactors unrelated to items 2-7.
- Do not add new architecture or runtime abstractions.
- Do not move code across provider/tool/subagent safety boundaries without focused safety tests.

**Verification**
- `cargo test config -- --nocapture`
- `cargo test agent -- --nocapture`
- If TUI files are touched: `cargo test tui -- --nocapture`
- `cargo check`

### Task 7 — Review Cargo/dependency posture and gate only with measurable value
**What**
Audit dependencies, hardcoded version/user-agent assumptions, and possible feature gates. Implement only low-risk cleanup or an explicitly tested feature split.

**References**
- `Cargo.toml`
- `Cargo.lock`
- `src/providers/openai.rs`: `sse_json_headers`, `model_catalog_headers`, `codex_model_catalog_headers`, `CODEX_MODEL_CATALOG_CLIENT_VERSION`.
- TUI/rendering dependencies: `ratatui`, `crossterm`, `rustyline`, `syntect`, `pulldown-cmark`.

**Acceptance criteria**
- User-agent strings consistently use `env!("CARGO_PKG_VERSION")` except where an external provider compatibility constant is intentionally different and commented.
- `CODEX_MODEL_CATALOG_CLIENT_VERSION` remains separate if still required by backend behavior, with comments/tests preserving the rationale.
- No dependency is removed or feature-gated unless all affected imports/build paths are adjusted and tested.
- If feature gates are introduced, default behavior remains the current shipped CLI capability unless the user explicitly approves a packaging change.
- Feature-matrix commands are included and pass for any recommended/implemented feature split.

**Guardrails**
- Do not add dependencies for convenience unless they reduce security/maintenance risk and are justified in implementation notes.
- Do not break the default `magi-code` binary.
- Do not weaken TLS defaults or provider auth semantics.

**Verification**
- If no feature gates are added:
  - `cargo check`
  - `cargo tree -e features`
  - `cargo test providers -- --nocapture`
- If feature gates are added:
  - `cargo check --no-default-features`
  - `cargo check --all-features`
  - `cargo test --all-features`
  - Any documented default-feature command needed to preserve the shipped binary.

### Task 8 — Final full verification and exclusion audit
**What**
Run targeted and full verification, then inspect the diff to ensure item 1 was not changed.

**References**
- All modified files.
- `src/agent.rs`, `src/agent_runner.rs`, and provider continuation call sites for exclusion audit only.

**Acceptance criteria**
- Tasks 1-7 acceptance criteria are satisfied.
- No changes alter provider/tool continuation-loop bounds or intentional unbounded continuation semantics.
- No secrets are present in tests, fixtures, logs, docs, or error snapshots.
- No unrelated broad refactors or widened access boundaries are present.
- README is updated only if user-visible diagnostics, custom-provider URL validation, public API promises, or feature/dependency behavior changed.

**Verification command sequence**
1. Targeted commands listed in Tasks 1-7.
2. `cargo fmt --check`
3. `cargo check`
4. `cargo test`
5. `cargo clippy -- -D warnings`
6. Exclusion/diff audit:
   - `git diff -- src/agent.rs src/agent_runner.rs src/providers src/model_catalog.rs src/config/mod.rs src/lib.rs Cargo.toml README.md tests/foundation.rs`
   - Inspect that item 1 continuation-loop behavior is untouched.

## Risks and Unknowns
- **Observed:** `reqwest::blocking` reader cancellation cannot be safely forced today; the repair can bound caller wait and catalog calls, but may only document residual reader-thread lifetime unless transport architecture changes.
- **Inferred:** URL parsing may require adding the `url` crate or using `reqwest::Url` if available through public re-export is not suitable; adding a direct dependency is acceptable only if justified by stricter validation.
- **Unknown:** External users of public library modules are not visible from this repository; prefer coverage and deprecation over removal when uncertain.
- **Inferred:** Feature gates may create more maintenance burden than value for a CLI-first crate; audit before splitting.

## Self-Review Checklist
- [x] Item 1 is explicitly excluded.
- [x] Items 2-7 are ordered into safe repair batches.
- [x] Every task includes what, references, acceptance criteria, guardrails, and verification commands.
- [x] The plan preserves synchronous/blocking architecture and credential secrecy.
- [x] Public API and Cargo changes require evidence and verification rather than speculative churn.
