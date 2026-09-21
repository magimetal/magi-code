# /tools Modal Implementation Plan

## Objective
Add `/tools` Mission Control command that opens toggle-list modal for session-level enable/disable of all available tools: 12 built-ins plus MCP qualified tools. Disabled tools must be hidden from next provider request and rejected at dispatch.

## Documentation Decisions
- PRD: skipped. Custodian specified `DOCUMENTATION: none`; plan-only task.
- RFC: skipped. Custodian approved session-only design; no open proposal.
- ADR: skipped. Feature stays inside existing command/TUI/tool/provider architecture; no new persistence/dependency/schema.

## Evidence
- Observed: slash commands: `src/commands/mod.rs`; TUI mapping: `src/tui/input/submit_command.rs`; submit dispatch: `src/tui/controller/app/submit.rs`; shell fallback: `src/shell/mod.rs::handle_builtin()`.
- Observed: modal pattern exists for `/skills` and `/mcp` in `src/tui/state/modal.rs`, `src/tui/render/mod.rs`, `src/tui/input/modal.rs`, `src/tui/input/mod.rs`, `src/tui/controller/app/modals.rs`, `src/tui/viewports.rs`.
- Observed: built-in tools: `MVP_TOOL_CAPABILITIES` and `ToolCapability::canonical_name()` in `src/tools/capability.rs`.
- Observed: MCP tools: `McpManager::list_tool_definitions()` returns qualified `mcp__server__tool` names in `src/mcp/manager.rs`.
- Observed: `ToolRuntime` is created per run in `src/agent/runner.rs`, including `run_provider_once_streaming_inner()` and `run_bash_mode_once()`.
- Observed: provider body builders check `request.tools_enabled()` and add tool fields in `src/providers/openai/bodies.rs` and `src/providers/anthropic.rs`.

## Core Design
Session disabled-tool state must not live only inside one `ToolRuntime`, because Mission Control creates a fresh runtime per prompt worker. Use shared session state and inject it into each runtime.

```rust
Arc<Mutex<HashSet<String>>>
```

Owner:
- `MissionControlApp` owns session disabled set for Mission Control.
- `ProviderRunOptions` carries `disabled_tools: Option<Arc<Mutex<HashSet<String>>>>` into each provider/bash run.
- `ToolRuntime` stores same `Arc` and enforces policy for provider filtering and dispatch.

Key format:
- built-ins: canonical provider/dispatch name (`bash`, not `shell`)
- MCP: qualified name (`mcp__server__tool`)

No persistence:
- Do not write `settings.json`.
- Do not write session JSONL.
- Do not mutate MCP server settings/routes.

MCP inventory for modal:
- Preferred: build a temporary/snapshot `McpManager` at open time only if no session manager exists? Risk: duplicate MCP server processes.
- Better implementation: add a lightweight session MCP tool inventory cache in `MissionControlApp` updated after each run from runtime/MCP definitions, and on `/tools` open list built-ins + last known/current runtime MCP tools. If exact “current available” is required before first prompt, explicitly initialize a TUI-owned `McpManager` once and pass same manager into run runtimes.
- Plan chooses TUI-owned MCP manager only if needed for exact first-open MCP listing; otherwise last-known inventory is insufficient for requirement. Therefore add `MissionControlApp.mcp: Option<Arc<Mutex<McpManager>>>`, initialized from settings in `MissionControlApp::new()` when enabled servers exist, and pass it into `ProviderRunOptions`/`ToolRuntime` so no duplicate MCP server processes spawn.

## Implementation Tasks

### 1. Session availability state
What: add shared disabled state and optional shared MCP manager.
Where:
- `src/tui/controller/app/mod.rs`: fields on `MissionControlApp`:
  - `disabled_tools: Arc<Mutex<HashSet<String>>>`
  - `mcp: Option<Arc<Mutex<McpManager>>>`
- `MissionControlApp::new()`: initialize disabled set empty; initialize MCP manager from config settings once when MCP servers configured.
- `src/agent/runner.rs`: add `disabled_tools` and `mcp` to `ProviderRunOptions`.
Why: toggles survive across prompts and MCP inventory can be listed at idle without spawning per-modal managers.
Acceptance:
- two sequential runs share disabled set.
- `/tools` can list MCP tools before first prompt when MCP connects.
Guardrails:
- Do not start duplicate MCP managers per modal.
- Lock errors must fail closed or show diagnostic; never silently re-enable tools.
Verification:
- unit/integration test constructs two runtimes from same `Arc`; second sees disabled tool.

