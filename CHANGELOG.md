# Changelog

All notable changes to this project will be documented in this file.

This project follows the spirit of [Keep a Changelog](https://keepachangelog.com/en/1.1.0/) with grouped `Added`, `Changed`, `Fixed`, and `Documentation` sections.

## [Unreleased]

## [0.122.1] - 2027-01-01

### Added

- Added Blood, a built-in dark red theme available from `/theme` or `--theme blood`. All themes now use text colors for unfocused diff and session titles, sign-in field labels, and panel close controls, without changing focused labels or borders (#999).

### Changed

- Offer MCP 2025-11-25 and continue to accept 2025-06-18 and 2025-03-26 (#996).
- Stored MCP OAuth sign-ins may need renewal after a confirmed resource, issuer or token endpoint change. If discovery is incomplete, try again before signing in again. Unconfigured private sign-in addresses are refused (#996).

### Fixed

- Keep resource links alongside other MCP tool output. Show links as text without fetching them (#996).
- Keep usable MCP tools when another tool has an unusable name or requires tasks. Dotted and long tool names receive stable aliases that show the original name in descriptions and diagnostics (#996).
- Cancel or time out an MCP request without closing the server for other calls. Give local servers a chance to exit when stdin closes (#996).
- Resume interrupted MCP HTTP event streams independently, using each stream’s cursor and server-provided retry delay (#996).
- Replace expired MCP HTTP sessions and rediscover their tools without automatically repeating a call that may have run. A server that returns 404 for the optional notification stream can still serve tools over POST (#996).
- Check MCP tool schemas offline, using JSON Schema 2020-12 by default. Schemas outside the bounded local checks leave tools and results available and identify unchecked content. A confirmed schema mismatch omits only the structured value, without changing result status (#996).

- Accept an MCP OAuth resource on the same origin at the configured path or a parent path (D67, an exception to RFC 9728 exact matching) (#996).

- Discover MCP OAuth metadata in challenge and well-known order, honor configured or advertised scopes, and explain how to sign in again after an insufficient-scope response. Bind refresh to the stored resource and token endpoint (#996).

- Pasted MCP OAuth callbacks must include the complete loopback address and state; a bare authorization code is no longer accepted (#996).

- Warn and continue using S256 when MCP OAuth metadata omits PKCE methods (D66, an exception to MCP authorization). Still refuse an explicit list without S256 (#996).

- Keep MCP OAuth refresh tokens when a short command exits during a refresh, and keep configured sign-ins working when an optional discovery probe fails (#996).

## [0.122.0] - 2026-12-31

### Added

- Local clients of `magi-code serve --stdio` can now start work that no person typed, such as a timer or an external event. The optional `service.turns` capability runs it in a separate saved work context, so the open conversation, its model selection and the session list do not change. The model and saved history see the input as host-started, never as something the user said or approved. Clients give each attempt a key: a repeated key never runs twice, and a lookup shows what is known after a crash or lost reply. If work stops early, the next run in that context sees the saved tool results and a note that the work did not finish, so it does not read the old input as a new request. Antigravity models keep their own history and get only the new input. Clients that do not request the capability see no change (#992).

### Fixed

- Tool results are no longer lost when a provider reuses tool call IDs in later turns or sends none. Before, later requests could leave out the newer result, or both the call and its result. Completion reviews could also match a result with the wrong arguments. Saved sessions already contain the results, so existing conversations recover on their next turn (#992).
- Chat Completions requests now keep parallel tool calls in one assistant message, with their results directly after it. Before, project instructions that arrived between the results, or an interrupted turn, could make strict servers refuse the request and every later one (#992).
- Chat Completions servers that repeat a tool call's ID or name as blank text in later chunks now work. Before, the tool could run with empty arguments or the turn could fail (#992).
- Responses servers that change the ID of a tool call item when the call is finished, or send blank item IDs for parallel calls, now work. Before, the turn failed (#992).
- Responses servers that leave out the arguments when they repeat a finished tool call now work. Before, the tool could run with empty arguments or not at all (#992).
- Chat Completions servers that use the older `function_call` field now work when they end the response with the reason `function_call`, or send the field without content. Before, the call did not run, the turn could fail, or magi-code sent an unnecessary extra request (#992).
- A provider response that contains a tool call with a blank or missing ID or without a name, a call whose ID, name or finished arguments change, or one ID for two calls, now fails before any of its tools run, and magi-code does not ask again automatically. Before, tools could run although later requests could not match their results or showed other arguments. Conversations that already contain such calls can continue (#992).
- Conversations continue when a provider's tool call IDs look like secrets. Saved sessions hide such IDs, and later requests sent the placeholder as the ID, so strict servers refused them. The saved results are now sent as notes instead, with the normal size limit and without internal session data (#992).
- A Responses tool call now runs only when the provider finished that call itself. A message or reasoning item, an announced call item that was never finished, a call item with the status `incomplete` or `in_progress`, argument events without a call item, or an item of another type that reuses the position or ID of a call now fail the response before any of its tools run, and magi-code does not ask again automatically. Before, such a response could run a tool that the provider never finished (#992).
- Parallel Responses tool calls without IDs now each run once with their own arguments when the completed response lists them in another order or leaves out some arguments. Before, one call could run twice and the other not at all. If the completed response could match several calls and the choice would change what runs, it now fails before any of its tools run, also for an item without IDs and arguments. Calls now run, and are saved, in stream order. Before, a completed response that left out the arguments of one call could make that call run after the others, while history kept the stream order (#992).
- A Chat Completions response that sends calls in more than one way (the `tool_calls` field, the older `function_call` field, or Gemma inline calls in its text) now fails before any of its tools run. Before, the same work could run twice (#992).
- A response that was cut off, filtered or paused (`length`, `content_filter`, any other Chat Completions finish reason except `stop`, `tool_calls` and `function_call`, Anthropic `max_tokens`, `model_context_window_exceeded`, `pause_turn`) now runs none of its tool calls, also if a later chunk or stop reason says otherwise. Unfinished arguments in such a response no longer fail it or start an automatic continuation, also when the cut arrives after them. A new tool call after the end of a response fails the response, also at the position of an empty entry or in Gemma inline text. An Anthropic refusal stays a refusal. Before, some of these calls ran (#992).
- A response that was cut off, filtered or paused now ends the turn without an automatic request, also when it holds only reasoning or text that says a tool will be used. This also holds when the stream breaks, sends a malformed frame or reports an error after the cut, also after a server's own finish reason such as `max_tokens`, and when completion review is on. Before, magi-code asked again, and the tools of the second response ran (#992).
- An Anthropic refusal now fails the turn and is never retried or continued. Before, a refusal after text or part of a tool call was continued automatically, and the run could complete, also when the stream breaks or reports an error after the refusal (#992).
- Anthropic tool calls with complete arguments that are not valid JSON, also while another block is still open, and tool blocks that are still open when a response completes without a cut, now fail the turn without an automatic request. Before, magi-code asked again, and the tools of the second response ran (#992).
- Several calls of the older `function_call` field without an ID in one turn now each run once. Each call gets its own generated ID, and so does each Gemma inline tool call. Before, the second call failed the turn as a repeated call (#992).
- When a Chat Completions response ends early while magi-code still holds back its text to find a reasoning part, that text now counts as received, as other text does. It is kept as partial output, and the automatic continuation includes it. Before, the text was lost (#992).
- Recovery after unfinished host work now withholds more text that may hold a secret. A redaction marker always withholds the text. A secret-like name keeps the text only when it is the whole text. Values next to a secret-like name in a name and value pair (with keys in any case) or an option list are hidden, and so is any value under a key that names a secret. This also applies to nested and repeatedly encoded JSON. Before, text such as a header with a redacted value followed by a comment that ended in `_token` could be sent with the rest of the secret. Some harmless text, such as a sentence about tokens, is now withheld too (#992).

## [0.121.0] - 2026-12-28

### Added

- The new `listen_audio` tool sends a local WAV or MP3 recording to an audio model and returns a text review. It is off until you choose an **Audio model** in `/settings` → **Control tools and access** → **Audio**. It works with a Codex subscription, an OpenAI key, or an OpenAI-compatible custom provider, including a server on your machine. `capabilities.tools.listen_audio` also sets the size limit and whether recordings outside the project are allowed, which is off by default (#991).

## [0.120.0] - 2026-12-23

### Fixed

- The bundled system prompt now links to the current documentation at <https://magi-code.app/docs/> instead of the 0.111.0 docs, so agents no longer read outdated settings guidance.

## [0.119.0] - 2026-12-22

### Changed

- magi-code is now open source under the GNU Affero General Public License, version 3 or later (`AGPL-3.0-or-later`), replacing Apache License 2.0 plus Commons Clause. You may use, modify, share, and sell it. If you distribute it, or let users interact with a modified version over a network, you must offer them the source under the same license. Versions through 0.118.0 keep their original terms.

## [0.118.0] - 2026-12-22

### Added

- Claude subscriptions now work on native Windows with the native Claude Code install (`claude.exe`), without WSL (#987).
- Tool-call hooks now list `edit` (and `hash_edit`) targets in `affected_paths` with `source: "request.input"`: `edit_target` for section paths, `move_target` for `MV` destinations, and `delete_target` for `REM` sections. Hooks no longer need to parse patch text to find these paths (#981).

### Fixed

- Tool-call hooks with `payload: "redacted"` now summarize `edit` patch text in `request.input`, as documented. Before, they received the raw patch. Use `affected_paths` for paths, or `payload: "full"` in trusted hooks that need the patch (#981).
- Claude subscription requests on macOS and Linux now stop promptly when the Claude CLI exits but a process it started keeps its output open. Before, they could wait about 5 minutes (#987).
- Upgrade the Code Mode JavaScript sandbox to `rquickjs` 0.15.0, which includes upstream QuickJS-NG fixes for memory-safety bugs that a script could trigger ([RUSTSEC-2026-0709](https://rustsec.org/advisories/RUSTSEC-2026-0709)).

## [0.117.1] - 2026-12-21

### Added

- `claude-subscription` catalog now always lists `claude-opus-5-6[1m]` and `claude-sonnet-5-6[1m]` (Claude Opus 5.6 and Claude Sonnet 5.6, extended context), even when models.dev omits them.

## [0.117.0] - 2026-12-21

### Added

- Native Windows support for `magi-code serve --stdio` over inherited pipes, using the same local-agent protocol as macOS and Linux.

### Changed

- On macOS and Linux, `session.list` inventory fingerprints now use the shared discovery file signature, which also includes inode change time. Expect one `stale_revision` for a continuation that spans the upgrade. A continuation also returns `stale_revision` when a session-directory entry changes only its inode change time (for example after `chmod`). Lock files still ignore renewal timestamps.

### Fixed

- `session.list` inventory passes now check the 2000 ms scan deadline between directory entries, as the protocol documents. Before, they checked only cancellation there.

## [0.116.1] - 2026-12-18

### Fixed

- `cargo install magi-code` builds on Windows again. 0.116.0 failed with `cannot find type SessionWriterBusy in module crate::sessions` because a Unix-only gate hid a type that all platforms use.

### Changed

- Windows builds no longer show compiler warnings for code that only Unix uses.

## [0.116.0] - 2026-12-15

### Added

- New read-only `session_history` tool. The agent can list this session's Progressive Session Maintenance summaries, newest first, and get the full saved record for one entry, including turns from before a compaction. Tool results keep their saved prompt-injection decision. The tool works directly and inside Code Mode, stays a direct tool in Code-mode Only, and turns off through `tools.disabled` or `code_mode.disabled`.

### Fixed

- Progressive Session Maintenance summaries of failed tool calls no longer copy error text that prompt-injection protection did not clear.

## [0.115.0] - 2026-12-15

### Added

- Code Mode cards show Jev decisions for inner tool calls: a count of allowed, approved, awaiting, denied, and blocked calls, plus rows that name calls Jev did not allow. Turn on **Hide allowed Code Mode decisions** to show the rows only when a call was not allowed.

### Changed

- Startup no longer moves `~/.mc` or `primary-agents/`. Move settings to `~/.magi-code/` and agent profiles to `agents/` under your config root. Move user skills from `~/.agents/skills/` to `skills/` under that root or add their absolute path to `knowledge.skills.additional_paths`. Repository skills still load.
- Removed `--api-key`. Use `/login` or your provider's API key environment variable.
- Model selection now reads `supports_reasoning` without falling back to `supports_reasoning_effort` in old catalogs.
- Code Mode inner calls no longer take `intent`. The outer `code_mode` intent covers them, `tools.describe` omits it from built-in and MCP schemas, and `tools.readMany` takes only `{paths}`. Scripts that still pass `intent` keep working. Direct calls still require it.
- Progressive Session Maintenance now builds summaries from saved records by fixed rules and makes no provider requests. Tool calls read `<tool>: <intent> → <outcome>`. Removed `sessions.psm.provider`, `sessions.psm.model`, and `sessions.psm.reasoning`; saved values are ignored. Existing summary files stay valid.
- Progressive Session Maintenance is no longer beta and is on by default. Its settings moved to **Manage sessions and context**. Set `sessions.psm.enabled: false` to turn it off.

### Fixed

- Subagents can start when saved direct tool exclusions still name removed tools such as `ast_grep` or `find`. Saved settings stay intact.

## [0.114.1] - 2026-12-12

### Fixed

- Settings lists only current tools for direct calls and Code Mode. Saved exclusions for unavailable tools stay intact. Aliases such as `shell` set the checkbox for `bash` instead of adding a second row.

## [0.114.0] - 2026-12-11

### Changed

- Remove `ast_grep`, `list_files`, `find`, and the `fffind` alias. Inspection agents now use `read` and `grep`.
- Raise the `bash` timeout maximum to 1,800 seconds. The default remains 600 seconds.
- Add `grep` mode `files_with_matches`, accept `output_mode` as an alias for `mode`, and accept `content` as an alias for `raw`.
- Allow `content.text` for one successful Code Mode file read without changing `content.files`.

## [0.113.0] - 2026-12-11

### Changed

- Rename `hash_edit` to `edit`. Existing settings and saved sessions still work. Patch format stays the same.

### Fixed

- Update Codex client compatibility from `0.166.0` to `0.177.3` so model discovery can include GPT-6.3 Astra for eligible accounts. Invalidate older Codex catalog caches automatically.

## [0.112.0] - 2026-12-11

### Added

- `agent.primary_agents.enabled` setting (default `true`) turns primary agents on or off. Find it in Settings → Manage agents and skills → Primary agent. When off, the main assistant gets no primary agent prompt, `Alt-P` does nothing, the prompt hides the `Agent:` label, and the saved selection is kept.

### Changed

- `grep` now searches files on up to 8 worker threads. The walk stays in sorted path order and results are applied in that order, so output, limits, pagination and metadata do not change. Searches of this repository and the Cargo registry ran about 3× faster at the median.
- Shorten the bundled system prompt. Remove `prompts/codemode.md`: the `code_mode` tool description already carries its guidance, and a leftover `codemode.md` override is ignored. Remove guidance from `tools.md` and `codemode_only.md` that repeats tool schemas or result notices (call intent, `bash_job` actions, `grep` and `web` limits) or that local session logs showed had no effect (`tools.describe` reminders, proactive compaction, context-count checks, skill rereads, background-job and output-size examples). Remove the generic persona line. Point the documentation link at 0.111.0.

## [0.111.0] - 2026-12-10

### Added

- `--enable-tool <TOOL>` enables a settings-disabled tool for one Mission Control launch; `codemode.<TOOL>` targets Code Mode. The override is never saved, survives `/restart` and `/update`, and keeps MCP approvals, profile restrictions and ceilings in force (#977).

### Changed

- Rename the Code Mode setting **Compact direct tools** to **Code-mode Only** (`capabilities.tools.code_mode.code_mode_only`). When on, only `code_mode` and `magi_control` are direct tools; all other built-in, MCP and client tools run inside Code Mode, subject to `code_mode.disabled`. Direct calls to hidden tools fail before dispatch. A direct `--enable-tool <TOOL>` still shows that tool directly; `codemode.<TOOL>` affects only Code Mode. The system prompt uses the new `prompts/codemode_only.md` in place of `prompts/tools.md`. **Breaking:** settings that still contain `compact_direct_tools` fail to load; rename the key to `code_mode_only`.

## [0.110.1] - 2026-12-10

### Fixed

- Hide obsolete `jev` entries in tool availability settings. Internal Jev features are unchanged.
- Code Mode results now state why a host call failed, for example `prompt canceled` or the redacted error text, instead of only `Code Mode guarded host execution failed`. The fixed `effects` notice is left out of the `execution` block when every call succeeded and no paths changed, so clean read-only scripts return a smaller status block (#970).
- Count normal pipeline exits from foreground `bash` as successful calls with a note: exit 1 with no output (no match, such as `grep`) and exit 141 with stdout (early pipe close, such as `cmd | head`). The real exit code stays in metadata. Code Mode no longer counts these as recoverable failures (#967).
- Give Code Mode scripts separate `stdout`, `stderr`, `exit_code`, `timed_out`, `stdout_truncated` and `stderr_truncated` fields on foreground `bash` results, so scripts need not parse the combined `content.text` (#967).
- Code Mode errors now name common script mistakes. Parse errors in scripts with a backtick add a template-literal hint. Reading `content` from a failed result throws `tool '<name>' failed: <error>` instead of an `undefined` error. Reading `content.text` from `read`, `find` or `readMany` names `content.files`. (#969)
- Bash and hook cwd-scope preflight rejections now quote the matched text (up to 120 characters), for example `parent-directory path component in '../sibling-lib'`. Unsafe `cd` and absolute-path rejections also name their text. What preflight rejects does not change; `docs/features/tools-and-safety.md` records why `..` paths that resolve inside the working directory stay rejected (#968).
- Built-in tool argument errors now name the tool, list accepted fields (required first, enum values inline) and show one valid call, so a guessed argument such as `grep` `output_mode` or `bash_job` `action: 'read'` can be fixed without `tools.describe`. Common aliases stay rejected (#966).
- A malformed `read` selector after an existing path, such as `src/main.rs:L10-L20`, now returns a selector error with the valid forms instead of `No such file or directory` (#966).
- The tools prompt names the `bash_job` actions (`output`, `status`, `stop`) instead of "read new output" (#966).
- Saving a custom provider reloads the runtime provider selection on a worker thread. The TUI no longer runs the vendor CLI readiness check (`claude` or `agy models`) on the UI thread, and the CLI-subscription-only partial reload is removed, so every provider gets the same full reload (#965).
- Code Mode `tools.callAll` now checks `intent` per entry, as `tools.call` does. A missing intent fails only that entry instead of ending the script, and client-registered tool entries keep their own schemas without `intent`.
- Code Mode `tools.call` now runs as a one-entry batch. A host error during the call (for example, cancellation in a `before_tool` hook) now saves a `Code Mode guarded host execution stopped` result, so the saved session has no call without a result.

### Changed

- The `code_mode` description now makes "save embedded scripts to a file, then run it" the main advice for embedded Python or shell scripts. (#969)
- Remove duplicate Code Mode code: `tools.call` reuses the batch path, one helper checks SDK result sizes, and one helper maps tool aliases to canonical names.
- Update `serde_json` to 1.0.157 (fixes RUSTSEC-2026-0649, RUSTSEC-2026-0650 and RUSTSEC-2026-0659) and `serde`, `serde_core` and `serde_derive` to 1.0.230, because 1.0.229 was yanked.

## [0.110.0] - 2026-12-07

### Added

- Add the `antigravity-subscription` provider. It runs the installed Google Antigravity CLI (`agy acp`) as a native agent over ACP. Antigravity owns sign-in, the model, its tools and compaction. Magi-code shows streamed text, native tool activity and reported usage, asks for approval of native permission requests (allow once or reject once), resumes the linked native session through `session/resume` and cancels with `session/cancel`. Magi-code stores no Google credentials, removes API-key and Vertex variables (`GEMINI_API_KEY`, `GOOGLE_API_KEY`, `GOOGLE_GENAI_USE_VERTEXAI`, `GOOGLE_CLOUD_PROJECT`, `GOOGLE_CLOUD_LOCATION` and `GOOGLE_APPLICATION_CREDENTIALS`) and every credential magi-code owns for other providers and tools (including custom-provider key variables) from every `agy` environment, never uses `--dangerously-skip-permissions` and never falls back to another model or provider. A failed resume stops the turn instead of starting a new native session; a signed-out resume gives sign-in guidance. A cancel stays cancelled even when `agy` exits or answers with an error during the cancel wait. Usage totals are saved only when `agy` reports them. Turns warn when hooks, Jev bash protection, a primary agent, MCP servers or client tools are active, because they do not apply to native tools. The summarizer and progressive session maintenance ask for their own provider instead of inheriting Antigravity. Unix only; tested with `agy` 1.5.25 on macOS (#959).
- Lock each session to the agent that owns its context. After an Antigravity turn, only Antigravity models can continue the session; a session with turns from another provider cannot switch to Antigravity. Refusals happen before the prompt is saved, and in `/model` and local-agent `selection.set`. `/rewind` (before the prompt picker opens) and host compaction refuse Antigravity sessions. Session metadata sidecars move to schema version 5, store the native session link and rebuild automatically.

### Changed

- Rename the approval contract from bash-specific names to user-approval names (`UserApprovalRequest` with a `details` field, `ApprovalKind`, `request_user_approval`, `UserApprovalRequested` and the `user_approval` modal), because it now carries Jev bash risk prompts and native agent permission prompts. The types move to `protection::approval`. Prompts and behavior do not change.
- Share one vendor CLI lookup (`PATH`, then `~/.local/bin`) between the Claude and Antigravity subscription providers.
- Load the Claude and Antigravity subscription catalogs in parallel with the other provider catalogs. A canceled Antigravity catalog refresh stops `agy models` and is not cached.
- Saving a custom provider while a CLI subscription provider is active reloads only the custom provider list, so the TUI no longer runs the vendor CLI readiness check on the UI thread.
- Local-agent `selection.set` returns `session_invalid` when the attached session's engine binding cannot be read; the engine-lock refusal stays `selection_invalid`.
- Local-agent catalog scans no longer count CLI subscription readiness checks against the 2-second scan budget, so a slow `agy` or `claude` probe does not cause `catalog_limit`.
- Credential environment variable names live in one list (`src/auth/credential_env.rs`). `scripts/check_boundaries.sh` rejects credential-shaped string literals (ending in `KEY`, `TOKEN`, `SECRET` or `PASSWORD`) elsewhere, however they are read; the Claude subscription provider uses the shared names.
- `hash_edit` no longer requires a prior `read` of the anchor lines or a tag recorded by `read`. Tags can come from `read`, a previous `hash_edit` result or rejection context. Anchors are interpreted against the content the tag identifies; a tag that matches current content applies directly. Stale tags with a retained snapshot are still recovered by merge with a warning; other stale tags are rejected with tagged context. Recovery warnings and the stale-tag tool card hint no longer assume the tag came from `read` (#963).

### Documentation

- Document the Antigravity subscription setup, execution contract, permissions, failures and limits.
- Document the session engine lock error codes in the local-agent protocol and the host controls that do not apply to native agent tools.
- Add a research record for Psychoscript as an alternative Code Mode runtime, with a standalone benchmark and compatibility harness in `scripts/code_mode_runtime_spike/`. Decision: keep QuickJS. The Code Mode runtime does not change (#961).

## [0.109.3] - 2026-12-06

### Changed

- Replace the internal message channels behind session-title timeouts, hook stdin completion and manual OAuth paste with bounded channels. Clippy now rejects unbounded channel constructors.
- Add repository checks: `scripts/check_boundaries.sh` (import boundaries, module layout, no tests, single short agent guide), `scripts/check_settings_schema.sh`, `scripts/check_changelog.sh` and `python3 scripts/build_site_docs.py --check`. The build fails if `prompts/skills.md` or `prompts/subagents.md` loses its required placeholder.

### Fixed

- Regenerate `state/settings.schema.json`; it was missing the Code Mode limit settings.
- Update `url` to 2.5.9 to fix a stack overflow in URL origin parsing (RUSTSEC-2026-0592).

### Documentation

- Replace the 21 agent guides with one short root `AGENTS.md`. Rules that checks now enforce were removed from prose.

## [0.109.2] - 2026-11-19

### Fixed

- Claude subscription no longer fails every request when an MCP tool name exceeds 50 bytes. Longer names are sent to Claude as stable hashed aliases and mapped back for dispatch and replay. Names of 50 bytes or less are unchanged. A tool with an invalid name or unsupported schema is left out of the request instead of failing it (#955).
- OpenAI providers (`openai-codex`, `openai-api` and Chat Completions-compatible providers) no longer reject every request when an MCP tool schema contains a regex `pattern` with lookaround (`(?=`, `(?!`, `(?<=`, `(?<!`). Such patterns are removed from the tool definition and added to that field's description. Other patterns and the arguments sent to the MCP server are unchanged (#956).

## [0.109.1] - 2026-11-18

### Added

- Add a **Copy** button to Mission Control transcript cards. It copies the card’s text, including lines outside the viewport.

### Fixed

- Update Codex client compatibility from `0.162.0` to `0.166.0` so model discovery can include GPT-6.2 Sol and Astra for eligible accounts. Invalidate older Codex catalog caches automatically.
- Replace unmaintained `chrono` with `jiff` for timestamps, expiry checks, and local-time display; retain RFC 3339 session/cache timestamps.

## [0.109.0] - 2026-11-16

### Added

- Add **Prompt visibility** under Settings → Change interface and integrations with ten default-on controls for Claude subscription, Codex subscription, model and reasoning controls, agent, session time, tokens in, tokens out, token cache, Current Ctx, and Compact at notification. Save applies to primary and side prompts in Global or Project scope; hiding details leaves shortcuts, usage tracking, subscriptions, and automatic compaction active.

### Documentation

- Document prompt visibility settings, scoped Save/Discard and reset behavior, and display-only effects; refresh generated site pages.

## [0.108.0] - 2026-11-16

### Added

- Add **New session defaults** under Settings → Choose models for scoped default model and reasoning selection. Save updates the next `/new` and future launches without changing current or saved session choices; automatic selection and override reset remain available.
- Add `/restart` to reopen the running executable and exact session without updating. Reuse `/update` cleanup and platform relaunch behavior, require idle state, preserve `--no-session`, and never replay the initial prompt.
- Add default-on `interface.tui.changes_enabled` under Settings → Change interface and integrations as **Enable diff/changes tab with inline comments for the agent**. Apply on save in Global or Project scope; disabling hides the tab rail, keeps Transcript active, stops review scans, and disables `#diff-changes` expansion and autocomplete without deleting comments.
- Add `/models` to open Settings → Available models directly in Global scope. Enable/disable changes use the shared Save/Discard draft; `/model` still selects the active conversation model.

### Changed

- Open Settings → Skill availability directly from `/skills` instead of a separate immediate-save list. Start in Global scope and use the shared draft, Save/Discard controls, and `Ctrl-G` scope switching.
- Make Flexoki Dark the default and fallback theme. Preserve saved theme selections and keep Matrix Green available.

### Fixed

- Show Claude subscription usage for `claude setup-token` logins. The relay reads quota from Anthropic's `anthropic-ratelimit-unified-5h-*` and `-7d-*` response headers on each completed `claude-subscription` request and keeps only the latest values in memory. Stored claude.ai logins also update after each request. Setup-token sessions show usage unavailable until their first request finishes, and an account switch discards quota relayed before the switch.

### Documentation

- Document new-session model defaults, selection precedence, and session-only controls; refresh generated site pages.
- Document `/restart`, session preservation, and platform relaunch behavior; refresh generated site pages.
- Document the Changes toggle, inline agent comments, and live enable/disable behavior; refresh generated site pages.
- Update `/skills` navigation, save behavior, and scope controls across configuration guides and generated site pages.
- Document `/models` in command references and help; refresh the generated site page.
- Document relayed Claude quota for setup-token and claude.ai logins; refresh generated site pages.
- Document the Flexoki Dark default and refresh theme settings examples and generated site documentation.

## [0.107.0] - 2026-11-15

### Added

- Report `idle`, `working` and `blocked` to Herdr App's Agents panel with OSC 7501 (`app=magi-code`) when `automation.integrations.herdr.enabled` is true, `HC_TERMINAL_ID` is set and stdout is a TTY. No bridge installer, `HERDR_ENV` or `HERDR_PANE_ID` is needed. Bash approval waits report `blocked`. Existing pane-socket reporting is unchanged and takes precedence when its variables are present (#943).
- Add a default-off `beta` setting in Global and Project scope, exposed as **Enable beta features** in Settings.

### Changed

- Replace Settings tabs with six task groups, shared search, and a Browse view. Model, tool, skill, and subagent availability now share one scoped Save/Discard draft. Review shows changes before saving, and closing or switching scope offers Save, Discard, or Stay.
- Add inherited-value labels, explicit overrides, and resets that remove scoped overrides. Keep catalog refresh, skill rescans, cache deletion, and MCP approvals separate from preference drafts.
- Require `beta: true` for Progressive Session Maintenance (PSM) background work and settings visibility. Hide PSM controls from tasks, Search, and Browse when beta is off without deleting saved configuration or summaries.
- Require beta opt-in for all Jev functionality and settings, including checks, suggestions, compaction timing, Bash file tracking, and cache reset. With beta off, skip Jev semantic validation and API-key checks while retaining saved configuration, caches, historical assessments, and replay protection.
- Give **Beta features** its own Settings root entry. Show a PSM/Jev overview when disabled and feature settings when enabled. Group all seven Jev check categories under **Jev**, beneath **Enable Jev tooling**.

### Fixed

- Make Settings selection visible with a cursor and full-row highlight. Add row spacing and section dividers, cycle keyboard focus between the list and footer actions, and open search results with Enter.
- Preserve editable drafts after validation rejection, retain enabled models missing from the catalog, and save paired provider/model settings together without dropping unknown JSON fields.
- Open Available models directly from its Settings task, search result, or Browse entry without a duplicate intermediate page.
- Accept Claude Code `setup-token` authentication through `CLAUDE_CODE_OAUTH_TOKEN` alongside stored claude.ai logins. Preserve CLI credential precedence and the one-generation relay; show usage as unavailable for setup-token logins without reading or storing the token (#952).

### Documentation

- Update Settings navigation and keyboard instructions across feature guides and generated site pages.
- Document beta setup, PSM requirements, and retained configuration; refresh generated site pages.
- Update beta and Jev setup instructions and generated site pages for the centralized Settings hierarchy.

## [0.106.3] - 2026-11-12

### Changed

- Start new sessions on an active provider. When the saved or default provider has no usable credentials and neither `--provider` nor `MC_PROVIDER` is set, startup uses the first active provider among `openai-codex`, `openai`, `anthropic` and `claude-subscription` with its default model. Saved settings are not rewritten.
- Default models are now `gpt-6.1-sol` for `openai-codex` and the `openai` preset, and `claude-opus-5-5` for `anthropic` and `claude-subscription`. Explicit model selections are unchanged.

### Fixed

- Mark welcome release notes as seen once they are displayed. Previously they stayed unread until scrolled to the end, so notes from several versions back reappeared on every launch.

## [0.106.2] - 2026-11-12

### Changed

- Replace the `claude-haiku-5` subscription model candidate, which models.dev does not list, with standard-context `claude-haiku-4-5`. Cached catalogs refresh automatically; existing `claude-haiku-5` selections are not rewritten.

## [0.106.1] - 2026-11-11

### Added

- Add Claude Sonnet 5.5 and Haiku 5.5 one-million-token `[1m]` variants and standard-context Claude Sonnet 5 and Haiku 5 to subscription model candidates before models.dev lists them. Explicit `[1m]` selections for Sonnet 5.5 and newer and Haiku 5.5 and newer use the 1,000,000-token input ceiling. Refresh affected cached catalogs without changing model selections.

### Changed

- List "Enable/disable tools" first on the settings Tools tab.
- Revamp the settings Tools tab: group settings by tool (Code Mode, View image, Subagents, Magi control), add a Code Mode "Limits" subsection, and hide settings for tools that are disabled in the edited scope.

### Fixed

- Scroll every settings tab and picker with the mouse wheel; previously only the Models list responded.

## [0.106.0] - 2026-11-09

### Added

- Select a side conversation's model with `/model` or `Alt-M` and cycle its thinking level with `Alt-T`, independently of primary work and global settings. Preserve selections when hiding/reopening the side conversation; `/reset` restores configured defaults.
- Add Claude Fable 5.2 to subscription model candidates before models.dev lists it, and supplement missing Anthropic API metadata with published context limits, output limits, effort levels and pricing. Refresh affected cached catalogs without changing model selections.

### Changed

- Show only eligible one-million-token `[1m]` models in the Claude subscription catalog and invalidate older cached lists. Preserve existing model selections.
- Disable subagents by default for direct calls and Code Mode independently, preserving explicit tool exclusion lists. Delegate only when the user explicitly requests it.

### Documentation

- Present subagents as an optional, user-directed workflow on the website and document independent enablement, provider quota use, and shared-file risks.

## [0.105.1] - 2026-11-03

### Fixed

- Retry Claude relay transport failures before response headers up to twice with bounded backoff, preserving cancellation and generation deadlines without inserting a new user message or replaying partial output. Include safe transport categories and available OS error codes in diagnostics; never retry HTTP rejections or response-body failures.
- Include Claude rejection type, message and request ID in bounded, secret-redacted diagnostics instead of reporting only the HTTP status.
- Preserve opaque thinking signatures and redacted thinking payloads in provider session records. Omit unsigned, malformed or redaction-damaged thinking blocks from Anthropic requests without changing saved history, assistant text or tool results.
- Update `pulldown-cmark` to 0.13.6 for RUSTSEC-2026-0433. The affected wikilink option remains disabled.

## [0.105.0] - 2026-10-27

### Changed

- Return local file reads in `<File>` wrappers and skill reads in `<Skill>` wrappers, including Code Mode results. Preserve file edit tags, numbered anchors, raw content, and unchanged-read references.
- Raise the minimum Rust version to 1.99.0 and use `try_update` for atomic request sequences, Code Mode memory accounting, and background pipe-reader limits.

### Fixed

- Preserve closing resource tags when read output reaches its byte limit. Reserve explicit `status="omitted"` wrappers for remaining targets and return `status="error"` wrappers for failed reads, with matching structured output and edit authorization limited to fully delivered lines.

### Documentation

- Document resource wrappers, error and omission statuses, truncation behavior, and converting file wrapper attributes to hash-edit patch headers; refresh generated site pages and tool guidance.
- Update installation requirements to Rust 1.99 across the README, getting-started guide, website, and project guidance.

## [0.104.0] - 2026-10-25

### Added

- Add synchronous Code Mode `tools.readMany({paths, intent})` for up to 256 known paths or selectors, using guarded groups of eight with ordered per-file failures, omissions and coverage flags.
- Add launch-only `MC_FORCE_STANDARD_SPEED`, `MC_DISABLE_SKILLS`, `MC_DISABLE_MCP` and `MC_DISABLE_SUBAGENTS` overrides, with local-agent status confirmation and no changes to saved settings or credentials.

### Changed

- Remove automatic session pruning and the `sessions.retention_days` setting. Retain sessions until explicitly deleted; `/prune-sessions [days]` keeps its 30-day default and active-session protection.
- Remove embedded LSP support, post-edit language-server diagnostics, and LSP settings. Existing LSP settings are ignored.

### Fixed

- Preserve nullable cache-write counts through provider usage snapshots, child-run totals, durable session records and compaction checkpoints. Missing counts and legacy history remain unknown instead of becoming zero.
- Include bounded tagged context in rejected hash edits and authorize only fully displayed lines for a new edit decision. Omitted or oversized lines still require a read.

### Documentation

- Document bulk-read limits and coverage, launch restrictions, local-agent status fields, cache-write accounting and rejected-edit recovery. Refresh generated site pages and subsystem guides.
- Remove current LSP setup and feature references from documentation and the website; retain historical release notes.

## [0.103.0] - 2026-10-25

### Added

- Show successful per-file read counts beside filenames in Session Files, restored from session history without counting duplicate events, failed reads, or inferred Bash reads.
- Add a Background Jobs header panel (`Alt-4`) listing running background jobs in the primary conversation. It stacks, pins and saves with the other header panels; `/background-jobs` now opens and focuses it. Up/Down selects and `k` stops the selected process group while the panel is focused.

### Changed

- Replace the header panel checkboxes with `[Alt+`] Panels • [Alt-A] Pin`. Clicking **Panels** or pressing `` Alt-` `` shows a card below the header listing Activities, Session Files, AI Summary and Background Jobs with their `Alt-1`–`Alt-4` shortcuts; clicking a row toggles that panel, and `Esc` or a click outside hides the card. `Alt-1`–`Alt-4` work whether the card is shown or not.
- Pinning with no panels open now opens all four header panels.

### Documentation

- Document the Panels menu, the Background Jobs panel and the `background_jobs` value for `interface.tui.panel_layout`.

## [0.102.2] - 2026-10-25

### Fixed

- Apply Opaline semantic styles consistently across Mission Control, including prompt cursor lines, selections, headings, activity labels and metadata. Preserve explicit `magi.*` overrides and code, inline-code and diff backgrounds.
- Use themed modal surrounds instead of hardcoded black, fall back to the standard primary gradient in Fast mode, and suppress blinking styles when reduced motion is enabled.

### Documentation

- Complete the Opaline theme example and document style precedence, semantic roles, gradient fallback and reduced-motion behavior.

### Changed

- Require custom themes to define the standard `bg.elevated` and `bg.active` tokens and `cursor_line` style. Incomplete themes are skipped; add the missing entries before selecting them.

## [0.102.1] - 2026-10-25

### Changed

- Upgrade dependencies: `similar` 3.2 (about 4x faster line diffs, Git-style Myers splits that can change Diff Review hunk boundaries slightly), `toml` 1.1 (TOML 1.1 syntax, parser stack-overflow fixes), `jsonschema` 0.60 (subagent output schema errors now include the instance path), `dirs` 7.0, `arboard` 3.7, `opaline` 0.4.2, `fast_html2md` 0.0.63, plus compatible updates for `tokio`, `reqwest`, `regex`, `uuid`, `ignore`, `clap`, `serde_json` and others.
- Upgrade the Code Mode JavaScript sandbox to `rquickjs` 0.14.0 and bundled QuickJS-NG 0.16.2, including upstream memory-safety and exception-handling fixes.
- Upgrade `base64` to 0.23.1, removing the duplicate 0.22.1 dependency.

## [0.102.0] - 2026-10-25

### Changed

- Refresh Mission Control transcript cards with two-row block titles in wide panes, token estimates beside headers, consistent body indentation, and more space between cards. Keep compact titles in narrow panes and copy plain labels instead of decorative lettering.
- Move Code Mode outcome summaries into activity-feed borders and hide tracked-file metadata from transcript bodies. Show image sources in View Image titles while retaining detailed facts outside the transcript.

### Documentation

- Update website examples and feature guides for tool intent, token estimates, loaded skills, background jobs, parallel tool calls, current settings, Progressive Session Maintenance, and the local-agent protocol.

## [0.101.1] - 2026-10-25

### Changed

- Hide detailed List Files metadata rows in Mission Control transcript cards without removing stored metadata or tool output.
- Give Bash Job cards readable action titles, job and process identifiers, returned status, and bounded standard output and error previews.

### Fixed

- Show input and output token estimates in Code Mode transcript card footers, using the recorded response estimate rather than the compact card text.

## [0.101.0] - 2026-10-25

### Added

- Add **Refresh Skills** and **Enable/Disable Skills** controls under Settings → Knowledge → Skill Directories. Refresh saved directories in the background without discarding drafts.
- Make primary Agent settings categories expandable and collapsible, initially collapsed. Preserve unsaved edits while categories are collapsed.
- Add synchronous Code Mode `tools.callAll` batches of up to 32 calls, sharing the four-worker inspection path with ordered results, mutation barriers, per-entry budgets and cancellation cleanup.
- Start bounded session-owned shell jobs with `bash background:true`; read new output, inspect, list, and stop them with `bash_job`. Jobs survive turn cancellation and are cleaned up with their session or subagent.
- Label background Bash cards and add `/background-jobs` to list and manually stop running jobs in the primary conversation without blocking the UI.

### Changed

- Open Settings on Agent settings, rename Context to Knowledge, Internal Tooling to Optional Features, and Other to TUI. Group compaction and fallback context under Agent settings, Subagents under Tools, and summaries, session titles, and integrations under Optional Features.
- Hide detailed Bash, Code Mode, and Read metadata rows in Mission Control tool cards while preserving execution metadata, stored history, provider results, and local-agent card facts.
- Hide detailed Find, Grep, and Magi Control operation/context-usage metadata rows in Mission Control transcript cards without removing underlying metadata or tool output.
- Reserve session event IDs durably in process-local blocks of 1,024 shared by primary and child sessions, removing counter-file writes from steady-state appends while preserving uniqueness across processes and restarts. IDs are not chronological; counter corruption is detected at the next block reservation.

### Fixed

- Retry HTTP 529 overloads and transient Anthropic stream errors before semantic progress. Honor bounded `retry-after-ms` and `retry-after` waits across API providers; fail immediately above 60 seconds and keep cancellation responsive. Preserve partial output when progress and an error share a network chunk.
- Answer MCP server pings and unsupported requests on stdio and Streamable HTTP with bounded, serialized replies. Refresh advertised live tool lists at user-turn boundaries, retaining prior tools on failure and preserving approvals, tool permissions, and prompt-cache identity.

## [0.100.0] - 2026-10-24

### Changed

- Collapse identical repeated local-file read bodies in provider requests using fully retained earlier witnesses. Preserve hashline headers, raw history and edit authorization; restore full output when witnesses disappear.
- Run consecutive direct inspection, web and image calls with up to four workers, preserving ordered results, read coverage, mutation barriers and cancellation cleanup. Keep responses sequential when hooks are configured.
- Store Code Mode inner results as redacted 16 KiB previews with full safe-body byte counts and SHA-256 digests. Preserve execution evidence and provider output; mark truncated history cards and retain child-session exports.
- Contain profiling helpers in owning child modules, remove redundant test-only exports and derived fields, and document retained measurement-only instrumentation without changing release behavior.
- **Breaking Rust API change:** expose only `magi_code::run_from_env()` and `magi_code::run_from_env_with_exit_code()`. Make `config`, `context`, `sessions`, `ChatMessage`, `MessageRole`, `Usage` and `ThinkingLevel` internal. CLI behavior and settings/session file formats are unchanged.
- Move selection-aware transcript projection under transcript cards, preserving rendering and copy behavior.
- Split filesystem policy, read formatting and mutation helpers, and give built-in tools narrow borrowed contexts without changing tool contracts.
- Separate provider identities, Fast policy, credential resolution and shared tool data from runtime implementations to reduce module dependency cycles without changing runtime or storage contracts.
- Group shared leaf helpers under `support`, reducing root module clutter without changing behavior or public API.
- Update `magi-tokenizer` to 0.1.0.

### Fixed

- Stop streamed tool arguments after 4 KiB of consecutive whitespace outside JSON strings, and recover once with a compact-JSON corrective prompt. Record bounded metadata without raw arguments; preserve whitespace in string content, stream timeouts and argument-size limits.
- Clamp excessive grep context, accept bodyless `DEL` headers with trailing colons, and extract oversized web-page prefixes with visible notices. Suggest up to three nearby permitted paths for missing filesystem targets using bounded scans.
- Bind MCP approval to a versioned HMAC-SHA-256 fingerprint of the displayed, unexpanded server definition and canonical source/name. Reject stale saves and changed definitions before launch; show redacted inspection and approval reasons. Existing `true` approvals require explicit renewal in `/mcp`; `false` revocations remain disabled. Keep the new private `$MC_HOME/mcp-approval.key` out of backups shared with others.
- Read model catalog caches through protected regular-file reads. A symlinked or FIFO cache file is now rejected as unavailable instead of being followed or blocking the read; the 2 MiB bound is unchanged.
- Update `rustls-webpki` to 0.103.16 and `webpki-root-certs` to 1.0.10 to reject distrusted emSign certificate chains (RUSTSEC-2026-0382, RUSTSEC-2026-0383). Update Tokio to 1.53.3 for the AsyncFd I/O safety fix (RUSTSEC-2026-0386), and replace yanked `clipboard-win` 5.4.1 with 5.4.3.

### Documentation

- Remove references to the deleted CI workflow. Release verification now runs release-profile compilation, `cargo deny`, the build/proc-macro inventory and `cargo semver-checks` locally, with pinned tool versions.

## [0.99.0] - 2026-10-24

### Added

- Add startup-registered client tools to `serve --stdio` through the negotiated `client.tools` extension. Support direct calls, Code Mode, and permitted subagents with bounded requests/results, scoped replies, cancellation, timeouts, and saved descriptor permissions.

### Changed

- Preserve compatible live request prefixes during session compaction, including instructions, tools, reasoning settings, and cache identity. Fall back once to tool-free replay for unavailable or incompatible snapshots, oversized requests, input-limit rejections, empty summaries, or tool-call responses; never execute summary tool calls.
- Require nonblank `intent` on built-in and MCP tool calls, including `code_mode` and its inner calls, through shared schema and validation code. Validate intent once and strip it from every built-in's tool arguments. MCP calls use `{intent, arguments}` and forward only `arguments` to the server. Saved history keeps the full call; subagent history replay ignores the call-level intent. Client-registered tools retain their declared schemas without an added intent requirement.
- Show call intent in a bordered `Intent:` box on every Mission Control tool card, including MCP tools, `magi_control`, and subagent batches. Bash-mode responses show no intent box.

### Fixed

- Account for each compaction provider attempt separately and retain total usage across fallback requests.
- Show the Code Mode call intent once instead of three times, and restore the `Script outcome` row that the duplicate-intent skip hid.

### Documentation

- Document cache-preserving compaction, fallback behavior, and provider-dependent cache savings; regenerate website documentation.
- Document client-tool registration, execution ownership, result handling, permission limits, and independent tool-card negotiation; regenerate website documentation.
- Document required tool intent, MCP argument wrapping, and the client-tool exemption. Update call examples and regenerate website documentation.

## [0.98.1] - 2026-10-17

### Added

- Add opt-in Progressive Session Maintenance (PSM) with a Settings tab, event threshold, and summary model/reasoning selection. Background requests summarize full saved events into a separate `.psm.ndjson` file, link tool calls to their results, and retry failed batches without changing conversation context or compaction. Session exports and pruning include PSM files.
- Track PSM progress and failures in a separate `.psm.status.json` snapshot with model selection, timestamps, record counts, and redacted errors retained across retries.
- Add `{{session_id}}` and `{{cwd}}` prompt variables, populated before provider requests. Child sessions use their own values; system-prompt previews and compaction prompts receive the current session context.

### Changed

- Reorganize bundled tool and Code Mode guidance, mark Claude CLI tool restrictions as critical rules, and correct image-analysis prompt wording.
- Add bullet markers to loaded skill entries in Session Files.

### Fixed

- Return terminal indicators without a label from `{{terminal_environment}}`, avoiding a duplicate label in the system prompt. Use `unspecified` when no indicators are available.

### Documentation

- Document PSM setup, provider costs, privacy, storage, limits, and supported session scope; regenerate website documentation.
- Document session prompt variables and terminal-value formatting; regenerate website documentation.

## [0.98.0] - 2026-10-16

### Changed

- Replace `bpe-openai` with published `magi-tokenizer` 0.0.1 for supported Codex `o200k_base` token counts. Models requiring unsupported encodings, including `cl100k_base`, use the existing character-count fallback; offline tool-output measurement rejects them.

### Fixed

- Upgrade `zip` to 9.0.4 to address ZIP extraction permission and symbolic-link advisories RUSTSEC-2026-0367, RUSTSEC-2026-0368, and RUSTSEC-2026-0369. Session exports retain Deflate compression and private permissions.

## [0.97.6] - 2026-10-16

### Added

- Add short hexadecimal `event_id` values to newly written session JSONL events. A durable counter guarantees uniqueness across primary and child sessions sharing a storage root, including concurrent writers and restarts. IDs remain storage-only; existing history stays readable, compaction preserves retained IDs, and rewind copies receive fresh IDs.

### Fixed

- Show Anthropic refusal categories and explanations instead of masking them with Claude CLI retry errors. Redact and bound the provider's explanation, report when none was supplied, and preserve the one-request guard and tool-release checks.
- Use `o200k_base` local token estimates for `openai-codex` models matching `gpt-6-*` and `gpt-6.1-*`, including offline tool-output measurement. Live text counts matched for Astra and 6.1 Sol; other variants inherit the same encoding assumption.

## [0.97.5] - 2026-10-15

### Changed

- Separate the Session Files legend from its contents with a blank line and frame loaded skills in a light border with the load-count heading in the top edge. Preserve scrolling through skills and files.
- Replace `tiktoken-rs` with pure-Rust `bpe-openai` for supported OpenAI token counts, preserving model routing and request accounting without adding a native compiler requirement. Standalone benchmarks measured about 2.1× faster o200k counting and 3.4–3.6× faster cl100k counting, with faster initialization and higher peak memory. Anthropic estimates remain unchanged.
- Upgrade ast-grep to 0.51 and tree-sitter to 0.27, replacing the abandoned YAML parser with `serde-saphyr`. Raise the minimum Rust version to 1.90.

### Fixed

- Keep connected Claude and Codex subscription indicators visible in the prompt border regardless of the selected provider or model. Show `usage unavailable` when quota data is missing, and retry missing Codex quota while idle.
- Interrupt expensive Code Mode regular expressions on timeout or cancellation, avoid uncharged native copies of JavaScript error stacks, and suppress batching hints when Code Mode is unavailable.
- Update Rustls to address TLS session-secret exposure, ECH rejection, certificate decompression, and key-exchange downgrade advisories.

## [0.97.4] - 2026-10-15

### Changed

- Speed up session history loading and switching: skip secret-pattern redaction and control-character rewriting for text that cannot need them, append new childless activity roots to the cached visible list instead of rebuilding it, and drop per-event visited-set allocation from ancestor checks. Hydration of 11–15 MB sessions measured 70–82 ms, down from 79–294 ms.
- Read the active or target session title directly at startup and on session switch instead of listing every session (about 15 ms to under 0.1 ms with 253 sessions). Title read failures leave the session untitled instead of blocking the switch.
- Skip grapheme segmentation for plain printable ASCII when wrapping transcript text. First display of large responses measured about 1.2–2 ms for ASCII (was about 5 ms) and 11–19 ms for mixed Unicode (was 16–24 ms).

### Fixed

- Keep website text readable across all bundled themes while preserving the terminal previews' source palettes. Balance the six homepage chapter links and let inline code wrap with surrounding prose.
- Keep preview panel controls and tab labels visible with enlarged text, restore keyboard focus when panels close, and support keyboard scrolling in Changes previews.
- Give documentation copy buttons clear space and larger targets, announce successful copies, and explain manual copying when clipboard access fails.
- Distinguish requested read completion from whole-file coverage, preserve failed and omitted resources, and authorize anchored edits only for fully returned lines. Support bounded raw excerpts from large files and report incomplete reads and searches explicitly.
- Preserve failed and unknown Code Mode actions in bounded previews, require history headroom before dispatch, and retain observed results after persistence failures. Carry unsaved mutation evidence through compaction without double-counting persisted results.
- Enable `pipefail` for agent Bash calls on Unix so an earlier failed pipeline stage cannot be hidden by a successful final command; keep hook and shared subprocess defaults unchanged.

### Documentation

- Document the opt-in `tui::sessions::commands::profiling::session_store_load_measurement` workload, which measures listing, title lookup and switch-bounded hydration against a disposable `PROFILE_SESSION_STORE` copy.
- Update the website design guide with theme contrast, responsive navigation, and copy and keyboard behavior.

## [0.97.3] - 2026-10-14

### Changed

- Add core prompt guidance for focused file reads, bounded tool output, explicit partial results, and context management. Point configuration help at the current release documentation.

### Fixed

- Open OAuth URLs outside the Mission Control UI thread, retain launch errors, and prevent overlapping browser launches. Share HTTP(S) URL validation with `mcp login`.
- Preserve activity-delivery errors when the UI event queue is full, and block `/update` while additional background writes or clipboard work remain pending.
- Saturate terminal geometry conversions to prevent large row counts from wrapping. Replace unchecked UI lookups with explicit state handling.

## [0.97.2] - 2026-10-14

### Fixed

- Create compaction history directories with owner-private permissions so `/export` accepts newly compacted sessions. Include the underlying validation error when export rejects unsafe history.
- Keep the Claude subscription quota on the prompt border through transient `claude auth status` or usage-request failures: hide it only after three consecutive missed sign-in checks or an account change, retain the last known quota on failed loads, retry failed loads after 60 seconds, and keep retrying while idle when no quota is shown.
- Harden Claude subscription relay and CLI handling: ignore stray or misrouted local relay connections instead of failing the generation and bound request-head reads to 15 seconds; merge `NO_PROXY`/`no_proxy` for the loopback relay; skip non-executable `claude` entries on `PATH`; report oversize or failed CLI output reads instead of treating them as end of stream; verify streamed events are an exact prefix of the captured upstream reply; report detached pipe readers; cache successful `claude auth status` checks for 5 seconds without holding a lock during the probe, and reuse one probe per quota refresh; read Claude credentials through one non-following, nonblocking, size-bounded file handle.
- Serve Claude relay local connections concurrently, up to 8 at once, so an idle or misrouted local connection cannot delay the CLI's request and extra generations are refused immediately rather than after the admitted stream ends; connections beyond the cap are closed and counted.
- Make the Claude inert MCP endpoint return JSON-RPC `-32601` for unknown methods, accept a final request without a trailing newline, report startup errors, and run from both library entry points.
- Show Claude thinking in Mission Control like other providers' reasoning. Claude subscription requests now ask the CLI for thinking summaries (`--thinking-display summarized`). Claude subscription and Anthropic API thinking now stream live, stay in session history, and reload when a session is reopened. Signed thinking blocks still replay unchanged; signatures and redacted thinking are never shown.
- Sanitize MCP server and OAuth error text before printing it in `mcp` commands, print each failure once, and bound the manual login code channel.
- Keep session attach error causes, report busy sessions specifically, and admit `--resume`/`--continue` sessions once. Declare command-line flag conflicts in the parser. Print the `sessions repair-permissions` confirmation count on stderr beside its prompt.

## [0.97.1] - 2026-10-12

### Changed

- Simplify Claude subscription requests to installed CLI plus one-admission relay, without an SDK dependency or manual history replay. Preserve signed host history, tool validation, process-group cleanup and CLI-owned login. Add explicit `[1m]` variants for catalog-listed Opus 4.6 and newer and Fable 5 and newer, all with a 1,000,000-token input ceiling; other selections retain 202,000. Use shared compaction settings, active-model inheritance, context reserve and prompt-border display; remove Claude-specific controls and required alternative compaction models (#885).

## [0.96.7] - 2026-10-11

### Fixed

- Count parsed upstream Claude relay progress even when CLI output lags; bound finalization and local writes, add sanitized pre-cleanup timeout diagnostics, and retain the 202,000-token guard and single-generation policy.
- Add Claude subscription-only tool-prefix instructions and return rejected tool calls as failed results so the model can correct them without ending the run; preserve native tool names during replay and never execute rejected calls.
- Publish structured Code Mode execution and subagent telemetry across live, saved and Mission Control cards; preserve unknown outcomes, bounded previews, authoritative task counts and explicit persistence (#882).
- Mark unfinished replayed tools as interrupted in Mission Control rather than running; preserve completed outcomes and recorded partial effects.
- Publish fixed Web/Image/Control card facts with explicit unknown counts and truncation; exclude private compaction context and raw Control output from live, saved and Mission Control display (#880).
- Report Codex client version `0.162.0` for model discovery and request headers; refresh cached catalogs on next launch to discover newly available Ultrafast tiers, including `gpt-6.1-sol` when advertised by the account catalog.
- Publish shared schema-1 resource operation, per-resource Read outcomes, exact/seen/returned counts and scan-limit facts for live, saved and Mission Control cards; persist bounded display-only reports, preserve unknowns and fix retained-card accounting (#875).
- Align Anthropic API thinking levels with Claude subscription model metadata instead of hardcoding `default|high|max`; support all explicit levels in manual-thinking budgets and refresh outdated Anthropic catalogs.

## [0.96.6] - 2026-10-08

### Added

- Organize settings into bordered category cards and provider groups; move compaction model and Claude subscription compaction controls into Context.

### Changed

- Default Anthropic API prompt caching to one hour, including settings that omit the TTL; preserve explicit five-minute caching and `null` opt-out. Cache writes may increase provider charges.

### Fixed

- Allow Anthropic API and Claude subscription models together by removing API-key and alternate-backend overrides only from Claude CLI child processes, leaving the parent environment unchanged.
- Show `<1%` instead of `0%` for nonempty context below one percent of the model window.
- Preserve concurrent Bash timeout, stream truncation, cleanup and bounded failure notices across Mission Control and negotiated live/saved cards; label counts as retained sanitized output, keep empty zero distinct from absent streams, and retain safety/exit facts under detail reduction (#871).
- Export separately labeled public Bash protection, file-tracking status and bounded inferred-activity notices in negotiated live/saved tool cards; share Mission Control selection, retain late-update decisions and omission evidence, and keep absent or limited totals explicitly unavailable/unknown (#870).

### Documentation

- Explain Anthropic cache eligibility, cache-read percentages, TTL overrides, and independent Claude subscription authentication.

## [0.96.5] - 2026-10-07

### Added

- Add explicitly negotiated local-agent `session.discover` with bounded incremental, provisional pages and final inventory validation; retain `session.list` schemas/limits (#859).
- Add provider-scoped cached catalog diagnostics, deliberate single-provider `model.refresh`, and request-scoped `operation.cancel`; preserve enabled-model allowlist, cached choices on remote failure and selection preferences (#859).
- Add explicitly negotiated bounded local-agent live and saved tool cards with opaque hierarchy, precise outcomes, retained final detail and reserved terminal delivery budgets; preserve base-client capability lists and wire shapes (#864).
- Persist bounded sanitized applied previews separately from provider-visible tool results and hydrate them in saved local-agent cards and Mission Control; retain unavailable detail when previews were not recorded (#864, prerequisites for #865).

### Changed

- Extract shared safe tool-card projection from Mission Control; keep terminal styling and navigation in TUI, preserve typed outcomes and applied/partial change facts, and expose selected semantic blocks without raw parameter/metadata maps (#863).
- Tool cards show public protection decisions without private scores. Custom/MCP detail and unstructured Code Mode exceptions stay unavailable; compact/Bash-mode previews use bounded display-only text, unknown counts remain unavailable, and preview line limits count Unicode scalars rather than terminal columns (#863).

### Fixed

- Prevent duplicate skill entries in `$` autocomplete when startup details arrive after catalog refresh; use current enabled skills instead of an earlier snapshot.
- Suppress unavailable-catalog notices and authentication work for unused providers so unrelated missing caches do not degrade enabled model choices (#859).
- Preserve Bash-mode response summaries when activity previews are empty, and remove Code Mode's zero-call placeholder when child evidence is unavailable (#863).
- Keep live and reopened tool cards on the same sanitized bounded applied-preview source, retain confirmed partial/deleted edit previews, omit detail after display append failure, and reject ambiguous or mismatched saved identities without changing attachment (#865).

### Documentation

- Define reserved negotiated local-agent tool-card schema, bounded live/saved projections, privacy allowlist and opt-in capability advertisement; document implementation handoff without advertising unimplemented APIs (#862).
- Specify display-only preview storage and publish pinned live/reopen, persistence-fault, legacy/corrupt history, escaped paging and base-client process observations (#865).

## [0.96.4] - 2026-10-05

### Added

- Expose read-only, workspace-filtered `session.list` on local-agent stdio with bounded scans/pages, truthful metadata, advisory eligibility and revision-scoped discovery (#854).
- Add cached-only local-agent `model.catalog`, authoritative requested/effective effort status, and atomic, revision-guarded `selection.set` with durable session-only preferences; preserve normal configuration and publish wire/process/live-provider handoff (#855).

### Changed

- Default provider models to disabled in model pickers; enable desired models through `/settings` → Models and save canonical IDs in `providers.catalog.enabled`. Ignore legacy disabled lists without migration, preserve startup selection and CLI overrides, and retain explicit empty project overrides.

### Fixed

- Reject session-store FIFOs through nonblocking held-file opens instead of waiting for a writer.
- Count discovery directory iterations rather than unique names, and charge failed-read budgets conservatively so concurrent mutation/I/O faults cannot bypass scan limits.
- Stream Claude subscription response progress before generation finishes while holding tool calls until complete response and CLI validation; preserve signed reasoning during replay and retain sanitized relay failure causes.
- Reload missing or invalid provider model catalogs once at Mission Control startup through the existing background worker; reuse valid caches without delaying UI readiness or prompts, and retain manual refresh for failed loads.
- Accept negotiated MCP `2025-06-18` and `2025-03-26` versions, request `2025-06-18` during initialization, and preserve the negotiated version in subsequent HTTP headers so servers such as cua-driver can connect.

### Documentation

- Document explicit `HOME` forwarding for stdio MCP servers such as cua-driver; child processes do not inherit the ambient home directory.

## [0.96.3] - 2026-10-04

### Added

- Add `Alt-V` clipboard paste in primary and side prompts: save supported images as private PNGs under `$MC_HOME/tmp`, show `[Pasted Image #N]` in editor/chat, and send file references for model inspection. Fall back to text when no image is available; keep saved files for resumed sessions.

### Fixed

- Enable local transcript image previews in Herdr through its Kitty graphics passthrough, while retaining TTY, pixel-dimension and unsupported-multiplexer checks.
- Recognize Claude CLI masked-thinking deltas with positive token estimates as generation progress, preventing startup timeouts during active thinking without extending timeout limits.

### Documentation

- Document native clipboard requirements, macOS Option-as-Meta setup, paste limits/timeouts and image retention; update scoped agent guides and generated site documentation.

## [0.96.2] - 2026-10-04

### Added

- Add `/ultrafast [on|off|status]` for catalog-advertised Codex Ultrafast support, including GPT-6 Astra. Share global Fast persistence with mutually exclusive modes and animate the model-label rainbow at twice the movement speed without extra redraws.
- Show loaded skills above the Session Files tree, with separate load counts for skill bodies and reference files. Exclude failed or truncated reads and deduplicate repeated activity events.

### Changed

- Instruct agents to reuse skill content already in context rather than rereading it during a session.

### Fixed

- Treat Codex `default` and `auto` response tiers as unconfirmed routing rather than evidence that Fast was ignored; remove misleading warnings while retaining status explanations. Map legacy and missing-catalog Fast selections to the accepted `priority` wire tier.
- Restore fast transcript scrolling in large sessions by retaining unchanged history blocks during updates and indexing visible rows in completed replies. Preserve copy positions, scroll anchors and streaming cache bounds.

### Documentation

- Document Fast/Ultrafast eligibility, higher usage charges, command behavior, configuration and response-tier limitations; update settings schema, scoped agent guides and generated site pages.
- Reconcile Ma-gi integration acceptance with closed backend/frontend prerequisites and revision-pinned process/native evidence; retain synthetic/live/platform distinctions and historical safety/restoration limits (#819).

## [0.96.1] - 2026-10-03

### Added

- Add explicit `serve --stdio` local-agent handshake/status/shutdown with bounded JSON framing and a new versioned protocol contract (#820).
- Share configuration, instructions, skills, profile selection and approved strict MCP startup between Mission Control and local-agent children; add asynchronous readiness, safe startup errors and bounded cancellation/cleanup (#821).
- Expose owned lazy session creation, exact-ID attachment and bounded revision-scoped chat-history pages for local clients. Preserve writer/active leases, recorded workspace identity, delegated scope and saved preferences; reject unsafe or over-budget history without fallback (#822).
- Stream full agent turns through `serve --stdio` with separate durable-input acknowledgement, redacted message reconciliation, safe activity, run-scoped default-deny approvals and cancellation. Preserve usage accounting and distinguish terminal outcome from history durability; no queued steering or automatic replay (#823).
- Verify local-agent approvals (including real expiry), approved MCP continuation/cleanup and provider pipe-loss/pressure through actual child processes; publish versioned synthetic consumer traces and backend handoff (#824).

### Changed

- Remove correctness tests, doctests, test-only support and all CI workflows; retain 37 opt-in benchmark/profiling workloads and required support. Formatting, compilation and Clippy remain manual verification commands.
- Move tool-result display formatting under `output::tool_display` without behavior changes (#829).
- Group shell, prose, and prompt-injection assessments under `protection` without behavior changes (#830).
- Move provider credential readiness, Codex OAuth and login under `auth`, preserving storage and refresh behavior (#828).
- Extract incremental stream context projection and theme-picker input into focused child modules; remaining production files stay below 1,000 lines (#827).
- Remove seven implementation-only tests, six unscheduled ignored tests and their unused helpers; retain 37 scheduled diagnostics and document coverage limits (#832).
- Split remaining oversized test files and profiling harness by topic; preserve test names and assertions and update diagnostic commands (#833).
- Require explicit provider-summary provenance in local-agent history; omit unverified reasoning records without changing Mission Control hydration (#823).

### Fixed

- Canonicalize the admitted local-agent storage root after normal startup directory creation so equivalent `MC_HOME` aliases retain the same context identity (#846). Previously noncanonical root spellings yield a different digest on the next child launch; canonical spellings remain unchanged. No request replay or automatic conversation substitution.
- Preserve cancellation when Stop or EOF interrupts a Bash approval, instead of classifying default-deny as execution failure (#824).

### Documentation

- Replace test-suite guidance with verification and manual profiling references; update agent guides and generated site documentation.
- Document Mission Control's shared-layer versus single-feature organizing rule (#831).

## [0.96.0] - 2026-10-03

### Added

- Add `tools.budget()` to Code Mode for remaining call, result-byte, runtime, memory, and history allowances. Execution budgets reset per call; durable session-history space remains shared.
- Add **Manage Code Mode tools** under `/settings` → Tools → Code Mode, with independent global/project exclusions at `capabilities.tools.code_mode.disabled`. Project lists can override global exclusions with `[]`; changes require restart.

### Changed

- Raise Code Mode defaults to 200 inner calls and 8 MiB batch history; increase nested session-history allowance to 32 MiB and replay ceiling to 64 MiB.
- Extract hash-edit success text, diff rendering and output bounds into a focused module (#672).

- Extract read activity summaries, path labels and URL sanitization into a focused module (#672).

- Extract view_image provider request builders and image encoding into a focused module (#672).

- Extract appearance theme roles, styles and gradients into a focused module (#672).

- Split Mission Control drain processing, prompt key bursts and frame rendering into focused modules (#672).

- Split bounded session-export discovery and secure archive publication into focused modules while retaining platform gates (#672).

- Split tool-lifecycle hook records, message-phase hooks and subdirectory context discovery into focused modules (#672).

- Split settings editor field definitions and value conversion into a focused module (#672).

- Split activity parent-graph operations and subagent transcript updates into focused modules (#672).

- Split Mission Control fast-mode display state and transcript-cache lifecycle into focused modules (#672).

- Split session-history context injections, subagent hydration and hook event projection into focused modules (#672).

- Split durable conversation replay construction and failed-turn recovery into focused modules (#672).

- Split child worker setup, automatic compaction, agent selection, schema validation and bounded results into focused modules (#672).

- Split input viewports, key classification, printable-key helpers and binding commands into focused modules (#672).

- Separate transcript rendering caches, entry and tool data, streaming control-sequence sanitization and visual wrapping from transcript storage and reconciliation (#672).

- Separate rewind models, planning, path containment and secret redaction, platform-specific file access, atomic mutations, execution, replay context and argument parsing; preserve security checks and cfg gates (#672).

- Split tool display sanitization, bounded JSON scanning, subagent formatting, detail metadata and summary metadata while retaining original display API and redaction behavior (#672).

- Separate prompt semantic history, paste atoms and expansion, deletion ranges, cursor movement and text normalization from public editing operations (#672).

- Save explicit model and requested thinking choices in session history instead of changing global defaults. Resume validates cached availability, preserves saved choices on fallback, and retains preferences through compaction (#776).
- Split each transcript tool card builder and its helpers into per-tool modules, retaining shared bounded previews, error formatting and protection metadata (#672).

- Split modal picker helpers, provider connection/redaction, login/logout, approvals, theme/session/model/capability pickers, usage, system prompt, rewind and field editing into focused modules without changing modal behavior (#672).

- Split agent session configuration, output, preflight requests, cache keys, titles, tool advertising, execution, preparation, continuation, completion, and context-budget errors into focused production modules; preserve persistence and cancellation ordering (#672).
- Split transcript visual-line production code into focused types, scrollback, card/body rendering, copy-range, user-prompt, subagent, assistant, and display-width modules without changing rendering behavior (#672).
- Separate direct-tool and Code Mode permissions, so tools disabled for direct calls can remain available inside batches. Preserve inspection and profile restrictions, MCP approvals, and saved delegation limits on both surfaces. Include subagent profile instructions when subagents are available through either surface.
- Move inline tests from all 16 priority modules into sibling `tests.rs` files. Relocate shared test helpers and group private-state test adapters behind bottom-of-file `#[cfg(test)] impl` blocks, preserving test names and behavior (#673).

### Fixed

- Preserve specific Code Mode termination causes and provide recovery guidance. Distinguish batch-history exhaustion from session-history exhaustion, report call limits, and guide scripts to check read completeness fields instead of source text.
- Resume automatically after agent-requested `magi_control` compaction even when the turn previously recovered from an incomplete or reasoning-only response. Persistence and cancellation checks remain enforced.
- Restore existing session history access for listing, preview, resume, export, append, compaction, permission repair, and pruning (#814).
- Restore release-note mouse-wheel scrolling and seen tracking while header panels are pinned beside the transcript. Unpinned panels and overlays still block reading progress; partially read notes remain unread.

### Documentation

- Refresh repository agent guides, add Code Mode sandbox and execution guidance, and correct settings paths and website-demo contracts.

## [0.95.3] - 2026-10-01

### Changed

- Rename 23 `*_tests.rs` files to the `foo/tests.rs` or `foo/tests/<name>.rs` layout, move `prompt_footer.rs` to `prompt/footer.rs` and `hooks/tests.rs` to `hooks/runtime/tests.rs`, and remove the last 4 `#[path]` attributes. Ignored diagnostic test paths change (for example `tui::render::text_modal_viewport_tests::…` → `tui::render::tests::text_modal_viewport::…`); `ignored-diagnostics.yml` and `docs/features/ignored-tests.md` are updated (#675, part 4).

### Fixed

- Fix dropped release-notes scroll movement during mouse-wheel bursts. Scrolling can reach the end without marking skipped notes as read.
- Keep Codex usage visible in the prompt border when a subscription has no preferred quota window. Fall back to an available window and show its actual duration or label.
- Include the full settings path in parsing errors to identify invalid nested values.
- Restore Rust 1.88 compilation of the skills picker and accept Windows CRLF checkouts when bundling release notes.

## [0.95.2] - 2026-09-29

### Changed

- Report Codex client version `0.159.0` (was `0.156.0`) for the `openai-codex` model catalog and request headers, so the catalog now includes `gpt-6.1-sol`. The cached catalog refreshes automatically on next launch.

## [0.95.1] - 2026-09-28

### Fixed

- Code Mode script errors now report the line and column in the submitted code, for example `unexpected token in expression: ';' (line 2, column 14)`. For syntax errors, the column is where QuickJS says the broken expression starts. The `code_mode` tool description now warns that a backtick or `${` inside any template literal, including `String.raw`, ends the literal or starts interpolation, and says how to escape them.

### Changed

- Exercise stopped stderr capture through a real child process with an extra pipe writer held open, preserving empty and partial output plus the cleanup warning. Replace the reader-only socket test without spawning escaped descendants (#671, coverage follow-up).
- Wait for settings-worker exit in persistence tests before issuing another change. A redraw/result notification can arrive before the worker exits; treating it as idle intermittently blocked the next save and left tests waiting for a result that would never arrive (#671, validation follow-up).
- Check session writer shutdown after external lock-file removal: no cleanup warning or recreated lock, and a fresh writer can enter. Extend the existing cross-process admission/recovery test without changing lock behavior (#671, coverage follow-up).
- Retain queued subagent completion and usage during cancellation whether its worker is still draining or already joined. Cover both schedules explicitly instead of relying on thread timing to exercise the final event drain (#671, coverage follow-up).
- Exercise LSP manager recovery after a server closes stdin while keeping stdout open: reject stale diagnostics, restart on the next edit, and stop after three failures. Remove unused references replies and duplicate initialization from the manager's fake server (#671, coverage follow-up).
- Remove the LSP manager's write-only `notice_emitted` field. Nothing read it or emitted a notice; failure counts, session disabling, cleanup and diagnostics remain unchanged (#671, dead-code audit).
- Build aggregated model catalogs directly around their shared lookup. Move catalog-result seeding into test support, removing the unused mutable seed wrapper without changing one-fetch success/failure caching. Bound the catalog concurrency test's one-shot coordination channels (#671, test-helper audit).

## [0.95.0] - 2026-09-27

### Added

- Add Claude subscription compaction controls under `/settings` → Agent settings: separate thresholds, a compaction reserve, and a toggle that requires another compaction provider when disabled. Claude subscription runs have no per-run compaction-count cap.
- Add opt-in Code Mode for synchronous JavaScript tool batches, with tool discovery, optional compact direct inventory, and configurable execution, memory, and output limits. Enable it under `/settings` → Tools → Code Mode, then restart.
- Keep Code Mode calls on the existing guarded tool path, with approvals, hooks, cancellation, and parent-linked session records. Nested activities remain inspectable; replay includes the outer result and recovery evidence without every intermediate output. Completed effects remain applied after failure.
- Add dedicated Code Mode transcript cards with optional intent, live nested-call progress, compact tool counts, elapsed time, and tracked changed paths. Inner failures and unknown outcomes stay visible even when the script completes; canceled or failed batches retain the partial-effects warning.
- Show estimated model-response tokens on Code Mode cards, counting the outer response, execution evidence, and protection notices rather than summing nested tool outputs. Counts exclude script arguments, separate context injections, and provider framing; they are not billed usage.
- Add dedicated Magi Control transcript cards: `context_usage` shows the percentage and token counts reported to the model; `compact` shows the full context message without preview truncation. Secret redaction and control-sequence sanitization still apply.
- Rework Mission Control around Transcript and Changes tabs, a bordered Transcript, and right-aligned header controls. `Alt-1`, `Alt-2`, and `Alt-3` toggle Activities, Files, and Summary; open panels stack in opening order while Prompt stays available.
- Add `Alt-A` pinning for header panels. Pinned panels sit beside Transcript, join the Tab focus cycle, and hide on Changes without closing. Pinning an empty stack opens all three; unpinning closes that stack.
- Save panel visibility, order, and pin behavior automatically in global `interface.tui.panel_layout` settings. Session switches preserve the layout; application restarts restore it with Prompt focused. This replaces `interface.tui.show_panel_on_startup`; existing values remain in JSON but no longer affect startup.
- Opt-in Bash file tracking (`internal_tooling.jev.bash_file_tracking.enabled`) adds inferred reads, writes, and edits to Session files. Literal reads use local rules; Jev classifies other supported commands within a bounded background assessment. Inferred entries survive session reloads but never grant edit anchors or count as confirmed mutations. Enable it under `/settings` → Internal Tooling with Jev enabled, then restart.
- Bash transcript cards show a separate Jev file-tracking row with inferred file and operation counts, minimum confidence, local handling, or skipped/failed/timeout outcomes.

### Changed

- Enable Code Mode by default (`capabilities.tools.code_mode.enabled: true`). `compact_direct_tools` stays off, so direct tools remain in the inventory. Settings that explicitly save `enabled: false` keep it off; disable it under `/settings` → Tools → Code Mode, then restart.
- Match Code Mode cards to other dynamic cards: bordered `Intent:` text, a fixed-height nested-call feed, shared spinners and completion highlights, and consistent status colors. Show live call counts instead of redundant running/pending labels; preserve reduced-motion behavior, copying, and failure summaries.
- Keep the Code Mode nested-call box visible after the script finishes. Rows keep their final statuses so completed batches show which calls ran.
- Show the full compaction summary in the primary Mission Control transcript card instead of cutting it off at 32 lines or 4 KiB with `… [truncated]`. Summaries stay redacted and sanitized.
- Remove the `{{has_ripgrep}}` prompt template variable and its startup `rg --version` probe; custom prompt overrides using it now fail with an unsupported-variable error. Bundled prompts now push proactive `code_mode` use, autonomous continuation, and dedicated file tools over `bash`, and point to the 0.91.0 feature docs.
- Move `code_mode` guidance from `prompts/tools.md` into a new `prompts/codemode.md` fragment. It is added to the system prompt after Tools only when Code Mode is enabled, and supports user overrides and the same variables as `tools.md`.

- Remove the optional `jev` agent tool and its enable setting. Other Jev features remain available; existing `internal_tooling.jev.agent_tool` settings are ignored.
- Consolidate tool availability under `/settings` → Tools: retire `/tools`, open the existing tool picker from Settings, include Code Mode and Magi Control, and keep tool-specific options in the same category.
- Increase the Bash tool's default timeout from 30 to 600 seconds and its maximum from 300 to 600 seconds. Code Mode host-tool waits do not consume its JavaScript execution budget.
- Jev accepts structured state and question descriptions, pins `jev-1.13.0`, and records the returned model. Bash protection checks destructive effects, credential exposure, privilege, and untrusted execution independently.
- Completion verification separates passed, failed, unknown, and unavailable assessments using bounded history and current-turn evidence. Only supported failures trigger corrective continuation; compaction timing excludes the incoming prompt from historical evidence.
- Fix the ignored `content_search_benchmark_compares_ffgrep_native_and_candidate_engine` harness. Its grep limit check counted file-header lines in ranked output as matches and accepted only `truncated`, but a page cut off by `limit` reports `has_more`. The check now compares `matches_returned` and accepts either flag. It failed the same way at the audit baseline. The other credential-free ignored tests pass; `render_prompt_with_more_than_u16_max_visual_rows_keeps_cursor_and_hit_testing_visible` still fails on tui-textarea-2 0.13.2, as its ignore reason says (#671, ignored-test audit).
- Fix a flaky `bash_file_tracking_records_activity_without_granting_edit_anchors` test. Its fake classifier server accepted connections from a nonblocking listener; on macOS the accepted socket stays nonblocking, so reads could fail with `WouldBlock` before the request arrived. The accepted socket is now switched to blocking before the read timeout is set (#671, ignored-test audit).
- Remove the test-only recent-context token selector and its unreachable compaction-formatting branch; move tail-read retention and redacted-diagnostic checks onto the production session reader, keeping provider replay checks on structured replay (#671, test-value audit).
- Exercise legacy text and message records through structured session replay, preserving their readable contents and order before newer user input. Fresh coverage showed the text case depended on the removed test-only context helper (#671, coverage follow-up).
- Replace the scheduler's test-only failure adapter with a worker-panic scenario through `run_subagents`, checking sibling cancellation, draining and unchanged parent cancellation. Remove the adapter that called cancellation itself instead of testing scheduler error handling (#671, test-value audit).
- Check failed document sync against a language server that has closed stdin: preserve the pipe error and reap the server. Remove stale references handling from the fake server and verify diagnostics across three document versions instead of allowing the fixture to crash after its first change (#671, coverage follow-up).
- Run 37 local ignored diagnostics in a separate weekly/manual macOS CI workflow, with exact-name selection and executable-inventory checks. Include the six PTY-observer/fixture checks and document both new rendering measurements; live/private checks and the known cursor regression remain excluded (#671, ignored-test audit).
- Extend header rendering tests to check pin colors at 60 columns and every cycle-shortcut character in both pin states. Check Summary's idle/running spinner and status in rendered panels over both Transcript and Changes. Retired rail placement and rail-specific accent coloring stay removed (#671, coverage follow-up).
- Give the Claude skill-read overflow fixture margin around its 202,000-token limit. Its continuation estimated 201,999 tokens on macOS, so the test incorrectly expected compaction before a valid second request; the larger fixture crosses the limit after the first skill read without changing production budgeting (#671, validation follow-up).
- Extend activity tests to cover Alt-C with either parent or child selected and require all expansion state cleared. Check automatic tail scrolling through rendered activity rows as well as the existing manual-scroll case (#671, scenario follow-up).
- Add `sync_rejects_deadline_that_already_elapsed` in `src/lsp/client.rs`. The expired-deadline check in `sync_full_document` was covered only when full-suite timing happened to reach it; the test now covers it every run and checks that a rejected sync does not use up a document version (#671, coverage follow-up).
- `tests/foundation.rs` now uses a temporary directory instead of the fixed path `/tmp/magi-code-foundation`, so leftover session files there cannot affect the result (#671, closeout).
- Restore test scenarios that earlier #671 audit parts removed without an equivalent: skill discovery with missing repo and legacy roots, subagent summaries without identity metadata, the full singular subagent transcript line, token projection over each request item type, Rust roles from `highlight_code`, and exact equality with the unclosed-fence fallback. The invalid primary-agent name table again checks that no profile loads. New tests cover the oversized redacted hook payload fallback and repeated reads of a seeded models.dev failure (#671, closeout).
- Restore two scenarios removed without an equivalent: `truncated_output_respects_max_bytes_including_marker` in `src/tools/view_image.rs` (plain ASCII over the cap, where the cut needs no UTF-8 back-off), and a 128 KiB + 1 byte file read in full below the cap in `src/tools/grep/reader.rs` (`large_file_below_cap_reads_all_bytes`, without the deleted `ReadKind` label) (#671, closeout).
- Restore `new_builtin_creates_and_activates_session` in `src/shell.rs`. The only remaining test with the same checks (the "new session: " prefix, an active session id, no session file yet) attaches a HERDR reporter, so `/new` without a reporter was no longer checked (#671, closeout).
- Restore the ignored live test `live_jev_score_returns_valid_distribution`, now in `src/typesafe/tests.rs`. It was the only test that sends a score question to the real TypeSafe service and checks the score range, confidence range, and that probabilities sum to 1; Bash protection relies on those answers. The removed `TypeSafeClient::score` is gone, so the test now calls `ask` with a `JevQuestion::Score`. It still needs `TYPESAFE_API_KEY` and `--ignored` (#671, closeout).
- Restore `question_mark_is_prompt_text_not_help` in `src/tui/input/tests/prompt_tests.rs`. The remaining test types `?` after other text, with activity loaded; this one types `?` as the first character in an empty prompt with no activity, the case a "`?` opens help on an empty prompt" binding would break (#671, closeout).
- Restore `activity_tree_selects_new_tail_when_following_tail` in `src/tui/state/tests/activity.rs` (six root rows, scroll 3) and `selecting_session_tolerates_malformed_jsonl_lines` in `src/tui/sessions/commands.rs` (one malformed line, under the warning cap, including the "switched session" status check). The remaining tests use different inputs (five rows; 100 malformed lines), and the earlier "covered" call rested on reading source, not on running these cases (#671, closeout).
- Restore five more scenarios whose earlier "covered" call rested on reading source while the remaining tests used different inputs: `render_prompt_shows_alt_m_hint_when_idle` and `render_prompt_hides_alt_m_hint_while_running` (full frame with the zai model; the idle test checks the hint is on the prompt's top row) in `src/tui/render/tests/prompt.rs`; `completion_only_compaction_event_creates_one_card` (short summary, no truncation) in `src/tui/sessions/history/tests.rs`; `activity_started_then_terminal_order_is_preserved` (Started then Finished with metadata) in `src/tui/tests/events.rs`; and `markdown_assistant_stream_label_clears_after_finish` in `src/tui/state/tests/transcript.rs`, which keeps the markdown input and visible label checks from `transcript_cache_invalidates_after_assistant_delta_and_label_change` but drops its checks on the deleted test-only `visual_text` cache field (#671, closeout).
- Restore the mixed-detail diff-style scenario in `src/tui/render/activity.rs` as `mixed_activity_detail_with_output_preview_and_embedded_diff_uses_diff_styles`. The remaining diff-role test has no `Output preview:` line before the diff and never checks line order. The restored test uses the original input through the production detail path and checks the line order before the diff: the `Sanitized output preview` heading (added by the production path), `Status: finished`, `Output preview:`, and `Diff preview`. It also checks the diff styles. The deleted test-only `rendered_detail_lines` helper stays deleted (#671, closeout).
- `compact_activity_tree_metadata_falls_back_for_invalid_read_and_non_read_nodes` in `src/tui/activity.rs` now also checks a Bash tool node, which uses the generic metadata fallback. At the audit baseline only `render_transcript_markdown_code_and_boundaries` reached that fallback (found by probing the baseline tests); a fresh coverage run on current main showed that nothing reaches it any more. That test's `bash echo ok` check was removed in the header-panels change (`b906bed3`); why the render no longer reaches the fallback has not been traced (#671, closeout).
- Add `side_shift_tab_moves_focus_between_prompt_and_transcript` in `src/tui/controller/app/side/tests.rs`. The header-panels change (`b906bed3`) removed the two Shift-Tab tests, and main-pane Shift-Tab now switches tabs before reaching the reverse-focus code. That code still runs for the side conversation, but the remaining side test calls the focus methods directly. The new test sends Shift-Tab keys through the side input path and checks prompt → transcript → prompt, with the modal still open and the draft kept (#671, closeout).
- Fix a flaky TypeSafe mock server in `src/typesafe/tests.rs` (`serve_responses`), used by `risky_bash_executes_only_after_approval` and other TypeSafe tests. It accepted connections from a nonblocking listener, and on macOS the accepted socket stays nonblocking, so reading the request could fail with `WouldBlock`. The accepted socket is now switched to blocking before the read timeout is set, as the other mock servers already do (#671, closeout).
- Remove the summary key branches in `classify_keybinding_action` (`src/tui/input.rs`) and its now-unused `summary_viewport` parameter. Since the header-panels change (`b906bed3`), Summary and session-files keys are handled by `modal::classify_modal_key`, which builds the same toggle and scroll commands. Reading the callers of `action_for_key` found nothing that asks for the `KeyContext::Summary` bindings except the help listing. With `unreachable!` placed in those branches, all 4177 library tests still passed; the fresh coverage run at `fdbad52a` showed zero hits on the toggle line and on the scroll-command lines it could map. The five bindings stay in the help listing and now map to no action (#671, closeout).
- In `mouse_scroll_batch` (`src/tui/input/mouse.rs`), the activity-tree and detail branches of the final pane match now return no scroll target, like the other header panes. `layout_for` creates those panes only while a header panel is open, and that case returns earlier in the function, so the old branches could not run. With `unreachable!` placed in them, all 4177 library tests still passed; the fresh coverage run at `fdbad52a` showed them unhit, while the baseline run hit them from `main_pane_wheel_gutters_match_content_but_do_not_start_selection`, which still passes. Header-panel wheel scrolling is unchanged and still goes through the earlier branch (#671, closeout).
- Narrow `text_cell` in `src/tui/input/mouse.rs` to `transcript_text_cell`. Both callers passed `TuiPane::Transcript` as a literal, so its non-transcript width branch could never run; the fresh coverage run at `fdbad52a` showed it unhit. The baseline run hit it from `mouse_activity_tree_opens_details_and_keyboard_preserves_expansion_access` and `immutable_mouse_classifier_emits_click_without_mutating_state`, which both still pass (#671, closeout).
- Audit remaining areas together (`src/herdr`, `src/persistence.rs`, `src/login.rs`, `src/test_support`, `src/skills.rs`, `src/compaction.rs`, `src/summarizer`, `src/thinking.rs`, `src/session_titles.rs`, `src/instructions`, `src/updates`, `src/primary_agents.rs`): remove test-only HERDR helpers `report_summary`, `clear_metadata`, `HerdrTurnReporter::{done, cancelled, blocked}` and the test-only `PresentationUpdate::Keep` variant; tests now call `report_metadata` and `finish_*`. `skill_collision_prefers_repo_then_mc_then_legacy` never checked MC over legacy because repo always won; it now does. Fold `primary_agent_rejects_whitespace_name` into `primary_agent_rejects_empty_or_non_string_name`, which also checks the error message. Remove `title_context_falls_back_to_job_prompt_without_persisted_user_input` (`title_context` returns `job.first_prompt` without reading the session) and a length check implied by an exact vector match (#671, part 27; area tests 210 → 208).
- Audit small areas together (`src/bash_mode.rs`, `src/cancellation.rs`, `src/commands.rs` and `src/commands/`, `src/fast.rs`, `src/path_utils.rs`, `src/process_environment.rs`, `src/prompt_file.rs`, `src/prompt_injection_protection.rs`, `src/typesafe.rs`): `command_registry_registers_mvp_builtins` built a temp skills folder and asserted skill discovery found it, but `CommandRegistry::mvp()` never reads discovered skills, so that setup did not affect anything the test checks. The setup is removed; `skill_discovery_parses_frontmatter_and_skips_malformed` in `src/skills.rs` already checks discovery (#671, part 26; area tests unchanged at 35).
- Audit `src/cli` tests: `command_flags_are_represented_by_clap` only checked that `sessions repair-permissions --yes` parsed as some `sessions` command; it now checks the nested `RepairPermissions { yes: true, dry_run: false }`. `prompt_accepts_yes_and_reads_one_line` now checks that the prompt reads only the answer line. Three MCP CLI tests set `MC_HOME` without restoring it (one never removed it; the others removed rather than restored it, and skipped cleanup on panic); they now use `env.save("MC_HOME")` (#671, part 25; area tests unchanged at 31).
- Audit `src/output` tests: remove `subagents_summary_omits_identity_metadata_when_no_identity_selected`, because `subagents_summary_uses_aggregate_safe_metadata` and `subagents_rendering_does_not_leak_child_secret_payloads` already run tasks without an identity and check the exact metadata list, which has no `identities` entry. `streaming_redactor_emits_long_delimiter_free_text_before_flush` only checked for output after `flush()`, so it could not tell whether text came out before flush; it now checks that before flushing (#671, part 24; area tests 32 → 31).
- Audit `src/diff_review` tests: two tests checked every file in a list without checking how many files there were, so they still passed if files went missing. `recreated_staged_deletions_stay_edited_when_staged_again` now checks that all three files are still listed after `git add`, and `oversized_binary_and_symlink_sources_have_explicit_notices` now checks the file count (3 on Unix, 2 elsewhere) so its "every file has a notice" check can't pass on an empty list (#671, part 23; area tests unchanged at 33).
- Audit `src/tool_output_measurement` tests: `line_rle_round_trips_line_endings_and_literal_bytes` skipped its round-trip check whenever the encoder produced no output, so it passed even if encoding never happened; it now requires output for every repeating input. `codec_merge_keeps_independent_metrics_and_recomputes_savings` recomputed savings but never checked the result; it now asserts the percentage (#671, part 22; area tests unchanged at 35).
- Audit `src/lsp` tests: remove `diagnostics_for_path_returns_cached_diagnostics`. It asserted nothing, its name refers to a function that does not exist, and its sync-then-wait steps are already run and checked by `client_initialize_initialized_sync_diagnostics_references_shutdown` (#671, part 21; area tests 35 → 34).
- Audit `src/tool_display` tests: `hash_edit_display_label_pending_summary_and_diff_match_edit_shape` built a result with an applied diff but never checked it; it now asserts the diff reaches `tool_activity_detail` unchanged (#671, part 20; area tests unchanged at 36).
- Audit `src/rendering` tests: fold `unclosed_fence_does_not_enter_pulldown_path` into `unclosed_fence_streaming_fallback_is_stable` (same input), make the two tilde-fence tests check which render path ran (their old checks passed on either path, and `!lines.is_empty()` could not fail), and remove `recognized_language_uses_non_fallback_roles`, which `rust_tokens_map_to_semantic_roles` covers with specific roles (#671, part 19; area tests 37 → 35).
- Audit `src/appearance` tests: remove `saved_theme_fallback_warning_survives_catalog_warning_budget`. Its bad theme files were written outside the `MC_HOME` that startup reads, and startup never loads the theme catalog, so there was no warning budget for the saved-theme warning to survive. `saved_theme_falls_back_without_changing_settings` now checks that the saved-theme warning is the only diagnostic (#671, part 18; area tests 40 → 39).
- Audit `src/shell` tests: fold `new_builtin_creates_and_activates_session` into `new_session_reports_new_transition_and_clears_title_after_commit` (keeping the check that `/new` doesn't write the session file yet), and fold the plain `/sessions` rejection into the table test for other TUI-only commands (#671, part 17; area tests 41 → 39).
- Audit `src/checkpoints` tests: fold `executor_skips_denied_path` into `executor_skips_unsafe_operation_paths_before_io`. The old test handed the executor an operation already marked "skip" and checked it came back skipped, so it could not catch the executor restoring `.git/config`. The merged test asks it to restore `.git/config` with a real `.git` directory and checks the file is not created (#671, part 16; area tests 46 → 45).
- Audit `src/model_catalog` tests and test-only code: remove the test-only `ModelsDevLookup::get_or_fetch` and its only test. The helper refetched models.dev after a failure, but the real `SharedModelsDevLookup` keeps its first result, including failures, so the test checked a rule production doesn't have (#671, part 15; area tests 70 → 69).
- Audit `src/config` tests and test-only code: drop a hook-settings test the wire tests already cover, remove 3 test-only items (`CustomProviderFastMode::supports_model`, `read_settings_with_session_settings`, `KNOWN_SUBAGENTS_KEYS`). The fast-mode test now calls the real `fast::resolve_fast_capability`. Also fix a race in the root config tests' env isolation that could let another test change provider env vars mid-test: each test now holds one env lock from setup through restore (#671, part 14; area tests 275 → 274).
- Audit `src/hooks` tests and test-only code: remove the test-only free `build_payload` copy, which assembled the hook payload separately from the runtime. The tests' `build_payload` helper now calls `HookRuntime::build_payload` and parses the stdin JSON a hook would receive (#671, part 13; area tests 56 → 56).
- Audit `src/mcp` tests and test-only code: remove the test-only `manager::qualified_name` helper and the test that only checked its output, move the `Display` check into `names::round_trip`, and drop the manager's test-only `MCP_QUALIFIED_NAME_MAX_BYTES` re-export so the tools test uses `mcp::names` directly (#671, part 12; area tests 134 → 133).
- Audit `src/subagents` tests and test-only code: remove test-only scheduler result helpers (`SharedTaskResults`, `record_result`, `finish_results`) and `UsageAccumulator::snapshot`, delete the test that only covered `finish_results`, and fold 3 tests into tests with the same setup, keeping their checks (#671, part 11; area tests 156 → 152).
- Audit `src/sessions`, `src/context` and `src/compaction.rs` tests and test-only code: point session reader tests at the real readers and remove 3 test-only reader copies (`latest_valid_event_timestamp_streaming`, `Session::read_recent_events`, `Session::latest_event_timestamp_bounded`), and drop 4 tests another test already covers (append-failure propagation, wrapper-only recent-context budget, provider-stream-trace kind, tokenizer item variants) (#671, part 10; area tests 241 → 237).
- Audit `src/providers` tests and test-only code: remove the test-only `Provider::service_tier_for_test` method (tests now call the real `requested_service_tier`), drop 5 tests another test already covers (Codex URL, Responses reasoning summary, Anthropic default max tokens, rate-limit backoff table, shared-conversation ordering), and make the encrypted-only reasoning test also rule out `ReasoningSummaryCompleteIdentified` (#671, part 9; provider tests 320 → 315).
- Audit `src/agent` tests and test-only code: move 4 test-only prompt helpers out of production code, share one `event_types` test helper, drop a duplicate steering test, and fix two checks that could not fail (a hash-edit metadata leak check and a canceled title-guard join check) (#671, part 8; agent tests 384 → 383).
- Audit `src/tools` tests and test-only code: drop duplicate read, write, skill-reference and image-serialization tests, merge bash disabled-setting and image truncation tests, move test-only helpers out of production code, and point the image media-type test at the production mapping instead of a test-only copy (#671, part 7; tools tests 404 → 390).
- Remove unused public API: `ChatMessage::tool`, `context::estimate_messages_tokens` and `context::usage_input_tokens`. `McPaths::from_root` is now test-only; use `McPaths::from_root_and_project_dir` (#671, part 5).
- Continue unit-test signal audit across remaining folders: merge repetitive Rust highlight-role, fence-rule, bash-mode and HTTP-fragment tests into table-driven tests, drop a duplicate custom-provider enrichment test, and assert exact LSP framing errors (4,224 → 4,208 tests).
- Remove `logo.png` from the published crate (13.5 MB → 11.2 MB package). The README still shows it on GitHub.
- Remove a committed Bash command audit report (`scripts/output/bash-command-audit.json`, 4.4 MB) and ignore `scripts/output/`. Remove the unreferenced `config/example.settings.json`.
- Duplicate-detection configs (`dupes.toml`, `.jscpd.json`) now exclude `docs/archive` instead of paths that no longer exist.
- Rename 19 small production `mod.rs` files and 11 `tests/mod.rs` files to `foo.rs` + `foo/` style, and drop 4 `#[path = "tests/mod.rs"]` attributes (#675, part 1).
- Rename 9 large `mod.rs` files outside `src/tui` (`agent`, `providers/stream`, `shell`, `model_catalog`, `skills`, `cli`, `commands`, `config`, `instructions`) to `foo.rs` + `foo/` style, remove the now-empty `src/skills/` folder, and update `mod.rs` references in agent guides and feature docs (#675, part 2).
- Rename 7 large `mod.rs` files in `src/tui` (`tui`, `tui/input`, `tui/state`, `tui/controller/app`, `tui/render`, `tui/render/modals`, `tui/events`) to `foo.rs` + `foo/` style and update `mod.rs` references in agent guides, feature docs, site docs and skills. No `mod.rs` files remain under `src/` (#675, part 3).
- Enable `clippy::mod_module_files` in `Cargo.toml` so new `mod.rs` files fail the clippy gate (#675, part 5).
- Every `#[ignore]` test reason now says how to run it: 6 reasons (TypeSafe live score, source highlighting profile, mixed activity render profile, u16 prompt viewport, streaming viewport workload, text modal workload) gained run instructions (#671, part 1).
- Merge duplicate `src/agent` and `src/config` tests into table-driven tests (completion recovery without a tool runtime, startup rejecting bad global settings without rewriting files) (#671, part 3).
- Merge duplicate `src/tui` tests into table-driven tests (prompt context freshness, autocomplete Tab/Enter, `/quit` submission, standalone Ctrl keys), drop a subagents transcript test that only changed the task count, and collapse 7 identical transcript-card test helpers into one `tool_card_state` (4,268 → 4,263 tests) (#671, part 2).
- Drop private cache-field asserts from `src/tui` transcript tests where another check in the same test already covers the outcome (visible label or row changes, or rebuild counters). Width-cache, rebuild and animation-reuse guards stay. Line coverage unchanged at 88.19% (#671, part 4).
- Continue the `src/tui` test audit: remove duplicate tests and checks that could not fail, move test-only helpers out of production files into `test_support` modules, and tighten weak checks (exact 512-line activity detail output, rendered diff styles, a FinalPreview update without metadata). `#[test]` functions in `src/tui` drop from 1,113 to 1,091; no production file in `src/tui` has more uncovered lines than before (#671, part 6).
- Restore `final_preview_replaces_previous_preview` in `src/tui/state/tests/activity.rs`: no remaining test covered a node created by its first FinalPreview and then replaced by a second FinalPreview with no metadata or status, checked through the selected detail text (#671).

### Documentation

- Align README, setup guides, and website copy with Code Mode's enabled-by-default configuration; clarify explicit disabled settings and restart requirements (#769).
- Update agent navigation guides for extracted production modules while preserving existing ownership and security rules (#672).
- Document Code Mode configuration, synchronous SDK, limits, partial-effect recovery, and batching guidance; regenerate the technical documentation site.
- Move retired design RFCs from `docs/rfc/` to `docs/archive/rfc/`, rename `docs/documentation-audit.md` to `docs/documentation-guide.md`, and move the build-time dependency inventory to `docs/build-proc-macro-inventory.md`.
- `AGENTS.md`: new modules use `foo.rs` + `foo/`, not `foo/mod.rs`; existing files migrate under #675.
- Update the website for 0.91.0: add a Code Mode chapter above Activity Tree, rebuild the Mission Control hero around the current header, Transcript/Changes rail, and stacked or pinned panels, and add Jev Bash file tracking. Refresh user, feature, and README guidance for Code Mode, Bash tracking, `/settings` → Tools, and Claude compaction settings; regenerate the documentation site.
- Regenerate the `AGENTS.md` hierarchy: fold the prompt, CLI, command, hook, LSP, output, rendering, shell, grep, and TUI session guides into their parent guides; add prompt ownership, CI semver checks, and site-doc generation to the root guide.

### Fixed

- Keep Claude subscription requests running while text, reasoning, or tool-call output arrives instead of stopping after five minutes total. Retain five-minute startup and inactivity limits, ignore keepalives, and cap each generation at 30 minutes. Timeout errors now distinguish startup, stalled output, and the overall limit.
- Keep Anthropic tool results ahead of interleaved context hints in outgoing messages, including Claude subscription replay, without rewriting saved history. Report upstream HTTP errors before follow-up request denials so the Claude relay does not hide the original failure.
- Preserve prompt-injection decisions through session replay and compaction despite intervening background writes or storage redaction. Save execution evidence before assessment, withhold incomplete or oversized protected output, and warn when replaying legacy unassessed history.
- Check added or replacement prose against prepared file contents under mutation locks. Deletion-only edits skip assessment; service failures no longer request prose rewrites.
- Keep Jev network requests outside the cache lock, prevent same-process in-flight requests from restoring reset entries, and preserve successful assessments when cache writes fail. Cached clients retry transient HTTP failures once within the original deadline.
- Use a 202,000-token input ceiling for every `claude-subscription` model, independent of catalog windows; lower overrides still apply. Reserve 16,384 tokens by default when Claude subscription also compacts, leaving 185,616 for conversation. Separate automatic-compaction thresholds default to 100% and 202,000 tokens, capped at effective capacity. Keep context checks enabled and use effective capacity in `Current Ctx`, `Compact`, and `magi_control.context_usage`.
- Keep Anthropic and Claude subscription continuation counts calibrated to reported input usage after skill reads, using changes in complete provider-visible requests rather than raw skill bodies. Check Claude's local estimate before dispatch so eligible runs can compact before transport overflow. Claude CLI's own prompt check can still reject a request; these counts remain estimates.
- Automatically compact and resume eligible `claude-subscription` sessions when Claude CLI rejects a prompt as too long despite local token estimates. Include saved input and completed tool work, and stop after a second rejection or failed summary without discarding session history.
- Update `rustls` from 0.23.40 to 0.23.45 for RUSTSEC-2026-0285: 0.23.40 accepted TLS 1.3 handshake messages across encryption level boundaries. `reqwest` and `jsonschema` use it, so it covers provider HTTPS traffic. The update also moves `aws-lc-rs` from 1.17.0 to 1.18.1, `aws-lc-sys` from 0.41.0 to 0.45.0, `rustls-webpki` from 0.103.13 to 0.103.15, and adds `pkg-config` 0.3.34.
- Fix `/settings` → Internal Tooling → Completion threshold rejecting decimals such as `0.85`. Accept values from 0 to 1 and keep invalid input editable with a range-specific error.
- Stop session event creation from stalling on a slow or hung `git`: the worktree scope cache no longer holds its lock while running `git`, and a panic while holding it no longer makes later events panic.
- Hook payload cleanup no longer panics on a poisoned lock, which could abort the process during unwinding.
- Fix flaky `session_switch_result_applies_snapshot_and_preserves_critical_events` test: it now joins its real provider worker before cleanup instead of relying on the 50ms test-build cleanup grace period, which a loaded parallel run could exceed (#668).

### Changed

- Internal cleanup with no change in behavior: one shared join-with-timeout helper replaces about a dozen copied polling loops in provider and Mission Control shutdown code; removed three redundant transcript entry clones. Claude relay polling is kept as is, with the reason noted in code.

## [0.91.0] - 2026-09-25

### Added

- Fold and unfold provider groups in `/settings` → Models: Left folds the selected row's group and selects its header, Right unfolds it, and clicking a header's `▸`/`▾` arrow does either. Headers show each group's model count. Fold state lasts until the settings modal closes and is not saved.
- Jev skill suggestion (`internal_tooling.jev.skill_suggestion`, off by default): when a typed prompt clearly fits an installed skill, Jev adds a short user-role note naming it. The note is saved with the session and restored on reload.
- Jev compaction timing (`internal_tooling.jev.compaction_timing`, off by default): between the soft threshold (default 60% of context) and the automatic compaction limit, Jev checks whether a new prompt starts unrelated work and compacts first if so.

### Fixed

- Line up Models tab scrolling and click targets with rendered rows, which were one line off.
- Support JavaScript and JSX syntax blocks in `hash_edit` `.BLK` operations.
- Start Claude CLI in the workspace folder for Claude subscription turns. It previously ran in a new temporary folder each turn, and Claude CLI told the model its working directory was that `.tmp*` folder, which was deleted after the turn and was not a git repository.
- Store file checkpoint snapshots and their folders as owner-only (`0600` files, `0700` folders). Snapshots can hold `.env` files and credentials, and were previously readable by other local users.
- Name the file and failed step in atomic-write errors (for example `atomic write rename failed: <path>`) instead of a bare OS error.

### Changed

- Jev bash protection scores risk against structured level criteria. Routine `git commit` and `git push` now score below the `cautious` cutoff, so `cautious` and `strict` ask for approval less often; high-risk gating is unchanged.
- Internal cleanup with no change in behavior: removed six unused render helpers; switched lint suppressions from `#[allow]` to `#[expect]` and removed eight that no longer applied; added a `[lints]` table to `Cargo.toml` so local `cargo clippy` flags new `#[allow]` attributes; renamed the agent turn entrypoints to `run_turn` / `run_turn_untracked` and moved test-only `run_print_*` wrappers into test code; moved six large inline test modules into sibling `tests.rs` files.
- Internal cleanup with no change in behavior: split four long functions into named steps: the Mission Control event loop, the auto-compaction run loop, the agent turn loop (`run_turn`), and subagent setup and failure handling (`run_one_subagent`). Input and tool calls are still saved before provider work, and cancellation checks still run at the same points.
- Remove token-triggered streaming reminders (TTSR) and the `agent.reminders` setting. It was off by default. If you turned it on, its guardrail stops silently: there is no warning, and existing `agent.reminders` blocks still load but do nothing. Old `ttsr_injection` session events stay hidden on replay.
- Replace the website's hero-only Canvas2D particle field with a page-wide WebGL2 spiral galaxy whose camera moves through five scroll stages (hero, Activity Tree, diff review, agents, install), with section-entrance pulses, pointer tilt, adaptive quality, and translucent cards; soft text backings and a headline drop shadow keep copy readable. Pause motion, reduced motion, and forced colors still freeze, still, or hide it.
- Play a synthetic session once in the website's hero Mission Control replica: prompt typing, transcript cards, Activity Tree, Session files, status, and usage, ending on `run complete`. Rail tabs follow the TUI order (Activity, Diff, Summary); Activity and Diff are clickable. Session edits populate a Diff view mirroring the TUI (Files, Original, and whole-file Diff columns), and the Diff tab shows a `●` badge until opened. Reduced motion and no-JavaScript keep the static welcome screen.

## [0.90.5] - 2026-09-24

### Added

- Show live reset countdowns on the Mission Control prompt border for Claude's five-hour quota and Codex's five-hour or weekly quota; retain window labels when reset times are unavailable or past.

### Fixed

- Keep Claude subscription conversation history in its original order: the relay now restores host message order that Claude CLI rearranged during replay and marks the end of history for prompt caching, so later turns reuse cached history instead of only the system prompt and tools.

### Changed

- Remove unused `walkdir` dependency and dead internal settings re-exports; limit test-only helpers to test builds.

### Documentation

- Document Claude subscription in troubleshooting, installation, `/login`, security, and prompt-construction guides; describe how Claude CLI receives the system prompt and tool definitions.
- Regenerate website documentation, adding Claude subscription and release notes 0.89.1 through 0.90.4, and add Claude subscription to the landing and features pages.

## [0.90.4] - 2026-09-23

### Fixed

- Show Claude CLI's sanitized prompt-too-long error when replay exceeds its effective limit, including guidance to compact or start a new session; preserve full history.

## [0.90.3] - 2026-09-23

### Fixed

- Use the selected Claude subscription model's cached context window for context budgeting and the Mission Control prompt border instead of the default 128,000-token limit.
- Update the prompt border's context total immediately after a model switch and prevent late startup data from replacing the newly selected model's total.

## [0.90.2] - 2026-09-23

### Fixed

- Show the rejected Claude CLI tool name or unexpected prefix in the turn error and saved session record, without logging raw response data.
- Explain when Claude CLI attempts additional model requests rather than reporting an incomplete relay.

### Changed

- Allow up to 300 seconds for Claude CLI and its upstream relay, up from 180 seconds.

## [0.90.1] - 2026-09-23

### Fixed

- Find Claude Code at `~/.local/bin/claude` when it is not on `PATH`, allow slower CLI startup (WSL), and report the exact reason Claude subscription is unavailable.

### Documentation

- Document Claude CLI lookup and that native Windows users should run magi-code inside WSL for Claude subscription.

## [0.90.0] - 2026-09-23

### Added

- Add Claude subscription support through installed Claude CLI, with host-owned tools and cached model candidates from models.dev.
- Show Claude subscription quota in the Mission Control prompt border, refreshed in the background.

### Changed

- Reorder Mission Control right rail to Activity, Diff, Summary; `Alt-2` now selects Diff and `Alt-3` selects Summary.

### Fixed

- Ignore stray `context` on `magi_control` context-usage requests instead of failing; clarify action-specific tool guidance.
- Isolate MCP tests from project-local `.mcp.json` so developer configurations cannot fail the test suite.
- Avoid failing agent turns on transient process-group signal errors when cleanup confirms all child processes exited.
- Count cached input tokens for Claude subscription models so prompt context usage no longer stays at 0%.

## [0.89.1] - 2026-09-22

### Added

- Show muted bottom-right token estimates on prompts, responses, and tool cards, including write, hash-edit, Bash, grep, and file-listing activity.

### Fixed

- Expose account-available GPT-6 Sol and GPT-6 Luna models through the Codex model catalog.

## [0.89.0] - 2026-09-22

### Added

- Add a Jev setting, disabled by default, for showing successful completion-check diagnostics while keeping warnings visible.

### Changed

- Request detailed OpenAI reasoning summaries instead of provider-selected automatic detail.
- Show Jev tool assessments as soon as they complete and group Jev and intent details in bordered transcript sections.
- Refine transcript cards with hidden read results, inline read counts, Bash syntax highlighting, and ten-line grep and hash-edit previews.
- Tighten Mission Control presentation with scrollbars in settings lists, a compact themed transcript header, corrected hotkey highlighting, and a steady block cursor.
- Always load skill files and references in full, rejecting local-file line selectors on `skill://` targets.

## [0.88.0] - 2026-09-21

### Added

- Add a persistent website theme selector with every built-in magi-code theme, recoloring the site and Mission Control examples from the same semantic palette.
- Let agents attach bounded must-preserve context to `magi_control` compaction requests so key state reaches the continuation summary.
- Add a `magi_control` context-usage action that reports current context-window percentage and token counts.

### Changed

- Replace technical completion-verification notices with plain-language messages; keep internal check names and error details in session diagnostics.
- Remove Jev compaction verification, its settings, status indicators, and website claims. Normal compaction and other Jev features remain available.
- Remove the standalone ASCII M from empty transcript screens while retaining the MAGI-CODE wordmark, and remove the W status from the landing-page example.
- Keep the right-column tab rail visible when its panel is hidden, prevent Tab navigation from reopening it, and clarify panel and tab shortcuts in the transcript header.

### Documentation

- Archive legacy ADRs, PRDs, and implementation plans; refresh documentation links and rewrite the README around inspectable agent work, quick setup, and the project website.

## [0.87.0] - 2026-09-20

### Changed

- Keep model catalogs cached until an explicit refresh instead of expiring or refreshing them automatically.

### Documentation

- Add a landing-page section for current Jev-native judgments, protections, and verification features.
- Add task-oriented user guides, separate current technical contracts from historical records, and correct settings, provider, session, tool, and integration guidance.
- Package the documentation landing page and user guides with the crate.
- Correct landing-page claims about tool visibility, worktree diffs, skills, and documentation paths; label the Mission Control preview as illustrative.
- Publish generated technical documentation and a practical feature guide on the project website, with responsive navigation, local search, syntax highlighting, copy controls, and current-section indicators.
- Document the live Cloudflare Pages deployment at `https://magi-code.app`, custom-domain DNS, and automatic deployment of website changes from `main`.

## [0.86.0] - 2026-09-19

### Added

- Add an opt-in `jev` agent tool for typed Choice, Score, and Noul judgments when Jev tooling is enabled.
- Agents can use Jev to check completed work before replying. This setting is off by default.
- Cache identical Jev requests under `$MC_HOME/cache/jev`, show cache hits on Bash, write, and hash-edit cards, and add an Internal Tooling action to reset cached responses.
- Add optional Jev checks for prompt injection in selected tool results, defaulting to web output. Users can choose protected tools with a multi-select setting; cards show raw probabilities, impact, confidence, and resulting action. Raw results stay in session history; provider output can remain unchanged, carry a warning, or be withheld for quarantine or user review.
- Add an optional Jev quality gate for compaction summaries. It checks preservation and unsupported claims before boundary activation, allows one bounded regeneration, and records cutoff-bound diagnostics.

### Documentation

- Document Jev-native agent judgments, Bash and prose checks, prompt injection protection, completion verification, cache behavior, and setup; link the guide from the README and feature index.

### Changed

- Limit Jev prose protection to write and hash-edit calls; Bash retains its command-risk check.

## [0.85.0] - 2026-09-19

### Added

- Jev checks comments and documentation before `write` and `hash_edit` run. Checks include target filenames and allow concise technical prose when its terms add useful precision. Users can set thresholds and API failure behavior; the default humanized threshold is 0.65. Cards show every Jev result. Rejected changes show a short preview and tell the agent to load `$writer-humanizer`, revise the prose, and retry.
- Add a standalone Bash session-audit script, reusable JSON report, and interactive HTML viewer for finding repeated shell workflows and script candidates.

### Changed

- Group Models settings into provider cards with provider-wide enable/disable controls, and replace enum-backed text inputs with selectable options.

- Clarify `magi_control` guidance around session management, finite context capacity, and proactive compaction at reliable stopping points.

## [0.84.0] - 2026-09-16

### Added

- Add `magi_control` with agent-requested compaction, automatic continuation, singleton-call enforcement, and an Internal Tooling setting that controls action availability.
- Add optional TypeSafe Jev bash protection with risk presets, interactive allow/deny confirmation, configurable API-failure policy, and `relaxed` defaults.

### Fixed

- Normalize OpenAI-compatible Responses history for llama.cpp and gateways: mark assistant messages as `type: message` and keep function calls paired with outputs before interstitial items.
- Reload saved settings for future actions and refresh current Mission Control skills, autocomplete, image policy, compaction display, and subagent card layout without restarting.
- Group `/skills` entries into source-directory cards with independent mouse scrolling and clickable enable/disable rows.
- Show session metadata write failures in a transcript error card with the underlying redacted cause and recovery guidance instead of writing into the active terminal.

### Changed

- Show web operation, target, result count, truncation state, and bounded output previews in transcript cards and activity tree entries.

## [0.83.2] - 2026-09-15

### Fixed

- Keep transcript position stable after manual scrolling while new output arrives. Resume automatic scrolling only when the user scrolls back to the bottom.

## [0.83.1] - 2026-09-15

### Added

- Add clickable `[Esc] close [X]` controls to modal headers, preserving existing cancellation, unsaved-change confirmation, and save-in-progress protections.

### Documentation

- Refresh the project website with Activity Tree and Selected Activity Detail examples, clearer copy, and responsive typography.

## [0.83.0] - 2026-09-14

### Added

- Add explicit subagent inspection mode with schema and dispatch enforcement. Preserve original delegated tasks, fixed tool/path ceilings and acknowledged steering independently of compaction summaries and across session replay; invalid new-format policy state blocks execution.
- Add local-only Codex request-prefix diagnostics with turn-scoped salted fingerprints, attempt timing, and routing-header presence; never persist raw routing values or fingerprint salts.
- Add `scripts/audit_tool_usage.py` to reproduce the September 12–14 session audit, reporting tool usage, failures, output sizes, and AST-tool retry and fallback patterns with the original cutoff and session exclusion.

### Changed

- Display `/system-prompt` as scrollable source cards with per-section token estimates for system instructions, tools, subagents, skills, injected instruction files, and the selected primary agent. Preserve prompt order and show the full-prompt estimate separately.
- **Breaking:** Require a nonblank `intent` for `bash` calls and show it above the command on transcript cards. Preserve older transcript entries and automatically supply intent for manual `!` commands and prompt-context commands.

### Fixed

- Send stable Codex conversation-affinity headers and forward server-issued routing state across retries and tool continuations within a turn, isolating new turns, child sessions, and account ownership changes.
- Preserve structured file-mutation evidence independently of model summaries through restores, compaction, and resume, including partial edits. Count shell calls without claiming their filesystem effects or restoration completeness are verified.
- Add `Ctrl-J` as a portable prompt-newline fallback and `Ctrl-Enter` as an alias where supported. Keep `Shift-Enter` unchanged and document that terminals which drop Enter modifiers, including some WSL setups, require `Ctrl-J` to avoid submitting.

## [0.82.1] - 2026-09-14

### Changed

- **Breaking:** Restrict `read` to local files and skills. Remove `session://`, `issue://`, and `pr://` targets and the legacy `offset`/`limit` parameters; use per-target line selectors such as `file.rs:20-40` instead.
- Simplify the `web` tool description by removing backend implementation details and duplicated parameter guidance while preserving usage constraints and result caveats.

### Fixed

- Avoid sending repeated unchanged skill bodies when a complete matching read remains in the outgoing provider request. Preserve full displayed and recorded results, recheck every explicit read, and count the same projected content used for execution.

## [0.82.0] - 2026-09-13

### Added

- Add themed horizontal scrollbars to all three Diff panes, with Shift+mouse-wheel and native horizontal-wheel/trackpad scrolling to reveal long lines and paths.
- Added **Show panel on startup** under Settings → Other → Appearance, stored as `interface.tui.show_panel_on_startup`. Defaults to showing the Panel; users can start with it hidden and still show/hide it with Alt-A without changing the saved default.

### Changed

- Separate `/theme` into Dark and Light tabs. Open on the current theme’s tab, switch with Tab or Shift-Tab, and search within the active tab while keeping live previews.
- Reduce repeated request preparation by sharing conversation and HTTP-body storage, reusing validated preflight token counts, and scanning only new Chat Completions reasoning-delimiter candidates.
- Reduce multiline streaming transcript work with validated completed-prefix indexes and viewport-only row formatting; retain full formatting for unbroken responses. Render system-prompt and session-preview text without document-sized cell buffers.
- Allow calls to the same MCP server to overlap while keeping connection teardown exclusive and shared OAuth token refresh serialized.

### Fixed

- Make `find` cancellable and limit traversal to 100,000 entries and a cooperative 10-second deadline, with explicit partial-scan and count metadata.
- Honor edit-diagnostics deadlines and cancellation while waiting for LSP server locks; skip busy servers during idle maintenance.
- Keep subagent replies in activity-tree order around tool calls, so final answers appear after the tools instead of updating an earlier reply. Restore complete reply previews when streaming updates are dropped.
- Preserve Diff wheel distance when batching mouse events, keeping gestures in different panes, axes, and directions separate.
- Allow `null` for unused `ast_grep` arguments so providers that require every field can express valid outline and search calls. Clarify mode-specific instructions and return offending field names with omit-or-null correction examples.

### Documentation

- Document performance repair boundaries, synthetic render comparisons, and the separate pre-existing long-JSON-secret streaming-redaction follow-up.

## [0.81.0] - 2026-09-08

### Added

- Added OpenAI to `/login` as a custom-provider preset with `OPENAI_API_KEY` and the models.dev `openai` catalog.
- Added an optional models.dev provider override to the provider login details form.
- Automatically rename the active Herdr workspace from its generated session title using lowercase, hyphenated words, omitting `a`, `an`, `the`, and `of`. Git branches and worktree directories are unchanged.
- Color-code Diff file rows with W for new files, E for edited files, and D for deleted files.
- Added a Refresh button and F5 shortcut to the Diff tab to clear diff caches and rescan files while preserving drafts and allowing pending comment saves to finish.

### Changed

- Moved built-in tool descriptions into `src/tools/capability.rs` and removed the separate Markdown files without changing provider-visible text.
- Resize the login modal to 60% × 40%, format Codex authorization instructions, and add Open Browser (Alt-O) and Copy URL buttons. Keep compact terminals usable and expose long URLs through Page Up/Down.
- Moved Session Files from Summary to Activity, replacing the selected activity detail pane. Click an activity or press Enter to open its scrollable details modal; Escape closes it.
- Removed curated Git/Cargo output compression and `capabilities.tools.output_compression`. Provider continuations retain captured output; failed-search diagnostics, existing output limits, history compaction, and offline measurement remain unchanged.
- Replace the Diff tab's file count with a colored dot for unseen changes, clearing it when the diff is viewed. Detect content edits even when the file count stays the same.
- Added a thick black surround on all four sides of Mission Control modals without changing their layout or controls.
- **Breaking:** Removed the application service, Unix daemon, `--app` option, and public Rust `PersistentService` API. Conversations use Mission Control; frontend service integrations are no longer supported. The [retired protocol RFC](docs/archive/rfc/0002-persistent-service-protocol.md) preserves the historical design.
- Custom OpenAI-compatible providers now default to the Responses endpoint, including when `use_responses_endpoint` is omitted. Set it to `false` to use Chat Completions; explicit overrides are preserved when saving settings.
- Enabled automatic compaction by default at 80% of the model context window, with no fixed token threshold. Explicit settings overrides remain unchanged.

### Fixed

- Removed the blank cell above the Diff tab's unseen-changes dot.
- Removed the blank cell between the Diff tab's unseen-changes dot and its label.
- Show all available release notes for skipped updates in version order, retaining partially read notes across launches instead of showing only the newest release.
- Show expanded prompt-tag content, including `#diff-changes` comments or expansion errors, in submitted transcript cards for initial and mid-run messages.

### Documentation

- Replaced the README logo with the updated image.

## [0.80.2] - 2026-09-08

### Added

- Show `(/update ready)` in a distinct color beside the version in the prompt footer when an update is available.

### Fixed

- Show unseen release notes after `/update` restarts Mission Control while restoring the saved conversation. Press Esc or submit a prompt to return to the conversation; partially read notes remain unseen.

### Changed

- Moved subagent token, cache, context, and elapsed stats onto the activity container’s top-left border, removing the separate stats row.

## [0.80.1] - 2026-09-08

### Added

- Added persistent inline prompt-history suggestions shared across sessions and linked Git worktrees. Right Arrow accepts the visible suggestion; a brighter display-only arrow hints at acceptance. Tab, Enter, and token completion keep their existing behavior.
- Remember original steering messages only after durable saving and acknowledgement, excluding automatic continuations and failed submissions.

### Changed

- Unified Mission Control modal containers with Side-style plain borders and a shared primary background, names at the top left, state-aware Esc hints at the top right, and shortcuts on the bottom border. Normal modal sizes default to 60% × 60% and stay within 30–80% per dimension; diff comments use a compact 40% × 20% layout.
- Shared Settings-style tabs with the subagent viewer and provider login flow; future login steps appear muted and cannot be skipped.
- Expanded welcome release notes into a bordered, full-width scroll area with a scrollbar, hiding hotkey and command help and the prompt invitation while notes are shown. Scroll with the mouse wheel or Alt+Up/Down instead of Page Up/Down.
- Reduced transcript card headers to one information row by removing their blank top and bottom rows; user cards and body spacing are unchanged.

### Fixed

- Fixed `/`, `@`, `$`, and `#` autocomplete menus staying dismissed after Escape when their trigger text is edited or deleted and retyped.
- Hid the disabled `[Alt-A] Show/Hide Panel` shortcut hint in the `/side` modal.

### Documentation

- Documented prompt-history storage, limits, privacy exclusions, and how to disable or clear suggestions.

## [0.80.0] - 2026-09-08

### Added

- Added bundled release notes below the welcome rabbit on the first eligible launch of each version. Use Page Up/Down for longer notes; global settings record the version only after every page is displayed. Resumed sessions and initial prompts leave notes unseen.
- Added Mission Control's Diff tab with a changed-file tree, original and changed source, synchronized scrolling, themed syntax highlighting, and persistent line comments that can be resolved or deleted and remain available when stale.
- Added explicit `#diff-changes` prompt context for unresolved review comments and their locations; comments are not included automatically, and the tag does not include code diffs or a file list.
- Added the Unix-v2 `application_resources_v1` profile with session tools and skills, safe source capture, immutable revision authorization and manifests, authenticated reconnect, secret rotation, idle expiry, bounded evidence, and real-daemon tests. Linux and Companion delivery verification remain pending.
- Added `/side` for an independent agent conversation with its own context, session ID, and provider/model settings. It keeps running when hidden and supports `/reset` without affecting the primary session.
- Added a compact, transcript-only side modal using the shared cards, with a simplified welcome screen and a background activity indicator.
- Added a steering prompt to the live subagent viewer using the main editor's styling and skill completion, without slash commands. Enter steers the selected subagent; Alt-C recalls queued input or cancels only that subagent. Each subagent keeps its own draft, and unprocessed steering remains recoverable after failure or cancellation.

### Changed

- Retired application-service wire v1 and `--app service` without a compatibility shim. Frontends use persistent Unix wire v2 on macOS/Linux; no Windows service transport is added. Explicit wire validation, exact daemon package matching, reconnect/ownership rules and safe helper selection remain required. Shipping a v1-removing Companion helper pin is gated on coordinated verification with Companion #25, not established by backend-only checks.

- Removed falling rain from the welcome screen while keeping the animated logo and welcome content.
- Sized the subagent viewer to 60% of terminal width and height, with a single typing row and no gap below the prompt. Its dark background matches the transcript while preserving card header/body colors and spacing.
- Renamed the primary-agent config directory from `primary-agents` to `agents`. For the next few releases, launch automatically renames the old directory when `agents` is absent; existing destinations and legacy symlinks are left untouched.

### Fixed

- Reduced image-card redraw work by retaining unchanged placements and combining adjacent image rows during scrolling; added one-cell padding around previews.
- Show a child-scoped “Steering injected” card after steering is persisted, between the subagent's responses.
- Recovered missing streamed text from durable assistant records while preserving tool order, kept service session ownership through title cleanup, and synced failed-append rollbacks before reporting success.
- Bounded MCP/LSP child-stdin writes by deadlines and cancellation; rejected special files and oversized input in local reads and lock inspection.
- Opened Windows MCP login URLs without a command shell, sanitized remote terminal controls in MCP diagnostics, and repaired insecure session files even beneath private directories.
- Handled fragmented OAuth callbacks and unrelated connections without losing valid login attempts; reported state-validated authorization denials promptly.
- Moved login/logout storage work off the UI thread, preserved theme-save results when event delivery fails, and limited concurrent theme catalog loads and read-worker shutdown waits.

### Documentation

- Added a release-notes template and an explicit proposal-and-approval step to the release process. Approved notes explain how to use new features, summarize fixes and changes, and supply both the bundled welcome text and GitHub release body.
- Made the v2 service schema, domain DTOs, errors and limits independent of retired v1 documentation; updated launch examples and RFC-0002 with the retirement decision and separate release gates.
- Documented shared bounded I/O helpers, authentication/theme worker ownership, and service title cleanup.
- Regenerated the agent-guide hierarchy, consolidated four smaller guides into parent guidance, and corrected stale paths and service contracts.

## [0.79.0] - 2026-09-07

### Added

- Added `/settings` with grouped Global/Project settings, validated drafts, explicit saving, and model availability controls. Saved changes require a restart.

### Changed

- Renamed `/setmodel` to `/model` and replaced `/models` with `/settings` → Models.
- Made model selection cache-only; use **Refresh catalog** in settings to fetch models. Startup catalog loading is unchanged.

### Fixed

- Fixed OAuth MCP notification workers calling blocking authentication code inside the async runtime, which could panic and disrupt TUI typing. Background worker panics now preserve terminal input modes and report their source location after cleanup.

## [0.78.0] - 2026-09-07

### Added

- Added cache-preserving reasoning-effort changes for primary OpenAI Responses `gpt-6-astra` conversations, with durable session replay and a disabled-by-default experimental Codex opt-in for the same model.
- Added local-only Kitty graphics previews for `view_image` cards and completed assistant Markdown in Kitty and Ghostty, with bounded background loading and text fallback on other terminals.
- Added opt-in mixed-card rendering profiles for 30,000 activity nodes and explicitly supplied private session copies, with bounded reads and aggregate-only output.
- Added a Codex quota indicator before the prompt's model controls, showing weekly usage for Pro and five-hour usage for other plans, with activity-gated five-minute refreshes.
- Added Codex-backed `web` search using the active `openai-codex` model and existing login; other providers continue to use Exa.
- Added context usage and elapsed time to subagent cards, plus session active time in the prompt footer; completed session intervals are restored on resume, and idle time and overlapping children are not counted twice.

### Changed

- Removed legacy `settings.json` schema migration and `.pre-v2.bak` creation; existing settings and backups are no longer rewritten at startup.
- Changed Alt-C during a run to restore queued steering to the prompt for editing, joined by newlines and preserving any existing draft; with no steering queued, Alt-C cancels as before.
- Moved primary-agent cycling to Alt-P and made Shift-Tab cycle panes backward; Esc still focuses the prompt and Alt-A still toggles the right column.
- Moved MCP server definitions from `settings.json` to global and project `.mcp.json` files, with environment expansion and project overrides. Servers now require explicit approval through `/mcp`; approvals stay in global settings and apply next launch. Existing definitions require manual migration.
- Replaced the welcome-screen artwork with a larger MAGI-CODE logo while preserving its color shimmer and compact title on smaller panes.
- Moved direct URL fetching from `read` to `web open`, removing the Exa key requirement for opening pages while retaining cached references.
- Removed the `web find` operation and its `offset` argument. Codex search returns cited summaries and does not support domain or date filters.
- Reduced welcome-screen redraw work by caching text and logo frames, skipping hidden rain cells, and combining animation-only draws with queued input without changing the animation's appearance or speed.
- Moved update notices out of the transcript into a themed box below the welcome screen's prompt invitation.

### Fixed

- Enlarged transcript image previews, matched their background to the card body, and removed the label overlapping image pixels.
- Grouped terminal frame updates to prevent intermediate cursor positions flashing as white blocks during welcome-screen animation.
- Preserved cached Codex reasoning capabilities after catalog expiry so assigned subagent reasoning levels no longer silently fall back to default until `/models` is run.
- Added a trailing space after right-aligned card-header timestamps without wrapping narrow headers.
- Improved `@` file suggestions with filename-first ranking, explicit dotfolder targeting, shared tool ignore rules, and ordinary-file collection before dotfolder contents; always exclude `.git` internals.
- Render Markdown tables in cards with aligned columns, bold headers, cell wrapping, and a vertical fallback for narrow cards.
- Disabled MCP GET/SSE redirects so notification requests cannot forward configured headers or session identifiers to redirected destinations; added regression coverage.
- Replaced `/usage`'s quota-axi dependency and Claude Code quota integration with direct Codex API requests using magi-code's login, bounded requests, and no stale-data fallback.
- Fixed `/update` to close idle Mission Control automatically before installation and session relaunch, without requiring a manual quit.

### Documentation

- Published the application-resource wire contract and updated RFC-0003 with implemented decisions, limits, and remaining cross-application verification.
- Updated the application-service guide with persistent Unix v2 launch, reconnect, control, and ownership behavior; clarified stdio v1 cancellation, persistence failures, errors, and turn limits.
- Corrected feature documentation for settings, replay limits, tool safety, hooks, retries, direct shell commands, provider logout, daemon versions, and color behavior; repaired benchmark commands, artifact guidance, and feature index coverage.
- Recorded release-build CPU, memory, input-to-terminal-output, and mixed-session rendering baselines with website-ready JSON, loading costs, and measurement limits.

## [0.77.1] - 2026-09-06

### Fixed

- Fixed Windows text-key release events splitting prompt paste detection and allowing pasted newlines to submit messages.

## [0.77.0] - 2026-09-06

### Added

- Added a theme-aware empty-session welcome screen with MAGI CODE glyphs, a rabbit, common shortcuts and commands, and a compact layout for smaller panes.
- Added Cargo-based `--update` and `/update`, with startup and four-hour update notices, custom installation roots, Windows executable relocation, and exact-session restart after an idle TUI update.
- Added macOS/Linux lifecycle CI partitions with per-platform logs, test outcomes and fixture identities for persistent-backend release review (issue #505).
- Added local acceptance regressions for active-turn crash without replay, staged activation, uninitialized connection expiry, claim sequencing, synthetic login-commit cleanup, standalone writer admission, production persistence-failure reporting and automatic idle admission ordering (issue #505).

### Changed

- Added a blank line below the welcome tagline and renamed its headings to “Useful hotkeys” and “Useful Commands”.
- Enhanced the welcome screen with a shimmering MAGI CODE logo, theme-colored background rain, and separate Hotkeys and Commands headings. Animations respect reduced-motion and color settings.

### Fixed

- Resolved Windows unused-code and import warnings by removing unused helpers and limiting Unix-only code to Unix builds.

### Documentation

- Documented Cargo update requirements, session restart behavior, platform limits, and recovery steps.
- Updated backend readiness with passing local macOS checks and [CI run 34008178878](https://github.com/magimetal/magi-code/actions/runs/34008178878) blocked before jobs started by billing/spending limits. Distinguished missing OS/security evidence from separate packaging/Companion gates (issue #505).

## [0.76.0] - 2026-09-05

### Added

- Added durable session-wide primary and subagent usage totals that survive resume and compaction, plus a compaction-threshold display.
- Added debug scroll-to-draw measurements and synthetic transcript and subagent-popup scrolling profiles.
- Added private macOS/Linux Unix daemon commands with canonical workspace/state identity, bounded authenticated connections, lifetime locking, safe idle stop, and an immutable executable launch contract (issue #503).
- Added prompt-based session rewind with conversation-only, files-only, and combined modes. Conversation rewind opens a new session before the selected prompt, preserves the original history, and restores the prompt for editing.
- Added the persistent service core and Unix daemon protocol v2: turns survive frontend disconnect, control claims are fenced, reconnect snapshots and operation lookup are bounded, and session leases remain held through persistence and cleanup (issues #502 and #503). Stdio remains protocol v1 with cancel-and-drain behavior.
- Added a spinner above the Summary tab label that animates while the summary agent runs and stays muted and still when idle, with reduced-motion support.
- Added a moving prompt scanner, active-card dot spinners, and brief success highlights in Mission Control, with reduced-motion support and no changes to saved history or copied text.
- Added a Session files folder tree below the Summary log in a 40/60 split, with read/write/edit labels, independent scrolling, and bounded display of recorded file-tool activity.
- Added reusable synthetic application-service consumer fixtures and negotiation/lifecycle checks for frontend integration (issue [#497](https://github.com/magimetal/magi-code/issues/497)).
- Added Mission Control session summaries with Start/Stop controls, `/summarize-start` and `/summarize-stop`, live primary/subagent observation, and saved per-session logs. Configure the summarizer provider, model, reasoning, prompt, and automatic start in `agent.summarizer`.

### Changed

- Reduced input/output token fields to four cells without changing cache spacing, shortened the prompt label to `Current Ctx`, and removed the working directory from the transcript header while keeping the branch.
- Combined subagent token and cache readouts into one compact row and moved the shaded live activity feed inside the same border.
- Moved working directory and branch beneath the transcript session heading, combined model and agent controls on the prompt's top border, and moved the version to its bottom border. Removed the separate footer row and Fast label, and clarified current context and compaction labels.
- Reduced Mission Control scrolling and selection work with cached history positions, borrowed transcript lines, and reuse of completed streaming lines while preserving whole-input sanitization.
- Scoped subagent-popup caches to the selected task, bounded retained card content, and rendered only visible rows.
- Inset subagent feed backgrounds by two cells on each side so recent actions sit within the card body, including empty feed rows.
- Made subagent tabs and their matching headings more prominent, moved intent above bordered token/cache rows, and gave recent actions a distinct background. Removed Follow Live; task selection now stays on the chosen tab.
- Typing `/` now focuses the Mission Control prompt and inserts the character, just like typing a letter or number, including during rapid typing.
- Added one cell of horizontal padding on each side of user messages and made other transcript-card headers three rows tall with content in the middle row. User messages remain headerless.
- Added theme-aware coloring to read, write, hash-edit, and grep transcript cards for paths, counts, search patterns, and changed lines, without changing card text or copying.
- Unified subagent-card usage formatting with the prompt border, including compact counts, aligned labels, separators, and colors.
- Added spacing above the Session files tree and Summary tab spinner, and theme colors for read, written, and edited files and their legend.
- Included Summary and Session files in normal Tab navigation, removed the `f` pane switch, and kept prompt focus when selecting Summary.
- Matched subagent-card input, output, and cache-read colors to the prompt border while preserving labels, counts, and narrow-width layout.
- Unified Mission Control scrollbar symbols, arrows, and theme colors across main panes, Summary, Session files, and modals.
- Styled prompt-border usage with theme colors and fixed-width fields, removed the partial indicator, and retained each session's last known cache percentage while new usage is incomplete.
- Embedded ast-grep search, read-only rewrite previews, and outlines in magi-code; no separate ast-grep installation is required. Parsing and extraction use bounded inputs and cooperative cancellation.
- Made Summary entries easier to distinguish with bold numbered headings, a latest-entry marker, a scrollbar, and automatic scrolling on new entries.
- Tightened the built-in summary prompt to request fewer meaningful outcomes and explicit subagent labels; skipped exact duplicates from recent entries.

### Fixed

- Prevented stale transcript scroll positions when appending removes older entries from a full history.
- Made Mission Control share the service's exclusive session writer lease across startup, switching, and rewind. Busy switches preserve the current session; bounded advisory ownership labels and daemon handoff tests cover safe release after cleanup (issue #504).
- Kept each subagent's last known whole-run and latest cache percentages visible while waiting for new usage.
- Kept keyboard focus when selecting Activity with `Alt-1` or its rail label, except when moving out of the now-hidden Summary pane.
- Fixed subagents overwriting the parent session's checkpoint destination and corrected file-checkpoint attribution after mid-response prompts.
- Corrected Activity Detail scrollbar positioning and page-key scrolling; enabled Usage mouse-wheel scrolling and consistent wheel handling over scrollbar columns.
- Preserved trailing comments in AST rewrite previews and parent/member boundaries when filtering outlines; checked AST traversal deadlines on directory-only worksets.

### Documentation

- Documented persistent-service v2 ownership, reconnect, bounded outcome lookup, and the wire contract, with synthetic consumer vectors (issue #501). The Unix daemon uses v2; stdio remains v1.
- Defined application-service protocol evolution, bounded optional output decoding, client preflight, and the Companion integration handoff without changing runtime behavior.
- Documented embedded AST language support, work limits, and cancellation behavior.
- Documented summarizer settings, controls, storage, provider costs, and Mission Control-only support.

## [0.75.0] - 2026-09-05

### Changed

- Reduced Mission Control transcript copying and repeated subagent activity scans while preserving scrolling and copy behavior.
- Shared settings format definitions across reading, writing, and schema generation; consolidated transcript row metadata and removed unused event-batch comparisons.
- Kept tool-card details and filesystem changes structured through internal processing instead of reconstructing them from display text or JSON.
- Simplified internal request configuration, credential storage, active-session tracking, settings parsing, and session recording without changing runtime behavior.
- Made Mission Control the default conversation interface; use `--prompt` for an initial prompt and `--app service` for native frontend integration. Removed the legacy interactive shell, one-shot print mode, positional prompts, and `--tui`, `--print`, and `--color` flags while retaining maintenance commands.
- Removed legacy text transcript renderers and the `rustyline` dependency while preserving shared runtime and tool-summary helpers.
- Consolidated web and code search into one Exa-backed `web` tool with search, open, cached find, and domain/date filters. Removed built-in browser and HTML extraction tools and their settings; direct URL reads remain available and skills are unchanged.
- Removed the `repo_map` built-in tool, its settings, prompts, and display cards; repository discovery remains available through `find`, `grep`, and `ast_grep`.
- Updated Mission Control selected subagent cards to compare whole-run and latest cache-read coverage while preserving usage across reload.
- Removed automatic disk context snapshots and the unused cache-directory builder; existing files and in-memory replay/token caches remain untouched.
- Increased the default Mission Control subagent-card activity rows from 5 to 16.
- Widened Mission Control's vertical Activity/Summary rail and added padding around each tab label for clearer spacing and larger mouse targets.
- Added horizontal padding to Mission Control's footer and muted its working-directory and branch text using the active theme.

### Added

- Added `ast_grep` outline support for bounded symbol, signature, and member discovery, with filters, source ranges, and incomplete-result reporting.
- Added automatic prompt focus when typing letters or numbers in another Mission Control pane, preserving the first character and grouped typing without overriding shortcuts or dialogs.
- Added validated custom-provider inference headers with stable opaque conversation IDs, including OpenCode Go's `x-opencode-session` requirement.
- Added a live `View Subagent` modal with batch tabs and shared transcript-card visuals.
- Added the versioned, bounded app-service JSONL foundation over `magi-code --app service` for native frontends, with initialization, status, capability discovery, and protocol-only stdout (issue [#469](https://github.com/magimetal/magi-code/issues/469)).
- Added full-runtime streamed agent turns to the app-service protocol, including fresh or existing sessions, ordered assistant deltas, authoritative terminal text, and cancellation on request or stdio EOF (issue [#464](https://github.com/magimetal/magi-code/issues/464)).
- Added application-service authentication status, transient Codex OAuth login/callback/cancellation events, and confirmed provider logout, with protected shared storage and stale-login protection (issue [#466](https://github.com/magimetal/magi-code/issues/466)).
- Added application-service session list/create/open/replay/close operations, bounded durable replay with resumable cursors and gap/resync flags, exclusive attachments, and cancellation-aware close without deleting history (issue [#465](https://github.com/magimetal/magi-code/issues/465)).
- Added application-service provider/model catalogs, explicit catalog refresh, and scoped selection, reasoning, and fast-mode settings with bounded responses that omit credentials and reload settings for new turns (issue [#467](https://github.com/magimetal/magi-code/issues/467)).
- Added bounded application-service activity for tools (including MCP), subagents, verified provider reasoning summaries, context/usage, and compaction, with shared turn sequencing, terminal drop counts, and explicit unsupported capabilities (issue [#468](https://github.com/magimetal/magi-code/issues/468)).

### Fixed

- Moved Mission Control settings saves, session listing and pruning, and system-prompt preparation off the UI thread, with retained worker results and prompt completion wake-ups.
- Prevented session switching from sending critical events back into its own queue, recovered footer refreshes after missed wake-ups, and bounded scroll batches so drawing can resume.
- Made disabled-item settings changes atomic, including empty project overrides, to prevent concurrent updates from overwriting each other.
- Preserved provider-specific stream parsing across retries, including Gemma inline tool calls.
- Preserved subagent changed-file reporting for partial writes, moves, deletions, and failed runs.
- Updated outdated provider schema and subagent preview tests to cover `ast_grep` outline mode and explicitly configured five-row previews.
- Preserved tool dispatch errors during output compression and kept original output unless the complete summary saves tokens under both embedded tokenizers.
- Kept missing provider usage distinct from reported zero and recognized Chat Completions reasoning-token details.
- Included reported retry and automatic-compaction usage in main-agent and subagent token totals.
- Preserved each child subagent's complete original task payload in provider-only automatic compaction scope, excluding unrelated tasks.
- Kept request IDs reserved until correlated response/event batches are successfully written; oversized outbound messages now fail closed without an uncorrelated fallback.
- Refreshed app-service `status` provider-auth readiness from current shared auth on every valid request, including login/logout transitions, with a correlated sanitized error when the store cannot be read (issue [#475](https://github.com/magimetal/magi-code/issues/475)).
- Returned `duplicate_request_id` when a parseable malformed request reuses an active safe request ID, preserving safe correlation and the original reservation (issue [#476](https://github.com/magimetal/magi-code/issues/476)).
- Updated Codex model discovery and refreshed cached catalogs; preserved provider-supported reasoning choices without inventing levels for unknown or malformed values.

### Documentation

- Refreshed the UI responsiveness audit skill with current worker paths, startup events, performance-counter requirements, and a profiling command that runs the ignored benchmarks.
- Shortened the README to setup and first use, moved detailed guidance into feature docs, and simplified the main guides with task-based navigation.

## [0.74.2] - 2026-09-03

### Fixed

- Restored reasoning-level selection across Anthropic's model catalog, including Fable and Opus, with the correct adaptive or extended-thinking request format.

## [0.74.1] - 2026-09-03

### Fixed

- Fixed Mission Control session switching so matching completed switches clear the loading state and accept normal follow-up messages, while stale or mismatched results preserve the current pending state.

## [0.74.0] - 2026-09-03

### Added

- Added private full-session ZIP export via `/export`, including session metadata, history, and subagent records.
- Added live cumulative input, output, and cache-hit token usage for selected subagents in Mission Control and streaming output.

### Changed

- Improved compaction with structured continuation summaries, visible checkpoint progress and failures, and bounded summaries restored in Mission Control history.
- Wrapped primary and selected subagent profiles in `Your-Role`, using each profile's frontmatter persona name.
- Collapsed large multiline pastes in Mission Control into compact labels while preserving their full payload for editing, copying, submission, and history.
- Reduced the `read` tool's default local-file limit from 2,000 to 400 lines while keeping the 2,000-line maximum, and guided agents toward focused ranges.
- Removed `{{TOOLS_LIST}}` from normal prompt construction so provider-native tool descriptions are no longer duplicated in prompt text.

### Fixed

- Updated Mission Control's context usage display as soon as compaction completes instead of waiting for the next agent turn.
- Improved subagent cancellation and automatic-compaction failure diagnostics with bounded partial output, child-session recovery context, and persisted failed-turn summaries.

## [0.73.1] - 2026-09-02
### Changed

- Changed Mission Control so `Tab` cycles Prompt, Transcript, and the selected tab's primary pane; `Alt-1` now selects Activity and `Alt-2` selects Summary, reserving later numbers for future tabs.
- Moved the Mission Control right-column toggle hint to the right side of the Session header, using the same `Show/Hide Panel` label whether the panel is visible or hidden.
- Moved the Mission Control primary-agent selector from the prompt panel's bottom-left title to its own top-right border title.

### Fixed

- Bounded LSP headers, MCP SSE events, settings, and auth reads before allocation or parsing; oversized inputs now fail with explicit diagnostics.
- Restored `Alt-T` reasoning-level cycling in Mission Control and placed its hint beside the current reasoning value in the prompt border.
- Surfaced automatic subagent compaction as nested Mission Control activity, including threshold and before/after token counts.

### Documentation

- Documented session-store unsafe filesystem invariants around descriptor ownership, initialization, and cleanup.

## [0.73.0] - 2026-08-30
### Changed

- Changed Mission Control to use a vertical Activity/Summary right-column rail with Tab/mouse navigation and whole-column Alt-A toggling; centralized rail styling in semantic theme methods, while Summary remains a placeholder. Removed Alt-1/Alt-2/Alt-T shortcuts.
- Made the automatic-compaction per-run cap configurable: it defaults to `4`, while `0` removes only the count cap.

### Removed

- Removed the standalone eval subsystem and dedicated root `--dump-prompt` CLI mode ([ADR-0063](docs/archive/adr/0063-remove-prompt-guidance-eval-harness.md)).

### Fixed

- Corrected Mission Control transcript scrollbar measurement so the indicator refines with the visible scroll window and remains exact after reaching the transcript start.
- Preserved fresh Codex reasoning options in Mission Control when delayed startup metadata arrives after a model catalog refresh.
- Added validated Codex runtime routing hints for normalized models and selected Fast service tiers, including `view_image` requests.

## [0.72.0] - 2026-08-29

### Changed

- Reorganized settings into grouped schema v2, updating active documentation, examples, and schema references; global and exact-cwd project settings now migrate automatically while preserving existing project override semantics and unknown fields.
- Centralized typed runtime, session, transcript, activity, MCP, settings, path, and subprocess boundaries; consolidated Mission Control picker, input, and render ownership.
- Removed tautological and circular test assertions, replacing them with independent behavioral checks; no production behavior changed.
- Moved the Mission Control reasoning-level shortcut beside the displayed reasoning value in the prompt border.
- Added native bounded grep with ranked and raw modes, OR/regex patterns, deterministic pagination, and safety-budget partial-result metadata. See [ADR-0062](docs/archive/adr/0062-native-bounded-ranked-grep.md).
- Narrowed the supported Rust library facade with an intentional breaking public API-surface change.
- Moved cancellation and path utilities to neutral owners and separated session-title and provider-factory ownership into focused modules.
- Split transcript projection, MCP OAuth, and tool-output measurement into focused modules, including scanner and codec components, while preserving behavior and security.

### Documentation

- Updated repository, MCP, provider, session, TUI, and transcript-projection agent guides and the feature index for the new module boundaries.
- Added optional `SKILL.md` `argument-hint` helper text to Mission Control `$skill` autocomplete while keeping insertion and provider behavior unchanged.
- Updated the README and durable configuration, provider-authentication, security, MCP, hook, tool-safety, and Codex OAuth lifecycle documentation.

### Fixed

- Preserved exact setting-file bytes in adjacent `.pre-v2.bak` backups during migration and avoided clobbering existing backup files.
- Fixed `/sessions` history restoration so subagent cards, tasks, and statuses are rebuilt from durable session events, including interrupted and partially damaged records.
- Made Codex OAuth refresh and provider-readiness checks race-safe, with sanitized child-process environments.
- Hardened settings, MCP, and subprocess security boundaries, including path, permission, validation, and cleanup handling.
- Corrected Mission Control transcript, activity, and picker state, rendering, and input behavior.

## [0.71.0] - 2026-08-28

### Changed

- Unified Fast mode under global `fast.enabled` settings and added validated explicit custom-provider Fast capability metadata. See [ADR-0061](docs/archive/adr/0061-unified-fast-preference-and-custom-provider-capability.md).
- Moved blocking Mission Control rewind, model-selection, and compaction preparation off the UI thread, with reliable completion reconciliation.
- Improved grep, find, read, and MCP SSE scaling and allocation behavior while preserving deterministic output.
- Refactored internals by splitting agent-runner preparation and auto-compaction, moving settings into focused modules behind the unchanged config façade/schema, moving TUI selection/autocomplete/transcript projection to neutral owners, encapsulating fast-mode persistence, and splitting broad test suites; behavior, public APIs, CLI, and settings schema remain unchanged.
- Improved Mission Control rendering by projecting only the visible Activity Tree viewport and reusing revision- and width-keyed transcript visual/wrapping caches; controlled release TestBackend draws showed lower p50 latency, not a physical-FPS measurement.
- Cleaned up private dead-code allowances and test-only build paths, and moved the direct `grep-matcher` declaration to dev-dependencies.

### Fixed

- Rewind now uses capability-relative no-follow filesystem operations and race-safe, hash-validated restore/delete; created files are deleted directly, with checkpoint recovery evidence retained.
- Fixed session replay integrity for foreign sessions and invalid UTF-8, including bounded diagnostics and correct raw cutoff handling.
- Added early launch validation for empty `--print` prompts and invalid prompt-dump providers, with clear usage errors and no state mutation.
- Fixed Mission Control critical tail event handling so queued events are preserved during draining.

## [0.70.1] - 2026-08-27

### Changed

- Changed skill discovery to retain metadata-only descriptors and defer complete `SKILL.md` loading to bounded, no-follow `read skill://<name>` requests.
- Bounded filesystem listing cache history and shared cache hits, limited Unix compaction snapshots to identity and prefix checks, and reused revision-keyed Mission Control transcript cards while retaining measured uncapped scroll coalescing.
- Changed checkpoint ledgers to use locked durable JSONL appends with torn-tail recovery and linear logical I/O instead of rewriting the full session ledger for every filesystem mutation.
- Reused validated session replay between automatic compaction projection and parent or child execution, halving scans and replay builds in the growing-session benchmark while preserving mutation invalidation and replay diagnostics.
- Reused incremental deterministic token projection for continuation auto-compaction checks, avoiding repeated full-history and tool-schema projection while preserving steering decisions and calibrated hard-budget accounting.
- Cached `repo_map` tree-sitter queries by language and reused parsers within each invocation, reducing the measured 1,000-file release benchmark from about 2.7 seconds to about 30 milliseconds while preserving output and metadata.
- Reused startup settings, classic-shell prompt state, run-scoped subagent provider overrides, lightweight context-cache hit probes, and provider-ready static tool schemas; focused release measurements reduced the corresponding repeated setup paths by 6–99% while preserving explicit refresh, cache validation, and dynamic tool behavior.
- Split the Anthropic SSE stream parser and its focused protocol tests into a dedicated provider module without changing request or stream behavior.

### Fixed

- Fixed daemon-managed Chromium processes remaining after browser tool close, cancellation, errors, or session shutdown by releasing only the named browser instance owned by magi-code on Unix.
- Fixed cross-server MCP contention by releasing the shared manager lock before blocking tool requests while keeping same-server calls safely serialized.

### Documentation

- Consolidated redundant tests under canonical owners, strengthened session metadata failure-outcome coverage, and documented the applied risk-based cleanup.
- Added a credential-free repeated-setup benchmark and recorded debug/release measurement guidance for startup, classic prompts, subagent overrides, context-cache hits, and provider request bodies.

## [0.70.0] - 2026-08-27

### Changed

- Added status and duration telemetry to existing root test partitions.
- Renamed Mission Control keybinding commands and removed the redundant controller action wrapper.
- Split checkpoint persistence, capture policy, and rewind behavior into focused internal modules behind the existing checkpoint façade.
- Changed Mission Control input handling to emit display commands and keep display-state transitions in the controller reducer.
- Changed Mission Control `/login` to use one staged `Connect Provider` modal with provider status, OAuth controls, custom-provider metadata setup, API-key guidance, and explicit retry/cancel outcomes.
- Split model-catalog types, models.dev enrichment, refresh orchestration, and cache persistence into focused internal modules behind the existing `model_catalog` façade without changing catalog behavior or cache JSON.
- Separated settings models and schema rules from scoped file loading, merging, locking, and durable persistence behind the existing `config` façade.

### Fixed

- Made session append, SSE partition, filesystem-cache, title-thread, AST-grep timeout, CLI hook cleanup, and Unicode editor tests deterministic.
- Fixed the strict `web_extract` provider schema so operation-specific unused arguments use required null placeholders instead of making every valid tool call impossible.
- Added one row of padding below the final Mission Control transcript card while preserving scrolling and text selection alignment.

### Documentation

- Added the maintainer risk-based testing strategy and documented CI artifact interpretation.

### Added

- Added one reusable Mission Control single-line field for custom-provider and OAuth fallback forms, with cursor editing, horizontal scrolling, normalized paste, focus styling, and redacted transient OAuth rendering.

- Added optional per-profile subagent `disabled_tools` restrictions enforced in child prompts, provider schemas, and dispatch, with additive isolated inheritance for nested children.

- Added an explicit read-only `sessions measure-compression` command that samples a bounded set of active sessions and reports aggregate local BPE estimates for compression candidates without mutating production, provider, or stored session data.

## [0.69.3] - 2026-08-26

### Changed

- Added a blank row below the Mission Control transcript `Session:` label to match its existing top padding.
- Added one row of internal padding above user prompt text in Mission Control transcript cards.
- Replaced Mission Control Activity Tree `hash_edit` byte counts with bounded operation-first file summaries for updates, moves, and deletes.
- Expanded opt-in tool output compression to support strict Rust toolchain-qualified Cargo check/test and cwd-qualified Git diffs, while passing through informational, machine-readable, shell-ambiguous, and output-shaping forms unchanged.

### Fixed

- Fixed automatic session pruning to aggregate unreadable-session failures instead of flooding the terminal with one warning per session file.

## [0.69.2] - 2026-08-26

### Changed

- Changed Mission Control user transcript cards to show muted `HH:MM:SS` timestamps inline beside `User:` while keeping timestamps out of copied text.
- Added a blank row above the Mission Control transcript `Session:` label.
- Replaced redundant Mission Control Activity Tree `read` metadata with bounded per-target filename/start-line summaries while keeping URL targets private.
- Mission Control completed Agent activity rows now show a bounded, sanitized assistant-message preview inline.

### Fixed

- Fixed opt-in output compression to conservatively preserve passthrough and diagnostic output, with matching behavior for `bash` and `shell`.

## [0.69.1] - 2026-08-26

`magi-code 0.69.0` was published and then yanked after its release-profile compilation failed. No `v0.69.0` tag or GitHub Release was created. `0.69.1` carries forward the runtime theming and Mission Control prompt-editor changes from that package.

### Fixed

- Fixed release-profile compilation by aligning the debug/test-only TUI performance field `tui_perf_enabled` with its cfg-gated initializer and use.

## [0.69.0] - 2026-08-25

### Added

- Added Opaline-backed runtime theming across the rich CLI and Mission Control, with Matrix as the default, bounded custom themes, temporary `--theme`, `/theme` live preview and persistence, and color-depth, no-color, and reduced-motion support.

### Changed

- Migrated the Mission Control prompt editor for richer movement, selection, and undo/redo, with explicit safe paste and Windows burst handling, mouse selection with OSC52 selected-copy, and a 1 MiB atomic prompt cap.

## [0.68.0] - 2026-08-24

### Fixed

- Fixed bounded recovery for explicit tool-execution requests and procedural promises when configured, advertised tools produce zero protocol activity; structured activity and steering take precedence, with one canonical correction persisted safely for replay.
- Fixed automatic session titles with automatic compaction by starting title generation after the first durable user input, preserving title attempts when the primary provider fails, and preventing stale Mission Control startup data from hiding newer titles.
- Fixed dangling tool intent when a model explicitly promises or announces an immediate available tool invocation but emits no call by performing one bounded corrective continuation, recording the diagnostic for resume, and avoiding loops.
- Fixed automatic startup session pruning on Windows by removing expired sessions without attempting to open the sessions directory as a regular file.

### Changed

- Updated agent tool guidance to favor bounded, focused discovery and reads while avoiding large batched or repeated output.
- Mission Control now paints an interactive first frame while critical startup readiness loads and accepts one immutable startup prompt with deterministic draft, cancel, and slash-command behavior.
- Mission Control uses a strict all-enabled-MCP readiness gate with terminal-first fatal cleanup, while other interfaces remain best effort; bounded input, drain, and fence behavior has a strict controlled TestBackend `<50 ms>` edit-receipt-to-completed-draw gate.
- Simplified Mission Control Activity Tree tool labels by removing the redundant `tool •` prefix; selected detail and transcript labels remain unchanged.

### Removed

- Removed the `claude-code` provider and subscription OAuth support, including its eval, `view_image`, model-catalog, and login paths ([ADR-0058](docs/archive/adr/0058-remove-claude-code-subscription-provider.md)). Migrate by selecting `anthropic/<model>` and configuring an Anthropic API key through `ANTHROPIC_API_KEY` or provider-keyed `anthropic` API-key auth; no model/auth migration occurs and Claude OAuth is not reused.

### Added

- Added global OpenAI Codex Fast mode via `/fast`, with catalog-advertised service tiers, a strict GPT-5.4+ fallback only when service-tier metadata or the catalog model entry is missing, snapshot propagation across eligible requests, and Mission Control async persistence with right-to-left rainbow feedback.
- Added simultaneous percentage and fixed-token auto-compaction thresholds (PRD-0078; [ADR-0057](docs/archive/adr/0057-first-hit-dual-threshold-auto-compaction.md)); either condition can trigger first, and diagnostics retain both configured values.
- Added an `Alt-A` toggle to hide or show the entire Mission Control Activity column; hidden mode expands Transcript to full width, while contextual title and help hints keep restoration discoverable.
- Added automatic compaction and continuation parity for persisted subagent sessions: child compaction rotates only the child JSONL history and never rewrites the parent session, while eligible child runs automatically continue after compaction; primary-agent behavior is unchanged.
- Added `interface.tui.subagent_card_rows` to configure Mission Control subagent-card activity rows (default `5`, valid range `1` through `50`).
- Mission Control transcript cards now show stable, right-aligned local timestamps, and restored sessions retain original event times.
- Expanded optional, disabled-by-default local HERDR reporting with HERDR protocol state values (`idle`, `working`, and `blocked`), app-lifetime lifecycle messages/outcomes (`ready`, `thinking`, `running`, `done`, `cancelled`, and `needs attention`), a separate final `release` operation, selected-session ID-only and bounded/sanitized title metadata, and safe canonical/generic provider-tool labels plus direct `bash` progress; subagents remain excluded, reporting failures remain non-fatal, and native HERDR session recognition/restore is not supported yet (see [GitHub issue #366](https://github.com/magimetal/magi-code/issues/366)).
- Added conditional `web_extract` for static public HTML through a separately installed compatible external `ax`, with bounded protected fetching and `tools.web_extract.ax_path` configuration.

## [0.67.0] - 2026-08-22

This minor release narrows embedded LSP to post-edit diagnostic injection and incorporates the merged tool-contract hardening changes since `0.66.1`.

### Changed

- Removed provider-visible LSP `diagnostics` and `references` query tools, their query-only settings and runtime surfaces, while retaining opt-in post-edit diagnostic injection.
- Hardened built-in tool contracts and schemas, including strict-compatible browser arguments and consolidated capability metadata.
- Added autonomous LSP idle cleanup and bounded unexpected-failure recovery behavior for the retained injection runtime.

### Documentation

- Clarified tool contracts, prompt guidance, LSP lifecycle behavior, and the PRD/ADR record for post-edit diagnostic injection.

## [0.66.1] - 2026-08-16

Version `0.66.1` was requested as a patch release; it ships the merged user-visible additions below since `0.66.0`.

### Added

- Added background automatic session retention cleanup with a new `sessions.retention_days` setting (default `30`, `0` disables) that prunes expired persisted sessions at startup while protecting the active session.
- Added Mission Control Squad card subagent task metadata: pinned task chips preserve selection, toggling `[Follow live]` off restores the preserved pinned task, and stalled tasks suppress late task-start events after terminal failure.
- Added live context usage display in Mission Control prompt metadata, with unknown usage hidden after session and model switches.
- Added the named TUI-only `--prompt` launch option, which prefills and automatically submits the unchanged Mission Control prompt after startup policy and configuration loading succeeds; editing, clearing, or submitting during startup cancels automatic submission. Positional prompts keep classic/print behavior and remain rejected under `--tui`.

### Fixed

- Fixed transient subagent provider failures by retrying typed transport or stream errors and HTTP `408`, `425`, `429`, `500`, `502`, `503`, or `504` once after a cancellation-aware 2s backoff. Persisted runs retain the child session; sessionless runs repeat the original prompt. Retry is skipped after detected `write` or `hash_edit` filesystem changes or batch cancellation, and failures after both attempts are prefixed with `[provider retry exhausted after N attempts]`.
- Fixed duplicate session headers in the Mission Control transcript.

## [0.66.0] - 2026-08-15

### Added

- Added dedicated Mission Control transcript cards for built-in tools, including browser, search, `ast_grep`, `repo_map`, `find`, `list_files`, `read`, `write`, `hash_edit`, and `view_image`, with role-specific headers, bounded summaries, status reconciliation, and Squad task controls.

### Changed

- Changed Mission Control tool-card rendering to keep bounded previews and larger display-only activity details separate from provider output, sessions, and classic terminal output.
- Changed `read` display and activity details to expose requested paths and per-file omissions while sanitizing credential-like values and control characters.

## [0.65.0] - 2026-08-13

### Added

- Added default-`true` `tools.diagnostics.absolute_paths` and `tools.references.absolute_paths` settings, completing independent absolute-path policy across built-in tools with caller-controlled OS paths.

### Changed

- Changed Mission Control selected-activity details to collapse metadata by default while preserving access to full sanitized tool details.
- Changed OpenAI Responses identity diagnostics so ordinary first-attempt success stays silent, successful retry recovery emits one locally persisted informational diagnostic, and requested/provider-reported model metadata mismatches emit one warning without claiming model substitution.

### Fixed

- Fixed `list_files`, `find`, `repo_map`, `ast_grep`, and `view_image` absolute-path policy coverage and aligned configuration docs/examples with runtime behavior.

## [0.64.2] - 2026-08-12

### Fixed

- Fixed Mission Control reasoning-summary transcript runs rendering as one card across full, windowed, and reverse-scroll paths, while preserving provider identity reconciliation and persisted session schema.

## [0.64.1] - 2026-08-12

### Changed

- Changed Mission Control prompt metadata to compact provider/model (reasoning-level) display.

### Fixed

- Fixed Mission Control streamed assistant completion reconciliation across diagnostic and non-semantic events to prevent duplicate transcript cards while preserving split-secret redaction.
- Fixed resumed-session hydration for segmented and cumulative assistant output around tool calls.

## [0.64.0] - 2026-08-11

### Added

- Added complete structured Mission Control Selected Activity tool details with captured parameters, result metadata, sanitized output, and live `hash_edit` diffs; details reconcile across primary and subagent runs, cancellation, hook failures, and session hydration without changing classic output or provider compression.

### Fixed

- Fixed successful hook cleanup to terminate background descendant process trees, bound inherited-pipe reader shutdown, and preserve successful lifecycle status before returning.

### Documentation

- Clarified normal-release authorization so explicit approval for an exact version and scoped crates.io or GitHub release flow remains valid through one unchanged run, while material version, scope, note, retry, or uncertainty changes require renewed approval.

## [0.63.4] - 2026-08-11

### Fixed

- Fixed automatic compaction at settled tool-continuation boundaries, preserving replayable tool progress under a recoverable status and allowing up to four compactions after distinct provider-visible growth phases in one run, including after preflight compaction; incomplete-stream, reasoning-only, and TTSR recovery paths remain excluded.
- Fixed session title generation for OpenAI Codex reasoning models by requesting low reasoning effort, bounding background generation time and output, reporting timeouts, and redacting credential-like title content before persistence and display.
- Fixed history checkpoints attempting to snapshot files outside the working directory; outside paths are now silently skipped without checkpoint blobs, ledger records, or warnings.

## [0.63.3] - 2026-08-10

### Fixed

- Fixed incomplete provider stream recovery by automatically continuing once after recoverable partial text or parser-only tool-call progress, while keeping the synthetic continuation ephemeral and abandoning incomplete tool arguments without execution or session replay pollution.
- Fixed Mission Control prompt input responsiveness by batching paste bursts, coalescing redraw intent, and preserving immediate redraws for critical state changes.

## [0.63.2] - 2026-08-10

### Fixed

- Fixed automatic compaction when an in-turn tool result or steering update pushes a provider continuation past the context budget: partial assistant and tool output is preserved, persisted sessions compact once through the canonical path, and the interrupted run resumes without losing work.

## [0.63.1] - 2026-08-10
### Removed

- Removed experimental `--tui-experimental` TUI2 workspace shell, its implementation, exclusive widget dependencies, bundled widget skills and reference repositories, and related assets.

### Fixed

- Fixed Mission Control transcript scrollbar position indicators for wrapped, windowed content, including stale row-estimate invalidation after transcript rollover.
- Fixed automatic compaction preflight for oversized current input: eligible persisted primary sessions compact before recording or sending input, preserve original input exactly once, and skip synthetic continuation.
- Fixed fast hooks that close stdin early: `BrokenPipe` no longer masks successful hooks or real exit/output-limit classifications.

## [0.63.0] - 2026-08-09

### Added

- Added opt-in post-clean-turn automatic compaction for persisted primary sessions, with percentage or token thresholds, schema-inclusive next-request projection, physical history rotation, durable automatic continuation, steering precedence, and bounded checkpoint-aware failure handling.

## [0.62.0] - 2026-08-09
### Added

- Added Perforce ignore support through shared workspace walking used by `find`, `grep`, `repo_map`, and directory `ast_grep`; honors default, nested, and configured `P4IGNORE` files with bounded configuration sources.

### Changed

- Made Mission Control vertical scrollbars always visible with themed Matrix-green rails and invariant content gutters across stable panes and modals.
- Restored terminal-default backgrounds in TUI scrollbar and rendering paths with `Color::Reset`.

### Fixed

- Fixed Mission Control scrollbar geometry and rendering regressions, including overflow positioning and mouse-wheel interaction, with focused render and mouse coverage.

### Documentation

- Rewrote release-process guidance for crates.io-first publication, locked verification, archive inspection, ownership follow-up, immutable tags, and reviewed GitHub Releases.

## [0.61.0] - 2026-07-18
### Changed

- Changed normal distribution and updates to crates.io package installation and manual version-pinned Cargo reinstalls; GitHub tags remain source/release references.

### Documentation

- Documented crates.io-first packaging, Apache License 2.0 plus Commons Clause terms, allowed modification/free redistribution/free sublicensing with required notices, prohibited paid sale of magi-code or substantially functionality-derived paid services, archive asset requirements, and the post-commit clean-tree package verification handoff (ADR-0054).

## [0.60.0] - 2026-07-18

### Fixed

- Hardened reasoning-summary identity and deduplication across provider streams, agent persistence, CLI output, Mission Control activity/transcript rendering, and session replay, preserving distinct same-text reasoning items while reconciling repeated lifecycle notifications.
- Fixed issue #320: provider header and stream cleanup is bounded, capacity recovers only after workers exit, and subagent/hook cancellation preserves primary outcomes while reporting sanitized incomplete-cleanup diagnostics.
- Stabilized default-parallel provider tests by removing process-wide worker-pool saturation races and widening a scheduler-sensitive semantic-timeout fixture without changing production timeout behavior.

## [0.59.0] - 2026-07-18

### Changed

- `web_search` now requires a non-empty `queries` array for every request; single searches use one array item, while batched searches use up to five items.
- Improved test failure isolation and scoped reruns by separating root library, binary, integration, doctest, and eval commands in CI; added maintainer commands for focused module execution. This does not claim a serial aggregate wall-time reduction.

### Fixed

- Fixed issue #316: session scope discovery is cached per process, with deterministic non-skipping coverage for Git/worktree resolution and macOS verification.
- Fixed issue #318: rich CLI keeps divergent authoritative reasoning, Mission Control hydrates persisted diagnostics, and failed/canceled session previews use latest visible assistant text.
- Fixed issue #319: narrowed transcript redaction assignment detection so generic `key` and `code` fields remain unchanged while credential names stay protected across streaming and persisted sessions.
- Removed Mission Control's dedicated Git diff pane and pane-only state, rendering, refresh, and input wiring; shared Git footer, prompt injection, autocomplete, and generic diff activity behavior remain.
- Fixed issue #321: replaced unsafe grep mmap reads with bounded buffered reads, preserving byte limits while handling mutable workspace files safely.
- Fixed issue #322: reduced streamed transcript rendering work with incremental thinking updates, borrowed assistant deltas, batched rich writes, and bounded thinking flushes while preserving output and redaction semantics.

### Documentation

- Documented deterministic test partitions, Cargo filter scope limitations, focused maintainer test commands, and the queries-only `web_search` contract.

## [0.58.0] - 2026-07-17

### Added

- Added built-in `magi-code sessions repair-permissions` with interactive, `--yes`, and `--dry-run` modes; replaces inline shell remediation and fails closed on unsafe layouts.

### Fixed

- Fixed issue #312 (ADR-0052): `/compact` now rotates active JSONL history into immutable session-scoped archives while keeping replay input physically bounded; legacy oversized sessions receive bounded recovery diagnostics without rewriting durable history.
- Fixed issue #313: session roots, JSONL files, and metadata sidecars now require owner-private regular objects with validated session-ID paths; append failures report rollback versus uncertain on-disk state, and metadata-only failures remain distinguishable.

## [0.57.5] - 2026-07-16

### Fixed

- Removed accidental fixed provider tool-continuation cutoff; valid sequences now stop only through normal completion, cancellation, context protection, or real runtime/provider/tool errors.
- Preserved completed durable tool-call/result pairs during failed or cancelled session replay, including oversized turns; incomplete and unpaired activity remains excluded.

## [0.57.4] - 2026-07-16

### Fixed

- Fixed Claude Code ↔ Codex provider-switch replay: Codex now omits Anthropic-only `thinking` and `redacted_thinking` response items while preserving visible history and tool continuations.

## [0.57.3] - 2026-07-14

### Fixed

- Retained bounded, local-only OpenAI Responses attempt metadata (requested/provider-reported models and `x-request-id`) across retries for diagnostics without replaying it to providers.
- Added issue #309 OpenAI Responses text verbosity configuration with shared-over-legacy Codex precedence and explicit custom-provider capability gating; unsupported/default custom requests omit `text.verbosity`.

## [0.57.2] - 2026-07-13

### Fixed

- Fixed models.dev enrichment for current payload sizes with a source-specific bounded fetch policy, preserving shared response limits for unrelated HTTP consumers.
- Parsed current top-level reasoning metadata and ordered effort options, including explicit handling for unknown, duplicate, empty, and `none` values without inferring capability outside metadata.
- Added typed, sanitized enrichment diagnostics and cache-state reporting for live fetches, parsing, fresh cache, stale fallback, no-match results, and bounded refresh failures.
- Invalidated stale or incompatible capability cache entries and replaced null/legacy metadata after successful refresh; selected-model refresh now recovers with bounded retries and suppresses repeated no-match work.

### Documentation

- Added regression coverage for models.dev fetch, parsing, cache invalidation, refresh recovery, and metadata-gated reasoning capability behavior.

## [0.57.1] - 2026-07-13

### Fixed

- Hardened agent durability and replay: encrypted reasoning content is excluded from persisted response items, tool calls are durable before dispatch, steering input is retained until persistence succeeds, and provider-driven tool continuations are bounded at 64 per turn.
- Fixed Codex store=false replay sending stale server-generated reasoning/function-call item IDs (`rs_*`/`fc_*`) that were never persisted server-side, causing 404 on session resume. Codex body sanitizer now strips output-only `id`/`status` from replayed reasoning and function_call items while preserving `call_id`, `name`, `arguments`, `summary`, and `encrypted_content`.
- Hardened provider reliability: Claude OAuth refresh now observes cancellation during header/body waits, uses typed fallback classification, and never falls back to a literal tilde credential path; Anthropic rejects incomplete streamed tool metadata; detachable catalog and error-body workers are capped; semantic-deadline forwarding is enforced for production transports.

## [0.57.0] - 2026-07-12

### Changed

- Reduced hot-path work by batching streamed session persistence, making transcript-cap eviction bookkeeping proportional to evicted entries, and maintaining hash-edit snapshot byte/LRU accounting incrementally.

### Fixed

- Fixed compaction end-to-end regression fixtures to consume complete local HTTP requests deterministically, and recovered browser operations after internal mutex poisoning instead of panicking.
- Corrected provider cache accounting and opt-in behavior: nested OpenAI cache-write telemetry now parses, Claude Code cached usage calibrates context like Anthropic, Anthropic/Claude Code cache controls remain absent unless explicitly configured, obsolete one-hour beta headers were removed, and static audit/docs report Codex cache-key scope as unverified.
- Fixed orphaned stale-lock recovery guards, canceled LSP requests retaining pending entries, and rewind results dropping bounded, redacted filesystem diagnostics.

## [0.56.3] - 2026-07-11

### Security

- Hardened MCP HTTP credential transport: remote plaintext HTTP and URL userinfo are rejected, loopback HTTP is explicit, and MCP/OAuth clients no longer follow redirects. OAuth discovery and stored token endpoints are validated before credential dispatch.

### Fixed

- Fixed issue #298: provider-visible local prompt files now use bounded actual-byte reads, startup instructions enforce per-file and aggregate budgets, profile symlinks are rejected, and CWD-mutating config tests serialize safely.
- Fixed MCP HTTP GET-SSE shutdown leaving idle reader threads and sockets detached. GET-SSE now uses isolated cancellation-capable transport and joins reader ownership before session teardown (ADR-0050, issue #296).
- Fixed issue #293 lifecycle durability: subagent scheduler joins all workers before terminal return, cancellation reaches file mutations, child session metadata survives backpressure, and completed tool results persist before output delivery.
- Fixed provider stream cleanup and timeout enforcement: callback failures now retain bounded reader-worker ownership, and silent or keepalive-only streams observe semantic-progress deadlines while semantic events reset them. Closes #294.
- Fixed issue #297: compaction terminal activity now survives TUI backpressure, plain output reconciles divergent authoritative thinking summaries, experimental TUI rejects execution flags, and workspace labels respect Unicode display width.
- Fixed Claude Code static catalog metadata: aliases now provide real context/output limits for catalog display and Messages `max_tokens` serialization (issue #287).
## [0.56.2] - 2026-07-10

### Changed

- Corrected custom-provider GPT-like reasoning capability (PRD-0074, ADR-0051; supersedes PRD-0073 and ADR-0049): non-empty catalog `reasoning_efforts` remain authoritative; otherwise `supports_reasoning: true` permits generic levels and missing/false metadata exposes `default` only. `reasoning_protocol` selects request dialect, not model capability. Unsupported persisted levels clamp non-destructively. No endpoint, auth, discovery, parser, session, prompt, or cache-key behavior changed; Codex backend cache-key scope remains unverified.
## [0.56.1] - 2026-07-10

### Fixed

- Fixed custom-provider reconfiguration (`/login custom-provider` and Mission Control) resetting advanced fields. Reconfiguring a provider now preserves existing global `reasoning_protocol`, `models_dev_provider`, `use_responses_endpoint`, and `extra_models`; only wizard-owned `label`, `base_url`, and API-key environment-variable name change. Active shell and Mission Control runtime now refresh effective config, auth readiness, and thinking levels immediately after reconfiguration.
## [0.56.0] - 2026-07-10

### Added

- Added per-custom-provider `reasoning_protocol` setting (`gpt-like` or `anthropic-like`) so thinking works correctly for custom reasoning models. Omitted value preserves existing GPT-like behavior; Anthropic-like mode emits thinking budgets, token ceilings, and capability-gated request payloads while retaining OpenAI-compatible endpoints and streaming.

## [0.55.0] - 2026-07-09

### Changed

- Updated Codex model catalog client metadata and preserved built-in reasoning profiles across model catalog refreshes.

### Fixed

- Fixed OpenAI Codex GPT-5.6 model routing: short aliases `luna`, `terra`, and `sol` now normalize to canonical `gpt-5.6-*` slugs, `gpt-5.6` routes to `gpt-5.6-sol`, and Codex backend requests use Codex CLI header parity so `gpt-5.6-luna` no longer returns `model not found` for ChatGPT-backed OAuth accounts.
- Fixed Anthropic extended-thinking continuation so thinking blocks and tool continuations remain valid across multi-step responses.

## [0.54.1] - 2026-07-09

### Fixed

- Fixed transcript text selection copy mismatch: selection byte offsets were computed at the actual viewport wrap width, but copied text was sliced from a cached string built at hardcoded width 48. `finish_selection` now threads the real transcript width through a new `visual_text_for_width` function, so copied content matches the highlighted region when terminal width differs from 48.
- Fixed config test self-deadlock: `missing_auth_and_selection_errors_use_resolved_mc_home_paths` acquired the global `env_lock()` and then called `isolate_env()`, which re-acquires the same non-reentrant `Mutex`, deadlocking the test thread. The held lock then stalled every later env-mutating test (including `missing_auth_diagnostic_uses_loaded_custom_provider_without_global_settings`) until the 60s+ per-test timeout. Removed the redundant outer `env_lock()` since the test body never mutates env directly.

### Added
- Added `/usage` Mission Control command that opens a provider usage/quota modal backed by `quota-axi --json`, run off the UI thread and parsed as schema v2 usage JSON into providers/windows with percentage-remaining gauge bars. Missing `quota-axi` shows `npm install -g quota-axi` install instructions instead of failing. Classic shell reports the command as TUI-only.
- Activity tree rows in Mission Control now show a local wall-clock timestamp (`HH:MM:SS`) prefix on the left so it is clear when each item arrived.

- Eval coverage for four previously-uncovered production tools: `hash_edit`, `list_files`, `diagnostics`, and `references` (3 cases each).
- Added an on-demand `ui-render-throttle-audit` agent skill for auditing TUI frame-rate throttles, visibility latency, and UI-thread blocking work with file-evidence reporting guidance.

### Changed

- Consolidated eval cases onto the unified `read` tool: removed standalone `web_fetch` and `skill` case suites and migrated URL, `skill://`, `session://`, `issue://`, `pr://`, `:N-M`, and `:raw` selector coverage into `cases/read` (4 → 15 cases). Updated eval harness totals to 75 cases across 16 tools.
- Removed standalone `web_fetch` tool remnants: extracted URL-fetch logic into internal `url_fetch` module (used by `read`), deleted `ToolCapability::WebFetch`, `WebFetchArgs`, dispatch arm, tool-display metadata, standalone prompt, and feature/security doc references.
- Removed stale `edit` tool remnants: deleted `tools.edit` config example, stale settings compatibility handling, and negative regression tests; `hash_edit` remains the sole edit path.
- Removed standalone `skill` tool remnants from prompts/docs: `read` with `skill://` is now documented as the only skill-content access path; `src/tools/skill.rs` helper and `metadata_key::SKILL` (used by `read skill://`) remain intact.

## [0.54.0] - 2026-07-08

### Added

- Added **LSP-backed live diagnostics** (PRD-0071): opt-in `lsp.enabled=false` by default, post-`write`/`hash_edit` diagnostics injection, `diagnostics` and `references` tools, and settings for diagnostic wait, idle shutdown, injection, and per-server command/args overrides.
- Added `--color <auto|always|never>` CLI flag for explicit ANSI color control. Precedence: `--color` flag > `settings.no_color` > `NO_COLOR` env > auto TTY detection (issue #264).
- Added exit-code taxonomy: `0` success, `1` runtime/provider/tool/general failure, `2` usage/config/launch-validation failure (issue #264).

### Changed

- Config error messages now reference resolved `MC_HOME` paths instead of hard-coded `~/.magi-code` defaults (issue #264).
- `NO_COLOR` now disables ANSI color only; it no longer disables unicode glyphs or the interactive line editor. Unicode and line-editor availability are gated on TTY capability alone (issue #264).
- Added `repo_map` to `KNOWN_TOOL_KEYS` so it is no longer misclassified as an unknown settings field during update serialization (issue #264).
- Narrowed config module public export surface: mutators and helpers (`write_auth`, `write_settings`, `set_*`, `update_settings_*`, `read_settings`, `read_settings_for_scope`, custom-provider helpers) are now `pub(crate)`. `McPaths`, `Settings`, `Auth` types, and `resolve_provider_credential` remain public (issue #264).
- Property tests for session id/path normalization (issue #266): `proptest`-based coverage for `validate_session_id` and `SessionManager` path containment, guarding the session JSONL root boundary against traversal regressions.
- Typed `EnvGuard` test helper (issue #266): process-env mutation in tests is now type-enforced through an RAII `EnvGuard` whose methods are the only path to `set_var`/`remove_var`; `SavedEnvVar` now borrows the guard for capture/restore, eliminating the prior self-deadlock risk from re-locking the global env mutex.
- `recent_events_context` now uses a bounded tail read (`Session::read_recent_events_tolerant_tail`, `pub(crate)`) capping IO for large sessions, and surfaces JSONL diagnostics via the new `recent_events_context_report`/`RecentEventsContext` API instead of dropping them; `recent_events_context` remains as a text-only wrapper (issue #266).

### Documentation

- Documented limitation of syntect highlight role mapping (issue #266): `role_for_style` maps theme foreground RGB to display color buckets, not syntax scopes; tests now assert non-fallback bucket behavior and explicitly document the current mismatch instead of pinning wrong semantic roles (`fn`→`String`, string→`Comment`, comment→`Operator`).

### Fixed

- Subagent scheduler terminal events (`TaskFinished`/`WorkerFailed`) now use a durable blocking send instead of `try_send`, so completed/failed children can no longer be silently dropped under channel backpressure. Parent cancellation drain now bounds worker shutdown with a grace deadline and detaches stuck workers instead of hanging forever. Added byte caps on subagent task `intent` (32 KiB) and `context` (256 KiB) fields. Closes #260.
- Hardened MCP OAuth token storage: reject path-traversal server names at the storage boundary (`token_file_path` now validates) and reject symlinked/non-0600 token files on read (mirrors auth-store validation). Closes #258.
- Bounded response-body parsing on network success paths (MCP OAuth metadata/token/registration, Codex login, models.dev catalog, local catalog cache) with a shared 2 MiB limit, and switched Codex + Claude Code token-refresh expiry math to checked/saturating arithmetic that errors on overflow instead of wrapping. Closes #262.
- Closed three redaction gaps where untrusted or unredacted material crossed durability/provider boundaries (issue #261):
  - Context cache durable JSON writes now redact secrets from `messages` and `input_material` before persistence, preserving cache key and token estimates.
  - Replay child-session recovery no longer trusts persisted `session_path` from tool output; it derives the trusted path from `sessions_root/subagents/{id}.jsonl` and requires canonical-path equivalence before opening.
  - Mission Control transcript insertion now sanitizes session header, user prompt, and bash command text before `push_transcript` so control characters and secrets never enter `state.transcript`.
- Fixed session metadata rebuild race: rebuild now compares initial/final JSONL markers and refuses `complete=true` when a concurrent append changed the file, preventing stale sidecar publication (issue #256).
- Fixed session prune data-loss race: prune now acquires `CrossProcessFileLock` before deleting JSONL, metadata sidecar, and checkpoints, re-checking session activity under lock to avoid unlinking files mid-append (issue #256).
- Fixed cross-process file lock stealing a live lock on non-Unix targets: a background lease renewer now refreshes the held lock's mtime every second so a slow-but-live holder is never recovered by the stale-age threshold, and only a holder that stopped renewing (crash/kill) lets the lease expire. Also hardened the Unix `kill(2)` FFI signature to use `std::os::raw::c_int` with documented POSIX errno assumptions.

### Security

- Hardened internal helper subprocess bridges against ambient credential inheritance (issue #263). Hooks shell, ast-grep, and dev-browser bridges now clear the inherited environment and re-add only documented allowlists (deny-by-default), so provider credentials such as `OPENAI_API_KEY` and `MC_API_KEY` are no longer leaked into helper processes. The user-facing `bash` tool intentionally keeps the ambient environment. Hook payload temp-root fallback now rejects symlinked roots/dirs and, on Unix, requires owner-uid match, closing path-injection and ownership-spoofing gaps.
- Hardened self-update against supply-chain and credential-leak risks (issue #259). The updater now resolves the newest stable release tag to an authenticated immutable git commit SHA and installs with `cargo install --git ... --rev <sha> --locked --force` instead of `--tag`, so the build target cannot be moved between discovery and install. Install subprocesses (Unix and Windows) call `env_clear` and re-add only a minimal toolchain allowlist (`PATH`, `HOME`, `USER`, `LOGNAME`, `SHELL`, `CARGO_HOME`, `RUSTUP_HOME`, `SSH_AUTH_SOCK`, `TMPDIR`, `LANG`, `LC_*`); provider credentials such as `OPENAI_API_KEY` and `MC_API_KEY` are no longer inherited by the remote build. `update_check`'s `git ls-remote` helper no longer uses `wait_with_output()` and now uses bounded pipe readers with a hard deadline and process-tree cleanup, closing a pipe hang when a descendant SSH/git helper holds the pipe after the parent exits.
- Supply-chain hygiene (issue #265): revalidated the `deny.toml` duplicate-version skip list against the current lock graph (removed stale `getrandom` 0.2 / `r-efi` / `wit-bindgen` entries; added missing `cssparser`, `cssparser-macros`, `phf`/`phf_*`, `selectors`, and `fancy-regex` 0.17 skips), patched `anyhow` and `crossbeam-epoch` to clear RUSTSEC-2026-0190/0204, allowed the `MIT-0` license, annotated the RUSTSEC-2025-0141 exception with owner and revisit date, and added a generated build-script/proc-macro dependency inventory surfaced in CI.


## [0.52.0] - 2026-07-08

### Added

- Added a dedicated **Squad** transcript card for subagent batches, replacing the generic tool-card rendering. The card shows a distinct `🛰 Squad` header with an inline progress bar (`████▒░░░`) and tally (`done/total ── ⟳running ✗failed`), one intent-led row per agent (`<status> <task id> <identity badge> <intent>`), and inline failure reasons for failed children. Depth/task plumbing and raw tool-output noise (`STATUS`/`TASK_COUNT`/`TASK_IDS`) are dropped from the card; full detail remains behind `[view-activity]`. Intent parsing handles both `•`-separated and whitespace-separated activity label shapes.
- Added `hash_edit` tool: hash-anchored line-patch edit format (issue #238). Model references line numbers + whole-file content hash instead of retyping old text. Supports 11 ops (SWAP, SWAP.BLK, DEL, DEL.BLK, INS.PRE/POST/BLK.POST/HEAD/TAIL, MV, REM), session-scoped snapshot store populated by `read`, xxHash32 tag validation, staleness recovery cascade (3-way merge, anchor remap, session-chain fallback), seen-line guard, tree-sitter block resolution, and parser tolerance. `read` emits `[path#TAG]` header + numbered lines in hashline mode; `:raw` selector bypasses.
- Added unified `read` resources for issue #239: selector suffixes, direct URLs, `skill://<name>` skill markdown reads, `skill://<name>/<relative-reference>` skill reference reads, and `session://`, `issue://`, and `pr://` internal schemes.
- Added Time-Traveling Stream Rules for streaming assistant output: regex rules can abort unsafe streams mid-turn, inject durable `ttsr_injection` reminders, retry safely, and replay without re-triggering stale partial output.
- Added schema-validated subagent output: profiles can declare JSON Schema contracts, subagent completions validate into structured output, and validation failures retry with redacted diagnostics.
- Added a shared workspace walker and directory-listing cache (`FsCache`) consumed by `find`, fallback `grep`, `repo_map`, and `list_files`. The walker performs single-pass gitignore-aware traversal with `AGENTS.md` discovery; the cache is listings-only, keyed by directory path and mtime with TTL expiry. Eliminates redundant independent directory walks across tool calls.
- Added embedded BPE token counting using `tiktoken-rs` with explicit `LazyLock<CoreBPE>` statics for both `o200k_base` and `cl100k_base` encodings. Token counting is now model-family aware (o200k for `gpt-5*`, `gpt-4o*`, `gpt-4.1*`, `gpt-4.5*`, `o1*`, `o3*`, `o4*`, `codex-*`; cl100k for `gpt-4*`, `gpt-3.5-turbo*`, `text-embedding-3*`, `text-embedding-ada-002`), uses `encode_ordinary` (no special tokens), and requires no provider round-trip.

### Changed

- Removed the legacy `edit` tool from the default active tool set; `hash_edit` remains the supported patching path.
- Changed Time-Traveling Stream Rules to default disabled (`ttsr.enabled: false`), requiring explicit opt-in before assistant deltas or tool-call arguments are inspected for streaming reminder retries.
- Removed `web_fetch` from the default active tool set; it remains dispatchable for compatibility while URL reads flow through `read`.
- Removed the provider-visible `skill` tool; skills now load through the unified `read` resource path so provider prompts expose one text-loading tool instead of separate read and skill tools.
- Replaced the grep tool's external ripgrep process path with an in-process `grep-regex`/`grep-searcher` engine using shared workspace walking, native strategy selection, bounded file reading, regex sanitization, and special-file safety.
- Switched BPE text counting from `encode_with_special_tokens` to `encode_ordinary`; empty strings now count as `0` tokens instead of `1`. Removed `bpe_for_model` and `*_singleton` usage in favor of explicit embedded `LazyLock<CoreBPE>` statics.

### Fixed

- Fixed replay durability for unsafe invalid-tool-call repair failures by preserving completed pre-failure user, assistant, function-call, and tool-result items without injecting recovery summaries that could expose partial invalid arguments.

## [0.51.1] - 2026-07-07

### Fixed

- Fixed Claude Code OAuth `invalid_grant` races when Claude Code CLI and magi-code refresh concurrently: the provider now re-reads the credential source (file or Keychain) before refreshing and before committing, preferring externally rotated credentials over stale in-memory refresh results. Keychain stays read-only; file writes remain atomic with `0600` permissions.

## [0.51.0] - 2026-07-06

### Added

- Added local `/changes` and `/rewind [--to <turn>] [--dry-run]` commands backed by per-session file-tool checkpoints. Shell and Mission Control handle them locally without provider routing; rewind previews are hash-gated, confirmation-protected, secret-safe, and checkpoint storage is pruned with deleted sessions.

### Fixed

- Fixed TTSR builtin destructive-command regex over-matching `trash /<scoped-path>`: the pattern now targets only root (`trash /`), home (`trash ~/`, `trash ~`), and glob (`trash /*`) targets, allowing legitimate scoped cleanup like `trash /Users/.../file.txt` or `trash ~/.cache/file` through without killing the provider stream.
- Fixed TTSR retry path being dead code across all HTTP providers: `incomplete_stream_error` was flattening the typed `TtsrInterrupted` error into a string via `format!()`, destroying the anyhow error chain that `ttsr_match_from_error()` relies on. TTSR interruptions now pass through unchanged, preserving the typed error so the retry arms (up to 3 retries with reminder injection) become reachable for Anthropic, Claude Code, OpenAI Codex, and OpenAI-compatible transports.

- Fixed Claude Code `/login` showing an `unsupported login provider` error in the TUI, interactive shell, and non-interactive shell: selecting `claude-code` now shows accurate setup guidance (`claude auth login`, credential sources, provider-keyed API key fallback) without spawning an OpenAI Codex login worker. Claude Code login picker status now reflects actual `claude-code` auth readiness instead of OpenAI-style OAuth account fields.

## [0.50.1] - 2026-07-06

### Added

- Added `openai_codex_text_verbosity` setting for OpenAI Codex responses, allowing `low`, `medium`, or `high` while preserving the existing `low` default.

### Fixed

- Fixed Anthropic `max_tokens=4096` hard-coded cap that truncated long responses: Anthropic and Claude Code providers now use the cached model catalog `max_output_tokens` limit instead of the arbitrary 4096 constant, falling back to 4096 only when catalog data is unavailable.

## [0.50.0] - 2026-07-06

### Added

- Added automated duplicate code detection tooling: `cargo-dupes` (Rust AST structural clone detection) and `jscpd` (token-based copy-paste detection) with repo-root config files (`dupes.toml`, `.jscpd.json`) and maintainer documentation in `docs/features/duplicate-detection.md`.
- Added shared `run_bounded_child_process` helper in `src/tools/process.rs` consolidating duplicated subprocess lifecycle logic (pipe readers, truncation flags, cancellation polling, timeout, process-tree cleanup) previously duplicated across bash, grep, ast_grep, and browser tools.
- Added shared `ReplayDropTrace` helper in `src/providers/replay_trace.rs` consolidating replay-drop counting and debug logging previously duplicated between OpenAI chat-completions and Anthropic body builders.
- Added shared TUI render test helpers (`find_text`, `find_text_in_area`) in `src/tui/render/test_support.rs` consolidating duplicated buffer-scanning code across four render test modules.
- Added shared `evals/magi-code-evals/src/providers/common.rs` module consolidating duplicated eval provider helpers (`bounded_text`, `sse_data_events`, `blocking_client`, `push_limited_tool_arguments`, `magi_code_auth_file_path`, `artifacts_from_parts`, `anthropic_messages_body`) across four eval provider implementations.
- Added shared agent test fixture helpers (`event_types`, `assert_event_types`, `run_request`, `RecordedRequests`, ProviderEvent shorthand constructors, hook config builders) in `src/agent/tests/mod.rs` consolidating ~290 LOC of duplicated test ceremony.

### Changed

- Changed provider `Provider` trait to provide a default `stream` implementation delegating to the required `stream_cancellable` method, eliminating identical `stream` boilerplate across four provider implementations.
- Changed OpenAI response body builder to use a single generic `append_response_conversation_item` method parameterized by sanitizer function, replacing near-identical `append_codex_conversation_item` and `append_custom_conversation_item` implementations.

### Fixed

- Fixed secret leakage in provider error responses by redacting error bodies before truncation, preventing credential tokens split at the display boundary from surviving into user/session output.
- Fixed secret leakage in MCP tool results by running `redact_sensitive_text` over MCP text and `structured_content` blocks before byte bounding, closing an untrusted-integration boundary gap.
- Fixed stalled subagent workers being detached while still executing: the scheduler now retains ownership until thread exit, preventing repository mutation, event emission, or resource holding after the caller observes a failed/canceled task.
- Fixed unbounded subagent scheduler event channel by switching to a bounded `sync_channel(512)` with `try_send` progress drops under backpressure, preventing memory growth during chatty subagent runs.
- Fixed TUI worker cancellation silently detaching provider/tool threads after timeout: blocked exit now reports `exit_blocked` and keeps the worker attached instead of silently logging `action=detach`.
- Fixed pipe reader thread detachment by adding a retry join after process-group cleanup, preventing blocked reader threads and file descriptors from accumulating when descendants hold the pipe open.
- Fixed `atomic_write` returning a generic error after the target file was already replaced: callers now receive a typed `AtomicWriteCommittedButUndurable` error distinguishing committed-but-undurable from not-committed.
- Fixed cross-process file lock cleanup removing replacement lock files: lock drop now validates an ownership snapshot before removal, preserving newer locks created at the same path.
- Fixed unsound Rust 2024 `set_var`/`remove_var` in parallel tests by unifying all test env mutation through `test_support::env`, eliminating local env mutexes in MCP and TUI test modules.
- Fixed stalled subagent shutdown blocking indefinitely after stall detection: the shutdown wait now applies a bounded grace deadline, returning partial failed results and a cleanup warning if the worker remains blocked.
- Fixed blocking `send()` on the bounded scheduler event channel for session, task-start, task-finish, and worker-failure events: all scheduler event sends now use `try_send()`, preventing backpressure from delaying cancellation observation.
- Fixed `update_raw_from_settings` silently dropping `no_color`, `file_autocomplete_respects_gitignore`, and `context` fields when persisting settings changes through the public update API.
- Fixed Claude Code OAuth token refresh reading the response body unbounded: the body is now capped at 64 KiB on both success and error paths via a bounded `Read::take`.
- Fixed inline Gemma tool-call parsing being globally enabled for all chat content: the parser is now default-off and only enabled for known Gemma/vLLM provider profiles.
- Fixed unbounded accumulation of detached `provider-header-wait` threads: a bounded worker slot limit (32) prevents unbounded thread growth from repeated canceled requests.
- Fixed OpenAI Codex `auth_refresh` callback not being cancellation-aware: the callback signature now receives `&AgentCancellation` so refresh can observe user cancellation.
- Fixed TUI render/projection mutating state via interior mutability: the plain-first transition was moved from the render path to the event/update layer, making render functions side-effect-free.
- Fixed `view_image` cancellation returning before worker threads stop: HTTP and body-reader `JoinHandle`s are now stored and joined with a 500ms grace on all exit paths.
- Fixed `web_fetch` not observing cancellation during blocking HTTP send/read: send and body read now run in a cancellable worker thread with the caller polling cancellation.
- Fixed pipe reader thread leak after repeated join timeout: subprocess pipe FDs are now closed before join, and detached reader threads are tracked and logged.
- Fixed failed partial JSONL append leaving a corrupt tail that breaks strict session reads: the append path now captures pre-append length and rolls back via `set_len` on write/flush/sync failure.
- Fixed context cache file fingerprint reading entire files into memory: fingerprinting now streams 64 KiB chunks into the hasher instead of allocating the full file.
- Fixed context cache key depending on caller-provided file order: fingerprints are now sorted by canonical path before key construction.
- Fixed runtime prompt building spawning external `rg --version` on every prompt construction: detection is now cached via `OnceLock` and runs at most once per process.
- Fixed provider body builders silently dropping malformed replay items for OpenAI chat completions and Anthropic: dropped items are now counted and emitted as debug diagnostics when `MC_PROVIDER_REPLAY_DEBUG` is set.
- Fixed startup update check thread being fire-and-forget: the handle is now stored in app lifecycle state and joined with a bounded timeout on shutdown.
- Fixed `--update` writing progress and status to stdout: diagnostics now go to stderr, preserving stdout for primary output.

## [0.49.9] - 2026-07-06

### Changed

- Reduced avoidable allocations and redundant computation on hot runtime paths: provider tool definitions are now built once per request body instead of twice, tool dispatch no longer clones full argument JSON unconditionally, TUI selection overlay no longer allocates padded text per visual cell, session append serialization runs before mutex/file lock acquisition, and duplicate tool-call detection uses O(1) set lookup instead of linear scan.

## [0.49.8] - 2026-07-05

### Changed

- Improved Mission Control TUI frame latency under streaming and scrollback load by deferring expensive startup/state work, caching visible transcript/card projections, and preserving selection/render correctness with focused regression coverage.

### Fixed

- Fixed Mission Control streaming assistant rendering jumbled text by preserving full assistant tails instead of truncating transient streaming projections.

## [0.49.7] - 2026-07-05

### Added

- Added token/prompt caching support to the Claude Code provider. The `anthropic_cache_ttl` setting now flows into `ClaudeCodeProvider`, emitting `cache_control` breakpoints (`ephemeral` for 5m, `ephemeral` with `ttl: "1h"` for 1h) and the `extended-cache-ttl-2025-04-11` beta header for 1h TTL. Cache remains opt-in: absent TTL produces no `cache_control`.

## [0.49.6] - 2026-07-05

### Added

- Added `/models` Mission Control command that manages model availability via an enable/disable modal with Global/Project settings scope, mirroring `/skills` and `/subagents`. Disabled models are filtered out of the `/setmodel` picker entirely. Shell `/setmodel provider/model` still rejects manually-typed disabled model IDs. CLI `--model` bypasses the disabled list.

### Fixed

- Fixed provider stream recovery after partial assistant progress so incomplete turns persist bounded recovery diagnostics, replay safely into later provider requests, and subagent workers auto-continue recoverable partial-output timeouts instead of stalling.
- Fixed Claude Code OAuth premium-model requests by adding the Claude Code billing route marker to OAuth-only system text, using `?beta=true` Messages requests, and updating subscription model aliases to `sonnet`, `opus`, and `fable` ids used by Claude Code.
- Hardened MCP HTTP transport against unbounded response bodies: success-path JSON reads are now capped at 10 MiB before deserialization, preventing memory exhaustion from malicious or oversized server responses.
- Enforced HTTPS on MCP OAuth `authorization_endpoint` and `token_endpoint` in authorization server metadata validation. Non-HTTPS endpoints are now rejected to prevent auth code/token leakage over plaintext.
- Expanded `web_fetch` SSRF protection to reject additional non-public IP ranges: carrier-grade NAT (`100.64.0.0/10`), benchmarking (`198.18.0.0/15`), documentation blocks (`192.0.2.0/24`, `198.51.100.0/24`, `203.0.113.0/24`), and broadcast (`255.255.255.255`).
- Bounded session metadata and title JSONL replay paths to 100K lines / 64 MiB, replacing previous unbounded `usize::MAX` reads that could cause memory/CPU exhaustion on large or corrupt session files.
- Fixed subdir instruction replay silently dropping seed state on session read failure; now uses bounded tolerant read and emits a session diagnostic warning.
- Capped recursive JSON redaction depth at 128 levels to prevent stack overflow on deeply nested provider/tool payloads during session persistence.
- Switched MCP GET SSE notification stream to a connect-timeout-only client, preventing the overall request timeout from prematurely killing long-lived SSE connections.
- Fixed `bound_text` panic when truncating at a non-char UTF-8 boundary; truncation now aligns to the nearest char boundary.
- Added 100-page iteration cap to MCP `tools/list` pagination to prevent unbounded loops from malicious servers returning perpetual `nextCursor`.
- Added JSON-RPC `"jsonrpc": "2.0"` version validation; messages with missing or incorrect protocol version are now rejected.
- Redacted subagent failure error text with `redact_sensitive_text()` before storing in parent-visible results, preventing potential credential/path leakage from child processes.
- Fixed subagent scheduler not joining worker threads on normal completion; late worker events are now drained and late failures propagated before returning.

## [0.49.5] - 2026-07-04

### Added

- Added debug-only TUI perf counters gated by `MAGI_TUI_PERF=1` (or `MC_TUI_PERF=1`) under debug builds. Footer displays compact drain time, render time, projected card count, and channel backlog. Release builds compile out all instrumentation with zero-cost no-ops.

### Changed

- Optimized Mission Control TUI display pipeline to eliminate FPS throttles and pixel-visibility delays across 11 fixes:
  - Initial frame draws immediately after alternate screen entry; heavy startup work (autocomplete file walk, MCP manager, subagent profiles, session listing, git branch) deferred to background worker with stale-request guards.
  - Budgeted event drain (128 events / 2ms) replaces unbounded queue drain; frames render between event chunks to prevent flood starvation.
  - Streaming assistant deltas now use an incremental redactor (O(delta) per token) instead of full accumulated text reconcile (O(n²) across stream). Streaming cards render as plain-text tail; markdown parsing deferred to completion.
  - `AssistantComplete` emitted to UI before persistence flush in both no-tool and tool-turn paths; sink failure still preserves replay persistence.
  - Session preview, session switch (up to 20k events / 16MiB hydration), and periodic footer git branch reads moved to worker threads off the UI thread.
  - Adaptive input poll (100ms idle / 0ms drain) replaces fixed 10ms poll cycle.
  - Transcript visual-line cache validation uses O(1) generation counter instead of full-history marker fold.
  - Git diff projection built in worker thread; diff detail draw materializes only visible viewport lines instead of cloning full diff per frame.
  - Activity detail body draw windows visible lines with per-width wrap cache instead of cloning full body per frame.
  - Streaming redactor holds back split `sk-`/`eyJ`/`key=` secret prefixes across token deltas.
- Added structured provider stream trace capture for incomplete Anthropic `tool_use` failures, including persisted replay-visible diagnostics across provider streams, session events, and context replay.

### Fixed

- Fixed subagent stalls caused by reasoning-only provider turns (no assistant text, no tool calls) silently ending the agent loop. The agent now detects this state and injects a single auto-continue (reason: `reasoning_only_no_output`), preventing 300s scheduler watchdog kills.
- Fixed edit tool batch errors reporting only the first failing edit index. The tool now pre-validates all `oldText` strings and reports every failing edit with its index and a truncated preview, e.g. `2 edit(s) old_text not found: edit 1: "missing1"; edit 2: "missing2"`.
### Changed

- Renamed slash command `/model` to `/setmodel` across command registry, error messages, help text, autocomplete suggestions, and feature documentation. The old `/model` token is now an unknown command.

### Added

- Added `[Alt-M]` Mission Control hotkey that opens the model picker when no prompt is running. The hotkey shares the same idle guard as `/setmodel` and reports a status message instead of opening the picker during an active run.
- Added `[Alt-M]` hotkey hint on the prompt border metadata line, shown before the active provider/model and hidden while a prompt is running.
- Changed Mission Control prompt pane border titles so the running prompt status and `[Alt-C]` cancel hint appear on the top-left border, while the `Prompt [Alt-P] • [Shift-Tab] Agent: …` title appears on the bottom-left border.
### Added

- Added token/context count summary to the `/system-prompt` Mission Control modal, showing estimated token count, max context window, and percentage using existing token projection and context budget facilities.
- Added skill source directory display in the `/skills` Mission Control modal, showing the parent directory of each discovered skill next to its name.
### Fixed

- Fixed autocomplete popup name column overlapping description text for long slash commands (`/system-prompt`, `/prune-sessions`). Name column now dynamically sizes to the widest visible candidate with a fixed gap so descriptions never butt against long command names.
- Fixed `ast_grep` tool to silently ignore empty/whitespace `rewrite` arguments instead of erroring.

## [0.49.0] - 2026-07-04

### Added

- Added session path tagging for new JSONL session events and metadata sidecars so Mission Control `/sessions` only lists sessions matching the current repository/worktree scope while hiding legacy sessions without explicit scope tags.
- Added Anthropic automatic prompt caching via top-level `cache_control` on every Anthropic request body, reducing cached input token cost by up to 90% and latency by up to 85% for multi-turn sessions. TTL defaults to 5 minutes (resets on each cache read) with optional 1-hour extended TTL configurable via `anthropic_cache_ttl` setting. Claude Code bridge intentionally uses a no-cache body variant.
- Added stable identity-based `prompt_cache_key` derivation for subagent runs so siblings with the same `{provider, model, identity}` reuse OpenAI cache prefixes instead of cold-starting per child session. Non-subagent modes keep session-id keys.
- Added provider-usage-calibrated token projection for Anthropic context budget decisions, using authoritative `Usage.input` from the prior response instead of the `chars/4` fallback so compaction thresholds trigger accurately.

## [0.48.2] - 2026-07-02

### Fixed

- Fixed Anthropic stream parser diagnostics when `message_stop` arrives with pending `tool_use` content blocks. Error message now includes recent parsed event types, pending tool id/name, and argument byte count without leaking raw partial arguments. Added regression coverage for partial `input_json_delta` followed by `message_stop`.

### Documentation

- Cleaned README tool documentation by moving EvalForge imagery into a dedicated Evaluations section and documenting `view_image` alongside related configuration and tool-safety references.

## [0.48.1] - 2026-07-01

### Added

- Added `include_directories` to the `list_files` tool so callers can include direct child directories alongside files while preserving sorted output and separate file/directory metadata counts.

### Fixed

- Fixed `/model claude-code/<alias>` selection requiring local Claude Code credentials even though Claude Code models are backed by a static catalog. Static Claude Code model selection now avoids credential readiness checks and persists the selected alias in isolated settings.
- Fixed MCP stdio transport shutdown deadlock: stdout reader thread join is now bounded (500ms) with detach fallback instead of blocking forever when an escaped descendant keeps the pipe open.
- Fixed MCP stdio transport not terminating the child process after a fatal reader error (malformed JSON-RPC or unreadable stdout). Reader fatal errors now trigger child/process-group cleanup via a shared cleanup handle.
- Fixed MCP HTTP transport shutdown deadlock: SSE notification reader thread join is now bounded (500ms) with detach fallback. Best-effort session DELETE moved after the bounded reader shutdown.
- Fixed interactive login flow hanging forever on blocking channel receives when the OAuth worker thread stalls. Progress and result receives now use `recv_timeout` loops that poll cancel state and worker liveness; cleanup join is bounded with detach fallback.
- Fixed `atomic_write` reporting success when parent-directory rename durability fails. `sync_parent_dir` now returns `io::Result` and errors propagate to callers with path context. Non-Unix platforms get explicit degraded-durability documentation instead of silent no-op.
- Fixed cross-process lock files becoming unrecoverable on non-Unix after a crash. Age-based stale lock recovery now applies on all platforms, not just Unix.
- Fixed `atomic_write` leaving temporary files on disk when the write closure panics. A `TempFileCleanupGuard` now removes the temp file on drop unless disarmed after successful rename.
- Fixed MCP OAuth token provider holding the provider mutex and cross-process file lock across network I/O during token refresh. Token refresh now uses a compare-and-swap pattern: read under lock, release for network, reacquire, compare generation, write.
- Fixed MCP OAuth token deletion not syncing the parent directory. `delete_token` now calls `sync_parent_dir` after successful `remove_file` for durable removal.
- Fixed tool `write_file` and `edit` operations lacking cross-process file locking. Both now acquire `CrossProcessFileLock` around the read-modify-write cycle, preventing silent lost-update races between concurrent `magi-code` processes.
- Fixed pipe reader threads being leaked when an escaped descendant holds the pipe fd open. `spawn_bounded_pipe_reader` now returns a `PipeReaderHandle` retaining the `JoinHandle`; callers join with a bounded grace period and warn via `CleanupOutcome` when the reader thread does not exit.
- Fixed `AgentSteering` queue operations panicking on mutex poison. All lock sites now use `into_inner()` recovery, mirroring the TUI worker poison pattern.
- Fixed Mission Control TUI activity tree not showing main-thread assistant messages. `TuiOutputSink` now bridges `OutputEvent::AssistantDelta`/`AssistantComplete` to `ActivityEvent::Started`/`Delta`/`Finished`, mirroring the subagent activity sink pattern. Each assistant text segment between tool calls gets its own root-level activity node.
- Documented non-Unix process cleanup limitation: `terminate_direct_child` only kills the direct child, not descendants. Unix-only platform support documented with upgrade path (Windows Job Objects) for future cross-platform target.

### Changed

- Split 6 oversized modules into focused submodules without behavior changes: `src/cli/mod.rs` (1125 lines → `cli/output.rs` + `cli/validation.rs`), `src/sessions/mod.rs` (2771 lines → `sessions/{event,manager,metadata,read,write,prune}.rs`), `src/output.rs` (2584 lines → `output/{redaction,events,renderers/{plain,rich,cli}}.rs`), `src/providers/stream.rs` (2471 lines → `stream/{openai_responses,chat_completions,reasoning,inline_tools}.rs`), `src/tui/render/mod.rs` (1283 lines → `render/modals/{sessions,skills,mcp,tools,subagents,auth,model,system_prompt}.rs`), and `src/tui/controller/app/mod.rs` (616 lines → `app/{actions,reducer}.rs` with `InputAction` dispatch extracted to reducer seam).

### Removed

- Removed `magi-code dna` subcommand: extracted into standalone `codebase-dna` crate. The DNA fingerprint generator had zero coupling to the agent runtime (providers, tools, sessions, MCP, hooks, TUI) and added scope creep to the coding-agent binary. Users who want the codebase DNA visualization should install the standalone `codebase-dna` tool.

## [0.48.0] - 2026-06-30

### Added

- Mission Control steering now injects pending messages after any completed agent action (tool lifecycle or text-only assistant response), not only after tool boundaries. Text-only responses with pending steering continue the turn instead of discarding queued messages.

### Changed

- `cd` in bash commands now respects `tools.bash.absolute_paths`: allowed when `true` (default), rejected when `false` with a setting-referencing error. Previously `cd` was unconditionally rejected regardless of the setting.

### Fixed

- Fixed session history loss after provider stream errors or user cancellation: aborted turns now always persist `turn_status` (even with empty assistant text), flush pending assistant chunks before cancellation, and record a local-only `abort_recovery` event with redacted reasoning/tool progress. Replay reconstructs these as provider-visible recovery summaries instead of silently dropping the entire turn.

## [0.47.0] - 2026-06-29

### Added

- Added native eval-harness skill benches for `rust-code-quality` and `rust-dev`, including TOML case fixtures, deterministic scoring, JSON/text reports, candidate skill gates, and SkillOpt artifact bridge staging.
- Added project-level settings scope management for `/tools`, `/skills`, and `/subagents` Mission Control modals: pressing `[Tab]` toggles between Global (`configDir/settings.json`) and Project (`<cwd>/.magi-code/settings.json`) scopes. All modal mutations (enable/disable tools, skills, subagents) write to the active scope only.
- Added persisted `tools.disabled` and `subagents.disabled` settings fields with scoped read/write APIs.
- Added symlink escape rejection for project `.magi-code` paths.
- Added scope label and `[Tab] switch scope` help text in all three modals.
- Added `magi-code dna` subcommand: generates a deterministic DNA fingerprint and ASCII-art double-helix visualization of a codebase's language distribution, file counts, line counts, and structural depth. Walks the directory respecting `.gitignore`, classifies 17 language types, computes an FNV-1a content-addressable hash, and renders a language distribution table with bar chart.
- Added 4 eval cases for grep/ast_grep tool selection disambiguation: `grep_for_todo_comments` and `search_split_mixed_query` (grep), `ast_grep_for_function_definitions` and `ast_grep_for_method_calls` (ast_grep). Cases test inferred tool selection without explicit tool names, negative assertions (`DidNotCallTool`), and mixed-search split behavior requiring both tools. Updated synthetic eval agent to support multiple tool calls per instruction.

### Documentation

- Clarified `grep` and `ast_grep` tool prompt descriptions with concrete examples of what belongs to each tool: function definitions, struct/enum definitions, method calls, type-qualified paths, attributes, and control-flow shapes belong to `ast_grep`; literal text, comment markers, and version strings belong to `grep`. Added explicit rule to split mixed literal+structural searches across both tools instead of folding into one `grep` alternation.

### Changed

- Runtime now seeds disabled tools/subagents from effective merged settings on startup (TUI and non-TUI).
- Mission Control modals refresh effective disabled state after each scoped write.
- Project disabled lists inherit effective/global state until first project mutation; explicit empty project lists persist to override global disables.

## [0.46.0] - 2026-06-29

### Added

- Added `repo_map` built-in tool: returns a compact, ranked structural codebase map using in-process tree-sitter symbol extraction. Supports Rust, Python, TypeScript/TSX, and Go. Walks source files respecting `.gitignore`, extracts definitions (functions, structs, classes, traits, interfaces, types, enums, modules, constants) and references (calls, instantiations), ranks symbols by reference-graph centrality with query/path boosting and common/private-name penalties, and renders a token-budgeted tree grouped by file. Includes per-file symbol caps (200), file scan cap (1000), 512KB file size cap, cancellation checks throughout, and dedicated `tools.repo_map.absolute_paths` safety setting.

## [0.45.2] - 2026-06-29

### Added

- Added Framework and Z.ai providers to the eval harness matrix: Framework can read `custom_providers.framework.base_url` from settings with optional keyless requests, and Z.ai uses its coding API endpoint.
- Added OpenAI-compatible eval transcript metadata for tool-call source and raw SSE data lines to diagnose structured versus Gemma inline tool calls.

### Changed

- Removed `/models` as a recognized slash-command alias; `/model` remains the canonical model selector.

## [0.45.1] - 2026-06-29

### Changed

- Eliminated O(n²) duplicate tool-result scan in OpenAI/Codex body builder: replaced per-item linear scan of accumulated input with a `HashSet<String>` seen-call-id set, matching the existing chat/Anthropic builder pattern.
- Reduced `view_image` memory amplification: base64 buffer preallocated to exact encoded capacity, raw image bytes moved (not cloned) into encoder, HTTP body built as `String` instead of `serde_json::Value`, response reader `Vec` preallocated to configured max size. Peak memory reduced from ~4× to ~1.5× max image size.
- Made settings JSON schema write conditional: `settings.schema.json` is now only written when missing or content differs from the generated schema, eliminating a per-startup disk write on warm starts.
- Consolidated settings validation from 3 passes to 1: `Deserialize` now performs structural normalization only, `read_settings` is the single validation source of truth, and redundant re-validation in `EffectiveConfig::from_loaded_settings` was removed.
- Reduced hook payload serialization overhead: inline envelope path now serializes from borrowed references instead of cloning `Value` bodies; early skip avoids embedding body text when it alone guarantees overflow past the size limit; `cwd.canonicalize()` runs once per affected-path build instead of per path.
- Cached Git diff rendering in Mission Control: `Vec<Line<'static>>` is built once in `replace_diff_text()` and reused across frames instead of cloning and converting the full diff every draw. Visual row count is cached per wrap width and invalidated on diff text change.
- Optimized session append path: metadata sidecar rebuild from full JSONL scan is now deferred to listing/prune operations. Append writes an incomplete O(1) sidecar marker; complete metadata is rebuilt lazily when needed for listing or pruning.
- Decoupled `list_files` from `find` absolute-path policy: added dedicated `tools.list_files.absolute_paths` setting (default `true`) for per-tool consistency with read/grep/edit/write. Previously `list_files` piggybacked on `find_absolute_paths`.
- Wired `list_files` into hook affected-path tracking as `read_target`, matching `find`/`grep` behavior.

### Fixed

- Allowed the built-in `bash` tool to execute shell command chains containing `&&` while continuing to reject unsafe shell metacharacters.
- Added guarded one-time auto-Continue recovery for provider semantic-progress stream timeouts after visible partial assistant text, preserving transcript/replay continuity while blocking recovery when any tool-call progress was observed.
- Fixed `find` tool ignoring `tools.find.absolute_paths` setting: two unconditional cwd jails always rejected outside-cwd absolute paths regardless of the setting. Absolute outside-cwd paths now work when `tools.find.absolute_paths=true` (default), and are rejected with a setting-referencing error when `false`. Outside-cwd search output uses full canonical absolute paths.

### Documentation

- Slimmed MCP configuration detail in README to a concise entry-point reference; full transport, OAuth, security, and diagnostics detail remains in `docs/features/mcp-stdio-tools.md`.
- Added EvalForge badge and tool-eval report share card to README.

## [0.45.0] - 2026-06-28

### Added

- Added project-scoped settings: `.magi-code/settings.json` in the current working directory now supersedes global `~/.magi-code/settings.json`. Objects deep-merge recursively; arrays and scalars replace. Maps (`mcp_servers`, `custom_providers`) union by key with local values winning. Writes remain global-only; local file is hand-edited or committed per project. Lookup is cwd-only with no parent-directory traversal.
- Added Gemma inline tool-call parsing to the eval harness OpenAI-compatible provider: detects `<|tool_call>call:NAME{ARGS}<tool_call|>` payloads emitted inline in content deltas by Gemma 4 / diffusiongemma on vLLM, with tokenizer-escape (`<|"|>`) normalization, unquoted JSON key fixing, and extra-quoted argument unwrapping.
- Added tool-call source tracking (`structured`, `gemma_inline`, `none`) and raw SSE data-line capture to eval transcript metadata for diagnostics.
- Added `nvidia/diffusiongemma-26B-A4B-it-NVFP4` model to the eval matrix.

### Changed

- Removed `http://` base URL restriction for custom providers and MCP HTTP servers: non-localhost `http://` URLs are now accepted (previously only `localhost`/`127.0.0.1`/`::1` were allowed). Non-http/https schemes, credentials, and provider endpoint URLs are still rejected.
- Changed Mission Control help overlay centering to use Ratatui `Flex::Center` layout.
- Refined `edit` tool prompt to document the `allow_multiple_matches` parameter behavior.
- Refined `find` tool prompt description wording, fixed `contest` → `contents` typo, and emphasized content-search exclusion.
- Tweaked `ast_grep` and `edit` eval case instruction wording for clarity.

## [0.44.0] - 2026-06-27

### Added

- Added `list_files` built-in tool: takes a path, returns sorted direct child regular files (max 1000, `truncated` metadata when capped). Reuses `find_absolute_paths` safety policy.
- Added automatic one-time migration of default config directory from `~/.mc` to `~/.magi-code` on first launch. Migration runs only when `MC_HOME` is unset and `~/.magi-code` does not exist.
- Added multi-turn eval continuation: read-only first responses now trigger a second API call with synthetic tool results, enabling models that read before editing to proceed.
- Added `/subagents` slash command in Mission Control TUI that opens a modal for enabling/disabling discovered subagent profiles for the current session.
- Added realistic synthetic tool results in eval continuation, using per-file mock content so read-before-edit models can proceed to mutation calls.
- Added failure analysis documentation for eval matrix results.
- Added cascading instruction discovery: when `instructions.subdir_discovery` is enabled (default `false`), built-in tools touching subdirectory paths automatically discover `AGENTS.md` files by walking ancestor directories toward root (nearest-first, stops before root). Discovered files are injected as provider-visible context items, visible in transcript and activity tree, deduped per-session. Symlink-safe, 256KB bounded, subagent-isolated.

### Changed

- Changed default config directory from `~/.mc` to `~/.magi-code`. Set `MC_HOME` to override.
- Relaxed `ast_grep` eval expectations by dropping exact pattern/rewrite string matching, accepting valid AST metavariable variants.
- Simplified edit eval expectations by removing strict read-before-edit ordering requirements.
- Renamed the `parallel_subagents` tool to `subagents` across the codebase for clarity: tool name, Rust types, functions, fields, settings key (`tools.subagents` with serde alias `parallel_subagents` for backwards compatibility), prompt files, and prompt tag `<Parallel-Subagent-Identities>` → `<Subagent-Identities>`.
- Refined tool prompt descriptions for `ast_grep`, `bash`, `browser`, `edit`, `find`, `subagents`, and system/tool prompt wrappers.
- Relaxed eval expectations across `ast_grep`, `bash`, `browser`, `edit`, `find`, `view_image`, and `web_search` to accept valid model behavior variants.
- Clarified the `web_search` eval instruction to avoid `code_search` ambiguity.
- Added precision wording to the edit eval instruction for exact text matching.

### Fixed

- Fixed Mission Control activity tree prematurely marking still-running subagent (or any active parent node) as `Failed` when a child tool call failed. Active parent nodes now retain their running status until they receive their own authoritative `Finished` event.
- Fixed OpenAI-compatible continuation request bodies by adding the required assistant-message `content` field.
- Fixed eval continuation predicate so accompanying final text no longer blocks continuation.
- Fixed continuation failures to preserve first-turn artifacts instead of dropping them.
- Fixed token merging to preserve `None` semantics when neither turn reports tokens.

## [0.43.3] - 2026-06-26

### Added

- Added compaction summary display in Mission Control transcript completion card, showing redacted/sanitized summary text after successful compaction.
- Added `ActivityKind::Compaction` variant and Activity Tree lifecycle items (started/finished/canceled) for compaction runs in Mission Control.
- Added `CalledToolsInOrder` eval expectation type for verifying ordered tool-call sequences, with `edit` eval cases now asserting `read` before `edit` tool ordering.

### Changed

- Wrapped provider-visible available-tools list in explicit `<AVAILABLE_TOOLS>` XML section for clearer prompt structure.
- Clarified browser tool command examples as argument-prefixed labels for stronger prompt-guidance accuracy.
- Added `read` tool precondition guidance to `edit` tool description so agents read file context before editing.
- Relaxed `ast_grep` eval case expectations to match tool-call arguments without over-specifying exact pattern values.

### Documentation

- Updated `grep`, `ast_grep`, and `find` tool prompt descriptions with bidirectional cross-references to steer agents toward the correct search tool (text vs structural vs path).

## [0.43.2] - 2026-06-26

### Added

- Added prompt-guidance eval cases for `view_image`, `web_fetch`, and `ast_grep`, expanding eval harness coverage to 54 cases across 14 built-in tools.
- Added Z.ai GLM-5.2 eval matrix support through the ZAI provider adapter.

### Changed

- Renamed eval case directories from `ffgrep`/`fffind` to canonical `grep`/`find` tool names and updated eval documentation and synthetic tool-case mappings.

### Fixed

- Fixed over-specified prompt-guidance eval expectations for browser connect mode, `view_image` prompts, and `ast_grep` rewrite previews.

## [0.43.1] - 2026-06-26

### Added

- Added `bash.git_log` curated output compression rule for `git log --oneline` commands, summarizing commit count and first capped commit subjects.

### Changed

- Expanded tool output compression classifier to support `git --no-pager diff/status/log` commands that were previously missed.
- Allowed safe fd redirects (`2>&1`, `1>&2`) in compressed bash commands, enabling coverage of common `cargo test 2>&1` patterns.
- Added safe pipe whitelist (`grep`, `rg`, `tail`, `head`, `sed`, `cat`, `wc`, `sort`, `uniq`, `cut`, `tr`) to output compression, allowing curated summary of piped commands like `cargo test 2>&1 | tail -25`. Unsafe pipe targets (`awk`, `xargs`, `tee`) and compound operators (`&&`, `||`, `;`) still pass through unchanged.

## [0.43.0] - 2026-06-26

### Changed

- Renamed built-in search tools from `ffgrep` to `grep` and `fffind` to `find` to remove vestigial `fff-search` branding. Legacy tool names remain accepted as dispatch aliases for backwards JSONL session replay compatibility, and old `settings.json` keys (`ffgrep`, `fffind`) remain accepted via serde aliases.

## [0.41.0] - 2026-06-26

### Added

- Added `web_fetch` built-in tool that performs HTTP GET requests to public URLs and returns clean extracted markdown content. Uses `dom_smoothie` (Mozilla Readability port) for main-content extraction with `fast_html2md` fallback for non-article pages. Enforces SSRF safety: blocks private/loopback IPs (including IPv4-mapped IPv6), disables redirects, caps downloads at 512 KiB and output at 48 KiB, applies secret redaction, and supports cancellation.
- Added `/mcp` slash command to Mission Control TUI that opens a modal for enabling/disabling configured MCP servers. Toggle persists to `settings.json` and takes effect next agent run.
- Added `/tools` slash command to Mission Control TUI that opens a toggle-list modal for session-level enable/disable of all available tools, including built-in tools and MCP server tools. Disabled tools are hidden from provider schemas, removed from system prompt tool docs, and rejected at dispatch.

## [0.42.0] - 2026-06-26

### Added

- Added `ast_grep` built-in tool for structural code search using AST pattern matching via the `ast-grep` binary. Matches code structure, not text — eliminates false positives in comments and strings. Supports `$METAVAR` wildcards for pattern variables, optional language hint with auto-detection fallback, optional rewrite pattern for diff preview without modifying files, bounded output, timeout, and cancellation.

## [0.40.6] - 2026-06-25

## [0.40.5] - 2026-06-24

### Fixed

- Fixed Mission Control TUI showing duplicate assistant message before and after tool calls by emitting `AssistantComplete` before tool lifecycle so the TUI reconciles the existing transcript row before the hard stream boundary clears the active assistant index.

## [0.40.4] - 2026-06-24

### Documentation

- Regenerated hierarchical AGENTS.md knowledge-base docs: added `src/mcp/`, `src/hooks/`, `src/tui/controller/` coverage; updated root, `src/`, and `src/tui/` for new modules and recent refactors.

### Changed

- Refactored oversized TUI/runtime source files into focused submodules and adjacent test files for maintainability, preserving behavior and public APIs.

### Fixed

- Added progressive backoff for OpenAI-family 429 rate-limit stream retries before surfacing retry exhaustion.
- Fixed Mission Control TUI Branch label to periodically refresh the current git branch so it no longer stays stale after an external `git checkout` during an active TUI session.
- Guarded paste-burst Enter heuristic against active modals to prevent paste-newline detection from interfering with modal navigation.
- Normalized paste CRLF and detected paste burst for multi-line paste on Windows.

## [0.40.3] - 2026-06-24

### Added

- Added `context.model_overrides` per-provider/model context budget overrides, applied after cached catalog windows for normal runs and `/compact` checks.
- Added EvalForge upload wiring for the eval harness, including the `eval-core` 0.4 upgrade, shared `--upload-project-id` CLI option for single and matrix runs, and README guidance for `EVALFORGE_API_KEY` usage.

## [0.40.2] - 2026-06-24

### Fixed

- Fixed stale session/config lock recovery with a recovery guard so concurrent stale cleanup does not delete a newly acquired replacement lock.
- Fixed default atomic writes on Unix to preserve existing target file permissions when no explicit mode is provided.
- Fixed updater diagnostics so launch failures include actionable Cargo/PATH guidance without retaining unsanitized runner errors in error chains, while keeping detached Windows update messaging intact.
- Cached updater redaction regexes instead of recompiling them for each sanitizer call.
- Verified the accepted `syntect` -> `bincode` RustSec advisory policy remains narrowly scoped to `RUSTSEC-2025-0141`.
- Fixed compaction to build provider requests and checkpoint cutoffs from one bounded session snapshot, preserving events appended while summary generation is running.
- Fixed context-cache file fingerprints to use SHA-256 content digests instead of 64-bit stable hashes.
- Fixed Rust audit findings by bounding streaming redactor buffering, limiting custom-provider model catalog discovery concurrency, and returning promptly from disconnected manual OAuth login fallback.
- Fixed redaction gaps in unknown-tool scalar argument display and update-check diagnostics so assigned sensitive values and case variants are sanitized before display.
- Clarified and hardened Herdr reporting as best-effort observability: socket write failures are explicitly ignored, sequence values document generation order rather than delivery order, and the intentional public crate API surface remains non-breaking.

## [0.40.1] - 2026-06-23

### Fixed

- Fixed diffusiongemma/vLLM inline Hermes-style tool calls emitted as assistant text (`<|tool_call>call:...<tool_call|>`) by parsing them into normal tool-call events, including split chunks, unquoted argument keys, and Gemma quote tokens.
- Fixed diffusiongemma/vLLM malformed argument chunks where valid tool arguments are followed by trailing empty `{}` deltas, and normalized extra-quoted string values such as `"\\\"smoke_test.log\\\""` before tool execution.

## [0.40.0] - 2026-06-23

### Fixed

- Fixed qwen and other vLLM-served OpenAI-compatible chat-completions models silently dropping tool calls: tool-call IDs with non-`call_` prefixes (e.g. `chatcmpl-tool-*`) are now correctly promoted to call identifiers instead of being discarded.
- Fixed inline `<think>...</think>` reasoning tags leaking into visible assistant text for qwen/vLLM models: reasoning content before the closing `</think>` marker is now routed to the reasoning summary instead of user-visible output.

## [0.39.10] - 2026-06-23

### Fixed

- Fixed Windows `--update` failing with "access denied" even as admin: `cargo install` now spawns detached (`CREATE_NEW_PROCESS_GROUP | CREATE_NO_WINDOW`) so the parent process exits and releases the executable file lock before Cargo attempts the overwrite.

## [0.39.9] - 2026-06-23

### Fixed

- Fixed activity tree stale parent/root topology when a duplicate `Started` event changes an existing node's parent.
- Fixed session history silently dropping malformed `tool_result` events; now emits a sanitized transcript warning.
- Fixed session switch blindly draining critical events (`RunFinished`, `RunCanceled`, `Error`); critical events now survive stale drain.
- Fixed provider worker thread detached on TUI exit; now joins with bounded grace period before detach.
- Fixed bounded channel delaying worker completion by ~500ms; consolidated two sequential critical sends into one composite event.
- Fixed worker mutex poisoning silently dropping final-event reconciliation.
- Fixed Git porcelain parser using line-based format; now uses NUL-delimited `-z` records for correctness with exotic filenames and renames.
- Fixed Git timeout cleanup silently ignoring process-group kill failures.
- Fixed TUI leaving terminal in raw/alt-screen mode on panic; panic hook now restores terminal state.
- Hardened `src/tools` audit findings across `view_image`, `browser`, and Exa search tools: bounded image/Exa reads, image magic-byte validation, custom Responses routing, cancellation checks, serialized browser subprocess operations, stricter browser argument parsing, secure temp script directories, response caps, and HTTP client reuse.
- Clarified dependency/CI audit outcomes with ratatui-comfy-tabs license allowance, documented accepted AWS-LC/rustls build-chain risk, and eval-crate CI verification.
- Fixed skill discovery audit findings: CRLF line endings no longer silently strip frontmatter metadata, same-root duplicate skill names now emit a diagnostic instead of silently overwriting, missing home directory no longer falls back to CWD-relative legacy skills, skill file size validation now reads from the same file handle to close a TOCTOU gap, and shallow discovery no longer issues redundant `exists()` syscalls.
- Fixed `parallel_subagents` reliability and safety edge cases: parent cancellation and worker setup failures now cancel and drain child workers before returning, provider-visible subagent output serializes display paths lossily instead of hiding serialization failures, profile discovery rejects symlinked roots, and truncation respects tiny character limits.
- Fixed shell cwd-scope preflight hardening for newline-separated commands and embedded option/assignment path escapes.
- Fixed interactive OpenAI Codex login cleanup so non-success worker paths cancel, close manual input, and join before returning.

### Changed

- Documented fire-and-forget contract for ephemeral helper threads (git refresh, model catalog, browser opener, update check).
- Cached help text with `LazyLock` to avoid rebuilding on every mouse wheel event.
- Added `--locked` to CI Cargo commands for reproducible builds.
- Changed skill frontmatter storage from `serde_json::Value` to plain `String` to match actual parser behavior, and stripped full skill bodies from stable TUI session config (metadata-only) to reduce resident memory in long-running sessions.
- Refactored shell auth and compaction helpers into focused modules while preserving public shell APIs.

### Documentation

- Added tools audit remediation plan documenting verified finding coverage and intentional exclusions.

## [0.39.8] - 2026-06-23

### Added

- Added bounded, redacted session-listing/pruning diagnostics for invalid or corrupt session entries instead of silently skipping them.
- Added MCP hardening for protocol-version validation, repeated `tools/list` cursor rejection, failed GET-SSE pending-response detection, checked OAuth token expiry parsing, and UTF-8-safe bounded error truncation.
- Added syntax-highlighting prewarm before Mission Control startup to avoid first-code-block cold-start latency.

### Changed

- Refactored print-mode agent setup/turn-loop orchestration, context replay extraction, hook runtime/tests, provider tests/SSE helpers, and Markdown renderer internals without changing public behavior.
- Centralized settings validation, canonical JSON, stable hashing, token traversal, in-process file-lock helpers, and command provider-selection plumbing to remove duplicated logic.
- Tightened command/logout/model-selection internals with typed provider errors, borrowed path configuration, and strict TUI logout behavior matching shell behavior.

### Fixed

- Fixed Print-mode completion potentially hanging while waiting on blocked background session-title generation; title jobs now join only after they finish, including guard-drop paths.
- Fixed auth/settings hardening gaps: auth reads now lock and use same-handle validation with Unix no-follow behavior, Windows auth reparse points are rejected, custom-provider labels reject secret-looking values, and unknown nested hook settings survive unrelated updates.
- Fixed instruction discovery TOCTOU/error handling and made `.md` suffix checks case-insensitive.
- Fixed hook execution correctness/security: multi-file `read.paths` affected-path metadata, continued hook `context_items` preservation, block/fail context clearing, payload-ref session-id traversal validation, cleanup warnings, joined stdin writer threads, and symlink containment handling via canonicalization.
- Fixed `skill` tool calls with empty or whitespace-only `reference` values to load the default `SKILL.md` instead of failing validation.
- Fixed session metadata/listing resilience: sidecar write/update failures warn without aborting JSONL appends, invalid session files surface bounded diagnostics, and title generation avoids cloning prompt text.
- Fixed Markdown rendering of link destinations, `~~~` unclosed fence detection, CommonMark fence indentation/length handling, diff classification coverage, and zero-allocation blank-line checks.
- Fixed provider reliability/security issues: redacted Debug output, sanitized credential-bearing transport errors, retry-path parser propagation, panic-free conversation item borrowing, honored HTTP request methods, required cancellable JSON streaming, Claude Code auth mutex release during I/O, joined error-body workers, shared catalog transport cleanup, bounded retry jitter, preserved OAuth refresh body-read context, and extracted SSE helpers/tests.
- Fixed MCP stdio shutdown avoiding a blocking stdin flush before process termination.

### Documentation

- Updated eval harness docs for stripped `--dump-prompt` context, JSON/HTML result output, Foundry matrix credentials, relaxed expectation design rules, and current tool-case coverage semantics.
- Added audit/remediation plans for agent, context, commands, config, hooks, rendering, MCP, and provider code-quality work.

## [0.39.6] - 2026-06-22

### Changed

- Simplified provider-visible built-in tool list rendering so each entry uses the tool description directly instead of duplicating canonical tool names.
- Tightened prompt-guidance eval cases to remove wording that biased tool selection while preserving expected argument coverage.

## [0.39.5] - 2026-06-22

### Changed

- Increased provider stream timeout tolerances: semantic-progress stalls now wait 60s before failing, and provider read-idle stalls now wait 120s without bytes before timing out.
- Tightened provider-visible tool guidance to omit unused optional arguments, prefer specific tools over shell fallbacks, and render built-in tool list entries without redundant markdown bullets.
- Removed duplicated global behavior directives from the bundled base system prompt so higher-priority instruction layers own those rules.

### Fixed

- Fixed Codex session replay after switching from Chat Completions-style providers/models by stripping replayed assistant `tool_calls` from Codex Responses `input` while preserving structured `function_call` / `function_call_output` replay items.
- Fixed `cargo deny check bans` failing with 3 unhandled duplicate-version errors (`getrandom`, `hashbrown`, `r-efi`) and ~20 stale unmatched-skip warnings from removed dependencies; rebuilt the `deny.toml` skip list to match the current `Cargo.lock` transitive graph.
- Fixed a minor TOCTOU gap in auth file reads (`read_json_if_exists`) by replacing the `exists()`-then-`read()` pattern with a `NotFound`-aware `match` and `with_context` error diagnostics matching the settings-file read path.
- Fixed a test-only clippy lint (`for loop over a single element`) in the view-image unsupported-provider test.
- Migrated the provider HTTP client cache from `Mutex<Option<Client>>` to `OnceLock<Client>` for idiom consistency with the rest of the codebase.

### Added

- Added MCP (Model Context Protocol) client support as a from-scratch blocking implementation with no external MCP crate dependency.
  - Phase 1: stdio transport for local MCP servers using newline-delimited JSON-RPC over child process stdin/stdout.
  - Phase 2: Streamable HTTP transport for remote MCP servers using `reqwest::blocking`, session management, SSE parsing, background notification streams, and header-based authentication.
  - Phase 3: OAuth 2.1 authentication with Authorization Code + PKCE (S256), metadata discovery, optional dynamic client registration, token storage with `0600` permissions, proactive refresh, and reactive refresh on authorization failures.
  - Dynamic MCP tool definitions are discovered at startup and merged into OpenAI Responses, Chat Completions, and Anthropic provider payloads alongside built-in tools.
  - MCP tools use the `mcp__<server>__<tool>` namespacing convention with a route table for execution.
  - Multi-server startup is best-effort so one broken MCP server does not prevent a session from starting.
  - Added CLI diagnostics for `magi-code mcp list`, `magi-code mcp test <server>`, `magi-code mcp login <server>`, and `magi-code mcp logout <server>`.
  - Added `mcp_servers` settings support for stdio and HTTP servers, including `{env:VAR}` header indirection for secrets.
  - Hardened MCP security with filtered child-process environments, bounded/sanitized tool results, redacted secret-bearing debug output, protected token files, and cross-process token-store locks.

### Documentation

- Added ADR-0045 for MCP stdio client tools and ADR-0046 for MCP OAuth token authentication.
- Added PRD-0066, PRD-0067, and PRD-0068 covering MCP implementation phases 1-3.

## [0.39.0] - 2026-06-21

### Changed

- Converted bundled built-in tool prompt fragments from markdown/XML blocks to compact JSON objects with `tool_name`, `tool_description`, and `tool_arguments`, preserving runtime-visible names, required arguments, bounds, enums, examples, and nested argument shapes.
- Tightened the available-tools wrapper to tell models to omit empty/unused arguments and avoid unsupported arguments.
- Added runtime fact rendering for prompt templates so bundled system prompts can inject operating-system and terminal-environment context.
- Refined the image-analysis system prompt wording while preserving evidence-only response constraints.

### Fixed

- Fixed eval harness reports missing system prompts, per-case metadata, and raw model transcripts: the single-run and matrix runners now populate `RunMeta` with the provider-effective system prompt and `cases_dir`, and all four provider adapters feed OpenAI-style role-tagged transcript entries (`user`/`assistant` with compact JSON-string tool-call arguments) into `RunArtifacts.transcript` instead of placeholder text and compact summary counts.

## [0.38.2] - 2026-06-21

### Changed

- Rewrote provider-visible tool description prompts for all 12 built-in tools (`read`, `view_image`, `bash`, `browser`, `edit`, `write`, `ffgrep`, `fffind`, `skill`, `parallel_subagents`, `web_search`, `code_search`) into a consistent structured `<Tool>` block format with explicit required/optional parameter lists, bounds, and enums that mirror the runtime schemas in `src/tools/capability.rs`.
- Tightened the base system prompt: streamlined the directive list, fixed `Assimilate` capitalization, and dropped the unused `{{has_ripgrep}}` placeholder from `USER-SYSTEM`.
- Reframed the skills, tools, and subagent-identity prompt wrappers to emphasize proactive loading/dispatch and renamed `<Subagent-Identities>` to `<Parallel-Subagent-Identities>` to match the actual tool name.

### Removed

- Removed stale generated `prompts/AGENTS.md` knowledge-base doc from the prompts tree.

## [0.38.1] - 2026-06-20

### Added

- Added Mission Control visibility for provider-context injection so hook-supplied context items now appear in the activity tree, transcript replay/history, output events, and configuration docs instead of staying invisible provider-only payloads.

- Added eval-core HTML/JSON report output for the eval harness. The matrix runner now accepts `--matrix-results <DIR>` and the single-run runner accepts `--results <DIR>`; when set, `RunMeta::persist_to` auto-writes one JSON `RunRecord` per model and regenerates a self-contained offline `report.html` (sortable leaderboard, model × case heatmap, per-case transcripts). The matrix runner was restructured to run all 44 tool cases per model in one combined `run_suite_with_meta` call so each model produces a single complete `RunRecord` instead of one per tool directory.

### Fixed

- Fixed cancelled or failed partial assistant text being dropped on session resume: turns ending in cancellation or stream error now persist explicit terminal state (`turn_status` with `status=cancelled|failed` and accumulated `assistant_text`), and context replay now includes that partial assistant text as provider-visible history instead of discarding it as uncommitted EOF activity.
- Fixed stream delta ordering so `OutputEvent::AssistantDelta` is emitted to the output sink before `AgentRunOutput`, `AgentTurnState`, and the assistant chunk batch mutate; sink rejection no longer advances internal/session state.
- Fixed Anthropic streaming silently dropping a pending tool-use block when `message_stop` arrives without a matching `content_block_stop`; `message_stop`/finish now errors if any pending tool-use blocks remain incomplete.
- Fixed Anthropic tool stream merging/overwriting tool calls when the `index` field is missing (previously defaulted to 0); index is now required for tool start/delta/stop events and duplicate active indexes are rejected.
- Fixed potential `u64` overflow in OpenAI and Anthropic usage-token totals by replacing eager `+` additions with `saturating_add`.
- Fixed SSE `data:` line parsing in the OpenAI/Codex/custom and Anthropic stream parsers to strip at most one optional leading space per the SSE spec instead of `str::trim()` (which removed all leading/trailing whitespace and could alter payloads).
- Fixed mid-stream network-drop errors after semantic progress surfacing as a generic failure; they now carry a clear "partial/incomplete" diagnostic while preserving the no-retry-after-progress policy, and actionable provider errors (e.g. Codex 401 session-expired) retain their identity for auth-refresh handling.
- Fixed detached provider transport worker threads on cancellation/timeout; the cancel/timeout/disconnect paths now drop the receiver and join workers with a bounded wait instead of leaving them detached until the reqwest wall-clock timeout.
- Fixed stale cross-process session lock files blocking writes for 30s after a holder process is killed; locks now record the owner PID and recover dead/stale locks via PID-liveness checks (Unix) with the existing 30s timeout as a final backstop.
- Fixed a crash-consistency gap where the first JSONL session append synced file data but not the parent directory entry; newly-created session files now fsync the parent directory after the first successful append.
- Fixed tool results being persisted before their `OutputEvent::ToolResult` reached the output sink; persistence now follows successful sink emission so the transcript cannot include tool results the UI never saw.

- Fixed OpenAI-compatible eval adapter sending `null` tool names by passing `fixture.tool_schemas` through raw instead of re-reading name/description/parameters from the top level of each tool object; the fixture schema nests them under `tool.function`, so the old reshape produced `null` names rejected by foundry/vLLM with HTTP 400.
- Fixed stale `evals/magi-code-evals/matrix.toml` Foundry entry pointing at a dead `localhost:8080` URL and wrong model name (`qwen/qwen35b`); updated to the live Foundry base URL and `Qwen/Qwen3.6-35B-A3B-FP8`.

## [0.38.0] - 2026-06-20

### Added

- Added `view_image` built-in tool: passes a local image path and prompt to a settings-configured vision model and returns the model's text response to the agent. Supports `anthropic` (Messages API), `claude-code` (direct Anthropic Messages with Claude Code OAuth/headers), `openai-codex` (Responses API with `input_image` blocks), `openai` (Responses API), and OpenAI-compatible custom providers (Chat Completions with `image_url` data URLs). Tool-internal blocking HTTP requests refresh OAuth tokens before use and never fall back to `selected_model`.

- Added `--dump-prompt --provider <target>` CLI mode that outputs provider-ready prompt fixtures as JSON (`{ system_prompt, tools }`) for the prompt-guidance eval harness. Exits before session creation, provider calls, tool execution, or TUI startup. Supports all provider targets: `anthropic`, `openai`, `openai-compatible`, `openai-codex`, `claude-code`. Reads settings only; does not authenticate.

- Added prompt-guidance eval harness (`evals/magi-code-evals/`) built on the published `eval-core` crate. Tests whether models emit the expected `magi-code` tool call when given the real runtime system prompt and provider-specific tool schemas in a single-turn call. Includes `MagiCodeAgent` implementing `eval_core::Agent`, four provider adapters (Anthropic, Claude Code, OpenAI Codex, OpenAI-compatible) with SSE parsing, 44 RON eval cases across all 11 built-in tools, model matrix runner with TOML config and comparison reports, mock EXA server, and comprehensive documentation.

### Changed

- Upgraded dependency graph for reqwest 0.13, sha2 0.11, tiktoken-rs 0.12, dirs 6.0, latest ratatui-family crates, and current patch releases; added crate-local lowercase hex encoding for SHA-256 digest formatting compatibility.

- Hardened base64/data-URL redaction across shared output redactor so `view_image` success and error paths strip `data:*;base64,...` patterns from tool results, metadata, display, session JSONL, and hook payloads.

### Fixed

- Fixed per-model thinking-level selection so `openai-codex/gpt-5.5` exposes `xhigh`, Z.ai `glm-5.2` exposes `high` and `max`, and runtime/provider/TUI paths resolve exact supported levels instead of legacy boolean reasoning support.

- Fixed `view_image` `openai-codex` routing to use the ChatGPT Codex backend with Codex SSE headers, account-id resolution, streaming request body, and SSE output parsing instead of sending OAuth tokens to the public OpenAI Responses API.

### Documentation

- Added `evals/magi-code-evals/README.md` covering running evals, adding/modifying tool cases, adding models, running the matrix, available expectations, and security.
- Added PRD-0063 (view_image tool), PRD-0064 (prompt-guidance eval harness), ADR-0042 (tool-internal vision HTTP requests), ADR-0043 (prompt-guidance eval harness architecture), and implementation plan.

## [0.37.0] - 2026-06-19

### Added

- Added Mission Control real-time message steering: submitting normal prompt text during an active provider/tool run now queues TUI-only steering, collapses pending steering into one labeled user message after the next completed tool lifecycle or text-only assistant action, persists injected steering, and continues the provider turn when needed. Classic shell and `--print` remain unchanged.

- Added `after_assistant` and `after_reasoning` hook phases that fire after complete assistant messages and reasoning summaries, respectively. Both phases support `provider_context_injection: true` with the same `context_items` JSON stdout contract as `after_tool`. Reuses the existing hook payload pipeline via synthetic `ToolCall` entries. `failure_policy: "block"` is rejected for both new phases, matching `after_tool` semantics.

### Fixed

- Fixed Mission Control live transcript duplicate assistant and reasoning cards during interleaved OpenAI-compatible reasoning/content streams (for example z.ai GLM). Live reconciliation now updates the original transcript entries instead of relying on the latest row heuristic, and hard transcript boundaries now reset stale active reasoning/assistant row indexes so new turns cannot overwrite prior incomplete reasoning cards.

## [0.36.2] - 2026-06-17

### Added

- Added opt-in `after_tool` hook context injection so successful hooks can return bounded `context_items` JSON for provider-visible follow-up context while preserving local-only stdout defaults.

## [0.36.1] - 2026-06-17

### Fixed

- Fixed Mission Control reasoning summaries fragmenting into multiple activity roots during GLM-5.2 (and other reasoning-capable Chat Completions) multi-step turns. Primary reasoning now groups into one turn-scoped activity that updates in place with an accumulated `reasoning summaries ×N` label and detail, matching the existing subagent reasoning grouping pattern. Session replay groups reasoning per user turn using history-scoped IDs without changing the JSONL schema.
- Fixed Mission Control tool transcript rows appearing before their matching activity tree node by emitting `ActivityEvent::Started` before `OutputEvent::ToolStarted`, reducing lazy-fallback pop and visual ordering churn.

## [0.36.0] - 2026-06-16

### Added

- Added experimental TUI v2 redesign (`--tui-experimental` flag) with a parallel `src/tui2/` module alongside the existing Mission Control TUI. Includes vertical tab navigation (Workspaces, Nexus) via ratatui-comfy-tabs, a workspace management system with folder/git-repo selection via ratatui-cheese widgets, persisted workspace lists in `workspaces.json`, and git worktree detection with a collapsible sidebar. The existing `--tui` remains unchanged and default.

### Changed

- Migrated the `claude-code` provider from the `claude -p` subprocess bridge to direct Anthropic Messages API HTTP calls using Claude subscription OAuth credentials, adding OAuth credential discovery/refresh, structured `tool_use`/`tool_result` round-trips, real Anthropic model aliases, and redacted auth debug output.

### Fixed

- Fixed Anthropic continuation requests for failed tool results with empty output by synthesizing provider-only fallback content, and surfaced failed `ffgrep` stderr/stdout diagnostics when raw tool content is empty.
- Fixed Mission Control TUI scrollview desync and transcript-card border corruption caused by char-based width/height calculations diverging from Ratatui's grapheme-cluster renderer. Transcript row counts now use `Paragraph::line_count(width)`, selection math advances by grapheme boundaries, and fake card borders segment by graphemes before padding. Tab and all control characters are now filtered to match Ratatui's `Span::styled_graphemes`. Activity labels truncate by display width instead of char count, and `parallel_subagents` previews parse JSON to render summary metadata instead of raw escaped newline strings.
- Fixed Codex Responses replay of chat-completions assistant tool-call messages after model switches by sanitizing `content: null` assistant items to a blank text value before sending replay input.
- Recovered interrupted provider turns after stream idle timeouts as failed-turn summaries during session replay, preventing incomplete historical tool state from blocking later continuation requests.
- Added a bounded provider response-header wait so stuck provider requests fail with a timeout instead of hanging indefinitely.

## [0.35.2] - 2026-06-14

### Fixed

- Fixed multi-segment assistant turns (e.g. Z.ai/GLM-5.2 Chat Completions) concatenating response text segments with no separator, producing garbled run-on `assistant_output` session events. A `\n\n` separator is now injected at tool-iteration boundaries across all text surfaces (`output.text`, live `AssistantDelta` events, and persisted `assistant_chunk` events).

### Added

- Added `extra_models` override field for custom providers, allowing provider-local model ids to be merged into the discovered catalog when the upstream `/models` endpoint omits them (e.g. `zai/glm-5.2`). Override entries are normalized, deduped against live `/models` results, and included in the catalog cache fingerprint so stale caches invalidate when overrides change.

### Documentation

- Documented `extra_models` custom-provider override in `README.md`, `docs/features/configuration.md`, and `docs/features/provider-authentication.md`.

## [0.35.1] - 2026-06-14

### Changed

- Removed the current TachyonFX implementation and usages from Mission Control, including the vendored subtree, runtime effects configuration, TUI effect code paths, and related profiling/demo references for issue #128.
- Pinned `cargo-deny` CI installation to version 0.19.8 and changed duplicate dependency policy to deny by default with exact documented exceptions.

### Documentation

- Added ADR-0039 documenting the explicit decision to defer `cargo-vet` adoption until real audit metadata can be maintained.

## [0.35.0] - 2026-06-14

### Changed

- Removed the `fff-search` dependency and local FFF-backed `ffgrep` adapter; `fffind` now uses a local bounded Rust path search while `ffgrep` keeps `rg` first with the existing Rust fallback.
- Switched `syntect` from native Oniguruma (`regex-onig`) to the pure-Rust `regex-fancy` backend and narrowed the RustSec `bincode` advisory ignore to the retained `syntect` packdump path.

### Documentation

- Regenerated hierarchical `AGENTS.md` guidance, including root, source, provider, tool, TUI, docs, and prompt knowledge bases.

## [0.34.0] - 2026-06-14

### Added

- Added generated `settings.json` JSON Schema support at startup, including safe `$schema` metadata insertion for valid settings files.

### Changed

- Split the subagent runtime into focused DTO, scheduler, worker, activity, configuration, and cwd-safety modules while preserving `parallel_subagents` behavior.
- Narrowed the public library surface to the runtime entrypoint plus documented config, context, and session contracts, and split oversized module-local Rust test files into focused test modules for issue #116.
- Decomposed Mission Control TUI controller responsibilities into focused controller modules while preserving display behavior.
- Split the OpenAI provider implementation into focused variant, request body, header, catalog, and test modules while preserving provider behavior.
- Added a rebuildable non-authoritative session metadata sidecar (ADR-0037) so session listing, `--continue`, picker labels, and pruning use indexed activity/title data while JSONL remains authoritative.
- Reduced provider continuation and token projection allocation hot paths by reusing shared base conversations, projecting common response items from borrowed fields, and avoiding full assistant-text retention during streaming context updates.

### Fixed

- Fixed Mission Control Git refresh coalescing so duplicate active requests are dropped and stale worker completions cannot start queued refreshes out of order.
- Unified slash-command parsing between shell and Mission Control so both entry points share command recognition, argument handling, and unknown-command behavior.
- Fixed read tool line slicing to stop after requested ranges while reporting unknown total line counts honestly, and centralized existing-path policy for read/search tools.
- Fixed model catalog discovery to query provider catalogs in parallel while preserving stable display order and mixed failure handling.

### Documentation

- Documented the generated settings schema location and non-secret runtime-file behavior.

## [0.33.1] - 2026-06-13

### Added

- Added a standalone Mission Control TUI design demo HTML artifact that maps the Matrix-green palette, layout regions, transcript cards, overlays, and source files for visual review.
- Added a `cargo-deny` supply-chain policy and CI gate for advisories, licenses, sources, yanked crates, wildcard dependencies, and duplicate-version warnings.

### Changed

- Reduced active-turn token projection overhead by estimating streamed assistant deltas incrementally and caching base conversation token counts across tool continuations.
- Reduced session-listing and tool hot-path overhead with streaming session timestamp scans, metadata-only TUI session checks, bounded scoped FFF index caches, and streaming file reads.
- Tightened dependency feature posture by disabling default `chrono` features and moving the direct `thiserror` dependency to v2 while documenting accepted native/pre-release transitive dependency risk.
- Trimmed unused `syntect` loader features while preserving embedded syntax/theme highlighting, removing the transitive `yaml-rust` advisory from the dependency graph.

### Fixed

- Fixed malformed `MC_HOME` handling so empty, relative, and file-backed values fail before runtime paths are used.
- Fixed OAuth callback query decoding so malformed percent escapes and invalid UTF-8 fail deterministically without lossy replacement text.
- Fixed tolerant session reads so corrupted JSONL diagnostics are capped while valid events still hydrate.
- Fixed auth/settings/session persistence races with keyed in-process and cross-process write guards for read-modify-write paths.
- Fixed Claude Code provider, provider transport, subagent scheduler, self-update, and update-check cleanup paths so silent subprocesses, cancellations, timeouts, and descendant processes are bounded more reliably.
- Fixed Mission Control Git refreshes to run off the UI loop, coalesce repeated requests, ignore stale results, and keep git subprocess cleanup bounded.
- Fixed Mission Control model-catalog background loading so stale superseded results cannot mutate the current picker state.
- Fixed browser tool execution so the shared browser state lock is not held while the external `dev-browser` subprocess runs.
- Fixed Mission Control transcript panes to use square borders consistently across rendered cards and tests.

### Documentation

- Added ADR-0036 and the completed source-audit repair plan documenting the supply-chain gate and accepted native/pre-release dependency policy.
- Added the completed Rust audit recommended-order execution plan with assessment notes for deferred/no-change optimization items.

## [0.33.0] - 2026-06-13

### Added

- Added a first-class Anthropic Messages API provider using `ANTHROPIC_API_KEY` or provider-keyed auth records.
- Added a Claude Code provider that runs the local `claude` CLI with subscription/OAuth credentials while keeping API-key provider credentials isolated.

### Changed

- Relaxed custom-provider base URL validation to allow API roots beyond `/v1`, including `/v4`, `/api`, and bare HTTPS hosts, while still rejecting endpoint URLs.

### Fixed

- Fixed Mission Control subagent reasoning activity rows so consecutive child reasoning summaries are grouped into one expandable Activity row instead of creating noisy duplicate rows.
- Fixed OpenAI-compatible custom-provider streamed tool calls so OpenCode-style chat completion streams execute completed tool calls even when they end with `finish_reason: "stop"` or `[DONE]` instead of `tool_calls`, while preserving reasoning-content summaries.
- Fixed reliability/stability edge cases around serialized test environment mutation, bounded provider model-catalog success bodies, tolerant session replay, tool search limits, and incomplete-turn persistence.

## [0.32.0] - 2026-06-11

### Documentation

- Condensed repo-specific agent guidance in `AGENTS_CUSTOM.MD` to remove repeated details while preserving high-value runtime, provider, TUI, workspace, and harness invariants.

### Added

- Added settings-backed `instructions.additional_markdown_paths` for ordered absolute UTF-8 `.md` instruction files appended after `AGENTS.md` and inherited by subagents.
- Added a credential-free memory profiling workflow and benchmark history docs using the existing synthetic profiling scenarios.

### Changed

- Redesigned Mission Control selected Activity detail pane with a sticky summary, scrollable rich body rendering, improved metadata formatting, and synchronized keyboard/mouse scroll bounds.
- Split large internal test modules and the diagnostic profiling harness into focused support files, reducing production module size while preserving test-only coverage.

## [0.31.2] - 2026-06-10

### Changed

- Refactored internal command execution, tool dispatch/result handling, context cache/token logic, OpenAI stream transport, output display metadata, and Mission Control viewport state into focused modules while preserving runtime behavior.
- Simplified Mission Control display labels by removing thinking-token amounts from the transcript context header and duplicate Activity/Git pane border counts while preserving right-tab counts.

### Documentation

- Slimmed the root README into a concise overview, quick-start path, and feature-doc gateway while preserving links to detailed tool, configuration, command, security, and project documentation.

## [0.31.1] - 2026-06-10

### Fixed

- Fixed Bash Mode inline response cards in Mission Control to show the full local command output while preserving compact previews for assistant-initiated bash tool calls.

## [0.31.0] - 2026-06-10

### Added

- Added completed `parallel_subagents` token totals to safe tool metadata, print output, and Mission Control transcripts without exposing raw child output.

### Changed

- Reduced Mission Control scroll/render overhead by coalescing mouse-wheel bursts, throttling scroll-only redraws, virtualizing transcript viewport rendering, and caching transcript card projections.
- Changed Mission Control activity-tree mouse-wheel scrolling to move only the viewport, preserving the selected activity and selected-detail scroll position.
- Normalized durable `settings.json` keys around `selected_model`, `skills.disabled`, and `integrations.herdr` while preserving legacy flat-key reads.
- Moved built-in tool capability descriptions into bundled `prompts/tools/*.md` sources while preserving provider schema and `{{TOOLS_LIST}}` output text.

### Fixed

- Fixed large-pane scroll clamping by storing Mission Control scroll offsets as `usize` and converting to `u16` only at Ratatui/widget boundaries.
- Reduced CPU overhead across request context projection, model catalog enrichment, session metadata reads, skill discovery/tool loading, scoped FFF searches, and subagent scheduling by reusing cached or bounded work.
- Fixed custom provider model catalog cache invalidation so models.dev namespace changes do not reuse stale enriched metadata.
- Fixed Mission Control Activity tree to show primary reasoning summary line-items alongside transcript reasoning summaries, matching subagent reasoning visibility.

## [0.30.0] - 2026-06-10

### Added

- Added a first-class `browser` tool backed by the external `dev-browser` CLI, including headless/headed/connect transports, strict command grammar, bounded output, display metadata, and documentation.
- Added live subagent context usage display for `parallel_subagents` transcript cards in Mission Control, showing child context pressure as subagent tasks run.

### Changed

- Changed Mission Control Prompt focus shortcut from `Ctrl-P` to `Alt-P`; `Esc` remains the prompt-focus alias.
- Reduced CPU churn in provider SSE parsing, provider UTF-8 chunk dispatch, Mission Control assistant pacing, and streaming transcript preview truncation.

### Fixed

- Fixed bang-prefixed bash mode so shell and Mission Control `!` commands run without provider auth, render as bash command transcript entries, and keep command/tool/hook diagnostics out of session history.
- Fixed subprocess pipe-reader cleanup tolerance so completed browser/bash/hook child processes do not report spurious blocked-reader warnings under load.

### Documentation

- Added CPU benchmark history tracking for issue #48 regression comparisons.

## [0.29.4] - 2026-06-10

### Added

- Added bang-prefixed bash mode so shell and Mission Control prompts beginning with `!` run through the local bash tool without provider authentication.

### Fixed

- Fixed Herdr follow-up turn status reporting so fresh reporter instances keep process-monotonic sequence values and Herdr accepts working/idle transitions after the first turn.
- Fixed session title generation so first user prompts reliably create one title per session, background title jobs flush in print mode without blocking interactive modes, and Mission Control session lists/footer show generated titles.

## [0.29.3] - 2026-06-10

### Added

- Added Mission Control `Ctrl-P` as the reliable global Prompt focus shortcut, while keeping `Esc` as the compatibility prompt-focus alias.

## [0.29.2] - 2026-06-10

### Added

- Added opt-in Herdr agent-state reporting for active parent turns, including `herdr.enabled` settings, environment/socket discovery, tool/thinking/done/stopped status updates, and documentation.
- Added CI Rust checks for formatting, build, tests, clippy warnings, and pull-request public API SemVer compatibility validation.

### Changed

- Deprecated `--api-key` help text with runtime warning to steer users toward provider-specific environment variables or `/login`.

### Fixed

- Fixed Mission Control double Alt prompt focus so standalone `Esc`/NUL Alt-key events count as Alt presses instead of being ignored by terminal backends that do not emit modifier-key codes.
- Fixed cancellation propagation through tool dispatch and hook execution so canceled runs can terminate hook subprocesses promptly.
- Fixed whitespace-only assistant responses so they remain visible in live output but do not persist blank assistant transcript or replay messages.
- Fixed Rust quality warnings across agent tests, tool search/bash paths, output handling, subagent handling, and profiling helpers.

## [0.29.1] - 2026-06-09

### Added

- Added provider-visible subagent identity lists to delegated subagents when `parallel_subagents` remains enabled, so child agents can select available identities without parent prompts repeating them.

### Fixed

- Fixed depth-limited nested subagents so runs at the configured `parallel_subagents` limit do not inherit available identity lists after the tool schema is hidden.

## [0.29.0] - 2026-06-09

### Changed

- Switched production `ffgrep` to FFF-first content search with fallback to existing `rg`/Rust behavior, preserving schema, cwd-relative `path:line:content`, hard visible limits, safe metadata, and documented deterministic ordering/context differences (ADR-0034).

## [0.28.5] - 2026-06-09

### Changed

- Changed dynamic `AGENTS.md` instruction context delimiters to use explicit `<Additional-Context-Files>` and `<Context File=...>` wrappers in provider-visible prompt construction.

### Added

- Added opt-in provider-visible tool output compression for recognized `bash` commands (`git status`, `git diff`, `cargo check`, and `cargo test`) while preserving raw local and session tool results.
- Added configurable nested `parallel_subagents` depth with default depth 2, settings-bounded depth 1–4, provider schema hiding at the configured limit, runtime recursion rejection, and Mission Control depth metadata.

### Fixed

- Fixed Mission Control Git tab counter refresh so subagent changes and run completion update status counts without focusing the Git tab.
- Fixed Mission Control transcript header context percentage and thinking-token values to use fixed-width fields, reducing horizontal jitter and stale glyph fragments during volatile updates.

### Documentation

- Regenerated repository agent guidance docs with root, docs, source, provider, tool, agent, and Mission Control knowledge bases.

## [0.28.4] - 2026-06-08

### Fixed

- Fixed provider POST waits before response headers so they time out on the provider read-idle window instead of waiting for the broad stream wall timeout.
- Fixed provider stream cancellation during response-header waits, idle SSE reads, retry backoff, and post-delta cancellation so canceled runs return promptly while preserving flushed assistant transcript chunks.
- Fixed streaming transcript redaction so assistant, thinking, and rich transcript output redacts credential-like values split across provider deltas before display.
- Fixed session replay of orphaned or duplicate tool results so they downgrade to bounded legacy notes instead of replaying invalid structured tool state.
- Fixed oversized session JSONL, SSE event buffers, and streamed tool-call arguments to fail with bounded sanitized errors instead of materializing unbounded provider/session data.
- Fixed Mission Control double standalone Alt prompt focus so it works while modal overlays are active instead of modal key handling swallowing the second Alt press.

## [0.28.3] - 2026-06-02

### Fixed

- Fixed custom OpenAI-compatible Responses providers to request provider-authored reasoning summaries and stream completed reasoning summary events while preserving encrypted reasoning continuation data.

## [0.28.2] - 2026-06-01

### Added

- Added PRD-0059 tokenizer-backed live Mission Control context usage projection: OpenAI Codex-supported models use `tiktoken-rs`, unsupported providers/models keep fallback estimates, streaming assistant output updates context pressure live, and exact provider usage remains authoritative.

### Fixed

- Fixed incomplete provider usage payloads so missing input/prompt token fields do not overwrite known nonzero Mission Control context usage or imply unknown reasoning tokens are zero.

## [0.28.1] - 2026-06-01

### Fixed

- Fixed session replay recovery for semantic-progress provider timeouts so completed tool results are summarized safely instead of replaying orphaned structured tool state.

## [0.28.0] - 2026-06-01

### Added

- Added optional `model` and `reasoning` frontmatter for subagent identity profiles so selected subagents can use provider-qualified Codex or custom-provider models with per-profile thinking levels.

### Changed

- Updated Mission Control TUI focus labels so Activity Tree uses `Alt-1`, Selected Activity Detail uses `Alt-2`, transcript focus labeling is removed, and footer/session labels use the refreshed icon style.

### Fixed

- Fixed Mission Control Git tab detail view so untracked files show redacted file contents instead of a placeholder message.
- Fixed Mission Control slash-command autocomplete so `/prune-sessions` appears and command suggestions stay aligned with the command registry.

## [0.27.0] - 2026-06-01

### Added

- Added Mission Control active transcript-card border animation for visible running assistant/tool cards while preserving reduced/off effect modes and selection/modal/small-target skips.

### Changed

- Reduced issue #47 CPU churn across Mission Control and related hot paths by using adaptive idle polling, gating invisible cursor/effect redraws, coalescing activity preview deltas, narrowing activity-cache invalidation, reusing effect layouts, throttling process cleanup probes, and cutting startup/SSE parser work.
- Polished Mission Control TUI labels by converging inline separators to `•`, adding emoji transcript card role labels, and compacting the context status label.

### Fixed

- Fixed Markdown table rendering so table headers, separator rows, and body rows render as separate Markdown display lines instead of collapsing into one paragraph line.
- Fixed `magi-code --update` and related install docs to include the `magi-code` Cargo package argument, avoiding Cargo ambiguity from nested tracked packages; affected versions whose updater exits with that ambiguity need one manual reinstall with `cargo install --git ssh://git@github.com/magimetal/magi-code.git --tag vX.Y.Z --locked --force magi-code`.
- Fixed Mission Control assistant Markdown/code-block copy text so app-owned transcript selection excludes visual code gutter rails while rendering still shows them.
- Fixed Mission Control Git tab refresh timing so successful `write`/`edit` results and completed `bash`/`shell` results proactively refresh Git status, including selected diff refresh when the Git tab is active.
- Fixed Mission Control subagent activity tracking so provider-authored child reasoning summary lines appear as selectable rows under the subagent task in the Activity Tree.
- Fixed Mission Control transcript wrapping for emoji variation-selector sequences so warning icons stay intact while card rows respect display width.

## [0.26.0] - 2026-06-01

### Added

- Added `/help` as a Mission Control slash command that opens the same help overlay as `F1`, with command registry, autocomplete, TUI submit handling, and classic shell TUI-only diagnostics.
- Added PRD-0058 / ADR-0032 Mission Control transcript card timeline with display-only prompt, reasoning, tool, `parallel_subagents`, assistant, session, diagnostic, cancellation, and error cards; compact narrow-pane fallback; copy-safe transcript text; and finite card-targeted effects.

### Changed

- Removed the Mission Control header row, converted the transcript pane to a borderless title strip showing `Transcript [Alt-1] - 📝Session: <session>`, moved running/cancel status into the prompt lower-left border, and simplified footer text to cwd/branch plus version or update notice.
- Simplified visible tool output blocks by removing wrapper banners, showing `read` path values, omitting successful `skill` body output, using safe aggregate `parallel_subagents` summaries, and aligning Mission Control tool/activity headers with the `🔧Tool: <name>` card style.

### Fixed

- Fixed `/compact` budget enforcement to use cached context-window metadata for the effective compaction provider/model while preserving explicit context reserve settings.
- Fixed Mission Control transcript card borders, `[view-activity]` placement, truncation noise, and border-color alignment so tool output cards render cleanly across normal and narrow layouts.

### Documentation

- Documented the Mission Control chrome changes, `/help` slash command, transcript-card timeline, and wrapper-free tool display behavior in README and feature docs, with PRD/ADR index entries for completed PRD-0058 and ADR-0032.

## [0.25.0] - 2026-05-31

### Added

- Added Issue #63 / PRD-0057 Mission Control right-column Activity/Git tabs with display-only changed-file counts, Git file list, selected diff view, tab/click switching, and bounded redacted Git collection outside render code.

## [0.24.0] - 2026-05-31

### Changed

- Smoothed Mission Control visual intake so streamed assistant text reveals in bounded character-safe steps and queued activity rows appear one at a time with row flash feedback.

### Fixed

- Fixed issue #51 skill prompt injection so `{{SKILLS_LIST}}` includes each skill's frontmatter description when present.

### Added

- Added issue #48 / PRD-0056 credential-free CPU hotspot profiling workflow with ignored Rust harness scenarios, synthetic SSE/rendering/startup fixtures, a stdlib `scripts/profile_cpu.py` driver, baseline/hotspot documentation, and before/after comparison guidance.
- Added Issue #59 / PRD-0056 `edit.allow_multiple_matches` opt-in so repeated exact replacements can update every non-overlapping occurrence while omitted or `false` keeps the ambiguity error.
- Added issue #57 Codex reasoning summaries by default for reasoning-capable Codex models, with live CLI/Mission Control display, session replay, encrypted-content non-rendering, and optional reasoning-token usage surfacing.
- Added `tools.bash.shell_expansion` settings support, defaulting to `true`, so bash/shell commands can use normal shell expansion while strict preflight can still be restored by setting it to `false`.

## [0.23.0] - 2026-05-31

### Added

- Added PRD-0055 issue #41 prompt-template runtime fact variables: `{{has_ripgrep}}`, `{{operating_system}}`, and `{{terminal_environment}}`, with strict exact syntax and bounded local terminal/OS/ripgrep detection.
- Added PRD-0054 issue #40 hash context injection tags: top-level `#tree` and `#git-status` prompts now append bounded guarded bash context after submission, with Mission Control `#` autocomplete.

### Changed

- Changed Mission Control visible hotkey labels to bracketed muted-green text and split the Activity Tree header into `Activity Tree [Alt-2]` plus a right-aligned activity count.

### Fixed

- Fixed Mission Control subagent parent activity details to show the full prompt and context sent to child subagents, while keeping credential-looking content redacted in selected activity detail.
- Fixed issue #46 skill discovery so direct skill roots also find one-level grouped `<folder>/<skill-name>/SKILL.md` layouts across user, configured, legacy, and repository roots.

## [0.22.0] - 2026-05-30

### Added

- Added a two-column Mission Control `/sessions` switcher with selected-session preview, modal-local list/preview focus, keyboard and mouse preview scrolling, and updated user documentation.
- Added `magi-code --version` so release verification and installed binaries can report the embedded Cargo package version.

### Fixed

- Fixed `parallel_subagents` runtime validation so tasks may omit `identity` while explicit invalid identities still fail before child execution.

## [0.21.0] - 2026-05-29

### Added

- Added `skills.additional_paths` settings support so absolute external skill roots participate in discovery without moving files into `~/.mc/skills`.

### Fixed

- Fixed custom OpenAI-compatible `/responses` continuation with `store: false` by requesting encrypted reasoning replay data and omitting non-persisted response-item metadata from replayed reasoning/function-call input.

## [0.20.0] - 2026-05-29

### Added

- Added focused CLI smoke coverage for `magi-code --help` covering stable CLI mode and session flags.

### Changed

- Restructured internal source modules into subsystem directories for agent orchestration, cancellation, shell/runtime helpers, session titles, hooks, provider imports, and Mission Control TUI input/render/events/screens/sessions/state while preserving the public `magi_code` API, one-binary `magi-code` surface, CLI flags, tool flow, session behavior, and TUI runtime contracts.
- Consolidated repository guidance into the root AGENTS.md and AGENTS_CUSTOM.MD files, and removed stale nested guidance files under `docs/`, `src/`, and subsystem directories after preserving active safety constraints.

### Documentation

- Updated PRD and ADR source-path references for the new module layout and root-guidance model.
- Added the source-structure migration plan artifact.

## [0.19.5] - 2026-05-29

### Added

- Added `/prune-sessions [days]` opt-in local session cleanup for issue #22 with 30-day default retention, positive-integer validation, active-session protection, and bounded top-level JSONL deletion.
- Added multi-file `read` tool support with bounded required `paths` input, grouped per-file output/errors, display summaries, and README/tool-safety documentation for issue #26.

### Documentation

- Documented `/prune-sessions` syntax, destructive local deletion, session-root scope, invalid-argument no-op behavior, and Mission Control/classic shell support.

### Fixed

- Fixed `read` provider schema generation for `openai-codex` by exposing a required `paths` array only, avoiding unsupported top-level combinator keywords while retaining runtime validation for older single-path calls.
- Fixed `openai-codex` requests to force-refresh ChatGPT OAuth credentials and retry once when the ChatGPT backend returns the exact session-expired 401 before stream progress.

## [0.19.4] - 2026-05-29

### Added

- Added provider-local `custom_providers.<id>.use_responses_endpoint` so custom OpenAI-compatible providers can opt into `{base_url}/responses`; omitted or `false` providers continue using `{base_url}/chat/completions`.

### Documentation

- Documented endpoint-mode placement, the `/v1` API-root rule, unchanged `{base_url}/models` discovery, no auto-detection, `openai-codex` separation, PRD-0051/ADR-0031 status, example settings, and README quick-start/configuration documentation refreshes since `v0.19.3`.

## [0.19.3] - 2026-05-27

### Fixed

- Fixed custom OpenAI-compatible chat completions to send `reasoning_effort` for supported reasoning models instead of the Responses-style `reasoning` object.

## [0.19.2] - 2026-05-27

### Changed

- Changed custom providers without `models_dev_provider` to use their provider id as the exact `models.dev` namespace for catalog enrichment, while explicit `models_dev_provider` still overrides provider-id fallback.

### Fixed

- Fixed custom-provider catalog cache fingerprints to include the effective `models.dev` namespace so legacy or old fallback caches do not mask metadata behavior changes.

### Documentation

- Documented provider-id fallback, exact-match requirements, no label/host/model-prefix/base-URL inference, and the `custom-openai` migration case for custom provider metadata enrichment.

## [0.19.1] - 2026-05-27

### Fixed

- Fixed issue #28 custom-provider `models.dev` enrichment coverage and cache invalidation so explicit namespace mappings preserve local provider identity, absent mappings stay unenriched, and fresh caches are not reused after `models_dev_provider` changes.
- Fixed issue #27 session resume recovery so provider body failures preserve a bounded redacted actionable summary without replaying orphaned structured tool state.

## [0.19.0] - 2026-05-27

### Added

- Added manual `/compact [custom instructions]` slash command support in the classic shell and Mission Control so users can request conversation compaction on demand.
- Added append-only compaction checkpoint session events with replay hard-cutoff semantics and latest-checkpoint resume behavior.
- Added non-secret `compaction.provider` and `compaction.model` settings with complete-or-absent validation for configurable compaction model routing.
- Added bundled, user-overridable `prompts/compact.md` summary instructions for compaction prompt assembly.

### Documentation

- Documented PRD-0050, ADR-0030, `/compact` command behavior, compaction configuration, session replay semantics, bundled prompt overrides, and related feature surfaces.

## [0.18.1] - 2026-05-27

### Changed

- Converted bundled system, tools, skills, and subagent prompt fragments to concise XML-style sections used by runtime prompt assembly.
- Shortened built-in tool capability descriptions and `parallel_subagents` schema copy for leaner provider-facing tool metadata.

## [0.18.0] - 2026-05-27

### Added

- Added configurable Mission Control TachyonFX effects with non-secret `tui.effects` modes (`off`, `reduced`, `standard`, `full`), display-only effect management, transcript running status, focus border flash, prompt submit pulse, visible activity completion flash, rate-limited activity row movement feedback, and final assistant reveal.
- Added optional non-secret custom-provider `models_dev_provider` metadata so OpenAI-compatible providers can opt into exact `models.dev` namespace enrichment for matching model ids.

### Fixed

- Fixed OpenAI-compatible streamed tool-call handling so pending tool calls preserve provider index/first-seen order and index-keyed chunks merge into canonical call ids.
- Fixed mixed assistant text/tool-call turns so assistant completion and subagent assistant activity finish only after related tool lifecycle events complete, while live deltas still stream.
- Fixed model-catalog metadata handling so output-token limits remain separate from context-window budgets and custom providers send explicit reasoning effort only when cached metadata marks the model as supported.

### Documentation

- Documented custom-provider `models_dev_provider` configuration, conservative unknown-provider metadata behavior, custom reasoning support, and catalog cache context/output-token boundaries.
- Documented Mission Control TUI effects configuration, accessibility modes, visible-target behavior, PRD-0048/PRD-0049 completion, ADR-0029, and the related TachyonFX implementation plans.

## [0.17.1] - 2026-05-27

### Added

- Added Issue #19 hook context metadata with a versioned `magi-code.tool_hook` stdin envelope, invocation/session/provider/model/agent/turn/message IDs, and bounded `affected_paths` for known built-in tool path inputs.
- Added safe full-payload hook overflow handling with ephemeral local `payload_ref` spill files or explicit `omitted_too_large` metadata so large trusted hook payloads keep valid context without exposing hook artifacts to providers.

### Fixed

- Fixed Mission Control transcript title so running prompts no longer expose prompt preview text in the pane border; the cancel hint stays in the local status line.
- Fixed Mission Control prompt and modal text entry so Shift-modified printable keys insert their shifted characters while Shift+Alt and Shift+Control shortcuts remain ignored.

### Documentation

- Documented hook payload schema versioning, metadata availability, affected-path semantics, payload-ref lifecycle/privacy boundaries, PRD-0047 completion, ADR-0028, and the Issue #19 implementation plan.

## [0.17.0] - 2026-05-26

### Added

- Added Mission Control pane-level focus shortcuts with `Alt-1` transcript focus, `Alt-2` activity-tree focus, `Alt-3` selected-detail focus, and terminal-dependent double-Alt prompt focus.

### Changed

- Changed Mission Control to use a borderless one-line header with version and update notice text, pane title shortcut labels, focused-pane arrow-key routing, and Tab reserved for autocomplete acceptance instead of pane focus toggling.

### Fixed

- Fixed pending `write` tool display so CLI transcripts and Mission Control activity surfaces show `writing` while file content is being written, before reconciling to success or failure.

### Documentation

- Documented PRD-0046 TUI header/focus behavior, updated Mission Control controls guidance, and refreshed release/update notice wording.

## [0.16.2] - 2026-05-26

### Added

- Added opt-in Mission Control hook lifecycle visibility with `hooks.show_in_tui`, showing sanitized before/after hook running, success, and failure rows without changing hook execution or provider-visible tool results.
- Added local-only `hook_lifecycle` session records so hook start/success/failure history can be replayed in Mission Control without rerunning hooks or exposing hook internals to providers.
- Added inherited hook execution for child `parallel_subagents` runs, preserving parent hook coverage while writing child hook records only to child session JSONL.

### Documentation

- Documented hook TUI visibility, session-persisted hook activity, subagent hook inheritance, Python hook command usage, local-only replay boundaries, and related PRD/ADR governance updates.

## [0.16.1] - 2026-05-26

### Fixed

- Fixed session replay recovery so failed or oversized historical turns are skipped without leaking raw content, while retaining safe committed history and the latest pending user input.
- Fixed historical replay size pressure by compacting oversized retained tool-result output before provider request construction.
- Fixed `parallel_subagents` scheduler stalls by bounding child progress waits, propagating cooperative cancellation into timed-out subagent runs, and allowing extended child provider semantic-progress timeouts while preserving structured failed results.

### Documentation

- Added implementation plans for session replay poisoned-turn recovery, bounded subagent scheduler waits, and post-tool-result timeout recovery, plus a Ratatui tachyonfx TUI effects skill reference.

## [0.16.0] - 2026-05-26

### Added

- Added EXA-backed `web_search` and `code_search` built-in tools with direct EXA REST `/search` transport, env-only `EXA_API_KEY` credential handling, bounded outputs, display metadata, and fake-server coverage.

### Documentation

- Documented EXA search tool setup, usage, bounds, direct REST/no MCP behavior, secret handling, PRD-0042 completion, ADR-0024, and the implementation plan.

## [0.15.4] - 2026-05-26

### Changed

- Rebalanced the Mission Control activity tree and selected activity detail layout so selected details get more vertical space while preserving pane adjacency.

### Documentation

- Refreshed generated AGENTS knowledge-base guidance for the current Rust 2024 crate structure and added the generated `src/agent` child guide.

## [0.15.3] - 2026-05-25

### Fixed

- Hardened provider, session, title-generation, hook, bash, and ffgrep reliability by bounding stalled provider streams, serializing session JSONL appends, propagating cancellation into background title generation, and reporting incomplete tool/hook cleanup as failures instead of leaking helper threads or masking cleanup warnings.

## [0.15.2] - 2026-05-25

### Changed

- Completed accepted maintainability remediation by consolidating shared shell runtime and cwd preflight logic, reducing repeated subagent failure handling, splitting Mission Control modal/input/worker helpers, and tightening provider request invariants without intended runtime behavior changes.

### Documentation

- Added the accepted maintainability remediation implementation plan as a repo plan artifact.

## [0.15.1] - 2026-05-25

### Fixed

- Fixed provider continuation hangs after final tool or subagent results by bounding semantic stream progress, preserving final tool-result continuation payloads, and propagating cancellation into provider chunks and child subagent runs.

## [0.15.0] - 2026-05-25

### Added

- Added visible `skill` reference-file metadata in pending and completed CLI transcript output plus Mission Control transcript/activity detail surfaces.

### Changed

- Upgraded the crate to Rust 2024 edition and set Rust 1.88.0 as the explicit Cargo MSRV for release installs.
- Refactored agent session orchestration into focused provider stream, session persistence, tool lifecycle, and test modules while preserving runtime behavior.

### Fixed

- Fixed local hook `fail` diagnostics so before-tool failures emit bounded local diagnostics, skip target tool dispatch, and avoid leaking hook output into provider requests.
- Fixed session replay diagnostics so unreadable JSONL lines surface as bounded local warnings while valid session events continue without exposing malformed line content.

### Documentation

- Documented tool-call hook configuration, payload handling, lifecycle, command safety, failure policies, and troubleshooting guidance.
- Documented the Rust 2024 edition upgrade plan and release-facing Rust 1.88.0 requirement.

## [0.14.0] - 2026-05-24

### Added

- Added optimization measurement harnesses for large structured replay, provider body construction, and Mission Control activity projection so performance repairs preserve unlimited tool-call and history semantics.
- Added full structured conversation history replay for sessions, rebuilding prior provider-visible user, assistant, tool-call, and tool-result records in chronological order before the current prompt instead of flattening continuity into a recent text block (PRD-0041; ADR-0023).
- Added durable provider response-item persistence and ordered replay serialization for OpenAI Codex Responses and OpenAI-compatible chat completions, including explicit legacy replay notes when older session events cannot be reconstructed exactly.
- Added PRD-0040 thinking-level control with non-secret `thinking_level` settings for `default`, `low`, `medium`, and `high`, provider-safe OpenAI Codex `reasoning.effort` serialization for supported models, and omission of unsupported/default reasoning fields.
- Added Mission Control Thinking display in the prompt border with the `[Alt-T]` hint and `Alt-T` cycling for supported model levels.

### Changed

- Optimized completed `src/` repair hot paths by routing unclosed Markdown fences directly to fallback rendering, reusing context-cache material, replacing provider duplicate scans with seen sets, caching Mission Control activity projections, consolidating config/model-catalog loading, and reusing reqwest/tool-schema state without changing provider/tool/session contracts.
- Completed the phased `src/` maintainability cleanup by hardening subagent profile file loading, centralizing session/tool contract metadata, unifying auth/model helper seams, and extracting Mission Control event/modal delivery helpers while preserving runtime behavior.
- Refactored Mission Control picker viewport handling, TUI helper/state modules, config responsibilities, and agent turn-loop state into focused internal modules while preserving CLI/TUI/provider behavior.
- Replaced active request-path `keep_recent_tokens` session-history truncation with full-request context-window preflight failure, so over-window sessions fail locally with a clear no-history-omitted diagnostic instead of silently dropping older turns.
- Updated context-cache material to use deterministic ordered conversation input so unchanged replay prefixes stay stable as new turns append.
- Deduplicated Mission Control footer/prompt-border status by keeping provider/model/thinking context in the prompt border instead of repeating it in the footer.


### Fixed

- Hardened OpenAI Codex and OpenAI-compatible provider streaming reliability by parsing CRLF-framed SSE events promptly, preserving parser errors, and bounding non-success response body diagnostics.
- Hardened OAuth and auth readiness handling with bounded callback reads, distinct auth-store error reporting, expired Codex credential re-login detection, and stricter custom-provider settings validation.
- Improved session persistence resilience by flushing and syncing JSONL appends, tolerating damaged replay tails for resume/context paths, and surfacing one bounded persistence warning per run instead of silently dropping append failures.
- Stabilized Mission Control completion reconciliation, worker joining, bounded activity previews, and large streaming transcript rendering without changing provider, session, or tool semantics.
- Fixed tool/process and skill discovery edge cases by avoiding false truncation at exact output limits, reporting cleanup warnings, and bounding discovered SKILL.md reads.

### Documentation

- Documented the optimization repair implementation plan and deferred Task 9 session metadata scan work until its persistence/session contract is reviewed, so no session metadata sidecar or session listing behavior changed.
- Documented the remaining reliability audit repair plan and v0.14.0 release execution plan as scoped repository plan artifacts.
- Documented the phased `src/` maintainability refactor scope, guardrails, verification gates, and final hygiene audit plan.
- Documented full-history session replay, no silent truncation or summarization, over-window remediation, completed PRD-0041, ADR-0023 alignment, and focused replay/provider/cache/legacy tests.

## [0.13.0] - 2026-05-23

### Added

- Added Mission Control fuzzy `$skillname` skill-tag autocomplete anywhere in prompts, using enabled discovered skills and the shared autocomplete popup/navigation flow while keeping accepted tags as literal prompt text.

### Changed

- Refreshed Mission Control autocomplete candidate rebuilding after `/skills` enable/disable changes so skill-tag suggestions reflect current enabled-skill state.

### Documentation

- Documented `$skillname` autocomplete behavior, controls, enabled-skill filtering, plain-text tag semantics, and completed PRD-0039.

## [0.12.0] - 2026-05-22

### Added

- Added Mission Control fuzzy `@filename` file-tag autocomplete anywhere in the prompt, inserting cwd-scoped slash-normalized relative tags for regular files.

### Changed

- Added the `file_autocomplete_respects_gitignore` setting, defaulting file-tag suggestions to respect repository `.gitignore` patterns while allowing an explicit opt-out (PRD-0038).

### Documentation

- Documented file-tag autocomplete behavior, the gitignore-respecting setting, config example, and completed PRD-0038.

## [0.11.0] - 2026-05-22

### Added

- Added Mission Control `Ctrl-Shift-Right` and `Ctrl-Shift-Left` layout shortcuts to switch between activity-focused and transcript-focused columns, while retaining `Alt-Right` and `Alt-Left` as secondary aliases where terminals deliver them.
- Added Mission Control Selected Activity Detail diffs for successful `edit` tool calls so applied changes can be reviewed without affecting provider results, JSONL sessions, or classic plain tool output.

### Changed

- Show successful `write` tool activity details in Mission Control with the destination file and redacted written data, while continuing to omit attempted payloads for failed writes.

### Documentation

- Completed PRD-0037 documentation and index updates for Mission Control layout shortcuts, with the manual real-TTY shortcut smoke caveat retained.

## [0.10.3] - 2026-05-22

### Changed

- Moved prompt cancellation into a crate-private helper shared by agent and provider-runner code, deduplicated provider support validation, and reused cached context-window lookup without changing provider behavior.
- Completed the initial maintainability cleanup slices from `docs/archive/plans/src-maintainability-cleanup-initial-slices.md`, adding characterization coverage for TUI picker clamping, TUI submit decisions, and output redaction while deduplicating picker clamp logic without runtime behavior changes.
- Extracted Mission Control slash-command submit routing into a private command classifier, preserving existing command behavior while reducing repeated busy-state checks.

### Documentation

- Added scoped maintainability cleanup planning artifacts covering low-risk TUI and output cleanup slices plus the initial implementation pass.

## [0.10.2] - 2026-05-22

### Fixed

- Fixed stable update discovery for private GitHub release visibility by falling back from GitHub Releases API 404 responses to a bounded non-interactive authenticated SSH git tag lookup for `magi-code --update` and Mission Control update notifications.

## [0.10.1] - 2026-05-22

### Fixed

- Fixed subagent identity profile loading so optional nested frontmatter fields such as `tools`, `skills`, `model`, and `color` are ignored instead of causing malformed-frontmatter diagnostics, while preserving `name` and `description` metadata.

## [0.10.0] - 2026-05-21

### Added

- Added Mission Control header version display and a best-effort startup stable-release update notice that ignores prereleases/non-SemVer tags, avoids provider credentials, and surfaces an immutable tag-based update command (PRD-0034).
- Added `magi-code --update` to reinstall the latest stable release through the authenticated SSH Git Cargo source without starting provider, session, or TUI flows (PRD-0035).

### Documentation

- Documented authenticated SSH release installs, the explicit self-update path, stable-release update-check behavior, troubleshooting, and security boundaries for provider credentials versus Git/Cargo authentication.

## [0.9.0] - 2026-05-21

### Added

- Added AI-generated friendly session titles for new persisted sessions, gated by explicit `session_titles.enabled`, provider, and model settings, with no fallback to the active assistant provider/model. Titles are generated best-effort in the background after the first durable user message, sanitized to a 50-character append-only session metadata event, and displayed in Mission Control with short-session-ID fallback (PRD-0033; ADR-0022).

### Documentation

- Documented session-title configuration, provider/model boundary, best-effort network/cost behavior, immutable session identity, and completed the related PRD/ADR governance artifacts.

## [0.8.0] - 2026-05-21

### Added

- Added configurable before/after tool-call bash hooks with typed settings, redacted-by-default JSON payloads, explicit full-payload opt-in, bounded local process execution, sanitized local-only diagnostics, per-tool filters, and ignore/warn/block/fail failure policies while preserving provider-visible tool results by default (PRD-0032; ADR-0021).

### Documentation

- Documented hook configuration, payload redaction and full-payload risks, failure-policy semantics, safety limits, and example settings.

## [0.7.0] - 2026-05-21

### Added

- Added Mission Control Alt-C cancellation for the active running prompt, including running prompt border context, canceling/canceled feedback, safe provider cancellation propagation at runtime boundaries, README guidance, and PRD-0031.

### Changed

- Cached Mission Control transcript display projections and visual row counts, and coalesced CLI assistant-delta flushes to reduce redraw and streaming overhead without changing output order.
- Updated the Mission Control prompt pane border help to show `[Enter] Submit - [Shift-Enter] Newline` with muted non-bold styling aligned to the agent selector hint.
- Hardened provider and model-catalog network behavior with explicit timeouts, observable catalog diagnostics, and stale/base catalog fallback preservation when optional enrichment fails.
- Rejected credential-bearing custom provider base URLs, sanitized provider error endpoint reporting, and preserved custom provider request routing without leaking userinfo or query secrets.
- Documented the intentional public crate compatibility surface, Cargo dependency/feature posture, and normalized provider user-agent headers to the crate package version.

### Documentation

- Added the `src` audit items 2-7 implementation plan while preserving the intentionally unchanged continuation-loop semantics from item 1.

### Fixed

- Fixed Mission Control TUI activity-tree auto-scroll so newly appended overflowing items stay visible at the tail while preserving manual off-tail navigation until the user returns to the bottom.

## [0.6.8] - 2026-05-21

### Added

- Added pending/running transcript and Mission Control activity visibility for mutating `write` and `edit` tool calls, with safe start metadata and final success/failure reconciliation while preserving provider-facing tool results and JSONL session semantics.

### Documentation

- Added and completed PRD-0030 for pending `write`/`edit` tool visibility, preserving the manual real-TTY Mission Control smoke caveat.

## [0.6.7] - 2026-05-21

### Added

- Added live Mission Control TUI transcript updates for active parallel_subagents runs, including queued/running subagent rows and up to three recent sanitized activity summaries per subagent before the final aggregate result replaces the live view.

## [0.6.6] - 2026-05-21

### Fixed

- Fixed Mission Control TUI startup on Windows by skipping Crossterm keyboard progressive enhancement when the platform does not support it.
- Preserved full sanitized output in the Mission Control TUI selected activity detail pane instead of truncating long activity previews.

## [0.6.5] - 2026-05-20

### Fixed

- Fixed Mission Control TUI activity tree follow-tail behavior so newly appended visible activity items stay selected and scrolled into view while preserving manual off-tail selection.

## [0.6.3] - 2026-05-20

### Added

- Added Mission Control persistence for the selected primary-agent profile in `settings.json`, including startup restore, `Shift-Tab` updates for profile ids and `None`, safe fallback diagnostics for unavailable saved ids, README/example settings guidance, PRD-0028, and ADR-0019.

### Changed

- Normalized per-tool `tools.<tool>.absolute_paths` settings for `read`, `edit`, `write`, `ffgrep`, `bash`, and `parallel_subagents`, defaulting each tool to allow absolute paths while preserving explicit `false` opt-outs, README/example settings guidance, PRD-0029, and ADR-0020.

### Fixed

- Hardened provider streaming against transient upstream failures by retrying retryable HTTP/transport/read/idle and pre-output stream terminal failures with bounded attempts while preserving no-retry safety after session-visible output.
- Fixed Mission Control terminal setup to request enhanced keyboard escape-code disambiguation and restore those flags during startup failure or shutdown.

## [0.6.2] - 2026-05-20

### Fixed

- Fixed Mission Control TUI prompt input so Shift+Enter reliably inserts a newline instead of submitting, multiline paste inserts text without submitting by using bracketed paste, and the focused prompt uses a block cursor for clearer editing visibility.

## [0.6.1] - 2026-05-20

### Fixed

- Fixed OpenAI-compatible custom provider continuation messages so tool calls and tool results are serialized as Chat Completions messages, restoring compatibility with Foundry-hosted Qwen models.

## [0.6.0] - 2026-05-20

### Changed

- Removed the built-in `openai` provider and its `OPENAI_API_KEY`/legacy API-key fallback path; OpenAI API-compatible usage now goes through configured custom providers, while `openai-codex` remains OAuth-only (ADR-0018).
- Switched custom OpenAI-compatible provider requests from the Responses API shape to `/v1/chat/completions`, including Chat Completions tool schemas and continuation messages (ADR-0018).
- Allowed `openai` as a custom provider id while keeping `openai-codex` reserved.

### Fixed

- Added Chat Completions SSE parsing for text deltas, streamed tool-call argument fragments, terminal tool-call continuations, and `[DONE]` completion events.
- Updated custom provider model discovery to use the OpenAI-compatible custom provider transport and tightened endpoint URL validation to reject `/completions`.

### Documentation

- Updated README provider/auth guidance, examples, badges, and troubleshooting for the Codex-plus-custom-provider model.

## [0.5.2] - 2026-05-20

### Fixed

- Fixed Mission Control TUI activity detail and transcript tool-output reconciliation so final tool results, errors, and subagent summaries render consistently without dropped preview events losing the readable output.

## [0.5.1] - 2026-05-20

### Fixed

- Fixed custom OpenAI-compatible provider model discovery and selection so provider-native slash-delimited model IDs, including Foundry catalog IDs such as `minimaxai/minimax-m2.7`, are preserved instead of rejected or filtered out.

## [0.5.0] - 2026-05-20

### Added

- Added discoverable primary-agent profiles under `$MC_HOME/primary-agents/*.md` / `~/.mc/primary-agents/*.md` for Mission Control main-assistant persona selection, including `Shift-Tab` cycling, prompt-pane `Agent` status, sanitized startup diagnostics, README guidance, PRD-0027, and ADR-0017.

### Changed

- Scoped selected primary-agent prompt bodies to provider-facing main assistant prompts while preserving subagent prompt isolation and existing subagent identity behavior.
- Polished Mission Control TUI prompt, transcript, activity, rendering, and input surfaces for the primary-agent workflow.

## [0.4.0] - 2026-05-20

### Added

- Added discoverable subagent identity profiles under `$MC_HOME/subagents/*.md` / `~/.mc/subagents/*.md`, including optional `parallel_subagents` `identity` selection, parent-visible identity metadata, child-only prompt composition, sanitized diagnostics, activity/transcript/result identity visibility, README guidance, PRD-0026, ADR-0016, and implementation plan documentation.
- Added the bundled `prompts/subagents.md` runtime prompt fragment and `{{LIST_SUBAGENTS}}` template variable for exposing available identity metadata without leaking profile prompt bodies.

### Changed

- Expanded built-in tool capability descriptions for clearer `parallel_subagents` identity behavior while preserving generic no-identity delegation and existing `agent` label compatibility.

## [0.3.0] - 2026-05-20

### Added

- Added Mission Control TUI `/skills` management for enabling and disabling discovered skills, with persisted `disabled_skills` settings, filtered prompt/tool/subagent skill availability, classic-shell diagnostics, README guidance, and PRD documentation.
- Added Mission Control TUI `/sessions` switching for listing persisted sessions newest-first, marking the active session, keyboard/mouse modal navigation, safe stale-selection handling, classic-shell diagnostics, README guidance, and PRD documentation.

### Fixed

- Fixed Mission Control TUI session switching display hydration so selecting a saved session refreshes the visible transcript/activity state for the selected session instead of leaving the previous conversation on screen.

## [0.2.1] - 2026-05-19

### Changed

- Updated prompt guidance so discovered skills explicitly encourage proactive `skill` tool loading when relevant, while removing duplicated shell/skill guidance from the built-in tools prompt.

### Fixed

- Fixed Mission Control TUI transcript context usage so a tool-result lifecycle update cannot temporarily reset a prior nonzero token count to zero before continuation usage arrives.

## [0.2.0] - 2026-05-19

### Added

- Added the built-in `skill` tool so agent runs can load repository or user skills through the normal provider tool-call path.
- Added safe skill reference loading with path/root validation, bounded reads, and explicit diagnostics for missing or invalid skill names.
- Integrated Skill Tool prompt templates, provider tool schemas, display output, README guidance, and PRD documentation.

### Changed

- Updated Mission Control TUI activity-tree labels to show `skill <name>` for Skill Tool calls.
- Hardened Skill Tool tests and safety coverage around argument parsing, reference resolution, and provider-facing behavior.

## [0.1.0] - 2026-05-19

### Added

- Added configurable custom OpenAI-compatible providers with durable metadata, provider-aware model catalog selection, runtime provider refresh, and README/docs governance coverage (PRD-0021; ADR-0014).
- Added multi-step Mission Control TUI custom provider setup with optional no-auth providers, duplicate replacement confirmation, logout/removal support, and focused state/render/input coverage (PRD-0022; ADR-0015).
- Added configurable absolute-path support for the `read` tool via `tools.read.absolute_paths`, defaulting to enabled while keeping mutation tools and `ffgrep` cwd-scoped.
- Added platform-aware `bash`/`shell` execution that keeps Unix on `/bin/bash -lc` and uses PowerShell on native Windows, with provider guidance, docs, guarded tests, and an implementation plan.
- Added Mission Control TUI `/system-prompt` read-only modal for inspecting the current fully computed system prompt, including command discovery, scrolling controls, docs, and focused tests (PRD-0019).
- Added runtime markdown prompt templates with bundled `prompts/system.md`, `prompts/tools.md`, and `prompts/skills.md`, plus per-fragment user overrides from `~/.mc/prompts/` or `$MC_HOME/prompts/` with deterministic template-variable rendering (PRD-0018; ADR-0013).
- Added `/logout` for local OpenAI Codex auth removal in classic shell and Mission Control TUI, including provider selection, confirmation/cancel handling, provider-keyed credential deletion, stale readiness cleanup, secret-free statuses, and user-facing docs (PRD-0017).
- Added `/login` for OpenAI Codex ChatGPT OAuth in classic shell and Mission Control TUI, including loopback/manual fallback flow, provider-keyed credential persistence, refresh-before-use lifecycle, and user-facing docs (PRD-0016; ADR-0012).
- Added OpenAI Codex dynamic model catalog discovery/cache plus classic shell and Mission Control TUI `/model` selection with stale-cache fallback (PRD-0015; ADR-0011).
- Added Mission Control TUI activity-tree mouse click selection and selected-parent expand/collapse toggling.
- Added Mission Control TUI mouse drag selection for prompt/transcript text, OSC 52 clipboard copy, copy result toasts, and prompt click cursor placement (PRD-0014; ADR-0010).
- Added user-owned Ratatui Rust development skill guidance under `.agents/skills/ratatui-rust-development/`.
- Added GitHub Actions CI for format, check, test, clippy, and RustSec dependency audit.
- Added provider streaming read-idle timeout handling for stalled response streams.
- Added reusable Mission Control TUI Markdown/code rendering with syntax-highlighted assistant code fences, shared display roles for selected activity detail and future diffs, and plain-output/session safety preserved (PRD-0011; ADR-0009).
- Added `settings.json` parity for non-secret environment configuration by supporting durable `no_color` output styling alongside existing provider/model settings while keeping credentials and `MC_HOME` excluded (PRD-0010; ADR-0008).
- Live Mission Control TUI transcript context-usage label showing current input context against the configured budget.
- Built-in Matrix-green Mission Control TUI theming across panes, prompt, status line, help overlay, autocomplete, and activity status/kind styling (PRD-0009).
- Mission Control TUI `/new` command execution that creates a fresh session, clears transcript/activity/detail UI, rejects active-run execution, and bypasses provider submission (PRD-0008).
- Mission Control TUI slash-command autocomplete with registry-sourced prefix suggestions, keyboard navigation/accept/dismiss controls, and bounded popup rendering near the prompt (PRD-0007).
- Mission Control TUI prompt editor navigation and scrolling with cursor-aware insertion/deletion, wrapped-row movement, manual prompt scroll, stable thin cursor rendering, and Shift-Enter newline insertion (PRD-0006).
- Durable atomic persistence helper for config, auth, context cache, and file mutation paths, with same-directory temp writes and Unix auth-file permission preservation.
- Live Mission Control TUI streaming for assistant deltas, tool lifecycle events, final tool previews, and low-latency event draining (PRD-0005).
- Mouse-wheel scrolling for TUI transcript and activity detail panes, activity expand/collapse controls, concurrent-prompt guardrails, and prompt cursor blinking (PRD-0005).
- Opt-in Mission Control TUI with ratatui/crossterm rendering, dashboard activity tracking, keyboard input, and terminal lifecycle handling (PRD-0004; ADR-0007).
- Visible per-tool-call output blocks for interactive prompts and one-shot print mode, including tool names, success/failure status, relevant metadata, and output sections (PRD-0003).
- Immediate assistant response streaming for interactive prompts, `--print`, and trailing one-shot prompt mode, while preserving final accumulated assistant text for callers (PRD-0002).
- Streaming session semantics that continue to record assistant chunks and one final assistant output for completed turns (PRD-0002).
- Explicit stdout/shell flushing for visible assistant text deltas as provider events arrive (PRD-0002).

### Changed

- Standardized Mission Control TUI scroll guidance and `/system-prompt` modal scrolling with `Alt-Up`/`Alt-Down` and mouse-wheel routing while preserving prompt cursor navigation.
- Refined Mission Control TUI chrome with session/cwd/branch footer context, focused header controls, activity counts in the activity pane, prompt guidance, and transcript-local status text.
- Reduced classic shell and Mission Control TUI slash commands to the shared `/new` and `/quit` parity set, removing legacy model/auth/session/resume/skill slash-command paths and docs (PRD-0013).
- Removed the compiled `mc` binary target so the crate ships only `magi-code`; users who prefer `mc` can define an external shell alias.
- Enhanced Mission Control TUI transcript readability with active assistant streaming labels, scroll-position status, user-turn separators, code gutters, diff-fence styling, and role-tinted transcript bodies.
- Removed manual and automatic context compaction so oversize context fails fast instead of summarizing or truncating.
- Switched context cache keys to provider-aware SHA-256 hex digests.
- Compact Mission Control TUI bash/shell transcript labels while preserving detailed activity previews.
- Added bounded tool resource limits for file reads, writes, edits, and bash output capture, with provider schema and README wording aligned around the non-sandboxed shell contract.
- Moved internal-only foundation coverage into owning Rust module tests while keeping the integration test focused on public API smoke coverage.
- Refactored source structure boundaries across agent runtime and Mission Control TUI prompt, autocomplete, activity, transcript, render, and keybinding internals while preserving behavior.
- Polished Mission Control TUI transcript and activity presentation with scannable role sections, safer metadata summaries, and clearer activity detail text.
- Show the selected provider and model on the Mission Control TUI prompt pane bottom border.
- Aligned `parallel_subagents` task/concurrency validation across runtime, tool dispatch, and provider schema while keeping execution bounded.
- Split internal tool runtime support into focused argument, capability, and process helper modules while preserving the public tool façade.
- Hardened Mission Control TUI worker cancellation and completion handling, limited slash-command autocomplete to executable TUI commands, and switched prompt/display wrapping to Unicode column width.
- Refactored CLI print, interactive, diagnostics, and provider-runner internals into smaller maintainability seams while preserving current runtime behavior.
- Allowed Enter to accept the selected Mission Control TUI autocomplete item like Tab while the autocomplete menu is visible.
- Removed the fixed provider/tool continuation iteration cap so agent runs can continue past 32 tool-call continuations while preserving tool execution and transcript semantics.
- Hardened provider streaming, auth diagnostics, context cache confinement, session encapsulation, TUI worker lifecycle, redaction boundaries, skill diagnostics, and `ffgrep` fallback behavior from the Rust audit findings plan.
- Batched persisted assistant streaming chunks, bounded recent session/context reads, and made context-cache keys provider-aware to reduce live-path filesystem and cache contention.
- Bounded `ffgrep` output collection with timeout-safe process cleanup and sorted sessions using one activity scan per session.
- Reconciled TUI assistant and tool final events with streamed previews so dropped best-effort deltas do not duplicate or lose the final readable transcript/result state (PRD-0005).
- Namespaced activity ids per TUI prompt run so repeated tool calls render as distinct roots across sequential prompts (PRD-0005).
- Adjusted the Mission Control TUI layout so the transcript has more horizontal space and the activity tree sits above selected activity details.
- Threaded a display-only tool-output sink through agent and CLI streaming paths while preserving raw provider tool continuations, session events, and `AgentRunOutput.tool_results` contents (PRD-0003).
- Updated print-mode and interactive-shell output paths to avoid replaying the completed assistant answer after streamed deltas have already been displayed (PRD-0002).
- Preserved provider tool continuation, usage accounting, diagnostics, and JSONL transcript behavior during streamed assistant output (PRD-0002; ADR-0003; ADR-0006).

### Fixed

- Fixed shell-backed tool timeout and truncation cleanup so Unix process-group descendants cannot survive after the direct child exits.
- Fixed Mission Control TUI keyboard handling on Windows by ignoring key release events so PowerShell does not duplicate prompt input.
- Fixed Mission Control TUI provider readiness and login guidance so successful background logins do not mark a different active provider ready and unavailable providers prompt `/login` instead of showing stale model metadata.
- Fixed Codex model catalog client-version handling and transcript context-window display for discovered model metadata.
- Allowed Alt-Up and Alt-Down to scroll the Mission Control TUI transcript while the prompt remains focused (PRD-0012).
- Hardened auth file reads with private-permission and symlink checks on Unix.
- Hardened file mutation paths against symlink target mutation and common active-directory escape cases.
- Hardened provider/tool execution paths by rejecting malformed tool-call arguments, detecting conflicting provider tool-call fragments, redacting credential-bearing diagnostics, preserving required session input durability, and improving TUI worker cancellation cleanup.
- Failed closed on provider streams that end without an explicit whole-response completion signal so partial assistant output is not finalized as a successful response.
- Made the Mission Control TUI help overlay scrollable, refreshed its guidance to match current controls, and reset help scroll with new TUI sessions.
- Removed the misleading static Mission Control TUI bash-preview label from header and startup status while preserving per-activity detail previews.
- Fixed Mission Control TUI header rendering so the top border remains visible without leaving the header content one row too low.
- Fixed Mission Control TUI warning cleanup and render/state test expectations for transcript and activity output behavior.
- Blocked exact duplicate agent tool calls before repeated persistence, activity emission, or dispatch while preserving distinct tool continuations.
- Hardened agent sink-failure handling and context-cache diagnostics without exposing prompt or tool payload contents.
- Hardened `parallel_subagents` result reporting by surfacing child session creation failures, redacting child payloads from rendered tool output, and making changed-file summaries deterministic.
- Bounded the Rust `ffgrep` fallback with scan limits, timeout metadata, and stricter runtime argument validation for tool calls.
- Fixed Mission Control TUI transcript scroll calculations so wrapped transcript overflow tails remain reachable.
- Aligned Mission Control TUI preview redaction with shared CLI redaction and added terminal lifecycle cleanup coverage.
- Contained Mission Control TUI activity tree mouse-wheel scrolling to the activity pane and kept the selected activity visible when tree rows overflow.
- Preserved full assistant output in the Mission Control TUI selected activity detail panel instead of truncating long assistant previews.
- Terminated timed-out bash process groups on Unix so descendant commands do not survive tool timeout cleanup.
- Smoothed Mission Control TUI mouse-wheel scrolling with viewport-aware wrapped-row clamping for transcript and detail panes.
- Preserved TUI activity detail selection and reset detail scroll safely when visible activity rows change or collapse (PRD-0005).
- Improved terminal readability around streamed answers so prompts and diagnostics do not attach to partial assistant text (PRD-0002).

### Documentation

- Added Git-first release and update documentation with stable tag install/update commands, the `v0.1.0` release checklist, and intended update-check policy.
- Added and completed PRD-0018, added ADR-0013 and its implementation plan, and updated README guidance for runtime prompt template override paths, fragment order, and supported variables.
- Added and completed PRD-0017 plus its implementation plan, and updated README guidance for local-only `/logout` provider auth removal.
- Added and completed PRD-0015, added ADR-0011, and updated README guidance for Codex model discovery, cache safety, and `/model` usage.
- Added and completed PRD-0013 plus its implementation plan for slash-command parity clean-slate behavior.
- Added implementation plans for accepted quality fixes, `/compact` removal, and automatic context-compaction removal.
- Updated README guidance for compaction removal, SHA-256 context cache keys, CI audit checks, and filesystem mutation limits.
- Added the approved Rust hardening fixes implementation plan.
- Added the Rust structure audit cleanup implementation plan.
- Refreshed generated AGENTS.md knowledge bases for current source, provider, tool, TUI, and governance boundaries.
- Updated README and the transcript output redesign plan to position Mission Control as the rich human interface and print mode as plain script-safe output.
- Updated README, PRD, RFC, ADR, and generated AGENTS guidance to describe `magi-code` as the single shipped binary.
- Added PRD-0009 and the Matrix Mission Control TUI theming implementation plan, preserving the manual real-TTY visual validation caveat.
- Added the agent Rust quality plan for exact duplicate tool-call prevention, sink failure handling, and cache diagnostics.
- Added the `src/subagents` audit repair implementation plan and updated README subagent behavior notes.
- Added the `src/tools` audit findings repair implementation plan.
- Added the `src/tui` audit repairs implementation plan.
- Updated hierarchical `AGENTS.md` knowledge bases for current runtime seams, governance indexes, persistence guidance, and Mission Control TUI behavior.
- Updated README usage and reference text to match current active-working-directory instruction, skill, context-cache, TUI, and slash-command behavior.
- Added PRD-0006 and the prompt editor navigation/scroll controls implementation plan.
- Added the Rust audit findings resolution plan covering provider reliability, atomic persistence, path confinement, runtime robustness, redaction, skill diagnostics, and search fallback hardening.
- Added implementation plans for Rust hardening repairs, live streaming smoothness repair, and smoother TUI mouse-wheel scrolling.
- Added PRD-0005, "Live TUI Streaming for Assistant and Tool Events," and its implementation plan.
- Updated README Mission Control TUI usage text with streaming, scrolling, mouse, and activity control behavior (PRD-0005).
- Added PRD-0003, "Visible Tool Call Output," and marked it completed after implementation and review.
- Added the visible tool-call output implementation plan.
- Updated README usage text to describe visible tool-call blocks and their metadata/output format (PRD-0003).
- Added PRD-0002, "Immediate Assistant Token Streaming," and marked it completed after implementation and review.
- Added the immediate assistant token streaming implementation plan.
- Updated README feature and usage text to describe assistant responses streaming as they are generated (PRD-0002).

### Backfilled Project History

#### Added

- Rust CLI coding-agent MVP with the `magi-code` binary invoking the runtime (PRD-0001; ADR-0001).
- Interactive terminal coding-agent sessions scoped to the current working directory (PRD-0001).
- One-shot print mode for single prompts (PRD-0001).
- Provider selection and model override through CLI flags, environment variables, and `~/.mc` configuration (PRD-0001; ADR-0002).
- Standard OpenAI Responses API support through provider `openai` with API-key authentication (PRD-0001; ADR-0006).
- Codex-compatible backend support through provider `openai-codex` with provider-keyed OAuth/access-token authentication (PRD-0001; ADR-0006).
- User and repository instruction discovery through `AGENTS.md` (PRD-0001).
- Skill discovery from supported user and repository skill roots, invokable through `/skill:<name>` (PRD-0001).
- Built-in slash commands for model, login/logout, session lifecycle, compaction, resume, quit, and skill workflows (PRD-0001).
- Built-in tools: `read`, `bash`, `edit`, `write`, and ripgrep-backed `ffgrep` (PRD-0001; ADR-0003).
- JSONL session persistence under `~/.mc/sessions` (PRD-0001; ADR-0002).
- Token-aware context assembly, local context/cache behavior under `~/.mc/cache`, and manual plus automatic compaction (PRD-0001; ADR-0004).
- Parallel subagents with tool, skill, instruction, provider, context, and configuration parity with parent sessions, bounded by concurrency and nesting controls (PRD-0001; ADR-0005).
- Active-working-directory safety boundaries for mutating tools and transcript-visible tool effects (PRD-0001; ADR-0005).

#### Changed

- Established `~/.mc` as the user-level root for configuration, credentials, caches, sessions, and runtime state (ADR-0002).
- Established deterministic configuration precedence: CLI flags, then environment variables, then `~/.mc/auth.json` and `~/.mc/settings.json` (PRD-0001; ADR-0002).
- Separated provider/auth/transport handling for `openai` API-key Responses and `openai-codex` Codex OAuth transport so Codex tokens are not routed to the standard OpenAI endpoint (PRD-0001; ADR-0006).
- Superseded the initial provider/tool/subagent boundary decision with full-parity subagents plus scoped, transcripted, coordinated execution (ADR-0003; ADR-0005).

#### Fixed

- Added auth/transport mismatch protections and diagnostics for OpenAI-family providers, including preventing Codex OAuth tokens from being silently sent as standard OpenAI API keys (PRD-0001; ADR-0006).
- Added provider-keyed credential handling while preserving compatibility for legacy flat OpenAI API-key auth where applicable (PRD-0001; ADR-0006).

#### Documentation

- Added PRD-0001, "magi-code CLI Coding Agent MVP," and marked the MVP completed with implementation and verification notes.
- Added RFC-0001 documenting the MVP architecture and component boundaries.
- Added ADR-0001 through ADR-0006 covering the Rust runtime, `~/.mc` configuration/caches, provider/tool/subagent boundaries, token-aware context caching, subagent parity/tool safety, and separated OpenAI/Codex transports.
- Added implementation plans for MVP delivery, OpenAI/Codex-compatible auth transport, and Rust maintainability resolutions.
