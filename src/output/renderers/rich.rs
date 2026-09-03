use crate::tools::contract::summary_metadata_label as summary_label;

use super::{
    ASSISTANT_FLUSH_BYTE_THRESHOLD, THINKING_FLUSH_BYTE_THRESHOLD, pending_tool_display_summary,
};
use crate::appearance::{self, ColorDepth, ResolvedTheme, RuntimeAppearance};
use crate::output::{
    ActivityEvent, OutputEvent, OutputRenderer, RichStyle, StreamingRedactor, ToolDisplaySummary,
    ToolStatus, redact_sensitive_text, sanitize_display_text,
};
use std::{io::Write, path::Path};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum RichSection {
    User,
    Assistant,
    Thinking,
    Tool,
}

pub(crate) struct RichTranscriptRenderer<'a, W: Write> {
    pub(super) writer: &'a mut W,
    style: RichStyle,
    theme: Option<std::sync::Arc<ResolvedTheme>>,
    depth: ColorDepth,
    header_rendered: bool,
    current_section: Option<RichSection>,
    pub(super) at_line_start: bool,
    assistant_indent_pending: bool,
    thinking_indent_pending: bool,
    active_thinking_text: String,
    active_thinking_redactor: StreamingRedactor,
    active_thinking_open: bool,
    active_thinking_unflushed_bytes: usize,
    assistant_redactor: StreamingRedactor,
    assistant_unflushed_bytes: usize,
    fast_observation_state: super::FastObservationRenderState,
}

impl<'a, W: Write> RichTranscriptRenderer<'a, W> {
    pub(crate) fn new(writer: &'a mut W, style: RichStyle) -> Self {
        Self {
            writer,
            style,
            theme: None,
            depth: ColorDepth::None,
            header_rendered: false,
            current_section: None,
            at_line_start: true,
            assistant_indent_pending: false,
            thinking_indent_pending: false,
            active_thinking_text: String::new(),
            active_thinking_redactor: StreamingRedactor::default(),
            active_thinking_open: false,
            active_thinking_unflushed_bytes: 0,
            assistant_redactor: StreamingRedactor::default(),
            assistant_unflushed_bytes: 0,
            fast_observation_state: super::FastObservationRenderState::default(),
        }
    }
    fn paint_body(&self, text: &str, section: RichSection) -> String {
        let Some(theme) = &self.theme else {
            return text.to_string();
        };
        let color = match section {
            RichSection::User => theme.roles.transcript_user,
            RichSection::Assistant => theme.roles.transcript_assistant,
            RichSection::Thinking => theme.roles.transcript_thinking,
            RichSection::Tool => theme.roles.transcript_tool,
        };
        appearance::paint(text, &opaline::OpalineStyle::fg(color), self.depth)
    }

    fn write_assistant_visible(&mut self, text: &str) -> anyhow::Result<()> {
        if text.is_empty() {
            return Ok(());
        }
        let bytes = text.as_bytes();
        let mut start = 0;
        for (offset, ch) in text.char_indices() {
            if ch != '\n' {
                continue;
            }
            if self.assistant_indent_pending {
                self.writer.write_all(b"  ")?;
                self.assistant_indent_pending = false;
            }
            let segment = std::str::from_utf8(&bytes[start..=offset]).unwrap_or_default();
            self.writer
                .write_all(self.paint_body(segment, RichSection::Assistant).as_bytes())?;
            self.at_line_start = true;
            self.assistant_indent_pending = true;
            start = offset + ch.len_utf8();
        }
        if start < bytes.len() {
            if self.assistant_indent_pending {
                self.writer.write_all(b"  ")?;
                self.assistant_indent_pending = false;
            }
            let segment = std::str::from_utf8(&bytes[start..]).unwrap_or_default();
            self.writer
                .write_all(self.paint_body(segment, RichSection::Assistant).as_bytes())?;
            self.at_line_start = false;
        }
        Ok(())
    }

    fn drain_assistant(&mut self) -> anyhow::Result<()> {
        let text = self.assistant_redactor.drain();
        self.write_assistant_visible(&text)?;
        if self.assistant_unflushed_bytes > 0 || !text.is_empty() {
            self.writer.flush()?;
            self.assistant_unflushed_bytes = 0;
        }
        Ok(())
    }

