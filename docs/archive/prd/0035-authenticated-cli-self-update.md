# PRD-0035: Authenticated CLI Self-Update

- **Status:** Superseded by ADR-0053
- **Date:** 2026-05-22
- **Author:** Magi Metal
- **Related:** [PRD-0034](0034-mission-control-version-display-update-notification.md), [Release Process](../release.md)
- **Supersedes:** N/A

## Problem Statement

Users can currently install and update `magi-code` with explicit `cargo install --git ... --tag ...` commands documented in release notes and surfaced by the Mission Control update notification. That flow is precise, but it leaves update execution to the user and currently points at the public unauthenticated GitHub URL.

For distribution where the repository or install endpoint requires authentication, users need an easy, safe, user-facing update path. Running `magi-code --update` should reinstall the `magi-code` Cargo package for the user using the authenticated SSH Git remote `ssh://git@github.com/magimetal/magi-code.git`, authenticated by the user's existing SSH/GitHub setup, without asking users to reconstruct the Cargo command manually and without leaking credentials into logs, provider prompts, sessions, or shell-visible diagnostics.

## User Stories

- As an installed `magi-code` user, I want to run `magi-code --update` so that I can update the tool without copying a long `cargo install` command.
- As a user whose install source requires authentication, I want the updater to use the authenticated install URL so that updates work for private/protected distribution.
- As a user with existing provider credentials, I want the updater to keep provider auth separate from install auth so that Codex OAuth tokens and API keys are never repurposed for Git/Cargo access.
- As a security-conscious user, I want update output, errors, logs, sessions, and provider context to redact credentials so that authenticated URLs do not expose tokens.
- As a user in an offline or misconfigured environment, I want update failures to be actionable and non-destructive so that my existing installed binary remains usable.

## Scope

### In Scope

- Add a top-level `magi-code --update` CLI flag that performs an update/reinstall operation and then exits without starting an assistant session, TUI, slash-command loop, or provider request.
- Reinstall the `magi-code` binary by invoking Cargo with `--git ssh://git@github.com/magimetal/magi-code.git --tag vX.Y.Z --locked --force magi-code` semantics equivalent to the documented stable update command.
- Use the authenticated SSH Git remote `ssh://git@github.com/magimetal/magi-code.git` for the Cargo Git source. Authentication is provided by the user's existing SSH/GitHub configuration; the updater must not embed tokens or provider credentials.
- Treat the user-requested `--branch main` form as a development-snapshot command, not the v1 self-update default, because `docs/release.md` defines normal user updates as immutable SemVer tags and explicitly says not to document `main` as the normal install/update target.
- Ensure authenticated install material is treated as install/update credentials, not provider credentials.
- Preserve stable-release behavior from PRD-0034: update to immutable SemVer tags, ignore `main`, ignore prereleases/non-SemVer tags, and avoid mutable release channels unless a later PRD changes release policy.
- Print concise local progress and final success/failure status suitable for terminal users.
- On failure, report actionable sanitized errors and leave the currently installed binary untouched except for Cargo's normal failed-install side effects.
- Document `magi-code --update`, authenticated URL configuration/semantics, failure behavior, and security constraints in README and release documentation when implemented.
- Add automated coverage for CLI routing, command construction/redaction, credential separation, failure handling, and no-provider/no-session behavior without requiring live credentials or network.

### Out of Scope

- Implementing this PRD during documentation authoring.
- Building a general package-manager abstraction for Homebrew, Nix, system packages, crates.io, or OS-specific installers in v1.
- Updating from `main`, development snapshots, prereleases, or mutable `latest` tags by default.
- Automatically running updates from Mission Control without explicit user invocation.
- Persisting update output into session JSONL or sending update status to providers.
- Creating, storing, or documenting real access tokens, OAuth tokens, API keys, bearer headers, account ids, or credential-bearing URLs.
- Reusing `OPENAI_API_KEY`, `MC_API_KEY`, custom-provider keys, or OpenAI Codex OAuth tokens for Git/Cargo installation.
- Attempting to self-replace a currently running binary without relying on Cargo's normal install behavior.

## Acceptance Criteria

