# `/mcp` Slash Command MCP Toggle Modal Plan

## Scope
Observed objective: add `/mcp` slash command in Mission Control TUI that opens keyboard-only toggle-list modal for configured MCP servers.

Documentation: PRD skipped; task-local request asks implementation plan only and disallows nested delegation. ADR skipped; existing settings/MCP/TUI modal architecture remains unchanged. RFC skipped; one obvious path: mirror existing `/skills` modal.

## Constraints
- Mirror `/skills` modal pattern. No new generic modal abstraction.
- Persist `enabled` to `$MC_HOME/settings.json` through existing atomic settings update path.
- Runtime `McpManager` rebuild/connect/disconnect deferred; enabled changes apply next agent turn/session.
- Keyboard-only v1: `[Up]/[Down]`, `[Enter]`, `[Esc]`.
- Display server type label: `stdio` or `http`.
- Modal title: `MCP Servers`.
- Empty state: `No MCP servers configured`.
- Shell `/mcp` must not prompt agent; return TUI-only error.

## Implementation Sequence

### 1. Register slash command
- What: add builtin command.
- Where: `src/commands/mod.rs`.
- Changes:
  - Add `Mcp` variant to `BuiltInCommand` near `Model`/`Skills`.
  - Change `BuiltInCommand::ALL` length from 11 to 12 and include `Self::Mcp`.
  - Add `Self::Mcp => "mcp"` in `name()`.
  - Add `Self::Mcp => "manage MCP server availability"` in `description()`.
  - Update `command_registry_registers_mvp_builtins` expected sorted names to include `"mcp"` between `"logout"` and `"model"`.
  - Add `registry.get("/mcp") == Some(BuiltInCommand::Mcp)` assertion.
- Why: registry drives shell parsing, TUI parsing, autocomplete.
- Acceptance: `/mcp` parses as `BuiltInCommand::Mcp`; command list includes it once.
- Guardrails: do not reintroduce removed dynamic `/skill:*` commands.
- Verification: `cargo test --quiet commands::tests::command_registry_registers_mvp_builtins`.

### 2. Map `/mcp` to TUI submit command
- What: add TUI command classification.
- Where: `src/tui/input/submit_command.rs`.
- Changes:
  - Add `TuiSubmitCommand::Mcp(Option<&'a str>)`.
  - Add `Self::Mcp(_)` to `requires_idle()`.
  - Add active-run error: `"cannot manage MCP servers while a prompt is running"`.
  - Map `BuiltInCommand::Mcp => TuiSubmitCommand::Mcp(arg)` in `tui_submit_command()`.
  - Add `/mcp` arm to test helper `slash_command_token()`.
  - Add `TuiSubmitCommand::Mcp(_)` to `unsupported_slash_command()` non-unsupported match.
- Why: modal edits settings and should not race with active provider run.
- Acceptance: `/mcp` is recognized and blocked during active run; `/mcp extra` can report usage.
- Guardrails: no command args for v1.
- Verification: targeted TUI input tests if existing helpers fail; final `cargo test --quiet`.

### 3. Route submit to modal open
- What: open MCP modal from submit path.
- Where: `src/tui/controller/app/submit.rs`.
- Changes:
  - Add match arm:
    ```rust
    TuiSubmitCommand::Mcp(Some(_)) => {
        ui_state.status = "usage: /mcp".to_string();
        return false;
    }
    TuiSubmitCommand::Mcp(None) => {
        self.open_mcp_modal(ui_state, terminal_area);
        return false;
    }
    ```
  - Place near `Skills` arm.
- Why: command should be consumed by TUI, not sent to provider.
- Acceptance: submitting `/mcp` opens modal; submitting `/mcp extra` reports `usage: /mcp`.
- Guardrails: do not start worker or mutate provider config here.
- Verification: final `cargo check`.

