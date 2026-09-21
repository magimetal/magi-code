# Primary Agents Implementation Plan

## Objective

Implement PRD-0027 and ADR-0017 by adding discoverable primary-agent Markdown profiles under `$MC_HOME/primary-agents/`, exposing process-local Mission Control selection with a `None` sentinel, rendering the active selection next to the prompt label, cycling selection with `Shift-Tab`, appending the selected profile body only to the provider-facing main assistant system prompt, and preserving subagent prompt isolation.

## Source Requirements

- Product scope and acceptance criteria: `docs/prd/0027-primary-agents.md`
- Architecture decision and prompt boundary: `docs/adr/0017-primary-agent-profiles-and-main-prompt-boundary.md`
- Repository guidance: `src/AGENTS.md`, `src/tui/AGENTS.md`, `docs/AGENTS.md`
- Config root paths: `src/config/mod.rs`
- Existing profile discovery model: `src/subagents/profiles.rs`
- Main prompt/session construction: `src/agent.rs`, `src/agent/prompt.rs`, `src/agent_runner.rs`
- Subagent prompt isolation: `src/subagents/mod.rs`
- Mission Control state/input/rendering/lifecycle: `src/tui/state.rs`, `src/tui/input.rs`, `src/tui/keybindings.rs`, `src/tui/render_prompt.rs`, `src/tui/mod.rs`
- User-facing docs: `README.md` and any existing TUI/runtime prompt sections located during implementation

## Observed Current State

- `McPaths` in `src/config/mod.rs` already owns `$MC_HOME`/`~/.mc` children for `prompts`, `subagents`, `skills`, `sessions`, `state`, and `cache`; there is no `primary_agents` path yet.
- `src/subagents/profiles.rs` provides bounded deterministic Markdown discovery with YAML frontmatter parsing, id validation, diagnostics, and tests. The loader currently stores `SubagentProfile.name` as the id despite reading frontmatter `name`; primary-agent implementation should honor PRD/ADR display-name requirements rather than copy that behavior blindly.
- `AgentSession::with_appended_system_prompt()` already supports append-only system prompt layering.
- `run_provider_once_streaming()` currently builds two parent sessions: a plain `agent` passed into `SubagentRunConfig.parent_agent`, and `parent_agent_for_provider` with subagent-profile guidance for the main provider request. This is the correct seam for appending a selected primary-agent prompt only to the main provider-facing session.
- TUI submit path in `src/tui/mod.rs` calls `run_provider_once_streaming()` inside a worker thread using `ProviderRunOptions`; `ProviderRunOptions` currently has no selected-primary-agent field.
- `MissionControlState` is display-only and `Default`; this matches ADR-0017 process-local selection requirements and the `src/tui/AGENTS.md` rule not to serialize TUI state into sessions/provider messages.
- `src/tui/keybindings.rs` currently binds both `Tab` and `Shift-Tab` to `ToggleFocus`; ADR-0017 requires resolving this conflict deliberately and updating help text.
- `src/tui/render_prompt.rs` renders a prompt pane with the primary title `Prompt`, top-right submit help, and bottom-right provider/model metadata. The PRD expects the prompt pane border to show `Prompt — Agent: None` or `Prompt — Agent: <name>` next to the prompt label.

## Implementation Decisions

1. **Primary-agent directory:** implement ADR-0017 exactly: `$MC_HOME/primary-agents/*.md` via a new `McPaths.primary_agents` field initialized by `McPaths::from_root(root).primary_agents = root.join("primary-agents")`. Absence of the directory is valid.
2. **Profile identity and ordering:** use filename stem as stable id and sort by path/id via `BTreeMap`, matching ADR-0017. Validate ids with the same ASCII alphanumeric, `_`, and `-` rules as subagent identity ids, but keep error wording domain-specific.
3. **Display text:** use required frontmatter `name` as the TUI display name and required `description` for diagnostics/future UI. Do not replace `name` with id as `SubagentProfile` currently does.
4. **Prompt append format:** append a small labeled system section containing only the selected profile body, e.g. `Primary agent profile (<name>):\n\n<body>`, using `with_appended_system_prompt()`. Keep it as system prompt text, not user prompt text.
5. **Selection scope:** v1 selection is TUI process-local only. Store selected id/index in `MissionControlState` and pass the selected profile snapshot into each submitted worker request. Do not persist into settings, sessions, JSONL, command history, provider settings, tool schemas, or subagent tasks.
6. **Shift-Tab conflict:** reassign `Shift-Tab` from focus toggle to primary-agent cycle globally when no modal owns the key. Keep `Tab` as focus toggle. Update help text and tests so there is no silent dual-use.
7. **Diagnostics surfacing:** collect discovery diagnostics at TUI startup. Expose them through non-secret status/toast/transcript diagnostic behavior consistent with existing TUI patterns; invalid profiles must not be selectable.

