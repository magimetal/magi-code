# Tools Audit Remediation Plan

## Objective
Remediate verified Rust code-quality findings across `src/tools/view_image.rs`, `src/tools/browser.rs`, `src/tools/exa.rs`, tool dispatch/runtime seams, and workspace dependency/CI policy. Plan is sequenced for parallel implementation subagents by module, with merge order that prevents API drift and test conflicts.

## Evidence / Scope
- Observed: user request says 22 findings, but provided finding IDs total 21: Group 1 = 5, Group 2 = 7, Group 3 = 5, Group 4 = 4. This plan covers every listed finding ID. If original audit contains an unlisted 22nd finding, implementation owner must pause and add it before claiming all 22 remediated.
- Coverage map: H1=Task 1.1; M1=1.2; M2=1.3; L1=1.4; L2=1.5; M3=2.1; M4=2.2; M5=2.3; L3=2.3; L4=2.4; L5=2.2; L6=2.5; M6=3.1; M7=3.2; M8=3.3; L7=3.4; L8=3.5; H2=4.1; M9=4.2; M10=4.3; L9=4.4.
- Observed target files read before planning: `src/tools/view_image.rs`, `src/tools/browser.rs`, `src/tools/exa.rs`, `src/tools/dispatch.rs`, `src/tools/runtime.rs`, `src/tools/args.rs`, `src/config/custom_provider_config.rs`, `Cargo.toml`, `deny.toml`, `.github/workflows/ci.yml`, `evals/magi-code-evals/Cargo.toml`.
- Constraints: preserve public API, CLI behavior, config/env behavior, output formats, exit codes unless finding requires change. Runtime remains blocking/synchronous. Every fix needs focused test.

## Documentation Decisions
- PRD: skipped. Audit remediation/bugfix, no new product surface.
- ADR: skipped for code fixes. Reconsider only if Group 4 chooses a structural TLS/dependency policy change beyond narrow `deny.toml`/CI edits.
- RFC: skipped. Direct repair paths exist. Group 4 has maintainer decisions but can be resolved in implementation notes/tests without design proposal unless TLS policy changes public support matrix.

## Parallelization Model
After each group subagent finishes, run its focused tests. Merge order:
1. Group 4 dependency/CI first if it changes lockfile/CI policy.
2. Groups 1, 2, 3 may run in parallel; Group 3 touches `dispatch.rs`, so avoid other dispatch edits during it.
3. Final integration pass runs full verification chain.

Recommended parallel agents:
- Agent A: `view_image.rs` + custom provider tests.
- Agent B: `browser.rs`, `args.rs`, `runtime.rs` browser state.
- Agent C: `exa.rs`, `dispatch.rs`, Exa docs/config decision.
- Agent D: `Cargo.toml`, `Cargo.lock`, `deny.toml`, `.github/workflows/ci.yml`, eval crate.

## Global Guardrails
- No async. No new runtime dependency unless Group 4 explicitly selects upgrade path.
- No cwd/root access widening, no shell execution widening, no subagent limit changes.
- Do not route `OPENAI_API_KEY`, `MC_API_KEY`, or `--api-key` into `openai-codex`, `anthropic`, `claude-code`, or Exa.
- Keep `EXA_API_KEY` secret-only; README currently says process env only.
- Keep TUI state out of sessions.
- Preserve tool metadata key names, output format strings, and success/failure shape except explicit validation errors.
- Remove unused imports/helpers after each group.

## Group 1 — `src/tools/view_image.rs` (H1, M1, M2, L1, L2)

### Risk Assessment
- High security/correctness risk around file-size TOCTOU and MIME spoofing at filesystem trust boundary.
- Medium provider-contract risk for custom Responses endpoint body/response parser.
- Low merge risk: mostly one file plus existing custom-provider config tests.

