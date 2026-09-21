# Platform-Aware Shell Execution Plan

## Objective

Implement platform-aware execution behind the existing provider-visible `bash`/`shell` tool contract: Unix continues to execute through `/bin/bash -lc`, while Windows executes through PowerShell (`pwsh` first, then `powershell.exe`) using `-NoProfile -NonInteractive -Command`. Update model guidance, user docs, and tests without adding a separate provider tool or changing the JSON schema exposed to providers.

## Constraints

- Preserve canonical provider-visible tool name `bash`, alias `shell`, schema fields, and provider definition order.
- Do not add a separate `powershell`, `pwsh`, or Windows-only provider tool.
- Keep cwd/root preflight, timeout, bounded stdout/stderr capture, and metadata shape intact unless a test proves a compatibility need.
- Avoid new dependencies and avoid async runtime changes.
- Unix CI must pass without requiring Windows-only execution.
- Windows-specific assertions must be guarded with `#[cfg(windows)]`; Unix-specific process-group behavior stays guarded with `#[cfg(unix)]`.

## Current Evidence

- `src/tools/bash.rs` currently hardcodes `Command::new("/bin/bash").arg("-lc")` and returns `tool_name: "bash"`.
- `src/tools/process.rs` already has Unix process-group cleanup and non-Unix direct child termination fallback.
- `src/tools/capability.rs` exposes only canonical `bash` with alias `shell`; tests assert no separate `shell` or `cmd` provider definitions.
- `src/agent/prompt.rs` renders `bash/shell` in the tool list from static text.
- `prompts/tools.md` currently only lists tools and has no OS/shell guidance.
- `README.md` documents `bash`/`shell` generically and includes POSIX examples.
- `src/tools/mod.rs` has focused shell tests, several of which assume POSIX commands.

## Implementation Tasks

### Task 1 — Introduce internal shell selection helpers

**What**
- Refactor `src/tools/bash.rs` so shell selection is internal and platform-aware.
- Add a small internal representation, for example:
  - `struct ShellInvocation { program: &'static str, args: &'static [&'static str] }`, or equivalent helper functions.
  - `#[cfg(unix)] fn shell_invocations() -> ...` returning `/bin/bash` with `-lc`.
  - `#[cfg(windows)] fn shell_invocations() -> ...` returning ordered candidates `pwsh` then `powershell.exe` with `-NoProfile`, `-NonInteractive`, `-Command`.
- Keep `ToolRuntime::bash` as the dispatch entrypoint and keep result `tool_name` equal to `"bash"`.
- Preserve the current cwd, stdin/stdout/stderr, timeout, truncation, and metadata behavior.
- On Windows, attempt `pwsh`; if spawning fails with `ErrorKind::NotFound`, try `powershell.exe`; return the final spawn error if no candidate starts. Do not silently fall back for other spawn errors.
- Rename local variables/comments where helpful from hardcoded `bash` to neutral `shell`, but keep public errors/tool naming stable enough for existing tests unless intentionally updated.

**References**
- `src/tools/bash.rs`
- `src/tools/process.rs`

**Acceptance criteria**
- Unix code path still constructs `/bin/bash -lc <command>` and uses `process_group(0)`.
- Windows code path constructs PowerShell invocation with `-NoProfile -NonInteractive -Command <command>`.
- `bash` and `shell` dispatch still return `tool_name: "bash"`.
- Result metadata still includes `exit_code`, `timed_out`, `stdout`, `stderr`, truncation booleans, and byte limits.
- No provider-visible schema or tool list changes are required to support execution.

**Guardrails**
- Must not add a provider-visible `powershell`, `pwsh`, or `cmd` tool.
- Must not add dependencies.
- Must not change timeout/output bounds.
- Must not weaken cwd preflight or filesystem root containment.

**Verification**
- Covered by Tasks 3 and 6 verification commands.

### Task 2 — Keep provider schema stable while clarifying description

**What**
- Update only the prose description for `ToolCapability::Bash` so providers understand the tool runs the platform default internal shell: bash on Unix and PowerShell on Windows.
- Keep canonical name, alias list, parameters JSON, order, and extension fields unchanged.

**References**
- `src/tools/capability.rs`
- Existing test `mvp_tool_specs_define_provider_order_and_bash_alias` in `src/tools/mod.rs`

**Acceptance criteria**
- Provider definitions still include exactly six tools in the same order.
- `bash` schema still has only `command` and `timeout` properties, `required: ["command"]`, `additionalProperties: false`, and no `cmd` field in provider schema.
- Description mentions platform-aware shell behavior and still mentions the command is not an OS sandbox.

