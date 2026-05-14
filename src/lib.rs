pub mod agent;
pub mod cli;
pub mod commands;
pub mod config;
pub mod context;
pub mod instructions;
pub mod providers;
pub mod sessions;
pub mod shell;
pub mod skills;
pub mod subagents;
pub mod tools;

use anyhow::Result;
use clap::Parser;

pub fn run_from_env() -> Result<()> {
    let args = cli::CliArgs::parse();
    cli::run(args)
}
