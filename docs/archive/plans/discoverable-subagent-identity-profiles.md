# Implementation Plan: Discoverable Subagent Identity Profiles

## Objective

Implement optional, discoverable subagent identity profiles per PRD-0026 and ADR-0016. Profiles live under `$MC_HOME/subagents/*.md` (default `~/.mc/subagents/*.md`), use YAML-style frontmatter with `name` and `description`, and append their markdown body to the child subagent system prompt only when a task explicitly selects an identity id. No identity preserves current generic subagent behavior exactly: no profile body and no discovery metadata is inherited by the child.

## Observed Context

- `src/config/mod.rs`: `McPaths` owns active config-root paths and currently has no `subagents` path.
- `src/skills/mod.rs`: existing Markdown frontmatter parser/discovery pattern can be reused or mirrored; it currently parses simple `key: value` string lines without adding YAML dependencies.
- `src/subagents/mod.rs`: owns `SubagentTask`, `ParallelSubagentsArgs`, `SubagentRunConfig`, prompt construction, child session dispatch, result metadata, and extensive subagent tests.
- `src/tools/args.rs`: provider tool-call argument deserialization currently accepts optional `agent` but no `identity` field.
- `src/tools/capability.rs`: static `parallel_subagents` schema/description currently documents `agent` only.
- `src/agent.rs`: `AgentSession` stores a private `system_prompt`; subagent execution currently reuses `config.parent_agent` directly.
- `src/agent_runner.rs`: constructs `McPaths`, parent `AgentSession`, `ToolRuntime`, and `SubagentRunConfig` for CLI/TUI runtime.
- `README.md`: documents runtime paths, built-in tools, and parallel subagent behavior.
- `tests/foundation.rs`: public API smoke test only; most relevant coverage can stay in module tests.

## Decisions for This Implementation

1. Use filename stem as the stable invocation id, matching ADR-0016. Frontmatter `name` is display metadata and may differ from the id.
2. Add a new task field `identity: Option<String>` and keep `agent: Option<String>` as a display/context label for compatibility; do not treat `agent` as an identity selector.
3. Expose discovered identities in adjacent parent system prompt text rather than making provider tool definitions dynamic. This is the smallest fit for the current static `mvp_tool_definitions_json()` path.
4. Keep two parent-agent views at runtime: the parent provider call may receive discovery metadata, but `SubagentRunConfig.parent_agent` must remain the pre-feature/base parent prompt used for children.
5. Invalid, oversized, or unsafe profiles are skipped and recorded as diagnostics; unknown requested identity fails that task clearly and does not fall back to generic behavior.
6. Enforce a conservative profile file size limit (`MAX_SUBAGENT_PROFILE_BYTES`, initially 64 KiB unless a nearby project constant suggests otherwise) before reading/parsing full contents.
7. Do not add new dependencies unless implementation proves existing simple frontmatter parsing is insufficient.

## Phase 1 — Config Path and Profile Discovery

### Task 1.1 — Add config-root path for subagent profiles

- **What:** Add `subagents: PathBuf` to `McPaths` and initialize it in `McPaths::from_root` as `root.join("subagents")`.
- **References:**
  - `src/config/mod.rs` (`McPaths`, `McPaths::from_root`)
- **Acceptance criteria:**
  - `$MC_HOME/subagents` / `~/.mc/subagents` is represented consistently alongside `skills`, `prompts`, and `sessions`.
  - Existing config tests compile after adding the field to any struct literals.
- **Guardrails:**
  - Do not create the directory in `ensure_runtime_dirs`; absence of profiles must remain valid.
  - Do not change `MC_HOME` resolution or settings/auth paths.
- **Verification:**
  - `cargo test config::`

### Task 1.2 — Implement profile model and bounded discovery module

- **What:** Add `src/subagents/profiles.rs` with typed discovery:
  - `SubagentProfile { id, name, description, path, prompt }`
  - `SubagentProfileDiagnostic { id: Option<String>, path: Option<PathBuf>, message }`
  - `SubagentProfileDiscovery { profiles: BTreeMap<String, SubagentProfile>, diagnostics: Vec<...> }`
  - `discover_subagent_profiles(root: &Path) -> SubagentProfileDiscovery`
  - `load_subagent_profile(path: &Path) -> anyhow::Result<SubagentProfile>`
  - `MAX_SUBAGENT_PROFILE_BYTES` checked from filesystem metadata before reading the file body where possible.
- **References:**
  - `src/subagents/mod.rs` (declare `mod profiles;` and re-export internally as needed)
  - `src/skills/mod.rs` (`parse_skill_markdown` as parser precedent)
  - `src/config/mod.rs` (`McPaths.subagents` from Task 1.1)