### 2. `ToolRuntime` policy surface
What: make runtime consume shared disabled set and shared MCP manager.
Where:
- `src/tools/runtime.rs`
  - add `disabled_tools: Arc<Mutex<HashSet<String>>>`
  - add constructor/withers: `with_disabled_tools(...)`, `with_mcp_manager(...)` or extend `new_with_full_settings` minimally.
  - clone `disabled_tools` in `clone_for_cwd_with_subagent_depth()`.
  - methods: `set_tool_enabled`, `disabled_tool_names`, `is_tool_disabled`, `canonical_disabled_key`.
Why: runtime remains enforcement surface for provider definitions and dispatch.
Acceptance:
- disabling `shell` canonicalizes to `bash`.
- unknown non-MCP names rejected.
- MCP names accepted only when listed by manager or marked stale-disabled from existing set.
Guardrails:
- Never hold disabled lock while executing tool or holding MCP lock longer than needed.
Verification:
- focused runtime tests.

### 3. System prompt tool-list filtering
What: keep provider-visible textual tool docs aligned with enabled schemas.
Where:
- `src/agent/prompt.rs`: change `render_tools_list()` to accept disabled built-in names and skip disabled capabilities.
- `src/agent/mod.rs` / `src/agent/runner.rs`: thread disabled set into agent construction before system prompt is built.
- `src/agent/runner.rs`: ensure `parallel_subagents` prompt/profile advertising uses same availability predicate as schema (`depth allowed && !disabled`).
Why: disabled tools must not remain advertised in provider-visible system prompt after schema filtering.
Acceptance:
- disabling `bash` removes bash schema and bash tool documentation from next provider request prompt.
- disabling `parallel_subagents` removes schema and subagent capability advertisement.
Guardrails:
- Only filter built-in tool docs; MCP tools are not documented through `{{TOOLS_LIST}}` today.
Verification:
- prompt unit test: disabled built-in absent from rendered system prompt while enabled tools remain.

### 4. Provider definition filtering
What: filter built-ins and MCP tools from provider request.
Where:
- `src/tools/capability.rs`: add non-cached builder accepting disabled set. Keep cached existing functions for empty-disabled fast path.
- `src/tools/runtime.rs`: filter `dynamic_provider_tool_definitions()` by disabled set.
- `src/providers/request.rs`: add disabled set/filtered definitions support and `has_tool_definitions()` helper.
- `src/agent/mod.rs`: pass disabled set from runtime into request in both request builders.
Why: next provider turn omits disabled tools.
Acceptance:
- disabled built-in absent.
- disabled MCP dynamic tool absent.
- `parallel_subagents` included only when depth allows and not disabled.
Guardrails:
- Do not mutate cached static JSON.
- If final filtered list empty, provider bodies must omit tool fields rather than send `tools: []` with `tool_choice: auto`.
Verification:
- provider request/body tests for Codex Responses, custom OpenAI Responses, OpenAI Chat cached path, Anthropic.

### 5. Provider body zero-tool behavior
What: avoid invalid tool metadata when all tools filtered out.
Where:
- `src/providers/openai/bodies.rs`: gate `tools`, `tool_choice`, `parallel_tool_calls` on `request.has_tool_definitions()` not only `tools_enabled()`.
- `src/providers/anthropic.rs`: omit `tools` when filtered definitions empty.
Why: all-tools-disabled session must still send valid prompt requests.
Acceptance:
- all disabled request body has no `tools`, `tool_choice`, `parallel_tool_calls`.
Guardrails:
- Preserve no-disabled request body shape.
Verification:
- exact JSON tests.

### 6. Dispatch enforcement
What: reject disabled calls before execution.
Where:
- `src/tools/dispatch.rs`: after cancellation check, compute disabled key:
  - built-in via `ToolCapability::from_dispatch_name(name).canonical_name()`.
  - MCP exact `mcp__...`.
  - if disabled, return failure `tool disabled for this session: {name}`.
Why: provider hiding is advisory; dispatch is hard boundary.
Acceptance:
- disabled `bash` blocks `bash` and `shell`.
- disabled MCP blocks before `McpManager::call_tool_cancellable()`.
Guardrails:
- cancellation remains first.
- unknown non-disabled tool still returns unknown tool.
Verification:
- dispatch unit tests.

