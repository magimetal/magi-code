# /usage Mission Control Command + Usage Modal Plan

## Objective
Add Mission Control-only `/usage` slash command. Command opens usage modal, runs external `quota-axi --json` off UI thread, parses schemaVersion 2 JSON, and renders providers/windows with remaining-quota percentage bars. Missing CLI shows install instructions instead of crashing.

## Observed Inputs
- Ratatui version: `ratatui = 0.30`, already available in `Cargo.toml`.
- Runtime model: blocking/synchronous TUI with `std::thread` and `crossbeam_channel` events.
- Existing slash-command flow: `src/commands/mod.rs` -> `src/tui/input/submit_command.rs` -> `src/tui/controller/app/submit.rs`; shell mode rejects TUI-only commands in `src/shell/mod.rs`.
- Existing async modal pattern: `/models` opens loading modal, spawns worker, sends `TuiEvent::ModelCatalog`, drains by request id.
- Existing bounded process helper: `src/tools/process.rs::run_bounded_child_process`.

## Documentation Decision
- PRD: skipped. Feature scope is fully specified by request and plan; no separate product discovery needed.
- ADR: skipped. Uses existing TUI modal/event/worker architecture and existing bounded subprocess helper; no new subsystem or contract.
- RFC: skipped. Single obvious approach after research; no open tradeoff requiring stakeholder review.

## Implementation Summary
Use a new `src/tui/usage.rs` module for CLI execution, parsing DTOs, domain rows, and lightweight formatting helpers. Keep `UsageModalState` in `src/tui/state/modal.rs` because all modal state lives there. Add `/usage` as TUI-only command. On submit: open modal in loading state, allocate request id, spawn worker thread, call `quota-axi --json` with bounded stdout/stderr/timeout, parse stdout for exit 0 or 1, convert to display model, send `TuiEvent::UsageLoaded`. Drain ignores stale ids and updates modal. Render modal with Ratatui `Gauge` rows for percentage bars.

## Data Model

### New module: `src/tui/usage.rs`

Own external CLI JSON schema and conversion to UI rows. Keep all fields crate-private.

```rust
use serde::Deserialize;
use std::time::Duration;

pub(crate) const QUOTA_AXI_BIN: &str = "quota-axi";
pub(crate) const QUOTA_AXI_INSTALL_INSTRUCTIONS: &str = "Install quota-axi, then rerun /usage.\n\nExample:\n  npm install -g quota-axi\n\nExpected command:\n  quota-axi --json";

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct UsageReport {
    pub(crate) generated_at: Option<String>,
    pub(crate) providers: Vec<UsageProviderRow>,
    pub(crate) help: Vec<String>,
    pub(crate) warning: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct UsageProviderRow {
    pub(crate) provider: String,
    pub(crate) label: String,
    pub(crate) source: String,
    pub(crate) plan: Option<String>,
    pub(crate) status: String,
    pub(crate) windows: Vec<UsageWindowRow>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct UsageWindowRow {
    pub(crate) label: String,
    pub(crate) kind: String,
    pub(crate) percent_remaining_basis_points: u16,
    pub(crate) percent_used_basis_points: Option<u16>,
    pub(crate) reset_text: Option<String>,
    pub(crate) resets_at: Option<String>,
    pub(crate) spent_usd: Option<String>,
    pub(crate) limit_usd: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum UsageLoadResult {
    Loaded(UsageReport),
    MissingCli,
    Error(String),
}
```

DTOs mirror quota-axi JSON and tolerate unknown fields. Use `Option` for optional fields; only `schemaVersion` and `providers` are required. Use `#[serde(rename_all = "camelCase")]` on structs with camelCase fields.

