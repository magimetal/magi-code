# Root Agent Guidance Customizations

## Binary and public surface

- The crate builds and ships one CLI binary: `magi-code` via `src/bin/magi-code.rs`.
- Do not describe `mc` as an in-repo binary or recommend running Cargo against an `mc` bin target; users who want `mc` may define an external shell alias to `magi-code`.
- Keep root AGENTS guidance aligned with `Cargo.toml` and README when binary targets or user-facing commands change.
- Preserve `run_from_env()` as the supported binary entrypoint and keep `src/lib.rs` public modules/reexports covered by `tests/foundation.rs`.
- Do not add public crate exports without integration-test or external import evidence.

## Runtime and persistence invariants

- Runtime stays blocking/synchronous unless an accepted ADR changes architecture.
- Preserve provider stream order, tool-call continuation order, cancellation semantics, and duplicate tool-call suppression.
- Session, context, settings, auth, model-cache, and hook writes must use `persistence::atomic_write*` where durable writes are required.
- Do not serialize TUI display state, focus, layout, modal, scroll, toast, or render-only fields into JSONL sessions or provider payloads.
- Keep session replay, cache keys, title metadata, and JSONL payload formats behavior-preserving during source-structure work.

## CLI, commands, and auth

- CLI owns Clap/env/settings/auth/session mode selection and routes into print, shell, or TUI execution. Runtime provider/session/tool semantics stay in their source modules.
- User-visible flags, slash-command behavior, auth flow changes, update flow, output, sessions, prompts, skills, and limits need README and focused test coverage.
- Preserve script-safe print output; do not add status chatter to machine-readable paths.
- Keep `CommandRegistry` as slash-command catalogue; do not bypass it for CLI/TUI parity.
- `--update` remains standalone and must not consume provider/session/model/API-key inputs.
- Do not route `OPENAI_API_KEY`, `MC_API_KEY`, or `--api-key` into `openai-codex`; Codex uses provider-keyed OAuth only.
- Do not route provider credentials into install/update credentials.

## Config and provider boundaries

- `settings.json` stores non-secret configuration only; credentials belong in `auth.json` or provider-specific environment variables.
- Preserve `MC_HOME` path selection before settings reads, provider-keyed auth records, auth symlink/owner protections, and unknown top-level settings preservation.
- Custom providers default to `{base}/chat/completions`; `use_responses_endpoint: true` targets `{base}/responses`; model catalog stays `{base}/models`.
- Custom providers read only configured `api_key_env_var`; no global credential fallback.
- Provider transports stay separate: `openai-codex` OAuth/ChatGPT backend vs configured OpenAI-compatible custom providers.
- Do not log, fixture, snapshot, document, or echo bearer headers, OAuth tokens, refresh tokens, auth codes, account ids, API keys, or credential-bearing bodies.

## Tools, shell, hooks, and subagents

- Scope every filesystem tool operation to runtime cwd/root before disk access; do not widen absolute-path, symlink, parent-directory, or child-cwd handling without focused safety coverage.
- File mutation tools use shared mutation locks and exact replacement semantics; do not bypass atomic writes.
- Bash execution must keep cwd preflight, timeout handling, process-tree termination, bounded output capture, and `bash`/`shell` alias behavior intact.
- `ffgrep` stays cwd-scoped with ripgrep fallback, scan limits, binary/unreadable-file skips, context ordering, and truncation metadata.
- Skill reads are limited to discovered skill/reference files; unknown skill names must not become arbitrary paths.
- Hooks are local before/after wrappers; provider-visible tool results must not include hook diagnostics or raw hook payloads.
- Parallel subagent dispatch remains bounded and explicit; do not route around `ToolDispatchContext` or child cwd safety.

## Rendering and TUI boundaries

- Rendering is presentation-only: project visible text into deterministic styled/diff/markup lines without changing runtime state or provider/session semantics.
- Redaction must happen before text becomes user-visible metadata, transcript output, rendered content, or tool/activity previews.
- Preserve syntax highlighting bounds, diff classification roles, markdown/plain projection behavior, and testable deterministic output.
- `MissionControlState` is display-only. Provider, session, and tool semantics remain in shared runtime modules.
- TUI critical events must not be lossy: user prompt, assistant final, tool lifecycle/result, errors, `Done`, model/login/logout/skills/session/system-prompt results, and run-finished status.
- Preview deltas may drop; final events must reconstruct readable state. Keep provider work on existing blocking worker/thread/channel path.
- TUI channel capacity stays bounded at 1024; do not increase event buffers, drain loops, subagent limits, or nesting for structural cleanup.

## Documentation and source-structure migration

- Governance docs use PRD/ADR status plus README/source/tests as shipped truth; `docs/plans` are sequencing evidence only.
- PRD/ADR status changes require body and README index agreement, with cross-links when product scope and architecture decision cover same work.
- Keep root `AGENTS.md` and root `AGENTS_CUSTOM.MD` as the sole repository guidance files. Do not recreate nested AGENTS or AGENTS_CUSTOM files; older `docs/plans/**` references to nested guidance are historical and superseded by root guidance.
- During source moves, prefer move-only/import-only diffs, no behavior edits, no cleanup mixed with structure, and no source movement before the phase that schedules it.
- Preserve source-structure hot-path assumptions: blocking runtime stays sync, provider stream/tool continuation order unchanged, TUI channel bounded at 1024, rendering presentation-only, and atomic writes unchanged.
