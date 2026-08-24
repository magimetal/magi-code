<!--THIS IS A GENERATED FILE - DO NOT MODIFY DIRECTLY, FOR MANUAL ADJUSTMENTS UPDATE `../../AGENTS_CUSTOM.MD`-->
# src/shell KNOWLEDGE BASE

## OVERVIEW
Shell execution boundary for configured commands, compact/auth helpers, bounded process I/O, cancellation, timeout handling, and process-tree cleanup.

## STRUCTURE
```text
src/shell/
├── mod.rs       # shell facade and shared result types
├── runtime.rs   # cwd preflight, spawn, bounded pipes, cancellation
├── auth.rs      # auth/browser helper command path
└── compact.rs   # compaction helper command path
```

## WHERE TO LOOK
| Need | File | Notes |
|------|------|-------|
| General command | `runtime.rs` | Scope checks, process groups, output caps, timeout. |
| Auth helper | `auth.rs` | Controlled external auth/browser handoff. |
| Compaction helper | `compact.rs` | Bounded command path used by compaction flow. |
| Callers | `tools/bash.rs`, `hooks/runtime.rs` | Tool and hook preflight must converge here. |

## CONVENTIONS
- Preflight cwd/root containment before spawning. Use the configured command environment and preserve cancellation checks during reads, waits, and cleanup.
- Bound stdout/stderr, enforce timeout, kill the process tree on cancellation/timeout/truncation, and surface cleanup warnings without raw secret data.
- Keep shell execution blocking and thread-friendly; do not introduce an async subprocess path or unbounded reader.
- Auth/compaction helpers remain explicit caller-controlled actions, not arbitrary command execution or provider-visible content.

## ANTI-PATTERNS
- Do not bypass shell preflight, canonical containment, process-tree cleanup, output caps, or cancellation.
- Do not log command text, environment credentials, bearer headers, auth codes, or unredacted stdout/stderr.
- Do not widen allowed cwd/root scope to make a command succeed.
