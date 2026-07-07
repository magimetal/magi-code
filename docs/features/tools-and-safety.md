# Tools and safety model

[Feature docs index](README.md) · [Repository README](../../README.md)

## Purpose

Review built-in tool contracts, visibility, path boundaries, mutation limits, search credentials, and shell-safety expectations.

## Details

The model can request these built-in tools:

| Tool | Contract |
| --- | --- |
| `read` | Read 1 to 8 scoped UTF-8 text files with `paths`, each up to 1 MiB, with optional 1-based line offset and maximum line limit of 2,000. Local file output defaults to hashline mode (`[path#TAG]` plus `LINE:TEXT`) for `hash_edit`; `:raw` returns plain text while preserving safety limits. Output is aggregate-capped at 1 MiB including file headers and errors. |
| `bash` / `shell` | Run a non-interactive command in the active working directory with configurable cwd preflight, timeout, and bounded captured output. Unix-like hosts use `/bin/bash -lc`; native Windows hosts use PowerShell. |
| `browser` | Control a browser through external `dev-browser` CLI with strict commands, serialized session state, and bounded stdout/stderr. Supports headless/headed managed Chromium and connect mode. |
| `edit` | Apply up to 64 exact text replacements to a UTF-8 file up to 1 MiB. Multiple matches for the same `oldText` fail by default; `allow_multiple_matches: true` explicitly replaces every non-overlapping occurrence. |
| `hash_edit` | Apply hashline patches to existing UTF-8 files using latest current-session `read` tags, line anchors, stale-tag recovery, optional block ops, whole-file `MV`, and regular-file-only `REM`. Coexists with legacy `edit`; use `edit` for exact replacements and `hash_edit` for tag-anchored multi-hunk edits. |
| `write` | Create/overwrite a file and create parent directories as needed, with content limited to 1 MiB. |
| `ffgrep` | Search file contents with ripgrep (`rg`) first, falling back to a bounded Rust regex walker when `rg` is unavailable or cannot run. |
| `fffind` | Search cwd-relative file and directory paths with local bounded Rust fuzzy matching and bounded output. |
| `repo_map` | Return compact ranked structural map of Rust/Python/TypeScript/TSX/Go symbols. Accepts optional `path`, `query`, and `maxTokens` 512–20,000 (default 4,096). Respects `.gitignore`, skips generated/vendor dirs, caps files/bytes/symbols/references, mutates nothing, and ranking is approximate. |
| `view_image` | Inspect one local image through a configured vision model. Requires absolute `path` and `prompt`; supports `png`, `jpg`, `jpeg`, `gif`, and `webp`; enforces `max_image_bytes`; sends image bytes only to configured `tools.view_image.vision_model` (`openai-codex`/`openai` Responses API, Anthropic, Claude Code direct Anthropic Messages API, or OpenAI-compatible custom provider). Never falls back to active chat model. |
| `skill` | Load a discovered skill's full `SKILL.md` or one relative reference file from that skill directory, up to 1 MiB. |
| `parallel_subagents` | Run independent delegated tasks in bounded parallel child sessions, optionally selecting a discovered subagent `identity`. |
| `web_fetch` | Fetch one public `http`/`https` URL with GET, no redirects, no auth/custom headers/body/cookies, max 512 KiB download, and 48 KiB redacted output cap. HTML uses readability Markdown extraction then HTML-to-Markdown fallback; JSON/XML/plain text returns raw text. Blocks private/loopback/link-local/unspecified/multicast DNS targets and pins validated addresses into the request. Accepts required `url` and optional `maxTokens` 1,000–10,000 (default 5,000). |
| `web_search` | Search current public web information through EXA REST `/search`. Accepts `query` or up to 5 `queries`, `numResults` 1–10 (default 5), `includeContent` (default false), `recencyFilter` `day`/`week`/`month`/`year`, and up to 20 bare-domain include/exclude filters (`-domain.com` excludes). Requires `EXA_API_KEY`. |
| `code_search` | Search programming/API docs, examples, GitHub discussions, and code-oriented sources through EXA REST `/search`. Accepts `query` and `maxTokens` 1,000–10,000 (default 5,000); query is enriched with official documentation/code examples/GitHub terms and output is capped. Requires `EXA_API_KEY`. |

