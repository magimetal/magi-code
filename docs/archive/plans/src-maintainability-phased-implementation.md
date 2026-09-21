# src Maintainability Phased Implementation Plan

## Objective

Address approved maintainability audit findings in `src/` through small, verifiable phases. Keep work inside established architecture: no PRD/ADR, no user-facing feature expansion, no broad rewrites.

## Evidence Used

- `src/AGENTS.md`: runtime remains blocking/synchronous; use typed structs at internal seams; do not widen cwd/root/session paths or subagent safety without focused tests.
- `src/subagents/profiles.rs`: profile discovery uses `fs::metadata(path)?` and `fs::read_to_string(path)?`; `metadata` follows symlinks, so symlinked `.md` profile paths can be treated as regular files before read.
- `src/subagents/profiles.rs` tests cover valid profiles, invalid ids, oversized files, prompt-body omission, but no symlink rejection regression.
- `src/sessions/mod.rs`: `SessionEvent.event_type` is `String`; callers compare literals such as `SESSION_TITLE_EVENT` and `"user_input"`.
- `src/tools/AGENTS.md`, `src/tools/mod.rs`, `src/tool_display.rs`: provider-visible schemas, runtime metadata, display metadata, and tests are spread across modules; schema/metadata drift is high impact.
- `src/model_catalog.rs`, `src/config/`, `src/login.rs`: auth/model flows share provider/model validation and credential-state helpers, but responsibilities are duplicated across settings, auth, and catalog paths.
- `src/tui/AGENTS.md`, `src/tui/state.rs`: `MissionControlState` owns transcript, activity tree, prompt, modal, toast, picker, provider, session, and reducer behavior; extraction already began with `state/*` modules but controller/state surface remains large.

## Global Guardrails

- Redact secrets in diagnostics, test fixtures, and docs.
- Keep edits inside `src/` and tests unless a phase explicitly updates README for user-visible behavior; current plan expects no README change.
- Do not change provider-visible tool names, JSON schemas, metadata keys, session JSONL compatibility, or TUI persisted behavior without tests and explicit acceptance criteria.
- Do not add async runtime, new dependencies, unsafe code, or public exports unless phase evidence proves need.
- Bug-fix phases follow test-first order: add failing regression test, confirm expected failure, implement, rerun targeted test, then run broader checks.
- Verification commands are for implementation mode, not plan creation.

## Phase 1 — Harden subagent profile symlink rejection

### What

Reject symlinked subagent profile markdown files before reading profile content. Use non-following file metadata so profile discovery cannot load prompt bodies through symlinks. Add focused Unix regression coverage for direct loader and discovery diagnostics.

### References

- `src/subagents/profiles.rs`
- Existing tests in `src/subagents/profiles.rs` under `#[cfg(test)] mod tests`
- Related validation call site: `src/tools/args.rs` validates optional subagent identity ids before dispatch

### Implementation Steps

1. Add Unix-only regression test in `src/subagents/profiles.rs` using `std::os::unix::fs::symlink`:
   - Create valid target markdown profile.
   - Create `linked.md` symlink to target.
   - Assert `load_subagent_profile(&linked)` returns error containing `symlink` or `regular file`.
2. Add discovery regression test:
   - Place symlinked `.md` entry in temp profile directory.
   - Assert `discover_subagent_profiles` has no loaded profile for symlinked id.
   - Assert diagnostics include symlink-specific rejection and do not include target prompt body.
3. Confirm tests fail for expected reason before fix: symlink currently loads as regular file because `fs::metadata` follows final symlink.
4. Replace `fs::metadata(path)?` in `load_subagent_profile` with `fs::symlink_metadata(path)?`.
5. Preserve existing size, regular-file, invalid-id, frontmatter, and prompt-body behavior.
6. Re-read modified file and remove any unused imports or helpers.

### Acceptance Criteria

