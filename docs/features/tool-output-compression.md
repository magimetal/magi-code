# Tool output compression

[Feature docs index](README.md) · [Repository README](../../README.md)

## Purpose

Reduce provider-visible tokens for high-volume tool results with deterministic summaries while preserving raw local/session tool output.

## Enable

Disabled by default. Opt in through `~/.magi-code/settings.json`:

```json
{
  "tools": {
    "output_compression": { "enabled": true }
  }
}
```

No slash command, shell proxy, RTK dependency, or per-rule setting exists for this feature.

## Scope

| Surface | Behavior |
| --- | --- |
| Provider continuation payload | Curated summary for recognized `bash` commands and the dispatch alias `shell` when enabled. |
| Local terminal/TUI output | Original raw `ToolResult` remains displayed through existing output paths. |
| JSONL sessions | Original raw `ToolResult` is recorded before provider compression. |
| Hooks | Hook payloads and diagnostics use normal raw tool result behavior; compression does not change hook policy. |
| Other tools | Pass through unchanged by compression. A separate failed empty `grep`/`ffgrep` diagnostic path may expose existing stderr/stdout text; it is not compression. |
| Unrecognized commands and unsupported output forms | Pass through unchanged. |
| Compound shell commands | Pass through unchanged for any literal pipeline (`|`) or unsafe operators (`&&`, `||`, `;`, background `&`, file redirects, `<`, `$()`, backticks, newline, carriage return). Exact fd redirects `2>&1` / `1>&2` remain supported; they are the only supported compound shell form. |
| Shell quoting, escaping, expansion, and glob syntax | Pass through unchanged. Single/double quotes, backslash escapes, parameter/command/brace/tilde expansion, glob metacharacters (`*`, `?`, `[`, `]`), and other uncertain shell syntax are never token-classified. |

Compression changes what the next provider request sees. It does not mutate tool execution result, success flag, local transcript, or session artifact already storing/displaying raw output.

The failed empty `grep`/`ffgrep` diagnostic normalization above is an older provider-diagnostic exception: when a search fails with empty `ToolResult.content`, its captured non-empty stderr (or stdout) can be returned so the provider sees the error. This path is separate from curated compression and remains unchanged.

## Supported first-slice rules

| Rule id | Recognized commands | Summary content |
| --- | --- | --- |
| `bash.git_status` | `git status` or `git --no-pager status` with `--short`, `--porcelain`, `--porcelain=v1`, or `-sb`; `--branch` may accompany one of these forms | Changed-file count, untracked count, branch/ahead-behind line when present, first capped status lines. Bare long-form status and `--branch` alone pass through. |
| `bash.git_diff` | `git diff ...`, `git --no-pager diff ...`, or exactly one of `git -C <path> diff ...`, `git -C <path> --no-pager diff ...`, and `git --no-pager -C <path> diff ...`, with one unquoted cwd token using only ASCII letters, digits, `/`, `.`, `_`, or `-` and not starting with `-`, plus supported patch-shaped output | Files touched from `diff --git`, hunk count, insertion/deletion counts, first capped file list, capped stat lines when present. An empty normal diff is safe to summarize as zero files only when its command form is supported. |
| `bash.git_log` | `git log ... --oneline ...` or `git --no-pager log ... --oneline ...` without patch/stat/graph, decoration/parent/child, or output-format overrides | Non-empty commit line count and first 15 oneline subjects. Every non-empty output line must have an oneline commit-hash shape; otherwise the raw result passes through. |
| `bash.cargo_check` | Human-readable `cargo check ...` or strict `cargo +<toolchain> check ...` without machine-readable or informational/output-shaping flags | Exit code, warning/error counts, compiler error codes, final cargo status, first capped diagnostics. The toolchain token is one `+` plus only ASCII letters, digits, `.`, `_`, or `-`. |
| `bash.cargo_test` | Human-readable `cargo test ...` or strict `cargo +<toolchain> test ...` without machine-readable output flags, libtest `--list`/`--format` output-shaping flags (split or equal forms, including after `--`), or `--nocapture`/`--show-output`/`--no-capture` | Exit code, warning/error counts, compiler error codes, `test result:` lines, failing test names, first capped failure/panic context. |

