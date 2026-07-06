# Issue 233: Configurable OpenAI Codex Text Verbosity

## Objective

Make OpenAI Codex request `text.verbosity` configurable via `settings.json`, with default `low`, accepted values `low|medium|high`, early invalid-value failure, provider body coverage, and user docs.

## Evidence

Observed:

- `src/providers/openai/bodies.rs` hard-codes Codex request body field as `"text": {"verbosity": "low"}` in `codex_responses_body`.
- `src/providers/openai/codex.rs` builds Codex HTTP bodies only through `codex_responses_body(&self.model, request)`.
- `src/providers/request.rs` has no text verbosity field on `ProviderRequest`.
- `src/agent/mod.rs` builds provider requests in `request_from_conversation` and `request_from_shared_conversation` without Codex verbosity.
- `src/agent/runner.rs` reads `Settings`, resolves model/thinking settings, then builds `AgentSessionConfig` before running provider turns.
- `src/config/settings.rs` has top-level typed settings groups, `SettingsWire` canonical/legacy deserialization, and `validate_settings` for early config errors.
- `src/providers/openai/tests.rs` already hosts provider body tests.
- `src/compaction.rs` builds compaction `ProviderRequest` directly via `ProviderRequest::from_conversation_without_tools`, so `/compact` needs explicit verbosity threading too.
- `README.md` and `docs/features/configuration.md` document settings and config examples.

Inferred:

- Best seam is typed setting -> `AgentSessionConfig` -> `AgentSession` -> `ProviderRequest` -> Codex body.
- Body builder should read verbosity from `ProviderRequest`; provider implementation should stay transport-only.

Unknown:

- Existing config schema snapshot tests may need expected schema updates if present outside investigated files.

## Documentation Decision

- PRD: skipped. Issue #233 plus acceptance criteria define narrow user-facing config scope; no non-obvious product boundary.
- RFC: skipped. One clear implementation path; no unsettled interface tradeoff.
- ADR: skipped. Change stays inside existing settings/request/provider-body architecture.

## Implementation Sequence

### 1. Add typed Codex settings

What: Add `TextVerbosity` enum and `OpenAiCodexSettings` struct.

Where:

- `src/config/settings.rs`
  - Near `AnthropicCacheTtl` or provider-adjacent settings definitions.
  - `Settings` struct and `Default` impl.
  - `SettingsWire` and `Deserialize for Settings`.
  - `validate_settings` if extra explicit validation is needed beyond serde enum parsing.
- `src/config/mod.rs`
  - Re-export new public settings types for crate modules that import through `crate::config`.

Details:

- Define:
  - `TextVerbosity::{Low, Medium, High}`.
  - `#[serde(rename_all = "lowercase")]` or explicit renames.
  - derive `Debug, Clone, Copy, Default, Serialize, Deserialize, JsonSchema, PartialEq, Eq`.
  - default variant `Low`.
- Define `OpenAiCodexSettings { pub text_verbosity: TextVerbosity }` with default low and `is_default()`.
- Add top-level field:
  - `#[serde(default, skip_serializing_if = "OpenAiCodexSettings::is_default")] pub openai_codex: OpenAiCodexSettings`.
- Add `openai_codex` to `Settings::default()`, `SettingsWire`, and final `Settings` construction.
- Re-export `OpenAiCodexSettings` and `TextVerbosity` from `src/config/mod.rs` if modules outside `settings.rs` import them through `crate::config`.
- Keep invalid values failing during settings deserialization. If error text is too generic, add a small custom deserialize helper or validation test; do not add broad custom parser unless needed.

Why: Gives users non-secret canonical config surface while preserving default low behavior.

Acceptance criteria:

- Missing `openai_codex` yields `TextVerbosity::Low`.
- `{ "openai_codex": { "text_verbosity": "medium" } }` deserializes.
- Invalid value such as `"verbose"` fails before provider request.
- Generated JSON schema includes enum values `low`, `medium`, `high`.

Guardrails:

- Do not alter unrelated provider settings.
- Do not add env vars or CLI flags unless issue scope expands.
- Do not store credentials or auth metadata in settings.

Verification:

- Add or update config deserialization tests if existing tests cover settings invalid values.
- `cargo check` catches schema/serde type wiring.

### 2. Thread verbosity through agent config

What: Store selected Codex text verbosity in agent runtime config and session.

Where:

- `src/agent/mod.rs`
  - `AgentSession` fields.
  - `AgentSessionConfig` fields/default constructor.
  - builder method like `with_text_verbosity` or `with_codex_text_verbosity`.
  - `AgentSession::with_config` or equivalent config application section.
  - `request_from_conversation`.
  - `request_from_shared_conversation`.
- `src/agent/runner.rs`
  - `run_provider_once_streaming_inner` where settings feed `AgentSessionConfig`.

