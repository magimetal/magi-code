# Implementation Plan: PRD-0034 Mission Control Version Display and Update Notification

## Objective

Implement PRD-0034 for Mission Control only: render the running Cargo package version in the TUI header, perform one unauthenticated non-blocking startup check for newer stable GitHub releases, and notify users non-disruptively with the immutable stable-tag install command when an update exists.

## Observed Context

- PRD: `docs/prd/0034-mission-control-version-display-update-notification.md`
- Release/update command source: `docs/release.md`
- TUI entry/event loop: `src/tui/mod.rs`
- TUI events/backpressure: `src/tui/events.rs`
- TUI display state: `src/tui/state.rs`
- Header rendering: `src/tui/render_header.rs`
- Toast support: `src/tui/toast.rs`
- Existing blocking HTTP pattern: `src/model_catalog.rs` uses `reqwest::blocking::Client::builder().connect_timeout(...).timeout(...)` and `magi-code/{CARGO_PKG_VERSION}` user-agent.
- Crate version source: `Cargo.toml` package version; existing code uses `env!("CARGO_PKG_VERSION")` for runtime user-agent strings.
- Ratatui version: `ratatui = "0.30"`; crossterm version: `crossterm = "0.29"`.
- Runtime convention: blocking/synchronous Rust; do not introduce Tokio or async runtime infrastructure for this feature.

## Conservative Product Defaults

- No ADR required if implementation remains a narrow TUI-only background thread plus pure release-version helper. Create an ADR only if scope expands into persistent update policy, settings toggles, reusable update subsystem, or provider/shared transport architecture.
- Use GitHub Releases API as primary source because PRD requires ignoring prereleases explicitly; optionally fall back to Git refs/tags only if releases are unavailable and the helper still ignores non-SemVer/pre-release/main. If fallback increases complexity materially, defer fallback and document Releases-only v1 as a PRD clarification.
- Do not show failure toasts by default; record a terse sanitized status only if the implementation already has an appropriate low-noise path. Update-available notifications have priority.
- Use a short bounded request timeout in the worker path, e.g. 2s connect and 5s total request timeout. Initial TUI rendering, prompt entry, slash commands, login/model/session commands, provider runs, cancellation, and shutdown must not wait for the network.
- Keep the startup update-check worker path separate from the existing provider-run worker state. It must not reuse or couple to `MissionControlApp.worker`, `WorkerState`, `active_run`, provider cancellation, or run-finished handling.

## Task 1: Add a pure release-version/update-check helper with deterministic seams

### What

Create a focused internal module, suggested path `src/update_check.rs`, that owns release metadata parsing, stable tag filtering, SemVer-compatible comparison, GitHub request construction, failure sanitization, and user-facing update result data.

Suggested internal API shape:

- `pub(crate) const CURRENT_VERSION: &str = env!("CARGO_PKG_VERSION");`
- `pub(crate) const REPOSITORY: &str = "magimetal/magi-code";`
- `pub(crate) fn install_command_for_tag(tag: &str) -> String` returning `cargo install --git https://github.com/magimetal/magi-code.git --tag vX.Y.Z --locked --force`.
- A small internal SemVer parser accepting stable `vMAJOR.MINOR.PATCH` / `MAJOR.MINOR.PATCH` only, rejecting prerelease/build metadata, non-numeric components, `main`, branch names, and non-SemVer tags.
- Pure decision helpers such as `stable_version_from_tag`, `select_newest_stable_release`, and `decide_update(current_version, release_metadata)` that require no network, no time, and no global state.
- `UpdateDecision` / `UpdateCheckResult` variants for `Available { tag, version, command }`, `UpToDate`, and sanitized non-fatal failure.
- A blocking GitHub fetch/check function using `reqwest::blocking`, no credentials, and explicit timeouts.

If `src/update_check.rs` is declared from the crate root, add the corresponding internal module declaration in `src/lib.rs` and keep it non-public unless an external import proves a public export is required.

### References

- `Cargo.toml`
- `src/lib.rs`
- `src/model_catalog.rs` for blocking reqwest timeout/user-agent pattern
- `docs/prd/0034-mission-control-version-display-update-notification.md`
- `docs/release.md`

### Acceptance Criteria