### 4. Add MCP modal state
- What: mirror skills modal state and helpers.
- Where: `src/tui/state/modal.rs`.
- New types:
  ```rust
  #[derive(Debug, Clone, PartialEq, Eq)]
  pub(crate) struct McpServerToggleRow {
      pub(crate) name: String,
      pub(crate) kind: &'static str,
      pub(crate) enabled: bool,
  }

  #[derive(Debug, Clone, PartialEq, Eq)]
  pub(crate) struct McpModalState {
      pub(crate) rows: Vec<McpServerToggleRow>,
      pub(crate) selected: usize,
      pub(crate) scroll: usize,
  }
  ```
- Changes:
  - Add `impl McpModalState { pub(super) fn clamp(&mut self, visible_rows: usize) { ... } }` using `clamp_picker_window`.
  - Add `pub(crate) mcp_modal: Option<McpModalState>` to `ModalState`.
  - Include `self.mcp_modal.is_some()` in `ModalState::is_active()`.
  - Add methods on `MissionControlState`:
    ```rust
    pub(crate) fn open_mcp_modal(&mut self, rows: Vec<McpServerToggleRow>, visible_rows: usize)
    pub(crate) fn close_mcp_modal(&mut self) -> bool
    pub(crate) fn mcp_modal_visible(&self) -> bool
    pub(crate) fn mcp_modal_up(&mut self, visible_rows: usize) -> bool
    pub(crate) fn mcp_modal_down(&mut self, visible_rows: usize) -> bool
    pub(crate) fn toggle_selected_mcp_server(&mut self) -> Option<(String, bool)>
    pub(crate) fn set_mcp_server_row_enabled(&mut self, name: &str, enabled: bool)
    ```
  - Implement bodies by copying skills modal equivalents and replacing row type/field names.
- Why: UI needs local optimistic row state plus rollback on save failure.
- Acceptance: selection clamps on empty and non-empty rows; toggle returns selected server name and new enabled state.
- Guardrails: `kind` must be display-only; persistence keyed only by `name`.
- Verification: add small state tests only if existing modal state tests exist; otherwise final suite.

### 5. Build modal rows from config
- What: add controller opener and persistence handler.
- Where: `src/tui/controller/app/modals.rs`, `src/tui/controller/app_support.rs`.
- Changes:
  - Import/use `crate::config::McpServerConfig` if needed.
  - Add helper inside file:
    ```rust
    fn mcp_server_kind(config: &crate::config::McpServerConfig) -> &'static str {
        match config {
            crate::config::McpServerConfig::Stdio(_) => "stdio",
            crate::config::McpServerConfig::Http(_) => "http",
        }
    }
    ```
  - Add visible-row helper in `src/tui/controller/app_support.rs` mirroring skills:
    ```rust
    pub(crate) fn mcp_modal_visible_rows(terminal_area: ratatui::layout::Rect) -> usize {
        picker_visible_rows(render::mcp_modal_list_area(terminal_area))
    }
    ```
  - Add method:
    ```rust
    pub(crate) fn open_mcp_modal(
        &mut self,
        ui_state: &mut state::MissionControlState,
        terminal_area: ratatui::layout::Rect,
    ) {
        let settings = match crate::config::read_settings(&self.config.paths) {
            Ok(settings) => settings,
            Err(error) => {
                ui_state.status = format!("failed to read MCP settings: {error}");
                return;
            }
        };
        let rows = settings
            .mcp_servers
            .iter()
            .map(|(name, config)| state::McpServerToggleRow {
                name: name.clone(),
                kind: mcp_server_kind(config),
                enabled: config.enabled(),
            })
            .collect();
        ui_state.open_mcp_modal(rows, mcp_modal_visible_rows(terminal_area));
        ui_state.status = "showing MCP servers".to_string();
    }
    ```
  - Add method:
    ```rust
    pub(crate) fn set_mcp_server_enabled(
        &mut self,
        name: &str,
        enabled: bool,
        ui_state: &mut state::MissionControlState,
    ) {
        match crate::config::set_mcp_server_enabled(&self.config.paths, name, enabled) {
            Ok(()) => {
                ui_state.status = if enabled {
                    format!("MCP server enabled: {name}; takes effect next run")
                } else {
                    format!("MCP server disabled: {name}; takes effect next run")
                };
            }
            Err(error) => {
                ui_state.set_mcp_server_row_enabled(name, !enabled);
                ui_state.status = format!("failed to save MCP server setting: {error}");
            }
        }
    }
    ```