```rust
#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct QuotaAxiResponse {
    generated_at: Option<String>,
    schema_version: u64,
    providers: Vec<QuotaAxiProvider>,
    #[serde(default)]
    help: Vec<String>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct QuotaAxiProvider {
    provider: String,
    label: String,
    source: String,
    plan: Option<String>,
    #[serde(default)]
    windows: Vec<QuotaAxiWindow>,
    state: QuotaAxiState,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct QuotaAxiWindow {
    label: String,
    kind: String,
    percent_used: Option<f64>,
    percent_remaining: Option<f64>,
    reset_text: Option<String>,
    resets_at: Option<String>,
    spent_usd: Option<f64>,
    limit_usd: Option<f64>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct QuotaAxiState {
    status: String,
    #[serde(default)]
    stale: bool,
    error: Option<String>,
    reason: Option<String>,
    remedy_command: Option<String>,
}
```

Parsing behavior:
- `parse_usage_report(stdout: &str) -> Result<UsageReport, String>`.
- Reject non-JSON stdout with `quota-axi returned non-JSON output`.
- Require `schema_version == 2`; else `unsupported quota-axi schemaVersion <n>; expected 2`.
- Require providers array via struct field; serde handles missing field.
- Build rows only for windows where `percentRemaining` is present and finite.
- Convert display percentages to Eq-safe basis points (`42.5%` -> `4250`) when building `UsageWindowRow`; clamp only for render ratio, not parse acceptance.
- Filter out providers with no displayable windows. This omits `auth_required`/`unavailable` no-data providers.
- Preserve `help` strings for empty/error rendering.
- If every provider filters out: return `UsageReport { providers: Vec::new(), ... }`; renderer shows no usage data message.
- Format `spentUsd`/`limitUsd` into stable strings (for example `$1.50`) during conversion so modal state can keep `Eq`; raw DTOs may still use `f64`.

CLI execution behavior:

```rust
pub(crate) fn load_usage() -> UsageLoadResult {
    match spawn quota-axi --json {
        Err(error) if error.kind() == ErrorKind::NotFound => MissingCli,
        Err(error) => Error(format!("failed to start quota-axi: {error}")),
        Ok(child) => run_bounded_child_process(...)
    }
}
```

- Command: `quota-axi --json`.
- stdio: `stdin = Stdio::null()`, `stdout/stderr = Stdio::piped()`.
- On Unix, set `.process_group(0)` like existing bounded process callers so cleanup kills descendants.
- Limits: stdout 256 KiB, stderr 64 KiB, timeout 15s, poll interval 25ms. These are enough for provider summary JSON and protect UI worker from hangs.
- Cancellation: use `AgentCancellation::default()` because `/usage` request is short-lived. `close_usage_modal` must clear `pending_usage_request_id`; drain also checks modal visibility so closed/reopened modals cannot be mutated by stale worker results.
- Exit 0 or 1: parse stdout JSON. Exit 1 can still contain provider error states.
- Exit 2: do not parse stdout; return `Error("quota-axi usage error; expected command: quota-axi --json")` plus stderr/stdout snippet if non-secret and short.
- Exit 127: `MissingCli`.
- Timed out: `Error("quota-axi timed out after 15s")`.
- stdout/stderr truncated: `Error("quota-axi output exceeded safety limit")`.
- Other nonzero exit: attempt JSON parse only for exit 1; otherwise `Error("quota-axi failed with exit <code>")`.
- Include `cleanup_warning` in error only as suffix if present; no transcript recording needed.

Tests in `src/tui/usage.rs`:
- Parses schemaVersion 2 sample with `percentRemaining` into display rows.
- Filters auth_required provider with empty windows.
- Treats missing `percentRemaining` as unknown and excludes window, not zero.
- Rejects schemaVersion other than 2.
- Maps non-JSON stdout to parse error.
- Maps missing CLI spawn error to `MissingCli` if helper is split/testable; otherwise test parse functions only.

## Modal State

### Modify `src/tui/state/modal.rs`

Add:

```rust
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct UsageModalState {
    pub(crate) loading: bool,
    pub(crate) result: Option<crate::tui::usage::UsageLoadResult>,
    pub(crate) scroll: usize,
}
```

Rationale:
- `loading`: renderer shows immediate feedback before worker finishes.
- `result`: `Loaded`, `MissingCli`, or `Error` drives content.
- `scroll`: one vertical content viewport; no selection needed.

Add field to `ModalState`:

```rust
pub(crate) usage_modal: Option<UsageModalState>,
```

Update `ModalState::is_active()` to include `usage_modal.is_some()`.

Keep `ModalState` deriving `Eq`. Because `UsageModalState` is stored inside `ModalState`, all usage modal fields must be `Eq`; do not store raw `f64` values in modal state.

Add `MissionControlState` methods near existing modal methods:

```rust
pub(crate) fn open_usage_modal_loading(&mut self) { ... }
pub(crate) fn set_usage_modal_result(&mut self, result: crate::tui::usage::UsageLoadResult) -> bool { ... }
pub(crate) fn close_usage_modal(&mut self) -> bool { ... } // also clears pending_usage_request_id
pub(crate) fn usage_modal_visible(&self) -> bool { ... }
pub(crate) fn scroll_usage_up_by(&mut self, rows: u16, visible_rows: u16, wrap_width: u16) -> bool { ... }
pub(crate) fn scroll_usage_down_by(&mut self, rows: u16, visible_rows: u16, wrap_width: u16) -> bool { ... }
pub(crate) fn usage_render_scroll(&self, visible_rows: u16, wrap_width: u16) -> u16 { ... }
pub(crate) fn usage_scroll_overflow(&self, visible_rows: u16, wrap_width: u16) -> usize { ... }
```

Overflow implementation should use new `crate::tui::usage::usage_visual_rows(result, wrap_width)` or a render helper that counts row heights. Keep simple: compute deterministic row count based on provider/window count, not full Ratatui widget measurement:
- loading/error/missing: wrapped line count via existing `transcript::ratatui_wrapped_visual_rows` on rendered text.
- loaded: header rows + provider row + one row per window + blank separators.

Tests:
- Open loading modal, set result, close.
- Scroll clamps to overflow.
- Closing clears `pending_usage_request_id`; a later worker result is ignored.

## Command Registration

### Modify `src/commands/mod.rs`

Before:
```rust
pub enum BuiltInCommand { ... Models, Mcp, ... }
pub const ALL: [Self; 17] = [ ... ];
```

After:
```rust
pub enum BuiltInCommand { ... Models, Usage, Mcp, ... }
pub const ALL: [Self; 18] = [ ... Self::Usage, ... ];
Self::Usage => "usage"
Self::Usage => "show provider usage and quota remaining"
```

Update tests:
- `command_registry_registers_mvp_builtins` expected sorted names includes `"usage"`.
- Add parse assertion for `/usage`.

### Modify `src/tui/input/submit_command.rs`

Add variant:
```rust
Usage(Option<&'a str>),
```

