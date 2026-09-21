# Plan: Normalize Tool Absolute-Path Settings

## Objective

Implement per-tool `absolute_paths` settings for `read`, `edit`, `write`, `ffgrep`, `bash`, and `parallel_subagents`, all defaulting to `true`, with explicit `false` preserving cwd-bounded behavior. Scope is based on PRD-0029 and ADR-0020.

## Assumptions

- `tools.read.absolute_paths` already defaults to `true`; the implementation should preserve compatibility while generalizing the pattern.
- For `absolute_paths: false`, absolute paths that canonicalize or normalize inside the active cwd may remain valid where the tool can prove containment; paths outside cwd, traversal escapes, or unprovable shell path tokens must be rejected.
- `bash` remains a conservative preflight only, not an OS sandbox. The change gates absolute-path rejection, not shell execution itself.
- Child subagent runtimes should inherit the effective parent `ToolRuntime` settings via `clone_for_cwd_with_subagent_depth`.

## Task 1: Extend typed tool settings and runtime state

### What

Add nested settings structs for `edit`, `write`, `ffgrep`, `bash`, and `parallel_subagents`, each with `absolute_paths: bool` defaulting to `true`. Keep `read` compatibility and thread all effective booleans into `ToolRuntime`, `Debug`, construction, and child-runtime cloning.

### References

- `src/tools/mod.rs`
- `src/config/mod.rs` if settings serialization/deserialization helpers or tests live there
- `docs/prd/0029-normalize-tool-absolute-path-settings.md`
- `docs/adr/0020-per-tool-absolute-path-settings-default-to-allowed.md`

### Acceptance Criteria

- `ToolSettings::default()` has all six tool settings with `absolute_paths == true`.
- JSON with omitted `tools`, omitted tool objects, or omitted fields deserializes to `true` for every tool.
- JSON with explicit `false` is preserved for every tool.
- `ToolRuntime::new_with_settings` stores all effective settings.
- `clone_for_cwd_with_subagent_depth` preserves all effective settings and still disables nested runner until reattached.

### Guardrails

- Do not add a global absolute-path setting in place of per-tool settings.
- Do not change existing provider tool argument schemas unless a failing test proves it is required.
- Do not expose new public crate exports unless an external call site or integration test requires them.

### Verification

- Add focused unit tests in `src/tools/mod.rs` for defaults, omitted objects/fields, explicit false values, and clone inheritance.
- Run targeted tests: `cargo test tools::tests::tool_settings` or the exact new test names.

## Task 2: Centralize path resolution policy for read/edit/write/ffgrep

### What

Refactor filesystem helpers so each path-capable tool can choose its own `allow_absolute_paths` boolean while preserving existing containment checks, symlink safeguards, mutation locks, size limits, and exact edit semantics.

Recommended shape:

- Replace read-specific `resolve_existing_for_read` logic with a helper such as `resolve_existing_with_policy(path, allow_absolute_paths, setting_name)`.
- Update `resolve_existing` or add an ffgrep-specific helper so `ffgrep` can allow absolute roots by default and enforce cwd-bounded behavior when false.
- Update `resolve_for_write` to allow default absolute write targets outside cwd only after preserving final-symlink rejection, nearest-existing-parent canonical checks, and post-create parent recheck.
- Update `edit` to resolve existing targets with `edit.absolute_paths`, preserving final symlink rejection before modification.

### References

- `src/tools/fs.rs`
- `src/tools/grep.rs`
- `src/tools/mod.rs`
- `src/tools/AGENTS.md`

### Acceptance Criteria

- `read` behavior remains unchanged: default absolute reads work; `false` rejects outside-cwd absolute reads.
- `edit` default accepts absolute existing files outside cwd and preserves exact replacement, target-size, text-size, final-symlink rejection, and mutation locking.
- `write` default accepts absolute targets outside cwd and preserves content-size, parent creation, final-symlink rejection, nearest-existing-parent symlink/escape checks, post-create parent recheck, atomic write, and mutation locking.
- `ffgrep` default accepts absolute files/directories outside cwd for both `rg` and fallback paths; `false` rejects outside-cwd roots.
- Relative paths for all tools still resolve from runtime cwd and cannot escape via `..` or symlink canonicalization.
- Rejection messages name the relevant setting where practical, e.g. `tools.write.absolute_paths`.

