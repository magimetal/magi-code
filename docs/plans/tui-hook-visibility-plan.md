# TUI Hook Visibility and Hook Language Clarification Plan

## Objective

Implement opt-in Mission Control visibility for hook lifecycle activity and clarify hook command language support, using PRD-0043 and ADR-0025 as scope authority. Implementation must make successful hooks visible in the TUI only when configured, while keeping hook execution, provider-visible tool results, and session replay semantics unchanged.

## Evidence Snapshot

- **Observed:** Repository guidance read from `AGENTS.md`, `AGENTS_CUSTOM.MD`, `src/AGENTS.md`, `src/config/AGENTS.md`, `src/agent/AGENTS.md`, `src/tui/AGENTS.md`, `src/tools/AGENTS.md`, and `docs/AGENTS.md`.
- **Observed:** Product scope source: `docs/prd/0043-tui-hook-visibility.md`.
- **Observed:** Architecture source: `docs/adr/0025-config-controlled-tui-hook-visibility.md`; related hook architecture source: `docs/adr/0021-configurable-tool-call-bash-hooks.md`.
- **Observed:** Hook settings live in `src/config/hooks.rs::HookSettings`; `Settings` embeds them in `src/config/settings.rs` under `hooks`.
- **Observed:** Hook runtime in `src/hooks.rs` executes configured command strings through the platform shell and currently returns `HookDiagnostic` only for failures.
- **Observed:** Tool orchestration in `src/agent/tool_lifecycle.rs` emits `ToolStarted` before `before_tool` hooks run, dispatches the target tool, runs `after_tool` hooks, then emits the final tool result.
- **Observed:** TUI consumes `ActivityEvent` and `OutputEvent` through `src/tui/event_delivery.rs` and reducers in `src/tui/state.rs` / `src/tui/state/activity_state.rs`. Activity lifecycle events are critical delivery, while deltas are best-effort.
- **Observed:** Existing hook feature docs already state commands run through `/bin/bash -lc` on Unix and PowerShell on Windows, with conservative preflight rejecting `$`, `~`, backticks, braces, `cd`, `..`, and disallowed absolute paths.

## Review Findings Resolved By This Revision

- Hook activity must be hook-identifiable, not generic diagnostic rows. Plan now requires a hook-specific activity kind or equivalent hook-identifying metadata and reducer logic that treats hook child rows separately from parent tool status.
- Lifecycle ordering tests must live in agent orchestration coverage because dispatch ordering is owned by `src/agent/tool_lifecycle.rs`. Plan now moves those tests to `src/agent/tool_lifecycle.rs` or `src/agent/tests.rs`, including before-hook block target-not-dispatched coverage.
- PRD-0043 and ADR-0025 must be cross-linked during implementation. Plan now adds explicit governance cross-link acceptance criteria.
- Required regression tests are now explicit: `hooks.show_in_tui` survives with `hooks.enabled: false`; no hook activity events emit when `show_in_tui` is false; successful hook visibility emits activity only and does not create `hook_diagnostic` JSONL.

## Key Decisions for Implementation

- Use setting name `hooks.show_in_tui`, default `false`.
- Treat `hooks.show_in_tui` as display-only. It must not enable hooks, change hook filters, change failure policy, or alter provider-visible tool results.
- Reuse `ActivityEvent` delivery for TUI hook lifecycle rows, but make those rows hook-identifiable through `ActivityKind::Hook` or equivalent typed hook metadata. Do not represent hook lifecycle as generic diagnostics.
- Keep successful hook lifecycle events ephemeral/display-only. Do not persist successful hook activity in JSONL sessions for v1.
- Preserve existing `HookDiagnostic` behavior for warning/block/fail failures; `hooks.show_in_tui` adds start/success/failure activity rows, not replacement diagnostics.
- Parent tool final status stays authoritative for target-tool success/failure. Ignored or warned hook child failures must not mark the parent tool activity failed. Blocking/failing hook policies may still surface failure only through existing parent tool or turn failure paths.

