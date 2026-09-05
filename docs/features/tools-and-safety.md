# Tools and safety model

[Feature docs index](README.md) · [Repository README](../../README.md)

Choose a tool below, then check its path, output, and credential limits before use. Shell guardrails are not an OS sandbox.

| Tool | Contract |
| --- | --- |
| `read` | Read known local files, internal resources, or public URLs. Local output supplies tags and line anchors for `hash_edit`; see [reading files](#reading-files). |
| `bash` / `shell` | Run non-interactive commands in the active cwd with configurable preflight, timeout, and bounded output. The host shell has no OS sandbox; see [environment profiles](security.md#subprocess-environment-boundaries). |
| `browser` | Control a browser through external `dev-browser` CLI with strict commands, serialized session state, and bounded stdout/stderr. Supports headless/headed managed Chromium and connect mode. |
| `web_extract` | Conditional static-HTML extraction through a separately installed compatible external `ax`. Accepts typed `url` + `operation` input for outline/locate/CSS text/attribute/count/rows/table operations; the provider schema and prompt mention it only when compatibility probes accept `ax` for the current provider-run invocation and the tool is enabled. |
| `hash_edit` | Apply hashline patches to existing UTF-8 files using latest current-session `read` tags, line anchors, stale-tag recovery, optional block ops, whole-file `MV`, and regular-file-only `REM`. Use for anchored changes to existing files. |
| `write` | Create or fully replace a file; both `path` and `content` are required. Empty content is allowed, replacement is atomic, parent directories are created recursively, UTF-8 content is capped at 1 MiB, and final symlink targets are rejected. Relative paths resolve from cwd; absolute behavior follows `capabilities.tools.write.absolute_paths`. Use for new files or complete replacements. |
| `grep` | Bounded, in-process content search with OR patterns, ranked/raw modes, pagination, and partial-scan metadata. No external `rg` is needed. |
| `find` | Fuzzy path discovery with pagination and Git/Perforce ignore rules; directory listings are cached, not file contents. |
| `list_files` | Return raw shallow direct child files/directories; does not read or honor ignore files. `find` and `grep` use shared git/P4-aware traversal where applicable. |
| `ast_grep` | Run external ast-grep. Explicit single-file paths pass through directly. Directory paths are expanded to visible regular files by shared git/P4-aware workspace walking, then passed explicitly after `--`; ignored files, including P4IGNORE files, are never scanned or rewritten. Empty visible worksets return successful no-match. |
| `view_image` | Inspect one local image through a configured vision model. Requires absolute `path` and `prompt`; supports `png`, `jpg`, `jpeg`, `gif`, and `webp`; enforces `max_image_bytes`; sends image bytes only to configured `capabilities.tools.view_image.vision_model` (`openai-codex`/`openai` Responses API, Anthropic Messages API, or OpenAI-compatible custom provider). Never falls back to active chat model. |
| `subagents` | Run independent delegated tasks in bounded parallel child sessions, optionally selecting a discovered subagent `identity`. |
| `web_search` | Search current public web information through EXA REST `/search`. Requires `queries` with 1–5 trimmed, nonblank strings; each query item is at most 512 characters. Use one item for a single search or multiple items to batch, processed sequentially in input order. Also accepts `numResults` 1–10 (default 5), `includeContent` (default false), `recencyFilter` `day`/`week`/`month`/`year`, and up to 20 bare ASCII domains (domain.com includes; -domain.com excludes). A domain portion is at most 253 characters; an optional leading `-` makes an exclusion item up to 254 characters. Inline source content is capped at 2,000 UTF-8 bytes/source and 8,000 UTF-8 bytes/query; output is capped at 48 KiB. Requires `EXA_API_KEY`. |
| `code_search` | Search programming/API docs, examples, GitHub discussions, and code-oriented sources through EXA REST `/search`. Accepts `query` and approximate `maxTokens` 1,000–10,000 (default 5,000); each unit is roughly 4 UTF-8 bytes and output may truncate. Query is enriched with official documentation/code examples/GitHub terms and output is capped. Requires `EXA_API_KEY`. |

## AST search and outlines

`ast_grep` defaults to `operation: "search"`, which requires `pattern` and accepts optional `rewrite` for a read-only diff preview. Use `operation: "outline"` to inspect symbols before reading source:

```json
{"operation":"outline","path":"src","language":"rust","limit":30}
```

- Outline rejects `pattern` and `rewrite`. Its outline-only fields are `items` (`structure` by default, or `exports`, `imports`, `all`), `view` (`digest` by default, or `names`, `signatures`, `expanded`), `name` (Rust regex over top-level name/signature/first source line), `symbol_type` (comma-separated lower camel case types), and `pub_members` (default false). Filters do not select members directly. Name/type filters are capped at 512 bytes.
- Explicit `structure`/`digest` defaults retain internal symbols for both directory and file requests. Outline requires an installed ast-grep supporting [outline JSON streaming](https://ast-grep.github.io/reference/cli/outline); unsupported versions return upgrade instructions.
- Each output line is a complete JSON object with `path`, `language`, and `item`. Items contain names, types, signatures, export/import flags, ranges, and any direct members selected by the view. Line and column positions are 1-based; range ends remain exclusive. Byte offsets are omitted.
- `limit` counts top-level entries, not member or source lines (default 100, maximum 500). A parent and its selected members are kept together or omitted together. The runner shares the 30-second timeout, cancellation, visible-file traversal, path settings, 64 KiB stdout and 16 KiB stderr budgets with search. Returned entry text is also capped at 64 KiB.
- Check `symbols_returned`, `partial`, and `truncated` metadata. Incomplete file JSON at an interrupted output boundary is discarded; complete earlier file objects can still supply entries. Invalid JSON or unapproved output paths fail without exposing raw subprocess JSON. Empty outlines succeed.
- Outline uses a private empty config, removed after the call. Project/ancestor `sgconfig.yml`, custom language libraries, and custom outline rules are deliberately disabled so they cannot bypass approved file paths. Only explicit walker-approved files are passed after `--`; subprocess paths must match that batch.


## URL routing

Choose the narrowest URL-capable tool:

| Need | Tool | Use |
| --- | --- | --- |
| Public unauthenticated plain text, Markdown, or JSON ordinary GET | `read` | Bounded native fetch/readability; no JavaScript or interaction. |
| Static HTML structure | `web_extract` | Outline, text locate, CSS-selector text/attribute/count, rows, or tables, when a compatible external `ax` is available. |
| JavaScript or browser state | `browser` | Interaction, cookies, auth/session state, rendered behavior, visual checks, or screenshots. |
| Custom or non-public HTTP work | `bash` | Custom methods, headers, bodies, redirect control, binary downloads, private/local services, or an explicit request. |

This is routing guidance, not a change to runtime boundaries. Native URL reads retain bounded readability extraction for substantial HTML. Never block or rewrite `curl`.

## `web_extract` contract

`web_extract` is conditional. If `capabilities.tools.web_extract.ax_path` is set, that configured path is authoritative and magi-code does not fall back to `PATH`; if unset, it searches `PATH`. Blank or whitespace-only values are invalid. Absolute paths are recommended; relative configured paths are accepted and resolved/canonicalized during provider-run setup. Compatibility is probed with `ax --version` and `ax --help`; accepted output must report a version in the supported range `>=0.1.25,<0.2.0`, identify `ax`, support source/stdin input, and advertise the required extraction capabilities. Detection runs once per provider-run invocation, caching the resolved path and version for that invocation and inherited subagents; it does not copy, hash, or cryptographically pin the binary. If no compatible `ax` is available or `web_extract` is in `capabilities.tools.disabled`, the runtime tool and every provider-visible routing mention are omitted.

All eight provider-schema keys are required: `url`, `operation`, `query`, `selector`, `attribute`, `fields`, `limit`, and `offset`. Set unused arguments to `null`. Unknown fields and invalid combinations are rejected.

| Operation | Required values besides `url` and `operation` |
| --- | --- |
| `outline` | None |
| `locate` | `query` |
| `text`, `table` | `selector` |
| `attribute` | `selector`, `attribute` |
| `count` | `selector`; `limit` and `offset` must be null |
| `rows` | Non-empty `selector` and `fields`; each field requires `name`, `selector`, and nullable `attribute` |

Supported operations accept bounded `limit` and `offset` pagination. Example:

```json
{ "url": "https://example.com/catalog", "operation": "rows", "query": null, "selector": ".item", "attribute": null, "fields": [{ "name": "title", "selector": "h2", "attribute": null }, { "name": "href", "selector": "a", "attribute": "href" }], "limit": null, "offset": null }
```

Only public HTTP(S), successful HTML GETs (`text/html` or `application/xhtml+xml`) are accepted. There are no redirects, authentication, custom headers, cookies, request bodies, custom methods, local/private destinations, or JavaScript rendering; arbitrary `ax` arguments and `ax` URL fetching/cache are also unavailable. The protected magi-code fetch validates public resolved IPs, pins DNS addresses, uses no ambient proxy, and bounds DNS/connect to 5s, the request to 15s, and the response body to 512 KiB. HTML is decoded using BOM, response-header, or meta charset information before it is sent to `ax` through stdin.

The detected absolute `ax` executable runs directly with a minimized environment; probes retain a limited OS/runtime allowlist, and Windows retains required startup variables. It is bounded to 30s, 64 KiB stdout, and 16 KiB stderr. Failed or unsafe runs discard parser output rather than returning fetched HTML; successful output is sanitized and bounded. Magi-code never installs `ax`, which is not Cargo-bundled. Use the separate official [ax install guidance](https://ax.yusuke.run/#install).

Input and result limits include URL 2,048 characters, query 512, selector 512, attribute 128, at most 16 row fields, field names 64 characters, `limit` at most 200, and `offset` at most 1,000,000.

## Visible tool output

Visible tool-call blocks remain plain in `--print` and trailing-prompt modes and use concise `STATUS`, metadata, and optional `OUTPUT` lines without `--- TOOL START/END` wrappers. Mutating `write` calls appear as soon as they start with `STATUS: writing`, safe path/size metadata, and then resolve with the final success/failure block. Mutating `hash_edit` calls appear as soon as they start with `STATUS: running`, safe input-byte metadata, and then resolve with the final success/failure block. When opt-in LSP edit injection has fresh diagnostics, the diagnostics text is appended to the same successful `write`/`hash_edit` tool result. `browser` calls appear while running and show safe command/mode/action/exit/truncation metadata without generated JavaScript or binary screenshot data. `read` calls show requested path values instead of path counts. `web_search` and `code_search` calls show query/result/truncation metadata and redact EXA credential-shaped text. `subagents` calls show safe aggregate summary output and never raw child output. Pending `write`/`hash_edit` entries do not include file contents or edit replacement payloads. Mission Control may additionally show successful `hash_edit` changes as a bounded changed-line transcript preview and a larger activity-detail diff; both are display-only and are not added to provider tool results, JSONL sessions, or classic plain tool blocks.

```text
STATUS: success
PATHS: README.md
OUTPUT:
<tool output>
```

`subagents` displays only a bounded aggregate summary, never raw child output. `ffgrep` and `fffind` are dispatch aliases for `grep` and `find`; `parallel_subagents` is not callable.

## Reading files

Use `paths` for known files or resources:

```json
{ "paths": ["README.md"], "offset": 1, "limit": 2000 }
```


- Provider-facing schema requires `paths`, accepting 1 to 8 entries; runtime validation rejects missing, empty, blank, unknown-file, or both `paths` and legacy `path` inputs.
- Legacy single-file `path` remains accepted only by runtime/session replay; new tool calls should use `paths`.
- Recognized read targets: local files, `skill://<name>` skill definitions, `skill://<name>/<relative-reference>` skill reference files, `session://<id>` session records, `issue://<n>` GitHub issues via `gh`, `pr://<n>` GitHub PRs via `gh`, and direct `http`/`https` URLs through the bounded URL-fetch path.
- String selector suffixes: `:N`, `:-M`, `:N-M`, `:N+`, `:N+K`, `:raw`, and compounds such as `:raw:50-100`. Selectors apply to the single target string they suffix and override global `offset`/`limit` for that target.
- Each local file remains limited to 1 MiB and UTF-8 text. Without a selector, `offset` and `limit` apply uniformly to every requested path; `limit` defaults to 400 and is at most 2,000 lines per file.
- Multi-file output uses `--- FILE: <requested path> ---` sections. File-specific errors appear as `ERROR:` sections, and successful file sections remain visible when another requested file fails.
- Complete multi-file `ToolResult.content` is capped at 1 MiB measured as UTF-8 bytes, including file headers, separators, file content, and `ERROR:` text.
- `read` does not search, expand globs, or discover files. Use `find` for fuzzy path discovery or `grep` for content search, then `read` known paths/resources. Legacy `fffind` and `ffgrep` aliases remain accepted.
- Local file reads default to hashline output: `[path#TAG]` header plus 1-indexed `LINE:TEXT` rows.
- `:raw` bypasses hashline formatting for plain text (`path:raw`, `path:raw:20-40`); it does not bypass file caps or URL/resource protections.
- Skill reference reads are limited to discovered/enabled skills. References must be relative, cannot contain `..`, cannot target symlinks or directories, must remain under the canonical skill directory, and must be UTF-8 under the 1 MiB read cap.
- `hash_edit` anchors must use the newest tag and visible line numbers from the most recent `read` or successful `hash_edit` response for that file. Stale-tag failures mean re-read first, then retry with fresh anchors.

## Browser sessions

Install the external browser CLI:

```sh
npm install -g dev-browser
dev-browser install
```

Provider calls require all four keys. Direct runtime callers may omit transport fields for managed headless defaults:

```json
{
  "command": "open https://example.com",
  "mode": null,
  "connectUrl": null,
  "ignoreHttpsErrors": null
}
```

Rules:

- All four provider-schema keys are required so strict function-calling adapters preserve the contract. `null` means “not supplied” for transport fields; direct runtime callers may omit those fields.
- `mode: null` defaults to managed headless. `mode` also accepts `headless`, `headed`, or `connect`.
- `connectUrl` must be a CDP URL with `mode: "connect"` and `null` otherwise. Connect mode accepts `false` or `null` for `ignoreHttpsErrors`; `true` is valid only for managed modes.
- Accepted command grammar: `open <url>`, `snapshot [-i]`, `click <@ref>`, `fill <@ref> <text>`, `type <@ref> <text>`, `select <@ref> <value>`, `press <key>`, `scroll <up|down|left|right> [px]`, `get title|url|text [@ref]`, `wait <@ref|ms>`, `screenshot [--full]`, `close`.
- Refs accept `@e12` or `e12`; snapshots rewrite `[ref=e12]` to `@e12` for follow-up commands.
- Browser calls are serialized, use page name `main`, run `dev-browser` directly without shell, and never call global `dev-browser stop`. On Unix, `close`, cancellation/error cleanup, and final `ToolRuntime` release send the daemon's scoped `browser-stop` request for only the random instance owned by that runtime.
- Non-zero `dev-browser` exits return recoverable tool failure content. Missing CLI reports install instructions. Timeout, cancellation, and output caps terminate the child process tree; Unix cancellation also releases the detached daemon-managed browser instance.
- Screenshots return `Screenshot saved: <path>` text only; magi-code does not inline image bytes in this first pass.

For a headed local page, use `mode: "headed"` and optionally `ignoreHttpsErrors: true`. For an attached browser, repeat `mode: "connect"` and its `connectUrl` on follow-up calls.

## Finding paths

Discover paths without reading contents:

```json
{ "query": "lib", "kind": "mixed", "path": "src", "limit": 20, "offset": 0 }
```

Rules:

- `query` is required, trimmed, and limited to 512 characters.
- `kind` defaults to `files`; `directories` results end with `/` in output, and `mixed` can return both files and directories.
- `limit` defaults to 50 and is capped at 200; `offset` supports pagination.
- `path` is optional and must resolve to an existing directory under cwd. Output stays cwd-relative and slash-normalized.
- `find` is read-only, uses the shared workspace walker, and does not replace `grep` content search.
- Workspace walking honors standard hidden/`.ignore`/Git filters plus Perforce defaults and configuration. It prunes ignored directories before scanning and feeds `find`, `grep`, and directory-mode `ast_grep`; `list_files` intentionally remains a raw shallow listing.
- Perforce resolution follows `P4CONFIG` → `P4ENVIRO` → process environment → Windows user/system registry. `P4IGNORE` accepts ordered semicolon-separated relative or absolute rule files; unset values use `.p4ignore` followed by `p4ignore.txt`. Non-macOS POSIX systems default `P4ENVIRO` to `$HOME/.p4enviro`; Windows and macOS require it explicitly. `.p4root` is always excluded; `.p4config` and configured `P4CONFIG` filename are excluded when configuration discovery is active. P4 rule/config reads are bounded. macOS `p4 set` preferences are not read directly; expose those values through `P4CONFIG`, `P4ENVIRO`, or process environment.
- `fs_cache` stores directory listings only, keyed by path plus directory mtime with TTL expiry. It does not cache file bytes or provider-visible tool output.

## Searching contents

```json
{ "patterns": ["fn run"], "path": "src", "limit": 20, "context": 2 }
```

- `grep` is fully in-process Rust search; it does not spawn `rg` or require search credentials.
- `patterns` is required in the provider schema, accepts 1–8 exact strings, and uses OR semantics. Runtime/session replay may still use the legacy `pattern` string, but `patterns` and `pattern` cannot be supplied together.
- Each pattern is matched as a case-sensitive regex after common brace/parenthesis repairs; failed compilation falls back to literal matching. The original pattern bytes are preserved for matching diagnostics and display.
- Ranked mode is the default: it emits `grouped_v1` path headers, `[def-like]`, `[match]`, and `[import]` primary labels, and deduplicated context rows. Raw mode emits flat deterministic `path:line:content` rows and uses one extra match as a pagination lookahead.
- `limit` and `offset` apply to primary matching lines; `context` adds at most 20 lines on either side and does not consume the primary limit. Ranked mode keeps at most five primary hits per file and reports omitted hits with `truncated` and `per_file` metadata.
- Reads are capped at 4 MiB per file and 128 MiB per invocation; traversal is capped at 10,000 files and 10 seconds. The provider-visible output is capped at 65,536 UTF-8 bytes and records are added atomically.
- Hidden, ignored, `.git`, `target`, binary, special, and unreadable files are skipped as applicable. Metadata reports scan byte/file limits, per-file limits, recovery skips, binary/invalid-UTF-8 counts, matcher adjustments/fallbacks, exact-match status, and truncation reasons.

## Editing files

Anchor patches to the latest read tags:

```json
{ "input": "[README.md#A1B2]\nSWAP 10.=10:\n+new line" }
```

Rules:

- Each file section starts `[PATH#TAG]`; `TAG` must come from latest current-session hashline `read` output or previous successful `hash_edit` response.
- Supported ops: `SWAP`, `SWAP.BLK`, `DEL`, `DEL.BLK`, `INS.PRE`, `INS.POST`, `INS.BLK.POST`, `INS.HEAD`, `INS.TAIL`, `MV`, and `REM`.
- Body-taking ops end with `:` and accept only `+TEXT` rows. Literal leading plus/minus content still needs the body prefix: `++value`, `+- item`.
- Stale tag or surprising result: re-read file, then reissue patch with fresh tag/line anchors.
- `hash_edit` does not create new files; use `write` for creation.

## Inspecting images

Configure an explicit vision provider/model before use:

```json
{
  "capabilities": {
    "tools": {
      "view_image": {
        "vision_model": {
          "provider": "local-vision",
          "model": "vision-model-id"
        },
        "absolute_paths": true,
        "max_image_bytes": 5242880
      }
    }
  }
}
```

Rules:

- `path` must be an absolute path to one existing regular local image. The path is canonicalized; supported formats are PNG, JPEG, GIF, and WebP, with case-insensitive extensions that must match the file signature. Outside-cwd access follows `capabilities.tools.view_image.absolute_paths`.
- `prompt` is required and should name the exact visual details to inspect.
- Image bytes go only to the explicitly configured vision model; there is no active-chat-model fallback.
- `capabilities.tools.view_image.max_image_bytes` defaults to 5 MiB and is configurable from 1 byte through 20 MiB. Returned text is capped at 64 KiB.


LSP edit diagnostics are opt-in and workspace-bound. Missing, slow, crashed, stale, or indexing servers skip injection without changing `write` or `hash_edit` success. They complement project checks and do not replace `cargo check`, tests, linters, or repository-specific verification.

## Safety boundaries

- Tool calls and effects are represented in the session transcript.
- Relative paths resolve from active working directory and cannot escape it. Built-ins accepting caller-controlled OS paths have independent, default-allow absolute-path settings; see the authoritative [Configuration](configuration.md) matrix for keys, aliases, exceptions, and opt-out behavior. LSP edit-diagnostic injection remains workspace-bound because it has no caller path argument.
- `bash` / `shell` allows shell expansion by default. Set `capabilities.tools.bash.shell_expansion: false` to reject `$`, `~`, backticks, `{`, and `}` in bash commands during preflight.
- `hash_edit` and `write` reject final symlink mutation targets and enforce size/count limits. `hash_edit` validates all sections before mutation when semantic/path checks fail, rejects unanchored or unseen-line hunks, and guards `REM` to regular files only. Write replacement is atomic, but committed-but-undurable failures are possible.
- Cwd/root checks reduce accidental escapes and common symlink escapes, but they are not a full TOCTOU-safe sandbox against a malicious concurrent local process racing the filesystem.
- `bash` / `shell` runs through the host shell and is not an OS sandbox.
- `browser` uses `Command::new("dev-browser")` directly, never a shell. Provider text is parsed by strict grammar and every generated JavaScript string literal is JSON-quoted. Temporary scripts live in a unique OS temp directory and are removed after each call. Browser sessions are named per `ToolRuntime`, cloned runtimes share serialized state, and Unix cleanup sends a bounded, per-name daemon request rather than stopping the shared daemon. `close` closes page `main` and releases that named instance; final runtime release is a fallback when `close` was omitted. Connected external Chrome is disconnected, not terminated.
- `web_search` and `code_search` use direct EXA REST only, require `EXA_API_KEY` in the process environment, do not use `MC_API_KEY`/`OPENAI_API_KEY`, do not read EXA keys from settings/auth files, and have no MCP or `fetch_content` fallback.
- `web_extract` uses only the protected public fetch and bounded parser described [above](#web_extract-contract); it never passes URLs, credentials, or arbitrary arguments to `ax`.
- Search and browser outputs are bounded: `grep` content output is capped at 64 KiB, browser stdout is capped at 64 KiB, browser stderr at 16 KiB with a 60s timeout, EXA connect timeout 5s, request timeout 20s, web inline content 2,000 UTF-8 bytes/source and 8,000 UTF-8 bytes/query, code context up to `maxTokens * 4` UTF-8 bytes (clamped 4,000–40,000), and EXA provider-visible tool output 48 KiB with explicit `[truncated]` markers.
- Classic/print output generally follows tool result content; `subagents` shows only safe summaries. Mission Control has separate [transcript-card and Selected Activity Detail projections](mission-control-tui.md). Compression changes only provider-visible results; local/session raw results remain unchanged. Do not ask tools to read or print secrets unless you accept them in terminal output and session artifacts.
- File mutations are coordinated by per-file mutation locks.

## Token-triggered streaming reminders

TTSR is disabled by default. When `agent.reminders.enabled` is `true`, rules inspect assistant streaming deltas and completed tool-call arguments mid-turn. Regex rules stay dormant until a match; on match, magi-code aborts the current stream, records hidden local `ttsr_injection` JSONL event, injects the configured system reminder, and retries the turn.

Built-in rules cover destructive commands, secret exfiltration, credential routing, cwd widening, and force push patterns when TTSR is enabled. User rules live in `agent.reminders.rules` settings as `{ "pattern": "...", "reminder": "..." }` objects. TTSR is separate from hooks: hooks run at phase boundaries around tool/assistant events, while TTSR can interrupt provider streaming before a tool executes or assistant text completes.

## Provider-visible tool output compression

`capabilities.tools.output_compression.enabled` defaults to `false`. When enabled, recognized `bash`/`shell` output gets deterministic summaries for supported Git status/diff/log and Cargo check/test commands. Unrecognized or uncertain shell forms pass through unchanged; local display and JSONL results stay raw. Failed empty `grep`/`ffgrep` diagnostic normalization is separate from compression. See [Tool output compression](tool-output-compression.md) for exact command forms, exclusions, rules, and examples.

## Related docs

- [Tool output compression](tool-output-compression.md)
- [Tool-call bash hooks](tool-call-hooks.md)
- [Parallel subagents](parallel-subagents.md)
- [LSP diagnostics](lsp-diagnostics.md)
