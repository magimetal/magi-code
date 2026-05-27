# Issue #19 Hook Context Metadata Implementation Plan

## Objective

Implement Issue #19 on `main`: hook stdin gains stable OpenCode/git-ai-style context metadata, canonical affected-path hints, documented schema versioning, subagent-local context, and safe large full-payload capture. Scope follows PRD-0047 and ADR-0028.

## Grounding

- Issue: `https://github.com/magimetal/magi-code/issues/19`
- Product scope: `docs/prd/0047-hook-context-metadata-and-payload-capture.md`
- Architecture decision: `docs/adr/0028-versioned-hook-context-envelope-and-payload-capture.md`
- Current feature docs: `docs/features/tool-call-hooks.md`
- Current runtime seams: `src/hooks.rs`, `src/agent/tool_lifecycle.rs`, `src/agent.rs`, `src/agent_runner.rs`, `src/output.rs`, `src/tools/mod.rs`, `src/subagents/mod.rs`

## Assumptions

- Use ADR-0028 schema identity `"magi-code.tool_hook"` and numeric `schema_version: 1` unless implementation review chooses another explicit value.
- Keep legacy top-level `phase`, `hook`, `tool`, `cwd`, `payload_mode`, `request`, and `result` in v1 for PRD-0047 compatibility while adding structured `context`, `affected_paths`, `payload`, and `payload_ref` fields.
- When `payload_ref` is used, legacy top-level `request` and `result` must contain only bounded summaries or explicit overflow markers with original byte counts and omitted field names. They must never retain the full large bytes that forced spill/ref behavior.
- Large full payload overflow uses ADR-0028 file-backed payload references by default; if file capture hits a hard cap or safety failure, hook still receives valid JSON with explicit omitted/too-large status.
- Retention defaults ephemeral: full/sensitive payload spill files are deleted after each hook process exits unless explicit local retention is added later by separate config work.
- Provider/session isolation means hook-only envelope fields, payload refs, spill paths, raw spill bytes, and hook diagnostics stay local-only. It does not mean normal provider-visible tool results are removed or changed.

## Phase 1 — Inspect and map existing hook/session/tool context

### Task 1.1: Hook payload and failure path inventory
- **What:** Inspect current hook data flow from payload construction through process spawn and lifecycle/session records.
- **References:** `src/hooks.rs`, especially `HookRuntime::run_phase`, `build_payload`, `run_command`, `HookLifecycleRecord::to_session_payload`; `docs/features/tool-call-hooks.md`.
- **Acceptance criteria:** Inventory identifies current JSON keys, stdin cap behavior, lifecycle allowlist, redaction paths, legacy `request`/`result` shape, and tests that must change or remain stable.
- **Guardrails:** Do not change hook failure policies, timeout/output bounds, command preflight, or lifecycle allowlist except where required to avoid leaking payload refs/spill diagnostics.
- **Verification:** Review later diff confirms only scoped hook payload/runtime changes and no unrelated hook behavior changes.

### Task 1.2: Runtime metadata source inventory
- **What:** Identify canonical sources for `session_id`, `session_path`, `provider_id`, `model_id`, `agent_id`, `invocation_mode`, `turn_id`, and `message_id`.
- **References:** `src/agent.rs` (`AgentRunRequest`, `AgentSession`, turn loop), `src/agent_runner.rs` (`ProviderRunOptions`, provider/model selection, primary agent), `src/cli/print.rs`, `src/cli/interactive.rs`, `src/tui/mod.rs`, `src/subagents/mod.rs`, `src/sessions/mod.rs`.
- **Acceptance criteria:** Each metadata field has one documented source or documented `null`/omission behavior for `print`, `shell`, `mission_control`, `subagent`, and no-session runs.
- **Guardrails:** Do not scrape provider messages, shell output, command text, environment, credentials, or raw SSE bodies to synthesize metadata.
- **Verification:** Add source table to docs update in Phase 6; tests in Phase 7 cover available/unavailable fields.

## Phase 2 — Add typed hook envelope and context carrier

