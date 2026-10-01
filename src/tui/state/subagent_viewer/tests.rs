use super::*;
use crate::output::{ActivityEvent, ActivityId, ActivityKind, ActivityMetadata, ActivityStatus};
use ratatui::text::{Line, Span};

#[test]
fn steering_card_is_child_scoped_and_between_assistant_segments() {
    let (mut state, _, tasks) = viewer_state(2);
    for (name, kind, label, text) in [
        (
            "before",
            ActivityKind::Assistant,
            "assistant",
            "before steering",
        ),
        (
            "steering",
            ActivityKind::ProviderContextInjection,
            "Steering injected",
            "use a concise answer",
        ),
        (
            "after",
            ActivityKind::Assistant,
            "assistant",
            "after steering",
        ),
    ] {
        let mut metadata = ActivityMetadata::new(label);
        metadata.detail = Some(text.into());
        state.apply_activity_event(ActivityEvent::Started {
            id: tasks[0].child(name),
            parent_id: Some(tasks[0].clone()),
            kind,
            status: ActivityStatus::Success,
            metadata,
        });
    }
    let text = subagent_viewer_visual_lines(&state, &tasks[0], 80)
        .iter()
        .map(|line| line.copy_text.as_str())
        .collect::<Vec<_>>()
        .join("\n");
    assert!(text.find("before steering").unwrap() < text.find("Steering injected").unwrap());
    assert!(text.find("use a concise answer").unwrap() < text.find("after steering").unwrap());
    let other = subagent_viewer_visual_lines(&state, &tasks[1], 80);
    assert!(
        !other
            .iter()
            .any(|line| line.copy_text.contains("concise answer"))
    );
}

fn viewer_state(task_count: usize) -> (MissionControlState, ActivityId, Vec<ActivityId>) {
    assert!(task_count > 0);
    let mut state = MissionControlState::default();
    let batch = ActivityId::new("viewer-batch");
    state.apply_activity_event(ActivityEvent::Started {
        id: batch.clone(),
        parent_id: None,
        kind: ActivityKind::SubagentBatch,
        status: ActivityStatus::Running,
        metadata: ActivityMetadata::new("subagents"),
    });

    let tasks = (0..task_count)
        .map(|index| {
            let task_id = batch.child(format!("g{}", index + 1));
            state.apply_activity_event(ActivityEvent::Started {
                id: task_id.clone(),
                parent_id: Some(batch.clone()),
                kind: ActivityKind::SubagentTask,
                status: ActivityStatus::Running,
                metadata: ActivityMetadata::new(format!("g{} task", index + 1)),
            });
            task_id
        })
        .collect::<Vec<_>>();
    assert!(state.open_subagent_viewer(batch.clone(), tasks[0].clone()));
    (state, batch, tasks)
}

#[test]
fn subagent_prompt_drafts_keep_primary_and_tab_edit_history_independent() {
    let (mut state, batch, tasks) = viewer_state(2);
    state.set_prompt_text("primary", 7);
    state.with_selected_subagent_prompt(|state| {
        state.insert_prompt_str("first child", 3, 40);
    });
    assert_eq!(state.prompt_plain_text(), "primary");
    state.select_subagent_viewer_tab(1);
    state.with_selected_subagent_prompt(|state| {
        assert!(state.prompt_is_empty());
        state.insert_prompt_str("second child", 3, 40);
    });
    state.select_subagent_viewer_tab(0);
    assert_eq!(
        state.selected_subagent_prompt().unwrap().editor.text(),
        "first child"
    );
    state.with_selected_subagent_prompt(|state| {
        state.undo_prompt_edit();
    });
    assert!(state.selected_subagent_prompt().unwrap().editor.is_empty());
    state.close_subagent_viewer();
    assert_eq!(state.prompt_plain_text(), "primary");
    state.open_subagent_viewer(batch, tasks[1].clone());
    assert_eq!(
        state.selected_subagent_prompt().unwrap().editor.text(),
        "second child"
    );
}

