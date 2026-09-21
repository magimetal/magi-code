# Issue #319: reduce transcript redaction false positives

## Objective

Repair credential redaction so ordinary assignments/prose such as `code: 200` and `key = value` remain unchanged while actual credentials remain suppressed. Keep display streaming and persisted session redaction aligned.

## Evidence

- **Observed:** GitHub issue #319 is open, labeled `bug`, titled “Reduce transcript redaction false positives without weakening credential protection”. Acceptance requires false-positive reduction, preservation of API-key/token/password/bearer/JWT/provider-key protection, split-secret streaming coverage, and persisted-session fixtures.
- **Observed:** Working tree is clean on `main`, tracking `origin/main`; repository prerequisite and GitHub authentication checks passed. Do not assume branch creation; workflow specifies current branch.
- **Observed:** `src/output/redaction.rs:4-10` applies data URL, token, bearer, then assignment regexes. `assignment_regex` at lines 210-221 includes ambiguous `key` and `code`; `pending_may_start_secret` at lines 103-162 also treats `key` and `code` as streaming secret prefixes.
- **Observed:** `is_credential_like_key` at `src/output/redaction.rs:164-191` already excludes generic `key` but still includes `code` and credential-specific names. Session JSON object redaction in `src/sessions/write.rs:482-523` uses this policy for object keys, while all string leaves use `redact_sensitive_text`.
- **Observed:** Session append redacts every event payload before serialization at `src/sessions/write.rs:638-685`; compaction summaries and metadata also call the shared string redactor. This is the policy seam for persistence/display consistency.
- **Observed:** Existing inline tests cover base64 URLs, split `sk-`/JWT-like values, long assignment values, common credential fields, usage-count preservation, persisted secret values, provider traces, and deep JSON bounds. No table-driven corpus currently covers ordinary `key`/`code` assignments or the full issue acceptance matrix.

## Implementation tasks

### 1. Define one unambiguous redaction policy

- **What:** Remove generic `key` and `code` from assignment-name and streaming-prefix heuristics, or constrain them with credential-shaped value requirements. Preserve explicit credential names and existing token-shape detectors.
- **Where:** `src/output/redaction.rs`, especially `assignment_regex`, `pending_may_start_secret`, and `is_credential_like_key`.
- **Why:** Current generic names mutate legitimate transcript text and can corrupt replay context. Policy must still redact authorization/API-key/password/secret/token/access/refresh/auth/id/client/account/provider credential forms.
- **Acceptance:** `code: 200`, `"code":"ok"`, ordinary `key = value`, map-key explanations, and similar prose pass unchanged; explicit credential assignments and standalone bearer/JWT/provider-key formats remain redacted.
- **Guardrails:** Do not weaken data URL, bearer, JWT-like, `sk-` token, or credential-specific assignment behavior. Do not add dependency or redesign streaming into a new parser unless required by failing boundary tests. Preserve `<redacted>` output shape and key/separator preservation.
- **Verification:** Add/run focused redaction tests first: `cargo test --quiet output::redaction` (or the exact discovered test filter if module naming differs).

### 2. Expand streaming boundary coverage and adjust state heuristics

- **What:** Add table-driven streaming cases where secret names/values split across chunks, plus ordinary `key`/`code` chunks split at the same boundaries. Verify flush and delimiter transitions do not leak or suppress neighboring ordinary text.
- **Where:** Inline `#[cfg(test)]` module in `src/output/redaction.rs`, using `StreamingRedactor::push` and `flush`.
- **Why:** The streaming path has separate prefix detection and pending-buffer behavior; changing only the regex can leave false positives or create split-secret leaks.
- **Acceptance:** Split `api_key`, `authorization`, bearer, `sk-`, JWT-like, and provider-key examples never expose secret material; split ordinary assignments reproduce input exactly after all chunks and flush; long delimiter-free credential values remain suppressed and long ordinary text still emits.
- **Guardrails:** Keep bounded pending behavior (`HOLD_BACK_CHARS`/`MAX_PENDING_CHARS`) unless tests prove current bound incompatible with issue acceptance. Do not assert exact chunk timing except where it is part of leak prevention; assert final transcript and absence of secret bytes.
- **Verification:** `cargo test --quiet output::redaction::tests` and, if needed, targeted individual test filters while iterating.

### 3. Prove persistence/display policy consistency

