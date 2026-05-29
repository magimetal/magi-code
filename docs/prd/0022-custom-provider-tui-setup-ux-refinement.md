# PRD-0022: Custom Provider TUI Setup UX Refinement

- **Status:** Completed
- **Date:** 2026-05-19
- **Author:** Magi Metal
- **Related:** [PRD-0021](0021-custom-provider-login-and-multi-provider-model-selection.md), [ADR-0014](../adr/0014-configurable-custom-openai-compatible-providers.md), [ADR-0015](../adr/0015-optional-auth-for-custom-openai-compatible-providers.md)
- **Supersedes:** N/A

## Problem Statement

The custom provider flow delivered in PRD-0021 works, but the Mission Control TUI setup experience is difficult to read and awkward to complete. The current modal relies on dense white-text instructions and a pipe-delimited single-line input, which makes the expected format hard to parse and forces users to type separator syntax that has nothing to do with their provider configuration.

Users configuring OpenAI-compatible custom providers need a guided setup flow that feels like a normal TUI interaction: one clear prompt at a time, readable formatting, automatic provider ID derivation from a human label, and an API-key environment-variable step that can be skipped for providers that do not require API keys.

## User Stories

- As a Mission Control TUI user, I want custom provider setup to ask for one field at a time so that I do not need to learn or type a pipe-delimited format.
- As a user configuring a provider, I want to enter a readable provider label so that Magi-code can derive a stable provider ID for me.
- As a user configuring a local or unauthenticated OpenAI-compatible endpoint, I want to leave the API-key environment-variable field blank so that I can use providers that do not require authentication.
- As a user, I want setup instructions and validation errors to be visually structured so that I can understand what is being asked and how to fix mistakes.
- As a maintainer, I want this refinement to preserve the PRD-0021 non-secret custom provider model while improving only the TUI setup UX and optional-auth behavior.

## Scope

### In Scope

- Replace the Mission Control TUI custom-provider pipe-delimited setup input with a multi-step modal flow.
- Step 1 collects a provider display label and derives a provider ID from that label.
- Step 2 collects the provider base URL.
- Step 3 collects the API-key environment-variable name and allows an empty value when the provider does not require an API key.
- Improve modal readability with clear field labels, step progress, concise helper text, and structured validation/error messaging.
- Show the derived provider ID before saving and require duplicate/replacement handling to remain explicit.
- Persist custom provider definitions without secret values; an omitted API-key environment-variable name means no API key is required for that provider.
- Keep validation for base URLs, provider ID safety, reserved provider IDs, duplicate provider IDs, and environment-variable names when an environment-variable name is provided.
- Update user-facing documentation for the TUI custom-provider setup flow and optional API-key behavior.
- Add focused automated coverage for multi-step state transitions, provider ID derivation, optional API-key configuration, validation, duplicate handling, persistence, and secret redaction where practical.

### Out of Scope

- Reworking the classic non-TUI custom provider setup flow unless shared validation or documentation needs a small consistency update.
- Storing API-key values in configuration, auth files, logs, transcripts, caches, docs examples, or tests.
- Adding OAuth, browser login, token refresh, account linking, or non-OpenAI-compatible provider protocols for custom providers.
- Changing `/model` multi-provider aggregation, model catalog caching, or provider-qualified model selection beyond what is required to support providers with no API key.
- Removing or rewriting the completed PRD-0021 implementation scope.
- Adding a full provider-management UI for editing, deleting, sorting, or testing configured providers.

## Acceptance Criteria

- [x] In Mission Control TUI, selecting `/login` → `Custom Provider` opens a readable multi-step setup modal instead of asking for a pipe-delimited input string.
- [x] The modal presents one active field at a time in this order: provider label, base URL, API-key environment-variable name.
- [x] Pressing Enter with a valid provider label advances to the base URL step and derives a provider ID from the label without requiring the user to type the ID directly.
- [x] The derived provider ID is slug-like, stable, safe for provider-qualified model IDs and cache/config keys, and cannot collide with reserved built-in provider IDs.
- [x] If two labels derive to the same provider ID, the setup flow uses the existing explicit duplicate/replacement confirmation behavior before overwriting any provider definition.
- [x] Pressing Enter with a valid base URL advances to the API-key environment-variable step; invalid base URLs keep focus on the field and show an actionable error.
- [x] Pressing Enter on an empty API-key environment-variable step is accepted and saves the provider as not requiring an API key.
- [x] Pressing Enter with a non-empty API-key environment-variable value validates it as an environment-variable name, not a secret value, before saving.
- [x] Persisted custom provider configuration contains the label, derived provider ID, base URL, and either a validated environment-variable name or an explicit no-API-key-required representation; it never contains an API-key value.
- [x] Runtime requests for a custom provider with no API-key environment variable do not fail with a missing-environment-variable diagnostic solely because the field was left blank.
- [x] Runtime requests for a custom provider with an environment-variable name preserve PRD-0021 behavior: read the named variable at runtime and report missing credentials without exposing secret values.
- [x] The modal uses readable formatting: clear title, step indicator, active field label, helper text, current value preview where appropriate, validation error area, and save/cancel affordances.
- [x] The modal copy avoids instructing users to type pipes or any delimiter syntax.
- [x] Cancel/back behavior is explicit and does not persist partial provider definitions unless the user completes and confirms the setup.
- [x] Successful setup displays a concise confirmation that includes the provider label, derived provider ID, and whether an API key environment variable is required.
- [x] User-facing documentation explains the new TUI multi-step setup flow, provider ID derivation from label, base URL expectations, optional API-key environment-variable behavior, and secret-handling guarantees.
- [x] Automated verification covers representative TUI state transitions, label-to-ID derivation, optional blank API-key env var handling, provided env-var validation, persistence shape, duplicate ID handling, and redaction/no-secret persistence.