- **Acceptance criteria:**
  - Only direct `*.md` files under the configured subagents directory are considered.
  - Profile id is the filename stem; reject empty/non-UTF-8 stems.
  - Identity ids are validated centrally and allow only a small slug-safe set such as ASCII letters, digits, `_`, and `-`; reject `/`, `\\`, `.`, `..`, absolute paths, whitespace, control characters, and empty strings.
  - Required frontmatter fields `name` and `description` must be present and non-empty strings.
  - Body/prompt after frontmatter must be non-empty after trim.
  - Files larger than `MAX_SUBAGENT_PROFILE_BYTES` are skipped with an actionable diagnostic naming the limit and the profile id/path context, without reading or exposing the prompt body.
  - Duplicate frontmatter `name` values are diagnosed and skipped or deterministically excluded so no broken identity is exposed.
  - Duplicate ids cannot occur in one directory after filename sorting; deterministic sorting is still used.
  - Unreadable, malformed frontmatter, non-UTF-8, invalid id, missing fields, empty body, oversized file, and directory traversal/path shape errors produce diagnostics without panicking.
- **Guardrails:**
  - Keep discovery scoped to the config-root `subagents` directory only; do not read repo-local profile directories.
  - Profiles are prompt text only; do not parse or honor tool/provider/model/cwd settings.
  - Avoid adding `serde_yaml` unless necessary; a small parser consistent with `skills` is acceptable.
  - Never include raw profile prompt bodies in diagnostics.
- **Verification:**
  - Add unit tests in `src/subagents/profiles.rs` or `src/subagents/mod.rs` for valid discovery, missing directory, malformed frontmatter, missing required fields, empty prompt body, invalid identity id, oversized file rejection, and duplicate `name` diagnostics.
  - `cargo test subagents::profiles`

## Phase 2 — Thread Discovery into Runtime and Parent Visibility

### Task 2.1 — Store discovered profiles in subagent runtime config without contaminating child base prompt

- **What:** Extend `SubagentRunConfig` with a cloneable discovered-profile map/collection and diagnostics as needed, populated from `agent_runner.rs` using `config.paths.subagents`. Keep `SubagentRunConfig.parent_agent` as the unmodified/base parent agent whose system prompt matches pre-feature child behavior.
- **References:**
  - `src/subagents/mod.rs` (`SubagentRunConfig`, test `config(...)` helper)
  - `src/agent_runner.rs` (`run_provider_once_streaming`)
- **Acceptance criteria:**
  - CLI/TUI parent runs discover profiles exactly once during provider-run setup.
  - Child/nested subagent configs carry the same discovered profile collection without rediscovery.
  - `SubagentRunConfig.parent_agent` does not include discovery metadata or any profile body.
  - Existing tests constructing `SubagentRunConfig` are updated with empty/default discovery.
- **Guardrails:**
  - Do not make profile discovery depend on repository cwd.
  - Do not fail the parent run just because the profile directory is absent or contains malformed skipped profiles.
  - Do not mutate the base parent agent when preparing parent-visible discovery instructions.
- **Verification:**
  - Unit test that a config built with discovered profiles still exposes a base `parent_agent` system prompt without discovery metadata.
  - `cargo test subagents::`

### Task 2.2 — Expose identity metadata only to the parent assistant

- **What:** Add a parent-visible system prompt section listing available subagent identity ids, display names, and descriptions, plus tightly scoped diagnostics if useful/actionable. Apply it only to the parent `AgentSession` used for the immediate provider call, while retaining the unmodified/base `AgentSession` in `SubagentRunConfig` for child sessions.
- **References:**
  - `src/agent.rs` (`AgentSession`, new helper such as `with_appended_system_prompt` or `append_system_prompt_section` returning a clone)
  - `src/agent_runner.rs` (create `parent_agent_for_provider` with metadata; keep base `parent_agent` for `SubagentRunConfig`)
  - `src/subagents/profiles.rs` (render helper such as `render_subagent_profiles_prompt`)
- **Acceptance criteria:**
  - When profiles exist, the parent system prompt includes stable ids, names, and descriptions sufficient to choose an identity.
  - Parent-visible metadata never includes profile prompt bodies.
  - When no profiles exist, either omit the section or render a concise `none` section without changing tool behavior.
  - Diagnostics for malformed/skipped profiles are not exposed as selectable identities.
  - Diagnostics shown to the parent are limited to sanitized id/path basename, reason category, and remediation; they do not include raw prompt contents, absolute paths unless already established as config-root diagnostics, or parser dumps.
  - No-identity child sessions do not inherit this discovery metadata.
