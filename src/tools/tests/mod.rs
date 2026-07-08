use super::*;
use crate::{
    subagents::DEFAULT_SUBAGENT_MAX_DEPTH,
    tools::args::{
        BASH_STDERR_MAX_BYTES, BASH_STDOUT_MAX_BYTES, EditArgs, FILE_EDIT_MAX_COUNT,
        FILE_EDIT_TEXT_MAX_BYTES, FILE_READ_MAX_BYTES, FILE_READ_MAX_FILES, FILE_READ_MAX_LINES,
        FILE_WRITE_MAX_BYTES, WebSearchArgs,
    },
};
use serde_json::json;
use std::{
    fs,
    sync::{Arc, Mutex},
    thread,
    time::Duration,
};
use tempfile::TempDir;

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
