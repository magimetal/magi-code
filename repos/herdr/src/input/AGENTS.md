<!--THIS IS A GENERATED FILE - DO NOT MODIFY DIRECTLY, FOR MANUAL ADJUSTMENTS UPDATE `../../../../AGENTS_CUSTOM.MD`-->
# ALWAYS READ THESE FILE(S)
- @../../../../AGENTS_CUSTOM.MD

# src/input KNOWLEDGE BASE

## OVERVIEW
Low-level keyboard and mouse models, parsers, and encoders shared by Herdr's app and terminal paths.

## STRUCTURE
- `model.rs`: normalized keys, modifiers, mouse events, and input decisions.
- `parse.rs`: terminal/event parsing into the internal input model.
- `encode.rs`: terminal or protocol byte encoding.
- `mod.rs`: module boundary; mode-specific routing lives under `src/app/input/`.

## WHERE TO LOOK
| Task | Location | Notes |
|------|----------|-------|
| Add a key or modifier | `model.rs`, `parse.rs` | Preserve exact modifier semantics and platform cfgs. |
| Change encoded bytes | `encode.rs`, `src/pane/input.rs` | Check terminal keyboard and mouse protocol behavior together. |
| Change app action routing | `src/app/input/` | This module supplies events; app modes own decisions. |

## CONVENTIONS
- Normalize raw events once, then pass typed input rather than reparsing bytes in UI code.
- Keep prefix, direct, paste, mouse-reporting, and alternate-scroll decisions explicit.
- Preserve coordinate bases and terminal size assumptions at the encoding boundary.
- Add focused tests for exact modifiers, platform-specific keys, mouse coordinates, and malformed input.

## ANTI-PATTERNS (THIS PROJECT)
- Do not guess hit-test coordinates in this low-level layer.
- Do not silently broaden modifier matching or conflate app-owned clicks with pane forwarding.
- Do not place terminal parser or agent-detection policy here.
- Do not use target-only APIs without compile-gated implementations.
