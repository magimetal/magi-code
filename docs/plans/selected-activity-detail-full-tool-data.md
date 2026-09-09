# Plan: Full Tool Data in Selected Activity Detail

> **Historical compression references:** Production curated compression and its setting have been removed. Compression comparisons, paths, and checks below describe the original plan, not current behavior.

## Objective

Redesign Mission Control's **Selected Activity Detail** for every tool activity so developers can inspect exact locally available tool inputs, result metadata, and output without the current activity-preview reduction.

Target completed-tool layout:

```text
Status: SUCCESS
Tool • read • read src/tui/activity.rs
────────────────────────────────────────────────────────────────
Metadata/Params:
{
  "params": {
    "paths": [
      "src/tui/activity.rs"
    ],
    "offset": 1,
    "limit": 2000
  },
  "metadata": {
    "resources": 1,
    "lines_returned": 2000,
    "truncated": false
  }
}
────────────────────────────────────────────────────────────────
Sanitized Output:
<complete locally available ToolResult.content>
```

`FULL` means complete content present in `ToolResult.content`, with no additional 16 KiB/200-line Selected Activity Detail cap. Existing producer limits remain authoritative: for example, bash still captures bounded stdout/stderr and `read` still enforces its byte/line limits. Existing truncation fields remain visible in metadata.

## Scope

### In scope

- All 16 built-in tool capabilities:
  - `read`
  - `view_image`
  - `bash` and dispatch aliases
  - `browser`
  - `hash_edit`
  - `write`
  - `grep` and dispatch aliases
  - `find` and dispatch aliases
  - `list_files`
  - `repo_map`
  - `subagents`
  - `web_search`
  - `code_search`
  - `ast_grep`
  - `diagnostics`
  - `references`
- MCP/dynamic tools using `mcp__*` names.
- Unknown, disabled, validation-failed, runtime-missing, and hook-blocked tool results.
- Top-level live tools, nested subagent tools, hydrated session-history tools, and interrupted historical tool calls that have no result.
- Running/writing/canceled tool activities before or without a final result.
- Complete call parameters and result metadata, recursively sanitized.
- Complete locally available result output, sanitized without summarization.
- Existing live-only `hash_edit` applied diff.
- Large-detail scrolling and rendering beyond `u16` row limits.

### Out of scope

- Changing any tool's native capture, file-size, line-count, token, task-output, or MCP-content limits.
- Recovering bytes/media/resources discarded or represented as placeholders by a tool runtime.
- Changing provider-visible tool output or tool-output compression.
- Changing JSONL session schema or provider replay compaction.
- Changing classic shell or `--print` tool blocks.
- Redesigning non-tool activities such as assistants, reasoning summaries, hooks, compaction, or provider-context injection.
- Persisting TUI focus, selection, wrapping caches, or scroll state.
- Adding dependencies.

## Current-State Evidence

- `OutputEvent::ToolResult` already carries complete `ToolCall`, `ToolResult`, and `ToolDisplaySummary`: `src/output/events.rs:139-154`.
- `ToolResult` contains `content`, arbitrary JSON `metadata`, and optional display-only `edit_diff`: `src/tools/result.rs:4-17`.
- Tool lifecycle persists and emits local raw result before provider-only output compression: `src/agent/tool_lifecycle.rs:231-251`.
- Main TUI currently converts tool result into a formatted, reduced string before storing detail: `src/tui/state/output_events.rs:130-157`.
- Nested subagent tools separately convert the same result into `ActivityEvent::FinalPreview`: `src/subagents/activity.rs:146-168`.
- `format_tool_activity_detail_block` currently:
  - projects curated per-tool fields instead of all arguments/metadata;
  - compacts `subagents` output;
  - duplicates status and metadata inside the outer detail layout;
  - appends optional hash-edit diff: `src/tool_display.rs:19-112`, `154-205`, `224-553`.
