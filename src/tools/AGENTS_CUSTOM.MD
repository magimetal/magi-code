# src/tools Boundary Guidance

- `mod.rs` is the facade and dispatch owner for provider-visible tool names and metadata shapes.
- Keep cwd/root containment checks centralized with filesystem helpers; do not widen absolute-path, symlink, or parent-directory handling without safety coverage.
- File mutation tools (`write`, `edit`) must use the shared mutation-lock registry and exact replacement semantics. Do not bypass atomic writes.
- Bash execution must keep cwd preflight, timeout handling, process-tree termination, and bounded output capture intact.
- `ffgrep` must stay scoped to the runtime cwd; preserve ripgrep fallback behavior, scan limits, binary/unreadable-file skips, context ordering, and truncation metadata.
- Parallel subagent dispatch must remain bounded and explicit; do not route it around `ToolDispatchContext` or child cwd safety.
- Tool content and metadata shown to users must remain redaction-aware. Never add secrets, auth headers, account ids, or raw credential-bearing payloads to docs, tests, or output.
