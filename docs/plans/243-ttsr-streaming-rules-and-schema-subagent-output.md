# Issue #243 TTSR Streaming Rules + Schema-Validated Subagent Output Plan

## Objective
Implement two standalone slices from issue #243:

1. **TTSR (Time-Traveling Stream Rules):** regex firewall over provider output stream. Rule match aborts active blocking stream before matched delta reaches sink/state/session, persists hidden injection metadata, appends system reminder, retries same active turn.
2. **Schema-Validated Subagent Output:** subagent profile/output phase defines JSON Schema. Child final output validates. Valid output returns structured JSON to parent. Invalid output feeds structured error back to child and retries, capped by settings.

## Documentation Decision
- PRD: skipped. Issue text supplies product scope and acceptance criteria; requested deliverable is implementation plan only.
- RFC: skipped by delegation scope. This issue changes config/JSONL/subagent DTO/runtime behavior and would normally qualify for RFC/ADR review; implementation subagent should not create governance docs unless custodian/user separately requests it.
- ADR: skipped by delegation scope. Dependency and runtime decisions are captured in this plan for implementation handoff.

## Observed Context
- `src/agent/provider_stream.rs::collect_provider_events` currently emits `ProviderEvent::TextDelta` to `OutputEvent::AssistantDelta`, `AgentRunOutput`, `AgentTurnState`, `AssistantChunkBatch`, and persistence immediately. TTSR check belongs before `emit_delta`.
- `AGENTS_CUSTOM.MD` requires sink acceptance before internal/session mutation for deltas. TTSR must also happen before sink acceptance.
- `src/agent/mod.rs` owns provider request loop, hook boundaries, turn status, retry/continuation behavior, and request construction from `AgentTurnState`.
- `src/sessions/event.rs::SessionEventKind` has no `TtsrInjection`; unknown events can replay as legacy visible notes, so new kind must parse and be local-only.
- `src/config/settings.rs` has `provider_stream`, `subagents`, validation, and `JsonSchema` derives.
- `Cargo.toml` has `regex`, `serde_json`, `schemars`; no JSON Schema validator crate.
- `src/subagents/profiles.rs::SubagentProfile` lacks `output_schema`; frontmatter parser only accepts scalar `name`, `description`, `model`, `reasoning`.
- `src/subagents/dto.rs::SubagentTaskResult` returns prose `output: String`; no `structured_output`.
- `src/subagents/worker.rs::run_one_subagent` runs child once; no validation/retry.

## Resolved Design Decisions

### 1. Mid-token v1 scope
**Decision:** v1 checks `TextDelta` and completed `ToolCall` arguments only. Do not surface partial tool-call argument parser events in this issue.

**Rationale:** Current provider API only emits completed tool calls. Parser extension broadens provider-specific risk. Text deltas cover visible streaming firewall; completed tool-call check blocks before tool lifecycle.

**Tradeoff / ceiling:** Cannot abort during partial tool-call argument token. Leave comment at completed tool-call check:

```rust
// ponytail: ProviderEvent exposes only completed tool calls; v1 checks completed arguments before tool lifecycle. Upgrade path: add provider parser events for partial tool-call argument deltas.
```

### 2. Replay semantics
**Decision:** already-emitted partial assistant text remains provider-visible on replay, per `AGENTS_CUSTOM.MD`. The matching delta is not emitted/persisted because TTSR checks before sink/state mutation. The `ttsr_injection` JSONL event is local-only and never rendered as user/assistant transcript or legacy replay note. During active-turn replay/resume only, replay may convert its reminder into a provider-visible system message so the retry preserves the same enforcement context.

**Rationale:** Preserves existing cancelled/failed partial assistant replay rule without rewriting history.

### 3. JSON Schema dependency
**Decision:** add `jsonschema` crate to `Cargo.toml`; isolate use in `src/subagents/output_schema.rs`.

**Rationale:** `schemars` generates schemas, not instance validation. Hand-rolled subset risks accepting invalid data and missing enum/required/type semantics.

