# ADR-0025: Config-Controlled TUI Hook Visibility

- **Status:** Superseded by ADR-0026
- **Date:** 2026-05-26
- **Decision Maker:** Magi Metal
- **Related:** [ADR-0007](0007-opt-in-ratatui-mission-control-tui.md); [ADR-0008](0008-settings-json-covers-non-secret-environment-configuration.md); [ADR-0021](0021-configurable-tool-call-bash-hooks.md); [PRD-0043](../prd/0043-tui-hook-visibility.md); [`src/config/hooks.rs`](../../src/config/hooks.rs); [`src/hooks/mod.rs`](../../src/hooks/mod.rs); [`src/output.rs`](../../src/output.rs); [`src/tui/`](../../src/tui/)
- **Supersedes:** None

## Context

`magi-code` already has configurable tool-call hooks and an opt-in Mission Control TUI. Hook execution is local automation around tool dispatch, while the TUI is display-only state fed by runtime output/activity events. Today hook visibility is biased toward warnings and failures; successful before/after hook activity can be invisible in Mission Control even when it is operationally useful.

Users need an opt-in way to see hook lifecycle activity in the TUI, including positive/successful hook runs, without making hook internals noisy by default and without changing provider-visible tool results. The change crosses the ADR threshold because it adds non-secret settings surface and changes the runtime-to-TUI event/display path for hook execution.

The decision must preserve existing boundaries from ADR-0007, ADR-0008, and ADR-0021: keep the runtime synchronous/blocking, keep TUI state display-only, keep hook output local, keep settings non-secret, and never send hook diagnostics or hook stdout/stderr to providers as tool output.

## Decision Drivers

- Make successful hook activity inspectable in Mission Control for users who configure it.
- Preserve quiet default behavior for users who do not want hook rows in the TUI.
- Keep hook visibility separate from hook execution; enabling visibility must not enable hooks or change hook failure policy.
- Reuse existing typed settings, hook runtime, output/activity events, bounded TUI channel, and reducer/display architecture.
- Avoid async runtime changes, new dependencies, or a separate hook UI subsystem.
- Keep hook payloads, stdout/stderr, command text, secrets, account ids, bearer headers, auth codes, and full tool results out of display metadata unless already safely summarized/redacted.
- Keep provider continuation messages and JSONL session semantics unchanged except for any already-approved redacted local diagnostics.

## Options Considered

### Option A: Add a config-controlled TUI hook lifecycle event path

- Pros: Gives users explicit visibility when wanted; preserves default quiet behavior; fits existing settings and Mission Control event/reducer model; can show started/success/failure rows with safe metadata; requires no new runtime model.
- Cons: Adds another setting and event mapping that must be tested for default-off behavior, redaction, and final-event delivery.

### Option B: Always show hook lifecycle activity in the TUI

- Pros: No setting to explain; hook execution is always observable in Mission Control.
- Cons: Makes successful hook runs noisy by default; changes TUI behavior for all hook users; exposes more local automation metadata than necessary; weakens the quiet/default-safe posture from ADR-0021.

### Option C: Continue showing only hook warnings/failures

- Pros: Lowest implementation cost; keeps the UI quiet.
- Cons: Successful hook automation remains invisible; users cannot distinguish "hooks did not run" from "hooks ran successfully" in the TUI; poor diagnostics for positive automation workflows.

### Option D: Persist hook lifecycle events into sessions for later replay

- Pros: Hook activity could be audited after the run.
- Cons: Expands session semantics and retention risk; conflicts with the TUI display-only boundary; not required for live visibility; increases redaction and compatibility burden.

## Decision

Chosen: **Add a config-controlled TUI hook lifecycle event path**.

Add a durable non-secret setting that controls whether Mission Control displays hook lifecycle activity. The setting should default to disabled. The exact field name may be finalized during implementation, but it should read like `hooks.show_in_tui`, `hooks.visible_in_tui`, or `tui.show_hooks`, and it must be documented as a display-only option. It must not be confused with `hooks.enabled`: hook execution stays controlled by hook configuration, while TUI visibility only controls whether already-running hook lifecycle activity is rendered.

When enabled, the hook runtime should publish safe display events through the existing synchronous output/activity path used by the TUI. Mission Control should show hook start and final status, including successful before/after hooks, ignored/warned failures, blocking failures, and fail-policy outcomes where observable. Hook rows should attach under the related tool activity when a parent activity/call id is available; otherwise they may appear as local diagnostic/activity rows for the active turn.