### 7. `/tools` command registration
What: add command.
Where:
- `src/commands/mod.rs`: `BuiltInCommand::Tools`; `ALL` length 13; `name()` = `tools`; description.
- `src/shell/mod.rs`: add `BuiltInCommand::Tools` arm that bails `/tools is only available in Mission Control TUI`.
Why: shared enum must compile for shell and TUI.
Acceptance:
- parser recognizes `/tools`.
- shell prints TUI-only message.
Guardrails:
- No shell implementation.
Verification:
- command and shell builtin tests.

### 8. TUI command mapping
What: route `/tools` to modal.
Where:
- `src/tui/input/submit_command.rs`: add `TuiSubmitCommand::Tools(Option<&str>)`; requires idle; active-run error; parser mapping; test helpers.
- `src/tui/controller/app/submit.rs`: `Tools(Some(_))` => `usage: /tools`; `Tools(None)` => `open_tools_modal`.
Why: arguments handled consistently with `/mcp` and `/sessions`.
Acceptance:
- `/tools` opens when idle.
- `/tools foo` shows usage.
- active run rejected.
Guardrails:
- Do not submit command text as prompt.
Verification:
- TUI submit tests.

### 9. Modal state
What: add tools modal state.
Where:
- `src/tui/state/modal.rs`
  - `ToolToggleRow { name: String, kind: String, enabled: bool }`
  - `ToolsModalState { rows, selected, scroll }`
  - `ModalState.tools_modal`
  - methods: open/close/visible/up/down/toggle/set row enabled.
Why: own UI-only selection/scroll/toggle state.
Acceptance:
- empty rows clamp safely.
- Enter toggles selected row and returns `(name, enabled)`.
Guardrails:
- No persistence/tool execution here.
Verification:
- state unit tests.

### 10. Modal render
What: draw modal.
Where:
- `src/tui/render/mod.rs`
  - `tools_modal_list_area()`
  - `draw_tools_modal()`
  - call from `draw()` near skills/MCP.
Why: visible toggle list.
Acceptance:
- rows show `[x] name kind`; selected row highlighted.
Guardrails:
- Reuse `PICKER_MODAL`, `List`, `ListState`; no theme rewrite.
Verification:
- compile; manual TUI smoke.

### 11. Modal input/viewports/actions
What: wire keys.
Where:
- `src/tui/input/mod.rs`: `InputAction::SetToolEnabled`; `KeyViewports.tools_modal`; paste blocked when visible.
- `src/tui/input/modal.rs`: `ModalKeyViewports.tools_modal`; `handle_tools_modal_key`.
- `src/tui/viewports.rs`: compute `tools_modal` viewport.
Why: key lifecycle from modal to controller.
Acceptance:
- Up/Down scroll; Enter returns action; Esc closes; paste ignored.
Guardrails:
- No global keybinding changes.
Verification:
- input unit tests.

### 12. Controller modal operations
What: build rows and apply toggles.
Where:
- `src/tui/controller/app/modals.rs`
  - `open_tools_modal()` builds rows:
    - built-ins from `MVP_TOOL_CAPABILITIES`, kind `built-in`, enabled from disabled set.
    - MCP from shared `self.mcp.lock()?.list_tool_definitions()`, kind `mcp:<server>`.
  - `set_tool_enabled()` calls runtime/shared-state helper and updates status; rollback row on error.
  - `set_mcp_server_enabled()` explicitly reconciles shared MCP manager:
    - preferred: rebuild shared manager after successful `/mcp` toggle while idle, status `takes effect now`;
    - acceptable fallback: keep existing restart semantics and label `/tools` MCP list as current connected session inventory.
- `src/tui/controller/app/mod.rs`: handle `InputAction::SetToolEnabled`.
Why: bridge modal UI to session disabled set.
Acceptance:
- reopening modal reflects toggles.
- MCP lock failure produces status, not panic.
Guardrails:
- Do not write settings; `/mcp` remains server next-run settings modal.
Verification:
- controller tests where constructible; otherwise input+runtime tests and manual TUI.

### 13. Runner integration
What: inject shared state into each run.
Where:
- `src/tui/controller/app/workers.rs` / submit worker creation: include `self.disabled_tools.clone()` and `self.mcp.clone()` in `ProviderRunOptions`.
- `src/cli/interactive.rs` and `src/cli/print.rs`: set `disabled_tools: None`, `mcp: None` for non-TUI paths.
- `src/agent/runner.rs`: apply options when constructing `ToolRuntime` in provider and bash-mode paths.
Why: current per-run runtime must receive session policy.
Acceptance:
- disabling `bash`, then running bash-mode `!pwd`, returns disabled error.
- disabling tool before prompt affects provider request.
Guardrails:
- Non-TUI CLI unchanged unless future command supports it.
Verification:
- runner tests or manual bash-mode check.

