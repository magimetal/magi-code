# Built-in Session Permission Repair Command

## Objective

Replace startup's potentially massive inline `chmod` remediation text with `magi-code sessions repair-permissions`. Command repairs only recognized legacy session layouts, is callable before normal session initialization, and remains fail-closed.

## Observed

- `src/cli/mod.rs:178-182` dispatches subcommands before `McPaths::ensure_runtime_dirs()`, settings, providers, or `SessionManager`; repair command can therefore run while session-root permissions block ordinary startup.
- `src/config/paths.rs:29-66` resolves `MC_HOME`, while `ensure_runtime_dirs()` at lines 91-97 calls `prepare_session_root`; command must resolve paths but must not call runtime-directory initialization.
- `src/sessions/store.rs:11-24` rejects broad Unix root modes. Current `legacy_repair_command` at lines 51-201 already recognizes only root files, one exact `subagents` store, and bounded `.history/<session-id>/<generation>.jsonl` archives, but emits an unbounded shell command and has no safe mutation path.
- Existing store opens use `O_NOFOLLOW`, `openat`, descriptor metadata validation, and `fchmod`-compatible libc access (`src/sessions/store.rs:260-364`). Existing CLI validation detects TTYs with `IsTerminal` (`src/cli/validation.rs:221-228`); no reusable generic confirmation helper exists.
- Existing docs and changelog describe inline manual `chmod` remediation: `README.md`, `docs/features/sessions-context-cache.md:32`, `docs/features/troubleshooting.md:37`, and `CHANGELOG.md:13`.

## Decisions

- **CLI contract:** add `magi-code sessions repair-permissions [--yes | --dry-run]`. `--yes` and `--dry-run` conflict. No new binary, dependency, settings, environment variable, or public Rust export.
- **Dry run: include.** It prints bounded plan summary without mutation or TTY requirement. This lets users validate eligibility and scripts inspect whether repair would act without bypassing confirmation.
- **Confirmation:** default invocation prints a count-only summary to stdout, prompts `Repair these permissions? [y/N]` on stderr, and accepts only trimmed case-insensitive `y` or `yes`. EOF or every other response cancels with exit 0 and no mutation. Require stdin and stderr to be TTYs for this path; otherwise return exit 1 instructing `--yes` or `--dry-run`.
- **Output/exit:** normal apply success and dry-run success use stdout and exit 0. Prompt, validation/runtime errors, and diagnostics use stderr; malformed CLI combinations remain clap/usage exit 2. Secure/already-private root and absent root are successful no-op reports; unsafe, foreign-owned, symlinked, unreadable, or unrecognized existing layouts fail with exit 1 and no mutation.
- **Scope:** Unix/macOS implementation owns UID/mode checks. Non-Unix command reports unsupported/no mutation rather than claiming equivalent enforcement.
- **Governance:** no PRD, RFC, or ADR. This is temporary compatibility/remediation UX for established session-storage security; no architecture, persistence, dependency, or policy contract changes. Update shipped docs and changelog, but do not invent removal-version machinery.

## Repair model

Use one private `RepairPlan` model in `src/sessions/store.rs` for startup eligibility, dry-run/count rendering, and apply. It replaces `legacy_repair_command`, `quote_shell_path`, and shell-command-specific tests.

`RepairPlan` contains sorted, root-relative recognized targets, target kind/mode (`0700` directory or `0600` file), and Unix identity snapshot (device/inode plus validated type, owner, and file `nlink`). It represents only:

1. root;
2. validated top-level `<session-id>.jsonl` and `<session-id>.metadata.json` files;
3. optional exact `subagents` child with equivalent flat files, but never nested `subagents`;
4. optional exact `.history/<session-id>/<generation>.jsonl` trees under root or `subagents`.

Build plan with current fail-closed scanner rules: lexical deterministic order; UTF-8/validated names; no unknown entries; no recursion beyond exact history depth; regular non-symlink owner-owned files with `nlink == 1`; owner-owned non-symlink directories. Broad modes are repairable; all other unsafe metadata is not. Directory link counts remain excluded from hard-link checks.

Before mutation, build plan again and require its sorted target/identity signature to match preview plan. Then open root and each target through root-relative descriptors using `O_DIRECTORY|O_NOFOLLOW|O_CLOEXEC` for directories and `O_NOFOLLOW|O_CLOEXEC` for files. Validate every opened descriptor against revalidated identity/type/owner/link constraints before changing any mode. Keep descriptors alive and call `fchmod` on descriptors only; never call path-based `set_permissions` for existing repair targets, invoke a shell, use recursion, globs, `chmod -R`, `chown`, or `sudo`.

This contains pathname replacement/symlink races. POSIX mode changes are not transactionally reversible: if a descriptor-based `fchmod` fails after earlier successful changes, report partial completion precisely, retain no unsafe retry behavior, and require a fresh invocation; test normal failure-free path and pre-mutation revalidation failures.

## Tasks

### 1. Replace shell formatting with shared repair-plan discovery

