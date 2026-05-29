# PRD-0019: /system-prompt Command

- **Status:** Completed
- **Date:** 2026-05-19
- **Author:** Magi Metal
- **Related:** [PRD-0004](0004-opt-in-mission-control-tui.md), [PRD-0007](0007-mission-control-tui-slash-command-autocomplete.md), [PRD-0013](0013-slash-command-parity-clean-slate.md), [PRD-0018](0018-runtime-prompt-template-files.md), [ADR-0007](../adr/0007-opt-in-ratatui-mission-control-tui.md), [ADR-0013](../adr/0013-runtime-markdown-prompt-templates.md)
- **Supersedes:** N/A

## Problem Statement

Users can customize and influence Magi-code's system prompt through bundled prompt templates, user prompt overrides, discovered skills, tools, and dynamic `AGENTS.md` instruction loading. After those inputs are combined, there is no simple user-facing way to inspect the exact fully computed system prompt that will be sent to the provider for the current interactive session.

Users need a bounded `/system-prompt` command that opens a read-only modal showing the current fully computed system prompt in a scrollable panel. This improves transparency and debugging without changing provider requests, session state, prompt templates, auth, model selection, or instruction precedence.

## User Stories

- As a Magi-code user, I want to run `/system-prompt` so that I can inspect the exact system prompt Magi-code has computed for my current context.
- As a power user customizing prompt templates or `AGENTS.md`, I want the displayed prompt to include all runtime-resolved fragments and dynamic instruction content so that I can verify what will influence model behavior.
- As a Mission Control TUI user, I want the prompt to appear in a modal with scrolling and a clear close action so that I can inspect long content without losing my current session.
- As a maintainer, I want this command to be read-only so that prompt inspection cannot mutate provider state, session state, credentials, model selection, or prompt files.

## Scope

### In Scope

- Add `/system-prompt` as a recognized user-facing slash command in Mission Control TUI.
- Include `/system-prompt` in the slash-command registry/autocomplete/help surfaces that are authoritative for available TUI commands.
- When invoked in the TUI, open a modal over the current UI that displays the current fully computed system prompt in a read-only, scrollable panel.
- Source the displayed content from the same prompt assembly path used for provider requests in the current runtime context, including rendered prompt template fragments, generated tool/skill lists, user overrides, and dynamic instruction loading output.
- Ensure the modal content reflects the current session/runtime context at invocation time rather than a stale hardcoded copy or partial template view.
- Support keyboard scrolling for long prompt content and closing the modal without submitting text to the provider.
- Preserve the current transcript, prompt editor contents, selected model/provider, authentication state, working directory, tool runtime, and session identity when opening, scrolling, or closing the modal.
- Update user-facing documentation when implemented to mention `/system-prompt` and its read-only inspection purpose.
- Add focused automated verification for command recognition, TUI modal state, computed prompt source, scroll behavior, close behavior, and non-mutation guarantees.

### Out of Scope

- Editing, saving, redacting, copying, exporting, or diffing the system prompt from this modal.
- Adding prompt-template management, prompt reload, prompt validation, or prompt reset behavior.
- Changing prompt assembly order, template variable semantics, `AGENTS.md` discovery precedence, skill discovery precedence, tool definitions, context/cache semantics, or provider request schemas.
- Adding `/system-prompt` behavior to non-TUI one-shot/print mode.
- Sending `/system-prompt` text to the model provider or recording modal scroll/focus/layout state in JSONL sessions.
- Displaying API keys, OAuth tokens, auth headers, raw provider payloads, or credential files. The system prompt view is for prompt text only.
- Introducing a new architecture decision unless implementation changes durable prompt assembly, command architecture, storage, or TUI persistence boundaries beyond this PRD.

## Acceptance Criteria

