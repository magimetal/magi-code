# PRD-0055: Prompt Template Interpolation Variables

- **Status:** Completed
- **Date:** 2026-05-31
- **Author:** Magi Metal
- **Related:** [Issue #41](https://github.com/magimetal/magi-code/issues/41), [PRD-0018](0018-runtime-prompt-template-files.md), [ADR-0013](../adr/0013-runtime-markdown-prompt-templates.md)
- **Supersedes:** N/A

## Problem Statement

magi-code prompt templates currently let users override markdown fragments, but the runtime interpolation surface is too narrow for environment-aware prompt copy. Existing system prompt fragments can inject generated tool and skill lists, while unknown variables intentionally fail fast. Users who customize `~/.mc/prompts/system.md` cannot reference basic runtime facts such as whether ripgrep exists, what operating system is running, or which terminal environment is active without hardcoding stale local prose.

Users need a small documented set of injectable prompt-template variables that render human-readable runtime facts while preserving strict unknown-variable diagnostics. This keeps prompt templates useful across machines without turning the renderer into a general templating language.

## User Stories

- As a magi-code user, I want `{{has_ripgrep}}` in a prompt template to render whether ripgrep is available so that tool guidance can match the current machine.
- As a magi-code user, I want `{{operating_system}}` to render the current operating system so that system prompt guidance can avoid hardcoded platform assumptions.
- As a magi-code user, I want `{{terminal_environment}}` to render a concise terminal summary so that prompt copy can account for the active terminal context.
- As a maintainer, I want unsupported variables to continue failing with actionable diagnostics so that prompt template typos do not silently corrupt provider instructions.
- As a documentation reader, I want the full supported variable list and output semantics in user-facing docs so that custom templates are predictable.

## Scope

### In Scope

- Add support for these exact new prompt-template variables: `{{has_ripgrep}}`, `{{operating_system}}`, and `{{terminal_environment}}`.
- Preserve existing supported variables: `{{TOOLS_LIST}}`, `{{SKILLS_LIST}}`, and `{{LIST_SUBAGENTS}}` where those variables are currently valid.
- Render each new variable as concise human-readable text, not JSON, shell syntax, or raw debug structs.
- Keep variable names case-sensitive and exact; whitespace inside braces remains invalid unless implementation explicitly updates all documented variable syntax and tests.
- Keep unknown variables and malformed `{{...}}` syntax as deterministic errors that name the fragment and unsupported token.
- Make runtime fact collection bounded, local, and non-secret: no provider calls, no credential reads, no broad environment dumps.
- Make `{{has_ripgrep}}` detect whether `rg`/ripgrep is available on the current execution path and render a clear available/unavailable phrase.
- Make `{{operating_system}}` derive from the current runtime OS and render a stable friendly name such as `macOS`, `Linux`, `Windows`, or a documented fallback for other Rust target OS values.
- Make `{{terminal_environment}}` render a bounded summary from non-secret terminal indicators such as `TERM_PROGRAM`, `TERM`, and `COLORTERM`, with a documented unknown/unspecified fallback when indicators are absent.
- Apply support to user-overridable runtime prompt fragments that participate in system prompt assembly and to bundled fragments if they choose to use the variables.
- Update `README.md` and `docs/features/instructions-prompts-skills-and-agents.md` to document variable names, where they are valid, example rendered meanings, and strict unknown-variable behavior.
- Add focused automated verification for successful interpolation, strict error handling, docs-visible variable list, and representative runtime fact fallbacks.

### Out of Scope

- Adding loops, conditionals, includes, filters, function calls, expressions, defaults, escaping rules beyond existing literal markdown behavior, or a general-purpose templating engine.
- Supporting arbitrary environment-variable interpolation such as `{{ENV:NAME}}` or exposing full process environment contents.
- Changing prompt fragment lookup precedence, `MC_HOME` behavior, bundled/user override paths, or dynamic `AGENTS.md` instruction discovery order.
- Changing provider request schemas, tool execution permissions, session replay semantics, context cache architecture, or token budget policy beyond natural changes caused by rendered prompt text.
- Adding a prompt editor UI, slash command, TUI settings screen, or live template reload behavior.
- Changing subagent identity profile semantics except where existing prompt-template rendering already includes subagent prompt fragments.
- Creating a new ADR unless implementation introduces a broader templating engine, persistent environment registry, new provider/session architecture, or other architectural change beyond this PRD.

## Acceptance Criteria

- [ ] `{{has_ripgrep}}` renders successfully in a supported prompt template fragment and reports whether `rg` is available on the current process path using documented human-readable text.
- [ ] `{{operating_system}}` renders successfully in a supported prompt template fragment using a stable friendly name for known OS values and a documented fallback for unknown target OS values.
- [ ] `{{terminal_environment}}` renders successfully in a supported prompt template fragment using only bounded non-secret terminal indicators and a documented fallback when no terminal indicators are present.
- [ ] Existing `{{TOOLS_LIST}}`, `{{SKILLS_LIST}}`, and `{{LIST_SUBAGENTS}}` behavior remains unchanged in fragments where each variable is currently valid.
- [ ] Variable matching remains exact and case-sensitive; mistyped variants such as `{{HAS_RIPGREP}}`, `{{has_ripgrep }}`, and `{{ terminal_environment }}` fail with actionable diagnostics unless the implementation intentionally documents and tests a changed syntax rule.
- [ ] Unsupported variables still fail fast with deterministic errors that include the fragment name, offending token, and the supported variable list for that renderer.
- [ ] Malformed template syntax such as missing closing braces or stray closing braces still fails with deterministic actionable diagnostics.
- [ ] Runtime fact collection is local and bounded: no provider/network calls, no credential file reads, no full environment dump, and no unbounded command output.
- [ ] The rendered system prompt changes when these variables render different runtime facts, preserving prompt-sensitive cache behavior rather than reusing stale prompt text.
- [ ] Classic interactive shell, one-shot/print mode, Mission Control TUI, and subagent system-prompt construction receive equivalent rendered variable behavior when they use equivalent prompt fragments and runtime context.
- [ ] User-facing docs list all supported prompt-template variables, including the new lowercase runtime fact variables and existing uppercase list variables, with examples and strict error behavior.
- [ ] Automated tests cover successful rendering of each new variable, unavailable/fallback cases where feasible, strict unknown-variable errors, malformed syntax errors, and unchanged existing variable behavior.
- [ ] No public crate export, new binary target, credential storage, or user-visible command is added for this feature.

## Technical Surface

- **Prompt rendering (`src/agent/prompt.rs`):** Extend the current strict renderer/value model with runtime fact values while preserving exact token validation, fragment-specific diagnostics, and prompt assembly order.
- **Subagent prompt rendering (`src/subagents/profiles.rs`):** Preserve `{{LIST_SUBAGENTS}}` behavior and align supported-variable diagnostics if shared runtime fact variables become valid for subagent prompt fragments.
- **Runtime fact collection (`src/agent/prompt.rs` or crate-private helper):** Detect ripgrep availability, OS name, and terminal indicators through bounded local process/runtime state only.
- **Bundled prompt templates (`prompts/*.md`):** May reference new variables where product prompt copy benefits; no template must hardcode machine-specific facts.
- **User docs (`README.md`, `docs/features/instructions-prompts-skills-and-agents.md`):** Document fragment paths, supported variables, example output meanings, and strict unknown-variable failure behavior.
- **Tests (`src/agent/prompt.rs` tests and related subagent tests if touched):** Cover variable rendering, fallbacks, strict syntax, and existing variable preservation.
- **Related ADRs:** [ADR-0013](../adr/0013-runtime-markdown-prompt-templates.md). No new ADR is expected if implementation stays within the existing runtime markdown template architecture.

## UX Notes

- Prompt-template variables are advanced customization tools. Documentation should be explicit, compact, and example-driven.
- New runtime facts should read like prose inside a system prompt. Example intent: `{{has_ripgrep}}` should produce text like `ripgrep is available` or `ripgrep is not available`, not `true`/`false` unless docs choose that exact contract.
- Terminal environment output must avoid dumping arbitrary environment data. Include only a small allowlist and omit missing values cleanly.
- Unknown variables should remain loud. Silent empty-string replacement would make typos expensive. Space robots dislike expensive typos.

## Open Questions

- Should `{{terminal_environment}}` output include the login shell (`SHELL`) or stay limited to terminal display variables (`TERM_PROGRAM`, `TERM`, `COLORTERM`) to reduce incidental environment exposure?
- Should bundled `prompts/system.md` immediately use all three new variables, or should the first implementation only make them available to user overrides and docs examples?

## Completion Notes

Implementation review PASS confirmed delivery of the issue #41 prompt-template interpolation variables. `src/agent/prompt.rs` now renders `{{has_ripgrep}}`, `{{operating_system}}`, and `{{terminal_environment}}` through strict interpolation with bounded `rg --version` detection, stable OS naming, and allowlisted terminal environment indicators. Bundled `prompts/system.md` now uses the new System Information block, and README, feature docs, changelog, and tests document and verify the supported variable surface.

Verification reported by implementation and review included `cargo fmt --check`, `cargo check`, focused prompt/subagent tests, `cargo clippy -- -D warnings`, `cargo run --bin magi-code -- --help`, `git diff --check`, docs `rg` checks, and `cargo test -q`; review rerun passed. ADR-0013 remains related and unchanged because implementation stayed within the existing runtime markdown prompt-template architecture.

## Revision History

- 2026-05-31: Status changed from Active to Completed after implementation review PASS; delivered strict runtime prompt-template variables for ripgrep availability, operating system, and allowlisted terminal environment summary with bundled prompt/docs/changelog/test updates. ADR-0013 unchanged.
- 2026-05-31: Status changed from Draft to Active after plan review PASS; implementation committed to build.
- 2026-05-31: Draft created for issue #41 prompt-template interpolation variables.
