use super::projection::{bounded_lines, transcript_status_from_activity};
use super::visual_lines::{spans_display_width, spans_text, status_mark, wrap_spans_to_width};
use super::*;
use crate::output::{
    ActivityEvent, ActivityId, ActivityKind, ActivityMetadata, ActivityStatus, OutputEvent,
};
use crate::rendering::plain_projection;
use crate::tui::state::MissionControlState;
use crate::tui::theme::MissionControlTheme;
use ratatui::style::Modifier;
use ratatui::text::{Line, Span};
use unicode_width::UnicodeWidthStr;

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
mod code_mode;
mod diagnostics;
mod find;
mod grep;
mod hash_edit;
mod headers;
mod list_files;
mod magi_control;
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
