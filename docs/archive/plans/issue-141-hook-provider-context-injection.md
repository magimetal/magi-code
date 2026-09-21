# Issue #141 Hook Provider Context Injection Implementation Plan

## Objective

Implement Issue #141: opt-in `after_tool` hook stdout JSON can append provider-visible context items to the agent conversation after the tool result, while existing hook stdout/stderr behavior remains local-only unless explicitly enabled.

## Grounding

- **Issue:** `https://github.com/magimetal/magi-code/issues/141`
- **Product scope:** `docs/prd/0061-opt-in-hook-provider-context-injection.md`
- **Architecture decision:** `docs/adr/0041-opt-in-hook-provider-context-injection.md`
- **User docs to update:** `docs/features/tool-call-hooks.md`, plus README/config examples if they mention hook schema.
- **Known implementation surface:** `src/config/hooks.rs`, `src/hooks/mod.rs`, `src/agent/tool_lifecycle.rs`, `src/agent/turn_state.rs`, `src/agent/mod.rs`, `src/providers/request.rs`, `src/sessions/mod.rs`, `src/context/mod.rs`, `src/subagents/config.rs`, `src/subagents/worker.rs`.

## Contract Decision

Choose **Contract A** for v1:

```json
{
  "context_items": [
    { "role": "user", "content": "bounded provider-visible context" }
  ]
}
```

Rules:

- Parse this JSON only from stdout of successful `after_tool` hook runs with provider context injection enabled.
- Accept only `role: "user"` in v1; convert to `ProviderConversationItem::Message(ChatMessage::user(...))` or equivalent existing constructor.
- Reject invalid JSON, missing/wrong `context_items`, unsupported roles, empty content, and over-limit content with sanitized local diagnostics/audit only.
- Never parse `before_tool` stdout for injection.
- Do not implement Contract B (`inject_stdout: true`) unless Contract A hits an implementation blocker; if fallback is used, update PRD-0061 and ADR-0041 before code lands.

Recommended config names:

```json
{
  "hooks": {
    "provider_context_injection": false,
    "provider_context_max_bytes": 4096,
    "after_tool": [
      {
        "label": "memory-after",
        "command": "./scripts/magi-hooks/memory-after.sh",
        "provider_context_injection": true,
        "provider_context_max_bytes": 4096
      }
    ]
  }
}
```

Global field provides default. Per-hook field overrides. Defaults keep injection disabled. Max accepted limit: `16384` bytes.

## Phase 0 — Governance and implementation readiness

### Task 0.1: Activate PRD at implementation start
- **What:** Move PRD-0061 from `Draft` to `Active` when code implementation begins; keep ADR-0041 `Accepted`.
- **Where:** `docs/prd/0061-opt-in-hook-provider-context-injection.md`, `docs/prd/README.md`, `docs/adr/0041-opt-in-hook-provider-context-injection.md`, `docs/adr/README.md`.
- **Why:** Issue changes user-visible hook behavior and amends prior hook local-only boundary; governance must match implementation state.
- **Acceptance criteria:** PRD body and README row both say `Active`; ADR row remains `Accepted`; links remain intact.
- **Guardrails:** Do not mark PRD `Completed` until implementation, tests, docs, and verification pass.
- **Verification:** `rg -n "0061|0041|Opt-in Hook Provider Context Injection|Status" docs/prd docs/adr` and manual readback.

## Phase 1 — Configuration schema and validation

### Task 1.1: Add injection settings with safe defaults
- **What:** Extend hook settings with global and per-hook provider-context injection controls plus byte limit.
- **Where:** `src/config/hooks.rs` (`HookSettings` fields around lines 11-29, defaults around 32-44, validation around 53-68, `HookDefinition` fields around 110-128).
- **Why:** Existing hook execution enablement must not imply provider visibility. Users need explicit global/per-hook opt-in and bounded content.
- **Acceptance criteria:**
  - Missing config deserializes with injection disabled and `provider_context_max_bytes == 4096`.
  - Global `provider_context_injection: true` enables eligible after hooks unless per-hook override disables it.
  - Per-hook `provider_context_injection` overrides global setting.
  - `provider_context_max_bytes` defaults to `4096` and rejects or clamps values above `16384` according to existing validation style.
  - `before_tool` hook definitions may deserialize the fields for config symmetry but runtime validation/effect forbids injection for before hooks.