- `ActivityNode.preview` applies a second 16 KiB/200-line cap: `src/tui/activity.rs:11-12`, `274-311`.
- Selected detail adds another status/id/type/label layer around that preview: `src/tui/activity.rs:88-146`.
- Current detail renderer clones/projects all body lines and renders a full-height `ScrollView`: `src/tui/state/layout.rs:349-390`, `src/tui/render/activity.rs:171-187`, `src/tui/render/mod.rs:86-111`.
- Detail offsets and content heights saturate at `u16::MAX`: `src/tui/state/mod.rs:239-256`, `src/tui/render/activity.rs:176-183`.
- Existing sanitization removes supported credential-like text and terminal control sequences: `src/output/redaction.rs`, `src/tui/transcript.rs:240-294`. It is heuristic, not arbitrary-secret detection.
- Session hydration reconstructs completed `ToolCall` + `ToolResult` pairs through normal `OutputEvent::ToolResult` handling, but unmatched historical calls currently create only generic activity nodes: `src/tui/sessions/history.rs:134-169`, `593-602`.

## Display Contract

### Completed tools

Every completed tool activity displays:

1. `Status: SUCCESS|FAILED|CANCELED`.
2. `Tool • <actual call name> • <display label>`.
3. Full-width visual separator.
4. `Metadata/Params:` followed by deterministic pretty JSON:
   ```json
   {
     "params": <complete ToolCall.arguments>,
     "metadata": <complete ToolResult.metadata or {} when no result exists>
   }
   ```
5. Full-width visual separator.
6. `Sanitized Output:` followed by complete sanitized `ToolResult.content`, including empty output. Canceled calls without a `ToolResult` keep an empty output body rather than fabricating result text.
7. For successful live `hash_edit` calls with `ToolResultDisplay.edit_diff`, optional `Applied Diff:` after raw output. This is additional display data; it never replaces raw output.

### Running/writing/canceled tools

Before a result arrives, same stable structure displays:

- current `RUNNING` or `WRITING` status;
- actual call name and label;
- complete call params under `params`;
- empty `{}` result `metadata`;
- `Sanitized Output:` with an empty body.

Final result atomically replaces pending detail data and status without creating duplicate activity nodes. If cancellation terminates execution before a `ToolResult` exists, status becomes `CANCELED` while params remain available and metadata/output remain empty.

### Non-tool activities

Existing detail presentation remains unchanged. New exact layout applies only when selected node has structured tool-detail data.

### Sanitization

- Preserve existing credential redaction rather than narrowing policy to literal API keys only. Supported shapes include current API-key/token/JWT/bearer/password/client-secret/account-ID/keyed-JSON/base64-data-url rules; this is not a guarantee to detect arbitrary secrets embedded in ordinary source text.
- Add high-confidence credential fixtures for full-input surfaces newly exposed here, including supported OpenAI-style keys, GitHub tokens, AWS access-key IDs, PEM private-key blocks, bearer/OAuth tokens, and credential-keyed nested JSON. Extend shared or detail-local rules only when false-positive tests prove ordinary source, commands, paths, patches, and counters remain visible.
- Do not hide ordinary paths, source text, commands, patches, prompts, task contexts, query strings, counters, or arbitrary metadata.
- Recursively inspect JSON keys and string values before pretty serialization.
- Strip CSI, OSC, DCS, PM, APC, SOS, single-character escapes, and unsafe control characters from labels, JSON strings, output, and diffs.
- Keep newline, tab, and readable text behavior. Normalize carriage-return overprint safely rather than interpreting terminal cursor semantics.
- Redaction and control removal are safety transformations, not previewing or summarization. Any shared-redactor expansion needs focused regression tests because it can affect sessions, classic output, and other TUI surfaces.

## Implementation Tasks

### 1. Introduce structured tool-detail display data

**Files**

- `src/output/events.rs`
- `src/tool_display.rs`
- `src/output/redaction.rs`
- `src/tools/result.rs` only if shared ownership helpers require a narrow type adjustment

**Changes**

- Add crate-private structured display DTO, tentatively `ToolActivityDetail`, with enough information to render:
  - actual `call.name`;
  - display label;
  - full call-argument JSON;
  - full result-metadata JSON, or `{}` while pending;
  - final status;
  - complete locally available result content;
  - optional display-only applied diff.