### Task 2.1: Define typed hook envelope structs
- **What:** Replace ad hoc `serde_json::json!` payload construction with typed structs for schema, hook, tool, context, affected path, inline payload, payload summary, overflow marker, and payload reference, serializing through serde.
- **References:** `src/hooks.rs`; ADR-0028 Decision and Implementation Impact; PRD-0047 In Scope.
- **Acceptance criteria:** Before/after hook stdin includes top-level `schema`, `schema_version`, `phase`, `hook`, `tool`, `context`, `affected_paths`, `payload`, and `payload_ref`; legacy top-level `cwd`, `payload_mode`, `request`, and optional `result` remain readable. If `payload_ref` is non-null, legacy `request`/`result` are bounded summaries or overflow markers only, with no full large payload bytes.
- **Guardrails:** Keep redacted payload mode default. Do not expose hook command, stdout/stderr, credentials, account ids, auth codes, bearer headers, raw command bodies, file contents, provider messages, payload refs, or spill paths outside the local hook boundary.
- **Verification:** Unit tests assert required fields and legacy fields exist for before/after payloads; overflow tests assert full large bytes are absent from top-level legacy `request`/`result` whenever `payload_ref` is present.

### Task 2.2: Extend local dispatch context for hook metadata
- **What:** Extend `ToolDispatchContext` or add a nested hook-context field that can carry session, provider/model, agent, invocation mode, turn/message IDs, subagent flag, and payload artifact root from agent runtime to hooks.
- **References:** `src/output.rs` (`ToolDispatchContext`), `src/agent/tool_lifecycle.rs`, `src/agent.rs`, `src/agent_runner.rs`, `src/subagents/mod.rs`.
- **Acceptance criteria:** Hook runtime receives metadata without making it provider-visible and without changing normal provider-visible tool results.
- **Guardrails:** Keep TUI state display-only; do not serialize TUI layout/focus state into sessions or provider payloads. Isolation assertions must target only hook-only envelope/ref/spill/diagnostic data, not expected tool result text or structured output sent back to providers.
- **Verification:** Tests prove provider requests, provider continuations, session replay inputs, and parent subagent summaries omit hook envelope, payload refs, spill paths, raw spill bytes, and hook diagnostics while preserving normal provider-visible tool results.

### Task 2.3: Add explicit invocation mode plumbing
- **What:** Define explicit `InvocationMode` and thread it through `ProviderRunOptions`, `AgentRunRequest`, and the hook metadata carrier.
- **References:** `src/agent_runner.rs` (`ProviderRunOptions`), `src/agent.rs` (`AgentRunRequest`), `src/cli/print.rs`, `src/cli/interactive.rs`, `src/tui/mod.rs`, `src/subagents/mod.rs`, `src/hooks.rs`.
- **Acceptance criteria:** Callers set exact values: `print` for `--print`, `shell` for classic interactive CLI, `mission_control` for TUI/Mission Control runs, and `subagent` for child agent runs. Hook `context.invocation_mode` serializes these values consistently.
- **Guardrails:** Do not infer invocation mode from prompt text, model output, terminal state, env vars, or provider metadata. Do not default subagent runs to parent mode.
- **Verification:** Focused tests or constructor assertions cover each caller path and serialized hook context value.

## Phase 3 — Thread canonical metadata through main and subagent runs

### Task 3.1: Main run metadata
- **What:** Populate context fields for main print, classic shell, and Mission Control runs: `session_id`, `session_path`, `provider_id`, `model_id`, `agent_id`, `invocation_mode`, `turn_id`, `message_id`, `subagent: false`, and timestamp.
- **References:** `src/agent_runner.rs`, `src/agent.rs`, `src/cli/print.rs`, `src/cli/interactive.rs`, `src/tui/mod.rs`, `src/primary_agents.rs`.
- **Acceptance criteria:** Active-session runs include `session_id` and `session_path`; no-session runs serialize documented null/absence; provider/model match `ProviderSelection`; `invocation_mode` distinguishes `print`, `shell`, and `mission_control`; `agent_id` is selected primary agent id when available, otherwise documented default/null.
- **Guardrails:** Do not route `OPENAI_API_KEY`, `MC_API_KEY`, OAuth access tokens, account ids, or auth store data into the hook envelope.
- **Verification:** Focused tests cover each invocation mode and no-session behavior with fake providers/tools.

### Task 3.2: Turn/message identity
- **What:** Generate local stable per-run turn IDs and per-tool-call message IDs at the agent turn loop boundary.
- **References:** `src/agent.rs`, `src/agent/turn_state.rs`, `src/agent/tool_continuation.rs`, `src/agent/tool_lifecycle.rs`.
- **Acceptance criteria:** Every tool hook in one provider/tool iteration shares a deterministic local `turn_id`; each hook payload has a `message_id` that is stable for before/after of the same tool call and does not depend on provider private message IDs.
- **Guardrails:** Do not expose hidden reasoning or provider internals; use local UUID/activity/tool-call-derived IDs only.
- **Verification:** Unit test proves before/after for same call share `message_id`, different calls differ, and replay/continuation output remains unchanged.

