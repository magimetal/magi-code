# PRD-0033: AI-Generated Friendly Session Titles

- **Status:** Completed
- **Date:** 2026-05-21
- **Author:** Magi Metal
- **Related:** [ADR-0022](../adr/0022-session-title-metadata-and-generation-boundary.md) for session title metadata persistence contract
- **Supersedes:** N/A

## Problem Statement

Mission Control sessions are currently identified to users by short session IDs. IDs are durable and unambiguous, but they are hard to scan once a user has multiple recent sessions. Users need a concise, human-readable session label that helps them recognize what a session is about without changing the stable internal session ID.

`magi-code` should optionally generate a friendly title after the first user message in a session using an explicitly configured title provider/model. The feature must be best-effort, avoid surprise provider calls, preserve existing session identity semantics, and remain correct when Mission Control users switch sessions while background generation is still running.

## User Stories

- As a Mission Control user, I want sessions to display short friendly titles so that I can identify prior work faster than by comparing IDs.
- As a user with cost, privacy, or network constraints, I want title generation disabled unless I explicitly enable it with a provider and model so that no surprise background AI calls occur.
- As a user who temporarily disables title generation, I want my configured provider/model to remain in settings so that I can re-enable generation later without re-entering configuration.
- As a user running one assistant model but preferring another title model, I want title generation to use only its configured provider/model so that it never falls back to the active assistant provider/model.
- As a TUI user switching between sessions, I want a background title result to attach to the session that originated it so that titles are not written to or displayed as belonging to the wrong session.

## Scope

### In Scope

- Add optional friendly session title generation after the first user message in a new persisted session.
- Add non-secret settings for session title generation with at least `enabled`, `provider`, and `model` fields.
- Require all of the following before generation runs: `enabled: true`, a configured non-blank title provider, and a configured non-blank title model.
- Preserve configured provider/model fields while `enabled` is false; disabled settings must not generate titles.
- Do not fall back to the active assistant provider/model when title provider/model settings are missing, invalid, or disabled.
- Use a dedicated system prompt that instructs the model to return one title of 50 characters or fewer, inferred from the first user context/task, with no explanation or markdown.
- Treat title generation as a best-effort background operation that does not block or fail the main assistant turn.
- Persist the generated title as session metadata associated with the originating session ID/path while keeping the session ID stable and internal.
- Display the friendly title in Mission Control session surfaces, with a short session ID fallback when no valid title exists.
- Sanitize generated titles before persistence/display, including trimming whitespace/quotes, removing control characters and newlines, and enforcing the 50-character limit.
- Document the settings, fallback behavior, provider/model requirement, cost/network implication, and immutable session ID behavior.

### Out of Scope

- Manual session renaming or editing title history.
- Renaming session JSONL files or changing session IDs.
- Generating titles for existing historical sessions in bulk.
- Retrying title generation indefinitely or surfacing provider failures as main-turn failures.
- Falling back to the current assistant provider/model when title generation is not fully configured.
- Making title generation available as a provider-callable tool.
- Adding a separate graphical settings editor for title configuration in v1.
- Persisting raw title prompts, raw provider responses, credentials, auth headers, account IDs, or bearer/API tokens in session metadata.

## Acceptance Criteria