Visible tool-call blocks remain plain in `--print` and trailing-prompt modes and use concise `STATUS`, metadata, and optional `OUTPUT` lines without `--- TOOL START/END` wrappers. Mutating `write` calls appear as soon as they start with `STATUS: writing`, safe path/size metadata, and then resolve with the final success/failure block. Mutating `edit` and `hash_edit` calls appear as soon as they start with `STATUS: running`, safe path/edit-count or input-byte metadata, and then resolve with the final success/failure block. `browser` calls appear while running and show safe command/mode/action/exit/truncation metadata without generated JavaScript or binary screenshot data. `read` calls show requested path values instead of path counts. `repo_map` calls show path/query/files/symbol/truncation metadata without duplicating symbol lists in summary metadata. `web_fetch` calls show URL/status/content-type/byte/title/truncation metadata without full fetched content in summaries. `web_search` and `code_search` calls show query/result/truncation metadata and redact EXA credential-shaped text. Successful `skill` calls are metadata-only: they show skill/reference metadata and omit loaded file body output. `parallel_subagents` calls show safe aggregate summary output and never raw child output. Pending `write`/`edit`/`hash_edit` entries do not include file contents or edit replacement payloads. Mission Control activity detail may additionally show successful `edit`/`hash_edit` changes as display-only diffs; those diffs are not added to provider tool results, JSONL sessions, or classic plain tool blocks.

```text
STATUS: success
PATHS: README.md
OUTPUT:
<tool output>
```

`parallel_subagents` uses the same wrapper-free shape but displays only a bounded aggregate summary:

```text
STATUS: success
OUTPUT:
summary: total=2 completed=2 failed=0
```

`read` accepts a bounded list of known file paths:

```json
{ "paths": ["README.md"], "offset": 1, "limit": 2000 }
```

```json
{ "paths": ["README.md", "docs/features/tools-and-safety.md"], "offset": 1, "limit": 2000 }
```

Rules:

- Provider-facing schema requires `paths`, accepting 1 to 8 entries; runtime validation rejects missing, empty, blank, unknown-file, or both `paths` and legacy `path` inputs.
- Legacy single-file `path` remains accepted only by runtime/session replay; new tool calls should use `paths`.
- Each file remains limited to 1 MiB and UTF-8 text. `offset` and `limit` apply uniformly to every requested path; `limit` is at most 2,000 lines per file.
- Multi-file output uses `--- FILE: <requested path> ---` sections. File-specific errors appear as `ERROR:` sections, and successful file sections remain visible when another requested file fails.
- Complete multi-file `ToolResult.content` is capped at 1 MiB measured as UTF-8 bytes, including file headers, separators, file content, and `ERROR:` text.
- `read` does not search, expand globs, or discover files. Use `fffind` for fuzzy path discovery or `ffgrep` for content search, then `read` known paths.
- Local file reads default to hashline output: `[path#TAG]` header plus 1-indexed `LINE:TEXT` rows.
- `:raw` bypasses hashline formatting for plain text (`path:raw`, `path:raw:20-40`); it does not bypass file caps or URL/resource protections.
- `hash_edit` anchors must use the newest tag and visible line numbers from the most recent `read` or successful `hash_edit` response for that file. Stale-tag failures mean re-read first, then retry with fresh anchors.

`browser` controls a session-scoped page through `dev-browser`:

```sh
npm install -g dev-browser
dev-browser install
```

```json
{ "command": "open https://example.com" }
```

```json
{ "command": "snapshot -i" }
```

```json
{ "command": "click @e12" }
```

```json
{ "command": "screenshot --full" }
```

```json
{ "command": "close" }
```

Schema:

```json
{
  "command": "open https://example.com",
  "mode": "headless",
  "connectUrl": "http://localhost:9222",
  "ignoreHttpsErrors": true
}
```

