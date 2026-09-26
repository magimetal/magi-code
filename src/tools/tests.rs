use super::*;
use crate::{
    subagents::DEFAULT_SUBAGENT_MAX_DEPTH,
    tools::args::{
        BASH_STDERR_MAX_BYTES, BASH_STDOUT_MAX_BYTES, FILE_READ_DEFAULT_LINES, FILE_READ_MAX_BYTES,
        FILE_READ_MAX_FILES, FILE_WRITE_MAX_BYTES,
    },
};
use serde_json::json;
use std::{
    fs,
    sync::{Arc, Mutex},
};
#[cfg(unix)]
use std::{thread, time::Duration};
use tempfile::TempDir;

fn runtime() -> (TempDir, ToolRuntime) {
    let temp = TempDir::new().unwrap();
    let runtime = ToolRuntime::new(temp.path()).unwrap();
    (temp, runtime)
}

pub(super) fn runtime_with_skill(temp: &TempDir, name: &str, content: &str) -> ToolRuntime {
    let skill_dir = temp.path().join("skills").join(name);
    fs::create_dir_all(&skill_dir).unwrap();
    fs::write(skill_dir.join("SKILL.md"), content).unwrap();
    let skill = crate::skills::load_skill_descriptor(&skill_dir.join("SKILL.md")).unwrap();
    let mut skills = std::collections::BTreeMap::new();
    skills.insert(name.to_string(), skill);
    ToolRuntime::new(temp.path())
        .unwrap()
        .with_skills(&crate::skills::SkillDiscovery {
            skills,
            diagnostics: Vec::new(),
        })
}

mod bash;
mod edit_write;
mod grep_search;
mod list_files;
mod misc;
mod read;
mod settings;
mod subagents;
