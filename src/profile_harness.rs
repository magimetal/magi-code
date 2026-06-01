use crate::{
    config::{McPaths, read_settings},
    instructions::discover_agents,
    model_catalog::{ModelCatalogEntry, cached_model_context_window, write_catalog_cache},
    output::{
        ActivityEvent, ActivityId, ActivityKind, ActivityMetadata, ActivityStatus, OutputEvent,
    },
    providers::{ProviderEvent, StreamParser},
    sessions::SessionManager,
    skills::{SkillRoots, discover_skills},
    tools::process::terminate_child_tree_and_wait,
    tui::{effects::TuiEffects, render::draw, state::MissionControlState},
};
use ratatui::{Terminal, backend::TestBackend, layout::Rect};
use std::{
    fs,
    hint::black_box,
    path::{Path, PathBuf},
    process::{Command, Stdio},
    time::{Duration, Instant},
};
use tempfile::TempDir;

const RESPONSES_SSE: &str = include_str!("../scripts/fixtures/cpu_profiling/responses.sse");
const CHAT_COMPLETIONS_SSE: &str =
    include_str!("../scripts/fixtures/cpu_profiling/chat_completions.sse");
const RENDERING_TRANSCRIPT: &str =
    include_str!("../scripts/fixtures/cpu_profiling/rendering_transcript.md");
const DEFAULT_ITERATIONS: u64 = 25;

