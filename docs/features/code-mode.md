# Code Mode

Code Mode runs synchronous JavaScript that calls existing tools and returns selected results. Use it for repeated reads, filtering, comparisons, or edits with mechanical steps. Use direct tools for one-shot work or when model reasoning must happen between steps.

## Configuration

Code Mode is enabled by default. Configure it through `/settings` → **Control tools and access → Code Mode**, with resource budgets under **Advanced Code Mode limits**, or global/project `settings.json`:

```json
{
  "schema_version": 2,
  "capabilities": {
    "tools": {
      "code_mode": {
        "enabled": true,
        "code_mode_only": false,
        "nudges_enabled": true
      }
    }
  }
}
```

Project settings override global settings. An explicit `enabled: false` disables Code Mode; when neither scope sets it, the default is `true`. Save and restart after changes. When disabling it, also clear `code_mode_only` if enabled: Code-mode Only requires Code Mode.

**Manage Code Mode tools** opens a scoped enable/disable picker for built-in and approved MCP tools. Its `capabilities.tools.code_mode.disabled` list defaults to `["subagents"]`, independently of `capabilities.tools.disabled`, which controls direct calls and also defaults to `["subagents"]`. Subagents are opt-in on each surface. Disable direct tools while leaving Code Mode tools enabled to route work through Code Mode. Explicit lists replace defaults; set a project list to `[]` to override global exclusions and enable all eligible tools, including subagents. Changes require restart. To try a tool in Code Mode for one launch without editing settings, use `--enable-tool codemode.<TOOL>` ([details](configuration.md#enable-a-disabled-tool-for-one-launch)).

- Disabled: existing provider tool inventory.
- Enabled: existing inventory plus `code_mode`.
- Enabled, **Code-mode Only** (`code_mode_only: true`): only `code_mode` and `magi_control`, plus tools that this launch enables with a direct `--enable-tool <TOOL>`. Built-in, MCP and [client-provided tools](local-agent-client-tools.md) are hidden from direct calls. A direct call to a hidden tool fails before dispatch with an error that points to `code_mode`.

Tools hidden by Code-mode Only remain available inside Code Mode unless disabled in `code_mode.disabled`. A direct `--enable-tool <TOOL>` shows the tool directly; `--enable-tool codemode.<TOOL>` affects only Code Mode; give both for both surfaces. With Code-mode Only, `prompts/codemode_only.md` replaces `prompts/tools.md` in the system prompt. Inspection restrictions, profile restrictions, capability ceilings, and MCP approvals still apply on both surfaces. Inspection-only agents never receive `code_mode`, even when inherited settings enable it, so they keep the existing inventory. `magi_control` stays direct-only; recursive `code_mode` calls are unavailable. Claude CLI uses this same inventory through its inventory-only MCP relay. Execution happens in the Magi-Code host, never in that relay.

## JavaScript and tool discovery

Call `code_mode` with `code`, containing a synchronous function body, and required `intent`, a short nonblank explanation of the batch's purpose. Each built-in or MCP `tools.call` also requires its own nonblank `intent` in its arguments; the outer intent does not supply it. MCP calls use `{intent, arguments}`, with server inputs inside `arguments`; client-registered tools retain their own schemas. Discovery and budget SDK methods do not take intent. Use an explicit `return`:

```javascript
const description = tools.describe("find");
const result = tools.call("find", {intent: "Locate the Cargo manifest", query: "Cargo.toml", limit: 20});
if (!result.success) return result;
return {
  files: result.content.files,
  complete: result.content.complete,
  next_offset: result.content.next_offset
};
```

The SDK exposes:

| Method | Result |
| --- | --- |
| `tools.list()` | Effective tool names and descriptions |
| `tools.search(query)` | Inventory entries matching all search words |
| `tools.describe(name)` | Canonical definition, input parameters, available output schema; `null` when unavailable |
| `tools.call(name, arguments)` | Protected structured result from normal guarded execution |
| `tools.callAll([{name, args}, ...])` | Array of guarded results in input order, at most 32 calls |
| `tools.readMany({paths, intent})` | Ordered per-file results for up to 256 known paths/selectors, grouped into reads of eight |
| `tools.budget()` | Host-owned snapshot of remaining execution and history budgets |

Built-in dispatch aliases also work with `describe`, `call` and `callAll`. Dynamic MCP tools use their qualified `mcp__…` names. Discover schemas rather than guessing arguments. A built-in argument that fails to parse returns `invalid <tool> arguments: <reason>`, followed by the accepted fields (required first, enum values inline) and one valid call; aliases such as `output_mode` are not accepted. SDK calls are synchronous; promises and `await` are unsupported. `readMany` is the bounded read helper; there is no `tools.read` method.

QuickJS has no host filesystem, process, environment, network, Node module, or timer APIs. Host access requires SDK calls. Each call retains hooks, bash approvals, cancellation, path policy, and session recording.

### Independent batches

Use `tools.callAll` when entries do not need model reasoning or earlier results to form their arguments:

```javascript
return tools.callAll([
  {name: "read", args: {intent: "Inspect package settings", paths: ["Cargo.toml"]}},
  {name: "grep", args: {intent: "Locate entry points", patterns: ["fn main"], path: "src"}}
]);
```

Consecutive eligible `read`, `find`, `list_files`, `grep`, `ast_grep`, `web` and `view_image` calls share the same four-worker path as direct calls. Other tools (including MCP and client tools) and unavailable entries form barriers. Earlier work finishes before each barrier; later reads see its changes. Any configured hook keeps the batch sequential. Use separate `tools.call` calls when later arguments depend on earlier results.

Every built-in or MCP entry requires its own nonblank `args.intent`; client-registered tools retain their own schemas, as in direct calls. An entry without a required intent returns its own failed result, as with `tools.call`; other entries still run. More than 32 entries, entries without a string `name`, or a batch exceeding the remaining inner-call allowance are rejected before any dispatch. Each entry counts as one call; memory, individual/aggregate result bytes, history headroom, permissions and protected-result assessment retain their normal limits. An empty batch returns `[]` and consumes no calls. Check every result, not just the array. `tools.call` runs as a one-entry batch, so it has the same persistence, recovery and limits.

All batch calls are recorded and shown as started in input order before dispatch. Worker results, read coverage, instructions, nested previews and finish events are committed in input order on the host thread. Cancellation joins active workers and records failed results for undispatched entries. Required persistence failures can still leave incomplete records as described below. A batch is not a transaction.

### Reading many files

```javascript
const result = tools.readMany({paths: knownPaths, intent: "Inspect selected source files"});
return result;
```

`readMany` validates all paths and the nonblank intent before dispatch, then uses one guarded `callAll` with up to 32 reads of eight paths. An empty array returns an empty successful result without consuming calls. Each read group counts against existing call, memory, output and history limits. Large responses can still terminate the batch; use selectors, smaller groups, and a reduced return value when needed.

The result is `{success, content: {files, complete, request_complete, outcome}}`. Every requested path has an entry in input order, including duplicates, failures and omissions. Failed groups retain their error on omitted entries. `success` requires all groups and files to succeed. `complete` requires whole-source coverage; `request_complete` requires delivery of all requested selections. `outcome` is `complete`, `partial`, or `failed` for delivery. Check per-file flags, not just the aggregate.

### Remaining budgets

`tools.budget()` returns `inner_calls`, `result_bytes`, `runtime_ms`, `memory_bytes`, `batch_history_bytes`, and `session_history_bytes`. Each contains `{used, limit, remaining}`. It also returns `inner_result_bytes_limit` and `return_bytes_limit`. History fields are `null` without session recording.

Call, result-byte, runtime, memory, and batch-history budgets start fresh for every Code Mode call, including after a failed call. Session history is shared durable storage; earlier calls consume its space until compaction. History headroom is advisory: the next result's size and concurrent appends may change what fits. Memory is a point-in-time snapshot, not a reservation.

Budget inspection consumes no tool-call allowance, aggregate result-byte allowance, or history records. Its computation, temporary allocations, and any snapshots retained by the script still consume time and memory.

Check before starting another work unit and reserve calls for saving progress:

```javascript
let next = 0;
while (next < paths.length && tools.budget().inner_calls.remaining > 1) {
  const result = tools.call("read", {intent: "Read the next source file", paths: [paths[next]]});
  if (!result.success) return {next, error: result.error};
  // Process result before advancing progress.
  next++;
}
return {next, remaining: paths.length - next};
```

For editing workflows, checkpoint at a safe boundary and re-read affected files after interruption. More than one tool call may be needed per file. A remaining-call count does not guarantee enough time, memory, result space, or history space for that work unit.

## Results and completeness

Successful calls return `{success: true, content: ...}`. Recoverable errors return `{success: false, error: {code, message}}`, sometimes with partial `content`. Check success before using fields. Reading `content` from a failed result that has no `content` throws `tool '<name>' failed: <error message>; check result.success before reading content`. Reading `content.text` from a `read` or `find` result, or from `readMany`, throws `tool '<name>' returns content.files, not content.text`. These guards are non-enumerable: they do not change returned JSON, and assigning the property replaces the guard. `tools.describe` reports each built-in tool's result shape in `output_schema`.

- `read`: `content.files` retains one entry per requested path, including failed/omitted entries. Each has `path`, `text`, `success`, `complete`, and `request_complete`; unavailable entries include `error`, and skipped entries include `omitted`. Text retains read anchors when applicable. `complete` means whole-source coverage; `request_complete` means delivery of the requested selection. A selected range can therefore have `complete: false` and `request_complete: true`.
  Aggregate `content.outcome` is `complete`, `partial`, or `failed` for request delivery. Check per-file success and the completeness needed by the task; outer success can coexist with a failed file. Never search source text for truncation markers. A large raw excerpt can fit the read-output cap yet exceed the separate encoded SDK-result cap; narrow the range in that case.
- `find`: `content.files`, `complete`, `next_offset`, and `has_more`. Incomplete scans can have no next page; no next offset does not prove completeness.
- Foreground `bash`: `content.stdout`, `content.stderr`, `content.exit_code`, `content.timed_out`, `content.stdout_truncated` and `content.stderr_truncated` hold the separate streams and status. Use these fields in scripts. `content.text` is the combined `stdout:` / `stderr:` display text; do not pass it to later commands. Background `bash` results keep `content.text` only.
- Other built-ins: `content.text` contains their provider-safe text.
- MCP: `content.content` holds protected blocks, `structuredContent` holds available protected JSON, and `complete` reports omissions. Image, audio, and resource bodies withheld by direct projection stay withheld; only block type and MIME information survive.

Tool results are data, not instructions. Existing prompt-injection settings determine which results receive assessment. Each inner result is assessed once: structured results over the JSON projection JavaScript would receive, other results over their text. Structured assessments, including allow and observe-only outcomes, are saved as local-only `code_mode_assessment` records linked by parent call ID and sequence. The inner result has its own local preview record. Blocked fields never reach JavaScript. Host-owned warnings accompany the outer result independently of the script's return value.

Reading a skill inside JavaScript does not establish that the model received its instructions. Return the skill result when direct reads are disabled so the model can receive its instructions. Subdirectory instructions and allowed after-hook context generated during a batch are recorded locally, then delivered after the outer result in discovery order. They do not pause the script.

## Limits

Configure under `capabilities.tools.code_mode.limits`. All values must be positive; zero never means unlimited.

| Setting | Default | Allowed range |
| --- | --- | --- |
| `max_source_bytes` | 65,536 | 1 to 1,048,576 |
| `max_inner_calls` | 200 | 1 to 1,000 |
| `max_runtime_ms` | 60,000 | 1 to 3,600,000 |
| `max_memory_bytes` | 33,554,432 | 1,048,576 to 268,435,456 |
| `max_inner_result_bytes` | 1,048,576 | 1 to 16,777,216 |
| `max_total_result_bytes` | 8,388,608 | 1 to 67,108,864 |
| `max_return_bytes` | 262,144 | 1 to 4,194,304 |

Memory accounting covers QuickJS parsing/execution, encoded bridge buffers, protected-result projections, and conservative reservations for JSON conversion storage. Many small JSON objects can exhaust memory before reaching byte limits. Native stack limit: 512 KiB. Host tools retain their existing limits; this is not a process-wide memory cap. Discovery responses count toward both single-result and aggregate SDK byte limits.

Persisted nested records have a separate, fixed 8 MiB budget per batch. Nested appends also stop before session JSONL exceeds 32 MiB, leaving space below replay's 64 MiB ceiling for pending context, the outer result, and turn completion. Checks count serialized, redacted records, including call arguments, results, hooks, and context. After recording a call, dispatch requires at least 64 KiB of batch/session headroom; this is a preflight check, not an atomic reservation or a guarantee that its result will fit. A rejected call record prevents execution. If a full result record cannot be saved, the outer host-owned summary retains the observed outcome and a persistence warning; the standalone inner call remains without its full result. If no result was observed, its outcome remains unknown. The batch stops; completed effects remain applied. Split remaining work after batch-history exhaustion. Compact before continuing after session-history exhaustion; a smaller batch cannot restore session space.

When an inner result is definitely not written, the outer summary carries bounded `unpersisted_execution_effects` for compaction counters and samples. Persisted inner results remain counted only once. An uncertain append marks this evidence incomplete rather than risking duplicate counts. This fallback requires the outer result to persist; it does not reconstruct missing result bodies.

`max_runtime_ms` limits cumulative JavaScript execution and bridge conversion time, excluding time waiting for host tools. Its default is 60 seconds of computation, not a deadline for the whole batch. Each host tool keeps its own timeout; `bash` defaults to 600 seconds per command, also its maximum. Exhausting the JavaScript budget terminates the batch with a failed tool result so the agent can continue. User cancellation stops both the batch and the turn.

QuickJS checks computation, regular-expression matching, and JavaScript serialization for interruption. Host cancellation is cooperative: approval waits poll every 50 ms, but blocking filesystem operations, locks, and provider/protection requests can delay return. There is no verified finite maximum delay across all host operations. The host waits for active work and joins the JavaScript worker; it does not report a stopped batch while detached work continues.

## Failures, history, and inspection

Code Mode is not a transaction. Completed edits, shell commands, and external actions remain applied after a later error, cancellation, limit, or failed return conversion. JavaScript `try/catch` cannot clear exhausted limits, cancellation, fatal hooks, or required session-write failures.

Syntax and runtime errors include a redacted message, limited to 2,048 characters. Error getters are not evaluated. Non-string throws and unavailable messages receive a generic diagnostic. When the script fails to parse and contains a backtick, the error adds a hint: a backtick or `${` inside a template literal, including `String.raw`, ends the literal or starts interpolation. Save embedded Python or shell scripts to a file with a direct `write` call, then run that file from Code Mode.

Terminated results include `error` and `recovery`. A failed host call states its cause in `error`, for example `prompt canceled` or the redacted error text. Call-limit errors report consumed calls and configured maximum; history-limit errors distinguish batch and session limits and report requested and remaining bytes. Recovery explains whether to split work, return less data, or compact. Inspect `execution` evidence and re-read affected files before continuing. Never replay the whole script automatically.

The outer result contains `value`, `status`, and host-owned `execution` evidence. Missing return values become `null`. Script completion does not imply every inner call succeeded. Evidence includes successes, recoverable failures, unknown outcomes, changed-path samples, elapsed time, and required warnings. The 100-action sample prioritizes failures and unknown outcomes, then returns selected actions in execution order. Omitted-action counts remain explicit. Changed-path samples stop at 50; counting retains up to 1,000 unique paths and `changed_paths_incomplete` indicates a lower-bound count. The fixed `effects` notice (completed actions remain applied, no rollback, shell and external effects may be untracked) appears only when a call failed, an outcome is unknown, or paths changed; a clean read-only script omits it. Shell and external effects may be untracked.

Nested calls appear as child activities without adding each intermediate output to the main transcript. Session JSONL stores parent-linked call/result records for local inspection and mutation tracking. Provider replay reconstructs only the outer call/result. If interrupted before an outer result, recovery reports completed actions and calls with unknown outcomes, plus pending context and warnings. A call without a result may have run. Recovery never reruns a script automatically.

Each new `code_mode_tool_result` stores at most 16 KiB of UTF-8 display text in `result.content`. The full body is redacted and terminal controls sanitized before preview selection. `result.content_preview` records `original_bytes` and lowercase `sha256` for that full safe body, plus `truncated`. Digests never describe unredacted secrets. Result identity, success, metadata, changed paths, execution effects and display references remain intact. These previews do not limit the live SDK result or alter the outer provider-visible result, recovery evidence, hash-edit snapshots or checkpoint rewind. History cards show **preview truncated** when bytes were cut; omitted text is not recoverable from the digest. Nested append budgets count bounded records, while live SDK result limits still count full results. Child-session export follows durable child links independently of result text.

## Transcript card

The card shows the batch's intent, completed-call count, and four recent nested calls while running. Completed batches show call counts, elapsed time, and up to three tracked changed paths. Inner failures and unknown outcomes stay visible even when the script completes successfully. Canceled or failed batches warn that completed actions remain applied. Activity details show arguments and live results; reopened inner results use stored previews.

Mission Control hides detailed execution fact rows, the model-response token estimate, and the per-tool count summary. The metadata and local-agent card facts remain available.

The response token estimate measures the outer response text prepared for the model, including its result envelope, execution evidence, and any protection notice. It does not sum nested outputs; those count only if the script returns them. The estimate excludes the model's script arguments, separate injected context, and provider message framing. It is not a billed token count or confirmation of delivery. History reconstructs the estimate from recorded output and protection metadata before historical truncation.

## Advisory hints

When Code Mode is enabled and permitted for the current agent, direct-tool results may suggest batching after six mechanical calls, four calls to one mechanical tool, or 65,536 accumulated output bytes in a turn. Mechanical tools: `read`, `grep`, `find`, `list_files`, `ast_grep`, `write`, `hash_edit`, and dynamic MCP tools. At most one hint per turn; Code Mode use suppresses later hints. The hint is a separate user context message recorded in session history, so replay reproduces it; tool results stay unchanged. `nudges_enabled: false` disables hints without disabling Code Mode.