Mapping:
```rust
BuiltInCommand::Usage => TuiSubmitCommand::Usage(arg),

`requires_idle()` returns true for Usage. `active_run_error()` message:
```rust
"wait for the active run to finish before opening usage"
```

Update test-only exhaustive helpers in this file: `slash_command_token` returns `/usage`; `unsupported_slash_command` treats `TuiSubmitCommand::Usage(_)` as supported.

### Modify `src/shell/mod.rs`

In `handle_builtin` exhaustive match:
```rust
BuiltInCommand::Usage => anyhow::bail!("/usage is only available in Mission Control TUI"),
```

Update shell tests:
- `line_handler_supports_parity_slash_commands` includes `/usage`.
- Add shell TUI-only test like `/models`.

## TUI State + Event Flow

### Modify `src/tui/state/mod.rs`

Add request id field near `pending_model_catalog_request_id`:

```rust
pub(crate) pending_usage_request_id: Option<u64>,
```

Initialize default to `None` through existing derived/default constructor path.

### Modify `src/tui/mod.rs`

Add module:
```rust
pub(crate) mod usage;
```

Add event:
```rust
UsageLoaded {
    request_id: u64,
    result: crate::tui::usage::UsageLoadResult,
},
```

## Submit Worker Flow

### Modify `src/tui/controller/app/submit.rs`

Add command arm before prompt execution:

```rust
TuiSubmitCommand::Usage(Some(_)) => {
    ui_state.status = "usage: /usage".to_string();
    return false;
}
TuiSubmitCommand::Usage(None) => {
    self.open_usage_modal(ui_state);
    return false;
}
```

Implement helper on `MissionControlApp` in same file or `src/tui/controller/app/modals.rs` if existing modal helpers live there:

```rust
fn open_usage_modal(&mut self, ui_state: &mut state::MissionControlState) {
    let request_id = next_tui_request_id(); // use existing request-id helper/pattern from models; if no shared helper, add AtomicU64 local beside existing one.
    ui_state.pending_usage_request_id = Some(request_id);
    ui_state.open_usage_modal_loading();
    ui_state.status = "loading provider usage…".to_string();
    let sender = self.events.clone();
    thread::spawn(move || {
        let result = crate::tui::usage::load_usage();
        let _ = send_critical(&sender, TuiEvent::UsageLoaded { request_id, result });
    });
}
```

Use exact existing request-id pattern from `open_models_modal` implementation. Do not reuse model-catalog request id field.

Worker sequence diagram:

```text
User submits /usage
  -> submit parses TuiSubmitCommand::Usage(None)
  -> state.pending_usage_request_id = N
  -> state.open_usage_modal_loading()
  -> spawn std::thread
      -> usage::load_usage()
          -> Command::new("quota-axi").arg("--json")
          -> run_bounded_child_process
          -> parse stdout / map MissingCli / Error
      -> send TuiEvent::UsageLoaded { request_id: N, result }
  -> UI loop keeps rendering loading modal
  -> drain receives UsageLoaded
      -> if request id stale: ignore
      -> clear pending id
      -> state.set_usage_modal_result(result)
      -> state.status = loaded/missing/error message
