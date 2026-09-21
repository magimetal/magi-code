# Herdr Lifecycle, Session, and Panel Refresh Plan

## Objective

Implement local HERDR items 1–5: make reporting app-lifetime, connect lifecycle and session/title changes, expose safe tool/bash progress, and maintain owned panel metadata. Track future native restore separately in [#366](https://github.com/magimetal/magi-code/issues/366); this work must not claim or enable restore.

## References

- [HERDR: integrate your own agent](https://herdr.dev/docs/integrations/#integrate-your-own-agent)
- [HERDR socket API: agent state reporting](https://herdr.dev/docs/socket-api/#agent-state-reporting)
- [Prime reference](https://github.com/magimetal/prime)
- [Native restore tracking issue #366](https://github.com/magimetal/magi-code/issues/366)

## Evidence and scope

- `src/agent/runner.rs` currently creates a reporter per provider run.
- `src/herdr.rs` currently reports only `Idle`/`Working` plus `custom_status`; it has no release, session, metadata, or bash support.
- The current HERDR semantic methods and metadata schema, together with the Prime reference, define the protocol surface to preserve and extend; use exact documented method names and request shapes rather than inventing a second protocol.
- This is a historical plan only. During implementation update shipped `docs/features/configuration.md` and `CHANGELOG.md`.
- Do not add a PRD, ADR, or RFC: this refreshes an optional integration without architecture, public API, or configuration changes.

## Decisions and invariants

- Own one non-clone app-lifetime reporter in `src/cli/mod.rs`; expose a cloneable shared handle to print, `ShellState`, TUI, and `ProviderRunOptions`.
- Start with an explicit idle/ready report. Release only on true application exit, never on provider completion or session replacement.
- Keep synchronous direct Unix IPC. Serialize writes with `Arc<Mutex<...>>`; use a post-release closed/fence check so stale clones cannot write after release.
- Use a process-wide timestamp-seeded monotonic sequence: `max(previous + 1, epoch_ms * 1000)`, including across reporter construction.
- Add no disk persistence, dependencies, async runtime, or public API.
- Use stable source `custom:magi-code`. Send a session ID only through `report_agent_session`; use `agent_session_id`, never a session path.
- Keep semantic state in `report_agent` only. Do not encode lifecycle semantics in `custom_status`.
- Report metadata from the stable source with `display_agent`, `title`, `state_labels`, and the `summary` token. Clear only metadata owned by this source before release.
- Exclude subagents. Do not infer state from assistant prose.
- A local report does not enable native restore until #366 is implemented.

## Lifecycle mapping

| Event | `report_agent` state | Status/message payload |
|---|---|---|
| Startup | `idle` | `ready` |
| Provider thinking | `working` | `thinking` |
| Tool running | `working` | `running` plus a safe tool name |
| Bash running | `working` | `running bash` |
| Successful turn/tool cycle | `idle` | `done` |
| Cancellation | `idle` | `cancelled` |
| Non-cancel terminal failure | `blocked` | `needs attention` plus a bounded, redacted generic message |
| True application exit | clear owned metadata, then release | final release is last |

Assistant prose is never classified as a lifecycle event. Tool names must be safe names; do not report arguments, results, prompts, paths, or raw errors.

## Session and title transitions

Report the session at startup for a new session and for `--resume`, `--continue`, or another newly selected session. Repeat through `report_agent_session` on `/new`, TUI session selection, and any equivalent switch. Keep the reporter alive while switching; do not release on replacement. Clear the title when a new session is untitled, then publish a generated title through the title notifier when one becomes available. Metadata/session identity must use `agent_session_id`, not a filesystem path.

## Metadata rules

- Follow the existing HERDR `PaneReportAgent` metadata schema; it has no `custom_status` field.
- Implement the `report_metadata` token patch with `summary`, `display_agent`, `state_labels`, and `title`.
- Enforce protocol maximum 80 and tighter local bounds for each user-visible value; reject or bound unsafe/oversized content before sending.
- A null token clears that token. Guard updates with `applies_to_source`; only the stable `custom:magi-code` source may replace or clear its owned metadata.
- Keep semantic state in waits/rollups through `report_agent`; metadata is presentation only.
- On exit, clear owned metadata first and release second.

## Implementation phases and likely files

### 1. Reporter protocol and lifetime core

**Files:** `src/herdr.rs`.

- Replace provider-run ownership with an app-lifetime owner plus cloneable handle while keeping the existing direct Unix IPC and best-effort behavior.
- Add the exact HERDR methods and documented shapes for `report_agent`, `report_agent_session`, `report_metadata`, and `release_agent`; preserve semantic state names and omit `custom_status`.
- Implement process-wide sequence allocation, serialized synchronous writes, closed/fence checks, source guards, token clearing, bounds, and redacted generic failure handling.
- Make connection/report/release failures non-fatal to the CLI and ensure release is ordered after metadata clearing.

### 2. Application wiring and session/title events

**Files:** `src/cli/mod.rs`, `src/cli/print.rs`, `src/cli/interactive.rs`, `src/shell/mod.rs`, `src/tui/mod.rs`, `src/tui/controller/app/mod.rs`, `src/tui/controller/app/submit.rs`.

- Construct one reporter at application startup, emit idle/ready, and pass handles through print mode, interactive mode, `ShellState`, and TUI/provider options.
- Wire startup, `--resume`, `--continue`, new-session creation, `/new`, TUI selection, untitled-title clearing, and generated-title notification to session/metadata reporting.
- Keep the same owner across session changes and release only from the true application-exit path.

### 3. Agent and tool lifecycle reporting

**Files:** `src/agent/runner.rs`, `src/agent/mod.rs`, `src/agent/tool_lifecycle.rs`.

- Remove per-provider reporter construction and use the shared app handle through `ProviderRunOptions`.
- Report thinking, safe tool activity, bash activity, success, cancellation, and actionable non-cancel terminal failure according to the mapping above.
- Keep subagent runs out of this integration and avoid any provider/session/output leakage.

### 4. Tests and shipped documentation

**Files:** existing HERDR/agent/session/TUI test locations under `src/` and `tests/`, `docs/features/configuration.md`, `CHANGELOG.md`.

- Add focused protocol tests for exact method names and request shapes, absence of `custom_status`, sequence/order, metadata clearing, final release, stale/post-release blocking, and sequence monotonicity across reporter construction.
- Cover startup idle/session, success, tool, bash, error, cancellation, and excluded subagent paths.
- Cover startup, resume/continue/new, `/new`, TUI session switches, title updates, untitled title clearing, and no provider/session/output leak.
- Update only shipped feature documentation and the changelog; state that native restore remains tracked by #366.

## Test and verification plan

Tests must assert exact HERDR protocol methods/shapes, no `custom_status`, ordered writes with final release, stale/post-release fencing, and process-wide time-sequence behavior across reporter instances. They must cover startup idle/session, success/tool/bash/error/cancel/subagent, session switches/title/clear, and absence of provider, session, or output leaks. Use deterministic fake IPC; do not mutate environment variables in tests.

Run:

```text
cargo fmt --check
cargo check
cargo test --quiet herdr
cargo test --quiet
cargo clippy -- -D warnings
```

## Guardrails

Reporting is best effort: it must not cause startup or agent-run failure. Never send secrets, prompts, arguments, results, cwd, model/provider identifiers, or raw error text. Do not mutate process environment in tests, persist process state in sessions, launch Herdr, claim native restore, or release when replacing a session. Preserve bounded IPC behavior and tolerate older Herdr versions ignoring unsupported new methods.

## Risks and mitigations

- **Synchronous connect latency:** keep reporting best effort, serialized, and on the existing direct IPC path; never make a report failure fail the run.
- **Wall-clock rollback:** seed sequence values from epoch milliseconds but allocate process-wide with `max(previous + 1, epoch_ms * 1000)`.
- **Failure taxonomy drift:** use explicit lifecycle call sites and a bounded redacted generic terminal-failure message; never infer from prose or raw provider errors.
- **Metadata takeover or stale writers:** use stable source ownership, `applies_to_source`, token-scoped clearing, `Arc<Mutex>` serialization, and a post-release fence.
- **Older Herdr versions:** tolerate ignored/unsupported methods and retain normal magi behavior; native restore remains out of scope until #366.

## Implementation Notes

- No deviations recorded.

## Final Acceptance Criteria

- One app-lifetime reporter owns HERDR output; clones cannot write after release.
- Exact agent, session, metadata, and release protocol messages are emitted in order, with no `custom_status`.
- Lifecycle, bash/tool, session, title, cancellation, and failure mappings match this plan; subagents and prose are excluded.
- Metadata is bounded, source-guarded, token-clearable, and cleared before the final release.
- No secrets or runtime/session leakage is introduced, and reporting remains best effort.
- Focused and full verification commands pass.
- Documentation reflects the optional integration and explicitly leaves native restore to #366.

**Ready for implementation: YES**