- Symlinked `.md` profile path is rejected before `fs::read_to_string` can read target body.
- Discovery reports symlink rejection as a diagnostic and does not register symlinked profile id.
- Existing direct regular markdown profile loading still succeeds.
- Diagnostic does not leak linked target prompt body or secret-like content.
- No changes to profile prompt rendering, identity id validation, subagent tool schema, or prompt template behavior.

### Guardrails

- Must not follow final symlink for profile files.
- Must not reject normal regular files.
- Must not change allowed identity id character set.
- Must not widen profile discovery beyond direct `.md` entries.
- Must not touch subagent execution or parallel-subagents bounds.

### Verification

```bash
cargo test subagents::profiles::tests:: -- --nocapture
cargo test parallel_subagents_accepts_optional_identity_and_rejects_invalid_identity
cargo test
cargo fmt --check
cargo clippy -- -D warnings
```

## Phase 2 — Introduce typed session event kinds without breaking JSONL

### What

Replace stringly typed internal session event handling with a typed event-kind layer while preserving serialized `event_type` strings for existing JSONL files.

### References

- `src/sessions/mod.rs`
- `src/agent.rs`
- `src/agent_runner.rs`
- `src/cli/`
- `src/tui/state.rs` only where session events affect display state

### Acceptance Criteria

- New `SessionEventKind` or equivalent centralizes known event names.
- JSONL remains compatible: persisted field name remains `event_type`, existing files deserialize.
- Callers stop hardcoding known event strings where typed kind exists.
- Unknown legacy event types still read without panic.
- Session title, user-input counting, resume/replay, redaction, bounded reads still behave as before.

### Guardrails

- Do not rename JSONL fields.
- Do not serialize TUI display state into sessions.
- Do not make best-effort telemetry failures abort provider/tool runs.
- Do not remove unknown-event tolerance.

### Verification

```bash
cargo test sessions::tests::
cargo test foundation
cargo test
cargo fmt --check
cargo clippy -- -D warnings
```

## Phase 3 — Centralize tool contract metadata

### What

Create one source of truth for provider-visible tool schema facts and runtime/display metadata expectations. Reduce drift between `src/tools/capability.rs`, `src/tools/args.rs`, `src/tools/mod.rs`, and `src/tool_display.rs`.

### References

- `src/tools/AGENTS.md`
- `src/tools/capability.rs`
- `src/tools/args.rs`
- `src/tools/mod.rs`
- `src/tool_display.rs`
- `src/output.rs`

### Acceptance Criteria

- Tool names, schema bounds, aliases, metadata keys, and display labels have focused tests proving alignment.
- Existing provider schema order remains stable unless intentionally changed by test update.
- Runtime metadata keys used by `tool_display.rs` are documented in code through typed constants/helpers, not repeated ad hoc strings.
- Redaction-sensitive metadata keys remain filtered from user-visible display.

### Guardrails

- Do not add, rename, or remove provider-visible tools.
- Do not expose `shell` alias in provider schema.
- Do not widen cwd/root, symlink, timeout, output, grep, skill, or subagent safety limits.
- Do not leak raw command payloads, secrets, auth headers, account ids, or token-like values through metadata.

### Verification

```bash
cargo test tools::tests::mvp_tool_specs_define_provider_order_and_bash_alias
cargo test tools::tests::runtime_argument_validation_rejects_unknown_fields
cargo test tool_display::tests::
cargo test
cargo fmt --check
cargo clippy -- -D warnings
```

## Phase 4 — Unify auth/settings/model helper seams

### What

Extract narrow helper(s) for provider/model parsing, provider readiness, settings reads/writes, and credential selection where duplication exists across auth, settings, login, and model catalog flows.

### References

- `src/config/mod.rs`
- `src/login.rs`
- `src/model_catalog.rs`
- `src/cli/`
- `src/providers/`

### Acceptance Criteria

- Provider/model id parsing is tested once and reused by switch/model selection paths.
- OpenAI/Codex credential routing remains provider-keyed and does not accept `OPENAI_API_KEY`, `MC_API_KEY`, or `--api-key` for Codex.
- Custom provider behavior and model catalog cache behavior remain unchanged.
- Error messages remain user-useful and redact credentials.

