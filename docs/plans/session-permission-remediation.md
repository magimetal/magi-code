> Superseded by `docs/plans/session-permissions-repair-command.md`; retained as historical planning context. The shipped repair path is built-in and no longer emits shell remediation.

# Session Permission Remediation Plan

## Objective

Provide an actionable, copy-safe remediation command when a legacy session root blocks normal startup solely because Unix permissions are too broad. Do not mutate permissions automatically. Offer command only after a fail-closed preflight recognizes every relevant object under resolved sessions root.

## Observed

- `src/config/paths.rs:91-97` calls `prepare_session_root(&self.sessions)` during normal startup. `src/cli/mod.rs:184-188` returns before this call for `--update`, so an update can leave legacy session modes untested until next normal launch.
- `src/sessions/store.rs:24-38` rejects session root if Unix mode has group/other bits; `src/sessions/store.rs:56-73` applies equivalent owner, regular-file, link-count, and mode checks to session objects.
- Parent sessions live as flat `<id>.jsonl` plus `<id>.metadata.json` files. `src/subagents/worker.rs:83-99` creates nested child sessions at `<sessions>/subagents`; child layout uses same `SessionManager` format.
- Current session trust boundary rejects unsafe objects rather than repairing or following them. Preserve this behavior.

## Scope and decisions

- **Location:** `src/sessions/store.rs`; docs only in `README.md`, `docs/features/sessions-context-cache.md`, and `docs/features/troubleshooting.md`.
- **No changes:** `src/config/paths.rs` startup ordering and `src/cli/mod.rs` launch/update routing remain unchanged. Existing `ensure_runtime_dirs()` call is already correct integration point.
- **No PRD:** bugfix improves remediation for established session security behavior; no new product surface or non-obvious product scope.
- **No RFC/ADR:** no new subsystem, persistence format, dependency, public API, CLI flag, or architectural decision.
- **No dependency:** use a small private POSIX single-quote formatter in `store.rs`; do not add a shell-escaping crate.
- **Unix only:** remediation detection and command text are compiled only where existing UID/mode checks apply. Non-Unix behavior stays unchanged.

## Error contract

### Eligible legacy layout

When root is current-user-owned, a real directory, and its only issue is permissions wider than `0700`, run preflight before returning current root-mode rejection. If preflight accepts recognized layout, return runtime error containing:

1. Existing problem meaning: session root permissions are not owner-private.
2. Resolved sessions-root display path.
3. Fixed label such as `Run this command to repair recognized legacy session permissions:`.
4. Exactly one copyable POSIX shell command.
5. Explicit statement that magi-code did not change any permissions itself.

Command construction:

- Start `chmod 700 <quoted-root>`; append quoted existing `subagents` and bounded history directories only when exact verified directories exist.
- If recognized files exist, append ` && chmod 600 <quoted-file>...` with every preflight-accepted flat or `.history/<session-id>/<generation>.jsonl` file from root and `subagents`, in deterministic lexical path order.
- Do not use `--`, globs, `find`, recursion, or broad `chmod -R`; paths are absolute, safely shell-quoted, and no object outside enumerated preflight set can be targeted.
- Quote each path as POSIX single-quoted literal; replace every embedded `'` with `'"'"'`. If any path/name cannot be represented safely for command output (including non-UTF-8), withhold command. Do not invoke shell or execute this command from Rust.

### Unsafe or unrecognized layout

Keep startup failure. Do not emit command or `chmod` text if preflight finds a foreign owner, symbolic link, file hard link, non-directory root/subagents, unexpected object type/name, unreadable directory, non-UTF-8 command path, or unexpected entry. Error states root is not owner-private and that remediation command was withheld because layout could not be verified; it directs user to inspect ownership/layout manually. It must not enumerate sensitive session contents or propose recursive repair.

Root foreign ownership, root symlink, and root non-directory retain their existing specific errors; they are not candidates for remediation.

## Tasks

### 1. Add fail-closed legacy-layout preflight

