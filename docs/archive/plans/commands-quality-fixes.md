# Plan: `src/commands/` Quality Fixes

Observed: listed files show command runtime, slash command registry, model selection, provider config, shell/TUI logout paths. No cargo/build commands run per task constraint.

## Scope

- Target: quality fixes touching `src/commands/`, plus required model/config call-chain fixes.
- Out of scope: broad investigation, behavior redesign, cargo execution during planning.
- Verification commands listed for implementer only:
  - `cargo fmt --check`
  - `cargo check`
  - `cargo test`
  - `cargo clippy -- -D warnings`

## Execution Order

### Group A — model catalog + config together

#### 1. F2 — Use typed/error-preserving result for model switching

- Files touched:
  - `src/model_catalog.rs:878-882`
  - `src/commands/runtime.rs:18-19`
- Exact change:
  - Change `switch_model` return from `Result<(String, Option<String>), String>` to `anyhow::Result<(String, String, Option<String>)>`.
  - Remove `.map_err(|error| error.to_string())?` conversions inside `switch_model`; use `?` directly where source error already implements `Error`.
  - For custom validation strings, return `anyhow::bail!(...)` or `Err(anyhow::anyhow!(...))`.
  - In `switch_model_selection`, remove `.map_err(|error| anyhow::anyhow!(error))?`; use `?` naturally.
- Why:
  - Avoids erasing error type/context into `String` and removes redundant runtime conversion.
- Acceptance criteria:
  - `switch_model` no longer returns `String` error.
  - `switch_model_selection` calls `crate::model_catalog::switch_model(...)?` without wrapping string errors.
- Guardrails:
  - Do not change catalog lookup rules or persisted selected-model behavior.
  - Do not broaden provider auth routing.
- Verification:
  - `cargo fmt --check`
  - `cargo check`
  - `cargo test`
  - `cargo clippy -- -D warnings`

#### 2. F1 — Return provider from `switch_model`; stop re-parsing in runtime

- Files touched:
  - `src/model_catalog.rs:878-950`
  - `src/commands/runtime.rs:18-27`
- Exact change:
  - Return provider alongside model from `switch_model`: `(provider, model, notice)`.
  - At end of `switch_model`, return `Ok((model_id.provider().to_string(), model_id.model().to_string(), notice))`.
  - In `switch_model_selection`, destructure returned tuple:
    - `let (provider, model, notice) = crate::model_catalog::switch_model(...)?;`
  - Delete second `ModelId::parse(model_id)` block from `src/commands/runtime.rs:20-24`.
- Why:
  - `switch_model` already parses and validates provider/model. Re-parsing in caller duplicates logic and can drift.
- Acceptance criteria:
  - `switch_model_selection` uses provider returned by `switch_model`.
  - No `ModelId::parse(model_id)` remains in `switch_model_selection`.
- Guardrails:
  - Keep `ModelSwitchResult { provider, model, notice }` shape unchanged for shell/TUI callers.
- Verification:
  - `cargo fmt --check`
  - `cargo check`
  - `cargo test`
  - `cargo clippy -- -D warnings`

#### 3. F3 — Borrow `McPaths` in effective provider reload

- Files touched:
  - `src/config/mod.rs:177-183`
  - `src/commands/runtime.rs:53-54`
- Exact change:
  - Change signature to `pub fn load_effective_provider_selection(paths: &McPaths, provider: &str, model: &str) -> anyhow::Result<EffectiveConfig>`.
  - Keep internal reads as `read_settings(paths)?` and `read_auth(paths)?`.
  - When constructing `EffectiveConfig`, set `paths: paths.clone()` because config owns paths.
  - Update runtime call from `load_effective_provider_selection(config.paths.clone(), provider, model)?` to `load_effective_provider_selection(&config.paths, provider, model)?`.
  - Update existing tests/callers to pass `&paths`.
- Why:
  - Avoids caller clone at `src/commands/runtime.rs:54`; ownership clone stays where `EffectiveConfig` needs it.
- Acceptance criteria:
  - Function accepts `&McPaths`.
  - Runtime caller no longer clones `config.paths` before calling.
- Guardrails:
  - Do not change `EffectiveConfig` ownership model.
- Verification:
  - `cargo fmt --check`
  - `cargo check`
  - `cargo test`
  - `cargo clippy -- -D warnings`

