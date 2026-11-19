use super::*;

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum TranscriptHitTarget {
    CopyCard {
        /// Absolute transcript entry index of the card's first entry.
        entry_index: usize,
    },
    SelectTask {
        batch_id: crate::output::ActivityId,
        task_id: crate::output::ActivityId,
    },
    OpenTranscript {
        batch_id: crate::output::ActivityId,
        task_id: crate::output::ActivityId,
    },
}
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct TranscriptHitRegion {
    pub(crate) columns: Range<u16>,
    pub(crate) target: TranscriptHitTarget,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct TranscriptVisualLine {
    pub(crate) image_row: Option<crate::tui::images::ImageRow>,
    pub(crate) line: Line<'static>,
    pub(crate) copy_text: String,
    pub(crate) copy_byte_range: Option<(usize, usize)>,
    pub(crate) copyable: bool,
    pub(crate) copy_continuation: bool,
    pub(crate) hit_regions: Vec<TranscriptHitRegion>,
    pub(crate) visual_copy_column_offset: u16,
    pub(crate) visual_copy_byte_boundaries: Vec<usize>,
    pub(crate) status_indicators: Vec<(u16, Option<crate::output::ActivityId>)>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct TranscriptScrollbarMetrics {
    pub(crate) content_length: usize,
    pub(crate) position: usize,
    pub(crate) viewport_length: usize,
}

impl TranscriptScrollbarMetrics {
    pub(super) fn new(total_rows: usize, position: usize, viewport_length: usize) -> Self {
        let max_position = total_rows.saturating_sub(viewport_length);
        Self {
            content_length: max_position.saturating_add(1),
            position: position.min(max_position),
            viewport_length,
        }
    }
}

#[derive(Debug, Clone)]
pub(crate) struct VisibleTranscriptLines {
    pub(crate) lines: Vec<Line<'static>>,
    pub(crate) image_rows: Vec<(usize, crate::tui::images::ImageRow)>,
    pub(crate) scroll_offset: usize,
    pub(crate) scrollbar: TranscriptScrollbarMetrics,
}

#[derive(Debug, Clone)]
pub(crate) struct VisibleTranscriptVisualLines {
    pub(crate) lines: Vec<TranscriptVisualLine>,
    pub(crate) scroll_offset: usize,
    pub(crate) scrollbar: TranscriptScrollbarMetrics,
}
