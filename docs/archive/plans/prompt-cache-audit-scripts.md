# Prompt Cache Audit Scripts Implementation Plan

## Objective
Build repo-local Python stdlib scripts that audit magi-code prompt-cache readiness for `openai-codex` and custom OpenAI-compatible providers, using prompt-cache-skills criteria: stable prefix, provider cache key/scope, streaming usage telemetry, custom provider classification, and optional cold/warm live replay.

## Scope
- Add internal audit tooling under new `scripts/` directory only.
- Keep default checks credential-free, deterministic, offline, and safe for CI.
- Make live network checks explicit opt-in and secret-safe.
- Do not treat local `ContextCache` as provider prompt cache.
- Do not implement production provider prompt-cache support in this plan. Provider/body/header/parser changes are future implementation work; scripts should report current gaps and later verify those changes.
- Product docs were originally out of scope for the scripts-only implementation, but maintainers later selected these internal scripts as documented repository surface. Keep provider runtime behavior unchanged until the follow-up implementation phase.
- No PRD/ADR needed: internal scripts only, no user-facing CLI behavior change.

## Current Evidence
- `src/agent/mod.rs::build_initial_conversation` builds provider input as system prompt, session replay items, then current user prompt.
- `src/agent/prompt.rs::build_system_prompt_from_templates` joins bundled/custom prompt fragments, subagents, skills, and dynamic instruction files into the initial system message.
- `src/providers/openai.rs` builds OpenAI-compatible Chat Completions, OpenAI-compatible Responses, and Codex Responses request bodies.
- `src/providers/openai.rs::openai_compatible_responses_body` and `codex_responses_body` do not currently set `prompt_cache_key`.
- `src/providers/openai.rs::codex_sse_headers` currently sets `chatgpt-account-id`, `originator`, and `openai-beta`; no session/request cache-scope header is present.
- `src/providers/request.rs::ProviderRequest` has no provider-cache/session key field.
- `src/providers/stream.rs::parse_usage` reads `input_tokens_details.cached_tokens` and `cache_write_tokens`, but not Chat Completions `prompt_tokens_details.cached_tokens`.
- `src/agent/mod.rs::record_context_cache` is local context persistence only and must be reported separately from provider prompt-cache support.
- At plan creation, `scripts/` directory was absent.

## Success Criteria
- `python3 scripts/audit_prompt_cache.py --repo .` runs without credentials and exits non-zero against current repo because required provider prompt-cache implementation criteria are missing.
- Static audit emits machine-readable JSON via `--json` and human-readable findings by default.
- Static audit distinguishes `FAIL`, `WARN`, `PASS`, and `N/A` so Chat Completions-only custom providers are not mislabeled as Responses prompt-cache failures.
- Static audit covers current gaps and future regressions:
  - stable-prefix ordering is inspectable and checked from prompt/request assembly files.
  - `ProviderRequest` carries stable provider cache/session scope when implementation adds it.
  - `openai_compatible_responses_body` includes `prompt_cache_key` when cache key is available.
  - Codex request path includes required stable cache scope in body/header shape selected by implementation.
  - Chat Completions streaming request asks for usage telemetry when endpoint requires `stream_options.include_usage`.
  - parser recognizes both `input_tokens_details.cached_tokens` and `prompt_tokens_details.cached_tokens`.
  - local `ContextCache` is explicitly classified as local cache, not provider prompt cache.
- `python3 scripts/check_prompt_cache_live.py --help` works without network or credentials.
- Live checker requires explicit `--allow-network`, reads secrets only from named environment variables, redacts secrets from all output, sends the exact same request body bytes for cold and warm attempts, and reports cold/warm cached-token fields.

## Static Audit Finding Contract

### Status Semantics
- `PASS`: required static evidence exists.
- `FAIL`: required implementation evidence is missing or contradicted.
- `WARN`: evidence is incomplete, provider-specific, or optional outside strict mode.
- `N/A`: check does not apply to detected provider shape.

