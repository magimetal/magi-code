# ADR-0019: Persist Selected Primary Agent in Settings JSON

- **Status:** Accepted
- **Date:** 2026-05-20
- **Decision Maker:** Magi Metal
- **Related:** [ADR-0002](0002-use-mc-for-configuration-and-caches.md); [ADR-0008](0008-settings-json-covers-non-secret-environment-configuration.md); [ADR-0017](0017-primary-agent-profiles-and-main-prompt-boundary.md); [`src/config/mod.rs`](../../src/config/mod.rs)
- **Supersedes:** None

## Context

ADR-0017 introduced primary-agent profiles as main-session prompt appendices and explicitly left selection persistence undecided. The accepted minimum behavior is process-local selection with a `None` sentinel. The requested quality-of-life fix changes that contract: when a user selects a primary agent during a session, exits, and relaunches `magi-code`, the application should restore the previously selected primary agent instead of returning to `None`.

This warrants an ADR under the repository trigger rubric because it changes the durable `~/.mc/settings.json` configuration format. The change is small and additive, but it creates a cross-session UX guarantee and decides where selected primary-agent state belongs.

The selected value is non-secret. It is a local profile id, not prompt body content, credentials, account metadata, provider configuration, or auth material. That keeps it within the non-secret settings boundary from ADR-0008.

## Decision Drivers

- Preserve the user's explicit primary-agent selection across application restarts.
- Keep persisted state small, inspectable, and safe to edit by hand.
- Store only non-secret identifiers in `settings.json`; never store profile prompt bodies or credential material.
- Preserve ADR-0017's prompt isolation boundary: selected primary-agent prompts apply only to the provider-facing main assistant session, not subagents.
- Keep existing installations backward-compatible when the new field is absent.
- Handle missing or invalid persisted profile ids predictably at startup.

## Options Considered

### Option A: Store the selected primary-agent id in `settings.json`

- Pros: Reuses the durable non-secret configuration file; stores only a compact id; aligns with ADR-0008; easy to inspect, test, and reset; no new persistence file is needed.
- Cons: Adds another settings field and requires startup validation against discovered primary-agent profiles.

### Option B: Store selection only in session JSONL/state history

- Pros: Captures what happened during a specific session; avoids changing settings schema.
- Cons: Couples a global user preference to historical sessions; makes startup restoration dependent on session selection rules; risks confusing display/session state with durable configuration.

### Option C: Store the entire selected primary-agent prompt body in `settings.json`

- Pros: Startup does not depend on the profile file still existing.
- Cons: Duplicates prompt content; makes settings large and harder to edit; can persist stale prompt text; increases the chance of leaking provider-bound prompt content into general configuration.

## Decision

Chosen: **Store the selected primary-agent id in `~/.mc/settings.json` as an optional non-secret setting.**

The settings schema should gain one optional field representing the selected primary-agent profile id. The exact Rust field name and JSON key should follow the existing settings naming style, but the serialized value must encode only one of these states:

1. absent or `null`: no persisted preference; startup uses `None`;
2. a valid primary-agent profile id: startup selects that profile if it is discovered and valid.

The implementation must not serialize primary-agent prompt bodies, profile metadata beyond the id, subagent profile ids, provider credentials, OAuth account identifiers, API keys, or other secret-like data into `settings.json`.

At startup, persisted selection must be validated against the current discovered primary-agent profiles. If the id is unavailable, malformed, or no longer valid, the effective selection must fall back to `None` and surface a visible or diagnosable notice rather than silently applying stale state. The invalid value may remain in the file unless the user changes the selection; automatic cleanup is optional, not required.

When the user changes the primary-agent selection in the TUI, the application should persist the new id or `None` to `settings.json` through the existing settings write path. Writes should preserve unrelated settings fields and use the repository's atomic persistence helpers. Selection persistence must not be recorded as TUI layout/focus state in sessions, and it must not change provider/model/auth resolution.

## Consequences

- **Positive:** Users get stable cross-session primary-agent behavior without wrapper scripts or manual settings edits.
- **Positive:** The persisted value is a small, auditable, non-secret identifier that fits the settings boundary from ADR-0008.
- **Positive:** Existing settings files continue to load because the field is optional.
- **Negative:** Startup now has to reconcile durable selection with dynamic profile discovery, including deleted or malformed profile files.
- **Negative:** TUI selection changes become durable writes, so error handling must report write failures without corrupting settings.
- **Follow-on constraints:** Future primary-agent persistence must continue to store ids only. Per-profile prompt text, tool policy, model/provider policy, remote distribution metadata, or marketplace state would require a separate decision.

## Implementation Impact

- **Config:** Add an optional selected-primary-agent setting to `src/config/mod.rs`, defaulting to `None` when absent. Keep the field out of auth structures and examples containing credential material.
- **Startup/profile resolution:** After primary-agent discovery, resolve the persisted id to the effective selection. Invalid or missing ids fall back to `None` with a user-visible or diagnostic warning.
- **TUI state/actions:** Initialize the TUI primary-agent selection from the resolved setting. When the user selects another primary agent or returns to `None`, persist that choice to `settings.json`.
- **Prompt composition:** Continue applying the selected primary-agent body only to the provider-facing main assistant prompt, preserving the subagent isolation rule from ADR-0017.
- **Sessions/cache/auditability:** Do not serialize TUI focus/layout state into JSONL sessions. If session or debug records include the effective main prompt, they may reflect the selected primary-agent body as already allowed by ADR-0017, but settings must store only the id.
- **Migration/ops:** No migration is required. Existing files without the field deserialize as no persisted selection. Users can remove or null the field to restore default `None` behavior.

## Verification

- **Automated:** Add settings deserialization/default tests proving files without the selected-primary-agent field load as `None`.
- **Automated:** Add serialization/persistence tests proving selected profile ids and `None` are written without disturbing unrelated settings fields and without writing profile prompt bodies or credentials.
- **Automated:** Add startup/TUI state tests proving a valid persisted id restores the selected primary agent and an unavailable or invalid id falls back to `None` with a diagnostic.
- **Automated:** Add prompt-isolation regression coverage proving persisted selection affects only the main provider-facing prompt and never subagent prompts.
- **Manual:** In an isolated `MC_HOME`, create a primary-agent profile, select it in the TUI, exit, relaunch, and confirm the selection is restored. Delete or rename the profile, relaunch again, and confirm fallback to `None` is visible or diagnosable.

## Notes

This ADR is intentionally narrow. It records the durable-setting decision only; it does not expand primary agents into executable plugins, provider policy, subagent identities, or a broader session-state persistence system.

Do not store secrets in primary-agent profile ids, profile bodies, settings examples, diagnostics, or tests. The setting is safe because it is an id. That property disappears the moment someone decides convenience means copying the whole prompt into the settings file. It does not.

## Status History

- 2026-05-20: Accepted
