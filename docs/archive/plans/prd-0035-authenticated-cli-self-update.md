# PRD-0035 Implementation Plan: Authenticated CLI Self-Update

## Objective

Implement `magi-code --update` as a top-level, explicit, non-interactive self-update path that reinstalls `magi-code` through Cargo using the authenticated SSH Git remote:

```sh
cargo install --git ssh://git@github.com/magimetal/magi-code.git --tag vX.Y.Z --locked --force
```

The updater must remain separate from provider auth/session startup, use immutable stable SemVer tags by default, avoid credential storage, avoid async, and provide bounded sanitized local terminal diagnostics. Updater diagnostics must never directly passthrough raw Cargo/Git stdout or stderr.

## Key Assumptions

- PRD-0035 remains the source of truth for v1 scope: stable SemVer tag updates only; `--branch main` is development-snapshot behavior and not the default self-update path.
- PRD-0034's existing `src/update_check.rs` stable-tag parsing/filtering can be reused or refactored for shared release selection, but the self-update install command must use SSH instead of the current TUI notice HTTPS command unless PRD-0034 is separately changed.
- Automated tests must not perform live GitHub requests, invoke real Cargo installs, or require SSH credentials.
- `magi-code --update` installs into Cargo's active install root/bin directory for the invoking environment; this may not replace a source-checkout binary or another `magi-code` earlier on `PATH`.
- No durable install credentials or package-manager abstraction is needed for v1; therefore no ADR is required for this implementation.

## ADR Stance

No ADR is required if implementation stays within PRD-0035 v1 boundaries: one CLI flag, fixed non-secret SSH remote string, existing Git/SSH authentication delegated to the user's environment, no credential persistence, no broader updater subsystem, and no new distribution architecture. If implementation expands to durable install credentials, credential-helper integration policy, mutable channels, package-manager abstraction, or a general self-replacement framework outside Cargo, stop and create an ADR first.

## Existing Surface To Inspect First

- `docs/prd/0035-authenticated-cli-self-update.md` — product contract and acceptance criteria.
- `docs/release.md` — release policy and stable-tag command semantics.
- `README.md` — user-visible install/update, CLI flags, troubleshooting, and security docs.
- `src/AGENTS.md`, `src/cli/AGENTS.md` — local coding and CLI boundary instructions.
- `src/lib.rs`, `src/bin/magi-code.rs` — binary entry and `run_from_env()` path.
- `src/cli/mod.rs` — `CliArgs`, startup validation, config/auth/session routing.
- `src/update_check.rs` — stable SemVer release parsing, GitHub Releases lookup, existing HTTPS update command.
- `src/config/`, `src/login.rs`, `src/sessions/` — verify updater path does not touch auth/settings/session persistence.
- `tests/foundation.rs` and `src/cli/mod.rs` module tests — current user-visible integration/module test style.
- `Cargo.toml` — confirm no new dependencies are needed before adding any.

## Implementation Tasks

### Task 1 — Add CLI flag and early routing seam

**What**
- Add `--update` to `CliArgs` with help text such as `Update magi-code from the authenticated SSH Git release source and exit`.
- Route `--update` before `McPaths::resolve()`, `ensure_runtime_dirs()`, config loading, instruction discovery, skill discovery, command registry creation, session manager creation, TUI startup, print mode, interactive shell, or provider paths.
- Add validation for `--update` conflicts before side effects. At minimum reject combinations with `--print`, trailing `PROMPT`, `--tui`, `--continue`, `--resume`, `--no-session`, `--provider`, `--model`, and `--api-key` using actionable messages.

**References**
- `src/cli/mod.rs`
- `src/lib.rs`
- `README.md` startup flag docs
- `src/cli/AGENTS.md`

**Acceptance criteria**
- `magi-code --update` parses as a top-level flag and exits through updater routing.
- Conflict cases fail before any config/auth/session/provider initialization.
- `--update` does not create `~/.mc` directories, session JSONL files, provider cache entries, or auth/settings writes merely by being invoked.
- `magi-code --help` includes the new flag.

**Guardrails**
- Do not route `--api-key`, `MC_API_KEY`, `OPENAI_API_KEY`, custom-provider credentials, Codex OAuth records, bearer headers, or account ids into updater state.
- Do not start the TUI, interactive shell, slash-command loop, print-mode provider turn, or prompt assembly for `--update`.
- Do not add an `mc` binary target.