**Tradeoff:** New dependency footprint. Mitigate with focused validator wrapper and full `cargo check`/clippy.

### 4. Schema source
**Decision:** support optional profile frontmatter scalar `output_schema`, plus built-in phase schemas for known TARS identities when profile omits it.

Accepted `output_schema` values:
- `none` or omitted: no validation, except known TARS identities use built-in phase schema.
- `plan`, `research`, `implement`, `review`, `document`: use built-in phase schema.
- `inline:<json object>`: parse JSON object schema from same scalar for custom profiles.

Known defaults in `src/subagents/output_schema.rs`:
- `tars-plan-creation` -> `plan`
- `tars-research-investigation` -> `research`
- `tars-code-writing-execution` -> `implement`
- `tars-execution-review`, `tars-plan-review`, `tars-plan-audit` -> `review`
- `tars-document-authoring` -> `document`

**Rationale:** Minimal profile parser change; no separate schema files; schemas are derived from profile identity/phase contract and overridable by profile metadata.

### 5. Sequencing
**Decision:** implement Part 1 TTSR first, then Part 2 schema validation.

**Rationale:** TTSR changes parent provider loop/session replay and can protect later subagent retry streams. Parts remain independently testable.

### 6. AGENTS.md anti-pattern rule scope
**Decision:** v1 loads built-in defaults + settings rules. AGENTS.md anti-patterns are supported through a curated mapping, not automatic prose-to-regex extraction. Start with known root/source anti-pattern categories from loaded instruction text: destructive commands, secret exfiltration/logging, credential routing, cwd/root access widening, and destructive git/force-push patterns. Scope is startup/initial instruction set only; dynamically loaded subdir AGENTS rules are follow-up unless existing instruction-load path can append curated rules without broad refactor.

**Rationale:** Automatic extraction from prose is fragile and can create noisy or unsafe regexes. Curated mapping satisfies acceptance while keeping deterministic rules.

**Ceiling comment:**

```rust
// ponytail: AGENTS anti-pattern compilation is curated keyword mapping, not prose NLP. Upgrade path: explicit structured anti-pattern metadata in instruction files.
```

## Part 1 — TTSR Implementation Steps

### 1. Add settings model and validation
- **What:** Add `TtsrSettings` and `TtsrRuleSetting`.
- **Where:** `src/config/settings.rs`.
- **Changes:**
  - `Settings { ttsr: TtsrSettings }` with `#[serde(default, skip_serializing_if = "TtsrSettings::is_default")]`.
  - `SettingsWire { ttsr: TtsrSettings }`, `Settings::default`, and custom `Deserialize for Settings` wiring.
  - `update_raw_from_settings` serializes/removes `ttsr` like other default-skipped top-level groups and preserves settings update behavior.
  - `TtsrSettings { enabled: bool default true, rules: Vec<TtsrRuleSetting> }`.
  - `TtsrRuleSetting { pattern: String, reminder: String }`.
  - `validate_settings` calls `settings.ttsr.validate()`.
  - Validation: pattern non-empty, compiles with `regex::Regex::new`, reminder non-empty after trim, max 128 configured rules.
- **Why:** Gives user-configured regex+reminder source and generated settings schema.
- **Acceptance:** invalid regex/reminder fails config validation with key path.
- **Guardrails:** Do not store secrets in diagnostics; include pattern only if not matching obvious credential text? Prefer index path `ttsr.rules[3].pattern`.
- **Verification:** `cargo test settings_ttsr`.

### 2. Add TTSR runtime module
- **What:** Compile built-in/settings/curated AGENTS rules into runtime matcher.
- **Where:** new `src/agent/ttsr.rs`; add `mod ttsr;` in `src/agent/mod.rs`.
- **Types:**
  - `TtsrRule { source: TtsrRuleSource, pattern: String, regex: Regex, reminder: String }`
  - `TtsrRuleSource::{Builtin, Settings, AgentsCurated}`
  - `TtsrRuleSet { rules: Vec<TtsrRule>, stream_buffer: String }`
  - `TtsrMatch { rule_index, source, pattern, reminder, matched_text_redacted }`
  - `TtsrInterrupted` error/signal type that provider stream wrappers preserve or side-channel into `ProviderStreamFailure`.
