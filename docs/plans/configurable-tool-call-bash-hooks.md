# Configurable Tool-Call Bash Hooks Implementation Plan

## Objective

Implement configurable before/after bash hooks around built-in tool calls, grounded in PRD-0032 and ADR-0021: safe redacted hook payloads by default, explicit full-payload opt-in, warn/ignore failures by default, strict block/fail modes when configured, no provider-visible hook output, no recursive tool execution, and bounded process execution.

## Evidence Snapshot

- **Observed:** PRD source: `docs/prd/0032-configurable-tool-call-bash-hooks.md`.
- **Observed:** ADR source: `docs/adr/0021-configurable-tool-call-bash-hooks.md`.
- **Observed:** Shared tool-call seam is `src/agent.rs::execute_tool_call`, currently dispatching `ToolRuntime::dispatch_with_context`, recording `tool_result`, and building `ProviderToolResult` from the actual `ToolResult`.
- **Observed:** Tool runtime is created with settings in `src/agent_runner.rs` via `crate::config::read_settings(&config.paths)?.tools` and `ToolRuntime::new_with_settings(...)`; hook implementation must change this setup to read and thread the full `Settings`, not only `.tools`.
- **Observed:** Tool settings are typed in `src/tools/mod.rs::ToolSettings`; `src/config/mod.rs::Settings` currently includes `tools`, `custom_providers`, `selected_primary_agent`, and `disabled_skills`.
- **Observed:** Settings update helpers preserve unknown top-level fields for selected settings writes in `src/config/mod.rs::update_settings_preserving_unknown_top_level_fields`.
- **Observed:** Bash process execution uses bounded stdout/stderr, timeout, cwd preflight, and process-tree cleanup in `src/tools/bash.rs` and `src/tools/process.rs`.
- **Observed:** Existing display redaction helpers live in `src/output.rs` (`redact_sensitive_text`, `is_credential_like_key`) and display metadata avoids raw tool payloads.

## Target Design

Add an internal `HookRuntime` invoked by central agent tool orchestration, not by each individual tool and not through provider-callable `bash`. Hook commands receive JSON on stdin. Hook diagnostics remain local and sanitized. Hook process output never becomes `ProviderToolResult.output` and never appears in provider continuation messages.

Recommended v1 settings shape, subject to final naming during implementation:

```json
{
  "hooks": {
    "enabled": true,
    "payload": "redacted",
    "timeout_seconds": 5,
    "stdout_max_bytes": 8192,
    "stderr_max_bytes": 8192,
    "failure_policy": "warn",
    "before_tool": [
      { "label": "audit-before", "command": "./scripts/hook-before.sh" }
    ],
    "after_tool": [
      { "label": "audit-after", "command": "./scripts/hook-after.sh" }
    ]
  }
}
```

Keep schema extensible for per-hook overrides (`payload`, `failure_policy`, timeout/output bounds, optional include/exclude tool filters) while defaulting to inert behavior when `hooks` is absent or hook arrays are empty.

### Failure Policy Semantics

Use one typed enum for user-facing policy names and validate phase compatibility during config parsing. Defaults are safe and non-blocking.

| Policy | Valid phases | Target tool runs? | Provider-visible result/continuation | Local user diagnostic | Intended use |
| --- | --- | --- | --- | --- | --- |
| `ignore` | before, after | Yes; before failures are ignored and after failures do not change the already completed tool result. | Unchanged from no-hooks behavior; no hook stdout/stderr/diagnostics are sent to the provider. | No warning by default, except optional debug/activity metadata if existing local channels support it without transcript noise. | Best-effort automation where hook failure should be silent. |
| `warn` | before, after | Yes; before failures do not prevent dispatch and after failures do not change the already completed tool result. | Unchanged from no-hooks behavior; no hook stdout/stderr/diagnostics are sent to the provider. | Sanitized warning including phase, tool, hook label, category, and policy. This is the default. | Advisory hooks. |
| `block` | before only | No. The target tool is not dispatched. | Return a sanitized provider-visible tool failure for the target tool stating the call was blocked by local hook policy; never include hook stdout/stderr, command text, payload, or raw diagnostics. Provider may continue from that sanitized tool failure. | Sanitized blocking diagnostic that makes clear the target tool did not run. | Local policy gates that should let the assistant react to a blocked tool call. |
| `fail` | before, after | Before: no. After: yes, because the hook runs only after actual dispatch completes. | Before: fail the current agent turn with a sanitized local/tool failure as required by the existing turn protocol, without hook stdout/stderr or raw diagnostics. After: preserve the original tool result in local/session handling, then fail the current agent turn before provider continuation; do not synthesize hook output or diagnostics into `ProviderToolResult.output` or the next provider request. | Sanitized failure diagnostic. After failure must state that the target tool already ran. | Strict enforcement that should stop the turn. |