#[test]
fn viewer_alt_c_never_targets_primary_and_escape_only_closes() {
    use crate::tui::input::{self, InputAction};
    use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
    let (mut state, _, _) = viewer_state(1);
    state.start_running_prompt("primary run".into());
    let (action, _) = input::classify_key_with_all_viewports(
        KeyEvent::new(KeyCode::Char('c'), KeyModifiers::ALT),
        &state,
        Default::default(),
        &[],
    )
    .into_parts();
    assert_eq!(action, InputAction::CancelSelectedSubagent);
    assert_eq!(
        input::test_support::handle_key(
            KeyEvent::new(KeyCode::Esc, KeyModifiers::NONE),
            &mut state
        ),
        InputAction::None
    );
    assert!(!state.subagent_viewer_visible());
    assert!(state.running_prompt_cancelable());
}

fn add_diagnostic(state: &mut MissionControlState, parent: &ActivityId, id: &str, preview: String) {
    let id = ActivityId::new(id);
    state.apply_activity_event(ActivityEvent::Started {
        id: id.clone(),
        parent_id: Some(parent.clone()),
        kind: ActivityKind::Diagnostic,
        status: ActivityStatus::Running,
        metadata: ActivityMetadata::new(id.as_str()),
    });
    state.apply_activity_event(ActivityEvent::Delta { id, preview });
}

fn line_text(line: &TranscriptVisualLine) -> String {
    line.line
        .spans
        .iter()
        .map(|span| span.content.as_ref())
        .collect()
}

fn synthetic_line(text: impl Into<String>) -> TranscriptVisualLine {
    let text = text.into();
    TranscriptVisualLine {
        image_row: None,
        status_indicators: Vec::new(),
        line: Line::from(Span::raw(text.clone())),
        copy_text: text,
        copy_byte_range: None,
        copyable: true,
        copy_continuation: false,
        hit_regions: Vec::new(),
        visual_copy_column_offset: 0,
        visual_copy_byte_boundaries: Vec::new(),
    }
}

#[test]
fn viewer_traversal_uses_parent_links_with_missing_and_stale_child_indexes() {
    let (mut state, _, tasks) = viewer_state(2);
    add_diagnostic(&mut state, &tasks[0], "child", "child preview".into());
    let child = ActivityId::new("child");
    add_diagnostic(&mut state, &child, "grandchild", "nested preview".into());
    let grandchild = ActivityId::new("grandchild");
    add_diagnostic(&mut state, &tasks[1], "other", "unrelated".into());
    state.children.clear();
    state.children.insert(
        tasks[0].clone(),
        vec![ActivityId::new("other"), child.clone(), child.clone()],
    );
    assert_eq!(
        subagent_viewer_activity_ids_with_omitted(&state, &tasks[0]),
        (vec![child.clone(), grandchild.clone()], 0)
    );

    // Corrupt parent links must not recurse forever or include the root.
    state.nodes.get_mut(&tasks[0]).unwrap().parent_id = Some(grandchild);
    assert_eq!(
        subagent_viewer_activity_ids_with_omitted(&state, &tasks[0])
            .0
            .len(),
        2
    );
}

#[test]
fn viewer_retains_newest_descendants_even_below_omitted_ancestors() {
    let (mut state, _, tasks) = viewer_state(1);
    let mut parent = tasks[0].clone();
    let mut descendants = Vec::new();
    for index in 0..MAX_SUBAGENT_VIEWER_ACTIVITY_NODES + 8 {
        let id = format!("nested-{index}");
        add_diagnostic(&mut state, &parent, &id, "preview".into());
        parent = ActivityId::new(id);
        descendants.push(parent.clone());
    }
    state.children.clear();
    let (ids, omitted) = subagent_viewer_activity_ids_with_omitted(&state, &tasks[0]);
    assert_eq!(omitted, 8);
    assert_eq!(ids, descendants[8..]);
}

#[test]
fn viewer_opens_requested_sibling_and_cycles_tabs_in_order() {
    let (mut state, batch, tasks) = viewer_state(3);
    assert_eq!(state.subagent_viewer_tabs(), tasks);
    assert_eq!(
        state.subagent_viewer_selected_task_id(),
        Some(tasks[0].clone())
    );

    assert!(state.open_subagent_viewer(batch.clone(), tasks[1].clone()));
    assert_eq!(
        state.subagent_viewer_selected_task_id(),
        Some(tasks[1].clone())
    );
    assert!(state.select_next_subagent_viewer_tab());
    assert_eq!(
        state.subagent_viewer_selected_task_id(),
        Some(tasks[2].clone())
    );
    assert!(state.select_previous_subagent_viewer_tab());
    assert_eq!(
        state.subagent_viewer_selected_task_id(),
        Some(tasks[1].clone())
    );
    assert!(!state.select_subagent_viewer_tab(99));

    assert!(!state.open_subagent_viewer(ActivityId::new("different-batch"), tasks[0].clone(),));
    assert_eq!(
        state.subagent_viewer_selected_task_id(),
        Some(tasks[1].clone())
    );
}