### Exit Code Semantics
- `0`: audit completed and no `FAIL` findings; `WARN` findings allowed unless promoted.
- `1`: audit completed with one or more `FAIL` findings.
- `2`: usage error, missing required source file, unreadable repo path, invalid JSON/body fixture, or self-test failure.
- `3`: live checker only; network/auth/response expectation failure after valid invocation.
- `--strict`: promote all `WARN` findings to exit-code `1` while preserving `status: "WARN"` in JSON.
- `--include-warn-failures`: include WARN items in human summary failure count, but do not alter JSON statuses.

### JSON Schema
`--json` output must be one object with stable field names:
```json
{
  "schema_version": 1,
  "repo": "/absolute/repo/path",
  "generated_at": "YYYY-MM-DDTHH:MM:SSZ",
  "overall_status": "FAIL",
  "strict": false,
  "findings": [
    {
      "id": "responses.prompt_cache_key",
      "status": "FAIL",
      "severity": "error",
      "category": "provider_body",
      "provider": "custom-responses",
      "file": "src/providers/openai.rs",
      "symbol": "openai_compatible_responses_body",
      "evidence": "prompt_cache_key not found in body builder",
      "expected": "request cache scope propagates as prompt_cache_key when available",
      "impact": "Responses providers cannot get provider-side prompt-cache hits from stable scope",
      "suggested_fix": "Add ProviderRequest cache scope and emit prompt_cache_key in Responses body",
      "references": ["src/providers/request.rs", "src/providers/openai.rs"]
    }
  ]
}
```
Required finding fields: `id`, `status`, `severity`, `category`, `provider`, `file`, `symbol`, `evidence`, `expected`, `impact`, `suggested_fix`, `references`. Optional fields allowed only for concrete evidence: `line`, `matched_text`, `metadata`.

## Current Expected Findings
Against the current repo, static audit should produce these stable ids and statuses:

| Finding id | Current status | Scope | Required evidence |
|---|---:|---|---|
| `stable_prefix.system_first` | `PASS` | agent prompt assembly | `build_initial_conversation` pushes `ChatMessage::system(self.system_prompt.clone())` before replay/user items. |
| `stable_prefix.user_after_replay` | `PASS` | agent prompt assembly | Current user prompt is appended after replay items, not before stable system material. |
| `stable_prefix.no_obvious_ephemeral_prefix` | `PASS` | prompt builder | No timestamp/random/session id insertion in `build_system_prompt_from_templates`; comments alone must not satisfy this. |
| `request.cache_scope` | `FAIL` | request model | `ProviderRequest` lacks provider cache/session key field or accessor. |
| `responses.prompt_cache_key` | `FAIL` | custom Responses | `openai_compatible_responses_body` does not emit `prompt_cache_key`. |
| `codex.cache_scope` | `FAIL` | openai-codex | Codex request body/headers lack chosen stable cache-scope field/header. |
| `chat.stream_usage` | `WARN` | custom Chat Completions | Chat streaming body does not explicitly request usage telemetry with `stream_options.include_usage`; strict mode exits non-zero. |
| `usage.cached_tokens.responses` | `PASS` | usage parser | `parse_usage` handles `input_tokens_details.cached_tokens`. |
| `usage.cached_tokens.chat` | `FAIL` | usage parser | `parse_usage` does not handle `prompt_tokens_details.cached_tokens`. |
| `usage.cache_write` | `PASS` | usage parser | `parse_usage` handles `cache_write_tokens`. |
| `context_cache.separation` | `PASS` | local context cache | `ContextCache` is reported as local-only, not provider prompt cache. |
| `custom.provider.classification` | `PASS` | provider routing | `use_responses_endpoint` splits custom Responses vs Chat Completions routes. |

## Implementation Tasks

### Task 1 — Create credential-free static audit script
**What**
- Add `scripts/audit_prompt_cache.py` using Python stdlib only.
- Script accepts `--repo PATH`, `--json`, `--strict`, `--include-warn-failures`, and `--self-test`.
- Script reads exact source files and reports structured findings matching the JSON contract above.
- Script returns exit codes defined in this plan.

**References**
- `scripts/audit_prompt_cache.py`
- `src/agent/mod.rs`
- `src/agent/prompt.rs`
- `src/providers/openai.rs`
- `src/providers/request.rs`
- `src/providers/stream.rs`
- `src/agent/mod.rs`

