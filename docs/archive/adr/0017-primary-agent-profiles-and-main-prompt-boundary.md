# ADR-0017: Primary Agent Profiles and Main Prompt Boundary

- **Status:** Accepted
- **Date:** 2026-05-20
- **Decision Maker:** Magi Metal
- **Related:** PRD-0027, ADR-0002, ADR-0005, ADR-0007, ADR-0013, ADR-0016
- **Supersedes:** None

## Context

Magi-code already supports runtime Markdown prompt templates and discoverable subagent identity profiles. The requested primary-agents feature adds discoverable Markdown profiles that can be selected for the main assistant session system prompt. The TUI must display the active selection and allow cycling it. Subagent sessions must not receive the selected primary-agent prompt.

This warrants an ADR because it adds a new user configuration profile domain and fixes a runtime prompt-composition boundary between the main assistant session and subagent sessions.

Observed implementation surfaces at decision time:

- `src/config/mod.rs` defines the active config root plus `prompts/` and `subagents/` paths under `~/.mc` or `$MC_HOME`.
- `src/subagents/profiles.rs` provides the existing Markdown/frontmatter discovery pattern for bounded local profile files.
- `src/agent/prompt.rs` builds the base system prompt from prompt fragments, skills, subagent guidance, and dynamic instructions.
- `src/agent/runner.rs` currently creates a plain parent agent used as the inherited subagent base and a provider-facing parent agent with subagent-profile guidance.
- `src/tui/` owns Mission Control state, rendering, and keybinding behavior.

## Decision Drivers

- Keep local prompt customization human-readable and consistent with ADR-0013 and ADR-0016.
- Preserve subagent safety and prompt isolation boundaries from ADR-0005 and ADR-0016.
- Make the selected main-session persona explicit, auditable, and reversible with a `None` selection.
- Avoid turning primary agents into skills, tools, providers, or executable plugins.
- Keep TUI behavior simple enough to verify: display current selection and cycle through deterministic entries.
- Avoid secret handling changes; profile prompts are provider-bound prompt text and must not contain secrets.

## Options Considered

### Option A: Markdown primary-agent profiles with YAML frontmatter, discovered like subagent profiles

- Pros: Reuses the proven local profile pattern; easy to author; deterministic discovery; frontmatter can expose TUI labels/descriptions; prompt body can be appended directly.
- Cons: Requires another profile loader/domain and diagnostics; malformed files need predictable skip/fail behavior.

### Option B: Store primary-agent prompt text in `settings.json`

- Pros: Simple single-file persistence; no directory discovery.
- Cons: Poor fit for long prose; makes settings harder to edit safely; mixes runtime state with large prompt bodies; less consistent with subagent profiles.

### Option C: Reuse subagent profiles as selectable primary agents

- Pros: No new profile directory or parser surface.
- Cons: Blurs parent and child identity domains; increases risk that subagent-oriented prompts leak into the main assistant; makes future policy and UI labeling ambiguous.

## Decision

Chosen: **Markdown primary-agent profiles with YAML frontmatter, discovered like subagent profiles, appended only to the main assistant system prompt after explicit selection.**

Magi-code will add a distinct primary-agent profile domain:

- Default root: `~/.mc/primary-agents/`.
- Test/isolated root: `$MC_HOME/primary-agents/` when `MC_HOME` is set.
- Profile path pattern: `<primary-agent-id>.md`, where the filename stem is the stable id.
- Id validation: use the same ASCII alphanumeric, `_`, and `-` filename-stem rules as subagent identity ids unless implementation records a narrower rule.
- File format: UTF-8 Markdown with YAML frontmatter containing required `name` and `description` string fields, followed by a non-empty prompt body.
- Loading must be bounded and deterministic, with diagnostics for unreadable, malformed, oversized, or duplicate-invalid entries rather than arbitrary path access.

Primary-agent selection is a runtime selection over this ordered list:

1. `None` sentinel, meaning no primary-agent prompt is appended.
2. Discovered valid primary-agent profiles sorted deterministically by id/path.

The TUI must display the current primary-agent selection in an always-visible status/header area or an equivalently discoverable TUI surface. `Shift-Tab` cycles through `None` and discovered profiles. If `Shift-Tab` conflicts with existing focus behavior, implementation must deliberately rebind or scope the behavior and update help/keybinding text in the same change; silent dual-use is not acceptable.

Prompt composition boundary:

- The selected primary-agent profile body is appended only when constructing the provider-facing main assistant `AgentSession` system prompt.
- The append is an additional system-prompt section, not user-message text and not a replacement for base prompt fragments, tools, skills, subagent guidance, or AGENTS.md instructions.
- The plain parent agent/session used as the inherited base for subagents must remain free of the selected primary-agent profile body.
- Subagent-specific profile prompts from ADR-0016 remain child-only and may be appended only to the selected child session.
- No selected primary-agent prompt may be copied into subagent task prompts, subagent tool schemas, subagent profile discovery output, skills, provider settings, or global prompt template files.

Selection persistence is not decided here. The minimum accepted behavior is process-local TUI state plus explicit `None`. If persistent selection is added, it must store only the selected profile id or `None`, validate the id against discovery at startup, and fall back visibly to `None` when unavailable.

## Consequences

- **Positive:** Main assistant personas become locally discoverable and user-selectable without adding executable extension points.
- **Positive:** The `None` sentinel preserves existing behavior and gives a testable baseline.
- **Positive:** Explicit prompt isolation prevents selected main personas from contaminating subagent sessions.
- **Negative:** Runtime prompt assembly gains another optional input and corresponding tests/diagnostics.
- **Negative:** `Shift-Tab` currently appears to be used for focus toggling, so implementation must resolve a keybinding conflict instead of layering behavior invisibly.
- **Follow-on constraints:** Primary-agent profiles are prompt text only. They must not alter tools, provider/model selection, auth, cwd safety, skill availability, subagent policy, or recursion limits.

## Implementation Impact

- **Config:** Add a `primary-agents/` path under the existing config root (`~/.mc` or `$MC_HOME`). Absence of the directory is valid and yields only the `None` selection.
- **Profile loading:** Implement a primary-agent profile loader using the subagent profile discovery pattern in `src/subagents/profiles.rs`, but keep types and root paths distinct so primary and subagent identities cannot be selected across domains.
- **Agent prompt assembly:** Add a main-session-only append point near `src/agent/mod.rs`, `src/agent/prompt.rs`, and/or `src/agent/runner.rs`. Preserve the current two-agent distinction: subagent inherited base prompt remains unmodified; provider-facing main prompt receives the selected primary-agent body.
- **TUI state/rendering:** Add primary-agent discovery/selection state under `src/tui/`, render the active label/id, include `None`, and cycle deterministically with the chosen keybinding behavior.
- **Keybindings/help:** Update `src/tui/input/keybindings.rs` and help/status text so the primary-agent cycling shortcut is accurately documented and does not conflict silently with focus navigation.
- **Sessions/cache/auditability:** Provider requests and any system-prompt inspection/debug surface for the main session should reflect the effective selected prompt. Child session prompt records must not include it.
- **Migration/ops:** No migration is required. Existing installations behave as `None` until profiles are added and selected.

## Verification

- **Automated:** Add discovery tests for `$MC_HOME/primary-agents/*.md`, required frontmatter, non-empty body, deterministic ordering, id validation, malformed/unreadable/oversized diagnostics, and empty-directory behavior.
- **Automated:** Add prompt-composition tests proving `None` preserves the current main prompt, selected primary-agent body is present in the provider-facing main prompt, and the inherited subagent base prompt does not contain the selected primary-agent body.
- **Automated:** Add subagent isolation tests proving child prompts can receive only selected subagent profile bodies and never the selected primary-agent body.
- **Automated:** Add TUI state/keybinding tests proving the cycle order is `None` followed by discovered profiles and that help/keybinding text matches actual behavior.
- **Manual:** Create a temporary `$MC_HOME/primary-agents/reviewer.md`, select it in the TUI, confirm the visible selection changes, send a main prompt, and inspect the effective main system prompt/debug surface for the profile body.
- **Manual:** From that same main session, dispatch a subagent and confirm the child session/provider request omits the primary-agent body while preserving normal subagent behavior.

## Notes

Primary-agent profiles are not subagents. They are selected prompt appendices for the main assistant only. They do not create tools, execute code, load remote content, or grant capabilities.

Users should not store secrets in primary-agent profiles because profile bodies can be sent to model providers and may appear in sessions, debug output, logs, or cache inputs.

A future decision is required if primary agents become persistent settings with cross-session UX guarantees, per-profile model/provider policy, tool policy, remote distribution, or shared marketplace behavior.

## Status History

- 2026-05-20: Accepted