- [x] With missing `session_titles` settings or `enabled: false`, no title generation job is started and Mission Control displays the short session ID fallback.
- [x] With `enabled: false`, configured `provider` and `model` values may remain in settings and are not treated as an error or used for generation.
- [x] With `enabled: true` and a missing/blank `provider` or missing/blank `model`, no generation runs, no fallback provider/model is used, and the user receives an actionable sanitized configuration diagnostic where existing settings diagnostics are surfaced.
- [x] With `enabled: true` plus valid configured provider/model, a new persisted session starts at most one title generation job after the first durable user message.
- [x] Title generation uses the configured title provider/model only, independent of the active assistant provider/model, and tests prove no fallback to the assistant provider/model occurs.
- [x] The title request sends a system instruction requiring a single title of 50 characters or fewer, no quotes, no markdown, and no explanation, and sends only bounded first-user-message context needed for titling.
- [x] A successful provider response is sanitized before persistence; empty/control-only output is rejected, multiline output is collapsed or rejected per implementation rules, and persisted/displayed titles are never longer than 50 characters.
- [x] Title generation failures, invalid model/provider/auth state, invalid output, and persistence errors do not fail or block the main assistant turn.
- [x] The generated title is appended to the originating session's durable session metadata even if the active TUI session changes before the background job completes.
- [x] When a background title completes for a non-active session, the title is persisted to that session but the active session display is not overwritten.
- [x] Mission Control displays the title for the active session footer and `/sessions` picker when available, and falls back to the short session ID for untitled sessions.
- [x] Loading or switching sessions hydrates the latest valid persisted title from session metadata without changing session ordering or session ID identity.
- [x] Existing sessions without title metadata remain readable and continue to display by short session ID.
- [x] README and settings examples document the configuration schema, required `enabled` + `provider` + `model` behavior, no-fallback rule, background best-effort behavior, and cost/network implications.
- [x] Focused automated tests cover settings validation, disabled-with-configured-provider behavior, no assistant-provider fallback, first-message trigger eligibility, title sanitization, originating-session persistence, stale active-session race handling, TUI display fallback, and backwards-compatible no-title session loading.

## Technical Surface

- **Configuration (`src/config/mod.rs`, `README.md`, `config/` examples):** Add typed non-secret `session_titles` settings with `enabled`, `provider`, and `model`; optional implementation details such as a bounded `max_chars` may exist but v1 user-visible title length remains 50 characters.
- **Session persistence (`src/sessions/`, session JSONL events):** Add a durable session metadata event/contract for friendly titles. Session IDs and filenames remain the stable internal identity. Multiple title metadata events, if possible, should resolve by latest valid title.
- **Agent/session orchestration (`src/agent/mod.rs`, `src/agent/runner.rs`, CLI/TUI run paths):** Trigger title generation only after the first user message is durably recorded, and only for eligible sessions/settings.
- **Provider boundary (`src/providers/`):** Reuse existing provider/auth transport rules for the explicitly configured title provider/model without introducing auth fallbacks or tool-enabled assistant turns.
- **Mission Control TUI (`src/tui/`, `src/output.rs` or event bridge):** Render friendly titles in active-session and session-picker surfaces and apply title update events only when their `session_id` matches the relevant display state.
- **Related ADRs:** [ADR-0022](../adr/0022-session-title-metadata-and-generation-boundary.md) records the session metadata contract and the decision to persist generated titles as append-only metadata rather than renaming session files.

## UX Notes

- Titles should be concise labels, not summaries. The target maximum is 50 characters.
- The title is a display convenience; users should not need to know or copy it as the durable identity. Internal logic continues to use session IDs.
- The TUI should prefer the friendly title when present but keep enough ID context in session-selection surfaces to avoid ambiguity.
- If generation is disabled, unavailable, slow, or fails, the interface should remain stable and continue showing the short session ID.
- Diagnostics for misconfiguration or provider failure must be concise and sanitized; they must not expose credentials, auth headers, account IDs, or raw provider bodies.

## Closure Notes

- Implemented with fixed 50-character v1 title limit and bounded first-message title context.
- Title generation runs as best-effort background work for eligible persisted sessions after the first durable user input; failures remain non-fatal to the assistant turn.
- Invalid title settings surface sanitized actionable diagnostics through existing configuration diagnostics.
- Title metadata stores sanitized display labels only; raw prompts, raw provider responses, credentials, auth headers, account IDs, bearer/API tokens, and session identity changes remain out of scope.

## Revision History

- 2026-05-21: Completed after implementation/review PASS; acceptance criteria checked, README/config examples/tests updated, and ADR-0022 verified as still aligned with the implemented metadata/provider boundary.
- 2026-05-21: Moved to Active before implementation; linked ADR-0022 for session metadata and generation boundary.
- 2026-05-21: Draft created.