**Checks to implement**
- `stable_prefix.system_first`: verify `build_initial_conversation` pushes `ChatMessage::system(self.system_prompt.clone())` before extending replay or appending current user prompt.
- `stable_prefix.user_after_replay`: verify current `ChatMessage::user(prompt.to_string())` append occurs after `conversation.extend(replay.items)`.
- `stable_prefix.no_obvious_ephemeral_prefix`: inspect `src/agent/prompt.rs` prompt builder for direct insertion of known ephemeral values (`SystemTime`, `Instant`, random/uuid, session id, auth/account id, cwd-specific runtime state) before stable prompt fragments; comments do not count as evidence.
- `request.cache_scope`: `ProviderRequest` has explicit provider cache/session key field or accessor; current expected finding: `FAIL`.
- `responses.prompt_cache_key`: OpenAI-compatible Responses body adds `prompt_cache_key` from request when available; current expected finding: `FAIL`.
- `codex.cache_scope`: Codex request path sends stable cache scope in body or safe non-secret headers; current expected finding: `FAIL` until implementation chooses exact field/header.
- `chat.stream_usage`: Chat Completions streaming request asks for usage telemetry if endpoint requires `stream_options.include_usage`; current expected finding: `WARN` (`FAIL` only for strict exit semantics).
- `usage.cached_tokens.responses`: `parse_usage` supports `input_tokens_details.cached_tokens`; current expected finding: `PASS`.
- `usage.cached_tokens.chat`: `parse_usage` supports `prompt_tokens_details.cached_tokens`; current expected finding: `FAIL`.
- `usage.cache_write`: `parse_usage` supports provider cache-write tokens; current expected finding: `PASS`.
- `context_cache.separation`: `ContextCache` usage is present but classified as local-only; current expected finding: `PASS` if script does not count it as provider cache.
- `custom.provider.classification`: script detects custom provider route split (`use_responses_endpoint`) and reports Responses vs Chat Completions criteria separately.

**Acceptance Criteria**
- Running against current repo produces deterministic findings matching `Current Expected Findings`.
- `--json` output validates with `python3 -m json.tool` and includes required fields for every finding.
- No source file mutation, no network, no secret/env read.
- Missing source files produce clear error and exit code `2`.
- Checks ignore comments and test fixture text unless a check explicitly targets tests/fixtures.

**Guardrails**
- Do not parse or print `auth.json`, bearer tokens, OAuth records, account ids, or provider API keys.
- Do not claim cache works from static evidence alone; report static readiness only.
- Keep checks source-specific and explicit; avoid broad regexes that pass on comments alone.

**Verification**
```bash
python3 scripts/audit_prompt_cache.py --repo .
# Expected on current repo: exit 1 with FAIL findings listed above.
python3 scripts/audit_prompt_cache.py --repo . --json > /tmp/magi-code-prompt-cache-audit.json
# Expected on current repo: command exits 1 but writes valid JSON.
python3 -m json.tool /tmp/magi-code-prompt-cache-audit.json >/dev/null
python3 scripts/audit_prompt_cache.py --repo . --strict
# Expected on current repo: exit 1; WARN retained as WARN in JSON/human output.
```

### Task 2 — Create optional live cold/warm checker
**What**
- Add `scripts/check_prompt_cache_live.py` using Python stdlib only.
- Script posts a supplied JSON request body twice, parses JSON or SSE responses, extracts cache usage fields, and reports cold vs warm cache tokens.
- Make provider shape explicit with `--shape responses|chat-completions|codex`.
- Read `--body-file` exactly once before attempt 1, store bytes in memory, compute SHA-256, and reuse the same byte buffer for every repeat. Do not re-read body file between cold/warm attempts.
- Return exit codes defined in this plan.

**References**
- `scripts/check_prompt_cache_live.py`
- `src/providers/openai.rs` for request body/header shapes
- `src/providers/stream.rs` for usage field names to mirror

**CLI shape**
```bash
python3 scripts/check_prompt_cache_live.py \
  --allow-network \
  --url "$URL" \
  --shape responses \
  --body-file /path/to/request.json \
  --bearer-env OPENAI_API_KEY \
  --repeat 2 \
  --expect-warm-cache
```
Optional flags: `--header name=value` for non-secret headers, `--account-id-env` for Codex account id, `--timeout-seconds`, `--delay-seconds`, `--json`, `--self-test`.