## Phase List

1. Add primary-agent profile path and discovery module.
2. Add profile loader tests and diagnostics coverage.
3. Add main-session-only prompt append plumbing.
4. Add TUI primary-agent selection state and startup discovery.
5. Add `Shift-Tab` cycling and help/keybinding updates.
6. Render `Agent: ...` in the prompt border.
7. Add subagent isolation and selected-turn tests.
8. Update user documentation.
9. Run targeted verification.

## Task 1 — Add Config Path and Primary-Agent Profile Module

### What

Add a distinct primary-agent profile domain rooted at `$MC_HOME/primary-agents/`, with bounded deterministic discovery of valid Markdown profiles and sanitized diagnostics for invalid entries.

### References

- Modify `src/config/mod.rs`: add `McPaths.primary_agents: PathBuf` and initialize it in `McPaths::from_root()`.
- Add a new module such as `src/primary_agents.rs` or `src/primary_agents/profiles.rs` and wire it in `src/lib.rs` with `mod primary_agents;` so crate-private runtime modules can import it.
- Reuse patterns from `src/subagents/profiles.rs`: max file size, sorted `.md` entries, UTF-8 filename/id validation, frontmatter parsing, required string fields, non-empty body, diagnostics.
- Expose crate-private/public-as-needed types such as `PrimaryAgentProfile`, `PrimaryAgentProfileDiagnostic`, and `PrimaryAgentProfileDiscovery`.

### Acceptance Criteria

- `McPaths::from_root(temp).primary_agents == temp.join("primary-agents")`.
- Missing `primary-agents/` directory returns an empty discovery with no diagnostics.
- Valid `<id>.md` files with required `name`, `description`, and non-empty body are discovered from `$MC_HOME/primary-agents/`.
- Frontmatter `name` must be a string whose trimmed value is non-empty and suitable for TUI display; trim display whitespace or reject whitespace-only values consistently and test the chosen behavior.
- Discovered profiles preserve stable `id` from filename stem and display `name` from frontmatter.
- Profiles are ordered deterministically by id/path.
- Invalid ids, non-UTF-8 filenames, non-files, unreadable files, oversized files, malformed frontmatter, missing `name`, missing `description`, non-string `name`/`description`, empty/whitespace-only `name`, and empty body are skipped with sanitized actionable diagnostics.

### Guardrails

- Do not reuse subagent profile maps for primary-agent selection; keep domains and types distinct.
- Do not read outside the configured `primary-agents/` root.
- Do not create the directory as part of discovery; absence is normal.
- Do not log profile body text in diagnostics.
- Do not introduce `as any`-style type erasure or suppress Rust errors; keep typed seams.

### Verification

- `cargo test primary_agent_paths_use_mc_home_root`
- `cargo test discovers_primary_agent_profiles_from_primary_agents_dir`
- `cargo test skips_invalid_primary_agent_profiles_with_diagnostics`
- `cargo test primary_agent_profiles_are_ordered_deterministically`

## Task 2 — Cover Loader Behavior with Focused Tests

### What

Add unit tests for the loader before wiring it into runtime behavior, including invalid-profile cases required by PRD-0027 and ADR-0017.

### References

- New tests in `src/primary_agents.rs` or `src/primary_agents/profiles.rs`.
- Existing subagent loader tests in `src/subagents/profiles.rs` for fixture style.
- `tempfile` dev dependency already exists in `Cargo.toml`.

### Acceptance Criteria

- Tests prove valid frontmatter/body parsing and frontmatter `name` display preservation.
- Tests prove empty, whitespace-only, and non-string frontmatter `name` values are rejected with sanitized diagnostics and never become selectable.
- Tests prove `None` is not represented as a fake profile; it remains selection state.
- Tests prove malformed/unreadable/oversized/invalid entries never appear in the selectable profile map.
- Diagnostic assertions avoid absolute home-directory assumptions and secret-bearing payload output.

### Guardrails

- Do not broaden subagent loader behavior while adding primary-agent tests.
- Do not depend on test execution order or real user `$MC_HOME`.

### Verification

- `cargo test primary_agent`
- `cargo test primary_agent_rejects_empty_name`
- `cargo test primary_agent_rejects_whitespace_name`
- `cargo test primary_agent_rejects_non_string_name`

