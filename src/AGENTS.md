# Runtime source agent guide

## Ownership and navigation

`lib.rs` declares runtime boundaries and intentional public exports; `bin/magi-code.rs` delegates to its entrypoint. Keep export changes explicit and extracted implementations behind their owning facade.

| Change | Owner |
| --- | --- |
| Launch selection and validation | `cli.rs`, `cli/validation.rs`; session/MCP subcommands `cli/sessions.rs`, `cli/mcp.rs` |
| Shared launch discovery and startup execution policy | `runtime_context.rs`; private settings/instruction/skill/profile/MCP snapshot used by CLI and local agent |
| Local-agent wire boundary, startup/session/turn ownership and pipe lifecycle | `local_agent.rs`, `local_agent/{startup,sessions,turns,transport}.rs`; normative contract `../docs/features/local-agent-protocol.md` |
| Slash-command grammar and runtime selection | `commands.rs`, `commands/runtime.rs` |
| Turn provider selection and construction | `agent/runner/preparation.rs`, `providers/factory.rs` |
| Provider credential storage, readiness and login | `auth.rs`, `auth/{readiness,codex_oauth,login}.rs`; MCP login stays in `mcp/oauth.rs` |
| Cargo updates, version checks, process bounds and restart | `updates.rs`, `updates/`; idle handoff: `tui/controller/app/updates.rs` |
| Title-provider orchestration versus durable recording | `session_titles.rs` versus `sessions/` |
| Summary provider work and separate checkpoint log | `summarizer.rs`, `summarizer/`; display: `tui/state/summary.rs` |
| Compaction summary generation and durable rotation | `compaction.rs` versus `sessions/write.rs`; summary generation uses the selected compaction provider without a Jev check. Optional Jev compaction timing (`agent/compaction_timing.rs`) only decides whether preflight compacts early |
| Diff snapshots, comments and opt-in comments-only context | `diff_review.rs`, `diff_review/`; display: `tui/diff.rs`, `tui/diff/` |
| Lifecycle hooks | `hooks.rs`, `hooks/runtime.rs`, `hooks/payload.rs`, `hooks/records.rs` |
| Language servers and post-edit diagnostics | `lsp.rs`, `lsp/` |
| Display events and redaction versus semantic line projection | `output/` versus `rendering/`, `tui/` |
| Tool-result display sanitization and metadata | `output/tool_display.rs`, `output/tool_display/{sanitize,json_scan,metadata,subagents,summary}.rs` |
| Appearance selection and theme roles | `appearance.rs`; roles/styles/gradients: `appearance/roles.rs` |
| Checkpoint rewind plans, paths and file mutations | `checkpoints/rewind.rs`, `checkpoints/rewind/{model,plan,paths,fs_ops,mutations,execution}.rs` |
| Shared active state and platform-shell spawning | `shell.rs`, `shell/runtime.rs`, `shell/child_pipe_writer.rs` |
| Shared protected file access | `persistence.rs` |
| Shared Jev requests, cache, and bounded evidence | `typesafe.rs`, `typesafe/evidence.rs`; feature policy stays in each protection/verifier module |
| Optional shell, prose, and prompt-injection assessments | `protection/{bash,humanize,prompt_injection}.rs`; shared client: `typesafe.rs` |
| Neutral cancellation and lexical-path helpers | `cancellation.rs`, `path_utils.rs` |

- Keep title-provider work outside session storage. Do not move durable or security-sensitive behavior into display modules.
- Reuse `persistence::open_regular_file` and `read_regular_file_bounded`: handle checks reject final symlinks and Unix FIFOs, but callers still own parent-path containment and byte limits. Lock renewal verifies ownership and updates time through the same handle.
- Shared cancellation/path helpers must not depend back on individual subsystems. CLI routing must not become a second provider, auth, tool, or session policy engine.

## CLI and slash commands

- Invalid usage is `AppError::Usage` (exit 2); runtime failure is `AppError::Runtime` (exit 1). Keep parsing in Clap types and cross-mode rules in `cli/validation.rs`; validate combinations before session/worker/provider side effects. Send overrides to configuration resolution rather than recreating provider/auth precedence.
- `serve --stdio` routes before TTY/config/session setup. Capability preflight precedes shared startup effects; retain one admitted context per child and require restart for settings changes. Only advertise implemented capabilities. Keep wire DTOs independent of internal events; one nonblocking ordered writer, bounded queue and absolute output deadlines. Startup stays cancellable off the protocol loop; cleanup wait is separate from output draining. Transport failure skips stderr diagnostics so a stalled stderr cannot delay exit.
- Local-agent attachment holds writer/active leases through asynchronous operations and MCP cleanup. Create stays lazy; exact open never falls back. Preserve recorded cwd and delegated task ceiling. `sessions/chat.rs` projects presentation only; provider replay stays in `context/`.
- Local-agent turns use the full runner with worker-owned runtime/leases. Separate admission, required-input acknowledgement, authoritative message reconciliation and terminal durability. Bound critical delivery and accepted content; best-effort deltas may drop, authoritative content must fail visibly. Approvals remain run-scoped, first-reply-wins and default-deny. Usage persistence lives in `sessions/usage_recorder.rs`, shared with terminal workers. Neutral history accepts reasoning summaries only with explicit provider provenance.
- `--update` runs standalone before TTY/config/provider/session initialization. TUI restart handoffs hold restart data only; update/restart follows terminal cleanup, app drop, writer-lease release and Herdr release.
- `parse_slash_command` distinguishes empty input, ordinary prompts, built-ins and unknown slash commands. Keep names/descriptions with registry entries; no caller-specific grammars.
- `/settings` is parsed here; drafts live in `tui/settings_editor.rs`, writes in `config/settings/editor.rs`. `/models` is retired (availability lives in Settings → Models) and stays out of registry/help/autocomplete. `/model` selects cached models only; never refresh catalogs during selection.
- Distinguish logout that removed credentials from missing entries. `commands/rewind.rs` only tests argument parsing. Command messages are local status, never provider conversation items.