- Prefer shared immutable strings (`Arc<str>` or equivalent) for large output/diff fields so event delivery, activity state, and selected-detail cache do not repeatedly copy megabyte-scale content.
- Add one generic builder used by built-ins, aliases, MCP tools, unknown tools, and synthetic failures. No per-tool metadata allowlist.
- Add recursive JSON sanitization:
  - preserve object/array structure and scalar types;
  - replace values under credential-like keys with `"<redacted>"`;
  - redact secret-shaped substrings in ordinary string values;
  - leave booleans, nulls, and numbers unchanged.
- Keep `format_tool_block` unchanged for classic/print output.
- Retain compact `subagents` formatting only for classic output; Selected Activity Detail uses complete `ToolResult.content`.

**Acceptance criteria**

- Nested arrays/objects, nulls, booleans, numbers, and unknown keys survive exactly except credential redaction.
- Actual dispatch alias/dynamic name appears; code does not silently canonicalize it.
- Empty `ToolResult.content` remains representable and still renders output heading.
- One shared builder serves all tool types.

**Guardrails**

- Do not mutate `ToolCall.arguments`, `ToolResult.content`, or `ToolResult.metadata`.
- Do not serialize the display DTO into sessions or provider messages.
- Do not move TUI-specific Ratatui spans into output/tool layers.

### 2. Preserve full call params through one authoritative pending-detail transport

**Files**

- `src/output/events.rs`
- `src/tui/events/mod.rs`
- `src/tui/events/delivery.rs`
- `src/subagents/activity.rs`
- `src/tui/sessions/history.rs`
- `src/tui/state/activity_state.rs`
- `src/tui/state/output_events.rs`
- `src/tui/activity.rs`

**Changes**

- Use `OutputEvent::ToolStarted` as authoritative top-level pending-detail input; it already carries complete `ToolCall`.
- Add a dedicated critical `ActivityEvent::ToolStartedDetail { id, detail }` for nested forwarding. `SubagentActivitySink` must translate child `OutputEvent::ToolStarted` into this event instead of discarding it.
- During hydration, route every valid historical `ToolCall` through the same pending-detail reducer before any matching result. Unmatched/interrupted calls therefore retain full params.
- Namespace `ToolStartedDetail` IDs exactly like other nested activity events.
- Keep existing `ActivityEvent::Started` for lifecycle topology/status; pending detail reconciles onto that node by activity ID regardless of event order.
- Keep existing `ActivityMetadata` for tree/transcript labels and compact rows; add separate structured tool-detail state for Selected Activity Detail.
- Extend `ActivityNode` with `tool_detail: Option<ToolActivityDetail>`.
- Keep existing bounded `preview` for assistant streaming, generic activities, and compact tree/transcript behavior. Do **not** remove preview bounds globally.
- Pending tool detail contains full params, empty result metadata/output, and current running/writing status.

**Acceptance criteria**

- Selecting an in-flight top-level or nested tool shows all submitted params immediately.
- Hydrating a `ToolCall` without a result shows same pending detail and params.
- Event ordering (`Started` before/after `ToolStartedDetail`) converges to one node with topology and structured detail intact.
- Existing activity tree labels, child relationships, tail following, and transcript cards remain compact.
- Generic activity previews remain bounded and keep current behavior.

**Why this matters**

Separating authoritative tool detail from bounded activity preview removes Selected Activity Detail loss without turning every streaming activity delta into retained unbounded state.

### 3. Reconcile final top-level tool detail

**Files**

- `src/tui/state/output_events.rs`
- `src/tui/state/activity_state.rs`
- `src/tui/state/mod.rs`
- `src/tool_display.rs`

**Changes**

- Replace `format_tool_activity_detail_block`/`upsert_tool_result_preview` use for `OutputEvent::ToolResult` with structured detail reconciliation.
- Store:
  - complete params from `ToolCall.arguments`;
  - complete `ToolResult.metadata`;
  - complete sanitized `ToolResult.content`;
  - final success/failure status;
  - optional `ToolResultDisplay.edit_diff`.