## Task 3 — Add Main-Only Prompt Append Plumbing

### What

Pass an optional selected primary-agent profile into main assistant provider construction and append its prompt body only to the provider-facing parent agent, never to the plain parent agent inherited by subagents.

### References

- Modify `src/agent_runner.rs`: extend `ProviderRunOptions` with an optional selected primary-agent profile/body reference or id+body snapshot.
- Modify `run_provider_once_streaming()` so `agent` remains plain and is still used for `SubagentRunConfig.parent_agent`.
- Append selected primary-agent body only to `parent_agent_for_provider` after subagent-profile guidance is composed and before `run_print_with_tools_streaming_output()`.
- Update the `/system-prompt` inspection path to show the current effective main assistant system prompt for the next run: base prompt plus selected primary-agent append when one is selected, and base prompt only when selection is `None`. Keep the plain subagent parent/base prompt isolated.
- Use `AgentSession::with_appended_system_prompt()` in `src/agent.rs`; add a small helper only if needed for formatting.
- Inspect `src/subagents/mod.rs::child_agent_for_task()` tests and add isolation coverage.

### Acceptance Criteria

- With no selected primary agent, main system prompt is byte-for-byte equivalent to existing behavior except unavoidable test fixture setup.
- With a selected primary agent, the main provider-facing system prompt includes the selected profile body as an appended system section.
- The selected profile body does not appear in `SubagentRunConfig.parent_agent.system_prompt()`.
- Child sessions launched with no subagent identity inherit no primary-agent body.
- Child sessions launched with a subagent identity include only the subagent profile body addition and not the primary-agent body.
- Existing subagent-profile guidance remains present in the main provider-facing prompt.
- `/system-prompt` modal content reflects selected vs `None` primary-agent state for the main assistant effective prompt without implying subagents receive that append.

### Guardrails

- Do not append primary-agent text to user messages, subagent task prompts, tool schemas, skills, prompt template files, settings, or JSONL history.
- Do not replace base prompt fragments, AGENTS instructions, skills guidance, tools guidance, or subagent guidance.
- Do not change provider auth/model/tool behavior.
- Do not leak primary-agent body through diagnostics. The `/system-prompt` modal/debug surface may show the selected body only because it intentionally exposes the effective main assistant system prompt.

### Verification

- `cargo test primary_agent_none_preserves_main_prompt`
- `cargo test selected_primary_agent_appends_to_provider_parent_prompt`
- `cargo test selected_primary_agent_is_excluded_from_subagent_base_prompt`
- `cargo test selected_primary_agent_does_not_contaminate_subagent_identity_prompt`
- `cargo test system_prompt_modal_shows_selected_primary_agent_append`
- `cargo test system_prompt_modal_omits_primary_agent_when_none_selected`

## Task 4 — Add TUI Discovery and Selection State

### What

Discover primary-agent profiles during Mission Control startup and store process-local selection state with a `None` sentinel and deterministic cycle list.

### References

- Modify `src/tui/mod.rs::MissionControlApp::new()` and/or `run_tui()` initialization to call primary-agent discovery using `config.paths.primary_agents`.
- Modify `src/tui/state.rs`: add fields for primary-agent entries and selected state, e.g. `primary_agents: Vec<PrimaryAgentEntry>` and `selected_primary_agent: Option<usize>` or selected id.
- Add reducer methods: `set_primary_agents(...)`, `selected_primary_agent_name()`, `selected_primary_agent_profile()`, `cycle_primary_agent()`.
- Use display-only lightweight TUI entries if direct profile structs create module coupling; keep prompt body available to submit path via app/session state or selected profile snapshot.

### Acceptance Criteria

- Initial selection is `None` even when profiles are discovered.
- `None` remains available when no profiles exist.
- Cycle order is `None`, then discovered valid profiles in deterministic id order, then wrap to `None`.
- Invalid profile diagnostics are surfaced without making invalid profiles selectable.
- TUI state is not serialized into sessions or provider messages except as explicit selected prompt append at submission time.

### Guardrails

- Do not persist selected state across process restarts.
- Do not make TUI startup fail solely because one profile is invalid.
- Do not store profile prompt bodies in transcript/status/toast strings.

### Verification

- `cargo test tui_primary_agent_initial_selection_is_none`
- `cargo test tui_primary_agent_cycle_order_includes_none_and_profiles`
- `cargo test tui_primary_agent_cycle_wraps_to_none`
- `cargo test tui_primary_agent_invalid_profiles_are_not_selectable`

