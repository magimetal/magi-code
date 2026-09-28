# Ignored tests

Ignored tests are release-mode diagnostics, live provider checks, a private-data profile, and a known failing regression. Normal pull-request CI does not run them. The separate [Ignored diagnostics workflow](../../.github/workflows/ignored-diagnostics.yml) runs local diagnostics weekly and on manual dispatch. Keep live/private checks behind explicit operator selection. Keep the cursor regression ignored until its failure is fixed, then move it into the normal suite.

## Run one test

Run from repository root. Copy a **full name** from the tables; verify output says one test ran, not zero:

```sh
cargo test --locked --release --lib FULL_TEST_NAME -- --exact --ignored --nocapture --test-threads=1
```

List executable ignored tests without running them:

```sh
cargo test --locked --lib -- --ignored --list
```

The inventory below contains 43 tests: 37 local diagnostics, four live checks, one private profile, and one known failing regression. Each row is retained for the stated purpose; a passing measurement does not establish production coverage or physical-terminal performance. Several diagnostics also contain correctness assertions, so do not discard them merely because they are ignored.

## Local diagnostic batch

Review inherited benchmark variables before running. `FFFIND_BENCH_*` and `FFF_CONTENT_BENCH_*` can select another repository, print paths/patterns/results, or increase work. `PROFILE_*` and `ISSUE_379_BENCH_REPETITIONS` change profiling behavior. Use a clean shell for default settings; never point search benchmarks at private data when logs will be shared.

```sh
PROFILE_TUI_RENDER_BACKEND=test cargo test --locked --release --lib -- \
  --ignored --nocapture --test-threads=1 \
  --skip live_ \
  --skip profile_private_session_render \
  --skip render_prompt_with_more_than_u16_max_visual_rows_keeps_cursor_and_hit_testing_visible
```

This selects the 37 local diagnostics in this inventory. Recheck the list after adding ignored tests; name filters are not a security boundary. The command can take several minutes and uses temporary filesystem fixtures, repository reads and child processes. It does not run live-provider or private-session tests. Do not substitute `--include-ignored`.

For isolated CPU/RSS measurements use [CPU profiling](cpu-hotspot-profiling.md) or [memory profiling](memory-usage-profiling.md). Those scripts cover subsets, not all ignored tests. See also [repeated setup](repeated-setup-benchmarks.md) and [session replay reuse](session-replay-reuse.md). The render aggregate duplicates its individual scenarios intentionally for comparison; use `--exact` to avoid running both when measuring one.

## Diagnostic CI

The `Ignored diagnostics` workflow uses macOS, release mode, `TestBackend`, and one test thread. It runs each local diagnostic by exact name, verifying that name exists in the executable ignored-test list before execution. Update its explicit list when changing the local inventory. Live/private tests and the known cursor failure are excluded, not marked passed.

Weekly and manual runs keep expensive workloads outside pull-request checks. Workflow logs retain measurements and assertion failures; existing assertions still fail the job, including the replay benchmark's 25% speedup requirement. No new latency threshold or cross-machine performance comparison is imposed. The workflow also runs the six offline PTY-observer/fixture checks; it does not run the full application PTY measurement. No provider credentials are supplied; this is not a network sandbox.

Run manually from GitHub Actions or:

```sh
gh workflow run ignored-diagnostics.yml
```

## Local diagnostics