- Current version is sourced from `env!("CARGO_PKG_VERSION")` and matches the built binary metadata.
- Pure helper tests cover comparison/filtering without network, live GitHub, credentials, clocks, or sleeps.
- Stable version comparison correctly identifies newer/equal/older cases.
- Prereleases, build metadata, `main`, non-SemVer tags, and malformed versions are ignored/rejected.
- GitHub requests use public unauthenticated metadata only and never provider auth, `MC_API_KEY`, OAuth records, or custom-provider env vars.
- Failures are returned as sanitized non-fatal values; no panic path for network, status, JSON, malformed response, timeout, or rate limit.

### Guardrails

- Do not add async/Tokio.
- Do not add external SemVer dependency unless local parser becomes clearly unsafe or unmaintainable; current need is stable `MAJOR.MINOR.PATCH` comparison only.
- Do not reuse provider transports or auth headers.
- Do not persist results or include them in prompt/session/provider data.
- Do not document or recommend `main` for stable update notifications.
- Do not make automated tests depend on live GitHub or network availability.

### Verification

- Add module unit tests for:
  - parsing `v0.9.1` and `0.9.1` as stable;
  - rejecting `v0.9.1-rc.1`, `0.9.1+build`, `main`, `nightly`, and malformed tags;
  - newer/equal/older decision cases;
  - choosing the highest stable release from mixed data;
  - sanitized error conversion does not include URL query strings, headers, tokens, or raw response bodies.
- Run targeted tests first: `cargo test update_check`.

## Task 2: Add an isolated startup update-check worker path

### What

Extend the TUI event flow to start one update-check worker thread during `MissionControlApp::run` after state/channel initialization and before or alongside the first main-loop iterations, sending a display-only event back to the existing bounded TUI channel.

Required design seam:

- Add a helper such as `spawn_startup_update_check(sender, check_fn)` where `check_fn: FnOnce() -> UpdateCheckResult + Send + 'static` (or an equivalent trait/function-pointer shape). Production passes the blocking GitHub check; tests pass a deterministic closure.
- The helper owns spawning the separate short-lived thread and sends exactly one UI event for `Available` (and optionally one low-priority sanitized failure event if implemented).
- Tests must be able to exercise the spawn/send path with the injected closure and no live network.

This startup worker must be independent from the provider-run worker machinery:

- Do not store it in, drive it through, or synchronize it with `MissionControlApp.worker`.
- Do not add variants to `WorkerState` for update checks.
- Do not set, clear, cancel, or inspect `active_run` for update checks.
- Do not route update checks through prompt submission, slash command execution, login/model/session command handling, provider cancellation, or provider shutdown logic.

Suggested additions:

- Add `TuiEvent::UpdateCheck(UpdateCheckUiResult)` or separate `UpdateAvailable { message }` / `UpdateCheckFailed { diagnostic }` variants in `src/tui/mod.rs` / `src/tui/events.rs`.
- Send update-available events as critical/best-effort according to existing channel semantics; if failure events are sent, keep them best-effort and non-noisy.
- Process the event in `drain_tui_events` by updating display-only state/toast/status. Do not touch `ShellState`, `Session`, provider config, prompt construction, or session recording.
- Make dropped/closed channel benign on shutdown.

### References

- `src/tui/mod.rs`
- `src/tui/events.rs`
- `src/tui/state.rs`
- `src/tui/toast.rs`
- `src/update_check.rs` from Task 1

### Acceptance Criteria

- Mission Control initiates at most one update check per TUI process startup.
- Initial TUI render is not blocked by network I/O.
- Prompt submission, slash commands, login/logout/model/session flows, provider cancellation, and shutdown remain responsive and do not wait on the update-check worker.
- Update check result reaches the UI through the TUI event path; no worker mutates TUI state directly.
- Tests can inject a fake `check_fn` into `spawn_startup_update_check` and verify send behavior without network.
- Network failures, malformed responses, rate limits, and timeouts do not fail startup, prompt entry, provider runs, tool execution, or shutdown.

### Guardrails

- Do not increase TUI channel capacity for this feature.
- Do not join the update-check worker on normal prompt cancellation paths; it must be safe to abandon after bounded timeout.
- Do not couple the worker to `MissionControlApp.worker`, `WorkerState`, or `active_run`.
- Do not serialize update-check state into JSONL or provider payloads.
- Do not let failure diagnostics steal focus or open modals.

### Verification

