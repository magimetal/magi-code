# ADR-0022: Session Title Metadata and Generation Boundary

- **Status:** Accepted
- **Date:** 2026-05-21
- **Decision Maker:** Magi Metal
- **Related:** [PRD-0033](../prd/0033-ai-generated-friendly-session-titles.md); [Friendly AI-Generated Session Titles Plan](../plans/friendly-session-titles.md); [ADR-0008](0008-settings-json-covers-non-secret-environment-configuration.md); [ADR-0018](0018-codex-oauth-and-custom-chat-completions-provider-boundary.md); [`src/sessions/`](../../src/sessions/); [`src/config/mod.rs`](../../src/config/mod.rs); [`src/tui/`](../../src/tui/)
- **Supersedes:** None

## Context

`magi-code` sessions are durably identified by immutable session IDs and JSONL files. Mission Control currently exposes those IDs directly in session-oriented UI, which is stable but not very friendly after multiple active or historical sessions exist.

The friendly session titles work adds a user-visible title generated from the first user message in a new session. That feature crosses several architectural boundaries: append-only session persistence, non-secret settings, provider selection/auth resolution, background work, and TUI state updates. The decision needs to preserve existing session identity guarantees while making the generated title safe to display and safe to produce best-effort in the background.

This ADR records the contract: session IDs remain the internal identity; friendly titles are session metadata; title generation has its own explicit provider/model configuration boundary; and background results must attach to their originating session, not whichever session is active when the provider response arrives.

## Decision Drivers

- Preserve immutable session IDs and JSONL paths as the durable internal session identity.
- Add a friendly display label without renaming session files or changing existing session lookup semantics.
- Keep provider/model use explicit so title generation cannot silently reuse the active assistant provider/model.
- Preserve provider auth boundaries from ADR-0018, especially Codex OAuth versus custom-provider API-key/no-auth behavior.
- Keep credentials provider-keyed/private and out of session metadata.
- Make title generation best-effort and non-fatal so a title failure cannot break the primary assistant turn.
- Prevent TUI/session-switching races from attaching a generated title to the wrong session.

## Options Considered

### Option A: Rename session files or replace session IDs with generated titles

- Pros: The filesystem and UI would both use human-readable names.
- Cons: Breaks the current durable identity model, complicates validation and lookup, creates rename/migration risk, and makes collisions or title edits dangerous for session history.

### Option B: Store friendly titles as append-only session metadata events

- Pros: Preserves session IDs and file paths; fits the existing JSONL/event model; remains backward-compatible for older sessions; allows latest-valid-title display without changing transcript events.
- Cons: Requires readers and UI hydration to understand another metadata event type and choose the latest valid title.

### Option C: Keep titles only in transient TUI state

- Pros: Minimal persistence impact and no session metadata schema extension.
- Cons: Titles disappear after restart or session switch, do not help historical session selection consistently, and couple a session property to one UI implementation.

### Option D: Fall back to the active assistant provider/model when title settings are incomplete

- Pros: Fewer settings for users who already configured a primary assistant model.
- Cons: Creates surprise network/cost behavior, blurs configuration boundaries, and can route title requests through a model/provider the user did not explicitly authorize for background metadata generation.

## Decision

Chosen: **Store friendly titles as append-only session metadata events and require explicit title provider/model configuration when title generation is enabled**.

Session IDs and session JSONL paths remain immutable internal identifiers. Friendly titles are display metadata attached to a session, not identity. The session event log may contain a `session_title` metadata event with a sanitized title and non-secret provenance such as provider id and model id. It must not contain credentials, bearer headers, OAuth tokens, account ids, auth codes, raw provider responses, or extra prompt bodies beyond data already captured elsewhere by normal session recording.

Title generation is enabled only when all of these are true:

1. `session_titles.enabled` is `true`.
2. `session_titles.provider` is present and non-blank.
3. `session_titles.model` is present and non-blank.