## Hooks

- Phases: `before_tool`, `after_tool`, `after_assistant`, `after_reasoning`. Failure policies ignore/warn/block/fail; block applies only before tools; preserve `target_ran` for post-target failures.
- Inject stdout only as parsed `context_items` with user-role content under byte limits, never arbitrary stdout. Execute through tool cwd preflight and shared platform-shell spawning; hook runtime owns bounded pipes and cleanup.
- Payload-ref files stay under the canonical session root with protected permissions. Affected paths keep separate count/length limits and write-symlink rejection. Redact lifecycle/context-injection records before persistence.
- Hook tests under `hooks/runtime/tests/` separate payloads, provider-context injection, execution/cleanup and activity delivery.

## LSP

- LSP uses Content-Length framing, unlike MCP newline-delimited stdio. Keep waits and cancellation in the blocking client path, never the UI thread; shutdown must release child processes.
- Versioned diagnostics must meet the requested document version; unversioned ones must arrive after synchronization started. Inject only through existing count/byte limits and the redaction formatter. Unavailable servers are not clean diagnostic checks; preserve idle shutdown and repeated-failure disabling. Diagnostics never expand editing-tool file access.

## Output and rendering

- `OutputEvent` is not a session record or provider request. Keep `StreamingRedactor` state across deltas (secrets span chunks); flush at hard boundaries before non-stream rows. Redaction differs from terminal-control sanitization; sanitize untrusted display text before styling. Status labels belong in `output/tool_summary.rs`.
- `rendering/` returns `DisplayLine`/`DisplaySpan` with `DisplayRole`, never terminal colors; callers own layout, byte limits, redaction and wrapping. Syntax assets load lazily via `OnceLock`; highlighting caps at 400 lines / 64 KiB with fallback roles. Diff rendering classifies file headers before added/removed lines and never applies patches.

## Shell

- `ShellState` holds shared active runtime state despite its name; it is not a REPL. `spawn_platform_shell` pipes output and creates a Unix process group but does not enforce cwd preflight, pipe limits, timeouts, cancellation or cleanup; callers do. `ShellEnvPolicy::Sanitized` skips startup profiles.
- MCP/LSP share `ChildPipeWriter`: nonblocking stdin, serialized writes, deadline/cancellation checks. Reuse request deadlines; add no writer threads/queues.

## Instruction loading

`instructions.rs` owns startup source order and budgets; `instructions/subdir.rs` owns touched-path discovery.

- Load user `AGENTS.md`, explicit project-root `AGENTS.md`, then configured Markdown paths in listed order. Do not scan arbitrary ancestors or automatically load `CLAUDE.md`.
- Configured entries must be absolute `.md` paths; errors retain the indexed setting name. Startup limits are 256 KiB per file and 1 MiB combined. Missing optional guides are ignored; other startup read failures propagate.
- Touched-path discovery walks nearest-first, excluding the root guide and already-loaded canonical paths. An in-root link is allowed only when its target stays inside the root; do not substitute the stricter skill/profile symlink policy. Local guides cap at 256 KiB; return diagnostics alongside loaded guides. Discovery never executes text or writes memory files.

## Skill discovery

`skills.rs` discovers descriptors; skill/reference reads belong to `tools/skill.rs`.

- Scan `SKILL.md` in a skill directory or one grouping directory below the root. Collision priority: repository `.agents/skills`, configured additional roots (absolute, listed order, later replaces earlier), `$MC_HOME/skills`, then legacy `~/.agents/skills`. Names come from containing directories, not frontmatter `name`.
- Reject non-regular descriptors, including symlinked `SKILL.md`; do not recurse through symlink directories. Descriptor reads cap at 1 MiB; failures stay per-path diagnostics. Output stays in deterministic `BTreeMap` order.
- Frontmatter is flat key/value parsing, not YAML; preserve CRLF, quoting and malformed-marker diagnostics. `filter_enabled_skills` removes disabled names; discovery is not an opt-in list and never relaxes reference containment.

## Offline tool-output measurement

`tool_output_measurement.rs` owns reports and aggregation; private `tool_output_measurement/scanner.rs` owns discovery and held-handle stability; `tool_output_measurement/codecs.rs` owns extraction and candidate selection.

- Discover active primary and direct subagent sessions only. Open relative to held directory handles without following symlinks; preserve open- and scan-time signature checks rather than reopening paths. Select by newest modification time, then path, within file/byte/line limits.
- Tool results need valid identity/success fields and exactly one text field: `content` or legacy `output`. Compare candidates in the same Codex Responses-style item; estimates are local token counts, not billing.
- JSON minification removes whitespace outside strings without reserializing. Select only a unique candidate strictly smaller than baseline. These helpers are neither public API nor a live compression path.

## Profiling harness

`test_support/profile_harness/` separates path search (`find.rs`), content search, CPU workloads and rendering; `mixed.rs` and `scroll.rs` reuse render helpers. Exact diagnostic names live in `../docs/features/ignored-tests.md` and `.github/workflows/ignored-diagnostics.yml` at repository root. No guides belong in test directories.