Rules:

- `command` is required. `mode` defaults to `headless` and accepts `headless`, `headed`, or `connect`.
- `connectUrl` is valid only with `mode: "connect"`; `ignoreHttpsErrors` is valid only with managed `headless`/`headed` modes.
- Accepted command grammar: `open <url>`, `snapshot [-i]`, `click <@ref>`, `fill <@ref> <text>`, `type <@ref> <text>`, `select <@ref> <value>`, `press <key>`, `scroll <up|down|left|right> [px]`, `get title|url|text [@ref]`, `wait <@ref|ms>`, `screenshot [--full]`, `close`.
- Refs accept `@e12` or `e12`; snapshots rewrite `[ref=e12]` to `@e12` for follow-up commands.
- Browser calls are serialized, use page name `main`, run `dev-browser` directly without shell, and never call global `dev-browser stop`.
- Non-zero `dev-browser` exits return recoverable tool failure content. Missing CLI reports install instructions. Timeout, cancellation, and output caps terminate the child process tree.
- Screenshots return `Screenshot saved: <path>` text only; magi-code does not inline image bytes in this first pass.

Transport examples:

```json
{ "command": "open https://localhost:3000", "mode": "headed", "ignoreHttpsErrors": true }
```

```json
{ "command": "snapshot -i", "mode": "connect", "connectUrl": "http://localhost:9222" }
```

`fffind` discovers paths without reading file contents:

```json
{ "query": "lib", "kind": "mixed", "path": "src", "limit": 20, "offset": 0 }
```

Rules:

- `query` is required, trimmed, and limited to 512 characters.
- `kind` defaults to `files`; `directories` results end with `/` in output, and `mixed` can return both files and directories.
- `limit` defaults to 50 and is capped at 200; `offset` supports pagination.
- `path` is optional and must resolve to an existing directory under cwd. Output stays cwd-relative and slash-normalized.
- `fffind` is read-only, implemented as local bounded Rust path search, and does not replace `ffgrep` content search.

`ffgrep` searches file contents:

```json
{ "pattern": "fn run", "path": "src", "limit": 20, "context": 2 }
```

- `ffgrep` tries `rg` first. If `rg` cannot spawn or run, it uses the bounded Rust regex walker.
- Output remains newline-separated `path:line:content`, with cwd-relative slash-normalized paths when results are under runtime cwd, a hard visible `limit` after context expansion, and a 64 KiB provider-visible output byte cap.
- Result ordering follows the active backend (`rg` or Rust fallback) and should not be treated as a stable API across backends.
- Metadata includes `engine`; success reports `rg` or `rust`.

`edit` replaces exact UTF-8 text and stays ambiguity-safe by default:

```json
{ "path": "README.md", "edits": [{ "oldText": "old", "newText": "new" }] }
```

Rules:

- Omitted or `false` `allow_multiple_matches` rejects an `oldText` that appears more than once and writes nothing.
- `allow_multiple_matches: true` replaces every non-overlapping literal occurrence found in the original file content.
- Replacements are not regexes, globs, case-insensitive matches, or recursive replacements against generated text.

```json
{
  "path": "README.md",
  "allow_multiple_matches": true,
  "edits": [{ "oldText": "old", "newText": "new" }]
}
```

`hash_edit` applies hashline patches anchored to read tags:

```json
{ "input": "[README.md#A1B2]\nSWAP 10.=10:\n+new line" }
```

Rules:

- Each file section starts `[PATH#TAG]`; `TAG` must come from latest current-session hashline `read` output or previous successful `hash_edit` response.
- Supported ops: `SWAP`, `SWAP.BLK`, `DEL`, `DEL.BLK`, `INS.PRE`, `INS.POST`, `INS.BLK.POST`, `INS.HEAD`, `INS.TAIL`, `MV`, and `REM`.
- Body-taking ops end with `:` and accept only `+TEXT` rows. Literal leading plus/minus content still needs the body prefix: `++value`, `+- item`.
- Stale tag or surprising result: re-read file, then reissue patch with fresh tag/line anchors.
- `hash_edit` does not create new files; use `write` for creation. Legacy `edit` remains available for exact-match replacements.