`bash` and `shell` use the same curated rule ids. The provider header reports the actual dispatch name (`bash` or `shell`).

Cargo `-h`, `--help`, `--timings` (including equal forms), `--future-incompat-report`, and `--color=always` / split `--color always` pass through unchanged for both check and test, including after `--`. Existing machine formats and the test output controls above also pass through unchanged. Normal `--color=auto` and `--color=never` remain compressible.

Git cwd qualification accepts only the three prefix orders in the table. The path must be one unquoted non-empty token using only ASCII letters, digits, `/`, `.`, `_`, or `-`, and must not begin with `-`; quoted, spaced, escaped, expanded, globbed, attached-`-C`, repeated-`-C`, or otherwise uncertain forms pass through. Git diff option checks stop at the first exact `--`: incompatible output and global options before it pass through, while tokens after it are pathspecs even when they look like `--name-only`, `--no-pager`, or `-C...`. No cwd-qualified status or log rule is added.

Recognition uses conservative whitespace tokenization plus a shell-syntax preflight. Commands containing quotes, backslash escapes, parameter/command/brace/tilde expansion, glob syntax, or other uncertain shell syntax pass through unchanged. Exact `2>&1` and `1>&2` fd redirect tokens are ignored for base command classification. Any literal pipe (`|`) passes through unchanged. If classification or output validation is uncertain, magi-code sends original output to provider.

All Git rules pass through the exact raw `result.content` whenever captured stderr is non-empty, preserving Git errors and warnings. A nonzero exit code alone does not disable `bash.git_diff`: a validated patch with empty stderr, such as `git diff --exit-code` or a supported cwd-qualified equivalent, remains compressible.

## Provider-visible format

When compression applies, provider receives deterministic text:

```text
[tool_output_compression]
tool: bash
rule: bash.cargo_check
command: cargo check --all-targets
success: false
exit_code: 101
raw_stdout_bytes: 0
raw_stderr_bytes: 34812
stdout_truncated: false
stderr_truncated: false
compression: curated

exit_code: 101
warnings: 1
errors: 2
compiler_error_codes: E0425
final_status: error: could not compile `demo`
diagnostics:
- error[E0425]: cannot find value `x` in this scope
- warning: unused import: `Foo`
- error: could not compile `demo`
```

Header fields preserve operational context:

| Field | Meaning |
| --- | --- |
| `tool` | Actual dispatch name; `bash` or its `shell` alias when compression applies. |
| `rule` | Curated rule id used to summarize output. |
| `command` | Original trimmed command text from tool call arguments. |
| `success` | Original tool success flag. |
| `exit_code` | Bash process exit code, or `null` when unavailable. |
| `raw_stdout_bytes` / `raw_stderr_bytes` | Byte counts from raw captured streams. |
| `stdout_truncated` / `stderr_truncated` | Raw stream truncation flags from bash metadata. |
| `compression` | Constant marker: `curated`. |

## Examples

### `git status --short --branch`

Raw stdout:

```text
## main...origin/main [ahead 1]
 M src/lib.rs
?? notes.md
```

Provider-visible summary:

```text
[tool_output_compression]
tool: bash
rule: bash.git_status
command: git status --short --branch
success: true
exit_code: 0
raw_stdout_bytes: 61
raw_stderr_bytes: 0
stdout_truncated: false
stderr_truncated: false
compression: curated

changed_files: 2
untracked_files: 1
branch: ## main...origin/main [ahead 1]
status_lines:
-  M src/lib.rs
- ?? notes.md
```

### `git diff -- src/lib.rs`

Summary counts files, hunks, insertions, deletions, and first capped files/stat lines. It does not attempt semantic diff interpretation.

`git --no-pager diff` is recognized the same way. A strict cwd-qualified form such as `git -C ./repo --no-pager diff -- src/lib.rs` is also recognized; `git --no-pager -C ./repo diff` uses the other accepted global-option order. Git diff validation stops at the first exact `--`, so option-looking filenames after it do not disable patch compression. Any pipeline such as `git diff | cat` passes through unchanged, regardless of its filter, because the classifier does not attempt to prove that a pipeline preserves output shape.