- **Guardrails:**
  - Do not alter provider tool definitions dynamically unless necessary.
  - Do not append profile prompt bodies to the parent system prompt; only id/name/description metadata is parent-visible.
  - Do not include secrets, raw full profile prompt bodies, or excessive diagnostics in the discovery list.
- **Verification:**
  - Unit test that an `AgentSession` used for a parent run includes identity metadata but not profile prompt bodies.
  - Unit test that the base `AgentSession` used for subagents does not include discovery metadata.
  - `cargo test agent_runner` if a targeted test exists; otherwise `cargo test agent:: subagents::`

## Phase 3 — Tool Schema and Argument Mapping

### Task 3.1 — Add explicit optional `identity` task field with shared validation

- **What:** Add `identity: Option<String>` to both tool-layer and runtime task structs, map it through `TryFrom`, and validate with the same `validate_subagent_identity_id` rules used by discovery.
- **References:**
  - `src/tools/args.rs` (`ParallelSubagentTaskArgs`, `TryFrom`)
  - `src/subagents/mod.rs` (`SubagentTask`, `validated_concurrency` or a new task validation helper)
  - `src/subagents/profiles.rs` (shared id validator if kept there)
  - `src/tools/capability.rs` (`parallel_subagents` JSON schema)
- **Acceptance criteria:**
  - Tool calls may include `identity: "frontend-dev"`.
  - Tool calls that omit `identity` continue to deserialize and run unchanged.
  - Empty or path-like identity values are rejected before filesystem resolution; identity is not a path.
  - Invalid ids return actionable diagnostics explaining the allowed slug-safe characters.
  - Existing `agent` field remains allowed as a display label/persona in the task prompt.
- **Guardrails:**
  - Do not silently alias arbitrary `agent` values to identity ids.
  - Do not allow `/`, `\\`, `.`, `..`, absolute paths, control characters, or whitespace-only identities.
  - Preserve `#[serde(deny_unknown_fields)]` behavior.
- **Verification:**
  - Unit tests for deserializing current schema, new `identity`, unknown extra field rejection, and invalid identity rejection.
  - `cargo test tools:: subagents::`

### Task 3.2 — Update tool description/schema guidance

- **What:** Update `ToolCapability::description` and `parameters_json` for `parallel_subagents` to document optional `identity` and distinguish it from `agent`.
- **References:**
  - `src/tools/capability.rs`
  - `src/providers/mod.rs` schema-contract test expectations if affected
  - `src/tools/mod.rs` tool-definition tests around lines ~678/~720
- **Acceptance criteria:**
  - Provider-visible schema includes optional `identity` string on each task.
  - Existing required fields remain unchanged.
  - Tests assert the new schema property exists.
  - Tool text makes clear that only advertised identity ids are valid and that `agent` is not an identity selector.
- **Guardrails:**
  - Do not rename the tool or remove `agent` in this implementation.
  - Do not include the full discovered-profile list in static schema JSON.
- **Verification:**
  - `cargo test tools:: providers::`

## Phase 4 — Child Prompt Composition and Result Metadata

### Task 4.1 — Compose child-only identity system prompt

- **What:** When `task.identity` is present, resolve it against discovered profiles before running the child. Run the child with an `AgentSession` whose system prompt is `base parent system prompt + separator + profile.prompt`. When absent, run with the current/base `config.parent_agent` unchanged.
- **References:**
  - `src/subagents/mod.rs` (`run_one_subagent`, `SubagentRunConfig`, `subagent_prompt`)
  - `src/agent.rs` (`AgentSession` append/clone helper from Task 2.2)
- **Acceptance criteria:**
  - Selected identity body appears in `ProviderRequest.messages[0].content` for that child.
  - Parent-derived base system prompt content remains before the profile body.
  - Profile body is not appended to the user task prompt.
  - No-identity task request system prompt is byte-for-byte/equivalent to pre-feature generic subagent behavior and contains neither profile bodies nor parent-visible discovery metadata.
  - Unknown identity returns an actionable failed task result and does not call the provider for that task.
  - Selected-identity child prompt also does not include parent-visible discovery metadata; it includes only the base parent prompt plus the selected profile body.
- **Guardrails:**
  - Do not mutate `config.parent_agent` shared across sibling tasks.
  - Do not let identity selection change tools, skills, provider, model, cwd, concurrency, or nesting limits.
  - Do not silently fall back to generic subagent when `identity` is requested but unavailable.
- **Verification:**
  - Unit tests in `src/subagents/mod.rs` using capturing providers for selected identity prompt composition, no-identity preservation against a pre-feature/base prompt fixture, unknown identity failure/no provider call, sibling isolation, and absence of discovery metadata in child prompts.
  - `cargo test subagents::child_prompt subagents::unknown_identity` or equivalent targeted names.

### Task 4.2 — Record selected identity in result/session-adjacent metadata

