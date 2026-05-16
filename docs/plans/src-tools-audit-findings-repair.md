# src/tools Audit Findings Repair Plan

## Objective
Repair the three approved `src/tools` audit findings while preserving public API compatibility:

1. Bound the Rust `ffgrep` fallback with elapsed/file/byte limits and report truncation/timeout metadata.
2. Reduce `src/tools/mod.rs` responsibility by splitting internal modules without changing public exports.
3. Align provider tool schemas with runtime argument validation, including an explicit `bash`/`cmd` alias decision.

Out of scope: changing bash outside-cwd allowance/containment behavior. Existing bash cwd preflight behavior must remain as-is. Implementation must not add new bash cwd containment or rejection logic, must not tighten bash path/cwd policy, and must not reject outside-cwd bash execution that is currently allowed. Bash edits are limited to argument validation and provider schema alignment only.

## Context Observed
- `src/AGENTS.md` says `src/tools/mod.rs` owns read/bash/edit/write/ffgrep/subagent dispatch safety; it also warns not to widen cwd/root access without safety coverage.
- `src/tools/mod.rs` currently contains public tool capability definitions, provider schema generation, runtime dispatch, path resolution, fs mutation logic, bash process handling, ffgrep engines, process helpers, tokenization helpers, and unit tests.
- `ToolRuntime`, `ToolResult`, `mvp_tool_definitions_json`, and `ToolCapability` are public symbols used outside `src/tools/mod.rs` by `src/subagents/mod.rs`, `src/agent_runner.rs`, and TUI tests.
- Existing tests already cover rg bounding; Rust fallback tests cover context, limit stopping, binary skip, and basic dispatch but not elapsed/file/byte bounds or metadata.

## Public API Compatibility
- Preserve module path and names for:
  - `magi_code::tools::ToolRuntime`
  - `magi_code::tools::ToolResult`
  - `magi_code::tools::mvp_tool_definitions_json`
  - `magi_code::tools::ToolCapability`
- Keep `ToolRuntime::new`, `with_parallel_subagents`, `clone_for_cwd_with_subagent_depth`, `dispatch`, and crate-visible `dispatch_with_context` signatures stable.
- Internal files may change; external callers should not need import changes.
- Keep `shell` as a dispatch alias for `bash`; do not add `shell` as a provider/tool schema name.
- `cmd` policy decision:
  - canonical provider/tool name remains `bash`
  - canonical bash argument remains `command`
  - bash argument alias `cmd` remains accepted for backward compatibility
  - provider schema advertises `command` as canonical and includes `cmd` as a deprecated compatibility alias if JSON Schema/provider constraints allow it cleanly; otherwise schema tests must explicitly document that only `command` is advertised while runtime accepts `cmd` for legacy compatibility
  - if both `command` and `cmd` are supplied, `command` takes precedence and `cmd` is ignored after validation compatibility handling

## Task 1 — Add regression tests for Rust `ffgrep` fallback bounds

### What
Add failing tests that prove the current Rust fallback lacks hard scan bounds and complete metadata.

### References
- `src/tools/mod.rs` existing tests near `ffgrep_fallback_*`
- Future internal test location if refactor happens first: `src/tools/tests.rs` or `src/tools/ffgrep.rs` unit tests

### Acceptance Criteria
- Tests cover fallback metadata fields:
  - `engine == "rust"`
  - `matches_returned`
  - `truncated`
  - `timed_out`
  - at least one bound counter such as `files_scanned` and `bytes_scanned`
- Tests cover at least three bound/truncation conditions using intentionally tiny test-only limits:
  - match limit stops result collection and metadata includes `truncated: true`
  - file count bound stops traversal and metadata includes `truncated: true`
  - byte bound stops reading/traversal and metadata includes `truncated: true`
- If elapsed timeout is made injectable/testable, add a deterministic test for `timed_out: true`; otherwise verify timeout through a helper with zero/tiny elapsed budget without sleeping.

### Guardrails
- Do not rely on wall-clock sleeps longer than a few milliseconds.
- Do not require `rg` absence for tests; call the fallback helper directly or inject the engine.
- Do not change or assert new bash cwd containment behavior in these tests.