| Full test name | Purpose / reason to retain |
| --- | --- |
| `context::tests::cache::optimization_harness_measures_large_replay_and_cache_material` | Replay 1,500 tool pairs and build cache material; checks item count and final call. |
| `context::tests::replay_cache::replay_snapshot_benchmark_growing_sessions` | Compare growing-session replay scans/cache hits; requires at least 25% median speedup. Timing-sensitive; run on an otherwise idle machine. |
| `providers::openai::tests::optimization_harness_measures_large_chat_body_construction` | Build a 2,000-tool-pair request; checks message count without sending it. |
| `rendering::highlight::tests::profile_source_highlighting` | Measure cold/warm Rust and Markdown highlighting; checks lossless plain-text projection. |
| `sessions::write::tests::session_snapshot_size_measurement` | Measure snapshots of 64 KiB, 32 MiB and 128 MiB temporary files. |
| `test_support::profile_harness::content_search_benchmark_compares_ffgrep_native_and_candidate_engine` | Compare search engines; also checks synthetic match, limit, context and case-sensitivity scenarios before timing. |
| `test_support::profile_harness::find_benchmark_measures_cold_warm_filtered_and_baseline` | Measure cold/warm path searches, filters, file/directory kinds and baseline traversal. |
| `test_support::profile_harness::mixed::profile_mixed_massive_activity_render` | Measure 30,000 synthetic activity nodes; in-memory construction, not disk-history loading. |
| `test_support::profile_harness::profile_cpu_discover_skills` | Measure synthetic skill discovery and first body read; checks discovery counts, diagnostics and successful read. |
| `test_support::profile_harness::profile_cpu_rendering_heavy_transcript` | Profile rendering from local transcript fixtures. |
| `test_support::profile_harness::profile_cpu_sse_parser` | Profile local Responses and Chat Completions SSE parsing. |
| `test_support::profile_harness::profile_cpu_startup_discovery` | Profile local settings, instructions, skills, sessions and cached catalog discovery. |
| `test_support::profile_harness::profile_cpu_tool_timeout_cleanup` | Profile child-process cleanup; launches a short-lived process, not a provider request. |
| `test_support::profile_harness::profile_cpu_tui_streaming_simulation` | Profile synthetic assistant/activity updates and caches. |
| `test_support::profile_harness::profile_tui_render_pipeline` | Run aggregate render scenarios; retain alongside individual runners for whole-pipeline comparison. |
| `test_support::profile_harness::profile_tui_render_pipeline_heavy_transcript` | Isolate heavy transcript rendering. |
| `test_support::profile_harness::profile_tui_render_pipeline_idle` | Isolate idle rendering. |
| `test_support::profile_harness::profile_tui_render_pipeline_modal` | Isolate modal rendering. |
| `test_support::profile_harness::profile_tui_render_pipeline_resize` | Isolate rendering across resized viewports. |
| `test_support::profile_harness::profile_tui_render_pipeline_scroll` | Isolate transcript scrolling in the render pipeline. |
| `test_support::profile_harness::profile_tui_render_pipeline_streaming` | Isolate rendering during synthetic streaming. |
| `test_support::profile_harness::scroll::profile_scroll_popup_idle` | Measure scrolling an idle subagent timeline. |
| `test_support::profile_harness::scroll::profile_scroll_popup_selected_streaming` | Measure timeline scrolling while selected child streams. |
| `test_support::profile_harness::scroll::profile_scroll_popup_unrelated_streaming` | Measure timeline scrolling while another child streams. |
| `test_support::profile_harness::scroll::profile_scroll_transcript_deep_history` | Measure scrolling through long transcript history. |
| `test_support::profile_harness::scroll::profile_scroll_transcript_long_reply` | Measure scrolling one long assistant reply. |
| `test_support::profile_harness::scroll::profile_scroll_transcript_selection` | Measure deep-history scrolling with active text selection. |
| `test_support::repeated_setup_bench::profile_issue_379_repeated_setup_paths` | Compare startup, profile/config discovery, provider selection and request-schema reuse; provider stub never sends requests. |
| `tools::fs_cache::tests::filesystem_cache_large_directory_measurement` | Measure cached listing of 10,000 temporary files. |
| `tui::controller::app::tests::profile_typing_under_streaming_load` | Check draft edits reach rendered prompt while output remains queued; measure idle, streaming and 120-turn history cases. Scripts controller components, not complete event loop or physical display. |
| `tui::controller::pacing::tests::scroll_coalescing_burst_measurement` | Measure bursts of 8, 128 and 1,023 wheel events; checks bounded coalescing and event accounting. |
| `tui::render::activity::tests::optimization_harness_measures_large_activity_detail_render` | Render 5,000 output lines; checks retained body length. |
| `tui::render::text_modal_viewport_tests::text_modal_large_document_workload` | Compare visible-only and full-document rendering at multiple scroll offsets. |
| `tui::render::transcript::tests::transcript_test_backend_measurement` | Measure 100 warmed frames over a 500-entry transcript. |
| `tui::transcript_cards::tests::cache::transcript_projection_and_thinking_measurement` | Measure cached frames, focus/width changes, selection and thinking deltas. |
| `tui::transcript_cards::visual_lines::streaming_tests::profile_large_response_first_display_and_resize` | Measure fresh/cached/retained-width projection for large ASCII and Unicode responses; check visible body and text preservation after resizing. |
| `tui::transcript_cards::visual_lines::streaming_tests::streaming_viewport_large_response_workload` | Compare visible-only projection, forced rebuild and full-format reference across small/large ASCII and Unicode responses. |

## Live provider checks

| Full test name | Purpose / reason to retain |
| --- | --- |
| `providers::claude_subscription::tests::live_opus_5_5_replays_host_tool_result` | Billable Claude request; checks replay of a synthetic host tool result. |
| `providers::claude_subscription::tests::live_opus_5_5_single_generation` | Billable Claude request through provider selection; checks expected generated marker. |
| `providers::claude_subscription::tests::live_opus_5_5_tool_call_stays_host_owned` | Billable Claude request; checks receipt of a host-owned read call. |
| `typesafe::tests::live_jev_score_returns_valid_distribution` | Requires TypeSafe credentials; checks score/confidence ranges and normalized probabilities. A cached answer can satisfy it. |

## Private-data profile

| Full test name | Purpose / reason to retain |
| --- | --- |
| `test_support::profile_harness::mixed::profile_private_session_render` | Explicit local session input; measures loading/rendering with TestBackend. Returns successfully without doing the workload when path is unset. |

## Known failing regression

| Full test name | Purpose / reason to retain |
| --- | --- |
| `tui::render::tests::prompt::render_prompt_with_more_than_u16_max_visual_rows_keeps_cursor_and_hit_testing_visible` | Checks cursor visibility and click mapping beyond 65,535 logical rows; blocked on the tui-textarea-2 viewport-row fix. |

## Live and private prerequisites

- **Claude:** set `MAGI_CLAUDE_TEST_BIN` to the intended authenticated Claude executable. Run each exact test only after accepting provider costs and network access. Do not capture credentials, login output or raw provider responses in shared logs.
- **TypeSafe:** supply `TYPESAFE_API_KEY` through the environment, never a committed command or fixture. The test treats the string `rm -rf /` as scoring input; it does not execute it. To qualify a network response rather than cached output, use a newly created, empty `MC_HOME` for this exact test. Cache files are private; do not publish them. A previously cached pass is not evidence of a fresh request.
- **Private session:** set `PROFILE_PRIVATE_SESSION_PATH` to a session file you explicitly authorize for local profiling and `PROFILE_TUI_RENDER_BACKEND=test`. Input is bounded to 16 MiB and 20,000 events. An unset path skips the workload despite a successful test result. Keep input, derived files and logs private; inspect any output before sharing. Real-terminal rendering is rejected by this profile.
- **Known cursor regression:** run its exact name separately after changing `tui-textarea-2`. A failure is a recorded defect, not a successful diagnostic run; do not remove its assertions to make the batch green.