A configured provider/model may remain present while `enabled` is `false`; in that state no title-generation job runs. The runtime must not fall back to the active assistant provider/model, CLI model selection, or ambient provider defaults when the title provider/model is missing or invalid.

The title provider request uses the same provider readiness and auth boundaries as normal provider construction: `openai-codex` remains OAuth-only, and custom providers use their configured base URL plus optional configured environment-variable auth. Title generation must not route `OPENAI_API_KEY`, `MC_API_KEY`, `--api-key`, or unrelated credentials into Codex.

Background title work is best-effort. It may fail silently or surface a sanitized local diagnostic, but it must not fail the main assistant turn. The job/result must be keyed by the originating session ID and path. If the TUI switches sessions while generation is in flight, the result is still appended to the originating session; the active UI is updated only when the active session still matches that originating session.

## Consequences

- **Positive:** Session identity remains stable and compatible with existing session files, links, validation, and history loading.
- **Positive:** Friendly display names survive restarts and session switches without turning TUI state into durable session identity.
- **Positive:** Provider/model use for title generation is explicit, auditable, and independent from the active assistant run.
- **Positive:** Credential and provider boundaries remain aligned with existing settings/auth decisions.
- **Positive:** Background generation races are constrained by session ID/path attachment rather than mutable active UI state.
- **Negative:** Users must configure a separate title provider/model and enable the feature before titles are generated.
- **Negative:** The implementation needs new session metadata readers/writers, settings validation, and TUI hydration/update paths.
- **Follow-on constraints:** Any future manual title editing or regeneration feature must preserve the same metadata-as-display-label contract and avoid changing session IDs or file names.

## Implementation Impact

- **Session persistence:** Add a backward-compatible `session_title` metadata event and helpers to append/read the latest valid title. Existing sessions without this event display the short session ID fallback. Multiple title events may exist; display uses the latest valid sanitized title.
- **Settings:** Add non-secret `session_titles` settings with `enabled`, `provider`, `model`, and bounded title length controls. Enabled settings without provider/model are invalid or inert with an actionable diagnostic; disabled settings may retain provider/model values.
- **Provider boundary:** Build title requests from the configured title provider/model only. Reuse existing provider readiness/auth rules and keep credentials outside settings and session metadata.
- **Background execution:** Start title generation after the first durable user input for an eligible session. Bound generation to at most one automatic job per session in v1. Treat failures as non-fatal local diagnostics.
- **TUI display:** Show the friendly title as the visible session label where available, with short ID fallback. Session picker rows may include both title and short ID for disambiguation. Hydration from JSONL must restore title display after switching sessions or restarting.
- **Documentation:** Document settings, cost/network implications, fallback behavior, and the distinction between internal session IDs and friendly titles.

## Verification

- **Automated:** Add settings tests proving title generation requires `enabled: true` plus non-blank provider and model, while disabled settings may retain provider/model without triggering generation.
- **Automated:** Add session tests proving `session_title` events round-trip, latest valid title wins, invalid/empty/control-character-only titles are rejected or ignored, and old sessions without titles remain readable.
- **Automated:** Add provider-selection tests proving title generation uses only the configured title provider/model and never falls back to the active assistant provider/model.
- **Automated:** Add auth-boundary tests or targeted fakes proving Codex title generation does not consume API-key/custom-provider credentials and custom-provider title generation follows configured custom-provider auth only.
- **Automated:** Add TUI/state tests proving stale background results append to the originating session and do not relabel the currently active session after switching.
- **Manual:** In an isolated `MC_HOME`, configure a harmless title provider/model, start a new session, send the first prompt, switch sessions while generation is pending, and confirm the title appears only on the originating session; repeat with title settings disabled and confirm short ID fallback.

## Notes

This ADR intentionally does not define manual renaming, user-edited titles, title regeneration commands, or title sync outside the local session store. Those are product features, not free side quests. Write follow-up PRD/ADR material if they become real requirements.

## Status History

- 2026-05-21: Verified against completed PRD-0033 implementation; decision remains Accepted with no supersession required.
- 2026-05-21: Accepted