**Guardrails**
- Do not expose platform choice as a schema field.
- Do not change alias behavior; `shell` remains dispatch-only alias, not a provider definition.

**Verification**
- Update/assert existing unit test expectations in `src/tools/mod.rs`.

### Task 3 — Add focused unit tests with platform cfg guards

**What**
- Add tests for shell invocation selection and fallback behavior before implementing the runtime change.
- Introduce a narrow internal test seam in `src/tools/bash.rs` for spawn-attempt behavior, such as a helper that accepts ordered `ShellInvocation` candidates plus a spawn adapter/closure returning `io::Result<...>`; keep this seam private or `#[cfg(test)]` and do not expose a provider-visible PowerShell tool.
- Use the seam to test fallback decisions without requiring Windows execution on Unix and without spawning real `pwsh`/`powershell.exe`.
- Prefer testing pure helper functions and the spawn-attempt seam rather than spawning PowerShell from Unix.
- Split POSIX-only runtime command tests behind `#[cfg(unix)]` when they depend on POSIX commands/syntax such as `printf`, `yes`, `head`, `>&2`, `exit`, subshells, `sleep`, `mkdir -p`, or `cd . && pwd`.
- Add Windows-only runtime smoke tests guarded with `#[cfg(windows)]`, using PowerShell-native commands that should work in either `pwsh` or Windows PowerShell, for example `Write-Output ok`, `Write-Error err`, and `exit 7`.
- Add candidate-inspection tests that are platform-neutral where possible by passing explicit fake candidate arrays into the helper seam; keep actual OS-specific candidate construction assertions behind `#[cfg(unix)]` and `#[cfg(windows)]`.

**References**
- `src/tools/bash.rs`
- `src/tools/mod.rs`
- `src/tools/process.rs`
- `tests/foundation.rs` only if public integration coverage is needed; likely no change required.

**Acceptance criteria**
- Existing Unix tests continue to pass on Unix.
- Windows tests compile and are guarded so Unix CI is unaffected.
- A test proves Windows candidates are ordered `pwsh` before `powershell.exe`.
- A test proves the Windows argument vector contains `-NoProfile`, `-NonInteractive`, and `-Command` before the command text.
- A platform-neutral seam test proves that when the first candidate returns `ErrorKind::NotFound`, the helper attempts the next candidate (`pwsh` NotFound attempts `powershell.exe` for the Windows candidate list).
- A platform-neutral seam test proves that a non-`NotFound` spawn error from the first candidate is returned immediately and does not fall back to later candidates.
- A platform-neutral seam test proves that if every candidate returns `ErrorKind::NotFound`, the final candidate's error is returned.
- Windows-only runtime smoke tests under `#[cfg(windows)]` verify actual PowerShell execution for stdout, stderr, and non-zero exit handling when a Windows host is available.
- Existing schema stability assertions remain or become stricter.

**Guardrails**
- Do not require `pwsh` on Unix CI.
- Do not require `powershell.exe` or real Windows process spawning for platform-neutral fallback seam tests.
- Do not add fragile tests that depend on localized PowerShell error text.
- Do not broaden `tests/foundation.rs` unless there is a public crate API surface to verify.
- Do not add a separate PowerShell provider tool or public configuration knob just to make fallback testable.

**Verification**
- Targeted during implementation: `cargo test tools::tests::mvp_tool_specs_define_provider_order_and_bash_alias`
- Targeted during implementation: run the new fallback seam tests by exact test name, including the `NotFound` fallback, non-`NotFound` no-fallback, and final-`NotFound` error cases.
- Full suite in Task 6: `cargo test`

### Task 4 — Update model prompt guidance

**What**
- Add concise OS/shell guidance to the bundled tools prompt so models know:
  - The provider-visible tool remains `bash`/`shell`.
  - On Unix-like hosts, commands run through bash.
  - On Windows hosts, commands run through PowerShell.
  - Commands should use syntax appropriate for the host OS and avoid assuming POSIX tools on Windows.
- If the prompt builder needs dynamic OS insertion, implement the smallest template extension possible; otherwise use static cross-platform guidance in `prompts/tools.md`.
- Update prompt tests only if the rendered prompt content or supported template variables change.

**References**
- `prompts/tools.md`
- `src/agent/prompt.rs`

**Acceptance criteria**
- Bundled system prompt includes platform-aware shell guidance.
- Prompt rendering still supports existing user overrides and tests.
- `render_tools_list()` may remain `bash/shell`; no provider-visible rename required.

