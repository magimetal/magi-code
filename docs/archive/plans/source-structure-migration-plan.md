# Source Structure Migration Plan

## Objective and invariants

Restructure Rust source layout while preserving behavior exactly. Migration is move-first, compile-gated, and reviewer-friendly.

**Scope:** one Rust 2024 crate, binary `src/bin/magi-code.rs`, library `magi_code`.

**Public API invariants:** keep `src/lib.rs` public modules `commands`, `config`, `context`, `instructions`, `sessions`, `skills`; keep reexports `ChatMessage`, `MessageRole`, `Usage`, `ThinkingLevel`; keep `run_from_env()` contract.

**Behavior invariants:** CLI flags, slash commands, provider/tool flow, session persistence, rendering, TUI state semantics, and safety limits remain unchanged.

**Standard verification gate for every implementation phase:**
```bash
cargo fmt --check
cargo check --all-targets --all-features
cargo test --all-targets --all-features
cargo clippy --all-targets --all-features -- -D warnings
git diff --check
git diff --stat
```
If baseline gate fails before edits, record exact failures and require each phase to produce no new failures; do not mix stabilization work into restructure phases.

## 1. Baseline discovery

**What:** capture current graph, public surface, behavior entrypoints, and file references before moving code.

**References:** `src/lib.rs`, `src/bin/magi-code.rs`, `src/cli/`, `src/commands/`, `src/agent.rs`, `src/agent_runner.rs`, `src/tools/`, `src/tui/`, `tests/foundation.rs`, nested `AGENTS*.md` files.

**Baseline module graph:**
- Public roots in `src/lib.rs`: `commands`, `config`, `context`, `instructions`, `sessions`, `skills`; reexports `ChatMessage`, `MessageRole`, `Usage`, `ThinkingLevel`; `run_from_env`.
- Private roots: `agent`, `agent_runner`, `cancellation`, `cli`, `compaction`, `hooks`, `login`, `model_catalog`, `output`, `persistence`, `primary_agents`, `providers`, `rendering`, `self_update`, `session_titles`, `shell`, `shell_runtime`, `subagents`, `thinking`, `tool_display`, `tools`, `tui`, `update_check`.
- CLI path: `src/bin/magi-code.rs` -> `magi_code::run_from_env()` -> `cli`.
- CLI flags to preserve: `--update`, `--print`, `--tui`, `--model`, `--provider`, `--api-key`, `--no-session`, `--continue`, `--resume PROMPT`.
- Slash commands to preserve: `login`, `logout`, `compact`, `new`, `model`, `system-prompt`, `skills`, `sessions`, `prune-sessions`, `quit`.
- TUI path: `tui::run_tui`, `TerminalGuard`, bounded channel size `1024`, `MissionControlApp`, display-only `MissionControlState`.

**Discovery commands:**
```bash
find src -maxdepth 3 -type f | sort
rg -n "crate::(agent_runner|cancellation|session_titles|shell_runtime|shell|hooks)\b|mod (agent_runner|cancellation|session_titles|shell_runtime|shell|hooks)\b|pub mod (commands|config|context|instructions|sessions|skills)\b" src tests
rg -n "run_from_env|run_tui|TerminalGuard|MissionControlState|bounded\(1024\)|CommandRegistry|atomic_write|OPENAI_API_KEY|MC_API_KEY|--api-key" src tests README.md docs
```

**Acceptance criteria:** inventory includes every planned source move and deferred item; public API roots and CLI/TUI contracts are listed before edits.

**Guardrails:** no file moves during discovery; no cargo fixes mixed in; no source or doc rewrites outside plan execution phases.

## 2. Baseline verification gate

**What:** establish pre-migration pass/fail state.

**Verification commands:** standard verification gate plus focused public API check:
```bash
cargo test --test foundation --all-features
cargo run --bin magi-code -- --help
```

**Acceptance criteria:** baseline commands pass, or failures are captured with command output and marked pre-existing. Later phases must not introduce new failures.

**Must-not-change:** do not adjust behavior to make baseline pass inside restructure work. If stabilization is required, create separate stabilization task.

## 3. Full module/consolidation inventory

Phase 1 AGENTS sequencing: no deletion. Phase 1 inventories nested guidance and drafts root updates only. Phase 8 updates root `AGENTS.md` and `AGENTS_CUSTOM.MD`, verifies coverage and references, then deletes nested guidance files.

