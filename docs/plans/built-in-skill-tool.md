# Implementation Plan: Built-in Skill Tool

## Objective

Add a provider-visible built-in `skill` tool that loads either the full `SKILL.md` content for an already-discovered skill or a skill-local reference file, while preserving current skill discovery precedence and preventing arbitrary filesystem reads.

Primary requirement source: `docs/prd/0023-built-in-skill-tool.md`.

## Key Assumptions

- Tool name is exactly `skill`; argument names are exactly `name` and optional `reference`, matching PRD-0023 acceptance criteria.
- `SkillDiscovery.skills` is a `BTreeMap` and remains the authoritative deterministic registry and collision-resolution source; no discovery precedence or naming changes are needed.
- `Skill.path` points to the selected skill's `SKILL.md`; the selected skill directory is derived from `Skill.path.parent()` and must be validated as the path-safety boundary for both default and reference loads.
- Skill/reference output should use the existing 1 MiB read cap from `src/tools/args.rs::FILE_READ_MAX_BYTES` unless implementation finds a more appropriate existing shared cap; the cap must be enforced before reading a file into memory.
- No ADR is needed if implementation only threads existing `SkillDiscovery` into `ToolRuntime` and adds a bounded tool implementation. Create an ADR only if the implementation introduces a new skill registry architecture, new persistent cache, or materially changes capability exposure.

## Task 1 — Thread discovered skills into `ToolRuntime`

### What

Extend `ToolRuntime` so it can resolve skill names against the same `SkillDiscovery.skills` `BTreeMap` used to render the system prompt.

Suggested approach:

- Add an optional skills registry field to `ToolRuntime`, preferably an owned/`Arc<BTreeMap<_, _>>` clone of the discovered map rather than a borrowed lifetime on the runtime.
- Add a constructor/builder such as `with_skills(&SkillDiscovery)` or `new_with_settings_and_skills(...)`.
- Preserve current `ToolRuntime::new(...)`, `new_with_settings(...)`, and `clone_for_cwd_with_subagent_depth(...)` behavior for callers/tests that do not configure skills; in that state, the `skill` tool should exist but calls should fail as unknown skill names because the registry is empty.
- Ensure cloned runtimes and child subagent runtimes retain the same skill registry.
- Guard any `Debug` implementation/derive for `ToolRuntime` so it cannot dump skill paths, full skill records, or skill/reference content; either omit the field from debug output or print only count/safe labels.

### References

- `src/tools/mod.rs` — `ToolRuntime` fields, constructors, cloning, dispatch, `Debug` behavior.
- `src/skills/mod.rs` — `Skill`, `SkillDiscovery`, authoritative `BTreeMap` skills map and collision behavior.
- `src/agent_runner.rs` — runtime construction for CLI/TUI provider turns.
- `src/subagents/mod.rs` — child runtime cloning and parent tool parity.

### Acceptance Criteria

- `ToolRuntime` has access to the discovered `BTreeMap` passed to the current run.
- CLI, print mode, TUI, and subagents use the same discovered skill entries already used for system prompt rendering.
- Existing tests that construct a runtime without skills keep compiling with empty-registry behavior.
- Debug output for `ToolRuntime` does not expose skill paths, content, or full skill records.

### Guardrails

- Do not rediscover skills inside the tool.
- Do not resolve unknown skill names by filesystem path.
- Do not change discovery root priority or prompt skill-list ordering.
- Do not add public crate exports unless a test/import proves necessity.

### Verification

- Add/adjust focused unit tests in `src/tools/mod.rs` or `src/tools/skill.rs` proving configured skills are visible, unconfigured runtimes reject skill loads, cloned runtimes preserve skills, and runtime debug output redacts/omits skill internals.
- Run: `cargo test skill --lib`
- Expected: focused tool/skill tests pass.

## Task 2 — Add `skill` capability and strict argument schema

### What

Add `ToolCapability::Skill` and insert it intentionally into `MVP_TOOL_CAPABILITIES` so provider-visible order and prompt tool order are deterministic and tested. Expose strict JSON parameters:

```json
{
  "type": "object",
  "properties": {
    "name": { "type": "string" },
    "reference": { "type": "string" }
  },
  "required": ["name"],
  "additionalProperties": false
}
```

