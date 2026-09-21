# Plan: Cascading AGENTS.md Subdirectory Discovery

- **Date:** 2026-06-27
- **Status:** Draft for implementation handoff
- **Objective:** Add opt-in runtime discovery of subdirectory `AGENTS.md` files when built-in tools touch local paths, inject newly discovered instructions as provider-visible turns, surface them in transcript/activity tree, dedupe for full session.
- **Setting gate:** `instructions.subdir_discovery` (default `false`).
- **PRD:** needed: new user-facing prompt/session/TUI behavior with non-obvious boundaries. Existing draft: `docs/prd/0069-cascading-agents-subdirectory-discovery.md`; activate before implementation starts.
- **ADR:** skipped for planned v1 because implementation stays inside existing tool lifecycle, provider-context replay, settings, and cwd/root safety boundaries. Adding a narrow local-only session audit event is OK if it follows existing JSONL/redaction patterns and does not change provider replay semantics. Create ADR only if implementation changes root trust, provider replay architecture, or introduces a context-epoch subsystem.
- **RFC:** skipped: one viable path exists using existing provider-context injection + session replay. No unresolved public API/protocol tradeoff.

## Research Findings

### Observed: opencode prior art

- `/Users/magimetal/Dev/_third-party/opencode/packages/core/src/instruction-context.ts`: resolves active directory + project directory, verifies active dir is inside project, walks upward for `AGENTS.md` via `fs.up({ targets: ["AGENTS.md"], start, stop })`, dedupes resolved paths with global config `AGENTS.md`, treats missing discovered project file as unavailable instead of silently partial loading.
- `/Users/magimetal/Dev/_third-party/opencode/packages/core/src/system-context/index.ts`: models instruction context as typed system context with baseline/update/remove text and structured snapshots.
- `/Users/magimetal/Dev/_third-party/opencode/packages/core/src/session/context-epoch.ts`: persists baseline/snapshot per session, reconciles later context changes, emits context update text.

### Observed: magi-code internals

- `src/instructions/mod.rs`: startup loads user `~/.magi-code/AGENTS.md`, explicit project/root `AGENTS.md`, then `instructions.additional_markdown_paths`; current comment explicitly avoids arbitrary ancestor scan and `CLAUDE.md`.
- `src/agent/prompt.rs`: startup `InstructionFile`s render under `<Additional-Context-Files><Context File=...>...</Context>` in initial system prompt.
- `src/config/settings.rs`: `Settings.instructions` exists; `InstructionsSettings` currently has `additional_markdown_paths` plus flattened extras.
- `src/agent/tool_lifecycle.rs`: tool lifecycle records `ToolResult`, builds `ProviderToolResult`, runs after-tool hooks, and persists provider context items as `SessionEventKind::ProviderContextItem`.
- `src/context/replay.rs`: `ProviderContextItem` replays as provider-visible message; local-only events stay out of provider replay.
- `src/output.rs`, `src/tui/state/output_events.rs`, `src/tui/activity.rs`: hook provider-context injection already has nearby transcript/activity plumbing, but hook labels are not suitable for this feature.
- `src/tools/runtime.rs`, `src/tools/dispatch.rs`: `ToolRuntime` owns canonical cwd/root boundary and absolute-path settings; dispatch currently returns only `ToolResult`, so touched-path metadata needs crate-private outcome.

## Core Design

### Hook point

- **Where:** after built-in tool dispatch records `ToolResult`, before provider continuation, in `src/agent/tool_lifecycle.rs` / `run_tool_lifecycle()` path.
- **Why:** instruction applies because a tool touched a path; provider must see tool result first, then newly applicable instruction turn before next request.
- **Required order:** `function_call` → `tool_result` → `subdir instruction provider_context_item(s)` → `after-hook provider_context_item(s)`.

### Injection mechanism

- Use existing dynamic context path: `ProviderConversationItem::Message(ChatMessage::user(rendered_instruction_context))`.
- Persist each successful load in two records:
  1. provider-visible `SessionEventKind::ProviderContextItem` with replay-safe metadata:

```json
{
  "role": "user",
  "content": "<Additional-Context-Files>...",
  "source": "subdir_agents",
  "path": "/canonical/project/subdir/AGENTS.md"
}
```

  2. local-only audit/dedup event, e.g. `SessionEventKind::SubdirInstructionLoad`, with no raw content:

```json
{
  "source": "subdir_agents",
  "path": "/canonical/project/subdir/AGENTS.md",
  "status": "success",
  "bytes": 1234,
  "content_hash": "sha256:..."
}
```

- Replay consumes provider context `role` + `content` as today.
- Dedup seeding scans full raw session JSONL local audit events, not only provider replay window, so compaction/replay cutoffs cannot cause reinjection.
- Do not mutate tool output or append opencode-style `<system-reminder>` to tool results.

### Render format

One provider-context item per discovered file:

```text
<Additional-Context-Files>
<Context File=/absolute/path/to/subdir/AGENTS.md>
...content...
</Context>
</Additional-Context-Files>
```

### Dedup state

- Owner: per-session/per-run state, e.g. `src/agent/subdir_instructions.rs`, owned from `PrintTurnState` or tool lifecycle run state.
- Key: canonical absolute `PathBuf`; never basename or relative path.
- Seed from canonical startup instruction paths (`User`, `Repository`, `Configured`) before only rendered system prompt remains.
- Seed from full raw session JSONL local `SubdirInstructionLoad` events with `source=subdir_agents`; fallback older sessions may also scan provider-context metadata.
- Scope: session-local. Parent and child subagents do not share sets.
- Policy: once successful load audit event is recorded, do not inject that canonical file again in that session, including after resume, compaction, cancellation, or failed provider continuation.

### Triggering rule

When `instructions.subdir_discovery == true`, trigger only after local built-in tool action resolved/touched eligible local path(s) through existing safety checks.

Eligible v1 tools:

- `read`: `path`, `paths[]`; per-file success matters for multi-read partials.
- `view_image`: `path`.
- `edit`: `path` after resolver succeeds; if edited file itself is `AGENTS.md`, do not inject that file from the same edit action; later independent touch may load it.
- `write`: target path/parent after resolver succeeds; if written file itself is `AGENTS.md`, do not inject that file from the same write action; later independent touch may load it.
- `grep`: explicit `path`; absent path means cwd/root only, no subdir injection.
- `find`: explicit `path`; absent path means cwd/root only, no subdir injection.
- `list_files`: `path`.
- `ast_grep`: explicit `path`; absent path means cwd/root only, no subdir injection.

Excluded v1 triggers:

- `bash` command text, browser commands/screenshot paths, web/code search URLs, skill references, MCP tool args, subagent parent cwd.
- Any resolved touched path outside `ToolRuntime.cwd_canonical`, even when the tool itself is allowed to access that absolute path.

### Boundary and safety

- Use `ToolRuntime.cwd_canonical` / existing tool resolver as root boundary.
- Discovery never runs before tool permission/path validation.
- If resolved touched path is outside `cwd_canonical`, discovery is no-op for that path; do not walk outside-root ancestors.
- For each touched path inside root, start at directory itself or file/write-target parent.
- Walk nearest-first toward root; stop before root; root `AGENTS.md` is already in startup system prompt.
- Candidate must be exactly `AGENTS.md`.
- Canonicalize existing candidates; skip if outside root or equal to root `AGENTS.md`.
- No `CLAUDE.md`, globs, recursive pre-scan, watchers, async runtime, or wider absolute-path access.
- Read UTF-8 with bounded size. Oversized/unreadable/non-UTF-8 files produce sanitized local diagnostics and no provider-visible content.

### Activity/transcript integration

- Add instruction-specific display event or generalize provider-context display with `source` enum; do not reuse hook fields (`phase`, `hook_label`).
- Required visible label: `Loaded subdirectory instructions: <path>`.
- Activity node should be child of triggering tool activity, kind `InstructionDiscovery` or generalized context-injection kind with `source=subdir_agents`.
- Metadata: `source=subdir_agents`, `path`, `status`, `bytes`.
- Live TUI and reopened session history must show same event; hydrate from local audit event or provider-context metadata.
- Content preview, if any, must be redacted/bounded; summary-only is acceptable.

## Sequenced Implementation Steps

### 1. Add setting

- **What:** Add `subdir_discovery: bool` to `InstructionsSettings`.
- **Where:** `src/config/settings.rs`, schema tests, `config/example.settings.json` if present, README/docs settings examples.
- **Why:** Required default-off exact key.
- **Acceptance criteria:** Missing key defaults false; JSON true enables feature; schema includes boolean property; default serialization follows existing pattern.
- **Guardrails:** Do not rename key or change `additional_markdown_paths`.
- **Verification:** focused settings parse/schema tests.

