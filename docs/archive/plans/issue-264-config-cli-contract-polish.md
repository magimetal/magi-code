# Issue 264: Config/CLI Contract Polish

## Objective

Implement GitHub issue #264 contract cleanups across config messages, tool settings key preservation, config public API surface, exit-code taxonomy, color/unicode/line-editor behavior, and user docs.

## Evidence

Observed:

- `src/config/mod.rs:232-241` builds missing-auth messages with hard-coded `~/.magi-code/auth.json` and lacks `McPaths` input.
- `src/config/mod.rs:253-265` builds missing-provider/model messages with hard-coded `~/.magi-code/settings.json`.
- `src/config/paths.rs:28-67` resolves `MC_HOME` and stores concrete `McPaths::{home, settings_file, auth_file, ...}`.
- `src/config/mod.rs:64-76` stores resolved paths on `EffectiveConfig`.
- `src/config/settings.rs:1799-1815` `KNOWN_TOOL_KEYS` omits canonical `repo_map`, while `src/tools/contract.rs:184` defines `tool_name::REPO_MAP = "repo_map"` and capabilities include `RepoMap`.
- `src/config/mod.rs:10-45` re-exports broad config mutators. Integration proof only imports `magi_code::config::{McPaths, Settings}` from `tests/foundation.rs:1-6`.
- `src/bin/magi-code.rs:1-3` returns `anyhow::Result<()>`; runtime errors all exit 1 through anyhow. Clap help/usage keep native 0/2 behavior.
- `src/cli/validation.rs:5-130` uses `anyhow::bail!` for launch/config validation, currently exit 1.
- `src/cli/mod.rs:35-88` has no `--color` flag.
- `src/config/mod.rs:249-251` couples `NO_COLOR`/settings into one `no_color` bit.
- `src/cli/interactive.rs:20-25` disables line editor when `config.no_color` is true.
- `src/output/events.rs:330-341` derives both color and unicode from one `no_color` bit.
- `src/output/renderers/rich.rs:156-181` already handles `RichStyle { color, unicode }` separately.
- README and feature docs mention config paths, CLI/config behavior, and need updates for user-visible changes.

Inferred:

- Best error-message seam is `EffectiveConfig`, because methods there already have `self.paths`.
- `KNOWN_TOOL_KEYS` change is serialization-only; runtime tool validation/help do not depend on it.
- Config export trim can be pure visibility narrowing because crate-internal tests/callers can still use `pub(crate)` items.
- Exit-code taxonomy should preserve `run_from_env() -> anyhow::Result<()>` compatibility and add a binary-only or adjacent mapped entrypoint for exit codes.
- Color behavior should use a typed color choice resolved once from CLI/settings/env, then pass separate booleans to output/rendering and interactive setup.

Unknown:

- Exact current tests around config messages and CLI validation may require small fixtures rather than broad new test topology.

## Documentation Decision

- PRD: skipped. Issue #264 defines bounded contract polish; no new product domain or non-obvious scope boundary.
- RFC: skipped. Research resolved open questions and selected implementation decisions; no unsettled public-interface proposal remains.
- ADR: skipped. Changes stay inside existing CLI/config/output architecture; no new subsystem, dependency, persistence model, or cross-package architecture decision.

## Implementation Sequence

### 1. Add MC_HOME-aware config paths to error text

What: Replace hard-coded `~/.magi-code` paths in config/auth error messages with resolved `McPaths` file paths.

Where:

- `src/config/mod.rs`
  - `missing_auth_error` signature and callers inside `EffectiveConfig` methods.
  - `ConfigError::MissingProvider` / `ConfigError::MissingModel` variants and `Display` implementation.
  - Any construction sites for missing-provider/model errors.
- `src/config/paths.rs`
  - No logic change expected; use existing `McPaths::{auth_file, settings_file}`.
- `README.md`
  - Around line 124: replace absolute `~/.magi-code` wording with MC_HOME-aware wording.

Details:

- Change `missing_auth_error(provider, custom_config)` to accept path context, preferably `missing_auth_error(provider, custom_config, paths: &McPaths)` or direct `auth_file: &Path`.
- In messages for `openai-codex`, `claude-code`, `anthropic`, and generic provider auth, format `paths.auth_file.display()` instead of literal `~/.magi-code/auth.json`.
- Change `ConfigError` variants that need settings-path text to carry a resolved path string or `PathBuf`, e.g. `settings_path`.
- At construction sites, pass `self.paths.settings_file.display().to_string()` or cloned `PathBuf`.
- Keep message wording otherwise stable so existing user guidance remains recognizable.
- README should say customization/auth files live under `MC_HOME` when set, otherwise default `~/.magi-code`.

Why: Users with custom `MC_HOME` currently get wrong repair paths, causing failed auth/config troubleshooting.

Acceptance criteria:

- Missing auth messages mention the active resolved `MC_HOME` auth file when `MC_HOME` is set.
- Missing provider/model messages mention the active resolved settings file when `MC_HOME` is set.
- Default `MC_HOME` unset messages still point at default home-derived paths.
- README documents default and override behavior.

Guardrails:

- Do not change `McPaths::resolve` semantics.
- Do not read environment again inside error formatting when resolved paths already exist.
- Do not expose secrets or auth payload contents in errors.

Verification:

- Add/update focused config tests using temp `MC_HOME`, asserting error strings contain resolved `auth.json` / `settings.json`.
- Run `cargo test --quiet config` or targeted test names if full suite is too slow during development.

### 2. Add `repo_map` to `KNOWN_TOOL_KEYS`

What: Treat `repo_map` as a known canonical tool key during settings serialization/update preservation.

Where:

- `src/config/settings.rs`
  - `KNOWN_TOOL_KEYS` array near lines 1799-1815.
  - Existing unknown-tool-key preservation tests near lines 2640-2653 if coverage needs adjustment.

Details:

- Add `"repo_map"` to `KNOWN_TOOL_KEYS`.
- Keep stale `"edit"` test behavior unchanged: it should still be preserved as unknown because `edit` is not in known list.
- If there is no explicit assertion for `repo_map`, add a small test that default-only `repo_map` is not treated as unknown while non-default `repo_map` still serializes through typed `ToolSettings`.

Why: Prevents canonical `repo_map` from being misclassified as unknown field during settings updates.

Acceptance criteria:

- `KNOWN_TOOL_KEYS.contains(&"repo_map")` is true.
- Existing stale unknown key preservation for `edit` remains true.
- Settings update serialization no longer preserves default-only raw `repo_map` as unknown top-level data.

Guardrails:

- Do not change runtime tool registry, capabilities, schemas, or tool names.
- Do not remove unknown-field preservation behavior for genuinely unknown keys.

Verification:

- Run focused settings tests around unknown top-level preservation.
- Full `cargo test --quiet` in final verification.

### 3. Trim config module public export surface

What: Narrow undocumented config mutators/read helpers from public API to crate-only while keeping public data types that form supported config load/read contract.

Where:

- `src/config/mod.rs`
  - Public `pub use` list lines 10-45.
- Source modules defining exported items:
  - `src/config/auth.rs` for `write_auth`.
  - `src/config/settings.rs` for `write_settings`, `read_settings`, `read_settings_for_scope`, update helpers, mutators, selectors, disabled-name helpers, custom-provider helpers.
- Crate-internal call sites/tests using `crate::config::{...}` imports.

Details:

Make these `pub(crate)` instead of public re-exports/public functions where needed:

- `write_auth`
- `write_settings`
- all `set_*` mutators, including `set_tool_disabled`, `set_skill_disabled`, `set_selected_primary_agent`, `set_thinking_level`, `set_mcp_server_enabled`, `set_model_disabled_for_scope`
- `update_settings_preserving_unknown_top_level_fields`
- `update_settings_for_scope_preserving_unknown_top_level_fields`
- `remove_custom_provider`
- `upsert_custom_provider`
- `disabled_names_for_modal_scope`
- `disabled_skill_names`
- `scope_has_disabled_list`
- `selected_primary_agent`
- `read_settings`
- `read_settings_for_scope`

Keep public:

- `McPaths`
- `Settings`
- `Auth`, `AuthProviderRecord`, `AuthState`
- `resolve_provider_credential`
- all public types embedded in `Settings` fields: MCP config types, hook config types, tool settings types, provider/model setting types, etc.

Implementation options:

- Prefer removing items from `src/config/mod.rs` `pub use` if no module outside `config` needs that path publicly.
- If crate-internal modules import through `crate::config::name`, re-export as `pub(crate) use ...` to avoid noisy call-site rewrites.
- If Rust visibility complains because original function is private to child module, set function definition to `pub(crate)` and re-export `pub(crate)` from `config/mod.rs`.

Why: Shrinks SemVer surface to evidenced read/config contract and prevents mutators from becoming unsupported public API.

Acceptance criteria:

- `tests/foundation.rs` still compiles importing `magi_code::config::{McPaths, Settings}`.
- Crate-internal tests/callers still compile through `crate::config::*` where applicable.
- External public docs/API no longer expose listed mutators as public config module exports.

Guardrails:

- Do not make `Settings` field types private; that breaks public struct usability.
- Do not remove internal helpers; only narrow visibility.
- Do not change settings serialization, persistence, or locking behavior.

Verification:

- `cargo check` catches visibility fallout.
- `cargo test --quiet` catches internal tests that import narrowed helpers.

### 4. Introduce exit-code taxonomy while preserving clap behavior

What: Map launch/config validation failures to exit code 2, keep runtime/provider/tool/general failures at 1, success/help at 0.

Where:

- `src/bin/magi-code.rs`
  - Change binary `main` to return `std::process::ExitCode` or call mapped entrypoint.
- `src/lib.rs`
  - Keep `run_from_env() -> anyhow::Result<()>` public compatibility if possible.
  - Add an internal/public mapped entrypoint as needed, e.g. `run_from_env_with_exit_code()` or `run_from_env_inner() -> Result<(), AppError>`.
- `src/cli/mod.rs`
  - `run(args)` return type if using typed app errors.
  - Call sites around validation.
- `src/cli/validation.rs`
  - Replace `anyhow::bail!` validation errors with usage/config-tagged errors.
- `README.md`
  - Document exit codes.
- Optional focused tests:
  - Existing CLI tests if present; otherwise unit-test error classification helpers.

Details:

- Preserve `CliArgs::parse()` behavior unless there is a strong reason to catch clap errors manually. Clap already exits 0 for help and 2 for usage before `run`.
- Add minimal error classification type. Preferred shape:
  - `pub(crate) enum AppError { Usage(anyhow::Error), Runtime(anyhow::Error) }` or equivalent.
  - `impl From<anyhow::Error> for AppError` defaults to `Runtime`.
  - `AppError::exit_code() -> ExitCode` maps usage to 2, runtime to 1.
- Have validation functions return typed usage errors, or provide helper macro/function like `usage_bail!(...)` / `usage_error(...)` scoped to `cli::validation`.
- Have `cli::run` propagate usage-tagged validation errors and wrap all other anyhow errors as runtime by default.
- Have binary `main` print error in the same style as current anyhow path, then return mapped exit code. Avoid double-printing clap errors because clap still handles itself.
- Keep public `run_from_env()` returning `anyhow::Result<()>` by delegating to typed inner and erasing classification for library callers. Add new mapped binary entrypoint if needed.

Why: Scripts can distinguish bad invocation/config from runtime/provider/tool failure without losing current clap conventions.

Acceptance criteria:

- Successful command exits 0.
- `magi-code --help` still exits 0.
- Clap usage errors still exit 2.
- Validation failures from `src/cli/validation.rs` exit 2.
- Provider/tool/runtime failures still exit 1.
- README lists 0/1/2 taxonomy.

Guardrails:

- Do not change CLI flag semantics except where issue explicitly requires.
- Do not convert provider/tool errors into usage errors.
- Do not break `run_from_env()` public signature unless implementation proves impossible; if changed, document rationale in code and README.
- Do not add another Cargo binary target.

Verification:

- Add focused unit tests for validation error classification if feasible.
- Manual checks:
  - `cargo run --bin magi-code -- --help; echo $?` -> 0 and help text visible.
  - `cargo run --bin magi-code -- --definitely-not-a-flag; echo $?` -> 2.
  - Trigger one validation error from existing validation rules and assert exit 2.

### 5. Add `--color <auto|always|never>` and decouple color, unicode, line editor

What: Add explicit color CLI control, make `NO_COLOR` affect only color, keep unicode and line editor gated by terminal capability rather than no-color setting.

Where:

- `src/cli/mod.rs`
  - `CliArgs` struct: add `--color <auto|always|never>` using clap `ValueEnum`.
  - Config loading/merge path: pass CLI color choice into effective config resolution.
- `src/config/mod.rs`
  - `EffectiveConfig`: replace or supplement `no_color` with resolved `color_enabled` and `unicode_enabled` booleans.
  - `resolve_no_color` replacement or new color-resolution helper.
  - Any callers using `config.no_color`.
- `src/cli/interactive.rs`
  - Remove `!config.no_color` from line-editor gate; gate only on stdin/stdout TTY.
- `src/cli/print.rs`
  - Pass resolved output mode/style into print-mode sink; current `CliOutputSink::new(writer)` hard-codes plain output.
- `src/cli/output.rs`
  - Use or extend `CliOutputSink::with_mode` so non-interactive print mode can honor `--color=always` / `--color=never`.
- `src/output/events.rs`
  - Change `output_mode` to accept separate `color_enabled` and `unicode_enabled` values instead of `no_color`.
- `src/output/renderers/rich.rs`
  - Likely no core change; ensure style fields are consumed separately.
- `src/output/renderers/mod.rs`
  - Verify unicode/ascii mark selection uses `style.unicode` only.
- `README.md`
  - Add `--color` docs and note `NO_COLOR` scope.
- `docs/features/commands-and-interfaces.md`
  - Around line 32: add CLI flag docs.
- `docs/features/configuration.md`
  - Around lines 37-41 and 285: update `no_color` / `NO_COLOR` behavior.

Details:

- Define `ColorChoice` near CLI args or shared config module:
  - variants `Auto`, `Always`, `Never` with clap values `auto|always|never`.
- Resolution precedence:
  1. CLI `--color` if present.
  2. `settings.no_color` if true -> color disabled.
  3. `NO_COLOR` present -> color disabled.
  4. Auto default -> color enabled only when stdout is TTY.
- `--color=always` forces ANSI color even for non-TTY output.
- `--color=never` disables ANSI color regardless of TTY and settings/env.
- Unicode resolution:
  - Keep unicode independent from `NO_COLOR` and `--color=never`.
  - Use TTY capability as selected by implementation. Minimum accepted: `unicode_enabled = stdout_is_tty`.
  - Do not derive unicode from `settings.no_color` or `NO_COLOR`.
- Line editor resolution:
  - `use_line_editor = stdin_is_tty && stdout_is_tty`.
  - Do not gate on color/no-color.
- Compatibility choice for `EffectiveConfig`:
  - Prefer adding `pub color_enabled: bool` and `pub unicode_enabled: bool` while temporarily keeping `pub no_color: bool` only if many callers/tests require it.
  - If keeping `no_color`, define it as compatibility alias for `!color_enabled` and remove uses where possible; delete if dead after migration.
- Update `output_mode` call sites to pass two booleans. Renderer already accepts separate `RichStyle` fields.
- Update print-mode sink construction too. `--color=always` cannot work for piped/non-TTY output if print mode keeps `OutputMode::Plain`; route resolved `OutputMode::Rich(RichStyle { color: true, unicode: ... })` through `CliOutputSink::with_mode` or equivalent.

Why: `NO_COLOR` is color-only convention; current coupling disables unicode symbols and interactive editing unexpectedly.

Acceptance criteria:

- Help output includes `--color <auto|always|never>`.
- `NO_COLOR=1` disables ANSI color but does not disable unicode when TTY and does not disable line editor.
- `--color=never` disables ANSI color even when TTY.
- `--color=always` emits ANSI color even when stdout is not TTY.
- Unicode selection no longer depends on `NO_COLOR` or `settings.no_color`.
- Line editor starts when stdin/stdout are TTY regardless of `NO_COLOR`.
- Docs describe precedence and decoupling.

Guardrails:

- Do not add new settings fields unless needed; existing `settings.no_color` remains config-level color disable input.
- Do not change non-interactive prompt/session behavior beyond style booleans.
- Do not force unicode in non-TTY output unless existing renderer behavior already did so.
- Do not couple color choice to provider/tool execution.

Verification:

- Add focused tests for color resolution precedence if config/CLI tests exist.
- Add/update output-mode tests to assert `RichStyle { color, unicode }` can differ.
- Manual help check: `cargo run --bin magi-code -- --help` shows `--color` values.
- Manual non-TTY checks: `magi-code --color=always --print <prompt> | cat` contains ANSI escapes; `magi-code --color=never --print <prompt> | cat` contains no ANSI escapes.

### 6. Update README and feature docs coherently

What: Document all user-visible contract changes in shipped docs.

Where:

- `README.md`
  - MC_HOME/default config path wording near line 124.
  - CLI options section: `--color <auto|always|never>`.
  - Exit-code section/table: 0 success, 1 runtime/provider/tool/general failure, 2 usage/config/launch-validation failure.
  - NO_COLOR/config wording if README mentions no-color behavior.
- `docs/features/commands-and-interfaces.md`
  - Add `--color` flag behavior and exit-code taxonomy if command docs include flags/status.
- `docs/features/configuration.md`
  - Update `no_color`/`NO_COLOR` lines around 37-41 and 285 to color-only behavior and MC_HOME-aware config location if present.

Details:

- Keep docs concise and aligned with actual shipped behavior after code changes.
- Mention precedence exactly: `--color` > `settings.no_color` > `NO_COLOR` > auto TTY detection.
- State `NO_COLOR` disables ANSI color only; it no longer disables unicode marks or line editor.

Why: User-visible flags, config path behavior, and exit codes need README/features updates per repo conventions.

Acceptance criteria:

- README includes MC_HOME override path behavior.
- README includes exit-code taxonomy.
- README/help docs include `--color` values and precedence.
- Feature docs match README and implementation.

Guardrails:

- Do not document behavior before implementation verification confirms it.
- Do not include secrets or local absolute user paths except examples with placeholders.

Verification:

- Read docs after edit and compare against `cargo run --bin magi-code -- --help`.

### 7. Remove dead code and stale imports after migration

What: Clean fallout from visibility, error type, and style field changes.

Where:

- Any files touched above.
- Likely stale imports in `src/config/mod.rs`, `src/cli/mod.rs`, `src/cli/interactive.rs`, `src/cli/print.rs`, `src/cli/output.rs`, `src/output/events.rs`, tests.

Details:

- Remove unused `no_color` helpers if fully replaced.
- Remove unused public re-exports after narrowing.
- Keep only one error classification path; avoid parallel unused helper functions.

Why: Dead code is part of completion criteria and prevents clippy failures.

Acceptance criteria:

- `cargo check` has no unused item/import warnings that become clippy failures.
- `cargo clippy -- -D warnings` passes.

Guardrails:

- Do not delete files without reference checks.
- Do not remove public settings field types embedded in `Settings`.

Verification:

- `cargo clippy -- -D warnings`.

## Final Verification Matrix

Run from repository root:

```bash
cargo fmt --check
cargo check
cargo test --quiet
cargo clippy -- -D warnings
cargo run --bin magi-code -- --help
```

Manual/targeted checks:

- Help output contains `--color <auto|always|never>`.
- Exit code checks:
  - `cargo run --bin magi-code -- --help; echo $?` -> 0.
  - `cargo run --bin magi-code -- --definitely-not-a-flag; echo $?` -> 2.
  - One launch-validation failure from `src/cli/validation.rs` exits 2.
- With temporary `MC_HOME`, missing auth/provider/model errors display paths under that `MC_HOME`.
- `NO_COLOR=1` disables ANSI color only; unicode and line editor remain TTY-gated.
- `--color=always` emits color for non-TTY print output; `--color=never` suppresses ANSI color.

## Risk Notes

- Exit-code classification risk: broad `anyhow` conversions can accidentally erase usage/runtime distinction. Keep typed boundary close to validation and binary mapping.
- Public API trim risk: external users without in-repo evidence may break. Issue explicitly authorizes SemVer narrowing; keep `run_from_env`, `McPaths`, `Settings`, and field types stable.
- Color decoupling risk: print mode currently hard-codes plain output, so implementation must update `src/cli/print.rs` / `src/cli/output.rs` as well as interactive output; tests may also assume `no_color` disables unicode.
- MC_HOME path risk: formatting `PathBuf` in snapshots may be platform-sensitive. Use temp dirs and contains/assert suffixes where exact absolute path is unstable.

## Ready For Implementation

YES
