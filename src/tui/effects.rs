use super::{
    layout::{TuiLayout, layout_for},
    render,
    state::{ActivityCompletionTrigger, ActivityMovementTrigger, MissionControlState},
    theme::MATRIX_GREEN,
    transcript_cards::TranscriptCardId,
};
use crate::{
    config::TuiEffectMode,
    output::{ActivityId, ActivityStatus},
};
use ratatui::{
    Frame,
    layout::{Margin, Rect},
};
use render::transcript::AssistantRevealIdentity;
use std::{
    collections::{BTreeMap, VecDeque},
    time::{Duration, Instant},
};
use tachyonfx::{CellFilter, Effect, EffectManager, Interpolation, Motion, RefRect, fx};

const RUNNING_STATUS_FRAME_MS: u128 = 180;
const RUNNING_STATUS_FRAMES: [&str; 4] = ["run ◐", "run ◓", "run ◑", "run ◒"];
const RUNNING_STATUS_STATIC: &str = "run";
const MAX_ACTIVITY_COMPLETION_EFFECTS: usize = 16;
const MAX_ACTIVITY_MOVEMENT_EFFECTS: usize = 16;
const MAX_TRANSCRIPT_CARD_EFFECTS: usize = 16;
const MAX_ACTIVE_TRANSCRIPT_CARD_EFFECTS: usize = 16;
const ACTIVITY_MOVEMENT_PER_ID_INTERVAL: Duration = Duration::from_millis(120);

#[derive(Debug, Clone, Default, PartialEq, Eq, PartialOrd, Ord)]
enum TuiFxKey {
    RunningStatus,
    FocusBorder,
    ActivityCompletion(ActivityId),
    ActivityMovement(ActivityId),
    TranscriptCard(TranscriptCardId),
    ActiveTranscriptCard(TranscriptCardId),
    AssistantReveal,
    #[default]
    PromptSubmit,
}

#[derive(Debug, Clone, Copy, Default)]
pub(crate) struct TuiEffectFrame {
    pub(crate) running_status: Option<&'static str>,
}

#[derive(Debug, Clone)]
struct ActivityEffectTarget {
    area_ref: RefRect,
}

#[derive(Debug, Clone)]
struct TranscriptCardEffectTarget {
    area_ref: RefRect,
}

#[derive(Debug, Clone)]
struct AssistantRevealEffectTarget {
    identity: AssistantRevealIdentity,
    area_ref: RefRect,
}

#[derive(Debug)]
pub(crate) struct TuiEffects {
    mode: TuiEffectMode,
    manager: EffectManager<TuiFxKey>,
    last_tick: Instant,
    running_prompt_active: bool,
    running_started: Option<Instant>,
    running_status_frame: usize,
    running_status_changed: bool,
    running_status_target: Option<Rect>,
    activity_completion_targets: BTreeMap<ActivityId, ActivityEffectTarget>,
    activity_completion_order: VecDeque<ActivityId>,
    activity_movement_targets: BTreeMap<ActivityId, ActivityEffectTarget>,
    activity_movement_order: VecDeque<ActivityId>,
    activity_movement_last_by_id: BTreeMap<ActivityId, Instant>,
    transcript_card_targets: BTreeMap<TranscriptCardId, TranscriptCardEffectTarget>,
    transcript_card_order: VecDeque<TranscriptCardId>,
    active_transcript_card_targets: BTreeMap<TranscriptCardId, TranscriptCardEffectTarget>,
    active_transcript_card_order: VecDeque<TranscriptCardId>,
    assistant_reveal_target: Option<AssistantRevealEffectTarget>,
    last_assistant_reveal_identity: Option<AssistantRevealIdentity>,
}

impl TuiEffects {
    pub(crate) fn new(mode: TuiEffectMode) -> Self {
        Self {
            mode,
            manager: EffectManager::default(),
            last_tick: Instant::now(),
            running_prompt_active: false,
            running_started: None,
            running_status_frame: 0,
            running_status_changed: false,
            running_status_target: None,
            activity_completion_targets: BTreeMap::new(),
            activity_completion_order: VecDeque::new(),
            activity_movement_targets: BTreeMap::new(),
            activity_movement_order: VecDeque::new(),
            activity_movement_last_by_id: BTreeMap::new(),
            transcript_card_targets: BTreeMap::new(),
            transcript_card_order: VecDeque::new(),
            active_transcript_card_targets: BTreeMap::new(),
            active_transcript_card_order: VecDeque::new(),
            assistant_reveal_target: None,
            last_assistant_reveal_identity: None,
        }
    }

    pub(crate) fn begin_frame(&mut self) -> tachyonfx::Duration {
        let now = Instant::now();
        let elapsed = now.duration_since(self.last_tick);
        self.last_tick = now;
        elapsed.into()
    }

    pub(crate) fn update_timers(&mut self) {
        self.update_running_status_frame(Instant::now());
    }

    pub(crate) fn frame(&self) -> TuiEffectFrame {
        TuiEffectFrame {
            running_status: self.running_status_text(),
        }
    }

    pub(crate) fn needs_redraw(&self) -> bool {
        self.manager.is_running() || self.running_status_changed
    }

    pub(crate) fn process_after_draw(
        &mut self,
        elapsed: tachyonfx::Duration,
        frame: &mut Frame<'_>,
        state: &MissionControlState,
    ) {
        if self.mode == TuiEffectMode::Off {
            self.running_status_changed = false;
            self.clear_activity_targets();
            self.clear_transcript_card_targets();
            self.cancel_active_transcript_card_targets();
            self.clear_assistant_reveal_target();
            return;
        }
        let area = frame.area();
        let layout = layout_for(area, state);
        self.sync_activity_targets_with_layout(layout, state);
        self.sync_transcript_card_targets_with_layout(layout, state);
        self.sync_active_transcript_card_targets_with_layout(layout, state);
        self.sync_assistant_reveal_target_with_layout(layout, state);
        if area.width > 0 && area.height > 0 {
            self.manager
                .process_effects(elapsed, frame.buffer_mut(), area);
        }
        if !self.manager.is_running() {
            self.clear_activity_targets();
            self.clear_transcript_card_targets();
            self.clear_assistant_reveal_target();
            self.active_transcript_card_targets.clear();
            self.active_transcript_card_order.clear();
        }
        self.running_status_changed = false;
    }

