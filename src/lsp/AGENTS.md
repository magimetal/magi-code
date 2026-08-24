<!--THIS IS A GENERATED FILE - DO NOT MODIFY DIRECTLY, FOR MANUAL ADJUSTMENTS UPDATE `../../AGENTS_CUSTOM.MD`-->
# src/lsp KNOWLEDGE BASE

## OVERVIEW
LSP diagnostics bridge for post-edit and workspace checks. It manages configured language-server processes and translates bounded diagnostics into local tool/output records.

## STRUCTURE
```text
src/lsp/
├── mod.rs         # LSP boundary and shared types
├── client.rs      # request/notification client lifecycle
├── manager.rs     # server selection and workspace routing
├── stdio.rs       # framed stdio process transport
├── sync.rs        # blocking request/diagnostic coordination
└── diagnostics.rs # normalized diagnostic projection
```

## WHERE TO LOOK
| Need | File | Notes |
|------|------|-------|
| Server lifecycle | `manager.rs`, `client.rs` | Configured server lookup and shutdown. |
| Transport | `stdio.rs`, `sync.rs` | Blocking, bounded process/request path. |
| Diagnostic output | `diagnostics.rs` | Redacted, bounded messages for callers/renderers. |

## CONVENTIONS
- Keep LSP work on the blocking worker/tool path; isolate process I/O, timeouts, cancellation, and shutdown.
- Resolve workspace/files through the existing cwd/root policy. Do not let a diagnostic request widen tool access.
- Normalize diagnostics for display/tool results while preserving file/range/severity information and bounding message counts/bytes.
- One unavailable or failing server should produce a bounded diagnostic, not corrupt provider/session state.
- Keep protocol JSON at the transport edge and typed diagnostics above it.

## ANTI-PATTERNS
- Do not run arbitrary server commands, follow unsafe paths, or leave child processes after timeout/cancel.
- Do not send raw server stderr, credentials, environment data, or unredacted URLs to provider context.
- Do not make LSP diagnostics a prerequisite for unrelated agent progress when the configured check is unavailable.