    pub(super) fn flush_assistant(&mut self) -> anyhow::Result<()> {
        let text = self.assistant_redactor.flush();
        self.write_assistant_visible(&text)?;
        if self.assistant_unflushed_bytes > 0 || !text.is_empty() {
            self.writer.flush()?;
            self.assistant_unflushed_bytes = 0;
        }
        Ok(())
    }

    fn note_assistant_delta_for_flush(&mut self, text: &str) -> anyhow::Result<()> {
        self.assistant_unflushed_bytes = self.assistant_unflushed_bytes.saturating_add(text.len());
        if text.contains('\n') || self.assistant_unflushed_bytes >= ASSISTANT_FLUSH_BYTE_THRESHOLD {
            self.drain_assistant()?;
        }
        Ok(())
    }
    fn write_thinking_visible(&mut self, text: &str) -> anyhow::Result<()> {
        if text.is_empty() {
            return Ok(());
        }
        let bytes = text.as_bytes();
        let mut start = 0;
        for (offset, ch) in text.char_indices() {
            if ch != '\n' {
                continue;
            }
            if self.thinking_indent_pending {
                self.writer.write_all(b"  ")?;
                self.thinking_indent_pending = false;
            }
            let segment = std::str::from_utf8(&bytes[start..=offset]).unwrap_or_default();
            self.writer
                .write_all(self.paint_body(segment, RichSection::Thinking).as_bytes())?;
            self.at_line_start = true;
            self.thinking_indent_pending = true;
            start = offset + ch.len_utf8();
        }
        if start < bytes.len() {
            if self.thinking_indent_pending {
                self.writer.write_all(b"  ")?;
                self.thinking_indent_pending = false;
            }
            let segment = std::str::from_utf8(&bytes[start..]).unwrap_or_default();
            self.writer
                .write_all(self.paint_body(segment, RichSection::Thinking).as_bytes())?;
            self.at_line_start = false;
        }
        self.active_thinking_text.push_str(text);
        Ok(())
    }

    fn flush_active_thinking_redactor(&mut self) -> anyhow::Result<()> {
        let text = self.active_thinking_redactor.flush();
        self.write_thinking_visible(&text)
    }

    fn render_header(
        &mut self,
        session_id: Option<&str>,
        model: &str,
        cwd: &Path,
    ) -> anyhow::Result<()> {
        let header = format!(
            "magi-code · session {} · model {} · cwd {}",
            session_id.unwrap_or("<disabled>"),
            model,
            cwd.display()
        );
        let rendered = self
            .theme
            .as_ref()
            .map(|theme| appearance::paint(&header, &theme.roles.heading_style, self.depth))
            .unwrap_or(header);
        writeln!(self.writer, "{rendered}")?;
        self.header_rendered = true;
        self.at_line_start = true;
        Ok(())
    }

    pub(super) fn begin_section(
        &mut self,
        section: RichSection,
        title: &str,
    ) -> anyhow::Result<()> {
        if section != RichSection::Thinking {
            self.flush_thinking()?;
        }
        self.flush_assistant()?;
        if !self.at_line_start {
            writeln!(self.writer)?;
        }
        if self.current_section.is_some() || self.header_rendered {
            writeln!(self.writer)?;
        }
        writeln!(self.writer, "{}", self.title(section, title))?;
        self.current_section = Some(section);
        self.at_line_start = true;
        self.assistant_indent_pending = matches!(section, RichSection::Assistant);
        self.thinking_indent_pending = matches!(section, RichSection::Thinking);
        Ok(())
    }

    fn title(&self, section: RichSection, text: &str) -> String {
        if let Some(theme) = &self.theme {
            let style = match section {
                RichSection::User => &theme.roles.user_heading_style,
                RichSection::Assistant => &theme.roles.assistant_heading_style,
                RichSection::Thinking => &theme.roles.thinking_heading_style,
                RichSection::Tool => &theme.roles.tool_heading_style,
            };
            appearance::paint(text, style, self.depth)
        } else {
            text.to_string()
        }
    }
    #[cfg(test)]
    pub(crate) fn snapshot_fast_observations(
        &self,
    ) -> Vec<(String, String, crate::fast::FastObservation)> {
        self.fast_observation_state.snapshot_observations()
    }

    pub(crate) fn drain_fast_observations(
        &mut self,
    ) -> Vec<(String, String, crate::fast::FastObservation)> {
        self.fast_observation_state.drain_observations()
    }

