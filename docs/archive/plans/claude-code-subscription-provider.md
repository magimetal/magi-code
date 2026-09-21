# Claude Code Subscription Provider Implementation Plan

## Objective

Add a separate, opt-in `claude-code` provider path that drives the official Claude Code CLI in headless print mode, so users with Claude Code subscription auth can use magi-code without routing through the first-class Anthropic API-key provider or Anthropic API billing.

## Evidence Snapshot

- **Observed:** `src/providers/mod.rs` now exposes first-class `anthropic` API-key support; that path must stay separate from subscription-backed Claude Code usage.
- **Observed:** `src/agent/runner.rs::provider_from_selection` is the provider construction seam for Codex, Anthropic, and custom providers.
- **Observed:** `src/providers/openai.rs::Provider` only requires `stream` / `stream_cancellable`, so a subprocess-backed provider can emit normalized `ProviderEvent` values without using HTTP transport.
- **Observed:** `src/providers/request.rs::ProviderRequest` carries ordered conversation items, tool mode, thinking level, prompt cache key, and semantic-progress timeout.
- **Observed:** `src/providers/stream.rs::ProviderEvent` is the runtime contract consumed by `src/agent/provider_stream.rs`: text deltas, tool calls, response items, usage, and done.
- **Observed:** `src/tools/process.rs` has process-group cleanup and bounded pipe helpers; `src/tools/browser.rs` and `src/shell/runtime.rs` show subprocess patterns, but Claude Code should use direct `Command::new("claude")`, not a shell.
- **Observed:** `src/config/auth.rs` currently supports `anthropic` only as API-key auth and custom providers as OpenAI-compatible transports.
- **Observed:** `docs/features/provider-authentication.md` explicitly documents that `anthropic` uses API credits and is not Claude Code subscription auth.
- **Inferred:** Initial `claude-code` provider should be text-streaming only. Claude Code CLI does not accept magi-code tool schemas as provider function calls, and letting a nested agent execute tools would bypass magi-code tool lifecycle/permissions.
- **Unknown:** Exact installed Claude Code `stream-json` event variants can vary by CLI version. Parser tests need fixtures from supported shapes and fail-closed handling for unknown permission/tool events.

## Scope Boundaries

### In scope

- First-class provider id `claude-code`.
- Local subprocess bridge using `claude -p --output-format stream-json --verbose --include-partial-messages`.
- User-managed Claude Code auth through installed Claude Code login or `CLAUDE_CODE_OAUTH_TOKEN` inherited by child process.
- Explicit prevention of accidental Anthropic API-key billing by never resolving `ANTHROPIC_API_KEY` for `claude-code` and removing it from child process environment.
- Streaming stdout JSON Lines parser that maps assistant text and final result into `ProviderEvent` values.
- Cancellation/timeout cleanup for Claude Code child process.
- Docs/tests for provider selection, auth semantics, billing warnings, stream parsing, subprocess cleanup, and model selection.

### Out of scope

- Scraping Claude credential files.
- Reusing or merging `anthropic` API-key provider internals.
- Passing `ANTHROPIC_API_KEY` to Claude Code subscription mode.
- TypeScript sidecar / Agent SDK bridge in first implementation.
- Mapping Claude Code internal tool calls to magi-code `ToolCall` events.
- Enabling Claude Code to edit/read/run commands as nested tool executor.
- Live subscription smoke tests in default test suite.

## Provider Contract

- Provider id: `claude-code`.
- Default model: `sonnet` unless user selects another Claude Code CLI-supported alias/model.
- Auth in magi-code: `ProviderCredential::NoAuth`; Claude Code owns auth externally.
- Child env retained for normal user environment, except API-key billing env vars are removed before spawn:
  - remove `ANTHROPIC_API_KEY`
  - remove `ANTHROPIC_AUTH_TOKEN` if present
  - remove `OPENAI_API_KEY`
  - remove `MC_API_KEY`
  - keep `CLAUDE_CODE_OAUTH_TOKEN` without reading/logging value
- Command shape:
  ```text
  claude -p --output-format stream-json --verbose --include-partial-messages --model <model>
  ```
- Prompt transport: write composed prompt to child stdin, not argv, to avoid process-list leakage and argv-length failures.
- Working directory: child `current_dir` equals magi-code run cwd; never shell-expand paths.
- Tools: first implementation disables/does not advertise magi-code tools to Claude Code provider. Claude Code tool/permission events fail closed with actionable diagnostic instead of executing outside magi-code lifecycle.

