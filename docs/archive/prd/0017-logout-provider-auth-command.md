# PRD-0017: Logout Provider Auth Command

- **Status:** Completed
- **Date:** 2026-05-19
- **Author:** Magi Metal
- **Related:** [PRD-0001](0001-magi-code-cli-coding-agent-mvp.md), [PRD-0013](0013-slash-command-parity-clean-slate.md), [PRD-0016](0016-login-command-and-openai-codex-chatgpt-oauth.md), [ADR-0002](../adr/0002-use-mc-for-configuration-and-caches.md), [ADR-0006](../adr/0006-separate-openai-api-key-and-codex-oauth-transports.md), [ADR-0007](../adr/0007-opt-in-ratatui-mission-control-tui.md), [ADR-0008](../adr/0008-settings-json-covers-non-secret-environment-configuration.md), [ADR-0012](../adr/0012-openai-codex-oauth-callback-and-token-lifecycle.md)
- **Supersedes:** N/A

## Problem Statement

Magi-code now supports `/login` for provider-keyed authentication, but users do not have an equivalent first-class way to remove stored provider auth from the interactive command surface. Removing credentials manually from `~/.mc/auth.json` is error-prone, hard to discover, and unsafe for users who want to disconnect a provider, recover from a bad auth state, or prepare an isolated environment without exposing or editing credential material by hand.

Users need a `/logout` command that mirrors `/login` command discoverability and provider-selection behavior while doing one bounded job: remove the selected provider's local auth record from the resolved Magi-code credential store without leaking secrets or changing unrelated configuration.

## User Stories

- As a Magi-code user, I want to run `/logout` and choose a provider so that I can remove that provider's stored auth without manually editing `auth.json`.
- As a classic interactive CLI user, I want `/logout openai-codex` or an equivalent listed provider flow so that I can remove auth from the shell with clear confirmation.
- As a Mission Control TUI user, I want `/logout` to open a provider picker like `/login` so that auth removal is discoverable and consistent across interactive surfaces.
- As a security-conscious user, I want logout diagnostics, docs, tests, and UI state to avoid printing tokens, refresh tokens, auth codes, account ids, bearer headers, raw auth records, or credential file contents.
- As a maintainer, I want `/logout` to reuse the provider metadata/status model introduced for `/login` where practical so that future providers can add logout support without redesigning command parsing or UI state.

## Scope

### In Scope

- Add `/logout` as a user-facing slash command in the same interactive surfaces that support `/login`: classic interactive CLI and Mission Control TUI.
- Make `/logout` discoverable anywhere slash-command help/autocomplete lists `/login`, including command registry listings, TUI suggestions, README command documentation, and relevant diagnostics.
- Provide provider selection for logout using the same provider identity vocabulary as `/login`; v1 must include OpenAI Codex (`openai-codex`) because it is the currently implemented provider-keyed OAuth login path.
- Show each logout-capable provider with a non-secret status such as `configured`, `not configured`, `expired`, or `needs re-login` where that status already exists or can be safely derived.
- In classic interactive CLI, support a direct provider argument such as `/logout openai-codex`; when no provider is supplied, list selectable/logout-capable providers and usage without submitting command text to the model provider.
- In Mission Control TUI, `/logout` opens a modal provider picker with keyboard navigation, selection, confirmation/cancellation affordances, and bounded scroll behavior for longer future provider lists.
- Require an explicit selection and a non-surprising confirmation before deleting an existing credential record from the resolved `~/.mc/auth.json` path or `$MC_HOME/auth.json` path.
- Remove only the selected provider's local credential record, preserving unrelated provider auth records, `settings.json`, selected model, session id, transcripts, tool state, active working directory, caches, and non-secret configuration.
- Treat logout of an unconfigured provider as a safe no-op with an actionable message, not an error that mutates files.
- Provide cancellation/no-op behavior that returns to the same interactive session and does not change credential files, settings, transcripts, prompt contents beyond normal command handling, or provider state.
- Use existing private/atomic persistence conventions for auth-file writes and preserve existing owner-only permission expectations where supported.
- Surface success, no-op, cancellation, malformed provider, read/write failure, unsafe auth-file, and unsupported-provider diagnostics without exposing credential material.
- Update README or equivalent user-facing docs when implemented to explain `/logout`, provider selection, credential store effects, no remote account logout, and secret redaction expectations.
- Add focused automated tests for slash-command recognition, provider-list parity/discoverability, classic CLI direct provider handling, TUI modal select/cancel behavior, credential removal/preservation, `MC_HOME` pathing, no-op paths, redaction, and representative failure paths.