**Guardrails**
- Do not add complex prompt templating unless static guidance is insufficient.
- Do not make prompt guidance claim OS sandboxing.
- Do not rename the tool in model-facing list away from `bash/shell`.

**Verification**
- Existing prompt tests pass under `cargo test`.
- If a new assertion is added, verify rendered prompt contains the Windows/PowerShell guidance.

### Task 5 — Update README documentation

**What**
- Update user-facing docs to describe platform-aware shell behavior.
- Keep `bash`/`shell` as the documented built-in tool names.
- Clarify that Unix uses bash and Windows uses PowerShell internally while preserving the existing warning that it is not an OS sandbox.
- Adjust examples only where needed; avoid converting the whole README to Windows-specific instructions.

**References**
- `README.md`

**Acceptance criteria**
- Built-in tools section documents `bash`/`shell` as platform-aware.
- Security/limitations sections still state the shell tool is cwd-scoped by conservative preflight, not sandboxed.
- No documentation implies a separate provider-visible PowerShell tool exists.

**Guardrails**
- Do not document a new config option or external dependency.
- Do not claim full Windows parity beyond PowerShell execution path and guarded tests.

**Verification**
- Manual README review during implementation.
- `cargo test` covers no README content directly unless a doc-specific assertion is added.

### Task 6 — Run verification and handle failures

**What**
- Re-read modified files after edits.
- Run the standard verification commands requested by the caller.
- If a Unix-only test fails because it was not cfg-guarded, add the proper guard or make it platform-neutral.
- If Windows compilation issues are suspected but no Windows host is available, report that explicitly and point to cfg-guarded tests as compile-time coverage only on Windows.

**References**
- `src/tools/bash.rs`
- `src/tools/process.rs`
- `src/tools/capability.rs`
- `src/agent/prompt.rs`
- `prompts/tools.md`
- `README.md`
- `src/tools/mod.rs`
- `tests/foundation.rs` if touched

**Acceptance criteria**
- `cargo fmt --check` passes.
- `cargo check` passes.
- `cargo test` passes on the available Unix host.
- Any unverified Windows runtime behavior is explicitly reported if not run on Windows.

**Guardrails**
- Do not suppress type errors with `as any`-style equivalents or ignored lints.
- Do not mark Windows runtime execution verified unless actually run on Windows.
- Do not add `cargo clippy` as mandatory unless the implementer chooses extra verification; caller requested fmt/check/test.

**Verification**
```sh
cargo fmt --check
cargo check
cargo test
```

## Platform cfg caveats

- `#[cfg(unix)]`: retain `/bin/bash -lc`, `std::os::unix::process::CommandExt`, process groups, Unix shell runtime tests, and process-tree termination tests.
- `#[cfg(windows)]`: PowerShell candidate selection and PowerShell-native runtime tests.
- `#[cfg(not(unix))]`: existing direct-child termination remains the timeout cleanup fallback; it will not kill arbitrary grandchildren like Unix process groups. Document or test only what the existing implementation can guarantee.
- `#[cfg(not(any(unix, windows)))]`: if the implementation needs an explicit fallback branch for unsupported/other targets, make behavior minimal and test only candidate-independent helper logic there; do not imply bash or PowerShell runtime availability.
- Avoid `#[cfg(not(unix))]` assertions that assume Windows specifically unless the implementation is truly Windows-specific.

## Risks and mitigations

- **PowerShell availability risk**: Windows PowerShell should exist on supported Windows hosts; `pwsh` may not. Mitigation: ordered fallback from `pwsh` to `powershell.exe` only on not-found spawn errors.
- **Syntax mismatch risk**: The provider-visible name remains `bash`, so models may emit POSIX syntax on Windows. Mitigation: prompt and README guidance explicitly instruct host-appropriate shell syntax.
- **Preflight false positives/negatives**: Current shell-like preflight is POSIX-flavored and conservative. Mitigation: keep it unchanged for this compatibility bugfix unless tests show Windows commands are blocked unnecessarily; if broader PowerShell parsing is needed, stop and request a separate design task.
- **Windows process-tree cleanup limitation**: Existing non-Unix cleanup kills only the direct child. Mitigation: do not claim descendant cleanup parity on Windows; keep timeout and direct child kill behavior tested where possible.

## Minimal verification strategy

1. Add/update focused unit tests around shell candidate construction and schema stability.
2. Run `cargo fmt --check`.
3. Run `cargo check`.
4. Run `cargo test` on the available host.
5. Report Windows runtime execution as unverified unless tests are run on Windows.
