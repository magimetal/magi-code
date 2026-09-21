# Mission Control Transcript Card Timeline Implementation Plan

## Objective

Implement PRD-0058 and ADR-0032: replace Mission Control transcript flat prefix log with display-only rich card/timeline projection for prompts, reasoning summaries, tools, `parallel_subagents`, assistant output, session/error/local diagnostic entries, narrow fallback, copy-safe selection, and finite TachyonFX polish.

## Constraints

- Preserve provider request/response ordering, tool continuation payloads, duplicate tool-call suppression, session JSONL, hooks, subagent dispatch, classic CLI, and `--print` output.
- Keep all card roles, card IDs, line maps, selection maps, layout thresholds, effect targets, and render caches display-only inside `src/tui/`.
- Keep Activity pane tree/detail and right-column Activity/Git tabs behavior unchanged.
- Ratatui version: 0.30. TachyonFX version: 0.25. Runtime remains blocking/synchronous.
- Do not defer any PRD-0058 in-scope entry type.

## Implementation Phases

### Phase 1 — Add display-only transcript card projection

**What**
- Add private module `src/tui/transcript_cards.rs` and register it in `src/tui/mod.rs`; keep module/types private unless cross-module call sites force `pub(crate)`.
- Define display-only types:
  - `TranscriptCardRole`: `UserPrompt`, `Reasoning`, `Tool`, `SubagentBatch`, `Assistant`, `Session`, `Diagnostic`, `Error`, `Empty`.
  - `TranscriptCardStatus`: running/success/failed/canceled/none where status is display-only.
  - `TranscriptCardId`: stable per current transcript entry index plus optional `ActivityId`.
  - `TranscriptCard`: role, id, title, metadata fields, body text, optional rendered assistant `DisplayLine`s, optional child rows for subagent batches.
  - `TranscriptVisualLine`: rendered Ratatui `Line`, copy-safe text, and enough display-column mapping to convert mouse coordinates into copy-text byte offsets.
- Project cards from existing `MissionControlState.transcript`, `transcript_entry_parts`, active assistant state, `nodes`, `children`, and activity metadata.
- Map current transcript prefixes and local event sources explicitly:
  - `you:` → `UserPrompt`.
  - `assistant:` → `Assistant`.
  - `thinking:` → `Reasoning`.
  - `tool:` → `Tool`, or `SubagentBatch` when linked tool name/final summary identifies `parallel_subagents`.
  - `error:` → `Error`.
  - `session:` and `session ·` → `Session`.
  - `hook:` from `HookDiagnostic` → `Diagnostic` with hook label stripped from copy-safe body.
  - `canceled:` from canceled runs → `Diagnostic` with canceled label stripped from copy-safe body.
  - `OutputEvent::Diagnostic` level prefixes: `info`, `warn`, and `warning` → `Diagnostic`; `error` → `Error`.
  - Unknown legacy prefixes may fall back to `Diagnostic`, but must not become `Empty` and must not leak raw prefix text unless intentionally classified as legacy diagnostic.
- Keep existing `transcript: Vec<String>` as reducer/source compatibility surface until all render/copy paths use card projection.

**References**
- `docs/prd/0058-mission-control-transcript-card-timeline.md`
- `docs/adr/0032-display-only-derived-transcript-cards.md`
- `src/tui/state/mod.rs`
- `src/tui/transcript.rs`
- `src/tui/state/transcript_state.rs`
- `src/tui/state/activity_state.rs`
- `src/output.rs`

**Acceptance criteria**
- Projection creates card roles for user prompt, reasoning, normal tools, `parallel_subagents`, assistant, session, local diagnostics, error, and empty state.
- Diagnostic/local coverage is explicit: non-error `OutputEvent::Diagnostic`, `HookDiagnostic`, canceled-run transcript rows, session rows, and error rows each produce the intended card role.
- Diagnostic/session/error card bodies are sanitized/copy-safe and do not retain raw prefix fallback text except for intentional legacy diagnostic fallback.
- Card IDs are stable for current in-memory transcript order and never written to sessions/provider payloads.
- Reasoning card uses `thinking:` transcript entries only; encrypted reasoning content is never introduced.

