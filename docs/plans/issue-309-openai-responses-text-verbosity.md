# Issue #309: OpenAI Responses Text-Verbosity Plan

## Objective

Fix #309 so one documented, optional OpenAI Responses verbosity selection (`low`, `medium`, `high`) reaches OpenAI Codex and explicitly capable custom Responses providers. Preserve existing `openai_codex.text_verbosity` behavior; do not send `text.verbosity` to chat-completions or custom providers/models that have not opted into support.

## Evidence

- **Observed:** `src/providers/openai/bodies.rs::codex_responses_body` always serializes `text.verbosity` from `ProviderRequest`.
- **Observed:** `src/providers/openai/bodies.rs::openai_compatible_responses_body` omits `text`, even though `src/agent/runner.rs` currently threads `settings.openai_codex.text_verbosity` into every `AgentSessionConfig`.
- **Observed:** `src/config/settings.rs::TextVerbosity` already restricts serde values to `low`, `medium`, and `high`; invalid legacy values fail deserialization.
- **Observed:** `custom_providers.<id>.use_responses_endpoint` is explicit, default-off endpoint selection. It proves endpoint shape, not compatibility with every optional Responses field.
- **Observed:** `src/compaction.rs` separately passes `settings.openai_codex.text_verbosity`; this path must use same resolver as regular agent runs.
- **Inferred:** A shared setting must remain optional. Sending default `low` to all custom Responses providers would change existing request bodies and violate default compatibility.

## Contract Decision

Add optional `openai_responses.text_verbosity` as shared setting and optional `custom_providers.<id>.supports_text_verbosity` capability flag, both non-secret.

Resolution order:

1. `openai_responses.text_verbosity`, when present, is shared value for Codex and eligible custom Responses requests.
2. For Codex only, when shared setting is absent, retain legacy `openai_codex.text_verbosity` (including its existing `low` default).
3. For custom providers, send shared value only when both `use_responses_endpoint` and `supports_text_verbosity` are true. Otherwise omit `text` entirely.
4. Chat Completions, Anthropic, Claude Code, and custom Responses providers without the capability flag never receive `text.verbosity`.

This introduces a clear migration path without changing existing Codex configuration or custom-provider default requests.

## Scope

### In scope

- Typed shared setting, capability flag, deterministic resolver, schema validation, serialization behavior, focused tests, README/config/provider docs, changelog, commit/push/linked PR.
- Normal agent and compaction request paths.

### Out of scope

- Endpoint auto-detection, model-name/host inference, live provider calls, catalog schema changes, CLI flags, auth changes, reasoning-effort behavior, `max_output_tokens`, and tool-call behavior.

## Implementation Tasks

### 1. Add typed settings and one resolution rule

- **What:** Add optional shared OpenAI Responses verbosity settings and optional custom-provider capability metadata. Implement one resolver returning the effective optional request value from selected provider/custom-provider context.
- **Where:** `src/config/settings.rs::{TextVerbosity,Settings,SettingsWire,update_raw_from_settings}` and nearby settings tests; `src/config/custom_provider_config.rs::CustomProviderConfig`, registration constructor, validation/tests.
- **Why:** Existing enum validates values, but it cannot represent custom-provider omission or common precedence. One resolver prevents normal-run and compaction drift.
- **Acceptance criteria:**
  - `openai_responses.text_verbosity` accepts only `low`, `medium`, `high`; invalid value fails local settings parsing with a field-identifiable serde/config error.
  - Omitted shared setting serializes as omitted and resolves `None` for custom providers.
  - `openai_codex.text_verbosity` remains valid and resolves for Codex when shared setting is absent; its current `low` default remains intact.
  - Explicit shared value overrides legacy Codex value.
  - `supports_text_verbosity` defaults false, accepts only booleans, and managed settings serialization omits false.
  - Resolver returns `None` for non-Responses custom providers and Responses custom providers with capability false, regardless of configured shared value.
- **Guardrails:** Do not alter auth, endpoint URL validation, settings merge/unknown-field preservation, or meaning of `ThinkingLevel`. Do not reuse legacy Codex setting for custom providers.
- **Verification:** Add focused unit tests for defaults, legacy fallback, shared override, invalid enum/boolean values, schema contents, and capability/endpoint matrix. Run `cargo test text_verbosity_settings` and matching custom-provider config filters.