Reject ambiguous combinations at parse/validation time, especially `block` on `after_tool`. If implementation adds per-hook overrides, the same table applies after override resolution. Non-zero exit, timeout, spawn/runner error, invalid stdin write, and output-limit failure categories all follow the resolved policy. Output truncation alone may be a warning unless the implementation explicitly classifies it as a hook failure; document and test the chosen classification.

### Provider-Visibility Invariant

Hook stdout, stderr, command text, stdin payloads, redaction diagnostics, process errors, and full payload content are local-only. The only provider-visible effects allowed in v1 are:

1. no effect for `ignore`/`warn`;
2. a sanitized blocked target-tool result for `before_tool` + `block`;
3. a sanitized turn/tool failure required by existing protocol for `before_tool` + `fail`.

`after_tool` + `fail` must not leak hook diagnostics through provider continuation. The deterministic v1 behavior is to record/preserve the original actual tool result locally, emit a sanitized local hook failure, and stop the agent turn before any provider continuation caused by the after-hook failure.

## Implementation Tasks

### 1. Activate governance scope and confirm current architecture immediately before coding

- **What:** Move PRD-0032 from Draft to Active when implementation starts, ensure PRD/ADR cross-links are present, and re-check the current call/config/process surfaces before edits.
- **References:** `docs/prd/0032-configurable-tool-call-bash-hooks.md`, `docs/prd/README.md`, `docs/adr/0021-configurable-tool-call-bash-hooks.md`, `docs/adr/README.md`, `src/agent.rs`, `src/agent_runner.rs`, `src/config/mod.rs`, `src/tools/`.
- **Acceptance criteria:**
  - PRD body status and PRD README index row both read `Active` before implementation changes land.
  - PRD links ADR-0021 and ADR-0021 links PRD-0032 if not already present.
  - Implementation notes identify any drift from this plan before code is changed.
- **Guardrails:**
  - Do not mark PRD-0032 `Completed` until source, tests, docs, and acceptance criteria are shipped.
  - Do not change ADR-0021 status unless a new ADR supersedes it.
- **Verification:**
  - `rg -n "PRD-0032|Configurable Tool-Call Bash Hooks|ADR-0021|Status" docs/prd docs/adr`
  - Re-read both changed README index rows and document headers.

### 2. Add typed hook settings with inert safe defaults

- **What:** Add a `HookSettings` schema under `src/config/mod.rs::Settings`, with typed hook definitions and enums for phase, payload mode, and failure policy. Defaults: disabled/inert when absent, redacted payloads, non-blocking warning policy, bounded timeout/output.
- **References:** `src/config/mod.rs`, `src/tools/mod.rs`, `config/example.settings.json`.
- **Acceptance criteria:**
  - Missing `hooks` deserializes to a default that does not alter tool execution.
  - Omitted payload mode defaults to `redacted`; explicit `full` is required for full payloads.
  - Omitted failure policy defaults to `warn` or equivalent non-blocking behavior; explicit `ignore` parses and behaves as non-blocking no-warning.
  - Explicit `warn`, `ignore`, `block`, and `fail` values parse into typed enum variants.
  - Validation rejects ambiguous policy/phase combinations, including `block` for after hooks.
  - Timeout and stdout/stderr limits have safe defaults and validated maximums.
  - Unknown top-level settings remain preserved by settings update helpers; new `hooks` is included in preservation logic if any in-app writer mutates settings.
- **Guardrails:**
  - Do not store credentials in settings examples.
  - Do not use untyped `serde_json::Value` for policy enums at runtime except where preserving unknown fields requires raw JSON.
  - Do not change existing `tools.*.absolute_paths` semantics.
- **Verification:**
  - Add config unit tests in `src/config/mod.rs` for absent settings, explicit hook arrays, redacted/full payload parsing, warn/ignore/block/fail policy parsing, invalid `after_tool` + `block`, invalid timeout/output limits, and unknown-field preservation.
  - Targeted command: `cargo test config::tests::hook -- --nocapture` or the exact generated hook-settings test names.

### 3. Build hook payload construction and redaction as a dedicated module