| Current path | Proposed path | Move type | Owning subsystem | Reason | Why behavior-preserving | Expected module declaration changes | Expected import path changes | Visibility risk | Public API risk | CLI/TUI/config/output/persistence risk | Test impact | AGENTS guidance impact | Phase number | Risk level | Rollback approach |
|---|---|---|---|---|---|---|---|---|---|---|---|---|---|---|---|
| `src/commands/mod.rs` | `src/commands/mod.rs` | Keep | Commands | Public command facade already grouped | No code path moves | none | none | Low | Public module stays | CLI slash command behavior must stay | command/foundation tests | none | 3 | Low | no-op |
| `src/login.rs` | `src/login.rs` | Keep explicit | CLI/auth | Command-like but auth-sensitive root helper | Avoids auth behavior churn | none | none | Low | Private root | CLI/auth risk if moved, so keep | login tests/manual auth smoke | preserve auth guidance in root | 3 | Medium | no-op |
| `src/model_catalog.rs` | `src/model_catalog.rs` | Keep explicit | CLI/models | Command-like but shared startup/catalog helper | Avoids provider/model routing churn | none | none | Low | Private root | CLI model selection risk if moved, so keep | CLI model tests/help smoke | preserve model/catalog guidance | 3 | Medium | no-op |
| `src/self_update.rs` | `src/self_update.rs` | Keep explicit | CLI/update | Command-like but update path remains isolated | Avoids user-visible update flag churn | none | none | Low | Private root | CLI `--update` risk if moved, so keep | update flag tests/manual help | preserve update guidance | 3 | Medium | no-op |
| `src/update_check.rs` | `src/update_check.rs` | Keep explicit | CLI/update | Command-like background check remains isolated | Avoids startup/update behavior churn | none | none | Low | Private root | CLI startup/update risk if moved, so keep | update-check tests if present | preserve update guidance | 3 | Medium | no-op |
| `src/shell.rs` | `src/shell/mod.rs` | Move | Shell | Make shell parent namespace | Same code becomes module root | `mod shell;` points at dir mod | `crate::shell` stays for parent APIs | Medium | Private root | shell command safety risk | shell tests | none | 3 | Medium | move file back |
| `src/shell_runtime.rs` | `src/shell/runtime.rs` | Move | Shell | Runtime helper belongs under shell | Import-only namespace change | add `mod runtime` in `shell/mod.rs`; remove root `mod shell_runtime` | `crate::shell_runtime` -> `crate::shell::runtime` | Medium | Private | shell execution guard risk | shell/runtime tests | none | 3 | Medium | move file back and restore imports |
| `src/session_titles.rs` | `src/sessions/titles.rs` | Move | Sessions | Title helper belongs under sessions | Same title code and persistence inputs | add `mod titles` in `sessions/mod.rs`; remove root `mod session_titles` | `crate::session_titles` -> `crate::sessions::titles` | Medium | Keep `sessions` facade stable | persistence/session naming risk | session/foundation tests | none | 3 | Medium | move file back and restore imports |
| `src/sessions/mod.rs` | `src/sessions/mod.rs` | Keep facade | Sessions | Preserve public sessions module | Existing public facade remains | add child `titles` only | internal title imports only | Medium | Public API must not drift | persistence risk from facade edits | foundation/session tests | none | 3 | Medium | revert facade edits |
| `src/persistence.rs` | `src/persistence.rs` | Keep explicit | Persistence | Atomic-write helper is cross-cutting | No move avoids path churn | none | none | Low | Private | persistence/atomic write risk if moved, so keep | persistence/session tests | preserve atomic-write guidance | 3 | High | no-op |
| `src/compaction.rs` | `src/compaction.rs` | Keep explicit | Agent/commands | Command-like but agent-context helper remains root | Avoids prompt/session compaction churn | none | none | Low | Private | CLI compact slash command risk if moved, so keep | compaction tests | none | 3 | Medium | no-op |
| `src/hooks.rs` | `src/hooks/mod.rs` | Move | Hooks | Root helper becomes parent namespace | Same hook execution code | `mod hooks;` points at dir mod | `crate::hooks` parent paths stay where possible | Medium | Private | config/hooks safety risk | hook tests | preserve hook guidance | 3 | Medium | move file back |
| `src/agent.rs` | `src/agent/mod.rs` | Move | Agent | Agent parent already owns children | Same session orchestration code | root `mod agent;` points at dir mod | child/sibling imports become `super` or `crate::agent` | Medium | Private except reexports unaffected | provider/tool/session risk | agent/foundation tests | none | 4 | High | move file back |
| `src/agent_runner.rs` | `src/agent/runner.rs` | Move | Agent | Runner belongs under agent | Same stream runner code | add `pub(crate) mod runner`; remove root `mod agent_runner` | `crate::agent_runner` -> `crate::agent::runner` | Medium | Private | provider stream/tool loop risk | agent runner tests | none | 4 | High | move file back and restore imports |
| `src/cancellation.rs` | `src/agent/cancellation.rs` | Move | Agent | Cancellation belongs under agent flow | Same cancellation code | add `pub(crate) mod cancellation`; remove root `mod cancellation` | `crate::cancellation` -> `crate::agent::cancellation` | Medium | Private | cancellation semantics risk | cancellation tests | none | 4 | Medium | move file back and restore imports |
| `src/agent/tests.rs` | `src/agent/tests.rs` | Keep | Agent tests | Keep classified tests colocated | Assertions unchanged | parent path may shift after `agent/mod.rs` move | update `super` paths only if compile requires | Medium | none | agent behavior coverage | agent tests | none | 4 | Medium | revert test import edits |
| `src/agent/prompt.rs` | `src/agent/prompt.rs` | Keep | Agent | Existing child stays | No semantic change | included by `agent/mod.rs` | imports adjusted only if parent move requires | Low | none | prompt assembly risk only from imports | agent tests | none | 4 | Medium | revert import edits |
| `src/agent/provider_stream.rs` | `src/agent/provider_stream.rs` | Keep | Agent | Existing child stays | No semantic change | included by `agent/mod.rs` | imports adjusted only if parent move requires | Low | none | provider stream risk only from imports | provider/agent tests | none | 4 | High | revert import edits |
| `src/agent/session_persistence.rs` | `src/agent/session_persistence.rs` | Keep | Agent/sessions | Existing child stays | No semantic change | included by `agent/mod.rs` | imports adjusted only if parent move requires | Low | none | persistence payload risk only from imports | session/agent tests | none | 4 | High | revert import edits |
| `src/agent/tool_continuation.rs` | `src/agent/tool_continuation.rs` | Keep | Agent/tools | Existing child stays | No semantic change | included by `agent/mod.rs` | imports adjusted only if parent move requires | Low | none | tool loop risk only from imports | tool continuation tests | none | 4 | High | revert import edits |
| `src/agent/tool_lifecycle.rs` | `src/agent/tool_lifecycle.rs` | Keep | Agent/tools | Existing child stays | No semantic change | included by `agent/mod.rs` | imports adjusted only if parent move requires | Low | none | tool lifecycle risk only from imports | tool lifecycle tests | none | 4 | High | revert import edits |
| `src/agent/turn_state.rs` | `src/agent/turn_state.rs` | Keep | Agent | Existing child stays | No semantic change | included by `agent/mod.rs` | imports adjusted only if parent move requires | Low | none | turn state risk only from imports | agent tests | none | 4 | Medium | revert import edits |
| `src/agent/util.rs` | `src/agent/util.rs` | Keep | Agent | Existing child stays | No semantic change | included by `agent/mod.rs` | imports adjusted only if parent move requires | Low | none | none beyond imports | agent tests | none | 4 | Low | revert import edits |
| `src/tui/render.rs` | `src/tui/render/mod.rs` | Move | TUI render | Render parent namespace | Same render entrypoint | `mod render;` points at dir mod | `super::render` paths remain or become explicit child paths | Medium | Private | TUI output risk | TUI render tests/manual | none | 5 | Medium | move file back |
| `src/tui/render_activity.rs` | `src/tui/render/activity.rs` | Move | TUI render | Group activity rendering | Presentation code unchanged | add `mod activity` under render | `render_activity` -> `render::activity` | Medium | none | TUI activity display risk | render/manual TUI smoke | none | 5 | Medium | move file back |
| `src/tui/render_header.rs` | `src/tui/render/header.rs` | Move | TUI render | Group header rendering | Presentation code unchanged | add `mod header` under render | `render_header` -> `render::header` | Medium | none | TUI header output risk | render/manual TUI smoke | none | 5 | Medium | move file back |
| `src/tui/render_prompt.rs` | `src/tui/render/prompt.rs` | Move | TUI render | Group prompt rendering | Presentation code unchanged | add `mod prompt` under render | `render_prompt` -> `render::prompt` | Medium | none | TUI prompt output risk | render/manual TUI smoke | none | 5 | Medium | move file back |
| `src/tui/render_transcript.rs` | `src/tui/render/transcript.rs` | Move | TUI render | Group transcript rendering | Presentation code unchanged | add `mod transcript` under render | `render_transcript` -> `render::transcript` | Medium | none | TUI transcript output risk | render/manual TUI smoke | none | 5 | Medium | move file back |
| `src/tui/layout.rs` | `src/tui/render/layout.rs` | Optional move | TUI render/layout | Layout may belong with render | Move only after import-only diff | add `mod layout` under render if moved | `tui::layout` -> `tui::render::layout` | Medium | none | TUI layout/resize risk | render/manual resize smoke | none | 5 | Medium | move back or defer |
| `src/tui/theme.rs` | `src/tui/render/theme.rs` | Optional move | TUI render/theme | Theme may belong with render | Move only after import-only diff | add `mod theme` under render if moved | `tui::theme` -> `tui::render::theme` | Medium | none | TUI color/style risk | render/manual smoke | none | 5 | Medium | move back or defer |
| `src/tui/effects.rs` | `src/tui/render/effects.rs` | Optional move | TUI render/effects | Effects may belong with render | Move only after import-only diff | add `mod effects` under render if moved | `tui::effects` -> `tui::render::effects` | Medium | none | TUI effects timing risk | effects/manual smoke | none | 5 | Medium | move back or defer |
| `src/tui/toast.rs` | `src/tui/toast.rs` | Defer | TUI notifications | Toast ownership may span state/render | No change avoids timing churn | none | none | Low | none | TUI toast timing risk if moved, so defer | toast/manual smoke | none | 5 | Low | no-op |
| `src/tui/state.rs` | `src/tui/state/mod.rs` | Move | TUI state | State parent already has children | Same reducer/state code | `mod state;` points at dir mod | state child imports become `super` as needed | Medium | Private | TUI display-only state risk | state tests/manual | none | 6 | High | move file back |
| `src/tui/state/activity_state.rs` | `src/tui/state/activity_state.rs` | Keep | TUI state | Existing child stays | No semantic change | included by `state/mod.rs` | imports adjusted only if parent move requires | Low | none | activity state risk only from imports | state tests | none | 6 | Medium | revert import edits |
| `src/tui/state/modal.rs` | `src/tui/state/modal.rs` | Keep | TUI state | Existing child stays | No semantic change | included by `state/mod.rs` | imports adjusted only if parent move requires | Low | none | modal state risk only from imports | state tests/manual modal | none | 6 | Medium | revert import edits |
| `src/tui/state/primary_agent_state.rs` | `src/tui/state/primary_agent_state.rs` | Keep | TUI state | Existing child stays | No semantic change | included by `state/mod.rs` | imports adjusted only if parent move requires | Low | none | primary-agent state risk only from imports | state tests | none | 6 | Medium | revert import edits |
| `src/tui/state/prompt_state.rs` | `src/tui/state/prompt_state.rs` | Keep | TUI state | Existing child stays | No semantic change | included by `state/mod.rs` | imports adjusted only if parent move requires | Low | none | prompt state risk only from imports | input/state tests | none | 6 | Medium | revert import edits |
| `src/tui/state/transcript_state.rs` | `src/tui/state/transcript_state.rs` | Keep | TUI state | Existing child stays | No semantic change | included by `state/mod.rs` | imports adjusted only if parent move requires | Low | none | transcript state risk only from imports | state/render tests | none | 6 | Medium | revert import edits |
| `src/tui/input.rs` | `src/tui/input/mod.rs` | Move | TUI input | Input parent namespace | Same input dispatch code | `mod input;` points at dir mod | input helper imports become `input::*` or child paths | Medium | Private | key/input behavior risk | input tests/manual | none | 6 | High | move file back |
| `src/tui/input_modal.rs` | `src/tui/input/modal.rs` | Move | TUI input | Modal input under input | Same modal code | add `mod modal` under input | `input_modal` -> `input::modal` | Medium | none | modal behavior risk | modal/manual smoke | none | 6 | Medium | move file back |
| `src/tui/keybindings.rs` | `src/tui/input/keybindings.rs` | Move | TUI input | Keybindings under input | Same key map code | add `mod keybindings` under input | `keybindings` -> `input::keybindings` | Medium | none | keybinding behavior risk | keybinding/manual smoke | none | 6 | High | move file back |
| `src/tui/mouse.rs` | `src/tui/input/mouse.rs` | Move | TUI input | Mouse input under input | Same mouse code | add `mod mouse` under input | `mouse` -> `input::mouse` | Medium | none | mouse selection risk | mouse/manual smoke | none | 6 | Medium | move file back |
| `src/tui/clipboard.rs` | `src/tui/input/clipboard.rs` | Move | TUI input | Clipboard under input | Same clipboard code | add `mod clipboard` under input | `clipboard` -> `input::clipboard` | Medium | none | clipboard behavior risk | clipboard/manual smoke | none | 6 | Medium | move file back |
| `src/tui/selection.rs` | `src/tui/input/selection.rs` | Move | TUI input | Selection under input | Same selection code | add `mod selection` under input | `selection` -> `input::selection` | Medium | none | selection behavior risk | selection/manual smoke | none | 6 | Medium | move file back |
| `src/tui/autocomplete.rs` | `src/tui/input/autocomplete.rs` | Move | TUI input | Autocomplete under input | Same autocomplete code | add `mod autocomplete` under input | `autocomplete` -> `input::autocomplete` | Medium | none | autocomplete result risk | autocomplete tests/manual | none | 6 | Medium | move file back |
| `src/tui/autocomplete_sources.rs` | `src/tui/input/autocomplete_sources.rs` | Move | TUI input | Autocomplete sources under input | Same source code | add `mod autocomplete_sources` under input | `autocomplete_sources` -> `input::autocomplete_sources` | Medium | none | autocomplete source risk | autocomplete tests/manual | none | 6 | Medium | move file back |
| `src/tui/submit_command.rs` | `src/tui/input/submit_command.rs` | Move | TUI input | Command submission is input action | Same submission code | add `mod submit_command` under input | `submit_command` -> `input::submit_command` | Medium | none | command submission risk | input/command tests/manual | none | 6 | High | move file back |
| `src/tui/events.rs` | `src/tui/events/mod.rs` | Move | TUI events | Event parent namespace | Same event definitions | `mod events;` points at dir mod | event imports stay or become child paths | Medium | Private | event ordering risk | event tests/manual | none | 6 | High | move file back |
| `src/tui/event_delivery.rs` | `src/tui/events/delivery.rs` | Move | TUI events | Delivery belongs under events | Same delivery code | add `mod delivery` under events | `event_delivery` -> `events::delivery` | Medium | none | event delivery/order risk | event delivery tests/manual | none | 6 | High | move file back |
| `src/tui/session_commands.rs` | `src/tui/sessions/commands.rs` | Optional defer | TUI sessions | Session commands may deserve namespace | Optional only after stable gate | add `mod sessions` if moved | `session_commands` -> `sessions::commands` | Medium | none | session command risk | session command tests/manual | none | 6 | Medium | move back or defer |
| `src/tui/session_history.rs` | `src/tui/sessions/history.rs` | Optional defer | TUI sessions | Session history may deserve namespace | Optional only after stable gate | add `mod sessions` if moved | `session_history` -> `sessions::history` | Medium | none | session history risk | history/manual smoke | none | 6 | Medium | move back or defer |
| `src/tui/primary_agent_startup.rs` | `src/tui/screens/primary_agent_startup.rs` | Optional defer | TUI screens | Startup screen may deserve namespace | Optional only after stable gate | add `mod screens` if moved | `primary_agent_startup` -> `screens::primary_agent_startup` | Medium | none | startup screen risk | startup/manual smoke | none | 6 | Medium | move back or defer |
| `src/tui/terminal.rs` | `src/tui/terminal.rs` | Defer | TUI runtime | Terminal guard is runtime-sensitive | No move avoids lifecycle churn | none | none | Low | none | terminal lifecycle risk if moved, so defer | TUI startup/quit smoke | none | 6 | High | no-op |
| `src/tui/worker.rs` | `src/tui/worker.rs` | Defer | TUI runtime | Worker is threading/event-sensitive | No move avoids concurrency churn | none | none | Low | none | worker/channel risk if moved, so defer | worker/event tests/manual | none | 6 | High | no-op |
| `src/tui/activity.rs` | `src/tui/activity.rs` | Defer | TUI model/view | Ownership unclear between state/render | No change avoids semantic churn | none | none | Low | none | TUI activity risk if moved | activity tests/manual | none | 6 | Low | no-op |
| `src/tui/prompt.rs` | `src/tui/prompt.rs` | Defer | TUI model/view | Ownership unclear between input/render | No change avoids semantic churn | none | none | Low | none | TUI prompt risk if moved | prompt tests/manual | none | 6 | Low | no-op |
| `src/tui/transcript.rs` | `src/tui/transcript.rs` | Defer | TUI model/view | Ownership unclear between state/render | No change avoids semantic churn | none | none | Low | none | transcript risk if moved | transcript/render tests | none | 6 | Low | no-op |
| `tests/foundation.rs` | `tests/foundation.rs` | Keep | Tests | Public API contract remains integration-level | Assertions unchanged | none | none | Low | Public API coverage retained | none | foundation test | none | 7 | Low | no-op |
| `README.md` and `docs/**/*.md` path refs | same files updated | Update refs | Docs | Match moved source paths | Path-only docs update | none | none | Low | none | doc examples must keep CLI semantics | docs grep | none | 9 | Low | revert docs edits |
| `AGENTS.md` | `AGENTS.md` | Update then keep | Guidance | Root becomes sole generated guidance | Guidance only, no runtime effect | none | none | Low | none | safety guidance affects future edits | reread and rg refs | Phase 1 drafts, Phase 8 finalizes | 1 and 8 | Medium | revert root guidance edit |
| `AGENTS_CUSTOM.MD` | `AGENTS_CUSTOM.MD` | Update if needed then keep | Guidance | Root custom constraints stay | Guidance only, no runtime effect | none | none | Low | none | binary naming guidance preserved | reread and rg refs | Phase 1 drafts, Phase 8 finalizes | 1 and 8 | Medium | revert custom guidance edit |
| `docs/AGENTS.md` | delete after root coverage | Delete | Guidance | Collapse nested docs guidance | Root carries valid non-generated rules first | none | none | Low | none | docs governance guidance risk | rg stale refs | inventory only in Phase 1; delete in Phase 8 | 8 | Medium | restore file from git |
| `src/AGENTS.md` | delete after root coverage | Delete | Guidance | Collapse nested source guidance | Root carries valid non-generated rules first | none | none | Low | none | runtime/public API guidance risk | rg stale refs | inventory only in Phase 1; delete in Phase 8 | 8 | High | restore file from git |
| `src/agent/AGENTS.md` | delete after root coverage | Delete | Guidance | Collapse agent guidance | Root carries stream/tool rules first | none | none | Low | none | agent flow safety guidance risk | rg stale refs | inventory only in Phase 1; delete in Phase 8 | 8 | High | restore file from git |
| `src/cli/AGENTS.md` | delete after root coverage | Delete | Guidance | Collapse CLI guidance | Root carries CLI rules first | none | none | Low | none | CLI flag/update guidance risk | rg stale refs | inventory only in Phase 1; delete in Phase 8 | 8 | High | restore file from git |
| `src/cli/AGENTS_CUSTOM.MD` | delete after root coverage | Delete | Guidance | Collapse CLI custom guidance | Root carries binary naming/custom rules first | none | none | Low | none | CLI alias guidance risk | rg stale refs | inventory only in Phase 1; delete in Phase 8 | 8 | High | restore file from git |
| `src/config/AGENTS.md` | delete after root coverage | Delete | Guidance | Collapse config guidance | Root carries auth/settings rules first | none | none | Low | none | config/auth safety guidance risk | rg stale refs | inventory only in Phase 1; delete in Phase 8 | 8 | High | restore file from git |
| `src/providers/AGENTS.md` | delete after root coverage | Delete | Guidance | Collapse provider guidance | Root carries provider/auth rules first | none | none | Low | none | provider secret/routing guidance risk | rg stale refs | inventory only in Phase 1; delete in Phase 8 | 8 | High | restore file from git |
| `src/providers/AGENTS_CUSTOM.MD` | delete after root coverage | Delete | Guidance | Collapse provider custom guidance | Root carries custom provider rules first | none | none | Low | none | provider auth guidance risk | rg stale refs | inventory only in Phase 1; delete in Phase 8 | 8 | High | restore file from git |
| `src/rendering/AGENTS.md` | delete after root coverage | Delete | Guidance | Collapse rendering guidance | Root carries presentation rules first | none | none | Low | none | output/render guidance risk | rg stale refs | inventory only in Phase 1; delete in Phase 8 | 8 | Medium | restore file from git |
| `src/rendering/AGENTS_CUSTOM.MD` | delete after root coverage | Delete | Guidance | Collapse rendering custom guidance | Root carries custom render rules first | none | none | Low | none | output/render guidance risk | rg stale refs | inventory only in Phase 1; delete in Phase 8 | 8 | Medium | restore file from git |
| `src/tools/AGENTS.md` | delete after root coverage | Delete | Guidance | Collapse tool guidance | Root carries cwd/root safety first | none | none | Low | none | tool safety guidance risk | rg stale refs | inventory only in Phase 1; delete in Phase 8 | 8 | High | restore file from git |
| `src/tools/AGENTS_CUSTOM.MD` | delete after root coverage | Delete | Guidance | Collapse tool custom guidance | Root carries tool limit rules first | none | none | Low | none | tool safety guidance risk | rg stale refs | inventory only in Phase 1; delete in Phase 8 | 8 | High | restore file from git |
| `src/tui/AGENTS.md` | delete after root coverage | Delete | Guidance | Collapse TUI guidance | Root carries display/event rules first | none | none | Low | none | TUI state/event guidance risk | rg stale refs | inventory only in Phase 1; delete in Phase 8 | 8 | High | restore file from git |