### 2. Propagate resolved optional value through all request builders

- **What:** Change agent/session request plumbing from unconditional `TextVerbosity` to optional resolved verbosity, preserving the Codex request-body low fallback at its owning boundary. Route regular turns and compaction through the shared resolver; audit session-title/subagent paths for existing provider construction reuse.
- **Where:** `src/agent/mod.rs::{AgentSessionConfig,AgentSession,AgentTurnState}`; `src/agent/runner.rs::run_agent_session` and `custom_provider_from_config`; `src/providers/request.rs::ProviderRequest`; `src/compaction.rs::{run_compaction,CompactionProviderRun}`; any direct provider construction found during audit.
- **Why:** `ProviderRequest` currently defaults to low, which cannot distinguish absent custom setting from deliberate low. All request origins must share precedence semantics.
- **Acceptance criteria:**
  - Normal Codex runs retain current default/request value and explicit legacy behavior.
  - Normal custom Responses runs carry `None` unless shared setting plus provider capability authorizes a value.
  - Compaction uses identical provider-aware resolution; it cannot resurrect legacy Codex value for custom provider requests.
  - Subagents inherit already configured parent request behavior; no new per-subagent config surface.
  - Any session-title/provider factory bypass is either routed through resolver or evidenced as unreachable for this request setting.
- **Guardrails:** Do not add public exports, mutate session JSONL schema, change provider selection, or broaden custom provider credentials. Keep `ProviderRequest` ownership/clone behavior and existing continuation builders intact.
- **Verification:** Add/update request and compaction characterization tests for `None` and configured values. Run `cargo test text_verbosity`, `cargo test compaction_provider_run_threads_text_verbosity_to_request`, and focused agent-runner tests selected by exact names added.

### 3. Serialize only on eligible Responses paths

- **What:** Add the normalized optional value as `"text": {"verbosity": "…"}` to custom Responses bodies only when provider capability permits it; retain Codex serialization and its low fallback.
- **Where:** `src/providers/openai/bodies.rs::{openai_compatible_responses_body_with_protocol,codex_responses_body}`; `src/providers/openai/compatible.rs::{OpenAiCompatibleProvider,custom,build_http_request}`; `src/agent/runner.rs::custom_provider_from_config`; `src/providers/openai/tests.rs` and body-module tests.
- **Why:** Current custom `/responses` request builder drops configured verbosity. Capability gating avoids incompatible optional fields for chat completions and unknown/custom Responses implementations.
- **Acceptance criteria:**
  - Capable custom provider with `use_responses_endpoint=true` and shared `medium` emits exactly `text: {"verbosity":"medium"}`.
  - Same provider supports low/high values with exact spellings.
  - Custom Responses capability false, missing shared setting, and Chat Completions mode omit `text` entirely.
  - Codex retains `low` default and legacy/shared precedence behavior.
  - Reasoning fields, tools, `store`, streaming parser selection, model catalog URL, headers, response replay sanitization, and custom-provider redaction behavior remain unchanged.
- **Guardrails:** Do not send Codex OAuth headers/tokens to custom providers. Do not treat verbosity as reasoning effort, output-token limit, tool setting, or model capability inference. Do not add field to Anthropic-like request dialects merely because endpoint mode is Responses.
- **Verification:** Add provider-body and `OpenAiCompatibleProvider::build_http_request` tests covering low/medium/high, omitted/default, capability false, endpoint false, and Codex compatibility. Run `cargo test openai_codex_text_verbosity`, `cargo test custom_responses`, and exact new test filters.

### 4. Document configuration and release note

