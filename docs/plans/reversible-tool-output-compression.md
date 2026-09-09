# Reversible tool-output compression implementation plan

> **Superseded by production compression removal.** This replacement plan is no longer active. Its proposed setting and live codecs are not shipped behavior. The separate [offline tool-output measurement prototype](../features/tool-output-measurement.md) still ships; the original plan and blockers remain below for historical context.

> **Status:** Implementation plan only; `docs/plans` is not runtime truth. Verify shipped behavior in source, tests, and feature documentation.
>
> **Ready for implementation: NO.** Two blocking gates are open: governance approval for the requested scope, and a written TOON specification/dependency decision. This document records the blockers; it does not modify the governing skill.

## Objective

Replace the existing curated/lossy tool-output compressor with one opt-in, provider-only request projection using reversible or semantically/value-preserving representations. Reduce provider input tokens without changing the raw sanitized/bounded `ToolResult` used by persistence, display, hooks, `AgentRunOutput`, local diagnostics, or replay storage.

The feature remains disabled by default and keeps the existing setting shape:

```json
{"tools":{"output_compression":{"enabled":true}}}
```

Process each `ToolResult` independently. Never combine output across calls/items or stack codecs in v1.

## Requirements traceability

| # | Requested technique | Role | Requirement and acceptance evidence |
|---:|---|---|---|
| 1 | JSON minify | Codec | Lexically remove JSON whitespace while preserving strings, escapes, key order, duplicate keys, numeric spelling, and value semantics; malformed or ambiguous input passes through. |
| 2 | Strict TOON | Codec | Encode only a proven safe uniform flat-record array in a versioned envelope; local decode/equality proof and strict token reduction are required. Blocked by the TOON gate below. |
| 3 | Adjacent exact RLE | Codec | Encode only consecutive identical lines and prove exact reconstruction, including line endings, final-newline state, Unicode, empty lines, and marker escaping. |
| 4 | Adjacent exact template folding | Codec | Encode only deterministic adjacent runs with an escaped, versioned grammar whose decoder returns the exact baseline, including delimiters and line endings. |
| 5 | Stable cache/schema representation | Cache/billing stabilization, **not a codec** | Reuse one prepared tool-definition `Arc<Value>` per run, preserving existing order/schema/cache contracts and making serialized definitions byte-equivalent across requests. |
| 6 | Supported-local-BPE strict acceptance gate | Candidate acceptance, **not a codec** | Count complete cloned request items after the same projection used for sending; select only a candidate with a strictly lower supported-local-BPE count than baseline. Fallback/unknown projection passes through. |

This is four codecs plus one cache/billing change and one candidate-acceptance rule—not six codecs.

## Blocking prerequisites

### Governance (BLOCKING)

The currently loaded `tool-output-compression-rules` hard rules permit curated bash compression only and forbid arbitrary non-bash output compression/header changes. Before implementation, that governing rule/skill must be formally revised or superseded to allow reversible, opt-in, provider-only codecs for all `ToolResult` content while retaining raw preservation and fail-open guarantees. The target remains all `ToolResult` output as requested. Until that formal change is complete, implementation is not ready. Do not work around or edit the skill in this plan.

### TOON specification/dependency (BLOCKING)

Resolve in writing before implementation: the exact TOON spec and version; the exact pinned crate version and decoder options, numeric domain, and `Cargo.lock` entry; or, if implementing an internal format, rename it a **tabular codec** rather than TOON. The decision must cover duplicate keys, unsafe numbers, escaping, and decode/equality proof. For a crate, run `Cargo.toml`/`Cargo.lock` review plus deny/license, MSRV, maintenance, and supply-chain checks. Readiness stays blocked until this decision and checks are recorded.

Illustrative syntax only until that gate closes:

```text
[tool_output_codec v1=toon]
[2]{id,name,active}: 1,Ada,true
2,Lin,false
[/tool_output_codec]
```

The actual grammar, version, envelope, and decoder options are not settled by this example.

## Settled behavior

- Replace the current curated/lossy mode; retain only `tools.output_compression.enabled`, default `false`.
- Compress only provider-visible `ToolResult.output`; do not alter generic messages, prompts, instructions, tool-call arguments, schemas, metadata, response items, or images.
- The provider baseline is the path-specific output after existing sanitization/bounding and pre-existing normalization/compaction. Replay keeps its existing `REPLAY_TOOL_RESULT_OUTPUT_CHAR_LIMIT = 24_000` and failed-empty `grep`/`ffgrep` diagnostic code exactly. The projector guarantees identical output for identical baselines; it does **not** claim live and replay baselines are identical today.
- Apply the same pure projector to live and replay, without expanding scope into replay correlation.
- Candidates are independent, never stacked, bounded, deterministic, and fail open on malformed input, proof failure, unavailable tokenizer, codec/resource error, or bounds failure.
- Choose the lowest supported-local-BPE count. On any best-candidate tie, prefer baseline; codec order is only deterministic iteration order, never the tie winner. A candidate must strictly beat baseline.
- “Supported local BPE” is not an exact provider billing count. Do not call it an exact tokenizer. Unknown/fallback projection passes through.

## Architecture and data flow

Canonical/provider-baseline `ToolResult` items remain in replay and `AgentTurnState`. Add a pure request-time helper that clones/projects `ToolResult` items; it must not mutate canonical state or persistence. Shared boundaries in `src/agent/mod.rs` are `prepare_initial_run`, `request_from_conversation_with_configuration`, `request_from_shared_conversation`, and `build_turn_request_and_emit_context_usage`; include `src/agent/turn_state.rs` in the design and tests.