### AGENTS consolidation inventory

**Retain:** root `AGENTS.md`, root `AGENTS_CUSTOM.MD`.

**Phase 1 only:** inventory nested guidance and draft root updates. Do not delete nested files in Phase 1.

**Phase 8 deletion candidates after verification:** `docs/AGENTS.md`, `src/AGENTS.md`, `src/agent/AGENTS.md`, `src/cli/AGENTS.md`, `src/cli/AGENTS_CUSTOM.MD`, `src/config/AGENTS.md`, `src/providers/AGENTS.md`, `src/providers/AGENTS_CUSTOM.MD`, `src/rendering/AGENTS.md`, `src/rendering/AGENTS_CUSTOM.MD`, `src/tools/AGENTS.md`, `src/tools/AGENTS_CUSTOM.MD`, `src/tui/AGENTS.md`.

**Move to root before deletion:** blocking runtime; public API tests; atomic writes; agent stream order/tool continuation; CLI print/update/`CommandRegistry`; config/auth/provider safety; rendering presentation-only rule; tool cwd/root safety and limits; TUI display-only state/event semantics; docs governance/secrets.

**Discard:** generated metadata, child-doc links, local file maps, duplicate rules, stale subsystem inventories. Defer full subsystem maps.

## Phase 0 — Plan artifact