- Why: controller owns config IO and status reporting.
- Acceptance: modal rows reflect current settings read at open time; save failure rolls row back.
- Guardrails: do not mutate `EffectiveConfig`; it has no MCP server cache. Do not rebuild `McpManager`; do not connect/disconnect servers immediately.
- Verification: final `cargo check`; add focused controller test only if constructor fixtures already cover modals.

### 6. Add enabled setter on MCP config and settings helper
- What: mutate configured server enabled field safely.
- Where: `src/config/settings.rs`, `src/config/mod.rs`.
- Changes in `McpServerConfig` impl:
  ```rust
  pub(crate) fn set_enabled(&mut self, enabled: bool) {
      match self {
          Self::Stdio(config) => config.enabled = enabled,
          Self::Http(config) => config.enabled = enabled,
      }
  }
  ```
- Add helper near `set_skill_disabled`:
  ```rust
  pub fn set_mcp_server_enabled(
      paths: &McPaths,
      name: &str,
      enabled: bool,
  ) -> anyhow::Result<()> {
      validate_mcp_server_name(name)?;
      let name = name.to_string();
      let mut found = false;
      update_settings_preserving_unknown_top_level_fields(paths, |settings| {
          if let Some(config) = settings.mcp_servers.get_mut(&name) {
              config.set_enabled(enabled);
              found = true;
          }
      })?;
      if !found {
          anyhow::bail!("mcp server not found: {name}");
      }
      Ok(())
  }
  ```
- Export in `src/config/mod.rs`: add `set_mcp_server_enabled` to public re-export list with `set_skill_disabled`.
- Tests in `src/config/settings.rs`:
  - Add `set_mcp_server_enabled_updates_stdio_and_preserves_unknowns` with settings containing `future_setting` and one stdio server; assert `enabled:false` persisted and future kept.
  - Add HTTP coverage in same test or second server to ensure both variants mutate.
  - Add unknown/invalid name test if helper returns explicit error.
- Why: all settings writes must preserve unknown top-level fields and use atomic locked path.
- Acceptance: helper flips enabled for stdio/http without removing other settings.
- Guardrails: do not expose secrets; do not write settings manually outside helper.
- Verification: `cargo test --quiet config::settings::tests::set_mcp_server_enabled_updates_stdio_and_preserves_unknowns`.

### 7. Add input action and controller handling
- What: propagate toggle action from input to controller.
- Where: `src/tui/input/mod.rs`, `src/tui/controller/app/mod.rs`.
- Changes in `InputAction`:
  ```rust
  SetMcpServerEnabled { name: String, enabled: bool },
  ```
  Place near `SetSkillEnabled`.
- Add `KeyViewports` field:
  ```rust
  pub(crate) mcp_modal: Option<PickerViewport>,
  ```
- In `handle_key_inner_at`, compute:
  ```rust
  let mcp_modal_viewport = viewports.mcp_modal.unwrap_or(DEFAULT_PICKER_VIEWPORT).safe();
  ```
  and pass through `ModalKeyViewports`.
- In `prompt_accepts_paste`, add `&& !state.mcp_modal_visible()`.
- In `MissionControlApp::run()` input match, add:
  ```rust
  input::InputAction::SetMcpServerEnabled { name, enabled } => {
      self.set_mcp_server_enabled(&name, enabled, &mut state);
  }
  ```
- Why: toggles need durable settings write after optimistic state update.
- Acceptance: pressing Enter on MCP modal dispatches new action and persists setting.
- Guardrails: no autocomplete refresh needed after MCP toggle.
- Verification: final `cargo check`; input modal key tests below.