## Touched Files

- `src/providers/mod.rs`: provider constants/module export.
- `src/providers/claude_code.rs`: new subprocess provider, prompt rendering, JSON Lines parser, tests.
- `src/providers/request.rs`: provider-aware default model helper if kept near selection logic.
- `src/config/auth.rs`: `claude-code` no-auth support and API-key rejection tests.
- `src/config/mod.rs`: missing/setup diagnostics and provider-aware defaults if housed there.
- `src/agent/runner.rs`: provider construction with cwd, built-in provider routing, main/subagent closure updates.
- `src/subagents/mod.rs`: provider override resolver cwd parameter and child cwd pass-through.
- `src/compaction.rs`: provider-aware model default for inherited compaction config.
- `src/sessions/titles.rs`: cwd-aware provider construction call site.
- `src/model_catalog.rs`: static `claude-code` model entries and `/model` switching support.
- `src/tools/process.rs`: reuse only; edit only if streaming runner needs a small shared helper.
- `src/login.rs`: setup-only status/list copy if product UX includes `claude-code` in login list.
- `README.md`, `docs/features/provider-authentication.md`: setup, billing, security, limitations.
- `tests/` or colocated module tests: only if existing style requires integration coverage outside source modules.

## Implementation Tasks

### 1. Add provider identity and model default

- **What:** Add first-class Claude Code provider constants and provider module skeleton.
- **Where:** `src/providers/mod.rs`, new `src/providers/claude_code.rs`, `src/providers/request.rs` or `src/config/mod.rs` for a provider-aware `default_model_for_provider(provider)` helper, `src/compaction.rs::active_compaction_defaults` for inherited compaction defaults.
- **Why:** Stable provider identity prevents subscription auth from being confused with `anthropic` API-key billing.
- **Acceptance criteria:**
  - `CLAUDE_CODE_PROVIDER == "claude-code"` exported.
  - `DEFAULT_CLAUDE_CODE_MODEL == "sonnet"` exported.
  - Provider selection uses `sonnet` when provider is `claude-code` and no explicit model is configured.
  - The same provider-aware default helper is used by `ProviderSelection::from_config` and `src/compaction.rs::active_compaction_defaults`, so compaction does not inherit `gpt-5.5` under `claude-code`.
  - Existing `anthropic` provider id/default behavior remains unchanged.
- **Guardrails:**
  - Do not rename `ANTHROPIC_PROVIDER`.
  - Do not treat `claude-code` as custom OpenAI-compatible provider.
  - Do not add dependencies.
- **Verification:**
  - `cargo test provider_selection`
  - `cargo test claude_code_provider_selection_defaults_to_sonnet`
  - `cargo test claude_code_compaction_inherits_sonnet_default`

### 2. Wire auth as user-managed, no secret storage

- **What:** Mark `claude-code` ready without magi-code-owned credentials and add provider-specific missing/setup guidance.
- **Where:** `src/config/auth.rs`, `src/config/mod.rs`, `src/login.rs`, `docs/features/provider-authentication.md`, `README.md`.
- **Why:** Claude Code subscription auth must remain owned by Claude Code CLI; magi-code must not scrape/store/relabel credentials.
- **Acceptance criteria:**
  - `ProviderCredential::NoAuth` is supported for `claude-code`.
  - `resolve_provider_credential("claude-code", ...)` returns `Some(NoAuth)` and ignores `ANTHROPIC_API_KEY`, `OPENAI_API_KEY`, `MC_API_KEY`, and deprecated `--api-key`.
  - `/login` provider list either omits `claude-code` or shows setup-only status: install/login with Claude Code; no local secret write.
  - Missing-provider diagnostics for `claude-code` say install Claude Code and run Claude Code login or set `CLAUDE_CODE_OAUTH_TOKEN`; they do not mention Anthropic API keys.
  - Tests prove no API-key credential can become auth for `claude-code`.
- **Guardrails:**
  - Never read `~/.claude`, Claude Code config files, OAuth token files, browser cookies, keychains, or npm package internals.
  - Never persist `CLAUDE_CODE_OAUTH_TOKEN`.
  - Never log env var values.
- **Verification:**
  - `cargo test claude_code_auth`
  - `cargo test provider_authentication`

### 3. Pass run cwd into provider construction