- **What:** Create an internal hook module (recommended `src/hooks.rs` or `src/hooks/mod.rs`) that builds phase-specific payloads and redacts by structure, not by debug formatting. Include call metadata, tool name, call id/activity id when available, cwd, timestamp if needed, and redacted request/result summaries by default.
- **References:** `src/agent.rs`, `src/output.rs`, `src/tools/mod.rs`, `src/providers/*` for `ToolCall` / `ProviderToolResult` shapes.
- **Acceptance criteria:**
  - Before payload includes phase, hook label/config id, tool name, call id, cwd, and redacted request data.
  - After payload includes phase, tool name, call id, cwd, redacted request, and redacted result/error data.
  - Default redaction removes or summarizes command bodies, file contents, tool stdout/stderr, OAuth/API-key-like strings, bearer headers, auth codes, account ids, and credential-like keys.
  - Full payload mode includes original request/result content only for explicitly configured full mode.
- **Guardrails:**
  - Do not reuse `Debug` output as a redaction boundary.
  - Do not leak full tool outputs into default hook payloads just because a key name is unfamiliar.
  - Treat hook payloads as local-only; do not add them to provider messages.
- **Verification:**
  - Add deterministic unit tests with representative `ToolCall`/`ToolResult` payloads for `bash`, `read`, `write`, `edit`, `ffgrep`, `skill`, and `parallel_subagents`; tests must assert exact redaction markers or stable structural fields rather than broad substring absence only.
  - Add redaction tests proving default payloads and diagnostics omit API keys, bearer tokens, OAuth/access/refresh tokens, auth codes, account ids, command bodies, file content, stdout/stderr, and secret-like values.
  - Add full-payload opt-in tests proving otherwise-redacted fields appear only when configured.

### 4. Implement bounded hook process runner without recursive `ToolRuntime` dispatch

- **What:** Implement `HookRuntime` command execution with JSON stdin, bounded stdout/stderr, timeout, cwd handling, process-tree cleanup, and sanitized diagnostics. Prefer sharing lower-level process helpers from `src/tools/process.rs`; if bash shell invocation helpers need reuse, extract a lower-level non-tool process function without making hooks call `ToolRuntime::dispatch("bash", ...)`.
- **References:** `src/tools/bash.rs`, `src/tools/process.rs`, `src/tools/AGENTS.md`, new hook module.
- **Acceptance criteria:**
  - Hook commands execute with documented cwd behavior and do not widen cwd/root or absolute-path safety semantics.
  - Hook stdin receives valid JSON and can be large only within documented bounds.
  - Stdout/stderr capture is bounded; truncation is represented in local sanitized diagnostics.
  - Timeout terminates the hook process tree where supported and follows configured failure policy.
  - Hook runner never triggers before/after hooks for the hook command itself.
  - Hook failure categories are stable and typed enough for deterministic tests: non-zero exit, timeout, spawn/runner error, stdin/write error, and configured output-limit classification.
- **Guardrails:**
  - Do not register hooks as provider-callable tools.
  - Do not call `ToolRuntime::dispatch`, `dispatch_with_context`, or the public `bash` tool from hook execution.
  - Do not add unbounded process output, unbounded timeout, or shell execution bypassing existing preflight intent.
- **Verification:**
  - Add hook process tests for success, non-zero exit, timeout, stdout/stderr truncation, stdin JSON delivery, cwd behavior, and process-tree cleanup on supported platforms.
  - Use deterministic local scripts/commands created under temporary directories; do not depend on user shell aliases, network, credentials, or repository-global mutable state.
  - Targeted commands: exact hook module tests, plus existing `cargo test tools::tests::bash_timeout_terminates_process_tree` if extraction touches shell/process helpers.

### 5. Thread `HookRuntime` through shared agent/tool orchestration