    fn status_mark(&self, summary: &ToolDisplaySummary) -> &'static str {
        if self.style.unicode {
            summary.unicode_mark
        } else {
            summary.ascii_mark
        }
    }

    fn status_colored(&self, summary: &ToolDisplaySummary) -> String {
        let mark = self.status_mark(summary);
        if let Some(theme) = &self.theme {
            let style = match summary.status {
                ToolStatus::Running => &theme.roles.warning_style,
                ToolStatus::Writing => &theme.roles.warning_style,
                ToolStatus::Success => &theme.roles.success_style,
                ToolStatus::Failure => &theme.roles.error_style,
            };
            appearance::paint(mark, style, self.depth)
        } else {
            mark.to_string()
        }
    }

    fn render_indented_block(&mut self, text: &str) -> anyhow::Result<()> {
        let section = self.current_section.unwrap_or(RichSection::Tool);
        for line in text.lines() {
            writeln!(self.writer, "  {}", self.paint_body(line, section))?;
        }
        self.at_line_start = true;
        Ok(())
    }

    fn render_compaction_status(&mut self, text: &str) -> anyhow::Result<()> {
        self.flush_assistant()?;
        self.begin_section(RichSection::Tool, "Compaction")?;
        self.render_indented_block(text)?;
        self.writer.flush()?;
        Ok(())
    }

    fn render_assistant_delta_inner(&mut self, text: &str) -> anyhow::Result<()> {
        self.flush_thinking()?;
        if self.current_section != Some(RichSection::Assistant) {
            self.begin_section(RichSection::Assistant, "Assistant")?;
        }
        let emitted = self.assistant_redactor.push(text);
        self.write_assistant_visible(&emitted)?;
        self.note_assistant_delta_for_flush(text)?;
        Ok(())
    }

    pub(crate) fn render_assistant_delta(&mut self, text: &str) -> anyhow::Result<()> {
        self.render_assistant_delta_inner(text)
    }

    fn render_thinking_delta(&mut self, text: &str) -> anyhow::Result<()> {
        if !self.active_thinking_open {
            self.begin_section(RichSection::Thinking, "Thinking summary")?;
            self.active_thinking_open = true;
        }
        let emitted = self.active_thinking_redactor.push(text);
        self.write_thinking_visible(&emitted)?;
        self.active_thinking_unflushed_bytes = self
            .active_thinking_unflushed_bytes
            .saturating_add(text.len());
        if text.contains('\n')
            || self.active_thinking_unflushed_bytes >= THINKING_FLUSH_BYTE_THRESHOLD
        {
            let text = self.active_thinking_redactor.drain();
            self.write_thinking_visible(&text)?;
            self.writer.flush()?;
            self.active_thinking_unflushed_bytes = 0;
        }
        Ok(())
    }

    fn render_thinking_complete(&mut self, text: &str) -> anyhow::Result<()> {
        self.flush_active_thinking_redactor()?;
        let text = redact_sensitive_text(text);
        if !self.active_thinking_open {
            self.begin_section(RichSection::Thinking, "Thinking summary")?;
            self.render_indented_block(&text)?;
            self.writer.flush()?;
            self.active_thinking_unflushed_bytes = 0;
            self.active_thinking_text.clear();
            return Ok(());
        }
        if let Some(suffix) = text.strip_prefix(&self.active_thinking_text) {
            if !suffix.is_empty() {
                self.render_thinking_delta(suffix)?;
            }
        } else {
            self.begin_section(RichSection::Thinking, "Authoritative thinking summary")?;
            self.render_indented_block(&text)?;
        }
        self.active_thinking_text.clear();
        self.active_thinking_unflushed_bytes = 0;
        self.active_thinking_open = false;
        self.thinking_indent_pending = false;
        self.writer.flush()?;
        Ok(())
    }

    pub(super) fn flush_thinking(&mut self) -> anyhow::Result<()> {
        if self.active_thinking_open {
            self.flush_active_thinking_redactor()?;
            if !self.at_line_start {
                writeln!(self.writer)?;
                self.at_line_start = true;
            }
            self.active_thinking_text.clear();
            self.active_thinking_unflushed_bytes = 0;
            self.active_thinking_open = false;
            self.thinking_indent_pending = false;
            self.writer.flush()?;
        }
        Ok(())
    }

    fn render_tool(&mut self, summary: &ToolDisplaySummary) -> anyhow::Result<()> {
        self.flush_thinking()?;
        self.flush_assistant()?;
        let title = format!("Tool · {}", redact_sensitive_text(&summary.tool_name));
        self.begin_section(RichSection::Tool, &title)?;
        writeln!(
            self.writer,
            "  {} {}",
            self.status_colored(summary),
            summary.label
        )?;
        if !summary.metadata.is_empty() {
            let metadata = summary
                .metadata
                .iter()
                .map(|(key, value)| format!("{} {}", display_metadata_key(key), value))
                .collect::<Vec<_>>()
                .join(" · ");
            writeln!(self.writer, "    {metadata}")?;
        }
        self.writer.flush()?;
        self.at_line_start = true;
        Ok(())
    }

    fn render_fast_observation(
        &mut self,
        provider_id: &str,
        model: &str,
        requested_service_tier: &str,
        outcome: &crate::fast::FastOutcome,
        request_sequence: u64,
        run_order: Option<u64>,
    ) -> anyhow::Result<()> {
        let Some(warning) = self.fast_observation_state.warning_for(
            provider_id,
            model,
            requested_service_tier,
            outcome,
            request_sequence,
            run_order,
        ) else {
            return Ok(());
        };
        let warning = sanitize_display_text(&warning);
        self.begin_section(RichSection::Tool, "Fast warning")?;
        self.render_indented_block(&warning)?;
        self.writer.flush()?;
        Ok(())
    }

    pub(crate) fn new_with_appearance(
        writer: &'a mut W,
        style: RichStyle,
        appearance: &RuntimeAppearance,
    ) -> Self {
        let mut renderer = Self::new(writer, style);
        renderer.theme = Some(appearance.theme.clone());
        renderer.depth = appearance.policy.depth;
        renderer
    }
}