    pub(crate) fn sync_running_prompt(
        &mut self,
        active: bool,
        terminal_area: Rect,
        state: &MissionControlState,
    ) {
        if self.mode == TuiEffectMode::Off {
            self.running_prompt_active = false;
            self.running_started = None;
            self.running_status_target = None;
            return;
        }

        if !active {
            if self.running_prompt_active && self.running_status_animates() {
                self.manager.cancel_unique_effect(TuiFxKey::RunningStatus);
            }
            self.running_prompt_active = false;
            self.running_started = None;
            self.running_status_frame = 0;
            self.running_status_changed = false;
            self.running_status_target = None;
            return;
        }

        if !self.running_prompt_active {
            self.cancel_assistant_reveal();
            self.running_prompt_active = true;
            self.running_started = Some(Instant::now());
            self.running_status_frame = 0;
            self.running_status_changed = true;
        }

        if !self.running_status_animates() {
            return;
        }

        let target = running_status_area(terminal_area, state);
        if target != self.running_status_target {
            self.running_status_target = target;
            if let Some(area) = target {
                self.manager
                    .add_unique_effect(TuiFxKey::RunningStatus, running_status_effect(area));
            }
        }
    }

    pub(crate) fn trigger_focus_border(
        &mut self,
        terminal_area: Rect,
        state: &MissionControlState,
    ) {
        if self.mode == TuiEffectMode::Off {
            return;
        }
        let layout = layout_for(terminal_area, state);
        let Some(area) = layout
            .pane_area(state.focus_pane.into())
            .filter(|area| border_effect_area(*area).is_some())
        else {
            return;
        };
        self.manager
            .add_unique_effect(TuiFxKey::FocusBorder, focus_border_effect(area));
    }

    pub(crate) fn trigger_prompt_submit(
        &mut self,
        terminal_area: Rect,
        state: &MissionControlState,
    ) {
        if self.mode == TuiEffectMode::Off {
            return;
        }
        let layout = layout_for(terminal_area, state);
        let Some(area) = border_effect_area(layout.prompt) else {
            return;
        };
        self.manager
            .add_unique_effect(TuiFxKey::PromptSubmit, prompt_submit_effect(area));
    }

    pub(crate) fn trigger_latest_transcript_card(
        &mut self,
        terminal_area: Rect,
        state: &MissionControlState,
    ) {
        if !matches!(self.mode, TuiEffectMode::Standard | TuiEffectMode::Full)
            || !transcript_effects_visible(state)
        {
            return;
        }
        let Some(entry_index) = state.transcript.len().checked_sub(1) else {
            return;
        };
        let layout = layout_for(terminal_area, state);
        let Some(target) = render::transcript::transcript_card_target_area_for_entry(
            layout.transcript,
            state,
            entry_index,
        ) else {
            return;
        };
        self.insert_transcript_card_target(
            target.id,
            target.area,
            transcript_card_arrival_effect(),
        );
    }

    pub(crate) fn trigger_assistant_reveal(
        &mut self,
        terminal_area: Rect,
        state: &MissionControlState,
    ) {
        if !matches!(self.mode, TuiEffectMode::Standard | TuiEffectMode::Full)
            || !transcript_effects_visible(state)
        {
            return;
        }
        let layout = layout_for(terminal_area, state);
        let Some(target) =
            render::transcript::assistant_reveal_target_area(layout.transcript, state)
        else {
            return;
        };
        if self.last_assistant_reveal_identity == Some(target.identity) {
            return;
        }
        let area_ref = RefRect::new(target.area);
        self.manager.add_unique_effect(
            TuiFxKey::AssistantReveal,
            fx::dynamic_area(area_ref.clone(), assistant_reveal_effect()),
        );
        self.assistant_reveal_target = Some(AssistantRevealEffectTarget {
            identity: target.identity,
            area_ref,
        });
        self.last_assistant_reveal_identity = Some(target.identity);
    }

    pub(crate) fn trigger_activity_completion_batch(
        &mut self,
        terminal_area: Rect,
        state: &MissionControlState,
        triggers: &[ActivityCompletionTrigger],
    ) {
        if triggers.is_empty() {
            return;
        }
        let layout = layout_for(terminal_area, state);
        for trigger in triggers {
            if self.mode != TuiEffectMode::Off
                && let Some(effect) = activity_completion_effect(trigger.status)
                && let Some(area) =
                    visible_activity_effect_area(layout.activity_tree, state, &trigger.id)
            {
                self.insert_activity_completion_target(trigger.id.clone(), area, effect);
            }
            if matches!(self.mode, TuiEffectMode::Standard | TuiEffectMode::Full)
                && transcript_effects_visible(state)
                && let Some(target) = render::transcript::transcript_card_target_area_for_activity(
                    layout.transcript,
                    state,
                    &trigger.id,
                )
            {
                self.insert_transcript_card_target(
                    target.id,
                    target.area,
                    transcript_card_finalization_effect(trigger.status),
                );
            }
        }
    }

    pub(crate) fn trigger_activity_movement_batch(
        &mut self,
        terminal_area: Rect,
        state: &MissionControlState,
        triggers: &[ActivityMovementTrigger],
    ) {
        if !matches!(self.mode, TuiEffectMode::Standard | TuiEffectMode::Full)
            || triggers.is_empty()
        {
            return;
        }
        let now = Instant::now();
        let layout = layout_for(terminal_area, state);
        for trigger in triggers {
            let Some(area) = visible_activity_effect_area(layout.activity_tree, state, &trigger.id)
            else {
                continue;
            };
            if self.allow_activity_movement_trigger(&trigger.id, now) {
                self.insert_activity_movement_target(
                    trigger.id.clone(),
                    area,
                    activity_movement_effect(),
                );
            }
        }
    }

    #[cfg(test)]
    pub(crate) fn trigger_transcript_activity_card(
        &mut self,
        terminal_area: Rect,
        state: &MissionControlState,
        trigger: &ActivityCompletionTrigger,
    ) {
        self.trigger_activity_completion_batch(terminal_area, state, std::slice::from_ref(trigger));
    }

    #[cfg(test)]
    pub(crate) fn trigger_activity_completion(
        &mut self,
        terminal_area: Rect,
        state: &MissionControlState,
        trigger: &ActivityCompletionTrigger,
    ) {
        self.trigger_activity_completion_batch(terminal_area, state, std::slice::from_ref(trigger));
    }

    #[cfg(test)]
    pub(crate) fn trigger_activity_movement(
        &mut self,
        terminal_area: Rect,
        state: &MissionControlState,
        trigger: &ActivityMovementTrigger,
    ) {
        self.trigger_activity_movement_batch(terminal_area, state, std::slice::from_ref(trigger));
    }

    pub(crate) fn running_prompt_animating(&self) -> bool {
        self.running_status_animates() && self.running_prompt_active
    }