The visible metadata should be intentionally small: hook phase (`before_tool` or `after_tool`), hook label, target tool name, status, elapsed time if already available or cheaply measured, and sanitized failure summary when applicable. Do not display full hook payloads, hook stdin JSON, hook stdout/stderr bodies, full tool arguments/results, command text, or credential-like values. Any displayed text must pass the same redaction posture used by existing hook diagnostics and output rendering.

The implementation must reuse the current blocking runtime, hook runtime, output/activity events, bounded TUI event delivery, and reducer/rendering architecture. It must not introduce an async runtime, new external dependency, separate persistence model, or provider-visible hook message path.

Default behavior remains quiet: if the setting is absent or false, successful hook activity should not appear in the TUI. Existing warning/failure diagnostics may continue to appear according to current local diagnostic behavior and hook failure policy.

## Consequences

- **Positive:** Users who opt in can confirm hooks are running successfully instead of only seeing failures.
- **Positive:** Mission Control can show local automation as part of the live tool lifecycle without changing provider-visible tool output.
- **Positive:** The display path stays aligned with existing synchronous event architecture and TUI reducer tests.
- **Positive:** Default TUI noise and metadata exposure stay low.
- **Negative:** Implementers must add and document a new settings field plus tests for default-off, enabled, redaction, and event ordering behavior.
- **Negative:** Hook activity creates additional TUI rows, so rendering and activity-tree tests must prove it does not obscure primary tool/subagent status.
- **Follow-on constraints:** TUI hook visibility must remain display-only. It must not enable hooks, mutate hook policy, alter tool results, change provider continuation, or serialize TUI display state into JSONL sessions.
- **Follow-on constraints:** If future work needs persistent hook audit logs or hook result mutation, write a separate ADR; this decision is only for opt-in live TUI visibility.

## Implementation Impact

- **Config/settings:** Add an optional boolean or small typed field under the existing non-secret settings model. Default must deserialize to false/quiet. Preserve unknown top-level settings and keep credentials out of examples and tests.
- **Hook runtime:** Emit hook lifecycle display events around configured before/after hook execution when the visibility setting is enabled. Include safe summaries only, and keep hook stdout/stderr out of provider-visible and TUI metadata except for redacted/truncated failure summaries already allowed by diagnostics.
- **Agent/output plumbing:** Pass the effective visibility setting into the hook/runtime output path without changing tool dispatch ordering. Reuse `OutputEvent`/`ActivityEvent` style delivery rather than adding a parallel channel.
- **TUI subsystem:** Reduce/render hook lifecycle rows as display-only Mission Control state. Attach to the related tool activity when possible, and ensure critical final events are not lossy.
- **Persistence/provider boundary:** Do not add hook lifecycle display events to provider request messages or durable TUI state. Session behavior remains unchanged unless current redacted local diagnostics already persist by established policy.
- **Documentation:** Update README settings documentation when implemented, explaining that hook execution and hook TUI visibility are separate opt-ins.

## Verification

- **Automated:** Config tests proving the new TUI hook visibility setting defaults off, deserializes when enabled, preserves existing settings behavior, and never accepts/stores credential material.
- **Automated:** Hook/runtime tests proving successful before/after hooks emit visible lifecycle events only when the setting is enabled, while disabled/default settings keep successful hook activity quiet.
- **Automated:** Redaction tests proving visible hook metadata omits command text, stdin payload JSON, stdout/stderr bodies, full tool arguments/results, API keys, OAuth tokens, bearer headers, auth codes, and account ids.
- **Automated:** TUI reducer/event-delivery tests proving hook start/success/failure states attach under the right tool activity where possible and final status events are treated as non-lossy.
- **Automated:** Provider/session tests proving hook visibility events do not enter provider continuation messages and do not serialize TUI display state into JSONL sessions.
- **Manual:** In an isolated `MC_HOME`, configure harmless before/after hooks and enable TUI hook visibility; run `magi-code --tui`; confirm before/after hook rows show running and success states under the target tool. Disable the setting and confirm successful hook rows disappear while configured warning/failure behavior remains intact.

## Notes

This decision extends visibility only. It does not define hook result mutation, hook audit persistence, new hook failure policies, or a plugin API. Keep it small. Hooks are already sharp; no need to weld on a chainsaw.

Recommended implementation language in user docs: "Show hook activity in Mission Control TUI". Avoid naming that implies hooks become enabled by the display setting.

## Status History

- 2026-05-26: Superseded by ADR-0026 because hook lifecycle activity is now durable local session metadata while remaining provider-isolated.
- 2026-05-26: Accepted