- [x] `/system-prompt` is recognized as a first-class slash command in Mission Control TUI and is not submitted to the provider as prompt text.
- [x] `/system-prompt` appears in TUI command discovery surfaces, including autocomplete/help where those surfaces list available slash commands.
- [x] Invoking `/system-prompt` opens a modal over the current TUI without clearing the transcript, prompt editor content, activity state, selected model/provider, working directory, session id, or auth status.
- [x] The modal displays the fully computed system prompt for the current runtime context using the same prompt assembly path used for provider requests, not a separately maintained duplicate string.
- [x] The displayed prompt includes rendered prompt fragments from the effective bundled/user override sources, generated tool and skill list content, and dynamic `AGENTS.md` instruction loading output when those inputs are present.
- [x] If prompt assembly fails, the command shows an actionable non-secret diagnostic in the modal or status area and does not start a provider request or mutate session/provider state.
- [x] The prompt panel is read-only and scrollable when content exceeds the visible modal height.
- [x] Keyboard controls allow scrolling within the modal without changing transcript scroll, prompt cursor position, or submitted prompt text.
- [x] A documented close action such as `Esc`, `q`, or an explicit cancel key closes the modal and returns focus to the prior TUI interaction state.
- [x] Closing the modal does not submit the current prompt, alter command history, create a new session, write prompt files, write settings/auth files, or append provider/tool events.
- [x] The modal remains usable on small terminals by bounding content to the available viewport and preserving visible title/close affordance.
- [x] User-facing docs describe `/system-prompt` as read-only inspection of the current fully computed system prompt and call out that it does not edit or reload prompt templates.
- [x] Automated verification covers command registration/autocomplete, invocation-to-modal behavior, computed prompt sourcing with representative prompt/template/instruction inputs, scrolling bounds, close behavior, and representative non-mutation checks.

## Technical Surface

- **Command registry (`src/commands/mod.rs` or current command registry location):** Add `/system-prompt` metadata so TUI command recognition and autocomplete/help can advertise the command consistently with other supported slash commands.
- **Mission Control TUI command handling (`src/tui/mod.rs`, `src/tui/input/mod.rs`, `src/tui/input/keybindings.rs`, `src/tui/state/mod.rs`):** Route `/system-prompt` to read-only modal state rather than provider submission; preserve existing prompt/session state and prior focus behavior.
- **Mission Control TUI rendering (`src/tui/render/mod.rs` and related render modules):** Render a bounded modal with title, scrollable prompt panel, scroll indicators where appropriate, and close guidance.
- **Prompt assembly (`src/agent/prompt.rs` and call sites):** Reuse the existing fully computed system prompt construction path from PRD-0018 for the current runtime context; avoid adding a second divergent prompt builder for display.
- **Instruction/runtime context (`src/agent/mod.rs`, `src/agent/runner.rs`, `src/context/`, `src/skills/`, `src/tools/` as needed):** Provide only the read-only data required to compute the same prompt that provider requests would use.
- **Docs (`README.md`, `docs/prd/README.md`):** Record this PRD now and update user-facing command documentation when implemented.
- **Tests (`src/commands/`, `src/tui/`, prompt assembly tests as appropriate):** Cover command registration, modal reducer/state transitions, render/input scroll behavior, close behavior, computed prompt content source, and non-submission/non-mutation guarantees.
- **Related ADRs:** [ADR-0007](../adr/0007-opt-in-ratatui-mission-control-tui.md) and [ADR-0013](../adr/0013-runtime-markdown-prompt-templates.md). No new ADR is expected if implementation only exposes existing prompt assembly read-only in the TUI.

## UX Notes

- The modal title should make scope obvious, for example `Current System Prompt`.
- Content should use a readable monospace/plain-text presentation. Markdown rendering is optional; exact prompt text is more important than decoration.
- Long prompt text should be inspectable with familiar keys such as Up/Down, PageUp/PageDown, Home/End, or the project's existing modal scroll conventions.
- The close affordance should be visible in the modal footer or title area.
- Do not call this an editor. It is an inspection hatch. Tools with scalpels should not pretend to be paintbrushes.

## Open Questions

- Should `/system-prompt` also be supported in the classic interactive shell as plain paged output, or is TUI-only sufficient for v1? Default recommendation: TUI-only for this PRD because the requested behavior is a modal.
- Which exact keys should scroll and close the modal? Default recommendation: reuse existing TUI modal/keybinding conventions if present.
- Should the displayed prompt include any internal section/source labels, or only the exact provider-facing text? Default recommendation: show exact provider-facing text; source labels would be a separate inspection feature unless already part of the assembled prompt.

## Implementation Completion

Completed on 2026-05-19 after implementation review PASS. Delivered `/system-prompt` as a TUI-only read-only command with registry/autocomplete/help/README coverage, `AgentSession::system_prompt` accessor, pre-provider modal routing, scrollable closeable modal behavior, shell rejection as TUI-only, and focused modal/input/state/render tests.

Verification evidence from implementation: `cargo fmt --check`, `cargo check`, `cargo test system_prompt`, `cargo test commands::`, and `cargo test` all passed.

## Revision History

- 2026-05-19: Completed after implementation and review PASS; acceptance criteria verified by focused and full test runs.
- 2026-05-19: Activated after implementation plan approval.
- 2026-05-19: Draft created for read-only `/system-prompt` TUI modal showing the current fully computed system prompt.