Add `SkillArgs` in `src/tools/args.rs` with `#[serde(deny_unknown_fields)]`, validating:

- `name.trim()` is non-empty.
- `reference`, when present, is non-empty after trimming.
- Absolute reference paths are rejected during validation or resolution.

### References

- `src/tools/capability.rs` — capability enum, `MVP_TOOL_CAPABILITIES`, names, schema, descriptions.
- `src/tools/args.rs` — serde argument structs and validation patterns.
- `src/tools/mod.rs` — `dispatch_inner` capability switch.
- `src/agent/prompt.rs` — `render_tools_list()` should include `skill` in the same order as capabilities.

### Acceptance Criteria

- Provider tool definitions include `skill` with only `name` and optional `reference`; unknown properties are rejected.
- `MVP_TOOL_CAPABILITIES` includes `ToolCapability::Skill` exactly once, at the intended position, with provider-order tests updated.
- Tool list rendered into the system prompt includes `skill`, with prompt-order tests updated.
- Existing aliases remain unchanged (`shell` aliases to `bash`; no alias is added for `skill` unless explicitly required later).

### Guardrails

- Do not rename existing tools or reorder existing behavior casually; if appending `skill`, update tests intentionally.
- Do not accept alternative argument names such as `skill` or `reference_file`.
- Do not allow additional properties.

### Verification

- Update `mvp_tool_specs_define_provider_order_and_bash_alias` or split a focused schema/order test in `src/tools/mod.rs`.
- Add/adjust prompt-rendering test in `src/agent/prompt.rs` for `skill` order if existing coverage asserts tool list content.
- Run: `cargo test mvp_tool_specs_define_provider_order_and_bash_alias --lib`
- Expected: provider definitions include `skill`, schema matches, total capability count/order expectation updated.

## Task 3 — Implement safe skill and reference loading

### What

Create the runtime implementation, preferably in a new `src/tools/skill.rs` module to keep path-safety logic isolated.

Behavior:

1. Parse and validate `SkillArgs`.
2. Look up `args.name` exactly in configured `SkillDiscovery.skills` map.
3. Derive `skill_dir` from `Skill.path.parent()`.
4. Canonicalize both `skill_dir` and `Skill.path` before default loading.
5. For default loading with no `reference`:
   - Require the lexical file name to be `SKILL.md` if existing discovery invariants make that practical.
   - Reject if `Skill.path` itself is a symlink, a directory, non-regular file, missing, or its canonical target is outside the canonical selected skill directory.
   - Enforce the byte limit using metadata/file length before reading; reject oversized `SKILL.md` without reading it into memory.
   - Read and return exact UTF-8 file content, including frontmatter.
6. For reference loading:
   - Resolve `reference` relative to the selected skill directory.
   - Reject absolute paths, empty paths, and unsafe lexical components before disk access: `ParentDir`, `RootDir`, and Windows path prefixes (`Component::Prefix`).
   - Canonicalize the candidate and selected skill directory.
   - Require the canonical candidate to start with the canonical skill directory.
   - Reject symlinks, directory targets, non-regular files, final canonical paths that escape the selected skill directory, non-UTF-8 files, and oversized files.
   - Enforce the byte limit using metadata/file length before reading.
7. Return metadata that identifies only safe context:
   - `skill`: selected skill name
   - `kind`: `"skill"` or `"reference"`
   - `reference`: relative reference path when provided
   - `bytes`: content byte length
   - `byte_limit`: applied cap

Suggested result shape:

- `tool_name: "skill"`
- `success: true`
- `content: <file text>`
- `metadata` as above, without unrelated absolute paths.

Error cases must be clear but not secret-leaking:

- Unknown skill: `unknown skill '<name>'; use one of the skills listed in the system prompt`.
- Missing reference: mention the requested relative reference, not host-sensitive paths.
- Escape/traversal/absolute/directory/symlink/non-regular/non-UTF-8/oversize: identify the safety boundary or limit.

### References

