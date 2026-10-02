mod agent;
mod appearance;
mod bash_mode;
mod bash_protection;
mod cancellation;
mod checkpoints;
mod cli;
mod code_mode;
mod commands;
mod compaction;
pub mod config;
pub mod context;
mod diff_review;
mod fast;
mod hash;
mod herdr;
mod hex;
mod hooks;
mod http_body;
mod humanize_protection;
mod instructions;
mod login;
mod lsp;
mod mcp;
mod model_catalog;
mod output;
mod path_utils;
mod persistence;
mod primary_agents;
mod process_environment;
mod prompt_file;
mod prompt_injection_protection;
mod providers;
mod rendering;
mod security;
mod session_titles;
pub mod sessions;
mod shell;
mod skills;
mod subagents;
mod summarizer;
#[cfg(test)]
mod test_support;
mod thinking;
mod thread_join;
mod tool_display;
mod tool_output_measurement;
mod tools;
mod tui;
mod typesafe;
mod updates;
// Storage contract for dependent runtime integration (#775/#776); no runtime caller yet.
#[cfg_attr(not(test), expect(dead_code))]
mod workspaces;

// Intentional public API surface for the CLI crate. Keep additions and removals explicit:
// - `run_from_env()` and `run_from_env_with_exit_code()` are the supported binary entrypoints.
// - `config` exposes durable paths, settings, hooks, and custom-provider data.
// - `context` exposes context-budget and token-estimation helpers.
// - `sessions` exposes session managers, session IDs, and latest-title lookup.
// - `ChatMessage`, `MessageRole`, `Usage`, and `ThinkingLevel` are shared data contracts.
// Provider, auth, command, instruction, skill, agent, shell, subagent, TUI, rendering, and
// persistence internals stay private to the crate.

pub use providers::{ChatMessage, MessageRole, Usage};
pub use thinking::ThinkingLevel;

use anyhow::Result;
use clap::Parser;

pub fn run_from_env() -> Result<()> {
    run_from_env_inner().map_err(crate::cli::AppError::into_error)
}

pub fn run_from_env_with_exit_code() -> std::process::ExitCode {
    if let Some(path) = std::env::var_os("MAGI_CLAUDE_INERT_MCP_INVENTORY") {
        return match providers::claude_inert::serve_inventory(std::path::Path::new(&path)) {
            Ok(()) => std::process::ExitCode::SUCCESS,
            Err(_) => std::process::ExitCode::FAILURE,
        };
    }
    match run_from_env_inner() {
        Ok(()) => std::process::ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("Error: {:?}", error.as_error());
            error.exit_code()
        }
    }
}

fn run_from_env_inner() -> crate::cli::AppResult<()> {
    let args = cli::CliArgs::parse();
    cli::run(args)
}
