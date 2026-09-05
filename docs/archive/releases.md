# Historical release records and prior guide

Archived snapshot of the former `docs/release.md`, including per-version records, the crates.io incident, and earlier checklists. Original content below is preserved; it is not the current release procedure or evidence that every listed step was executed.

Use the [current release procedure](../release.md) for new releases. The prompt-guidance evaluation harness and root `--dump-prompt` mode mentioned in older records were retired on 2026-08-30.

---

# Release Process

`magi-code` uses crates.io as normal package distribution. GitHub tags and releases remain immutable source/release references. `main` is development-only.

## Normal crates.io release flow

1. Start from clean, merged `main`; choose unused exact `VERSION=X.Y.Z` and matching `TAG=vX.Y.Z` for `CRATE=magi-code`.
2. Update `Cargo.toml`, `Cargo.lock`, `CHANGELOG.md`, `README.md`, and this document. Keep non-empty release notes below an empty `Unreleased` heading.
3. Review license and package metadata. Retain Apache License 2.0 plus Commons Clause License Condition v1.0 wording: source-available and non-OSI; modification, free redistribution, and free sublicensing remain allowed with required notices; internal commercial use remains allowed; paid sale of magi-code or a substantially functionality-derived paid product/service is prohibited. Cargo must retain `license-file = "LICENSE"`, not a combined SPDX expression.
4. Run `cargo fmt --check`, `cargo check --locked`, `cargo check --release --locked`, locked tests, clippy, help, version, package/archive, extracted-package install, and publish dry-run checks. Inspect the archive for required runtime files, `LICENSE`, README, and absence of credentials/private fixtures.
5. Before publication, extract the exact `target/package/${CRATE}-${VERSION}.crate` outside the repository and run `cargo install --path "$TMP_DIR/${CRATE}-${VERSION}" --locked --root "$INSTALL_ROOT" --target-dir "$INSTALL_TARGET"` without `--debug` or `--update`; Cargo's default `cargo install` profile is release. Verify help and exact `magi-code VERSION`, then safely clean only the temporary directories.
6. After explicit human approval, publish exact version once with `cargo publish --locked`; never retry blindly or republish an accepted version.
7. Verify crates.io exact version and isolated install. Tag only the published commit, push `main` before the immutable tag, then create a reviewed GitHub Release from changelog notes.

Do not read Cargo credentials, use `--allow-dirty`, run `cargo publish` during metadata preparation, or document `main` as a normal install target.
The prompt-guidance evaluation harness and dedicated root `--dump-prompt` mode were retired on 2026-08-30. Historical release entries below retain their original notes.

## Release `v0.74.2`

`v0.74.2` is a patch release dated `2026-09-03`. It restores reasoning-level selection across Anthropic's model catalog, including Fable and Opus, with the correct adaptive or extended-thinking request format.

Before publication and tagging:

1. Confirm `Cargo.toml` and `Cargo.lock` report `0.74.2`, the changelog section is dated `2026-09-03`, and the README exact install guidance matches.
2. Confirm Anthropic reasoning-level selection remains available across the model catalog and produces the correct adaptive or extended-thinking request format.
3. Run `cargo fmt --check`, `cargo check --locked`, `cargo check --release --locked`, `cargo test --quiet --locked`, `cargo clippy --locked -- -D warnings`, `cargo run --locked --bin magi-code -- --help`, and `cargo run --locked --bin magi-code -- --version`; require `magi-code 0.74.2` and no `--update`.
4. Package and inspect the exact `magi-code 0.74.2` archive, classify secret-scan results, install from its extracted source with Cargo's default release mode into isolated root/target directories, verify help/exact version/no `--update`, safely clean the temporary directories, and run `cargo publish --dry-run --locked`.
5. Publish exact `magi-code 0.74.2` once; verify crates.io and isolated exact-version installation before creating immutable `v0.74.2` and a reviewed GitHub Release.

Preserve Apache License 2.0 plus Commons Clause source-available/non-OSI wording and `license-file = "LICENSE"`.

## Release `v0.74.1`

`v0.74.1` is a patch release dated `2026-09-03`. It fixes Mission Control session switching so successful matching switches clear their loading state while stale or mismatched results cannot clear the current pending switch.

Before publication and tagging:

1. Confirm `Cargo.toml` and `Cargo.lock` report `0.74.1`, the changelog section is dated `2026-09-03`, and the README exact install guidance matches.
2. Confirm matching completed session switches clear loading and accept normal follow-up messages, while stale or mismatched results preserve the current pending state.
3. Run `cargo fmt --check`, `cargo check --locked`, `cargo check --release --locked`, `cargo test --quiet --locked`, `cargo clippy --locked -- -D warnings`, `cargo run --locked --bin magi-code -- --help`, and `cargo run --locked --bin magi-code -- --version`; require `magi-code 0.74.1` and no `--update`.
4. Package and inspect the exact `magi-code 0.74.1` archive, classify secret-scan results, install from its extracted source with Cargo's default release mode into isolated root/target directories, verify help/exact version/no `--update`, safely clean the temporary directories, and run `cargo publish --dry-run --locked`.
5. Publish exact `magi-code 0.74.1` once; verify crates.io and isolated exact-version installation before creating immutable `v0.74.1` and a reviewed GitHub Release.

Preserve Apache License 2.0 plus Commons Clause source-available/non-OSI wording and `license-file = "LICENSE"`.

## Release `v0.74.0`

`v0.74.0` is a minor release dated `2026-09-03`. It adds private full-session ZIP export and live selected-subagent token usage, improves compaction summaries and failure recovery, collapses large Mission Control pastes, reduces default local-file read size, and removes duplicate tool descriptions from normal prompts.

Before publication and tagging:

1. Confirm `Cargo.toml` and `Cargo.lock` report `0.74.0`, the changelog section is dated `2026-09-03`, and the README exact install guidance matches.
2. Confirm exported archives remain private and bounded, selected-subagent token usage remains display-only, compaction and failure summaries preserve durable replay behavior, collapsed pastes retain their full editable payload, local reads keep the 2,000-line maximum, role wrappers use profile persona names, and provider-native tool descriptions remain available without prompt duplication.
3. Run `cargo fmt --check`, `cargo check --locked`, `cargo check --release --locked`, `cargo test --quiet --locked`, `cargo clippy --locked -- -D warnings`, `cargo run --locked --bin magi-code -- --help`, and `cargo run --locked --bin magi-code -- --version`; require `magi-code 0.74.0` and no `--update`.
4. Package and inspect the exact `magi-code 0.74.0` archive, classify secret-scan results, install from its extracted source with Cargo's default release mode into isolated root/target directories, verify help/exact version/no `--update`, safely clean the temporary directories, and run `cargo publish --dry-run --locked`.
5. Publish exact `magi-code 0.74.0` once; verify crates.io and isolated exact-version installation before creating immutable `v0.74.0` and a reviewed GitHub Release.

Preserve Apache License 2.0 plus Commons Clause source-available/non-OSI wording and `license-file = "LICENSE"`.

## Release `v0.73.1`

`v0.73.1` is a patch release dated `2026-09-02`. It improves Mission Control focus, shortcuts, labels, and panel controls; surfaces automatic subagent compaction activity; bounds protocol and configuration reads; and documents session-store filesystem invariants.

Before publication and tagging:

1. Confirm `Cargo.toml` and `Cargo.lock` report `0.73.1`, the changelog section is dated `2026-09-02`, and the README exact install guidance matches.
2. Confirm Mission Control focus and shortcut changes remain display-only, nested subagent compaction activity preserves execution behavior, LSP/MCP/settings/auth reads reject oversized input before allocation or parsing, and session-store safety documentation matches implementation invariants.
3. Run `cargo fmt --check`, `cargo check --locked`, `cargo check --release --locked`, `cargo test --quiet --locked`, `cargo clippy --locked -- -D warnings`, `cargo run --locked --bin magi-code -- --help`, and `cargo run --locked --bin magi-code -- --version`; require `magi-code 0.73.1` and no `--update`.
4. Package and inspect the exact `magi-code 0.73.1` archive, classify secret-scan results, install from its extracted source with Cargo's default release mode into isolated root/target directories, verify help/exact version/no `--update`, safely clean the temporary directories, and run `cargo publish --dry-run --locked`.
5. Publish exact `magi-code 0.73.1` once; verify crates.io and isolated exact-version installation before creating immutable `v0.73.1` and a reviewed GitHub Release.

Preserve Apache License 2.0 plus Commons Clause source-available/non-OSI wording and `license-file = "LICENSE"`.

## Release `v0.73.0`

`v0.73.0` is a minor release dated `2026-08-30`. It adds vertical Activity/Summary right-column tabs and a configurable automatic-compaction run cap, removes the standalone eval subsystem and root prompt-dump mode, and fixes transcript scrolling, delayed Codex reasoning options, and Codex Fast routing hints.

Before publication and tagging:

1. Confirm `Cargo.toml` and `Cargo.lock` report `0.73.0`, the changelog section is dated `2026-08-30`, and the README exact install guidance matches.
2. Confirm right-column tab and Alt-A behavior remains display-only, the automatic-compaction cap preserves its default and unlimited mode, prompt-dump/eval removal matches ADR-0063, transcript scrolling remains exact, fresh Codex reasoning options survive delayed startup metadata, and runtime/view-image Codex requests carry only validated normalized routing hints.
3. Run `cargo fmt --check`, `cargo check --locked`, `cargo check --release --locked`, `cargo test --quiet --locked`, `cargo clippy --locked -- -D warnings`, `cargo run --locked --bin magi-code -- --help`, and `cargo run --locked --bin magi-code -- --version`; require `magi-code 0.73.0` and no `--update`.
4. Package and inspect the exact `magi-code 0.73.0` archive, classify secret-scan results, install from its extracted source with Cargo's default release mode into isolated root/target directories, verify help/exact version/no `--update`, safely clean the temporary directories, and run `cargo publish --dry-run --locked`.
5. Publish exact `magi-code 0.73.0` once; verify crates.io and isolated exact-version installation before creating immutable `v0.73.0` and a reviewed GitHub Release.

Preserve Apache License 2.0 plus Commons Clause source-available/non-OSI wording and `license-file = "LICENSE"`.


## Release `v0.72.0`

`v0.72.0` is a minor release dated `2026-08-29`. It migrates settings to grouped schema v2, adds native bounded ranked grep, narrows the supported Rust library facade, restores subagent session history, hardens authentication and security boundaries, and reorganizes internal runtime and Mission Control ownership.

Before publication and tagging:

1. Confirm `Cargo.toml` and `Cargo.lock` report `0.72.0`, the changelog section is dated `2026-08-29`, and the README exact install guidance matches.
2. Confirm schema-v2 migration preserves unknown fields, project override behavior, and exact pre-migration backups; native grep preserves bounded ranked/raw behavior and deterministic pagination; the narrowed library facade matches the intended breaking change; restored sessions rebuild durable subagent state; and authentication, settings, MCP, subprocess, transcript, activity, picker, and internal ownership changes preserve documented security and runtime behavior.
3. Run `cargo fmt --check`, `cargo check --locked`, `cargo check --release --locked`, `cargo test --quiet --locked`, `cargo clippy --locked -- -D warnings`, `cargo run --locked --bin magi-code -- --help`, and `cargo run --locked --bin magi-code -- --version`; require `magi-code 0.72.0` and no `--update`.
4. Package and inspect the exact `magi-code 0.72.0` archive, classify secret-scan results, install from its extracted source with Cargo's default release mode into isolated root/target directories, verify help/exact version/no `--update`, safely clean the temporary directories, and run `cargo publish --dry-run --locked`.
5. Publish exact `magi-code 0.72.0` once; verify crates.io and isolated exact-version installation before creating immutable `v0.72.0` and a reviewed GitHub Release.

Preserve Apache License 2.0 plus Commons Clause source-available/non-OSI wording and `license-file = "LICENSE"`.


## Release `v0.71.0`

`v0.71.0` is a minor release dated `2026-08-28`. It unifies Fast mode across compatible providers, moves blocking Mission Control work off the UI thread, improves tool and rendering performance, hardens rewind and session replay integrity, validates launch errors earlier, and reorganizes internal ownership without changing public APIs or settings schema.

Before publication and tagging:

1. Confirm `Cargo.toml` and `Cargo.lock` report `0.71.0`, the changelog section is dated `2026-08-28`, and the README exact install guidance matches.
2. Confirm global and custom-provider Fast capability behavior matches ADR-0061; Mission Control rewind, model-selection, and compaction preparation remain worker-owned with reliable completion; rewind restore/delete stays no-follow, race-safe, and hash-validated; foreign-session and invalid-UTF-8 replay remains bounded and correct; launch validation causes no state mutation; critical queued tail events are preserved; and performance/refactoring changes preserve documented behavior, public APIs, CLI, and settings schema.
3. Run `cargo fmt --check`, `cargo check --locked`, `cargo check --release --locked`, `cargo test --quiet --locked`, `cargo clippy --locked -- -D warnings`, `cargo run --locked --bin magi-code -- --help`, and `cargo run --locked --bin magi-code -- --version`; require `magi-code 0.71.0` and no `--update`.
4. Package and inspect the exact `magi-code 0.71.0` archive, classify secret-scan results, install from its extracted source with Cargo's default release mode into isolated root/target directories, verify help/exact version/no `--update`, safely clean the temporary directories, and run `cargo publish --dry-run --locked`.
5. Publish exact `magi-code 0.71.0` once; verify crates.io and isolated exact-version installation before creating immutable `v0.71.0` and a reviewed GitHub Release.

Preserve Apache License 2.0 plus Commons Clause source-available/non-OSI wording and `license-file = "LICENSE"`.


## Release `v0.70.1`

`v0.70.1` is a patch release dated `2026-08-27`. It improves runtime performance and durability across skill discovery, checkpoint persistence, session replay, context projection, repository mapping, and repeated setup paths; it also fixes browser-process cleanup and cross-server MCP contention.

Before publication and tagging:

1. Confirm `Cargo.toml` and `Cargo.lock` report `0.70.1`, the changelog section is dated `2026-08-27`, and the README exact install guidance matches.
2. Confirm lazy skill reads remain bounded and no-follow, checkpoint records remain durable and recover torn tails, reused replay/projection/setup state preserves invalidation and diagnostics, repository-map caching preserves output, browser cleanup releases only magi-code's named instance, and MCP calls remain serialized per server without cross-server lock contention.
3. Run `cargo fmt --check`, `cargo check --locked`, `cargo check --release --locked`, `cargo test --quiet --locked`, `cargo clippy --locked -- -D warnings`, `cargo run --locked --bin magi-code -- --help`, and `cargo run --locked --bin magi-code -- --version`; require `magi-code 0.70.1` and no `--update`.
4. Package and inspect the exact `magi-code 0.70.1` archive, classify secret-scan results, install from its extracted source with Cargo's default release mode into isolated root/target directories, verify help/exact version/no `--update`, safely clean the temporary directories, and run `cargo publish --dry-run --locked`.
5. Publish exact `magi-code 0.70.1` once; verify crates.io and isolated exact-version installation before creating immutable `v0.70.1` and a reviewed GitHub Release.

Preserve Apache License 2.0 plus Commons Clause source-available/non-OSI wording and `license-file = "LICENSE"`.


## Release `v0.70.0`

`v0.70.0` is a minor release dated `2026-08-27`. It adds per-subagent tool restrictions and read-only session compression measurement, replaces Mission Control provider login with a staged connection flow, and includes internal ownership splits, deterministic test fixes, transcript spacing, and a corrected strict `web_extract` schema.

Before publication and tagging:

1. Confirm `Cargo.toml` and `Cargo.lock` report `0.70.0`, the changelog section is dated `2026-08-27`, and the README exact install guidance matches.
2. Confirm subagent tool restrictions remain isolated and additive, session compression measurement is read-only and bounded, Mission Control login keeps credentials out of transient rendering, and `web_extract` requires explicit null placeholders only for operation-unused arguments.
3. Run `cargo fmt --check`, `cargo check --locked`, `cargo check --release --locked`, `cargo test --quiet --locked`, `cargo clippy --locked -- -D warnings`, `cargo run --locked --bin magi-code -- --help`, and `cargo run --locked --bin magi-code -- --version`; require `magi-code 0.70.0` and no `--update`.
4. Package and inspect the exact `magi-code 0.70.0` archive, classify secret-scan results, install from its extracted source with Cargo's default release mode into isolated root/target directories, verify help/exact version/no `--update`, safely clean the temporary directories, and run `cargo publish --dry-run --locked`.
5. Publish exact `magi-code 0.70.0` once; verify crates.io and isolated exact-version installation before creating immutable `v0.70.0` and a reviewed GitHub Release.

Preserve Apache License 2.0 plus Commons Clause source-available/non-OSI wording and `license-file = "LICENSE"`.


## Release `v0.69.3`

`v0.69.3` is a patch release dated `2026-08-26`. It improves Mission Control transcript spacing and Activity Tree `hash_edit` summaries, expands safe tool-output compression, and aggregates automatic session-pruning warnings.

Before publication and tagging:

1. Confirm `Cargo.toml` and `Cargo.lock` report `0.69.3`, the changelog section is dated `2026-08-26`, and the README exact install guidance matches.
2. Confirm transcript spacing remains display-only, Activity Tree `hash_edit` summaries remain bounded and operation-first, tool-output compression only expands the documented strict command forms, and unreadable-session pruning failures are aggregated without hiding successful pruning.
3. Run `cargo fmt --check`, `cargo check --locked`, `cargo check --release --locked`, `cargo test --quiet --locked`, `cargo clippy --locked -- -D warnings`, `cargo run --locked --bin magi-code -- --help`, and `cargo run --locked --bin magi-code -- --version`; require `magi-code 0.69.3` and no `--update`.
4. Package and inspect the exact `magi-code 0.69.3` archive, classify secret-scan results, install from its extracted source with Cargo's default release mode into isolated root/target directories, verify help/exact version/no `--update`, safely clean the temporary directories, and run `cargo publish --dry-run --locked`.
5. Publish exact `magi-code 0.69.3` once; verify crates.io and isolated exact-version installation before creating immutable `v0.69.3` and a reviewed GitHub Release.

Preserve Apache License 2.0 plus Commons Clause source-available/non-OSI wording and `license-file = "LICENSE"`.

## Release `v0.69.2`

`v0.69.2` is a patch release dated `2026-08-26`. It improves Mission Control transcript and Activity Tree context and hardens opt-in tool-output compression.

Before publication and tagging:

1. Confirm `Cargo.toml` and `Cargo.lock` report `0.69.2`, the changelog section is dated `2026-08-26`, and the README exact install guidance matches.
2. Confirm user transcript timestamps remain excluded from copied text, session spacing and bounded Activity Tree summaries/previews render correctly, URL targets stay private, and output compression conservatively preserves passthrough and diagnostic output for both `bash` and `shell`.
3. Run `cargo fmt --check`, `cargo check --locked`, `cargo check --release --locked`, `cargo test --quiet --locked`, `cargo clippy --locked -- -D warnings`, `cargo run --locked --bin magi-code -- --help`, and `cargo run --locked --bin magi-code -- --version`; require `magi-code 0.69.2` and no `--update`.
4. Package and inspect the exact `magi-code 0.69.2` archive, classify secret-scan results, install from its extracted source with Cargo's default release mode into isolated root/target directories, verify help/exact version/no `--update`, safely clean the temporary directories, and run `cargo publish --dry-run --locked`.
5. Publish exact `magi-code 0.69.2` once; verify crates.io and isolated exact-version installation before creating immutable `v0.69.2` and a reviewed GitHub Release.

Preserve Apache License 2.0 plus Commons Clause source-available/non-OSI wording and `license-file = "LICENSE"`.

## Release `v0.69.1`

`v0.69.1` is a fix-forward patch release dated `2026-08-26`. It carries forward the `0.69.0` Opaline-backed runtime theming and Mission Control prompt-editor changes and fixes release-profile compilation by aligning the debug/test-only `tui_perf_enabled` cfg with its initializer and use.

Before publication and tagging:

1. Confirm `Cargo.toml` and `Cargo.lock` report `0.69.1`, the changelog section is dated `2026-08-26`, and the README exact install guidance matches.
2. Confirm the carried-forward runtime theming and Mission Control prompt-editor scope remains unchanged, and the TUI performance field is cfg-aligned for debug/test-only builds without changing runtime behavior.
3. Run `cargo fmt --check`, `cargo check --locked`, `cargo check --release --locked`, `cargo test --quiet --locked`, `cargo clippy --locked -- -D warnings`, `cargo run --locked --bin magi-code -- --help`, and `cargo run --locked --bin magi-code -- --version`; require `magi-code 0.69.1` and no `--update`.
4. Package and inspect the exact `magi-code 0.69.1` archive, classify secret-scan results, install from its extracted source with Cargo's default release mode into isolated root/target directories, verify help/exact version/no `--update`, safely clean the temporary directories, and run `cargo publish --dry-run --locked`.
5. After explicit approval, publish exact `magi-code 0.69.1`; verify crates.io and isolated exact-version installation before creating immutable `v0.69.1` and a reviewed GitHub Release.

Preserve Apache License 2.0 plus Commons Clause source-available/non-OSI wording and `license-file = "LICENSE"`.

## Crates.io incident: `magi-code 0.69.0`

`magi-code 0.69.0` was published from commit `4295d51b25b674997c7b4853a683f063e99352ac` and then yanked after release-profile compilation failed. The root cause was a misplaced cfg: `tui_perf_enabled` was declared without the debug/test-only cfg while its initializer and use were cfg-gated, so release-profile compilation failed. The preserved checksum of the yanked package is `86297fcb9ae4d1f26d85486a202cce96d383ed8dbae9a774ef1da8c4fc8f04b3`. No `v0.69.0` Git tag or GitHub Release was created; this is not a stable GitHub release entry.

Preserve Apache License 2.0 plus Commons Clause source-available/non-OSI wording and `license-file = "LICENSE"`.

## Release `v0.68.0`

