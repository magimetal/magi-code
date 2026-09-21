# Issue #238 — Hashline `hash_edit` Tool Implementation Plan

## Objective
Port omp Hashline format into magi-code as new Rust `hash_edit` tool, alongside existing `edit`, using `read`-populated snapshot tags and full stale-edit recovery.

## Documentation Decisions
- PRD: skipped. Issue #238 already supplies product acceptance criteria; caller forbids documentation subagents.
- RFC: skipped. Technical direction fixed by issue and omp reference implementation.
- ADR: skipped. Change fits existing tool runtime architecture; no new runtime model, persistence model, or async boundary.

## Observed Inputs
- Rust repo touch points: `src/tools/args.rs`, `capability.rs`, `contract.rs`, `descriptions.rs`, `dispatch.rs`, `runtime.rs`, `fs.rs`, `repo_map.rs`, `src/tool_display.rs`, `src/tools/mod.rs`, `prompts/tools/read.md`, `prompts/tools/edit.md`, `Cargo.toml`, `README.md`, `docs/features/tools-and-safety.md`.
- Existing `read` returns sliced plain lines via `apply_legacy_slice`; no hashline header or snapshot store yet.
- Existing `edit` path uses cwd/root guards, symlink rejection, per-file mutex, cross-process lock, `atomic_write`, checkpoint snapshots, and diff display. Keep behavior untouched.
- Existing `ToolRuntime` clone shares `Arc` services (`mutation_locks`, `fs_cache`, `workspace_walker`, disabled tools). Hashline snapshot store must follow same clone pattern.
- Existing tree-sitter parsers already in `Cargo.toml`: Rust, Python, TypeScript/TSX, Go.
- `prompts/AGENTS.md` absent; root `AGENTS_CUSTOM.MD` says use root guidance and prompt patterns.

## Omp-to-Rust Mapping
| Omp source | Rust target | Notes |
|---|---|---|
| `format.ts` | `src/tools/hash_edit/format.rs` | Constants, `format_hashline_header`, `format_numbered_lines`, xxHash32 low 16 bits uppercase 4 hex, trailing `[ \t\r]` hash normalization. |
| `normalize.ts` | `normalize.rs` | Strip UTF-8 BOM, LF-normalize, restore CRLF/LF. |
| `types.ts` | `model.rs` | `Anchor`, `Cursor`, `Edit`, `FileOp`, `ApplyResult`, `BlockResolution`. |
| `snapshots.ts` | `snapshots.rs` | In-memory bounded per-path version history, seen-line sets, `record`, `by_hash`, `by_content`, `find_by_hash`, `invalidate`, `relocate`. |
| `tokenizer.ts` | `tokenizer.rs` | Line classifier, header parsing, ops, tolerance for stray dot, range separators. |
| `parser.ts` | `parser.rs` | State machine, pending hunk body, bare row tolerance, deferred blanks, `FileOp`, overlap guard. |
| `input.ts` | `input.rs` | Split/merge sections, path/header recovery, parse cache not required. |
| `block.ts` + omp integration `block-resolver.ts` | `block.rs` | Resolve deferred block edits with tree-sitter against tag snapshot/live text. |
| `apply.ts` | `apply.rs` | Pure edit application, line bounds, replacement-boundary repair, after-insert landing repair, first changed line. |
| `recovery.ts` | `recovery.rs` | 3-way merge first, anchor remap second, session-chain replay last. |
| `patcher.ts` + `filesystem.ts` | `tool.rs` | Disk adapter using magi-code guards/locks/atomic writes; validation-before-mutation plus explicit partial-commit diagnostics. |
| `prompt.md` | `prompts/tools/hash_edit.md` | Provider-visible format instructions, compressed for magi-code. |

## Dependencies
- Add `xxhash-rust = { version = "0.8", features = ["xxh32"] }` for `Bun.hash.xxHash32(normalized, 0) & 0xffff` parity.
- Add `similar = "2"` for recovery line diff and no-fuzz patch application/remap support in `hash_edit::recovery`. Keep dependency isolated to recovery code.
- No new binary, no async, no JS runtime dependency.

## Proposed Module Layout
```text
src/tools/hash_edit/
├── mod.rs          # public-to-tools entry: ToolRuntime::hash_edit
├── model.rs        # shared data types
├── format.rs       # constants, tag/hash, display formatting
├── normalize.rs    # BOM + line endings
├── snapshots.rs    # shared in-memory store
├── tokenizer.rs    # lexical line classifier
├── parser.rs       # token executor -> edits/file op/warnings
├── input.rs        # patch sections, section merge, header recovery
├── block.rs        # tree-sitter block resolver + block edit lowering
├── apply.rs        # pure apply engine + repairs
├── recovery.rs     # stale-tag cascade
└── tool.rs         # filesystem integration, locking, atomic write, ToolResult
```