- **Goal:** create migration plan only.
- **Exact moves:** none.
- **Logic consolidations:** none.
- **Tests:** none; plan-file verification only.
- **AGENTS changes:** none.
- **Module declarations/import updates:** none.
- **Must-not-change:** source, tests, README, AGENTS files, Cargo metadata.
- **Performance preservation:** no runtime impact.
- **Risk:** plan misses required phase detail.
- **Rollback:** delete or revise `docs/plans/source-structure-migration-plan.md` only.
- **Verification commands:** `test -f docs/plans/source-structure-migration-plan.md`; `rg -n "^## (1|2|3)\.|^## Phase 0|^## Phase 10|AGENTS consolidation inventory|CLI/TUI smoke|Performance preservation" docs/plans/source-structure-migration-plan.md`; `git diff -- docs/plans/source-structure-migration-plan.md | sed -n '1,120p'`.
- **Acceptance:** only plan file changed; required headings and phases present.
- **Manual smoke:** read plan top-to-bottom for executable sequencing.
- **Reviewer notes:** this phase produces no Rust changes.

## Phase 1 — AGENTS consolidation plan

- **Goal:** inventory nested guidance and draft root guidance changes before source moves; Phase 1 has no deletion.
- **Exact moves:** no source moves and no AGENTS deletions. Draft or update root `AGENTS.md`; keep root `AGENTS_CUSTOM.MD`; leave every nested AGENTS file in place until Phase 8.
- **Logic consolidations:** merge guidance only, not code. Preserve safety guidance for runtime, public API, atomic writes, agent flow, CLI, config/auth/provider, rendering, tools, TUI, docs/secrets.
- **Tests:** no Rust tests required beyond standard gate if AGENTS edits are implementation phase; use `rg` to inventory nested AGENTS references for Phase 8.
- **AGENTS changes:** root guidance may be drafted or updated; nested files are inventoried only and not deleted.
- **Module declarations/import updates:** none.
- **Must-not-change:** do not delete nested guidance in Phase 1; do not move generated local maps into root; do not weaken tool cwd/root, auth, provider, event, or public API constraints.
- **Performance preservation:** documentation-only; runtime performance unchanged.
- **Risk:** losing subsystem-specific safety rule if root draft omits nested constraints.
- **Rollback:** revert root AGENTS draft/update; nested files remain untouched.
- **Verification commands:** standard gate; `find . -path './target' -prune -o \( -name 'AGENTS.md' -o -name 'AGENTS_CUSTOM.MD' \) -print | sort`; `rg -n "AGENTS\.md|AGENTS_CUSTOM\.MD" .`; `git diff --check`; `git diff --stat`.
- **Acceptance:** root draft contains all valid project-wide guidance; nested guidance files still exist for Phase 8 comparison.
- **Manual smoke:** reread root AGENTS draft with source-move phases in mind.
- **Reviewer notes:** reviewer should compare nested guidance against root draft, not generated metadata; deletion is Phase 8 only.

