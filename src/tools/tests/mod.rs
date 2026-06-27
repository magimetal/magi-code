use super::*;
use crate::{
    agent::cancellation::AgentCancellation,
    subagents::DEFAULT_SUBAGENT_MAX_DEPTH,
    tools::args::{
        BASH_STDERR_MAX_BYTES, BASH_STDOUT_MAX_BYTES, EditArgs, FILE_EDIT_MAX_COUNT,
        FILE_EDIT_TEXT_MAX_BYTES, FILE_READ_MAX_BYTES, FILE_READ_MAX_FILES, FILE_READ_MAX_LINES,
        FILE_WRITE_MAX_BYTES, GrepFallbackLimits, WebSearchArgs,
    },
};
use serde_json::json;
use std::{
    fs,
    path::Path,
    sync::{Arc, Mutex},
    thread,
    time::Duration,
};
use tempfile::TempDir;

#[cfg(unix)]
fn make_executable(path: &Path) {
    use std::os::unix::fs::PermissionsExt;
    let mut permissions = fs::metadata(path).unwrap().permissions();
    permissions.set_mode(0o755);
    fs::set_permissions(path, permissions).unwrap();
}

fn runtime() -> (TempDir, ToolRuntime) {
    let temp = TempDir::new().unwrap();
    let runtime = ToolRuntime::new(temp.path()).unwrap();
    (temp, runtime)
}

mod bash;
mod edit_write;
mod grep_search;
mod list_files;
mod misc;
mod read;
mod settings;
mod subagents;
