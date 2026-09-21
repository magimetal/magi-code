# PRD-0077: Mission Control Interactive Startup and Queued Prompts

- **Status:** Completed
- **Date:** 2026-08-23
- **Author:** Magi Metal
- **Related:** [PRD-0004](0004-opt-in-mission-control-tui.md), [PRD-0031](0031-alt-c-running-prompt-cancellation.md), [PRD-0062](0062-real-time-message-steering-mission-control-tui.md), [PRD-0064](0064-mission-control-immediate-render-speed.md), [PRD-0066](0066-mcp-stdio-tools-client-support.md), [PRD-0067](0067-mcp-streamable-http-client-support.md), [PRD-0068](0068-mcp-oauth-http-client-support.md), [ADR-0007](../adr/0007-opt-in-ratatui-mission-control-tui.md)
- **Supersedes:** N/A

## Problem Statement

Mission Control startup work must not make the terminal feel frozen or create a race between editing and execution. Users need an interactive first frame while execution policy, profiles, and MCP tools become ready. They also need one deterministic place for a prompt entered during that window, with no duplicate submission, draft loss, or execution before the runtime is ready.

This PRD adds startup readiness and one-item startup prompt queue semantics to the existing Mission Control interface. It is distinct from [PRD-0062](0062-real-time-message-steering-mission-control-tui.md), which covers steering an already-running turn.
The first-frame and edit-to-draw contract begins only when CLI setup has entered Mission Control's interactive runtime and the TUI is taking over the terminal; CLI settings/configuration, instructions, skills, and session setup/discovery before that boundary remain outside this first-frame contract. Automatic session pruning is scheduled before TUI entry on an unjoined background thread, may overlap interactive startup, and is not readiness-critical.

## User Stories

- As a Mission Control user, I want the first frame and prompt editor immediately so I can begin typing while startup finishes.
- As a user who submits a prompt during startup, I want it queued once and run after readiness without losing the draft I continue writing.
- As a user with a slow or broken optional display source, I want startup to continue with a warning instead of waiting on decoration.
- As a user with a broken execution-critical configuration or MCP server, I want the terminal restored and no queued prompt sent.
- As a maintainer, I want a measurable edit-to-draw responsiveness contract and a clear readiness fence that prevents duplicate or early execution.

## Scope

### In Scope

- Once CLI setup has entered Mission Control's interactive runtime and the TUI owns the terminal, draw the first frame before the Mission Control readiness loader completes. The frame is interactive and prompt-focused; earlier CLI settings/configuration, instruction/skill discovery, and session setup/discovery remain outside this first-frame contract. Automatic session pruning is scheduled before TUI entry on an unjoined background thread; it may overlap interactive startup but is not readiness-critical.
- The accepted latency gate is a strict controlled `TestBackend` `<50 ms>` from process-side edit receipt through bounded post-drain/state projection to completed Ratatui draw. The `<16 ms>` edit-to-draw target remains unverified on a physical terminal and is non-gating; no physical TTY test has been performed.
- Define execution readiness as the current settings/policy snapshot, resolution of the selected primary-agent profile (or explicit no-selection), enabled subagent profiles, and every configured enabled MCP server through connection, initialization, and `tools/list`.
- Keep autocomplete candidates, session-title work, Git/branch lookup, and other display-only decoration off the execution-critical path. Decoration is best effort and may be detached after a short shutdown grace.
- Allow at most one immutable normal prompt to be accepted while startup is not ready. Clear the editor after queuing it; later typing is a separate draft.
- Reject a second normal prompt submission without replacing the queued prompt or the current draft.
- Make `Alt-C` cancel a queued startup prompt while preserving the current draft. Keep its existing active-run cancellation behavior after execution starts.
- Handle `/help` and `/quit` immediately during startup. Block all other slash commands until readiness.
- Run a queued prompt exactly once after readiness and an input fence confirms that no later input changed the queue decision. An untouched `--prompt` uses this same queue and fence rather than a separate eager-submit path.
- Restore the terminal before worker cleanup, exit nonzero, and never run the queue after an execution-critical startup failure. Request cancellation first; critical startup and provider cleanup joins are bounded at 2 s each before detach/error. A detached non-cooperative provider is not a no-side-effects guarantee.
- Treat an in-flight HTTP MCP POST/body as non-interruptible, including `notifications/initialized`. If cancellation arrives after the blocking operation starts, it takes effect only when that operation returns or its configured request timeout fires (30 s default, 300 s maximum); this intentionally accepted bounded limitation can keep the underlying critical worker alive. Pre-request cancellation and stdio/pending-response paths remain responsive.
- Allow Mission Control to use a strict MCP startup gate while preserving best-effort behavior for classic/print execution and standalone MCP diagnostics. Strict multi-server cleanup covers a first configured stdio server completing, a second server entering a cancellable in-flight path, cancellation, and termination of all started server processes.