## Edge Cases
- MCP disconnects: modal shows manager’s current cached/listed tools; dispatch still returns existing MCP error if connected route fails. Disabled check happens before MCP call.
- MCP tools appear/disappear: manager inventory is snapshot from connection. Reconnect behavior remains out of scope; stale disabled names harmless.
- MCP lock poisoned: show error and omit MCP rows; do not default to enabled provider tools on lock poison.
- `/mcp` changes during session: choose explicit reconciliation. Preferred: rebuild shared manager after `/mcp` toggle while idle and update status to `takes effect now`; acceptable: retain current next-run/restart semantics and make `/tools` label MCP list as current connected session inventory. Do not silently diverge.
- `parallel_subagents`: one predicate should combine depth and disabled status. Also avoid advertising subagent capability/prompt when disabled if code currently uses only depth.
- All tools disabled: send provider request without tool fields; dispatch rejects any known disabled tool call.
- Active run: `/tools` requires idle; in-flight request cannot be mutated safely.

## Ordered Steps
1. Add shared disabled set + shared MCP manager fields to `MissionControlApp`; add options to `ProviderRunOptions`.
2. Extend `ToolRuntime` constructors/withers for disabled set and shared MCP manager.
3. Implement runtime disabled-state methods and tests.
4. Add system prompt tool-list filtering so disabled built-ins are not described to provider.
5. Enforce disabled state in dispatch and tests.
6. Add provider filtering in capability/runtime/request; add zero-tool provider body behavior and tests.
7. Thread options from TUI worker creation into provider and bash-mode runtimes; set `None` in CLI paths.
8. Register `BuiltInCommand::Tools`; add shell TUI-only arm.
9. Add TUI submit command mapping and `/tools` argument handling.
10. Add modal state, render, input, viewport, controller open/toggle.
11. Define/reconcile `/mcp` shared manager behavior and update status/tests.
12. Run focused tests; fix compile fallout.
13. Run full verification.
14. Manual TUI smoke with built-in and MCP toggles.

## Testing Strategy
- Prompt: disabled built-in absent from `{{TOOLS_LIST}}` rendered system prompt; disabled `parallel_subagents` not advertised by schema or prompt/profile capability.
- Commands: parser registry includes `/tools`; shell `/tools` TUI-only error.
- TUI input/state: modal opens, navigates, toggles, closes, blocks paste.
- Runtime: shared disabled state across cloned/per-run runtimes; alias canonicalization; lock poison fail-closed path.
- Dispatch: disabled built-in, alias, MCP rejected.
- Provider request/body: disabled built-in and MCP omitted; chat cached path does not bypass filtering; all-tools-disabled omits tool fields.
- Runner: TUI shared disabled set reaches provider run and bash-mode run.
- Manual: `/tools` lists 12 built-ins + MCP; toggle persists within Mission Control session; no settings write.

## Verification Commands
```bash
cargo fmt --check
cargo check
cargo clippy -- -D warnings
cargo test --quiet
cargo run --bin magi-code -- --help
```

## Risks / Unknowns
- Unknown: exact worker file path for `ProviderRunOptions` creation may be in `submit.rs`/`workers.rs`; implementation must search all struct initializers.
- Risk: TUI-owned MCP manager changes MCP lifecycle. Mitigation: reuse same manager in runtimes; do not create per-modal/per-run duplicates.
- Risk: provider zero-tool behavior differs by provider. Mitigation: exact JSON body tests for each provider body builder.

## Acceptance Criteria
- `/tools` command opens modal in Mission Control and is rejected in shell with TUI-only message.
- Modal lists 12 built-ins and connected MCP tools.
- Session-only toggles survive across prompts in same Mission Control app.
- Disabled tools omitted from provider definitions immediately on next request.
- Disabled tools rejected at dispatch, including `shell` alias for `bash` and MCP qualified names.
- No settings/session persistence added.
- Verification commands pass.

## Review Closure
- Plan review verdict: initial `NEEDS_REVISION`; addressed runtime ownership, bash-mode, `/tools` args, focused test command.
- Plan audit verdict: initial `FAIL`, revised `NEEDS_REVISION`; addressed TUI-owned session state/MCP lifecycle, chat cached filtering, zero-tool body, parallel_subagents predicate, shell arm, lock fail-closed behavior, system prompt tool-list filtering, and `/mcp` shared-manager reconciliation requirement.