### Verification
- `cargo test tools::tests::ffgrep_fallback` or the exact renamed module filter after refactor.
- Expected initial result before implementation: new tests fail because metadata/bounds are missing.

## Task 2 — Implement bounded Rust `ffgrep` fallback

### What
Introduce internal fallback limits and scan accounting, then update `ffgrep_fallback` to stop cleanly on match limit, file limit, byte limit, or elapsed limit.

### References
- `src/tools/mod.rs` functions `ffgrep`, `ffgrep_fallback`, `push_ffgrep_match`
- Potential new file: `src/tools/ffgrep.rs`

### Acceptance Criteria
- Rust fallback has explicit constants or a small internal struct for defaults, for example:
  - max elapsed duration
  - max files scanned
  - max bytes read/scanned
- Test-only helper can run with small limits without changing production defaults.
- Returned metadata includes at minimum:
  - `engine: "rust"`
  - `matches_returned`
  - `truncated`
  - `timed_out`
  - `files_scanned`
  - `bytes_scanned`
- `success` remains true for intentional truncation by file/byte/match limits, and false for timeout if consistent with rg timeout behavior.
- Binary/unreadable-file behavior remains compatible with existing tests.

### Guardrails
- Keep ffgrep traversal under resolved cwd path; no bash/cwd policy changes.
- Avoid loading full files into memory; keep line streaming with bounded accounting.
- Preserve existing context-line output format: `relative/path:line:content`.
- Do not add dependencies unless there is a concrete need; current std + `walkdir` + `regex` should be enough.

### Verification
- Targeted: `cargo test tools::tests::ffgrep_fallback`
- Broader: `cargo test tools`

## Task 3 — Split `src/tools/mod.rs` into internal modules with a public façade

### What
Move cohesive sections into private submodules while keeping `src/tools/mod.rs` as the stable public façade and re-export point.

### References
- Current source: `src/tools/mod.rs`
- New internal files, suggested bounded split:
  - `src/tools/capability.rs` — `ToolCapability`, capability list, descriptions, provider schema assembly
  - `src/tools/args.rs` or `src/tools/validation.rs` — serde arg structs plus centralized validation
  - `src/tools/runtime.rs` — `ToolRuntime`, dispatch, path resolution, read/write/edit orchestration
  - `src/tools/bash.rs` — bash argument execution/preflight helpers if practical without churn
  - `src/tools/ffgrep.rs` — rg and Rust fallback search implementation
  - `src/tools/process.rs` — `terminate_child_tree`, `read_bounded_pipe`
  - `src/tools/tests.rs` — moved unit tests, or keep colocated module tests where lower risk

### Acceptance Criteria
- `src/tools/mod.rs` contains module declarations, public re-exports, `mvp_tool_definitions_json`, and minimal façade code only.
- External imports found by grep still compile without change.
- No public API symbols are renamed or removed.
- Module split is mechanical except for Tasks 2 and 4.

### Guardrails
- Do not combine this with unrelated rewrites or style churn.
- Keep private helpers private unless a test requires `pub(crate)`.
- If extraction gets risky, split only capability/schema, ffgrep, process helpers, and tests first; leave runtime/path/fs together.
- Do not touch provider, TUI, or subagent behavior except import paths forced by compiler errors.

### Verification
- `cargo fmt --check`
- `cargo test tools`
- `cargo test foundation`

## Task 4 — Centralize runtime argument validation and align provider schemas

### What
Replace scattered serde-only acceptance with explicit validation methods/types used by dispatch, and update provider schema tests so schema and runtime agree.

### References
- `src/tools/mod.rs`/future `src/tools/capability.rs`: `ToolCapability::parameters_json`, `provider_definition_json`, `mvp_tool_definitions_json`
- `src/tools/mod.rs`/future `src/tools/args.rs`: `ReadArgs`, `BashArgs`, `WriteArgs`, `EditArgs`, `FfgrepArgs`
- Existing tests: `mvp_tool_specs_define_provider_order_and_bash_alias`, bash tests, ffgrep tests