## Implementation Tasks

### 1. Add config schema for `hooks.show_in_tui`

- **What:** Extend `HookSettings` with a default-false boolean field named `show_in_tui`, serialized/deserialized under the existing `hooks` object.
- **References:** `src/config/hooks.rs`, `src/config/settings.rs`, `src/config/mod.rs`, `config/example.settings.json`.
- **Acceptance criteria:**
  - Missing `hooks.show_in_tui` deserializes as `false`.
  - `"show_in_tui": true` deserializes and remains available to `HookRuntime`.
  - `HookSettings::default()` remains inert: `enabled == false`, hook arrays empty, `show_in_tui == false`.
  - Settings update/preservation paths keep `hooks.show_in_tui` when non-default hook settings are present.
  - `hooks.show_in_tui: true` survives serialization/deserialization when `hooks.enabled: false`.
  - `show_in_tui` alone does not make hooks execute when `hooks.enabled` is `false` or no matching hooks exist.
- **Guardrails:**
  - Do not add a separate top-level TUI setting unless source conventions demand it during implementation review.
  - Do not confuse `hooks.enabled` with display visibility in names, docs, or validation errors.
  - Do not add credential-shaped fields to settings examples or fixtures.
- **Verification:**
  - Add/adjust config tests in `src/config/mod.rs` or `src/config/hooks.rs` for default false, explicit true, serialization/preservation with `enabled: false`, and existing hook validation.
  - Validate example JSON: `python3 -m json.tool config/example.settings.json >/dev/null`.

### 2. Define hook-identifiable sanitized activity metadata

- **What:** Add a small internal display model/helper for hook activity rows: phase, label, target tool, status, failure category when present, effective policy when present, and optional short detail. Represent hook lifecycle rows with `ActivityKind::Hook` or an equivalent typed hook marker in activity metadata so reducers/renderers can distinguish hooks from diagnostics and tools.
- **References:** `src/hooks.rs`, `src/output.rs`, `src/tui/activity.rs`, `src/tui/state/activity_state.rs`.
- **Acceptance criteria:**
  - Visible metadata includes hook-identifying kind/metadata, phase (`before_tool`/`after_tool`), hook label, target tool name, and status.
  - Failure metadata includes sanitized category and effective policy.
  - Metadata excludes hook command text, stdin payload JSON, stdout/stderr bodies, full tool arguments, full tool results, API keys, OAuth tokens, bearer headers, auth codes, and account ids.
  - Labels and detail strings pass through `redact_sensitive_text` or equivalent existing redaction.
  - Reducer code can identify hook children without parsing human-readable labels.
- **Guardrails:**
  - Do not use debug formatting of hook definitions, tool arguments, or tool results as a redaction boundary.
  - Do not display hook stdout/stderr, even on failures.
  - Do not change existing redacted/full payload behavior sent to hook processes.
- **Verification:**
  - Add unit tests around helper output showing secret-shaped labels/details are redacted and command/stdout/stderr/payload text is absent.
  - Add unit test proving hook activity metadata is typed/identifiable without depending on rendered text.

### 3. Emit hook lifecycle `ActivityEvent`s from hook execution

- **What:** Thread optional activity delivery context into `HookRuntime::run_before` and `HookRuntime::run_after`, then emit hook start and final events when `hooks.show_in_tui` is true, hooks are otherwise enabled/matched, and an activity sender is available.
- **References:** `src/hooks.rs`, `src/agent/tool_lifecycle.rs`, `src/output.rs`.
- **Acceptance criteria:**
  - For each matching hook, a running/start activity event emits before payload/preflight/command execution begins.
  - Successful hook commands emit a final success activity event.
  - Preflight, payload, runner, stdin, timeout, exit, and output-limit failures emit a final failed activity event with sanitized category and policy.
  - No lifecycle activity emits for non-matching hooks.
  - No lifecycle activity emits when `hooks.show_in_tui` is false.
  - No lifecycle activity emits when `hooks.enabled` is false, even if `hooks.show_in_tui` is true.
  - No lifecycle activity emits when there is no activity sender, so classic CLI/`--print` behavior stays quiet.
  - Before-hook block/fail paths finish the hook row as failed before returning the blocking/failing outcome.
