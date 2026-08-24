<!--THIS IS A GENERATED FILE - DO NOT MODIFY DIRECTLY, FOR MANUAL ADJUSTMENTS UPDATE `../../../../AGENTS_CUSTOM.MD`-->
# src/detect

## OVERVIEW
Process-name and terminal-tail detection for the supported AI agents, producing fallback state and screen-signal metadata.

## STRUCTURE
- `mod.rs`: `Agent`, `AgentState`, process identification, tail extraction, and shared detection policy.
- `agents/`: one detector module per supported agent; see its child guide.

## WHERE TO LOOK
| Task | Location | Notes |
|------|----------|-------|
| Add or rename an agent | `mod.rs`, `agents/mod.rs` | Update enum, labels, process aliases, dispatch, and tests together. |
| Change shared evidence helpers | `mod.rs` | Keep bottom-buffer and line-normalization behavior narrow. |
| Change one agent's UI patterns | `agents/<agent>.rs` | Encode the agent's visible controls as explicit gates. |
| Change status arbitration | `src/terminal/state.rs`, `src/pane/agent_detection.rs` | Detection is one input; it is not the final authority. |

## CONVENTIONS
- Detection receives a live bottom-of-buffer screen snapshot plus process evidence; it must not inspect parser internals or viewport state.
- `AgentDetection` separates fallback state from `skip_state_update`, `visible_blocker`, and `visible_working` signals.
- Use explicit AND/OR gates for stable UI controls, with negative guards for transcript/history viewers.
- Verify changes with `herdr pane read --source recent --format text`; use `--format ansi` when styling or alternate-screen behavior matters.
- Add focused fixtures/tests for positive matches, near misses, stale scrollback, and user-scrolled content.

## ANTI-PATTERNS (THIS PROJECT)
- Do not match arbitrary words anywhere in the whole pane or scrollback.
- Do not use the user's visible viewport as agent status evidence; users can scroll it.
- Do not let weak prompt-like text become a strong visible blocker that overrides hook authority.
- Do not clear an identified agent on one transient miss; preserve the confirmation/recheck policy.
