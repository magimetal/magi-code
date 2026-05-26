---
name: ratatui-tachyonfx-tui-effects
description: Use this skill when designing, implementing, reviewing, or debugging tachyonfx effects in Ratatui TUIs, especially magi-code Mission Control. On-demand. NOT for general Ratatui layout/input work that does not add or change visual effects.
---

```xml
<Ratatui-Tachyonfx-Tui-Effects>
  <Overview>
    <Purpose>Guide safe, idiomatic tachyonfx adoption in Ratatui terminal UIs.</Purpose>
    <MentalModel>Ratatui renders full frames into a Buffer. tachyonfx effects are stateful transforms over already-rendered cells. Render widgets first, then process effects against frame.buffer_mut() and target Rects.</MentalModel>
    <PrimarySources>
      <Source path="/Users/magimetal/Dev/_third-party/tachyonfx/README.md">Quick start, feature list, EffectManager loop, categories, DSL, crate feature flags.</Source>
      <Source path="/Users/magimetal/Dev/_third-party/tachyonfx/src/fx/mod.rs">Effect APIs, composition, timing, patterns, custom effect functions, dynamic_area, dispatch_event.</Source>
      <Source path="/Users/magimetal/Dev/_third-party/tachyonfx/src/effect_manager.rs">EffectManager lifecycle, unique keyed effects, process_effects, is_running.</Source>
      <Source path="/Users/magimetal/Dev/_third-party/tachyonfx/src/cell_filter/filter.rs">CellFilter variants, static vs dynamic filters, predicate composition, RefArea.</Source>
      <Source path="/Users/magimetal/Dev/_third-party/tachyonfx/src/ref_rect.rs">RefRect shared mutable Rect for responsive areas.</Source>
      <Source url="https://docs.rs/tachyonfx/latest/tachyonfx/fx/index.html">Current public API docs for fx module.</Source>
      <Source url="https://github.com/ratatui/tachyonfx?tab=readme-ov-file#getting-started">README getting-started guide.</Source>
    </PrimarySources>
  </Overview>

  <Trigger-Conditions>
    <Use-When>Use when adding animated toasts, modal polish, focus flashes, prompt submission feedback, completion flashes, assistant reveal effects, effect timing, CellFilter targeting, EffectManager integration, or tachyonfx dependency guidance.</Use-When>
    <Do-Not-Use-When>Do not use for backend/provider behavior, persisted session semantics, non-TUI docs, or plain Ratatui layout work with no effect lifecycle.</Do-Not-Use-When>
  </Trigger-Conditions>

  <Missing-Context-Gate>
    <Required-Context>Before code guidance, identify target app, Ratatui version, tachyonfx version or planned dependency, render loop ownership, target Rect source, event that starts each effect, and verification allowed by caller.</Required-Context>
    <Magi-Code-Observed-Context>magi-code uses Rust 2024, ratatui 0.30 with crossterm, blocking TUI loop, low-latency event polling, MissionControlState display-only state, draw in src/tui/render.rs, loop in src/tui/mod.rs, toast in src/tui/toast.rs and draw_toast, modals in render.rs, prompt in render_prompt.rs, activity/transcript completion events through OutputEvent and ActivityEvent.</Magi-Code-Observed-Context>
    <Blocked-Behavior>If version or target surface is missing and affects API selection, STOP and ask exactly one targeted question.</Blocked-Behavior>
  </Missing-Context-Gate>

  <Non-Negotiable-Guardrails>
    <Rule>Do not mutate business/provider/session state from render code. Effects are display-only.</Rule>
    <Rule>Do not serialize effect state, animation clocks, focus flashes, RefRects, layout boxes, or modal animation state into JSONL sessions or provider payloads.</Rule>
    <Rule>Do not print ANSI, println!, eprintln!, dbg!, or raw control sequences from effects or render paths.</Rule>
    <Rule>Do not add async runtime for effects. Drive effects from existing TUI loop delta time and redraw cadence.</Rule>
    <Rule>Do not run infinite effects unless there is explicit cancellation, pause, or unique-key replacement.</Rule>
    <Rule>Do not apply broad full-screen effects by default. Prefer smallest target Rect and specific CellFilter.</Rule>
    <Rule>Do not hide cargo/type failures with casts, cfg hacks, or ignored tests.</Rule>
    <Rule>For magi-code, do not widen TUI event channel guarantees or persist display-only fields.</Rule>
  </Non-Negotiable-Guardrails>

  <Dependency-And-Version-Rules>
    <Rule>Inspect Cargo.toml and Cargo.lock before adding tachyonfx. Match tachyonfx to project Ratatui compatibility.</Rule>
    <Rule>For Ratatui 0.30 projects, check whether current tachyonfx requires the ratatui-next-cell feature because Ratatui changed Cell skip/diff behavior after 0.30-era APIs.</Rule>
    <Rule>Prefer default tachyonfx features only when DSL is desired. Disable dsl if runtime effect strings are not used and dependency surface matters.</Rule>
    <Rule>Consider sendable only if effects must cross threads. For typical single-thread render ownership, default non-sendable state is simpler.</Rule>
    <Rule>Use std-duration only when project code strongly prefers std::time::Duration conversion semantics; otherwise tachyonfx Duration is acceptable.</Rule>
  </Dependency-And-Version-Rules>

  <Core-Api-Model>
    <Concept name="Effect">Stateful wrapper around a Shader. Create effect when UI event occurs, keep it between frames, call process with elapsed duration until running() is false or EffectManager removes it.</Concept>
    <Concept name="Render-Order">Render normal widgets first, then process effects over frame.buffer_mut(). This lets effects transform final visible cells, borders, text, and overlays.</Concept>
    <Concept name="Timer">Most effects accept milliseconds, Duration, or EffectTimer plus Interpolation. Use short durations for CLI polish: 80-180ms for flashes/pulses, 180-320ms for modal/toast, 300-700ms for reveals.</Concept>
    <Concept name="Interpolation">Use SineOut, QuadOut, or CubicOut for subtle UI feedback. Avoid Bounce, Elastic, large Back overshoot in serious CLI surfaces unless explicitly requested.</Concept>
    <Concept name="Area">Use with_area(Rect) for fixed target at creation time. Use RefRect plus fx::dynamic_area for areas recalculated each frame or resizing terminals.</Concept>
    <Concept name="Filter">Use with_filter(CellFilter) to target text, borders, foreground/background colors, inner content, outer border, layout section, RefArea, or custom predicates.</Concept>
    <Concept name="Randomness">Effects such as dissolve, coalesce, explode, slide/sweep randomness, and glitch can use with_rng(SimpleRng::new(seed)) for deterministic tests and stable snapshots.</Concept>
  </Core-Api-Model>

  <Effect-Categories>
    <Color-Effects>fade_from, fade_to, fade_from_fg, fade_to_fg, paint, paint_fg, paint_bg, hsl_shift, hsl_shift_fg, saturate, saturate_fg, lighten, lighten_fg, darken, darken_fg. Use for attention, success/error flashes, border color pulse, status tint.</Color-Effects>
    <Text-And-Motion-Effects>coalesce, coalesce_from, dissolve, dissolve_to, evolve, evolve_into, evolve_from, slide_in, slide_out, sweep_in, sweep_out, explode, expand, stretch. Use for toasts, modal entrance, assistant reveal, and content transition polish.</Text-And-Motion-Effects>
    <Geometry-Effects>translate moves an effect area before rendering affected widgets; translate_buf moves pre-rendered buffer content; expand/stretch use block glyphs for terminal-friendly growth. Use carefully around overlays.</Geometry-Effects>
    <Control-Effects>parallel, sequence, repeat, repeating, ping_pong, delay, sleep, prolong_start, prolong_end, freeze_at, remap_alpha, run_once, never_complete, timed_never_complete, consume_tick, with_duration. Use to combine a subtle color flash plus reveal without complex custom state.</Control-Effects>
    <Advanced-Effects>dynamic_area wraps an effect with RefRect-driven target. dispatch_event can coordinate effect milestones through channels when std feature is enabled. effect_fn and effect_fn_buf create custom transforms; use only after built-ins fail.</Advanced-Effects>
  </Effect-Categories>

  <Composition-Rules>
    <Rule>Use fx::parallel for same-time transforms, such as fade_from_fg plus coalesce.</Rule>
    <Rule>Use fx::sequence for staged transitions, such as brief border paint then fade back.</Rule>
    <Rule>Use fx::delay only for timeline staggering, not application scheduling.</Rule>
    <Rule>Use ping_pong for pulses that return to baseline without manually spawning reverse effects.</Rule>
    <Rule>Use repeat with RepeatMode::Times for finite emphasis. Avoid repeating forever unless tied to active running state and cancelled on completion.</Rule>
    <Rule>Use remap_alpha/freeze_at when only a small portion of an effect looks appropriate for terminal UI.</Rule>
  </Composition-Rules>

  <EffectManager-Integration>
    <Recommended-State>Store one EffectManager keyed by a small enum in TUI display state or app-local display controller, not in persisted session. Example key categories: Toast, Modal, FocusBorder, PromptSubmit, ActivityCompletion(ActivityId), AssistantReveal.</Recommended-State>
    <Lifecycle>When an event starts visual feedback, create an Effect and call add_unique_effect(key, effect). Same key cancels/replaces older instance on next process_effects call.</Lifecycle>
    <Processing>Track last_effect_tick: Instant. Each loop computes elapsed = last_effect_tick.elapsed(); update last_effect_tick; after all widgets render, call effects.process_effects(elapsed.into(), frame.buffer_mut(), frame.area() or specific root area).</Processing>
    <Redraw>Set needs_redraw if effect_manager.is_running(). Continue polling at low latency while effects run. If no active effects and no state changes, keep existing redraw skip behavior.</Redraw>
    <Cancellation>On modal close, prompt cancel, session reset, or command completion, cancel unique effects whose visual context no longer exists, or let short finite effects expire naturally.</Cancellation>
    <Small-Terminals>Before adding effects, guard Rect width and height. If target area is too small, skip effect instead of underflowing calculations.</Small-Terminals>
  </EffectManager-Integration>

  <Redraw-Ticking-Pattern>
    <Snippet><![CDATA[
// App-owned display-only fields:
// effects: EffectManager<TuiFxKey>
// last_fx_tick: Instant

let elapsed = last_fx_tick.elapsed();
last_fx_tick = Instant::now();

if needs_redraw || effects.is_running() {
    terminal.draw(|frame| {
        render::draw(frame, &state);
        effects.process_effects(elapsed.into(), frame.buffer_mut(), frame.area());
    })?;
    needs_redraw = false;
}

if effects.is_running() {
    needs_redraw = true;
}
]]></Snippet>
    <Notes>Do not process effects before rendering widgets unless using translate/resize effects that intentionally alter draw area. Do not sleep for animation; reuse existing crossterm poll interval.</Notes>
  </Redraw-Ticking-Pattern>

  <RefRect-And-Dynamic-Area>
    <Rule>Use RefRect when Rect is recalculated each frame but effect should continue smoothly across resizes or layout mode changes.</Rule>
    <Rule>Set RefRect from render/layout calculation before process_effects. The dynamic_area wrapper reads latest RefRect during process.</Rule>
    <Rule>Use CellFilter::RefArea for filters that must share same changing target as effect.</Rule>
    <Rule>Prefer fixed with_area for short effects on stable overlay Rects, such as a just-opened modal.</Rule>
    <Snippet><![CDATA[
let area_ref = RefRect::new(initial_area);
let fx = fx::dynamic_area(
    area_ref.clone(),
    fx::fade_from_fg(Color::DarkGray, (180, Interpolation::SineOut))
        .with_filter(CellFilter::Text),
);
manager.add_unique_effect(TuiFxKey::AssistantReveal, fx);

// During render/layout, before processing effects:
area_ref.set(current_assistant_text_area);
]]></Snippet>
  </RefRect-And-Dynamic-Area>

  <CellFilter-Targeting>
    <Filter name="All">Default, affects full target area. Use only for tiny targets.</Filter>
    <Filter name="Area/RefArea">Target fixed or shared dynamic Rect.</Filter>
    <Filter name="Inner">Skip borders; good for modal content reveal.</Filter>
    <Filter name="Outer">Border-only flash on panes and modals.</Filter>
    <Filter name="Text">Letters, numbers, spaces, punctuation. Good for assistant reveal and prompt text.</Filter>
    <Filter name="NonEmpty">Any non-space symbol, including box drawing. Good for borders and glyph-heavy UI.</Filter>
    <Filter name="FgColor/BgColor">Target semantic theme colors after render. Good when widgets share Rect but not visual role.</Filter>
    <Filter name="Layout">Target one layout segment derived from Ratatui Layout.</Filter>
    <Filter name="AllOf/AnyOf/NoneOf/Not">Compose precise scopes. Prefer AllOf for safety.</Filter>
    <Filter name="PositionFn/EvalCell">Use for custom row/column stripes, label-only effects, or symbols. Keep predicates cheap.</Filter>
    <Performance>Static filters can be cached. Dynamic filters inspect cell content each frame. Use into_static only when cell content will not change during effect lifetime.</Performance>
  </CellFilter-Targeting>

  <Spatial-Patterns>
    <Purpose>Patterns map global alpha into position-specific alpha so effects spread across cells instead of changing all at once.</Purpose>
    <Patterns>RadialPattern, DiamondPattern, SpiralPattern, DiagonalPattern, CheckerboardPattern, SweepPattern, WavePattern, CoalescePattern, DissolvePattern, CombinedPattern, BlendPattern, InvertedPattern.</Patterns>
    <Guidance>Use SweepPattern left-to-right for reading-order reveals, RadialPattern center for modal polish, DiagonalPattern for subtle surface sweep, DissolvePattern/CoalescePattern for organic text, Checkerboard only for playful/low-stakes feedback.</Guidance>
    <TransitionWidth>Use with_transition_width to soften leading edges. Too narrow flickers; too wide makes effect mushy. Start 3.0 to 8.0 cells.</TransitionWidth>
    <Combination>Use CombinedPattern multiply/max/min/average or BlendPattern only when simple patterns fail. Keep one pattern per feature during first adoption.</Combination>
  </Spatial-Patterns>

  <Magi-Code-Integration-Seams>
    <Seam name="render loop" files="src/tui/mod.rs">Add display-only EffectManager and tick state near needs_redraw/last_prompt_cursor_blink. Process after render::draw.</Seam>
    <Seam name="render targeting" files="src/tui/render.rs src/tui/layout.rs">Expose or compute target Rects for panes, prompt, toast, and modals. Reuse existing layout_for, modal_rect, content_text_area_for_pane helpers.</Seam>
    <Seam name="state triggers" files="src/tui/state.rs src/tui/toast.rs">Start effects from reducer/app event transitions, not from pure draw functions.</Seam>
    <Seam name="toast" files="src/tui/toast.rs src/tui/render.rs">Toast already has state and expiry. Add entry effect on creation and optional exit only if expiry state supports it cleanly.</Seam>
    <Seam name="prompt" files="src/tui/prompt.rs src/tui/render_prompt.rs src/tui/mod.rs">Prompt submit pulse starts when input becomes accepted SubmitDecision::Accept and before prompt text is cleared or on running_prompt start.</Seam>
    <Seam name="activity" files="src/tui/activity.rs src/tui/render_activity.rs src/tui/state.rs">Activity completion flash starts when ActivityEvent changes node status to Success/Failed.</Seam>
    <Seam name="assistant" files="src/tui/render_transcript.rs src/tui/state.rs">Assistant completion reveal starts on AssistantComplete or Done reconciliation. Target final assistant visual rows, not whole transcript when possible.</Seam>
  </Magi-Code-Integration-Seams>

  <Six-Recommended-Features>
    <Feature id="1" name="toast animation">
      <Trigger>ToastState creation for copy success, copy failure, update notice, or future status toast.</Trigger>
      <Target>draw_toast toast_area plus inner text area.</Target>
      <Effect>fx::parallel of fx::slide_in(Motion::DownToUp, 2, 0, background, 180) and fx::fade_from_fg(muted_color, (180, SineOut)); filter NonEmpty or Text depending whether border should animate.</Effect>
      <Acceptance>Toast appears without blocking input, expires on existing timer, small terminals skip effect safely.</Acceptance>
    </Feature>
    <Feature id="2" name="modal open polish">
      <Trigger>Opening system prompt, skills, sessions, model/login/logout, custom provider modals.</Trigger>
      <Target>modal Rect or overlay text area.</Target>
      <Effect>fx::parallel of fx::coalesce((220, QuadOut)).with_pattern(RadialPattern::center().with_transition_width(6.0)) and fx::fade_from_fg(dim_green, (160, SineOut)); filter Inner for content or NonEmpty for border plus content.</Effect>
      <Acceptance>Modal remains readable throughout, keyboard handling unchanged, no effect runs after modal close.</Acceptance>
    </Feature>
    <Feature id="3" name="focus border flash">
      <Trigger>Focus changes between prompt, transcript, activity layout, modal picker selection surface.</Trigger>
      <Target>Focused pane Rect border only.</Target>
      <Effect>fx::ping_pong(fx::fade_to_fg(bright_green, (90, SineOut))).with_filter(CellFilter::Outer(Margin::new(1, 1))) or NonEmpty plus color filter for border glyphs.</Effect>
      <Acceptance>Only border flashes; content does not shift; repeated focus moves replace prior flash by unique key.</Acceptance>
    </Feature>
    <Feature id="4" name="prompt submit pulse">
      <Trigger>Prompt accepted for provider run after submit_decision Accept.</Trigger>
      <Target>Prompt pane Rect or previous prompt input text cells before state clears.</Target>
      <Effect>Short fx::sequence: paint_bg(subtle_success_bg, 45) then fade_to original panel bg over 140ms, or sweep_out left-to-right over prompt text.</Effect>
      <Acceptance>User sees submission acknowledgement even before provider response; running prompt state remains source of truth.</Acceptance>
    </Feature>
    <Feature id="5" name="activity completion flash">
      <Trigger>Activity node status changes to Success or Failed.</Trigger>
      <Target>Visible activity tree row if available; fallback to activity detail pane.</Target>
      <Effect>Success: fade_from_fg(success_green, (180, SineOut)). Failure: fade_from_fg(error_lavender, (220, SineOut)). Use CellFilter::Text or RefArea for selected row.</Effect>
      <Acceptance>Completion is noticeable but not noisy during rapid tool events; effects keyed by ActivityId so multiple rows can flash independently if supported.</Acceptance>
    </Feature>
    <Feature id="6" name="assistant completion reveal">
      <Trigger>AssistantComplete or Done after streaming final reconciliation.</Trigger>
      <Target>Final assistant message visible rows in transcript pane.</Target>
      <Effect>fx::coalesce((320, QuadOut)).with_pattern(SweepPattern::left_to_right(24)) plus subtle hsl_shift_fg or fade_from_fg. Use Text filter and seeded RNG for stable tests.</Effect>
      <Acceptance>Final answer settles visually without altering transcript text, markdown styling, scroll behavior, or selection/copy semantics.</Acceptance>
    </Feature>
  </Six-Recommended-Features>

  <Phased-Adoption-Plan>
    <Phase order="1">Install dependency and wire EffectManager behind display-only state. Add no visible effects except a tiny test-only or toast effect.</Phase>
    <Phase order="2">Implement toast animation and focus border flash because targets are small and low-risk.</Phase>
    <Phase order="3">Implement modal open polish and prompt submit pulse after target Rect ownership is stable.</Phase>
    <Phase order="4">Implement activity completion flash with row targeting and rate control.</Phase>
    <Phase order="5">Implement assistant completion reveal after transcript targeting and snapshot expectations are clear.</Phase>
    <Phase order="6">Tune durations, colors, reduced-motion controls, and performance based on real terminal smoke checks.</Phase>
  </Phased-Adoption-Plan>

  <Performance-And-Accessibility-Risks>
    <Risk name="CPU/redraw churn">Effects require redraw ticks while running. Keep durations short, target small Rects, skip when no effects run.</Risk>
    <Risk name="flicker/noise">Too many simultaneous effects reduce readability. Use unique keys, rate-limit high-frequency events, and avoid full-screen effects.</Risk>
    <Risk name="terminal capability">Colors, glyphs, and partial blocks vary. Effects must degrade to readable static UI.</Risk>
    <Risk name="motion sensitivity">Provide a reduced-motion or disable-effects setting before broad adoption. Respect existing accessibility and user preferences when present.</Risk>
    <Risk name="selection/copy integrity">Effects transform Buffer only; copied transcript/prompt text must come from state, not animated Buffer contents.</Risk>
    <Risk name="snapshot instability">Randomized effects can break TestBackend assertions. Use fixed RNG seeds or test static pre/post states instead of animation frames.</Risk>
    <Risk name="small layouts">Effect areas can collapse. Guard width/height before creating areas, especially modals and toast.</Risk>
  </Performance-And-Accessibility-Risks>

  <Implementation-Workflow>
    <Step order="1">Inspect project Ratatui version, render loop, state model, target widget files, and existing tests.</Step>
    <Step order="2">Choose one feature and define trigger event, target Rect, effect key, duration, filter, and cancellation behavior.</Step>
    <Step order="3">Add display-only effect state and tick handling. Keep provider/session/auth/event delivery unchanged.</Step>
    <Step order="4">Create effect constructors near TUI rendering/state code, using theme colors and small durations.</Step>
    <Step order="5">Process effects after widgets render. Use dynamic_area/RefRect only where target Rect changes during effect lifetime.</Step>
    <Step order="6">Add unit tests for effect trigger state and small-terminal no-panic where practical. Use seeded RNG for deterministic effect frames.</Step>
    <Step order="7">Run permitted checks. If cargo checks are forbidden, re-read changed files and report build/test unverified.</Step>
  </Implementation-Workflow>

  <Verification-Loop>
    <Check>Re-read changed files and confirm effect state is display-only.</Check>
    <Check>Confirm each effect has finite duration or explicit cancellation.</Check>
    <Check>Confirm process_effects happens after normal render and only while redraw needed.</Check>
    <Check>Confirm target Rect guards prevent underflow on small terminals.</Check>
    <Check>Confirm no output/session/provider semantics changed.</Check>
    <Check>Run cargo fmt --check, cargo check, cargo test, or focused TestBackend tests only when caller permits.</Check>
    <Check>For visual behavior, perform real-TTY smoke when permitted; otherwise mark visual validation unverified.</Check>
  </Verification-Loop>

  <Output-Contract>
    <Required-Output>State task class, observed Ratatui/tachyonfx versions or assumptions, files touched, effect trigger/target/lifecycle, verification commands and results, and unverified visual caveats.</Required-Output>
  </Output-Contract>
</Ratatui-Tachyonfx-Tui-Effects>
```