### Task 3.3: Subagent-local metadata
- **What:** Ensure inherited child hooks receive child-local session path/id, cwd, invocation mode, agent/identity labels, turn/message IDs, and parent correlation fields if safe.
- **References:** `src/subagents/mod.rs`, `src/agent_runner.rs`, `src/agent/tool_lifecycle.rs`, `docs/prd/0047-hook-context-metadata-and-payload-capture.md`, `docs/adr/0028-versioned-hook-context-envelope-and-payload-capture.md`.
- **Acceptance criteria:** Child hook envelopes identify child session/cwd, use `invocation_mode: "subagent"`, and can be associated to parent activity without leaking child hook internals into parent `parallel_subagents` provider output.
- **Guardrails:** Parent provider continuation and parent session provider-visible replay must not include child hook payloads, payload refs, spill paths, stdout/stderr, or lifecycle diagnostics beyond sanitized existing behavior. Normal sanitized child tool results that are intentionally returned by `parallel_subagents` must remain intact.
- **Verification:** Subagent tests assert child session JSONL has child-local hook lifecycle while parent provider request/results omit hook internals and preserve expected user-facing subagent result content.

## Phase 4 — Implement affected path extraction

### Task 4.1: Add allowlisted path extractor
- **What:** Add bounded helper that derives `affected_paths` objects from structured tool request/result fields.
- **References:** `src/hooks.rs`, `src/tools/args.rs`, `src/tools/mod.rs`, `src/tools/fs.rs`, `src/tools/contract.rs`.
- **Acceptance criteria:** `read.path`, `write.path`, `edit.path`, and `ffgrep.path` produce entries with `path`, `kind`, and `source`; `bash` does not parse `command` text and emits empty list unless safe structured metadata exists. Supported `kind` values are `read_target` for `read`/`ffgrep`, `write_target` for `write`, `edit_target` for `edit`, and `unknown` only for future safe structured metadata where access direction cannot be known.
- **Guardrails:** Do not inspect file contents, command text, stdout/stderr, model prose, or arbitrary JSON strings for path guesses. Normalize only with existing cwd/root safety semantics where possible.
- **Verification:** Unit tests cover read/write/edit/ffgrep positive cases, `kind` values, `source` values, bash non-parsing, absolute path policy, unsafe normalization omission, duplicate/bounded array behavior, and bounded string length.

### Task 4.2: Add path safety and symlink/root tests
- **What:** Add explicit tests for affected-path normalization against cwd/root boundaries and symlink attempts.
- **References:** `src/hooks.rs`, `src/tools/fs.rs`, existing cwd/root guard tests.
- **Acceptance criteria:** Paths outside allowed roots, unsafe absolute paths, traversal attempts, and symlink-mediated escapes are omitted or reported only as sanitized diagnostics; no affected-path entry broadens tool access or implies a file was safe when existing tool guards would reject it.
- **Guardrails:** Do not weaken filesystem guard tests or introduce new canonicalization behavior that follows unsafe symlinks.
- **Verification:** Focused tests assert affected-path output for root-contained paths and omission for traversal/symlink/root escape cases.

### Task 4.3: Document semantics and limits
- **What:** Document path kinds, source fields, normalization, omission behavior, and why shell command paths are not inferred.
- **References:** `docs/features/tool-call-hooks.md`, PRD-0047 affected-path criteria, ADR-0028 affected-path decision.
- **Acceptance criteria:** Hook users can consume `affected_paths` without parsing tool-specific payloads and understand best-effort limits. Docs list `kind` values: `read_target`, `write_target`, `edit_target`, and `unknown`.
- **Guardrails:** Do not promise complete shell or arbitrary tool path inference.
- **Verification:** Docs review confirms examples for `write`, `read` or `ffgrep`, and empty `bash` path list.

## Phase 5 — Add safe large full-payload overflow

