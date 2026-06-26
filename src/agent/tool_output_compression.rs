use crate::{
    providers::ToolCall,
    tools::{
        ToolCapability, ToolOutputCompressionSettings, ToolResult, contract::metadata_key as meta,
    },
};
use serde_json::Value;

const STATUS_LINE_CAP: usize = 12;
const DIFF_FILE_CAP: usize = 20;
const DIAGNOSTIC_LINE_CAP: usize = 30;
const FAILURE_LINE_CAP: usize = 40;

pub(crate) fn provider_visible_tool_output(
    call: &ToolCall,
    result: &ToolResult,
    settings: &ToolOutputCompressionSettings,
) -> String {
    if let Some(output) = failed_tool_diagnostic_output(call, result) {
        return output;
    }
    if !settings.enabled || call.name != "bash" {
        return result.content.clone();
    }
    let Some(command) = command_text(call) else {
        return result.content.clone();
    };
    let Some(rule) = classify_bash_command(command) else {
        return result.content.clone();
    };
    let stdout = metadata_string(&result.metadata, meta::STDOUT)
        .map(str::to_string)
        .unwrap_or_else(|| fallback_section(&result.content, "stdout:\n", "\nstderr:\n"));
    let stderr = metadata_string(&result.metadata, meta::STDERR)
        .map(str::to_string)
        .unwrap_or_else(|| fallback_section(&result.content, "stderr:\n", ""));
    let summary = match rule {
        BashCompressionRule::GitStatus => compress_git_status(&stdout),
        BashCompressionRule::GitDiff => compress_git_diff(&stdout),
        BashCompressionRule::CargoCheck => compress_cargo_check(result, &stdout, &stderr),
        BashCompressionRule::CargoTest => compress_cargo_test(result, &stdout, &stderr),
    };
    if summary.trim().is_empty() {
        return result.content.clone();
    }
    format!(
        "[tool_output_compression]\ntool: bash\nrule: {}\ncommand: {}\nsuccess: {}\nexit_code: {}\nraw_stdout_bytes: {}\nraw_stderr_bytes: {}\nstdout_truncated: {}\nstderr_truncated: {}\ncompression: curated\n\n{}",
        rule.id(),
        command,
        result.success,
        exit_code_text(&result.metadata),
        stdout.len(),
        stderr.len(),
        metadata_bool(&result.metadata, meta::STDOUT_TRUNCATED),
        metadata_bool(&result.metadata, meta::STDERR_TRUNCATED),
        summary
    )
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum BashCompressionRule {
    GitStatus,
    GitDiff,
    CargoCheck,
    CargoTest,
}

impl BashCompressionRule {
    fn id(self) -> &'static str {
        match self {
            Self::GitStatus => "bash.git_status",
            Self::GitDiff => "bash.git_diff",
            Self::CargoCheck => "bash.cargo_check",
            Self::CargoTest => "bash.cargo_test",
        }
    }
}

fn command_text(call: &ToolCall) -> Option<&str> {
    call.arguments
        .get("command")
        .or_else(|| call.arguments.get("cmd"))
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|command| !command.is_empty())
}

fn classify_bash_command(command: &str) -> Option<BashCompressionRule> {
    if contains_shell_operator(command) {
        return None;
    }
    let tokens = command.split_whitespace().collect::<Vec<_>>();
    match tokens.as_slice() {
        ["git", "status", rest @ ..] if rest.iter().all(|token| is_git_status_arg(token)) => {
            Some(BashCompressionRule::GitStatus)
        }
        ["git", "diff", ..] => Some(BashCompressionRule::GitDiff),
        ["cargo", "check", ..] => Some(BashCompressionRule::CargoCheck),
        ["cargo", "test", ..] => Some(BashCompressionRule::CargoTest),
        _ => None,
    }
}

fn contains_shell_operator(command: &str) -> bool {
    ["&", "|", ";", ">", "<", "$(", "`", "\n", "\r"]
        .iter()
        .any(|operator| command.contains(operator))
}

fn is_git_status_arg(token: &str) -> bool {
    matches!(
        token,
        "--short" | "--porcelain" | "--porcelain=v1" | "-sb" | "--branch"
    )
}

fn compress_git_status(stdout: &str) -> String {
    let lines = non_empty_lines(stdout);
    let branch = lines.iter().find(|line| line.starts_with("## ")).copied();
    let status_lines = lines
        .iter()
        .copied()
        .filter(|line| !line.starts_with("## "))
        .collect::<Vec<_>>();
    let untracked = status_lines
        .iter()
        .filter(|line| line.trim_start().starts_with("??"))
        .count();
    let mut out = vec![format!("changed_files: {}", status_lines.len())];
    out.push(format!("untracked_files: {untracked}"));
    if let Some(branch) = branch {
        out.push(format!("branch: {branch}"));
    }
    out.push("status_lines:".to_string());
    out.extend(capped_prefixed(&status_lines, STATUS_LINE_CAP));
    out.join("\n")
}