impl<W: Write> OutputRenderer for RichTranscriptRenderer<'_, W> {
    fn render(&mut self, event: &OutputEvent) -> anyhow::Result<()> {
        match event {
            OutputEvent::SessionHeader {
                session_id,
                model,
                cwd,
            } => self.render_header(session_id.as_deref(), model, cwd),
            OutputEvent::UserPrompt { text } => {
                self.begin_section(RichSection::User, "You")?;
                self.render_indented_block(&redact_sensitive_text(text))
            }
            OutputEvent::AutomaticUserPrompt { text } => {
                self.begin_section(RichSection::User, "You [automatic]")?;
                self.render_indented_block(&redact_sensitive_text(text))
            }
            OutputEvent::CompactionTriggered {
                current_tokens,
                max_tokens,
                threshold,
            } => self.render_compaction_status(&format!(
                "compact: {current_tokens}/{max_tokens} (threshold: {})",
                redact_sensitive_text(threshold)
            )),
            OutputEvent::CompactionStarted => self.render_compaction_status("compact: started"),
            OutputEvent::CompactionFailed { message, canceled } => {
                self.render_compaction_status(&format!(
                    "compact: {}: {}",
                    if *canceled { "canceled" } else { "failed" },
                    redact_sensitive_text(message)
                ))
            }
            OutputEvent::CompactionCompleted {
                current_tokens,
                max_tokens,
                ..
            } => self.render_compaction_status(&format!(
                "compact: complete ({current_tokens}/{max_tokens})"
            )),
            OutputEvent::BashCommand { command } => {
                self.begin_section(RichSection::Tool, "Bash")?;
                self.render_indented_block(&format!("$ {}", redact_sensitive_text(command)))
            }
            OutputEvent::AssistantDelta { text } => self.render_assistant_delta(text),
            OutputEvent::ThinkingSummaryDelta { text } => self.render_thinking_delta(text),
            OutputEvent::ThinkingSummaryCompleteIdentified { text, .. } => {
                self.render_thinking_complete(text)
            }
            OutputEvent::ThinkingSummaryComplete { text } => self.render_thinking_complete(text),
            OutputEvent::AssistantComplete { .. }
            | OutputEvent::ContextUsage { .. }
            | OutputEvent::UsageSnapshot { .. }
            | OutputEvent::ProviderContextInjection { .. } => Ok(()),
            OutputEvent::FastObservation {
                provider_id,
                model,
                requested_service_tier,
                outcome,
                request_sequence,
                run_order,
            } => self.render_fast_observation(
                provider_id,
                model,
                requested_service_tier,
                outcome,
                *request_sequence,
                *run_order,
            ),

            OutputEvent::SubdirInstructionInjection { path, .. } => {
                self.flush_assistant()?;
                self.begin_section(RichSection::Tool, "Instructions")?;
                writeln!(
                    self.writer,
                    "  Loaded subdirectory instructions: {}",
                    redact_sensitive_text(&path.display().to_string())
                )?;
                self.writer.flush()?;
                Ok(())
            }
            OutputEvent::Diagnostic { level, message } => {
                self.flush_assistant()?;
                self.begin_section(RichSection::Tool, level)?;
                let message = redact_sensitive_text(message);
                let rendered = self
                    .theme
                    .as_ref()
                    .map(|theme| {
                        let style = match level.to_ascii_lowercase().as_str() {
                            "error" | "failed" => &theme.roles.error_style,
                            "warning" | "warn" => &theme.roles.warning_style,
                            "info" | "notice" => &theme.roles.info_style,
                            _ => &theme.roles.standard_styles.muted,
                        };
                        appearance::paint(&message, style, self.depth)
                    })
                    .unwrap_or(message);
                writeln!(self.writer, "  {rendered}")?;
                self.writer.flush()?;
                Ok(())
            }
            OutputEvent::HookDiagnostic { diagnostic } => {
                self.flush_assistant()?;
                self.begin_section(RichSection::Tool, "Hook")?;
                writeln!(self.writer, "  {}", diagnostic.sanitized_message())?;
                self.writer.flush()?;
                Ok(())
            }
            OutputEvent::ToolStarted { call, .. } => {
                if let Some(summary) = pending_tool_display_summary(call) {
                    self.render_tool(&summary)?;
                }
                Ok(())
            }
            OutputEvent::ToolResult { summary, .. } => self.render_tool(summary),
        }
    }
    fn render_activity_event(&mut self, event: &ActivityEvent) -> anyhow::Result<()> {
        match event {
            ActivityEvent::FastObservation {
                provider_id,
                model,
                requested_service_tier,
                outcome,
                request_sequence,
                run_order,
            } => self.render_fast_observation(
                provider_id,
                model,
                requested_service_tier,
                outcome,
                *request_sequence,
                *run_order,
            ),
            _ => Ok(()),
        }
    }

    fn finish(&mut self) -> anyhow::Result<()> {
        self.flush_thinking()?;
        self.flush_assistant()?;
        if !self.at_line_start {
            writeln!(self.writer)?;
            self.at_line_start = true;
        }
        Ok(())
    }
}