### Task 1.1 — H1 bounded single-open image read
- What: replace `fs::metadata()` then `fs::read()` with open-once bounded read.
- Where: `src/tools/view_image.rs`: `ToolRuntime::view_image_with_http` around image path read; add helper like `read_bounded_image(path, max_image_bytes) -> anyhow::Result<Vec<u8>>`.
- Approach: `let mut file = fs::File::open(&path)`; `file.metadata()`; reject non-file; read via `file.take(max_image_bytes + 1)` into `Vec`; reject if bytes len > max; preserve existing user-facing error content as closely as possible.
- Acceptance: regular file under cap works; directory/non-file rejected; file over cap rejected without unbounded allocation; metadata `image_bytes` equals bounded bytes len.
- Guardrails: do not follow with second `fs::read`; no mmap; no async; no output format change beyond safer error timing.
- Tests: update `validation_and_config_errors_happen_before_http`; add test with `max_image_bytes=3` and 4-byte PNG-like file proving no HTTP call and error mentions exceeding.
- Verification: `cargo test --quiet tools::view_image::tests::validation_and_config_errors_happen_before_http` plus new test name.

### Task 1.2 — M1 magic-byte MIME verification
- What: sniff bounded bytes and require bytes match selected extension media type.
- Where: `src/tools/view_image.rs`: replace/augment `media_type_for_path`; add `sniff_media_type(bytes) -> Option<&'static str>` or `validate_media_type(path, bytes)`.
- Approach: keep extension for subtype selection; after bounded read, verify signatures: PNG `89504E47`, JPEG `FFD8FF`, GIF `GIF8`, WebP `RIFF....WEBP`. Reject mismatch and unknown/too-short magic.
- Acceptance: `.png` with PNG magic accepted; `.png` with JPEG/GIF/plain bytes rejected; existing unsupported extension rejection remains.
- Guardrails: do not add image decoding dependency; no broad format validation beyond magic bytes.
- Tests: update test fixtures from `b"abc"` to minimal signature bytes; add mismatch test for `.png` containing JPEG magic.
- Verification: `cargo test --quiet view_image::tests::media_type` and `cargo test --quiet view_image::tests`.

### Task 1.3 — M2 custom provider Responses endpoint support
- What: carry `CustomProviderConfig::use_responses_endpoint` into `VisionProvider::OpenAiCompatible` and build `/responses` body/parse path when true.
- Where: `src/tools/view_image.rs`: `VisionProvider`, `resolve_vision_config`, `build_vision_request`, response parse match; `src/config/custom_provider_config.rs` only if tests need config fixture.
- Approach: extend enum variant with `use_responses_endpoint: bool` or new custom endpoint enum. If true, URL `{base_url}/responses`, body same shape as OpenAI Responses (`instructions`, `input`, `input_image`, `input_text`), parse with `parse_responses_response`. If false, preserve `/chat/completions` body and parser.
- Acceptance: custom provider with `use_responses_endpoint=false` unchanged; true hits `/responses`, sends Responses body, parses `output_text`.
- Guardrails: do not use OpenAI built-in API-key resolution for custom providers; only custom `api_key_env_var` or no-auth.
- Tests: add custom provider runtime fixture with `use_responses_endpoint=true`; assert request URL/body and result parse. Keep existing OpenAI-compatible chat test.
- Verification: `cargo test --quiet view_image::tests::responses_request_body_contains_required_fields` plus new custom responses test.
- Decision flag: no product/architecture decision; config flag already exists and implementation currently ignores it.

### Task 1.4 — L1 truncate response within advertised cap
- What: reserve truncation marker length inside `VIEW_IMAGE_RESPONSE_MAX_BYTES`.
- Where: `src/tools/view_image.rs`: `truncate_utf8_response`; `src/tools/args.rs` constant unchanged.
- Approach: if truncating, compute `text_budget = VIEW_IMAGE_RESPONSE_MAX_BYTES - marker.len()`, char-boundary clip there, append marker. Use named marker constant to avoid duplicate string.
- Acceptance: returned `content.len() <= VIEW_IMAGE_RESPONSE_MAX_BYTES`; marker present; UTF-8 valid.
- Tests: update `truncates_at_utf8_boundary` and `response_cap_sets_truncated_metadata` expectations from `>` cap to `<=` cap.
- Verification: run separately:
  - `cargo test --quiet view_image::tests::truncates_at_utf8_boundary`
  - `cargo test --quiet view_image::tests::response_cap_sets_truncated_metadata`