### 8. Handle MCP modal keys
- What: mirror skills key handling.
- Where: `src/tui/input/modal.rs`.
- Changes:
  - Add `pub(super) mcp_modal: PickerViewport` to `ModalKeyViewports`.
  - In `handle_modal_key`, check MCP modal near skills:
    ```rust
    if state.mcp_modal_visible() {
        return Some(handle_mcp_modal_key(key, state, viewports.mcp_modal));
    }
    ```
  - Add function:
    ```rust
    fn handle_mcp_modal_key(
        key: KeyEvent,
        state: &mut MissionControlState,
        viewport: PickerViewport,
    ) -> InputAction { ... }
    ```
    Copy `handle_skills_modal_key`; call `mcp_modal_up/down`, `toggle_selected_mcp_server`, `close_mcp_modal`, return `InputAction::SetMcpServerEnabled`.
- Why: modal must be keyboard-operable and consistent with skills.
- Acceptance: Up/Down changes selected row; Enter toggles; Esc closes.
- Guardrails: ignore all other keys.
- Verification: add input unit test in `src/tui/input/tests.rs` if pattern exists: open MCP modal with two rows, press Down/Enter, assert action targets second row.

### 9. Add MCP viewport calculation
- What: compute list visible rows for modal navigation.
- Where: `src/tui/viewports.rs`, `src/tui/render/mod.rs`.
- Changes in render:
  ```rust
  pub(crate) fn mcp_modal_list_area(area: Rect) -> Option<Rect> {
      picker_modal_list_area(area, "MCP Servers", 1)
  }
  ```
- Changes in viewports:
  - Set `mcp_modal: picker_viewport(render::mcp_modal_list_area(terminal_area))` in `input::KeyViewports`.
- Why: selection/scroll clamp depends on rendered row count.
- Acceptance: resize-safe MCP modal scrolling matches skills.
- Guardrails: use same `PICKER_MODAL` spec and header row count as skills.
- Verification: final `cargo check`.

### 10. Render MCP modal
- What: draw toggle-list modal.
- Where: `src/tui/render/mod.rs`.
- Changes:
  - Add `draw_mcp_modal(frame, frame.area(), state);` in modal draw order near `draw_skills_modal`. Prefer after sessions and before skills or after skills; no overlap because only one modal active in normal flow.
  - Add function mirroring `draw_skills_modal`:
    ```rust
    fn draw_mcp_modal(frame: &mut Frame<'_>, area: Rect, state: &MissionControlState) { ... }
    ```
  - Title: `"MCP Servers"`.
  - Hotkey line exactly: `"[Up]/[Down] move • [Enter] toggle • [Esc] close"`.
  - Empty text: `"No MCP servers configured"`.
  - Row format:
    ```rust
    let mark = if row.enabled { "[x]" } else { "[ ]" };
    format!("{mark} {} ({})", row.name, row.kind)
    ```
- Why: visible user surface for MCP enable/disable.
- Acceptance: modal shows rows with checkbox and server type; selected row has same highlight as skills.
- Guardrails: no secret-bearing config fields (`url`, headers, env, command args) in row.
- Verification: add render test only if current render tests pattern supports snapshots/areas; otherwise visual behavior covered by compile + manual TUI check.

### 11. Update user-facing command docs
- What: document new slash command.
- Where: `README.md`, `docs/features/commands-and-interfaces.md`.
- Changes:
  - Add `/mcp` to README slash/common command list with concise description: opens Mission Control MCP server enable/disable modal.
  - Add `/mcp` row/section to `docs/features/commands-and-interfaces.md`: TUI opens toggle modal; classic shell returns TUI-only error; changes persist and take effect next run/session.
- Why: repo convention requires README and focused docs for user-visible slash commands.
- Acceptance: docs mention `/mcp`, TUI-only modal behavior, next-run/session effect.
- Guardrails: do not document immediate runtime reconnect.
- Verification: `ffgrep "/mcp" README.md docs/features/commands-and-interfaces.md`.