### Out of Scope

- Changes to classic interactive shell, `--print`, non-TTY launch behavior, or positional prompt handling.
- Active-run steering, provider continuation boundaries, or the persisted steering format covered by PRD-0062.
- New provider authentication, MCP protocol primitives, MCP configuration fields, or automatic OAuth login.
- Persisting prompt-editor, queue, focus, timing, or other TUI-only startup state in sessions or provider payloads.
- Making autocomplete, titles, Git metadata, or other decoration a prerequisite for provider execution.

## Acceptance Criteria

- [x] After CLI setup enters Mission Control's interactive runtime, Mission Control paints an interactive first frame before readiness completes, with the prompt available for editing.
- [x] The accepted latency gate is a strict controlled `TestBackend` `<50 ms>` from process-side edit receipt through bounded post-drain/state projection to completed Ratatui draw.
- [x] Execution cannot begin until the current settings/policy snapshot, selected primary-agent resolution, enabled subagent profiles, and all configured enabled MCP servers are ready through connect, initialize, and `tools/list`.
- [x] Autocomplete, title generation, Git/branch lookup, and display metadata do not delay readiness or prompt editing; decoration may be detached after a short shutdown grace.
- [x] Exactly one normal prompt can be queued during startup; the accepted value is immutable, the editor clears, and subsequent typing remains a draft.
- [x] A second normal submission is rejected without changing the queued value or the draft.
- [x] `Alt-C` cancels the startup queue and restores the draft; it still cancels an active run after startup.
- [x] `/help` and `/quit` work immediately; every other slash command is blocked until readiness.
- [x] A queued prompt, including an untouched `--prompt`, reaches execution exactly once only after readiness and the input fence.
- [x] An execution-critical startup failure restores the terminal before worker cleanup, exits nonzero, and sends no queued prompt. Decorative and non-critical profile failures are warning-only.
- [x] Critical/provider cleanup requests cancellation first and bounds each worker join to 2 s before detach/error; decorative cleanup gets a short bounded grace and may detach. If cancellation arrives after an HTTP MCP POST/body, including `notifications/initialized`, starts, it takes effect only when that blocking operation returns or its configured request timeout fires (30 s default, 300 s maximum). This is an intentionally accepted bounded limitation; detached non-cooperative work is not documented as side-effect-free.
- [x] Mission Control reports strict enabled-MCP startup failures without changing best-effort classic/print or `mcp list`/`mcp test` behavior; a strict multi-server cleanup test covers the first successful stdio server, cancellation during the second server, and termination of both started processes.
- [x] Provider requests, sessions, and diagnostics contain no TUI-only queue, fence, focus, or timing metadata and remain secret-free.
- [x] Focused tests cover first-frame interactivity, strict controlled edit-to-draw timing, queue immutability, rejection, cancellation, slash-command routing, input-fence exactly-once behavior, failure cleanup, strict-MCP cleanup, and the strict-MCP/classic boundary.

## Non-gating target and known limitation

The `<16 ms>` edit-to-completed-draw target is not an acceptance gate. It remains unverified on a physical terminal because no physical-terminal test was performed. The strict controlled `TestBackend` `<50 ms>` edit-receipt-to-completed-draw contract is the accepted latency gate.

## Technical Surface