### Task 1.5 — L2 reuse reqwest client
- What: avoid building new blocking client per `post_json` call.
- Where: `src/tools/view_image.rs`: `ReqwestVisionHttpClient`, `post_json`.
- Approach: make `ReqwestVisionHttpClient` hold/reuse a shared `reqwest::blocking::Client` across calls, preferably `static OnceLock<reqwest::blocking::Client>` initialized with current timeouts, or a `ToolRuntime`-owned shared client if broader runtime state is preferred. `post_json` must accept/use the shared client and must not call `Client::builder()` per request.
- Acceptance: HTTP behavior/headers/timeouts unchanged; tests compile with fake client unchanged; code inspection shows no per-request `Client::builder()` inside `post_json`.
- Guardrails: avoid global mutable client unless `OnceLock` is simpler and test-safe; no async client.
- Tests: add small test around client construction only if structure exposes no behavior; otherwise existing HTTP tests are enough with compile-time check.
- Verification: `cargo test --quiet view_image::tests::post_json_observes_cancellation_during_header_wait`.

## Group 2 — `src/tools/browser.rs`, `src/tools/args.rs`, `src/tools/runtime.rs` (M3, M4, M5, L3, L4, L5, L6)

### Risk Assessment
- Medium concurrency risk: operation lock must serialize dev-browser subprocess without deadlocking browser state updates.
- Medium input-validation risk: `connectUrl`, tokenizer, numeric values are trust boundaries for subprocess/JS generation.
- Platform risk: Unix temp permissions test should be `#[cfg(unix)]`.

### Task 2.1 — M3 operation-level browser mutex
- What: add per-browser operation mutex held across `run_dev_browser`.
- Where: `src/tools/runtime.rs`: `ToolRuntime` field(s), constructors, clone path; `src/tools/browser.rs`: `browser_with_bin` lock scope; tests.
- Approach: add `browser_operation_lock: Arc<Mutex<()>>` separate from `browser_state`. In `browser_with_bin`, acquire operation lock before temp script creation or at least before `run_dev_browser`, hold through subprocess and state update. Do not hold `browser_state` across process.
- Acceptance: concurrent browser calls serialize subprocess execution; state still updates correctly; no deadlock.
- Guardrails: do not use `browser_state` mutex for long-running process; do not change browser name sharing across cloned runtimes.
- Tests: replace current `runtime_concurrent_calls_do_not_hold_browser_state_mutex_across_process` expectation from interleaved starts to serialized `start,end,start,end`; keep name updated to new behavior.
- Verification: `cargo test --quiet browser::tests::runtime_concurrent`.

### Task 2.2 — M4 and L5 secure temp script dir lifecycle
- What: set temp script dir permissions to `0o700` on Unix and remove dir if `fs::write` fails.
- Where: `src/tools/browser.rs`: `TempScriptDir::create`.
- Approach: after `create_dir`, on Unix call `fs::set_permissions` with `PermissionsExt::set_mode(0o700)`. Wrap `fs::write` error path with best-effort `remove_dir_all(&dir)` before returning error.
- Acceptance: Unix metadata mode has owner-only bits; write failure leaves no temp dir.
- Guardrails: preserve non-Unix behavior; cleanup failures on write failure should not hide original write error.
- Tests: Unix test for dir mode through helper if accessible; test write-failure cleanup by making parent/file collision if practical.
- Verification: `cargo test --quiet browser::tests::runtime_fake_dev_browser_receives_expected_args_and_cleans_temp` plus new temp-dir tests.

### Task 2.3 — M5 and L3 validate `connectUrl` and require it in connect mode
- What: require URL for connect mode and validate scheme/value.
- Where: `src/tools/args.rs`: `BrowserArgs::validate`; existing `browser_args_validate_transport_defaults_and_rejections` test.
- Approach: after trimming, if `mode == Connect` require `connect_url.is_some()`. Reject values starting with `-`. Parse via `reqwest::Url::parse` or scheme prefix check; allow only `http`, `https`, `ws`, `wss`; require host where URL parser requires it.
- Acceptance: `mode:"connect"` without `connectUrl` rejects; `connectUrl:"-x"` rejects; unsupported schemes reject; valid `http://localhost:9222`, `ws://127.0.0.1:9222/devtools/browser/id` accepted.
- Guardrails: preserve `connectUrl requires mode "connect"`; preserve `ignoreHttpsErrors` rejection with connect.
- Tests: extend `browser_args_validate_transport_defaults_and_rejections`.
- Verification: `cargo test --quiet browser::tests::browser_args_validate_transport_defaults_and_rejections`.

