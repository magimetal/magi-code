# PRD-0043: TUI Hook Visibility

- **Status:** Completed
- **Date:** 2026-05-26
- **Author:** Magi Metal
- **Related:** [PRD-0032](0032-configurable-tool-call-bash-hooks.md); [ADR-0021](../adr/0021-configurable-tool-call-bash-hooks.md); [ADR-0025](../adr/0025-config-controlled-tui-hook-visibility.md)
- **Supersedes:** N/A

## Problem Statement

Mission Control users can configure tool-call hooks, but positive hook activity is mostly invisible in the TUI. When a user asks whether hooks are working, the interface gives weak evidence unless a hook blocks or fails loudly. This makes configured local automation hard to trust and harder to debug.

Mission Control should offer opt-in visibility for hook execution so users can see hook start, success, and failure activity without adding noise for users who do not want hook status in the TUI.

## User Stories

- As a Mission Control user with hooks enabled, I want to opt into hook visibility so that I can confirm local automation is running.
- As a Mission Control user, I want successful hook runs to be visible so that I do not mistake quiet success for hooks not working.
- As a Mission Control user, I want hook failures to remain visible and clearly tied to the hook phase and target tool so that I can diagnose local automation problems.
- As a hook user, I want documentation to clarify whether hooks must be shell scripts or can call Python scripts so that I configure commands correctly.

## Scope

### In Scope

- Add a documented non-secret `settings.json` opt-in for Mission Control hook visibility, defaulting off.
- When the setting is enabled, show concise hook lifecycle activity in Mission Control for matching hook executions: start/running, success, and failure.
- Tie visible hook activity to existing hook metadata where available: phase (`before_tool`/`after_tool`), hook label, target tool name, and sanitized outcome category.
- Preserve existing local-only and redaction boundaries for hook diagnostics and payloads.
- Keep hook visibility display-only: no changes to hook ordering, payload content, command execution, failure-policy behavior, provider continuation, or session replay semantics except any intentional sanitized local-only UI/session events needed for TUI rendering.
- Update user documentation to explain hook command expectations, including shell command execution and Python script usage patterns.
- Add focused tests or manual TUI verification guidance proving enabled/disabled display behavior.

### Out of Scope

- Redesigning the hook runtime, hook configuration schema beyond the visibility setting, payload redaction model, or failure policies.
- Adding non-local hooks, webhooks, plugin APIs, long-running daemons, or a hook marketplace.
- Adding a graphical hook editor or slash-command configuration workflow.
- Sending successful hook diagnostics to the provider or changing provider-visible tool results.
- Persisting full hook payloads, hook stdout/stderr bodies, or secret-bearing data for display.
- Making hook success messages appear in classic shell or `--print` beyond existing output behavior unless implementation naturally reuses a shared safe display formatter without changing defaults.

## Acceptance Criteria

- [x] A documented non-secret setting (for example `hooks.tui_visibility.enabled` or equivalent) controls Mission Control hook visibility and defaults to disabled.
- [x] With hook visibility disabled, Mission Control shows no additional hook start/success noise beyond existing warning/failure behavior.
- [x] With hook visibility enabled and a matching `before_tool` hook configured, Mission Control shows a sanitized running/start indication before the target tool dispatches.
- [x] With hook visibility enabled and a matching `after_tool` hook configured, Mission Control shows a sanitized running/start indication after the target tool completes and before/while the after-hook runs.
- [x] With hook visibility enabled, successful hooks produce a visible positive/success state that identifies at least hook phase, hook label, and target tool without exposing payload, stdout, stderr, secrets, or full command bodies.
- [x] With hook visibility enabled, failed hooks produce a visible failure state that identifies phase, label, target tool, sanitized failure category, and effective policy without exposing payload, stdout, stderr, secrets, or full command bodies.
- [x] Visible hook activity in the TUI remains local-only and is not included in provider replay or provider-visible assistant context unless existing hook failure policy already produces a sanitized provider-visible blocked/failed tool result.
- [x] Hook visibility respects existing hook filters and lifecycle ordering: non-matching hooks are not displayed as running, before-hook block prevents target tool execution, and after hooks are not shown for a blocked target unless they actually run.
- [x] Hook visibility does not alter hook execution behavior when Mission Control is not active.
- [x] README or feature docs answer the shell/Python question: configured hooks are shell command strings run by the host shell, shell scripts are not strictly required, and Python can be used through a simple preflight-safe command such as an executable script with a shebang or `python3 scripts/magi-hooks/hook.py`.
- [x] Documentation includes at least one minimal enabled setting example and one Python hook example or note.
- [x] Automated tests cover setting parsing/defaults and TUI/state rendering behavior for disabled, running, success, and failure hook visibility, or a documented manual real-TTY checklist covers any behavior that cannot be reliably asserted in unit tests.

## Technical Surface

- **Hook runtime (`src/hooks/mod.rs`, hook execution seam):** Emit or return sanitized lifecycle status for start, success, and failure without changing hook execution order, payload construction, or policies.
- **Configuration (`src/config/mod.rs`, `config/example.settings.json`, docs):** Add the non-secret opt-in setting and preserve default-off behavior.
- **Mission Control state/rendering (`src/tui/`, `src/tool_display.rs` as applicable):** Display hook activity in the activity tree/transcript/detail area using existing status patterns for running/success/failure.
- **Sessions/local diagnostics (`src/sessions/`, `src/persistence.rs` if touched):** Keep successful hook visibility local-only and sanitized; do not replay hook activity to providers.
- **Documentation (`README.md`, `docs/features/tool-call-hooks.md`, `docs/features/mission-control-tui.md`, `docs/features/configuration.md`):** Document setting, behavior, disabled default, redaction boundaries, and shell/Python command expectations.
- **Related ADRs:** [ADR-0025](../adr/0025-config-controlled-tui-hook-visibility.md) governs config-controlled TUI hook lifecycle visibility; [ADR-0021](../adr/0021-configurable-tool-call-bash-hooks.md) governs existing hook runtime boundaries.

## UX Notes

- Default remains quiet. Users must opt in before successful hook activity appears in Mission Control.
- Enabled display should be concise: one-line activity labels such as `before hook audit-before on bash: running` and `after hook audit-after on write: success` are enough for v1.
- Positive/success hook states matter. They are the proof that hooks ran, not decoration.
- Failure display should preserve current safety posture: category and policy are useful; stdout, stderr, payload, and full command text are not.
- Hook activity should visually nest near or otherwise associate with the target tool call so users can understand lifecycle order.

## Resolved Questions

- Setting name is `hooks.show_in_tui`.
- Hook success events appear in Mission Control activity tree/detail, not as additional classic transcript or `--print` noise.
- Successful hook visibility remains ephemeral TUI activity for v1 and is not persisted as `hook_diagnostic` JSONL.
- Hook labels use phase/label/target-tool metadata fields so reducers do not parse human-readable text.

## Revision History

- 2026-05-26: Completed after implementation, docs, and automated verification for `hooks.show_in_tui` TUI activity rows plus shell/Python hook command docs.
- 2026-05-26: Moved to Active for approved implementation; linked ADR-0025.
- 2026-05-26: Draft created.