## Implementation Phases

### Phase 1 — Tool contract, args, shared snapshot store skeleton
- What: Add `HashEditArgs { input: String }`, `tool_name::HASH_EDIT`, `ToolCapability::HashEdit`, provider schema, description include, dispatch arm, touched path tracking for successful hash edits, and `ToolRuntime.hashline_snapshots: Arc<Mutex<HashlineSnapshotStore>>`.
- Where: `src/tools/args.rs`, `contract.rs`, `capability.rs`, `descriptions.rs`, `dispatch.rs`, `runtime.rs`, `src/tool_display.rs`, `src/tools/mod.rs`, `src/tools/hash_edit/mod.rs`, `prompts/tools/hash_edit.md` placeholder, new `src/tools/hash_edit/{mod.rs,snapshots.rs}`.
- Why: Makes new tool visible and guarantees runtime clones share session snapshot history.
- Acceptance criteria:
  - `hash_edit` appears in provider tool definitions alongside `edit`.
  - `ToolRuntime::clone_for_cwd_with_subagent_depth` preserves same snapshot store `Arc`.
  - `hash_edit` display label, pending status, summary metadata, touched-path kind, and diff display path compile and render consistently with `edit`.
- Guardrails:
  - Do not alter `ToolCapability::Edit` schema or `src/tools/fs.rs::edit` behavior.
  - Snapshot store remains in-memory for MVP; no JSONL/session persistence unless separate issue asks.
- Verification:
  - Focused unit: schema registration and dispatch-name resolution.
  - Focused unit: clone shares snapshot store via `Arc::ptr_eq`.
  - Focused unit: `tool_display.rs` metadata/diff label path handles `HashEdit`.
  - `cargo check`.

### Phase 2 — Format, normalization, and read hashline output
- What: Implement tag computation and hashline display. Extend `read` so file reads record full normalized text in snapshot store and emit `[path#TAG]` plus `LINE:TEXT` rows in hashline mode.
- Where: `hash_edit/format.rs`, `normalize.rs`, `snapshots.rs`; `src/tools/fs.rs` read path (`read_one_resource`, `read_file_text`, `apply_legacy_slice`); `prompts/tools/read.md`.
- Why: Issue requires `read` to populate snapshot store and provide tag/line anchors consumed by `hash_edit`.
- Details:
  - Hash input: text with trailing `[ \t\r]+` before `\n` or EOF removed; xxHash32 seed 0; low 16 bits; 4 uppercase hex chars.
  - Snapshot text: BOM-stripped, LF-normalized full file text, not sliced display text.
  - Seen lines: refactor read selection return type to include displayed original 1-indexed lines and formatting mode. For no selector/legacy slice, record displayed line range only; for selector ranges, record exact selected lines; for truncated output, mark only fully emitted numbered rows; for `:raw`, avoid hashline formatting and do not treat hidden lines as seen.
  - Post-format cap: enforce `FILE_READ_MAX_BYTES` after adding header and `NN:` prefixes; if formatting truncates, omitted lines are not recorded as seen.
  - Header path: use same resolved path string metadata currently returned (`meta::PATH`) and keep multi-read sections readable.
- Acceptance criteria:
  - Reading file returns `[path#TAG]` header and numbered rows in default hashline mode.
  - Partial read stores same full-file tag but only displayed lines in `seenLines`.
  - Tag changes only when normalized content changes; trailing spaces/tabs/CR do not alter tag.
- Guardrails:
  - Do not hash URL/session/skill/issue/pr reads.
  - Do not bypass existing file byte/line caps.
  - Preserve selector semantics; `:raw` remains raw and non-file resources never hashline-format.
- Verification:
  - Unit tests for `compute_file_hash` against known vectors (include trailing whitespace/CRLF parity).
  - `read` test: output header + line numbers + snapshot `seenLines` for full and partial reads.
  - `cargo test --quiet hashline` or focused module tests.

### Phase 3 — Tokenizer, parser, and section splitting
- What: Port tolerant hashline grammar: headers, all 11 ops, ranges, body rows, comments, stray dot tolerance, bare body auto-prefix warnings, deferred blanks, apply_patch contamination diagnostics, section merge by path.
- Where: `hash_edit/tokenizer.rs`, `parser.rs`, `input.rs`, `model.rs`.
- Why: Converts provider-authored input into typed edits and file-level ops before any filesystem mutation.
- Ops to support:
  - `SWAP`, `SWAP.BLK`, `DEL`, `DEL.BLK`, `INS.PRE`, `INS.POST`, `INS.BLK.POST`, `INS.HEAD`, `INS.TAIL`, `MV`, `REM`.