- **Guardrails:** Do not change existing hook defaults, payload mode defaults, failure policies, command preflight, timeout, stdout/stderr caps, or include/exclude behavior.
- **Verification:** Add config tests for absent config, global enabled/disabled, per-hook override, default limit, max limit, over-max handling, and before-hook no-injection validation/effect.

### Task 1.2: Update generated/example schema paths if present
- **What:** Update config examples/schema fixtures if this repo emits or documents settings JSON shape outside Rust structs.
- **Where:** `config/example.settings.json`, README settings sections, any generated schema test fixtures discovered by existing config tests.
- **Why:** User-visible settings must reflect new opt-in fields without suggesting injection is default.
- **Acceptance criteria:** Examples are valid JSON, use fake script paths, and keep injection disabled except in an explicit feature example.
- **Guardrails:** No secrets, account IDs, bearer strings, or real credential-looking values.
- **Verification:** `python3 -m json.tool config/example.settings.json >/dev/null` if file is changed.

## Phase 2 — Hook runtime parsing and outcome model

### Task 2.1: Extend hook outcome types
- **What:** Add parsed provider-context output to hook outcomes without exposing raw stdout.
- **Where:** `src/hooks/mod.rs` `HookOutcome` around lines 238-243; `HookRun` around 885-893; stdout capture around 750-775 and discard point around 854-855.
- **Why:** Agent lifecycle needs structured validated context items from hooks; current hook stdout is intentionally discarded after local diagnostics.
- **Acceptance criteria:**
  - `HookOutcome` carries `context_items` or equivalent typed field for validated injection items.
  - Raw stdout remains unavailable to provider code except through validated parsed items.
  - Existing diagnostics and lifecycle records keep current behavior.
  - Hook runs with injection disabled behave byte-for-byte or semantically identical in provider-visible output.
- **Guardrails:** Do not add hook stdin, stdout, stderr, command text, payload refs, or diagnostics to provider-visible messages.
- **Verification:** Existing hook runtime tests still pass; new tests assert disabled hook stdout JSON produces no `context_items`.

### Task 2.2: Parse stdout JSON only for eligible successful after hooks
- **What:** Implement parser for `{"context_items":[{"role":"user","content":"..."}]}` gated by phase, hook setting, success status, and byte limit.
- **Where:** `src/hooks/mod.rs` `run_after_with_activity` / `run_phase` around 495-523, stdout handling around 750-775, helper functions near hook tests.
- **Why:** Contract A makes provider-visible injection explicit, structured, and testable.
- **Acceptance criteria:**
  - Successful enabled `after_tool` hook with valid JSON returns validated context item(s).
  - Disabled hooks never parse stdout for injection.
  - `before_tool` hooks never parse stdout for injection, even if config enables the global flag and stdout is valid.
  - Non-zero/timeout/runner/stdin/output-limit hook failures do not inject, even under `warn`/`ignore` policies.
  - Invalid JSON, missing `context_items`, non-array value, unsupported role, empty content, non-string content, and over-limit content produce no context items and emit sanitized local diagnostics/audit metadata.
  - Limit counts UTF-8 bytes, not chars; default `4096`, max `16384`.
- **Guardrails:** Do not treat arbitrary stdout as context. Do not partially inject a mixed-validity payload unless implementation explicitly documents and tests all-or-nothing vs per-item behavior; prefer all-or-nothing for deterministic audit.
- **Verification:** Hook module tests for enabled valid JSON, disabled valid JSON, before valid JSON, invalid JSON, wrong shape, unsupported role, empty content, content at limit, content over limit, configured max, over-max config, and failed hook with valid stdout.