- **Mission Control lifecycle (`src/tui/controller/app/mod.rs`, `src/tui/controller/app/submit.rs`):** Draw the initial frame before background startup work, track readiness, separate the immutable startup queue from the editable draft, and enforce the input fence.
- **TUI input/state (`src/tui/input/*`, `src/tui/state/*`):** Keep edit, queue, help, quit, and `Alt-C` routing responsive and display-only.
- **Redraw/terminal (`src/tui/controller/pacing.rs`, `src/tui/render/*`, `src/tui/terminal.rs`):** Preserve immediate redraw behavior, measure accepted-key-to-draw latency, and restore raw mode/alternate screen on critical failure.
- **Runtime readiness (`src/config/`, `src/primary_agents/`, `src/subagents/`, `src/agent/runner.rs`):** Expose one execution-ready decision for policy, selected primary agent, enabled profiles, and provider-visible prompt inputs.
- **MCP (`src/mcp/manager.rs`, `src/mcp/`):** Connect, initialize, and discover tools for all configured enabled servers on the Mission Control readiness path; keep standalone diagnostics and classic/print best-effort semantics separate.
- **Documentation (`README.md`, `docs/features/`, related PRDs):** Describe startup queue behavior, failure classes, timing scope, and the Mission Control MCP distinction without exposing secrets.
- **Related ADRs:** No new ADR is required for this PRD. Existing Mission Control lifecycle architecture is covered by [ADR-0007](../adr/0007-opt-in-ratatui-mission-control-tui.md); create or update an ADR only if implementation changes the established TUI/runtime boundary or event contract.

## UX Notes

Startup has four visible phases:

1. Mission Control draws an interactive first frame and accepts editing.
2. Execution-critical readiness loads in the background while decoration may arrive independently.
3. One normal prompt may be accepted into the queue; the editor then becomes a fresh draft surface.
4. After readiness and the input fence, the queued prompt runs once or is discarded safely on critical failure.

The queued prompt must not be silently merged with later draft text. A second submission should explain that startup already has one queued prompt and leave both existing texts intact. `Alt-C` should remove only the queued prompt and leave the draft visible. `/help` and `/quit` are escape hatches during the gate; other slash commands should report that startup is still in progress.

MCP startup errors should identify the bounded server/phase diagnostic without exposing headers, tokens, URLs with credentials, or raw server output. A strict Mission Control gate is an interface policy, not a revision of the completed MCP transport PRDs.

## Open Questions

- Resolved: The accepted latency gate is the strict controlled `TestBackend` `<50 ms>` edit-receipt-to-completed-draw contract through input, post-drain, state projection, and completed Ratatui draw. The `<16 ms>` target is non-gating and remains unverified on a physical terminal; no physical TTY test has been performed.
- Resolved: critical readiness uses the current settings/policy snapshot, selected primary-agent resolution, enabled subagent profiles, and all configured enabled MCP servers. Decoration and non-selected/disabled profile diagnostics remain non-blocking and may be detached after a short grace.
- Resolved: one readiness result includes MCP initialization and `tools/list` before the input fence releases the queue. Strict multi-server cleanup covers the first successful stdio server, cancellation during the second server, and termination of both started processes; best-effort interfaces remain unchanged.
- Resolved: Final whole-change review is complete, all gating acceptance criteria are met, and this PRD is **Completed**.

## Revision History

- 2026-08-23: PRD created for confirmed Mission Control interactive startup, readiness, one-item prompt queue, and strict-MCP boundary behavior.
- 2026-08-23: Updated the scope and checklist with the CLI/TUI timing boundary, strict TestBackend `<50 ms>` evidence, readiness classification, terminal-first bounded cleanup, explicit in-flight HTTP cancellation/timeout limitation (30 s default/300 s maximum), and strict multi-server process-cleanup evidence; this revision preceded final acceptance review.
- 2026-08-23: Final acceptance review completed. The strict controlled `TestBackend` `<50 ms>` edit-receipt-to-completed-draw contract is the only latency gate; `<16 ms>` remains a non-gating, unverified physical-terminal target, and no physical-terminal test was performed. Status moved to **Completed**.