## Technical Surface

- **Mission Control TUI (`src/tui/mod.rs`, `src/tui/state/mod.rs`, `src/tui/input/mod.rs`, `src/tui/input/keybindings.rs`, `src/tui/render/mod.rs`, related modal/render modules):** Replace the single-field pipe-delimited custom-provider setup modal with step-based state, rendering, navigation, validation, cancel/back handling, and confirmation messaging.
- **Custom provider setup/login (`src/login.rs`, `src/commands/mod.rs`, TUI command dispatch):** Preserve `/login` command routing while adapting TUI custom-provider setup to submit structured values from the multi-step modal.
- **Config/provider registry (`src/config/`, `src/providers/`):** Support custom provider definitions whose API-key environment-variable field is optional while preserving non-secret persistence and runtime secret redaction.
- **Validation helpers:** Reuse or centralize provider ID derivation, reserved ID checks, base URL validation, and optional environment-variable-name validation so TUI behavior matches persisted config rules.
- **Docs (`README.md` or existing command/provider docs, `docs/prd/README.md`):** Document PRD-0022 now and update user-facing setup documentation during implementation.
- **Tests (`tests/`, module-local Rust tests under TUI/login/config/providers as appropriate):** Cover multi-step flow state, validation, persistence, optional auth, duplicate handling, and redaction.
- **Related ADRs:** [ADR-0014](../adr/0014-configurable-custom-openai-compatible-providers.md) remains the relevant architecture decision for durable custom provider registry and env-var-backed auth. A new ADR is not expected unless implementation changes the provider registry/auth architecture beyond optional API-key behavior.

## UX Notes

- The modal should read like a short form, not a protocol string.
- Suggested title: `Set up custom provider`.
- Suggested step labels: `1/3 Provider label`, `2/3 Base URL`, `3/3 API key environment variable`.
- The API-key step should make optionality explicit: `Optional. Leave blank if this provider does not require an API key.`
- The setup flow should preview the derived provider ID after the label is accepted, for example: `Provider ID: local-llama`.
- Validation errors should appear near the active field and explain the fix in one sentence.
- Confirmation should tell the user the next step: run `/model` to choose a model, and export the named environment variable only if one was provided.
- Avoid all pipe examples in the TUI flow. Pipes are for plumbing. Users are not plumbing.

## Implementation Summary

Completed implementation delivered the Mission Control TUI custom-provider setup as a guided multi-step modal: provider label, base URL, then optional API-key environment-variable name. Provider IDs are derived from labels and shown in the flow, readable step formatting replaces delimiter-based instructions, and existing duplicate/replacement confirmation behavior remains explicit before overwriting a derived provider ID.

The optional-auth path accepts a blank API-key environment-variable field for no-auth providers. No-auth custom provider requests omit the `Authorization` header and do not fall back to ambient credentials; env-var-backed custom providers continue to read only the configured variable at runtime with redacted missing-credential diagnostics. Shell-facing behavior and status/success copy were kept consistent, with confirmation text indicating the provider label, derived provider ID, and whether an API-key environment variable is required.

User-facing README coverage and automated tests were updated for the multi-step TUI setup flow, label-derived provider IDs, optional blank/no-auth configuration, env-var validation, persistence shape, duplicate confirmation, and secret redaction/no-secret persistence guarantees.

## Open Questions

- Resolved for v1: provider IDs are derived from the label rather than directly edited by the user.
- Resolved for v1: blank API-key environment-variable input is allowed for all custom provider base URLs without adding a remote-HTTPS warning.
- Resolved for v1: modal navigation follows the implemented TUI conventions for the custom-provider setup flow.

## Revision History

- 2026-05-19: Marked Completed after implementation review PASS; delivered multi-step TUI setup, label-derived provider IDs, readable modal formatting, optional blank API-key env var/no-auth behavior with no authorization fallback, shell/status/success copy consistency, duplicate confirmation preservation, README updates, and automated tests. Verification passed: `cargo fmt --check`, `cargo check`, `cargo test` (497 lib + 1 integration), and `cargo clippy -- -D warnings`.
- 2026-05-19: Marked Active after plan review PASS; implementation ready to proceed.
- 2026-05-19: Draft created for TUI custom-provider setup UX refinement and optional API-key environment-variable behavior.