## Task 5 — Wire Submit Path to Selected Profile Snapshot

### What

When a prompt is submitted in Mission Control, capture the current selected primary-agent profile and pass it into the worker/provider run so subsequent main turns use the current selection while already-running requests are unchanged.

### References

- Modify `src/tui/mod.rs` submit path around the worker spawn and `ProviderRunOptions` construction.
- Modify `ProviderRunOptions` in `src/agent_runner.rs`.
- Use an owned clone/snapshot of the selected profile body/name/id before spawning the worker thread.

### Acceptance Criteria

- Changing selection after a run starts does not mutate that in-flight provider request.
- The next submitted prompt uses the selection current at submit time.
- No selected primary-agent body is appended when selection is `None`.
- Print/classic shell paths continue to behave as `None` unless a future explicit UX is added.

### Guardrails

- Do not send the selected profile as user prompt text.
- Do not block the UI on profile file reads during submission if profiles were already discovered at startup.
- Do not widen worker channel/event semantics beyond the selected profile snapshot.

### Verification

- `cargo test tui_submit_passes_selected_primary_agent_snapshot`
- `cargo test tui_selection_change_affects_only_subsequent_runs`

## Task 6 — Add Shift-Tab Cycling and Help Text

### What

Rebind `Shift-Tab` to cycle primary-agent selection and update keybinding help to match actual behavior.

### References

- Modify `src/tui/keybindings.rs`: add a `TuiAction::CyclePrimaryAgent`; change `Shift-Tab` default binding from `ToggleFocus` to `CyclePrimaryAgent`; keep `Tab` for focus toggle.
- Modify `src/tui/input.rs`: handle `CyclePrimaryAgent` when no modal/overlay takes precedence.
- Modify TUI help rendering if help text is generated or filtered elsewhere.

### Acceptance Criteria

- Pressing `Shift-Tab` cycles `None -> first profile -> ... -> None`.
- `Tab` still toggles prompt/activity focus.
- Help text documents `Shift-Tab` as primary-agent cycling, not focus toggle.
- Modal-specific input remains prioritized; `Shift-Tab` does not mutate selection while a modal owns keyboard handling unless explicitly intended and tested.

### Guardrails

- Do not leave two actions bound to identical `Shift-Tab` context.
- Do not silently change unrelated keybindings.
- Do not add an alternate shortcut unless PRD/ADR is updated.

### Verification

- `cargo test tui_shift_tab_cycles_primary_agent`
- `cargo test tui_tab_still_toggles_focus`
- `cargo test tui_keybinding_help_mentions_primary_agent_cycle`
- `cargo test tui_shift_tab_ignored_when_modal_owns_input`

## Task 7 — Render Current Agent in Prompt Border

### What

Show the selected primary-agent state next to the prompt label in the Mission Control prompt pane border.

### References

- Modify `src/tui/render_prompt.rs::draw_prompt()` and supporting title helpers.
- Existing prompt border uses `themed_block("Prompt", state.focus_input)` and metadata title helpers.
- Add render tests in `src/tui/render.rs` or adjacent existing render test module, depending on current project convention.

### Acceptance Criteria

- Initial prompt pane displays `Prompt — Agent: None` or an equivalent prompt-label-adjacent border title accepted by PRD-0027.
- Selected profile displays `Prompt — Agent: <frontmatter name>`.
- Long names are handled safely by ratatui truncation/layout behavior without panic.
- Provider/model metadata remains visible unless constrained by terminal width.

### Guardrails

- Do not put profile prompt body in the UI label.
- Do not change transcript or activity rendering for this feature.
- Do not serialize prompt border metadata into sessions.

### Verification

- `cargo test render_prompt_shows_agent_none_by_default`
- `cargo test render_prompt_shows_selected_primary_agent_name`

## Task 8 — Update User Documentation

### What

Document primary-agent profile format, discovery location, TUI selection shortcut, `None` behavior, and main-assistant-only prompt scope.

### References

- Modify `README.md` sections covering runtime configuration, prompt templates, TUI keybindings, and subagents as appropriate, including the existing TUI keybindings table row that currently documents `Tab` / `Shift-Tab` as focus toggles.
- Cross-reference `docs/prd/0027-primary-agents.md` and `docs/adr/0017-primary-agent-profiles-and-main-prompt-boundary.md` only if existing docs convention does so.

### Acceptance Criteria