`v0.68.0` is a minor release adding global OpenAI Codex Fast mode, dual automatic-compaction thresholds, Mission Control startup and activity/transcript controls, persisted subagent compaction parity, optional HERDR reporting, and conditional static HTML extraction; it also removes Claude Code subscription support and includes bounded tool guidance and recovery, session-title, and Windows startup-pruning fixes.

Before publication and tagging:

1. Confirm `Cargo.toml` and `Cargo.lock` report `0.68.0`, changelog section is dated `2026-08-24`, and README exact install guidance matches.
2. Confirm Fast mode, dual compaction thresholds, Mission Control readiness/input/activity/timestamp behavior, subagent compaction and card-row settings, optional HERDR reporting, conditional `web_extract`, Claude Code removal, and bounded recovery/title/pruning changes match the changelog.
3. Run locked verification, inspect package/archive contents for required files and no credentials/private fixtures, and run `cargo publish --dry-run --locked`.
4. After explicit approval, publish exact `magi-code 0.68.0`; verify crates.io and isolated exact-version installation before creating immutable `v0.68.0` and reviewed GitHub Release.

Preserve Apache License 2.0 plus Commons Clause source-available/non-OSI wording and `license-file = "LICENSE"`.

## Release `v0.67.0`

`v0.67.0` is a minor release narrowing embedded LSP to opt-in post-edit diagnostic injection and shipping the merged tool-contract remediation from PR #356.

Before publication and tagging:

1. Confirm `Cargo.toml` and `Cargo.lock` report `0.67.0`, changelog section is dated `2026-08-22`, and README exact install guidance matches.
2. Confirm provider-visible LSP diagnostics/references query tools and query-only settings are absent, retained injection remains non-fatal and default-disabled, and LSP idle shutdown/recovery behavior matches PRD-0076 and ADR-0056.
3. Run locked verification, inspect package/archive contents for required files and no credentials/private fixtures, and run `cargo publish --dry-run --locked`.
4. After explicit approval, publish exact `magi-code 0.67.0`; verify crates.io and isolated exact-version installation before creating immutable `v0.67.0` and reviewed GitHub Release.

Preserve Apache License 2.0 plus Commons Clause source-available/non-OSI wording and `license-file = "LICENSE"`.
## Release `v0.66.1`

`v0.66.1` was requested as a patch release; it ships automatic session retention cleanup (`sessions.retention_days`, default `30`), Mission Control Squad card subagent task metadata, live context usage in prompt metadata, the TUI-only `--prompt` launch option, subagent transient provider stream retry, and duplicate session header suppression.

Before publication and tagging:

1. Confirm `Cargo.toml` and `Cargo.lock` report `0.66.1`, changelog section is dated `2026-08-16`, and README exact install guidance matches.
2. Confirm retention cleanup protects the active session and honors `retention_days=0` as disabled, Squad cards keep display-only controls with pinned/follow-live selection semantics, live context usage hides unknown usage after session/model switches, `--tui --prompt` prefills and automatically submits the unchanged Mission Control prompt after startup policy and configuration loading succeeds while editing, clearing, or submitting during startup cancels automatic submission and positional prompts remain rejected, and transient subagent provider failures retry typed transport or stream errors and HTTP `408`, `425`, `429`, `500`, `502`, `503`, or `504` once while skipping retry after detected `write` or `hash_edit` changes or batch cancellation.
3. Run locked verification, inspect package/archive contents for required files and no credentials/private fixtures, and run `cargo publish --dry-run --locked`.
4. After explicit approval, publish exact `magi-code 0.66.1`; verify crates.io and isolated exact-version installation before creating immutable `v0.66.1` and reviewed GitHub Release.

Preserve Apache License 2.0 plus Commons Clause source-available/non-OSI wording and `license-file = "LICENSE"`.

## Release `v0.66.0`

`v0.66.0` adds dedicated Mission Control transcript cards for built-in tools and Squad activity, with bounded display projections and strengthened `read` output sanitization.

Before publication and tagging:

1. Confirm `Cargo.toml` and `Cargo.lock` report `0.66.0`, changelog section is dated `2026-08-15`, and README exact install guidance matches.
2. Confirm Mission Control renders role-specific cards for browser, search, `ast_grep`, `repo_map`, `find`, `list_files`, `read`, `write`, `hash_edit`, and `view_image`; Squad controls remain display-only; previews and activity details stay separate from provider output and sessions; and `read` paths, omissions, credential-like values, and control characters are handled safely.
3. Run locked verification, inspect package/archive contents for required files and no credentials/private fixtures, and run `cargo publish --dry-run --locked`.
4. After explicit approval, publish exact `magi-code 0.66.0`; verify crates.io and isolated exact-version installation before creating immutable `v0.66.0` and reviewed GitHub Release.

Preserve Apache License 2.0 plus Commons Clause source-available/non-OSI wording and `license-file = "LICENSE"`.


## User install and source fallback

```sh
cargo install magi-code --version X.Y.Z --locked
cargo install magi-code --version X.Y.Z --locked --force
```

Git tag source fallback remains:

```sh
cargo install --git ssh://git@github.com/magimetal/magi-code.git --tag vX.Y.Z --locked magi-code
```

`magi-code` has no self-update command. GitHub tags remain immutable release references.

## Release verification commands

```sh
cargo fmt --check
cargo check --locked
cargo check --release --locked
cargo test --quiet --locked
cargo clippy --locked -- -D warnings
cargo run --locked --bin magi-code -- --help
cargo run --locked --bin magi-code -- --version
cargo package --list
cargo package --locked
```

Before `cargo publish --dry-run --locked`, extract the exact packaged source outside the repository and validate its default-release install in isolated root and target directories. Do not pass `--debug` or `--update`:

```sh
TMP_DIR=
INSTALL_ROOT=
INSTALL_TARGET=
cleanup_install_check() {
  cleanup_status=$?
  cleanup_failed=0
  if [ -n "$INSTALL_TARGET" ] && [ -d "$INSTALL_TARGET" ]; then
    if ! trash "$INSTALL_TARGET" >/dev/null 2>&1; then
      cleanup_failed=1
    fi
  fi
  if [ -n "$INSTALL_ROOT" ] && [ -d "$INSTALL_ROOT" ]; then
    if ! trash "$INSTALL_ROOT" >/dev/null 2>&1; then
      cleanup_failed=1
    fi
  fi
  if [ -n "$TMP_DIR" ] && [ -d "$TMP_DIR" ]; then
    if ! trash "$TMP_DIR" >/dev/null 2>&1; then
      cleanup_failed=1
    fi
  fi
  if [ "$cleanup_failed" -ne 0 ]; then
    printf '%s\n' 'error: failed to clean temporary package directories' >&2
    if [ "$cleanup_status" -eq 0 ]; then
      return 1
    fi
  fi
  return "$cleanup_status"
}
TMP_DIR="$(mktemp -d 2>/dev/null)"
TMP_DIR_STATUS=$?
trap 'cleanup_install_check || exit $?' EXIT
if [ "$TMP_DIR_STATUS" -ne 0 ]; then
  printf '%s\n' 'error: failed to create temporary extraction directory' >&2
  exit "$TMP_DIR_STATUS"
fi
if [ -z "$TMP_DIR" ] || [ ! -d "$TMP_DIR" ]; then
  printf '%s\n' 'error: temporary extraction directory is invalid' >&2
  exit 1
fi
ARCHIVE="target/package/${CRATE}-${VERSION}.crate"
if tar -xzf "$ARCHIVE" -C "$TMP_DIR" >/dev/null 2>&1; then
  :
else
  EXTRACTION_STATUS=$?
  printf '%s\n' 'error: package extraction failed' >&2
  exit "$EXTRACTION_STATUS"
fi
PACKAGE_ROOT="$TMP_DIR/${CRATE}-${VERSION}"
if [ ! -d "$PACKAGE_ROOT" ]; then
  printf '%s\n' 'error: extracted package root is missing' >&2
  exit 1
fi
INSTALL_ROOT="$(mktemp -d 2>/dev/null)"
INSTALL_ROOT_STATUS=$?
if [ "$INSTALL_ROOT_STATUS" -ne 0 ]; then
  printf '%s\n' 'error: failed to create isolated install root' >&2
  exit "$INSTALL_ROOT_STATUS"
fi
if [ -z "$INSTALL_ROOT" ] || [ ! -d "$INSTALL_ROOT" ]; then
  printf '%s\n' 'error: isolated install root is invalid' >&2
  exit 1
fi
INSTALL_TARGET="$(mktemp -d 2>/dev/null)"
INSTALL_TARGET_STATUS=$?
if [ "$INSTALL_TARGET_STATUS" -ne 0 ]; then
  printf '%s\n' 'error: failed to create isolated install target' >&2
  exit "$INSTALL_TARGET_STATUS"
fi
if [ -z "$INSTALL_TARGET" ] || [ ! -d "$INSTALL_TARGET" ]; then
  printf '%s\n' 'error: isolated install target is invalid' >&2
  exit 1
fi
if cargo install --path "$PACKAGE_ROOT" --locked \
  --root "$INSTALL_ROOT" --target-dir "$INSTALL_TARGET" >/dev/null 2>&1; then
  :
else
  CARGO_INSTALL_STATUS=$?
  printf '%s\n' 'error: cargo install failed' >&2
  exit "$CARGO_INSTALL_STATUS"
fi
if INSTALL_HELP="$("$INSTALL_ROOT/bin/magi-code" --help 2>/dev/null)"; then
  :
else
  HELP_STATUS=$?
  printf '%s\n' 'error: installed --help failed' >&2
  exit "$HELP_STATUS"
fi
if printf '%s\n' "$INSTALL_HELP"; then
  :
else
  HELP_OUTPUT_STATUS=$?
  printf '%s\n' 'error: failed to print installed help' >&2
  exit "$HELP_OUTPUT_STATUS"
fi
case "$INSTALL_HELP" in
  *--update*)
    printf '%s\n' 'error: installed help unexpectedly advertises --update' >&2
    exit 1
    ;;
esac
if INSTALL_VERSION="$("$INSTALL_ROOT/bin/magi-code" --version 2>/dev/null)"; then
  :
else
  VERSION_STATUS=$?
  printf '%s\n' 'error: installed --version failed' >&2
  exit "$VERSION_STATUS"
fi
if [ "$INSTALL_VERSION" = "magi-code $VERSION" ]; then
  :
else
  printf '%s\n' 'error: installed version does not match requested version' >&2
  exit 1
fi
cleanup_install_check
cleanup_status=$?
if [ "$cleanup_status" -ne 0 ]; then
  exit "$cleanup_status"
fi
trap - EXIT
if cargo publish --dry-run --locked; then
  :
else
  DRY_RUN_STATUS=$?
  printf '%s\n' 'error: cargo publish dry-run failed' >&2
  exit "$DRY_RUN_STATUS"
fi
```

Do not run `cargo publish` until later operator approval.

## Release policy

- One stable package version and matching immutable `vMAJOR.MINOR.PATCH` GitHub release.
- Never move, delete, or retag published release tags.
- Every stable release needs matching `CHANGELOG.md` entry and GitHub Release notes.

## Release `v0.65.0`

`v0.65.0` adds independent absolute-path controls for all built-in tools, collapses selected-activity metadata by default, and clarifies OpenAI Responses retry recovery and model-metadata diagnostics.

Before publication and tagging:

1. Confirm `Cargo.toml` and `Cargo.lock` report `0.65.0`, changelog section is dated `2026-08-13`, and README exact install guidance matches.
2. Confirm `tools.diagnostics.absolute_paths` and `tools.references.absolute_paths` default to `true`, the remaining built-in tool path policies remain independently enforced, selected-activity metadata stays collapsed by default without losing sanitized details, and OpenAI Responses diagnostics keep ordinary first-attempt success silent, report successful retry recovery once, and treat requested/provider-reported model differences as observability signals rather than proof of substitution.
3. Run locked verification, inspect package/archive contents for required files and no credentials/private fixtures, and run `cargo publish --dry-run --locked`.
4. After explicit approval, publish exact `magi-code 0.65.0`; verify crates.io and isolated exact-version installation before creating immutable `v0.65.0` and reviewed GitHub Release.

Preserve Apache License 2.0 plus Commons Clause source-available/non-OSI wording and `license-file = "LICENSE"`.
## Release `v0.64.2`

`v0.64.2` fixes Mission Control reasoning-summary transcript runs rendering as one card across full, windowed, and reverse-scroll paths while preserving provider identity reconciliation and persisted session schema.

Before publication and tagging:

1. Confirm `Cargo.toml` and `Cargo.lock` report `0.64.2`, changelog section is dated `2026-08-12`, and README exact install guidance matches.
2. Confirm reasoning-summary transcript rendering stays one card across full, windowed, and reverse-scroll paths, with provider identity reconciliation and persisted session schema preserved.
3. Run locked verification, inspect package/archive contents for required files and no credentials/private fixtures, and run `cargo publish --dry-run --locked`.
4. After explicit approval, publish exact `magi-code 0.64.2`; verify crates.io and isolated exact-version installation before creating immutable `v0.64.2` and reviewed GitHub Release.

Preserve Apache License 2.0 plus Commons Clause source-available/non-OSI wording and `license-file = "LICENSE"`.
## Release `v0.64.1`

`v0.64.1` fixes Mission Control streamed assistant completion reconciliation and resumed-session assistant hydration, and compacts prompt metadata display.

Before publication and tagging:

1. Confirm `Cargo.toml` and `Cargo.lock` report `0.64.1`, changelog section is dated `2026-08-12`, and README exact install guidance matches.
2. Confirm streamed assistant completion reconciliation handles diagnostic and non-semantic events without duplicate transcript cards, split-secret redaction remains preserved, resumed sessions hydrate segmented and cumulative assistant output around tool calls, and prompt metadata shows compact provider/model (reasoning-level) information.
3. Run locked verification, inspect package/archive contents for required files and no credentials/private fixtures, and run `cargo publish --dry-run --locked`.
4. After explicit approval, publish exact `magi-code 0.64.1`; verify crates.io and isolated exact-version installation before creating immutable `v0.64.1` and reviewed GitHub Release.

Preserve Apache License 2.0 plus Commons Clause source-available/non-OSI wording and `license-file = "LICENSE"`.

## Release `v0.64.0`

`v0.64.0` adds complete selected-activity tool details with secure redaction and durable reconciliation, cleans up hook descendants after successful execution, and clarifies exact-version release authorization.

Before publication and tagging:

1. Confirm `Cargo.toml` and `Cargo.lock` report `0.64.0`, changelog section is dated `2026-08-11`, and README exact install guidance matches.
2. Confirm selected-activity details preserve complete redacted tool data through hydration, cancellation, and failure reconciliation, successful hooks clean up descendants, and release authorization remains scoped to one unchanged run.
3. Run locked verification, inspect package/archive contents for required files and no credentials/private fixtures, and run `cargo publish --dry-run --locked`.
4. After explicit approval, publish exact `magi-code 0.64.0`; verify crates.io and isolated exact-version installation before creating immutable `v0.64.0` and reviewed GitHub Release.

Preserve Apache License 2.0 plus Commons Clause source-available/non-OSI wording and `license-file = "LICENSE"`.

## Release `v0.63.4`

`v0.63.4` is a patch release fixing automatic compaction across settled tool continuations, bounding and redacting OpenAI Codex session-title generation, and skipping outside-cwd checkpoint snapshots.

Before publication and tagging:

1. Confirm `Cargo.toml` and `Cargo.lock` report `0.63.4`, changelog section is dated `2026-08-11`, and README exact install guidance matches.
2. Confirm eligible settled tool continuations compact before another provider request, recovery paths remain excluded, repeated compaction requires new provider-visible growth and remains capped at four attempts, title generation is bounded and redacted, and outside-cwd checkpoint paths create no artifacts.
3. Run locked verification, inspect package/archive contents for required files and no credentials/private fixtures, and run `cargo publish --dry-run --locked`.
4. After explicit approval, publish exact `magi-code 0.63.4`; verify crates.io and isolated exact-version installation before creating immutable `v0.63.4` and reviewed GitHub Release.

Preserve Apache License 2.0 plus Commons Clause source-available/non-OSI wording and `license-file = "LICENSE"`.

## Release `v0.63.3`

`v0.63.3` is a patch release improving incomplete provider stream recovery and Mission Control prompt input responsiveness.

Before publication and tagging:

1. Confirm `Cargo.toml` and `Cargo.lock` report `0.63.3`, changelog section is dated `2026-08-10`, and README exact install guidance matches.
2. Confirm recoverable partial text and parser-only tool-call progress continue at most once without executing or replaying incomplete tool arguments, and Mission Control paste bursts remain responsive while critical state changes redraw immediately.
3. Run locked verification, inspect package/archive contents for required files and no credentials/private fixtures, and run `cargo publish --dry-run --locked`.
4. After explicit approval, publish exact `magi-code 0.63.3`; verify crates.io and isolated exact-version installation before creating immutable `v0.63.3` and reviewed GitHub Release.

Preserve Apache License 2.0 plus Commons Clause source-available/non-OSI wording and `license-file = "LICENSE"`.

## Release `v0.63.2`

`v0.63.2` is a patch release recovering automatic compaction when tool output or steering growth makes an in-turn provider continuation exceed the context budget.

Before publication and tagging:

1. Confirm `Cargo.toml` and `Cargo.lock` report `0.63.2`, changelog section is dated `2026-08-10`, and README exact install guidance matches.
2. Confirm continuation overflow preserves partial assistant and tool output, compacts eligible durable sessions at most once, resumes the interrupted run, and does not compact when persistence is degraded or the static prompt alone exceeds the budget.
3. Run locked verification, inspect package/archive contents for required files and no credentials/private fixtures, and run `cargo publish --dry-run --locked`.
4. After explicit approval, publish exact `magi-code 0.63.2`; verify crates.io and isolated exact-version installation before creating immutable `v0.63.2` and reviewed GitHub Release.

Preserve Apache License 2.0 plus Commons Clause source-available/non-OSI wording and `license-file = "LICENSE"`.

## Release `v0.63.1`

`v0.63.1` is a patch release removing the experimental TUI2 workspace shell, fixing Mission Control scrollbar indicators and oversized-input automatic-compaction preflight, and correcting fast-hook `BrokenPipe` classification.

Before publication and tagging:

1. Confirm `Cargo.toml` and `Cargo.lock` report `0.63.1`, changelog section is dated `2026-08-10`, and README exact install guidance matches.
2. Run locked verification, inspect package/archive contents for required files and no credentials/private fixtures, and run `cargo publish --dry-run --locked`.
3. After explicit approval, publish exact `magi-code 0.63.1`; verify crates.io and isolated exact-version installation before creating immutable `v0.63.1` and reviewed GitHub Release.

Preserve Apache License 2.0 plus Commons Clause source-available/non-OSI wording and `license-file = "LICENSE"`.

## Release `v0.63.0`

`v0.63.0` adds opt-in automatic session compaction after clean completed turns for persisted primary sessions. Threshold projection includes next input and enabled provider-visible tool schemas; successful compaction rotates physical history and durably continues with pending steering or labeled lowercase `continue`.

Before publication and tagging:

1. Confirm `Cargo.toml` and `Cargo.lock` report `0.63.0`, changelog section is dated `2026-08-09`, and README exact install guidance matches.
2. Confirm automatic compaction remains default-disabled, validates exactly one percentage/token threshold, excludes ineligible or incomplete turns, preserves checkpoint authority on failures, and cannot recursively continue within one top-level run.
3. Run all locked verification commands above, inspect package/archive contents and secret-scan classifications, and run `cargo publish --dry-run --locked`.
4. After explicit approval, publish `magi-code 0.63.0`; verify exact-version install before creating immutable `v0.63.0` and reviewed GitHub Release.

Do not publish, tag, or push from dirty or unreviewed state. Preserve Apache License 2.0 plus Commons Clause source-available/non-OSI wording and `license-file = "LICENSE"`.

## Release `v0.62.0`

`v0.62.0` includes Perforce ignore support across repository search and mapping tools, plus current scrollbar fixes and release-process documentation updates.

Before publication and tagging:

1. Confirm `Cargo.toml` and `Cargo.lock` report `0.62.0`, changelog section is dated `2026-08-09`, and README exact install guidance matches.
2. Confirm Perforce support covers shared walking for `find`, `grep`, `repo_map`, and directory `ast_grep`, with default/nested/configured `P4IGNORE` sources and bounded configuration reads.
3. Run all locked verification commands above, inspect package/archive contents, and run `cargo publish --dry-run --locked`.
4. After explicit approval, publish `magi-code 0.62.0`; verify exact-version install before creating immutable `v0.62.0` and reviewed GitHub Release.

Do not publish, tag, or push from dirty or unreviewed state. Preserve Apache License 2.0 plus Commons Clause source-available/non-OSI wording and `license-file = "LICENSE"`.

## Release `v0.61.0`

`v0.61.0` was first crates.io publication, moving normal installation to Cargo while retaining immutable GitHub source/release references.

Release evidence required matching `Cargo.toml`, `Cargo.lock`, changelog, README, locked gates, package/archive inspection, publish dry-run, exact-version install, Apache License 2.0 plus Commons Clause source-available/non-OSI presentation, and immutable `v0.61.0` alignment.

## Release `v0.60.0`

`v0.60.0` hardens reasoning-summary identity/deduplication and bounds provider, subagent, and hook worker shutdown after cancellation.

Before tagging `v0.60.0`:

1. Confirm `Cargo.toml` has `version = "0.60.0"` and README badges or version references match.
2. Confirm the `v0.60.0` changelog calls out reasoning-summary identity/deduplication, bounded provider/subagent/hook worker shutdown after cancellation, and default-parallel provider test stabilization.
3. Verify locally: `cargo fmt --check`, `cargo check`, `cargo test --quiet`, `cargo clippy -- -D warnings`, `cargo run --bin magi-code -- --help`, `cargo run --bin magi-code -- --version`.
4. Confirm `magi-code --version` prints `magi-code 0.60.0`.
5. Commit with subject `release: v0.60.0`.
6. Create and push the immutable annotated tag `v0.60.0`.
7. Publish a stable, non-draft, non-prerelease GitHub Release for `v0.60.0` using changelog notes.

