<!--THIS IS A GENERATED FILE - DO NOT MODIFY DIRECTLY, FOR MANUAL ADJUSTMENTS UPDATE `../../AGENTS_CUSTOM.MD`-->
# src/hooks KNOWLEDGE BASE

## OVERVIEW
Hook runtime for configured shell commands at tool, assistant, and reasoning lifecycle phases. Owns bounded execution, JSON payloads, context injection, records, diagnostics, and optional TUI activity.

## WHERE TO LOOK
| Need | File | Notes |
|------|------|-------|
| Boundary | `mod.rs` | Runtime, phases, outcomes, actions, records. |
| Execution | `runtime.rs` | Spawn, bounded pipes, timeout/cancel, policy, injection. |
| Payload | `payload.rs` | Versioned envelope, affected paths, redaction, payload refs. |
| Records | `records.rs` | Lifecycle/context-injection records and diagnostics. |
| Activity/tests | `activity.rs`, `tests.rs` | TUI bridge and safety/phase coverage. |

## CONVENTIONS
- Phases are `before_tool`, `after_tool`, `after_assistant`, and `after_reasoning`. Tool filters apply only to tool phases; context injection is after-phase only.
- Failure policies are `ignore`, `warn`, `block`, and `fail`; `block` is before-tool only. Post-target diagnostics set `target_ran=true`.
- Parse hook stdout as `{"context_items":[{"role":"user","content":"..."}]}`; accept only `user` items and enforce byte caps.
- Run commands through shell preflight and bounded pipe readers. Canonicalize cwd, check cancellation before/during execution, and preserve process cleanup warnings.
- Full payloads remain bounded; redacted mode masks credential keys. Oversized payloads spill to a 0600 payload-ref under the canonical session root or are omitted when still over limits.
- Affected paths are capped at 16 entries/1024 chars, obey tool path policy, and reject write symlinks. Lifecycle/context records are redacted before JSONL persistence.
- Emit activity only when configured; hook failures and cleanup issues remain diagnostics, not secret-bearing raw output.

## ANTI-PATTERNS
- Do not bypass `preflight_bash_cwd_scope`, path containment, payload caps, role validation, or redaction.
- Do not inject raw stdout into provider context, allow post-phase `block`, or write payload refs outside the session root.
- Do not ignore cancellation or leak command text, credential-like keys, tool output, or hook stderr in records/errors.
- Keep lifecycle record fields bounded and redacted before persistence or activity emission.
- Preserve the distinction between provider context injection and local hook diagnostics.