### Out of Scope

- Revoking tokens with a remote provider, signing the user out of ChatGPT/OpenAI in the browser, or invalidating a provider-side session; `/logout` only removes local Magi-code auth unless a future PRD explicitly adds remote revocation.
- Implementing OAuth logout for providers that do not already have supported Magi-code auth metadata/credential storage.
- Account switching, multi-account management, provider marketplace behavior, custom provider registration, or bulk logout of all providers.
- Changing `/login` OAuth behavior, token refresh behavior, model discovery, provider transport selection, or standard `openai` API-key semantics except where needed to share safe provider metadata/status display.
- Deleting `settings.json`, model catalog caches, JSONL sessions, transcripts, logs, README examples, or any non-auth state.
- Printing, logging, snapshotting, documenting, or storing raw credential file contents, OAuth tokens, refresh tokens, auth codes, account ids, bearer headers, JWT payloads, or credential-bearing URLs.
- Guaranteeing live provider smoke tests in default CI; credential-bearing live validation remains opt-in and must use placeholder-safe documentation.

## Acceptance Criteria

- [x] `/logout` is recognized as a first-class slash command in classic interactive CLI and Mission Control TUI and is never submitted to the model provider as prompt text.
- [x] Slash-command help, autocomplete/suggestions, README command docs, and command registry/provider docs expose `/logout` with wording and availability that matches `/login` parity for the same interactive surfaces.
- [x] Running `/logout` without a provider gives the user a provider-selection path: classic CLI lists supported providers/usage, and Mission Control TUI opens a provider picker modal.
- [x] Running `/logout openai-codex` in the classic interactive CLI attempts only OpenAI Codex local auth removal and rejects unknown providers with an actionable, secret-free diagnostic.
- [x] The TUI logout provider modal shows logout-capable providers, non-secret configured/unconfigured status, selection highlight, confirmation/cancel affordances, Up/Down navigation, Enter selection, Escape cancellation, and scroll behavior when the provider list exceeds the visible pane height.
- [x] If the selected provider has a stored credential record, confirmed logout removes only that provider's credential entry from the resolved auth store and preserves unrelated provider credentials, `settings.json`, selected model, sessions, transcripts, tool state, working directory, and caches.
- [x] If the selected provider is not configured, logout is a safe no-op with a clear message and no credential-file write unless the existing persistence layer requires a harmless normalization already covered by tests.
- [x] Cancelling before confirmation, pressing Escape in the TUI modal, or abandoning a classic CLI provider-selection flow returns control to the same session without modifying auth, settings, transcripts, model selection, or active provider state.
- [x] Auth-file writes use existing atomic/private persistence conventions, respect `MC_HOME`, preserve owner-only permissions where the platform supports them, and surface read/write/permission/symlink or unsafe-file failures without partial credential deletion.
- [x] Success and failure messages state provider identity and outcome without printing tokens, refresh tokens, auth codes, account ids, bearer headers, raw auth JSON, JWT payloads, or credential-bearing URLs.
- [x] After successful logout of `openai-codex`, subsequent OpenAI Codex provider readiness/model discovery requires re-login and surfaces the existing actionable `/login openai-codex` diagnostic rather than using stale in-memory credentials.
- [x] `/logout` does not alter standard `openai` API-key behavior, does not route API keys into `openai-codex`, and does not change `/login` re-auth semantics.
- [x] README or equivalent user-facing documentation explains `/logout`, provider selection, local-only credential removal, auth file location, cancellation/no-op behavior, and secret privacy expectations.
- [x] Automated verification covers command recognition/non-submission, provider-list parity with `/login`, classic direct provider handling, TUI modal select/cancel behavior, credential delete/preserve behavior, `MC_HOME` pathing, no-op paths, redaction, stale-readiness behavior after logout, and representative persistence failures.

## Technical Surface