fn compress_git_diff(stdout: &str) -> String {
    let lines = stdout.lines().collect::<Vec<_>>();
    let files = lines
        .iter()
        .filter_map(|line| line.strip_prefix("diff --git "))
        .filter_map(|line| line.split_whitespace().nth(1))
        .map(|path| path.strip_prefix("b/").unwrap_or(path))
        .collect::<Vec<_>>();
    let hunk_count = lines.iter().filter(|line| line.starts_with("@@")).count();
    let insertions = lines
        .iter()
        .filter(|line| line.starts_with('+') && !line.starts_with("+++"))
        .count();
    let deletions = lines
        .iter()
        .filter(|line| line.starts_with('-') && !line.starts_with("---"))
        .count();
    let stat_lines = lines
        .iter()
        .copied()
        .filter(|line| line.contains(" | ") || line.contains(" file changed"))
        .take(DIFF_FILE_CAP)
        .collect::<Vec<_>>();
    let mut out = vec![
        format!("files_touched: {}", files.len()),
        format!("hunks: {hunk_count}"),
        format!("insertions: {insertions}"),
        format!("deletions: {deletions}"),
        "files:".to_string(),
    ];
    out.extend(capped_prefixed(&files, DIFF_FILE_CAP));
    if !stat_lines.is_empty() {
        out.push("stat_lines:".to_string());
        out.extend(capped_prefixed(&stat_lines, DIFF_FILE_CAP));
    }
    out.join("\n")
}

fn compress_cargo_check(result: &ToolResult, stdout: &str, stderr: &str) -> String {
    let combined = combined_lines(stdout, stderr);
    let final_status = combined
        .iter()
        .rev()
        .find(|line| {
            line.contains("Finished ")
                || line.contains("could not compile")
                || line.contains("error:")
        })
        .copied();
    let mut out = cargo_header(result, &combined);
    if let Some(final_status) = final_status {
        out.push(format!("final_status: {}", final_status.trim()));
    }
    out.push("diagnostics:".to_string());
    out.extend(first_interesting_lines(&combined, DIAGNOSTIC_LINE_CAP));
    out.join("\n")
}

fn compress_cargo_test(result: &ToolResult, stdout: &str, stderr: &str) -> String {
    let combined = combined_lines(stdout, stderr);
    let test_results = combined
        .iter()
        .copied()
        .filter(|line| line.contains("test result:"))
        .collect::<Vec<_>>();
    let failing = combined
        .iter()
        .filter_map(|line| line.trim().strip_prefix("test "))
        .filter_map(|line| line.strip_suffix(" ... FAILED"))
        .collect::<Vec<_>>();
    let mut out = cargo_header(result, &combined);
    out.push("test_results:".to_string());
    out.extend(capped_prefixed(&test_results, STATUS_LINE_CAP));
    out.push("failing_tests:".to_string());
    out.extend(capped_prefixed(&failing, STATUS_LINE_CAP));
    out.push("failure_context:".to_string());
    out.extend(first_interesting_lines(&combined, FAILURE_LINE_CAP));
    out.join("\n")
}

fn cargo_header(result: &ToolResult, lines: &[&str]) -> Vec<String> {
    let warnings = lines
        .iter()
        .filter(|line| line.trim_start().starts_with("warning"))
        .count();
    let errors = lines
        .iter()
        .filter(|line| line.trim_start().starts_with("error"))
        .count();
    let mut codes = lines
        .iter()
        .filter_map(|line| line.split('[').nth(1))
        .filter_map(|rest| rest.split(']').next())
        .filter(|code| code.starts_with('E') && code[1..].chars().all(|c| c.is_ascii_digit()))
        .collect::<Vec<_>>();
    codes.sort_unstable();
    codes.dedup();
    vec![
        format!("exit_code: {}", exit_code_text(&result.metadata)),
        format!("warnings: {warnings}"),
        format!("errors: {errors}"),
        format!("compiler_error_codes: {}", codes.join(", ")),
    ]
}

fn non_empty_lines(text: &str) -> Vec<&str> {
    text.lines()
        .filter(|line| !line.trim().is_empty())
        .collect()
}

fn combined_lines<'a>(stdout: &'a str, stderr: &'a str) -> Vec<&'a str> {
    stdout
        .lines()
        .chain(stderr.lines())
        .filter(|line| !line.trim().is_empty())
        .collect()
}