- **What:** Give subprocess-backed provider access to the active run cwd, including child-task cwd for subagent profile overrides.
- **Where:** `src/agent/runner.rs::provider_from_selection`, call sites in `src/agent/runner.rs`, `src/compaction.rs`, `src/sessions/titles.rs`, and `src/subagents/mod.rs::{SubagentProviderResolver, SubagentProviderOverride}`.
- **Why:** Claude Code must run from the user’s selected project cwd, not `MC_HOME` or process startup cwd.
- **Acceptance criteria:**
  - `provider_from_selection` or a small wrapper accepts `cwd: &Path` for providers that need subprocess cwd.
  - `src/subagents/mod.rs::SubagentProviderResolver` accepts `(&ProviderSelection, &Path)` instead of only `&ProviderSelection`.
  - Main agent, title generation, compaction, and subagent provider overrides pass the correct cwd.
  - Subagent profile provider overrides pass the resolved child task cwd, not always parent cwd.
  - Existing HTTP providers ignore cwd with no behavior change.
  - Tests assert `ClaudeCodeProvider` receives configured cwd.
- **Guardrails:**
  - Do not widen cwd/root access.
  - Do not use shell invocation to change directory.
  - Do not serialize cwd-only provider runtime state into sessions.
- **Verification:**
  - `cargo test provider_from_selection_constructs_claude_code_provider_with_cwd`
  - `cargo test subagent_provider_override_constructs_claude_code_with_child_cwd`

### 4. Implement subprocess runner with cancellation and bounded diagnostics

- **What:** Create direct Claude Code child process runner used by `ClaudeCodeProvider`.
- **Where:** `src/providers/claude_code.rs`, reuse `src/tools/process.rs::{terminate_child_tree_and_wait, spawn_bounded_pipe_reader, recv_pipe_reader_with_timeout}` where compatible.
- **Why:** Provider must stream live output, clean up on cancellation, and bound stderr/error payloads.
- **Acceptance criteria:**
  - Spawns `Command::new("claude")` directly with `stdin`, `stdout`, and `stderr` piped.
  - Uses `.current_dir(cwd)`.
  - On Unix, puts child in new process group before spawn.
  - Writes composed prompt to stdin and closes stdin.
  - Reads stdout incrementally line-by-line for streaming; does not wait for full process output before emitting text.
  - Reads stderr with bounded buffer and redacts sensitive text before diagnostics.
  - On cancellation, kills child process tree/group and returns cancellation error promptly.
  - Non-zero exit returns bounded redacted diagnostic including exit status and stderr snippet.
  - Missing `claude` binary returns actionable error: install Claude Code CLI and login externally.
- **Guardrails:**
  - Do not call `/bin/bash -lc claude ...`.
  - Do not pass user prompt as command-line argument.
  - Do not inherit `ANTHROPIC_API_KEY`, `ANTHROPIC_AUTH_TOKEN`, `OPENAI_API_KEY`, or `MC_API_KEY` into child.
  - Do not use `--dangerously-skip-permissions`.
- **Verification:**
  - `cargo test claude_code_spawn_builds_expected_command`
  - `cargo test claude_code_spawn_writes_prompt_to_stdin`
  - `cargo test claude_code_spawn_removes_api_key_env_vars`
  - `cargo test claude_code_cancellation_kills_child_process_group`
  - `cargo test claude_code_nonzero_exit_reports_bounded_redacted_stderr`

### 5. Compose provider prompt from normalized conversation

- **What:** Flatten `ProviderRequest` into a Claude Code print-mode prompt without exposing magi-code tool schemas.
- **Where:** `src/providers/claude_code.rs`, reuse `src/providers/openai.rs::response_instructions` only if visibility remains crate-private and semantics fit.
- **Why:** Claude Code CLI print mode receives one prompt over stdin, while magi-code runtime stores structured conversation items.
- **Acceptance criteria:**
  - System messages become a clear `System instructions:` section.
  - User/assistant history is rendered in order with explicit role labels.
  - `ProviderConversationItem::ToolResult` and canonical function-call response items are rendered as inert transcript context, not executable tool requests.
  - `request.tools_enabled()` does not cause tool schema injection for `claude-code`.
  - Prompt cache keys, OpenAI reasoning fields, Anthropic Messages fields, and Codex headers are omitted.
  - Output is deterministic for tests.
- **Guardrails:**
  - Do not ask Claude Code to call magi-code tools in JSON.
  - Do not include secrets from auth/env in prompt.
  - Do not create a new session schema.
- **Verification:**
  - `cargo test claude_code_prompt_renders_system_and_history_in_order`
  - `cargo test claude_code_prompt_renders_tool_results_as_inert_context`
  - `cargo test claude_code_prompt_omits_tool_schema`