### Guardrails

- Do not move secrets into logs, docs, snapshots, or fixtures.
- Do not change auth file format unless explicitly required and covered by migration tests.
- Do not change provider readiness semantics or default model selection silently.
- Do not add network-required default tests.

### Verification

```bash
cargo test model_catalog::tests::
cargo test config::tests::
cargo test login::tests::
cargo test foundation
cargo test
cargo fmt --check
cargo clippy -- -D warnings
```

## Phase 5 — Continue TUI event/modal/state extraction

### What

Split `MissionControlState` responsibilities into smaller reducer/controller modules while preserving display-only semantics and critical event delivery contracts.

### References

- `src/tui/AGENTS.md`
- `src/tui/state.rs`
- `src/tui/state/activity_state.rs`
- `src/tui/state/modal.rs`
- `src/tui/state/primary_agent_state.rs`
- `src/tui/state/prompt_state.rs`
- `src/tui/state/transcript_state.rs`
- `src/tui/input.rs`
- `src/tui/events.rs`
- `src/tui/render.rs`

### Acceptance Criteria

- Extracted modules own cohesive state behavior: transcript reducer, activity reducer, prompt state, modal state, and event application.
- `MissionControlState` public(crate) API remains sufficient for input/render code without broad field mutation growth.
- Critical output events remain non-lossy in reducer tests.
- Preview deltas may still drop, but final assistant/tool events reconcile readable state.
- No TUI focus/layout/render state is persisted to JSONL or provider messages.

### Guardrails

- Do not make TUI required for print mode, shell mode, sessions, tools, providers, or slash commands.
- Do not change status text or key behavior without targeted tests.
- Do not increase channel capacity, subagent limits, nesting, or event-drain loops for visual convenience.
- Do not leak hidden reasoning, raw SSE, auth headers, API keys, OAuth tokens, auth codes, account ids, or unsanitized controls.

### Verification

```bash
cargo test tui::state::tests::
cargo test tui::input::tests::
cargo test tui::mouse::tests::
cargo test tui::render
cargo test
cargo fmt --check
cargo clippy -- -D warnings
```

## Sequencing

1. Phase 1 first: small safety hardening, low API risk, focused tests.
2. Phase 2 next: typed session events before more session-facing refactors.
3. Phase 3 after Phase 2: tool contract centralization can use typed constants/patterns established in sessions.
4. Phase 4 after contract work: auth/model helper unification is broader and should not mix with safety fixes.
5. Phase 5 last: TUI extraction has largest surface area; delay until smaller seams are stable.

## Phase 1 Ready-to-Execute Checklist

- Mode needed next: `CODE_WRITING_EXECUTION`.
- Start file: `src/subagents/profiles.rs`.
- First edit: add Unix-only symlink regression tests before implementation.
- Expected initial targeted-test failure: symlinked profile loads successfully instead of producing rejection diagnostic.
- Minimal fix: use `fs::symlink_metadata` in `load_subagent_profile` and ensure error message is clear.
- Stop after Phase 1 verification; do not begin Phase 2 without next dispatch/approval.

## Assumptions

- Prior maintainability audit findings are accepted as scope input.
- No PRD/ADR is required because work refactors and hardens established behavior.
- Linux/macOS symlink tests can be `#[cfg(unix)]`; Windows-specific symlink privileges are not required for Phase 1.
- Existing broad `cargo test`, `cargo fmt --check`, and `cargo clippy -- -D warnings` remain default verification gates.

## Risks / Unknowns

- Phase 2 may reveal many string event call sites; keep first typed-event patch mechanical and compatibility-preserving.
- Phase 3 can drift into schema redesign; constrain to centralization and tests only.
- Phase 4 may touch credential-sensitive paths; require strict redaction and credential-free tests.
- Phase 5 can become broad refactor; split into smaller extraction PRs if compile/test feedback becomes noisy.
