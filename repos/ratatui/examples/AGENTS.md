<!--THIS IS A GENERATED FILE - DO NOT MODIFY DIRECTLY, FOR MANUAL ADJUSTMENTS UPDATE `../AGENTS_CUSTOM.MD`-->
# examples

Read [`../AGENTS.md`](../AGENTS.md) first.

## OVERVIEW
The top-level examples are independent, application-focused Ratatui packages. They show terminal
setup, event handling, state transitions, and rendering without becoming a shared app framework.

## STRUCTURE
- `apps/*/`: runnable Cargo packages, generally organized around an `App`, event loop, and render
  function.
- `concepts/state/`: focused binaries comparing ownership, mutable, stateful, nested, and lifetime
  patterns.
- `vhs/`: tape sources for terminal demos; rendered media is not source code.
- Widget snippets belong in `ratatui-widgets/examples/`, not here.

## WHERE TO LOOK
| Task | Location | Notes |
|------|----------|-------|
| Add an application pattern | `apps/<name>/src/` | Keep the example package self-contained. |
| Compare state ownership | `concepts/state/src/` | Each binary teaches one variation. |
| Run an app | `cargo run -p <example-package>` | Check its package name in the local `Cargo.toml`. |
| Update demo recordings | `vhs/` and `README.md` | Tapes are instructions for the recording workflow. |
| Add a widget snippet | `../ratatui-widgets/examples/` | Use the widget crate's guide and command. |

## CONVENTIONS
- Keep `App` state, event handling, and `render` visible in each example. Repetition is intentional.
- Prefer straightforward ownership patterns; use interior mutability or reference-based widgets only
  where the example is teaching that choice.
- Examples on the workspace branch may use unreleased APIs. Use a matching release tag for released
  behavior; do not silently rewrite examples to old APIs.
- Use `color-eyre` and the project's established terminal lifecycle where the example needs errors or
  panic cleanup.

## ANTI-PATTERNS
- Do not extract common application code into a framework or hide the lesson behind abstractions.
- Do not assume examples on `main` compile against the latest released Ratatui version.
- Do not commit generated GIFs or images when the VHS/image workflow expects a separate branch.
- Do not mix widget-library snippets into the application examples.