Details:

- Import/use `crate::config::TextVerbosity` or final module path.
- Add `text_verbosity: TextVerbosity` to `AgentSessionConfig` and `AgentSession`, default `Low`.
- In `run_provider_once_streaming_inner`, read `settings.openai_codex.text_verbosity` and pass into `AgentSessionConfig` builder.
- Apply same config to both `agent` and `parent_agent_for_provider` because provider requests use parent session.

Why: Request assembly occurs on `AgentSession`, while settings are available in runner; config object is existing bridge.

Acceptance criteria:

- Runtime default path still creates low verbosity without settings.
- Project/global settings flow into provider requests for both initial and continuation requests.
- Non-Codex providers harmlessly carry field but ignore it.

Guardrails:

- Do not make provider object read settings directly.
- Do not make verbosity provider-specific branching in generic request assembly; body builder can ignore field for non-Codex bodies.

Verification:

- Existing agent tests compile.
- Add focused unit if current agent config tests exist nearby; otherwise rely on provider body tests plus compile-time field threading.

### 2A. Thread verbosity through compaction requests

What: Carry configured text verbosity into `/compact` provider requests.

Where:

- `src/compaction.rs`
  - `CompactionProviderRun` fields.
  - `compact_session` construction of `CompactionProviderRun`.
  - `compact_session_with_provider` request construction.
  - `build_compaction_request_from_events` signature or post-construction builder call.

Details:

- Add `text_verbosity: TextVerbosity` to `CompactionProviderRun` or pass it directly to the request builder.
- In `compact_session`, set it from `job.settings.openai_codex.text_verbosity`.
- Apply `.with_text_verbosity(run.text_verbosity)` to the `ProviderRequest` created from compaction replay.
- Keep test-only `build_compaction_request` defaulting to low unless extended with a configured variant.

Why: `/compact` bypasses `AgentSessionConfig` and constructs `ProviderRequest` directly; without this step, Codex compaction requests would ignore user setting.

Acceptance criteria:

- Codex `/compact` requests use configured medium/high.
- Default compaction requests remain low.
- Existing compaction behavior, prompt construction, context budgeting, and persistence remain unchanged.

Guardrails:

- Do not change compaction provider/model selection semantics.
- Do not change compaction summary sanitization or session writes.

Verification:

- Add or update focused compaction test using existing capturing-provider pattern if available, asserting `ProviderRequest.text_verbosity()`.
- `cargo test --quiet compaction`.

### 3. Add verbosity to `ProviderRequest`

What: Add request field and builder/accessor.

Where:

- `src/providers/request.rs`
  - Import `TextVerbosity`.
  - `ProviderRequest` struct.
  - `from_conversation_storage` default.
  - `to_owned_request` test helper.
  - Builder/accessor methods.

Details:

- Add `pub text_verbosity: TextVerbosity` or private field plus `text_verbosity()` accessor. Prefer private + accessor unless body module needs direct public field.
- Default to `TextVerbosity::Low`.
- Add `with_text_verbosity(mut self, verbosity: TextVerbosity) -> Self`.
- Update `to_owned_request` to preserve field.

Why: Provider body builders operate only from `ProviderRequest`; field keeps request self-contained and testable.

Acceptance criteria:

- Existing request constructors still compile and default low.
- Cloned/owned test requests preserve configured verbosity.

Guardrails:

- Do not serialize provider request into sessions; this is runtime-only request metadata.
- Do not add stringly typed values to `ProviderRequest`.

Verification:

- `cargo check`.
- Provider body tests below.

### 4. Use configured verbosity in Codex request body

What: Replace hard-coded `low` in Codex body with request verbosity.

Where:

- `src/providers/openai/bodies.rs`
  - `codex_responses_body`.
- `src/providers/openai/codex.rs`
  - Only if function signature changes; likely no change if body reads `request`.

Details:

- Add method on `TextVerbosity`, e.g. `as_api_str() -> &'static str`, returning `low|medium|high`.
- Change body field to:
  - `"text": {"verbosity": request.text_verbosity().as_api_str()}`
- Keep `codex_responses_body(model, request)` signature if possible. If passing explicit param is chosen, update only `codex.rs` and tests.

Why: Removes root hard-code and keeps provider payload controlled by typed request data.

Acceptance criteria:

- Default request body still contains `text.verbosity = "low"`.
- Medium/high settings change emitted JSON.
- Other Codex body fields remain unchanged.

Guardrails:

- Do not change `stream`, `store`, `include`, `tools`, or reasoning fields.
- Do not touch `src/tools/view_image.rs`.

Verification:

- Existing OpenAI body tests plus new tests.

### 5. Add tests

What: Cover default and configured Codex verbosity in provider bodies, plus invalid config if no current test already covers serde enum errors.

Where:

- `src/providers/openai/tests.rs`
- Existing config tests location if present; otherwise add focused tests in `src/config/settings.rs` `#[cfg(test)]` module only if nearby pattern exists.

Details:

- Add body tests:
  - `codex_body_defaults_text_verbosity_to_low` using default `ProviderRequest::new_without_tools` or `from_conversation_without_tools`.
  - `codex_body_uses_configured_text_verbosity_medium` using `.with_text_verbosity(TextVerbosity::Medium)`.
  - `codex_body_uses_configured_text_verbosity_high` using `.with_text_verbosity(TextVerbosity::High)`.
- Optional config tests:
  - deserialize `{ "openai_codex": { "text_verbosity": "medium" } }` and assert enum.
  - deserialize invalid value and assert error.
  - assert generated schema contains `openai_codex.text_verbosity` enum values `low|medium|high` if existing schema tests make this practical.
- Compaction test:
  - configured medium/high reaches captured `ProviderRequest` from `compact_session_with_provider` path, or a focused helper test asserts the compaction request builder applies `.with_text_verbosity(...)`.

Why: Issue acceptance specifically asks for Codex body tests and early invalid-value failure.

Acceptance criteria:

- Tests fail on old hard-coded body.
- Tests distinguish low/medium/high.
- Invalid config cannot silently default.

Guardrails:

- Avoid snapshot churn unless schema tests require it.
- Do not add network or credential-dependent tests.

Verification:

- `cargo test --quiet openai_codex_text_verbosity` for focused body/config checks if test names use that prefix.
- `cargo test --quiet compaction` for `/compact` request threading.
- Full `cargo test --quiet` before final.

### 6. Update user docs

What: Document new setting and default behavior.

Where:

- `README.md`
  - Configuration essentials bullet list.
- `docs/features/configuration.md`
  - Purpose/paths if needed.
  - Example `settings.json`.
  - Notes section.
  - Settings/env/auth table.

Details:

- Add example:

```json
{
  "openai_codex": {
    "text_verbosity": "medium"
  }
}
```

- State accepted values: `low`, `medium`, `high`.
- State default: `low`.
- State scope: `openai-codex` provider request text verbosity only; does not control reasoning effort or hidden chain-of-thought.
- State non-secret setting, valid in global or project settings.

Why: Users need discoverable config and distinction from `selected_model.thinking_level`.

Acceptance criteria:

- README mentions setting at high level.
- Configuration feature doc includes full field path and accepted values.
- Docs avoid secrets and do not imply raw reasoning visibility.

Guardrails:

- Do not document env var or CLI flag.
- Do not promise provider output length guarantees; this is provider hint.

Verification:

- Manual read of changed docs.

### 7. Final cleanup and verification

What: Remove dead imports/unused methods and run checks.

Where:

- All changed files.

Details:

- Run formatter first or last per local workflow.
- Use quiet full tests per repo note when needed.

Commands:

```sh
cargo fmt --check
cargo check
cargo test --quiet
cargo clippy -- -D warnings
```

Why: Ensures code compiles, tests prove body behavior, lints catch unused wiring.

Acceptance criteria:

- All commands pass.
- No unused imports, dead methods, or stale docs.
- No unrelated files changed.

Guardrails:

- Do not run credentialed/network smoke tests.
- Do not broaden runtime architecture or add dependencies.

## Risks / Mitigations

- Risk: serde invalid enum errors may be acceptable but not clearly path-qualified. Mitigation: rely on serde first; add validation only if tests show poor early failure UX.
- Risk: missing field in shared-conversation continuation path would make later tool continuations revert to low. Mitigation: update both request builders in `src/agent/mod.rs`.
- Risk: `/compact` bypasses agent request builders and could ignore configured verbosity. Mitigation: thread `settings.openai_codex.text_verbosity` through `src/compaction.rs` and add focused coverage.
- Risk: docs confuse `text_verbosity` with `thinking_level`. Mitigation: explicitly state verbosity controls Codex answer text style/length hint only, not reasoning effort.
- Risk: schema generation changes may break tests. Mitigation: update expected schema artifacts only if repository has checked fixtures.

## Verification Matrix

| Requirement | Check |
| --- | --- |
| Default stays low | Codex body default test asserts `body["text"]["verbosity"] == "low"`. |
| Users can set medium/high | Codex body tests assert configured `medium` and `high`. |
| Invalid values fail early | Settings deserialize/validation test for invalid `openai_codex.text_verbosity`. |
| Runtime threads setting | Compile-time field wiring plus request builder update in both conversation paths and compaction path. |
| Docs updated | README and configuration doc mention path, values, default, scope. |
| No regressions | `cargo fmt --check`, `cargo check`, `cargo test --quiet`, `cargo clippy -- -D warnings`. |

## Ready For Implementation

YES