**Guardrails**
- Do not change `OutputEvent`, `ActivityEvent`, provider payloads, session schema, or CLI renderers for visual-only needs.
- Do not add public crate exports; keep `transcript_cards` private unless cross-module boundaries require `pub(crate)`.
- Do not store card structs outside TUI display state.

**Verification**
- Add focused unit tests in `src/tui/transcript_cards.rs` for role projection, stable IDs, empty state, streaming assistant label, and redacted text.
- Add diagnostic/local entry tests for non-error `OutputEvent::Diagnostic`, `HookDiagnostic`, canceled-run rows, `session:` / `session ·` rows, and `error:` rows; assert role, sanitized/copy-safe body text, and no raw prefix fallback unless intentionally classified as legacy diagnostic.
- Add negative test that unknown legacy prefixes use safe diagnostic fallback rather than `Empty`.
- Add negative test that card types/effect IDs are not referenced by session/provider modules.

### Phase 2 — Link tool entries to activity data without changing runtime semantics

**What**
- Add display-only transcript/activity link storage in `MissionControlState`, keyed by transcript entry index to `ActivityId` and tool name.
- Populate links in `start_tool_transcript` and preserve them when `finish_tool_transcript` replaces active tool rows.
- For fallback tool results with no active row, create link when call ID is present.
- Normalize link indices when transcript truncation drains old entries; deterministically adjust transcript index links, `active_tool_transcripts`, active thinking indices, and assistant reveal baseline together so no active row points at a shifted or removed transcript entry.
- Use links to enrich tool cards with activity status, metadata, bounded preview, and final detail pointer.

**References**
- `src/tui/state/mod.rs`
- `src/tui/state/activity_state.rs`
- `src/tui/state/transcript_state.rs`
- `src/tui/activity.rs`
- `src/tui/render/activity.rs`
- `src/output.rs`

**Acceptance criteria**
- Tool cards show name, status mark, concise metadata, and bounded redacted preview/detail text.
- Activity pane remains authoritative for lifecycle/detail; transcript cards do not duplicate or conflict with status truth.
- Card grouping does not change activity lifecycle events or tool result continuation.
- Transcript truncation deterministically rewrites/removes display-only transcript index links, active tool rows, active thinking indices, and assistant reveal baseline so subsequent render/selection/effect targeting remains stable.

**Guardrails**
- Do not widen TUI channel capacity, subagent limits, or event delivery semantics.
- Do not parse tool result raw JSON as source of truth when activity metadata already exists.
- Do not leak hook diagnostics/raw hook payloads into provider-visible tool results.

**Verification**
- Unit tests: tool start/result link preservation, failed tool card, missing-link fallback, transcript truncation link normalization for display links plus active tool/thinking/assistant reveal indices, activity detail unchanged after card projection.

### Phase 3 — Implement `parallel_subagents` batch cards

**What**
- Detect `parallel_subagents` via linked tool name and/or existing final transcript summary.
- Render as `SubagentBatch` card, not generic `Tool` card.
- Parent card shows batch status, task count, completed/failed counts, identities metadata when available, and bounded result preview.
- Child rows derive from activity tree children under batch parent where available: `gN`, agent label/persona/identity, status, and last bounded summaries/results.
- Preserve active running progress from `ActiveSubagentTranscript` while the batch is in flight.

**References**
- `src/tui/state/activity_state.rs`
- `src/tui/state/transcript_state.rs`
- `src/tui/transcript_cards.rs`
- `src/output.rs`
- `src/subagents/`
- `src/tools/parallel_subagents*` if present

**Acceptance criteria**
- `parallel_subagents` card summarizes parent batch and child statuses/results in provider event order.
- Child rows/results are redacted and bounded.
- Activity pane tree/detail still shows full operational detail and remains usable.

**Guardrails**
- Do not widen subagent concurrency/limits/nesting.
- Do not expose child-local secrets or raw child payloads.
- Do not replace Activity pane with transcript card detail.

**Verification**
- Unit tests: queued/running/success/failed child rows, identities metadata, final summary counts, failed child redaction, order preservation.

