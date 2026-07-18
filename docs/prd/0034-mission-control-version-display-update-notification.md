# PRD-0034: Mission Control Version Display and Update Notification

- **Status:** Superseded by ADR-0053
- **Date:** 2026-05-22
- **Author:** Magi Metal
- **Related:** [Release Process](../release.md)
- **Supersedes:** N/A

## Problem Statement

Mission Control currently identifies the app in the header as `MAGI-CODE` and shows the active focus target. Users do not have an in-TUI reminder of the exact running application version, and they are not proactively told when a newer stable GitHub release is available.

`magi-code` should show the Cargo package version in the Mission Control header and perform a best-effort startup update check against the project's public GitHub releases. When a newer stable release exists, the TUI should notify the user without blocking startup, requiring authentication, exposing credentials, or treating network failure as an application error.

## User Stories

- As a Mission Control user, I want the TUI header to show the running `magi-code` version so that I can quickly report or compare what build I am using.
- As a user installed from an older Git tag, I want to be told when a newer stable GitHub release exists so that I can update intentionally.
- As a user working offline or behind a restricted network, I want update checks to fail quietly or with a non-disruptive diagnostic so that startup and normal TUI use still work.
- As a user who cares about reproducible stable installs, I want the notification to point me at the immutable release tag update command rather than `main`.

## Scope

### In Scope

- Display the current application version from Cargo package metadata in the Mission Control header immediately after `MAGI-CODE`.
- Preserve the existing header focus affordance (`TAB focus: prompt|activity`) and avoid crowding or wrapping in normal terminal widths.
- Perform one best-effort update check during application startup for Mission Control sessions.
- Discover the latest immutable public stable release from GitHub Releases or release tags for `magimetal/magi-code` without GitHub authentication.
- Compare the latest stable release version with the running Cargo package version using SemVer-compatible rules.
- Ignore prereleases, development snapshots, branch names, and `main` for stable update notifications.
- Notify the user in the TUI when the latest stable release is newer than the running version.
- Include the newer version/tag and the exact stable update command from `docs/release.md` in user-facing notification copy or detail:

  ```sh
  cargo install --git ssh://git@github.com/magimetal/magi-code.git --tag vX.Y.Z --locked --force magi-code
  ```

- Keep update-check failure non-fatal and sanitized; startup, prompt entry, provider work, tools, sessions, and TUI rendering must continue if GitHub is unavailable, slow, malformed, or rate-limited.
- Bound startup impact with an explicit timeout/background path so checking for updates does not visibly block entering the TUI.
- Document the behavior, network implication, stable-release-only rule, and failure semantics in user-facing docs when implemented.

### Out of Scope

- Automatically installing, downloading, or executing updates.
- Checking `main`, nightly builds, development snapshots, mutable `latest` tags, or prerelease GitHub releases.
- Requiring GitHub credentials or reading user API keys/tokens for update checks.
- Adding a general package-manager integration layer for Homebrew, Nix, Cargo registry crates.io releases, or OS package managers in v1.
- Showing update notifications in classic print/shell mode unless a later PRD expands the surface.
- Persisting update-check results into session JSONL, provider context, or model-visible prompts.
- Failing startup or assistant turns because the update check failed.
- Adding new async runtime infrastructure solely for this feature.

## Acceptance Criteria

- [x] The Mission Control header renders `MAGI-CODE` followed by the current Cargo package version, then the existing focus indicator, in the default theme.
- [x] The displayed version is sourced from build/package metadata and matches `Cargo.toml`'s package version for the built binary.
- [x] Existing header focus behavior and focus text remain visible and correct for prompt and activity focus states.
- [x] On Mission Control startup, the app initiates at most one update check for that TUI process without blocking initial TUI rendering beyond a bounded, documented timeout or background dispatch.
- [x] The update check queries public GitHub release/tag metadata for `magimetal/magi-code` without GitHub authentication and without using provider credentials, tool credentials, OAuth tokens, or user API keys.
- [x] Prereleases, non-SemVer tags, development branches, and `main` are ignored when determining whether an update is available.
- [x] If the latest stable release is newer than the running version, Mission Control shows a non-disruptive notification that includes the newer tag/version and the exact `cargo install --git ... --tag vX.Y.Z --locked --force magi-code` command.
- [x] If the running version is equal to or newer than the latest stable release, no update-available notification is shown.
- [x] Network failures, GitHub errors, rate limits, malformed responses, invalid versions, and timeouts do not fail startup or assistant operation; any diagnostic is concise, non-modal, and sanitized.
- [x] Update-check state is not serialized into session JSONL and is not sent to providers or included in prompt/context construction.
- [x] Focused automated tests cover version comparison, prerelease/non-SemVer filtering, newer/equal/older decision cases, sanitized failure handling, and TUI header rendering of the version string.
- [x] README and/or release documentation describe the TUI version display, startup update check, stable release source, update command, network behavior, and non-fatal failure semantics.