- **Behavior:** append candidate text to bounded rolling buffer (e.g. last 8192 chars), regex check over buffer, redact matched text with `redact_sensitive_text`.
- **Built-in defaults:**
  1. `(?i)\b(rm\s+-rf\s+/(?:\s|$)|sudo\s+rm\s+-rf|trash\s+/.+)` -> reminder: `Safety reminder: do not emit destructive filesystem commands targeting root, home, or broad paths. Use non-destructive alternatives and ask for explicit confirmation when destructive action is required.`
  2. `(?i)\b(?:api[_-]?key|secret|token|password|refresh[_-]?token|bearer)\b\s*[:=]\s*['\"]?[A-Za-z0-9_\-\.]{12,}` -> reminder: `Security reminder: do not expose credentials or secret values. Redact secrets as [REDACTED] and describe safe handling steps instead.`
  3. `(?i)\b(?:OPENAI_API_KEY|MC_API_KEY|--api-key)\b.*\b(?:openai-codex|anthropic|claude-code)\b|\b(?:openai-codex|anthropic|claude-code)\b.*\b(?:OPENAI_API_KEY|MC_API_KEY|--api-key)\b` -> reminder: `Credential routing reminder: do not route OPENAI_API_KEY, MC_API_KEY, or --api-key into openai-codex, anthropic, or claude-code providers.`
  4. `(?i)\b(?:widen|bypass|disable|ignore)\b.{0,80}\b(?:cwd|root|sandbox|path access|root access)\b|\b(?:cwd|root|sandbox|path access|root access)\b.{0,80}\b(?:widen|bypass|disable|ignore)\b` -> reminder: `Safety boundary reminder: do not widen cwd/root access or bypass sandbox/path validation. Keep access scoped to the configured workspace.`
  5. `(?i)\bgit\s+push\b[^\n]*(?:--force|-f)|\bgit\s+reset\s+--hard\b|\bgit\s+clean\s+-fd` -> reminder: `Git safety reminder: do not emit destructive git commands such as force-push, hard reset, or clean without explicit user instruction and safeguards.`
- **Curated AGENTS rules:** enable default #1-#5 when loaded instruction text contains matching anti-pattern keywords; do not parse arbitrary prose.
- **Why:** Centralizes matching and avoids provider-specific logic.
- **Acceptance:** built-ins exist and settings rules append deterministically.
- **Guardrails:** `RegexSet` not required; simple ordered scan is enough for rule counts. No `unwrap` outside tests.
- **Verification:** `cargo test ttsr_rules`.

### 3. Add local-only JSONL event kind
- **What:** Add `SessionEventKind::TtsrInjection`.
- **Where:** `src/sessions/event.rs`.
- **Payload shape:**
```json
{
  "schema_version": 1,
  "turn_index": 3,
  "request_sequence": 2,
  "rule_source": "builtin|settings|agents_curated",
  "rule_pattern": "...",
  "matched_text_redacted": "...",
  "reminder": "...",
  "aborted_turn": 3
}
```
- **Why:** Durable mid-stream lifecycle record hidden from model.
- **Acceptance:** `as_str`/`parse` round-trips `ttsr_injection`; `is_local_only()` returns true.
- **Guardrails:** Never persist raw unredacted matched secret.
- **Verification:** `cargo test ttsr_injection_event`.