Project the replay base once. Project continuation-turn items before **both** request construction and `RequestTokenProjectionCache`. The exact same projected slices/items must feed the context-limit check, context-usage output, context-cache material, and provider bodies. The initial `ProviderRequest` must therefore naturally provide the actual projected conversation material to the context cache.

Refactor `tool_lifecycle` so it appends the canonical/provider baseline, not final codec output, while preserving raw persistence and existing lifecycle ordering. The request projector runs after that append. Provider serialization and the counted representation must share the same constructed value.

```mermaid
flowchart LR
 A[Tool execution] --> B[Sanitized/bounded baseline ToolResult]
 B --> C[Persist/display/hooks/run output]
 B --> D[Canonical replay and AgentTurnState]
 D --> E[Pure request-time clone/project]
 E --> F[context limit + usage + cache + provider body]
```

## Cache/schema stabilization

Evidence to preserve: static MVP `Value` is already cached by `OnceLock`; MCP definitions are sorted; context cache material is length-framed conversation material and excludes tool definitions. Strengthen dynamic stability without global sorting, changing `prompt_cache_key`, or adding tools to context cache.

`ToolRequestConfiguration` owns a prepared `Arc<Value>` built once per run in existing order. `ProviderRequest` stores and reuses that value. Advertised tool names derive from it; request bodies and token projection use it. Acceptance requires byte-equivalent serialized definitions across requests and an internal `Arc` pointer-reuse assertion where observable. Do not trim schemas or change MVP/MCP order.

## Codec contracts

1. **JSON:** use a lexical scanner, not parse/reserialize. Preserve string contents/escapes, duplicate keys, key order, and numeric spelling. Semantic/value preservation is not recovery of original whitespace.
2. **TOON:** only complete flat uniform records; reject duplicates, nesting, mixed shapes/types, unsafe numbers, unsupported escaping, and any unproved case. Include the versioned envelope in proof and count.
3. **RLE:** explicit line-ending/final-newline grammar; cover LF, CRLF, empty lines, Unicode, marker collisions, and consecutive runs only.
4. **Template:** escaped, self-describing versioned grammar; exact decoder round trip for delimiters, escapes, empty values, Unicode, line endings, and literal markers; use baseline if not shorter.

## Implementation milestones

1. **Governance and TOON gates:** obtain the formal rule/skill revision or supersession; record TOON spec/dependency decision and dependency checks. No implementation before both gates.
2. **Projection core:** replace curated classifiers/summaries with four independent codecs, bounded proof/decoder helpers, supported-local-BPE counting, baseline-on-error behavior, and conservative selection.
3. **Lifecycle/replay:** implement the pure clone/project helper; preserve canonical baseline in `AgentTurnState` and replay; wire all named `src/agent/mod.rs` boundaries and `turn_state.rs`; preserve failed-empty grep behavior exactly.
4. **Request/cache:** make one per-run prepared `Arc<Value>` flow through configuration, `ProviderRequest`, advertised names, bodies, and token projection. Keep context cache semantics and `prompt_cache_key` unchanged.
5. **Settings/docs:** retain one disabled-by-default setting; update only existing README/docs/schema. `config/example.settings.json` already exists and its `output_compression` entry remains unchanged because the settings shape/default do not change; implementation verification must validate it remains valid JSON.

## Testing and verification matrix

- Settings tests prove global/project merge, absent/disabled default, enabled round-trip, schema has only `enabled`, and raw preservation.
- A continuation-budget acceptance test constructs a case where the compressed representation fits but the baseline does not, then proves context-limit accounting and sent provider items use the same projected slices/items.
- Immediate and replay tests cover same-projector use without asserting live/replay baseline parity; preserve replay compaction and failed-empty grep diagnostics with no regression.
- Codec property/snapshot tests cover every contract above, malformed/ambiguous input, strict savings, no stacking, baseline-on-tie, fallback, and resource failure.
- Provider integration proves serialized bodies equal the representation counted by the supported-local-BPE gate and raw session/display/hooks/run output is unchanged.
- Cache tests cover byte-equivalent definitions, existing MVP/MCP/schema order, `OnceLock` evidence, `Arc` reuse, actual initial `ProviderRequest` context-cache material, no tool definitions in that cache, and unchanged prompt-cache keys.
- Add a no-lossy curated-remnants grep/test: no curated classifier, summary, `compression: curated`, or arbitrary non-bash compression remains in the implementation/docs after governance permits the work.
- Run focused tests, then `cargo fmt --check`, `cargo check`, `cargo test --quiet`, `cargo clippy -- -D warnings`, `cargo run --bin magi-code -- --help`, and `git diff --check`.

## Rollout, rollback, and risks

Ship only behind the existing disabled setting. Raw baseline persistence makes configuration-off rollback safe and requires no migration. If a codec or dependency fails, remove candidate eligibility or disable the setting; always retain raw passthrough. Risks include grammar interpretation, proof/count mismatch, line-ending loss, cache churn, unsafe numeric conversion, and resource exhaustion; mitigate with versioned envelopes, shared serialization/counting, strict rejection, bounded work, snapshots, and fail-open behavior.

## Done and readiness criteria

Done requires all six traceability requirements, four codec proofs, canonical baseline preservation, shared projected slices across accounting/cache/body, settings merge/default/raw tests, no-lossy-remnant checks, stable definitions, documentation/schema alignment, and focused/full verification.

Readiness is **NOT READY** until both the governance prerequisite and the TOON specification/dependency gate are formally closed. After closure, resolve exact codec versions/envelopes in one crate-private module, implement the milestones, and update this status only when the verification evidence passes.