- **What:** Instantiate hook runtime from the full settings in the shared run setup and invoke it around `src/agent.rs::execute_tool_call`. Preserve existing no-hook behavior and provider continuation ordering.
- **References:** `src/agent_runner.rs`, `src/agent.rs`, `src/output.rs`, `src/sessions/`, `src/tui/` call paths as needed.
- **Acceptance criteria:**
  - `src/agent_runner.rs` reads the full `Settings` once, passes `settings.tools` into `ToolRuntime`, and passes `settings.hooks` into `HookRuntime`; it must not keep using only `read_settings(...).tools` in the setup path.
  - With no hooks configured, tool execution behavior, provider continuation, session event order, and output are unchanged.
  - Before hooks run after the tool call is locally recorded/start events are emitted and before `ToolRuntime::dispatch_with_context`.
  - After hooks run after actual tool dispatch completes or errors.
  - `before_tool` + `warn`/`ignore` continues to target dispatch; `before_tool` + `block` prevents dispatch and returns only a sanitized provider-visible blocked result; `before_tool` + `fail` prevents dispatch and fails the current turn with sanitized diagnostics.
  - `after_tool` + `warn`/`ignore` preserves original dispatch result and continues normally; `after_tool` + `fail` preserves the original actual tool result locally, emits a sanitized local failure, and stops the agent turn before any provider continuation caused by that hook failure.
  - Hook stdout/stderr and diagnostics are not included in `ProviderToolResult.output`, continuation messages, or provider request metadata in any policy.
- **Guardrails:**
  - Do not alter provider-visible tool schemas.
  - Do not move hook behavior into individual tools.
  - Do not serialize TUI display state or raw hook payloads into sessions.
  - Do not allow after-hook failures to rewrite the original actual tool result.
- **Verification:**
  - Add deterministic orchestration tests in `src/agent.rs` proving before/after ordering, no-hook non-regression, warn-and-continue, ignore-and-continue, before block prevents a marker tool action, before fail stops the turn, after fail preserves original local result and stops before provider continuation, and provider request continuation does not contain hook output.
  - Existing relevant tests to keep green: session event ordering, sink-error ordering, duplicate tool-call suppression, and subagent dispatch tests.

### 6. Add local diagnostics and sanitized output/session metadata

- **What:** Surface concise hook warning/failure status consistently across classic, `--print`, and Mission Control paths using local output/activity/session diagnostics, while keeping raw hook output and full payloads out of provider-visible results.
- **References:** `src/output.rs`, `src/tool_display.rs`, `src/tui/`, `src/sessions/`, `src/agent.rs`.
- **Acceptance criteria:**
  - Non-blocking `warn` hook failures produce a visible sanitized warning identifying phase, tool, hook label, category (exit/timeout/runner/stdin/output-limit if classified as failure), and policy.
  - Non-blocking `ignore` hook failures produce no transcript warning by default but may emit sanitized debug/activity metadata if an existing local-only channel exists.
  - Blocking/failing policies produce a clear sanitized failure and make it obvious whether the target tool ran.
  - Default diagnostics do not disclose raw hook stdout/stderr, command payloads, file contents, tokens, account ids, auth codes, or full hook payloads.
  - Session persistence includes at most sanitized hook diagnostic metadata by default.
  - TUI receives enough activity metadata to display hook status without a separate UI-specific hook semantic layer.
- **Guardrails:**
  - Do not add hook stdout/stderr to `ProviderToolResult.output`.
  - Do not persist full hook payloads by default, even in full-payload hook execution mode.
  - Do not make diagnostics so noisy that every successful hook floods transcript output; success can be activity metadata unless README documents otherwise.
- **Verification:**
  - Add output/session tests proving warnings are sanitized and provider-visible outputs are clean.
  - Add tests proving `ignore` does not emit user-facing warning text while still preserving provider-visible behavior.
  - Add or update TUI/state tests only if new output/activity events require reducer coverage.

### 7. Document configuration, payloads, safety limits, and examples

- **What:** Update user-facing docs and examples for hook configuration and risks.
- **References:** `README.md`, `config/example.settings.json`, `docs/prd/0032-configurable-tool-call-bash-hooks.md` if technical surface needs final links.
- **Acceptance criteria:**
  - README documents the `hooks` schema, phases, command execution model, JSON-on-stdin payload, defaults, timeout/output bounds, failure policies (`ignore`, `warn`, `block`, `fail`), phase compatibility, per-hook/global full payload opt-in, and safety warning.
  - Examples prefer redacted warn-and-continue mode and use fake placeholders only.
  - Documentation states hook output is local-only and not sent to providers.
  - Documentation states hooks do not recurse and cannot mutate tool arguments/results.
  - Documentation states `after_tool` + `fail` preserves the original local tool result, fails the turn before provider continuation, and never sends hook diagnostics to the provider.
  - `config/example.settings.json` remains valid JSON and contains no secrets.
- **Guardrails:**
  - Do not document an in-repo `mc` binary; the shipped binary is `magi-code`.
  - Do not include real API keys, OAuth tokens, account ids, auth codes, or bearer values.