### Task 2.3: Add sanitized injection audit model
- **What:** Produce local-only audit metadata for injection attempts and outcomes.
- **Where:** `src/hooks/mod.rs` outcome/lifecycle area, `src/sessions/mod.rs` event payload helpers.
- **Why:** Acceptance requires session JSONL auditing without adding provider-visible markers or raw hook output.
- **Acceptance criteria:** Audit metadata can report phase, label, target tool, status (`disabled`, `success`, `invalid_json`, `invalid_shape`, `unsupported_role`, `empty_content`, `over_limit`, `hook_failed`), item count, and byte count.
- **Guardrails:** Audit must not store raw stdout, raw stderr, hook stdin JSON, tool args/results, payload refs, credentials, or injected content text unless existing session provider-visible conversation storage separately records the actual provider-visible item.
- **Verification:** Unit tests assert serialized audit payload includes only allowlisted keys and excludes synthetic secrets from stdout/stderr/input.

## Phase 3 — Agent conversation insertion

### Task 3.1: Add generic provider conversation append helper
- **What:** Add a turn-state method for appending validated `ProviderConversationItem` values after tool results.
- **Where:** `src/agent/turn_state.rs` append helpers around lines 70-82.
- **Why:** Injection should use same conversation path that provider requests already consume.
- **Acceptance criteria:** Helper preserves order, updates same in-memory conversation used for next provider request, and avoids provider-specific special cases.
- **Guardrails:** Do not expose new public API from `src/lib.rs` unless tests prove external need.
- **Verification:** Turn-state unit test: append tool result then append injected user item; resulting order matches expected provider conversation sequence.

### Task 3.2: Collect after-hook context and append after tool result
- **What:** Thread hook outcome context items through tool lifecycle and append them immediately after `append_tool_result`.
- **Where:** `src/agent/tool_lifecycle.rs` `ToolExecutionOutcome::Dispatched` around 87-92, after hooks around 197-209, `append_tool_result` around 318; `src/agent/mod.rs` request loop around 655-663 and 796-811.
- **Why:** Next provider request must include actual tool result first, then hook-supplied context.
- **Acceptance criteria:**
  - Enabled after-hook valid context appears in next provider request alongside tool result.
  - Agent receives injected context as part of conversation history.
  - Tool result content remains unchanged.
  - Multiple after hooks append in configured order after the tool result.
  - Multiple context items inside one hook append in JSON order.
- **Guardrails:** Do not rewrite `ProviderToolResult.output`. Do not add provider-visible hook labels, audit markers, or lifecycle records.
- **Verification:** Agent lifecycle tests with fake provider/tool prove exact provider request item order: prior messages → tool call/result → injected user message(s) → next provider call.

### Task 3.3: Verify provider item shape stays existing-compatible
- **What:** Use existing `ProviderConversationItem::Message(ChatMessage::user(...))` path for injected items.
- **Where:** `src/providers/request.rs` item definitions around 47-84, constructors/conversions around 110-116, 132-144, 202-210.
- **Why:** ADR-0041 requires no provider-specific hook marker; providers already know user messages.
- **Acceptance criteria:** No provider adapter gains hook-specific serialization. OpenAI/Anthropic/custom providers see normal user conversation item.
- **Guardrails:** Do not add a new provider role unless ADR/PRD are updated. Do not expose hook metadata to providers.
- **Verification:** Existing provider request serialization tests plus focused injected-message serialization test.

## Phase 4 — Session persistence, replay, and local-only audit filtering