- Update existing node in place and invalidate only selected detail/cache entries affected by this activity.
- Preserve tool transcript final status/summary behavior.
- Delete activity-detail-only formatter helpers after all callers migrate and references are verified:
  - `format_tool_activity_detail_block`;
  - `format_tool_activity_block`;
  - write-payload special case;
  - humanized activity metadata formatter;
  - activity-detail subagent compaction path.

**Acceptance criteria**

- Final detail contains no duplicate inner status/metadata/output-preview block.
- Results larger than old activity caps retain final sentinel content.
- Classic output snapshots remain unchanged.

### 4. Reconcile nested subagent tool detail through critical events

**Files**

- `src/output/events.rs`
- `src/subagents/activity.rs`
- `src/tui/events/mod.rs`
- `src/tui/events/delivery.rs`
- `src/tui/state/activity_state.rs`
- related subagent/TUI tests

**Changes**

- Replace string-only nested `FinalPreview` tool handling with structured final tool detail, either by:
  - adding `ActivityEvent::ToolResultDetail`; or
  - extending `FinalPreview` with an optional structured payload while retaining generic preview behavior.
- Prefer dedicated `ToolResultDetail` variant for exhaustive typing and to prevent tool detail from accidentally re-entering preview caps.
- Classify final structured detail as critical, matching lifecycle/final reconciliation events.
- Namespace nested activity IDs exactly as current `FinalPreview` IDs are namespaced.
- Use same detail builder as top-level tools.
- Preserve nested parent/child relationships and status aggregation.

**Acceptance criteria**

- Nested tool result never travels as droppable `ActivityEvent::Delta`.
- Nested `read`, `bash`, `write`, `hash_edit`, MCP, and failure activities render same schema as top-level equivalents.
- Parent `subagents` activity shows complete runtime-bounded aggregate JSON rather than current compact task summary.
- Child activities remain independently selectable.

### 4a. Reconcile cancellation without fabricating a result

**Files**

- `src/agent/tool_lifecycle.rs`
- `src/agent/runner.rs`
- `src/output/events.rs`
- `src/subagents/activity.rs`
- `src/tui/state/activity_state.rs`
- focused cancellation tests

**Changes**

- Add explicit display-lifecycle cancellation reconciliation for a started tool when `AgentRunCanceled` escapes before `emit_tool_finished` can produce a result.
- Prefer emitting one `ActivityEvent::Finished { status: Canceled }` (through a narrow `emit_tool_canceled` helper) from the shared tool-execution error boundary before propagating cancellation. This covers top-level and nested execution without relying on broad TUI cleanup.
- Preserve pending structured params already attached to the node.
- Leave result metadata/output empty when no `ToolResult` exists.
- Ensure later/duplicate terminal events cannot regress `CANCELED` to `RUNNING` or create duplicate nodes.

**Acceptance criteria**

- Canceled top-level and nested tools do not remain stuck in `RUNNING`/`WRITING`.
- Cancellation status reaches TUI through critical lifecycle delivery.
- No synthetic `ToolResult`, provider continuation item, or session tool-result record is created solely for display.
- Existing cancellation propagation/error identity remains unchanged.

### 5. Render exact tool layout

**Files**

- `src/tui/activity.rs`
- `src/rendering/mod.rs`
- `src/rendering/diff.rs`
- `src/rendering/highlight.rs`
- `src/tui/theme.rs` only if existing roles cannot express separators/headings

**Changes**

- Branch `activity_detail_lines` on `node.tool_detail`.
- Tool summary/header:
  - `Status: <UPPERCASE STATUS>`;
  - `Tool • <actual tool name> • <label>`.
- Tool body:
  - separator;
  - `Metadata/Params:`;
  - pretty JSON rendered as JSON code where highlighting budget allows;
  - separator;
  - `Sanitized Output:`;
  - complete output rendered plain unless entire output is recognizable diff content;
  - optional `Applied Diff:` rendered with existing diff roles.