#[test]
fn viewer_scroll_state_is_preserved_per_tab_and_follow_live_tracks_new_content() {
    let (mut state, _batch, tasks) = viewer_state(2);
    add_diagnostic(
        &mut state,
        &tasks[0],
        "viewer-batch/g1/diagnostic",
        (0..30)
            .map(|index| format!("line {index}"))
            .collect::<Vec<_>>()
            .join("\n"),
    );

    let visible_rows = 3_u16;
    let wrap_width = 80;
    let initial_overflow = state
        .cached_subagent_viewer_timeline(&tasks[0], wrap_width)
        .rows
        .saturating_sub(usize::from(visible_rows));
    assert!(initial_overflow > 0);
    assert_eq!(
        state.subagent_viewer_scroll_offset(visible_rows, wrap_width),
        initial_overflow
    );

    assert!(state.scroll_subagent_viewer_up(2, visible_rows, wrap_width));
    let pinned_offset = state.subagent_viewer_scroll_offset(visible_rows, wrap_width);
    assert!(pinned_offset < initial_overflow);
    assert!(
        !state
            .modals
            .subagent_viewer
            .as_ref()
            .expect("viewer")
            .tab_states
            .get(&tasks[0])
            .expect("first tab")
            .follow_live
    );

    assert!(state.select_subagent_viewer_tab(1));
    assert!(state.select_subagent_viewer_tab(0));
    assert_eq!(
        state.subagent_viewer_scroll_offset(visible_rows, wrap_width),
        pinned_offset
    );

    assert!(state.end_subagent_viewer(visible_rows, wrap_width));
    add_diagnostic(
        &mut state,
        &tasks[0],
        "viewer-batch/g1/latest",
        (0..20)
            .map(|index| format!("latest {index}"))
            .collect::<Vec<_>>()
            .join("\n"),
    );
    let final_overflow = state
        .cached_subagent_viewer_timeline(&tasks[0], wrap_width)
        .rows
        .saturating_sub(usize::from(visible_rows));
    assert_eq!(
        state.subagent_viewer_scroll_offset(visible_rows, wrap_width),
        final_overflow
    );
}

#[test]
fn viewer_timeline_cache_refreshes_for_activity_width_and_theme_changes() {
    let (mut state, _batch, tasks) = viewer_state(1);
    add_diagnostic(
        &mut state,
        &tasks[0],
        "viewer-batch/g1/diagnostic",
        "cached first line".to_string(),
    );
    let first_text = {
        let timeline = state.cached_subagent_viewer_timeline(&tasks[0], 80);
        timeline.lines.iter().map(line_text).collect::<Vec<_>>()
    };
    let first_key = state
        .subagent_viewer_timeline_cache
        .borrow()
        .key
        .clone()
        .expect("cache key");
    let second_text = {
        let timeline = state.cached_subagent_viewer_timeline(&tasks[0], 80);
        timeline.lines.iter().map(line_text).collect::<Vec<_>>()
    };
    assert_eq!(first_text, second_text);
    assert_eq!(
        state.subagent_viewer_timeline_cache.borrow().key,
        Some(first_key.clone())
    );

    state.apply_activity_event(ActivityEvent::Delta {
        id: ActivityId::new("viewer-batch/g1/diagnostic"),
        preview: "cached updated line".to_string(),
    });
    let updated_text = {
        let timeline = state.cached_subagent_viewer_timeline(&tasks[0], 80);
        timeline.lines.iter().map(line_text).collect::<Vec<_>>()
    };
    assert!(
        updated_text
            .iter()
            .any(|line| line.contains("cached updated line"))
    );
    let updated_key = state
        .subagent_viewer_timeline_cache
        .borrow()
        .key
        .clone()
        .expect("updated cache key");
    assert_ne!(updated_key.activity_revision, first_key.activity_revision);

    let _ = state.cached_subagent_viewer_timeline(&tasks[0], 20);
    assert_eq!(
        state
            .subagent_viewer_timeline_cache
            .borrow()
            .key
            .as_ref()
            .map(|key| key.width),
        Some(20)
    );

    let themed = crate::tui::theme::MissionControlTheme::from_runtime_appearance(
        &crate::appearance::RuntimeAppearance::default(),
        1,
    );
    assert!(state.set_theme(themed, false));
    let _ = state.cached_subagent_viewer_timeline(&tasks[0], 20);
    assert_eq!(
        state
            .subagent_viewer_timeline_cache
            .borrow()
            .key
            .as_ref()
            .map(|key| key.theme_revision),
        Some(1)
    );
}