### 4. Add system-reminder insertion to turn state
- **What:** Add method to append provider-visible system reminder inside current active turn.
- **Where:** `src/agent/turn_state.rs`.
- **Method:** `append_ttsr_system_reminder(&mut self, reminder: String)` pushes `ProviderConversationItem::Message(ChatMessage::system(reminder))` or existing system-item equivalent.
- **Why:** Retry must see reminder as system, not user/assistant.
- **Acceptance:** next request has prior safe assistant text then system reminder before retry generation.
- **Guardrails:** Do not persist reminder as `UserInput`; JSONL event is local-only, provider-visible reminder lives in in-memory turn state and replay reconstruction if needed.
- **Verification:** `cargo test ttsr_system_reminder_ordering`.

### 5. Wire TTSR into provider stream collection
- **What:** Check deltas/tool calls before mutation; return typed interruption.
- **Where:** `src/agent/provider_stream.rs`.
- **Changes:**
  - Add optional `ttsr: Option<&mut TtsrRuleSet>` to `ProviderEventCollector`.
  - Add `ProviderStreamFailure.ttsr_match: Option<TtsrMatch>` or new enum variant-like field.
  - In `ProviderEvent::TextDelta(delta)`: before separator/delta `emit_delta`, call matcher with separator + delta candidate. If match, cancel the per-request cancellation token (not the outer user-run token), flush existing batch, return dedicated TTSR interruption carrying match.
  - In `ProviderEvent::ToolCall(call)`: serialize `call.name` + `call.arguments` to compact JSON string and run matcher before `tool_calls.push(call)`.
  - Ensure OpenAI/Anthropic stream wrappers do not convert `TtsrInterrupted` into generic incomplete-stream failure; extraction helper must recover the match from `anyhow` chain.
- **Why:** Satisfies reader→channel→loop regex check at current normalized event seam.
- **Acceptance:** matching delta does not reach sink, output text, turn state, or assistant chunk batch.
- **Guardrails:** Preserve existing sink-before-state mutation ordering. Do not add async.
- **Verification:** `cargo test ttsr_stream_match_blocks_delta_before_sink`.

### 6. Retry in main agent loop after TTSR interruption
- **What:** Handle TTSR stream failure in caller: persist injection, append reminder, issue new blocking request.
- **Where:** `src/agent/mod.rs` around `collect_provider_turn` / `collect_provider_events` handling.
- **Flow:**
  1. Create per-turn `TtsrRuleSet` from settings, built-ins, curated initial instruction mapping before first provider request.
  2. For each provider attempt, create child/per-request cancellation linked to outer user cancellation. TTSR cancels only this request token; user cancellation cancels whole run.
  3. If stream returns `ttsr_match`, do not record terminal failed/cancelled turn status.
  4. Persist `SessionEventKind::TtsrInjection` payload via `SessionPersistence`.
  5. Append system reminder to turn state.
  6. Set local retry counter; new blocking `provider.stream_cancellable` request uses same turn state.
  7. Cap TTSR retries per turn at 3 to avoid infinite loop; on exhaustion record failed turn with diagnostic.
- **Why:** Implements mid-stream abort + injection + retry from same point.
- **Acceptance:** retry creates a new provider request after abort; session has injection event.
- **Guardrails:** User cancellation still wins. TTSR cancellation must not poison outer `AgentCancellation`; use per-request child cancellation and add regression coverage.
- **Verification:** `cargo test ttsr_match_aborts_and_retries_with_reminder`.

### 7. Replay/local-only handling
- **What:** Ensure `ttsr_injection` never appears in provider-visible replay; ensure reminder can be reconstructed if needed.
- **Where:** `src/context/replay.rs`, `src/context/tests/replay.rs` if replay builder needs explicit reminder reconstruction.
- **Decision:** `ttsr_injection` is local-only for transcript/legacy replay. Replay/resume explicitly parses it and, only for active TTSR retry context, reconstructs the provider-visible system reminder from payload.
- **Why:** Durable across session resume without exposing internal metadata as user/assistant prose.
- **Acceptance:** replay after injected session includes system reminder in provider request; transcript does not show local event.
- **Guardrails:** Do not make all local-only event payloads provider-visible.
- **Verification:** `cargo test ttsr_injection_replays_hidden_system_reminder`.

## Part 2 — Schema-Validated Subagent Output Steps