- `src/tools/mod.rs` — dispatch and `ToolResult` construction.
- `src/tools/fs.rs` — existing canonicalization, read limit, and path-safety style.
- `src/tools/args.rs` — reuse `FILE_READ_MAX_BYTES` or introduce `SKILL_READ_MAX_BYTES` only if better documented.
- `src/skills/mod.rs` — selected `Skill.path` and skill directory derivation.

### Acceptance Criteria

- Known skill name loads exact selected `SKILL.md` file content only after selected skill directory and file boundary checks pass.
- Unknown skill names fail without filesystem fallback.
- Reference paths are relative to the selected skill directory only.
- `..`, absolute paths, empty reference paths, root components, Windows prefixes, directory targets, escapes, symlinks, non-regular files, non-UTF-8 files, and oversized files fail.
- Byte limits are checked before reading default `SKILL.md` and reference files into memory.
- Metadata identifies loaded skill and selected content type without exposing unrelated absolute paths or secrets.

### Guardrails

- Do not use the general `read` tool path resolver; `read` allows absolute paths by default and is cwd-oriented, not skill-directory-oriented.
- Do not return parsed `Skill.body` for default loads; read `Skill.path` so frontmatter and original file content are preserved.
- Do not list available skills in errors if that could bloat output; the prompt already lists them.
- Do not permit references to other skill directories via traversal or symlink.

### Verification

- Run focused unit tests from Task 4.
- Expected: all success and safety cases pass; no test reads content outside the configured skill directory.

## Task 4 — Add focused automated tests

### What

Add module tests covering PRD-0023 safety and behavior. Prefer `src/tools/skill.rs` tests or `src/tools/mod.rs` tests using `tempfile` and synthetic `SkillDiscovery` records.

Minimum tests:

1. `skill_loads_full_skill_markdown` — configured `Skill.path` contains frontmatter and body; `skill { name }` returns exact file text.
2. `skill_validates_default_skill_path_boundary` — selected `Skill.path` whose canonical target is outside `Skill.path.parent()` is rejected.
3. `skill_rejects_default_skill_symlink` under `#[cfg(unix)]` using `std::os::unix::fs::symlink` for `SKILL.md`.
4. `skill_rejects_default_skill_non_regular_file` where practical on the platform, e.g. directory or FIFO/socket under cfg.
5. `skill_rejects_oversized_default_skill_before_read` — oversize `SKILL.md` fails from metadata/pre-read check.
6. `skill_loads_reference_relative_to_skill_directory` — `reference: "references/example.md"` returns that file.
7. `skill_unknown_name_rejects_without_path_fallback` — unknown name fails even if a same-named path exists under cwd.
8. `skill_missing_reference_reports_clear_error` — missing relative file fails.
9. `skill_rejects_traversal_reference` — e.g. `../other/SKILL.md` fails.
10. `skill_rejects_absolute_reference` — absolute path fails.
11. `skill_rejects_root_or_windows_prefix_reference_components` — reject `Component::RootDir` and `Component::Prefix` cases as platform-appropriate.
12. `skill_rejects_empty_reference` — `""` or whitespace fails.
13. `skill_rejects_directory_reference` — directory target fails.
14. `skill_rejects_reference_symlink_escape` under `#[cfg(unix)]` using `std::os::unix::fs::symlink` to point outside the skill directory.
15. `skill_rejects_oversized_reference_before_read` if reusing a cap is easy to trigger in a bounded temp file.
16. Argument strictness: extra field in `skill` args returns an unknown-field error.
17. Runtime/capability tests: configured/unconfigured runtime behavior, clone/subagent registry preservation, `ToolRuntime` debug redaction, provider order, and prompt order.

Integration/foundation coverage:

- Add only if needed to prove provider-visible schema/prompt behavior through public CLI-facing helpers. Prefer existing unit tests unless `tests/foundation.rs` already asserts tool inventory or README contracts affected by this change.

### References

- `src/tools/mod.rs` tests — existing tool test style and tempdir patterns.
- `src/skills/mod.rs` tests — constructing discovery maps and collision expectations.
- `tests/foundation.rs` — existing integration test surface; use only if necessary.

### Acceptance Criteria