- **Guardrails:**
  - Do not add async runtime, new dependency, unbounded channel, or second event bus.
  - Do not alter hook execution order, filter behavior, timeout behavior, failure policy, payload construction, or provider continuation.
  - Do not make hook visibility affect `HookRuntime::is_inert()` except through display decisions; execution remains controlled by `hooks.enabled` and configured hook arrays.
- **Verification:**
  - Add `src/hooks.rs` tests with collected activity events for `show_in_tui: false`, `enabled: false` plus `show_in_tui: true`, enabled successful `before_tool`, enabled successful `after_tool`, and enabled failure.
  - Add `src/hooks.rs` test proving a successful visible hook emits activity events only and does not produce `HookDiagnostic`.

### 4. Attach hook rows under related tool activity in Mission Control

- **What:** Use existing parent tool `ActivityId` from `ToolDispatchContext` to create child hook activity IDs, and render them in the activity tree/detail pane as hook rows.
- **References:** `src/agent/tool_lifecycle.rs`, `src/output.rs`, `src/tui/state/activity_state.rs`, `src/tui/activity.rs`, `src/tui/render_activity.rs`.
- **Acceptance criteria:**
  - Hook activity rows are children of the related tool when a parent activity ID is available.
  - If parent ID is unavailable, hook activity still appears as a local hook activity row without panicking.
  - Running, success, and failure status marks render consistently with existing activity tree conventions.
  - Activity detail text contains phase, hook label, target tool, status, and failure category/policy where applicable.
  - Reducer aggregation treats hook rows as child hook activity, not target-tool outcome. Ignored/warned hook child failures do not override a successful parent tool row.
  - Parent tool final status remains authoritative unless existing block/fail hook policy already causes parent tool or turn failure through current orchestration semantics.
- **Guardrails:**
  - Do not serialize TUI display state or hook success events into sessions.
  - Do not make hook rows provider-visible or include them in prompt replay.
  - Do not use generic diagnostic rows for hook lifecycle if that prevents reducer-safe parent/child status handling.
  - Avoid transcript spam; prefer activity tree/detail for v1 unless existing active-tool transcript updates naturally show concise child progress.
- **Verification:**
  - Add TUI reducer tests in `src/tui/state.rs` / `src/tui/state/activity_state.rs` proving child hook rows attach under a tool and render selected detail safely.
  - Add reducer coverage proving ignored/warned hook failures do not make a successful target tool row appear failed.
  - Add reducer/orchestration coverage proving existing block/fail outcomes still surface failure through their current tool/turn path.
  - Add delivery test only if a new event variant is introduced; otherwise existing `ActivityEvent::Started`/`Finished` critical-delivery tests cover final row delivery.

### 5. Add agent orchestration lifecycle ordering tests

- **What:** Test lifecycle ordering at the agent tool orchestration layer because dispatch order belongs to `src/agent/tool_lifecycle.rs`, not `src/hooks.rs` alone.
- **References:** `src/agent/tool_lifecycle.rs`, `src/agent/tests.rs`, `src/hooks.rs`.
- **Acceptance criteria:**
  - Before-hook running activity is emitted before target tool dispatch begins.
  - After-hook running activity is emitted after target tool completion and before final turn handling completes.
  - Before-hook block/fail policy prevents target tool dispatch when existing hook policy requires blocking.
  - Before-hook block/fail path records hook failure activity before returning the blocking/failing outcome.
  - Parent tool final status remains target-tool authoritative for ignored/warned hook failures.
