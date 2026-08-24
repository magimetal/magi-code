<!--THIS IS A GENERATED FILE - DO NOT MODIFY DIRECTLY, FOR MANUAL ADJUSTMENTS UPDATE `../../../../AGENTS_CUSTOM.MD`-->
# ALWAYS READ THESE FILE(S)
- @../../../../AGENTS_CUSTOM.MD

# src/ghostty KNOWLEDGE BASE

## OVERVIEW
Rust FFI wrapper and generated bindings for the vendored libghostty-vt terminal library.

## STRUCTURE
- `mod.rs`: safe wrapper boundary and library-facing types.
- `bindings.rs`: generated declarations; `build.rs` controls generation/linking.
- `vendor/libghostty-vt/`: source and C headers; read its own guide before edits.

## WHERE TO LOOK
| Task | Location | Notes |
|------|----------|-------|
| Change terminal wrapper | `mod.rs`, `src/pane/terminal.rs` | Preserve ownership, lifetimes, and parser response ordering. |
| Change generated declarations | `build.rs`, vendored headers | Regenerate from the matching source; never patch the output by hand. |
| Change link/build behavior | `build.rs`, `Cargo.toml`, vendor build files | Keep library selection and target configuration aligned. |

## CONVENTIONS
- Keep unsafe FFI narrow and behind checked Rust-facing operations.
- Treat ABI layout, allocator ownership, enum values, and exported symbols as one contract.
- Keep Ghostty parsing in the terminal/pane boundary; UI consumes snapshots and dirty patches.
- Verify source/header changes with the vendor's focused library checks before Rust integration checks.

## ANTI-PATTERNS (THIS PROJECT)
- Do not hand-edit `bindings.rs` or hide an ABI mismatch with casts.
- Do not free vendor-owned memory with a Rust allocator or retain borrowed data past its contract.
- Do not move FFI calls into rendering or input code when the terminal boundary owns them.
- Do not change only the Rust wrapper or only the vendored header.