- Tests map to every PRD safety case and every review-identified gap.
- Default `SKILL.md` gets the same boundary, symlink, regular-file, UTF-8, and pre-read byte-limit coverage as references.
- Symlink escape tests are platform-gated where symlinks are supported.
- Tests do not depend on real user skill directories, home directories, credentials, or repository-local private files.

### Guardrails

- Do not add broad test topology for one feature.
- Do not snapshot absolute temp paths into expected output.
- Do not weaken existing read/write/bash safety tests.

### Verification

- Run: `cargo test skill --lib`
- Run, if integration coverage is added: `cargo test foundation --test foundation`
- Expected: all focused tests pass on the local platform; symlink escape coverage runs on Unix and is cfg-skipped elsewhere.

## Task 5 — Wire runtime construction in CLI, TUI, and subagents

### What

Ensure runtime instances used in real provider turns are configured with discovered skills:

- In `src/agent_runner.rs`, after `ToolRuntime::new_with_settings(options.cwd, tool_settings)?`, attach the `skills` argument before creating subagent config and provider-facing runtime.
- Ensure `SubagentRunConfig.parent_tools` carries the skill-enabled runtime so child runtimes created in `src/subagents/mod.rs` keep skill parity.
- Confirm direct unit tests or compatibility helpers that construct `ToolRuntime::new` still work with empty skills.

### References

- `src/agent_runner.rs` — single provider-turn runtime construction for CLI and TUI.
- `src/tui/mod.rs` — passes the same cloned `SkillDiscovery` into `run_provider_once_streaming`.
- `src/cli/print.rs`, `src/cli/interactive.rs` — CLI paths into `agent_runner`.
- `src/subagents/mod.rs` — parent tool cloning and `clone_for_cwd_with_subagent_depth`.

### Acceptance Criteria

- `skill` tool resolution uses the same `skills` value passed to `AgentSession::new_with_prompt_dir`.
- Subagents have the same skill-loading capability and registry as the parent unless future code explicitly narrows it.
- No duplicated discovery or divergent registry exists between prompt rendering and tool dispatch.

### Guardrails

- Do not add a second discovery pass in CLI, TUI, tools, or subagents.
- Do not make skill loading depend on process cwd except for the already-established discovery phase.
- Do not alter provider/auth/session behavior while touching `agent_runner.rs`.

### Verification

- Add a focused test around `ToolRuntime` cloning preserving skills.
- Run: `cargo test skill --lib`
- Expected: child/cloned runtime test passes and no constructor regressions occur.

## Task 6 — Update prompt guidance, display metadata, and README

### What

Update user-facing and model-facing documentation.

Prompt updates:

- `src/agent/prompt.rs::render_tools_list()` includes `skill` in provider capability order.
- `prompts/tools.md` briefly states that `skill` loads detailed instructions or skill-local references for skills listed in the prompt.
- `prompts/skills.md` tells the assistant to call `skill` with a listed skill name before following a skill when detailed instructions are needed.

Display updates:

- In `src/tool_display.rs`, add a `skill` branch in `append_metadata_lines` that displays safe metadata/arguments such as `SKILL`, `REFERENCE`, and `KIND`; avoid absolute paths.

README updates:

- In `README.md` under `Instructions and skills` / `Tools and safety model`, document:
  - tool name: `skill`
  - parameters: `name` required, `reference` optional
  - examples using `{ "name": "..." }` and `{ "name": "...", "reference": "references/example.md" }`
  - reference paths are relative to the selected skill directory
  - absolute paths, traversal, root/prefix components, directories, missing files, symlinks/symlink escapes, non-regular files, non-UTF-8, and oversized files are rejected
  - default `SKILL.md` loads are also constrained to the selected skill directory and bounded before reading
  - active-working-directory skill precedence remains unchanged.

### References

- `prompts/tools.md`
- `prompts/skills.md`
- `src/agent/prompt.rs`
- `src/tool_display.rs`
- `README.md`

### Acceptance Criteria

- System prompt/tool guidance tells assistants how and when to use `skill`.
- README describes behavior, parameters, examples, and safety boundary for both default `SKILL.md` and reference loads.
- Visible tool block metadata for `skill` is concise and does not expose unrelated absolute host paths.

### Guardrails