### 12. Add shell handling
- What: reject `/mcp` in classic shell with TUI-only message.
- Where: `src/shell/mod.rs`.
- Changes:
  - `handle_line` gets `/mcp` automatically after registry update.
  - Add `BuiltInCommand::Mcp` in `handle_builtin`:
    ```rust
    BuiltInCommand::Mcp => {
        anyhow::bail!("/mcp is only available in Mission Control TUI")
    }
    ```
  - Update `line_handler_supports_parity_slash_commands` with `/mcp` expected built-in.
  - Add shell rejection assertion near sessions/skills tests.
- Why: shell must not send `/mcp` to provider or silently no-op.
- Acceptance: `/mcp` returns actionable TUI-only error.
- Guardrails: do not implement shell interactive MCP management in v1.
- Verification: `cargo test --quiet shell::tests::line_handler_supports_parity_slash_commands`.

### 13. Update exhaustiveness and command-list fallout
- What: fix all compile/test fallout from new enum variants/fields.
- Where: likely files from compiler errors, especially tests matching `BuiltInCommand`, `TuiSubmitCommand`, `InputAction`, `KeyViewports`, `ModalState`.
- Expected updates:
  - Add MCP modal to any existing `active_modals_ignore_layout_shortcuts` or equivalent modal-shortcut blocking test.
  - Any exhaustive `BuiltInCommand` match adds `Mcp`.
  - Any exhaustive `TuiSubmitCommand` match adds `Mcp`.
  - Any `InputAction` exhaustive match adds `SetMcpServerEnabled`.
  - Any `KeyViewports` literal adds `..Default::default()` or `mcp_modal: None`.
  - Any `ModalState` literal adds `mcp_modal: None` unless using default.
- Why: new command and modal state touch core enums.
- Acceptance: `cargo check` passes.
- Guardrails: prefer compiler-guided minimal fixes; no broad refactors.
- Verification: `cargo check`.

## Acceptance Criteria
- `/mcp` appears in command registry/autocomplete with description.
- In TUI idle state, submitting `/mcp` opens modal titled `MCP Servers`.
- Modal lists all configured MCP servers sorted by settings `BTreeMap` order.
- Each row shows `[x]` or `[ ]`, server name, and `(stdio)`/`(http)` label.
- Empty configuration shows `No MCP servers configured`.
- `[Up]`/`[Down]` move selection; `[Enter]` toggles selected server; `[Esc]` closes.
- Toggle persists to `settings.json` via `update_settings_preserving_unknown_top_level_fields`/atomic write.
- Save failure rolls checkbox back and shows error status.
- Success status says change takes effect next run/turn/session.
- Runtime `McpManager` is not rebuilt in v1.
- Classic shell `/mcp` returns `/mcp is only available in Mission Control TUI`.

## Verification Plan
1. Format:
   ```bash
   cargo fmt --check
   ```
2. Compile:
   ```bash
   cargo check
   ```
3. Lint:
   ```bash
   cargo clippy -- -D warnings
   ```
4. Docs command check:
   ```bash
   ffgrep "/mcp" README.md docs/features/commands-and-interfaces.md
   ```
5. Full tests:
   ```bash
   cargo test --quiet
   ```
   Project note: use `--quiet` to avoid bounded-output broken pipe.
6. Optional manual smoke:
   - Create temp `MC_HOME/settings.json` with one stdio and one http MCP server.
   - Run Mission Control TUI.
   - Submit `/mcp`.
   - Toggle each row and inspect `settings.json` enabled flags.
   - Start next agent turn and confirm disabled server is skipped by existing MCP startup behavior.

## Risks / Unknowns
- Observed: `/skills` provides exact modal/control/render template.
- Observed: MCP settings already have `enabled` fields defaulting true and `enabled()` accessor.
- Inferred: modal opener must read `Settings` because `EffectiveConfig` does not contain `mcp_servers`.
- Inferred: no immediate runtime MCP reconnect required; user-visible status must state next run/session effect.

## Ready For Implementation
YES