### 2. Add discovery module

- **What:** Implement ordered ancestor walk and bounded file load.
- **Where:** `src/instructions/subdir.rs`, re-export crate-internal from `src/instructions/mod.rs`.
- **Why:** Keep path walk/test surface separate from tool execution.
- **Acceptance criteria:** Tests cover nearest-first order, root skip, above-root stop, outside-root absolute touched path no-op, duplicate spellings, symlink inside root, symlink escape skip, invalid/oversized diagnostics, self-authored `AGENTS.md` via write/edit not loaded in same action.
- **Guardrails:** Canonicalize root and existing candidates; no lexical-only boundary checks.
- **Verification:** focused `instructions` tests.

### 3. Add touched-path dispatch outcome

- **What:** Add crate-private dispatch outcome containing `ToolResult` plus ordered `Vec<TouchedPath>` with canonical path, kind, success, and `inside_root`/eligibility.
- **Where:** `src/tools/dispatch.rs`, `src/tools/runtime.rs`; keep existing `dispatch()` returning `ToolResult`.
- **Why:** Lifecycle needs actual resolved paths without scraping result text/metadata.
- **Acceptance criteria:** Eligible tools emit bounded resolved touched paths only after normal resolver succeeds; excluded tools emit none; multi-read tracks successful paths even when aggregate result fails; allowed absolute path outside cwd never triggers discovery.
- **Guardrails:** Do not loosen absolute-path settings. Do not parse shell/MCP/browser strings.
- **Verification:** tool dispatch tests.

### 4. Add session-local dedup state

- **What:** Add state helpers `seed_initial()`, `seed_from_full_session_log()`, `claim(path)`.
- **Where:** new `src/agent/subdir_instructions.rs`; initialize near `AgentSession`/`PrintTurnState` setup in `src/agent/runner.rs` and session open/resume prep.
- **Why:** Dedup must survive full session, resume, failure/cancellation, and compaction replay cutoffs.
- **Acceptance criteria:** Two tools touching same subtree inject once; configured nested markdown path prevents reinjection; resumed and compacted sessions skip prior injected path; failed/cancelled post-injection continuation does not reinject.
- **Guardrails:** No static/global state; no parent-child sharing.
- **Verification:** agent/session tests.

### 5. Wire lifecycle injection

- **What:** Run discovery after tool result persistence and before after-hook context append; append provider context; persist audit + provider records; emit display events.
- **Where:** `src/agent/tool_lifecycle.rs` and callers carrying state/settings.
- **Why:** Deterministic provider order and visible session history.
- **Required shape:** `ToolExecutionOutcome::Dispatched` returns `subdir_context_items` separately from `after_hook_context_items`, or `run_tool_lifecycle()` otherwise receives both separately.
- **Required append order:** append provider tool result → persist/append subdir item(s) → persist/append after-hook items.
- **Acceptance criteria:** Provider item order and JSONL order match required order; disabled setting emits nothing; partial multi-read injects successful touched files.
- **Guardrails:** Do not mutate tool result. Respect cancellation checks. Discovery errors remain local redacted diagnostics.
- **Verification:** lifecycle tests with after-hook ordering and JSONL order.

### 6. Persist, replay, and history-hydrate safely

- **What:** Add subdir-specific persistence helper for local audit/dedup event plus provider-visible context item.
- **Where:** `src/agent/tool_lifecycle.rs`, `src/context/replay.rs`, `src/sessions/mod.rs`, `src/tui/sessions/history.rs`.
- **Why:** Injected turn must be replayable; local event enables full-session dedup and reopened TUI history.
- **Acceptance criteria:** JSONL has one local audit event and one `provider_context_item` per loaded file; replay reconstructs user message; dedup scans full JSONL audit events; reopened Mission Control shows subdir instruction load row/activity.
- **Guardrails:** Local audit event stores no raw instruction content. Do not bypass redaction or atomic append contracts.
- **Verification:** persistence/replay/history tests, including compacted session and failed/cancelled continuation after injection.

### 7. Add transcript/activity display