### 6. Parse `stream-json` stdout into provider events

- **What:** Parse Claude Code JSON Lines stream and emit normalized provider events.
- **Where:** `src/providers/claude_code.rs`; optional `src/providers/claude_code_stream.rs` if parser grows.
- **Why:** Agent runtime already consumes `ProviderEvent`; CLI-specific event shapes must stay inside provider layer.
- **Acceptance criteria:**
  - Buffers stdout by line and parses each line as JSON.
  - Emits `ProviderEvent::TextDelta` for partial assistant text events, including known shape `{"type":"stream_event","event":{"delta":{"type":"text_delta","text":"..."}}}`.
  - Handles full assistant message events by emitting text only if partial deltas did not already emit that content.
  - Emits `ProviderEvent::Usage` or `UsagePartial` only when Claude Code result/stream event includes parseable token usage; otherwise omits usage.
  - Emits exactly one `ProviderEvent::Done` on final successful `result` event or equivalent terminal event.
  - If final result marks error, returns provider error with bounded redacted message.
  - If EOF occurs before terminal result, fails closed with missing stream completion.
  - Permission/tool-use events are not executed; parser returns clear error explaining that `claude-code` provider is text-only in this phase.
  - Malformed JSON line reports bounded redacted snippet.
- **Guardrails:**
  - Do not emit `Done` on first text delta.
  - Do not parse unbounded line/event buffers.
  - Do not map Claude Code internal tools to magi-code `ToolCall` until a separate design exists.
- **Verification:**
  - `cargo test claude_code_stream_parser_emits_text_and_done`
  - `cargo test claude_code_stream_parser_handles_result_usage_when_present`
  - `cargo test claude_code_stream_parser_errors_on_permission_event`
  - `cargo test claude_code_stream_parser_errors_on_clean_eof_before_result`
  - `cargo test claude_code_stream_parser_rejects_oversized_line`

### 7. Wire runtime provider selection

- **What:** Construct `ClaudeCodeProvider` from selected provider/model.
- **Where:** `src/agent/runner.rs::{supported_custom_provider, provider_from_selection}`, `src/providers/mod.rs` exports.
- **Why:** Users need `magi-code --provider claude-code --model sonnet --print ...` to select this path explicitly.
- **Acceptance criteria:**
  - `supported_custom_provider` recognizes `claude-code` as built-in, not custom.
  - `provider_from_selection` returns `Arc<ClaudeCodeProvider>` for `claude-code` + `NoAuth`.
  - `claude-code` rejects `ApiKey` and `OAuth` credentials if somehow configured.
  - Existing `openai-codex`, `anthropic`, and custom-provider selection tests still pass.
- **Guardrails:**
  - Do not route `CLAUDE_CODE_OAUTH_TOKEN` into `anthropic` or `openai-codex`.
  - Do not route Anthropic/OpenAI API keys into `claude-code`.
- **Verification:**
  - `cargo test provider_from_selection_constructs_claude_code_provider`
  - `cargo test claude_code_rejects_api_key_and_oauth_credentials`
  - `cargo test anthropic_does_not_use_claude_code_oauth_token`

### 8. Add static model catalog entries and `/model` support

- **What:** Expose Claude Code models without live API discovery.
- **Where:** `src/model_catalog.rs`, docs using `/model`, model usage help.
- **Why:** Claude Code CLI model support is local/CLI-managed; magi-code should not call Anthropic model APIs or require API-key auth for this provider.
- **Acceptance criteria:**
  - Aggregated catalog includes static `claude-code/sonnet`, `claude-code/opus`, and `claude-code/fable` entries.
  - Static entries are clearly marked provider-local aliases if model catalog supports labels/metadata.
  - Missing Claude Code install/auth does not block catalog rendering.
  - `/model claude-code/sonnet` persists selected provider/model.
  - Model catalog cache does not store secrets and does not write live Claude Code auth state.
- **Guardrails:**
  - Do not call `https://api.anthropic.com/v1/models` for `claude-code`.
  - Do not use `ANTHROPIC_API_KEY` for catalog discovery.
  - Do not shell out to `claude` during catalog listing unless explicitly accepted later; keep catalog deterministic.
- **Verification:**
  - `cargo test aggregated_catalog_includes_claude_code_static_models`
  - `cargo test switch_model_accepts_claude_code_static_model`
  - `cargo test model_usage_mentions_claude_code`

### 9. Document security, billing, and limitations