    fn update_running_status_frame(&mut self, now: Instant) {
        if !self.running_status_animates() || !self.running_prompt_active {
            return;
        }
        let Some(started) = self.running_started else {
            return;
        };
        let next = (now.duration_since(started).as_millis() / RUNNING_STATUS_FRAME_MS) as usize
            % RUNNING_STATUS_FRAMES.len();
        if next != self.running_status_frame {
            self.running_status_frame = next;
            self.running_status_changed = true;
        }
    }

    fn running_status_text(&self) -> Option<&'static str> {
        if self.mode == TuiEffectMode::Off || !self.running_prompt_active {
            return None;
        }
        if self.running_status_animates() {
            Some(RUNNING_STATUS_FRAMES[self.running_status_frame])
        } else {
            Some(RUNNING_STATUS_STATIC)
        }
    }

    fn running_status_animates(&self) -> bool {
        matches!(self.mode, TuiEffectMode::Standard | TuiEffectMode::Full)
    }

    fn insert_activity_completion_target(&mut self, id: ActivityId, area: Rect, effect: Effect) {
        insert_activity_target(
            ActivityTargetSet {
                manager: &mut self.manager,
                targets: &mut self.activity_completion_targets,
                order: &mut self.activity_completion_order,
                max_targets: MAX_ACTIVITY_COMPLETION_EFFECTS,
            },
            id,
            area,
            effect,
            TuiFxKey::ActivityCompletion,
        );
    }

    fn insert_activity_movement_target(&mut self, id: ActivityId, area: Rect, effect: Effect) {
        insert_activity_target(
            ActivityTargetSet {
                manager: &mut self.manager,
                targets: &mut self.activity_movement_targets,
                order: &mut self.activity_movement_order,
                max_targets: MAX_ACTIVITY_MOVEMENT_EFFECTS,
            },
            id,
            area,
            effect,
            TuiFxKey::ActivityMovement,
        );
    }

    fn insert_transcript_card_target(&mut self, id: TranscriptCardId, area: Rect, effect: Effect) {
        if self.transcript_card_targets.contains_key(&id) {
            self.transcript_card_order
                .retain(|existing| existing != &id);
        }
        while self.transcript_card_targets.len() >= MAX_TRANSCRIPT_CARD_EFFECTS {
            let Some(evicted) = self.transcript_card_order.pop_front() else {
                break;
            };
            self.transcript_card_targets.remove(&evicted);
            self.manager
                .cancel_unique_effect(TuiFxKey::TranscriptCard(evicted));
        }

        let area_ref = RefRect::new(area);
        self.manager.add_unique_effect(
            TuiFxKey::TranscriptCard(id.clone()),
            fx::dynamic_area(area_ref.clone(), effect),
        );
        self.transcript_card_targets
            .insert(id.clone(), TranscriptCardEffectTarget { area_ref });
        self.transcript_card_order.push_back(id);
    }

    fn insert_active_transcript_card_target(&mut self, id: TranscriptCardId, area: Rect) {
        if self.active_transcript_card_targets.contains_key(&id) {
            self.active_transcript_card_order
                .retain(|existing| existing != &id);
        }
        while self.active_transcript_card_targets.len() >= MAX_ACTIVE_TRANSCRIPT_CARD_EFFECTS {
            let Some(evicted) = self.active_transcript_card_order.pop_front() else {
                break;
            };
            self.active_transcript_card_targets.remove(&evicted);
            self.manager
                .cancel_unique_effect(TuiFxKey::ActiveTranscriptCard(evicted));
        }

        let area_ref = RefRect::new(area);
        self.manager.add_unique_effect(
            TuiFxKey::ActiveTranscriptCard(id.clone()),
            fx::dynamic_area(area_ref.clone(), active_transcript_card_border_effect()),
        );
        self.active_transcript_card_targets
            .insert(id.clone(), TranscriptCardEffectTarget { area_ref });
        self.active_transcript_card_order.push_back(id);
    }

    fn allow_activity_movement_trigger(&mut self, id: &ActivityId, now: Instant) -> bool {
        if self
            .activity_movement_last_by_id
            .get(id)
            .is_some_and(|last| now.duration_since(*last) < ACTIVITY_MOVEMENT_PER_ID_INTERVAL)
        {
            return false;
        }
        self.activity_movement_last_by_id.insert(id.clone(), now);
        true
    }

    #[cfg(test)]
    fn sync_activity_targets(&mut self, terminal_area: Rect, state: &MissionControlState) {
        let layout = layout_for(terminal_area, state);
        self.sync_activity_targets_with_layout(layout, state);
    }

    fn sync_activity_targets_with_layout(
        &mut self,
        layout: TuiLayout,
        state: &MissionControlState,
    ) {
        sync_activity_target_set(
            &mut self.manager,
            &mut self.activity_completion_targets,
            &mut self.activity_completion_order,
            layout.activity_tree,
            state,
            TuiFxKey::ActivityCompletion,
        );
        sync_activity_target_set(
            &mut self.manager,
            &mut self.activity_movement_targets,
            &mut self.activity_movement_order,
            layout.activity_tree,
            state,
            TuiFxKey::ActivityMovement,
        );
    }

    #[cfg(test)]
    fn sync_transcript_card_targets(&mut self, terminal_area: Rect, state: &MissionControlState) {
        let layout = layout_for(terminal_area, state);
        self.sync_transcript_card_targets_with_layout(layout, state);
    }

    fn sync_transcript_card_targets_with_layout(
        &mut self,
        layout: TuiLayout,
        state: &MissionControlState,
    ) {
        let ids = self
            .transcript_card_targets
            .keys()
            .cloned()
            .collect::<Vec<_>>();
        for id in ids {
            match render::transcript::transcript_card_target_area_for_id(
                layout.transcript,
                state,
                &id,
            ) {
                Some(target) => {
                    if let Some(active_target) = self.transcript_card_targets.get(&id) {
                        active_target.area_ref.set(target.area);
                    }
                }
                None => {
                    if self.transcript_card_targets.remove(&id).is_some() {
                        self.transcript_card_order
                            .retain(|existing| existing != &id);
                        self.manager
                            .cancel_unique_effect(TuiFxKey::TranscriptCard(id));
                    }
                }
            }
        }
    }

    #[cfg(test)]
    fn sync_active_transcript_card_targets(
        &mut self,
        terminal_area: Rect,
        state: &MissionControlState,
    ) {
        let layout = layout_for(terminal_area, state);
        self.sync_active_transcript_card_targets_with_layout(layout, state);
    }

    fn sync_active_transcript_card_targets_with_layout(
        &mut self,
        layout: TuiLayout,
        state: &MissionControlState,
    ) {
        if !matches!(self.mode, TuiEffectMode::Standard | TuiEffectMode::Full) {
            self.cancel_active_transcript_card_targets();
            return;
        }
        let targets =
            render::transcript::running_transcript_card_target_areas(layout.transcript, state);
        let target_ids = targets
            .iter()
            .map(|target| target.id.clone())
            .collect::<Vec<_>>();
        let active_ids = self
            .active_transcript_card_targets
            .keys()
            .cloned()
            .collect::<Vec<_>>();
        for id in active_ids {
            if target_ids.contains(&id) {
                continue;
            }
            if self.active_transcript_card_targets.remove(&id).is_some() {
                self.active_transcript_card_order
                    .retain(|existing| existing != &id);
                self.manager
                    .cancel_unique_effect(TuiFxKey::ActiveTranscriptCard(id));
            }
        }
        for target in targets {
            if let Some(active_target) = self.active_transcript_card_targets.get(&target.id) {
                active_target.area_ref.set(target.area);
            } else {
                self.insert_active_transcript_card_target(target.id, target.area);
            }
        }
    }

    #[cfg(test)]
    fn sync_assistant_reveal_target(&mut self, terminal_area: Rect, state: &MissionControlState) {
        let layout = layout_for(terminal_area, state);
        self.sync_assistant_reveal_target_with_layout(layout, state);
    }

    fn sync_assistant_reveal_target_with_layout(
        &mut self,
        layout: TuiLayout,
        state: &MissionControlState,
    ) {
        let Some(active_identity) = self
            .assistant_reveal_target
            .as_ref()
            .map(|target| target.identity)
        else {
            return;
        };
        if !transcript_effects_visible(state) {
            self.cancel_assistant_reveal();
            return;
        }
        match render::transcript::assistant_reveal_target_area(layout.transcript, state) {
            Some(target) if target.identity == active_identity => {
                if let Some(active_target) = self.assistant_reveal_target.as_ref() {
                    active_target.area_ref.set(target.area);
                }
            }
            _ => self.cancel_assistant_reveal(),
        }
    }

    fn clear_activity_targets(&mut self) {
        self.activity_completion_targets.clear();
        self.activity_completion_order.clear();
        self.activity_movement_targets.clear();
        self.activity_movement_order.clear();
        self.activity_movement_last_by_id.clear();
    }

    fn clear_transcript_card_targets(&mut self) {
        self.transcript_card_targets.clear();
        self.transcript_card_order.clear();
    }

    fn cancel_active_transcript_card_targets(&mut self) {
        let ids = self
            .active_transcript_card_targets
            .keys()
            .cloned()
            .collect::<Vec<_>>();
        for id in ids {
            self.manager
                .cancel_unique_effect(TuiFxKey::ActiveTranscriptCard(id));
        }
        self.active_transcript_card_targets.clear();
        self.active_transcript_card_order.clear();
    }

    fn cancel_assistant_reveal(&mut self) {
        self.manager.cancel_unique_effect(TuiFxKey::AssistantReveal);
        self.clear_assistant_reveal_target();
    }

    fn clear_assistant_reveal_target(&mut self) {
        self.assistant_reveal_target = None;
    }
}