#[derive(Debug)]
struct ProfileResult {
    scenario: &'static str,
    iterations: u64,
    elapsed: Duration,
    primary_metric: &'static str,
    metric_value: u64,
    artifact: &'static str,
    counters: Vec<(&'static str, u64)>,
}

impl ProfileResult {
    fn print(&self) {
        let counters = self
            .counters
            .iter()
            .map(|(key, value)| format!("{key}:{value}"))
            .collect::<Vec<_>>()
            .join(",");
        println!(
            "profile_cpu scenario={} iterations={} elapsed_ms={} primary_metric={} metric_value={} artifact={} counters={}",
            self.scenario,
            self.iterations,
            self.elapsed.as_millis(),
            self.primary_metric,
            self.metric_value,
            self.artifact,
            counters
        );
    }
}

fn profile_iterations() -> u64 {
    std::env::var("PROFILE_CPU_ITERATIONS")
        .ok()
        .and_then(|value| value.parse::<u64>().ok())
        .filter(|value| *value > 0)
        .unwrap_or(DEFAULT_ITERATIONS)
}

fn profile_min_duration() -> Duration {
    std::env::var("PROFILE_CPU_MIN_SECONDS")
        .ok()
        .and_then(|value| value.parse::<u64>().ok())
        .map(Duration::from_secs)
        .unwrap_or_default()
}

fn run_profile(
    scenario: &'static str,
    primary_metric: &'static str,
    artifact: &'static str,
    mut run_once: impl FnMut() -> u64,
) -> ProfileResult {
    let min_iterations = profile_iterations();
    let min_duration = profile_min_duration();
    let started = Instant::now();
    let mut iterations = 0;
    let mut metric_value = 0u64;
    while iterations < min_iterations || started.elapsed() < min_duration {
        metric_value = metric_value.saturating_add(run_once());
        iterations += 1;
    }
    let elapsed = started.elapsed();
    ProfileResult {
        scenario,
        iterations,
        elapsed,
        primary_metric,
        metric_value,
        artifact,
        counters: vec![("per_iteration", metric_value / iterations.max(1))],
    }
}

fn seed_startup_fixture() -> anyhow::Result<(TempDir, McPaths, PathBuf)> {
    let temp = TempDir::new()?;
    let mc_root = temp.path().join("mc-home");
    let repo_root = temp.path().join("repo");
    let paths = McPaths::from_root(mc_root.clone());
    paths.ensure_runtime_dirs()?;
    fs::create_dir_all(&paths.skills)?;
    fs::create_dir_all(&paths.prompts)?;
    fs::create_dir_all(repo_root.join(".agents/skills/repo-review"))?;
    fs::create_dir_all(paths.skills.join("local-plan"))?;
    fs::create_dir_all(&paths.sessions)?;
    fs::write(
        &paths.settings_file,
        r#"{"provider":"openai-codex","model":"codex-local","file_autocomplete_respects_gitignore":true}"#,
    )?;
    fs::write(&paths.user_agents, "User synthetic instruction.\n")?;
    fs::write(repo_root.join("AGENTS.md"), "Repo synthetic instruction.\n")?;
    fs::write(
        paths.skills.join("local-plan/SKILL.md"),
        "---\ndescription: Synthetic planning skill\n---\n# Local plan\n",
    )?;
    fs::write(
        repo_root.join(".agents/skills/repo-review/SKILL.md"),
        "---\ndescription: Synthetic review skill\n---\n# Repo review\n",
    )?;
    for index in 0..50 {
        let id = format!("00000000-0000-4000-8000-{index:012}");
        fs::write(
            paths.sessions.join(format!("{id}.jsonl")),
            format!(r#"{{"event_type":"user","text":"synthetic prompt {index}"}}\n"#),
        )?;
    }
    write_catalog_cache(
        &paths,
        "openai-codex",
        &[ModelCatalogEntry {
            context_window: Some(128_000),
            ..ModelCatalogEntry::new_codex("codex-local")
        }],
    )?;
    Ok((temp, paths, repo_root))
}

fn startup_discovery_once(paths: &McPaths, repo_root: &Path) -> anyhow::Result<u64> {
    let settings = read_settings(paths)?;
    let instructions = discover_agents(&paths.user_agents, repo_root)?;
    let skills = discover_skills(&SkillRoots {
        mc_skills: paths.skills.clone(),
        repo_skills: repo_root.join(".agents/skills"),
        legacy_agents_skills: repo_root.join("missing-legacy"),
        additional_paths: Vec::new(),
    });
    let sessions = SessionManager::new(paths.sessions.clone()).list()?;
    let context = cached_model_context_window(paths, "openai-codex", "codex-local").unwrap_or(0);
    Ok(
        settings.provider.as_deref().unwrap_or_default().len() as u64
            + instructions.len() as u64
            + skills.skills.len() as u64
            + sessions.len() as u64
            + context as u64,
    )
}

fn parse_sse_once() -> anyhow::Result<u64> {
    let mut events = Vec::new();
    for fixture in [RESPONSES_SSE, CHAT_COMPLETIONS_SSE] {
        let mut parser = StreamParser::default();
        for chunk in fixture.as_bytes().chunks(37) {
            let chunk = std::str::from_utf8(chunk)?;
            events.extend(parser.push_chunk(chunk)?);
        }
        events.extend(parser.finish()?);
    }
    let text_events = events
        .iter()
        .filter(|event| matches!(event, ProviderEvent::TextDelta(_)))
        .count();
    let tool_events = events
        .iter()
        .filter(|event| matches!(event, ProviderEvent::ToolCall(_)))
        .count();
    Ok((text_events + tool_events + events.len()) as u64)
}

fn heavy_transcript_once() -> u64 {
    let mut state = MissionControlState::default();
    for index in 0..40 {
        state.apply_output_event(&OutputEvent::UserPrompt {
            text: format!("inspect synthetic turn {index}"),
        });
        state.apply_output_event(&OutputEvent::AssistantComplete {
            text: RENDERING_TRANSCRIPT.to_string(),
        });
    }
    let lines = state.cached_transcript_lines(80);
    let visual_rows = state.transcript_visual_rows(96);
    black_box(lines.len() as u64 + visual_rows as u64)
}

fn streaming_simulation_once() -> u64 {
    let mut state = MissionControlState::default();
    state.apply_output_event(&OutputEvent::UserPrompt {
        text: "stream synthetic assistant response".to_string(),
    });
    for index in 0..250 {
        state.apply_output_event(&OutputEvent::AssistantDelta {
            text: format!("delta-{index} "),
        });
        let id = ActivityId::new(format!("tool-{index}"));
        state.apply_activity_event(ActivityEvent::Started {
            id: id.clone(),
            parent_id: None,
            kind: ActivityKind::Tool,
            status: ActivityStatus::Running,
            metadata: ActivityMetadata::new(format!("synthetic tool {index}")),
        });
        state.apply_activity_event(ActivityEvent::Delta {
            id,
            preview: format!("preview line {index}"),
        });
    }
    state.apply_output_event(&OutputEvent::AssistantComplete {
        text: "final synthetic assistant response".repeat(20),
    });
    let transcript = state.cached_transcript_lines(80).len();
    let nodes = state.visible_nodes().len();
    let detail_rows = state.detail_visual_rows(80);
    black_box((transcript + nodes + detail_rows) as u64)
}

fn tui_effects_once() -> u64 {
    let mut state = MissionControlState::default();
    let area = Rect::new(0, 0, 100, 30);
    for index in 0..24 {
        let id = ActivityId::new(format!("effect-{index}"));
        state.apply_activity_event(ActivityEvent::Started {
            id: id.clone(),
            parent_id: None,
            kind: ActivityKind::Tool,
            status: ActivityStatus::Running,
            metadata: ActivityMetadata::new(format!("effect activity {index}")),
        });
        state.apply_activity_event(ActivityEvent::Finished {
            id,
            status: ActivityStatus::Success,
            metadata: None,
        });
    }
    state.apply_output_event(&OutputEvent::AssistantComplete {
        text: "effect reveal body".repeat(40),
    });
    let mut effects = TuiEffects::new(crate::config::TuiEffectMode::Standard);
    let backend = TestBackend::new(area.width, area.height);
    let mut terminal = Terminal::new(backend).expect("test backend");
    effects.sync_running_prompt(true, area, &state);
    effects.trigger_focus_border(area, &state);
    effects.trigger_prompt_submit(area, &state);
    for index in 0..24 {
        let id = ActivityId::new(format!("effect-{index}"));
        effects.trigger_activity_completion(
            area,
            &state,
            &crate::tui::state::ActivityCompletionTrigger {
                id: id.clone(),
                status: ActivityStatus::Success,
            },
        );
        effects.trigger_activity_movement(
            area,
            &state,
            &crate::tui::state::ActivityMovementTrigger { id },
        );
    }
    effects.trigger_assistant_reveal(area, &state);
    let elapsed = effects.begin_frame();
    terminal
        .draw(|frame| {
            draw(frame, &state);
            effects.process_after_draw(elapsed, frame, &state);
        })
        .expect("draw");
    black_box(state.visible_nodes().len() as u64 + u64::from(effects.needs_redraw()))
}

#[cfg(unix)]
fn timeout_cleanup_once() -> anyhow::Result<u64> {
    use std::os::unix::process::CommandExt;
    let mut child = Command::new("/bin/bash")
        .arg("-lc")
        .arg("(sleep 5) & wait")
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .process_group(0)
        .spawn()?;
    std::thread::sleep(Duration::from_millis(5));
    let cleanup = terminate_child_tree_and_wait(&mut child)?;
    Ok(u64::from(cleanup.cleanup_warning.is_some()) + u64::from(cleanup.status.is_some()))
}

#[cfg(not(unix))]
fn timeout_cleanup_once() -> anyhow::Result<u64> {
    let mut child = Command::new("cmd")
        .args(["/C", "ping", "127.0.0.1", "-n", "5"])
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()?;
    std::thread::sleep(Duration::from_millis(5));
    let cleanup = terminate_child_tree_and_wait(&mut child)?;
    Ok(u64::from(cleanup.cleanup_warning.is_some()) + u64::from(cleanup.status.is_some()))
}

#[test]
#[ignore = "CPU profiling harness; run explicitly with --ignored --nocapture"]
fn profile_cpu_startup_discovery() {
    let (_temp, paths, repo_root) = seed_startup_fixture().expect("seed startup fixture");
    let result = run_profile(
        "startup_discovery",
        "discovered_items",
        "target/profiling/issue-48/startup-discovery",
        || startup_discovery_once(&paths, &repo_root).expect("startup discovery"),
    );
    assert!(result.metric_value > 0);
    result.print();
}

#[test]
#[ignore = "CPU profiling harness; run explicitly with --ignored --nocapture"]
fn profile_cpu_sse_parser() {
    let result = run_profile(
        "provider_sse_parser",
        "events_parsed",
        "target/profiling/issue-48/sse-parser",
        || parse_sse_once().expect("parse sse"),
    );
    assert!(result.metric_value > 0);
    result.print();
}

#[test]
#[ignore = "CPU profiling harness; run explicitly with --ignored --nocapture"]
fn profile_cpu_rendering_heavy_transcript() {
    let result = run_profile(
        "rendering_heavy_transcript",
        "rendered_units",
        "target/profiling/issue-48/rendering-heavy-transcript",
        heavy_transcript_once,
    );
    assert!(result.metric_value > 0);
    result.print();
}

#[test]
#[ignore = "CPU profiling harness; run explicitly with --ignored --nocapture"]
fn profile_cpu_tui_streaming_simulation() {
    let result = run_profile(
        "tui_streaming_simulation",
        "state_units",
        "target/profiling/issue-48/tui-streaming-simulation",
        streaming_simulation_once,
    );
    assert!(result.metric_value > 0);
    result.print();
}

#[test]
#[ignore = "CPU profiling harness; run explicitly with --ignored --nocapture"]
fn profile_cpu_tui_effects() {
    let result = run_profile(
        "tui_effects",
        "effect_units",
        "target/profiling/issue-48/tui-effects",
        tui_effects_once,
    );
    assert!(result.metric_value > 0);
    result.print();
}

#[test]
#[ignore = "CPU profiling harness; run explicitly with --ignored --nocapture"]
fn profile_cpu_tool_timeout_cleanup() {
    let result = run_profile(
        "tool_timeout_cleanup",
        "cleanup_units",
        "target/profiling/issue-48/tool-timeout-cleanup",
        || timeout_cleanup_once().expect("timeout cleanup"),
    );
    result.print();
}