## Phase 2 — No-op prep

- **Goal:** prepare mechanical move process with zero semantic change.
- **Exact moves:** none unless adding temporary internal `pub(crate)` module declarations required for later move-only commits; prefer no file changes if avoidable.
- **Logic consolidations:** none.
- **Tests:** confirm current tests and imports before moves.
- **AGENTS changes:** none after Phase 1.
- **Module declarations/import updates:** map each `mod` and `use crate::...` replacement before editing.
- **Must-not-change:** no behavior edits, no formatting churn unrelated to touched files, no public API changes.
- **Performance preservation:** establish current hot-path assumptions: blocking runtime remains sync; TUI channel stays bounded at 1024; render remains presentation-only.
- **Risk:** hidden circular module dependency after move.
- **Rollback:** revert prep commit; no file deletion needed.
- **Verification commands:** standard gate; `cargo test --test foundation --all-features`; import-reference `rg` commands from baseline discovery.
- **Acceptance:** move map is complete and repository state is clean before Phase 3.
- **Manual smoke:** `cargo run --bin magi-code -- --help` output unchanged if command execution is permitted in implementation context.
- **Reviewer notes:** require move-only diffs for later phases wherever possible.

## Phase 3 — Root command/session/shell/hook grouping

- **Goal:** reduce root module clutter for shell/session/hook helpers while preserving public command/session APIs.
- **Exact moves:** `src/shell.rs` -> `src/shell/mod.rs`; `src/shell_runtime.rs` -> `src/shell/runtime.rs`; `src/session_titles.rs` -> `src/sessions/titles.rs`; `src/hooks.rs` -> `src/hooks/mod.rs`; keep `src/commands/mod.rs`; keep `src/sessions/mod.rs` facade; keep `src/compaction.rs` root.
- **Logic consolidations:** expose runtime/title helpers through new parent modules only as needed; defer session facade split and hook child splits.
- **Tests:** foundation public API test; shell/session/hook unit tests; command registry tests if touched.
- **AGENTS changes:** none.
- **Module declarations/import updates:** update `src/lib.rs` private `mod shell_runtime`/`session_titles`/`hooks` declarations to new layout; add `mod runtime` in `shell/mod.rs`; add `mod titles` in `sessions/mod.rs`; replace `crate::shell_runtime` with `crate::shell::runtime`; replace `crate::session_titles` with `crate::sessions::titles`; keep public `sessions` paths stable.
- **Must-not-change:** CLI slash command names, `CommandRegistry`, shell execution guard behavior, session JSONL format, atomic-write usage.
- **Performance preservation:** no extra allocation or process-spawn path changes; session title generation remains same call path.
- **Risk:** accidentally making private shell/session helpers public or changing persistence path.
- **Rollback:** move files back and restore old `mod`/`use` paths.
- **Verification commands:** standard gate; `cargo test --test foundation --all-features`; targeted command/session/shell tests by module name; `rg -n "crate::(shell_runtime|session_titles)\b|mod (shell_runtime|session_titles)\b" src tests` must return no active code refs.
- **Acceptance:** all imports compile; no stale root helper module refs; public API tests pass.
- **Manual smoke:** `magi-code --print` simple prompt path, `--continue`, `--resume PROMPT`, shell-related command path if available in non-destructive fixture.
- **Reviewer notes:** check diff is rename/import-only except necessary module visibility.