struct ActivityTargetSet<'a> {
    manager: &'a mut EffectManager<TuiFxKey>,
    targets: &'a mut BTreeMap<ActivityId, ActivityEffectTarget>,
    order: &'a mut VecDeque<ActivityId>,
    max_targets: usize,
}

fn insert_activity_target(
    set: ActivityTargetSet<'_>,
    id: ActivityId,
    area: Rect,
    effect: Effect,
    key: impl Fn(ActivityId) -> TuiFxKey,
) {
    if set.targets.contains_key(&id) {
        set.order.retain(|existing| existing != &id);
    }
    while set.targets.len() >= set.max_targets {
        let Some(evicted) = set.order.pop_front() else {
            break;
        };
        set.targets.remove(&evicted);
        set.manager.cancel_unique_effect(key(evicted));
    }

    let area_ref = RefRect::new(area);
    let dynamic_effect = fx::dynamic_area(area_ref.clone(), effect);
    set.manager
        .add_unique_effect(key(id.clone()), dynamic_effect);
    set.targets
        .insert(id.clone(), ActivityEffectTarget { area_ref });
    set.order.push_back(id);
}

fn sync_activity_target_set(
    manager: &mut EffectManager<TuiFxKey>,
    targets: &mut BTreeMap<ActivityId, ActivityEffectTarget>,
    order: &mut VecDeque<ActivityId>,
    activity_tree_area: Rect,
    state: &MissionControlState,
    key: impl Fn(ActivityId) -> TuiFxKey,
) {
    let ids = targets.keys().cloned().collect::<Vec<_>>();
    for id in ids {
        match visible_activity_effect_area(activity_tree_area, state, &id) {
            Some(area) => {
                if let Some(target) = targets.get(&id) {
                    target.area_ref.set(area);
                }
            }
            None => {
                if targets.remove(&id).is_some() {
                    order.retain(|existing| existing != &id);
                    manager.cancel_unique_effect(key(id));
                }
            }
        }
    }
}

impl From<super::state::TuiFocusPane> for super::layout::TuiPane {
    fn from(value: super::state::TuiFocusPane) -> Self {
        match value {
            super::state::TuiFocusPane::Transcript => Self::Transcript,
            super::state::TuiFocusPane::ActivityTree => Self::ActivityTree,
            super::state::TuiFocusPane::ActivityDetail => Self::Detail,
            super::state::TuiFocusPane::Prompt => Self::Prompt,
        }
    }
}

fn border_effect_area(area: Rect) -> Option<Rect> {
    (area.width >= 4 && area.height >= 3).then_some(area)
}

fn running_status_area(terminal_area: Rect, state: &MissionControlState) -> Option<Rect> {
    let prompt = layout_for(terminal_area, state).prompt;
    if prompt.width < 8 || prompt.height < 3 {
        return None;
    }
    Some(Rect::new(
        prompt.x,
        prompt.y.saturating_add(prompt.height.saturating_sub(1)),
        prompt.width.min(16),
        1,
    ))
}

fn focus_border_effect(area: Rect) -> Effect {
    fx::ping_pong(fx::fade_to_fg(
        MATRIX_GREEN.green_neon,
        (90, Interpolation::SineOut),
    ))
    .with_area(area)
    .with_filter(CellFilter::Outer(Margin::new(1, 1)))
}

fn prompt_submit_effect(area: Rect) -> Effect {
    fx::parallel(&[
        fx::paint_bg(MATRIX_GREEN.success_bg, 120)
            .with_area(area)
            .with_filter(CellFilter::Inner(Margin::new(1, 1))),
        fx::fade_from_fg(MATRIX_GREEN.green_neon, (180, Interpolation::SineOut))
            .with_area(area)
            .with_filter(CellFilter::NonEmpty),
    ])
}