### Task 2.4 — L4 tokenizer returns `Result`, unmatched quote error, quoted empty preserved
- What: make command tokenizer strict enough for user input while preserving current documented commands.
- Where: `src/tools/browser.rs`: `tokenize_command`, `parse_command`, parser tests.
- Approach: change `tokenize_command(input) -> anyhow::Result<Vec<String>>`; track whether current token was quoted/started. On closing quote followed by whitespace, push empty token if no content. If EOF with active quote, return error `unterminated quote`. Preserve backslash behavior.
- Acceptance: `fill @e1 ""` produces empty text token and builds script with empty string; `fill @e1 "unterminated` returns parse error; existing parser accepts quoted text.
- Guardrails: do not implement full shell grammar; do not invoke shell.
- Tests: add tokenizer/parser tests for empty quoted arg and unmatched quotes.
- Verification: run separately:
  - `cargo test --quiet browser::tests::parser_accepts_quoted_text_and_normalizes_refs`
  - `cargo test --quiet browser::tests::parser_rejects_malformed_commands`

### Task 2.5 — L6 clamp numeric wait/scroll values before JS insertion
- What: bound parsed positive numbers for wait/scroll.
- Where: `src/tools/browser.rs`: `build_wait_script`, `build_scroll_script`, maybe helper `parse_positive_integer_capped`.
- Approach: wait ms cap = `BROWSER_TIMEOUT_SECS * 1000`; scroll cap = `i32::MAX as u64`. Preserve positive integer validation; either clamp silently per finding or return explicit error if value exceeds cap. User finding says clamp, so clamp and message reflects clamped value.
- Acceptance: huge wait emits JS `waitForTimeout(60000)` and content message `Waited 60000ms`; huge scroll emits `pixels: 2147483647`; zero/non-digit still reject.
- Guardrails: no JS string interpolation with raw numeric input; keep numeric literal generated from parsed/clamped integer.
- Tests: add script-generation tests for huge wait/scroll.
- Verification: `cargo test --quiet browser::tests::parser_rejects_malformed_commands` plus new clamp tests.

## Group 3 — `src/tools/exa.rs`, `src/tools/dispatch.rs` (M6, M7, M8, L7, L8)

### Risk Assessment
- Medium cancellation risk: dispatch signatures change internally; must not affect provider-visible schemas.
- Medium bounded-body risk: success JSON parse must preserve malformed JSON diagnostics and redaction.
- Config/env decision risk: PRD explicitly says EXA key from env or explicitly documented auth mechanism; README says env only.

### Task 3.1 — M6 thread `AgentCancellation` into Exa tools and query loop
- What: pass cancellation from dispatch into `web_search`, `code_search`, `web_search_with_client`, `code_search_with_client`, and Exa client search calls.
- Where: `src/tools/dispatch.rs`: WebSearch/CodeSearch arms; `src/tools/exa.rs`: public(crate) methods and tests.
- Approach: update signatures to accept `&AgentCancellation`; call `cancellation.check()` before client construction, before each web query, before code search request, and inside `ExaClient::search` before `send`. Full cancellable in-flight blocking HTTP is out of scope unless implemented with worker thread like view_image; finding only requires checks before each query.
- Acceptance: cancellation set before tool call returns prompt canceled; multi-query web search checks before each query and stops before next HTTP call.
- Guardrails: do not alter tool argument schema or metadata on non-canceled path.
- Tests: add `web_search_stops_before_next_query_when_canceled` using existing fake server pattern; assert second request not made and result/error is canceled through dispatch or direct method.
- Verification: `cargo test --quiet web_search_stops_before_next_query_when_canceled` and `cargo test --quiet dispatch` if new dispatch test added.

### Task 3.2 — M7 bound success body before JSON parse
- What: read Exa successful response body through cap before `serde_json` parse.
- Where: `src/tools/exa.rs`: `ExaClient::search`; constants.
- Approach: add `EXA_SUCCESS_BODY_MAX_BYTES` sized to expected Exa JSON/output cap (must exceed current formatted output budget enough for source text, e.g. 1 MiB). Replace `response.json()` with bounded reader `take(max+1)`, detect over-cap, then `serde_json::from_slice`.
- Acceptance: oversized success body returns tool failure `EXA response exceeded ...` without unbounded parse allocation; normal responses parse same.
- Guardrails: do not cap error body with success cap; preserve rate-limit metadata on error status.
- Tests: fake server returns 200 with body over cap; assert failure, no panic, metadata `truncated=false` unless current error helper sets otherwise.
- Verification: `cargo test --quiet exa::tests::malformed_json_and_timeout_return_tool_failures` plus new oversized success test.