### `git log --oneline -20`

Provider-visible summary counts non-empty oneline commit records and includes the first 15 entries under `subjects:`. Non-oneline forms such as `git log -5`, `git log --pretty=oneline`, `git log --oneline --stat`, `git log --oneline --decorate=full`, and parent/child forms pass through unchanged.

### Passthrough example: `cargo +nightly-2025-01-01 test -- --no-capture`

This command is a passthrough example, not a compressed example. Strictly valid toolchain-qualified check/test commands use the same human-readable summaries as their unqualified forms. Help, timing, future-incompatibility, always-color, machine-format, list/format, and test-output-control forms pass through exactly so their output shape is preserved. A command such as `cargo +stable build`, a malformed `+toolchain`, or a qualified command with uncertain syntax also passes through.

### `cargo test tool_output_compression`

Summary keeps failing test names and first panic/failure lines so provider can continue debugging without receiving entire test logs.

## Developer extension process

Implementation lives at the provider-visible boundary:

| File | Role |
| --- | --- |
| `src/config/settings.rs` | Defines the `ToolOutputCompressionSettings` setting and its default-disabled serde/schema behavior. |
| `src/tools/runtime.rs` | Stores the setting in `ToolRuntime` and exposes the crate-private accessor used by the lifecycle boundary. |
| `src/agent/tool_lifecycle.rs` | Records raw `ToolResult` to session, then builds provider output with compression setting before `ProviderToolResult`. |
| `src/agent/tool_output_compression.rs` | Pure classifier and summarizers for curated bash/shell rules. |
| `config/example.settings.json` | Shows default-disabled setting. |

To add rule:

1. Add conservative classifier branch in `classify_bash_command`.
2. Reject compound shell operators unless rule explicitly handles them safely.
3. Summarize only existing `ToolResult.metadata` / `ToolResult.content`; never re-run command.
4. Keep output deterministic: stable field order, fixed caps, no timestamps unless already in raw output and useful.
5. Add unit tests for disabled passthrough, non-match passthrough, matched summary, and compound-command passthrough.
6. Update this doc and [Tools and safety model](tools-and-safety.md) if provider-visible behavior changes.

## Limitations

- No arbitrary shell-output compression.
- No curated compression for `read`, `grep`, `hash_edit`, `write`, `subagents`, `web_search`, or `code_search`. Failed empty `grep`/`ffgrep` results still have the separate diagnostic normalization described above.
- No token-ratio guarantee; summaries reduce common noisy outputs but preserve correctness by passing through when unrecognized or structurally incompatible.
- No shell parsing beyond conservative token/operator checks. Exact fd redirects `2>&1` / `1>&2` are the only supported compound shell forms; commands containing quotes, escapes, parameter/command/brace/tilde expansions, glob syntax, or other uncertain shell syntax pass through unchanged, and every literal pipeline passes through unchanged.
- Git rules are intentionally narrow: status requires an explicit short/porcelain form; diff requires supported patch-shaped output and passes through output-formatting/indicator and global options before the first exact `--`, while tokens after `--` are treated as pathspecs; cwd-qualified diff accepts only the three strict `-C <path>` prefix orders with one conservative path token; log requires plain oneline output with no patch/stat/graph, decoration, parent/child, or format override. Qualified status/log forms are not recognized.
- Cargo machine-readable message formats, `-h`/`--help`, `--timings` and equal forms, `--future-incompat-report`, `--color=always` and split `--color always`, libtest `--list`, every libtest `--format` form (split/equal, including after `--`), and test output controls (`--nocapture`, `--show-output`, `--no-capture`, including after `--`) pass through unchanged. Strict toolchain qualification is limited to `cargo +<toolchain> check/test` with the documented ASCII token grammar.
- No per-rule settings or user-editable caps.
- Raw output can still be large in local display/session artifacts because preservation is intentional.

## Related docs

- [Configuration](configuration.md)
- [Tools and safety model](tools-and-safety.md)
- [Sessions, context, and cache](sessions-context-cache.md)

---

[Back to feature docs](README.md) · [Back to repository README](../../README.md)