## Phase 4 — Agent grouping/test colocation

- **Goal:** group agent orchestration helpers under `agent/` without changing provider stream/tool continuation order.
- **Exact moves:** `src/agent.rs` -> `src/agent/mod.rs`; `src/agent_runner.rs` -> `src/agent/runner.rs`; `src/cancellation.rs` -> `src/agent/cancellation.rs`; keep `src/agent/tests.rs` as child test module until individual tests are classified.
- **Logic consolidations:** parent `agent` owns runner/cancellation namespaces; no merge of runner logic into session state.
- **Tests:** agent-flow tests, provider continuation tests, cancellation tests, `tests/foundation.rs`.
- **AGENTS changes:** none.
- **Module declarations/import updates:** update root declarations; declare `pub(crate) mod runner` and `pub(crate) mod cancellation` as needed in `agent/mod.rs`; replace `crate::agent_runner` with `crate::agent::runner`; replace `crate::cancellation` with `crate::agent::cancellation`.
- **Must-not-change:** prompt assembly order, provider stream event handling, tool-call continuation loop, cancellation semantics, session persistence payload.
- **Performance preservation:** no extra provider turn, thread, channel, clone, or buffering introduced.
- **Risk:** moving runner imports can subtly change visibility or test module paths.
- **Rollback:** move three files back and restore root module declarations/imports.
- **Verification commands:** standard gate; `cargo test agent --all-targets --all-features`; `cargo test --test foundation --all-features`; `rg -n "crate::(agent_runner|cancellation)\b|mod (agent_runner|cancellation)\b" src tests` must return no active code refs.
- **Acceptance:** agent tests pass; provider/tool flow call graph unchanged except module paths.
- **Manual smoke:** non-TUI prompt in print mode, tool-call continuation with safe read-only tool fixture if available, cancellation path if covered by existing harness.
- **Reviewer notes:** inspect for behavioral edits near `run_provider_once_streaming` and `AgentSession`.

