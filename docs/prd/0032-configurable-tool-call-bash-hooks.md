# PRD-0032: Configurable Tool-Call Bash Hooks

- **Status:** Completed
- **Date:** 2026-05-21
- **Author:** Magi Metal
- **Related:** [ADR-0021](../adr/0021-configurable-tool-call-bash-hooks.md)
- **Supersedes:** N/A

## Problem Statement

Developers using `magi-code` often need local automation around tool execution: audit logging, environment setup, policy checks, notifications, command allow/deny gates, or integration with local project tooling. Today, users can ask the assistant to run tools, but there is no configurable host-side lifecycle hook that reliably runs before or after each built-in tool call.

`magi-code` should support user-configured bash hooks around tool calls while preserving the existing safety posture. Hook payloads must be safe and redacted by default, easy to opt into full payloads when the user accepts the risk, and resilient by default: hook failures warn and are ignored unless the user explicitly configures them to block/fail the tool call or turn.

## User Stories

- As a developer, I want a before-tool hook to receive the tool name and request metadata so that I can log or validate tool usage before it runs.
- As a developer, I want an after-tool hook to receive the tool name, request, and result so that I can audit outcomes, trigger notifications, or collect local telemetry.
- As a security-conscious user, I want hook payloads to be redacted by default so that secrets, auth material, and sensitive command/file contents are not casually exposed to hook commands.
- As a power user, I want a clear opt-in for full request/result payloads so that trusted local hooks can perform deeper validation or logging.
- As a user with advisory hooks, I want hook failures to warn and continue by default so that optional automation does not break normal agent work.
- As a user enforcing local policy, I want selected hook failures to block execution or fail the turn so that policy checks can be mandatory when configured.

## Scope

### In Scope

- Add configurable before and after hooks for built-in tool calls.
- Run hook commands through the existing bash/process safety model where practical, including bounded execution time, bounded captured output, and cwd/root containment consistent with `bash` tool expectations.
- Expose hook configuration through `~/.mc/settings.json` or the existing settings-loading path; preserve unknown settings fields when updating settings elsewhere.
- Provide a structured hook payload containing at least hook phase, tool name, call/request identifier when available, cwd context, and redacted request/result data appropriate to the phase.
- Redact hook payloads by default, including credentials, bearer/API keys, OAuth tokens, auth codes, account IDs, and secret-like values.
- Provide an explicit, documented opt-in to full request/result payloads for trusted local hooks.
- Default hook failure policy to warn and continue/ignore.
- Provide configurable blocking/failing behavior for hook failures, including before-hook failure preventing the tool call and after-hook failure causing a visible failed turn/tool outcome when configured.
- Surface hook warnings/failures in user-visible output without leaking raw secrets or full payloads unless full-payload mode is explicitly enabled.
- Apply hooks consistently across classic shell, `--print`, and Mission Control TUI tool execution paths by placing the hook seam at shared tool-call execution logic.
- Add documentation and tests for configuration, redaction defaults, opt-in full payload behavior, failure policy behavior, and non-regression of existing tool execution.

### Out of Scope

- Implementing non-bash hook runners, remote webhooks, plugin APIs, or long-running hook daemons.
- Adding per-provider hooks around raw provider requests/responses.
- Adding prompt/assistant-message lifecycle hooks unrelated to tool calls.
- Adding a graphical hook configuration UI or slash-command editor for hooks.
- Changing built-in tool schemas, provider-facing tool-call payloads, or tool result semantics beyond representing hook-blocked/failure outcomes when explicitly configured.
- Guaranteeing that redaction can make arbitrary full command output safe against every domain-specific secret format; default redaction must cover known credential classes and secret-like values, but users remain responsible for what tools and hooks produce.
- Persisting full hook payloads to JSONL sessions by default.

## Acceptance Criteria

- [x] Users can configure zero or more before-tool and after-tool bash hooks from `~/.mc/settings.json` using documented fields.
- [x] With no hook configuration, tool execution behavior, provider continuation behavior, session persistence, and user-visible output remain unchanged.
- [x] Before hooks run before the target tool is dispatched and receive a structured payload that includes the phase and tool name plus redacted request data by default.
- [x] After hooks run after the target tool completes or errors and receive a structured payload that includes the phase and tool name plus redacted request and result/error data by default.
- [x] Hook payloads are redacted by default and automated tests prove API keys, bearer tokens, OAuth tokens, auth codes, account IDs, and secret-like values are not exposed in default hook payloads or diagnostics.
- [x] Users can explicitly opt into full request/result payloads for a hook or hook group, and tests prove full payload mode includes otherwise-redacted request/result content only when configured.
- [x] Hook failures default to warn-and-continue: non-zero exits, timeouts, or hook runner errors produce a sanitized warning and do not prevent the tool call or continuation.
- [x] Configured blocking before-hook failures prevent the target tool from running and return a clear, sanitized tool/turn failure to the assistant and user.
- [x] Configured failing after-hook failures surface a clear, sanitized failure after the tool completes without hiding the original tool result from internal handling unless the chosen policy requires failing the turn.
- [x] Hook stdout/stderr capture is bounded and sanitized before display, session persistence, or provider-visible diagnostics.
- [x] Hook commands run with documented cwd/environment behavior and do not widen existing cwd/root or absolute-path safety settings.
- [x] Hook timeouts are bounded and configurable within safe limits; timeout behavior follows the configured failure policy.
- [x] Hooks apply uniformly to all built-in tools dispatched through the shared tool-call seam, including `bash`, `read`, `write`, `edit`, `ffgrep`, `skill`, and `parallel_subagents`, unless a documented per-tool exclusion is configured.
- [x] Recursive hook execution is prevented: hook runner internals must not trigger hook callbacks for the hook command itself.
- [x] Mission Control TUI and classic/print surfaces show concise hook warning/failure status without raw full payload disclosure in default mode.
- [x] README documents the hook configuration schema, payload redaction defaults, full-payload opt-in risk, failure policies, examples, and safety limits.
- [x] Focused tests cover configuration parsing, hook ordering, default warn/ignore behavior, blocking/failing policies, redaction, full payload opt-in, timeout handling, recursive-hook prevention, and existing no-hook behavior.