**Usage fields to parse**
- Responses: `/usage/input_tokens_details/cached_tokens`, `/response/usage/input_tokens_details/cached_tokens`, `/usage/cache_write_tokens`.
- Chat Completions: `/usage/prompt_tokens_details/cached_tokens`, `/usage/prompt_tokens`, `/usage/completion_tokens`, `/usage/total_tokens`.
- Generic fallback: any nested key named `cached_tokens`, `cache_read_input_tokens`, `cache_write_tokens`, or `cachedContentTokenCount` for diagnostic output only.

**Acceptance Criteria**
- `--help` exits `0` without env vars or network.
- Without `--allow-network`, any send attempt exits with clear error before reading secrets.
- Auth values come only from named env vars and are redacted in errors/output.
- Same request body bytes are sent for cold and warm attempts; report `body_sha256` and `body_bytes` in JSON/human output.
- With `--expect-warm-cache`, exit `3` when second response has no positive cached-token field.
- Response parsing handles complete JSON and SSE `data:` frames without logging raw secret-bearing headers.

**Guardrails**
- Do not read magi-code `auth.json` automatically.
- Do not log request headers containing `authorization`, `api-key`, tokens, cookies, or account ids.
- Do not infer billing savings; only report observed usage fields.
- Do not make network default behavior.

**Verification**
```bash
python3 scripts/check_prompt_cache_live.py --help
cat > /tmp/prompt-cache-live-body.json <<'JSON'
{"model":"test-model","input":"stable prefix fixture"}
JSON
python3 scripts/check_prompt_cache_live.py --url https://example.invalid --shape responses --body-file /tmp/prompt-cache-live-body.json
# Expected: exit 2 before network and before secret env reads with message requiring --allow-network.
```
Live verification when credentials and safe test body are available:
```bash
python3 scripts/check_prompt_cache_live.py \
  --allow-network \
  --url "$OPENAI_RESPONSES_URL" \
  --shape responses \
  --body-file /tmp/prompt-cache-live-body.json \
  --bearer-env OPENAI_API_KEY \
  --repeat 2 \
  --expect-warm-cache
```

### Task 3 — Add script self-tests and fixtures
**What**
- Add minimal fixture files for static audit rule tests under `scripts/fixtures/prompt_cache_audit/`.
- Add `--self-test` mode to each script, or add `scripts/test_prompt_cache_scripts.py` if one stdlib `unittest` file is cleaner.
- Test current/fixed source snippets for positive and negative rule behavior.

**References**
- `scripts/audit_prompt_cache.py`
- `scripts/check_prompt_cache_live.py`
- `scripts/fixtures/prompt_cache_audit/stable_prefix_good/`
- `scripts/fixtures/prompt_cache_audit/stable_prefix_bad_user_first/`
- `scripts/fixtures/prompt_cache_audit/stable_prefix_bad_ephemeral/`
- `scripts/fixtures/prompt_cache_audit/live_offline_body.json`
- `scripts/fixtures/prompt_cache_audit/live_sse_usage.txt`

**Acceptance Criteria**
- Self-tests run with `python3` and no external dependencies.
- Stable-prefix fixture tests prove:
  - good fixture passes `stable_prefix.system_first` and `stable_prefix.user_after_replay`.
  - user-before-system/user-before-replay fixture fails stable-prefix ordering.
  - ephemeral-prefix fixture fails when prompt builder inserts timestamp/random/session material before stable prompt sections.
- Tests cover cached-token parser paths, redaction, offline network gate, live checker same-body-byte reuse, SSE usage parsing, and static audit pass/fail detection.
- Fixtures contain synthetic tokens only, never real provider credentials.

**Guardrails**
- Do not introduce pytest or third-party packages.
- Do not snapshot volatile absolute paths unless normalized.
- Do not include real API response bodies containing account ids or tokens.

**Verification**
```bash
python3 scripts/audit_prompt_cache.py --self-test
python3 scripts/check_prompt_cache_live.py --self-test
python3 scripts/check_prompt_cache_live.py --url https://example.invalid --shape responses --body-file scripts/fixtures/prompt_cache_audit/live_offline_body.json
# Expected: exit 2 before network with offline gate message.
```

