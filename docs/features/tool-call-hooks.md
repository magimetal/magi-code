# Tool-call bash hooks

[Feature docs index](README.md) · [Repository README](../../README.md)

## Purpose

Run optional local before/after shell hooks around built-in tool calls for auditing, policy gates, notifications, or trusted validation.

## Details

Hooks are optional local shell commands that run immediately before or after built-in tool calls. Use them for local auditing, policy gates, notifications, or trusted validation that should stay outside provider prompts.

Hook facts:

- Disabled by default. No hook process starts unless `hooks.enabled` is `true` and at least one matching hook is configured.
- Successful hook visibility in Mission Control is separate and off by default. Set `hooks.show_in_tui: true` to show running/success/failure hook rows in the TUI activity tree; this does not enable hooks by itself.
- Hooks wrap built-in tools only: `read`, `bash`/`shell`, `edit`, `write`, `ffgrep`, `skill`, `parallel_subagents`, `web_search`, and `code_search`.
- Each hook receives one JSON payload on stdin and runs in the active agent cwd. For subagent child tool calls, inherited hooks run in the child task cwd, not the parent cwd.
- Hook stdout/stderr is local diagnostic material only. It is not sent to providers and cannot rewrite tool arguments or results.
- Hook execution is separate from the provider-callable `bash` tool, so hooks do not recurse through tool calls.
- Hook diagnostics and hook lifecycle records are recorded as local-only session events. They are excluded from provider replay. A blocked tool result is still returned to the assistant, but with a sanitized message only.
- Successful hook lifecycle records persist to active session JSONL as `hook_lifecycle` events even when `hooks.show_in_tui` is `false`; that setting controls live TUI rows only.
- `parallel_subagents` is wrapped as one top-level parent tool call. Parent hooks can match `parallel_subagents`. Child subagent tool calls automatically inherit the parent hook configuration when hooks are enabled and non-inert; child hook lifecycle/diagnostic records persist only in child session JSONL under `sessions/subagents/` and are excluded from parent provider replay and parent `parallel_subagents` results.

## Quick start

Add this to `~/.mc/settings.json`:

```json
{
  "hooks": {
    "enabled": true,
    "show_in_tui": true,
    "payload": "redacted",
    "failure_policy": "warn",
    "before_tool": [
      {
        "label": "audit-before",
        "command": "./scripts/magi-hooks/audit-before.sh"
      }
    ],
    "after_tool": [
      {
        "label": "audit-after",
        "command": "./scripts/magi-hooks/audit-after.sh",
        "failure_policy": "ignore"
      }
    ]
  }
}
```

Create scripts in the repository where you launch `magi-code`:

```sh
mkdir -p scripts/magi-hooks
cat > scripts/magi-hooks/audit-before.sh <<'SH'
#!/usr/bin/env bash
set -euo pipefail
mkdir -p .magi-hooks
cat >> .magi-hooks/tool-hooks.jsonl
printf '\n' >> .magi-hooks/tool-hooks.jsonl
SH
chmod +x scripts/magi-hooks/audit-before.sh

cat > scripts/magi-hooks/audit-after.sh <<'SH'
#!/usr/bin/env bash
set -euo pipefail
mkdir -p .magi-hooks
cat >> .magi-hooks/tool-hooks.jsonl
printf '\n' >> .magi-hooks/tool-hooks.jsonl
SH
chmod +x scripts/magi-hooks/audit-after.sh
```

Configured hook command strings must pass magi-code's conservative preflight. Prefer script paths like `./scripts/magi-hooks/audit-before.sh` over inline shell.

### Configuration schema

Global settings under `hooks`:

| Field | Type | Default | Bounds / values | Meaning |
| --- | --- | --- | --- | --- |
| `enabled` | boolean | `false` | `true` or `false` | Master switch. `false` makes hooks inert. |
| `show_in_tui` | boolean | `false` | `true` or `false` | Display-only Mission Control opt-in. Shows matching hook start/success/failure activity rows when hooks are enabled; does not enable hook execution. |
| `payload` | string | `"redacted"` | `"redacted"`, `"full"` | Default payload mode for hooks. |
| `timeout_seconds` | integer | `5` | `1` to `60` | Per-hook process timeout. Timeout is hook failure. |
| `stdout_max_bytes` | integer | `8192` | `1` to `65536` | Max captured stdout bytes. Exceeding cap is hook failure; output is suppressed in diagnostics. |
| `stderr_max_bytes` | integer | `8192` | `1` to `65536` | Max captured stderr bytes. Exceeding cap is hook failure; output is suppressed in diagnostics. |
| `failure_policy` | string | `"warn"` | `"ignore"`, `"warn"`, `"block"`, `"fail"` | Default handling for hook failures. `block` is valid only for `before_tool`. |
| `before_tool` | array | `[]` | hook definitions | Hooks run before matching tool dispatch. |
| `after_tool` | array | `[]` | hook definitions | Hooks run after matching tool dispatch. `failure_policy: "block"` is rejected here. |

Hook definition fields inside `before_tool` or `after_tool`:

| Field | Type | Default | Meaning |
| --- | --- | --- | --- |
| `label` | string | `"hook"` | Local diagnostic label. Empty labels become `"hook"`. |
| `command` | string | required | Shell command to run after safety preflight. |
| `payload` | string | global `hooks.payload` | Override payload mode for this hook. |
| `failure_policy` | string | global `hooks.failure_policy` | Override failure policy for this hook. `block` only works in `before_tool`. |
| `timeout_seconds` | integer | global `hooks.timeout_seconds` | Override timeout, `1` to `60`. |
| `stdout_max_bytes` | integer | global `hooks.stdout_max_bytes` | Override stdout cap, `1` to `65536`. |
| `stderr_max_bytes` | integer | global `hooks.stderr_max_bytes` | Override stderr cap, `1` to `65536`. |
| `include_tools` | string array | `[]` | If non-empty, hook runs only for exact tool names listed. Prefer canonical tool names: `read`, `bash`, `edit`, `write`, `ffgrep`, `skill`, `parallel_subagents`, `web_search`, `code_search`. |
| `exclude_tools` | string array | `[]` | Hook does not run for exact tool names listed. Applied after `include_tools`. |

Hard runtime limit: stdin JSON payload is capped at 1 MiB. If serialized hook input exceeds that cap, the hook fails before spawning.

Complete example:

```json
{
  "hooks": {
    "enabled": true,
    "show_in_tui": true,
    "payload": "redacted",
    "timeout_seconds": 5,
    "stdout_max_bytes": 8192,
    "stderr_max_bytes": 8192,
    "failure_policy": "warn",
    "before_tool": [
      {
        "label": "audit-before",
        "command": "./scripts/magi-hooks/audit-jsonl.sh",
        "include_tools": ["bash", "write", "edit"]
      },
      {
        "label": "block-dangerous-bash",
        "command": "./scripts/magi-hooks/block-dangerous-bash.sh",
        "payload": "full",
        "failure_policy": "block",
        "include_tools": ["bash"]
      }
    ],
    "after_tool": [
      {
        "label": "after-log",
        "command": "./scripts/magi-hooks/after-log.sh",
        "failure_policy": "ignore",
        "exclude_tools": ["read", "ffgrep"]
      }
    ]
  }
}
```

### Lifecycle

For each provider-requested built-in tool call:

1. magi-code records the tool call in the session.
2. Matching `before_tool` hooks run in array order. Each matching hook writes sanitized local-only `hook_lifecycle` `started` and terminal (`success` or `failed`) records when sessions are enabled.
3. If all before hooks continue, target tool runs.
4. magi-code records the tool result in the session.
5. Matching `after_tool` hooks run in array order with both request and result payload fields. Each matching hook writes sanitized `hook_lifecycle` records after the tool result.
6. Hook warnings are displayed locally and recorded as local-only `hook_diagnostic` session events.
7. Provider continuation receives the normal tool result, or a sanitized blocked-tool result if a before hook blocked the tool.