**Verification**
- Add module tests around `CliArgs::parse_from` and update conflict validation in `src/cli/mod.rs`.
- Add a no-side-effects test with temporary `MC_HOME` proving update routing does not create sessions/config/auth state; use a fake updater runner rather than real Cargo.
- Run:
  - `cargo test cli::tests::update`
  - `cargo run --bin magi-code -- --help`

### Task 2 — Create a focused self-update module with test seams

**What**
- Add a private module, for example `src/self_update.rs`, owned by the crate and called only from CLI routing.
- Define constants for the authenticated source and package/binary identity:
  - `AUTHENTICATED_GIT_URL = "ssh://git@github.com/magimetal/magi-code.git"`
  - package/binary name `magi-code` only if needed for messages.
- Define small typed seams:
  - release source trait or function parameter returning release metadata for tests;
  - command runner trait/function parameter wrapping `std::process::Command` for tests;
  - bounded stdout/stderr capture or a sanitizing writer/filter for deterministic terminal messages.
- Keep the real implementation synchronous/blocking using standard library process execution and existing `reqwest::blocking` release lookup if reusing GitHub Releases.

**References**
- `src/update_check.rs`
- `src/cli/mod.rs`
- `src/lib.rs`
- `Cargo.toml`

**Acceptance criteria**
- Updater command construction is unit-testable without spawning Cargo.
- Release lookup and process execution are injectable in tests.
- Terminal output emission is injectable and testable after sanitization.
- No new dependency is added unless implementation proves the standard library/existing dependencies are insufficient.
- The module stays private; no public crate export is added without external-use evidence and foundation coverage.

**Guardrails**
- Do not introduce async or an async runtime.
- Do not shell-join the cargo command; construct it with `Command::new("cargo")` and `.arg(...)` values to avoid shell quoting and injection problems.
- Do not persist updater config, credentials, output, or status.

**Verification**
- Unit tests in `src/self_update.rs` cover command argument vectors, fake release metadata, fake runner outcomes, and sanitized writer/capture behavior.
- Run:
  - `cargo test self_update`
  - `cargo check`

### Task 3 — Share stable release/tag selection safely

**What**
- Reuse or refactor `src/update_check.rs` stable SemVer parsing and newest-release selection so self-update and Mission Control update notice agree on release policy.
- Preserve PRD-0034 behavior for Mission Control unless intentionally changed by this implementation: public best-effort notification may continue to display its existing HTTPS command until docs/product scope says otherwise.
- For self-update, select only immutable stable `vMAJOR.MINOR.PATCH` tags newer than `CURRENT_VERSION`; ignore `main`, prereleases, build metadata, malformed tags, and non-SemVer tags.
- Ensure tests use unsorted fake release metadata so selection proves newest-stable ordering instead of relying on input order.
- Decide explicit behavior when current package version is not stable SemVer: return a sanitized actionable error, or report no stable self-update target; do not fall back to `main`.

**References**
- `src/update_check.rs`
- `docs/release.md`
- `docs/prd/0035-authenticated-cli-self-update.md`

**Acceptance criteria**
- Latest-stable selection is covered by existing and new tests for unsorted stable releases, equal, older, prerelease, `main`, build metadata, malformed tags, and non-SemVer tags.
- Self-update never constructs a `--branch main` command.
- Self-update never uses `https://github.com/magimetal/magi-code.git` as the install source.
- Already-up-to-date behavior reports a clear message such as `magi-code is already up to date (vX.Y.Z).` and exits successfully without running Cargo.

**Guardrails**
- Do not silently fall back from SSH to HTTPS on auth/network failure.
- Do not broaden release policy to mutable channels, prereleases, or non-SemVer tags.
- Do not require authenticated GitHub API credentials for release discovery in v1 unless PRD is revised.

**Verification**
- Run:
  - `cargo test update_check`
  - `cargo test self_update`

### Task 4 — Implement Cargo command construction and execution behavior

**What**
- Build the real command equivalent to:
  - program: `cargo`
  - args: `install --git ssh://git@github.com/magimetal/magi-code.git --tag vX.Y.Z --locked --force`
- Execute Cargo only after release selection determines a target stable tag.
- Do not stream raw Cargo/Git stdout or stderr directly to terminal. Choose one of these explicit approaches and test it:
  - capture bounded stdout/stderr, sanitize it, then display a concise summary/details; or
  - wrap process output with a sanitizing line/filter writer that redacts before every updater-visible emission.
- Preserve useful non-secret Cargo/Git/SSH guidance after redaction, including SSH key/access hints.
- Map outcomes:
  - success only when Cargo exits with status 0;
  - missing `cargo` returns a clear non-panic error;
  - non-zero Cargo exits return non-zero CLI failure with sanitized context;
  - network/SSH auth failures mention SSH setup and do not imply provider auth is involved.