- **Command registry and interactive shell (`src/commands/mod.rs`, `src/shell/mod.rs`, `src/cli/interactive.rs`):** Add `/logout` parsing/dispatch, direct provider argument handling, no-provider usage/list behavior, unknown-provider diagnostics, and provider non-submission guarantees.
- **Mission Control TUI (`src/tui/mod.rs`, `src/tui/state/mod.rs`, `src/tui/input/mod.rs`, `src/tui/input/keybindings.rs`, `src/tui/render/mod.rs`, related render modules):** Add display-only logout modal state, provider-list rendering, navigation, confirmation/cancellation, scroll behavior, status/toast messages, and handoff to auth removal without persisting TUI layout/focus state.
- **Auth/config (`src/config/mod.rs`, `~/.mc/auth.json`, `~/.mc/settings.json` behavior, `persistence` helpers):** Add or extend provider-keyed credential deletion paths, safe no-op reads, atomic/private writes, `MC_HOME` resolution, unrelated-record preservation, permission handling, and secret-safe diagnostics.
- **Providers (`src/providers/`, especially `src/providers/request.rs` and OpenAI Codex auth readiness paths):** Ensure post-logout readiness observes removed credentials and requires re-login without stale in-memory credential use.
- **Docs (`README.md`, `docs/prd/README.md`):** Document the new PRD now and update user-facing `/logout` command/auth behavior when implemented.
- **Tests (`tests/foundation.rs`, module-local Rust tests under commands/config/tui/providers as appropriate):** Cover command routing, provider metadata/list parity, modal reducer/state, auth deletion/preservation, `MC_HOME`, permission expectations where testable, redaction, no-op/cancel paths, and stale-readiness behavior.
- **Related ADRs:** [ADR-0002](../adr/0002-use-mc-for-configuration-and-caches.md), [ADR-0006](../adr/0006-separate-openai-api-key-and-codex-oauth-transports.md), [ADR-0007](../adr/0007-opt-in-ratatui-mission-control-tui.md), [ADR-0008](../adr/0008-settings-json-covers-non-secret-environment-configuration.md), [ADR-0012](../adr/0012-openai-codex-oauth-callback-and-token-lifecycle.md). No new ADR is required by this PRD unless implementation introduces a new architecture decision beyond local provider-keyed credential deletion.

## UX Notes

- `/logout` should feel like the inverse of `/login`: choose provider, confirm local auth removal, receive a terse outcome, and continue in the same session.
- Provider labels should match `/login` labels. OpenAI Codex should be displayed as `OpenAI Codex` with provider id `openai-codex` where an id is helpful.
- Status labels must stay non-secret: `configured`, `not configured`, `expired`, or `needs re-login` are acceptable; token snippets, account ids, email addresses from tokens, and raw credential metadata are not.
- A configured provider should require deliberate confirmation before deletion. The confirmation copy should make clear this is local Magi-code auth removal, not remote provider account logout.
- An unconfigured provider should not look catastrophic. Report that there is no local auth to remove and keep the session usable.
- Cancellation should be boring and reliable. No writes, no stale prompt surprises, no credential drama. Humanity has enough of that.

## Security & Privacy Notes

- `auth.json` is the only durable file this feature may mutate, and only for the selected provider's credential entry.
- Credential deletion must preserve unrelated auth records and avoid creating logs, transcripts, fixtures, snapshots, modal state, or docs examples containing raw credential material.
- Redaction must cover OAuth access tokens, refresh tokens, authorization codes, ID tokens, JWT payloads/claims, account ids, bearer headers, raw OAuth responses, auth file contents, and credential-bearing URLs.
- Tests must use placeholders or synthetic credential shapes only. No real API keys, OAuth tokens, account ids, auth codes, bearer headers, or copied callback output.
- In-memory provider readiness should not continue using a credential after confirmed logout in the same process.

## Implementation Summary

The `/logout` command is registered in the same interactive command surfaces as `/login`, with classic shell and Mission Control TUI provider-selection flows. Classic direct provider logout supports `openai-codex`; TUI logout uses a provider picker with confirmation/cancellation behavior and non-secret provider status display.

Confirmed logout removes the selected provider's local auth record while preserving unrelated auth and non-auth state. Auth removal reports strict, actionable errors without leaking credential material, clears stale in-memory OpenAI Codex auth readiness, and leaves standard `openai` API-key behavior and `/login` re-auth semantics unchanged.

User-facing README/help/autocomplete coverage and focused tests were updated. Verification completed by implementation and final review: `cargo fmt --check`, `cargo check`, `cargo test`, and `cargo clippy -- -D warnings` passed, with targeted review tests passing.

## Resolved Questions

- Classic `/logout` without an argument lists supported providers/usage; direct `/logout openai-codex` performs the provider-explicit logout path.
- Configured provider logout uses deliberate confirmation in the interactive flows before local auth removal.
- V1 provider status uses non-secret configured/unconfigured style status derived from existing auth metadata.

## Revision History

- 2026-05-19: Completed after implementation review PASS; recorded implementation summary, verification evidence, and resolved questions.
- 2026-05-19: Moved to Active after approval of implementation plan `docs/plans/logout-provider-auth-command.md`.
- 2026-05-19: Draft created for `/logout` provider auth removal command scope.