- **What:** Refactor Unix legacy scanner into private `RepairPlan` discovery and summary APIs. Remove shell quoting/command construction and all output assumptions tied to copied commands.
- **Where:** `src/sessions/store.rs`; crate-private re-export only as needed in `src/sessions/mod.rs`.
- **Why:** Startup and command must use identical recognized-layout policy, preventing drift where a startup message promises repair for targets command would reject.
- **Acceptance criteria:** Plan includes all and only accepted root/subagent/history directories and files in deterministic order; rejects non-UTF-8 names, nested `subagents`, unknown types/names, symlinks, foreign ownership, file hard links, invalid archive names, and unreadable entries; creation of a missing root still uses existing `0700` behavior.
- **Guardrails:** Keep `validate_session_root`, `open_root`, normal session open/append/remove behavior, and fail-closed scanner boundaries intact. Do not expose plan types publicly.
- **Verification:** Replace existing inline-command tests with focused Unix plan tests for flat, child, history, empty, and each withheld-layout class.

### 2. Add descriptor-bound apply operation with revalidation

- **What:** Add crate-private store operation that accepts a discovered `RepairPlan`, re-discovers/signature-compares it immediately before apply, opens/validates every target through no-follow relative descriptors, then applies target modes with descriptor-based `fchmod`.
- **Where:** `src/sessions/store.rs`, re-exported internally from `src/sessions/mod.rs` if CLI needs it.
- **Why:** User confirmation creates a race window; paths validated before confirmation must never be chmodded later after replacement.
- **Acceptance criteria:** Valid broad root/subagents/history fixture becomes `0700` for every recognized directory and `0600` for every recognized file; no object outside plan is changed. Any plan mismatch, inode/type/owner/link mismatch, symlink, failed open, or unsafe new entry aborts before first chmod. Re-running after success reports already secure/no work.
- **Guardrails:** Do not follow symlinks, use path-based chmod for existing targets, broaden recursion, repair file-only broad modes when root is already private, or modify root ownership. Keep unsafe blocks minimal with `SAFETY:` invariants for each libc descriptor call.
- **Verification:** Unit tests assert final modes for full valid layout; dry discovery/apply no-op for secure root; invalid layout causes no mutation; deterministic test seam replaces a planned object between plan and apply, proving replacement is not chmodded and original targets remain unchanged.

### 3. Add nested CLI command and confirmation runner

- **What:** Add `Sessions` / `RepairPermissions { yes, dry_run }` clap enums; route it before normal runtime initialization. Add focused `src/cli/sessions.rs` runner that resolves `McPaths`, uses `paths.sessions`, owns stdin/stdout/stderr interaction, and delegates all layout/mutation policy to store.
- **Where:** `src/cli/mod.rs`, `src/cli/validation.rs`, new `src/cli/sessions.rs`, and associated unit tests in those modules.
- **Why:** Command must reach invalid session stores without invoking `ensure_runtime_dirs`, settings writes, auth, providers, or session creation.
- **Acceptance criteria:**
  - `magi-code sessions repair-permissions --help` exposes exact command/flags.
  - Default valid legacy run previews count/root, prompts on stderr, accepts `y`/`yes`, and applies only after confirmation.
  - Decline/EOF exits 0 with no mutation; non-TTY default exits 1 with `--yes`/`--dry-run` guidance; `--yes` is noninteractive and applies; `--dry-run` prints count-only no-change result and never prompts/mutates.
  - `--yes --dry-run` is usage error exit 2; standard subcommand conflict validation still rejects prompt/provider/session/TUI/update flags.
  - `MC_HOME=/absolute/custom` selects exactly `<MC_HOME>/sessions`; no settings file or other runtime directory is created.
- **Guardrails:** Do not put scanner/mutation logic in `cli`; do not load settings, call `ensure_runtime_dirs`, or initialize `SessionManager`. Do not print all target paths, credentials, file contents, or a shell command.
- **Verification:** `CliArgs::command().debug_assert()` plus parse/conflict tests; injected reader/writer runner tests for accept, decline, EOF, and non-TTY behavior; `McPaths::from_root` fixture tests plus one `MC_HOME`-resolution test guarded by existing environment lock.

### 4. Make startup diagnostic concise and command-directed

- **What:** Change broad-root startup diagnostic to name resolved root and direct user to `magi-code sessions repair-permissions`; remove generated command and command-withheld prose.
- **Where:** `src/sessions/store.rs` tests and error construction.
- **Why:** Normal startup gives actionable repair path without huge terminal output or copy/paste shell execution.
- **Acceptance criteria:** Recognized broad root fails startup unchanged and error contains permission problem, root, exact repair command, and no-auto-repair statement; it contains no `chmod`, target enumeration, glob, or shell quoting. Unsafe/unrecognized broad layout stays rejected, emits no repair plan/command text beyond safe command entrypoint guidance, and never mutates.
- **Guardrails:** Preserve specific root symlink/non-directory/foreign-owner diagnostics. Startup must not silently repair or scan secure roots recursively.
- **Verification:** Store tests cover recognized concise diagnostic, unrecognized failure without chmod, unchanged fixture modes, and current root/file hard-link/symlink regressions.