- **What:** Add `OutputEvent::SubdirInstructionInjection` or generalized context injection display source enum.
- **Where:** `src/output.rs`, `src/tui/state/output_events.rs`, `src/tui/activity.rs`, `src/tui/sessions/history.rs`.
- **Why:** Requirement says visible in transcript + activity tree.
- **Acceptance criteria:** Transcript row says `Loaded subdirectory instructions: <path>`; activity child appears under triggering tool; metadata includes source/path/status/bytes; default output sinks handle new event.
- **Guardrails:** No full raw content unless redacted/bounded.
- **Verification:** TUI reducer/activity/history tests.

### 8. Subagent isolation

- **What:** Ensure cloned tool runtimes/subagent sessions carry setting value but own dedup state.
- **Where:** `src/tools/runtime.rs::clone_for_cwd_with_subagent_depth`, `src/subagents/*`, `src/agent/runner.rs`.
- **Why:** Child should discover child-local instructions; parent should only see normal subagent result.
- **Acceptance criteria:** Parent and child dedup sets independent; child obeys child cwd/root boundary.
- **Guardrails:** Do not share `Arc<Mutex<HashSet<PathBuf>>>` across parent/child.
- **Verification:** subagent isolation test if harness exists; otherwise cloned runtime config + state test.

### 9. Docs

- **What:** Document setting, behavior, order, boundaries, triggers, persistence/provider-visible warning.
- **Where:** `README.md`, likely `docs/features/instructions-prompts-skills-and-agents.md` if present, `config/example.settings.json` if present.
- **Why:** New prompt behavior affects user trust/auditability.
- **Acceptance criteria:** Docs state default false, exact JSON example, nearest-first, root boundary, dedupe, unsupported bash/MCP parsing, and secret caution.
- **Guardrails:** Do not claim support beyond v1 triggers.
- **Verification:** read docs after edit.

## Test Matrix

- Settings: default false, true parse, schema property.
- Discovery: nearest-first, root excluded, above-root excluded, outside-root absolute no-op, already-loaded skip, symlink in-root ok, symlink escape skip, invalid file diagnostics, self-authored `AGENTS.md` write/edit not loaded same action.
- Trigger tools: read single/multi partial, view_image, edit, write new/existing, grep/find/list_files/ast_grep explicit path, absent path no-op, excluded tools no-op, allowed absolute outside cwd no scan.
- Lifecycle: provider order, JSONL order, disabled no-op, failed/blocked no-op except successful multi-read paths, duplicate skipped, cancellation safe.
- Persistence/replay: local audit event plus `provider_context_item` source/path metadata, replay user message, resume from full JSONL, compaction no reinjection, failed/cancelled post-injection no reinjection.
- TUI: transcript row and activity child with exact label/metadata, live and reopened session history.
- Subagents: child-local discovery and dedup; no parent leakage.

## Verification Commands

Run after implementation:

```bash
cargo fmt --check
cargo check
cargo clippy -- -D warnings
cargo test --quiet
```

User requested `cargo test`; project guidance prefers `cargo test --quiet` to avoid bounded-output broken pipe. If final validation environment permits, run both `cargo test --quiet` and plain `cargo test`.

## Risks / Unknowns

- **Touched-path extraction:** dispatch outcome touches many tools; keep wrapper compatibility to avoid broad call-site churn.
- **Resume/compaction dedup:** seed from full raw session JSONL local audit events, not replay window; older sessions fallback to provider_context metadata.
- **Failed/cancelled continuations:** once local audit event records successful injection, session will not reinject same file; tests must prove transcript/JSONL behavior.
- **Self-authored instructions:** write/edit of `AGENTS.md` can create model-self-authored rules. V1 does not inject the directly written/edited `AGENTS.md` in same action; later independent touches may load it.
- **Prompt precedence:** runtime injections are nearest-first per opencode prior art and PRD expectation. Startup user/root/configured order unchanged.
- **Prompt bloat:** many nested files can increase context. Bound file reads and dedupe; no recursive pre-scan.
- **Display secrets:** instruction content is provider-visible by design; transcript/activity should show summary or redacted bounded preview only.
- **Future live reconciliation:** opencode context epoch handles changed/removed instruction files. V1 does not refresh already injected files; add ADR/RFC if live context epoch becomes requirement.

## Ready Handoff

Implement v1 with existing provider-context item path plus local audit/dedup event. Do not mutate tool output or rebuild system prompt mid-turn. Feature default-off, bounded by cwd/root, session-local dedup, visible in transcript/activity/history, replay-safe through existing JSONL contracts.