`view_image` uses explicit vision settings; configure a provider/model before use:

```json
{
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
```

Rules:

- `path` must be absolute and end in `png`, `jpg`, `jpeg`, `gif`, or `webp`.
- `prompt` is required and should name exact visual details to inspect.
- Image bytes go to configured vision model only; active chat model is not reused as fallback.
- `tools.view_image.max_image_bytes` bounds payload size.

Safety boundaries:

- Tool calls and effects are represented in the session transcript.
- Relative paths are resolved from the active working directory and cannot escape it. `read`, `edit`, `write`, `ffgrep`, `fffind`, `bash`, and `parallel_subagents` allow absolute paths by default; each can opt out with `tools.<tool>.absolute_paths: false` to require cwd-bounded absolute-path behavior.
- `bash` / `shell` allows shell expansion by default. Set `tools.bash.shell_expansion: false` to reject `$`, `~`, backticks, `{`, and `}` in bash commands during preflight.
- `read`, `ffgrep`, and `fffind` are read-only.
- `edit`, `hash_edit`, and `write` reject final symlink mutation targets and enforce size/count limits. `edit` also rejects overlapping replacement ranges before writing. `hash_edit` validates all sections before mutation when semantic/path checks fail, rejects unanchored or unseen-line hunks, and guards `REM` to regular files only.
- Cwd/root checks reduce accidental escapes and common symlink escapes, but they are not a full TOCTOU-safe sandbox against a malicious concurrent local process racing the filesystem.
- `bash` / `shell` runs through the host shell and is not an OS sandbox.
- `skill` resolves names only against the already-discovered skill list; absolute paths, traversal, directories, symlink escapes, non-UTF-8 files, and files over 1 MiB are rejected.
- `browser` uses `Command::new("dev-browser")` directly, never a shell. Provider text is parsed by strict grammar and every generated JavaScript string literal is JSON-quoted. Temporary scripts live in a unique OS temp directory and are removed after each call. Browser sessions are named per `ToolRuntime`, cloned runtimes share serialized state, and `close` only closes page `main` for that named session.
- `web_search` and `code_search` use direct EXA REST only, require `EXA_API_KEY` in the process environment, do not use `MC_API_KEY`/`OPENAI_API_KEY`, do not read EXA keys from settings/auth files, and have no MCP or `fetch_content` fallback.
- Search and browser outputs are bounded: `ffgrep` content output is capped at 64 KiB, browser stdout is capped at 64 KiB, browser stderr at 16 KiB with a 60s timeout, EXA connect timeout 5s, request timeout 20s, web inline content 2,000 chars/source and 8,000 chars/query, code context up to `maxTokens * 4` chars (clamped 4,000–40,000), and EXA provider-visible tool output 48 KiB with explicit `[truncated]` markers.
- Visible tool output generally follows tool result content, except successful `skill` calls omit loaded bodies, `parallel_subagents` display only safe aggregate summaries, and opt-in provider-visible tool output compression can summarize recognized `bash` outputs only for the next provider request. Local/session raw `ToolResult` preservation remains unchanged. Do not ask tools to read or print secrets unless you accept those secrets appearing in terminal output and session artifacts.
- File mutations are coordinated by per-file mutation locks.

## Provider-visible tool output compression

`tools.output_compression.enabled` defaults to `false`. When enabled, recognized `bash` commands send deterministic curated summaries to the provider while local display and JSONL session tool results keep raw output. Current rules cover `git status`, `git diff`, `cargo check`, and `cargo test`; non-`bash`, unrecognized, and compound shell commands pass through unchanged. See [Tool output compression](tool-output-compression.md) for rule format, examples, and extension guidance.

## Related docs

- [Tool output compression](tool-output-compression.md)
- [Tool-call bash hooks](tool-call-hooks.md)
- [Parallel subagents](parallel-subagents.md)

---

[Back to feature docs](README.md) · [Back to repository README](../../README.md)