- **What:** Add `identity: Option<String>` to `SubagentTaskResult`; include it in success and failure results. Consider activity metadata label text if helpful but keep display changes minimal.
- **References:**
  - `src/subagents/mod.rs` (`SubagentTaskResult`, `failed_result`, result construction)
- **Acceptance criteria:**
  - JSON output includes selected identity when present.
  - No-identity tasks serialize as `null`/omitted according to existing serde behavior; existing result fields remain.
  - Existing `agent` label remains separate.
- **Guardrails:**
  - Do not overload `agent` as identity in result output.
  - Do not add session format migrations.
- **Verification:**
  - Update `dispatch_returns_structured_json` or add a focused test asserting `identity` output.
  - `cargo test subagents::dispatch_returns_structured_json`

## Phase 5 — Documentation

### Task 5.1 — Update README runtime paths and subagent docs

- **What:** Document the profile path, file format, optional identity selection, no-identity fallback, size/id constraints, and prompt-only constraint.
- **References:**
  - `README.md` runtime files section around `~/.mc/skills`
  - `README.md` built-in tools and `## Parallel subagents` section
- **Acceptance criteria:**
  - README lists `~/.mc/subagents/<identity-id>.md`.
  - README shows a minimal profile example with frontmatter and prompt body.
  - README states `identity` is optional and selected by filename stem id.
  - README states no-identity subagents keep generic behavior and do not receive profile prompts.
  - README states identity ids must be slug-safe and profile files above `MAX_SUBAGENT_PROFILE_BYTES` are rejected with diagnostics.
  - README states profiles do not alter tools, provider/model, permissions, skills, cwd, or concurrency.
- **Guardrails:**
  - Do not document `mc` as an in-repo binary; use `magi-code` per `AGENTS_CUSTOM.MD`.
  - Do not imply profiles are plugins or executable extensions.
- **Verification:**
  - Manual README review.

## Phase 6 — Full Verification

### Task 6.1 — Run targeted and broad checks

- **What:** Run smallest relevant automated checks first, then broader Rust verification.
- **References:**
  - `Cargo.toml`
  - `src/subagents/mod.rs`
  - `src/subagents/profiles.rs`
  - `src/tools/args.rs`
  - `src/tools/capability.rs`
  - `src/agent.rs`
  - `src/agent_runner.rs`
  - `README.md`
- **Acceptance criteria:**
  - Targeted subagent/profile/tool schema tests pass.
  - Tests prove no-identity child prompts preserve pre-feature generic behavior and do not inherit discovery metadata or profile bodies.
  - Tests prove oversized profile rejection, invalid id rejection, and sanitized diagnostics.
  - Full test suite passes.
  - Formatting passes.
  - Clippy passes without suppressions.
- **Guardrails:**
  - Do not use `as any`, `#[allow]`, or ignored tests to hide errors.
  - Do not add dependencies unless justified; if added, verify `Cargo.lock` changes are expected.
- **Verification commands:**
  - `cargo fmt --check`
  - `cargo test subagents::profiles`
  - `cargo test subagents::`
  - `cargo test tools::`
  - `cargo test providers::`
  - `cargo test`
  - `cargo clippy --all-targets --all-features -- -D warnings`

## Risks and Unknowns

- **Observed:** Tool definitions are currently static through `mvp_tool_definitions_json()`, so discoverable identity lists fit better in parent system prompt text than tool schema JSON.
- **Observed:** Existing `skills` frontmatter parser is simple and not full YAML. If users need quoted colons/multiline YAML, implementation may need a parser dependency; keep v1 simple unless tests expose a real requirement.
- **Inferred:** Adding parent-visible identity metadata to the parent provider-call prompt is useful for discovery, but children must be constructed from the base parent prompt so no-identity behavior remains unchanged and selected-identity children do not receive unrelated discovery metadata.
- **Unknown:** Exact desired duplicate behavior for same frontmatter `name`; plan requires broken duplicates not be exposed, but implementation can choose deterministic skip with diagnostics.
- **Unknown:** Final profile byte limit may use a nearby project convention if one exists; otherwise this plan recommends 64 KiB as a conservative initial cap.

## Self-Review Notes

- Plan stays implementation-focused and touches only config pathing, profile discovery, subagent runtime, tool schema, tests, and README.
- Plan preserves no-identity behavior by separating parent-visible discovery metadata from the base child prompt source.
- Plan explicitly prevents profile prompt bodies from reaching parent discovery metadata.
- Plan adds bounded profile loading, actionable oversized-file diagnostics, sanitized diagnostics, and shared identity id validation.
- Plan explicitly prevents profiles from changing permissions/tools/provider/model/cwd behavior.
- Verification is targeted first, then broad.
