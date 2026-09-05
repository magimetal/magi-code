use crate::summarizer::SummarySnapshot;
use ratatui::widgets::{Paragraph, Wrap};

#[derive(Debug, Default)]
pub(crate) struct SummaryDisplay {
    pub(crate) session_id: Option<String>,
    pub(crate) enabled: bool,
    pub(crate) running: bool,
    pub(crate) entries: Vec<String>,
    pub(crate) error: Option<String>,
    pub(crate) scroll: u16,
    pub(crate) requested_enabled: Option<bool>,
}

impl SummaryDisplay {
    /// Keep toggles based on submitted intent until the current worker confirms it.
    pub(crate) fn take_requested_enabled(&mut self) -> Option<bool> {
        let enabled = self.requested_enabled.take()?;
        self.enabled = enabled;
        Some(enabled)
    }

    pub(crate) fn apply(&mut self, snapshot: SummarySnapshot) {
        if self.session_id.as_deref() != Some(snapshot.session_id.as_str()) {
            self.scroll = 0;
        }
        self.session_id = Some(snapshot.session_id);
        self.enabled = snapshot.enabled;
        self.running = snapshot.running;
        self.entries = snapshot.entries.into_iter().rev().take(128).collect();
        self.entries.reverse();
        for entry in &mut self.entries {
            *entry = crate::tui::activity::sanitize_and_bound_preview(entry);
        }
        self.error = snapshot
            .error
            .map(|text| crate::tui::activity::sanitize_and_bound_preview(&text));
    }

    pub(crate) fn text(&self) -> String {
        let mut text = self
            .error
            .as_ref()
            .map(|error| format!("Error: {error}\n\n"))
            .unwrap_or_default();
        if self.entries.is_empty() {
            text.push_str("No summary yet.");
        } else {
            text.push_str(&self.entries.join("\n\n"));
        }
        text
    }

    pub(crate) fn max_scroll(&self, width: u16, height: u16) -> u16 {
        Paragraph::new(self.text())
            .wrap(Wrap { trim: false })
            .line_count(width.max(1))
            .saturating_sub(usize::from(height))
            .min(usize::from(u16::MAX)) as u16
    }
}