### Task 4 — Document operator usage and feature docs
**What**
- Put concise usage examples in each script `argparse` description/epilog.
- Document status meanings, exit codes, JSON fields, credential handling, offline default, and live check examples in `--help`.
- Add concise feature documentation because maintainers selected these scripts as documented repository surface before commit/push.

**References**
- `scripts/audit_prompt_cache.py`
- `scripts/check_prompt_cache_live.py`
- `README.md`
- `docs/features/README.md`
- `docs/features/prompt-cache-audit-scripts.md`

**Acceptance Criteria**
- `--help` explains static vs live checks, credential handling, exit codes, and example commands.
- Feature docs mention exact script names, offline default, live opt-in, exit codes, JSON behavior, current expected failures/warning, and live checker safety.

**Guardrails**
- Do not document real endpoints with real tokens.
- Do not promise cache hit rates; only describe how to observe cached-token fields.

**Verification**
```bash
python3 scripts/audit_prompt_cache.py --help
python3 scripts/check_prompt_cache_live.py --help
```

## Future Provider Implementation Handoff (Out of Scope for This Plan)
When production prompt-cache support is scheduled separately, use static audit failures as acceptance criteria and add focused Rust tests in existing modules. Do not include these changes in the scripts-only implementation.

Future checks to add with provider work:
- `src/providers/request.rs`: `ProviderRequest` cache key/session field propagates through constructors and continuation requests.
- `src/providers/openai.rs`: Responses body test asserts `prompt_cache_key` is present only when configured.
- `src/providers/openai.rs`: Codex request test asserts chosen stable cache scope is present and contains no secret material.
- `src/providers/stream.rs`: parser test asserts Chat Completions `prompt_tokens_details.cached_tokens` maps to `Usage.cache_read`.
- `scripts/audit_prompt_cache.py --repo . --strict` passes after implementation or reports only intentional `N/A` items.

Future verification commands, not part of this plan:
```bash
cargo test providers::request
cargo test providers::stream::tests::parse_usage
cargo test providers::openai
python3 scripts/audit_prompt_cache.py --repo . --strict
```

## Implementation Order
1. Static audit script, exit-code semantics, JSON schema, and current expected findings.
2. Static script self-tests and stable-prefix fixtures.
3. Live checker with offline gate, redaction, same-body-byte reuse, and JSON/SSE usage parsing.
4. Live checker self-tests and offline live-check fixture command.
5. Script `--help` operator docs.
6. Re-run script self-tests and current-repo static audit commands.

## Risks / Unknowns
- **Unknown:** Exact Codex backend cache-scope contract may differ from public OpenAI Responses `prompt_cache_key`; scripts must report missing/unknown scope without dictating unsafe credential behavior.
- **Unknown:** Some custom OpenAI-compatible providers may ignore `prompt_cache_key` or use provider-specific fields; script should classify and warn, not force universal pass/fail.
- **Risk:** Static checks can become stale if provider builders move. Mitigate by failing closed with missing-file/missing-symbol errors and keeping checks tied to concrete files.
- **Risk:** Live checker could leak secrets through diagnostics. Mitigate with env-only secret input, redaction, no automatic auth-file reads, and header redaction tests.
- **Risk:** Stable-prefix static checks can overclaim. Mitigate by reporting ordering/readiness only and requiring live cold/warm replay before claiming provider cache effectiveness.

## Definition of Done
- Scripts exist under `scripts/` and run with `python3` only.
- Static audit is credential-free, emits exact JSON fields, implements exit-code semantics, and detects current prompt-cache gaps with the expected current statuses.
- Stable-prefix checks and fixtures cover good ordering, user-first regression, and ephemeral-prefix regression.
- Live checker is opt-in, redacted, reuses identical body bytes across repeats, and can prove warm `cached_tokens > 0` when credentials and cacheable request are provided.
- Offline live-check fixture command proves network gate before secret reads.
- No production provider implementation, Rust tests, build/lint/format runs, or user-facing CLI behavior changes are included in this scripts-and-docs plan.
