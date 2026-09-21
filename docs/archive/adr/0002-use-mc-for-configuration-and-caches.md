# ADR-0002: Use `~/.mc` for Configuration and Caches

- **Status:** Accepted
- **Date:** 2026-05-13
- **Decision Maker:** Magi Metal
- **Related:** Initial MVP direction: product name `magi-code`, config directory `~/.mc`
- **Supersedes:** None

## Context

`magi-code` needs stable local conventions for user configuration, credentials or credential references, project discovery, cache storage, and runtime state. The caller specified the configuration directory as `~/.mc` and requested early ADRs for config/discovery conventions.

The repository is empty, so this ADR defines conventions before implementation rather than documenting existing code.

## Decision Drivers

- Keep MVP configuration predictable and easy to inspect.
- Avoid scattering runtime state across multiple hidden directories.
- Separate user-level settings from project-level repository files.
- Leave room for provider settings, tool policy, subagent definitions, and token/context caches.
- Do not introduce an extensions or plugin system for the MVP.

## Options Considered

### Option A: Use `~/.mc` as the user-level root

- Pros: Matches caller direction, short path, easy manual inspection, supports one product-level namespace for config and caches.
- Cons: Does not follow every platform-specific convention such as XDG paths or macOS Application Support by default.

### Option B: Use platform-specific config directories only

- Pros: Aligns with OS conventions and XDG-style expectations.
- Cons: More discovery logic and more documentation for an MVP; does not match the provided `~/.mc` direction.

### Option C: Store all configuration in each project repository

- Pros: Project behavior is visible and versionable.
- Cons: Poor fit for user credentials, user preferences, shared caches, and cross-project state.

## Decision

Chosen: **Use `~/.mc` as the user-level root for MVP configuration and caches**.

Rationale: The user explicitly provided `~/.mc`, and a single root is simplest for early development. Project-local files may be added later for repository-specific behavior, but user-level state belongs under `~/.mc`.

## Consequences

- **Positive:** Clear and stable discovery convention from the first implementation.
- **Negative:** The MVP may need later adaptation if strict platform-native paths become a requirement.
- **Follow-on constraints:** Implementation should centralize path resolution so future platform-specific migration remains possible.

## Implementation Impact

- **Configuration root:** Use `~/.mc` for user-level config and state.
- **Suggested structure:** Reserve subdirectories such as `~/.mc/config`, `~/.mc/cache`, and `~/.mc/state` if implementation needs separation.
- **Credentials:** Prefer references to environment variables or secure stores where possible; avoid casually storing plaintext secrets unless a later decision explicitly accepts that risk.
- **Project discovery:** Start from the current working directory and walk upward only for project-local markers defined by implementation; user-level defaults still come from `~/.mc`.
- **Migration/ops:** No migration exists; repository is empty.

## Verification

- **Automated:** Once implementation exists, add tests for path expansion, missing directory creation, and precedence between user-level and project-level settings.
- **Manual:** Run the CLI from multiple directories and confirm it resolves the same user-level root at `~/.mc`.

## Notes

Exact file formats are intentionally deferred. If the config schema becomes stable or migration-sensitive, record that format in a later ADR.

## Status History

- 2026-05-13: Accepted