## Phase 5 — TUI render/view/widgets

- **Goal:** group TUI rendering code under `tui/render/` while keeping rendering presentation-only.
- **Exact moves:** `src/tui/render.rs` -> `src/tui/render/mod.rs`; `src/tui/render_activity.rs` -> `src/tui/render/activity.rs`; `src/tui/render_header.rs` -> `src/tui/render/header.rs`; `src/tui/render_prompt.rs` -> `src/tui/render/prompt.rs`; `src/tui/render_transcript.rs` -> `src/tui/render/transcript.rs`. Move `layout.rs`, `theme.rs`, `effects.rs` under `render/` only if import-only diff shows no semantic risk. Toast helper move is optional/defer.
- **Logic consolidations:** namespace render helpers; do not merge layout/theme/effects behavior.
- **Tests:** TUI render unit tests/snapshots if present; compile all targets; manual TUI smoke.
- **AGENTS changes:** none.
- **Module declarations/import updates:** update `src/tui/mod.rs` render declarations; add child `mod activity/header/prompt/transcript`; update `super::render_*` imports to `render::*` or explicit child paths.
- **Must-not-change:** transcript content, markdown projection, diff/code rendering, terminal theme values, effects timing, render-only state reads.
- **Performance preservation:** no extra transcript clone, no additional full-screen render pass, no unbounded allocations.
- **Risk:** import cleanup can accidentally alter widget composition order.
- **Rollback:** move render files back and restore old module names/imports.
- **Verification commands:** standard gate; targeted TUI render tests by module name; `rg -n "render_(activity|header|prompt|transcript)" src/tui` must show no stale module refs.
- **Acceptance:** TUI compiles; render output behavior unchanged by tests/manual smoke.
- **Manual smoke:** launch `magi-code --tui`, verify header, activity indicator, prompt area, transcript, markdown/code/diff rendering, resize behavior.
- **Reviewer notes:** rendering remains presentation-only; no state mutation added.

## Phase 6 — TUI input/events/state/screens

- **Goal:** group TUI state and input/event plumbing while preserving display-only state and event semantics.
- **Exact moves:** `src/tui/state.rs` -> `src/tui/state/mod.rs`; `src/tui/input.rs` -> `src/tui/input/mod.rs`; move `input_modal.rs`, `keybindings.rs`, `mouse.rs`, `clipboard.rs`, `selection.rs`, `autocomplete.rs`, `autocomplete_sources.rs`, `submit_command.rs` under `src/tui/input/`; `src/tui/events.rs` -> `src/tui/events/mod.rs`; `src/tui/event_delivery.rs` -> `src/tui/events/delivery.rs`. Optional only after move-only pass: `session_commands.rs`/`history.rs` under `tui/sessions/`; `primary_agent_startup.rs` under `tui/screens/primary_agent_startup.rs`; state child renames. Defer terminal/worker runtime moves.
- **Logic consolidations:** none beyond namespace grouping; do not merge event delivery into event definitions.
- **Tests:** TUI state reducer tests, input/keybinding tests, event delivery tests; full all-targets gate.
- **AGENTS changes:** none.
- **Module declarations/import updates:** update `src/tui/mod.rs`; add input/events/state child modules; replace old sibling imports with new child paths; keep external `tui::run_tui` stable.
- **Must-not-change:** `MissionControlState` display-only contract, bounded channel size 1024, event ordering, keybindings, mouse selection, clipboard behavior, autocomplete results, command submission semantics.
- **Performance preservation:** no new unbounded channels, polling loops, allocations per keypress, or extra worker threads.
- **Risk:** state/input move can introduce event-order regressions not caught by compile.
- **Rollback:** move files back and restore module declarations/imports.
- **Verification commands:** standard gate; targeted TUI input/state/event tests; `rg -n "event_delivery|input_modal|autocomplete_sources|submit_command" src/tui` to confirm only intended paths remain.
- **Acceptance:** all TUI tests pass; manual input/event smoke matches baseline.
- **Manual smoke:** launch `--tui`; type prompt; submit command; open modal; use keybindings; mouse select; clipboard paste; autocomplete; quit cleanly.
- **Reviewer notes:** require move-only first commit; optional screens/session grouping only after stable gate.

## Phase 7 — CLI/command test hardening/test relocation

- **Goal:** strengthen behavior-preservation coverage after structural moves.
- **Exact moves:** keep `tests/foundation.rs` as public API integration contract. Relocate only tests whose ownership is now obvious; keep inline tests with moved modules. Keep `src/agent/tests.rs` until individual tests are classified.
- **Logic consolidations:** none in production code; test helpers may move with tests if private and used only there.
- **Tests:** add/adjust tests covering CLI flags and slash command registry if gaps are found.
- **AGENTS changes:** none.
- **Module declarations/import updates:** only `#[cfg(test)] mod tests` paths and test imports.
- **Must-not-change:** no production behavior; no public API drift; no real network/auth assumptions in tests.
- **Performance preservation:** tests should not add slow live-provider or credentialed paths to default suite.
- **Risk:** over-moving tests hides ownership or weakens integration contract.
- **Rollback:** restore tests to previous locations; keep any useful assertions if still valid.
- **Verification commands:** standard gate; `cargo test --test foundation --all-features`; targeted CLI command tests; `cargo run --bin magi-code -- --help`.
- **Acceptance:** foundation remains public API contract; CLI flags and slash commands have explicit coverage or documented existing coverage.
- **Manual smoke:** `--help`, `--print`, `--model`, `--provider`, `--no-session`, `--continue`, `--resume PROMPT`; slash commands `login/logout/compact/new/model/system-prompt/skills/sessions/prune-sessions/quit` through safe paths or documented manual checklist.
- **Reviewer notes:** reject tests that require credentials, live OAuth, or provider network by default.

## Phase 8 — Root AGENTS execution/deletion