#[test]
fn viewer_reuses_selected_projection_during_unrelated_activity() {
    let (mut state, _, tasks) = viewer_state(2);
    add_diagnostic(
        &mut state,
        &tasks[0],
        "selected-child",
        "selected preview".into(),
    );
    let lines_ptr = state
        .cached_subagent_viewer_timeline(&tasks[0], 40)
        .lines
        .as_ptr();
    assert_eq!(state.subagent_viewer_tabs(), tasks);
    let tabs_ptr = state.subagent_viewer_timeline_cache.borrow().tabs.as_ptr();
    state.apply_activity_event(ActivityEvent::Delta {
        id: tasks[1].clone(),
        preview: "other task update".into(),
    });
    assert_eq!(state.subagent_viewer_tabs(), tasks);
    assert_eq!(
        state.subagent_viewer_timeline_cache.borrow().tabs.as_ptr(),
        tabs_ptr
    );
    let timeline = state.cached_subagent_viewer_timeline(&tasks[0], 40);
    assert_eq!(timeline.lines.as_ptr(), lines_ptr);
    assert!(
        timeline
            .lines
            .iter()
            .any(|line| line_text(line).contains("selected preview"))
    );
}

#[test]
fn viewer_reparenting_and_removal_drop_old_descendants() {
    let (mut state, _, tasks) = viewer_state(2);
    add_diagnostic(
        &mut state,
        &tasks[0],
        "moving-child",
        "moving preview".into(),
    );
    assert!(
        state
            .cached_subagent_viewer_timeline(&tasks[0], 80)
            .lines
            .iter()
            .any(|line| line_text(line).contains("moving preview"))
    );
    add_diagnostic(
        &mut state,
        &tasks[1],
        "moving-child",
        "moved preview".into(),
    );
    assert!(
        !state
            .cached_subagent_viewer_timeline(&tasks[0], 80)
            .lines
            .iter()
            .any(|line| line_text(line).contains("moving preview"))
    );
    assert!(
        state
            .cached_subagent_viewer_timeline(&tasks[1], 80)
            .lines
            .iter()
            .any(|line| line_text(line).contains("moved preview"))
    );
    state.nodes.remove(&ActivityId::new("moving-child"));
    assert!(
        !state
            .cached_subagent_viewer_timeline(&tasks[1], 80)
            .lines
            .iter()
            .any(|line| line_text(line).contains("moved preview"))
    );
}

#[test]
fn viewer_reuses_unchanged_cards_when_another_descendant_updates() {
    let (mut state, _, tasks) = viewer_state(1);
    add_diagnostic(
        &mut state,
        &tasks[0],
        "stable-child",
        "stable preview".into(),
    );
    add_diagnostic(&mut state, &tasks[0], "live-child", "first preview".into());
    drop(state.cached_subagent_viewer_timeline(&tasks[0], 80));
    let stable = ActivityId::new("stable-child");
    let card_ptr = state.subagent_viewer_timeline_cache.borrow().cards[&stable]
        .lines
        .as_ptr();
    state.apply_activity_event(ActivityEvent::Delta {
        id: ActivityId::new("live-child"),
        preview: "new live preview".into(),
    });
    assert!(
        state
            .cached_subagent_viewer_timeline(&tasks[0], 80)
            .lines
            .iter()
            .any(|line| line_text(line).contains("new live preview"))
    );
    assert_eq!(
        state.subagent_viewer_timeline_cache.borrow().cards[&stable]
            .lines
            .as_ptr(),
        card_ptr
    );
}

#[test]
fn viewer_cached_tabs_follow_reparenting_and_missing_indexes() {
    let (mut state, batch, tasks) = viewer_state(2);
    state.children.clear();
    state.invalidate_subagent_viewer_tabs();
    assert_eq!(state.subagent_viewer_tabs(), tasks);
    state.apply_activity_event(ActivityEvent::Started {
        id: tasks[1].clone(),
        parent_id: None,
        kind: ActivityKind::SubagentTask,
        status: ActivityStatus::Running,
        metadata: ActivityMetadata::new("moved task"),
    });
    assert_eq!(
        state.subagent_viewer_tabs_for_batch(&batch),
        vec![tasks[0].clone()]
    );
}

