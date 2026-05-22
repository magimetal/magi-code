mod agent;
mod agent_runner;
mod cancellation;
mod cli;
pub mod commands;
pub mod config;
pub mod context;
mod hooks;
pub mod instructions;
mod login;
mod model_catalog;
mod output;
mod persistence;
mod primary_agents;
mod providers;
mod rendering;
mod self_update;
mod session_titles;
pub mod sessions;
mod shell;
pub mod skills;
mod subagents;
mod tool_display;
mod tools;
mod tui;
mod update_check;

// Intentional public API surface for the MVP library crate:
// - `run_from_env()` is the supported binary entrypoint.
// - `commands`, `config`, `context`, `instructions`, `sessions`, and `skills` remain
//   public for conservative library compatibility until external usage is known; see
//   `tests/foundation.rs` for compile-time import coverage of this compatibility surface.
// - `ChatMessage`, `MessageRole`, and `Usage` are re-exported provider data types used by
//   the public context helpers.
// Provider, agent, shell, subagent, TUI, rendering, and tool runtime internals stay private
// to the crate; binaries reach them through `run_from_env()`.

pub use providers::{ChatMessage, MessageRole, Usage};

use anyhow::Result;
use clap::Parser;

pub fn run_from_env() -> Result<()> {
    let args = cli::CliArgs::parse();
    cli::run(args)
}