- **What:** In `src/sessions/store.rs`, add Unix-private helpers that inspect root and optional exact `subagents` child before `validate_session_root` reports a mode failure. Return either (a) accepted ordered repair targets, (b) withheld reason, or (c) no legacy-permissions candidate; keep normal validation error path for (c).
- **Where:** `prepare_session_root`, adjacent metadata validation helpers, and `store.rs` unit tests.
- **Why:** Startup must produce one complete repair action only when every target is known safe.
- **Algorithm:**
  1. Preserve absent-root creation plus `0700` set. For existing root, `symlink_metadata` it before normal root validation.
  2. Candidate requires root to be non-symlink directory, owned by effective UID, with mode bits outside `0700`; otherwise use existing validation error without remediation.
  3. Enumerate root once with `read_dir`; sort entry names deterministically. Each entry must be either a recognized regular session file, exact `subagents` directory, or exact `.history` directory. Empty root is valid. Any other name, directory, FIFO/socket/device, or symlink withholds remediation.
  4. Recognized file name is exactly validated session ID plus either `.jsonl` or `.metadata.json`. Validate stem with existing `validate_session_id`; reject non-UTF-8 names. Each file must be a non-symlink regular file, effective-UID owned, and have `nlink == 1`. Its mode may be too broad because that is remediable.
  5. `subagents` is optional because it is created on first child session. If present, require a non-symlink directory owned by effective UID and apply same bounded store rules. `.history` is optional in root and subagents; it may contain only validated session-ID directories, each containing only numeric-generation `.jsonl` regular files. Do not recurse beyond this exact layout.
  6. Root and directory link counts are not hard-link tests: POSIX directories have normal link counts above one. Never treat ordinary directory `nlink` as a file hard link.
  7. Build repair target list only after entire preflight succeeds. Existing files are targets for `0600`; every accepted directory is target for `0700`.
- **Verification:** focused Unix tests in `src/sessions/store.rs` for accepted root-only and root-plus-subagents layouts, and asserting modes remain unchanged after error.

### 2. Generate deterministic safe command and diagnostics

- **What:** Add private command formatting/error construction in `src/sessions/store.rs` from accepted preflight targets.
- **Where:** new private Unix helpers beside preflight; tests in same module.
- **Why:** User must be able to copy one complete command even when `MC_HOME` resolves to whitespace or quote-containing paths.
- **Acceptance criteria:** Error contains one `chmod 700` command, root and accepted history/subagents directories, every recognized flat and bounded history file, `chmod 600` for files, absolute safely quoted operands, and no wildcard or `--`. A root path containing spaces and apostrophes is single-quoted with standard POSIX escape sequence; file arguments are deterministic.
- **Guardrails:** Paths cannot be formatted with lossy display conversion. If formatter cannot produce a safe literal, withhold remediation. Do not print file contents, credentials, or metadata payloads. Do not alter generic errors unrelated to broad modes.
- **Verification:** direct unit tests for quote formatter; error-string assertions for exact modes, target inclusion, stable sorted order, absence of `*`, absence of `chmod` when withheld, and explicit no-auto-repair wording.

### 3. Wire preflight before root-mode rejection without changing startup flow

- **What:** Arrange `prepare_session_root` so existing-root remediation preflight happens before `validate_session_root` produces permission failure; normal secure roots continue current validation. Keep `McPaths::ensure_runtime_dirs` and CLI code untouched.
- **Where:** `src/sessions/store.rs`; confirm callers at `src/config/paths.rs:91-97`, `src/sessions/manager.rs:30-35`, and `src/subagents/worker.rs:83-99` need no edits.
- **Why:** One normal top-level launch discovers parent legacy layout and provides complete remediation before later parent/child session operations fail one-by-one.
- **Acceptance criteria:** `prepare_session_root` on legacy `0755` recognized root fails with actionable error; rerunning after user-equivalent `0700/0600` fixture passes. Secure root behavior, root ownership rejection, root symlink rejection, and all no-follow/open validation behavior remain intact.
- **Guardrails:** Do not initialize sessions under `--update`; it intentionally exits before path resolution/runtime directories. Do not move policy to CLI or config. Do not scan `subagents` when root validates private, and do not make root validation recursively validate session contents on ordinary startup.
- **Verification:** `cargo test sessions::store::tests::` and existing session tests around hard links/symlinks.

### 4. Document manual repair behavior

