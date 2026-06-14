<!--THIS IS A GENERATED FILE - DO NOT MODIFY DIRECTLY, FOR MANUAL ADJUSTMENTS UPDATE `../../AGENTS_CUSTOM.MD`-->
# src/providers KNOWLEDGE BASE

## OVERVIEW
Provider transport boundary. Normalizes request construction, streaming events, usage, retries, cancellation, and redaction across OpenAI Codex, Anthropic Messages API, Claude Code CLI, and custom OpenAI-compatible providers.

## STRUCTURE
```text
src/providers/
├── mod.rs request.rs stream.rs error.rs  # shared provider contracts
├── openai/                               # Codex + custom OpenAI-compatible structs/body/header/catalog code
├── openai_stream.rs                      # retry/no-progress/cancellable SSE transport loop
├── anthropic.rs                          # Anthropic Messages API-key provider
├── claude_code.rs                        # Claude Code CLI bridge
└── transport.rs                          # blocking HTTP boundary and test doubles
```

## WHERE TO LOOK
| Task | Location | Notes |
|------|----------|-------|
| Provider traits/types | `mod.rs`, `error.rs`, `stream.rs` | Chat messages, usage, stream events, retry/error contracts. |
| OpenAI request bodies | `openai/bodies.rs` | Codex responses API and custom chat-completions shapes. |
| OpenAI auth/catalog | `openai/headers.rs`, `openai/catalog.rs` | Headers, `/models`, catalog parsing. |
| OpenAI structs | `openai/codex.rs`, `openai/compatible.rs` | Provider-specific routing. |
| Anthropic | `anthropic.rs` | Messages API-key transport. |
| Claude Code | `claude_code.rs` | Spawns `claude -p` and sanitizes env. |
| HTTP boundary | `transport.rs` | Blocking client calls and test doubles. |
| Auth/config | `../login.rs`, `../model_catalog.rs`, `../config/auth.rs` | Provider-keyed credentials and model selection. |

## CONVENTIONS
- Credentials never cross provider IDs: Codex OAuth, Anthropic API key, Claude Code OAuth, and custom OpenAI-compatible keys are separate.
- Use blocking `reqwest`; do not introduce async transport casually.
- Redact before errors/debug strings become user-visible, metadata, transcripts, or fixtures.
- Preserve stream item ordering, tool-call IDs, usage parsing, retry semantics, and reasoning-summary handling.
- Tests may use transport doubles; no live credentials in default test suite.

## ANTI-PATTERNS
- Do not route `OPENAI_API_KEY`, `MC_API_KEY`, or `--api-key` into `openai-codex`, `anthropic`, or `claude-code`.
- Do not scrape Claude credential files or feed Claude Code subscription auth into Anthropic API-key paths.
- Do not log bearer headers, OAuth access/refresh tokens, auth codes, account IDs, raw credential bodies, or encrypted reasoning content.
- Do not make provider-specific quirks leak into CLI/TUI dispatch logic.
- Do not broaden retry loops or stream buffering without bounded-output and cancellation coverage.