- Add a unit test for `spawn_startup_update_check(sender, fake_check_fn)` proving it sends the expected update event without live network.
- Add a unit test for `drain_tui_events` or the reducer path proving an update-available event sets the intended display state/toast/status without touching transcript/session events.
- Add a unit test or code assertion proving the startup path starts at most once per `MissionControlApp::run` setup.
- Run targeted tests: `cargo test update_check` and `cargo test tui::` or narrower module tests if names permit.

## Task 3: Render the header version string without degrading focus affordance

### What

Update `src/tui/render_header.rs` so the header text becomes `MAGI-CODE vX.Y.Z · TAB focus: prompt|activity`, using the same Cargo package version source as the update helper.

Implementation notes:

- Prefer using `crate::update_check::CURRENT_VERSION` or a tiny `crate::version::CURRENT_VERSION` if the update helper name would make render code semantically odd.
- Keep rendering deterministic and free of I/O/network work.
- Preserve existing focus state logic and styles.
- If narrow widths truncate naturally, ensure normal widths keep `MAGI-CODE v0.9.0 · TAB focus: prompt` legible and the focus text is not removed by explicit logic.

### References

- `src/tui/render_header.rs`
- `src/tui/render.rs`
- `src/tui/theme.rs`
- `src/tui/layout.rs`
- `src/update_check.rs` or shared version module from Task 1

### Acceptance Criteria

- Header includes `MAGI-CODE v{env!("CARGO_PKG_VERSION")}` before the focus indicator.
- Prompt and activity focus states still display the correct focus value.
- Header tests build expected text dynamically with `format!("MAGI-CODE v{}", env!("CARGO_PKG_VERSION"))`; tests must not hardcode `0.9.0` or any other package version.
- No render-time I/O, network, subprocess, or blocking locks during render.

### Guardrails

- Do not change layout geometry unless rendering tests prove the existing header cannot fit at normal widths.
- Do not hide focus text to make room for version at ordinary terminal widths.
- Do not introduce ANSI escape strings into Ratatui widgets.

### Verification

- Add a Ratatui `TestBackend` or buffer-level unit test for header rendering at a fixed normal width that asserts the dynamic `format!("MAGI-CODE v{}", env!("CARGO_PKG_VERSION"))` text appears and that `TAB focus: prompt` and `TAB focus: activity` remain visible for both focus states.
- Run targeted test: `cargo test render_header` or exact test names.

## Task 4: Show update-available notification copy through existing non-disruptive UI

### What

Use existing toast/status display patterns to show an actionable update notification when the helper reports a newer stable release. The message should be terse and include the exact stable command:

`Update available: vX.Y.Z. Run: cargo install --git https://github.com/magimetal/magi-code.git --tag vX.Y.Z --locked --force`

If the existing toast duration is too short for a long command, add display-only update notice state in `MissionControlState` and render it in a status/detail area where users can read/copy it without stealing focus. Keep the first implementation simple: toast plus status is acceptable only if tests/manual smoke confirm it is readable enough.

### References

- `src/tui/state.rs`
- `src/tui/toast.rs`
- `src/tui/render.rs`
- `src/tui/render_header.rs` / `draw_status`

### Acceptance Criteria

- Newer stable release shows a non-modal, non-focus-stealing notification.
- Notification includes the newer tag/version and exact HTTPS `cargo install --git ... --tag vX.Y.Z --locked --force` command from `docs/release.md`.
- Equal/newer running version shows no update-available notification.
- Failure does not show a noisy repeated toast; silent failure is acceptable.
- The notification path does not block prompt submission, slash commands, login/model/session commands, provider runs, cancellation, or shutdown.

### Guardrails

- Do not add auto-install/download behavior.
- Do not open a modal by default.
- Do not display raw network errors or response bodies.
- Do not rely on color alone; include `Update available` text.

### Verification

- Add reducer/state tests for available/up-to-date/failure event handling.
- Add render or state tests ensuring long update command is preserved in state/status and sanitized.
- Manual smoke after implementation: `cargo run --bin magi-code -- --tui` with a mocked/injected helper path if available; otherwise document manual GitHub-live smoke as credential-free and optional.

## Task 5: Keep persistence/provider/session boundaries clean

### What

Audit the implementation touchpoints to ensure update-check data remains display-only and local to the TUI process.

### References

- `src/tui/mod.rs`
- `src/tui/state.rs`
- `src/sessions/`
- `src/agent.rs`
- `src/agent_runner.rs`
- `src/providers/`