- Remove old tool-detail-only fields `id`, `type`, separate `label`, `summary`, `Metadata`, and `Sanitized output preview`.
- Keep non-tool detail composition unchanged.
- Separator should adapt to pane width at render time and remain readable in narrow/tiny panes.
- Syntax-highlighting budget overflow must fall back to unstyled complete content, never truncation.

**Acceptance criteria**

- Exact headings and order match target contract.
- JSON params/metadata are deterministic and valid after redaction.
- Diff file headers, hunks, added lines, and removed lines retain current styling.
- Empty output still shows `Sanitized Output:`.
- Tiny panes return without panic.

### 6. Replace full-height detail ScrollView with viewport rendering

**Files**

- `src/tui/state/mod.rs`
- `src/tui/state/layout.rs`
- `src/tui/render/activity.rs`
- `src/tui/render/mod.rs`
- `src/tui/input/mod.rs`
- `src/tui/input/mouse.rs`
- focused render/input/state tests

**Changes**

- Move detail scroll ownership from `tui_scrollview::ScrollViewState`/`u16` to dedicated `usize` state.
- Stop converting total detail rows and offsets to `u16`.
- Add width-aware detail projection that:
  - computes total wrapped visual rows using `usize`;
  - projects only viewport rows plus small fixed overscan;
  - preserves `DisplaySpan` roles across wrapping;
  - handles a single very long line without allocating a full terminal-sized backing buffer;
  - supports Unicode display width, wide glyphs, tabs, narrow widths, and resize.
- Render already-windowed lines directly into detail body with zero widget scroll.
- Draw scrollbar using `usize` total/offset/viewport metrics.
- Keep sticky status/identity header while body scrolls.
- Cache sanitized logical detail data. Cache-only interior mutation is permitted during deterministic projection, matching existing TUI cache behavior; it must not change runtime truth, selection, offsets, or lifecycle state. Keep width-aware wrap/index cache bounded to current/recent widths and invalidate on selected detail changes.
- Remove full-body clone from ordinary draw path; borrow or materialize only visible projected rows. Add a projection-work counter test proving an unchanged second frame does not rescan full content.

**Acceptance criteria**

- Detail can scroll past 65,535 wrapped rows.
- A 1 MiB single-line `write.content` param remains reachable through final visual row.
- Frame work scales with viewport rows plus index lookup, not full content height.
- No full `width × total_height` ScrollView backing buffer is allocated.
- Selection changes reset detail offset; unrelated activity updates do not.
- Keyboard and mouse detail scrolling clamp correctly at `usize` overflow.

**Guardrails**

- No file I/O, provider work, channel sends, or semantic UI/runtime state mutation during render. Derived cache population through dedicated interior-mutability cache is allowed when deterministic from current state + width.
- Do not reintroduce a hidden output cap to solve rendering cost.
- Do not broaden this task into transcript/activity-tree virtualization unless shared helper correctness requires narrow reuse.

### 7. Keep live and hydrated-session detail aligned

**Files**

- `src/tui/sessions/history.rs`
- related session hydration tests

**Changes**

- Keep session schema unchanged.
- Route each historical `ToolCall` through pending-detail handling, then reconcile matching `ToolResult` through same structured detail builder/reducer as live output.
- Preserve pending full params/status for interrupted calls lacking a result.
- Assert live/hydrated parity for params, metadata, output, status, and redaction.
- Document existing limitation: `ToolResultDisplay.edit_diff` is intentionally skipped during serialization, so resumed history cannot reconstruct live-only applied diff unless diff text is already part of `ToolResult.content`.

**Acceptance criteria**

- Historical tool detail is complete up to content persisted in JSONL.
- Historical provider replay compaction does not affect Selected Activity Detail.
- No TUI detail DTO, rendered lines, cache, or scroll state enters session JSONL.

### 8. Preserve tool/provider/classic-output boundaries

**Files**

- `src/agent/tool_lifecycle.rs`
- `src/agent/tool_output_compression.rs`
- `src/output/renderers/plain.rs`
- `src/output/renderers/rich.rs`
- `src/tool_display.rs`
- focused boundary tests