### Task 4.1: Persist injected context as provider-visible conversation content
- **What:** Ensure injected context items are written to session JSONL through an explicit provider-visible conversation/event path and replayed as provider conversation items.
- **Where:** `src/sessions/mod.rs`, `src/context/mod.rs`, `src/agent/mod.rs`, `src/agent/tool_lifecycle.rs` session persistence hooks.
- **Why:** Resumed sessions must replay exactly what the provider saw.
- **Acceptance criteria:** Session JSONL contains injected provider-visible context in replayable conversation material, ordered after the tool result. Replay code such as `build_conversation_replay` converts it back into `ProviderConversationItem::Message(ChatMessage::user(...))` after the matching tool result.
- **Guardrails:** Do not store injected content only in local audit event; provider replay must include actual injected context item. Do not reuse local-only audit events as provider-visible replay material.
- **Verification:** Session test: run hook injection, reload/replay session, assert next provider request includes injected user content after tool result.

### Task 4.2: Add local-only `hook_context_injection` audit event
- **What:** Add a new session event kind for sanitized injection audit.
- **Where:** `src/sessions/mod.rs` event kinds around 21-31, local-only hook event filtering around 79-88; `src/context/mod.rs` filtering around 227-233 and 434-455.
- **Why:** Acceptance requires local auditing while ensuring audit marker does not become provider-visible context/cache material.
- **Acceptance criteria:**
  - Session JSONL records `hook_context_injection` or final chosen name for successes and invalid attempts.
  - Event is classified local-only like `hook_lifecycle`/`hook_diagnostic`.
  - Provider replay, context cache inputs, and next provider request exclude the audit event.
- **Guardrails:** Audit payload cannot include raw stdout, stderr, hook command, hook stdin, payload refs, tool args/results, credentials, or full injected content. The provider-visible injected content is stored separately as conversation content.
- **Verification:** Tests assert audit event exists in JSONL, is excluded from `context` replay/cache material, and does not appear in provider request text except for the actual injected content item.

### Task 4.3: Preserve backward-compatible session behavior when disabled
- **What:** Confirm no new provider-visible or session conversation events are emitted when injection disabled.
- **Where:** `src/sessions/mod.rs`, `src/agent/tool_lifecycle.rs`, existing hook lifecycle tests.
- **Why:** Disabled/no-config hook behavior must match current behavior.
- **Acceptance criteria:** Hook lifecycle/diagnostic behavior remains as before; no injected conversation items; no successful injection audit event for disabled hooks unless final design intentionally records `disabled` audits only locally and tests account for it. Prefer no disabled audit noise.
- **Guardrails:** Do not change existing session event order for normal hooks.
- **Verification:** Golden/order tests or focused assertions for no-config and disabled-config runs.

## Phase 5 — Subagent isolation

### Task 5.1: Keep child injections child-local
- **What:** Verify inherited hook injection appends only to child agent conversation/session.
- **Where:** `src/subagents/config.rs` around 45-51, `src/subagents/worker.rs` around 159-201, `src/agent/tool_lifecycle.rs`.
- **Why:** Parent provider must not see child hook internals unless child assistant intentionally summarizes them as normal task output.
- **Acceptance criteria:**
  - Child after-hook injection appears in child next provider request and child session JSONL.
  - Parent provider requests do not include child injected context.
  - Parent `parallel_subagents` tool output does not include child audit internals or injected context text just because it was injected in child.
  - Parent hook behavior around top-level `parallel_subagents` remains unchanged.
- **Guardrails:** Do not widen cwd/root/session boundaries. Do not serialize child hook lifecycle/audit records into parent provider-visible summaries.
- **Verification:** Subagent isolation test with child hook stdout containing unique sentinel; assert sentinel appears in child provider request/session only, absent from parent provider request and parent tool result unless deliberately produced by child final answer.

## Phase 6 — Documentation