- **Goal:** finalize root AGENTS guidance and perform nested AGENTS deletion only after source tree stabilizes.
- **Exact moves:** update root `AGENTS.md` and root `AGENTS_CUSTOM.MD` if Phase 1 drafts need final path corrections; verify root coverage; delete nested AGENTS files listed in inventory only after reference checks pass.
- **Logic consolidations:** none.
- **Tests:** documentation/instruction reference checks; standard gate only to detect accidental source impact.
- **AGENTS changes:** root is sole guidance source after deletion; nested files are removed after verification, not before.
- **Module declarations/import updates:** none.
- **Must-not-change:** do not delete root `AGENTS.md`; do not delete root `AGENTS_CUSTOM.MD`; do not delete unrelated docs; do not remove safety constraints.
- **Performance preservation:** no runtime impact.
- **Risk:** tooling may still reference nested guidance paths.
- **Rollback:** restore deleted nested AGENTS files or update references; revert final root guidance edits if needed.
- **Verification commands:** standard gate; `find . -path './target' -prune -o \( -name 'AGENTS.md' -o -name 'AGENTS_CUSTOM.MD' \) -print | sort`; `rg -n "src/.*/AGENTS|docs/AGENTS|providers/AGENTS|tui/AGENTS|tools/AGENTS|rendering/AGENTS|cli/AGENTS|config/AGENTS|agent/AGENTS" .`.
- **Acceptance:** only root AGENTS files remain; no stale nested guidance refs; root `AGENTS.md` and `AGENTS_CUSTOM.MD` preserve all active constraints.
- **Manual smoke:** read root guidance and confirm all active subsystem constraints remain.
- **Reviewer notes:** compare against Phase 1 inventory; no source files should change.

## Phase 9 — Docs path updates

- **Goal:** update documentation references to new file paths after code moves.
- **Exact moves:** none in source. Update README/docs references only where paths changed.
- **Logic consolidations:** none.
- **Tests:** docs link/path grep; standard gate if docs update touches code snippets.
- **AGENTS changes:** none unless stale AGENTS refs remain from Phase 8.
- **Module declarations/import updates:** none.
- **Must-not-change:** no user-facing command semantics, no invented binary alias, no behavior claims beyond completed moves.
- **Performance preservation:** no runtime impact.
- **Risk:** stale docs send future maintainers to deleted paths.
- **Rollback:** revert docs edits.
- **Verification commands:** standard gate; `rg -n "agent_runner|cancellation|session_titles|shell_runtime|render_activity|render_header|render_prompt|render_transcript|event_delivery|input_modal|autocomplete_sources|submit_command" README.md docs src tests`; `git diff --check`.
- **Acceptance:** docs point to new paths; README still names binary `magi-code` only.
- **Manual smoke:** read README command examples for accuracy.
- **Reviewer notes:** path updates only; no roadmap or architecture expansion.

## Phase 10 — Final consistency pass

- **Goal:** prove migrated tree is behavior-preserving and internally consistent.
- **Exact moves:** none unless fixing stale path/import discovered by verification.
- **Logic consolidations:** none; defer optional splits not already completed.
- **Tests:** full standard gate, targeted moved-area tests, public API foundation.
- **AGENTS changes:** confirm root-only guidance state.
- **Module declarations/import updates:** remove dead declarations/imports/exports created by moves; no public export additions unless already justified and tested.
- **Must-not-change:** no feature work, no broad refactor, no backward-compatibility promises beyond current public API preservation.
- **Performance preservation:** compare final tree against constraints: sync blocking runtime, no extra provider turn, TUI bounded channel 1024, no added unbounded buffers, no render/state mutation coupling, no live credentialed default tests.
- **Risk:** final cleanup accidentally becomes semantic refactor.
- **Rollback:** revert final cleanup hunks individually; do not revert entire migration unless behavior regression is confirmed.
- **Verification commands:** standard gate; `cargo test --test foundation --all-features`; `rg -n "crate::(agent_runner|cancellation|session_titles|shell_runtime)\b|mod (agent_runner|cancellation|session_titles|shell_runtime)\b" src tests`; `find src -maxdepth 3 -type f | sort`; `git diff --check`; `git diff --stat`.
- **Acceptance:** no stale imports/declarations; all gates pass or no-new-failure policy documented; only intended files moved/updated.
- **Manual smoke:** complete CLI/TUI smoke list below.
- **Reviewer notes:** review by phase; confirm move-only commits before logic/test commits.

## CLI/TUI smoke list

**CLI:** `magi-code --help`; `--print`; `--tui`; `--model`; `--provider`; `--api-key` redaction/no logging; `--no-session`; `--continue`; `--resume PROMPT`; slash commands `login`, `logout`, `compact`, `new`, `model`, `system-prompt`, `skills`, `sessions`, `prune-sessions`, `quit` through safe non-secret paths.

**TUI:** startup/quit; prompt typing/submission; transcript rendering; header/activity; modal open/close; keybindings; mouse selection; clipboard paste; autocomplete; resize; cancellation; session list/history if enabled.

## Performance preservation checklist

- Blocking runtime remains synchronous; no async runtime introduced.
- Provider stream order and tool continuation loop unchanged.
- TUI channel remains bounded at 1024; no unbounded event queues.
- `MissionControlState` remains display-only; render code remains presentation-only.
- Atomic writes remain through persistence helpers.
- Tool cwd/root safety and limits unchanged.
- No new default tests require network, OAuth, API keys, or live provider credentials.

## Rollout sequencing

Run phases in order. Each phase should be its own small reviewable diff when practical. If a phase fails verification, stop, revert or fix only that phase, and rerun that phase’s verification before continuing.

## Key assumptions

- Current behavior is the source of truth.
- `tests/foundation.rs` remains public API integration contract.
- Existing inline tests can move with files without changing assertions.
- Optional TUI submoves are allowed only after move-only gates pass.

## Open risks / unknowns

- Some baseline tests may already fail; migration must preserve failure state or split stabilization.
- TUI event-order regressions may need manual smoke beyond compile/test coverage.
- Generated AGENTS tooling may expect nested files until references are removed.
