mod agent;
mod appearance;
mod auth;
mod bash_mode;
mod browser;
mod cancellation;
mod checkpoints;
mod cli;
mod code_mode;
mod commands;
mod compaction;
pub mod config;
pub mod context;
mod credentials;
mod diff_review;
mod hash;
mod herdr;
mod hex;
mod hooks;
mod http_body;
mod instructions;
mod local_agent;
mod lsp;
mod mcp;
mod model_catalog;
mod output;
mod path_utils;
mod persistence;
mod primary_agents;
mod process_environment;
#[cfg(test)]
mod profiling;
mod progressive_session_maintenance;
mod prompt_file;
mod protection;
mod provider_ids;
mod providers;
mod rendering;
mod runtime_context;
mod security;
mod session_titles;
pub mod sessions;
mod shell;
mod skills;
mod subagents;
mod summarizer;
mod thinking;
mod thread_join;
mod tool_contract;
mod tool_output_measurement;
mod tools;
mod tui;
mod typesafe;
mod updates;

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
    match run_from_env_inner() {
        Ok(()) => std::process::ExitCode::SUCCESS,
        Err(error) => {
            if !error.as_error().is::<local_agent::TransportStopped>() {
                eprintln!("Error: {:?}", error.as_error());
            }
            error.exit_code()
        }
    }
}

fn run_from_env_inner() -> crate::cli::AppResult<()> {
    // Claude CLI launches this binary as its inventory-only MCP server; dispatch before CLI parsing.
    if let Some(path) = std::env::var_os("MAGI_CLAUDE_INERT_MCP_INVENTORY") {
        return providers::claude_inert::serve_inventory(std::path::Path::new(&path))
            .map_err(crate::cli::AppError::runtime);
    }
    let args = cli::CliArgs::parse();
    cli::run(args)
}