- [x] `magi-code --update` is accepted as a top-level startup flag and is documented in `magi-code --help`, README, and release documentation.
- [x] When `--update` is present, the CLI performs only the updater path and exits; it does not initialize provider requests, start interactive shell mode, start Mission Control, load a prompt for provider submission, or append session JSONL records.
- [x] The updater resolves the target stable version/tag using the same stable-release policy as PRD-0034 and `docs/release.md`: immutable SemVer release tags only, no `main`, no prereleases, and no non-SemVer tags.
- [x] The Cargo reinstall command uses the authenticated SSH Git remote and stable tag form: `cargo install --git ssh://git@github.com/magimetal/magi-code.git --tag vX.Y.Z --locked --force magi-code`.
- [x] The updater never uses the unauthenticated `https://github.com/magimetal/magi-code.git` URL for the self-update install command; if the SSH remote cannot authenticate, it returns an actionable sanitized error rather than falling back silently to HTTPS.
- [x] SSH/GitHub authentication is delegated to the user's existing Git/SSH setup. No install token, provider API key, Codex OAuth credential, bearer/account data, or credential-bearing URL is stored or constructed by `magi-code --update`.
- [x] Provider credentials are not used as install credentials: `OPENAI_API_KEY`, `MC_API_KEY`, custom-provider API keys, OpenAI Codex OAuth access/refresh tokens, account ids, bearer headers, and `--api-key` values are never routed into Git/Cargo URLs, command arguments, logs, sessions, or diagnostics.
- [x] Any displayed command, dry-run/test command representation, error, debug diagnostic, or session-adjacent output redacts credential-bearing URL userinfo, query tokens, bearer strings, OAuth tokens, API keys, auth codes, and account ids.
- [x] The updater returns success only after Cargo exits successfully and the installed `magi-code` binary can be reasonably assumed to have been replaced by Cargo; failed Cargo execution returns a non-zero process status with sanitized context.
- [x] Network failures, authentication failures, missing Cargo, invalid tags, and malformed release metadata produce clear local terminal errors without panics and without corrupting `~/.mc/auth.json`, `~/.mc/settings.json`, sessions, or provider cache.
- [x] Tests cover CLI flag conflicts/precedence, SSH Git remote command construction, sanitized command/error rendering, no fallback to unauthenticated HTTPS when SSH authentication fails, no provider/session startup, and Cargo failure propagation.
- [x] Implementation documentation makes clear that v1 self-update uses the SSH Git URL `ssh://git@github.com/magimetal/magi-code.git` plus immutable release tags; examples use placeholders for tags only and no real secrets.

## Technical Surface

- **CLI routing (`src/cli/`, `src/lib.rs`):** Add and route `--update` before assistant/session/provider execution. Define conflicts with `--print`, trailing prompts, `--tui`, `--continue`, `--resume`, provider/model flags, and `--api-key`.
- **Updater helper (`src/` module TBD):** Encapsulate release-tag selection, fixed authenticated SSH Git remote selection, Cargo command construction, process execution, exit status mapping, and sanitization.
- **Configuration/auth boundary (`src/config/`, `~/.mc/settings.json` or dedicated update config TBD):** Do not add v1 settings for install credentials. The authenticated source is the non-secret SSH remote string `ssh://git@github.com/magimetal/magi-code.git`; authentication is external Git/SSH state managed by the user.
- **Release/update check (`src/update_check.rs` from PRD-0034):** Reuse stable tag comparison/filtering where appropriate, but keep automatic TUI update notification separate from explicit self-update execution.
- **Docs (`README.md`, `docs/release.md`):** Replace or supplement manual unauthenticated update guidance with authenticated `magi-code --update` instructions once semantics are defined.
- **Tests (`src/` module tests and/or `tests/foundation.rs`):** Use fake release metadata and fake Cargo command execution; no live GitHub, no live credentials, and no real reinstall in automated tests.
- **Related ADRs:** None yet. Consider an ADR if implementation introduces durable install credentials, a broader updater subsystem, credential-helper integration policy, or a new release distribution architecture.

## UX Notes

