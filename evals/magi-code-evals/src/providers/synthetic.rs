use eval_core::ToolCall;
use serde_json::Value;

const PLACEHOLDER_RESULT: &str = "[eval harness: simulated tool result]";

pub(crate) fn synthetic_result(call: &ToolCall) -> String {
    if call.name == "read" {
        synthetic_read_result(&call.args)
    } else {
        PLACEHOLDER_RESULT.to_owned()
    }
}

fn synthetic_read_result(args: &Value) -> String {
    let paths = args
        .get("paths")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(Value::as_str);
    let mut output = String::new();
    for path in paths {
        output.push_str(&format!("--- {path} ---\n"));
        output.push_str(synthetic_file_content(path));
        output.push('\n');
    }
    if output.is_empty() {
        return PLACEHOLDER_RESULT.to_owned();
    }
    output
}

fn synthetic_file_content(path: &str) -> &'static str {
    match path {
        "README.md" => {
            "# magi-code\n\nold heading\n\nA Rust CLI coding agent.\n"
        }
        "src/lib.rs" => {
            "pub fn old_name() {}\n\npub fn run_from_env() {}\n"
        }
        "docs/notes.md" => {
            "# Notes\n\n- TODO: fix parser\n- TODO: update docs\n- TODO: add tests\n"
        }
        "Cargo.toml" => {
            "[package]\nname = \"magi-code\"\nversion = \"0.1.0\"\nedition = \"2021\"\n"
        }
        _ => "[eval harness: file content placeholder]",
    }
}
