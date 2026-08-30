use super::*;
use crate::output::{ActivityEvent, ActivityKind, ActivityMetadata, ActivityStatus, OutputEvent};
use crate::tui::theme::MissionControlTheme;
use ratatui::style::Modifier;

mod support;
use support::*;

// Keep the production module path available to tests moved below this module.
pub(super) mod visual_lines {
    pub(super) use super::super::visual_lines::{TranscriptHitRegion, TranscriptHitTarget};
}

mod assistant_rendering;
mod ast_grep;
mod bash;
mod browser;
mod cache;
mod card_rendering;
mod diagnostics;
mod find;
mod grep;
mod hash_edit;
mod headers;
mod list_files;
mod read;
mod repo_map;
mod routing;
mod search;
mod subagent_interaction;
mod subagent_tail;
mod subagents;
mod timestamps;
mod transcript;
mod view_image;
mod wrapping_copy;
mod write;