### Acceptance Criteria
- Each tool argument type has one central validation/conversion path used by dispatch.
- Runtime rejects values the schema rejects, including key numeric bounds:
  - read `offset >= 1`, `limit >= 1`
  - bash `timeout` in `1..=300`, non-empty command text
  - ffgrep `limit >= 1`, `context >= 0`
  - parallel subagents `tasks` max 10 and `concurrency` in `1..=4` if not already enforced downstream
- `cmd` alias/schema policy is encoded in tests:
  - canonical provider/tool name remains exactly `bash`
  - no provider/tool schema entry named `shell` or `cmd` is added
  - dispatch alias `shell` still maps to `bash`
  - bash argument `command` succeeds when non-empty
  - bash argument `cmd` succeeds as a compatibility alias for `command`
  - empty `command`/empty effective command is rejected before execution
  - invalid bash `timeout` outside `1..=300` is rejected before execution
  - provider schema decision is asserted exactly: either `cmd` appears as a deprecated compatibility property alongside canonical `command`, or a test explicitly asserts `cmd` is not advertised while runtime still accepts it; choose one and keep it stable for implementation.
- Tests assert representative schema/runtime agreement rather than only counting six tools.

### Guardrails
- Do not use `as any`, suppressions, or broad `allow` attributes.
- Do not remove `cmd` acceptance unless Amanda explicitly approves a breaking compatibility change.
- Do not add bash cwd containment, outside-cwd rejection, or tighter path/cwd policy while touching bash validation/schema code.
- Avoid overengineering a full JSON Schema validator; direct tests of generated schema fields plus runtime validation are enough.
- Preserve existing successful valid calls, including currently allowed outside-cwd bash behavior.

### Verification
- Targeted tests for invalid args, for example filters matching `tool_schema` / `argument_validation` / `bash_cmd_alias`.
- Required bash/schema runtime cases: `command`, `cmd`, empty effective command, invalid timeout, and `shell` dispatch alias.
- `cargo test tools`

## Task 5 — Update integration/foundation coverage only if public behavior changed

### What
Add or update integration tests only if the implementation changes externally observable public contracts not already covered by unit tests.

### References
- `tests/foundation.rs`
- `src/lib.rs` if public exports are checked there

### Acceptance Criteria
- If public exports remain compile-verified through existing call sites, no integration test churn is required.
- If a new public re-export is introduced, at least one external import/use exists outside its defining file.
- Foundation tests remain green.

### Guardrails
- Do not broaden integration tests for internal module structure.
- Do not edit README/PRD/ADR for this task; no documentation artifact is requested.

### Verification
- `cargo test foundation`

## Task 6 — Final verification and risk pass

### What
Run formatting, targeted tests, and broader Rust checks appropriate to the touched scope.

### References
- `Cargo.toml`
- `src/tools/**`
- `tests/foundation.rs`

### Acceptance Criteria
- Formatting is clean.
- Tools unit tests pass.
- Foundation integration tests pass.
- Clippy passes or any blocker is reported with exact output and next action.

### Guardrails
- Do not claim verification without command output.
- Do not commit, branch, stash, or run destructive commands.
- Use `trash` instead of `rm` if deleting newly created files becomes necessary.

### Verification Commands
Minimum for implementation:
```bash
cargo fmt --check
cargo test tools
cargo test foundation
```
If time/budget allows:
```bash
cargo clippy -- -D warnings
```

## Risks / Unknowns
- **Observed:** `src/tools/mod.rs` has dense private helper coupling; extraction could create import churn. Mitigation: split in small mechanical commits/edits and run `cargo test tools` between stages during implementation.
- **Inferred:** JSON schema features such as `anyOf`/`oneOf` for the `cmd` alias may or may not be accepted by all configured providers. Mitigation: prefer the simplest schema shape already used in the repo unless provider constraints are known.
- **Unknown:** Exact production fallback limits should balance responsiveness against large-repo utility. Start conservative and make constants easy to adjust.
