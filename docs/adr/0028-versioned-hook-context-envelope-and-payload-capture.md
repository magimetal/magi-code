# ADR-0028: Versioned Hook Context Envelope and Payload Capture

- **Status:** Accepted
- **Date:** 2026-05-26
- **Decision Maker:** Magi Metal
- **Related:** [Issue #19](https://github.com/magimetal/magi-code/issues/19); [ADR-0021](0021-configurable-tool-call-bash-hooks.md); [ADR-0026](0026-session-persisted-hook-activity.md); [ADR-0027](0027-inherited-hooks-for-subagent-runs.md); [`src/hooks/mod.rs`](../../src/hooks/mod.rs); [`docs/features/tool-call-hooks.md`](../features/tool-call-hooks.md)
- **Supersedes:** None

## Context

`magi-code` hooks currently receive one JSON object on stdin. `src/hooks/mod.rs` builds that payload directly from hook phase, hook label, tool name/call id, cwd, payload mode, request arguments, and optional result. Stdin is capped at 1 MiB (`HOOK_MAX_STDIN_BYTES`). If a trusted full payload exceeds that cap, the hook fails before spawning.

Issue #19 requires hook context metadata closer to systems such as OpenCode/git-ai while avoiding large payload truncation. The current monolithic stdin payload mixes stable execution context with potentially large request/result bodies. That makes large file writes, command output, or full-result capture compete with essential context fields for the same stdin byte budget.

This is an architecture decision because it changes a local automation contract, persistence-adjacent artifact handling, security posture for hook payloads, and future compatibility rules for hook scripts.

## Decision Drivers

- Keep hook context stable enough for user scripts to depend on across releases.
- Preserve redacted-by-default behavior and explicit full-payload opt-in from ADR-0021.
- Prevent large request/result bodies from truncating or dropping core hook context metadata.
- Provide canonical metadata and `affected_paths` semantics where tool inputs make that practical.
- Avoid leaking hook commands, stdout/stderr, tool payloads, credentials, account ids, bearer headers, auth codes, or provider messages into provider-visible output or local lifecycle records.
- Keep file-backed payload paths runtime-owned, cwd-safe, and bounded by explicit retention policy.
- Preserve synchronous/blocking hook execution and existing provider isolation from ADR-0021, ADR-0026, and ADR-0027.

## Options Considered

### Option A: Raise the stdin JSON cap

- Pros: Minimal implementation change; existing hook scripts keep receiving one payload.
- Cons: Does not create a stable schema; still couples context and large bodies; increases memory and pipe pressure; failure only moves to a larger threshold.

### Option B: Add ad hoc metadata fields to the current payload

- Pros: Simple migration path; can expose more context quickly.
- Cons: Still no schema version or compatibility policy; large full payloads still fail the whole hook context; field meanings can drift across tools.

### Option C: Use a versioned stdin envelope with optional file-backed payload references

- Pros: Separates stable context from large or sensitive bodies; keeps stdin bounded; supports explicit compatibility rules; gives hooks a safe path to large payloads when configured; lets context remain available even when payload capture is omitted or fails.
- Cons: Adds a second artifact path, cleanup/retention policy, schema tests, and documentation burden.

## Decision

Chosen: **Use a versioned stdin envelope with optional file-backed payload references**.

Hook stdin becomes a stable context envelope. The envelope stays small and bounded. It must include a top-level schema identity and version, for example:

```json
{
  "schema": "magi-code.tool_hook",
  "schema_version": 1,
  "phase": "before_tool",
  "hook": {
    "label": "audit-before",
    "index": 0,
    "failure_policy": "warn",
    "payload_mode": "redacted"
  },
  "tool": {
    "name": "write",
    "call_id": "call_abc123"
  },
  "context": {
    "cwd": "/Users/example/project",
    "session_id": "session-id-if-available",
    "subagent": false,
    "timestamp": "2026-05-26T00:00:00Z"
  },
  "affected_paths": [
    {
      "path": "notes.txt",
      "kind": "write_target",
      "source": "request.path"
    }
  ],
  "payload": { "inline": true, "data": {} },
  "payload_ref": null
}
```

`schema_version` follows a simple compatibility rule: adding optional fields is non-breaking; changing meaning, removing fields, or changing required field types requires a new version. Hook scripts should branch on `schema` and `schema_version` rather than infer behavior from incidental fields.

Metadata comes from runtime-owned sources: hook settings, tool dispatch context, active cwd, session recorder identity/path when available, subagent context when available, provider/model identifiers when already available and non-secret, and generated timestamps/ids. The runtime must not scrape provider messages, shell output, command text, or environment variables to synthesize metadata.

`affected_paths` is best-effort and allowlisted. Populate it only from structured tool inputs or tool result metadata with known path semantics, such as `read.path`, `write.path`, `edit.path`, `ffgrep.path`, and bounded file outputs. Normalize relative paths against the active agent cwd when possible. Mark each entry with `kind` and `source`. Do not parse `bash.command`, stdout/stderr, model prose, or arbitrary JSON strings for paths. Do not include file contents. Paths that cannot be normalized safely should be omitted or represented with a redacted diagnostic status rather than forced into the list.

Large or sensitive request/result bodies move behind an optional `payload_ref`. Inline payload data remains allowed only when it is below the envelope budget and matches the selected payload mode. When payload bytes would exceed the stdin budget, the envelope still reaches the hook with full context and a `payload_ref` or explicit `payload.status` such as `omitted_too_large`.

File-backed payloads are runtime-owned artifacts, not user-chosen paths. The runtime should create them under a canonical session-scoped artifact directory when a session exists, or under a private process temp directory otherwise. Directories should be private (`0700` on Unix where supported), files should be private (`0600` on Unix where supported), names should be unique and unguessable, writes should be atomic where practical, and symlink traversal should be avoided. The payload reference should expose only the canonical file path, byte length, payload mode, media type (`application/json`), and optional digest; it must not embed payload bytes.

Retention defaults to ephemeral. Payload files containing full or otherwise sensitive material are deleted after the hook process exits unless users explicitly opt into local retention. Retained payloads must remain local-only, bounded by size/count or session cleanup policy, and excluded from provider messages, provider replay, hook lifecycle records, and parent subagent summaries. If retention is disabled or cleanup fails, local diagnostics should be sanitized.

## Consequences

- **Positive:** Hook scripts get stable context even when request/result bodies are large.
- **Positive:** Future hook metadata changes have a versioned compatibility boundary.
- **Positive:** Large trusted payloads can be inspected through file references without growing stdin indefinitely.
- **Positive:** `affected_paths` gives policy hooks practical path context without brittle shell parsing.
- **Negative:** Hook runtime must manage private artifact paths, cleanup, size limits, and migration documentation.
- **Negative:** Hook scripts that expect request/result directly at the old top level need compatibility handling or documentation.
- **Follow-on constraints:** Provider-visible tool results, provider replay, session lifecycle records, and parent subagent results must never inline payload files or full hook context. File-backed payloads are local hook inputs only.

## Implementation Impact

- **Hook runtime:** Build a versioned envelope before spawning hooks. Keep core context fields independent from request/result body size. Preserve blocking process execution and existing timeout/output-limit behavior.
- **Payload serialization:** Choose inline payload only when serialized envelope stays under the stdin cap. Otherwise write request/result payload JSON to a runtime-owned file and pass `payload_ref`. If file capture exceeds a hard configured maximum, send context with an omission status instead of failing context construction.
- **Path safety:** Create payload files under canonical session/temp roots controlled by the runtime. Use private permissions, unique filenames, no user-supplied output paths, no symlink-following writes, and best-effort atomic writes.
- **Retention:** Delete full/sensitive payload files after hook execution by default. Add explicit local retention configuration only if implementation needs durable hook payload artifacts. Retained files stay provider-invisible and session-cleanup bounded.
- **Schema/context:** Add typed structs for envelope, context metadata, affected paths, inline payload, and file references. Avoid untyped field construction where compatibility matters.
- **Redaction:** Keep `payload: "redacted"` as default. Full payload file capture remains explicit opt-in and must carry the same risk warning as current full stdin payloads.
- **Documentation:** Update `docs/features/tool-call-hooks.md` and README hook settings docs with schema versioning, field meanings, affected path policy, payload reference behavior, retention defaults, and migration notes.

## Verification

- **Automated:** Envelope serialization tests proving required fields, `schema`, and `schema_version` are present for before and after hooks.
- **Automated:** Compatibility tests proving optional fields can be absent and required field meanings stay stable for version 1.
- **Automated:** Large-payload tests proving oversized request/result bodies produce a complete context envelope with `payload_ref` or omission status, not a dropped/truncated context.
- **Automated:** File-safety tests proving payload files are created only under runtime-owned session/temp roots with private permissions and unique names, and no user-supplied path can redirect them.
- **Automated:** Retention tests proving ephemeral payload files are deleted after hook execution by default and retained files require explicit opt-in.
- **Automated:** Redaction/provider-isolation tests proving payload refs, full payload bytes, hook stdout/stderr, credentials, account ids, bearer headers, auth codes, and provider messages do not enter provider continuation, provider replay, hook lifecycle records, or parent subagent summaries.
- **Automated:** `affected_paths` tests for `read`, `write`, `edit`, `ffgrep`, and `bash`, proving structured path fields are included and shell command strings are not parsed.
- **Manual:** Configure a harmless full-payload hook against a large `write` or `edit` call in isolated `MC_HOME`; confirm hook receives stable envelope context, reads payload through `payload_ref`, and provider-visible output remains unchanged.

## Notes

This ADR defines the hook input contract and local file-backed payload boundary. It does not create mutating middleware, provider-visible hook memory, or durable full-payload audit logs by default.

Practical rule: stdin carries who/what/where/when and safe path hints; files carry large bodies only when policy allows. Keep those worlds separate. Fewer teeth marks in the airlock.

## Status History

- 2026-05-26: Accepted