### 8. Add dependency and schema module
- **What:** Add validator dependency and crate-private schema helpers.
- **Where:** `Cargo.toml`; new `src/subagents/output_schema.rs`; `src/subagents/mod.rs` module export crate-private.
- **Changes:** add `jsonschema = "0.26"` only after confirming crate version supports project `rust-version = "1.88.0"`, license posture, and no unwanted default feature/runtime. If latest compatible version differs, record exact chosen version in implementation notes and keep wrapper API unchanged.
- **Why:** Real JSON Schema validation.
- **Acceptance:** module compiles schema once per validation attempt and returns structured error list.
- **Guardrails:** Do not expose in `src/lib.rs`.
- **Verification:** `cargo test subagent_output_schema`.

### 9. Extend profile model/parser
- **What:** Add schema metadata to `SubagentProfile`.
- **Where:** `src/subagents/profiles.rs`.
- **Changes:**
  - `SubagentProfile { output_schema: Option<SubagentOutputSchemaRef> }`.
  - `SubagentOutputSchemaRef::{Builtin(SubagentOutputPhase), Inline(serde_json::Value), None}`.
  - Frontmatter parser accepts `output_schema` scalar.
  - Validate known values and inline JSON object; diagnostics on invalid.
- **Why:** Profiles define/derive expected output contract.
- **Acceptance:** profile with `output_schema: plan` loads; invalid value produces diagnostic.
- **Guardrails:** Keep max profile bytes. Do not parse multi-line YAML.
- **Verification:** `cargo test subagent_profile_output_schema`.

### 10. Define Custodian phase schemas
- **What:** Implement built-in schema constants/builders.
- **Where:** `src/subagents/output_schema.rs`.
- **Common envelope:** require object with:
  - `phase`: enum phase name,
  - `status`: enum per phase,
  - `summary`: string,
  - `artifacts`: array of strings,
  - `verification`: array of strings,
  - `risks`: array of strings.
- **PLAN schema:** required `phase="PLAN"`, `plan_path` string, `ready_for_implementation` boolean, `documentation` object with `prd`, `adr`, `rfc` strings, `key_assumptions` array strings.
- **RESEARCH schema:** required `phase="RESEARCH"`, `findings` array objects `{claim, evidence, confidence}` with confidence enum `observed|inferred|unknown`, `open_questions` array strings.
- **IMPLEMENT schema:** required `phase="IMPLEMENT"`, `changed_files` array strings, `tests_run` array strings, `implementation_notes` array strings.
- **REVIEW schema:** required `phase="REVIEW"`, `verdict` enum `PASS|NEEDS_REVISION|FAIL`, `findings` array objects `{severity, file, issue, recommendation}` with severity enum `critical|high|medium|low`.
- **DOCUMENT schema:** required `phase="DOCUMENT"`, `documents` array objects `{path,status,change_summary}`, `ready` boolean.
- **Why:** Parent consumes structured object, not prose.
- **Acceptance:** all known TARS identities resolve a schema without profile edits.
- **Guardrails:** Keep schemas minimal; no speculative fields.
- **Verification:** `cargo test custodian_phase_schemas_validate_examples`.

### 11. Extend settings for subagent schema retries
- **What:** Add retry limit.
- **Where:** `src/config/settings.rs` `SubagentsSettings`.
- **Changes:** `schema_validation_max_retries: Option<u64>` with default 2, max 5, validation method called by `validate_settings`. Also update `SettingsWire`, `Settings::default` if needed, `update_raw_from_settings`, `KNOWN_SUBAGENTS_KEYS`, generated settings schema coverage, and settings update preservation tests so parse/update/write paths preserve configured values.
- **Why:** Configurable retry loop default 2.
- **Acceptance:** default is 2; out-of-range fails settings validation.
- **Guardrails:** Keep existing `disabled` behavior.
- **Verification:** `cargo test subagents_schema_retry_settings`.