### Guardrails

- Do not weaken symlink checks for mutation tools.
- Do not bypass `atomic_write` for writes or edits.
- Do not increase file-size, output, match-count, or fallback traversal limits.
- Do not make the `skill` tool accept arbitrary absolute paths.

### Verification

- Add/update `src/tools/mod.rs` module tests for:
  - default absolute `edit`, `write`, and `ffgrep` success against a temp directory outside runtime cwd;
  - explicit false rejection for outside-cwd absolute paths;
  - explicit false still permitting relative in-cwd operations;
  - existing symlink rejection for `edit` and `write` still holds.
- Run targeted tests first: `cargo test tools::tests::absolute` or exact new test names.

## Task 3: Gate bash absolute-token preflight by setting

### What

Add `bash_absolute_paths` policy to `preflight_bash_cwd_scope`. With default `true`, permit absolute path tokens that the existing token classifier identifies, while continuing to reject shell expansion characters, unsafe `cd`, and parent-directory components. With `false`, retain cwd-bounded behavior by rejecting outside-cwd absolute tokens and unprovable absolute tokens; allow only tokens provably inside cwd if the implementation chooses to mirror read/write containment.

### References

- `src/tools/bash.rs`
- `src/tools/mod.rs`
- `src/tools/args.rs`
- README bash safety notes

### Acceptance Criteria

- Default `ToolRuntime` no longer rejects a command solely because it contains an absolute path token.
- `tools.bash.absolute_paths: false` rejects outside-cwd absolute or drive-qualified path tokens.
- Shell expansion characters (`$`, `~`, backticks, braces), unsafe `cd`, and parent-directory components remain rejected regardless of setting.
- Timeout, process-tree termination, bounded stdout/stderr, and non-interactive shell invocation behavior are unchanged.

### Guardrails

- Do not present bash as a sandbox.
- Do not add complex shell parsing beyond the current conservative preflight unless required by tests.
- Do not relax denied shell expansion or parent-directory checks as part of this change.

### Verification

- Add/update `src/tools/bash.rs` or `src/tools/mod.rs` tests for default absolute-token acceptance, explicit-false rejection, and unchanged expansion/parent-directory rejection.
- Run targeted tests: `cargo test tools::bash::tests` plus any new runtime dispatch tests.

## Task 4: Apply `parallel_subagents.absolute_paths` to child cwd resolution

### What

Thread the parent runtime's `parallel_subagents.absolute_paths` setting into subagent cwd preparation. Update `resolve_child_cwd` to accept a policy boolean and allow absolute child cwd values by default, while explicit false rejects or contains outside-parent absolute cwd values. Preserve concurrency, task count, identity, sessions, activity, depth, and nested-runner behavior.

### References

- `src/subagents/mod.rs`
- `src/tools/mod.rs`
- `src/tools/args.rs`
- `src/tools/capability.rs` if descriptions mention cwd policy

### Acceptance Criteria

- Default `parallel_subagents` accepts an absolute task `cwd` outside the parent cwd when it exists and is a directory.
- `tools.parallel_subagents.absolute_paths: false` rejects outside-parent absolute task `cwd` values.
- Relative child cwd values remain resolved from parent cwd and cannot escape via traversal or symlinks.
- Child `ToolRuntime` instances inherit all effective absolute-path settings from the parent.
- Existing task count, concurrency, nesting, profile identity, and result ordering tests still pass.

### Guardrails

- Do not increase max task count, max concurrency, or nesting limits.
- Do not allow child cwd values that fail canonicalization or are not directories.
- Do not let subagent identities become executable behavior; they remain prompt-only labels/profiles.

### Verification

- Update `src/subagents/mod.rs` tests around `resolve_child_cwd` for default absolute outside acceptance, explicit-false rejection, and relative escape rejection.
- Add or adjust a dispatch-level test proving the setting reaches `run_parallel_subagents`.
- Run targeted tests: `cargo test subagents::tests::resolve_child_cwd` and exact dispatch-level test names.

