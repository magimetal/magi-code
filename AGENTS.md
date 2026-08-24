<!--THIS IS A GENERATED FILE - DO NOT MODIFY DIRECTLY, FOR MANUAL ADJUSTMENTS UPDATE `AGENTS_CUSTOM.MD`-->
# ALWAYS READ THESE FILE(S)
- @AGENTS_CUSTOM.MD (if present)

# PROJECT KNOWLEDGE BASE

**Generated:** 2026-08-24T18:57:08Z
**Commit:** 93125cd49
**Branch:** main

## OVERVIEW
Rust 2024 / Rust 1.88 local coding-agent crate. Ships one `magi-code` binary and the `magi_code::run_from_env()` library entry.

The production core is blocking and synchronous: `reqwest::blocking`, worker threads, crossbeam channels, bounded local tools, and JSONL sessions. The only async exception is the isolated Tokio current-thread runtime/thread used by MCP HTTP GET-SSE notification streams; it must not turn the core into an async runtime.

## STRUCTURE
```text
magi-code/
├── src/              # CLI, agent loop, providers, tools, sessions, output, TUI
│   ├── agent/        # turns, replay, tool lifecycle, hooks, cancellation
│   ├── providers/    # Codex, Anthropic, compatible transports and stream parsers
│   ├── tools/        # built-in dispatch, filesystem, shell, search, MCP bridge
│   ├── sessions/     # JSONL replay, metadata, pruning, compaction, titles
│   ├── tui/          # controller/input/events, display state, Ratatui projection
│   └── config/       # MC_HOME, settings/auth, provider readiness
├── prompts/          # provider-visible templates and tool descriptions
├── docs/             # shipped feature contracts and architecture history
├── evals/            # separate `magi-code-evals` crate and cases
├── tests/            # integration/public API checks; no child guides
└── Cargo.toml        # single binary plus library metadata
```

## WHERE TO LOOK
| Task | Location | Notes |
|------|----------|-------|
| Entrypoint and mode routing | `src/lib.rs`, `src/bin/magi-code.rs`, `src/cli/` | Binary is a thin shim; `run_from_env()` owns process entry. |
| Agent turn | `src/agent/` | Prompt/replay → provider stream → tool lifecycle/continuation. |
| Provider transport | `src/providers/` | Provider-specific bodies, auth, SSE, retry, timeout, and redacted errors. |
| Durable state | `src/sessions/`, `src/config/`, `src/persistence.rs` | JSONL/sidecars, settings/auth, locks, atomic writes. |
| Built-in tools | `src/tools/`, `src/shell/` | Cwd containment, symlink/write safety, caps, process cleanup. |
| MCP | `src/mcp/` | Stdio and Streamable HTTP POST JSON/SSE plus best-effort GET SSE. |
| Output and CLI rendering | `src/output/`, `src/rendering/` | Normalized events, redaction, terminal projection. |
| Mission Control | `src/tui/` | Worker-fed display projection; read its local guide before TUI edits. |
| Provider-visible inputs | `prompts/`, `src/instructions/`, `src/skills/`, `src/subagents/` | Ordering and redaction affect model behavior. |
| Governance | `docs/prd/`, `docs/adr/`, `docs/features/`, `docs/rfc/` | Plans are history, not shipped truth. |

## CODE MAP
| Symbol | Location | Role |
|--------|----------|------|
| `run_from_env` | `src/lib.rs` | Public process/library entry. |
| `CliArgs` / `run` | `src/cli/mod.rs` | Parse flags and route CLI modes. |
| `AgentSession` | `src/agent/mod.rs` | Turn/session boundary and provider continuation. |
| `OpenAiCodexProvider` / `OpenAiCompatibleProvider` | `src/providers/openai/` | OAuth Codex and configured compatible transports. |
| `AnthropicProvider` | `src/providers/anthropic.rs` | API-key Messages API transport and parser. |
| `ToolRuntime` | `src/tools/runtime.rs` | Tool safety settings, cwd/root, locks, and limits. |
| `McpManager` | `src/mcp/manager.rs` | Server registry, qualified routes, provider schemas. |
| `HookRuntime` | `src/hooks/runtime.rs` | Hook execution, redacted payloads, lifecycle records. |
| `SessionManager` / `Session` | `src/sessions/manager.rs` | JSONL session lifecycle and scope. |
| `MissionControlApp` / `MissionControlState` | `src/tui/controller/`, `src/tui/state/` | Action/worker controller and display-only projection. |