### Task 3.3 — M8 decide Exa credential source and implement/document
- What: resolve whether config-based key path is intended.
- Where: `src/tools/exa.rs`; docs if decision is env-only: `README.md`, `docs/prd/0042-exa-backed-search-tools.md` only if status/history update appropriate; preferably no PRD edit because it already allows documented secret source and README says env only.
- Observed evidence: `ExaClient::from_env` reads `EXA_API_KEY`; README line 242 says search tools require `EXA_API_KEY` from process environment only; PRD line 43 excludes settings storage.
- Recommended decision: env-only is intended. Document in code with concise comment near `from_env`; add test ensuring `MC_API_KEY`/OpenAI vars do not satisfy Exa.
- Alternative decision requiring approval: add provider-keyed auth storage for Exa. This would be config/auth behavior change and may need ADR/RFC because it changes secret storage model.
- Acceptance: either env-only is explicitly documented/test-proven, or approved config path implemented with docs/tests.
- Guardrails: do not store EXA key in `settings.json`; do not reuse OpenAI/MC keys.
- Tests: extend `missing_env_var_reports_exa_api_key_without_secret` to set `MC_API_KEY`/`OPENAI_API_KEY` and assert still missing `EXA_API_KEY`.
- Verification: `cargo test --quiet exa::tests::missing_env_var_reports_exa_api_key_without_secret`.
- Decision flag: product/architecture decision required only if choosing config/auth storage. Plan default is no decision needed: env-only confirmed. No README change needed if env-only remains, because README already states `EXA_API_KEY` from process environment only.

### Task 3.4 — L7 aggregate all-failed metadata flags
- What: aggregate `timeout` and `rate_limited` across all failures when every web query fails.
- Where: `src/tools/exa.rs`: `web_search_with_client` all-failed branch.
- Approach: before consuming `failures`, compute `let any_timeout = failures.iter().any(...)` and `any_rate_limited = ...`; return `search_error_result` with an error carrying aggregate flags. Minimal: add helper `ExaToolError::aggregate(message, timeout, rate_limited)` using first message.
- Acceptance: two failed queries with one timeout and one 429 produce failed ToolResult metadata with both true.
- Guardrails: keep content based on first/representative error; do not concatenate secret-bearing bodies.
- Tests: add `web_search_all_failed_aggregates_timeout_and_rate_limit_flags`; assert metadata flags are any-across-failures.
- Verification: `cargo test --quiet web_search_all_failed_aggregates_timeout_and_rate_limit_flags`.

### Task 3.5 — L8 preserve error from error-body read
- What: do not silently ignore `read_to_string` failure.
- Where: `src/tools/exa.rs`: `read_error_body` and `ExaToolError::status` caller.
- Approach: make `read_error_body(...) -> String` include fallback like `failed to read EXA error body: {error}` when read fails, redacted later by `ExaToolError::status`. Use `read_to_string` result and preserve partial body if useful plus read error.
- Acceptance: read error reports actionable message instead of empty body.
- Guardrails: no secret leakage; still bounded by `EXA_ERROR_BODY_MAX_BYTES`.
- Tests: unit-test with custom reader helper if refactor extracts `read_error_body_from_reader`, or simulate malformed connection if practical.
- Verification: `cargo test --quiet exa::tests::http_status_errors_are_redacted_and_rate_limited` plus new read-error test.

## Group 4 — Workspace / Dependencies / CI (H2, M9, M10, L9)

### Risk Assessment
- Supply-chain risk: license/deny policy must be explicit and narrow.
- Build portability risk: TLS feature changes can alter native build chain and platform support.
- CI risk: eval crate checks may add time but should be deterministic.

