<!--THIS IS A GENERATED FILE - DO NOT MODIFY DIRECTLY, FOR MANUAL ADJUSTMENTS UPDATE `../../../../../AGENTS_CUSTOM.MD`-->
# src/detect/agents

## OVERVIEW
Per-agent terminal-tail recognizers dispatched by `agents::detect`.

## STRUCTURE
- One module per supported agent, plus `mod.rs` dispatch and shared visible-state policy.
- Each detector turns narrow terminal-tail evidence into fallback state and signal metadata.

## WHERE TO LOOK
| Task | Location | Notes |
|------|----------|-------|
| Add a detector | `<agent>.rs`, `mod.rs`, `src/detect/mod.rs` | Register module, enum/label, process aliases, and tests together. |
| Change a state pattern | `<agent>.rs` | Keep evidence tied to the bottom screen tail and structural UI. |
| Change hook arbitration | `mod.rs`, `src/terminal/state.rs` | Strong visible signals have explicit arbitration consequences. |
| Reproduce a mismatch | `herdr pane read --source recent --format text` | Capture only the relevant tail; never fixture secrets. |

## CONVENTIONS
- Prefer invariant controls and structural combinations over prose or tool output.
- Encode alternatives explicitly and guard against transcript viewers, recaps, and stale output.
- Keep `visible_blocker` stricter than ordinary fallback `Blocked` detection.
- Test positive and near-miss prompt, working, blocked, and idle screens.

## ANTI-PATTERNS (THIS PROJECT)
- Do not match a single incidental word that can appear in user output.
- Do not inspect the entire pane or couple detection to scroll offset or terminal width without a UI contract.
- Do not silently change detector semantics without updating shared dispatch and focused tests.

## NOTES
Keep detector changes narrow; shared arbitration belongs to `src/detect/` and `src/terminal/state.rs`.