- Acceptance criteria:
  - Parser returns expected edits/file ops for every op.
  - Tolerates `SWAP 2.=3.:`, bare body rows under body-taking ops, and interior deferred blank lines.
  - Rejects `DEL ...:` with body, `REM` with line ops/body, overlapping duplicate deletes, malformed headers.
- Guardrails:
  - No filesystem access in tokenizer/parser/input modules.
  - Preserve 1-indexed line anchors; never shift anchors during parse.
- Verification:
  - Unit tests per op and tolerance case.
  - Unit test same-path section merge and conflicting tag rejection.

### Phase 4 — Pure apply engine
- What: Port `applyEdits`: validate anchor bounds, apply inserts/deletes bottom-up, support BOF/EOF, replacement groups, trailing phantom newline handling, first changed line, warnings.
- Where: `hash_edit/apply.rs`.
- Why: Core deterministic edit semantics independent of filesystem/recovery.
- Acceptance criteria:
  - `SWAP`, `DEL`, all concrete `INS.*` produce exact output for LF text.
  - Single-line and multi-line replacements use original line numbers, independent of hunk order.
  - No-op apply returns unchanged text and no false first-changed line.
- Guardrails:
  - First pass may port boundary/landing repairs after base apply tests pass; keep repair functions isolated and covered.
  - Do not write files from apply module.
- Verification:
  - Table-driven tests for concrete ops and mixed hunks.
  - Regression tests for replacement boundary echo and `INS.POST` landing repair if ported in same phase.

### Phase 5 — Tree-sitter block resolution
- What: Implement `BlockResolver` for Rust/Python/TypeScript/TSX/Go using existing tree-sitter crates; lower `.BLK` edits to concrete edits before apply/recovery.
- Where: `hash_edit/block.rs`; reuse language detection pattern from `src/tools/repo_map.rs`.
- Why: Issue requires block resolution for `SWAP.BLK`, `DEL.BLK`, `INS.BLK.POST`.
- Implementation notes:
  - Parse full text per call; find smallest named node that starts on requested 1-indexed row and spans multiple lines.
  - Reject unsupported extension, blank/out-of-range, parse error, no node beginning on line, or single-line block for `SWAP.BLK`/`DEL.BLK`.
  - For `INS.BLK.POST`, lower unresolved/closer cases to `INS.POST` with warning per omp behavior.
  - Cache optional: small FIFO `HashMap` in resolver only if tests show repeated parse cost; not required for first implementation.
- Acceptance criteria:
  - `.BLK` ops work in supported languages and return block resolution metadata.
  - Single-line statement block anchors reject with actionable message.
  - Unsupported language yields explicit `.BLK` fallback error, while plain ops still work.
- Guardrails:
  - Do not add new parser crates beyond existing language coverage unless issue explicitly expands scope.
  - Do not make tree-sitter global mutable state unsafe; parser instance local per resolution is acceptable.
- Verification:
  - Unit tests for Rust fn, Rust `impl` method with attribute, Python decorator+def, TS function/class/arrow-containing block, Go func, nested constructs, single-line rejection, and unsupported `.txt`.

### Phase 6 — Recovery cascade and staleness validation
- What: Port stale-tag behavior: live tag validation, mismatch error, head/tail drift warning, 3-way merge, anchor remap, session-chain replay, tag-based path recovery, seen-line guard.
- Where: `hash_edit/recovery.rs`, `tool.rs`, `snapshots.rs`, `input.rs`.
- Why: Issue requires stale tag detection and full recovery instead of blind failure.
- Details:
  - If live normalized hash equals section tag: enforce seen-line guard, apply directly.
  - If tag stale and edit has only `INS.HEAD`/`INS.TAIL`: apply to live with warning.
  - Else use stored snapshot by hash: resolve `.BLK` edits against that stored snapshot text, apply edits to snapshot, generate line diff, apply exact no-fuzz merge to live. If tag is stale and no retained snapshot exists, hard mismatch before block/apply.
  - If merge fails: remap unchanged anchor lines through diff; require one consistent offset.
  - If stored snapshot is not head: session-chain replay when line count equal and anchor content unchanged.
  - Snapshot store bounds: default max 30 canonical paths, 4 versions/path, 64 MiB normalized text total; evict oldest/coldest path histories. Canonical key uses resolved realpath for existing files and parent-realpath fallback for move destinations.
  - If authored path missing: recover only when basename + tag uniquely match retained snapshot and resolved path passes normal write/root guard.
  - Seen-line guard: reject anchors not displayed by `read`; reveal up to 40 full-width lines, merge revealed lines into `seenLines` only when complete and untruncated.