**Changes**

- Add regression tests proving:
  - provider-visible compressed result may differ from detail;
  - TUI detail uses original pre-compression `ToolResult.content`;
  - classic/print format remains current compact format;
  - session result stays current serialized shape;
  - display-only hash-edit diff stays absent from provider/session payloads.

**Acceptance criteria**

- Enabling/disabling tool-output compression produces identical Selected Activity Detail.
- No provider request contains UI headings, pretty params JSON, or applied display diff.
- No classic output change occurs unless separately requested.

### 9. Add complete all-tool test matrix

Use shared fixture/assertion helper so coverage proves generic behavior without duplicating large setup.

| Case | Required assertion |
| --- | --- |
| `read` | all paths/selectors/offset/limit visible; final output beyond old line cap present |
| `view_image` | path + full prompt visible; provider/model/media metadata visible; response complete up to tool limit |
| `bash` / alias | command/timeout visible; exit/truncation metadata visible; stdout/stderr final sentinel present |
| `browser` | command/mode/connect flags visible; complete normalized result visible |
| `hash_edit` | full patch input visible; result metadata/output visible; live applied diff remains styled |
| `write` | full path/content params visible for success and failure; result output not substituted for written content |
| `grep` / alias | pattern/path/context/limit and unknown future args visible; all returned matches visible |
| `find` / alias | query/path/kind/limit/offset visible; complete returned listing visible |
| `list_files` | path/include-directories visible; complete bounded listing visible |
| `repo_map` | path/query/maxTokens visible; complete map visible |
| `subagents` | every task field/context/cwd/identity plus concurrency visible; complete aggregate result visible |
| `web_search` | queries/results/content/recency/domain params visible; complete formatted result visible |
| `code_search` | query/maxTokens visible; complete formatted result visible |
| `ast_grep` | pattern/language/path/rewrite/limit visible; complete result visible |
| `diagnostics` | path/limit visible; complete diagnostic result visible |
| `references` | path/position/limit params visible; complete reference result visible |
| MCP/dynamic | arbitrary nested args retained; arbitrary nested metadata retained; available text/placeholder result complete |
| unknown/disabled | original args retained; synthetic failure content visible; status failed |
| hook-blocked/runtime-missing | original params retained; synthetic error metadata/content visible |
| running nested tool | complete params arrive through critical pending-detail event before result |
| canceled top-level/nested tool | status canceled; params retained; no fabricated metadata/output/result |
| nested subagent tool | same exact layout and completeness as top-level |
| hydrated interrupted call | complete params retained with running/canceled status according to durable lifecycle evidence |
| hydrated completed history | same layout/content as live, except documented display-only diff limitation |

Additional focused tests:

- Output over 16 KiB and over 200 lines retains first, middle, and final sentinels.
- Single line large enough to exceed 65,535 wrapped rows remains scrollable to final sentinel.
- Empty output renders heading and no fabricated content.
- Nested JSON credential keys redact at every depth.
- Supported secret-shaped values redact in params, metadata, label, output, and diff; fixtures cover OpenAI-style keys, GitHub tokens, AWS access-key IDs, PEM private-key blocks, bearer/OAuth material, and existing redactor shapes without claiming arbitrary-secret detection.
- Safe usage fields such as `input_tokens`, `output_tokens`, and counts remain visible; ordinary code/patch/path fixtures prove false-positive resistance.
- CSI, OSC 52, OSC 8, title OSC, DCS, PM, APC, SOS, incomplete escapes, and unsafe controls never reach state/display buffer.
- Unicode, wide glyphs, tabs, carriage returns, and terminal resize preserve reachable content and scroll bounds.
- Cache invalidates after pending→final reconciliation and selected activity changes.
- Critical delivery and activity-ID namespacing cover structured nested final detail.

### 10. Update user documentation

**Files**

- `docs/features/mission-control-tui.md`
- `README.md`

**Changes**