fn capped_prefixed<T: AsRef<str>>(lines: &[T], cap: usize) -> Vec<String> {
    lines
        .iter()
        .take(cap)
        .map(|line| format!("- {}", line.as_ref()))
        .collect()
}

fn first_interesting_lines(lines: &[&str], cap: usize) -> Vec<String> {
    lines
        .iter()
        .copied()
        .filter(|line| {
            let trimmed = line.trim_start();
            trimmed.starts_with("error")
                || trimmed.starts_with("warning")
                || trimmed.starts_with("note")
                || trimmed.starts_with("help")
                || trimmed.starts_with("thread '")
                || trimmed.starts_with("failures:")
                || trimmed.starts_with("---- ")
                || trimmed.contains("panicked at")
                || trimmed.contains("FAILED")
                || trimmed.contains("could not compile")
        })
        .take(cap)
        .map(|line| format!("- {}", line.trim_end()))
        .collect()
}

fn failed_tool_diagnostic_output(call: &ToolCall, result: &ToolResult) -> Option<String> {
    if result.success
        || !result.content.trim().is_empty()
        || ToolCapability::from_dispatch_name(&call.name) != Some(ToolCapability::Grep)
    {
        return None;
    }
    metadata_string(&result.metadata, meta::STDERR)
        .filter(|stderr| !stderr.trim().is_empty())
        .or_else(|| {
            metadata_string(&result.metadata, meta::STDOUT)
                .filter(|stdout| !stdout.trim().is_empty())
        })
        .map(str::to_string)
}

fn metadata_string<'a>(metadata: &'a Value, key: &str) -> Option<&'a str> {
    metadata.get(key).and_then(Value::as_str)
}

fn metadata_bool(metadata: &Value, key: &str) -> bool {
    metadata.get(key).and_then(Value::as_bool).unwrap_or(false)
}

fn exit_code_text(metadata: &Value) -> String {
    metadata
        .get(meta::EXIT_CODE)
        .and_then(Value::as_i64)
        .map(|code| code.to_string())
        .unwrap_or_else(|| "null".to_string())
}