### Phase 4 — Replace transcript render path with card/timeline lines

**What**
- Refactor `src/tui/render/transcript.rs` so `transcript_lines`, `cached_transcript_lines`, and `uncached_transcript_lines` render from `TranscriptVisualLine`s.
- Wide format threshold: use card/timeline layout when transcript text area width is at least 48 columns.
- Compact fallback threshold: below 48 columns, render labels + indentation + minimal separators; no wide borders.
- Wide card style:
  - user prompt: clear turn-start card;
  - reasoning: distinct muted/accent label, never assistant style;
  - tool: compact status/metadata header plus preview lines;
  - subagent batch: parent progress header plus child rows;
  - assistant: Markdown/code rendering via existing `crate::rendering::render` and streaming preview bounds;
  - session/error/diagnostic: compact diagnostic cards.
- Preserve transcript title, context usage title, running/cancel status title, scrollback labels, and empty state.

**References**
- `src/tui/render/transcript.rs`
- `src/tui/transcript.rs`
- `src/tui/transcript_cards.rs`
- `src/rendering/`
- `src/tui/theme.rs`

**Acceptance criteria**
- Wide transcript panes render readable card/timeline styling in existing Matrix theme.
- Narrow panes render readable compact timeline without broken borders, clipped essential labels, prompt corruption, or panics.
- Assistant cards preserve Markdown/code rendering and large streaming preview bounds.
- Chronological order remains prompt → reasoning → tools/subagents → assistant → session/diagnostic/error exactly as existing events provide.

**Guardrails**
- Render code remains deterministic and presentation-only.
- Do not mutate state from draw functions.
- Do not print ANSI/control sequences.

**Verification**
- Line-level tests for each card role in wide and compact modes.
- `TestBackend` tests for no broken narrow output at widths 20, 32, and 47; wide output at 48 and 80.
- Existing assistant streaming preview tests still pass or are updated to assert same preview bounds inside assistant cards.

### Phase 5 — Rewire scroll math and bottom-pinned behavior to card visual text

**What**
- Make transcript row counting use the same `TranscriptVisualLine.copy_text`/display-line source as rendering.
- Update `TranscriptRenderCache` to cache card visual lines and visual row counts by width/layout mode.
- Preserve `transcript_render_scroll`, `transcript_scroll_overflow`, scrollback labels, and bottom-pinned latest behavior during streaming.
- Ensure cache invalidation covers transcript entry changes, activity updates used by cards, selection changes, focus/layout mode, and width threshold changes.

**References**
- `src/tui/state/mod.rs`
- `src/tui/transcript.rs`
- `src/tui/transcript_cards.rs`
- `src/tui/render/transcript.rs`
- `src/tui/input/mouse.rs`

**Acceptance criteria**
- Scroll calculations remain correct with wrapped cards, separators, Markdown-rendered assistant content, and compact fallback rows.
- Bottom-pinned transcript keeps latest output visible while streaming unless user manually scrolled back.
- Scrollback labels still report latest/top/lines-above-latest accurately.

**Guardrails**
- Do not add broad full-screen snapshots as only verification; use focused line/row assertions.
- Do not make render cache durable or provider-visible.

**Verification**
- Unit tests for wrapped card visual row count, overflow, latest/top labels, manual scrollback during streaming, bottom-pinned continuation, and cache invalidation after activity updates.

### Phase 6 — Preserve mouse selection and copy integrity

**What**
- Make `MissionControlState::transcript_visual_text`, `transcript_text_position_for_cell`, `finish_selection`, and selection-highlight rendering use `TranscriptVisualLine` copy-safe text and display-column mapping.
- Exclude decorative borders/timeline glyph noise and TachyonFX artifacts from copied text.
- Include useful labels and body text in copied content.
- Keep selection highlighting aligned across card headers, wrapped body lines, reasoning cards, tool cards, subagent child rows, assistant Markdown lines, and compact fallback.

**References**
- `src/tui/state/mod.rs`
- `src/tui/transcript.rs`
- `src/tui/transcript_cards.rs`
- `src/tui/input/selection.rs`
- `src/tui/input/mouse.rs`
- `src/tui/render/transcript.rs`