### Task 5.1: File-backed payload writer
- **What:** Implement runtime-owned payload spill files for full payloads whose serialized envelope would exceed `HOOK_MAX_STDIN_BYTES`.
- **References:** `src/hooks.rs`, `src/persistence.rs`, `src/sessions/mod.rs`, ADR-0028 Payload serialization/Path safety/Retention.
- **Acceptance criteria:** Oversized full request/result bodies create private session-scoped artifact files when a session exists or private process temp files otherwise; hook stdin stays under cap and includes `payload_ref` with canonical path, byte length, payload mode, media type, and optional digest.
- **Guardrails:** No user-chosen spill paths; no symlink-following writes; private permissions where supported; atomic writes where practical; payload refs remain local-only and provider-invisible.
- **Verification:** Tests prove oversized payload no longer fails before spawn solely due to stdin size and file path is under runtime-owned root.

### Task 5.2: Spill permissions, lifetime, and root safety
- **What:** Enforce and test spill storage roots, private permissions, atomic write behavior where practical, and default cleanup lifetime.
- **References:** `src/hooks.rs`, `src/persistence.rs`, `src/sessions/mod.rs`, ADR-0028 Path safety and Retention.
- **Acceptance criteria:** Session spill directories are runtime-owned under the session/artifact area; temp spill directories are process-private; Unix directories use `0700` and files use `0600` where supported; filenames are unique/unguessable; files are deleted after the hook process exits by default.
- **Guardrails:** Do not accept user-supplied spill roots in this issue. Do not keep full/sensitive spill files after hook exit unless a separate explicit local retention feature is implemented.
- **Verification:** Tests cover permission bits on Unix, cleanup after success/failure, unique names, no symlink-following writes, canonical root containment, and safe behavior when cleanup fails.

### Task 5.3: Omission fallback and legacy summaries
- **What:** Add hard maximum/serialization failure fallback that emits valid JSON with `payload.status: "omitted_too_large"` or equivalent, plus bounded legacy summaries for `request`/`result`.
- **References:** `src/hooks.rs`, ADR-0028 Retention and Verification.
- **Acceptance criteria:** If spill cannot be created or exceeds hard cap, hook still receives complete context; top-level legacy `request`/`result` identify omitted fields, original byte counts, and reason, without raw large payload bytes; cleanup diagnostics are sanitized.
- **Guardrails:** Never truncate JSON sent on stdin. Never persist raw full payloads, payload refs, spill paths, or hook diagnostics to provider replay by default.
- **Verification:** Tests cover omitted status shape, bounded legacy summaries, no raw payload bytes in hook stdin when omitted/ref is used, cleanup failure sanitized diagnostics where feasible, and no raw payload bytes in session/provider material.

## Phase 6 — Update documentation and migration notes

### Task 6.1: Hook feature docs
- **What:** Update hook docs with v1 envelope examples, metadata field table, availability/null behavior, `InvocationMode` values, affected-path semantics, payload refs, overflow/retention behavior, legacy summary behavior, and privacy boundaries.
- **References:** `docs/features/tool-call-hooks.md`, PRD-0047 Documentation acceptance criteria, ADR-0028 Documentation consequence.
- **Acceptance criteria:** Before/after examples show `schema`, `schema_version`, `context`, `affected_paths`, `payload`, and `payload_ref`; legacy field migration is explicit; docs state that `payload_ref` causes top-level `request`/`result` to become bounded summaries/overflow markers, not full large bytes.
- **Guardrails:** Examples must not include real credentials, account IDs, bearer tokens, auth codes, or raw secret-like values.
- **Verification:** Manual doc review against PRD-0047 checklist.

### Task 6.2: README summary and grep checks
- **What:** Check README for hook payload contract references and update only if it describes stdin shape, invocation metadata, or 1 MiB large-payload behavior.
- **References:** `README.md`, `docs/features/tool-call-hooks.md`.
- **Acceptance criteria:** User-visible hook summary does not contradict feature docs.
- **Guardrails:** Keep README concise; do not duplicate full feature docs.
- **Verification:** Run `rg 'hook|HOOK_MAX_STDIN_BYTES|1 MiB|payload_ref|schema_version|invocation_mode|affected_paths|omitted_too_large' README.md docs/features/tool-call-hooks.md docs/prd/0047-hook-context-metadata-and-payload-capture.md docs/adr/0028-versioned-hook-context-envelope-and-payload-capture.md` and confirm docs agree.

## Phase 7 — Focused tests and verification