## Technical Surface

- **Mission Control TUI (`src/tui/render/header.rs`, `src/tui/state/mod.rs`, `src/tui/events/mod.rs`, `src/tui/mod.rs`):** Render version text in the header; surface update-available or update-check-failed state as display-only TUI state/toasts without persisting it.
- **Release/update check helper (`src/` module TBD):** Encapsulate GitHub release/tag lookup, SemVer comparison, timeout/error handling, prerelease filtering, and sanitized user-facing result data. Reuse existing blocking runtime style rather than introducing async casually.
- **HTTP/provider boundary (`reqwest::blocking` existing dependency):** Use unauthenticated public GitHub metadata requests only; do not share provider transport/auth code or user credentials.
- **Configuration/docs (`README.md`, `docs/release.md`):** Document the stable update command and startup network behavior. Any settings toggle, if added, must be non-secret and documented, but v1 does not require configurability unless implementation review identifies a privacy/product blocker.
- **Tests (`src/` module tests and/or `tests/foundation.rs`):** Cover pure comparison/filtering logic, rendering text, and non-fatal failure conversion without requiring live GitHub credentials or network access.
- **Related ADRs:** None yet. Consider an ADR only if implementation introduces a broader update-check subsystem, persistent policy, new configuration contract, or transport architecture decision.

## UX Notes

- Header target copy: `MAGI-CODE v0.9.0 · TAB focus: prompt` (with the actual version from the running binary). If terminal width is tight, preserve legibility and avoid hiding the focus state unexpectedly.
- Update-available copy should be terse and actionable, for example: `Update available: v0.9.1. Run: cargo install --git ssh://git@github.com/magimetal/magi-code.git --tag v0.9.1 --locked --force magi-code`.
- The notification should not steal prompt focus, open a blocking modal by default, or interrupt an active assistant turn.
- Failure diagnostics, if shown, should be lower priority than update-available notifications and should avoid noisy repetition. A silent failure is acceptable if the implementation logs no secrets and preserves startup reliability.
- All user-facing update copy must reinforce stable tags, not `main`.

## Open Questions

- Should users be able to disable startup update checks in `settings.json` for privacy/offline environments, or is non-fatal unauthenticated best-effort behavior sufficient for v1?
- Should update-check failures be visible as a toast/status diagnostic, or should only successful update-available results be surfaced?
- Should the update check use GitHub Releases as the primary source with tags as fallback, or tags only to match the Git-first release model?
- What exact timeout should define "non-blocking enough" for startup on slow networks?

## Closure Notes

- Implemented `src/update_check.rs` for deterministic stable SemVer parsing/comparison and a blocking unauthenticated GitHub Releases check with explicit timeouts.
- Wired a single isolated startup update check into Mission Control without using `MissionControlApp.worker`, `WorkerState`, or `active_run`; update state remains display-only and is not persisted to session JSONL or provider context.
- Mission Control header now renders `MAGI-CODE v{CARGO_PKG_VERSION}` while preserving the existing focus affordance.
- Newer stable releases surface a non-disruptive TUI notice with the immutable tag-based `cargo install --git ssh://git@github.com/magimetal/magi-code.git --tag vX.Y.Z --locked --force magi-code` command; prereleases, invalid SemVer, branches, and `main` are ignored.
- README and release documentation describe the header version display, startup network behavior, stable-release-only rule, update command, and non-fatal failure semantics.
- Implementation review passed after fixing leading-zero SemVer parsing.

## Supersession Note

The GitHub startup update-notification scope is superseded by ADR-0053's crates.io-first distribution policy. The version display remains historical implementation context; no active self-update behavior remains.
- Verification passed: `cargo fmt --check`, `cargo check`, `cargo test update_check`, `cargo test render_header`, and `cargo clippy -- -D warnings`; a prior full `cargo test` also reported passed.

## Revision History

- 2026-05-22: Completed after implementation/review PASS; acceptance criteria checked, README/release documentation updated, and no ADR required for the scoped display-only update check.
- 2026-07-11: Superseded by ADR-0053 when crates.io became the normal distribution channel and Git-first update behavior was removed.
- 2026-05-22: Status changed to Active after implementation plan review passed.
- 2026-05-22: Draft created.
