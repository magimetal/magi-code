<!--THIS IS A GENERATED FILE - DO NOT MODIFY DIRECTLY, FOR MANUAL ADJUSTMENTS UPDATE `../../../../AGENTS_CUSTOM.MD`-->
# evals/magi-code-evals/src/providers KNOWLEDGE BASE

## OVERVIEW
Eval provider boundary for Anthropic Messages, Codex Responses, and OpenAI-compatible Chat Completions. `../agent.rs` selects a provider and owns initial/continuation orchestration; this directory contains adapters plus request, result, and transcript support.

## STRUCTURE
```text
src/providers/
├── mod.rs                 # facade and public adapter re-exports
├── anthropic.rs           # Anthropic Messages adapter and SSE parser
├── openai_codex.rs        # Codex OAuth/Responses adapter and SSE parser
├── openai_compatible.rs   # OpenAI-compatible Chat Completions adapter
├── common.rs              # shared request, SSE, auth-path, and artifact helpers
├── synthetic.rs           # simulated continuation/tool results
└── transcript.rs          # transcript/conversation construction helpers
```

## WHERE TO LOOK
| Need | Location | Notes |
|------|----------|-------|
| Provider selection | `../agent.rs` | Matches provider names, constructs adapters, and dispatches initial/continuation calls. |
| Provider facade | `mod.rs` | Declares modules and re-exports adapter configs/providers; it does not select providers. |
| Anthropic transport | `anthropic.rs` | Messages API request/auth handling, streaming parse, and artifacts. |
| Codex transport | `openai_codex.rs` | OAuth-backed Responses request, retry, streaming parse, and artifacts. |
| Compatible transport | `openai_compatible.rs` | `/chat/completions` request and SSE parsing; this adapter has no Responses path. |
| Shared support | `common.rs` | Blocking client, request bodies, SSE events, auth paths, and artifact helpers. |
| Simulated continuation | `synthetic.rs` | Builds deterministic read/placeholder tool results for follow-up request bodies. |
| Transcript/conversation | `transcript.rs` | Builds role-tagged conversation entries and tool-call metadata; it is not an adapter. |

## CONVENTIONS
- Keep endpoint, authentication, request-body, and stream parsing behavior inside the matching adapter.
- Keep selection and continuation orchestration in `../agent.rs`; keep `mod.rs` as a facade/re-export boundary.
- Keep `common.rs`, `synthetic.rs`, and `transcript.rs` as support helpers, not provider adapters or selection code.
- Use synthetic results instead of executing tools; preserve tool names, argument JSON, and call ordering for scoring.
- Keep parser and support tests network-free; live credentials and provider calls are explicit opt-in.
- Redact credentials and sensitive response data from errors, snapshots, and reports.

## ANTI-PATTERNS
- Do not put provider selection in `mod.rs` or in request/transcript support helpers.
- Do not describe `synthetic.rs` or `transcript.rs` as adapters or send network requests from them.
- Do not execute selected tools, shell, or scorers from provider output.
- Do not share or log bearer headers, API keys, OAuth records, or account ids.
- Do not normalize away provider-specific semantics that cases need to score.
- Do not make default adapter tests depend on network access.