### Acceptance Criteria

- No update-check result is passed into `run_provider_once_streaming`, `ProviderRunOptions`, `AgentSession`, session event payloads, or prompt/instruction construction.
- No update-check state is read from or written to `~/.mc/settings.json`, `auth.json`, cache, or JSONL sessions.
- Update-check code has no access to provider credentials or model catalog auth.
- Update-check worker remains independent from `MissionControlApp.worker`, `WorkerState`, and `active_run`.

### Guardrails

- Do not add a settings toggle in v1 unless product review explicitly accepts the new config contract and docs/tests are updated.
- Do not share provider client/header builders.
- Do not log secrets or unsanitized errors.

### Verification

- Search checks after implementation:
  - `rg "UpdateCheck|update_check|Update available" src/sessions src/agent.rs src/agent_runner.rs src/providers`
  - `rg "update_check|UpdateCheck" src/tui/mod.rs src/tui/events.rs src/tui/state.rs src/lib.rs`
  - confirm only expected TUI/internal-module references exist.
- Run `cargo test update_check tui` or exact targeted tests.

## Task 6: Document user-visible behavior

### What

Update user-facing docs after code behavior exists.

### References

- `README.md`
- `docs/release.md`

### Acceptance Criteria

- README Mission Control section mentions the header version display.
- README and/or release docs state that Mission Control performs one best-effort unauthenticated public GitHub stable-release check on startup.
- Docs state failures are non-fatal, may be silent or terse, and do not use provider credentials/API keys.
- Docs state stable updates use immutable tags and show the exact command form with `--tag vX.Y.Z --locked --force`.
- Docs do not describe an in-repo `mc` binary or recommend `main` as normal stable update target.

### Guardrails

- Do not overpromise live update availability outside Mission Control.
- Do not document settings toggles or package-manager integration unless implemented and tested.
- Do not include secrets, tokens, or credential examples.

### Verification

- Read changed docs for consistency with `docs/release.md` and PRD-0034.
- Run `rg "main|mc|update check|Update available" README.md docs/release.md` and verify wording follows project guidance.

## Task 7: Final verification sequence

### What

Run the smallest useful checks first, then broader checks if targeted checks pass.

### References

- `Cargo.toml`
- `src/lib.rs`
- `src/update_check.rs`
- `src/tui/`
- `README.md`
- `docs/release.md`

### Acceptance Criteria

- All PRD-0034 automated acceptance tests pass without network or credentials.
- Formatting, type checking, tests, and lint checks pass.
- TUI behavior is manually smoke-tested where practical without relying on provider credentials.

### Guardrails

- Do not require live GitHub/network in automated tests.
- Do not use real credentials in tests, fixtures, logs, or snapshots.
- Do not run release commands or mutate tags.

### Verification

Recommended command order:

```sh
cargo fmt --check
cargo check
cargo test update_check
cargo test render_header
cargo test tui::
cargo test
cargo clippy -- -D warnings
```

If exact module-name filters differ after implementation, substitute the narrowest matching test names and then run `cargo test`.

## Risks and Mitigations

- **GitHub API shape/rate limits:** Keep response parsing narrow, tolerate missing fields, treat non-success status as sanitized non-fatal failure, and avoid automated network tests.
- **Toast too short for install command:** Preserve full command in status or a display-only notice if toast readability is poor.
- **SemVer edge cases:** Scope parser to stable `MAJOR.MINOR.PATCH` only; reject prerelease/build metadata and non-SemVer rather than guessing.
- **Startup blocking:** Spawn the update check in an isolated startup helper; never perform HTTP in render, input handling, prompt submission, slash commands, login/model/session flows, cancellation, or provider worker paths.
- **Credential leakage:** Build a fresh unauthenticated reqwest client and never read provider config/auth/env API key variables.
- **Session/provider contamination:** Keep event/state variants under `src/tui` and helper results plain display data; verify with search.

## Self-Review Checklist

- Plan writes only this file under `docs/plans/`.
- Every task includes what, references, acceptance criteria, guardrails, and verification.
- Plan stays in PLAN_CREATION scope and does not implement code.
- Required review findings are incorporated: isolated worker path, deterministic injection seam, `src/lib.rs` reference for module declaration, dynamic header version tests, `cargo check`, and no ADR unless scope expands.
- Verification commands are credential-free and network-free by default.