fn display_metadata_key(key: &str) -> String {
    match key {
        summary_label::EXIT_CODE => "exit".to_string(),
        summary_label::OUTPUT_LINES => "lines".to_string(),
        summary_label::EDIT_COUNT => "edits".to_string(),
        summary_label::TIMED_OUT => "timed_out".to_string(),
        summary_label::MATCHES_RETURNED => "matches".to_string(),
        summary_label::IDENTITIES => "identities".to_string(),
        summary_label::TOTAL_TOKENS => "tokens".to_string(),
        other => other.replace('_', " "),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    struct CountingWriter {
        bytes: Vec<u8>,
        writes: usize,
        flushes: usize,
    }

    impl Write for CountingWriter {
        fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
            self.writes += 1;
            self.bytes.extend_from_slice(buf);
            Ok(buf.len())
        }

        fn flush(&mut self) -> std::io::Result<()> {
            self.flushes += 1;
            Ok(())
        }
    }

    #[test]
    fn rich_renderer_warns_once_for_a_fast_activity_observation() {
        let mut output = Vec::new();
        let mut renderer = RichTranscriptRenderer::new(&mut output, RichStyle { unicode: false });
        let event = ActivityEvent::FastObservation {
            provider_id: "provider".to_string(),
            model: "model".to_string(),
            requested_service_tier: "priority".to_string(),
            outcome: crate::fast::FastOutcome::Unconfirmed,
            request_sequence: 1,
            run_order: Some(1),
        };

        renderer.render_activity_event(&event).unwrap();
        renderer.render_activity_event(&event).unwrap();
        renderer.finish().unwrap();

        let text = String::from_utf8(output).unwrap();
        assert_eq!(text.matches("Fast warning").count(), 1, "{text}");
        assert_eq!(
            text.matches("did not report its processing tier").count(),
            1,
            "{text}"
        );
    }

    #[test]
    fn rich_fixed_stream_has_equivalent_bytes_and_bounded_flushes() {
        fn run(chunks: &[&str]) -> (Vec<u8>, usize, usize) {
            let mut output = CountingWriter {
                bytes: Vec::new(),
                writes: 0,
                flushes: 0,
            };
            {
                let mut renderer =
                    RichTranscriptRenderer::new(&mut output, RichStyle { unicode: false });
                for chunk in chunks {
                    renderer
                        .render(&OutputEvent::ThinkingSummaryDelta {
                            text: (*chunk).to_string(),
                        })
                        .unwrap();
                }
                renderer
                    .render(&OutputEvent::ThinkingSummaryComplete {
                        text: "α line\nauthoritative completion".to_string(),
                    })
                    .unwrap();
                renderer.finish().unwrap();
            }
            (output.bytes, output.writes, output.flushes)
        }

        let text = "α line\nthinking Bearer sentinelRichToken123";
        let coarse = run(&[text]);
        let tiny_chunks = text
            .char_indices()
            .map(|(start, ch)| {
                let end = start + ch.len_utf8();
                &text[start..end]
            })
            .collect::<Vec<_>>();
        let tiny = run(&tiny_chunks);
        assert_eq!(coarse.0, tiny.0);
        assert!(!String::from_utf8_lossy(&tiny.0).contains("sentinelRichToken123"));
        assert!(tiny.1 < tiny_chunks.len(), "tiny writes: {}", tiny.1);
        assert!(tiny.2 < tiny_chunks.len(), "tiny flushes: {}", tiny.2);
        eprintln!(
            "rich fixed stream: coarse writes/flushes={}/{} tiny={}/{}",
            coarse.1, coarse.2, tiny.1, tiny.2
        );
    }

    fn render(events: &[OutputEvent]) -> String {
        let mut output = Vec::new();
        {
            let mut renderer =
                RichTranscriptRenderer::new(&mut output, RichStyle { unicode: false });
            for event in events {
                renderer.render(event).unwrap();
            }
            renderer.finish().unwrap();
        }
        String::from_utf8(output).unwrap()
    }

    #[test]
    fn rich_renderer_preserves_divergent_authoritative_thinking() {
        let text = render(&[
            OutputEvent::ThinkingSummaryDelta {
                text: "streamed".to_string(),
            },
            OutputEvent::ThinkingSummaryComplete {
                text: "authoritative".to_string(),
            },
        ]);

        assert!(text.contains("Authoritative thinking summary"), "{text}");
        assert_eq!(text.matches("authoritative").count(), 1, "{text}");
    }

    #[test]
    fn rich_renderer_deduplicates_matching_thinking_completion() {
        let text = render(&[
            OutputEvent::ThinkingSummaryDelta {
                text: "same".to_string(),
            },
            OutputEvent::ThinkingSummaryComplete {
                text: "same".to_string(),
            },
        ]);

        assert!(!text.contains("Authoritative thinking summary"), "{text}");
        assert_eq!(text.matches("same").count(), 1, "{text}");
    }

    #[test]
    fn rich_renderer_drains_split_quoted_secrets_on_newline_and_threshold() {
        for (first, second) in [
            ("api_key=\"first\n", "second\" suffix"),
            ("api_key='first\n", "second' suffix"),
            (&format!("api_key=\"{}", "x".repeat(1024)), "tail\" suffix"),
            (&format!("api_key='{}", "x".repeat(1024)), "tail' suffix"),
        ] {
            let text = render(&[
                OutputEvent::AssistantDelta {
                    text: first.to_string(),
                },
                OutputEvent::AssistantDelta {
                    text: second.to_string(),
                },
            ]);
            assert_eq!(text.matches("<redacted>").count(), 1, "{text}");
            assert!(!text.contains("first"), "{text}");
            assert!(!text.contains("second"), "{text}");
            assert!(!text.contains(&"x".repeat(1024)), "{text}");
            assert!(text.contains("suffix"), "{text}");
        }
    }

    #[test]
    fn rich_renderer_redacts_divergent_authoritative_thinking() {
        let secret = "sentinelRichThinkingToken123";
        let text = render(&[
            OutputEvent::ThinkingSummaryDelta {
                text: "streamed".to_string(),
            },
            OutputEvent::ThinkingSummaryComplete {
                text: format!("Bearer {secret}"),
            },
        ]);

        assert!(text.contains("Bearer <redacted>"), "{text}");
        assert!(!text.contains(secret), "{text}");
    }
}