## Task 5: Update user-visible documentation and tool descriptions

### What

Update README settings examples and tool safety text to show the full normalized settings matrix, default `true`, false opt-out behavior, and bash non-sandbox caveat. Update provider-visible tool descriptions only where wording currently says a tool is strictly under cwd and is now settings-dependent.

### References

- `README.md`
- `src/tools/capability.rs`
- `config/` example settings files, if present
- `docs/prd/0029-normalize-tool-absolute-path-settings.md`
- `docs/adr/0020-per-tool-absolute-path-settings-default-to-allowed.md`

### Acceptance Criteria

- README example includes `read`, `edit`, `write`, `ffgrep`, `bash`, and `parallel_subagents` `absolute_paths` entries, or a clear full matrix near the minimal example.
- README notes state all six default to `true` and can be set to `false` per tool.
- README no longer says mutation tools and `ffgrep` remain unconditionally cwd-scoped.
- Bash remains documented as host-shell execution with preflight guardrails, not an OS sandbox.
- Tool descriptions shown to providers/users do not contradict the new settings-dependent behavior.

### Guardrails

- Do not document `mc` as an in-repo binary; use `magi-code`.
- Do not add credentials, tokens, account IDs, or secret-looking examples.
- Do not mark PRD-0029 completed unless implementation and verification have shipped.

### Verification

- Inspect README diff manually for accurate defaults and opt-out wording.
- If descriptions are changed, run relevant snapshot/string tests if any exist; otherwise rely on `cargo test` and manual inspection.

## Task 6: Run focused and broad verification

### What

Run targeted tests for each changed module, then project-level checks appropriate to a user-visible settings and tool-safety change.

### References

- `src/tools/mod.rs`
- `src/tools/fs.rs`
- `src/tools/bash.rs`
- `src/tools/grep.rs`
- `src/subagents/mod.rs`
- `README.md`
- `tests/foundation.rs` if integration coverage is added

### Acceptance Criteria

- All new focused tests pass.
- Existing tests covering read, edit, write, ffgrep, bash, and subagents still pass.
- Formatting and compilation pass.
- Any platform-specific bash tests are cfg-gated or written against preflight helpers rather than requiring non-portable shell behavior.

### Guardrails

- Keep tests credential-free and network-free.
- Prefer module tests for internal safety boundaries; use `tests/foundation.rs` only for user-visible integration behavior.
- Do not use destructive shell commands in tests.

### Verification Commands

Run in this order when implementing:

1. `cargo test tools::tests::tool_settings`
2. `cargo test tools::tests::absolute`
3. `cargo test tools::bash::tests`
4. `cargo test subagents::tests::resolve_child_cwd`
5. `cargo test`
6. `cargo fmt --check`
7. `cargo check`

Adjust exact targeted test filters to match final test names; do not claim them unless the command output confirms success.

## Risks and Mitigations

- **Expanded default reach:** Mutation/search/bash/subagent cwd operations can target absolute paths by default. Mitigate with precise per-tool tests, README warnings, and preserved `false` opt-outs.
- **Symlink or parent escape regression:** Write/edit changes are safety-sensitive. Mitigate by centralizing policy separately from symlink and parent containment checks and adding regression tests.
- **Bash parsing ambiguity:** Shell parsing is intentionally conservative. Mitigate by only gating the existing absolute-token classification and continuing to reject expansion/parent traversal.
- **Subagent inheritance drift:** Child runtimes may accidentally lose settings. Mitigate with clone-inheritance and dispatch-level subagent tests.

## Open Questions / Unknowns

- **Observed:** PRD-0029 lists open questions about exact `bash` token handling and subagent false behavior.
- **Inferred recommendation:** Implement cwd-bounded false semantics consistently with `read`: allow only what can be proven inside cwd/parent cwd; reject outside or unprovable absolute paths.
- **Unknown:** Whether config example files outside README exist that need updates; inspect `config/` during implementation.