**Acceptance criteria**
- Mouse selection highlights correct visual text ranges across card boundaries.
- Copy output is plain readable transcript content, not box-drawing garbage or animation artifacts.
- Existing prompt selection/copy behavior remains unchanged.

**Guardrails**
- Do not derive copy text from Ratatui buffer after effects; source must be card visual line data.
- Do not break soft-wrap selection behavior that avoids inserting fake newlines.

**Verification**
- Mouse tests for selecting across user → reasoning → tool → assistant boundaries.
- Tests for copying wide card labels/body without decorative glyphs.
- Tests for compact fallback selection at narrow widths.
- Existing prompt and transcript word-wrap mouse tests remain passing or are updated only for new plain copied text.

### Phase 7 — Add card-targeted TachyonFX polish after static layout passes

**What**
- Extend `TuiFxKey` with finite card-specific keys where needed: card arrival/finalization and subagent batch progress/final flash.
- Add transcript card target lookup in `src/tui/render/transcript.rs` or `src/tui/transcript_cards.rs`, returning safe visible `Rect`s by `TranscriptCardId` after layout/wrap/scroll.
- Trigger effects from event transitions in `src/tui/mod.rs`/state reducers, not from pure render code.
- Keep effects off in `TuiEffectMode::Off`; reduced mode avoids broad/continuous motion; standard/full use finite small-target effects.
- Reuse existing assistant reveal if still appropriate, retargeted to assistant card body rows.
- Process effects after normal draw through existing `TuiEffects::process_after_draw` path.

**References**
- `src/tui/effects.rs`
- `src/tui/mod.rs`
- `src/tui/render/transcript.rs`
- `src/tui/transcript_cards.rs`
- `src/tui/layout.rs`
- `docs/adr/0029-use-tachyonfx-for-configurable-mission-control-effects.md`

**Acceptance criteria**
- Effects trigger only after static card layout is stable and target safe card areas.
- `off` disables card effects.
- `reduced` avoids broad/continuous motion.
- Effects never alter stored transcript text, selection/copy text, scroll math, provider payloads, session JSONL, tool output, hook payloads, or subagent summaries.

**Guardrails**
- No infinite effects.
- No full-screen transcript effects.
- Guard tiny target rects before creating effects.
- Do not add async runtime or sleep for animation.

**Verification**
- Unit tests for mode gating, tiny target skips, duplicate effect key replacement, resize revalidation, hidden-card cancellation, and selection disabling/canceling reveal when needed.

### Phase 8 — Documentation and final implementation verification

**What**
- Update README or existing feature docs for shipped Mission Control transcript card/timeline behavior, narrow fallback, copy behavior, and `tui.effects` interaction.
- Run focused automated checks first, then full repo checks.
- Perform real-TTY manual smoke after automated checks pass.

**References**
- `README.md`
- `docs/prd/0058-mission-control-transcript-card-timeline.md`
- `docs/adr/0032-display-only-derived-transcript-cards.md`
- `src/tui/*`

**Acceptance criteria**
- User-visible documentation matches shipped behavior.
- PRD-0058 acceptance criteria all have automated or manual verification evidence.
- ADR-0032 boundaries remain intact.

**Guardrails**
- Do not document `mc` as an in-repo Cargo binary.
- Do not mark PRD complete without body and index status update if governance completion is requested separately.

**Verification**
- Commands to run during implementation:
  - `cargo fmt --check`
  - `cargo check`
  - `cargo test tui::transcript`
  - `cargo test tui::state`
  - `cargo test tui::input::mouse`
  - `cargo test tui::effects`
  - `cargo test output`
  - `cargo test`
  - `cargo clippy -- -D warnings`
  - `cargo run --bin magi-code -- --help`
- Manual real-TTY smoke:
  - normal-width prompt → reasoning → tool → assistant run;
  - narrow terminal at widths around 40 and below;
  - live `parallel_subagents` run with multiple children and one failure case if feasible;
  - scroll up/down while streaming and after completion;
  - mouse select/copy across cards;
  - right-column Activity and Git tabs;
  - `tui.effects` off/reduced/standard/full.