## CONVENTIONS
- Agent flow is runner → prompt/replay → provider stream → tool lifecycle → continuation. Persist user input before the provider; persist each tool call before its result. Check cancellation at stream, tool, continuation, and completion boundaries.
- The output sink must accept an assistant delta before internal output/turn/chunk state advances. A rejected delta does not advance session or internal state.
- Provider retries happen only before semantic progress. Preserve transport read-idle and semantic-progress timeout diagnostics; do not confuse bytes with parsed text, reasoning, tool, usage, or done events.
- `openai-codex` uses OAuth, `anthropic` uses an API key, and configured OpenAI-compatible providers use their named env var or explicit no-auth mode. Keep request bodies and stream parsers provider-local.
- `MC_HOME` is selected before settings reads. `settings.json` is non-secret; protected `auth.json`, MCP tokens, and session writes use locks, permissions, redaction, and atomic/durable paths.
- Sessions are bounded JSONL replay. Metadata is a cache. Preserve explicit event types, provider-visible replay ordering, malformed-line redaction, and partial cancelled/failed assistant text.
- Tool paths enforce canonical containment, symlink/write safety, mutation locking, bounded output, and process-tree cleanup. Canonical tool names, schemas, aliases, metadata, and order are stable contracts.
- TUI state is display-only. Workers own execution; the bounded event channel is 1024, critical sends report saturation, previews are best effort, and the UI drain budget is 128 events or 2ms. Controller actions own lifecycle/state effects; render is pure projection.
- Prompt templates and skill/agent bundles are runtime inputs. Keep provider-visible source unique and ordered; local display metadata, hooks, raw outputs, and TUI state stay local.

## ANTI-PATTERNS (THIS PROJECT)
- Do not add a second binary target, casual async runtime, unbounded channel, provider loop, shell/process tree, cwd/root escape, or tool output path.
- Do not log or fixture credentials, bearer headers, account ids, auth codes, raw session data, or secret provider responses.
- Do not bypass MCP route validation, OAuth token locking/permissions, hook payload redaction, session append boundaries, or tool containment checks.
- Do not serialize TUI focus/layout/render state or local display events into sessions or provider payloads.
- Do not treat `docs/plans` or historical RFC/ADR text as current behavior without source/tests verification.
- Do not treat Ratatui `TestBackend` as terminal compatibility evidence; TachyonFX was removed under ADR-0040 and is not an active effects architecture.

## UNIQUE STYLES
- Runtime internals remain crate-private unless integration tests or external use prove an export is needed.
- Errors and diagnostics are bounded and redacted at the boundary that creates them.
- TUI input/controller boundaries are action, reducer, and worker lifecycle boundaries—not generic direct state mutation.
- MCP HTTP GET-SSE is best effort: isolate its current-thread Tokio runtime, honor cancellation/shutdown, and DELETE the HTTP session on teardown.

## COMMANDS
```bash
cargo fmt --check
cargo check
cargo test --quiet
cargo clippy -- -D warnings
cargo run --bin magi-code -- --help
git diff --check
```

## NOTES
- `repos/` contains tracked independent reference projects. Their local `AGENTS.md` files override this project's rules for work inside those projects; this hierarchy intentionally excludes them.
- No guides belong under `tests/`, test subdirectories, `src/test_support`, agent/context/tool test directories, `prompts/tools`, eval data/test directories, `target/`, or any other unlisted path. Generated artifacts under `target/package/` are out of scope.
- Eval skill-bench acceptance is strict: candidate score must be greater than baseline, never merely equal. The provider-visible bundle must have a unique source; upload is optional and read-only continuation must preserve the local report when project id/key are absent or upload fails.
- Live OAuth/provider/model-catalog smoke tests need credentials and network; ordinary verification remains credential-free.
- Regenerate with `$generate-agent-docs --create-new --filename=AGENTS.md --create-symlink=false`.
