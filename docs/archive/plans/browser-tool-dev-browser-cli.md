# Implementation Plan: First-Class `browser` Tool Backed By `dev-browser` CLI

## Objective

Add a first-class magi-code tool named `browser` that lets provider agents control a browser through the external `dev-browser` CLI.

Observed target integration points:

- Tool registry/schema: `src/tools/capability.rs`, `src/tools/contract.rs`, `src/tools/args.rs`, `src/tools/mod.rs`
- New runtime module: `src/tools/browser.rs`
- Direct subprocess patterns: `src/tools/bash.rs`, `src/tools/grep.rs`, `src/tools/process.rs`
- Display/rendering: `src/output.rs`, `src/tool_display.rs`
- Feature docs: `README.md`, `docs/features/tools-and-safety.md`
- Existing local reference: `/Users/magimetal/Dev/pi/pi-dev-browser/extensions/dev-browser-core.ts`, `/Users/magimetal/Dev/pi/pi-dev-browser/extensions/dev-browser.ts`, `/Users/magimetal/Dev/pi/pi-dev-browser/docs/commands.md`

## Non-Goals

- No browser implementation inside magi-code. Use `dev-browser` CLI only.
- No shell execution path. Do not route through `bash` or `/bin/sh`; use `Command::new("dev-browser")`.
- No automatic `npm install -g dev-browser` or `dev-browser install` flow in magi-code.
- No global `dev-browser stop`; it can kill unrelated browser sessions.
- No multimodal/image provider overhaul. `screenshot` returns text path only in this first pass.
- No broad tool protocol redesign. Provider tool results remain string content plus metadata.

## Assumptions

- Observed: magi-code is Rust 2024, blocking/synchronous, and already uses direct child-process helpers for timeout/cancellation.
- Observed: `uuid` is already in `Cargo.toml`; no new dependency is needed for session browser names.
- Inferred: `dev-browser` is installed by user and present on `PATH`; missing binary is a tool failure with install instructions.
- Inferred: `ToolRuntime` lifetime is sufficient for session-scoped state; clones should share browser state through `Arc<Mutex<...>>`.
- Unknown: exact `dev-browser` JS runtime API version. Keep generated scripts aligned with pi-dev-browser reference and verify manually against installed CLI.

## Architecture Decision

Implement `browser` as built-in tool capability with a Rust parser/script builder and direct `dev-browser run <script.js>` invocation.

Chosen shape:

```json
{
  "command": "open https://example.com",
  "mode": "headless",
  "connectUrl": "http://localhost:9222",
  "ignoreHttpsErrors": true
}
```

Provider-visible schema:

- `command`: required string.
- `mode`: optional enum `headless | headed | connect`, default `headless`.
- `connectUrl`: optional string, only valid with `mode = "connect"`.
- `ignoreHttpsErrors`: optional boolean, only valid for managed `headless`/`headed` modes.
- `additionalProperties: false`.

Runtime invocation:

```text
dev-browser --browser <session-name> --timeout 60 [--headless|--connect <url>|--ignore-https-errors] run <temp-script.js>
```

State/lifecycle:

- Add `BrowserRuntimeState` owned by `ToolRuntime` through `Arc<Mutex<_>>`.
- Generate browser session name once in `ToolRuntime::new_with_settings`, e.g. `magi-code-browser-<uuid8>`.
- Serialize `browser` calls with the same mutex. This preserves page state and prevents concurrent `dev-browser` races.
- Use page name `main` in generated scripts.
- Track successful action: any success except `close` means page is open; `close` marks page closed.
- Do not add session-shutdown auto-cleanup in first pass unless an existing ToolRuntime shutdown hook is found during implementation. Manual `browser({"command":"close"})` is supported.

Why this matters: first-class schema gives provider correct affordance and display integration; direct CLI invocation avoids shell injection; serialized state keeps browser page predictable across turns.

## Command Grammar

Implement parser equivalent to `/Users/magimetal/Dev/pi/pi-dev-browser/extensions/dev-browser-core.ts`.

Accepted commands:

| Command | Validation | Script behavior |
| --- | --- | --- |
| `open <url>` | exactly 1 arg | `page.goto(url, { waitUntil: "domcontentloaded" })`; print JSON `{ url, title }` |
| `snapshot [-i]` | 0 args or exactly `-i` | `page.snapshotForAI({ track: "main" })`; print `snapshot.full`; rewrite `[ref=e12]` to `@e12` |
| `click <@ref>` | exactly 1 valid ref | `page.locator("aria-ref=eN").click()`; wait 250ms; print confirmation |
| `fill <@ref> <text>` | ref + text | `.fill(text)`; wait 150ms; print confirmation |
| `type <@ref> <text>` | ref + text | `.type(text)`; wait 150ms; print confirmation |
| `select <@ref> <value>` | ref + value | try label then value; wait 150ms; print confirmation |
| `press <key>` | exactly 1 arg | `page.keyboard.press(key)`; wait 150ms; print confirmation |
| `scroll <up|down|left|right> [px]` | valid direction, positive integer px default 500 | `window.scrollBy`; print `{x,y}` |
| `get title` | exactly `title` | print `page.title()` |
| `get url` | exactly `url` | print `page.url()` |
| `get text [@ref]` | `text` plus optional ref | print ref `innerText()` or body `innerText()` |
| `wait <@ref|ms>` | exactly 1 ref or integer ms | wait for visible ref or timeout; print confirmation |
| `screenshot [--full]` | 0 args or exactly `--full` | call `saveScreenshot`; print saved path |
| `close` | no args | close page `main` if present; print confirmation |

Tokenization rules:

- Trim command.
- Split whitespace outside `'single'` and `"double"` quotes.
- Backslash escapes next char except inside single quotes.
- Lowercase action only; preserve argument text.
- Refs accept `@e12` or `e12`, normalize to lowercase `e12`, reject anything not `^e\d+$`.
- Scroll `px` intentionally requires digits-only positive integer (`^\d+$`) instead of JavaScript `parseInt` leniency, so `100abc` fails clearly.

Validation errors become normal failed `ToolResult` content before spawning `dev-browser`.

## Output/Error Behavior

Tool success:

- `success = true` only when command validates, `dev-browser` exits success, no timeout, no cancellation, no output-reader cleanup warning, and output cap is not hit.
- `content` is trimmed stdout or `(no output)`.
- `snapshot` content rewrites `[ref=e12]` to `@e12`.
- `screenshot` content is `Screenshot saved: <path>` when a screenshot path is found; otherwise raw stdout.

Recoverable browser failures:

- Non-zero `dev-browser` exit is recoverable tool content: `success = false`, content = trimmed stderr or stdout or `Command failed with exit code N`.
- Metadata includes `exit_code`, `timed_out: false`, `action`, `command`, `mode`.
- This lets provider inspect page/browser failure and continue.

Infrastructure failures:

- Missing `dev-browser`: `success = false`, content includes `dev-browser is not installed. Install manually with: npm install -g dev-browser && dev-browser install`.
- Timeout/cancellation: terminate child tree using `src/tools/process.rs`; cancellation should surface existing `prompt canceled` behavior.
- Temp script cleanup warnings should not fail successful browser action unless process cleanup itself fails.

Bounds:

- Reuse `spawn_bounded_pipe_reader`, `recv_pipe_reader_with_timeout`, `terminate_child_tree_and_wait`, and `combine_cleanup_warning` from `src/tools/process.rs`.
- Proposed caps: stdout 64 KiB, stderr 16 KiB, timeout 60 seconds. Constants should live in `src/tools/args.rs` beside other tool limits.
- If stdout/stderr cap is exceeded, terminate process and return `success = false` with explicit truncation metadata.

Metadata keys to add:

- `action`, `mode`, `connect_url`, `ignore_https_errors`, `exit_code`, `timed_out`, `stdout_truncated`, `stderr_truncated`, `stdout_limit_bytes`, `stderr_limit_bytes`, `cleanup_warning`, `screenshot_path`, `truncated`.
- Do not include generated JS script content in metadata or display.

## Validation Rules

Transport:

- Default mode: `headless`.
- Reject `connectUrl` unless `mode == "connect"`.
- Reject `ignoreHttpsErrors` with `mode == "connect"`.
- Trim `connectUrl`; empty string becomes `None`.
- `mode = "headed"` means no `--headless` flag.
- `mode = "headless"` means add `--headless`.
- `mode = "connect"` means add `--connect` and optional URL.
- Add `--ignore-https-errors` only for managed modes and `ignoreHttpsErrors == true`.

Command:

- Empty command rejected.
- Unknown command rejected.
- Wrong arg counts rejected with usage text from grammar table.
- Invalid refs rejected with `Invalid ref: <token>`.
- Invalid scroll direction or pixels rejected.
- Unknown `snapshot`/`screenshot` flags rejected.

Security:

- Never evaluate provider command as shell.
- Use `serde_json::to_string` or equivalent JSON quoting for all JS string interpolation.
- Create temp scripts under OS temp dir in unique directory; remove directory in `finally`/drop-equivalent cleanup.
- Do not expose script path except in metadata when needed for debugging? First pass: do not expose it.
- Redact `connectUrl` through existing display redaction if it contains credential-like values.
- Do not display raw `connectUrl`; either omit it from display metadata or explicitly redact URL userinfo/query-token values before rendering.

## Implementation Phases

### Phase 1 — Tool contract and args

| Required | Details |
| --- | --- |
| What | Add browser arg model, constants, capability, schema, and contract keys. |
| Where | `src/tools/args.rs`, `src/tools/capability.rs`, `src/tools/contract.rs`, `src/tools/mod.rs`. |
| Why | Provider must see callable `browser` schema and runtime must deserialize/validate safely. |
| Acceptance | `browser` appears in `MVP_TOOL_CAPABILITIES`; provider schema has required `command`, enum `mode`, optional `connectUrl`, optional `ignoreHttpsErrors`, `additionalProperties: false`; invalid unknown fields fail via serde. |
| Guardrails | No dependency additions; no public API export unless tests prove need; no shell aliases. |
| Verification | `cargo test tools::capability`; focused args tests for valid/default/rejected transport and command-empty cases. |

Implementation checklist:

- Add constants in `args.rs`: `BROWSER_TIMEOUT_SECS = 60`, `BROWSER_STDOUT_MAX_BYTES = 64 * 1024`, `BROWSER_STDERR_MAX_BYTES = 16 * 1024`.
- Add `BrowserArgs` with `#[serde(deny_unknown_fields)]` and `BrowserModeArg` with `#[serde(rename_all = "lowercase")]`.
- Add `BrowserArgs::validate(self) -> anyhow::Result<Self>`.
- Add `arg_key::MODE`, `arg_key::CONNECT_URL`, `arg_key::IGNORE_HTTPS_ERRORS`.
- Add `tool_name::BROWSER`.
- Add `ToolCapability::Browser`, `canonical_name`, description, schema, dispatch name support.
- Increase `MVP_TOOL_CAPABILITIES` size and put browser near other local tools after `Bash` or after search tools. Keep tests order-aware.
- Add `mod browser;` and include `BrowserArgs` import.

### Phase 2 — Parser/script builder

| Required | Details |
| --- | --- |
| What | Create pure Rust command parser, validator, JS script builder, snapshot/screenshot helpers. |
| Where | New `src/tools/browser.rs`. |
| Why | Keeps grammar testable without launching `dev-browser`; prevents stringly runtime mistakes. |
| Acceptance | Unit tests cover all accepted commands and representative invalid forms. Generated scripts JSON-quote user text and refs. |
| Guardrails | Do not put generated script bodies in provider output, session content, or display metadata. No regex-heavy overdesign beyond refs and snapshot transform. |
| Verification | `cargo test tools::browser` with command grammar tests matching pi-dev-browser cases. |

Implementation checklist:

- Define internal structs: `BrowserTransport`, `ParsedBrowserCommand`, `BuiltBrowserCommand`, `BrowserRuntimeState`.
- Define constants: `DEFAULT_BROWSER_MODE`, `PAGE_NAME = "main"`.
- Port tokenization from `tokenizeCommand` reference.
- Port `parseCommand`, `to_ref`, `expect_arg_count`, `expect_no_extra_args`.
- Port `buildCommand` scripts exactly enough to match grammar table.
- Implement `transform_snapshot_output(output: &str) -> String` replacing `\[ref=(e\d+)\]` with `@eN` case-insensitively.
- Implement `extract_screenshot_path(output: &str) -> Option<String>` scanning final non-empty line ending `.png|.jpg|.jpeg|.webp`.

### Phase 3 — Runtime execution and lifecycle

| Required | Details |
| --- | --- |
| What | Execute validated browser command by writing temp JS and spawning `dev-browser` directly. |
| Where | `src/tools/browser.rs`, `src/tools/mod.rs`, maybe `src/tools/process.rs` if tiny reusable direct-command helper is justified. |
| Why | Converts tool calls into real browser control with bounded cancellation-safe process handling. |
| Acceptance | Runtime invokes `Command::new("dev-browser")` with expected args; non-zero exits return recoverable failures; timeout/cancel kills process tree; temp script dir removed. |
| Guardrails | No shell; no auto-install; no global stop; no child process left running after timeout; no unbounded stdout/stderr. |
| Verification | Unit test with fake `dev-browser` executable in temp PATH or injected binary path helper; cancellation/timeout test can use fake sleeper. |

Implementation checklist:

- Extend `ToolRuntime` fields:
  - `browser_state: Arc<Mutex<BrowserRuntimeState>>`
  - optional `browser_name: String` if not stored inside state
- Initialize browser state in `ToolRuntime::new_with_settings` and share it in `clone_for_cwd_with_subagent_depth`.
- Add dispatch arm: `ToolCapability::Browser => self.browser(serde_json::from_value::<BrowserArgs>(arguments)?.validate()?, &context.cancellation)`.
- Implement `ToolRuntime::browser(...)` in `src/tools/browser.rs`.
- Build temp directory with `std::env::temp_dir()` plus unique suffix; write `output.js`; cleanup with `fs::remove_dir_all` in all result paths.
- Build CLI args:
  - Always `--browser <state.name> --timeout 60`.
  - Mode flags exactly as validation section.
  - End with `run <script_path>`.
- Spawn process with cwd `self.cwd`, stdin null, stdout/stderr piped.
- On Unix, call `CommandExt::process_group(0)` before spawn, same pattern as `src/tools/grep.rs`.
- Use process helpers for bounded readers and cleanup.
- Hold browser mutex for full execution to serialize commands.
- Update state only after successful `dev-browser` exit:
  - action `close`: `page_open = false`, `used_browser = true`
  - other actions: `page_open = true`, `used_browser = true`
- Return `ToolResult { tool_name: "browser", success, content, metadata, display: default }`.

### Phase 4 — Display and activity summaries

| Required | Details |
| --- | --- |
| What | Add `browser` labels and safe metadata rendering. |
| Where | `src/output.rs`, `src/tool_display.rs`, `src/tools/contract.rs`. |
| Why | Users need clear visible call/result state without script leakage or secret leakage. |
| Acceptance | Tool blocks show `COMMAND`, `MODE`, `ACTION`, `EXIT_CODE`, `TIMED_OUT`, `TRUNCATED`/cleanup metadata when present; pending calls show `browser <command>`. |
| Guardrails | Do not display generated JS; do not display screenshot binary data; redact connect URLs through existing redaction path. |
| Verification | `cargo test tool_display`; add cases for success, non-zero failure, pending summary, and secret-like `connectUrl`. |

Implementation checklist:

- Add display labels: `MODE`, `ACTION`, `CONNECT_URL`, `IGNORE_HTTPS_ERRORS`, `SCREENSHOT_PATH` if needed.
- Add metadata keys matching runtime.
- Extend `tool_label` in `src/output.rs` to return `browser <command>`.
- Include `Browser` in `pending_tool_display_summary` if pending display is desired for long browser calls.
- Extend `append_metadata_lines` in `src/tool_display.rs` with `ToolCapability::Browser` branch.
- Extend `tool_metadata` in `src/output.rs` with browser summary fields.

### Phase 5 — Docs

