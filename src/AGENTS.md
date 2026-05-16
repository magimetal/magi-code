<!--THIS IS A GENERATED FILE - DO NOT MODIFY DIRECTLY, FOR MANUAL ADJUSTMENTS UPDATE `AGENTS_CUSTOM.MD`-->
# src KNOWLEDGE BASE

## OVERVIEW
Synchronous Rust runtime: CLI merges state, agent drives provider/tool turns, sessions persist JSONL, and safety boundaries live in source.

## STRUCTURE
```text
src/
├── agent.rs              # provider/tool loop and prompt/context assembly
├── cli/mod.rs            # Clap/env/settings/auth/session mode selection
├── tools/mod.rs          # read/bash/edit/write/ffgrep/subagent dispatch safety
├── subagents/mod.rs      # bounded parallel child sessions
├── output.rs             # redaction, renderer events, activity metadata
├── config/ context/ sessions/ shell.rs commands/ skills/ instructions/
├── providers/            # defer transport/auth/request/SSE rules to child doc
└── tui/                  # defer Mission Control render/input rules to child doc
```

## WHERE TO LOOK
| Need | Start Here | Runtime Contract |
|------|------------|------------------|
| Entry flow | `lib.rs`, `cli/mod.rs` | Bins call `run_from_env`; `cli::run` owns cwd, paths, config, mode. |
| Prompt turn | `agent.rs` | Build system prompt from instructions/skills; keep tool continuation order stable. |
| Tool mutation | `tools/mod.rs` | Validate cwd/root, exact edits, timeout/cancel shell, redact before surfacing output. |
| Child work | `subagents/mod.rs` | Max 10 tasks, default concurrency 4, depth 1, stable `gN` result ids. |
| Persistence | `sessions/mod.rs`, `context/mod.rs` | Append JSONL events; compact/cache by token estimates and file fingerprints. |
| Shell UX | `shell.rs`, `commands/mod.rs` | Slash commands mutate model/auth/session state with visible diagnostics. |
| Runtime config | `config/mod.rs` | `MC_HOME`, settings, auth records, provider credentials, runtime dirs. |
| Discovery | `instructions/mod.rs`, `skills/mod.rs` | Explicit roots only; deterministic skill priority and diagnostics. |
| Display seam | `output.rs` | Redact secrets; keep events structured for CLI/TUI renderers. |

## CONVENTIONS
- Stay synchronous: blocking HTTP, threads, channels; no async runtime drive-by.
- Keep flat modules unless a boundary already owns a directory.
- Prefer typed structs at runtime seams; reserve `serde_json::Value` for external payload/tool JSON.
- User-visible flags, slash commands, auth behavior, and limits need README plus foundation test updates.
- New public exports need an external import or integration-test reason.
- Diagnostics should be explicit; silent state drops become future archaeology. Bad archaeology.

## ANTI-PATTERNS
- Do not duplicate provider API/auth/SSE rules here; read `src/providers/AGENTS.md` before touching them.
- Do not duplicate Mission Control render/input lifecycle rules here; read `src/tui/AGENTS.md` first.
- Do not widen cwd/root access, shell execution, child cwd handling, or session paths without safety coverage.
- Do not persist TUI display state, box drawing, focus, layout, or preview-only deltas into JSONL/provider payloads.
- Do not log or fixture API keys, OAuth tokens, bearer headers, account ids, or credential-bearing requests.
- Do not add unbounded provider loops, subagent counts, nesting, or event drains.
- Do not convert recoverable CLI/runtime diagnostics into panics.