fn visible_activity_effect_area(
    activity_tree_area: Rect,
    state: &MissionControlState,
    id: &ActivityId,
) -> Option<Rect> {
    if !activity_tree_effects_visible(state) {
        return None;
    }
    render::activity::activity_tree_row_area(activity_tree_area, state, id)
}

pub(in crate::tui) fn transcript_effects_visible(state: &MissionControlState) -> bool {
    activity_tree_effects_visible(state)
}

fn activity_tree_effects_visible(state: &MissionControlState) -> bool {
    !state.show_help
        && state.right_column_tab() == super::state::RightColumnTab::Activity
        && state.modals.model_picker.is_none()
        && state.modals.login_picker.is_none()
        && state.modals.active_login.is_none()
        && state.modals.custom_provider_setup.is_none()
        && state.modals.logout_confirmation.is_none()
        && state
            .modals
            .custom_provider_replacement_confirmation
            .is_none()
        && state.modals.system_prompt_modal.is_none()
        && state.modals.skills_modal.is_none()
        && state.modals.session_picker.is_none()
}

fn activity_completion_effect(status: ActivityStatus) -> Option<Effect> {
    let color = match status {
        ActivityStatus::Success => MATRIX_GREEN.green_neon,
        ActivityStatus::Failed => MATRIX_GREEN.lavender_cool,
        ActivityStatus::Queued
        | ActivityStatus::Running
        | ActivityStatus::Writing
        | ActivityStatus::Canceled => return None,
    };
    Some(fx::fade_from_fg(color, (180, Interpolation::SineOut)).with_filter(CellFilter::Text))
}

fn activity_movement_effect() -> Effect {
    fx::parallel(&[
        fx::sweep_in(
            Motion::LeftToRight,
            6,
            0,
            MATRIX_GREEN.background,
            (120, Interpolation::SineOut),
        )
        .with_filter(CellFilter::NonEmpty),
        fx::fade_from_fg(MATRIX_GREEN.cyan_mint, (140, Interpolation::SineOut))
            .with_filter(CellFilter::Text),
    ])
}

fn assistant_reveal_effect() -> Effect {
    fx::parallel(&[
        fx::sweep_in(
            Motion::LeftToRight,
            10,
            0,
            MATRIX_GREEN.background,
            (320, Interpolation::QuadOut),
        )
        .with_filter(CellFilter::Text),
        fx::fade_from_fg(MATRIX_GREEN.cyan_mint, (260, Interpolation::SineOut))
            .with_filter(CellFilter::Text),
    ])
}

fn transcript_card_arrival_effect() -> Effect {
    fx::parallel(&[
        fx::fade_from_fg(MATRIX_GREEN.cyan_mint, (180, Interpolation::SineOut))
            .with_filter(CellFilter::Text),
        fx::sweep_in(
            Motion::LeftToRight,
            6,
            0,
            MATRIX_GREEN.background,
            (150, Interpolation::SineOut),
        )
        .with_filter(CellFilter::NonEmpty),
    ])
}

fn transcript_card_finalization_effect(status: ActivityStatus) -> Effect {
    let color = match status {
        ActivityStatus::Failed => MATRIX_GREEN.lavender_cool,
        _ => MATRIX_GREEN.green_neon,
    };
    fx::fade_from_fg(color, (220, Interpolation::SineOut)).with_filter(CellFilter::Text)
}

fn active_transcript_card_border_effect() -> Effect {
    fx::repeating(fx::ping_pong(fx::fade_to_fg(
        MATRIX_GREEN.green_neon,
        (260, Interpolation::SineOut),
    )))
    .with_filter(CellFilter::Outer(Margin::new(1, 1)))
}