### 5. Update shipped documentation and migration framing

- **What:** Replace manual-command wording with built-in command examples, `--yes`, `--dry-run`, confirmation/non-TTY behavior, scope, fail-closed constraints, and temporary legacy-compatibility framing. Replace Unreleased changelog entry.
- **Where:** `README.md`, `docs/features/commands-and-interfaces.md`, `docs/features/sessions-context-cache.md`, `docs/features/troubleshooting.md`, `CHANGELOG.md`.
- **Why:** CLI contract is user-facing and prior docs otherwise direct users toward removed output.
- **Acceptance criteria:** Docs show `magi-code sessions repair-permissions`; state it resolves `MC_HOME`, repairs only validated existing legacy layout, never recurses/follows links, prompts by default, supports `--yes` for automation and `--dry-run` for preview, and directs unsafe layouts to manual inspection. Changelog says built-in repair replaces inline shell remediation. No static `chmod`, `sudo`, `chown`, glob, recursive repair, version-removal promise, or Windows Unix-permission claim remains.
- **Guardrails:** Keep examples secret-free and user-facing. Do not modify PRD/ADR/RFC artifacts.
- **Verification:** Read changed docs; `grep -n "repair-permissions\|chmod\|legacy session\|dry-run" README.md CHANGELOG.md docs/features/commands-and-interfaces.md docs/features/sessions-context-cache.md docs/features/troubleshooting.md` confirms command references and absence of stale remediation instructions.

### 6. Run final focused and repository verification

- **What:** Execute targeted store/CLI tests followed by project checks.
- **Where:** repository root.
- **Why:** Confirms CLI compatibility, security invariants, no dead imports/helpers, and documented Rust quality gate.
- **Acceptance criteria:** All commands pass; no new dependency, public export, unused item/import, or stale `legacy_repair_command`/`quote_shell_path` remains.
- **Guardrails:** Use only temporary fixtures; do not chmod real profile directories or execute an emitted shell command.
- **Verification:**
  - `cargo test sessions::store::tests::`
  - `cargo test cli::tests::`
  - `cargo fmt --check`
  - `cargo test --quiet`
  - `cargo clippy -- -D warnings`

## Test matrix

| Case | Expected result |
| --- | --- |
| Valid broad root with flat files | Startup concise error; `--dry-run` count/no mode change; confirmed/`--yes` makes root `0700`, files `0600`. |
| Valid root + subagents + both bounded histories | Shared plan counts every accepted target; apply fixes all modes deterministically. |
| Empty broad root | Repairs root only. |
| Secure root | Command exits 0 already-private/no-work; ordinary startup unchanged. |
| Missing sessions root | Command exits 0 nothing-to-repair; does not create session/runtime dirs. |
| Root symlink/non-directory/foreign owner | Exit 1; no mutation; retain specific startup error behavior. |
| Unknown entry, nested subagents, invalid history, unreadable entry, symlink, file hard link | Exit 1; fail closed; no mutation. |
| Target/root replacement after preview | Revalidation/descriptor identity check aborts before chmod; replacement untouched. |
| Default stdin `yes`, `y`, decline, EOF | Only yes/y applies; all other cases no-op exit 0. |
| Non-TTY default / `--yes` / `--dry-run` | Default fails exit 1; latter two operate without prompt according to mode. |
| `--yes --dry-run` and command combined with runtime flags | Usage exit 2; no path/session initialization. |
| Custom absolute `MC_HOME` | Only custom root's `sessions` is inspected/repaired. |

## Risks / unknowns

- **Observed:** Current scanner records absolute paths and uses path metadata, so direct reuse for mutation leaves a confirmation-time race. Descriptor-bound plan application is required; do not reduce this to `fs::set_permissions`.
- **Observed:** No existing reusable confirmation abstraction exists. Keep new confirmation local to this one destructive CLI operation instead of creating generic prompt infrastructure.
- **Inferred:** `fchmod` on held descriptors supports macOS/Linux Unix behavior used by this project. Keep it `#[cfg(unix)]`; non-Unix remains explicit no-op/unsupported behavior.
- **Known limitation:** POSIX has no multi-object transactional chmod. Validate/open all descriptors before first mutation; if a later chmod fails, report partial work accurately rather than pretending rollback.
- **Unknown:** Exact concise wording may need release review, but command spelling, no-shell guarantee, streams, and exits are fixed contracts.

## Completion checklist

- Inline shell command generator deleted; startup message is concise and names built-in repair command.
- One shared fail-closed plan drives startup, dry-run, confirmation summary, and apply.
- Apply revalidates and uses no-follow descriptors/fchmod; no broad traversal or shell remains.
- Command bypasses normal session initialization and respects custom `MC_HOME`.
- Confirmation, `--yes`, dry-run, streams, exits, docs, changelog, and Unix/non-Unix boundaries are tested/documented.