Session JSONL success order is `tool_call` → before-hook `hook_lifecycle` started/terminal → `tool_result` → after-hook `hook_lifecycle` started/terminal. Lifecycle persistence is best-effort local telemetry and never becomes provider-visible output. Inherited subagent hook records are written to the child session JSONL, not the parent session JSONL.

`hook_lifecycle` payloads use an allowlist: `phase`, `label`, `target_tool`, `status`, `policy`, `category`, `target_ran`, `tool_call_id`, `activity_id`, `hook_index`, `elapsed_ms`, and `message`. They never store hook command text, hook stdin JSON, stdout, stderr, tool arguments, tool results, environment values, credentials, auth codes, bearer headers, or account ids.

Hook failure categories are `exit`, `timeout`, `runner`, `stdin`, and `output-limit`.

### Mission Control visibility

`hooks.show_in_tui` is an opt-in display setting for `magi-code --tui`:

```json
{
  "hooks": {
    "enabled": true,
    "show_in_tui": true,
    "before_tool": [
      { "label": "audit", "command": "./scripts/magi-hooks/audit-jsonl.sh" }
    ]
  }
}
```

When enabled, matching hooks appear live as child rows under the related tool activity with phase, label, target tool, running/success/failure status, and failure category/policy when relevant. Successful live hook rows do not create `hook_diagnostic` session JSONL and are not provider-visible. Inherited subagent hook rows may appear under the child task/tool activity; this is local Mission Control activity only and is not parent provider replay or parent tool-result material. If `hooks.enabled` is `false`, `show_in_tui` alone does nothing.

Persisted `hook_lifecycle` history is independent of `hooks.show_in_tui`: resumed Mission Control session history displays recorded hook rows from JSONL without rerunning hook commands.

### Payloads

Every hook receives one JSON object on stdin.

Before payload shape:

```json
{
  "phase": "before_tool",
  "hook": { "label": "audit-before" },
  "tool": { "name": "bash", "call_id": "call_abc123" },
  "cwd": "/Users/example/project",
  "payload_mode": "redacted",
  "request": {
    "command": {
      "redacted": true,
      "kind": "command",
      "bytes": 42
    },
    "timeout": 30
  }
}
```

After payload shape:

```json
{
  "phase": "after_tool",
  "hook": { "label": "after-log" },
  "tool": { "name": "write", "call_id": "call_def456" },
  "cwd": "/Users/example/project",
  "payload_mode": "redacted",
  "request": {
    "path": "notes.txt",
    "content": {
      "redacted": true,
      "kind": "content",
      "bytes": 20
    }
  },
  "result": {
    "tool_name": "write",
    "success": true,
    "content": "<redacted:tool-output>",
    "metadata": {
      "path": "notes.txt"
    }
  }
}
```

`payload: "redacted"` summarizes or removes sensitive material before the hook sees it:

- command bodies: `command`, `cmd`
- file/edit contents: `content`, `oldText`, `old_text`, `newText`, `new_text`
- captured output: `stdout`, `stderr`, `output`
- credential-shaped keys: API keys, tokens, bearer/OAuth values, auth codes, account ids, and similar fields
- credential-shaped substrings inside strings

`payload: "full"` sends original tool request JSON and full tool result JSON to the hook process. Use it only for trusted local scripts because it can expose command bodies, file contents, tool output, and secrets already present in tool inputs/results.

Full before payload example for trusted validation:

```json
{
  "phase": "before_tool",
  "hook": { "label": "trusted-write-validator" },
  "tool": { "name": "write", "call_id": "call_xyz789" },
  "cwd": "/Users/example/project",
  "payload_mode": "full",
  "request": {
    "path": "src/generated.rs",
    "content": "pub fn generated() -> &'static str { \"ok\" }"
  }
}
```

### Failure policies

| Policy | Before hook failure | After hook failure |
| --- | --- | --- |
| `ignore` | Continue silently. | Continue silently. |
| `warn` | Continue and show sanitized local warning. Default. | Continue and show sanitized local warning. Default. |
| `block` | Prevent target tool. Assistant receives sanitized blocked result. | Not allowed. `after_tool` cannot block because target already ran; config using it is rejected. |
| `fail` | Stop the turn before target tool runs. | Preserve original tool result locally, then fail the turn before provider continuation. |