### Task 7.1: Hook envelope tests
- **What:** Add tests for before/after envelope serialization, schema compatibility, metadata presence/absence, redaction, legacy fields, and legacy summary overflow behavior.
- **References:** `src/hooks.rs` test module, `src/agent/tool_lifecycle.rs` tests.
- **Acceptance criteria:** Tests cover `schema_version`, context fields, no-session null/absence, provider/model/agent availability, redacted default, no secret leakage, and no full large bytes in legacy `request`/`result` when `payload_ref` or omission status is used.
- **Guardrails:** Test fixtures must use synthetic secret strings only and assert absence from serialized payloads.
- **Verification:** `cargo test hooks::tests` and related focused module tests.

### Task 7.2: Invocation mode tests
- **What:** Add focused tests for explicit `InvocationMode` propagation from caller to hook envelope.
- **References:** `src/cli/print.rs`, `src/cli/interactive.rs`, `src/tui/mod.rs`, `src/subagents/mod.rs`, `src/agent_runner.rs`, `src/agent.rs`, `src/hooks.rs`.
- **Acceptance criteria:** `--print` serializes `print`; classic interactive shell serializes `shell`; Mission Control serializes `mission_control`; subagent child runs serialize `subagent` regardless of parent mode.
- **Guardrails:** Do not rely on terminal detection, env vars, prompt text, or provider output to determine mode.
- **Verification:** Focused constructor/unit tests for `ProviderRunOptions`/`AgentRunRequest` paths and hook serialization.

### Task 7.3: Affected path tests
- **What:** Add unit tests for allowlisted path extraction and path safety.
- **References:** `src/hooks.rs`, `src/tools/mod.rs`, `src/tools/args.rs`, `src/tools/fs.rs`.
- **Acceptance criteria:** Read/write/edit/ffgrep cases produce expected object arrays and `kind` values; bash command text is not parsed; unsafe paths, traversal, symlink/root escapes, duplicates, and over-limit arrays are omitted or bounded without broadening access.
- **Guardrails:** Do not weaken filesystem guard tests.
- **Verification:** Focused tests plus existing tool safety tests.

### Task 7.4: Large payload and provider/session isolation tests
- **What:** Replace current oversized-stdin expectation with ADR-0028 behavior and add isolation assertions.
- **References:** `src/hooks.rs` oversized tests, `src/agent/tool_lifecycle.rs`, `src/subagents/mod.rs` tests, `src/agent/session_persistence.rs` if replay filtering lives there.
- **Acceptance criteria:** Oversized full payload spawns hook with context plus `payload_ref` or omitted status; provider requests, provider continuation inputs, provider replay/cache material, session provider-visible replay, lifecycle records, and parent subagent summaries omit hook-only envelope, payload refs, spill paths, raw spill bytes, and hook diagnostics. Normal provider-visible tool results remain present and semantically unchanged.
- **Guardrails:** Keep hook failure policies unchanged after overflow handling. Do not make isolation tests assert absence of legitimate tool result data that providers are supposed to receive.
- **Verification:** Focused filters covering hook large payload, session replay/provider isolation, and subagent parent/child isolation.

### Task 7.5: Full repo verification before closing Issue #19
- **What:** Run standard project checks after implementation.
- **References:** `Cargo.toml`, `tests/foundation.rs`, README command list.
- **Acceptance criteria:** Formatting, compile, unit/integration tests, and clippy pass.
- **Guardrails:** Do not close Issue #19 until PRD-0047 criteria and ADR-0028 verification are satisfied on `main`; no branch/PR artifact required.
- **Verification:**
  - `cargo fmt --check`
  - `cargo check`
  - `cargo test`
  - `cargo clippy -- -D warnings`
  - Manual isolated hook run with full payload overflow and local payload_ref inspection.

## Self-review

- Plan references PRD-0047 and ADR-0028 acceptance/decision points.
- Plan stays implementation-only; no production code changes included here.
- Each task includes what, references, acceptance criteria, guardrails, and verification.
- Review hazard fixed: `payload_ref` requires top-level legacy `request`/`result` summaries or overflow markers, never full large bytes.
- Review hazard fixed: provider/session isolation tests target only hook-only envelope/ref/spill/diagnostic data while preserving normal provider-visible tool results.
- Review hazard fixed: explicit `InvocationMode` is threaded through `ProviderRunOptions`, `AgentRunRequest`, and hook carrier with caller values `print`, `shell`, `mission_control`, and `subagent`.
- Required specifics added: `affected_paths.kind` values, spill permissions/lifetime, symlink/root tests, and grep/doc checks.
- Risk controls cover redaction, provider isolation, subagent isolation, path safety, payload file cleanup, and backward-compatible hook consumption.
