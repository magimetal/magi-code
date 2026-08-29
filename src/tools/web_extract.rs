use super::{
    ToolResult, ToolResultDisplay,
    args::{
        WEB_EXTRACT_MAX_INPUT_BYTES, WEB_EXTRACT_STDERR_MAX_BYTES, WEB_EXTRACT_STDOUT_MAX_BYTES,
        WEB_EXTRACT_TIMEOUT_SECS, WebExtractArgs, WebExtractField, WebExtractOperation,
    },
    ax::AxExecutable,
    contract::{metadata_key as meta, tool_name},
    process::{
        BoundedChildProcessLimits, BoundedChildProcessOutput, PIPE_READER_JOIN_TIMEOUT,
        recv_thread_completion_with_timeout, run_bounded_child_process,
        terminate_child_tree_and_wait,
    },
    url_fetch::{StaticHtmlFetchOutput, fetch_static_html},
};
use crate::{
    agent::cancellation::AgentCancellation,
    output::{is_credential_like_key, sanitize_display_text},
    process_environment::{self, SubprocessEnvProfile},
};
use serde_json::{Value, json};
use std::{
    io::{self, Write},
    process::{Command, Stdio},
    sync::mpsc,
    thread::{self, JoinHandle},
    time::Duration,
};

#[cfg(unix)]
use std::os::unix::process::CommandExt;

const AX_SOURCE_STDIN: &str = "-";
const AX_OUTPUT_TRUNCATION_MARKER: &str = "\n[web_extract output truncated]";
const AX_RAW_HTML_REDACTION_MARKER: &str = "<raw HTML redacted>";

/// Fetch protected static HTML first, then run the already-detected absolute ax executable
/// against that HTML through stdin.
pub(crate) fn web_extract(
    args: WebExtractArgs,
    ax: &AxExecutable,
    cancellation: &AgentCancellation,
) -> anyhow::Result<ToolResult> {
    let args = args.validate()?;
    cancellation.check()?;
    let fetched = fetch_static_html(&args.url, cancellation)?;
    execute_ax_with_html(&args, ax, &fetched, cancellation)
}

fn execute_ax_with_html(
    args: &WebExtractArgs,
    ax: &AxExecutable,
    fetched: &StaticHtmlFetchOutput,
    cancellation: &AgentCancellation,
) -> anyhow::Result<ToolResult> {
    cancellation.check()?;
    if fetched.html.len() > WEB_EXTRACT_MAX_INPUT_BYTES {
        anyhow::bail!("web_extract HTML input exceeded {WEB_EXTRACT_MAX_INPUT_BYTES} bytes");
    }
    let command_args = build_ax_arguments(args)?;
    let limits = BoundedChildProcessLimits {
        stdout_max_bytes: WEB_EXTRACT_STDOUT_MAX_BYTES,
        stderr_max_bytes: WEB_EXTRACT_STDERR_MAX_BYTES,
        timeout: Duration::from_secs(WEB_EXTRACT_TIMEOUT_SECS),
        poll_interval: Duration::from_millis(20),
    };
    let (output, stdin_writer) = run_ax_process(
        ax,
        &command_args,
        fetched.html.as_bytes(),
        limits,
        cancellation,
    )?;
    Ok(ax_tool_result(args, ax, fetched, output, stdin_writer))
}

fn build_ax_arguments(args: &WebExtractArgs) -> anyhow::Result<Vec<String>> {
    let args = args.clone().validate()?;
    let mut command_args = vec![AX_SOURCE_STDIN.to_string()];
    let selector = match args.operation {
        WebExtractOperation::Outline => {
            command_args.push("--outline".to_string());
            None
        }
        WebExtractOperation::Locate => {
            let query = args.query.expect("validated locate query");
            command_args.push(format!("--locate={query}"));
            None
        }
        WebExtractOperation::Text => {
            command_args.push("--text".to_string());
            args.selector
        }
        WebExtractOperation::Attribute => {
            let attribute = args.attribute.expect("validated attribute name");
            command_args.push(format!("--attr={attribute}"));
            args.selector
        }
        WebExtractOperation::Count => {
            command_args.push("--count".to_string());
            args.selector
        }
        WebExtractOperation::Rows => {
            command_args.push("--row".to_string());
            command_args.push(row_spec(
                args.fields.as_deref().expect("validated row fields"),
            ));
            command_args.push("--json-envelope".to_string());
            args.selector
        }
        WebExtractOperation::Table => {
            command_args.push("--table".to_string());
            command_args.push("--json-envelope".to_string());
            args.selector
        }
    };

    if !matches!(args.operation, WebExtractOperation::Count) {
        if let Some(limit) = args.limit {
            command_args.push("--limit".to_string());
            command_args.push(limit.to_string());
        }
        if let Some(offset) = args.offset {
            command_args.push("--offset".to_string());
            command_args.push(offset.to_string());
        }
    }

    if let Some(selector) = selector {
        // Keep the selector positional while preventing a selector beginning with '-'
        // from being interpreted as another ax option. All flags are generated above.
        command_args.push("--".to_string());
        command_args.push(selector);
    }
    Ok(command_args)
}