A hook failure means non-zero exit, timeout, runner/preflight error, stdin write error, or stdout/stderr exceeding configured capture limits.

### Command safety and cwd

Hook commands run through the platform shell with cwd set to the agent cwd:

- Unix-like hosts: `/bin/bash -lc <command>`
- Windows hosts: PowerShell (`pwsh` or `powershell.exe`) when available

Before spawning, magi-code rejects hook command strings containing shell expansion characters that make cwd-scoping ambiguous:

```text
$  ~  `  {  }
```

It also rejects `cd`, parent-directory path components such as `..`, and absolute paths when `tools.bash.absolute_paths` is `false`. With the default `tools.bash.absolute_paths: true`, absolute hook command paths may pass preflight, but script paths inside the repository are easier to review and move across machines.

Safe command examples:

```text
./scripts/magi-hooks/audit-jsonl.sh
./scripts/magi-hooks/block-dangerous-bash.sh
scripts/magi-hooks/after-log.sh
```

Rejected command examples:

```text
echo "$PWD"
cd scripts && ./hook.sh
../hooks/audit.sh
~/hooks/audit.sh
./scripts/{audit,notify}.sh
```

Put complex logic inside scripts. The script body may use normal shell features; the restriction applies to the configured hook command string.

Hooks are configured as shell command strings, not as a special script language. The command string runs through the host shell after preflight. Shell scripts are common but not required; Python works when invoked by a preflight-safe shell command.

Python command examples:

```text
python3 scripts/magi-hooks/audit.py
./scripts/magi-hooks/audit.py
```

For the executable form, put a shebang at the top of the script and mark it executable:

```python
#!/usr/bin/env python3
import json
import pathlib
import sys

payload = json.load(sys.stdin)
pathlib.Path(".magi-hooks").mkdir(exist_ok=True)
with open(".magi-hooks/python-hooks.jsonl", "a", encoding="utf-8") as handle:
    handle.write(json.dumps({"phase": payload["phase"], "tool": payload["tool"]["name"]}) + "\n")
```

Configured command preflight still applies to the command string (`python3 scripts/magi-hooks/audit.py` or `./scripts/magi-hooks/audit.py`). Put complex logic inside the Python or shell script, not in the configured command.

### Script examples

Audit every hook payload to local JSONL:

```sh
#!/usr/bin/env bash
set -euo pipefail
mkdir -p .magi-hooks
cat >> .magi-hooks/tool-hooks.jsonl
printf '\n' >> .magi-hooks/tool-hooks.jsonl
```

Before gate for dangerous bash commands. Configure this hook with `payload: "full"`, `failure_policy: "block"`, and `include_tools: ["bash"]`:

```sh
#!/usr/bin/env bash
set -euo pipefail
payload=$(cat)
command=$(printf '%s' "$payload" | jq -r '.request.command // ""')
case "$command" in
  *"git push --force"*|*"rm -rf"*|*"curl "*"| sh"*)
    printf 'blocked dangerous command pattern\n' >&2
    exit 42
    ;;
esac
```

After log or notification. Configure as `after_tool` with `failure_policy: "ignore"` so notification issues never change tool behavior:

```sh
#!/usr/bin/env bash
set -euo pipefail
payload=$(cat)
mkdir -p .magi-hooks
tool=$(printf '%s' "$payload" | jq -r '.tool.name')
success=$(printf '%s' "$payload" | jq -r '.result.success // "n/a"')
printf '%s tool=%s success=%s\n' "$(date -u +%FT%TZ)" "$tool" "$success" >> .magi-hooks/after.log
```

Trusted full-payload write validator. Configure with `payload: "full"`, `failure_policy: "block"`, and `include_tools: ["write"]`:

```sh
#!/usr/bin/env bash
set -euo pipefail
payload=$(cat)
path=$(printf '%s' "$payload" | jq -r '.request.path // ""')
content=$(printf '%s' "$payload" | jq -r '.request.content // ""')
case "$path" in
  *.pem|*.key|.env|*/.env)
    printf 'refusing write to secret-like path\n' >&2
    exit 10
    ;;