- **What:** Add session fixtures covering false positives and true positives in nested strings/object fields, then verify JSONL readback and on-disk content. Include ordinary `code`/`key` values, explicit credential keys, credential-shaped strings, provider-key formats, and numeric token/count fields.
- **Where:** `src/sessions/write.rs` tests near existing redaction tests at lines 937-1031; reuse `SessionManager`, `TempDir`, and `serde_json::json` patterns. Add metadata/compaction assertion only if shared-string behavior needs direct coverage in `src/sessions/metadata.rs`.
- **Why:** Session append recursively redacts payloads and feeds replay/metadata; issue explicitly requires persisted fixtures, not display-only assertions.
- **Acceptance:** Persisted ordinary transcript fields remain byte/value equivalent; credential fields and secret-shaped strings are redacted; numeric usage fields remain numeric; session JSONL remains readable and replay-safe.
- **Guardrails:** Keep append locking, durable write, rollback, metadata update, event types, and JSON schema unchanged. Do not bypass `Session::append_owned_batch` or write test secrets resembling real credentials.
- **Verification:** `cargo test --quiet sessions::write::tests` plus exact session metadata filter if changed.

### 4. Review all shared call sites and remove stale test assumptions

- **What:** Inspect callers of `redact_sensitive_text`, `StreamingRedactor`, and `is_credential_like_key`; update only tests or assertions made invalid by corrected policy. Confirm no duplicate policy exists in renderers, LSP diagnostics, metadata, or session persistence.
- **Where:** `src/output/`, `src/sessions/`, `src/lsp/queries.rs`, and grep results for redaction symbols.
- **Why:** Issue requires one policy across CLI/TUI display and persistence; stale call-site assumptions can preserve inconsistent behavior.
- **Acceptance:** All relevant paths use shared redaction helpers; no generic-name regression remains in tests; no unused imports/exports/helpers are introduced.
- **Guardrails:** No unrelated renderer/session refactor; no public API changes; preserve secret redaction before terminal/TUI output and disk writes.
- **Verification:** `cargo fmt --check`, targeted redaction/session tests, then `cargo clippy -- -D warnings`.

### 5. Run repository verification and prepare handoff

- **What:** Re-read changed files, run focused and full checks, and report exact results before implementation workflow commits.
- **Where:** Changed Rust files only; repository root.
- **Why:** This is a security-sensitive bugfix with both streaming and persistence surfaces.
- **Acceptance:** Focused tests pass; `cargo fmt --check`, `cargo check`, `cargo test --quiet`, and `cargo clippy -- -D warnings` pass, or blockers are recorded exactly. No credentials appear in test output, fixtures, logs, or commit/PR text.
- **Guardrails:** Do not run commit, push, PR, or changelog edits in planning phase. Preserve current branch and any working-tree changes.
- **Verification:**
  - `cargo fmt --check`
  - `cargo check`
  - `cargo test --quiet`
  - `cargo clippy -- -D warnings`
  - Optional CLI smoke check only if touched behavior is exposed through a manual transcript path: `cargo run --bin magi-code -- --help`

## Acceptance checklist

- Ordinary code/prose assignments survive unchanged in direct redaction, streaming redaction, and persisted session fixtures.
- Known credential assignments, bearer values, JWT-like values, `sk-` values, provider key formats, and nested credential fields remain redacted.
- Secrets split across streaming chunks remain suppressed through flush/delimiter boundaries.
- Session JSONL and metadata/replay paths remain parseable and preserve non-secret values/types.
- No dependency, schema, event-type, lock, or public API changes.

## Documentation decision

- **PRD:** Skipped. Bugfix restores transcript fidelity and existing credential-protection behavior; no new user-facing feature scope.
- **ADR:** Skipped. Change stays within established output/session redaction policy and does not alter runtime architecture, persistence schema, or external contracts.
- **RFC:** Skipped. Issue defines expected behavior and acceptance criteria; one focused policy correction remains after repository inspection.

## Risks and unknowns

- **Risk:** Removing generic names can expose a real secret supplied under a non-specific field. Mitigation: retain credential-shaped token detectors and explicit credential-name handling; cover provider formats in corpus.
- **Risk:** Streaming prefix logic can diverge from whole-text regex behavior. Mitigation: paired direct/streamed table cases with split boundaries and final-output equality/leak assertions.
- **Risk:** Existing fixtures may encode intentional `code` or `account_id` protection semantics. Re-read and update only assertions tied to ambiguous names; preserve `account_id` and other explicit credential keys.
- **Unknown:** Exact provider key formats intended by maintainers beyond current `sk-`, `exa_api_key`, ChatGPT/account patterns. Use existing regex/key lists and issue examples; do not invent broad formats without a failing or required case.

## Implementation readiness

Ready after plan review by implementer. No production code changed in planning phase.
