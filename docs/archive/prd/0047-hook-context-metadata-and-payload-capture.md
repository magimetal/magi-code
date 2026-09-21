# PRD-0047: Hook Context Metadata and Payload Capture

- **Status:** Completed
- **Date:** 2026-05-26
- **Author:** Magi Metal
- **Related:** [Issue #19](https://github.com/magimetal/magi-code/issues/19); [PRD-0032](0032-configurable-tool-call-bash-hooks.md); [PRD-0043](0043-tui-hook-visibility.md); [PRD-0044](0044-session-logged-hook-activity.md); [PRD-0045](0045-subagent-hook-inheritance.md); [ADR-0021](../adr/0021-configurable-tool-call-bash-hooks.md); [ADR-0026](../adr/0026-session-persisted-hook-activity.md); [ADR-0027](../adr/0027-inherited-hooks-for-subagent-runs.md); [ADR-0028](../adr/0028-versioned-hook-context-envelope-and-payload-capture.md)
- **Supersedes:** N/A

## Problem Statement

Hook users want local hook records that can be correlated with OpenCode/git-ai style tracking systems. Current hook stdin payloads expose tool lifecycle basics such as phase, hook label, tool name/call id, cwd, payload mode, request, and result, but they do not provide a stable metadata envelope for session, provider/model, agent, invocation, turn/message, and affected-path correlation.

Full payload mode is also limited by the current 1 MiB stdin JSON cap. Large tool requests or results can make hook execution fail before a hook process starts, which is unsafe for audit and capture workflows that intentionally opt into trusted full payloads. Users need predictable metadata and safe large-payload behavior without weakening redaction defaults or provider isolation.

## User Stories

- As a hook user, I want hook payloads to include a schema version so that local scripts can handle payload evolution safely.
- As a hook user, I want session and session-path metadata so that hook records can be joined with local session JSONL history.
- As a hook user, I want provider, model, agent, invocation, turn, and message identifiers so that local audit tooling can correlate hook activity with the active agent run.
- As a hook user, I want affected path metadata so that local policy and audit tools can understand which files a tool call may read or mutate without parsing every tool-specific request.
- As a trusted full-payload user, I want large request/result capture to degrade safely instead of failing the hook because the stdin JSON exceeded 1 MiB.
- As a privacy-conscious user, I want metadata and large-payload capture to preserve redacted-by-default behavior and avoid leaking secrets to providers or session replay.

## Scope

### In Scope

- Add a stable hook payload metadata envelope with at least `schema_version`, `session_id`, `session_path`, `provider_id`, `model_id`, `agent_id`, `invocation_mode`, `turn_id`, `message_id`, and `affected_paths` when each value is available.
- Preserve existing hook payload fields: `phase`, `hook`, `tool`, `cwd`, `payload_mode`, `request`, and `result`.
- Define availability and null/omission behavior for metadata that is unavailable in classic shell, `--print`, Mission Control, subagent, or no-session runs.
- Populate `affected_paths` from bounded, tool-specific request/result metadata for built-in tools where paths are known.
- Preserve redacted mode as default and ensure metadata does not include raw command bodies, file contents, tool output, environment values, credentials, auth codes, bearer headers, account ids, or other secret material.
- Provide safe behavior for full payloads larger than the current stdin JSON cap, such as bounded spill-to-file capture in local-only storage or explicit structured truncation metadata that does not spawn hooks with incomplete JSON.
- Document large-payload behavior, storage location/lifetime if spill files are used, size limits, cleanup expectations, and hook script consumption pattern.
- Keep hook diagnostics, lifecycle records, and any capture references local-only and excluded from provider replay/context/cache material.
- Add focused tests for metadata presence/absence, redaction safety, affected-path extraction, full-payload large capture behavior, stdin cap regression, and subagent/provider isolation.
- Update hook feature documentation with the new metadata envelope and large full-payload behavior.

### Out of Scope

- Changing hook matching, failure policies, timeout/output bounds, command preflight, include/exclude filters, or shell runner behavior except where needed to deliver safe large-payload input.
- Sending hook metadata, hook capture files, hook lifecycle records, or hook diagnostics to providers.
- Persisting raw full payloads in session JSONL by default.
- Adding remote webhook delivery, cloud upload, plugin APIs, hook marketplaces, or long-running hook daemons.
- Adding a GUI or slash-command hook configuration editor.
- Guaranteeing complete affected-path inference for arbitrary shell commands; v1 may report no affected paths for tools where paths cannot be determined safely.
- Creating a Git branch or pull request for Issue #19 as part of this PRD-only scope.

## Acceptance Criteria

- [ ] Hook stdin JSON includes `schema_version` for before-tool and after-tool payloads, and documentation states the supported schema version and compatibility policy.
- [ ] Hook stdin JSON includes session metadata (`session_id`, `session_path`) when session persistence is active, and uses documented null/omission behavior when no session exists.
- [ ] Hook stdin JSON includes execution metadata (`provider_id`, `model_id`, `agent_id`, `invocation_mode`, `turn_id`, `message_id`) when available for the active run, with tests covering unavailable values.
- [ ] Hook stdin JSON includes `affected_paths` as a bounded array of cwd-relative or reviewed absolute paths for built-in tool calls whose paths are known, including at least `read`, `write`, `edit`, `ffgrep`, and `bash` where safe metadata exists.
- [ ] Existing hook payload consumers remain able to read `phase`, `hook`, `tool`, `cwd`, `payload_mode`, `request`, and `result` at their documented locations.
- [ ] Redacted payload mode remains the default and automated tests prove new metadata does not expose API keys, bearer tokens, OAuth tokens, auth codes, account ids, command bodies, file contents, raw stdout/stderr, or environment values.
- [ ] Full payload mode no longer fails solely because serialized hook stdin JSON exceeds 1 MiB; large payloads are delivered through documented safe capture behavior or replaced with explicit structured overflow metadata before hook spawn.
- [ ] When safe capture uses local files, file paths are cwd/root bounded or session-owned, local-only, excluded from provider replay, and documented with cleanup/lifetime rules.
- [ ] When safe capture uses truncation/overflow metadata, hooks receive valid JSON that clearly identifies omitted fields, original byte counts, and reason for omission.
- [ ] Hook failure policies still apply unchanged after metadata and large-payload changes: `ignore`, `warn`, `block`, and `fail` preserve current target-tool execution semantics.
- [ ] Subagent inherited hooks receive correct child-local metadata and do not leak child hook internals to parent provider payloads, parent tool results, or parent session provider-visible replay.
- [ ] Documentation in `docs/features/tool-call-hooks.md` shows before/after payload examples with the metadata envelope and explains large full-payload behavior and privacy boundaries.
- [ ] Focused tests cover before/after metadata, session/no-session cases, provider/model/agent availability, affected-path extraction, redacted secret safety, large full-payload handling, stdin cap regression, and subagent isolation.
- [ ] Issue #19 can be closed only after all metadata envelope and safe full-payload behavior criteria above are implemented, documented, and verified on `main` without requiring a branch or PR artifact.

## Technical Surface

- **Hook runtime (`src/hooks/mod.rs`):** Build versioned hook payload envelope, attach run/session metadata, enforce redacted/full payload safety, and implement or coordinate large full-payload capture/overflow behavior.
- **Agent runtime (`src/agent/mod.rs`, `src/agent/runner.rs`, `src/agent/tool_lifecycle.rs`, `src/agent/session_persistence.rs`):** Provide stable session, provider/model, agent, invocation, turn, and message context to the hook execution seam without making it provider-visible.
- **Tool runtime (`src/tools/`):** Provide bounded affected-path metadata for tools with known path inputs/outputs without broadening cwd/root access.
- **Sessions/context/cache (`src/sessions/`, `src/context/`, `src/persistence.rs`):** Keep hook metadata, capture references, and any full-payload capture artifacts local-only and excluded from provider replay/context/cache material.
- **Subagents (`src/subagents/`, `src/tools/mod.rs`):** Ensure inherited child hooks receive child-local session/cwd/invocation metadata while parent `parallel_subagents` results remain sanitized.
- **Documentation (`docs/features/tool-call-hooks.md`, README if hook summary changes):** Document metadata fields, availability, compatibility, affected-path semantics, large-payload behavior, and privacy guarantees.
- **Related ADRs:** [ADR-0021](../adr/0021-configurable-tool-call-bash-hooks.md), [ADR-0026](../adr/0026-session-persisted-hook-activity.md), [ADR-0027](../adr/0027-inherited-hooks-for-subagent-runs.md), and [ADR-0028](../adr/0028-versioned-hook-context-envelope-and-payload-capture.md). ADR-0028 records the versioned hook context envelope and file-backed payload capture decision for this scope.

## UX Notes

Hook scripts should be able to treat the metadata envelope as stable correlation data and the request/result bodies as policy-controlled payload data. Default redacted payloads stay safe for casual audit scripts. Full payload mode remains trusted-local only, but large payloads should fail predictably and visibly instead of silently truncating or crashing hook setup.

Large-payload documentation should be explicit. If payload bytes are omitted, hooks need byte counts and field names. If payload bytes move to files, hooks need paths, lifecycle rules, and warnings that files may contain secrets when full mode is enabled.

## Open Questions

- Whether `schema_version` should be a string such as `"1"` or an integer such as `1`.
- Canonical `invocation_mode` values for classic shell, `--print`, Mission Control, and subagent child runs.
- Whether `message_id` should refer to provider message id, local session event id, tool call id, or a newly generated hook-message correlation id.
- Whether large full-payload capture should use local spill files, structured truncation/overflow metadata, or a hybrid threshold-based approach.
- Retention and cleanup rules if local spill files are created.
- Exact affected-path shape: string array only, or objects with path, kind (`read`/`write`/`unknown`), source field, and safety classification.

## Completion Note

Issue #19 implementation/review PASS delivered schema `magi-code.tool_hook` with `schema_version: 1`, local-only hook context metadata for session/provider/model/agent/invocation/turn/message correlation, bounded `affected_paths` for known built-in tool path inputs, and safe large full-payload handling through ephemeral local `payload_ref` spill files or explicit `omitted_too_large` metadata. User-facing hook docs now describe payload shape, metadata availability, affected-path semantics, payload-ref lifecycle/privacy boundaries, and consumption examples. Focused tests cover hook metadata, availability/null behavior, affected paths, redaction safety, stdin cap regression, large full-payload behavior, and subagent/provider isolation. Verification passed: `cargo fmt --check`; `cargo test hooks::tests` (25 passed); `cargo test --quiet` (1032 passed, 3 ignored; integration 2 passed); `cargo clippy -- -D warnings`.

## Revision History

- 2026-05-27: Status changed to Completed after Issue #19 implementation review PASS; delivered schema-versioned hook context metadata, bounded `affected_paths`, safe large full-payload `payload_ref` overflow/omission behavior, hook documentation updates, and focused tests. Verification passed: `cargo fmt --check`; `cargo test hooks::tests` (25 passed); `cargo test --quiet` (1032 passed, 3 ignored; integration 2 passed); `cargo clippy -- -D warnings`.
- 2026-05-26: Activated for Issue #19 implementation; linked ADR-0028 as the architecture decision for versioned hook context envelope and payload capture.
- 2026-05-26: Draft created for Issue #19 hook context metadata and safe full-payload behavior.