- Document exact Selected Activity Detail tool sections.
- State all call params and result metadata are shown after credential/control sanitization.
- State output is complete up to each tool's native capture/processing limits.
- State native truncation metadata remains visible.
- State parent subagent results are not compacted in this pane.
- State applied hash-edit diff is live/display-only and may not be present after session hydration.
- Keep classic/print and provider behavior descriptions unchanged.

## Performance and Memory Requirements

- Avoid copies beyond contract-required projections. Keep large sanitized content in shared immutable storage; pretty JSON may necessarily duplicate values when a tool already repeats output in `metadata`, but event/cache/render plumbing must not add another full formatted copy.
- Build pretty JSON and wrap indexes lazily for selected activity; release derived projection when selection changes.
- Retain existing bounded generic preview for activity tree/transcript usage.
- Selected-detail render cache contains only selected activity projection.
- Width cache must have explicit small cardinality so repeated terminal resize cannot accumulate one index per historical width.
- Add deterministic projection-work counters and peak/retained allocation profiling thresholds where practical; avoid flaky wall-clock assertions.
- Add ignored/manual profiling harness for:
  - 1 MiB single-line write content in params;
  - 2,000-line/1 MiB read output;
  - more than 100,000 wrapped visual rows;
  - many completed large tool activities followed by repeated selection changes.
- If retained activity payload memory proves excessive under profiling, address copies/shared ownership first. Do not silently evict or truncate developer-visible detail. Any future spool/LRU design requires explicit product approval because it changes immediate availability guarantees.

## Verification Strategy

Focused tests during implementation:

```bash
cargo test --quiet tool_activity_detail
cargo test --quiet selected_activity_detail
cargo test --quiet activity_tool_result_detail
cargo test --quiet subagent_activity_sink
cargo test --quiet hydrate_session_history
cargo test --quiet detail_scroll
cargo test --quiet tool_output_compression
```

Repository checks:

```bash
cargo fmt --check
cargo check
cargo test --quiet
cargo clippy -- -D warnings
```

Manual real-TTY smoke:

1. Launch `cargo run --bin magi-code -- --tui` in disposable repository.
2. Run/select `read`, `bash`, `write`, `hash_edit`, `grep`, `subagents`, and one configured MCP tool.
3. Verify pending and final layouts.
4. Verify full params, full result metadata, and final output sentinel.
5. Verify API key/bearer placeholder redaction and control-sequence safety using synthetic secret-free fixtures.
6. Verify hash-edit diff colors.
7. Verify scrolling at 80×24, narrow width, and after resize.
8. Resume session and compare historical details with live details.
9. Enable tool-output compression and confirm Selected Activity Detail remains unchanged.

## Definition of Done

- Every built-in, alias, MCP/dynamic, synthetic-failure, top-level, nested, and hydrated tool result uses one generic structured detail path.
- Running nested and interrupted historical calls receive complete params through authoritative pending-detail transport.
- Canceled tools retain params, display `CANCELED`, and do not fabricate a result.
- Tool layout matches requested headings/order.
- All call params and result metadata appear except values matched by documented credential sanitization.
- Complete locally available `ToolResult.content` remains reachable with no Selected Activity Detail byte/line cap.
- Existing producer limits and truthful truncation metadata remain unchanged.
- Parent subagent activity no longer substitutes compact output in Selected Activity Detail.
- Generic activity previews remain bounded and non-tool detail remains unchanged.
- Detail scrolling supports offsets beyond `u16::MAX` and renders viewport-only rows.
- Supported credentials and terminal control sequences cannot reach Ratatui output; arbitrary-secret detection is not claimed.
- Provider, compression, classic output, JSONL schema, replay-provider compaction, and tool execution semantics remain unchanged.
- Existing obsolete activity-detail formatter helpers and imports are removed after reference verification.
- Focused tests, full Rust checks, and manual TTY smoke pass.

## Governance Assessment

No PRD or ADR required for initial implementation. Change is a user-visible TUI projection redesign but preserves tool execution, provider contracts, durable session schema, and runtime architecture. Reassess ADR need only if implementation introduces persistent detail indexes/spooling, changes session schema, or changes shared rendering architecture beyond the Selected Activity Detail pane.