### Task 6.1: Update hook feature docs
- **What:** Document opt-in provider context injection, config names, stdout JSON contract, role support, ordering, limits, invalid output behavior, local audit, and subagent isolation.
- **Where:** `docs/features/tool-call-hooks.md`.
- **Why:** Existing docs repeatedly state hook stdout/stderr are local-only; they need exact opt-in exception without weakening default safety.
- **Acceptance criteria:**
  - Docs say hook stdout/stderr remain local-only by default.
  - Docs show enabled `after_tool` JSON stdout example.
  - Docs say `before_tool` cannot inject.
  - Docs state default `4096` byte limit and max `16384`.
  - Docs explain injected context is provider-visible user-role conversation content, while `hook_context_injection` audit is local-only.
  - Docs explain child subagent injections stay child-local.
- **Guardrails:** Examples must be secret-free and avoid real account IDs/tokens.
- **Verification:** Manual grep/readback: `rg -n "provider_context|context_items|hook_context_injection|4096|16384|before_tool" docs/features/tool-call-hooks.md`.

### Task 6.2: Update README/config examples if needed
- **What:** Keep README and example settings consistent with feature docs.
- **Where:** `README.md`, `config/example.settings.json`.
- **Why:** User-visible settings and docs must not contradict shipped hook behavior.
- **Acceptance criteria:** README points to detailed hook docs or summarizes new fields accurately; example JSON remains valid.
- **Guardrails:** Do not duplicate long feature-doc content in README. Do not document an in-repo `mc` binary; shipped binary is `magi-code`.
- **Verification:** `rg -n "hooks|provider_context|context_items" README.md config/example.settings.json docs/features/tool-call-hooks.md`; `python3 -m json.tool config/example.settings.json >/dev/null` if changed.

## Phase 7 — Tests and final verification

### Task 7.1: Config tests
- **What:** Cover new settings parsing/defaults/validation.
- **Where:** `src/config/hooks.rs` tests or existing config test module.
- **Acceptance criteria:** Tests cover absent config, global enabled, per-hook override enabled/disabled, default limit, max accepted limit, over-max validation, before-hook no-injection semantics.
- **Verification:** `cargo test config::hooks` or exact final filter.

### Task 7.2: Hook parser tests
- **What:** Cover parser and outcome behavior.
- **Where:** `src/hooks/mod.rs` tests.
- **Acceptance criteria:** Tests cover enabled/disabled, after/before, valid JSON, invalid JSON, wrong shape, unsupported role, empty content, over-limit, failed hook, multiple hooks/items, sanitized audit allowlist.
- **Verification:** `cargo test hooks::tests::provider_context` or exact final filter.

### Task 7.3: Agent/provider request tests
- **What:** Cover conversation insertion and provider request ordering.
- **Where:** `src/agent/tool_lifecycle.rs`, `src/agent/mod.rs`, `src/agent/turn_state.rs`, provider request serialization tests if present.
- **Acceptance criteria:** Tests prove injected context appears after tool result in next provider request, agent conversation includes it, tool result unchanged, no hook metadata marker provider-visible, multiple items ordered.
- **Verification:** `cargo test agent::tool_lifecycle` and focused fake-provider test names.

### Task 7.4: Session/context tests
- **What:** Cover provider-visible persistence plus local-only audit filtering.
- **Where:** `src/sessions/mod.rs`, `src/context/mod.rs`, session replay tests.
- **Acceptance criteria:** Tests prove injected content replays as conversation; `hook_context_injection` exists in JSONL; audit excluded from provider replay/cache; disabled hooks preserve current session behavior.
- **Verification:** `cargo test sessions::tests::hook_context` and `cargo test context::tests::hook_context` or exact final filters.

### Task 7.5: Subagent tests
- **What:** Cover child/parent isolation.
- **Where:** `src/subagents/worker.rs` tests, `src/subagents/config.rs` tests, agent/subagent integration tests if existing.
- **Acceptance criteria:** Child injection sentinel appears only in child provider conversation/session; parent provider request and parent `parallel_subagents` output omit child hook context/audit internals.
- **Verification:** `cargo test subagents::tests::hook_context` or exact final filter.