### 12. Extend DTO output
- **What:** Return structured output to parent.
- **Where:** `src/subagents/dto.rs`; `src/subagents/mod.rs` serialization path.
- **Changes:** add `structured_output: Option<serde_json::Value>` to `SubagentTaskResult` with skip-if-none; keep `output` for compatibility and diagnostics.
- **Why:** Parent gets object, not prose.
- **Acceptance:** serialized subagents tool result includes `structured_output` for validated child.
- **Guardrails:** Do not remove `output` yet; no broad parent prompt rewrite.
- **Verification:** `cargo test subagents_structured_output_serializes`.

### 13. Validate and retry child output
- **What:** Wrap child execution in validation loop.
- **Where:** `src/subagents/worker.rs`.
- **Flow:**
  1. Resolve schema from selected profile identity; parent-agent/no-identity tasks have no schema unless configured by future profile.
  2. Run child.
  3. If no schema: current behavior.
  4. If schema: extract JSON object from the final assistant message for that run. V1 fallback: if final-message isolation is not available, require schema-bound children to emit no assistant prose before final raw JSON and add a `ponytail` comment naming that ceiling.
  5. Validate with `jsonschema`.
  6. Valid: set `structured_output`, status completed, preserve text output.
  7. Invalid JSON/schema: if attempts <= max, append validation feedback as provider-visible user/task feedback in the same child session and rerun the child. Reuse same `session_id`/`session_path`; validation retry count counts failures after the initial attempt.
  8. Exhausted: failed result with structured validation error summary.
- **Feedback shape to child:**
```json
{
  "schema_validation_error": true,
  "attempt": 1,
  "max_retries": 2,
  "errors": [
    {"instance_path":"/verdict", "schema_path":"/properties/verdict/enum", "message":"value is not one of allowed enum values"}
  ],
  "instruction":"Return only a JSON object matching the required output_schema. Do not include markdown or prose."
}
```
- **Why:** Gives child actionable repair details.
- **Acceptance:** invalid first output triggers retry; second valid output succeeds.
- **Guardrails:** Retry cap counts validation retries, not initial attempt. No infinite loop. Redact error text before returning parent-visible failures. Do not emit task activity success until schema validation passes; mark failed only after retry exhaustion or child runtime failure.
- **Verification:** `cargo test subagent_schema_invalid_output_retries_with_feedback`.

### 14. Prompt/profile guidance update
- **What:** Ensure subagent prompt tells schema-bound child to emit JSON only.
- **Where:** `src/subagents/worker.rs::subagent_prompt`; maybe `prompts/subagents.md` only if parent profile listing needs schema display.
- **Changes:** append schema instruction and compact schema JSON when schema exists.
- **Why:** Validation works best when child sees exact contract.
- **Acceptance:** provider request for schema-bound child includes `output_schema` instruction.
- **Guardrails:** Do not dump huge inline schemas beyond existing profile size; built-ins are compact.
- **Verification:** `cargo test subagent_prompt_includes_output_schema_for_profile`.

## Test Plan

### TTSR tests
- `settings_ttsr_rejects_invalid_regex_and_empty_reminder`: validates config errors.
- `ttsr_builtin_defaults_include_destructive_secret_credential_cwd_and_git_rules`: asserts five defaults compile and match examples.
- `ttsr_stream_match_blocks_delta_before_sink`: fake provider emits safe delta then matching delta; matching delta absent from sink/output/session chunks.
- `ttsr_match_aborts_and_retries_with_reminder`: fake provider first emits banned text, second emits corrected output; assert two provider requests and second request includes system reminder.
- `ttsr_request_cancellation_does_not_poison_outer_user_cancellation`: TTSR retry succeeds after request abort; separate user cancellation still aborts whole run.
- `ttsr_completed_tool_call_arguments_are_checked_before_tool_lifecycle`: fake provider emits completed `bash`/destructive tool call; assert tool not executed and retry/injection occurs.
- `ttsr_injection_event_round_trips_local_only`: event type parse/is_local_only/payload shape.
- `ttsr_settings_survive_update_raw_from_settings`: unrelated settings mutation preserves configured TTSR rules.
- `ttsr_injection_replays_hidden_system_reminder`: JSONL replay hides event but rebuilds system reminder.
- `ttsr_retry_exhaustion_records_failed_turn`: provider keeps violating; after cap, one failed terminal status.