- **Guardrails:**
  - Do not rely only on `src/hooks.rs` unit tests for dispatch ordering.
  - Do not alter existing before/after hook sequencing to make tests easier.
  - Do not make ignored/warned hook failures fail the parent tool row.
- **Verification:**
  - Add tests in `src/agent/tool_lifecycle.rs` or `src/agent/tests.rs` for before-hook start before dispatch, after-hook start after completion, and before-block target-not-dispatched.
  - Include an assertion that ignored/warned hook failure activity remains child-local while final parent status follows target-tool result.

### 6. Preserve provider/session isolation

- **What:** Confirm hook lifecycle display events remain local-only and do not change provider continuation, provider replay, or JSONL session persistence semantics.
- **References:** `src/agent/tool_lifecycle.rs`, `src/agent/tests.rs`, `src/sessions/mod.rs`, `src/context/mod.rs`.
- **Acceptance criteria:**
  - Successful hooks with `hooks.show_in_tui: true` do not create `hook_diagnostic` JSONL session events.
  - Successful hooks with `hooks.show_in_tui: true` emit activity only, not `hook_diagnostic` output/session records.
  - Existing warning/block/fail hook diagnostics remain local-only session events and remain excluded from provider replay.
  - Provider tool results remain actual tool results, except existing sanitized before-hook block behavior.
  - `after_tool` fail behavior remains unchanged: original tool result is recorded locally, then turn fails according to existing policy.
- **Guardrails:**
  - Do not add a session event kind for successful hook visibility in this implementation.
  - Do not send hook labels, command strings, stdout/stderr, payloads, or display events to providers.
  - Do not modify structured replay to include TUI activity rows.
- **Verification:**
  - Add/adjust agent tests in `src/agent/tests.rs` proving successful visible hooks do not alter provider tool result output.
  - Add/adjust session tests proving successful visible hooks do not persist `hook_diagnostic` JSONL.
  - Run existing session replay/provider continuation tests.

### 7. Update user documentation for TUI visibility and Python hook commands

- **What:** Document `hooks.show_in_tui`, its default-off behavior, what appears in Mission Control, and how hook command strings can invoke Python scripts.
- **References:** `docs/features/tool-call-hooks.md`, `docs/features/mission-control-tui.md`, `docs/features/configuration.md`, `README.md`, `config/example.settings.json`.
- **Acceptance criteria:**
  - Hook docs state configured hooks are shell command strings run by the host shell; shell scripts are not required.
  - Hook docs include Python examples such as `python3 scripts/magi-hooks/audit.py` and executable shebang form `./scripts/magi-hooks/audit.py`.
  - Docs explain command preflight still applies to the configured command string; complex logic belongs inside scripts.
  - Docs include `"show_in_tui": true` minimal setting example and clarify it does not enable hooks by itself.
  - Mission Control docs explain enabled hook rows show running/success/failure for before/after hooks in the activity view.
  - Configuration docs and `config/example.settings.json` list `hooks.show_in_tui` as non-secret and default off.
- **Guardrails:**
  - Do not imply hooks can bypass cwd/preflight/shell restrictions by using Python.
  - Do not document real credentials, account IDs, bearer tokens, auth codes, or secret-bearing payload examples.
  - Do not describe `mc` as an in-repo binary; use `magi-code`.
- **Verification:**
  - Re-read touched docs for consistency.
  - `python3 -m json.tool config/example.settings.json >/dev/null`.

### 8. Update governance status and cross-links during implementation