### Group B — `src/commands/` focused fixes

#### 4. F4 — Unify logout behavior on strict removal path

- Files touched:
  - `src/tui/controller/app.rs:1365-1367`
  - `src/commands/runtime.rs:111-130`
- Exact change:
  - Change TUI logout removal call to `remove_logout_target(&self.config.paths, provider_id)`.
  - Remove old lenient logout helper from `src/commands/runtime.rs` after confirming no remaining code references.
- Why:
  - Shell already uses strict `remove_logout_target` at `src/shell/mod.rs:541`; TUI should match shell behavior.
- Acceptance criteria:
  - Shell and TUI call same strict logout function.
  - Old lenient logout helper symbol has no remaining references and is deleted.
- Guardrails:
  - Do not change `LogoutRemoval` variants or messages unless required by compile errors.
  - Do not silently ignore settings read errors in logout flow.
- Verification:
  - `cargo fmt --check`
  - `cargo check`
  - `cargo test`
  - `cargo clippy -- -D warnings`

#### 5. F5 — Flatten `CommandKind` out of `SlashCommand`

- Files touched:
  - `src/commands/mod.rs:68-78`
  - `src/commands/mod.rs:104-111`
  - `src/commands/mod.rs:137-147`
  - command registry tests in `src/commands/mod.rs`
- Exact change:
  - Delete `CommandKind` enum.
  - Change `SlashCommand` field from `pub kind: CommandKind` to `pub command: BuiltInCommand`.
  - In `parse_slash_command`, replace `match commands.get(token).map(|command| &command.kind)` with direct `match commands.get(token).map(|slash| slash.command)`.
  - In `insert_builtin`, store `command` directly.
  - Update tests from `Some(&CommandKind::BuiltIn(...))` to `Some(BuiltInCommand::...)` or equivalent direct assertions.
- Why:
  - Current enum has one variant and no demonstrated extension point. Flattening removes dead abstraction without adding `#[allow(dead_code)]`.
- Acceptance criteria:
  - No `CommandKind` type remains.
  - Slash command parsing behavior stays identical.
- Guardrails:
  - Do not add replacement abstraction.
  - Do not add `#[allow(dead_code)]`.
- Verification:
  - `cargo fmt --check`
  - `cargo check`
  - `cargo test`
  - `cargo clippy -- -D warnings`

#### 6. F7 — Fix `clippy::map_unwrap_or`

- Files touched:
  - `src/commands/mod.rs:115-118`
- Exact change:
  - Replace:
    - `.map(|(token, arg)| (token, Some(arg.trim()).filter(|arg| !arg.is_empty())))`
    - `.unwrap_or((input, None))`
  - With:
    - `.map_or((input, None), |(token, arg)| (token, Some(arg.trim()).filter(|arg| !arg.is_empty())))`
- Why:
  - Satisfies clippy lint with same behavior and less chaining.
- Acceptance criteria:
  - `split_slash_command` no longer uses `.map(...).unwrap_or(...)`.
  - Parser tests still pass.
- Guardrails:
  - Preserve whitespace splitting and empty-argument filtering exactly.
- Verification:
  - `cargo fmt --check`
  - `cargo check`
  - `cargo test`
  - `cargo clippy -- -D warnings`

#### 7. F6 — Explicitly defer pedantic mismatch concern

- Files touched:
  - none required
- Exact change:
  - Leave as-is.
- Why:
  - Inferred: mismatch concern is pedantic; compile-time checks catch actual enum/signature mismatch after F5 flattening.
- Acceptance criteria:
  - No code change made solely for F6.
  - Implementation notes mention F6 deferred intentionally.
- Guardrails:
  - Do not add comments or abstractions just to document impossible compile-time mismatch.
- Verification:
  - `cargo fmt --check`
  - `cargo check`
  - `cargo test`
  - `cargo clippy -- -D warnings`

## Risks / Unknowns

- Observed: `load_effective_provider_selection` has test callers beyond runtime; implementer must update them to borrow `&paths`.
- Observed: TUI lenient logout call exists at `src/tui/controller/app.rs:1365`; shell strict call exists at `src/shell/mod.rs:541`.
- Unknown: no build/test run performed during planning by explicit instruction.

## Ready For Implementation

YES