- **Verification:**
  - `python3 -m json.tool config/example.settings.json >/dev/null`
  - Manual README inspection against PRD-0032 acceptance criteria and the policy table in this plan.

### 8. Complete governance lifecycle after verified implementation

- **What:** After implementation and verification pass, update PRD-0032 status to Completed and ensure indexes/cross-links agree.
- **References:** `docs/prd/0032-configurable-tool-call-bash-hooks.md`, `docs/prd/README.md`, `docs/adr/0021-configurable-tool-call-bash-hooks.md`, `docs/adr/README.md`.
- **Acceptance criteria:**
  - PRD-0032 `Status` moves to `Completed` only after all acceptance criteria are met or explicitly documented as deferred.
  - PRD README row matches PRD body.
  - ADR remains Accepted and linked unless superseded by a new decision.
- **Guardrails:**
  - Do not mark complete if provider-visible hook-output isolation, redaction defaults, or strict failure behavior are untested.
- **Verification:**
  - Re-read changed governance docs and index rows.
  - `rg -n "0032|0021|Configurable Tool-Call Bash Hooks|Status" docs/prd docs/adr`

## Final Verification Commands

Run after implementation, in this order:

```sh
cargo fmt --check
cargo check
cargo test
cargo clippy -- -D warnings
python3 -m json.tool config/example.settings.json >/dev/null
```

Recommended targeted checks before the full suite:

```sh
cargo test config::tests::hook
cargo test hooks
cargo test agent::tests::hook
cargo test tools::tests::bash_timeout_terminates_process_tree
```

Manual isolated smoke verification after automated checks:

1. Create a temporary `MC_HOME` outside the real user config, with fake settings only.
2. Configure one harmless redacted `before_tool` hook and one harmless redacted `after_tool` hook that write deterministic marker files under the temporary directory.
3. Run `magi-code` against a read-only prompt/tool path using that isolated `MC_HOME`.
4. Confirm marker files show expected before/after ordering, local diagnostics are sanitized, provider-visible tool output is unchanged, and no real credentials or account data appear in the temp files.
5. Change the before hook to `block` and confirm the target tool marker is absent and the provider-visible failure is sanitized.
6. Change the after hook to `fail` and confirm the target tool marker/result exists locally, the turn fails before provider continuation, and hook stdout/stderr are absent from provider-visible artifacts.

Adjust exact test filters to the final module/test names.

## PRD/ADR Acceptance Mapping

| PRD/ADR requirement | Planned coverage |
| --- | --- |
| Configurable before/after hooks | Tasks 2, 5, 7 |
| Redacted default payloads | Tasks 2, 3, 6, 7 |
| Explicit full-payload opt-in | Tasks 2, 3, 7 |
| Warn/ignore default failure behavior | Tasks 2, 4, 5, 6 |
| Strict block/fail policies | Tasks 2, 5, 6 |
| No provider-visible hook output | Target design invariant; Tasks 5, 6 tests |
| No recursion through bash tool | Task 4 |
| Bounded timeout/output/process cleanup | Tasks 2, 4 |
| Uniform shared seam across CLI/print/TUI | Tasks 5, 6 |
| Full settings threading through `agent_runner` | Task 5 |
| Deterministic automated tests | Tasks 2, 3, 4, 5, 6 |
| Manual isolated `MC_HOME` smoke check | Final verification |
| README/config examples | Task 7 |
| PRD/ADR lifecycle and cross-links | Tasks 1, 8 |

## Risks and Open Questions

- **Observed:** `src/agent.rs::execute_tool_call` currently returns `(ProviderToolResult, ToolResult)` without an output sink. Adding local diagnostics may require either extending the execution context or emitting hook diagnostics before/after the call site.
- **Inferred:** A new internal `HookRuntime` passed alongside `ToolRuntime` is safer than embedding hooks into `ToolRuntime`, because hooks are not provider-callable tools.
- **Inferred:** Per-tool include/exclude filters are useful but should remain optional v1 fields; global before/after arrays satisfy the core PRD if filters threaten scope.
- **Inferred:** Stopping provider continuation for `after_tool` + `fail` is stricter and safer than trying to encode hook diagnostics into a provider-visible tool result; it preserves the local-only hook boundary.
- **Unknown:** Exact session event shape for hook diagnostics. Keep it sanitized and minimal; do not make it a durable public payload unless tests/docs commit to it.
- **Unknown:** Whether output truncation should be treated as a hook failure category under strict policies or only as sanitized local metadata. Pick one behavior during implementation, document it, and cover it with deterministic tests.