#[test]
fn viewer_large_cached_card_preserves_visuals_and_exact_omissions() {
    let (mut state, _batch, tasks) = viewer_state(1);
    add_diagnostic(&mut state, &tasks[0], "large-card", "initial".into());
    state
        .nodes
        .get_mut(&ActivityId::new("large-card"))
        .unwrap()
        .preview = (0..10_000)
        .map(|index| format!("body line {index}"))
        .collect::<Vec<_>>()
        .join("\n");
    let node = &state.nodes[&ActivityId::new("large-card")];
    let full = crate::tui::transcript_cards::activity_card_visual_lines(&state, node, 80, true);
    let block = cached_activity_card_lines(&state, node, 80, true);
    assert_eq!(block.original_line_count, full.len());
    assert_eq!(block.lines.len(), MAX_SUBAGENT_VIEWER_TIMELINE_LINES);
    assert!(viewer_card_storage_bytes(&block.lines) <= MAX_SUBAGENT_VIEWER_CARD_BYTES);
    for capacity in [0, 1, 2, 3, 4, 128, 254, 255, 256] {
        let expected = retain_oversized_activity_block(full.clone(), capacity);
        assert_eq!(retain_cached_activity_block(&block, capacity), expected);
    }
    let cached = cached_activity_card_lines(&state, node, 80, true);
    assert!(Rc::ptr_eq(&block.lines, &cached.lines));
    let root = vec![synthetic_line("selected header")];
    let retained = retain_viewer_blocks(&state, 80, vec![root.into(), block], 0);
    assert_eq!(retained.len(), MAX_SUBAGENT_VIEWER_TIMELINE_LINES);
    assert_eq!(
        line_text(&retained[1]).trim(),
        viewer_omission_text(0, full.len() - 254)
    );
    assert!(
        retained
            .iter()
            .any(|line| line_text(line).contains("body line 9999"))
    );
}

#[test]
fn viewer_does_not_cache_cards_over_byte_budget() {
    let (mut state, _batch, tasks) = viewer_state(1);
    add_diagnostic(&mut state, &tasks[0], "wide-card", "wide body".into());
    state
        .nodes
        .get_mut(&ActivityId::new("wide-card"))
        .unwrap()
        .preview = (0..200)
        .map(|_| "x".repeat(4000))
        .collect::<Vec<_>>()
        .join("\n");
    let node = &state.nodes[&ActivityId::new("wide-card")];
    let block = cached_activity_card_lines(&state, node, u16::MAX, true);
    assert!(viewer_card_storage_bytes(&block.lines) > MAX_SUBAGENT_VIEWER_CARD_BYTES);
    assert!(
        !state
            .subagent_viewer_timeline_cache
            .borrow()
            .cards
            .contains_key(&node.id)
    );
    let expected =
        crate::tui::transcript_cards::activity_card_visual_lines(&state, node, u16::MAX, true);
    assert_eq!(*block.lines, expected);
}

#[test]
fn viewer_retention_keeps_complete_newest_blocks_and_reports_exact_omissions() {
    let state = MissionControlState::default();
    let mut older = vec![synthetic_line("older header")];
    older.extend((0..199).map(|index| synthetic_line(format!("older body {index}"))));
    let mut newest = vec![synthetic_line("newest header")];
    newest.extend((0..99).map(|index| synthetic_line(format!("newest body {index}"))));
    let blocks = vec![
        vec![synthetic_line("selected header")].into(),
        older.into(),
        newest.into(),
    ];

    let retained = retain_viewer_blocks(&state, 80, blocks, 0);
    assert!(retained.len() <= MAX_SUBAGENT_VIEWER_TIMELINE_LINES);
    assert_eq!(retained.len(), 102);
    assert_eq!(line_text(&retained[0]), "selected header");
    assert_eq!(
        line_text(&retained[1]).trim(),
        "… 1 earlier activity and 200 lines omitted …"
    );
    let retained_text = retained
        .iter()
        .map(line_text)
        .collect::<Vec<_>>()
        .join("\n");
    assert!(retained_text.contains("newest header"));
    assert!(retained_text.contains("newest body 98"));
    assert!(!retained_text.contains("older header"));
    assert!(!retained_text.contains("older body 0"));
}