- **What:** Update user-facing docs for setup and safe semantics.
- **Where:** `README.md`, `docs/features/provider-authentication.md`, provider/model feature docs if present.
- **Why:** Users must understand this is subscription-backed Claude Code CLI usage, not Anthropic API-key usage.
- **Acceptance criteria:**
  - Docs show example:
    ```sh
    claude auth login
    magi-code --provider claude-code --model sonnet --print "Reply with only: ok"
    ```
  - Docs mention optional `CLAUDE_CODE_OAUTH_TOKEN` is inherited but never stored/read by magi-code.
  - Docs warn `ANTHROPIC_API_KEY` is ignored/removed for `claude-code` to avoid API billing.
  - Docs state `anthropic` remains API-key/API-credit provider.
  - Docs state `claude-code` first implementation is text-only and does not use magi-code tool calling or nested Claude Code tool execution.
  - Docs mark provider experimental/local opt-in and note public subscription automation may require Anthropic approval.
- **Guardrails:**
  - Do not include real tokens, account ids, command output containing secrets, or credential file paths beyond generic names.
  - Do not claim Anthropic approval.
- **Verification:**
  - `rg "claude-code|Claude Code" README.md docs/features/provider-authentication.md`
  - `rg "ANTHROPIC_API_KEY" README.md docs/features/provider-authentication.md`

### 10. Add focused tests and full verification pass

- **What:** Cover parser, spawn, auth, selection, catalog, docs, and no-regression behavior.
- **Where:** Unit tests near `src/providers/claude_code.rs`, existing `src/config/auth.rs`, `src/agent/runner.rs`, `src/model_catalog.rs`, and docs checks where project style allows.
- **Why:** Provider touches process execution and auth boundaries; regression needs proof without live credentials.
- **Acceptance criteria:**
  - Default tests use fake `claude` executable/scripts and fixture JSON Lines only.
  - No test requires real Claude Code install, real subscription, network, or credentials.
  - Tests assert child env removes Anthropic API-key variables.
  - Tests assert cancellation terminates process groups/child promptly.
  - Tests assert existing Anthropic API provider still uses `ANTHROPIC_API_KEY` only in `anthropic` path.
- **Guardrails:**
  - Do not snapshot secrets or full environment dumps.
  - Do not make live smoke part of default suite.
- **Verification:**
  - `cargo fmt --check`
  - `cargo test claude_code`
  - `cargo test provider_selection`
  - `cargo test model_catalog`
  - `cargo test provider_authentication`
  - `cargo test --quiet`
  - `cargo clippy --all-targets --all-features -- -D warnings`

## Acceptance Criteria

- `magi-code --provider claude-code --model sonnet --print "Reply with only: ok"` runs through local Claude Code CLI when installed/authenticated.
- `claude-code` does not use or forward `ANTHROPIC_API_KEY`, `OPENAI_API_KEY`, `MC_API_KEY`, or deprecated `--api-key`.
- `CLAUDE_CODE_OAUTH_TOKEN` can be inherited by child process without magi-code reading/storing/logging it.
- `anthropic` API-key provider remains unchanged and separate.
- Streaming text appears incrementally through existing output path.
- Cancellation kills Claude Code child process and descendants.
- Claude Code permission/tool events fail closed in first implementation.
- Docs clearly explain billing/auth differences and experimental limitations.
- Default verification passes without live credentials or network.

## Risks / Unknowns

- **Unknown:** Claude Code `stream-json` schemas may change by CLI version. Mitigation: parser accepts known minimal shapes, fixture tests lock behavior, unknown terminal/tool/permission events fail with bounded diagnostic.
- **Risk:** Claude Code may attempt its own tools in print mode. Mitigation: do not use `--dangerously-skip-permissions`, keep provider text-only, fail closed on permission/tool events, document limitation.
- **Risk:** Removing `ANTHROPIC_API_KEY` may surprise users expecting API-key Claude Code usage. Mitigation: provider name/docs define subscription mode; API-key usage belongs to `anthropic`.
- **Risk:** Provider construction currently lacks cwd. Mitigation: thread cwd through provider construction with narrow signature change and tests at all call sites.
- **Risk:** Public subscription-backed automation may require Anthropic approval. Mitigation: mark local opt-in/experimental and do not claim approved commercial integration.

## Future Option

If text-only subprocess bridge proves useful but tool support is required, create a separate ADR/RFC for an official Claude Agent SDK sidecar or native protocol bridge. That future work must define tool permission ownership, session mapping, schema stability, and Anthropic approval posture before implementation.