- Acceptance criteria:
  - Tag mismatch fails with current/expected tags when unrecoverable.
  - External insert before target recovers via remap/merge and warns.
  - Prior in-session edit chain recovers when guards pass.
  - Blind partial-read edit rejects until line is seen/revealed.
- Guardrails:
  - Recovery must never write during preflight.
  - Path recovery cannot widen write permission outside existing `edit_absolute_paths`/cwd policy.
  - Hash collision handling uses stored full text equality where possible; tag alone is not identity.
  - Snapshot store scope is one `ToolRuntime` session graph only; no tag reuse across process restart is promised.
- Verification:
  - Unit tests for direct match, unknown tag, external drift recovery, remap, session-chain fallback, seen-line rejection and reveal retry.

### Phase 7 — Filesystem integration and atomic `hash_edit` tool
- What: Implement high-level `hash_edit` tool: parse input, collect canonical source/destination paths, acquire locks, prepare all sections in memory while locks are held, then commit with existing magi-code file safety.
- Where: `hash_edit/tool.rs`; small integration edits in `src/tools/fs.rs` or `src/tools/hash_edit/mod.rs` via `impl ToolRuntime`.
- Why: Delivers user-facing mutation tool with all-or-nothing validation and fresh tag output.
- Details:
  - Args: `{ "input": "[path#TAG]\nSWAP ..." }`.
  - Resolve paths using existing `resolve_existing_path` for edits and `resolve_for_write`/parent guard for `MV` destination.
  - Reject symlink source and destination paths like `edit`; reject directories, source==dest, duplicate canonical targets, existing `MV` destination, and cross-root destination unless existing absolute-path settings explicitly allow it.
  - Collect all canonical source paths and `MV` destinations before reading, sort by canonical path, then acquire in-process `file_lock` and `CrossProcessFileLock` for all paths. Read/validate/apply/commit while locks are held so preflight cannot race a concurrent writer.
  - Validation-before-mutation guarantee: no writes/deletes/moves occur when parse, stale-tag, block, seen-line, path, size, or permission validation fails. Mid-commit IO failure can still leave earlier sections written; report exact written/not-written sections and add tests for that partial-commit diagnostic.
  - Enforce `FILE_EDIT_TARGET_MAX_BYTES`, `FILE_WRITE_MAX_BYTES`, `FILE_EDIT_TEXT_MAX_BYTES` where applicable.
  - Commit with `persistence::atomic_write` for updates and moves that write new content. `REM`: delete only regular files after all validation passes and locks are held, using `std::fs::remove_file`; record checkpoint pre-snapshot before deletion, invalidate snapshot only after successful deletion, and never remove directories or symlink targets. This is intentionally destructive because issue #238 requires `REM`; safety comes from regular-file-only guard, preflight, locks, and checkpoint snapshot.
  - `MV`: write destination content atomically, then remove source only after destination write succeeds; do not overwrite existing destination; relocate snapshot store only after successful move/write+source removal.
  - Record checkpoint snapshots via `record_file_snapshot` for pre/post bytes like `edit`/`write`.
  - On success, update snapshot store with post normalized text, relocate/invalidate for `MV`/`REM`, return fresh `[path#TAG]`, compact bounded diff, warnings, block resolutions.
  - Cap provider-visible `ToolResult.content` with `HASH_EDIT_OUTPUT_MAX_BYTES` (64 KiB unless existing project constant pattern suggests lower). Oversized warnings/block-resolution lists/diff previews are summarized with a truncation marker. Full diff detail, when available, lives in bounded `ToolResultDisplay.edit_diff`/display metadata and must not exceed existing rendering caps.
- Acceptance criteria:
  - Single-section edit writes atomically and returns fresh tag.
  - Multi-section batch validates all sections before first write for semantic failures; mid-commit IO failures report exact partial-write state.
  - `MV` and `REM` update snapshot store and filesystem correctly.
  - Failed parse/staleness/block/seen-line validation writes nothing.
- Guardrails:
  - Existing `edit` tool remains unchanged.
  - No async, no background workers.
  - Do not create files via `hash_edit`; use `write` for new files per prompt.
- Verification:
  - Integration tests with temp dirs for success, multi-section validation failure no-write, mid-commit partial-write diagnostic, move, remove, snapshot invalidation/relocation, symlink rejection, destination-exists rejection.
  - Output cap test: large edit response remains bounded, includes truncation/summary marker, and does not dump full file contents into provider-visible content.