#[test]
fn viewer_retention_bounds_oversized_newest_and_omits_older_blocks_atomically() {
    let state = MissionControlState::default();
    let mut older = vec![synthetic_line("older header")];
    older.extend((0..9).map(|index| synthetic_line(format!("older body {index}"))));
    let mut newest = vec![synthetic_line("newest header")];
    newest.extend((0..299).map(|index| synthetic_line(format!("newest body {index}"))));

    let retained = retain_viewer_blocks(
        &state,
        80,
        vec![
            vec![synthetic_line("selected header")].into(),
            older.into(),
            newest.into(),
        ],
        0,
    );
    assert_eq!(retained.len(), MAX_SUBAGENT_VIEWER_TIMELINE_LINES);
    assert_eq!(line_text(&retained[0]), "selected header");
    assert_eq!(
        line_text(&retained[1]).trim(),
        "… 1 earlier activity and 56 lines omitted …"
    );
    let retained_text = retained
        .iter()
        .map(line_text)
        .collect::<Vec<_>>()
        .join("\n");
    assert!(retained_text.contains("newest header"));
    assert!(retained_text.contains("newest body 298"));
    assert!(!retained_text.contains("older header"));
    assert!(!retained_text.contains("older body"));
}

#[test]
fn oversized_activity_card_bounding_preserves_header_newest_body_and_boundaries() {
    let block = vec![
        synthetic_line(""),
        synthetic_line("descendant header"),
        synthetic_line(""),
        synthetic_line("old body"),
        synthetic_line("newest body"),
        synthetic_line(""),
    ];
    let (bounded, omitted) = retain_oversized_activity_block(block.clone(), 4);
    assert_eq!(omitted, 2);
    assert_eq!(
        bounded.iter().map(line_text).collect::<Vec<_>>(),
        vec!["", "descendant header", "newest body", ""]
    );
    assert!(!bounded.iter().any(|line| line_text(line) == "old body"));

    let (tiny, _) = retain_oversized_activity_block(block, 1);
    assert_eq!(tiny.len(), 1);
    assert_eq!(line_text(&tiny[0]), "descendant header");
    assert!(!tiny.iter().any(|line| line_text(line) == "newest body"));
}

#[test]
fn viewer_timeline_bounds_real_activity_and_keeps_latest_node() {
    let (mut state, _batch, tasks) = viewer_state(1);
    for index in 0..5 {
        add_diagnostic(
            &mut state,
            &tasks[0],
            &format!("viewer-batch/g1/activity-{index}"),
            (0..200)
                .map(|line| format!("activity {index} line {line}"))
                .collect::<Vec<_>>()
                .join("\n"),
        );
    }

    let lines = subagent_viewer_visual_lines(&state, &tasks[0], 80);
    assert!(lines.len() <= MAX_SUBAGENT_VIEWER_TIMELINE_LINES);
    let text = lines.iter().map(line_text).collect::<Vec<_>>().join("\n");
    assert!(text.contains("activity 4 line 199"), "{text}");
    assert!(text.contains("earlier activities"), "{text}");
}
#[test]
fn viewer_visual_lines_sanitize_task_metadata_and_activity_output() {
    let (mut state, _batch, tasks) = viewer_state(1);
    let secret = "viewer-sanitizer-secret";
    let task = tasks[0].clone();
    state.nodes.get_mut(&task).expect("task").metadata = ActivityMetadata {
        label: format!("authorization: Bearer {secret}\u{1b}[31m"),
        detail: None,
        fields: vec![(
            "agent".to_string(),
            format!("authorization: Bearer {secret}\u{1b}[32m"),
        )],
    };
    add_diagnostic(
        &mut state,
        &task,
        "viewer-batch/g1/output",
        format!("visible viewer output\nauthorization: Bearer {secret}\u{1b}[2J"),
    );

    let text = subagent_viewer_visual_lines(&state, &task, 80)
        .iter()
        .map(line_text)
        .collect::<Vec<_>>()
        .join("\n");
    assert!(text.contains("visible viewer output"), "{text}");
    assert!(text.contains("<redacted>"), "{text}");
    assert!(!text.contains(secret), "{text}");
    assert!(!text.contains('\u{1b}'), "{text}");
}