### Task 4.1 — H2 resolve `ratatui-comfy-tabs` license failure
- What: fix cargo-deny failure for locked `ratatui-comfy-tabs 0.5.10`.
- Where: `Cargo.toml`, `Cargo.lock`, `deny.toml`.
- Approach: first try `cargo update -p ratatui-comfy-tabs --precise <licensed-version>` if upstream has fixed license metadata compatible with policy; otherwise add narrow `licenses.exceptions` entry only for `ratatui-comfy-tabs` exact version/license expression with reason. User suggested license exception or upgrade.
- Acceptance: `cargo deny check --hide-inclusion-graph` passes; exception is exact package/version and documented.
- Guardrails: do not broad-allow unknown licenses; do not upgrade unrelated ratatui stack unless required.
- Tests/verification: `cargo deny check --hide-inclusion-graph`; `cargo check`.
- Decision flag: maintainer choice required if both upgrade and exception are viable. Plan preference: upgrade if compatible and minimal; otherwise narrow exception.

### Task 4.2 — M9 evaluate reqwest TLS feature/native chain
- What: evaluate whether `reqwest 0.13` can avoid `aws-lc-sys` native build chain with pure-Rust rustls feature selection.
- Where: `Cargo.toml`, `Cargo.lock`, possibly eval crate `evals/magi-code-evals/Cargo.toml` for consistency.
- Approach: inspect reqwest 0.13 features locally via `cargo tree -e features -i aws-lc-sys` and docs if needed. Test replacing `"rustls"` with a narrower rustls feature if supported by reqwest 0.13. If no pure-Rust option exists, add explicit comment near dependency or `deny.toml` bans comment documenting accepted native-chain risk.
- Acceptance: either `aws-lc-sys` removed from locked graph with tests passing, or accepted risk documented with evidence command.
- Guardrails: do not switch to platform native TLS without intentional support decision; do not break blocking/json/form features.
- Tests/verification: `cargo tree -i aws-lc-sys --locked`; `cargo check`; run separately `cargo test --quiet exa` and `cargo test --quiet view_image`.
- Decision flag: architecture/release decision if changing TLS backend/platform support. Documentation-only accepted risk can proceed without ADR.

### Task 4.3 — M10 add eval crate CI coverage
- What: include eval crate check/test/clippy in CI.
- Where: `.github/workflows/ci.yml`; possibly `evals/magi-code-evals/Cargo.toml` only if clippy exposes issues.
- Approach: add steps after main crate checks: `cargo check --manifest-path evals/magi-code-evals/Cargo.toml`, `cargo test --manifest-path evals/magi-code-evals/Cargo.toml`, `cargo clippy --manifest-path evals/magi-code-evals/Cargo.toml --all-targets --all-features -- -D warnings`.
- Acceptance: CI covers eval crate compile/tests/lints on PR/push.
- Guardrails: do not merge eval crate into workspace unless intentionally planned; manifest-path keeps scope surgical.
- Tests/verification: run same three commands locally.
- Decision flag: no product/architecture decision.

### Task 4.4 — L9 prune duplicate-crate skips
- What: remove stale `deny.toml` duplicate skip entries where upstream graph no longer duplicates.
- Where: `deny.toml`; maybe `Cargo.lock` after dependency updates.
- Approach: run `cargo tree -d --target all --locked`; remove skip entries absent from duplicate output; keep comments synced for remaining exact versions.
- Acceptance: every remaining skip has matching current duplicate evidence; `cargo deny check --hide-inclusion-graph` passes.
- Guardrails: do not add broad `skip-tree`; do not relax `multiple-versions = "deny"`.
- Tests/verification: `cargo tree -d --target all --locked`; `cargo deny check --hide-inclusion-graph`.
- Decision flag: no decision if pruning stale entries only.

## Final Integration Verification
Run after all groups merge:
```bash
cargo fmt --check
cargo check
cargo test --quiet
cargo clippy -- -D warnings
cargo deny check --hide-inclusion-graph
cargo check --manifest-path evals/magi-code-evals/Cargo.toml
cargo test --manifest-path evals/magi-code-evals/Cargo.toml
cargo clippy --manifest-path evals/magi-code-evals/Cargo.toml --all-targets --all-features -- -D warnings
```
User requested full chain with non-quiet test; repo guidance says use `cargo test --quiet` to avoid harness broken pipe. If running outside bounded harness, `cargo test` is acceptable.

## Implementation Readiness
Ready for parallel implementation with four module agents. Blockers only if Group 4 chooses TLS backend change or Exa config/auth storage instead of documented env-only behavior.