fn fallback_section(content: &str, prefix: &str, suffix: &str) -> String {
    let Some(start) = content.find(prefix).map(|index| index + prefix.len()) else {
        return String::new();
    };
    if suffix.is_empty() {
        return content[start..].to_string();
    }
    content[start..]
        .find(suffix)
        .map(|end| content[start..start + end].to_string())
        .unwrap_or_else(|| content[start..].to_string())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tools::{ToolResultDisplay, ToolSettings};
    use serde_json::json;

    fn bash_call(command: &str) -> ToolCall {
        ToolCall {
            id: "call_1".to_string(),
            name: "bash".to_string(),
            arguments: json!({"command": command}),
        }
    }

    fn grep_call(name: &str, pattern: &str) -> ToolCall {
        ToolCall {
            id: "call_1".to_string(),
            name: name.to_string(),
            arguments: json!({"pattern": pattern, "path": "."}),
        }
    }

    fn bash_result(
        stdout: &str,
        stderr: &str,
        success: bool,
        exit_code: Option<i32>,
    ) -> ToolResult {
        ToolResult {
            tool_name: "bash".to_string(),
            success,
            content: format!("stdout:\n{stdout}\nstderr:\n{stderr}"),
            metadata: json!({
                "stdout": stdout,
                "stderr": stderr,
                "exit_code": exit_code,
                "stdout_truncated": false,
                "stderr_truncated": false
            }),
            display: ToolResultDisplay::default(),
        }
    }

    fn enabled() -> ToolOutputCompressionSettings {
        ToolOutputCompressionSettings { enabled: true }
    }

    #[test]
    fn disabled_passthrough_returns_exact_content() {
        let result = bash_result("M README.md\n", "", true, Some(0));
        let output = provider_visible_tool_output(
            &bash_call("git status --short"),
            &result,
            &ToolSettings::default().output_compression,
        );
        assert_eq!(output, result.content);
    }

    #[test]
    fn invalid_grep_regex_provider_output_includes_diagnostic() {
        let result = ToolResult {
            tool_name: "grep".to_string(),
            success: false,
            content: String::new(),
            metadata: json!({
                "stdout": "",
                "stderr": "regex parse error:\n    [unterminated character class\n",
            }),
            display: ToolResultDisplay::default(),
        };

        let output = provider_visible_tool_output(&grep_call("grep", "["), &result, &enabled());

        assert!(output.contains("regex parse error"));
        assert_eq!(result.content, "");
    }

    #[test]
    fn invalid_legacy_grep_regex_provider_output_includes_diagnostic() {
        let result = ToolResult {
            tool_name: "ffgrep".to_string(),
            success: false,
            content: String::new(),
            metadata: json!({
                "stdout": "",
                "stderr": "regex parse error:\n    [unterminated character class\n",
            }),
            display: ToolResultDisplay::default(),
        };

        let output = provider_visible_tool_output(&grep_call("ffgrep", "["), &result, &enabled());

        assert!(output.contains("regex parse error"));
        assert_eq!(result.content, "");
    }

    #[test]
    fn non_bash_and_unrecognized_passthrough() {
        let mut call = bash_call("echo hi");
        let result = bash_result("hi\n", "", true, Some(0));
        assert_eq!(
            provider_visible_tool_output(&call, &result, &enabled()),
            result.content
        );
        call.name = "read".to_string();
        assert_eq!(
            provider_visible_tool_output(&call, &result, &enabled()),
            result.content
        );
    }

    #[test]
    fn git_status_short_summary_counts_files() {
        let result = bash_result(
            "## main...origin/main [ahead 1]\n M src/lib.rs\n?? notes.md\n",
            "",
            true,
            Some(0),
        );
        let output = provider_visible_tool_output(
            &bash_call("git status --short --branch"),
            &result,
            &enabled(),
        );
        assert!(output.contains("rule: bash.git_status"));
        assert!(output.contains("changed_files: 2"));
        assert!(output.contains("untracked_files: 1"));
        assert!(output.contains("branch: ## main...origin/main [ahead 1]"));
    }

    #[test]
    fn git_diff_summary_counts_files_hunks_and_lines() {
        let stdout = "diff --git a/src/lib.rs b/src/lib.rs\n@@ -1 +1,2 @@\n-old\n+new\n+more\n";
        let output = provider_visible_tool_output(
            &bash_call("git diff -- src/lib.rs"),
            &bash_result(stdout, "", true, Some(0)),
            &enabled(),
        );
        assert!(output.contains("rule: bash.git_diff"));
        assert!(output.contains("files_touched: 1"));
        assert!(output.contains("hunks: 1"));
        assert!(output.contains("insertions: 2"));
        assert!(output.contains("deletions: 1"));
    }

    #[test]
    fn cargo_check_summary_includes_diagnostics() {
        let stderr = "error[E0425]: cannot find value `x` in this scope\nwarning: unused import: `Foo`\nerror: could not compile `demo`\n";
        let output = provider_visible_tool_output(
            &bash_call("cargo check --all-targets"),
            &bash_result("", stderr, false, Some(101)),
            &enabled(),
        );
        assert!(output.contains("rule: bash.cargo_check"));
        assert!(output.contains("exit_code: 101"));
        assert!(output.contains("warnings: 1"));
        assert!(output.contains("errors: 2"));
        assert!(output.contains("compiler_error_codes: E0425"));
    }

    #[test]
    fn cargo_test_summary_includes_failures() {
        let stdout = "test tests::fails ... FAILED\ntest result: FAILED. 0 passed; 1 failed\nfailures:\n---- tests::fails stdout ----\nthread 'tests::fails' panicked at src/lib.rs:1:1\n";
        let output = provider_visible_tool_output(
            &bash_call("cargo test tool_output_compression"),
            &bash_result(stdout, "", false, Some(101)),
            &enabled(),
        );
        assert!(output.contains("rule: bash.cargo_test"));
        assert!(output.contains("- tests::fails"));
        assert!(output.contains("test result: FAILED"));
        assert!(output.contains("panicked at"));
    }

    #[test]
    fn compound_shell_command_rejected() {
        let result = bash_result("M README.md\n", "", true, Some(0));
        let output = provider_visible_tool_output(
            &bash_call("git status --short && git diff"),
            &result,
            &enabled(),
        );
        assert_eq!(output, result.content);
    }

    #[test]
    fn newline_compound_command_rejected() {
        let result = bash_result("test output\n", "", true, Some(0));
        let output = provider_visible_tool_output(
            &bash_call("cargo test\ncat target.log"),
            &result,
            &enabled(),
        );
        assert_eq!(output, result.content);
    }

    #[test]
    fn carriage_return_compound_command_rejected() {
        let result = bash_result("check output\n", "", true, Some(0));
        let output = provider_visible_tool_output(
            &bash_call("cargo check\rcat target.log"),
            &result,
            &enabled(),
        );
        assert_eq!(output, result.content);
    }

    #[test]
    fn single_ampersand_compound_command_rejected() {
        let result = bash_result("diff output\n", "", true, Some(0));
        let output = provider_visible_tool_output(
            &bash_call("git diff & cat target.log"),
            &result,
            &enabled(),
        );
        assert_eq!(output, result.content);
    }
}