fn running_status_effect(area: Rect) -> Effect {
    fx::fade_from_fg(MATRIX_GREEN.green_neon, (220, Interpolation::SineOut))
        .with_area(area)
        .with_filter(CellFilter::NonEmpty)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn off_mode_does_not_start_effects() {
        let mut effects = TuiEffects::new(TuiEffectMode::Off);
        let state = MissionControlState::default();

        effects.trigger_prompt_submit(Rect::new(0, 0, 100, 30), &state);
        effects.trigger_focus_border(Rect::new(0, 0, 100, 30), &state);
        effects.sync_running_prompt(true, Rect::new(0, 0, 100, 30), &state);

        assert!(!effects.needs_redraw());
        assert_eq!(effects.frame().running_status, None);
    }

    #[test]
    fn reduced_mode_uses_static_running_status_without_continuous_effect() {
        let mut effects = TuiEffects::new(TuiEffectMode::Reduced);
        let state = MissionControlState::default();

        effects.sync_running_prompt(true, Rect::new(0, 0, 100, 30), &state);

        assert!(effects.needs_redraw());
        assert_eq!(effects.frame().running_status, Some(RUNNING_STATUS_STATIC));
    }

    #[test]
    fn standard_mode_starts_finite_visual_effects() {
        let mut effects = TuiEffects::new(TuiEffectMode::Standard);
        let state = MissionControlState::default();

        effects.trigger_prompt_submit(Rect::new(0, 0, 100, 30), &state);
        effects.trigger_focus_border(Rect::new(0, 0, 100, 30), &state);
        effects.sync_running_prompt(true, Rect::new(0, 0, 100, 30), &state);

        assert!(effects.needs_redraw());
        assert!(effects.frame().running_status.is_some());
    }

    #[test]
    fn running_status_target_uses_prompt_bottom_row_not_transcript() {
        let state = MissionControlState::default();
        let terminal = Rect::new(0, 0, 100, 30);
        let layout = layout_for(terminal, &state);

        let target = running_status_area(terminal, &state).expect("running status target");

        assert_eq!(target.y, layout.prompt.y + layout.prompt.height - 1);
        assert!(target.x >= layout.prompt.x);
        assert!(target.x + target.width <= layout.prompt.x + layout.prompt.width);
        assert!(!rects_overlap(target, layout.transcript));
    }

    #[test]
    fn small_terminal_skips_targeted_effects() {
        let mut effects = TuiEffects::new(TuiEffectMode::Standard);
        let state = MissionControlState::default();

        effects.trigger_prompt_submit(Rect::new(0, 0, 3, 2), &state);
        effects.trigger_focus_border(Rect::new(0, 0, 3, 2), &state);

        assert!(!effects.needs_redraw());
    }

    fn rects_overlap(a: Rect, b: Rect) -> bool {
        a.x < b.x + b.width && b.x < a.x + a.width && a.y < b.y + b.height && b.y < a.y + a.height
    }

    fn state_with_activities(count: usize) -> MissionControlState {
        let mut state = MissionControlState::default();
        for index in 0..count {
            state.apply_activity_event(crate::output::ActivityEvent::Started {
                id: ActivityId::new(format!("tool-{index}")),
                parent_id: None,
                kind: crate::output::ActivityKind::Tool,
                status: ActivityStatus::Running,
                metadata: crate::output::ActivityMetadata::new(format!("tool {index}")),
            });
        }
        state
    }

    fn completion_trigger(id: impl Into<String>) -> ActivityCompletionTrigger {
        ActivityCompletionTrigger {
            id: ActivityId::new(id),
            status: ActivityStatus::Success,
        }
    }

    fn state_with_completed_activity() -> (MissionControlState, ActivityCompletionTrigger) {
        let state = state_with_activities(1);
        (state, completion_trigger("tool-0"))
    }

    fn state_with_running_tool_transcript() -> MissionControlState {
        let mut state = MissionControlState::default();
        let activity_id = ActivityId::new("tool-0");
        state.transcript.push("tool: ⟳ read · running".to_string());
        state.transcript_activity_links.insert(
            0,
            crate::tui::transcript_cards::TranscriptActivityLink {
                activity_id: activity_id.clone(),
                tool_name: "read".to_string(),
            },
        );
        state.apply_activity_event(crate::output::ActivityEvent::Started {
            id: activity_id,
            parent_id: None,
            kind: crate::output::ActivityKind::Tool,
            status: ActivityStatus::Running,
            metadata: crate::output::ActivityMetadata::new("read src/lib.rs"),
        });
        state
    }

    fn state_with_final_assistant(text: &str) -> MissionControlState {
        let mut state = MissionControlState::default();
        state.apply_output_event(&crate::output::OutputEvent::AssistantComplete {
            text: text.to_string(),
        });
        state
    }

    #[test]
    fn transcript_card_effects_respect_modes_and_tiny_targets() {
        let mut state = MissionControlState::default();
        state.apply_output_event(&crate::output::OutputEvent::UserPrompt {
            text: "inspect".to_string(),
        });
        let mut off = TuiEffects::new(TuiEffectMode::Off);
        let mut reduced = TuiEffects::new(TuiEffectMode::Reduced);
        let mut standard = TuiEffects::new(TuiEffectMode::Standard);

        off.trigger_latest_transcript_card(Rect::new(0, 0, 100, 30), &state);
        reduced.trigger_latest_transcript_card(Rect::new(0, 0, 100, 30), &state);
        standard.trigger_latest_transcript_card(Rect::new(0, 0, 8, 2), &state);

        assert!(off.transcript_card_targets.is_empty());
        assert!(reduced.transcript_card_targets.is_empty());
        assert!(standard.transcript_card_targets.is_empty());

        standard.trigger_latest_transcript_card(Rect::new(0, 0, 100, 30), &state);
        assert_eq!(standard.transcript_card_targets.len(), 1);
        assert!(standard.needs_redraw());
    }

    #[test]
    fn transcript_card_effect_replaces_duplicate_key_and_cancels_when_hidden() {
        let mut state = MissionControlState::default();
        state.apply_output_event(&crate::output::OutputEvent::UserPrompt {
            text: "inspect".to_string(),
        });
        let mut effects = TuiEffects::new(TuiEffectMode::Standard);

        effects.trigger_latest_transcript_card(Rect::new(0, 0, 100, 30), &state);
        effects.trigger_latest_transcript_card(Rect::new(0, 0, 100, 30), &state);

        assert_eq!(effects.transcript_card_targets.len(), 1);
        assert_eq!(effects.transcript_card_order.len(), 1);

        state.show_help = true;
        effects.sync_transcript_card_targets(Rect::new(0, 0, 100, 30), &state);

        assert!(effects.transcript_card_targets.is_empty());
        assert!(effects.transcript_card_order.is_empty());
    }

    #[test]
    fn transcript_activity_card_effect_targets_linked_tool_card() {
        let mut state = state_with_activities(1);
        let activity_id = ActivityId::new("tool-0");
        state
            .transcript
            .push("tool: ✓ read · completed".to_string());
        state.transcript_activity_links.insert(
            0,
            crate::tui::transcript_cards::TranscriptActivityLink {
                activity_id: activity_id.clone(),
                tool_name: "read".to_string(),
            },
        );
        let trigger = ActivityCompletionTrigger {
            id: activity_id,
            status: ActivityStatus::Success,
        };
        let mut effects = TuiEffects::new(TuiEffectMode::Standard);

        effects.trigger_transcript_activity_card(Rect::new(0, 0, 100, 30), &state, &trigger);

        assert_eq!(effects.transcript_card_targets.len(), 1);
        assert!(
            effects
                .transcript_card_targets
                .keys()
                .any(|id| id.entry_index == 0)
        );
    }

    #[test]
    fn active_transcript_card_borders_respect_modes_and_wide_targets() {
        let state = state_with_running_tool_transcript();
        let mut off = TuiEffects::new(TuiEffectMode::Off);
        let mut reduced = TuiEffects::new(TuiEffectMode::Reduced);
        let mut standard = TuiEffects::new(TuiEffectMode::Standard);

        off.sync_active_transcript_card_targets(Rect::new(0, 0, 100, 30), &state);
        reduced.sync_active_transcript_card_targets(Rect::new(0, 0, 100, 30), &state);
        standard.sync_active_transcript_card_targets(Rect::new(0, 0, 40, 20), &state);

        assert!(off.active_transcript_card_targets.is_empty());
        assert!(reduced.active_transcript_card_targets.is_empty());
        assert!(standard.active_transcript_card_targets.is_empty());

        standard.sync_active_transcript_card_targets(Rect::new(0, 0, 100, 30), &state);

        assert_eq!(standard.active_transcript_card_targets.len(), 1);
        assert!(standard.needs_redraw());
    }

    #[test]
    fn active_transcript_card_borders_cancel_when_card_completes_or_hides() {
        let mut state = state_with_running_tool_transcript();
        let mut effects = TuiEffects::new(TuiEffectMode::Standard);

        effects.sync_active_transcript_card_targets(Rect::new(0, 0, 100, 30), &state);
        assert_eq!(effects.active_transcript_card_targets.len(), 1);

        state.apply_activity_event(crate::output::ActivityEvent::Finished {
            id: ActivityId::new("tool-0"),
            status: ActivityStatus::Success,
            metadata: None,
        });
        effects.sync_active_transcript_card_targets(Rect::new(0, 0, 100, 30), &state);
        assert!(effects.active_transcript_card_targets.is_empty());

        state = state_with_running_tool_transcript();
        effects.sync_active_transcript_card_targets(Rect::new(0, 0, 100, 30), &state);
        assert_eq!(effects.active_transcript_card_targets.len(), 1);

        state.show_help = true;
        effects.sync_active_transcript_card_targets(Rect::new(0, 0, 100, 30), &state);
        assert!(effects.active_transcript_card_targets.is_empty());
    }

    #[test]
    fn assistant_reveal_respects_mode_and_target_size() {
        let state = state_with_final_assistant("final answer");
        let mut off = TuiEffects::new(TuiEffectMode::Off);
        let mut reduced = TuiEffects::new(TuiEffectMode::Reduced);
        let mut standard = TuiEffects::new(TuiEffectMode::Standard);

        off.trigger_assistant_reveal(Rect::new(0, 0, 100, 30), &state);
        reduced.trigger_assistant_reveal(Rect::new(0, 0, 100, 30), &state);
        standard.trigger_assistant_reveal(Rect::new(0, 0, 7, 6), &state);

        assert!(off.assistant_reveal_target.is_none());
        assert!(reduced.assistant_reveal_target.is_none());
        assert!(standard.assistant_reveal_target.is_none());

        standard.trigger_assistant_reveal(Rect::new(0, 0, 100, 30), &state);
        assert!(standard.assistant_reveal_target.is_some());
        assert!(standard.needs_redraw());
    }

    #[test]
    fn assistant_reveal_skips_duplicate_identity_and_replaces_new_final_answer() {
        let mut state = state_with_final_assistant("first answer");
        let mut effects = TuiEffects::new(TuiEffectMode::Standard);

        effects.trigger_assistant_reveal(Rect::new(0, 0, 100, 30), &state);
        let first_identity = effects.assistant_reveal_target.as_ref().unwrap().identity;
        effects.trigger_assistant_reveal(Rect::new(0, 0, 100, 30), &state);
        assert_eq!(
            effects.assistant_reveal_target.as_ref().unwrap().identity,
            first_identity
        );

        state.apply_output_event(&crate::output::OutputEvent::UserPrompt {
            text: "next".to_string(),
        });
        state.apply_output_event(&crate::output::OutputEvent::AssistantComplete {
            text: "second answer".to_string(),
        });
        effects.trigger_assistant_reveal(Rect::new(0, 0, 100, 30), &state);

        let second_identity = effects.assistant_reveal_target.as_ref().unwrap().identity;
        assert_ne!(first_identity, second_identity);
        assert_eq!(second_identity.entry_index, 2);
    }

    #[test]
    fn assistant_reveal_revalidates_resize_and_cancels_when_hidden_or_mismatched() {
        let mut state = state_with_final_assistant("final answer");
        let mut effects = TuiEffects::new(TuiEffectMode::Standard);

        effects.trigger_assistant_reveal(Rect::new(0, 0, 100, 30), &state);
        let before = effects
            .assistant_reveal_target
            .as_ref()
            .unwrap()
            .area_ref
            .get();
        effects.sync_assistant_reveal_target(Rect::new(0, 0, 120, 40), &state);
        let after = effects
            .assistant_reveal_target
            .as_ref()
            .unwrap()
            .area_ref
            .get();
        assert_ne!(before, after);

        state.show_help = true;
        effects.sync_assistant_reveal_target(Rect::new(0, 0, 120, 40), &state);
        assert!(effects.assistant_reveal_target.is_none());

        state.show_help = false;
        effects.trigger_assistant_reveal(Rect::new(0, 0, 120, 40), &state);
        assert!(effects.assistant_reveal_target.is_none());
    }

    #[test]
    fn assistant_reveal_cancels_when_run_starts() {
        let state = state_with_final_assistant("final answer");
        let mut effects = TuiEffects::new(TuiEffectMode::Standard);

        effects.trigger_assistant_reveal(Rect::new(0, 0, 100, 30), &state);
        assert!(effects.assistant_reveal_target.is_some());

        effects.sync_running_prompt(true, Rect::new(0, 0, 100, 30), &state);
        assert!(effects.assistant_reveal_target.is_none());
    }

    #[test]
    fn activity_completion_flash_respects_mode_and_target_size() {
        let (state, trigger) = state_with_completed_activity();
        let mut off = TuiEffects::new(TuiEffectMode::Off);
        let mut reduced = TuiEffects::new(TuiEffectMode::Reduced);

        off.trigger_activity_completion(Rect::new(0, 0, 100, 30), &state, &trigger);
        reduced.trigger_activity_completion(Rect::new(0, 0, 100, 30), &state, &trigger);

        assert!(!off.needs_redraw());
        assert!(reduced.needs_redraw());

        let mut standard = TuiEffects::new(TuiEffectMode::Standard);
        standard.trigger_activity_completion(Rect::new(0, 0, 8, 2), &state, &trigger);
        assert!(!standard.needs_redraw());
    }

    #[test]
    fn full_mode_starts_phase_a_activity_effects() {
        let (state, completion) = state_with_completed_activity();
        let movement = ActivityMovementTrigger::new(completion.id.clone());
        let mut effects = TuiEffects::new(TuiEffectMode::Full);

        effects.trigger_activity_completion(Rect::new(0, 0, 100, 30), &state, &completion);
        effects.trigger_activity_movement(Rect::new(0, 0, 100, 30), &state, &movement);

        assert_eq!(effects.activity_completion_targets.len(), 1);
        assert_eq!(effects.activity_movement_targets.len(), 1);
        assert!(effects.needs_redraw());
    }

    #[test]
    fn activity_completion_flash_excludes_canceled_status() {
        let (state, mut trigger) = state_with_completed_activity();
        trigger.status = ActivityStatus::Canceled;
        let mut effects = TuiEffects::new(TuiEffectMode::Standard);

        effects.trigger_activity_completion(Rect::new(0, 0, 100, 30), &state, &trigger);

        assert!(effects.activity_completion_targets.is_empty());
        assert!(!effects.needs_redraw());
    }

    #[test]
    fn activity_completion_flash_replaces_same_activity_key() {
        let (state, trigger) = state_with_completed_activity();
        let mut effects = TuiEffects::new(TuiEffectMode::Standard);

        effects.trigger_activity_completion(Rect::new(0, 0, 100, 30), &state, &trigger);
        effects.trigger_activity_completion(Rect::new(0, 0, 100, 30), &state, &trigger);

        assert_eq!(effects.activity_completion_targets.len(), 1);
        assert!(effects.needs_redraw());
    }

    #[test]
    fn activity_completion_flash_uses_bounded_per_activity_keys() {
        let state = state_with_activities(MAX_ACTIVITY_COMPLETION_EFFECTS + 1);
        let mut effects = TuiEffects::new(TuiEffectMode::Standard);

        for index in 0..=MAX_ACTIVITY_COMPLETION_EFFECTS {
            effects.trigger_activity_completion(
                Rect::new(0, 0, 120, 100),
                &state,
                &completion_trigger(format!("tool-{index}")),
            );
        }

        assert_eq!(
            effects.activity_completion_targets.len(),
            MAX_ACTIVITY_COMPLETION_EFFECTS
        );
        assert!(
            !effects
                .activity_completion_targets
                .contains_key(&ActivityId::new("tool-0"))
        );
        assert!(
            effects
                .activity_completion_targets
                .contains_key(&ActivityId::new(format!(
                    "tool-{MAX_ACTIVITY_COMPLETION_EFFECTS}"
                )))
        );
    }

    #[test]
    fn activity_completion_flash_revalidates_dynamic_target_on_resize() {
        let (state, trigger) = state_with_completed_activity();
        let mut effects = TuiEffects::new(TuiEffectMode::Standard);

        effects.trigger_activity_completion(Rect::new(0, 0, 100, 30), &state, &trigger);
        let before = effects
            .activity_completion_targets
            .get(&trigger.id)
            .unwrap()
            .area_ref
            .get();

        effects.sync_activity_targets(Rect::new(0, 0, 120, 40), &state);

        let after = effects
            .activity_completion_targets
            .get(&trigger.id)
            .unwrap()
            .area_ref
            .get();
        assert_ne!(before, after);
        assert_eq!(
            Some(after),
            visible_activity_effect_area(
                layout_for(Rect::new(0, 0, 120, 40), &state).activity_tree,
                &state,
                &trigger.id,
            )
        );
    }

    #[test]
    fn activity_completion_flash_cancels_when_target_hidden() {
        let (mut state, trigger) = state_with_completed_activity();
        let mut effects = TuiEffects::new(TuiEffectMode::Standard);

        effects.trigger_activity_completion(Rect::new(0, 0, 100, 30), &state, &trigger);
        assert_eq!(effects.activity_completion_targets.len(), 1);

        state.show_help = true;
        effects.sync_activity_targets(Rect::new(0, 0, 100, 30), &state);

        assert!(effects.activity_completion_targets.is_empty());
    }

    #[test]
    fn activity_completion_flash_skips_selected_activity_when_tree_row_hidden() {
        let state = state_with_activities(1);
        let trigger = completion_trigger("tool-0");
        let mut effects = TuiEffects::new(TuiEffectMode::Standard);

        effects.trigger_activity_completion(Rect::new(0, 0, 8, 2), &state, &trigger);

        assert!(effects.activity_completion_targets.is_empty());
        assert!(!effects.needs_redraw());
    }

    #[test]
    fn activity_completion_flash_cancels_when_tree_row_scrolls_away() {
        let mut state = state_with_activities(40);
        let trigger = completion_trigger("tool-39");
        let mut effects = TuiEffects::new(TuiEffectMode::Standard);

        effects.trigger_activity_completion(Rect::new(0, 0, 100, 30), &state, &trigger);
        assert_eq!(effects.activity_completion_targets.len(), 1);

        state.selected = 0;
        state.activity_scroll = 0;
        effects.sync_activity_targets(Rect::new(0, 0, 100, 30), &state);

        assert!(effects.activity_completion_targets.is_empty());
    }

    #[test]
    fn activity_movement_respects_mode_and_target_size() {
        let state = state_with_activities(1);
        let trigger = ActivityMovementTrigger::new(ActivityId::new("tool-0"));
        let mut off = TuiEffects::new(TuiEffectMode::Off);
        let mut reduced = TuiEffects::new(TuiEffectMode::Reduced);
        let mut standard = TuiEffects::new(TuiEffectMode::Standard);

        off.trigger_activity_movement(Rect::new(0, 0, 100, 30), &state, &trigger);
        reduced.trigger_activity_movement(Rect::new(0, 0, 100, 30), &state, &trigger);
        standard.trigger_activity_movement(Rect::new(0, 0, 8, 2), &state, &trigger);

        assert!(off.activity_movement_targets.is_empty());
        assert!(reduced.activity_movement_targets.is_empty());
        assert!(standard.activity_movement_targets.is_empty());

        standard.trigger_activity_movement(Rect::new(0, 0, 100, 30), &state, &trigger);
        assert_eq!(standard.activity_movement_targets.len(), 1);
        assert!(standard.needs_redraw());
    }

    #[test]
    fn activity_movement_is_rate_limited_per_activity_id_not_globally() {
        let state = state_with_activities(3);
        let mut effects = TuiEffects::new(TuiEffectMode::Standard);
        let first = ActivityMovementTrigger::new(ActivityId::new("tool-0"));
        let second = ActivityMovementTrigger::new(ActivityId::new("tool-1"));

        effects.trigger_activity_movement(Rect::new(0, 0, 120, 40), &state, &first);
        effects.trigger_activity_movement(Rect::new(0, 0, 120, 40), &state, &second);

        assert_eq!(effects.activity_movement_targets.len(), 2);
        assert!(
            effects
                .activity_movement_targets
                .contains_key(&ActivityId::new("tool-0"))
        );
        assert!(
            effects
                .activity_movement_targets
                .contains_key(&ActivityId::new("tool-1"))
        );

        effects.trigger_activity_movement(Rect::new(0, 0, 120, 40), &state, &first);
        assert_eq!(effects.activity_movement_targets.len(), 2);
    }

    #[test]
    fn activity_movement_skips_selected_activity_when_tree_row_hidden() {
        let state = state_with_activities(1);
        let trigger = ActivityMovementTrigger::new(ActivityId::new("tool-0"));

        let target = visible_activity_effect_area(Rect::new(0, 0, 8, 2), &state, &trigger.id);

        assert_eq!(target, None);
    }

    #[test]
    fn activity_movement_cancels_when_tree_row_scrolls_away() {
        let mut state = state_with_activities(40);
        let trigger = ActivityMovementTrigger::new(ActivityId::new("tool-39"));
        let mut effects = TuiEffects::new(TuiEffectMode::Standard);

        effects.trigger_activity_movement(Rect::new(0, 0, 100, 30), &state, &trigger);
        assert_eq!(effects.activity_movement_targets.len(), 1);

        state.selected = 0;
        state.activity_scroll = 0;
        effects.sync_activity_targets(Rect::new(0, 0, 100, 30), &state);

        assert!(effects.activity_movement_targets.is_empty());
    }
}