| Required | Details |
| --- | --- |
| What | Document tool contract, prerequisites, workflow, safety model, and troubleshooting. |
| Where | `README.md`, `docs/features/tools-and-safety.md`. |
| Why | New user-facing tool needs discoverable usage and install requirements. |
| Acceptance | README capability table or tools section lists `browser`; tools docs include schema, grammar, safety, install prerequisite, and examples. |
| Guardrails | Do not claim screenshots are inline images in magi-code first pass; say screenshot path is returned. Do not say magi-code installs dev-browser. |
| Verification | Manual doc read; `cargo test` remains code verification; no markdown build configured. |

Doc content must include:

- Prerequisite:

```sh
npm install -g dev-browser
dev-browser install
```

- Typical workflow:

```text
browser({"command":"open https://example.com"})
browser({"command":"snapshot -i"})
browser({"command":"click @e12"})
browser({"command":"screenshot --full"})
browser({"command":"close"})
```

- Transport examples:

```text
browser({"command":"open https://localhost:3000", "mode":"headed", "ignoreHttpsErrors":true})
browser({"command":"snapshot -i", "mode":"connect", "connectUrl":"http://localhost:9222"})
```

### Phase 6 — Tests and verification

| Required | Details |
| --- | --- |
| What | Add focused unit tests plus broader Rust checks. |
| Where | Existing `#[cfg(test)]` modules in `src/tools/browser.rs`, `src/tools/capability.rs`, `src/tools/mod.rs`, `src/tool_display.rs`, `src/output.rs`; optional integration test only if module tests cannot cover runtime. |
| Why | Browser tool touches provider schema, parser, process control, display, docs. Tests prevent regressions and dead code. |
| Acceptance | Focused tests pass; full check/fmt/clippy pass; manual smoke works when `dev-browser` is installed. |
| Guardrails | Hermetic tests must use fake `dev-browser`; do not require real browser/network in default `cargo test`. |
| Verification | Commands listed below. |

Focused tests to add:

- Capability/schema:
  - provider definitions include `browser` with exact schema and no forbidden top-level keywords.
  - `ToolCapability::from_dispatch_name("browser") == Some(Browser)`.
- Args/transport:
  - default mode headless.
  - `connectUrl` without connect rejected.
  - `ignoreHttpsErrors` with connect rejected.
  - unknown JSON field rejected.
- Parser/script builder:
  - accepted `snapshot`, `snapshot -i`.
  - malformed `snapshot foo`, `close now`, `screenshot --ful`, `get title now`, `scroll down 100 nope` rejected.
  - fill/type/select preserve quoted text.
  - refs normalize `@E12`/`e12` to `e12`.
  - snapshot transform rewrites `[ref=e12]` to `@e12`.
  - screenshot path extractor finds last image path.
- Runtime:
  - fake `dev-browser` receives args including `--browser`, `--timeout`, mode flags, `run <script>`.
  - fake non-zero exit returns recoverable `success = false` with exit code metadata.
  - temp directory removed after execution.
  - stdout over cap marks truncated and terminates.
  - cancellation returns `prompt canceled` and exits promptly.
  - state tracks page open/close.
  - concurrent calls serialize by using two threads and fake executable order markers.
- Display:
  - browser block shows safe command/mode/action/exit/timed_out metadata.
  - pending label is `browser <command>`.
  - connect URL token-shaped values are redacted.

Verification commands for implementer:

```sh
cargo fmt --check
cargo test tools::browser
cargo test tools::capability
cargo test tools::tests::tool_settings_absolute_paths_default_omitted_and_false_values
cargo test tool_display
cargo test output
cargo check
cargo clippy -- -D warnings
cargo test
```

Optional manual smoke when `dev-browser` is installed:

```sh
cargo run --bin magi-code -- --print 'Use browser to open https://example.com, snapshot, get title, screenshot, then close.'
```

## Exact File Checklist

Expected code/docs changes during implementation:

- `src/tools/browser.rs` — new parser, script builder, temp-file/process runtime, tests.
- `src/tools/mod.rs` — `mod browser;`, state fields, initialization/clone sharing, dispatch arm, tests updated.
- `src/tools/args.rs` — `BrowserArgs`, `BrowserModeArg`, constants.
- `src/tools/capability.rs` — `ToolCapability::Browser`, schema, description, capability list/tests.
- `src/tools/contract.rs` — arg/display/metadata/tool-name constants.
- `src/output.rs` — pending/final display summary label/metadata support.
- `src/tool_display.rs` — detailed tool-block metadata support/tests.
- `docs/features/tools-and-safety.md` — tool table, schema, grammar, safety, prerequisite.
- `README.md` — user-facing capability/prerequisite/workflow mention.

Files that should not change unless implementation evidence proves need:

- `Cargo.toml` / `Cargo.lock` — no new dependency expected.
- Provider transport modules under `src/providers/` — browser remains normal tool call/result.
- Session JSONL schema modules — `ToolResult` already serializes string content and metadata.
- TUI internals — existing activity/tool display should pick up `OutputEvent` summaries.

Dead-code cleanup requirement:

- Remove unused imports/exports after adding module.
- Do not leave unused constants or helper functions from parser ports.
- If tests require fake CLI helpers, keep them inside `#[cfg(test)]` modules.
- If a planned metadata key is not used in display/docs/tests, remove it before completion.

## Risks / Controls

| Risk | Impact | Control |
| --- | --- | --- |
| `dev-browser` missing or runtime not installed | Tool fails on first use | Clear failure text with install commands; no auto-install side effects. |
| Shell/script injection | Browser command could execute unintended JS | No shell; JSON-quote every user-controlled JS literal; validate action/ref/arg counts. |
| Concurrent browser calls | Page state races or dev-browser daemon confusion | Serialize with mutex across full execution. |
| Temp files leak | Generated scripts remain on disk | Unique temp dir; cleanup in all paths; test removal. |
| Child process survives timeout/cancel | Resource leak | Use process group cleanup copied from grep/bash pattern. |
| Screenshot image not returned inline | Provider cannot inspect pixels | First pass returns path; multimodal support deferred explicitly. |
| Global daemon stop kills unrelated work | User loses external browser state | Never call global stop; only close named page. |
| Docs overclaim behavior | User expects automatic install/images | Docs state prerequisites and screenshot path-only first pass. |

## Open Questions

- Should `ToolRuntime` get an explicit session shutdown hook later to close page `main` automatically? First pass defers because current tool runtime has no obvious shutdown callback and global stop is forbidden.
- Should `browser` be enabled for subagents by default? Inferred yes because it is in global tool list; serialization/state sharing through cloned runtime controls races inside same session.
- Should settings include `tools.browser.enabled` or `tools.browser.timeout`? First pass skips new config; hardcoded bounded default matches reference.

## Documentation Governance Rationale

- PRD: recommended by governance because this is a new user-facing tool. Skipped for this task because parent constraints allow only plan artifact plus required `AGENTS_CUSTOM.MD` learning, and `DOCUMENTATION` was explicitly `none initially`.
- ADR: recommended if maintainers treat external CLI-backed browser automation and session-scoped tool state as architectural. Skipped for same write-scope constraint; this plan records the decision and tradeoffs.
- RFC: skipped. User selected direction (`browser` tool backed by `dev-browser` CLI) and reference implementation; no unresolved competing approach blocks implementation.

## Acceptance Criteria

Implementation is complete when:

- `browser` appears in provider tool schema with exact contract and validation.
- `browser` dispatch validates command/transport, generates safe JS, invokes `dev-browser` directly, and returns bounded `ToolResult` content/metadata.
- All supported commands from command grammar work against fake CLI tests; manual smoke works with real `dev-browser` when installed.
- Non-zero browser command exit is recoverable tool failure content; timeout/cancellation infrastructure failures are bounded and cleanup child processes.
- Tool display shows concise safe browser metadata and never displays generated scripts or binary screenshot data.
- README and tools safety docs include prerequisites, examples, grammar, limitations, and safety notes.
- Focused tests plus `cargo fmt --check`, `cargo check`, `cargo clippy -- -D warnings`, and `cargo test` pass.
- Dead code and unused imports/exports from browser implementation are removed.