- Do not overpromise a full sandbox; describe scoped path checks and limits accurately.
- Do not document unimplemented argument aliases or listing/search behavior.
- Do not include real secret paths or credential examples.

### Verification

- Run: `cargo test skill --lib`
- Run: `cargo test foundation --test foundation` if README/prompt behavior has existing foundation assertions.
- Expected: prompt/tool display tests pass; docs examples match implemented schema.

## Task 7 — Final focused verification

### What

Run the minimal verification suite required by PRD-0023 scope and the Rust skill guidance.

### References

- `Cargo.toml`
- `src/tools/`
- `src/agent_runner.rs`
- `src/agent/prompt.rs`
- `src/tool_display.rs`
- `README.md`
- `tests/foundation.rs` if touched.

### Acceptance Criteria

- Formatting is clean.
- Focused automated skill-tool tests pass.
- Compile surface touched by tool/runtime/prompt/docs code checks cleanly.
- Integration/foundation tests pass if modified or if tool inventory expectations live there.

### Guardrails

- Do not suppress warnings/errors with `#[allow]` unless locally justified for platform-gated tests.
- Do not broaden verification to credential/network smoke tests.
- If a command fails, fix the failure or report the exact blocker.

### Verification Commands and Expected Results

Run in this order:

1. `cargo fmt --check`
   - Expected: exits 0; no formatting diff.
2. `cargo test skill --lib`
   - Expected: exits 0; all focused skill/tool/prompt/display unit tests pass.
3. `cargo test foundation --test foundation`
   - Expected: exits 0 if foundation tests are affected or touched; otherwise optional but recommended per caller context.
4. `cargo check`
   - Expected: exits 0; runtime/tool wiring compiles across the crate.

## PRD-0023 Acceptance and Review-Issue Mapping

- Provider schema with `name` and optional `reference`, no extras: Tasks 2 and 4.
- `ToolCapability::Skill` inserted in `MVP_TOOL_CAPABILITIES`, provider order tested: Tasks 2 and 4.
- Prompt tool order/list includes `skill` and is tested: Tasks 2, 4, and 6.
- Known skill loads exact `SKILL.md`: Tasks 1, 3, and 4.
- Default `SKILL.md` validates selected skill directory boundary from `Skill.path.parent()`: Tasks 3 and 4.
- Default `SKILL.md` rejects symlink, directory, non-regular file, canonical escape, non-UTF-8, and oversized content before read: Tasks 3 and 4.
- Name resolution only against `SkillDiscovery.skills` `BTreeMap`: Tasks 1, 3, and 5.
- Unknown names fail without path fallback: Tasks 3 and 4.
- Reference file loading under selected skill directory: Tasks 3 and 4.
- Reference relative to skill directory, not cwd/root/home: Tasks 3 and 4.
- Reject traversal, absolute, empty, `ParentDir`, `RootDir`, Windows prefixes, directory, escape, symlink, non-regular, non-UTF-8, oversize: Tasks 3 and 4.
- Prevent reads outside selected skill directory: Tasks 3 and 4.
- Bounded output / documented cap with pre-read metadata checks: Tasks 3, 4, and 6.
- Safe metadata and `ToolRuntime` debug redaction: Tasks 1, 3, 4, and 6.
- Prompt guidance: Task 6.
- README/user documentation: Task 6.
- Automated safety tests: Task 4.

## Risks and Unknowns

- **Observed:** Current `read` tool allows absolute paths by default, so `skill` must not reuse `resolve_existing_for_read`.
- **Observed:** `Skill.body` excludes frontmatter, so default loading must read `Skill.path` directly to satisfy exact/full-content requirements.
- **Inferred:** Reusing `FILE_READ_MAX_BYTES` is likely acceptable because PRD allows existing output caps, but implementation should document this explicitly in schema/README/tests.
- **Inferred:** Adding an owned/`Arc` skills `BTreeMap` to `ToolRuntime` is the smallest wiring change; if implementation instead centralizes a registry elsewhere, reassess ADR need.
- **Unknown:** Whether Windows symlink permissions allow equivalent automated escape coverage; keep Unix-gated symlink tests and ensure non-Unix still covers canonical escape/traversal/root-prefix cases.
