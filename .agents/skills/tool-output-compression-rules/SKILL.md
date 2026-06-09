---
name: tool-output-compression-rules
description: Use when adding, changing, reviewing, or documenting curated tool output compression rules in magi-code. Covers provider-visible summaries, raw output preservation, conservative bash classification, tests, and docs updates.
---

<Tool-Output-Compression-Rules>
  <Overview>
    Maintain curated tool output compression for magi-code.
    Compression is opt-in, provider-visible only, and deterministic.
    Raw tool output must stay preserved for local display and JSONL/session storage.
  </Overview>

  <Trigger-Conditions>
    - User asks to add, change, remove, review, or debug `tools.output_compression` behavior.
    - User asks to add a new `bash.<rule>` compression rule.
    - User edits `src/agent/tool_output_compression.rs`, `src/agent/tool_lifecycle.rs`, or `src/tools/mod.rs` for compression behavior.
    - User asks why provider sees `[tool_output_compression]` while local/session output remains raw.
  </Trigger-Conditions>

  <Hard-Rules>
    - Compression only changes provider continuation payloads.
    - Preserve original `ToolResult.content`, `ToolResult.success`, `ToolResult.metadata`, local terminal/TUI display, and JSONL/session artifacts.
    - Never re-run a command to summarize output. Summarize only existing `ToolResult.content` and `ToolResult.metadata`.
    - Keep feature disabled by default behind `tools.output_compression.enabled`.
    - Pass through unchanged when setting disabled, tool is non-`bash`, command is unrecognized, or classification is uncertain.
    - Reject compound shell commands unless explicitly and safely supported by current rule. Operators include `&`, `|`, `;`, redirects, `$()`, backticks, newline, and carriage return.
    - Do not add RTK dependency, shell proxy, arbitrary shell-output compression, per-rule settings, or user-editable caps.
    - Keep output deterministic: stable field order, fixed caps, no timestamps unless copied from raw output.
  </Hard-Rules>

  <Files-And-Roles>
    - `src/agent/tool_output_compression.rs`: classifier, rule enum, summarizers, provider-visible formatting, unit tests.
    - `src/agent/tool_lifecycle.rs`: raw result persistence happens before provider output is built.
    - `src/tools/mod.rs`: `ToolOutputCompressionSettings`, runtime storage, crate-private settings access.
    - `src/agent/tests.rs`: integration coverage that provider payload is compressed while raw local/session output remains preserved.
    - `src/providers/openai.rs`: provider request-body tests for compressed tool results when provider payload shape changes.
    - `docs/features/tool-output-compression.md`: user/developer docs for behavior, rule table, examples, limitations.
    - `README.md`: short user-facing settings/behavior note when supported commands or config semantics change.
    - `config/example.settings.json`: default-disabled setting example when config shape changes.
  </Files-And-Roles>

  <Workflow>
    <Step-1-Preflight>
      Read current behavior before edits:
      ```sh
      rg -n "output_compression|tool_output_compression|ToolOutputCompressionSettings|provider_visible_tool_output" src docs README.md config
      ```
      Confirm requested change is a curated compression rule, not shell execution policy or output capture policy.
    </Step-1-Preflight>

    <Step-2-Design-Rule>
      Define:
      - rule id, e.g. `bash.cargo_check`.
      - exact recognized command shape.
      - passthrough cases.
      - summary fields.
      - cap constants needed.
      - docs/example impact.
      If command parsing would require full shell semantics, do not add rule.
    </Step-2-Design-Rule>

    <Step-3-Implement-Classifier-And-Summary>
      In `src/agent/tool_output_compression.rs`:
      - Add enum variant and `id()` mapping.
      - Add conservative branch in `classify_bash_command`.
      - Keep `contains_shell_operator` rejection in path before matching.
      - Add pure summarizer using stdout/stderr from metadata or existing content fallback.
      - Return original content when summary is empty.
      - Preserve header format starting with `[tool_output_compression]`.
    </Step-3-Implement-Classifier-And-Summary>

    <Step-4-Add-Tests>
      Required tests for each new/changed rule:
      - disabled setting passthrough returns exact raw `result.content`.
      - non-match passthrough returns exact raw `result.content`.
      - matched command emits `[tool_output_compression]`, correct `rule: ...`, stable summary fields, raw byte counts, exit code, truncation flags.
      - compound command passthrough for `&&` or `|` plus newline and carriage return when relevant.
      - raw preservation integration test in `src/agent/tests.rs` when lifecycle/provider boundary changes.
      - provider body test in `src/providers/openai.rs` when serialized provider payload shape changes.
    </Step-4-Add-Tests>

    <Step-5-Update-Docs>
      Update `docs/features/tool-output-compression.md` when rules, examples, scope, or limitations change.
      Update `README.md` when supported command list or user config behavior changes.
      Update `config/example.settings.json` only when settings shape/default changes.
      Docs must state:
      - opt-in setting remains disabled by default.
      - provider-visible payload may be compressed.
      - raw local/session output remains preserved.
      - compound and unrecognized commands pass through unchanged.
    </Step-5-Update-Docs>

    <Step-6-Verify>
      Run focused checks first:
      ```sh
      cargo test tool_output_compression --quiet
      cargo test tool_output_compression_changes_provider_output_only --quiet
      ```
      Then run broader checks when behavior crosses provider/settings/docs surfaces:
      ```sh
      cargo test --quiet
      cargo fmt --check
      ```
      If command cannot run, report exact reason and unverified risk.
    </Step-6-Verify>
  </Workflow>

  <Provider-Visible-Format>
    Preserve header keys unless deliberate provider contract change is requested:
    ```text
    [tool_output_compression]
    tool: bash
    rule: bash.<rule_name>
    command: <original trimmed command>
    success: <original ToolResult.success>
    exit_code: <metadata exit code or null>
    raw_stdout_bytes: <raw stdout byte count>
    raw_stderr_bytes: <raw stderr byte count>
    stdout_truncated: <raw metadata flag>
    stderr_truncated: <raw metadata flag>
    compression: curated
    ```
  </Provider-Visible-Format>

  <Anti-Patterns>
    - Compressing local/TUI/session output.
    - Dropping raw byte counts, success, exit code, or truncation context from provider-visible summaries.
    - Matching broad commands like `cargo ...`, `git ...`, or arbitrary shell scripts.
    - Parsing shell syntax beyond conservative token/operator checks.
    - Adding hidden compression behavior for `read`, `ffgrep`, `edit`, `write`, `skill`, `parallel_subagents`, `web_search`, or `code_search`.
    - Claiming token savings as correctness evidence. Correctness comes from passthrough safety and tests.
  </Anti-Patterns>

  <Output-Contract>
    Final response for compression-rule work must include:
    - files changed.
    - rule ids added/changed/removed.
    - passthrough behavior confirmed.
    - raw preservation evidence.
    - docs updated or explicit reason none needed.
    - verification commands and pass/fail evidence.
  </Output-Contract>
</Tool-Output-Compression-Rules>