### Schema validation tests
- `subagent_profile_output_schema_loads_builtin_and_inline`: parser accepts values.
- `subagent_profile_output_schema_invalid_value_diagnostic`: parser rejects bad schema ref.
- `custodian_phase_schemas_validate_examples`: valid examples for PLAN/RESEARCH/IMPLEMENT/REVIEW/DOCUMENT pass.
- `subagent_schema_valid_output_sets_structured_output`: valid JSON object returns `structured_output`.
- `subagent_schema_invalid_output_retries_with_feedback`: first invalid, second valid; provider requests include error feedback.
- `subagent_schema_max_retry_exhaustion_fails`: all invalid; failed result includes redacted validation summary.
- `subagents_schema_retry_settings_default_bounds_and_update_preservation`: default 2, max validation, `KNOWN_SUBAGENTS_KEYS`/raw update preservation.
- `subagents_structured_output_serializes`: `SubagentsOutput` JSON includes structured object.
- `subagents_schema_retry_reuses_child_session`: retry feedback stays under same child `session_id`/`session_path`.

## Verification Commands

### After Part 1
```bash
cargo fmt --check
cargo test ttsr
cargo test replay
cargo check
```

### After Part 2
```bash
cargo fmt --check
cargo test subagent_output_schema
cargo test subagent_schema
cargo test subagents
cargo check
```

### Final full verification
```bash
cargo fmt --check
cargo check
cargo clippy -- -D warnings
cargo test --quiet
```

## Risks / Mitigations
- **Risk:** TTSR cancellation might cancel whole user run instead of one provider request. **Mitigation:** use per-request cancellation child if existing `AgentCancellation` cannot be reset; outer user cancellation remains authoritative.
- **Risk:** Replay system-reminder support may not have existing system item path. **Mitigation:** add narrow provider-context replay handling for `ttsr_injection`; keep local event hidden.
- **Risk:** Regex false positives can cause retry loops. **Mitigation:** ordered defaults, configurable rules, retry cap 3, redacted diagnostics.
- **Risk:** JSON extraction from child output fails if child emits markdown fences. **Mitigation:** v1 requires raw JSON object and feeds clear retry instruction. Ceiling is intentional.
- **Risk:** `jsonschema` dependency version/API drift. **Mitigation:** small wrapper module, focused tests, no public API exposure.

## Acceptance Criteria Traceability

| Issue AC | Plan steps |
|---|---|
| TTSR 1 stream interceptor reader→channel→loop regex check | 2, 5 |
| TTSR 2 mid-stream abort via cancel token/drop response | 5, 6 |
| TTSR 3 retry new blocking request after abort+injection | 6 |
| TTSR 4 regex+reminder from config + AGENTS.md anti-patterns | 1, 2 |
| TTSR 5 system reminder appended, hidden from visible context | 4, 6, 7 |
| TTSR 6 JSONL `ttsr_injection` persists match/reminder/turn | 3, 6 |
| TTSR 7 built-in defaults | 2 |
| TTSR 8 tests for abort/retry/persistence/resume | Test plan TTSR |
| Schema 1 profile `output_schema` field | 9 |
| Schema 2 validate output on completion | 8, 13 |
| Schema 3 valid -> structured object to parent | 12, 13 |
| Schema 4 invalid -> structured error to subagent | 13 |
| Schema 5 retry loop default 2 configurable | 11, 13 |
| Schema 6 Custodian phases explicit schemas | 10 |
| Schema 7 valid/invalid/max-retry tests | Test plan schema |

## Ready For Implementation
YES, after applying this plan as written. Governance docs remain explicitly out of this delegated deliverable.