## Technical Surface

- **Agent tool-call seam (`src/agent/mod.rs`):** `execute_tool_call` is the likely shared boundary for invoking before/after hook runtime around built-in tool dispatch while preserving provider continuation ordering.
- **Tool runtime (`src/tools/mod.rs`, `src/tools/bash.rs`, `src/tools/process.rs`):** Hook command execution should reuse or mirror existing bounded bash/process behavior without registering hooks as provider-callable tools.
- **Configuration (`src/config/mod.rs`):** Add typed settings for hook definitions, payload mode, failure policy, timeout, and optional per-tool filters while preserving unknown settings fields.
- **Output/redaction (`src/output.rs`, `src/tool_display.rs`):** Reuse or extend existing redaction/display paths so hook diagnostics and payload previews are safe by default.
- **Sessions (`src/sessions/*`):** Persist only intentional sanitized hook status/diagnostics by default; do not persist full hook payloads unless an explicit design decision says otherwise.
- **CLI/TUI surfaces (`src/cli/*`, `src/tui/*`):** Ensure hook warnings/failures are visible and consistent across classic shell, `--print`, and Mission Control without adding UI-specific hook semantics.
- **Documentation (`README.md`, config examples if applicable):** Document settings schema, examples, defaults, and risk warnings.
- **Related ADRs:** ADR-0021 (configurable tool-call bash hook runtime and safety boundary).

## UX Notes

- Default behavior should feel like a safety net, not a trap: hook problems warn clearly but do not derail normal work unless the user chose a blocking policy.
- Full payload opt-in must be explicit and visually/documentarily risky; examples should prefer redacted mode.
- Hook failure messages should identify phase, tool name, hook label/command identifier, exit/timeout category, and failure policy without dumping raw payloads.
- Blocking before-hook failures should make it obvious that the target tool did not run.
- After-hook failures should make it obvious whether the target tool ran successfully and whether only the hook failed.

## Implementation Summary

Implemented configurable tool-call bash hooks with typed settings, a dedicated `HookRuntime`, JSON stdin payloads, redacted-by-default payload construction, explicit full-payload opt-in, bounded process execution, sanitized local-only diagnostics, and configurable `ignore`, `warn`, `block`, and `fail` failure policies. Hooks execute around the shared built-in tool-call seam and do not recurse through the provider-callable `bash` tool. Hook stdout/stderr, payloads, and diagnostics remain out of provider continuation context except for the intended sanitized blocked/failure effect when a strict policy is configured.

## Acceptance Evidence

- Automated verification completed during implementation/fix cycles: `cargo fmt --check`, `cargo check`, `cargo test`, and `cargo clippy -- -D warnings`.
- Targeted hook and context tests passed for hook settings parsing, hook runtime behavior, payload redaction and full-payload opt-in, warn/ignore/block/fail policies, invalid `after_tool` + `block` rejection, provider-context isolation, timeout/stdin/output bounds, recursive-hook prevention, and no-hook behavior.
- Documentation verification completed during implementation: README hook documentation and `config/example.settings.json` were updated, and example settings JSON validation passed.
- Execution review passed after blocker fixes.

## Documented Gaps

- Manual isolated `MC_HOME` smoke verification was not run in the implementation harness. Automated tests and documentation validation covered the shipped acceptance criteria; live local smoke remains an optional follow-up check before a tagged release.

## Resolved Questions

- v1 supports global hook arrays plus per-hook include/exclude tool filters.
- Hook payloads are passed as structured JSON on stdin.
- User-facing failure policies are `ignore`, `warn`, `block`, and `fail`; `block` is valid only before the target tool runs.
- Full-payload mode affects hook stdin payloads only; diagnostics remain sanitized/local-only.
- Before-hook blocking ends the lifecycle for the target tool; after hooks do not run for a blocked target tool.

## Revision History

- 2026-05-21: Marked Completed after implementation, documentation, automated verification, and execution review; documented manual isolated `MC_HOME` smoke gap.
- 2026-05-21: Reverted status to Active while execution-review blockers are fixed and final acceptance is pending.
- 2026-05-21: Completed implementation with typed settings, dedicated hook runtime, redacted/full payload modes, failure policies, local diagnostics, tests, and docs.
- 2026-05-21: Marked Active before implementation begins; linked ADR-0021.
- 2026-05-21: Draft created.