- Docs state profiles live under `$MC_HOME/primary-agents/*.md` or `~/.mc/primary-agents/*.md` by default.
- Docs show required frontmatter fields `name` and `description` plus non-empty Markdown body.
- Docs state `Shift-Tab` cycles `None` plus discovered profiles in deterministic order.
- Docs state selected primary-agent prompt text affects only main assistant provider requests and is not sent to subagents.
- Docs warn users not to place secrets in profile bodies because selected bodies are sent to model providers.

### Guardrails

- Do not claim classic shell or print-mode selection support for v1.
- Do not document persistence across restarts.
- Do not include real credentials or secret-looking examples.

### Verification

- Manual README review against PRD-0027 acceptance criteria.
- Manual diagnostic verification: create invalid primary-agent files for missing/empty/whitespace/non-string `name` and confirm sanitized diagnostics are surfaced without body text or secrets.

## Task 9 — Final Verification Pass

### What

Run targeted automated tests covering the feature seams, then a full relevant test pass if time permits.

### References

- Loader: new primary-agent module tests.
- Prompt append and isolation: `src/agent_runner.rs`, `src/agent.rs`, `src/subagents/mod.rs` tests.
- TUI state/input/rendering: `src/tui/state.rs`, `src/tui/input.rs`, `src/tui/keybindings.rs`, `src/tui/render_prompt.rs` tests.
- Docs: `README.md` manual review.
- Diagnostics: manual invalid-profile checks for sanitized messages.
- Plan review fix confirmation: grep/readback for `src/lib.rs`, `/system-prompt`, `non-string name`, `whitespace`, `modal owns input`, and README keybinding/manual diagnostic requirements.

### Acceptance Criteria

- All targeted tests pass.
- No invalid primary-agent profile becomes selectable.
- `None` preserves current behavior.
- Selected primary-agent body appears in main effective system prompt, including the `/system-prompt` modal/debug surface, and nowhere in subagent prompt construction.
- TUI displays and cycles selection as specified.

### Guardrails

- Do not run formatting/build/lint during planning; run during implementation only.
- Do not mark PRD complete until implementation and verification are actually done.

### Verification Commands

- `cargo test primary_agent`
- `cargo test selected_primary_agent`
- `cargo test tui_primary_agent`
- `cargo test tui_shift_tab_cycles_primary_agent`
- `cargo test render_prompt_shows_selected_primary_agent_name`
- `cargo test system_prompt_modal_shows_selected_primary_agent_append`
- `cargo test system_prompt_modal_omits_primary_agent_when_none_selected`
- `cargo test tui_shift_tab_ignored_when_modal_owns_input`
- `cargo test subagent`
- Optional broader pass after targeted tests: `cargo test`

### Planning-Only Readback Checks

- `grep -n "src/lib.rs\|system-prompt\|non-string.*name\|whitespace.*name\|modal owns input\|README.*keybinding\|Manual diagnostic" docs/plans/primary-agents.md`

## Rollback Plan

- Remove the `McPaths.primary_agents` field and primary-agent module if no downstream code has shipped.
- Revert `ProviderRunOptions` selected-primary-agent field and prompt append call; main/subagent prompt behavior returns to current state.
- Revert TUI state fields, `Shift-Tab` binding, and prompt border label; `Tab`/`Shift-Tab` focus behavior returns to current behavior if desired.
- Remove README primary-agent docs to avoid advertising unavailable behavior.

## Risks and Mitigations

- **Risk:** copying subagent loader behavior incorrectly ignores frontmatter `name`. **Mitigation:** primary-agent loader tests assert display name comes from frontmatter.
- **Risk:** selected profile leaks into subagent base prompt. **Mitigation:** append only to `parent_agent_for_provider`, never `agent`, and add explicit prompt isolation tests.
- **Risk:** `Shift-Tab` conflict causes hidden dual behavior. **Mitigation:** remove the old `Shift-Tab` focus binding, keep `Tab`, and assert help/action mapping.
- **Risk:** profile diagnostics expose prompt bodies or local secrets. **Mitigation:** diagnostics mention filenames/fields/errors only; no body snippets.
- **Risk:** TUI display state accidentally persists. **Mitigation:** keep state in `MissionControlState`/app memory and do not touch sessions/settings schemas.

## Open Decisions

- Exact formatting of the appended primary-agent system section header is implementation-local; keep it clear, stable for tests, and non-secret.
- Exact diagnostic surfacing in TUI can be status, toast, transcript diagnostic, or a combination consistent with existing patterns, as long as it is sanitized and actionable.
- Resolved: the system-prompt modal/debug surface should show the selected effective main prompt for the next run; when selection is `None`, it shows the base main prompt with no primary-agent append. Subagent base prompts remain isolated and are covered by tests.