```

## Drain Handling

### Modify `src/tui/controller/drain.rs`

Add to `DrainResult`:
```rust
pub(crate) usage_loaded: Vec<(u64, crate::tui::usage::UsageLoadResult)>,
```

Update `PartialEq` to compare length or full vector if `UsageLoadResult: PartialEq`.

Add event branch:

```rust
TuiEvent::UsageLoaded { request_id, result: usage_result } => {
    if state.pending_usage_request_id != Some(request_id) || !state.usage_modal_visible() {
        return;
    }
    state.pending_usage_request_id = None;
    let status = match &usage_result {
        UsageLoadResult::Loaded(report) if report.providers.is_empty() => "no provider usage data available",
        UsageLoadResult::Loaded(_) => "provider usage loaded",
        UsageLoadResult::MissingCli => "quota-axi is not installed",
        UsageLoadResult::Error(_) => "failed to load provider usage",
    };
    state.set_usage_modal_result(usage_result.clone());
    state.status = status.to_string();
    result.usage_loaded.push((request_id, usage_result));
}
```

Set `result.changed = true` through existing tail assignment.

## Modal Rendering

### New file `src/tui/render/modals/usage.rs`

Expose:

```rust
pub(crate) fn usage_modal_text_area(area: Rect) -> Option<Rect>;
pub(in crate::tui::render) fn draw_usage_modal(frame: &mut Frame<'_>, area: Rect, state: &MissionControlState);
```

Modal spec:
```rust
const USAGE_MODAL: ModalSpec = ModalSpec {
    min_width: 24,
    min_height: 8,
    width_ratio: (9, 10),
    height: ModalHeight::Ratio(4, 5),
};
```

Layout:
- Title: `Usage`.
- First line hotkeys: `[Esc]/[q] close • [Up]/[Down] scroll • [PgUp]/[PgDn] page`.
- Body starts below hotkeys.
- Loading: `Loading provider usage…`.
- Missing CLI: show install instructions from `QUOTA_AXI_INSTALL_INSTRUCTIONS`.
- Error: `Could not load usage: <message>` and optional `quota-axi --json` hint.
- Loaded empty: `No provider usage data available. Run provider login/setup commands, then rerun /usage.` Include `help` lines if present.
- Loaded rows:
  - Header: `Generated: <generatedAt>` if present.
  - Provider line: `<label>  plan:<plan>  source:<source>  status:<status>`; muted if status not `fresh`.
  - Each window uses two render rows if enough height:
    1. `<window label>  <percentRemaining>% remaining  resets <resetText|resetsAt|unknown>  $spent/$limit`.
    2. Gauge bar.
  - If vertical space limited, scrolling exposes all rows.

Percentage bar decision: use Ratatui `Gauge`.
- Justification: Ratatui 0.30 already installed; `Gauge` is built-in, no dependency; accessible label can include numeric percentage; avoids hand-rolled Unicode width/truncation bugs for bars.
- Render each window gauge with `Gauge::default().gauge_style(style).ratio((f64::from(percent_remaining_basis_points.min(10_000)) / 10_000.0))`.
- Gauge label: format basis points as one decimal where useful, e.g. `57.5% remaining`.
- Color/style guidance:
  - >= 50% remaining: normal pane/green style.
  - 20..50: muted/yellow-like if theme has warning; otherwise `MATRIX_GREEN.muted(false)`.
  - < 20: error style if available (`transcript_error_body`) or high-intensity dim.
- Do not introduce new theme fields unless existing ones cannot express low quota. Prefer existing styles.

Implementation detail for scrolling with multi-row widgets:
- Build `Vec<UsageRenderRow>` where each item is either Text(Line) or Gauge(UsageGaugeRow).
- Apply `skip(scroll).take(body.height as usize)` before rendering rows.
- Each render row height = 1. This makes scroll math exact.
- Do not use `ratatui-cheese::List`; not needed because no selection/pagination. Skill loaded, but built-in widgets are sufficient.

### Modify `src/tui/render/modals/mod.rs`

Add:
```rust
pub(super) mod usage;
pub(super) use usage::draw_usage_modal;
pub(crate) use usage::usage_modal_text_area;
```

### Modify `src/tui/render/mod.rs`

Export viewport helper:
```rust
usage_modal_text_area,
```

Draw chain: add `modals::draw_usage_modal(frame, frame.area(), state);` after models or before pickers. Put it with other full modals before small pickers, e.g. after `draw_models_modal`.

## Input Handling

### Modify `src/tui/input/mod.rs`

Add viewport field:
```rust
pub(crate) usage_modal: Option<SystemPromptViewport>,
```

Default uses existing default because same scroll semantics as system prompt.

In `prompt_accepts_paste`, add `&& !state.usage_modal_visible()`.

In `handle_key_inner_at`, compute:
```rust
let usage_modal_viewport = viewports.usage_modal.unwrap_or(DEFAULT_SYSTEM_PROMPT_VIEWPORT).safe();
```

Pass through `ModalKeyViewports`.

### Modify `src/tui/input/modal.rs`

Add field:
```rust
pub(super) usage_modal: SystemPromptViewport,
```

Priority chain: check `usage_modal_visible()` near other content modals, before system prompt/rewind.

Handler:

```rust
fn handle_usage_modal_key(key: KeyEvent, state: &mut MissionControlState, viewport: SystemPromptViewport) -> InputAction {
    match (key.code, key.modifiers) {
        (KeyCode::Esc | KeyCode::Char('q'), KeyModifiers::NONE) => { state.close_usage_modal(); }
        (KeyCode::Up, KeyModifiers::NONE | KeyModifiers::ALT) => { state.scroll_usage_up_by(1, viewport.visible_rows, viewport.wrap_width); }
        (KeyCode::Down, KeyModifiers::NONE | KeyModifiers::ALT) => { state.scroll_usage_down_by(1, viewport.visible_rows, viewport.wrap_width); }
        (KeyCode::PageUp, KeyModifiers::NONE) => { state.scroll_usage_up_by(viewport.visible_rows, viewport.visible_rows, viewport.wrap_width); }
        (KeyCode::PageDown, KeyModifiers::NONE) => { state.scroll_usage_down_by(viewport.visible_rows, viewport.visible_rows, viewport.wrap_width); }
        (KeyCode::Home, KeyModifiers::NONE) => { state.scroll_usage_up_by(u16::MAX, viewport.visible_rows, viewport.wrap_width); }
        (KeyCode::End, KeyModifiers::NONE) => { state.scroll_usage_down_by(u16::MAX, viewport.visible_rows, viewport.wrap_width); }
        _ => {}
    }
    InputAction::None
}
```

### Modify `src/tui/viewports.rs`

Add:
```rust
usage_modal: render::usage_modal_text_area(terminal_area).map(|area| input::SystemPromptViewport {
    visible_rows: area.height.max(1),
    wrap_width: area.width.max(1),
}),
```

## Exit Code Matrix

| Condition | Modal result | Status | Notes |
|---|---|---|---|
| spawn `ErrorKind::NotFound` | `MissingCli` | `quota-axi is not installed` | Show install instructions. |
| exit 127 | `MissingCli` | `quota-axi is not installed` | Covers shell-like not found if ever routed. |
| exit 0 + valid schema v2 | `Loaded(report)` | `provider usage loaded` or no-data status | Filter displayable windows. |
| exit 1 + valid schema v2 | `Loaded(report)` | `provider usage loaded` or no-data status | CLI says all providers failed, but JSON can explain states. |
| exit 1 + invalid JSON | `Error` | failed | Show parse error. |
| exit 2 | `Error` | failed | Usage/argument error; stdout is not JSON. |
| timeout | `Error` | failed | Bounded helper kills process tree. |
| stdout/stderr truncated | `Error` | failed | Avoid partial parse. |
| schemaVersion != 2 | `Error` | failed | Future/old schema incompatible. |
| providers all unavailable/auth_required/no percentage | `Loaded(empty)` | no usage data | User asked providers that show usage only. |

## File-by-File Touch List

1. `src/tui/usage.rs` (new)
   - Add JSON DTOs, display rows, `UsageLoadResult`, `load_usage`, `parse_usage_report`, tests.
   - Uses `serde`, `std::process::{Command, Stdio}`, `crate::tools::process`, `crate::agent::cancellation::AgentCancellation`.

2. `src/tui/mod.rs`
   - Add `pub(crate) mod usage;`.
   - Add `TuiEvent::UsageLoaded` variant.

3. `src/commands/mod.rs`
   - Add `BuiltInCommand::Usage`, ALL count/order, name, description.
   - Update command registry tests.

4. `src/tui/input/submit_command.rs`
   - Add `TuiSubmitCommand::Usage(Option<&'a str>)`.
   - Map from `BuiltInCommand::Usage`; update test-only exhaustive helpers.
   - Mark idle-required.
   - Add active-run error.

5. `src/tui/controller/app/submit.rs` or `src/tui/controller/app/modals.rs`
   - Add `/usage` submit arms.
   - Add `open_usage_modal` worker helper.
   - Use existing request-id pattern.

6. `src/tui/controller/drain.rs`
   - Add drain result storage and `TuiEvent::UsageLoaded` branch.
   - Ignore stale request ids.

7. `src/tui/state/mod.rs`
   - Add `pending_usage_request_id: Option<u64>` to `MissionControlState`.

8. `src/tui/state/modal.rs`
   - Add `UsageModalState`.
   - Add `usage_modal` to `ModalState` and active checks.
   - Add open/set/close/visible/scroll methods and tests.
   - Keep modal state `Eq` by storing basis-point percentages and preformatted money strings, not raw `f64`.

9. `src/tui/render/modals/usage.rs` (new)
   - Draw overlay and rows.
   - Use `Gauge` for percentage bars.
   - Expose text area for viewport.

10. `src/tui/render/modals/mod.rs`
    - Register usage modal module and exports.

11. `src/tui/render/mod.rs`
    - Re-export `usage_modal_text_area`.
    - Add draw call.

12. `src/tui/input/mod.rs`
    - Add usage viewport to `KeyViewports`.
    - Route into modal viewports.
    - Block paste while usage modal active.

13. `src/tui/input/modal.rs`
    - Add usage modal key handler.
    - Esc/q closes; Up/Down/Page/Home/End scroll.

14. `src/tui/viewports.rs`
    - Calculate usage modal viewport from render helper.

15. `src/shell/mod.rs`
    - Add TUI-only `/usage` error and tests.

16. `README.md` and/or `docs/features/*` if slash commands are documented there.
    - Add `/usage` only after source behavior exists.
    - Keep concise: requires `quota-axi` CLI; missing CLI shows install instructions.

## Sequenced Implementation Steps

### Step 1 — Add parse/execution module
What: create `src/tui/usage.rs` with DTOs, `UsageLoadResult`, parser, CLI runner, unit tests.
Where: `src/tui/usage.rs`, `src/tui/mod.rs` module declaration.
Why: isolates external CLI contract and makes JSON behavior testable outside render/controller.
Acceptance criteria:
- Valid schema v2 sample parses.
- Missing percentages are excluded, not treated as 0.
- Auth-required/no-window providers do not appear in `UsageReport.providers`.
- Unsupported schema returns error.
Guardrails:
- No new dependency.
- No provider auth secrets logged or rendered from stderr wholesale.
- Do not call CLI from tests unless behind injectable helper; parser tests are enough.
Verification: `cargo test --quiet tui::usage` or full `cargo test --quiet`.

### Step 2 — Register slash command
What: add `Usage` command enum/registry and TUI submit mapping; shell rejects as TUI-only.
Where: `src/commands/mod.rs`, `src/tui/input/submit_command.rs`, `src/shell/mod.rs`.
Why: makes `/usage` discoverable and routes consistently without shell prompt fallback.
Acceptance criteria:
- `/usage` appears in slash command registry/list.
- Shell `handle_builtin(BuiltInCommand::Usage, None, ...)` returns `/usage is only available in Mission Control TUI`.
- TUI command rejects args with `usage: /usage`.
Guardrails:
- Keep `/setmodel` naming unchanged; do not add aliases.
Verification: relevant unit tests plus `cargo check`.

### Step 3 — Add modal state and request id
What: add `UsageModalState`, state methods, `pending_usage_request_id`.
Where: `src/tui/state/modal.rs`, `src/tui/state/mod.rs`.
Why: renderer/input/drain need explicit state; request id prevents stale worker results overwriting newer modal, and close must clear that request id.
Acceptance criteria:
- Opening usage modal hides autocomplete.
- Closing removes active modal.
- Result update clears loading and resets scroll to 0.
- Scroll methods clamp.
- `ModalState` continues to derive `Eq`; usage data uses Eq-safe fields.
Guardrails:
- Do not serialize modal state into sessions.
- Do not reuse model catalog request id.
- Do not store raw `f64` in `UsageModalState` or any type nested in `ModalState`.
Verification: modal state tests.

### Step 4 — Add event and worker dispatch
What: add `TuiEvent::UsageLoaded`, `/usage` submit arm, worker spawn, drain branch.
Where: `src/tui/mod.rs`, `src/tui/controller/app/submit.rs`, `src/tui/controller/drain.rs`.
Why: keeps UI thread responsive while external CLI runs.
Acceptance criteria:
- Submit opens loading modal immediately.
- Worker sends result through TUI channel.
- Drain ignores stale request ids and results arriving after modal close.
- Missing CLI becomes install-instructions modal.
Guardrails:
- No blocking `Command::output()` on UI thread.
- Use `run_bounded_child_process` or same process-group/stdout/stderr bounded conventions.
- Do not record quota output into session transcript.
Verification: targeted controller/drain tests if existing harness allows; otherwise `cargo check` plus parser tests.

### Step 5 — Render usage modal
What: implement overlay with loading/missing/error/loaded states and Gauge bars.
Where: `src/tui/render/modals/usage.rs`, `src/tui/render/modals/mod.rs`, `src/tui/render/mod.rs`.
Why: user-visible quota summary with percentage bars.
Acceptance criteria:
- Loaded providers show label, plan badge if any, source, status.
- Each displayable window shows label, percent remaining, reset text/time, spent/limit if present.
- Gauge ratio uses `percent_remaining_basis_points / 10_000` clamped to `0..=1`.
- Missing CLI state shows install command.
- Empty report state tells user no provider usage data available.
Guardrails:
- Render code does not spawn processes or mutate state.
- Avoid hand-rolled Unicode bars; use `Gauge`.
- No ratatui-cheese list; no selection needed.
Verification: render snapshot/test backend if existing tests are easy; otherwise manual visual smoke after build.

### Step 6 — Add modal input + viewport
What: add usage viewport and key handling.
Where: `src/tui/input/mod.rs`, `src/tui/input/modal.rs`, `src/tui/viewports.rs`.
Why: modal must be dismissable and scrollable.
Acceptance criteria:
- Esc and q close modal.
- Up/Down scroll one row.
- PgUp/PgDn scroll a page.
- Home/End jump bounds.
- Paste into prompt is ignored while modal active.
Guardrails:
- Preserve existing modal priority order; usage modal should not steal keys when another modal is active above it.
- No mouse-only behavior.
Verification: input unit tests for Esc/q and scroll.

### Step 7 — Docs and cleanup
What: update user-facing slash command docs if present; remove unused imports/exports.
Where: `README.md` and focused feature docs only if slash command list exists.
Why: shipped command should be discoverable outside plan.
Acceptance criteria:
- `/usage` documented with `quota-axi` dependency and missing-CLI behavior.
- No dead imports or unreachable helpers.
Guardrails:
- Do not treat this plan as shipped truth.
- Do not document unverified install command beyond concise example.
Verification: grep docs for slash command list; update only exact list.

## Acceptance Criteria
- `/usage` appears in Mission Control slash command autocomplete/registry with description.
- Running `/usage` while idle opens modal immediately with loading state.
- UI remains responsive while `quota-axi --json` runs.
- Successful quota JSON schemaVersion 2 renders providers with displayable `percentRemaining` windows only.
- Each window shows percentage remaining using Ratatui `Gauge` plus numeric label.
- Reset text/time and spent/limit values render when present.
- Providers with `auth_required`/`unavailable` and no percentage windows are omitted.
- Missing `quota-axi` renders install instructions, not panic/error transcript.
- Exit 1 with valid JSON still renders parsed result.
- Exit 2/non-JSON/schema mismatch/timeouts render an error state in modal.
- Esc and q dismiss modal and clear pending usage request id; scroll keys work.
- Shell `/usage` returns TUI-only error.
- No new dependencies.
- No dead code/imports introduced.

## Risks and Mitigations
- Risk: `quota-axi` output includes valid JSON on exit 1. Mitigation: parse stdout for exit 0 and 1 only.
- Risk: UI freeze from subprocess. Mitigation: spawn worker thread and use bounded process helper.
- Risk: stale worker updates closed/reopened modal. Mitigation: `pending_usage_request_id` gate in drain, modal-visible check, and `close_usage_modal` clearing pending id.
- Risk: hand-rolled bars break Unicode width or small terminals. Mitigation: use Ratatui `Gauge` and numeric labels.
- Risk: external schema changes. Mitigation: require schemaVersion 2 and show clear unsupported-schema error.
- Risk: no data due auth-required providers. Mitigation: empty state explains no usage data and suggests setup/rerun.
- Risk: subprocess hangs or emits huge output. Mitigation: 15s timeout, byte caps, process-group cleanup.
- Risk: leaking sensitive stderr. Mitigation: do not render full stderr; use short generic errors and command hint.

## Verification Plan
Run after implementation:

```bash
cargo fmt --check
cargo check
cargo clippy -- -D warnings
cargo test --quiet
```

Focused checks expected before full suite:
```bash
cargo test --quiet usage
cargo test --quiet command_registry_registers_mvp_builtins
cargo test --quiet line_handler_supports_parity_slash_commands
```

Manual smoke if `quota-axi` installed:
1. Start Mission Control TUI.
2. Submit `/usage`.
3. Confirm loading appears immediately.
4. Confirm modal shows provider rows and percentage bars.
5. Press Down/PageDown, then q; modal scrolls/closes.

Manual missing-CLI smoke:
1. Run Mission Control with PATH excluding quota-axi.
2. Submit `/usage`.
3. Confirm install instructions modal appears and TUI remains usable.

## Ready For Implementation
YES
