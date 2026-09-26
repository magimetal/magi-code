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

mod activity_motion;
mod assistant_rendering;
mod ast_grep;
mod bash;
mod cache;
mod card_rendering;
mod diagnostics;
mod find;
mod grep;
mod hash_edit;
mod headers;
mod list_files;
mod read;
mod routing;
mod subagent_interaction;
mod subagent_tail;
mod subagents;
mod timestamps;
mod tool_coloring;
mod transcript;
mod view_image;
mod web;
mod wrapping_copy;
mod write;