fn row_spec(fields: &[WebExtractField]) -> String {
    fields
        .iter()
        .map(|field| {
            let mut spec = format!("{}={}", field.name, field.selector);
            if let Some(attribute) = &field.attribute {
                spec.push('@');
                spec.push_str(attribute);
            }
            spec
        })
        .collect::<Vec<_>>()
        .join(", ")
}

fn run_ax_process(
    ax: &AxExecutable,
    command_args: &[String],
    html: &[u8],
    limits: BoundedChildProcessLimits,
    cancellation: &AgentCancellation,
) -> anyhow::Result<(BoundedChildProcessOutput, StdinWriterOutcome)> {
    if !ax.path.is_absolute() {
        anyhow::bail!("web_extract requires an absolute ax executable path");
    }
    cancellation.check()?;

    let mut command = Command::new(&ax.path);
    command
        .args(command_args)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    process_environment::apply_profile(&mut command, SubprocessEnvProfile::WebExtractAx);
    #[cfg(unix)]
    command.process_group(0);

    let mut child = command
        .spawn()
        .map_err(|error| anyhow::anyhow!("web_extract ax spawn failed: {error}"))?;
    let stdin = child
        .stdin
        .take()
        .ok_or_else(|| anyhow::anyhow!("web_extract ax stdin pipe unavailable"))?;
    let (writer_sender, writer_receiver) = mpsc::sync_channel(1);
    let input = html.to_vec();
    let writer_handle = match thread::Builder::new()
        .name("web-extract-stdin".to_string())
        .spawn(move || {
            let mut stdin = stdin;
            let result = stdin.write_all(&input);
            drop(stdin);
            let _ = writer_sender.send(result);
        }) {
        Ok(handle) => handle,
        Err(error) => {
            let _ = terminate_child_tree_and_wait(&mut child);
            return Err(anyhow::anyhow!(
                "web_extract stdin writer spawn failed: {error}"
            ));
        }
    };

    let process_result = run_bounded_child_process(child, limits, cancellation);
    let stdin_writer = wait_for_stdin_writer(writer_receiver, writer_handle);
    let output = process_result?;
    Ok((output, stdin_writer))
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum StdinWriterOutcome {
    Complete,
    Failed,
    Incomplete,
}

fn wait_for_stdin_writer(
    receiver: mpsc::Receiver<io::Result<()>>,
    join_handle: JoinHandle<()>,
) -> StdinWriterOutcome {
    match recv_thread_completion_with_timeout(&receiver, PIPE_READER_JOIN_TIMEOUT) {
        Some(Ok(())) => {
            let _ = join_handle.join();
            StdinWriterOutcome::Complete
        }
        Some(Err(_)) => {
            let _ = join_handle.join();
            StdinWriterOutcome::Failed
        }
        None => StdinWriterOutcome::Incomplete,
    }
}

fn ax_tool_result(
    args: &WebExtractArgs,
    ax: &AxExecutable,
    fetched: &StaticHtmlFetchOutput,
    output: BoundedChildProcessOutput,
    stdin_writer: StdinWriterOutcome,
) -> ToolResult {
    let mut cleanup_warning = output.cleanup_warning.as_deref().map(sanitize_display_text);
    if stdin_writer == StdinWriterOutcome::Incomplete {
        append_warning(
            &mut cleanup_warning,
            "web_extract stdin writer did not exit within cleanup grace period",
        );
    }
    let stdin_write_failed = stdin_writer == StdinWriterOutcome::Failed;
    let status_success = output
        .status
        .as_ref()
        .is_some_and(|status| status.success());
    let truncated = output.stdout_truncated || output.stderr_truncated;
    let success = status_success
        && !output.timed_out
        && !truncated
        && cleanup_warning.is_none()
        && !stdin_write_failed;
    let exit_code = output.status.as_ref().and_then(|status| status.code());

    // A failed ax run may echo arbitrary portions of the fetched document. Do not try to
    // redact partial HTML: failed output is never returned or stored, including metadata.
    let (content, stdout, stderr) = if success {
        let stdout = sanitize_ax_stdout(
            args.operation,
            &output.stdout,
            &fetched.html,
            WEB_EXTRACT_STDOUT_MAX_BYTES,
        );
        let stderr = sanitize_and_bound_ax_output(
            &output.stderr,
            &fetched.html,
            WEB_EXTRACT_STDERR_MAX_BYTES,
        );
        let content = if output.stdout.is_empty() {
            stderr.clone()
        } else {
            stdout.clone()
        };
        (
            bound_text(&content, WEB_EXTRACT_STDOUT_MAX_BYTES),
            Some(stdout),
            Some(stderr),
        )
    } else {
        (
            ax_failure_message(
                exit_code,
                status_success,
                output.timed_out,
                truncated,
                stdin_writer,
                cleanup_warning.is_some(),
            ),
            None,
            None,
        )
    };
    let url = sanitize_display_text(fetched.final_url.as_str());
    let content_type = sanitize_display_text(&fetched.content_type);
    let engine_version = sanitize_display_text(&ax.version);

    ToolResult {
        tool_name: tool_name::WEB_EXTRACT.to_string(),
        success,
        content,
        metadata: json!({
            meta::ENGINE: "ax",
            meta::ENGINE_VERSION: engine_version,
            meta::URL: url,
            meta::OPERATION: args.operation.as_str(),
            meta::STATUS: fetched.status.as_u16(),
            meta::CONTENT_TYPE: content_type,
            meta::BYTES: fetched.bytes,
            meta::EXIT_CODE: exit_code,
            meta::TIMED_OUT: output.timed_out,
            meta::TRUNCATED: truncated,
            meta::STDOUT: stdout,
            meta::STDERR: stderr,
            meta::STDOUT_TRUNCATED: output.stdout_truncated,
            meta::STDERR_TRUNCATED: output.stderr_truncated,
            meta::STDOUT_LIMIT_BYTES: WEB_EXTRACT_STDOUT_MAX_BYTES,
            meta::STDERR_LIMIT_BYTES: WEB_EXTRACT_STDERR_MAX_BYTES,
            meta::CLEANUP_WARNING: cleanup_warning,
            "stdin_write_failed": stdin_write_failed,
        }),
        display: ToolResultDisplay::default(),
    }
}

fn ax_failure_message(
    exit_code: Option<i32>,
    status_success: bool,
    timed_out: bool,
    truncated: bool,
    stdin_writer: StdinWriterOutcome,
    cleanup_warning: bool,
) -> String {
    let mut categories = Vec::new();
    if !status_success {
        categories.push(match exit_code {
            Some(code) => format!("exit code {code}"),
            None => "exit status unavailable".to_string(),
        });
    }
    if timed_out {
        categories.push("timed out".to_string());
    }
    if truncated {
        categories.push("output truncated".to_string());
    }
    match stdin_writer {
        StdinWriterOutcome::Failed => categories.push("stdin write failed".to_string()),
        StdinWriterOutcome::Incomplete => categories.push("stdin cleanup incomplete".to_string()),
        StdinWriterOutcome::Complete => {}
    }
    if cleanup_warning {
        categories.push("process cleanup incomplete".to_string());
    }
    if categories.is_empty() {
        categories.push("incomplete result".to_string());
    }
    format!(
        "web_extract failed ({}); retry with a smaller page or a narrower selector",
        categories.join(", ")
    )
}

fn append_warning(slot: &mut Option<String>, warning: &str) {
    match slot {
        Some(existing) => {
            existing.push_str("; ");
            existing.push_str(warning);
        }
        None => *slot = Some(warning.to_string()),
    }
}

fn sanitize_ax_stdout(
    operation: WebExtractOperation,
    text: &str,
    html: &str,
    max_bytes: usize,
) -> String {
    if matches!(
        operation,
        WebExtractOperation::Rows | WebExtractOperation::Table
    ) && let Some(safe_json) = sanitize_json_ax_output(text, html, max_bytes)
    {
        return safe_json;
    }
    sanitize_and_bound_ax_output(text, html, max_bytes)
}

fn sanitize_json_ax_output(text: &str, html: &str, max_bytes: usize) -> Option<String> {
    let mut value = serde_json::from_str::<Value>(text).ok()?;
    let safe_html = sanitize_display_text(html);
    sanitize_json_value(&mut value, &safe_html);
    serialize_bounded_json(&mut value, text.ends_with('\n'), max_bytes)
}

fn sanitize_json_value(value: &mut Value, safe_html: &str) {
    match value {
        Value::Object(object) => {
            for (key, child) in object.iter_mut() {
                if is_credential_like_key(key) {
                    *child = Value::String("<redacted>".to_string());
                } else {
                    sanitize_json_value(child, safe_html);
                }
            }
        }
        Value::Array(values) => {
            for value in values {
                sanitize_json_value(value, safe_html);
            }
        }
        Value::String(text) => {
            *text = sanitize_ax_text(text, safe_html);
        }
        Value::Null | Value::Bool(_) | Value::Number(_) => {}
    }
}

fn serialize_bounded_json(
    value: &mut Value,
    preserve_trailing_newline: bool,
    max_bytes: usize,
) -> Option<String> {
    let mut serialized = serde_json::to_string(value).ok()?;
    if serialized.len() > max_bytes {
        compact_json_value(value);
        serialized = serde_json::to_string(value).ok()?;
    }
    if serialized.len() > max_bytes {
        let fallback = match value {
            Value::Object(_) if max_bytes >= 2 => Value::Object(serde_json::Map::new()),
            Value::Array(_) if max_bytes >= 2 => Value::Array(Vec::new()),
            _ if max_bytes >= 1 => Value::Number(0.into()),
            _ => return None,
        };
        *value = fallback;
        serialized = serde_json::to_string(value).ok()?;
    }
    if serialized.len() > max_bytes {
        return None;
    }
    if preserve_trailing_newline && serialized.len() < max_bytes {
        serialized.push('\n');
    }
    Some(serialized)
}

fn compact_json_value(value: &mut Value) {
    match value {
        Value::Object(object) => {
            for child in object.values_mut() {
                compact_json_value(child);
            }
        }
        Value::Array(values) => {
            for child in values {
                compact_json_value(child);
            }
        }
        Value::String(text) => text.clear(),
        Value::Null | Value::Bool(_) | Value::Number(_) => {}
    }
}

fn sanitize_ax_text(text: &str, safe_html: &str) -> String {
    let mut safe = sanitize_display_text(text);
    if !safe_html.is_empty() {
        safe = safe.replace(safe_html, AX_RAW_HTML_REDACTION_MARKER);
    }
    safe
}

fn sanitize_and_bound_ax_output(text: &str, html: &str, max_bytes: usize) -> String {
    let safe_html = sanitize_display_text(html);
    let safe = sanitize_ax_text(text, &safe_html);
    bound_text(&safe, max_bytes)
}

fn bound_text(text: &str, max_bytes: usize) -> String {
    if text.len() <= max_bytes {
        return text.to_string();
    }
    if max_bytes <= AX_OUTPUT_TRUNCATION_MARKER.len() {
        return truncate_to_char_boundary(AX_OUTPUT_TRUNCATION_MARKER, max_bytes).to_string();
    }
    let text_limit = max_bytes - AX_OUTPUT_TRUNCATION_MARKER.len();
    format!(
        "{}{}",
        truncate_to_char_boundary(text, text_limit),
        AX_OUTPUT_TRUNCATION_MARKER
    )
}

fn truncate_to_char_boundary(text: &str, max_bytes: usize) -> &str {
    if text.len() <= max_bytes {
        return text;
    }
    let mut end = max_bytes;
    while end > 0 && !text.is_char_boundary(end) {
        end -= 1;
    }
    &text[..end]
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tools::args::WebExtractOperation;
    use reqwest::{StatusCode, Url};
    use serde_json::json;
    use std::{
        fs,
        path::{Path, PathBuf},
        sync::{Arc, atomic::AtomicBool},
        thread,
        time::{Duration, Instant},
    };
    use tempfile::TempDir;

    fn base_args(operation: WebExtractOperation) -> WebExtractArgs {
        WebExtractArgs {
            url: "https://example.test/article".to_string(),
            operation,
            query: None,
            selector: None,
            attribute: None,
            fields: None,
            limit: None,
            offset: None,
        }
    }

    fn fetched(html: &str) -> StaticHtmlFetchOutput {
        StaticHtmlFetchOutput {
            html: html.to_string(),
            status: StatusCode::OK,
            content_type: "text/html; charset=utf-8".to_string(),
            final_url: Url::parse("https://example.test/article").unwrap(),
            bytes: html.len(),
        }
    }

    fn executable(path: &Path) -> AxExecutable {
        AxExecutable {
            path: fs::canonicalize(path).unwrap(),
            version: "0.1.25".to_string(),
        }
    }

    #[cfg(unix)]
    fn make_executable(path: &Path) {
        use std::os::unix::fs::PermissionsExt;
        let mut permissions = fs::metadata(path).unwrap().permissions();
        permissions.set_mode(0o755);
        fs::set_permissions(path, permissions).unwrap();
    }

    #[cfg(unix)]
    fn shell_quote(value: &Path) -> String {
        let value = value.to_string_lossy();
        format!("'{}'", value.replace('\'', "'\\''"))
    }

    #[cfg(unix)]
    fn fake_ax(temp: &TempDir, body: &str) -> PathBuf {
        let path = temp.path().join("fake-ax");
        fs::write(&path, format!("#!/bin/sh\n{body}\n")).unwrap();
        make_executable(&path);
        path
    }

    #[test]
    fn deserialization_is_strict_and_operations_are_lowercase() {
        let parsed: WebExtractArgs = serde_json::from_value::<WebExtractArgs>(json!({
            "url": " https://example.test/a ",
            "operation": "text",
            "selector": " .article "
        }))
        .unwrap()
        .validate()
        .unwrap();
        assert_eq!(parsed.url, "https://example.test/a");
        assert_eq!(parsed.selector.as_deref(), Some(".article"));
        assert_eq!(parsed.operation.as_str(), "text");
        assert!(
            serde_json::from_value::<WebExtractArgs>(json!({
                "url": "https://example.test",
                "operation": "text",
                "selector": ".x",
                "unknown": true
            }))
            .is_err()
        );
        assert!(
            serde_json::from_value::<WebExtractArgs>(json!({
                "url": "https://example.test",
                "operation": "text",
                "selector": ".x",
                "cssSelector": ".x"
            }))
            .is_err()
        );
    }

    #[test]
    fn validation_covers_operation_matrix() {
        let cases = [
            (base_args(WebExtractOperation::Outline), true),
            ({
                let mut args = base_args(WebExtractOperation::Outline);
                args.query = Some("needle".to_string());
                (args, false)
            }),
            ({
                let mut args = base_args(WebExtractOperation::Locate);
                args.query = Some("needle".to_string());
                (args, true)
            }),
            (base_args(WebExtractOperation::Locate), false),
            ({
                let mut args = base_args(WebExtractOperation::Text);
                args.selector = Some(".article".to_string());
                (args, true)
            }),
            (base_args(WebExtractOperation::Text), false),
            ({
                let mut args = base_args(WebExtractOperation::Attribute);
                args.selector = Some("a".to_string());
                args.attribute = Some("href".to_string());
                (args, true)
            }),
            ({
                let mut args = base_args(WebExtractOperation::Attribute);
                args.selector = Some("a".to_string());
                (args, false)
            }),
            ({
                let mut args = base_args(WebExtractOperation::Count);
                args.selector = Some(".item".to_string());
                (args, true)
            }),
            ({
                let mut args = base_args(WebExtractOperation::Rows);
                args.selector = Some(".item".to_string());
                args.fields = Some(vec![WebExtractField {
                    name: "title".to_string(),
                    selector: "h2".to_string(),
                    attribute: None,
                }]);
                (args, true)
            }),
            ({
                let mut args = base_args(WebExtractOperation::Table);
                args.selector = Some("table".to_string());
                (args, true)
            }),
        ];
        for (args, valid) in cases {
            let debug_args = format!("{args:?}");
            assert_eq!(args.validate().is_ok(), valid, "{debug_args}");
        }
    }

    #[test]
    fn validation_rejects_unsupported_pagination_and_row_delimiters() {
        let mut count = base_args(WebExtractOperation::Count);
        count.selector = Some(".item".to_string());
        count.limit = Some(1);
        assert!(count.validate().is_err());

        let mut rows = base_args(WebExtractOperation::Rows);
        rows.selector = Some(".item".to_string());
        rows.fields = Some(vec![WebExtractField {
            name: "title".to_string(),
            selector: ".title, .name".to_string(),
            attribute: None,
        }]);
        assert!(rows.validate().is_err());

        for name in ["1title", "title-name", "title@name", "标题"] {
            let mut rows = base_args(WebExtractOperation::Rows);
            rows.selector = Some(".item".to_string());
            rows.fields = Some(vec![WebExtractField {
                name: name.to_string(),
                selector: ".title".to_string(),
                attribute: None,
            }]);
            assert!(rows.validate().is_err(), "field name {name:?}");
        }

        let mut fields = base_args(WebExtractOperation::Rows);
        fields.selector = Some(".item".to_string());
        fields.fields = Some(vec![WebExtractField {
            name: "href".to_string(),
            selector: "a".to_string(),
            attribute: Some("href@raw".to_string()),
        }]);
        assert!(fields.validate().is_err());
    }

    #[test]
    fn validation_bounds_lengths_limits_and_url_credentials() {
        let mut query = base_args(WebExtractOperation::Locate);
        query.query = Some("x".repeat(513));
        assert!(query.validate().is_err());

        let mut limit = base_args(WebExtractOperation::Outline);
        limit.limit = Some(201);
        assert!(limit.validate().is_err());

        let mut offset = base_args(WebExtractOperation::Outline);
        offset.offset = Some(1_000_001);
        assert!(offset.validate().is_err());

        let mut url = base_args(WebExtractOperation::Outline);
        url.url = "https://user:password@example.test/".to_string();
        assert!(url.validate().is_err());
    }

    #[test]
    fn command_arguments_use_stdin_and_fixed_parser_flags() {
        let mut rows = base_args(WebExtractOperation::Rows);
        rows.selector = Some(".item".to_string());
        rows.limit = Some(3);
        rows.offset = Some(2);
        rows.fields = Some(vec![
            WebExtractField {
                name: "title".to_string(),
                selector: "h2".to_string(),
                attribute: None,
            },
            WebExtractField {
                name: "href".to_string(),
                selector: "a".to_string(),
                attribute: Some("href".to_string()),
            },
        ]);
        assert_eq!(
            build_ax_arguments(&rows).unwrap(),
            vec![
                "-",
                "--row",
                "title=h2, href=a@href",
                "--json-envelope",
                "--limit",
                "3",
                "--offset",
                "2",
                "--",
                ".item"
            ]
        );

        let mut locate = base_args(WebExtractOperation::Locate);
        locate.query = Some("--outline".to_string());
        locate.limit = Some(5);
        assert_eq!(
            build_ax_arguments(&locate).unwrap(),
            vec!["-", "--locate=--outline", "--limit", "5"]
        );
    }

    #[cfg(unix)]
    #[test]
    fn fake_ax_receives_exact_args_bounded_html_and_no_ambient_credentials() {
        let env = crate::test_support::env::env_lock();
        let key = "MAGI_CODE_WEB_EXTRACT_TEST_SECRET";
        let _saved_env = env.save(key);
        env.set_var(key, "leaked");
        let temp = TempDir::new().unwrap();
        let args_path = temp.path().join("args");
        let stdin_path = temp.path().join("stdin");
        let body = format!(
            "printf '%s\\n' \"$@\" > {}\n/bin/cat > {}\nprintf 'ok\\n'\nprintf '%s' \"${{MAGI_CODE_WEB_EXTRACT_TEST_SECRET:-missing}}\"",
            shell_quote(&args_path),
            shell_quote(&stdin_path),
        );
        let fake = fake_ax(&temp, &body);
        let mut args = base_args(WebExtractOperation::Text);
        args.selector = Some(".article".to_string());
        args.limit = Some(2);
        args = args.validate().unwrap();

        let result = execute_ax_with_html(
            &args,
            &executable(&fake),
            &fetched("<html><body>bounded</body></html>"),
            &AgentCancellation::default(),
        )
        .unwrap();

        assert!(result.success, "{}", result.content);
        assert_eq!(
            fs::read_to_string(&args_path).unwrap(),
            "-\n--text\n--limit\n2\n--\n.article\n"
        );
        assert_eq!(
            fs::read_to_string(&stdin_path).unwrap(),
            "<html><body>bounded</body></html>"
        );
        assert!(result.content.contains("ok"));
        assert!(result.content.contains("missing"));
        assert_eq!(result.metadata[meta::ENGINE], "ax");
        assert_eq!(result.metadata[meta::ENGINE_VERSION], "0.1.25");
        assert_eq!(result.metadata[meta::STATUS], 200);
        assert_eq!(result.metadata[meta::BYTES], 33);
        assert_eq!(result.metadata[meta::OPERATION], "text");
        assert_eq!(result.metadata[meta::EXIT_CODE], 0);
        assert_eq!(result.metadata[meta::TIMED_OUT], false);
        assert_eq!(result.metadata[meta::TRUNCATED], false);
    }

    #[cfg(unix)]
    #[test]
    fn successful_ax_json_stdout_is_content_and_stderr_is_metadata() {
        let temp = TempDir::new().unwrap();
        let body = "printf '%s\\n' '{\"items\":[{\"title\":\"Article\"}]}'\nprintf 'ax: routine diagnostic\\n' >&2\n/bin/cat >/dev/null";
        let fake = fake_ax(&temp, body);
        let args = base_args(WebExtractOperation::Outline).validate().unwrap();
        let result = execute_ax_with_html(
            &args,
            &executable(&fake),
            &fetched("<html><body>article</body></html>"),
            &AgentCancellation::default(),
        )
        .unwrap();
        let expected_stdout = "{\"items\":[{\"title\":\"Article\"}]}\n";

        assert!(result.success, "{}", result.content);
        assert_eq!(result.content, expected_stdout);
        assert!(serde_json::from_str::<serde_json::Value>(&result.content).is_ok());
        assert_eq!(result.metadata[meta::STDOUT], expected_stdout);
        assert_eq!(result.metadata[meta::STDERR], "ax: routine diagnostic\n");
    }

    #[cfg(unix)]
    #[test]
    fn rows_json_stdout_is_structurally_sanitized_without_stderr_fallback() {
        let temp = TempDir::new().unwrap();
        let body = "printf '%s\\n' '{\"rows\":[{\"token\":\"credential-value\",\"title\":\"sk-placeholder-value\",\"label\":\"Article\"}]}'\nprintf '\\033[31mroutine diagnostic\\033[0m\\n' >&2\n/bin/cat >/dev/null";
        let fake = fake_ax(&temp, body);
        let mut args = base_args(WebExtractOperation::Rows);
        args.selector = Some(".item".to_string());
        args.fields = Some(vec![WebExtractField {
            name: "token".to_string(),
            selector: ".token".to_string(),
            attribute: None,
        }]);
        let args = args.validate().unwrap();

        let result = execute_ax_with_html(
            &args,
            &executable(&fake),
            &fetched("<html><body>rows</body></html>"),
            &AgentCancellation::default(),
        )
        .unwrap();

        assert!(result.success, "{}", result.content);
        let parsed: serde_json::Value = serde_json::from_str(&result.content).unwrap();
        assert_eq!(parsed["rows"][0]["token"], json!("<redacted>"));
        assert_eq!(parsed["rows"][0]["title"], json!("<redacted>"));
        assert_eq!(result.metadata[meta::STDOUT], result.content);
        assert_eq!(result.metadata[meta::STDERR], "routine diagnostic\n");
        assert!(!result.content.contains("routine diagnostic"));
        assert!(!result.content.contains("credential-value"));
        assert!(!result.content.contains("sk-placeholder-value"));
    }

    #[cfg(unix)]
    #[test]
    fn nonempty_control_only_stdout_does_not_fall_back_to_stderr() {
        let temp = TempDir::new().unwrap();
        let body =
            "printf '\\033[31m\\033[0m'; printf 'stderr fallback\\n' >&2; /bin/cat >/dev/null";
        let fake = fake_ax(&temp, body);
        let args = base_args(WebExtractOperation::Outline).validate().unwrap();

        let result = execute_ax_with_html(
            &args,
            &executable(&fake),
            &fetched("<html></html>"),
            &AgentCancellation::default(),
        )
        .unwrap();

        assert!(result.success, "{}", result.content);
        assert_eq!(result.content, "");
        assert_eq!(result.metadata[meta::STDOUT], "");
        assert_eq!(result.metadata[meta::STDERR], "stderr fallback\n");
    }

    #[cfg(unix)]
    #[test]
    fn nonzero_ax_output_is_failed_without_raw_html_in_content_or_metadata() {
        let temp = TempDir::new().unwrap();
        let body = "printf '<html><body>private' >&2; /bin/cat >/dev/null; exit 7";
        let fake = fake_ax(&temp, body);
        let args = base_args(WebExtractOperation::Outline).validate().unwrap();
        let html = "<html><body>private page</body></html>";

        let result = execute_ax_with_html(
            &args,
            &executable(&fake),
            &fetched(html),
            &AgentCancellation::default(),
        )
        .unwrap();

        assert!(!result.success);
        assert!(result.content.contains("exit code 7"));
        assert!(!result.content.contains("<html><body>private"));
        assert!(!result.metadata.to_string().contains("<html><body>private"));
        assert!(result.metadata[meta::STDOUT].is_null());
        assert!(result.metadata[meta::STDERR].is_null());
        assert_eq!(result.metadata[meta::EXIT_CODE], 7);
    }

    #[cfg(unix)]
    #[test]
    fn controls_and_sensitive_ax_output_are_sanitized() {
        let temp = TempDir::new().unwrap();
        let secret = "sk-webExtractSecret123456";
        let body = format!("printf '\\033[31mtoken={secret}\\033[0m\\n'; /bin/cat >/dev/null");
        let fake = fake_ax(&temp, &body);
        let args = base_args(WebExtractOperation::Outline).validate().unwrap();
        let result = execute_ax_with_html(
            &args,
            &executable(&fake),
            &fetched("<html></html>"),
            &AgentCancellation::default(),
        )
        .unwrap();

        assert!(result.success, "{}", result.content);
        assert!(!result.content.contains('\u{1b}'));
        assert!(!result.content.contains(secret));
        assert!(result.content.contains("<redacted>"));
    }

    #[cfg(unix)]
    #[test]
    fn output_truncation_is_reported_as_failure() {
        let temp = TempDir::new().unwrap();
        let body = "/bin/dd if=/dev/zero bs=65537 count=1 2>/dev/null; /bin/cat >/dev/null";
        let fake = fake_ax(&temp, body);
        let args = base_args(WebExtractOperation::Outline).validate().unwrap();
        let result = execute_ax_with_html(
            &args,
            &executable(&fake),
            &fetched("<html></html>"),
            &AgentCancellation::default(),
        )
        .unwrap();

        assert!(!result.success);
        assert_eq!(result.metadata[meta::STDOUT_TRUNCATED], true);
        assert_eq!(result.metadata[meta::TRUNCATED], true);
        assert!(result.content.len() <= WEB_EXTRACT_STDOUT_MAX_BYTES);
        assert!(!result.content.contains('\0'));
    }

    #[cfg(unix)]
    #[test]
    fn timeout_and_cancellation_use_bounded_process_cleanup() {
        let temp = TempDir::new().unwrap();
        let fake = fake_ax(&temp, "/bin/sleep 5");
        let args = base_args(WebExtractOperation::Outline).validate().unwrap();
        let started = Instant::now();
        let timeout_result = run_ax_process(
            &executable(&fake),
            &build_ax_arguments(&args).unwrap(),
            b"<html></html>",
            BoundedChildProcessLimits {
                stdout_max_bytes: WEB_EXTRACT_STDOUT_MAX_BYTES,
                stderr_max_bytes: WEB_EXTRACT_STDERR_MAX_BYTES,
                timeout: Duration::from_millis(40),
                poll_interval: Duration::from_millis(5),
            },
            &AgentCancellation::default(),
        )
        .unwrap();
        assert!(timeout_result.0.timed_out);
        assert!(started.elapsed() < Duration::from_secs(3));

        let cancel_flag = Arc::new(AtomicBool::new(false));
        let cancellation = AgentCancellation::new(Arc::clone(&cancel_flag));
        let canceler = thread::spawn({
            let cancel_flag = Arc::clone(&cancel_flag);
            move || {
                thread::sleep(Duration::from_millis(40));
                cancel_flag.store(true, std::sync::atomic::Ordering::SeqCst);
            }
        });
        let error = execute_ax_with_html(
            &args,
            &executable(&fake),
            &fetched("<html></html>"),
            &cancellation,
        )
        .unwrap_err();
        canceler.join().unwrap();
        assert!(error.to_string().contains("prompt canceled"), "{error}");
    }

    #[test]
    fn result_sanitizer_bounds_utf8_without_exposing_input() {
        let html = "<html>secret</html>";
        let output =
            sanitize_and_bound_ax_output(&format!("{}{}", html, "界".repeat(100)), html, 32);
        assert!(!output.contains(html));
        assert!(output.is_char_boundary(output.len()));
        assert!(output.len() <= 32);
    }
}
