use super::*;

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(crate) struct PollTimeoutContext {
    pub(crate) active_run: bool,
    pub(crate) worker_active: bool,
    pub(crate) model_catalog_loading: bool,
    pub(crate) pending_visual_pacer: bool,
    pub(crate) effects_active: bool,
    pub(crate) toast_active: bool,
    pub(crate) prompt_cursor_blink_due: bool,
    pub(crate) running_status_animation_active: bool,
    pub(crate) pending_throttled_redraw: bool,
}

impl PollTimeoutContext {
    pub(crate) fn requires_low_latency(self) -> bool {
        self.active_run
            || self.worker_active
            || self.model_catalog_loading
            || self.pending_visual_pacer
            || self.effects_active
            || self.toast_active
            || self.prompt_cursor_blink_due
            || self.running_status_animation_active
            || self.pending_throttled_redraw
    }
}

pub(crate) fn event_poll_interval(context: PollTimeoutContext) -> Duration {
    if context.requires_low_latency() {
        LOW_LATENCY_EVENT_POLL_INTERVAL
    } else {
        IDLE_EVENT_POLL_INTERVAL
    }
}

pub(crate) fn prompt_cursor_blink_due(
    state: &state::MissionControlState,
    last_blink: Instant,
) -> bool {
    state.is_prompt_focused()
        && state.input.is_empty()
        && last_blink.elapsed() >= PROMPT_CURSOR_BLINK_INTERVAL
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(crate) enum RedrawIntent {
    #[default]
    None,
    ScrollOnly,
    Immediate,
}

impl RedrawIntent {
    pub(crate) fn request_immediate(&mut self) {
        *self = Self::Immediate;
    }

    pub(crate) fn request_scroll(&mut self) {
        if *self == Self::None {
            *self = Self::ScrollOnly;
        }
    }

    pub(crate) fn is_throttled(self) -> bool {
        matches!(self, Self::ScrollOnly)
    }

    pub(crate) fn clear(&mut self) {
        *self = Self::None;
    }
}

pub(crate) fn should_draw_frame(
    intent: RedrawIntent,
    effects_need_redraw: bool,
    last_effect_draw: Instant,
) -> bool {
    match intent {
        RedrawIntent::Immediate => true,
        RedrawIntent::ScrollOnly => last_effect_draw.elapsed() >= EFFECT_FRAME_INTERVAL,
        RedrawIntent::None => {
            effects_need_redraw && last_effect_draw.elapsed() >= EFFECT_FRAME_INTERVAL
        }
    }
}

pub(crate) fn coalesce_mouse_scroll_event(
    first: crossterm::event::MouseEvent,
    terminal_area: ratatui::layout::Rect,
    state: &state::MissionControlState,
    pending_events: &mut VecDeque<crossterm::event::Event>,
) -> anyhow::Result<(crossterm::event::MouseEvent, u16)> {
    let Some(first_batch) = mouse_scroll_batch(first, terminal_area, state) else {
        return Ok((first, state::MOUSE_WHEEL_SCROLL_ROWS));
    };
    let mut notches = 1u16;
    while crossterm::event::poll(Duration::ZERO)? {
        let event = crossterm::event::read()?;
        let crossterm::event::Event::Mouse(mouse) = event else {
            pending_events.push_back(event);
            break;
        };
        let Some(next_batch) = mouse_scroll_batch(mouse, terminal_area, state) else {
            pending_events.push_back(crossterm::event::Event::Mouse(mouse));
            break;
        };
        if !first_batch.coalesces_with(next_batch) {
            pending_events.push_back(crossterm::event::Event::Mouse(mouse));
            break;
        }
        notches = notches.saturating_add(1);
    }
    Ok((
        first,
        notches.saturating_mul(state::MOUSE_WHEEL_SCROLL_ROWS),
    ))
}

#[derive(Debug, Default)]
pub(crate) struct VisualPacer {
    pending_assistant: String,
    pending_assistant_offset: usize,
    pending_activity: VecDeque<ActivityEvent>,
}

impl VisualPacer {
    pub(crate) fn enqueue_assistant_delta(&mut self, text: String) {
        let text = crate::tui::transcript::sanitize_preview(&text);
        if !text.is_empty() {
            self.pending_assistant.push_str(&text);
        }
    }

    pub(crate) fn enqueue_activity(&mut self, event: ActivityEvent) {
        if let ActivityEvent::Delta { id, preview } = event {
            if let Some(ActivityEvent::Delta {
                id: pending_id,
                preview: pending_preview,
            }) = self.pending_activity.back_mut()
                && *pending_id == id
            {
                pending_preview.push_str(&preview);
                return;
            }
            self.pending_activity
                .push_back(ActivityEvent::Delta { id, preview });
            return;
        }
        self.pending_activity.push_back(event);
    }

    pub(crate) fn has_pending(&self) -> bool {
        self.has_pending_assistant() || !self.pending_activity.is_empty()
    }

    pub(crate) fn has_pending_assistant(&self) -> bool {
        self.pending_assistant_offset < self.pending_assistant.len()
    }

    pub(crate) fn clear(&mut self) {
        self.pending_assistant.clear();
        self.pending_assistant_offset = 0;
        self.pending_activity.clear();
    }

    pub(crate) fn flush_pending(&mut self, state: &mut state::MissionControlState) -> DrainResult {
        let mut result = DrainResult::default();
        if self.has_pending_assistant() {
            let text = self.pending_assistant[self.pending_assistant_offset..].to_string();
            self.pending_assistant.clear();
            self.pending_assistant_offset = 0;
            state.apply_output_event(&OutputEvent::AssistantDelta { text });
            result.changed = true;
        }
        while let Some(event) = self.pending_activity.pop_front() {
            apply_activity_event_to_state(state, event, &mut result);
        }
        result
    }

    pub(crate) fn apply_next_step(
        &mut self,
        state: &mut state::MissionControlState,
    ) -> DrainResult {
        let mut result = DrainResult::default();
        if self.has_pending_assistant() {
            let chunk = self.take_assistant_chunk();
            state.apply_output_event(&OutputEvent::AssistantDelta { text: chunk });
            result.changed = true;
        }
        self.apply_next_activity_step(state, &mut result);
        result
    }

    fn take_assistant_chunk(&mut self) -> String {
        let remaining = &self.pending_assistant[self.pending_assistant_offset..];
        let relative_end = remaining
            .char_indices()
            .nth(ASSISTANT_VISUAL_PACE_CHARS)
            .map(|(index, _)| index)
            .unwrap_or(remaining.len());
        let end = self.pending_assistant_offset + relative_end;
        let chunk = self.pending_assistant[self.pending_assistant_offset..end].to_string();
        self.pending_assistant_offset = end;
        if !self.has_pending_assistant() {
            self.pending_assistant.clear();
            self.pending_assistant_offset = 0;
        }
        chunk
    }

    fn apply_next_activity_step(
        &mut self,
        state: &mut state::MissionControlState,
        result: &mut DrainResult,
    ) {
        while let Some(event) = self.pending_activity.pop_front() {
            let visible_before = state.visible_node_count();
            apply_activity_event_to_state(state, event, result);
            if state.visible_node_count() > visible_before {
                break;
            }
        }
    }
}

impl DrainResult {
    pub(crate) fn merge(&mut self, other: DrainResult) {
        self.changed |= other.changed;
        self.run_finished |= other.run_finished;
        self.activity_completions.extend(other.activity_completions);
        self.activity_movements.extend(other.activity_movements);
        self.assistant_reveal |= other.assistant_reveal;
        self.transcript_card_arrival |= other.transcript_card_arrival;
        self.model_catalog_finished |= other.model_catalog_finished;
        self.git_refresh = strongest_git_refresh(self.git_refresh, other.git_refresh);
        self.git_refresh_finished.extend(other.git_refresh_finished);
    }
}