- **What:** Update user-facing configuration surfaces and changelog with shared setting, custom capability prerequisite, precedence/migration rule, default omission, and semantics.
- **Where:** `README.md` configuration essentials; `docs/features/configuration.md` example, settings notes, and table; `docs/features/provider-authentication.md` custom Responses guidance; `config/example.settings.json`; `CHANGELOG.md` under Unreleased/Added or Changed as local convention dictates.
- **Why:** Users need explicit opt-in instructions and must not confuse visible-text verbosity with reasoning effort, token ceilings, or tool behavior.
- **Acceptance criteria:**
  - Docs show secret-free example using `openai_responses.text_verbosity` and a custom provider with both `use_responses_endpoint: true` and `supports_text_verbosity: true`.
  - Docs state valid values, shared-over-legacy precedence, legacy Codex fallback, custom default omission, and unsupported-path omission.
  - Docs state verbosity can affect visible detail, output size, latency, and cost; it does not control reasoning effort, hidden chain-of-thought, tool calls, or hard output-token limits.
  - Existing Codex setting remains documented as compatible legacy fallback, not removed prematurely.
  - Changelog names issue #309 and does not contain credentials.
- **Guardrails:** Do not claim all OpenAI-compatible providers/models support field. Do not expose tokens, keys, account IDs, or live request headers. Do not change governance docs; existing issue provides bounded product acceptance and no architectural decision changes.
- **Verification:** `python3 -m json.tool config/example.settings.json >/dev/null`; read updated docs/examples; `git diff --check`.

### 5. Verify, commit, push, and open linked PR

- **What:** Re-read changed files, run focused then full Rust verification, commit conventional focused change plus docs/changelog, push current `issue-309` branch, and open PR linked to issue.
- **Where:** Current worktree only; changed files from Tasks 1–4; GitHub issue #309.
- **Why:** Issue workflow requires evidence before mutation is published and PR must close issue automatically.
- **Acceptance criteria:**
  - Focused config/body/runner/compaction regressions pass before full suite.
  - `cargo fmt --check`, `cargo check`, `cargo test --quiet`, and `cargo clippy -- -D warnings` pass.
  - Commit contains only issue scope plus required docs/changelog/tests; no generated schema, credentials, or unrelated changes.
  - Pushed PR body includes `Closes #309`, describes precedence/capability behavior, lists verification results, and links no secrets.
- **Guardrails:** Do not commit failed checks, stash unrelated work, force-push, change branch, or run live provider calls with credentials. Full suite uses `cargo test --quiet` to avoid known bounded-output broken-pipe behavior.
- **Verification:**
  - `git diff --check`
  - `cargo fmt --check`
  - Exact focused `cargo test <filter>` commands for tests added in Tasks 1–3
  - `cargo check`
  - `cargo test --quiet`
  - `cargo clippy -- -D warnings`
  - `git status --short --branch`
  - `gh pr create ...` followed by `gh pr view --json url,body`

## Acceptance Mapping

| Issue #309 criterion | Tasks |
| --- | --- |
| Valid low/medium/high documented surface | 1, 4 |
| Legacy Codex compatibility and deterministic precedence | 1, 2, 3, 4 |
| Custom Responses `text.verbosity` serialization | 2, 3 |
| Backward-compatible default omission | 1, 3 |
| Clear local invalid-value failure | 1 |
| Verbosity distinction/cost docs | 4 |
| Codex, custom, unsupported-capability coverage | 1, 2, 3 |
| Changelog, commit, push, linked PR | 4, 5 |

## Documentation Decision

- **PRD:** Skipped. This is narrow provider-request parity with explicit issue acceptance and established settings/provider boundaries; no unresolved product scope remains.
- **RFC:** Skipped. No competing architecture requires stakeholder decision.
- **ADR:** Skipped. Existing ADR-0031 already establishes explicit custom-provider capabilities; this adds an optional field inside that boundary without changing runtime architecture or transport contracts.

## Risks / Unknowns

- **Risk:** Custom APIs may expose `/responses` while rejecting OpenAI `text.verbosity`. Mitigation: default capability false and explicit provider-local opt-in.
- **Risk:** Optional-to-required refactor of request verbosity can miss direct construction paths. Mitigation: central resolver plus audit of normal, compaction, session-title, and subagent construction.
- **Unknown:** No live provider contract test is credential-free. Local request-body tests prove serialized contract; PR must state live provider verification is unexecuted.

## Prerequisite Evidence

- `gh auth status`: authenticated active GitHub account with `repo` scope.
- `git rev-parse --is-inside-work-tree`: `true`.
- Current branch: `issue-309`; working tree was clean at planning inspection.
- Issue #309 is open and provides acceptance criteria.