- **What:** Explain narrow remediation in session docs and troubleshooting; add concise README security/configuration note linking to feature docs.
- **Where:** `README.md`; `docs/features/sessions-context-cache.md`; `docs/features/troubleshooting.md`.
- **Why:** Error is dynamic because it uses resolved `MC_HOME`; docs must say command is offered only after safe recognition and never runs automatically.
- **Acceptance criteria:** Docs state session root/file required modes, root/subagents recognized scope, one command is shown only for verified legacy layouts, no automatic permission mutation, and unsafe/unknown layouts receive no command and require manual inspection. Troubleshooting directs user to rerun normal `magi-code` after `--update` if next startup reports permission error; it must not publish a generic recursive chmod command.
- **Guardrails:** Do not document a static path-specific command, `sudo`, `chown`, `chmod -R`, globbing, or an instruction to weaken permissions. Do not imply Windows enforces Unix UID/mode checks.
- **Verification:** Read changed docs; `grep -n "legacy\|permission\|chmod\|subagents" README.md docs/features/sessions-context-cache.md docs/features/troubleshooting.md`.

### 5. Verify regression and security matrix

- **What:** Run focused tests, format check, and relevant crate tests after implementation.
- **Where:** repository root.
- **Why:** Confirms actionable UX does not relax session trust boundary.
- **Acceptance criteria:** All targeted tests pass; no format error; no unused imports/helpers; failures remain fail-closed.
- **Guardrails:** Do not claim command was executed against a real profile. Use `tempfile` roots only; tests should inspect error text and unchanged modes, not spawn a shell.
- **Verification:**
  - `cargo test sessions::store::tests::`
  - `cargo test sessions::metadata::tests::`
  - `cargo fmt --check`
  - `cargo test --quiet`
  - `cargo clippy -- -D warnings`

## Test matrix

| Case | Expected result |
| --- | --- |
| Existing root `0755`, valid flat root JSONL/metadata, no child directory | Error has one quoted command: root `0700`, all present root files `0600`; no mutation. |
| Existing root `0755`, valid root and `subagents` `0755`, valid flat files in both | Error command repairs both dirs and all four file groups in deterministic order. |
| Root `0700`, files `0644` | Root validation succeeds unchanged; later existing file validation still rejects file. This change does not broaden startup scan. |
| Root owned by another UID | Existing owner error; no remediation command. |
| Root/subagents symlink, child file symlink | No remediation command; existing/root error or withheld unsafe-layout error. |
| Recognized file `nlink > 1` | Command withheld; hard-link safety stays enforced. |
| Unknown root child, invalid history layout, arbitrary directory/file, FIFO/device, or nested subdirectory | Command withheld; no recursion. |
| Invalid/non-UTF-8 filename or non-UTF-8 root path | Command withheld. |
| Path with spaces, apostrophes, and leading-dash filename-derived target | Command literals safely quote every target; no `--`. |
| Newly missing root | Created with `0700` exactly as today; no error. |
| Secure existing root | Existing normal startup/session behavior unchanged. |

## Risks and controls

- **Observed:** Compaction archives use bounded `.history/<session-id>/<generation>.jsonl` layouts under root or `subagents`; remediation recognizes only that exact shape and withholds command for every other archive/object layout.
- **Observed:** User runs emitted command later; filesystem can change between preflight and execution. Enumerated explicit paths, no globbing/recursion, and preflight fail-closed minimize scope but cannot make a copied shell command race-free. Do not claim atomic repair.
- **Inferred:** Very large session stores can yield a long diagnostic. Scope remains bounded to existing recognized files; no output limit change is planned because truncation would make repair incomplete. Revisit only if a reproducible diagnostic size limit appears.
- **Unknown:** Exact user-facing error punctuation/style may need alignment with release snapshot conventions; preserve semantic assertions rather than fragile full error snapshots unless repository has a local pattern.

## Completion checklist

- Legacy broad-permission root produces one safely quoted, complete, non-recursive command.
- Command contains all and only preflight-recognized root/subagent targets.
- Unsafe/unrecognized layout emits no remediation command and does not change current rejection guarantees.
- No automatic migration or permission mutation exists.
- Docs describe safe/manual behavior; focused and broad verification commands pass.