Do not tag `v0.60.0` while its shipped changes remain only under `Unreleased`, while Cargo/README versions still report an older version, or from a dirty working tree.

## Release `v0.59.0`

`v0.59.0` is a minor release making `web_search` queries-only, improving test isolation, and fixing session discovery, transcript rendering/redaction, Mission Control diagnostics, and mutable-file grep safety.

Before tagging `v0.59.0`:

1. Confirm `Cargo.toml` has `version = "0.59.0"` and README badges or version references match.
2. Confirm the `v0.59.0` changelog calls out the required `web_search.queries` array, test partitioning, issues #316/#318/#319/#321/#322, and Mission Control Git diff pane removal.
3. Verify locally: `cargo fmt --check`, `cargo check`, `cargo test --quiet`, `cargo clippy -- -D warnings`, `cargo run --bin magi-code -- --help`, `cargo run --bin magi-code -- --version`.
4. Confirm `magi-code --version` prints `magi-code 0.59.0`.
5. Commit with subject `release: v0.59.0`.
6. Create and push the immutable annotated tag `v0.59.0`.
7. Publish a stable, non-draft, non-prerelease GitHub Release for `v0.59.0` using changelog notes.

Do not tag `v0.59.0` while its shipped changes remain only under `Unreleased`, while Cargo/README versions still report an older version, or from a dirty working tree.

## Release `v0.58.0`

`v0.58.0` is a minor release adding built-in session permission repair and hardening bounded compaction history, session filesystem boundaries, and persistence diagnostics.

Before tagging `v0.58.0`:

1. Confirm `Cargo.toml` has `version = "0.58.0"` and README badges or version references match.
2. Confirm the `v0.58.0` changelog calls out bounded `/compact` archive rotation (issue #312, ADR-0052), owner-private regular session objects and validated session-ID paths (issue #313), and built-in `sessions repair-permissions` interactive, `--yes`, and `--dry-run` modes.
3. Verify locally: `cargo fmt --check`, `cargo check`, `cargo test --quiet`, `cargo clippy -- -D warnings`, `cargo run --bin magi-code -- --help`, `cargo run --bin magi-code -- --version`.
4. Confirm `magi-code --version` prints `magi-code 0.58.0`.
5. Commit with subject `release: v0.58.0`.
6. Create and push the immutable annotated tag `v0.58.0`.
7. Publish a stable, non-draft, non-prerelease GitHub Release for `v0.58.0` using changelog notes.

Do not tag `v0.58.0` while its shipped changes remain only under `Unreleased`, while Cargo/README versions still report an older version, or from a dirty working tree.

## Release `v0.57.5`

`v0.57.5` is a patch release restoring unbounded provider tool continuation and preserving completed durable tool-call/result pairs during failed or cancelled session replay.

Before tagging `v0.57.5`:

1. Confirm `Cargo.toml` has `version = "0.57.5"` and README badges or version references match.
2. Confirm the `v0.57.5` changelog calls out removal of the accidental fixed provider tool-continuation cutoff and preservation of completed durable tool-call/result pairs during failed or cancelled replay, including oversized turns.
3. Verify locally: `cargo fmt --check`, `cargo check`, `cargo test --quiet`, `cargo clippy -- -D warnings`, `cargo run --bin magi-code -- --help`, `cargo run --bin magi-code -- --version`.
4. Confirm `magi-code --version` prints `magi-code 0.57.5`.
5. Commit with subject `release: v0.57.5`.
6. Create and push the immutable annotated tag `v0.57.5`.
7. Publish a stable, non-draft, non-prerelease GitHub Release for `v0.57.5` using changelog notes.

Do not tag `v0.57.5` while its shipped changes remain only under `Unreleased`, while Cargo/README versions still report an older version, or from a dirty working tree.

## Release `v0.57.4`

`v0.57.4` is a patch release fixing Claude Code ↔ Codex provider-switch replay compatibility.

Before tagging `v0.57.4`:

1. Confirm `Cargo.toml` has `version = "0.57.4"` and README badges or version references match.
2. Confirm the `v0.57.4` changelog calls out Codex omission of Anthropic-only `thinking` and `redacted_thinking` response items while preserving visible history and tool continuations.
3. Verify locally: `cargo fmt --check`, `cargo check`, `cargo test --quiet`, `cargo clippy -- -D warnings`, `cargo run --bin magi-code -- --help`, `cargo run --bin magi-code -- --version`.
4. Confirm `magi-code --version` prints `magi-code 0.57.4`.
5. Commit with subject `release: v0.57.4`.
6. Create and push the immutable annotated tag `v0.57.4`.
7. Publish a stable, non-draft, non-prerelease GitHub Release for `v0.57.4` using changelog notes.

Do not tag `v0.57.4` while its shipped changes remain only under `Unreleased`, while Cargo/README versions still report an older version, or from a dirty working tree.

## Release `v0.57.3`

`v0.57.3` is a patch release improving OpenAI Responses diagnostics across retries and adding capability-gated text verbosity configuration for Codex and custom Responses providers.

Before tagging `v0.57.3`:

1. Confirm `Cargo.toml` has `version = "0.57.3"` and README badges or version references match.
2. Confirm the `v0.57.3` changelog calls out bounded local-only attempt metadata across retries, requested/provider-reported model and `x-request-id` diagnostics, shared-over-legacy Codex text verbosity precedence, and explicit custom-provider capability gating.
3. Verify locally: `cargo fmt --check`, `cargo check`, `cargo test --quiet`, `cargo clippy -- -D warnings`, `cargo run --bin magi-code -- --help`, `cargo run --bin magi-code -- --version`.
4. Confirm `magi-code --version` prints `magi-code 0.57.3`.
5. Commit with subject `release: v0.57.3`.
6. Create and push the immutable annotated tag `v0.57.3`.
7. Publish a stable, non-draft, non-prerelease GitHub Release for `v0.57.3` using changelog notes.

Do not tag `v0.57.3` while its shipped changes remain only under `Unreleased`, while Cargo/README versions still report an older version, or from a dirty working tree.

## Release `v0.57.2`

`v0.57.2` is a patch release fixing models.dev metadata acquisition, current reasoning parsing, cache lifecycle, diagnostics, selected-model refresh recovery, and bounded retry behavior for issue #307.

Before tagging `v0.57.2`:

1. Confirm `Cargo.toml` has `version = "0.57.2"` and README badges or version references match.
2. Confirm the `v0.57.2` changelog calls out source-specific bounded models.dev fetches, current reasoning metadata parsing, typed/sanitized diagnostics, stale/incompatible cache invalidation, safe capability replacement, selected-model refresh recovery, bounded retries, no-match suppression, and regression coverage.
3. Verify locally: `cargo fmt --check`, `cargo check`, `cargo test --quiet`, `cargo clippy -- -D warnings`, `cargo run --bin magi-code -- --help`, `cargo run --bin magi-code -- --version`.
4. Confirm `magi-code --version` prints `magi-code 0.57.2`.
5. Commit with subject `release: v0.57.2`.
6. Create and push the immutable annotated tag `v0.57.2`.
7. Publish a stable, non-draft, non-prerelease GitHub Release for `v0.57.2` using changelog notes.

Do not tag `v0.57.2` while its shipped changes remain only under `Unreleased`, while Cargo/README versions still report an older version, or from a dirty working tree.

## Release `v0.57.1`

`v0.57.1` is a patch release hardening agent durability, Codex replay, Claude OAuth refresh, Anthropic streamed tool metadata, worker bounds, and transport deadline forwarding.

Before tagging `v0.57.1`:

1. Confirm `Cargo.toml` has `version = "0.57.1"` and README badges or version references match.
2. Confirm the `v0.57.1` changelog calls out:
   - Hardened agent durability and replay: encrypted reasoning content excluded from persisted response items, tool calls durable before dispatch, steering retained until persistence succeeds, and provider-driven tool continuations bounded at 64 per turn.
   - Fixed Codex store=false session resume failures by stripping stale server-generated reasoning/function-call item `id` and `status` fields while preserving replay-required content.
   - Hardened provider reliability: cancellation-aware Claude OAuth refresh, typed fallback classification, no literal-tilde credential fallback, strict Anthropic streamed tool metadata, bounded detachable workers, and production transport semantic deadlines.
3. Verify locally: `cargo fmt --check`, `cargo check`, `cargo test --quiet`, `cargo clippy -- -D warnings`, `cargo run --bin magi-code -- --help`, `cargo run --bin magi-code -- --version`.
4. Confirm `magi-code --version` prints `magi-code 0.57.1`.
5. Commit with subject `release: v0.57.1`.
6. Create and push the immutable annotated tag `v0.57.1`.
7. Publish a GitHub Release for `v0.57.1` using the changelog notes.

Do not tag `v0.57.1` while its shipped changes remain only under `Unreleased`, while Cargo/README versions still report an older version, or from a dirty working tree.

## Release `v0.57.0`

`v0.57.0` is a minor release reducing hot-path runtime overhead and fixing provider cache accounting, compaction fixtures, browser recovery, stale-lock/LSP/rewind diagnostics.

Before tagging `v0.57.0`:

1. Confirm `Cargo.toml` has `version = "0.57.0"` and README badges or version references match.
2. Confirm the `v0.57.0` changelog calls out:
   - Reduced hot-path work: batched streamed session persistence, eviction-proportional transcript-cap bookkeeping, and incremental hash-edit snapshot byte/LRU accounting.
   - Fixed compaction end-to-end regression fixtures to consume complete local HTTP requests deterministically and recovered browser operations after internal mutex poisoning instead of panicking.
   - Corrected provider cache accounting and opt-in behavior: nested OpenAI cache-write telemetry parses, Claude Code cached usage calibrates like Anthropic, cache controls stay absent unless configured, obsolete one-hour beta headers removed, and audit/docs report Codex cache-key scope as unverified.
   - Fixed orphaned stale-lock recovery guards, canceled LSP requests retaining pending entries, and rewind results dropping bounded redacted filesystem diagnostics.
3. Verify locally: `cargo fmt --check`, `cargo check`, `cargo test --quiet`, `cargo clippy -- -D warnings`, `cargo run --bin magi-code -- --help`, `cargo run --bin magi-code -- --version`.
4. Confirm `magi-code --version` prints `magi-code 0.57.0`.
5. Commit with subject `release: v0.57.0`.
6. Create and push the immutable annotated tag `v0.57.0`.
7. Publish a GitHub Release for `v0.57.0` using the changelog notes.

Do not tag `v0.57.0` while its shipped changes remain only under `Unreleased`, while Cargo/README versions still report an older version, or from a dirty working tree.

## Release `v0.56.3`

`v0.56.3` is a patch release hardening MCP HTTP credential transport and fixing prompt-read bounds, MCP SSE shutdown, subagent lifecycle durability, provider stream timeouts, TUI backpressure, and Claude Code static catalog metadata.

Before tagging `v0.56.3`:

1. Confirm `Cargo.toml` has `version = "0.56.3"` and README badges or version references match.
2. Confirm the `v0.56.3` changelog calls out:
   - Hardened MCP HTTP credential transport: remote plaintext HTTP rejected, URL userinfo rejected, loopback HTTP explicit, MCP/OAuth clients no longer follow redirects, OAuth discovery and stored token endpoints validated before credential dispatch.
   - Fixed issue #298: provider-visible local prompt files use bounded actual-byte reads with per-file and aggregate budgets, profile symlinks rejected, CWD-mutating config tests serialize safely.
   - Fixed MCP HTTP GET-SSE shutdown leaving idle reader threads and sockets detached (ADR-0050, issue #296).
   - Fixed issue #293 lifecycle durability: subagent scheduler joins all workers before terminal return, cancellation reaches file mutations, child session metadata survives backpressure, completed tool results persist before output delivery.
   - Fixed provider stream cleanup and timeout enforcement (closes #294).
   - Fixed issue #297: compaction terminal activity survives TUI backpressure, plain output reconciles divergent thinking summaries, experimental TUI rejects execution flags, workspace labels respect Unicode display width.
   - Fixed Claude Code static catalog metadata: aliases now provide real context/output limits (issue #287).
3. Verify locally: `cargo fmt --check`, `cargo check`, `cargo test --quiet`, `cargo clippy -- -D warnings`, `cargo run --bin magi-code -- --help`, `cargo run --bin magi-code -- --version`.
4. Confirm `magi-code --version` prints `magi-code 0.56.3`.
5. Commit with subject `release: v0.56.3`.
6. Create and push the immutable annotated tag `v0.56.3`.
7. Publish a GitHub Release for `v0.56.3` using the changelog notes.

Do not tag `v0.56.3` while its shipped changes remain only under `Unreleased`, while Cargo/README versions still report an older version, or from a dirty working tree.

## Release `v0.56.2`

`v0.56.2` is a minor release changing custom-provider GPT-like reasoning to a provider-wide capability assertion.

Before tagging `v0.56.2`:

1. Confirm `Cargo.toml` has `version = "0.56.2"` and README badges or version references match.
2. Confirm the `v0.56.2` changelog calls out:
   - Changed custom-provider GPT-like reasoning to a provider-wide capability assertion (PRD-0073, ADR-0049; supersedes ADR-0048 capability resolution).
3. Verify locally: `cargo fmt --check`, `cargo check`, `cargo test --quiet`, `cargo clippy -- -D warnings`, `cargo run --bin magi-code -- --help`, `cargo run --bin magi-code -- --version`.
4. Confirm `magi-code --version` prints `magi-code 0.56.2`.
5. Commit with subject `release: v0.56.2`.
6. Create and push the immutable annotated tag `v0.56.2`.
7. Publish a GitHub Release for `v0.56.2` using the changelog notes.

Do not tag `v0.56.2` while its shipped changes remain only under `Unreleased`, while Cargo/README versions still report an older version, or from a dirty working tree.

## Release `v0.56.1`

`v0.56.1` is a patch release fixing custom-provider reconfiguration resetting advanced fields.

Before tagging `v0.56.1`:

1. Confirm `Cargo.toml` has `version = "0.56.1"` and README badges or version references match.
2. Confirm the `v0.56.1` changelog calls out:
   - Fixed custom-provider reconfiguration (`/login custom-provider` and Mission Control) resetting advanced fields, preserving `reasoning_protocol`, `models_dev_provider`, `use_responses_endpoint`, and `extra_models`.
3. Verify locally: `cargo fmt --check`, `cargo check`, `cargo test --quiet`, `cargo clippy -- -D warnings`, `cargo run --bin magi-code -- --help`, `cargo run --bin magi-code -- --version`.
4. Confirm `magi-code --version` prints `magi-code 0.56.1`.
5. Commit with subject `release: v0.56.1`.
6. Create and push the immutable annotated tag `v0.56.1`.
7. Publish a GitHub Release for `v0.56.1` using the changelog notes.

Do not tag `v0.56.1` while its shipped changes remain only under `Unreleased`, while Cargo/README versions still report an older version, or from a dirty working tree.

## Release `v0.56.0`

`v0.56.0` is a minor release adding per-custom-provider `reasoning_protocol` setting so thinking works correctly for custom reasoning models.

Before tagging `v0.56.0`:

1. Confirm `Cargo.toml` has `version = "0.56.0"` and README badges or version references match.
2. Confirm the `v0.56.0` changelog calls out:
   - Added per-custom-provider `reasoning_protocol` setting (`gpt-like` or `anthropic-like`) for correct thinking on custom reasoning models, with Anthropic-like mode emitting thinking budgets, token ceilings, and capability-gated payloads.
3. Verify locally: `cargo fmt --check`, `cargo check`, `cargo test --quiet`, `cargo clippy -- -D warnings`, `cargo run --bin magi-code -- --help`, `cargo run --bin magi-code -- --version`.
4. Confirm `magi-code --version` prints `magi-code 0.56.0`.
5. Commit with subject `release: v0.56.0`.
6. Create and push the immutable annotated tag `v0.56.0`.
7. Publish a GitHub Release for `v0.56.0` using the changelog notes.

Do not tag `v0.56.0` while its shipped changes remain only under `Unreleased`, while Cargo/README versions still report an older version, or from a dirty working tree.

## Release `v0.55.0`

`v0.55.0` is a minor release improving Codex GPT-5.6 model routing, preserving built-in reasoning profiles across catalog refreshes, and fixing Anthropic extended-thinking continuation.

Before tagging `v0.55.0`:

1. Confirm `Cargo.toml` has `version = "0.55.0"` and README badges or version references match.
2. Confirm the `v0.55.0` changelog calls out:
   - Updated Codex model catalog client metadata and preserved built-in reasoning profiles across model catalog refreshes.
   - Fixed GPT-5.6 aliases `luna`, `terra`, and `sol`, canonical `gpt-5.6-*` slugs, and the default `gpt-5.6-sol` route.
   - Fixed Codex backend header parity so `gpt-5.6-luna` works for ChatGPT-backed OAuth accounts.
   - Fixed Anthropic extended-thinking continuation across multi-step responses.
3. Verify locally: `cargo fmt --check`, `cargo check`, `cargo test --quiet`, `cargo clippy -- -D warnings`, `cargo run --bin magi-code -- --help`, `cargo run --bin magi-code -- --version`.
4. Confirm `magi-code --version` prints `magi-code 0.55.0`.
5. Commit with subject `release: v0.55.0`.
6. Create and push the immutable annotated tag `v0.55.0`.
7. Publish a GitHub Release for `v0.55.0` using the changelog notes.

Do not tag `v0.55.0` while its shipped changes remain only under `Unreleased`, while Cargo/README versions still report an older version, or from a dirty working tree.

## Release `v0.54.1`

`v0.54.1` is a patch release fixing transcript text-selection copy mismatch, a config test self-deadlock, and adding the `/usage` Mission Control command, activity tree timestamps, eval coverage for `hash_edit`/`list_files`/`diagnostics`/`references`, the `ui-render-throttle-audit` skill, and cleanup of legacy `web_fetch`/`edit`/`skill` tool remnants.

Before tagging `v0.54.1`:

1. Confirm `Cargo.toml` has `version = "0.54.1"` and README badges or version references match.
2. Confirm the `v0.54.1` changelog calls out:
   - Fixed transcript text selection copy mismatch: copied text now threads the real transcript width through `visual_text_for_width` instead of slicing from a cached width-48 string.
   - Fixed config test self-deadlock: removed redundant outer `env_lock()` in `missing_auth_and_selection_errors_use_resolved_mc_home_paths` that re-entered the non-reentrant `Mutex` via `isolate_env()`.
   - Added `/usage` Mission Control command opening a provider usage/quota modal backed by `quota-axi --json`, with install guidance when `quota-axi` is missing.
   - Activity tree rows show a local wall-clock timestamp (`HH:MM:SS`) prefix.
   - Eval coverage for `hash_edit`, `list_files`, `diagnostics`, and `references` (3 cases each).
   - Added on-demand `ui-render-throttle-audit` agent skill for TUI frame-rate/UI-thread auditing.
   - Removed standalone `web_fetch` tool remnants in favor of `read`/`url_fetch`; deleted `ToolCapability::WebFetch`, `WebFetchArgs`, dispatch arm, prompt, and doc references.
   - Removed stale `edit` tool remnants: deleted `tools.edit` config example, settings compatibility handling, and regression tests; `hash_edit` is the sole edit path.
   - Removed standalone `skill` tool remnants from prompts/docs; `read` with `skill://` is the only skill-content access path.
   - Consolidated eval cases onto the unified `read` tool (4 → 15 cases, 75 total across 16 tools).
3. Verify locally: `cargo fmt --check`, `cargo check`, `cargo test --quiet`, `cargo clippy -- -D warnings`, `cargo run --bin magi-code -- --help`, `cargo run --bin magi-code -- --version`.
4. Confirm `magi-code --version` prints `magi-code 0.54.1`.
5. Commit with subject `release: v0.54.1`.
6. Create and push the immutable annotated tag `v0.54.1`.
7. Publish a GitHub Release for `v0.54.1` using the changelog notes.

Do not tag `v0.54.1` while its shipped changes remain only under `Unreleased`, while Cargo/README versions still report an older version, or from a dirty working tree.

## Release `v0.54.0`

`v0.54.0` is a minor release adding LSP-backed live diagnostics, `--color` CLI flag, exit-code taxonomy, and shipping security, supply-chain, and reliability fixes across subagent scheduling, MCP OAuth, redaction boundaries, session persistence races, cross-process locking, self-update supply-chain hardening, and `deny.toml` validation.

Before tagging `v0.54.0`:

1. Confirm `Cargo.toml` has `version = "0.54.0"` and README badges or version references match.
2. Confirm the `v0.54.0` changelog calls out:
   - Added LSP-backed live diagnostics (PRD-0071): opt-in `lsp.enabled=false` by default, post-`write`/`hash_edit` diagnostics injection, `diagnostics` and `references` tools, and per-server settings.
   - Added `--color <auto|always|never>` CLI flag for explicit ANSI color control (issue #264).
   - Added exit-code taxonomy: `0` success, `1` runtime/provider/tool failure, `2` usage/config/launch-validation failure (issue #264).
   - Config error messages now reference resolved `MC_HOME` paths (issue #264).
   - `NO_COLOR` now disables ANSI color only; Unicode and line-editor gating moved to TTY capability (issue #264).
   - Added `repo_map` to `KNOWN_TOOL_KEYS` so it is no longer misclassified as an unknown settings field (issue #264).
   - Narrowed config module public export surface (issue #264).
   - Property tests for session id/path normalization and typed `EnvGuard` test helper (issue #266).
   - `recent_events_context` bounded tail read and JSONL diagnostics surfacing (issue #266).
   - Documented limitation of syntect highlight role mapping (issue #266).
   - Subagent scheduler terminal events use durable blocking sends; parent cancellation drain bounded with grace deadline (closes #260).
   - Hardened MCP OAuth token storage against path-traversal server names and symlinked/non-0600 token files (closes #258).
   - Bounded response-body parsing on network success paths with a 2 MiB limit and checked/saturating arithmetic for token-refresh expiry (closes #262).
   - Closed three redaction gaps across context cache durability, replay child-session recovery, and Mission Control transcript insertion (issue #261).
   - Fixed session metadata rebuild race and session prune data-loss race (issue #256).
   - Fixed cross-process file lock stealing on non-Unix targets with a background lease renewer (issue #256).
   - Hardened helper subprocess bridges against ambient credential inheritance with deny-by-default environment allowlists (issue #263).
   - Hardened self-update against supply-chain and credential-leak risks with authenticated immutable git commit SHA installs and `env_clear` (issue #259).
   - Supply-chain hygiene: revalidated `deny.toml` skip list, patched advisories, and added build-script/proc-macro inventory (issue #265).
3. Verify locally: `cargo fmt --check`, `cargo check`, `cargo test --quiet`, `cargo clippy -- -D warnings`, `cargo run --bin magi-code -- --help`, `cargo run --bin magi-code -- --version`.
4. Confirm `magi-code --version` prints `magi-code 0.54.0`.
5. Commit with subject `release: v0.54.0`.
6. Create and push the immutable annotated tag `v0.54.0`.
7. Publish a GitHub Release for `v0.54.0` using the changelog notes.

Do not tag `v0.54.0` while its shipped changes remain only under `Unreleased`, while Cargo/README versions still report an older version, or from a dirty working tree.

## Release `v0.52.0`

`v0.52.0` is a minor release adding hash-anchored editing, unified `read` resources, the Squad subagent transcript card, Time-Traveling Stream Rules, schema-validated subagent output, shared workspace walking/caching, embedded BPE token counting, and tool-surface simplification.

Before tagging `v0.52.0`:

1. Confirm `Cargo.toml` has `version = "0.52.0"` and README badges or version references match.
2. Confirm the `v0.52.0` changelog calls out:
   - Added the dedicated `🛰 Squad` transcript card for subagent batches with progress, identity badges, intent rows, and inline failure reasons.
   - Added `hash_edit` for hash-anchored line-patch editing using `read` hashline output, xxHash32 tags, staleness recovery, seen-line guards, and tree-sitter block resolution.
   - Added unified `read` resources for selector suffixes, direct URLs, `skill://`, `session://`, `issue://`, and `pr://` resources.
   - Added Time-Traveling Stream Rules with opt-in streaming reminders/retries.
   - Added schema-validated subagent output with retry diagnostics.
   - Added shared workspace walker/directory cache for `find`, `grep`, `repo_map`, and `list_files`.
   - Added embedded BPE token counting for model-family-aware local token estimates.
   - Removed the legacy `edit`, default `web_fetch`, and provider-visible `skill` tools from the default provider surface where replacements now exist.
   - Replaced external ripgrep process usage with in-process grep search and switched BPE counting to `encode_ordinary`.
   - Fixed replay durability for unsafe invalid-tool-call repair failures.
3. Verify locally: `cargo fmt --check`, `cargo check`, `cargo test --quiet`, `cargo clippy -- -D warnings`, `cargo run --bin magi-code -- --help`, `cargo run --bin magi-code -- --version`.
4. Confirm `magi-code --version` prints `magi-code 0.52.0`.
5. Commit with subject `release: v0.52.0`.
6. Create and push the immutable annotated tag `v0.52.0`.
7. Publish a GitHub Release for `v0.52.0` using the changelog notes.

Do not tag `v0.52.0` while its shipped changes remain only under `Unreleased`, while Cargo/README versions still report an older version, or from a dirty working tree.

## Release `v0.51.1`

`v0.51.1` is a patch release fixing Claude Code OAuth `invalid_grant` races when Claude Code CLI and magi-code refresh concurrently. The provider now re-reads the credential source (file or Keychain) before refreshing and before committing, preferring externally rotated credentials over stale in-memory refresh results.

Before tagging `v0.51.1`:

1. Confirm `Cargo.toml` has `version = "0.51.1"` and README badges or version references match.
2. Confirm the `v0.51.1` changelog calls out:
   - Fixed Claude Code OAuth `invalid_grant` races when Claude Code CLI and magi-code refresh concurrently: the provider now re-reads the credential source (file or Keychain) before refreshing and before committing, preferring externally rotated credentials over stale in-memory refresh results. Keychain stays read-only; file writes remain atomic with `0600` permissions.
3. Verify locally: `cargo fmt --check`, `cargo check`, `cargo test --quiet`, `cargo clippy -- -D warnings`, `cargo run --bin magi-code -- --help`, `cargo run --bin magi-code -- --version`.
4. Confirm `magi-code --version` prints `magi-code 0.51.1`.
5. Commit with subject `release: v0.51.1`.
6. Create and push the immutable annotated tag `v0.51.1`.
7. Publish a GitHub Release for `v0.51.1` using the changelog notes.

Do not tag `v0.51.1` while its shipped changes remain only under `Unreleased`, while Cargo/README versions still report an older version, or from a dirty working tree.

## Release `v0.51.0`

`v0.51.0` is a minor release adding local `/changes` and `/rewind` commands for range-based filesystem restore via per-session checkpoints, and fixing the Claude Code `/login` unsupported-provider error.

Before tagging `v0.51.0`:

1. Confirm `Cargo.toml` has `version = "0.51.0"` and README badges or version references match.
2. Confirm the `v0.51.0` changelog calls out:
   - Added local `/changes` and `/rewind [--to <turn>] [--dry-run]` commands backed by per-session file-tool checkpoints, handled locally in Shell and Mission Control without provider routing.
   - Fixed Claude Code `/login` showing an `unsupported login provider` error: selecting `claude-code` now shows accurate setup guidance without spawning an OpenAI Codex login worker.
3. Verify locally: `cargo fmt --check`, `cargo check`, `cargo test --quiet`, `cargo clippy -- -D warnings`, `cargo run --bin magi-code -- --help`, `cargo run --bin magi-code -- --version`.
4. Confirm `magi-code --version` prints `magi-code 0.51.0`.
5. Commit with subject `release: v0.51.0`.
6. Create and push the immutable annotated tag `v0.51.0`.
7. Publish a GitHub Release for `v0.51.0` using the changelog notes.

Do not tag `v0.51.0` while its shipped changes remain only under `Unreleased`, while Cargo/README versions still report an older version, or from a dirty working tree.

## Release `v0.50.1`

`v0.50.1` is a patch release adding the `openai_codex_text_verbosity` setting for OpenAI Codex response verbosity control and fixing the Anthropic `max_tokens=4096` hard-coded cap that truncated long responses.

Before tagging `v0.50.1`:

1. Confirm `Cargo.toml` has `version = "0.50.1"` and README badges or version references match.
2. Confirm the `v0.50.1` changelog calls out:
   - Added `openai_codex_text_verbosity` setting for OpenAI Codex responses, allowing `low`, `medium`, or `high` while preserving the existing `low` default.
   - Fixed Anthropic `max_tokens=4096` hard-coded cap: Anthropic and Claude Code providers now use the cached model catalog `max_output_tokens` limit, falling back to 4096 only when catalog data is unavailable.
3. Verify locally: `cargo fmt --check`, `cargo check`, `cargo test --quiet`, `cargo clippy -- -D warnings`, `cargo run --bin magi-code -- --help`, `cargo run --bin magi-code -- --version`.
4. Confirm `magi-code --version` prints `magi-code 0.50.1`.
5. Commit with subject `release: v0.50.1`.
6. Create and push the immutable annotated tag `v0.50.1`.
7. Publish a GitHub Release for `v0.50.1` using the changelog notes.

Do not tag `v0.50.1` while its shipped changes remain only under `Unreleased`, while Cargo/README versions still report an older version, or from a dirty working tree.

## Release `v0.50.0`

`v0.50.0` is a minor release adding automated duplicate code detection tooling, consolidating duplicated runtime/test code across providers, tools, TUI, and eval harness, and shipping reliability fixes across cancellation, redaction, caching, resource management, and persistence.

Before tagging `v0.50.0`:

1. Confirm `Cargo.toml` has `version = "0.50.0"` and README badges or version references match.
2. Confirm the `v0.50.0` changelog calls out:
   - Added `cargo-dupes` and `jscpd` automated duplicate detection with repo config (`dupes.toml`, `.jscpd.json`) and maintainer docs.
   - Extracted `run_bounded_child_process` helper consolidating subprocess lifecycle logic across bash, grep, ast_grep, browser tools.
   - Extracted `ReplayDropTrace` helper consolidating replay-drop diagnostics between OpenAI and Anthropic providers.
   - Extracted shared TUI render test helpers (`find_text`, `find_text_in_area`).
   - Added default `Provider::stream` trait method eliminating boilerplate across four providers.
   - Deduped OpenAI response append methods into one generic sanitizer-parameterized helper.
   - Extracted eval provider common helpers (`bounded_text`, `sse_data_events`, `blocking_client`, auth path, artifact assembly, Anthropic body builders).
   - Consolidated agent test fixture helpers (event types, request builders, recorded requests, ProviderEvent shorthand, hook config builders).
   - Reliability fixes for secret leakage, subagent scheduler cancellation, bounded channels, pipe reader cleanup, atomic write errors, cross-process locks, OAuth body bounds, context cache fingerprinting, prompt construction caching, and update check thread ownership.
3. Verify locally: `cargo fmt --check`, `cargo check`, `cargo test --quiet`, `cargo clippy -- -D warnings`, `cargo run --bin magi-code -- --help`, `cargo run --bin magi-code -- --version`.
4. Confirm `magi-code --version` prints `magi-code 0.50.0`.
5. Commit with subject `release: v0.50.0`.
6. Create and push the immutable annotated tag `v0.50.0`.
7. Publish a GitHub Release for `v0.50.0` using the changelog notes.

Do not tag `v0.50.0` while its shipped changes remain only under `Unreleased`, while Cargo/README versions still report an older version, or from a dirty working tree.

## Release `v0.49.9`

`v0.49.9` is a patch release reducing avoidable allocations and redundant computation on hot runtime paths across provider request assembly, tool dispatch, TUI selection rendering, session persistence, and duplicate tool-call detection.

Before tagging `v0.49.9`:

1. Confirm `Cargo.toml` has `version = "0.49.9"` and README badges or version references match.
2. Confirm the `v0.49.9` changelog calls out:
   - Provider tool definitions are built once per request body instead of twice.
   - Tool dispatch avoids unconditional full argument JSON clones.
   - TUI selection overlay avoids per-cell padded text allocation.
   - Session append serialization happens before mutex/file lock acquisition.
   - Duplicate tool-call detection uses O(1) set lookup instead of linear scan.
3. Verify locally: `cargo fmt --check`, `cargo check`, `cargo test --quiet`, `cargo clippy -- -D warnings`, `cargo run --bin magi-code -- --help`, `cargo run --bin magi-code -- --version`.
4. Confirm `magi-code --version` prints `magi-code 0.49.9`.
5. Commit with subject `release: v0.49.9`.
6. Create and push the immutable annotated tag `v0.49.9`.
7. Publish a GitHub Release for `v0.49.9` using the changelog notes.

Do not tag `v0.49.9` while its shipped changes remain only under `Unreleased`, while Cargo/README versions still report an older version, or from a dirty working tree.

## Release `v0.49.8`

`v0.49.8` is a patch release improving Mission Control TUI streaming performance and fixing jumbled assistant text during streaming by preserving full assistant tails instead of truncating transient projections.

Before tagging `v0.49.8`:

1. Confirm `Cargo.toml` has `version = "0.49.8"` and README badges or version references match.
2. Confirm the `v0.49.8` changelog calls out:
   - Improved Mission Control TUI frame latency under streaming and scrollback load through deferred startup/state work and cached transcript/card projections.
   - Fixed Mission Control streaming assistant rendering jumbled text by preserving full assistant tails instead of truncating transient streaming projections.
3. Verify locally: `cargo fmt --check`, `cargo check`, `cargo test --quiet`, `cargo clippy -- -D warnings`, `cargo run --bin magi-code -- --help`, `cargo run --bin magi-code -- --version`.
4. Confirm `magi-code --version` prints `magi-code 0.49.8`.
5. Commit with subject `release: v0.49.8`.
6. Create and push the immutable annotated tag `v0.49.8`.
7. Publish a GitHub Release for `v0.49.8` using the changelog notes.

Do not tag `v0.49.8` while its shipped changes remain only under `Unreleased`, while Cargo/README versions still report an older version, or from a dirty working tree.

## Release `v0.49.7`

`v0.49.7` is a patch release adding token/prompt caching support to the Claude Code provider. The `anthropic_cache_ttl` setting now flows into `ClaudeCodeProvider`, emitting `cache_control` breakpoints (`ephemeral` for 5m, `ephemeral` with `ttl: "1h"` for 1h TTL) and the `extended-cache-ttl-2025-04-11` beta header for 1h TTL. Cache remains opt-in: absent TTL produces no `cache_control`.

Before tagging `v0.49.7`:

1. Confirm `Cargo.toml` has `version = "0.49.7"` and README badges or version references match.
2. Confirm the `v0.49.7` changelog calls out:
   - Added token/prompt caching support to the Claude Code provider via `anthropic_cache_ttl`, emitting `cache_control` breakpoints and the `extended-cache-ttl-2025-04-11` beta header for 1h TTL.
   - Cache remains opt-in: absent TTL produces no `cache_control`.
3. Verify locally: `cargo fmt --check`, `cargo check`, `cargo test --quiet`, `cargo clippy -- -D warnings`, `cargo run --bin magi-code -- --help`, `cargo run --bin magi-code -- --version`.
4. Confirm `magi-code --version` prints `magi-code 0.49.7`.
5. Commit with subject `release: v0.49.7`.
6. Create and push the immutable annotated tag `v0.49.7`.
7. Publish a GitHub Release for `v0.49.7` using the changelog notes.

Do not tag `v0.49.7` while its shipped changes remain only under `Unreleased`, while Cargo/README versions still report an older version, or from a dirty working tree.

## Release `v0.49.6`

`v0.49.6` is a patch release adding the `/models` Mission Control command for model enable/disable management and shipping security/reliability fixes across provider stream recovery, Claude Code OAuth billing, MCP HTTP/OAuth/SSE hardening, `web_fetch` SSRF protection, session replay bounds, JSON redaction depth, UTF-8 truncation safety, MCP pagination/protocol validation, subagent error redaction, and subagent scheduler worker joining.

Before tagging `v0.49.6`:

1. Confirm `Cargo.toml` has `version = "0.49.6"` and README badges or version references match.
2. Confirm the `v0.49.6` changelog calls out:
   - Added `/models` Mission Control command with Global/Project scope, mirroring `/skills` and `/subagents`, filtering disabled models from `/setmodel` and rejecting shell-typed disabled IDs.
   - Fixed provider stream recovery after partial assistant progress with bounded diagnostics and subagent auto-continue.
   - Fixed Claude Code OAuth premium-model billing marker, `?beta=true` Messages requests, and `sonnet`/`opus`/`fable` subscription aliases.
   - Hardened MCP HTTP transport with 10 MiB response body cap.
   - Enforced HTTPS on MCP OAuth authorization/token endpoints.
   - Expanded `web_fetch` SSRF protection for CGNAT, benchmarking, documentation, and broadcast IP ranges.
   - Bounded session metadata/title JSONL replay to 100K lines / 64 MiB.
   - Fixed subdir instruction replay seed-state drop with bounded tolerant read.
   - Capped JSON redaction depth at 128 levels.
   - Switched MCP GET SSE to connect-timeout-only client.
   - Fixed `bound_text` UTF-8 boundary panic.
   - Added MCP `tools/list` 100-page iteration cap.
   - Added JSON-RPC `"jsonrpc": "2.0"` version validation.
   - Redacted subagent failure error text before parent-visible storage.
   - Fixed subagent scheduler worker thread joining on normal completion.
3. Verify locally: `cargo fmt --check`, `cargo check`, `cargo test --quiet`, `cargo clippy -- -D warnings`, `cargo run --bin magi-code -- --help`, `cargo run --bin magi-code -- --version`.
4. Confirm `magi-code --version` prints `magi-code 0.49.6`.
5. Commit with subject `release: v0.49.6`.
6. Create and push the immutable annotated tag `v0.49.6`.
7. Publish a GitHub Release for `v0.49.6` using the changelog notes.

Do not tag `v0.49.6` while its shipped changes remain only under `Unreleased`, while Cargo/README versions still report an older version, or from a dirty working tree.

## Release `v0.49.5`

`v0.49.5` is a patch release with Mission Control TUI display pipeline performance improvements, debug-only TUI perf counters, incomplete Anthropic `tool_use` trace diagnostics, reasoning-only auto-continue recovery, edit-batch error reporting improvements, `/setmodel` command/hotkey updates, system-prompt token/context counts, skills modal source directory display, autocomplete layout fixes, and `ast_grep` empty-rewrite tolerance.

Before tagging `v0.49.5`:

1. Confirm `Cargo.toml` has `version = "0.49.5"` and README badges or version references match.
2. Confirm the `v0.49.5` changelog calls out:
   - Debug-only Mission Control TUI perf counters gated by `MAGI_TUI_PERF=1` or `MC_TUI_PERF=1`.
   - Mission Control TUI render/event-drain/streaming/session/diff/activity performance optimizations.
   - Structured incomplete Anthropic `tool_use` stream trace capture.
   - Reasoning-only provider turns auto-continue once instead of stalling subagents.
   - Edit tool batch errors report every failing edit index.
   - `/model` renamed to `/setmodel`, `[Alt-M]` model picker hotkey added, and prompt border/title hints updated.
   - `/system-prompt` modal token/context summary and `/skills` modal source directory display.
   - Autocomplete popup spacing and `ast_grep` empty `rewrite` argument fixes.
3. Verify locally: `cargo fmt --check`, `cargo check`, `cargo test --quiet`, `cargo clippy -- -D warnings`, `cargo run --bin magi-code -- --help`, `cargo run --bin magi-code -- --version`.
4. Confirm `magi-code --version` prints `magi-code 0.49.5`.
5. Commit with subject `release: v0.49.5`.
6. Create and push the immutable annotated tag `v0.49.5`.
7. Publish a GitHub Release for `v0.49.5` using the changelog notes.

Do not tag `v0.49.5` while its shipped changes remain only under `Unreleased`, while Cargo/README versions still report an older version, or from a dirty working tree.

## Release `v0.49.0`

`v0.49.0` is a minor release adding session path tagging for scoped Mission Control session lists, Anthropic prompt caching, subagent prompt-cache key reuse, and provider-usage-calibrated Anthropic context budget projection.

Before tagging `v0.49.0`:

1. Confirm `Cargo.toml` has `version = "0.49.0"` and README badges or version references match.
2. Confirm the `v0.49.0` changelog calls out:
   - Session path tagging for new JSONL session events and metadata sidecars so Mission Control `/sessions` only lists sessions matching the current repository/worktree scope while hiding legacy sessions without explicit scope tags.
   - Anthropic automatic prompt caching via top-level `cache_control` on every Anthropic request body, reducing cached input token cost and latency for multi-turn sessions, with configurable 5-minute or 1-hour TTL behavior.
   - Stable identity-based `prompt_cache_key` derivation for subagent runs so sibling subagents with the same `{provider, model, identity}` reuse OpenAI cache prefixes.
   - Provider-usage-calibrated token projection for Anthropic context budget decisions using authoritative prior-response `Usage.input` instead of the `chars/4` fallback.
3. Verify locally: `cargo fmt --check`, `cargo check`, `cargo test --quiet`, `cargo clippy -- -D warnings`, `cargo run --bin magi-code -- --help`, `cargo run --bin magi-code -- --version`.
4. Confirm `magi-code --version` prints `magi-code 0.49.0`.
5. Commit with subject `release: v0.49.0`.
6. Create and push the immutable annotated tag `v0.49.0`.
7. Publish a GitHub Release for `v0.49.0` using the changelog notes.

Do not tag `v0.49.0` while its shipped changes remain only under `Unreleased`, while Cargo/README versions still report an older version, or from a dirty working tree.

## Release `v0.48.2`

`v0.48.2` is a patch release hardening the Anthropic stream parser for `message_stop` with pending `tool_use` content blocks and cleaning README tool documentation.

Before tagging `v0.48.2`:

1. Confirm `Cargo.toml` has `version = "0.48.2"` and README badges or version references match.
2. Confirm the `v0.48.2` changelog calls out:
   - Anthropic stream parser diagnostics when `message_stop` arrives with pending `tool_use` content blocks: error message now includes recent parsed event types, pending tool id/name, and argument byte count without leaking raw partial arguments, with regression coverage for partial `input_json_delta` followed by `message_stop`.
   - Cleaned README tool documentation by moving EvalForge imagery into a dedicated Evaluations section and documenting `view_image` alongside related configuration and tool-safety references.
3. Verify locally: `cargo fmt --check`, `cargo check`, `cargo test --quiet`, `cargo clippy -- -D warnings`, `cargo run --bin magi-code -- --help`, `cargo run --bin magi-code -- --version`.
4. Confirm `magi-code --version` prints `magi-code 0.48.2`.
5. Commit with subject `release: v0.48.2`.
6. Create and push the immutable annotated tag `v0.48.2`.
7. Publish a GitHub Release for `v0.48.2` using the changelog notes.

Do not tag `v0.48.2` while its shipped changes remain only under `Unreleased`, while Cargo/README versions still report an older version, or from a dirty working tree.

## Release `v0.48.1`

`v0.48.1` is a requested patch release with `list_files` directory inclusion support, reliability fixes across MCP/process/login/persistence/file-lock paths, Mission Control activity visibility for main-thread assistant messages, focused module splits, and `magi-code dna` extraction into the standalone `codebase-dna` crate.

Before tagging `v0.48.1`:

1. Confirm `Cargo.toml` has `version = "0.48.1"` and README badges or version references match.
2. Confirm the `v0.48.1` changelog calls out:
   - `list_files.include_directories` support with sorted output and file/directory metadata counts.
   - Static `/model claude-code/<alias>` selection no longer requires local Claude Code credentials before persisting the selected alias.
   - MCP stdio and HTTP shutdown deadlock fixes with bounded reader joins and cleanup fallback.
   - Interactive login timeout/cancellation polling and bounded worker cleanup.
   - Atomic-write durability/error propagation, stale lock recovery, panic temp-file cleanup, token deletion parent-dir sync, and cross-process file locks for `write_file`/`edit`.
   - MCP OAuth token refresh compare-and-swap pattern that releases locks during network I/O.
   - Mission Control activity tree visibility for main-thread assistant messages.
   - Six oversized modules split into focused submodules without behavior changes.
   - `magi-code dna` removed from this crate and extracted into standalone `codebase-dna`.
3. Verify locally: `cargo fmt --check`, `cargo check`, `cargo test --quiet`, `cargo clippy -- -D warnings`, `cargo run --bin magi-code -- --help`, `cargo run --bin magi-code -- --version`.
4. Confirm `magi-code --version` prints `magi-code 0.48.1`.
5. Commit with subject `release: v0.48.1`.
6. Create and push the immutable annotated tag `v0.48.1`.
7. Publish a GitHub Release for `v0.48.1` using the changelog notes.

Do not tag `v0.48.1` while its shipped changes remain only under `Unreleased`, while Cargo/README versions still report an older version, or from a dirty working tree.

## Release `v0.48.0`

`v0.48.0` is a minor release adding Mission Control steering injection after any completed agent action (not just tool boundaries), a `cd` command policy that respects `tools.bash.absolute_paths`, and session history loss fixes for aborted turns.

Before tagging `v0.48.0`:

1. Confirm `Cargo.toml` has `version = "0.48.0"` and README badges or version references match.
2. Confirm the `v0.48.0` changelog calls out:
   - Mission Control steering now injects pending messages after any completed agent action (tool lifecycle or text-only assistant response), not only after tool boundaries.
   - `cd` in bash commands now respects `tools.bash.absolute_paths`: allowed when `true` (default), rejected when `false`.
   - Fixed session history loss after provider stream errors or user cancellation: aborted turns now persist `turn_status`, flush pending assistant chunks before cancellation, and record a local-only `abort_recovery` event.
3. Verify locally: `cargo fmt --check`, `cargo check`, `cargo test --quiet`, `cargo clippy -- -D warnings`, `cargo run --bin magi-code -- --help`, `cargo run --bin magi-code -- --version`.
4. Confirm `magi-code --version` prints `magi-code 0.48.0`.
5. Commit with subject `release: v0.48.0`.
6. Create and push the immutable annotated tag `v0.48.0`.
7. Publish a GitHub Release for `v0.48.0` using the changelog notes.

Do not tag `v0.48.0` while its shipped changes remain only under `Unreleased`, while Cargo/README versions still report an older version, or from a dirty working tree.

## Release `v0.47.0`

`v0.47.0` is a minor release adding project-level settings scope management for Mission Control modals, the `magi-code dna` codebase fingerprint subcommand, native eval-harness skill benches, grep/ast_grep tool selection disambiguation eval cases, persisted `tools.disabled`/`subagents.disabled` settings fields, and clarified `grep`/`ast_grep` tool prompt descriptions.

Before tagging `v0.47.0`:

1. Confirm `Cargo.toml` has `version = "0.47.0"` and README badges or version references match.
2. Confirm the `v0.47.0` changelog calls out:
   - Added native eval-harness skill benches for `rust-code-quality` and `rust-dev` with TOML fixtures, deterministic scoring, JSON/text reports, candidate skill gates, and SkillOpt artifact bridge staging.
   - Added project-level settings scope management for `/tools`, `/skills`, and `/subagents` Mission Control modals: `[Tab]` toggles Global/Project scopes; mutations write active scope only.
   - Added persisted `tools.disabled` and `subagents.disabled` settings fields with scoped read/write APIs.
   - Added symlink escape rejection for project `.magi-code` paths.
   - Added scope label and `[Tab] switch scope` help text in all three modals.
   - Added `magi-code dna` subcommand: deterministic DNA fingerprint and ASCII-art double-helix visualization of codebase language distribution, file counts, line counts, and structural depth.
   - Added grep/ast_grep tool selection disambiguation eval cases with mixed-search split behavior and negative assertions.
   - Clarified `grep` and `ast_grep` tool prompt descriptions with concrete examples and the rule to split mixed literal+structural searches.
   - Runtime now seeds disabled tools/subagents from effective merged settings on startup.
   - Mission Control modals refresh effective disabled state after each scoped write.
   - Project disabled lists inherit effective/global state until first project mutation.
3. Verify locally: `cargo fmt --check`, `cargo check`, `cargo test --quiet`, `cargo clippy -- -D warnings`, `cargo run --bin magi-code -- --help`, `cargo run --bin magi-code -- --version`.
4. Confirm `magi-code --version` prints `magi-code 0.47.0`.
5. Commit with subject `release: v0.47.0`.
6. Create and push the immutable annotated tag `v0.47.0`.
7. Publish a GitHub Release for `v0.47.0` using the changelog notes.

Do not tag `v0.47.0` while its shipped changes remain only under `Unreleased`, while Cargo/README versions still report an older version, or from a dirty working tree.

## Release `v0.46.0`

`v0.46.0` is a minor release adding the `repo_map` built-in tool for compact, ranked structural codebase understanding using in-process tree-sitter symbol extraction. It supports Rust, Python, TypeScript/TSX, and Go, walks source files respecting `.gitignore`, extracts definitions and references, ranks symbols by reference-graph centrality, and renders a token-budgeted tree grouped by file.

Before tagging `v0.46.0`:

1. Confirm `Cargo.toml` has `version = "0.46.0"` and README badges or version references match.
2. Confirm the `v0.46.0` changelog calls out:
   - Added `repo_map` built-in tool: returns a compact, ranked structural codebase map using in-process tree-sitter symbol extraction.
   - Supports Rust, Python, TypeScript/TSX, and Go.
   - Walks source files respecting `.gitignore`, extracts definitions (functions, structs, classes, traits, interfaces, types, enums, modules, constants) and references (calls, instantiations).
   - Ranks symbols by reference-graph centrality with query/path boosting and common/private-name penalties.
   - Renders a token-budgeted tree grouped by file.
   - Includes per-file symbol caps (200), file scan cap (1000), 512KB file size cap, cancellation checks throughout, and dedicated `tools.repo_map.absolute_paths` safety setting.
3. Verify locally: `cargo fmt --check`, `cargo check`, `cargo test --quiet`, `cargo clippy -- -D warnings`, `cargo run --bin magi-code -- --help`, `cargo run --bin magi-code -- --version`.
4. Confirm `magi-code --version` prints `magi-code 0.46.0`.
5. Commit with subject `release: v0.46.0`.
6. Create and push the immutable annotated tag `v0.46.0`.
7. Publish a GitHub Release for `v0.46.0` using the changelog notes.

Do not tag `v0.46.0` while its shipped changes remain only under `Unreleased`, while Cargo/README versions still report an older version, or from a dirty working tree.

## Release `v0.45.2`

`v0.45.2` is a patch release with eval harness provider-matrix expansion, OpenAI-compatible transcript diagnostics, and slash-command alias cleanup. It adds Framework and Z.ai eval coverage, captures tool-call source/raw SSE metadata for diagnostics, and keeps `/model` as the single model selector command by removing the `/models` alias.

Before tagging `v0.45.2`:

1. Confirm `Cargo.toml` has `version = "0.45.2"` and README badges or version references match.
2. Confirm the `v0.45.2` changelog calls out:
   - Framework eval provider support reading `custom_providers.framework.base_url` with optional keyless requests.
   - Z.ai eval provider support using its coding API endpoint.
   - OpenAI-compatible eval transcript metadata for tool-call source and raw SSE data lines.
   - `/models` alias removal while `/model` remains canonical.
3. Verify locally: `cargo fmt --check`, `cargo check`, `cargo test --quiet`, `cargo clippy -- -D warnings`, `cargo run --bin magi-code -- --help`, `cargo run --bin magi-code -- --version`.
4. Confirm `magi-code --version` prints `magi-code 0.45.2`.
5. Commit with subject `release: v0.45.2`.
6. Create and push the immutable annotated tag `v0.45.2`.
7. Publish a GitHub Release for `v0.45.2` using the changelog notes.

Do not tag `v0.45.2` while its shipped changes remain only under `Unreleased`, while Cargo/README versions still report an older version, or from a dirty working tree.

## Release `v0.45.1`

`v0.45.1` is a patch release with provider timeout recovery, `find` absolute-path policy correction, `list_files` policy separation, and performance reductions across provider body building, `view_image`, settings startup, hooks, Mission Control diff rendering, and session append metadata.

Before tagging `v0.45.1`:

1. Confirm `Cargo.toml` has `version = "0.45.1"` and README badges or version references match.
2. Confirm the `v0.45.1` changelog calls out:
   - Guarded one-time auto-Continue recovery for semantic-progress stream timeouts after visible partial assistant text.
   - `find` honoring `tools.find.absolute_paths` for outside-cwd absolute paths.
   - Dedicated `tools.list_files.absolute_paths` setting plus hook affected-path tracking for `list_files`.
   - O(n²) duplicate tool-result scan removal in OpenAI/Codex body building.
   - `view_image` peak-memory reduction.
   - Conditional settings schema writes, consolidated settings validation, reduced hook serialization overhead, cached Mission Control diff rendering, and lazy session sidecar rebuilds.
   - README MCP detail slimming plus EvalForge badge/report card additions.
3. Verify locally: `cargo fmt --check`, `cargo check`, `cargo test --quiet`, `cargo clippy -- -D warnings`, `cargo run --bin magi-code -- --help`, `cargo run --bin magi-code -- --version`.
4. Confirm `magi-code --version` prints `magi-code 0.45.1`.
5. Commit with subject `release: v0.45.1`.
6. Create and push the immutable annotated tag `v0.45.1`.
7. Publish a GitHub Release for `v0.45.1` using the changelog notes.

Do not tag `v0.45.1` while its shipped changes remain only under `Unreleased`, while Cargo/README versions still report an older version, or from a dirty working tree.

## Release `v0.45.0`

`v0.45.0` is a minor release adding project-scoped `.magi-code/settings.json` overrides, non-localhost `http://` base URL support for custom providers and MCP HTTP servers, Gemma inline tool-call parsing in the eval harness, and Mission Control help overlay centering. It also refines `edit` and `find` tool prompt descriptions and eval case wording.

Before tagging `v0.45.0`:

1. Confirm `Cargo.toml` has `version = "0.45.0"` and README badges or version references match.
2. Confirm the `v0.45.0` changelog calls out:
   - Added project-scoped settings: `.magi-code/settings.json` in the current working directory supersedes global settings with deep-merge semantics.
   - Added Gemma inline tool-call parsing to the eval harness OpenAI-compatible provider.
   - Added tool-call source tracking and raw SSE data-line capture to eval transcript metadata.
   - Added `nvidia/diffusiongemma-26B-A4B-it-NVFP4` model to the eval matrix.
   - Removed `http://` base URL restriction for custom providers and MCP HTTP servers (non-localhost now accepted).
   - Changed Mission Control help overlay centering to use Ratatui `Flex::Center`.
   - Refined `edit` tool prompt for `allow_multiple_matches`, fixed `find` tool description typo (`contest` → `contents`), and emphasized content-search exclusion.
   - Tweaked `ast_grep` and `edit` eval case instruction wording for clarity.
3. Verify locally: `cargo fmt --check`, `cargo check`, `cargo test --quiet`, `cargo clippy -- -D warnings`, `cargo run --bin magi-code -- --help`, `cargo run --bin magi-code -- --version`.
4. Confirm `magi-code --version` prints `magi-code 0.45.0`.
5. Commit with subject `release: v0.45.0`.
6. Create and push the immutable annotated tag `v0.45.0`.
7. Publish a GitHub Release for `v0.45.0` using the changelog notes.

Do not tag `v0.45.0` while its shipped changes remain only under `Unreleased`, while Cargo/README versions still report an older version, or from a dirty working tree.

## Release `v0.44.0`

`v0.44.0` is a minor release adding the `list_files` built-in tool, default config directory migration to `~/.magi-code`, multi-turn eval continuation, the `/subagents` TUI slash command, and cascading `AGENTS.md` subdirectory instruction discovery. It also renames `parallel_subagents` to `subagents`, refines tool prompt descriptions, and fixes several continuation, activity-tree, and token-merging bugs.

Before tagging `v0.44.0`:

1. Confirm `Cargo.toml` has `version = "0.44.0"` and README badges or version references match.
2. Confirm the `v0.44.0` changelog calls out:
   - Added `list_files` built-in tool returning sorted direct child regular files.
   - Added automatic one-time migration of default config directory from `~/.mc` to `~/.magi-code`.
   - Added multi-turn eval continuation with realistic synthetic tool results.
   - Added `/subagents` slash command and profile toggle modal in Mission Control TUI.
   - Added cascading `AGENTS.md` subdirectory instruction discovery under `instructions.subdir_discovery`.
   - Changed default config directory to `~/.magi-code` (override with `MC_HOME`).
   - Renamed `parallel_subagents` tool to `subagents` across the codebase.
   - Refined tool prompt descriptions for `ast_grep`, `bash`, `browser`, `edit`, `find`, `subagents`.
   - Fixed activity tree prematurely marking still-running subagents as `Failed` on child tool errors.
   - Fixed OpenAI-compatible continuation request bodies missing assistant-message `content`.
   - Fixed token merging to preserve `None` semantics when neither turn reports tokens.
3. Verify locally: `cargo fmt --check`, `cargo check`, `cargo test --quiet`, `cargo clippy -- -D warnings`, `cargo run --bin magi-code -- --help`, `cargo run --bin magi-code -- --version`.
4. Confirm `magi-code --version` prints `magi-code 0.44.0`.
5. Commit with subject `release: v0.44.0`.
6. Create and push the immutable annotated tag `v0.44.0`.
7. Publish a GitHub Release for `v0.44.0` using the changelog notes.

Do not tag `v0.44.0` while its shipped changes remain only under `Unreleased`, while Cargo/README versions still report an older version, or from a dirty working tree.

## Release `v0.43.3`

`v0.43.3` is a patch release adding compaction lifecycle visibility in Mission Control, prompt structure improvements, eval harness tool-ordering assertions, and tool description refinements.

Before tagging `v0.43.3`:

1. Confirm `Cargo.toml` has `version = "0.43.3"` and README badges or version references match.
2. Confirm the `v0.43.3` changelog calls out:
   - Added compaction summary display in Mission Control transcript completion card.
   - Added `ActivityKind::Compaction` variant and Activity Tree lifecycle items for compaction runs.
   - Added `CalledToolsInOrder` eval expectation with `edit` cases asserting `read` before `edit` ordering.
   - Wrapped available-tools list in `<AVAILABLE_TOOLS>` XML section.
   - Clarified browser tool command examples as argument-prefixed labels.
   - Added `read` precondition guidance to `edit` tool description.
   - Relaxed `ast_grep` eval case expectations to avoid over-specifying pattern values.
   - Updated `grep`, `ast_grep`, and `find` tool prompt cross-references.
3. Verify locally: `cargo fmt --check`, `cargo check`, `cargo test --quiet`, `cargo clippy -- -D warnings`, `cargo run --bin magi-code -- --help`, `cargo run --bin magi-code -- --version`.
4. Confirm `magi-code --version` prints `magi-code 0.43.3`.
5. Commit with subject `release: v0.43.3`.
6. Create and push the immutable annotated tag `v0.43.3`.
7. Publish a GitHub Release for `v0.43.3` using the changelog notes.

Do not tag `v0.43.3` while its shipped changes remain only under `Unreleased`, while Cargo/README versions still report an older version, or from a dirty working tree.

## Release `v0.43.2`

`v0.43.2` is a patch release expanding prompt-guidance eval coverage for `view_image`, `web_fetch`, `ast_grep`, canonical `grep`/`find` naming, and Z.ai GLM-5.2 matrix coverage.

Before tagging `v0.43.2`:

1. Confirm `Cargo.toml` has `version = "0.43.2"` and README badges or version references match.
2. Confirm the `v0.43.2` changelog calls out:
   - Added prompt-guidance eval cases for `view_image`, `web_fetch`, and `ast_grep`.
   - Added Z.ai GLM-5.2 eval matrix support through the ZAI provider adapter.
   - Renamed eval case directories from `ffgrep`/`fffind` to canonical `grep`/`find` tool names.
   - Fixed over-specified prompt-guidance eval expectations for browser connect mode, `view_image` prompts, and `ast_grep` rewrite previews.
3. Verify locally: `cargo fmt --check`, `cargo check`, `cargo test --quiet`, `cargo clippy -- -D warnings`, `cargo run --bin magi-code -- --help`, `cargo run --bin magi-code -- --version`.
4. Confirm `magi-code --version` prints `magi-code 0.43.2`.
5. Commit with subject `release: v0.43.2`.
6. Create and push the immutable annotated tag `v0.43.2`.
7. Publish a GitHub Release for `v0.43.2` using the changelog notes.

Do not tag `v0.43.2` while its shipped changes remain only under `Unreleased`, while Cargo/README versions still report an older version, or from a dirty working tree.

## Release `v0.43.1`

`v0.43.1` is a patch release expanding opt-in tool output compression coverage for git log, `git --no-pager`, safe fd redirects, and safe pipe summaries while preserving passthrough for unsafe shell shapes.

Before tagging `v0.43.1`:

1. Confirm `Cargo.toml` has `version = "0.43.1"` and README badges or version references match.
2. Confirm the `v0.43.1` changelog calls out:
   - Added `bash.git_log` curated output compression rule for `git log --oneline`.
   - Expanded classifier support for `git --no-pager diff/status/log`.
   - Allowed safe fd redirects and safe pipe whitelist for compressed bash commands.
   - Unsafe pipe targets and compound operators still pass through unchanged.
3. Verify locally: `cargo fmt --check`, `cargo check`, `cargo test --quiet`, `cargo clippy -- -D warnings`, `cargo run --bin magi-code -- --help`, `cargo run --bin magi-code -- --version`.
4. Confirm `magi-code --version` prints `magi-code 0.43.1`.
5. Commit with subject `release: v0.43.1`.
6. Create and push the immutable annotated tag `v0.43.1`.
7. Publish a GitHub Release for `v0.43.1` using the changelog notes.

Do not tag `v0.43.1` while its shipped changes remain only under `Unreleased`, while Cargo/README versions still report an older version, or from a dirty working tree.

## Release `v0.43.0`

`v0.43.0` is a minor release renaming the built-in search tools from `ffgrep`/`fffind` to `grep`/`find` with backwards-compatible aliases.

Before tagging `v0.43.0`:

1. Confirm `Cargo.toml` has `version = "0.43.0"` and README badges or version references match.
2. Move the current `CHANGELOG.md` `Unreleased` entries into a `## [0.43.0] - YYYY-MM-DD` section.
3. Confirm the `v0.43.0` changelog calls out:
   - Renamed `ffgrep` → `grep` and `fffind` → `find` with legacy dispatch aliases and serde settings aliases for backwards compatibility.
4. Verify locally: `cargo fmt --check`, `cargo check`, `cargo test --quiet`, `cargo clippy -- -D warnings`, `cargo run --bin magi-code -- --version`.
5. Confirm `magi-code --version` prints `magi-code 0.43.0`.
6. Commit with subject `release: v0.43.0`.
7. Create and push the immutable annotated tag `v0.43.0`.
8. Publish a GitHub Release for `v0.43.0` using the changelog notes.

Do not tag `v0.43.0` while its shipped changes remain only under `Unreleased`, while Cargo/README versions still report an older version, or from a dirty working tree.

## Release `v0.42.0`

`v0.42.0` is a minor release adding the `ast_grep` built-in tool for structural code search using AST pattern matching.

Before tagging `v0.42.0`:

1. Confirm `Cargo.toml` has `version = "0.42.0"` and README badges or version references match.
2. Move the current `CHANGELOG.md` `Unreleased` entries into a `## [0.42.0] - YYYY-MM-DD` section.
3. Confirm the `v0.42.0` changelog calls out:
   - Added `ast_grep` built-in tool for structural code search via ast-grep binary.
4. Verify locally: `cargo fmt --check`, `cargo check`, `cargo test --quiet`, `cargo clippy -- -D warnings`, `cargo run --bin magi-code -- --version`.
5. Confirm `magi-code --version` prints `magi-code 0.42.0`.
6. Commit with subject `release: v0.42.0`.
7. Create and push the immutable annotated tag `v0.42.0`.
8. Publish a GitHub Release for `v0.42.0` using the changelog notes.

Do not tag `v0.42.0` while its shipped changes remain only under `Unreleased`, while Cargo/README versions still report an older version, or from a dirty working tree.

## Release `v0.41.0`

`v0.41.0` is a minor release adding the `web_fetch` built-in tool and Mission Control TUI `/mcp` and `/tools` slash commands for session-level tool and MCP server enable/disable.

Before tagging `v0.41.0`:

1. Confirm `Cargo.toml` has `version = "0.41.0"` and README badges or version references match.
2. Move the current `CHANGELOG.md` `Unreleased` entries into a `## [0.41.0] - YYYY-MM-DD` section.
3. Confirm the `v0.41.0` changelog calls out:
   - Added `web_fetch` built-in tool for HTTP content extraction.
   - Added `/mcp` slash command with MCP server enable/disable modal.
   - Added `/tools` slash command with tool enable/disable modal.
4. Verify locally: `cargo fmt --check`, `cargo check`, `cargo test --quiet`, `cargo clippy -- -D warnings`, `cargo run --bin magi-code -- --version`.
5. Confirm `magi-code --version` prints `magi-code 0.41.0`.
6. Commit with subject `release: v0.41.0`.
7. Create and push the immutable annotated tag `v0.41.0`.
8. Publish a GitHub Release for `v0.41.0` using the changelog notes.

Do not tag `v0.41.0` while its shipped changes remain only under `Unreleased`, while Cargo/README versions still report an older version, or from a dirty working tree.

## Release `v0.40.6`

`v0.40.6` is a patch release adding Mission Control TUI transcript items for `/compact` so users can see when compaction starts and completes.

Before tagging `v0.40.6`:

1. Confirm `Cargo.toml` has `version = "0.40.6"` and README badges or version references match.
2. Move the current `CHANGELOG.md` `Unreleased` entries into a `## [0.40.6] - YYYY-MM-DD` section.
3. Confirm the `v0.40.6` changelog calls out:
   - Added Mission Control TUI transcript items for `/compact` start and complete visibility.
4. Verify locally: `cargo fmt --check`, `cargo check`, `cargo test --quiet`, `cargo clippy -- -D warnings`, `cargo run --bin magi-code -- --version`.
5. Confirm `magi-code --version` prints `magi-code 0.40.6`.
6. Commit with subject `release: v0.40.6`.
7. Create and push the immutable annotated tag `v0.40.6`.
8. Publish a GitHub Release for `v0.40.6` using the changelog notes.

Do not tag `v0.40.6` while its shipped changes remain only under `Unreleased`, while Cargo/README versions still report an older version, or from a dirty working tree.

## Release `v0.40.5`

`v0.40.5` is a patch release fixing a Mission Control TUI display bug where assistant text appeared duplicated around tool calls.

Before tagging `v0.40.5`:

1. Confirm `Cargo.toml` has `version = "0.40.5"` and README badges or version references match.
2. Move the current `CHANGELOG.md` `Unreleased` entries into a `## [0.40.5] - YYYY-MM-DD` section.
3. Confirm the `v0.40.5` changelog calls out:
   - TUI duplicate assistant message around tool calls fix.
5. Run `cargo fmt --check`, `cargo check`, `cargo test --quiet`, `cargo clippy -- -D warnings`, `cargo run --bin magi-code -- --help`, and `cargo run --bin magi-code -- --version`.
6. Commit with subject `release: v0.40.5`.
7. Create and push the immutable annotated tag `v0.40.5`.
8. Publish a GitHub Release for `v0.40.5` using the changelog notes.

Do not tag `v0.40.5` while its shipped changes remain only under `Unreleased`, while Cargo/README versions still report an older version, or from a dirty working tree.

## Release `v0.40.4`

`v0.40.4` is a patch release with TUI/runtime source refactoring into focused submodules, paste handling fixes, 429 retry backoff, git branch label refresh, and regenerated AGENTS.md knowledge-base docs.

Before tagging `v0.40.4`:

1. Confirm `Cargo.toml` has `version = "0.40.4"` and README badges or version references match.
2. Move the current `CHANGELOG.md` `Unreleased` entries into a `## [0.40.4] - YYYY-MM-DD` section.
3. Confirm the `v0.40.4` changelog calls out:
   - TUI/runtime source file refactoring into focused submodules.
   - Progressive 429 rate-limit retry backoff for OpenAI-family providers.
   - Git branch label periodic refresh in Mission Control TUI.
   - Paste-burst Enter heuristic guard against active modals.
   - Paste CRLF normalization and multi-line paste burst detection on Windows.
   - Regenerated hierarchical AGENTS.md docs.
5. Run `cargo fmt --check`, `cargo check`, `cargo test --quiet`, `cargo clippy -- -D warnings`, `cargo run --bin magi-code -- --help`, and `cargo run --bin magi-code -- --version`.
6. Commit with subject `release: v0.40.4`.
7. Create and push the immutable annotated tag `v0.40.4`.
8. Publish a GitHub Release for `v0.40.4` using the changelog notes.

Do not tag `v0.40.4` while its shipped changes remain only under `Unreleased`, while Cargo/README versions still report an older version, or from a dirty working tree.

## Release `v0.40.3`

`v0.40.3` is released as requested. Contents include user-visible additions: per-provider/model context budget overrides and EvalForge upload support, while preserving existing CLI/config/session behavior.

Before tagging `v0.40.3`:

1. Confirm `Cargo.toml` has `version = "0.40.3"` and README badges or version references match.
2. Move the current `CHANGELOG.md` `Unreleased` entries into a `## [0.40.3] - YYYY-MM-DD` section.
3. Confirm the `v0.40.3` changelog calls out:
   - `context.model_overrides` per-provider/model context budget overrides for normal runs and `/compact` checks.
   - EvalForge upload wiring for the eval harness, including `eval-core` 0.4, `--upload-project-id`, and `EVALFORGE_API_KEY` guidance.
5. Run `cargo fmt --check`, `cargo check`, `cargo test --quiet`, `cargo clippy -- -D warnings`, `cargo run --bin magi-code -- --help`, and `cargo run --bin magi-code -- --version`.
6. Commit with subject `release: v0.40.3`.
7. Create and push the immutable annotated tag `v0.40.3`.
8. Publish a GitHub Release for `v0.40.3` using the changelog notes.

Do not tag `v0.40.3` while its shipped changes remain only under `Unreleased`, while Cargo/README versions still report an older version, or from a dirty working tree.

## Release `v0.40.2`

`v0.40.2` is a patch release because it hardens session/config locking, atomic writes, updater diagnostics, compaction snapshots, context-cache fingerprints, redaction, manual OAuth cleanup, and Herdr observability while preserving existing CLI/config/session behavior.

Before tagging `v0.40.2`:

1. Confirm `Cargo.toml` has `version = "0.40.2"` and README badges or version references match.
2. Move the current `CHANGELOG.md` `Unreleased` entries into a `## [0.40.2] - YYYY-MM-DD` section.
3. Confirm the `v0.40.2` changelog calls out:
   - stale session/config lock recovery guard.
   - Unix atomic-write permission preservation.
   - updater diagnostics and redaction-cache fixes.
   - narrowly scoped `syntect` -> `bincode` RustSec advisory acceptance.
   - compaction snapshot consistency and SHA-256 context-cache file fingerprints.
   - bounded streaming redactor buffering, custom-provider catalog discovery concurrency limits, and prompt manual OAuth fallback cleanup.
   - redaction hardening for unknown-tool scalar arguments and update-check diagnostics.
   - best-effort Herdr reporting contract clarification.
5. Run `cargo fmt --check`, `cargo check`, `cargo test --quiet`, `cargo clippy -- -D warnings`, `cargo run --bin magi-code -- --help`, and `cargo run --bin magi-code -- --version`.
6. Commit with subject `release: v0.40.2`.
7. Create and push the immutable annotated tag `v0.40.2`.
8. Publish a GitHub Release for `v0.40.2` using the changelog notes.

Do not tag `v0.40.2` while its shipped changes remain only under `Unreleased`, while Cargo/README versions still report an older version, or from a dirty working tree.

## Release `v0.40.1`

`v0.40.1` is a patch release because it hardens diffusiongemma/vLLM tool-call parsing while preserving existing CLI/config/session behavior.

Before tagging `v0.40.1`:

1. Confirm `Cargo.toml` has `version = "0.40.1"` and README badges or version references match.
2. Move the current `CHANGELOG.md` `Unreleased` entries into a `## [0.40.1] - YYYY-MM-DD` section.
3. Confirm the `v0.40.1` changelog calls out:
   - diffusiongemma/vLLM inline Hermes-style tool-call parsing.
   - tolerant parsing for trailing empty `{}` argument chunks and extra-quoted values.
5. Run `cargo fmt --check`, `cargo check`, `cargo test --quiet`, `cargo clippy -- -D warnings`, `cargo run --bin magi-code -- --help`, and `cargo run --bin magi-code -- --version`.
6. Commit with subject `release: v0.40.1`.
7. Create and push the immutable annotated tag `v0.40.1`.
8. Publish a GitHub Release for `v0.40.1` using the changelog notes.

Do not tag `v0.40.1` while its shipped changes remain only under `Unreleased`, while Cargo/README versions still report an older version, or from a dirty working tree.

## Release `v0.40.0`

`v0.40.0` is a minor release because it restores tool-call execution for qwen and other vLLM-served OpenAI-compatible chat-completions models, a user-visible capability change.

Before tagging `v0.40.0`:

1. Confirm `Cargo.toml` has `version = "0.40.0"` and README badges or version references match.
2. Move the current `CHANGELOG.md` `Unreleased` entries into a `## [0.40.0] - YYYY-MM-DD` section.
3. Confirm the `v0.40.0` changelog calls out:
   - qwen/vLLM tool-call ID promotion fix.
   - inline `<think>` reasoning tag stripping.
5. Run `cargo fmt --check`, `cargo check`, `cargo test --quiet`, `cargo clippy -- -D warnings`, `cargo run --bin magi-code -- --help`, and `cargo run --bin magi-code -- --version`.
6. Commit with subject `release: v0.40.0`.
7. Create and push the immutable annotated tag `v0.40.0`.
8. Publish a GitHub Release for `v0.40.0` using the changelog notes.

Do not tag `v0.40.0` while its shipped changes remain only under `Unreleased`, while Cargo/README versions still report an older version, or from a dirty working tree.

## Release `v0.39.10`

`v0.39.10` is a patch release because it ships a Windows self-update fix while preserving existing CLI/config/session behavior.

Before tagging `v0.39.10`:

1. Confirm `Cargo.toml` has `version = "0.39.10"` and README badges or version references match.
2. Move the current `CHANGELOG.md` `Unreleased` entries into a `## [0.39.10] - YYYY-MM-DD` section.
3. Confirm the `v0.39.10` changelog calls out:
5. Run `cargo fmt --check`, `cargo check`, `cargo test --quiet`, `cargo clippy -- -D warnings`, `cargo run --bin magi-code -- --help`, and `cargo run --bin magi-code -- --version`.
6. Commit with subject `release: v0.39.10`.
7. Create and push the immutable annotated tag `v0.39.10`.
8. Publish a GitHub Release for `v0.39.10` using the changelog notes.

Do not tag `v0.39.10` while its shipped changes remain only under `Unreleased`, while Cargo/README versions still report an older version, or from a dirty working tree.

## Release `v0.39.9`

`v0.39.9` is a patch release because it ships reliability, security, and audit-remediation fixes across TUI state, session replay, Git parsing, provider/scheduler worker cleanup, tool safety hardening, skill discovery, `parallel_subagents`, shell preflight, and interactive login cleanup, while preserving existing CLI/config/session behavior.

Before tagging `v0.39.9`:

1. Confirm `Cargo.toml` has `version = "0.39.9"` and README badges or version references match.
2. Move the current `CHANGELOG.md` `Unreleased` entries into a `## [0.39.9] - YYYY-MM-DD` section.
3. Confirm the `v0.39.9` changelog calls out:
   - Activity tree stale parent/root topology fix.
   - Session history malformed `tool_result` warning, and session switch critical-event drain survival.
   - Provider worker thread join on TUI exit, bounded-channel worker-completion latency, and worker mutex poisoning reconciliation.
   - Git porcelain `-z` parser correctness and Git timeout process-group kill cleanup.
   - TUI terminal state restoration on panic.
   - `src/tools` audit hardening across `view_image`, `browser`, and Exa search tools.
   - Dependency/CI audit outcomes documentation (ratatui-comfy-tabs license, AWS-LC/rustls accepted risk, eval-crate CI).
   - Skill discovery audit fixes (CRLF, duplicate names, missing home dir, TOCTOU, redundant syscalls).
   - `parallel_subagents` reliability/safety fixes (cancellation drain, lossy serialization, symlinked roots, truncation limits).
   - Shell cwd-scope preflight hardening.
   - Interactive OpenAI Codex login worker cleanup.
   - Fire-and-forget helper-thread contract documentation, help text `LazyLock` caching, `--locked` CI, skill frontmatter storage/metadata-only TUI config, and shell auth/compaction module refactor.
   - Tools audit remediation plan documentation.
5. Run `cargo fmt --check`, `cargo check`, `cargo test --quiet`, `cargo clippy -- -D warnings`, `cargo run --bin magi-code -- --help`, and `cargo run --bin magi-code -- --version`.
6. Commit with subject `release: v0.39.9`.
7. Create and push the immutable annotated tag `v0.39.9`.
8. Publish a GitHub Release for `v0.39.9` using the changelog notes.

Do not tag `v0.39.9` while its shipped changes remain only under `Unreleased`, while Cargo/README versions still report an older version, or from a dirty working tree.

## Release `v0.39.8`

`v0.39.8` is a patch release because it ships reliability, security, rendering, MCP, and documentation hardening while preserving existing CLI/config/session behavior.

Before tagging `v0.39.8`:

1. Confirm `Cargo.toml` has `version = "0.39.8"` and README badges or version references match.
2. Move the current `CHANGELOG.md` `Unreleased` entries into a `## [0.39.8] - YYYY-MM-DD` section.
3. Confirm the `v0.39.8` changelog calls out:
   - Session-listing/pruning diagnostics for invalid or corrupt session entries.
   - MCP protocol, cursor, SSE, OAuth expiry, and error-truncation hardening.
   - Syntax-highlighting prewarm before Mission Control startup.
   - Print-mode, context replay, hook runtime, provider tests/SSE helper, settings, command, logout/model-selection, and Markdown renderer refactors.
   - Print-mode title-generation hang fix, auth/settings hardening, instruction discovery, hook execution, skill reference, session metadata/listing, Markdown rendering, provider reliability/security, and MCP stdio shutdown fixes.
   - Eval harness documentation updates and audit/remediation plan additions.
5. Run `cargo fmt --check`, `cargo check`, `cargo test --quiet`, `cargo clippy -- -D warnings`, `cargo run --bin magi-code -- --help`, and `cargo run --bin magi-code -- --version`.
6. Commit with subject `release: v0.39.8`.
7. Create and push the immutable annotated tag `v0.39.8`.
8. Publish a GitHub Release for `v0.39.8` using the changelog notes.

Do not tag `v0.39.8` while its shipped changes remain only under `Unreleased`, while Cargo/README versions still report an older version, or from a dirty working tree.

## Release `v0.39.6`

`v0.39.6` is a patch release because it tightens provider-visible tool-list rendering and prompt-guidance eval wording while preserving existing CLI/config/session behavior.

Before tagging `v0.39.6`:

1. Confirm `Cargo.toml` has `version = "0.39.6"` and README badges or version references match.
2. Move the current `CHANGELOG.md` `Unreleased` entries into a `## [0.39.6] - YYYY-MM-DD` section.
3. Confirm the `v0.39.6` changelog calls out:
   - Built-in tool list rendering now uses tool descriptions directly instead of duplicating canonical tool names.
   - Prompt-guidance eval cases avoid wording that biases tool selection while preserving expected argument coverage.
5. Run `cargo fmt --check`, `cargo check`, `cargo test --quiet`, `cargo clippy -- -D warnings`, `cargo run --bin magi-code -- --help`, and `cargo run --bin magi-code -- --version`.
6. Commit with subject `release: v0.39.6`.
7. Create and push the immutable annotated tag `v0.39.6`.
8. Publish a GitHub Release for `v0.39.6` using the changelog notes.

Do not tag `v0.39.6` while its shipped changes remain only under `Unreleased`, while Cargo/README versions still report `0.39.5`, or from a dirty working tree.

## Release `v0.39.5`

`v0.39.5` ships MCP stdio/HTTP/OAuth tool support, provider stream/replay reliability fixes, supply-chain policy cleanup, and prompt guidance tightening. Version was requested as `0.39.5`; release contents include user-visible MCP capability, so release notes call that out explicitly while preserving existing CLI/config/session behavior.

Before tagging `v0.39.5`:

1. Confirm `Cargo.toml` has `version = "0.39.5"` and README badges or version references match.
2. Move the current `CHANGELOG.md` `Unreleased` entries into a `## [0.39.5] - YYYY-MM-DD` section.
3. Confirm the `v0.39.5` changelog calls out:
   - MCP client support for stdio and Streamable HTTP servers.
   - MCP OAuth 2.1 authentication with PKCE, token storage, refresh, and logout.
   - Dynamic MCP tool discovery and namespaced `mcp__<server>__<tool>` execution.
   - MCP diagnostics (`mcp list`, `mcp test`, `mcp login`, `mcp logout`) and secure settings/token handling.
   - Provider stream timeout, Codex replay, cargo-deny, auth-read, test, and HTTP-client-cache fixes.
   - Provider-visible prompt guidance cleanup.
5. Run `cargo fmt --check`, `cargo check`, `cargo test --quiet`, `cargo clippy -- -D warnings`, `cargo run --bin magi-code -- --help`, and `cargo run --bin magi-code -- --version`.
6. Commit with subject `release: v0.39.5`.
7. Create and push the immutable annotated tag `v0.39.5`.
8. Publish a GitHub Release for `v0.39.5` using the changelog notes.

Do not tag `v0.39.5` while its shipped changes remain only under `Unreleased`, while Cargo/README versions still report `0.39.0`, or from a dirty working tree.

## Release `v0.39.0`

`v0.39.0` is a minor release because it converts provider-visible built-in tool prompts into compact JSON objects, adds runtime fact rendering for prompt-template variables, refines image-analysis wording, and fixes eval harness report completeness while preserving existing CLI/config/session behavior.

Before tagging `v0.39.0`:

1. Confirm `Cargo.toml` has `version = "0.39.0"` and README badges or version references match.
2. Move the current `CHANGELOG.md` `Unreleased` entries into a `## [0.39.0] - YYYY-MM-DD` section.
3. Confirm the `v0.39.0` changelog calls out:
   - Built-in tool prompt fragments converted to compact JSON objects.
   - Available-tools wrapper tightened to omit empty/unused arguments and avoid unsupported arguments.
   - Runtime fact rendering for prompt templates (`operating_system`, `terminal_environment`).
   - Image-analysis system prompt wording refinement.
   - Eval harness report completeness fix for system prompts, metadata, and transcripts.
4. Run `cargo fmt --check`, `cargo check`, `cargo test --quiet`, `cargo clippy -- -D warnings`, and `magi-code --version`.
5. Commit with subject `release: v0.39.0`.
6. Create and push the immutable annotated tag `v0.39.0`.
7. Publish a GitHub Release for `v0.39.0` using the changelog notes.

Do not tag `v0.39.0` while its shipped changes remain only under `Unreleased`, while Cargo/README versions still report `0.38.2`, or from a dirty working tree.

## Release `v0.38.2`

`v0.38.2` is a patch release because it rewrites provider-visible tool prompts into schema-mirrored structured blocks and removes stale generated prompt guidance while preserving existing CLI/config/session behavior.

Before tagging `v0.38.2`:

1. Confirm `Cargo.toml` has `version = "0.38.2"` and README badges or version references match.
2. Move the current `CHANGELOG.md` `Unreleased` entries into a `## [0.38.2] - YYYY-MM-DD` section.
3. Confirm the `v0.38.2` changelog calls out:
   - Provider-visible tool descriptions for all built-in tools use consistent structured `<Tool>` blocks with explicit parameter lists, bounds, and enums matching runtime schemas.
   - The base system prompt, skills/tools wrappers, and subagent-identity wrapper are tightened to match actual tool and dispatch names.
   - Stale generated `prompts/AGENTS.md` documentation is removed from the prompts tree.
5. Run the release verification commands from the checklist below, using `cargo test --quiet` for full test verification.
6. Commit the release metadata.
7. Create and push the immutable annotated tag `v0.38.2`.
8. Publish a GitHub Release for `v0.38.2` using the changelog notes.

Do not tag `v0.38.2` while its shipped changes remain only under `Unreleased`, while Cargo/README versions still report `0.38.1`, or from a dirty working tree.

## Release `v0.38.1`

`v0.38.1` is a patch release because it surfaces provider-context injection in Mission Control and hardens streaming, transcript persistence, session replay, and eval reporting behavior while preserving existing CLI/config/session contracts.

Before tagging `v0.38.1`:

1. Confirm `Cargo.toml` has `version = "0.38.1"` and README badges or version references match.
2. Move the current `CHANGELOG.md` `Unreleased` entries into a `## [0.38.1] - YYYY-MM-DD` section.
3. Confirm the `v0.38.1` changelog calls out:
   - Provider-context injection is visible in Mission Control activity, transcript replay/history, output events, and configuration docs.
   - Eval-core HTML/JSON reports can be generated by the matrix and single-run eval harnesses.
   - Cancelled or failed partial assistant text is persisted and replayed instead of being dropped.
   - Streaming, Anthropic tool-use handling, SSE parsing, usage-token totals, transport cancellation, session locks, JSONL durability, and tool-result persistence are hardened.
   - OpenAI-compatible eval adapter fixtures no longer send `null` tool names, and the Foundry matrix entry points at the live model endpoint.
5. Run the release verification commands from the checklist below, using `cargo test --quiet` for full test verification.
6. Commit the release metadata.
7. Create and push the immutable annotated tag `v0.38.1`.
8. Publish a GitHub Release for `v0.38.1` using the changelog notes.

Do not tag `v0.38.1` while its shipped changes remain only under `Unreleased`, while Cargo/README versions still report `0.38.0`, or from a dirty working tree.

## Release `v0.38.0`

`v0.38.0` is a minor release because it adds the `view_image` built-in tool and prompt-guidance eval harness, upgrades core dependencies, and ships focused provider/model fixes while preserving existing CLI/config/session behavior.

Before tagging `v0.38.0`:

1. Confirm `Cargo.toml` has `version = "0.38.0"` and README badges or version references match.
2. Move the current `CHANGELOG.md` `Unreleased` entries into a `## [0.38.0] - YYYY-MM-DD` section.
3. Confirm the `v0.38.0` changelog calls out:
   - `view_image` can inspect local images through a settings-configured vision model across Anthropic, Claude Code, OpenAI Codex, OpenAI, and OpenAI-compatible custom providers.
   - `view_image` refreshes OAuth tokens before tool-internal HTTP requests, never falls back to `selected_model`, and redacts base64/data URLs in outputs, sessions, metadata, and hooks.
   - `--dump-prompt --provider <target>` outputs provider-ready prompt fixtures without sessions, providers, tools, TUI startup, or auth validation.
   - The prompt-guidance eval harness covers real runtime prompts and tool schemas across provider adapters, eval cases, model matrix runs, and documentation.
   - Dependency upgrades include reqwest 0.13, sha2 0.11, tiktoken-rs 0.12, dirs 6.0, ratatui-family crates, and current patch releases.
   - Per-model thinking-level selection exposes exact supported levels for `openai-codex/gpt-5.5` and Z.ai `glm-5.2`.
   - `view_image` `openai-codex` routing uses the ChatGPT Codex backend instead of the public OpenAI Responses API.
5. Run the release verification commands from the checklist below, using `cargo test --quiet` for full test verification.
6. Commit the release metadata.
7. Create and push the immutable annotated tag `v0.38.0`.
8. Publish a GitHub Release for `v0.38.0` using the changelog notes.

Do not tag `v0.38.0` while its shipped changes remain only under `Unreleased`, while Cargo/README versions still report `0.37.0`, or from a dirty working tree.

## Release `v0.37.0`

`v0.37.0` is a minor release because it adds user-visible Mission Control steering during active turns and expands provider-visible hook context injection phases while preserving existing stable CLI/config/session behavior.

Before tagging `v0.37.0`:

1. Confirm `Cargo.toml` has `version = "0.37.0"` and README badges or version references match.
2. Move the current `CHANGELOG.md` `Unreleased` entries into a `## [0.37.0] - YYYY-MM-DD` section.
3. Confirm the `v0.37.0` changelog calls out:
   - Mission Control users can queue real-time steering during active provider/tool runs, with injection at the next safe post-tool or text-action continuation boundary.
   - Classic shell and `--print` behavior remain unchanged.
   - `after_assistant` and `after_reasoning` hooks support opt-in provider context injection through the bounded `context_items` JSON stdout contract.
   - Mission Control live transcript reconciliation no longer duplicates or overwrites assistant/reasoning cards across interleaved reasoning/content streams.
5. Run the release verification commands from the checklist below, using `cargo test --quiet` for full test verification.
6. Commit the release metadata.
7. Create and push the immutable annotated tag `v0.37.0`.
8. Publish a GitHub Release for `v0.37.0` using the changelog notes.

Do not tag `v0.37.0` while its shipped changes remain only under `Unreleased`, while Cargo/README versions still report `0.36.2`, or from a dirty working tree.

## Release `v0.36.2`

`v0.36.2` is a patch release because it adds a bounded opt-in hook context injection path without changing default hook stdout behavior or existing CLI/config/session contracts.

Before tagging `v0.36.2`:

1. Confirm `Cargo.toml` has `version = "0.36.2"` and README badges or version references match.
2. Move the current `CHANGELOG.md` `Unreleased` entries into a `## [0.36.2] - YYYY-MM-DD` section.
3. Confirm the `v0.36.2` changelog calls out:
   - Successful `after_tool` hooks can opt in to provider-visible follow-up context by returning bounded `context_items` JSON.
   - Hook stdout remains local-only by default unless the explicit injection path is used.
5. Run the release verification commands from the checklist below, using `cargo test --quiet` for full test verification.
6. Commit the release metadata.
7. Create and push the immutable annotated tag `v0.36.2`.
8. Publish a GitHub Release for `v0.36.2` using the changelog notes.

Do not tag `v0.36.2` while its shipped changes remain only under `Unreleased`, while Cargo/README versions still report `0.36.1`, or from a dirty working tree.

## Release `v0.36.1`

`v0.36.1` is a patch release because it fixes Mission Control reasoning summary grouping and tool transcript activity ordering while preserving existing CLI/config/session behavior.

Before tagging `v0.36.1`:

1. Confirm `Cargo.toml` has `version = "0.36.1"` and README badges or version references match.
2. Move the current `CHANGELOG.md` `Unreleased` entries into a `## [0.36.1] - YYYY-MM-DD` section.
3. Confirm the `v0.36.1` changelog calls out:
   - Mission Control reasoning summaries no longer fragment into multiple activity roots during reasoning-capable Chat Completions multi-step turns; primary reasoning groups into one turn-scoped activity with an accumulated `reasoning summaries ×N` label and detail, matching the existing subagent reasoning grouping pattern, and session replay groups reasoning per user turn using history-scoped IDs without changing the JSONL schema.
   - Mission Control tool transcript rows no longer appear before their matching activity tree node; `ActivityEvent::Started` is emitted before `OutputEvent::ToolStarted`, reducing lazy-fallback pop and visual ordering churn.
5. Run the release verification commands from the checklist below, using `cargo test --quiet` for full test verification.
6. Commit the release metadata.
7. Create and push the immutable annotated tag `v0.36.1`.
8. Publish a GitHub Release for `v0.36.1` using the changelog notes.

Do not tag `v0.36.1` while its shipped changes remain only under `Unreleased`, while Cargo/README versions still report `0.36.0`, or from a dirty working tree.

## Release `v0.36.0`

`v0.36.0` is a minor release because it adds the experimental TUI v2 workspace redesign and ships notable Claude Code provider, Mission Control rendering, replay, and provider timeout fixes while preserving existing stable CLI behavior.

Before tagging `v0.36.0`:

1. Confirm `Cargo.toml` has `version = "0.36.0"` and README badges or version references match.
2. Move the current `CHANGELOG.md` `Unreleased` entries into a `## [0.36.0] - YYYY-MM-DD` section.
3. Confirm the `v0.36.0` changelog calls out:
   - Experimental TUI v2 (`--tui-experimental`) with Workspaces/Nexus tabs, workspace persistence, folder/git-repo selection, and git worktree detection.
   - `claude-code` provider migration from `claude -p` subprocess bridging to direct Anthropic Messages API HTTP using Claude subscription OAuth credentials.
   - Anthropic failed-tool continuation fallback content and surfaced `ffgrep` diagnostics for empty raw tool output.
   - Mission Control transcript row, selection, border, control-character, activity-label, and `parallel_subagents` preview rendering fixes aligned with Ratatui grapheme behavior.
   - Codex Responses replay sanitization for `content: null` assistant tool-call messages after model switches.
   - Interrupted provider turn recovery after stream idle timeouts and bounded provider response-header waits.
5. Run the release verification commands from the checklist below, using `cargo test --quiet` for full test verification.
6. Commit the release metadata.
7. Create and push the immutable annotated tag `v0.36.0`.
8. Publish a GitHub Release for `v0.36.0` using the changelog notes.

Do not tag `v0.36.0` while its shipped changes remain only under `Unreleased`, while Cargo/README versions still report `0.35.2`, or from a dirty working tree.

## Release `v0.35.2`

`v0.35.2` is a patch release because it fixes multi-segment assistant text separation for Chat Completions providers and adds custom-provider catalog override support while preserving CLI, config, and session compatibility.

Before tagging `v0.35.2`:

1. Confirm `Cargo.toml` has `version = "0.35.2"` and README badges or version references match.
2. Move the current `CHANGELOG.md` `Unreleased` entries into a `## [0.35.2] - YYYY-MM-DD` section.
3. Confirm the `v0.35.2` changelog calls out:
   - Multi-segment assistant turns now inject `\n\n` separators at tool-iteration boundaries across `output.text`, live `AssistantDelta` events, and persisted `assistant_chunk` events.
   - Custom providers support `extra_models` override entries for provider-local model ids omitted by upstream `/models` responses.
   - Override entries are normalized, deduped against live `/models` results, and included in the catalog cache fingerprint.
   - `extra_models` documentation was added to `README.md`, `docs/features/configuration.md`, and `docs/features/provider-authentication.md`.
5. Run the release verification commands from the checklist below, using `cargo test --quiet` for full test verification.
6. Commit the release metadata.
7. Create and push the immutable annotated tag `v0.35.2`.
8. Publish a GitHub Release for `v0.35.2` using the changelog notes.

Do not tag `v0.35.2` while its shipped changes remain only under `Unreleased`, while Cargo/README versions still report `0.35.1`, or from a dirty working tree.

## Release `v0.35.1`

`v0.35.1` is a patch release because it removes a deferred Mission Control TachyonFX implementation and hardens supply-chain release policy while preserving CLI, config, and session behavior.

Before tagging `v0.35.1`:

1. Confirm `Cargo.toml` has `version = "0.35.1"` and README badges or version references match.
2. Move the current `CHANGELOG.md` `Unreleased` entries into a `## [0.35.1] - YYYY-MM-DD` section.
3. Confirm the `v0.35.1` changelog calls out:
   - Removed the current TachyonFX implementation and Mission Control usages for issue #128.
   - Removed the vendored TachyonFX subtree, runtime effects configuration, effect code paths, and related profiling/demo references.
   - Pinned `cargo-deny` CI installation to version 0.19.8.
   - Duplicate dependency policy now denies by default with exact documented exceptions.
   - ADR-0039 documents deferred `cargo-vet` adoption until real audit metadata can be maintained.
5. Run the release verification commands from the checklist below, using `cargo test --quiet` for full test verification.
6. Commit the release metadata.
7. Create and push the immutable annotated tag `v0.35.1`.
8. Publish a GitHub Release for `v0.35.1` using the changelog notes.

Do not tag `v0.35.1` while its shipped changes remain only under `Unreleased`, while Cargo/README versions still report `0.35.0`, or from a dirty working tree.

## Release `v0.35.0`

`v0.35.0` is a minor release because it ships dependency and search-backend changes that affect install footprint, RustSec posture, and maintained tool internals while preserving user-facing `fffind`/`ffgrep` behavior.

Before tagging `v0.35.0`:

1. Confirm `Cargo.toml` has `version = "0.35.0"` and README badges or version references match.
2. Move the current `CHANGELOG.md` `Unreleased` entries into a `## [0.35.0] - YYYY-MM-DD` section.
3. Confirm the `v0.35.0` changelog calls out:
   - Removed `fff-search` and the local FFF-backed `ffgrep` adapter.
   - `fffind` now uses a local bounded Rust path search.
   - `ffgrep` keeps `rg` first with the existing Rust fallback.
   - `syntect` now uses the pure-Rust `regex-fancy` backend instead of native Oniguruma.
   - The RustSec `bincode` advisory ignore is narrowed to the retained `syntect` packdump path.
   - Hierarchical `AGENTS.md` guidance was regenerated.
5. Run the release verification commands from the checklist below, using `cargo test --quiet` for full test verification.
6. Commit the release metadata.
7. Create and push the immutable annotated tag `v0.35.0`.
8. Publish a GitHub Release for `v0.35.0` using the changelog notes.

Do not tag `v0.35.0` while its shipped changes remain only under `Unreleased`, while Cargo/README versions still report `0.34.0`, or from a dirty working tree.

## Release `v0.34.0`

`v0.34.0` is a minor release because it adds generated `settings.json` JSON Schema support and ships notable subagent, public API, Mission Control, OpenAI provider, session metadata, provider allocation, slash-command, read/search, and model-catalog improvements.

Before tagging `v0.34.0`:

1. Confirm `Cargo.toml` has `version = "0.34.0"` and README badges or version references match.
2. Move the current `CHANGELOG.md` `Unreleased` entries into a `## [0.34.0] - YYYY-MM-DD` section.
3. Confirm the `v0.34.0` changelog calls out:
   - Generated `settings.json` JSON Schema startup support with safe `$schema` metadata insertion.
   - Focused subagent runtime modules preserving `parallel_subagents` behavior.
   - Narrowed public library surface and focused Rust test module splits for issue #116.
   - Mission Control TUI controller decomposition preserving display behavior.
   - OpenAI provider implementation split into focused modules preserving provider behavior.
   - ADR-0037 non-authoritative session metadata sidecar for session listing, `--continue`, picker labels, and pruning.
   - Provider continuation and token projection allocation reductions.
   - Mission Control Git refresh coalescing, unified slash-command parsing, read/search tool line slicing/path-policy fixes, and parallel model catalog discovery.
   - Generated settings schema documentation updates.
5. Run the release verification commands from the checklist below, using `cargo test --quiet` for full test verification.
6. Commit the release metadata.
7. Create and push the immutable annotated tag `v0.34.0`.
8. Publish a GitHub Release for `v0.34.0` using the changelog notes.

Do not tag `v0.34.0` while its shipped changes remain only under `Unreleased`, while Cargo/README versions still report `0.33.1`, or from a dirty working tree.

## Release `v0.33.1`

`v0.33.1` is a minor release because it adds a standalone Mission Control TUI design demo and a `cargo-deny` supply-chain gate, plus performance, persistence, provider cleanup, dependency-feature, and Mission Control reliability fixes.

Before tagging `v0.33.1`:

1. Confirm `Cargo.toml` has `version = "0.33.1"` and README badges or version references match.
2. Move the current `CHANGELOG.md` `Unreleased` entries into a `## [0.33.1] - YYYY-MM-DD` section.
3. Confirm the `v0.33.1` changelog calls out:
   - Standalone Mission Control TUI design demo HTML artifact.
   - `cargo-deny` supply-chain policy and CI gate.
   - Reduced token projection, session listing, tool hot-path, scoped FFF index, and streaming file-read overhead.
   - Tightened dependency feature posture, direct `thiserror` v2, and trimmed `syntect` loader features removing the `yaml-rust` advisory path.
   - Hardened `MC_HOME`, OAuth callback decoding, tolerant session reads, auth/settings/session persistence races, provider/subagent/self-update cleanup, Mission Control Git/model-catalog refreshes, browser tool locking, and square transcript borders.
   - ADR-0036 and completed audit repair documentation updates.
5. Run the release verification commands from the checklist below, using `cargo test --quiet` for full test verification.
6. Commit the release metadata.
7. Create and push the immutable annotated tag `v0.33.1`.
8. Publish a GitHub Release for `v0.33.1` using the changelog notes.

Do not tag `v0.33.1` while its shipped changes remain only under `Unreleased`, while Cargo/README versions still report `0.33.0`, or from a dirty working tree.

## Release `v0.33.0`

`v0.33.0` is a minor release because it adds first-class Anthropic Messages API and Claude Code provider support, plus custom-provider compatibility and reliability fixes.

Before tagging `v0.33.0`:

1. Confirm `Cargo.toml` has `version = "0.33.0"` and README badges or version references match.
2. Move the current `CHANGELOG.md` `Unreleased` entries into a `## [0.33.0] - YYYY-MM-DD` section.
3. Confirm the `v0.33.0` changelog calls out:
   - First-class Anthropic Messages API provider support using `ANTHROPIC_API_KEY` or provider-keyed auth records.
   - Claude Code provider support through the local `claude` CLI with subscription/OAuth credentials isolated from API-key providers.
   - Relaxed custom-provider base URL validation for API roots beyond `/v1` while endpoint URLs remain rejected.
   - Mission Control subagent reasoning summaries grouped into one expandable Activity row.
   - OpenCode-style OpenAI-compatible streamed tool calls executing when streams finish with `stop` or `[DONE]`.
   - Reliability fixes for test environment mutation, model-catalog body bounds, tolerant session replay, search limits, and incomplete-turn persistence.
5. Run the release verification commands from the checklist below, using `cargo test --quiet` for full test verification.
6. Commit the release metadata.
7. Create and push the immutable annotated tag `v0.33.0`.
8. Publish a GitHub Release for `v0.33.0` using the changelog notes.

Do not tag `v0.33.0` while its shipped changes remain only under `Unreleased`, while Cargo/README versions still report `0.32.0`, or from a dirty working tree.

## Release `v0.32.0`

`v0.32.0` is a minor release because it adds settings-backed configured markdown instruction files and ships notable Mission Control detail-pane, memory profiling, repo guidance, and internal test-harness updates.

Before tagging `v0.32.0`:

1. Confirm `Cargo.toml` has `version = "0.32.0"` and README badges or version references match.
2. Move the current `CHANGELOG.md` `Unreleased` entries into a `## [0.32.0] - YYYY-MM-DD` section.
3. Confirm the `v0.32.0` changelog calls out:
   - Settings-backed `instructions.additional_markdown_paths` for ordered absolute UTF-8 `.md` instruction files inherited by subagents.
   - Credential-free memory profiling workflow and benchmark history docs.
   - Redesigned Mission Control selected Activity detail pane with sticky summary, scrollable rich body rendering, improved metadata, and synchronized keyboard/mouse scroll bounds.
   - Focused internal test-module and diagnostic profiling harness splits.
   - Condensed repo-specific agent guidance.
5. Run the release verification commands from the checklist below, using `cargo test --quiet` for full test verification.
6. Commit the release metadata.
7. Create and push the immutable annotated tag `v0.32.0`.
8. Publish a GitHub Release for `v0.32.0` using the changelog notes.

Do not tag `v0.32.0` while its shipped changes remain only under `Unreleased`, while Cargo/README versions still report `0.31.2`, or from a dirty working tree.

## Release `v0.31.2`

`v0.31.2` is a patch release because it ships internal runtime/module refactors, Mission Control display-label polish, and README documentation slimming without changing CLI/config/session contracts.

Before tagging `v0.31.2`:

1. Confirm `Cargo.toml` has `version = "0.31.2"` and README badges or version references match.
2. Move the current `CHANGELOG.md` `Unreleased` entries into a `## [0.31.2] - YYYY-MM-DD` section.
3. Confirm the `v0.31.2` changelog calls out:
   - Internal command execution, tool dispatch/result handling, context cache/token logic, OpenAI stream transport, output display metadata, and Mission Control viewport state refactors preserve runtime behavior.
   - Mission Control display labels no longer duplicate thinking-token and Activity/Git pane border counts while right-tab counts remain visible.
   - Root README is slimmer while retaining detailed feature-documentation links.
5. Run the release verification commands from the checklist below, using `cargo test --quiet` for full test verification.
6. Commit the release metadata.
7. Create and push the immutable annotated tag `v0.31.2`.
8. Publish a GitHub Release for `v0.31.2` using the changelog notes.

Do not tag `v0.31.2` while its shipped changes remain only under `Unreleased`, while Cargo/README versions still report `0.31.1`, or from a dirty working tree.

## Release `v0.31.1`

`v0.31.1` is a patch release because it ships a focused Mission Control Bash Mode transcript rendering fix without changing CLI/config/session contracts.

Before tagging `v0.31.1`:

1. Confirm `Cargo.toml` has `version = "0.31.1"` and README badges or version references match.
2. Move the current `CHANGELOG.md` `Unreleased` entries into a `## [0.31.1] - YYYY-MM-DD` section.
3. Confirm the `v0.31.1` changelog calls out:
   - Bash Mode inline response cards in Mission Control show full local command output.
   - Assistant-initiated bash tool calls still keep compact previews.
5. Run the release verification commands from the checklist below, using `cargo test --quiet` for full test verification.
6. Commit the release metadata.
7. Create and push the immutable annotated tag `v0.31.1`.
8. Publish a GitHub Release for `v0.31.1` using the changelog notes.

Do not tag `v0.31.1` while its shipped changes remain only under `Unreleased`, while Cargo/README versions still report `0.31.0`, or from a dirty working tree.

## Release `v0.31.0`

`v0.31.0` is a minor release because it adds user-visible subagent token totals and ships Mission Control performance, activity-tree, settings, model-catalog, and prompt/tool metadata updates.

Before tagging `v0.31.0`:

1. Confirm `Cargo.toml` has `version = "0.31.0"` and README badges or version references match.
2. Move the current `CHANGELOG.md` `Unreleased` entries into a `## [0.31.0] - YYYY-MM-DD` section.
3. Confirm the `v0.31.0` changelog calls out:
   - Completed `parallel_subagents` token totals in safe tool metadata, print output, and Mission Control transcripts without exposing raw child output.
   - Mission Control scroll/render overhead reductions, scroll-only redraw throttling, viewport rendering virtualization, and transcript card projection caching.
   - Mission Control activity-tree mouse-wheel scrolling now preserves selected activity and selected-detail scroll position.
   - Durable `settings.json` key normalization for `selected_model`, `skills.disabled`, and `integrations.herdr` while preserving legacy reads.
   - Custom provider model catalog cache invalidation for models.dev namespace changes.
   - Primary reasoning summary line-items in the Mission Control Activity tree.
   - Built-in tool capability descriptions moved into bundled `prompts/tools/*.md` sources while preserving provider schema output.
5. Run the release verification commands from the checklist below, using `cargo test --quiet` for full test verification.
6. Commit the release metadata.
7. Create and push the immutable annotated tag `v0.31.0`.
8. Publish a GitHub Release for `v0.31.0` using the changelog notes.

Do not tag `v0.31.0` while its shipped changes remain only under `Unreleased`, while Cargo/README versions still report `0.30.0`, or from a dirty working tree.

## Release `v0.30.0`

`v0.30.0` is a minor release because it adds the first-class browser automation tool and live subagent context usage display, with Mission Control shortcut, CPU, and bash-mode reliability updates.

Before tagging `v0.30.0`:

1. Confirm `Cargo.toml` has `version = "0.30.0"` and README badges or version references match.
2. Move the current `CHANGELOG.md` `Unreleased` entries into a `## [0.30.0] - YYYY-MM-DD` section.
3. Confirm the `v0.30.0` changelog calls out:
   - First-class `browser` tool backed by the external `dev-browser` CLI with headless/headed/connect transports, bounded output, and display metadata.
   - Live subagent context usage display for `parallel_subagents` transcript cards in Mission Control.
   - Mission Control Prompt focus shortcut changed from `Ctrl-P` to `Alt-P`, while `Esc` remains the prompt-focus alias.
   - Provider/TUI CPU churn reductions, bang-prefixed bash-mode persistence/auth fixes, and subprocess pipe-reader cleanup tolerance under load.
   - CPU benchmark history documentation for issue #48 comparisons.
5. Run the release verification commands from the checklist below, using `cargo test --quiet` for full test verification.
6. Commit the release metadata.
7. Create and push the immutable annotated tag `v0.30.0`.
8. Publish a GitHub Release for `v0.30.0` using the changelog notes.

Do not tag `v0.30.0` while its shipped changes remain only under `Unreleased`, while Cargo/README versions still report `0.29.4`, or from a dirty working tree.

## Release `v0.29.4`

`v0.29.4` is a minor release because it adds bang-prefixed local bash mode for shell and Mission Control prompts, plus focused Herdr follow-up status and session-title reliability fixes.

Before tagging `v0.29.4`:

1. Confirm `Cargo.toml` has `version = "0.29.4"` and README badges or version references match.
2. Move the current `CHANGELOG.md` `Unreleased` entries into a `## [0.29.4] - YYYY-MM-DD` section.
3. Confirm the `v0.29.4` changelog calls out:
   - Bang-prefixed bash mode runs prompts beginning with `!` through the local bash tool without provider authentication.
   - Herdr follow-up turn status reporting keeps process-monotonic sequence values across reporter instances.
   - Session title generation reliably creates one title per session and flushes background title jobs in print mode without blocking interactive modes.
5. Run the release verification commands from the checklist below, using `cargo test --quiet` for full test verification.
6. Commit the release metadata.
7. Create and push the immutable annotated tag `v0.29.4`.
8. Publish a GitHub Release for `v0.29.4` using the changelog notes.

Do not tag `v0.29.4` while its shipped changes remain only under `Unreleased`, while Cargo/README versions still report `0.29.3`, or from a dirty working tree.

## Release `v0.29.3`

`v0.29.3` is a patch release because it ships focused Mission Control prompt-focus polish: `Ctrl-P` is now the reliable global Prompt focus shortcut while `Esc` remains the compatibility alias.

Before tagging `v0.29.3`:

1. Confirm `Cargo.toml` has `version = "0.29.3"` and README badges or version references match.
2. Move the current `CHANGELOG.md` `Unreleased` entries into a `## [0.29.3] - YYYY-MM-DD` section.
3. Confirm the `v0.29.3` changelog calls out:
   - Mission Control `Ctrl-P` as the reliable global Prompt focus shortcut.
   - `Esc` remains the compatibility prompt-focus alias.
5. Run the release verification commands from the checklist below, using `cargo test --quiet` for full test verification.
6. Commit the release metadata.
7. Create and push the immutable annotated tag `v0.29.3`.
8. Publish a GitHub Release for `v0.29.3` using the changelog notes.

Do not tag `v0.29.3` while its shipped changes remain only under `Unreleased`, while Cargo/README versions still report `0.29.2`, or from a dirty working tree.

## Release `v0.29.2`

`v0.29.2` is a minor release because it adds opt-in Herdr agent-state reporting and CI release-safety checks, while also shipping focused CLI/TUI cancellation, replay, and API-key guidance fixes.

Before tagging `v0.29.2`:

1. Confirm `Cargo.toml` has `version = "0.29.2"` and README badges or version references match.
2. Move the current `CHANGELOG.md` `Unreleased` entries into a `## [0.29.2] - YYYY-MM-DD` section.
3. Confirm the `v0.29.2` changelog calls out:
   - Opt-in Herdr agent-state reporting for active parent turns.
   - CI Rust checks for formatting, build, tests, clippy warnings, and pull-request SemVer validation.
   - Deprecated `--api-key` guidance in favor of provider-specific environment variables or `/login`.
   - Mission Control Alt prompt focus, cancellation propagation, whitespace-only assistant replay, and Rust quality fixes.
5. Run the release verification commands from the checklist below, using `cargo test --quiet` for full test verification.
6. Commit the release metadata.
7. Create and push the immutable annotated tag `v0.29.2`.
8. Publish a GitHub Release for `v0.29.2` using the changelog notes.

Do not tag `v0.29.2` while its shipped changes remain only under `Unreleased`, while Cargo/README versions still report `0.29.1`, or from a dirty working tree.

## Release `v0.29.1`

`v0.29.1` is a patch release because it fixes provider-visible subagent identity propagation for delegated child agents and preserves depth-limit behavior when nested `parallel_subagents` is disabled.

Before tagging `v0.29.1`:

1. Confirm `Cargo.toml` has `version = "0.29.1"` and README badges or version references match.
2. Move the current `CHANGELOG.md` `Unreleased` entries into a `## [0.29.1] - YYYY-MM-DD` section.
3. Confirm the `v0.29.1` changelog calls out:
   - Delegated subagents receive the available subagent identity list when `parallel_subagents` remains enabled.
   - Parent prompts do not need to repeat available identities for child identity selection.
   - Depth-limited nested subagents do not inherit identity lists after the `parallel_subagents` schema is hidden.
5. Run the release verification commands from the checklist below, using `cargo test --quiet` for full test verification.
6. Commit the release metadata.
7. Create and push the immutable annotated tag `v0.29.1`.
8. Publish a GitHub Release for `v0.29.1` using the changelog notes.

Do not tag `v0.29.1` while its shipped changes remain only under `Unreleased`, while Cargo/README versions still report `0.29.0`, or from a dirty working tree.

## Release `v0.29.0`

`v0.29.0` is a minor release because it changes production `ffgrep` to use FFF-first content search while preserving the existing tool schema and fallback behavior.

Before tagging `v0.29.0`:

1. Confirm `Cargo.toml` has `version = "0.29.0"` and README badges or version references match.
2. Move the current `CHANGELOG.md` `Unreleased` entries into a `## [0.29.0] - YYYY-MM-DD` section.
3. Confirm the `v0.29.0` changelog calls out:
   - Production `ffgrep` now uses FFF-first content search.
   - Fallback to existing `rg`/Rust behavior remains available.
   - Schema, cwd-relative `path:line:content`, hard visible limits, safe metadata, and documented deterministic ordering/context differences are preserved.
5. Run the release verification commands from the checklist below, using `cargo test --quiet` for full test verification.
6. Commit the release metadata.
7. Create and push the immutable annotated tag `v0.29.0`.
8. Publish a GitHub Release for `v0.29.0` using the changelog notes.

Do not tag `v0.29.0` while its shipped changes remain only under `Unreleased`, while Cargo/README versions still report `0.28.5`, or from a dirty working tree.

## Release `v0.28.5`

`v0.28.5` is a minor release because it includes user-visible provider-visible tool output compression configuration and configurable nested `parallel_subagents` depth, plus Mission Control status fixes and prompt-context delimiter polish.

Before tagging `v0.28.5`:

1. Confirm `Cargo.toml` has `version = "0.28.5"` and README badges or version references match.
2. Move the current `CHANGELOG.md` `Unreleased` entries into a `## [0.28.5] - YYYY-MM-DD` section.
3. Confirm the `v0.28.5` changelog calls out:
   - Provider-visible tool output compression for recognized `bash` commands while preserving raw local/session results.
   - Configurable nested `parallel_subagents` depth, provider schema hiding at the configured limit, runtime recursion rejection, and Mission Control depth metadata.
   - Mission Control Git tab counter refresh after subagent changes and run completion.
   - Mission Control transcript header fixed-width context percentage and thinking-token values.
   - Dynamic `AGENTS.md` context delimiter wrappers and regenerated repository agent guidance docs.
5. Run the release verification commands from the checklist below, using `cargo test --quiet` for full test verification.
6. Commit the release metadata.
7. Create and push the immutable annotated tag `v0.28.5`.
8. Publish a GitHub Release for `v0.28.5` using the changelog notes.

Do not tag `v0.28.5` while its shipped changes remain only under `Unreleased`, while Cargo/README versions still report `0.28.4`, or from a dirty working tree.

## Release `v0.28.4`

`v0.28.4` is a patch release because it contains focused streaming, transcript, session replay, and cancellation reliability fixes.

Before tagging `v0.28.4`:

1. Confirm `Cargo.toml` has `version = "0.28.4"` and README badges or version references match.
2. Move the current `CHANGELOG.md` `Unreleased` entries into a `## [0.28.4] - YYYY-MM-DD` section.
3. Confirm the `v0.28.4` changelog calls out:
   - Provider response-header, idle SSE read, retry backoff, and post-delta cancellation returning promptly.
   - Pending assistant transcript chunks flushing before canceled runs finish.
   - Streaming assistant/thinking transcript redaction for credentials split across provider deltas.
   - Orphaned or duplicate tool results downgrading to bounded legacy replay notes.
   - Oversized session JSONL, SSE event buffers, and tool-call arguments failing with bounded sanitized errors.
   - Mission Control standalone Alt prompt focus working while modal overlays are active.
5. Run the release verification commands from the checklist below, using `cargo test --quiet` for full test verification.
6. Commit the release metadata.
7. Create and push the immutable annotated tag `v0.28.4`.
8. Publish a GitHub Release for `v0.28.4` using the changelog notes.

Do not tag `v0.28.4` while its shipped changes remain only under `Unreleased`, while Cargo/README versions still report `0.28.3`, or from a dirty working tree.

## Release `v0.28.3`

`v0.28.3` is a patch release because it contains a focused custom OpenAI-compatible Responses provider reasoning-summary fix.

Before tagging `v0.28.3`:

1. Confirm `Cargo.toml` has `version = "0.28.3"` and README badges or version references match.
2. Move the current `CHANGELOG.md` `Unreleased` entries into a `## [0.28.3] - YYYY-MM-DD` section.
3. Confirm the `v0.28.3` changelog calls out:
   - Custom OpenAI-compatible Responses providers requesting provider-authored reasoning summaries.
   - Completed reasoning summary stream events surfacing correctly.
   - Encrypted reasoning continuation data remaining preserved for provider replay.
5. Run the release verification commands from the checklist below, using `cargo test --quiet` for full test verification.
6. Commit the release metadata.
7. Create and push the immutable annotated tag `v0.28.3`.
8. Publish a GitHub Release for `v0.28.3` using the changelog notes.

Do not tag `v0.28.3` while its shipped changes remain only under `Unreleased`, while Cargo/README versions still report `0.28.2`, or from a dirty working tree.

## Release `v0.28.2`

`v0.28.2` is a minor release because it adds user-visible live tokenizer-backed Mission Control context usage projection for OpenAI/Codex models, with fallback estimates and provider-exact reconciliation.

Before tagging `v0.28.2`:

1. Confirm `Cargo.toml` has `version = "0.28.2"` and README badges or version references match.
2. Move the current `CHANGELOG.md` `Unreleased` entries into a `## [0.28.2] - YYYY-MM-DD` section.
3. Confirm the `v0.28.2` changelog calls out:
   - PRD-0059 tokenizer-backed live Mission Control context usage projection.
   - `tiktoken-rs` use for OpenAI Codex-supported models.
   - Fallback estimates for unsupported providers/models.
   - Provider exact usage winning when available.
   - Missing input/prompt usage fields no longer zeroing known nonzero context usage.
5. Run the release verification commands from the checklist below, using `cargo test --quiet` for full test verification.
6. Commit the release metadata.
7. Create and push the immutable annotated tag `v0.28.2`.
8. Publish a GitHub Release for `v0.28.2` using the changelog notes.

Do not tag `v0.28.2` while its shipped changes remain only under `Unreleased`, while Cargo/README versions still report `0.28.1`, or from a dirty working tree.

## Release `v0.28.1`

`v0.28.1` is a patch release because it contains a focused session replay recovery fix for semantic-progress provider timeouts.

Before tagging `v0.28.1`:

1. Confirm `Cargo.toml` has `version = "0.28.1"` and README badges or version references match.
2. Move the current `CHANGELOG.md` `Unreleased` entries into a `## [0.28.1] - YYYY-MM-DD` section.
3. Confirm the `v0.28.1` changelog calls out:
   - Session replay recovery for semantic-progress provider timeouts.
   - Completed tool results being summarized safely instead of replaying orphaned structured tool state.
5. Run the release verification commands from the checklist below, using `cargo test --quiet` for full test verification.
6. Commit the release metadata.
7. Create and push the immutable annotated tag `v0.28.1`.
8. Publish a GitHub Release for `v0.28.1` using the changelog notes.

Do not tag `v0.28.1` while its shipped changes remain only under `Unreleased`, while Cargo/README versions still report `0.28.0`, or from a dirty working tree.

## Release `v0.28.0`

`v0.28.0` is a minor release because it includes user-visible subagent profile model/reasoning overrides plus Mission Control focus-label, Git-detail, and slash-autocomplete improvements.

Before tagging `v0.28.0`:

1. Confirm `Cargo.toml` has `version = "0.28.0"` and README badges or version references match.
2. Move the current `CHANGELOG.md` `Unreleased` entries into a `## [0.28.0] - YYYY-MM-DD` section.
3. Confirm the `v0.28.0` changelog calls out:
   - Optional `model` and `reasoning` frontmatter for subagent identity profiles.
   - Mission Control focus-label refresh using `Alt-1` and `Alt-2` for the right-column panes.
   - Mission Control Git tab untracked-file detail rendering.
   - Mission Control slash-command autocomplete registry alignment for `/prune-sessions`.
5. Run the release verification commands from the checklist below, using `cargo test --quiet` for full test verification.
6. Commit the release metadata.
7. Create and push the immutable annotated tag `v0.28.0`.
8. Publish a GitHub Release for `v0.28.0` using the changelog notes.

Do not tag `v0.28.0` while its shipped changes remain only under `Unreleased`, while Cargo/README versions still report `0.27.0`, or from a dirty working tree.

## Release `v0.27.0`

`v0.27.0` is a minor release because it includes user-visible Mission Control animation, label polish, performance, update, rendering, Git refresh, subagent reasoning, and transcript wrapping improvements.

Before tagging `v0.27.0`:

1. Confirm `Cargo.toml` has `version = "0.27.0"` and README badges or version references match.
2. Move the current `CHANGELOG.md` `Unreleased` entries into a `## [0.27.0] - YYYY-MM-DD` section.
3. Confirm the `v0.27.0` changelog calls out:
   - Mission Control active transcript-card border animation.
   - Issue #47 CPU churn reduction across Mission Control and related hot paths.
   - Mission Control label polish for separators, emoji transcript card roles, and compact context status.
   - Markdown table row rendering fix.
   - Mission Control copy, Git refresh, subagent reasoning, and emoji wrapping fixes.
5. Run the release verification commands from the checklist below, using `cargo test --quiet` for full test verification.
6. Commit the release metadata.
7. Create and push the immutable annotated tag `v0.27.0`.
8. Publish a GitHub Release for `v0.27.0` using the changelog notes.

Do not tag `v0.27.0` while its shipped changes remain only under `Unreleased`, while Cargo/README versions still report `0.26.0`, or from a dirty working tree.

## Release `v0.26.0`

`v0.26.0` is a minor release because it includes user-visible Mission Control transcript, chrome, footer, and `/help` command improvements.

Before tagging `v0.26.0`:

1. Confirm `Cargo.toml` has `version = "0.26.0"` and README badges or version references match.
2. Move the current `CHANGELOG.md` `Unreleased` entries into a `## [0.26.0] - YYYY-MM-DD` section.
3. Confirm the `v0.26.0` changelog calls out:
   - Mission Control transcript card timeline and wrapper-free tool output.
   - Borderless transcript title strip with session name.
   - Running/cancel status moved into the prompt lower-left border.
   - Footer cwd/branch plus version/update text.
   - `/help` slash command opening the Mission Control help overlay.
5. Run the release verification commands from the checklist below, using `cargo test --quiet` for full test verification.
6. Commit the release metadata.
7. Create and push the immutable annotated tag `v0.26.0`.
8. Publish a GitHub Release for `v0.26.0` using the changelog notes.

Do not tag `v0.26.0` while its shipped changes remain only under `Unreleased`, while Cargo/README versions still report `0.25.0`, or from a dirty working tree.

## Release `v0.25.0`

`v0.25.0` is a minor release because it includes user-visible Mission Control Git-tab navigation and changed-file diff inspection.

Before tagging `v0.25.0`:

1. Confirm `Cargo.toml` has `version = "0.25.0"` and README badges or version references match.
2. Move the current `CHANGELOG.md` `Unreleased` entries into a `## [0.25.0] - YYYY-MM-DD` section.
3. Confirm the `v0.25.0` changelog calls out:
   - Mission Control right-column Activity/Git tabs.
   - Display-only changed-file counts and Git file list.
   - Selected diff view plus tab/click switching.
   - Bounded redacted Git collection outside render code.
5. Run the release verification commands from the checklist below.
6. Commit the release metadata.
7. Create and push the immutable annotated tag `v0.25.0`.
8. Publish a GitHub Release for `v0.25.0` using the changelog notes.

Do not tag `v0.25.0` while its shipped changes remain only under `Unreleased`, while Cargo/README versions still report `0.24.0`, or from a dirty working tree.

## Release `v0.24.0`

`v0.24.0` is a minor release because it includes user-visible configuration, tool, provider reasoning, profiling, and Mission Control UX capabilities.

Before tagging `v0.24.0`:

1. Confirm `Cargo.toml` has `version = "0.24.0"` and README badges or version references match.
2. Move the current `CHANGELOG.md` `Unreleased` entries into a `## [0.24.0] - YYYY-MM-DD` section.
3. Confirm the `v0.24.0` changelog calls out:
   - Codex reasoning summaries shown live in CLI and Mission Control, replayed from sessions, and surfaced with optional reasoning-token usage.
   - `edit.allow_multiple_matches` opt-in for repeated exact replacements while preserving default ambiguity safety.
   - Credential-free CPU hotspot profiling workflow with synthetic fixtures and comparison guidance.
   - `tools.bash.shell_expansion` setting for normal shell expansion with strict preflight opt-out.
   - Mission Control visual intake smoothing for streamed assistant text and queued activity rows.
   - Skill prompt injection fix for frontmatter descriptions in `{{SKILLS_LIST}}`.
5. Run the release verification commands from the checklist below.
6. Commit the release metadata.
7. Create and push the immutable annotated tag `v0.24.0`.
8. Publish a GitHub Release for `v0.24.0` using the changelog notes.

Do not tag `v0.24.0` while its shipped changes remain only under `Unreleased`, while Cargo/README versions still report `0.23.0`, or from a dirty working tree.

## Release `v0.23.0`

`v0.23.0` is a minor release because it includes user-visible prompt context injection, prompt-template runtime fact variables, Mission Control chrome polish, skill discovery repair, and subagent activity-detail improvements.

Before tagging `v0.23.0`:

1. Confirm `Cargo.toml` has `version = "0.23.0"` and README badges or version references match.
2. Move the current `CHANGELOG.md` `Unreleased` entries into a `## [0.23.0] - YYYY-MM-DD` section.
3. Confirm the `v0.23.0` changelog calls out:
   - Prompt-template runtime fact variables: `{{has_ripgrep}}`, `{{operating_system}}`, and `{{terminal_environment}}`.
   - Hash context injection tags: `#tree` and `#git-status` with guarded bounded context and Mission Control autocomplete.
   - Mission Control visible hotkey label/header polish.
   - Subagent parent activity details showing full child prompt/context with redaction.
   - Grouped one-level skill discovery across direct skill roots.
5. Run the release verification commands from the checklist below.
6. Commit the release metadata.
7. Create and push the immutable annotated tag `v0.23.0`.
8. Publish a GitHub Release for `v0.23.0` using the changelog notes.

Do not tag `v0.23.0` while its shipped changes remain only under `Unreleased`, while Cargo/README versions still report `0.22.0`, or from a dirty working tree.

## Release `v0.22.0`

`v0.22.0` is a minor release because it includes user-visible Mission Control session-switching improvements, a CLI `--version` release-verification flag, plus a focused `parallel_subagents` validation fix.

Before tagging `v0.22.0`:

1. Confirm `Cargo.toml` has `version = "0.22.0"` and README badges or version references match.
2. Move the current `CHANGELOG.md` `Unreleased` entries into a `## [0.22.0] - YYYY-MM-DD` section.
3. Confirm the `v0.22.0` changelog calls out:
   - Mission Control `/sessions` two-column switcher with selected-session preview, modal-local list/preview focus, keyboard preview scrolling, mouse preview scrolling, and documentation updates.
   - CLI `magi-code --version` output for local release verification and installed-version checks.
   - `parallel_subagents` runtime validation allowing omitted `identity` while still rejecting explicit invalid identities before child execution.
5. Run the release verification commands from the checklist below.
6. Commit the release metadata.
7. Create and push the immutable annotated tag `v0.22.0`.
8. Publish a GitHub Release for `v0.22.0` using the changelog notes.

Do not tag `v0.22.0` while its shipped changes remain only under `Unreleased`, while Cargo/README versions still report `0.21.0`, or from a dirty working tree.

## First release: `v0.1.0`

Before tagging `v0.1.0`:

1. Confirm `Cargo.toml` has `version = "0.1.0"`.
2. Move the relevant `CHANGELOG.md` entries from `Unreleased` into a `## [0.1.0] - YYYY-MM-DD` section.
3. Run the release verification commands from the checklist below.
4. Commit the release metadata.
5. Create and push the immutable annotated tag `v0.1.0`.
6. Publish a GitHub Release for `v0.1.0` using the changelog notes.

## Standard release checklist

Replace `vX.Y.Z` with the chosen version.

```sh
# 1. choose version
# patch: fixes/docs; minor: user-visible features; major: breaking changes

# 2. update release metadata
$EDITOR Cargo.toml CHANGELOG.md README.md docs/release.md

# 3. verify locally
cargo fmt --check
cargo check
cargo test --quiet
cargo clippy -- -D warnings

# 4. commit release metadata from a clean, reviewed tree
git status --short
git add Cargo.toml Cargo.lock CHANGELOG.md README.md docs/release.md
git commit -m "release: vX.Y.Z"

# 5. create an immutable annotated release tag
git tag -a vX.Y.Z -m "magi-code vX.Y.Z"

# 6. push main before the tag
git push origin main
git push origin vX.Y.Z

# 7. publish a GitHub Release from the tag with changelog notes
```

Do not tag from a dirty working tree. Do not create a release tag while `CHANGELOG.md` still leaves that release's shipped changes only under `Unreleased`.