### Task 7.6: Backward compatibility tests
- **What:** Protect current hook behavior for no-config and injection-disabled hooks.
- **Where:** Existing hook runtime, agent lifecycle, and session tests.
- **Acceptance criteria:** Hook stdout/stderr remain local-only unless injection enabled; current hook lifecycle/diagnostic event order unchanged; before-hook block/fail behavior unchanged.
- **Verification:** Existing full hook suite plus targeted tests for stdout JSON ignored when disabled.

## Final Verification Commands

Run from repo root after implementation:

```sh
cargo fmt --check
cargo check
cargo test
cargo clippy -- -D warnings
cargo run --bin magi-code -- --help
```

If config examples changed:

```sh
python3 -m json.tool config/example.settings.json >/dev/null
```

Recommended targeted checks before full suite:

```sh
cargo test config::hooks
cargo test hooks
cargo test agent::tool_lifecycle
cargo test sessions
cargo test context
cargo test subagents
```

Adjust filters to final module/test names.

## Acceptance Criteria Mapping

| Issue #141 acceptance criterion | Planned coverage |
| --- | --- |
| Config field exists to enable context injection per-hook or globally | Phase 1, Tests 7.1, Docs 6 |
| Enabled `after_tool` hook returns stdout JSON appended as `ProviderConversationItem` | Phases 2-3, Tests 7.2-7.3 |
| Hook without injection enabled behaves identically to current | Phases 1, 4.3, 7.6 |
| Injected context appears in next provider request alongside tool result | Phase 3, Test 7.3 |
| Agent receives injected context as part of conversation | Phase 3, Tests 7.3-7.4 |
| Session JSONL records injection event for local auditing | Phase 4.2, Test 7.4 |
| `before_tool` hooks do not support injection | Phases 1-2, Tests 7.1-7.2 |
| Size limits default 4096, configurable up to 16384 | Phase 1, Phase 2.2, Tests 7.1-7.2 |
| Subagent isolation preserved | Phase 5, Test 7.5 |
| Tests cover enabled/disabled, valid/invalid JSON, size limits, backward compat | Phase 7 |
| Docs update for hook feature | Phase 6 |

## Assumptions

- **Observed:** `ProviderConversationItem` already supports user messages, so no provider-specific schema change should be needed.
- **Observed:** Existing hook docs and ADRs make stdout/stderr local-only by default; Issue #141 is an explicit opt-in exception only for parsed after-hook `context_items`.
- **Inferred:** Injection from failed hook processes should be ignored even when failure policy is `warn` or `ignore`; this avoids trusting output from a failed script.
- **Inferred:** All-or-nothing validation for a hook's `context_items` is safer than partially injecting valid items from malformed payloads.
- **Unknown:** Exact current session event constructors may require naming `hook_context_injection` differently; keep semantics and local-only filtering unchanged if final name differs.

## Risks / Controls

- **Risk:** Provider-visible prompt injection from trusted local scripts. **Control:** disabled by default, explicit setting names, structured JSON, user role only, byte limits, docs warnings.
- **Risk:** Raw hook stdout leaks through audit records. **Control:** parse into bounded content item separately; audit allowlist excludes raw stdout/stderr.
- **Risk:** Audit event accidentally enters provider replay/cache. **Control:** add event kind to local-only filters in `src/sessions/mod.rs` and `src/context/mod.rs` with tests.
- **Risk:** Child hook context leaks to parent. **Control:** subagent test with unique sentinel across child session, parent provider request, and parent tool result.
- **Risk:** Existing hooks change behavior. **Control:** no-config/disabled tests and full existing hook suite.

## Completion Criteria

- PRD-0061 active during implementation and completed only after verification.
- ADR-0041 remains accepted and aligned with code/docs.
- Contract A implemented or documented fallback approved through PRD/ADR update.
- All acceptance criteria mapped above have passing automated tests.
- Feature docs and README/config examples match shipped behavior.
- Final verification commands pass.
- No unused imports, unused helper functions, dead exports, or abandoned event variants remain after `cargo check`, focused tests, and `cargo clippy -- -D warnings`.