esac
if printf '%s' "$content" | grep -Eq 'sk-[A-Za-z0-9_-]{16,}|Authorization: Bearer '; then
  printf 'refusing credential-like content\n' >&2
  exit 11
fi
```

Include/exclude tools example:

```json
{
  "hooks": {
    "enabled": true,
    "before_tool": [
      {
        "label": "mutating-tools-only",
        "command": "./scripts/magi-hooks/mutation-gate.sh",
        "include_tools": ["write", "edit", "bash"]
      }
    ],
    "after_tool": [
      {
        "label": "everything-except-noisy-readers",
        "command": "./scripts/magi-hooks/after-summary.sh",
        "exclude_tools": ["read", "ffgrep"]
      }
    ]
  }
}
```

### Privacy and sessions

- Redacted mode is default because hook payloads can contain command bodies, file contents, and tool output.
- Full mode is local only, but local scripts can write, print, forward, or leak what they receive. Use full mode only with scripts you control.
- Hook diagnostics are sanitized before terminal display and before session persistence.
- Hook stdout/stderr contents are not shown in diagnostics; failures report status/category with stdout/stderr suppressed.
- Session JSONL may include local-only `hook_diagnostic` events for warnings/failures and `hook_lifecycle` events for sanitized start/success/failure history. They are not replayed to providers during session continuation and are excluded from context/cache material.
- Replayed Mission Control history reads persisted hook lifecycle rows from JSONL and does not rerun hook commands.
- A `before_tool` block creates a provider-visible tool result saying the tool was blocked by local hook policy. Hook label and detailed script output are redacted from that result.
- Inherited subagent hook internals stay in child session JSONL. Parent `parallel_subagents` output and parent provider continuation receive only child task summaries and sanitized hook-policy failure text.
- Subagents may run concurrently, so inherited hook commands may also run concurrently in different child cwd values. Hook scripts that touch shared external files, sockets, or services must provide their own locking.

### Troubleshooting hooks

| Symptom | Likely cause | Fix |
| --- | --- | --- |
| Hook never runs | `hooks.enabled` is `false`, arrays are empty, or filters do not match tool name. | Enable hooks and check exact names in `include_tools` / `exclude_tools`. |
| Hooks run but no successful live rows appear in Mission Control | `hooks.show_in_tui` is `false`, Mission Control is not active, or no matching hook ran. Session `hook_lifecycle` records still persist when hooks run and sessions are enabled. | Set `"show_in_tui": true` under `hooks` for live rows, keep `hooks.enabled: true`, and run `magi-code --tui`. |
| Settings fail to load with `block` error | `after_tool` hook inherits or sets `failure_policy: "block"`. | Set that after hook to `ignore`, `warn`, or `fail`. |
| Command rejected before spawn | Command string contains `$`, `~`, backticks, `{}`, `cd`, `..`, or disallowed absolute path. | Move logic into a script and configure a simple script path. |
| Hook times out | Script exceeds `timeout_seconds` or waits for interactive input. | Read stdin once, avoid prompts, increase timeout up to `60`. |
| Hook fails with `stdin` | Full payload exceeded 1 MiB or child closed stdin early. | Use redacted mode, narrow `include_tools`, or make script drain stdin. |
| Hook fails with `output-limit` | Script printed more than stdout/stderr caps. | Write large logs to files; keep stdout/stderr short; raise cap up to `65536`. |
| Script cannot find files | Hooks run in the active agent cwd. Inherited subagent hooks run in the child task cwd. | Use paths relative to the task cwd, or reviewed absolute paths when policy permits. |
| Script sees redacted content | Default payload mode is `redacted`. | Use per-hook `payload: "full"` only for trusted validators. |
| Assistant did not see hook warning | Hook diagnostics are local-only. | Inspect terminal/TUI transcript or session JSONL; use block/fail policy when provider-visible behavior must change. |

---

[Back to feature docs](README.md) · [Back to repository README](../../README.md)