- **What:** Move PRD status through normal lifecycle when code work starts and completes; keep ADR-0025 accepted unless implementation changes the architectural decision; cross-link PRD-0043 and ADR-0025.
- **References:** `docs/prd/0043-tui-hook-visibility.md`, `docs/prd/README.md`, `docs/adr/0025-config-controlled-tui-hook-visibility.md`, `docs/adr/README.md`.
- **Acceptance criteria:**
  - PRD-0043 moves from `Draft` to `Active` when implementation begins.
  - PRD-0043 moves to `Completed` only after acceptance criteria, docs, and verification pass.
  - PRD README index status matches PRD body status.
  - ADR-0025 remains `Accepted` and needs no status change unless a new ADR supersedes it.
  - PRD-0043 links ADR-0025 as related architecture.
  - ADR-0025 links PRD-0043 as related product scope.
  - ADR README and PRD README index rows remain consistent with body status and document titles.
- **Guardrails:**
  - Do not mark PRD completed before tests and docs ship.
  - Do not change ADR status to encode implementation progress.
  - Do not hide PRD/ADR relationship only in the plan; cross-link the actual governance documents.
- **Verification:**
  - Re-read PRD/ADR files and index rows after doc edits.
  - Confirm links resolve to `docs/prd/0043-tui-hook-visibility.md` and `docs/adr/0025-config-controlled-tui-hook-visibility.md` from the edited files.

## Final Verification Commands

Run after implementation, in this order:

```sh
cargo fmt --check
cargo check
cargo test
cargo clippy -- -D warnings
python3 -m json.tool config/example.settings.json >/dev/null
```

Targeted tests to run during development:

```sh
cargo test config::tests::hook_settings
cargo test hooks::tests::
cargo test agent::tool_lifecycle
cargo test agent::tests::hook
cargo test tui::state::tests::
cargo test tui::event_delivery::tests::
```

## Required Regression Coverage Checklist

- `hooks.show_in_tui: true` persists and deserializes when `hooks.enabled: false`.
- No hook lifecycle activity events emit when `hooks.show_in_tui` is false.
- No hook lifecycle activity events emit when `hooks.enabled` is false.
- Successful visible hooks emit hook activity start/success events only; they do not emit or persist `hook_diagnostic` JSONL.
- Hook lifecycle events carry hook-identifiable kind/metadata.
- Ignored/warned hook child failures do not mark parent tool activity failed.
- Before-hook block/fail prevents target tool dispatch under existing policy.
- Before-hook activity starts before target dispatch; after-hook activity starts after target completion.
- PRD-0043 and ADR-0025 cross-link each other.

## Acceptance Mapping

| PRD-0043 acceptance area | Plan coverage |
| --- | --- |
| Documented non-secret default-off setting | Tasks 1, 7 |
| Disabled means no extra success noise | Tasks 1, 3, 6 |
| Before-hook running visibility before dispatch | Tasks 3, 4, 5 |
| After-hook running visibility after tool completion | Tasks 3, 4, 5 |
| Successful hooks visible with phase/label/tool | Tasks 2, 3, 4 |
| Failed hooks visible with category/policy | Tasks 2, 3, 4 |
| Local-only/provider isolation | Task 6 |
| Existing filters and lifecycle ordering respected | Tasks 3, 5, 6 |
| Non-TUI behavior unchanged | Tasks 3, 6 |
| Shell/Python documentation | Task 7 |
| Governance cross-linking | Task 8 |
| Tests/manual verification | Tasks 1, 3, 4, 5, 6, final commands |

## Risks and Open Questions

- **Observed:** `ToolStarted` is emitted before `before_tool` hooks run. Hook child rows should make hook latency visible instead of making target tool latency ambiguous.
- **Inferred:** `ActivityEvent` is the cleanest delivery path because it is already local/TUI-oriented and final lifecycle events are critical delivery.
- **Inferred:** `ActivityKind::Hook` is the safest reducer option because it avoids parsing labels and prevents hook child failures from being treated as parent tool failures.
- **Unknown:** Exact reducer implementation shape. Constraint is fixed: hook metadata must be typed/identifiable, and parent tool final status must remain authoritative for ignored/warned hook failures.
- **Unknown:** Whether future replay should show successful hook activity. ADR-0025 rejects persistence for v1; write a new ADR before adding durable hook audit logs.