### Phase 8 — Prompt and provider-visible instructions
- What: Add concise `hash_edit` prompt and update `read` prompt to explain hashline default output and `:raw` escape.
- Where: `prompts/tools/hash_edit.md`, `prompts/tools/read.md`, `src/tools/descriptions.rs`, `src/tool_display.rs`, `capability.rs` tests, `README.md`, `docs/features/tools-and-safety.md`.
- Why: Model needs exact format to produce valid patches and re-ground after fresh tags.
- Acceptance criteria:
  - `hash_edit` description names required `input`, `[PATH#TAG]`, ops, body row rules, latest-read tag requirement, `:raw` read escape, and re-read-on-stale rule.
  - Capability description test passes by including new markdown source.
  - README bounded-tools summary and `docs/features/tools-and-safety.md` document `hash_edit`, hashline `read` mode, `:raw`, latest-tag requirement, stale re-read guidance, and coexistence with legacy `edit`.
- Guardrails:
  - Keep prompt compressed; no broad edit-tool behavior changes.
- Verification:
  - Existing `descriptions_match_bundled_markdown_sources` updated.
  - Display metadata/diff preview test for `hash_edit`.
  - Documentation check: README and tools safety docs mention `hash_edit`, hashline `read`, `:raw`, and stale re-read guidance.

### Phase 9 — Test matrix and final verification
- What: Add focused module tests and minimal integration coverage using existing topology.
- Where: `src/tools/hash_edit/*` module tests; `src/tools/tests/mod.rs` or existing `tests/foundation.rs` only if public/runtime behavior needs integration.
- Why: Issue explicitly requires focused tests for format, apply, recovery, staleness, block ops.
- Acceptance criteria mapped to issue checklist below all green.
- Guardrails:
  - No new test topology.
  - Keep fixtures inline/tempdir-based; no generated snapshots with secrets.
- Verification commands:
  - `cargo fmt --check`
  - `cargo check`
  - `cargo test --quiet`
  - `cargo clippy -- -D warnings`

## Acceptance Criteria Mapping
| Issue criterion | Plan coverage |
|---|---|
| `hash_edit` tool registered alongside `edit` | Phase 1, Phase 8 |
| All 11 ops functional | Phase 3, Phase 4, Phase 5, Phase 7 |
| Snapshot store populated by `read`, consumed by `hash_edit` | Phase 1, Phase 2, Phase 6, Phase 7 |
| Read emits `[path#TAG]` header + line numbers in hashline mode | Phase 2 |
| Whole-file hash validation (xxHash32, trailing-whitespace normalization) | Phase 2, Phase 6 |
| Staleness detection: tag mismatch triggers recovery cascade | Phase 6 |
| Full recovery: 3-way merge, anchor remap, session-chain fallback | Phase 6 |
| Seen-line guard | Phase 2, Phase 6 |
| Block resolution via tree-sitter for `.BLK` ops | Phase 5 |
| Parser tolerance: stray dot, bare body rows, deferred blanks | Phase 3 |
| Post-apply returns fresh tag + updates snapshot | Phase 7 |
| Prompt instructions for hashline mode | Phase 8 |
| Focused tests covering format, apply, recovery, staleness, block ops | Phase 9 |

## Risks / Unknowns
- Snapshot store sharing: missed `Arc` clone in `ToolRuntime::clone_for_cwd_with_subagent_depth` breaks subagent/hash_edit continuity. Mitigation: explicit `Arc::ptr_eq` test.
- Tree-sitter block semantics: generic smallest-starting-node heuristic may diverge from omp native `blockRangeAt`, especially decorators/attributes and nested constructs. Mitigation: explicit start-line-only contract, stale-block resolution against tagged snapshot, parity tests for decorators/attributes/nested constructs, and clear single-line/unresolved rejection.
- In-memory snapshots only: tags do not survive process/session restart. Accepted MVP because issue says session-chain fallback and no persistence requirement; prompt must say latest current session read.
- Recovery complexity: 3-way merge/remap can corrupt if too permissive. Mitigation: no-fuzz patch application, unchanged-anchor validation, one consistent offset, hard mismatch when uncertain.
- `REM` destructiveness: plan chooses `std::fs::remove_file` for issue-required file removal. Mitigation: regular-file-only guard, symlink/directory rejection, locks before read, validation-before-mutation, checkpoint pre-snapshot, snapshot invalidation only after success, tests for no-write validation failure and partial-commit diagnostics.
- Hash collisions: 16-bit tag can collide. Mitigation: store versions by full text, dedup by `(hash,text)`, prefer most recent by hash, and use recovery guards.

## Ready for Code-Writing Subagent
YES