- Primary command: `magi-code --update`.
- Implementation command template:

  ```sh
  cargo install --git ssh://git@github.com/magimetal/magi-code.git --tag vX.Y.Z --locked --force magi-code
  ```

- The user-requested command shape `cargo install --git ssh://git@github.com/magimetal/magi-code.git --branch main --locked --force magi-code` is valid only as an explicit development-snapshot command outside the v1 self-update default. Current release docs require immutable SemVer tags for normal user updates.
- Expected success shape:

  ```text
  Checking for latest stable magi-code release...
  Updating magi-code to vX.Y.Z...
  Updated magi-code to vX.Y.Z.
  ```

- Expected SSH authentication failure shape:

  ```text
  Cannot update: SSH authentication failed for ssh://git@github.com/magimetal/magi-code.git.
  Confirm your GitHub SSH key access, then run: magi-code --update
  ```

- If a credential-bearing URL is ever shown, it must be redacted, for example `https://<redacted>@github.com/magimetal/magi-code.git`.
- `--update` should be explicit and non-interactive by default. If credentials require interactive Git/Cargo prompts, the behavior must be documented and should not involve provider prompts or assistant turns.
- The updater should prefer short, deterministic terminal messages. The user asked for easy updates, not a lecture from a package manager with stage fright.

## Open Questions

- Should `magi-code --update` support an explicit opt-in unauthenticated/public fallback for development builds, or should HTTPS remain documentation-only outside the self-update path?
- Should the updater discover the latest stable tag from public GitHub Releases as in PRD-0034, from the authenticated Git remote tags, or from a configured release manifest?
- Should `--update` support `--dry-run`, `--version <tag>`, or `--yes` flags, or is v1 intentionally only `magi-code --update` to latest stable?
- How should `--update` behave when run from a source checkout or from a binary not installed by Cargo?
- Should the Mission Control update notification from PRD-0034 change its copy from a raw `cargo install` command to `magi-code --update` after this feature ships?

## Closure Notes

- Implemented top-level `magi-code --update` routing before cwd/config/auth/session/provider/TUI startup so the updater exits without starting an assistant session, Mission Control, provider request, or session persistence path.
- The self-update command uses the fixed authenticated SSH Git remote `ssh://git@github.com/magimetal/magi-code.git` with immutable stable tag semantics equivalent to `cargo install --git ssh://git@github.com/magimetal/magi-code.git --tag vX.Y.Z --locked --force magi-code`; the updater does not fall back to unauthenticated HTTPS.
- Release selection reuses the stable SemVer release policy from PRD-0034/update-check behavior and excludes `main`, prereleases, and non-SemVer tags.
- Updater execution is testable via injectable release-source and command-runner seams; missing Cargo and non-zero Cargo exits return actionable sanitized failures.
- Displayed updater output is bounded and sanitized before truncation/display, with no raw stdout/stderr passthrough and no provider credential reuse for install authentication.
- README, release documentation, and PRD-0034 update-copy references were aligned to the authenticated SSH self-update path.
- Implementation review passed after fixing sanitizer ordering. No ADR was required because the scoped implementation did not introduce durable install credentials, package-manager abstraction, or a broader distribution architecture.

## Supersession Note

This self-update scope is superseded by ADR-0053. Users install and update through crates.io with explicit Cargo commands; no `--update` command remains.
- Verification passed: `cargo fmt --check`, `cargo check`, `cargo test self_update`, `cargo test update_check`, `cargo test cli::tests::update`, and `cargo clippy -- -D warnings`; implementation pass also reported full `cargo test` and `magi-code --help` checks passed.

## Revision History

- 2026-05-22: Completed after implementation/review PASS; acceptance criteria checked, README/release documentation updated, and no ADR required for the scoped authenticated SSH Cargo self-update path.
- 2026-07-11: Superseded by ADR-0053 after crates.io became the normal distribution channel and self-update code was removed.
- 2026-05-22: Draft created.
- 2026-05-22: Clarified authenticated install source as SSH Git remote `ssh://git@github.com/magimetal/magi-code.git`; retained immutable tag default over `--branch main` per release policy.
- 2026-05-22: Activated after implementation plan review passed.
