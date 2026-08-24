<!--THIS IS A GENERATED FILE - DO NOT MODIFY DIRECTLY, FOR MANUAL ADJUSTMENTS UPDATE `../../AGENTS_CUSTOM.MD`-->
# src/instructions KNOWLEDGE BASE

## OVERVIEW
Runtime instruction discovery and assembly. It finds eligible project/user guidance, applies hierarchy and filtering, and produces ordered provider-visible instruction fragments.

## STRUCTURE
```text
src/instructions/
├── mod.rs       # instruction model, discovery, ordering, assembly
└── subdir.rs    # directory traversal and local-guide handling
```

## WHERE TO LOOK
| Need | File | Signal |
|------|------|-------|
| Instruction model | `mod.rs` | Source labels, ordering, size limits, prompt fragments. |
| Directory walk | `subdir.rs` | Ancestor/child guide discovery and containment. |
| Prompt handoff | `mod.rs`, `agent/prompt.rs` | Final ordered bundle and redaction boundary. |

## CONVENTIONS
- Touched-path ancestor discovery is nearest-first; skip the project root and already-claimed files.
- Canonicalize the root, touched path, and candidate guides; require each canonical candidate to remain contained in the canonical root. In-root symlinks may load when their canonical target remains contained.
- Bound each instruction and the assembled provider-visible bundle. Preserve source identity for diagnostics without exposing local-only metadata to the provider.
- Generated `AGENTS.md` files are runtime inputs; manual memory belongs in the matching `AGENTS_CUSTOM.MD` file.
- Prompt-visible instruction changes need deterministic ordering and focused fixture/replay checks.

## ANTI-PATTERNS
- Do not flatten all repository text into context or duplicate a parent guide in its child bundle.
- Do not inject credentials, hook output, TUI state, or raw diagnostics as instructions.
- Do not make instruction discovery perform tools, shell commands, network access, or durable writes.