## PRD / ADR Acceptance Mapping

| Requirement | Phase(s) | Verification |
|---|---:|---|
| Prompt cards | 1, 4 | role tests, wide/compact render tests |
| Assistant streaming/completed cards with Markdown preview bounds | 1, 4, 5 | assistant preview tests, render tests |
| Reasoning summary cards distinct from assistant | 1, 4 | role/style tests |
| Tool status/metadata/preview cards | 2, 4 | tool projection/render tests |
| Special `parallel_subagents` batch card | 3, 4 | subagent batch/child tests |
| Session/local diagnostic/error cards | 1, 4 | `OutputEvent::Diagnostic`, `HookDiagnostic`, canceled-run, session, error role/body tests plus render tests |
| Chronological ordering | 1, 4 | ordered fixture tests across prompt, reasoning, tool/subagent, assistant, session, diagnostic, error |
| No provider/session/tool semantic changes | 1, 2, 8 | existing provider/session/tool tests, code inspection |
| Narrow fallback | 4, 6 | width 20/32/47 render + selection tests |
| Wide readable card/timeline styling | 4 | TestBackend + manual real-TTY |
| Scroll/wrap/bottom-pinned/scrollback labels | 5 | overflow/latest/top/manual scrollback tests |
| Selection/copy integrity | 6 | mouse/copy tests |
| Activity pane and right tabs unchanged | 2, 3, 8 | activity tests, manual tab smoke |
| TachyonFX display-only polish/gating | 7 | effect mode/target tests |
| Automated coverage for all entry types | 1-7 | focused TUI tests listed above |
| Manual real-TTY verification | 8 | manual smoke checklist |

## Intended Implementation File Impact

- `src/tui/mod.rs`: register `transcript_cards`; trigger card effects after relevant state transitions.
- `src/tui/transcript_cards.rs`: new private display-only projection, visual line, copy/selection mapping helpers; keep private unless cross-module use forces `pub(crate)` visibility.
- `src/tui/transcript.rs`: keep sanitization/wrap helpers; move or adapt visual text helpers to card lines.
- `src/tui/state/mod.rs`: display-only transcript/activity links, cache invalidation, scroll/copy integration.
- `src/tui/state/transcript_state.rs`: metadata helpers reused by card projection.
- `src/tui/state/activity_state.rs`: expose private display helpers as needed for subagent batch rows.
- `src/tui/render/transcript.rs`: card/timeline rendering, compact fallback, target rect lookup.
- `src/tui/render/activity.rs`: no behavior change; tests prove compatibility.
- `src/tui/effects.rs`: finite card-targeted effect keys/targets/mode gating.
- `src/tui/input/mouse.rs`: transcript selection mapping uses card visual lines.
- `README.md` or existing feature docs: shipped user-visible behavior.

## Risks / Unknowns

- **Observed:** current transcript state stores prefix-coded strings; card roles need a derived layer to avoid changing provider/session semantics.
- **Observed:** `parallel_subagents` has richer running state in `ActiveSubagentTranscript` and activity nodes; final transcript row alone is not enough for child rows.
- **Inferred:** adding transcript-entry-to-activity display links is safest way to render final tool/subagent cards without parsing raw tool result content.
- **Observed:** selection/copy currently assumes rendered visual text equals copy text; card decoration breaks that unless visual line mapping is implemented first-class.
- **Unknown until implementation:** exact card target rect math for assistant reveal after Markdown wrapping; verify with TestBackend and real TTY.

## Review Checklist Before Implementation Starts

- Plan covers every PRD-0058 in-scope entry type: prompt, reasoning, normal tools, `parallel_subagents`, assistant, session, local diagnostics, cancellation diagnostics, and errors.
- Current local transcript sources are explicitly mapped and tested: `OutputEvent::Diagnostic`, `HookDiagnostic`, canceled runs, `session:` / `session ·`, and `error:`.
- ADR-0032 display-only boundary is explicit in every phase.
- Activity pane preservation is tested, not assumed.
- Selection/copy is implemented before TachyonFX polish.
- No build/lint/doc verification is claimed before implementation executes commands.