**References**
- `src/self_update.rs` (new)
- `src/cli/mod.rs`
- `docs/prd/0035-authenticated-cli-self-update.md`
- Rust standard library `std::process::Command`

**Acceptance criteria**
- Fake-runner tests assert exact program/args and exit-status propagation.
- Failure tests cover missing Cargo, non-zero Cargo, SSH auth-like stderr, network-like stderr, and invalid/no release metadata.
- Tests prove non-zero status still propagates after output is sanitized.
- Success output resembles PRD UX:
  - `Checking for latest stable magi-code release...`
  - `Updating magi-code to vX.Y.Z...`
  - `Updated magi-code to vX.Y.Z.`

**Guardrails**
- Do not use `bash -c`, shell string execution, or user-controlled URL/tag strings without SemVer validation.
- Do not direct-passthrough raw `Command` stdout/stderr using `Stdio::inherit()` or equivalent unless a redacting writer/filter is interposed before display.
- Do not claim the binary was replaced unless Cargo succeeded.
- Do not attempt custom self-replacement outside Cargo's normal install behavior.

**Verification**
- Run targeted tests for self-update execution outcomes.
- Manually inspect fake command output to confirm no real Cargo install runs in tests and no unsanitized runner output is emitted.

### Task 5 — Add redaction/sanitization coverage for updater output

**What**
- Add a sanitizer for updater-visible command/error strings, or reuse an existing sanitizer if it already covers URL userinfo, query tokens, bearer strings, OAuth/API token markers, auth codes, and account ids.
- Ensure displayed command representations redact credential-bearing URL forms even though the normal v1 SSH URL contains no embedded secret.
- Sanitize every updater-visible diagnostic before printing or returning errors, including captured stdout, captured stderr, fake/dry-run command representations, missing-Cargo errors, non-zero exit messages, and release lookup failures.

**References**
- `src/update_check.rs::sanitize_error` as current limited sanitizer evidence
- `src/output.rs` for existing redaction patterns if applicable
- `src/self_update.rs` (new)
- `src/AGENTS.md` anti-patterns

**Acceptance criteria**
- Fake-runner tests prove stdout and stderr containing each of the following are sanitized before any updater-visible output is emitted:
  - credential-bearing URL userinfo such as `https://user:secret@example.invalid/repo.git`;
  - query values such as `access_token=...`, `token=...`, `api_key=...`, `code=...`;
  - `Authorization: Bearer ...` and bare bearer-like diagnostics;
  - provider-like API key, OAuth access/refresh token, auth code, and account id marker strings;
  - SSH-auth-like failures that include extra credential-looking fragments.
- Sanitized output still includes actionable non-secret context such as `Permission denied (publickey)`, `GitHub SSH key access`, and `ssh://git@github.com/magimetal/magi-code.git`.
- Sanitized output does not include the original fake secret substrings.

**Guardrails**
- Do not fixture real secrets, real account ids, real OAuth tokens, or realistic live credential bodies.
- Do not over-redact the fixed SSH URL itself; `ssh://git@github.com/magimetal/magi-code.git` is non-secret and should remain recognizable for actionable errors.
- Do not rely on review/manual discipline for sanitization; centralize the sanitizer or writer boundary and cover it with tests.

**Verification**
- Run:
  - `cargo test self_update::tests::redact`
  - `cargo test self_update::tests::sanitized_runner_output`
  - `cargo test update_check::tests::sanitized`

### Task 6 — Prove provider/session/auth separation

**What**
- Add tests proving `--update` bypasses provider readiness checks and session writes.
- Exercise environments containing provider credential variables with placeholder values and verify the constructed Cargo command remains the fixed SSH URL with no environment-derived credential material.
- If `std::process::Command` inherits environment by default, document that inherited process environment is not used to construct command arguments or diagnostics; do not scrub the whole environment unless necessary and tested because Cargo/Git/SSH may require normal user environment such as `PATH`, `HOME`, `SSH_AUTH_SOCK`, and Git config.

**References**
- `src/cli/mod.rs`
- `src/config/mod.rs`
- `src/login.rs`
- `src/sessions/mod.rs`
- `README.md` security notes

**Acceptance criteria**
- Tests show placeholder `OPENAI_API_KEY`, `MC_API_KEY`, custom provider env vars, and `--api-key` conflict handling do not affect update command construction.
- Tests show no session file is created during update routing with a fake runner.
- Provider auth/config failures do not block `--update` because provider config is not loaded.

**Guardrails**
- Do not read `~/.mc/auth.json` or `~/.mc/settings.json` for updater credentials.
- Do not mutate auth/settings/session/cache files.
- Do not pass provider credential values as Git URL userinfo, command args, logs, or sessions.

**Verification**
- Run:
  - targeted CLI updater tests with temporary `MC_HOME`;
  - `cargo test` for regression coverage.

### Task 7 — Update documentation and user-facing help

**What**
- Update README install/update docs to include `magi-code --update` and authenticated SSH semantics.
- Update README startup flags list with `--update`.
- Update README Mission Control section if the update notice copy should point users to `magi-code --update`; otherwise explicitly keep notice/manual-command behavior aligned with PRD-0034 and note the distinction.
- Update troubleshooting for missing Cargo and SSH authentication failure.
- Update security notes to state provider credentials are not install credentials and are never reused for `--update`.
- Update `docs/release.md` install/update section to document authenticated self-update and retain SemVer tag policy. If manual SSH command remains documented, use `ssh://git@github.com/magimetal/magi-code.git`.
- Document that `--update` reinstalls into Cargo's active install root/bin directory for the invoking environment and may not update a source-checkout binary or a different binary earlier on `PATH`.

**References**
- `README.md`
- `docs/release.md`
- `docs/prd/0035-authenticated-cli-self-update.md`
- `src/cli/mod.rs` help text

**Acceptance criteria**
- User docs clearly state v1 self-update uses immutable release tags and the authenticated SSH Git URL.
- Docs do not recommend `--branch main` as the normal update path.
- Docs contain no real secrets and no credential-bearing URL examples.
- README does not mention an in-repo `mc` binary target.
- Docs distinguish `magi-code --update` install destination from source checkout execution and PATH ordering.

**Guardrails**
- Do not document HTTPS fallback for `magi-code --update`.
- Do not add credential storage instructions.
- Do not claim automatic updates from Mission Control unless implemented and accepted by a separate PRD.

**Verification**
- Review rendered Markdown snippets manually.
- Run:
  - `cargo run --bin magi-code -- --help`
  - `rg "mc --update|--branch main.*normal|https://.*magi-code.git --tag" README.md docs/release.md`

### Task 8 — Full verification pass

**What**
- Re-read all modified source and documentation files.
- Run focused tests first, then broad project verification.
- Confirm no unintended public exports, new dependencies, broad refactors, raw updater output passthrough, or credential-bearing fixtures were introduced.

**References**
- All modified files
- `Cargo.toml`
- `tests/foundation.rs`
- `src/lib.rs`

**Acceptance criteria**
- Formatting, check, tests, and clippy pass.
- `magi-code --help` displays the new `--update` flag.
- Tests prove command construction, stable release filtering with unsorted metadata, redaction, sanitized stdout/stderr handling, CLI conflicts, no-provider/no-session behavior, SSH guidance preservation, and failure propagation.

**Guardrails**
- Do not run a real self-update as automated verification.
- Do not commit, tag, push, or modify release metadata beyond docs required by the feature.
- Do not add broad `allow`, `unwrap`, or `expect` in runtime paths for recoverable updater failures.

**Verification**
- Run:
  - `cargo fmt --check`
  - `cargo check`
  - `cargo test`
  - `cargo clippy -- -D warnings`
  - `cargo run --bin magi-code -- --help`

## Open Risks / Unknowns

- **Observed:** `src/update_check.rs` currently builds Mission Control notice commands with HTTPS; self-update must use SSH. Implementation must avoid accidentally changing PRD-0034 behavior unless deliberately documented and tested.
- **Observed:** PRD-0035 leaves release-discovery source open. The likely minimal path is to reuse unauthenticated GitHub Releases metadata from PRD-0034, but protected/private release distribution might require authenticated Git tag discovery later.
- **Observed:** Raw Cargo/Git stdout/stderr may contain credential-bearing diagnostics. The plan therefore requires bounded captured output or a sanitizing writer/filter before display; direct raw passthrough is disallowed.
- **Inferred:** Capturing output improves sanitization guarantees but may degrade interactive SSH/Git prompts. If interactive prompts are required, implement a redacting line/filter boundary instead of raw passthrough and document the behavior.
- **Unknown:** Behavior when launched from a source checkout or non-Cargo-installed binary is limited to Cargo install semantics; docs should state `--update` reinstalls into Cargo's configured bin directory and PATH ordering may determine which binary runs next.
- **Unknown:** Whether Mission Control update notification should switch its copy to `magi-code --update` after this ships. Treat as documentation/product decision unless PRD-0035 acceptance is expanded.
