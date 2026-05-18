# Testing Performance Errors

This reference file contains material moved verbatim from `../SKILL.md` to keep the live skill contract concise while preserving the Ratatui technical guidance.

## Source Sections

- 18. Snapshot Testing (`18-snapshot-testing`)
- 19. Error Handling and Logging (`19-error-handling-and-logging`)
- 20. Performance (`20-performance`)
- 28. Code Review Checklist (`28-code-review-checklist`)
- 29. Troubleshooting Guide (`29-troubleshooting-guide`)

## Moved Reference Material

```xml
    <SnapshotTesting id="18-snapshot-testing" title="18. Snapshot Testing">
      <Content>
        <![CDATA[
        Use snapshot tests to prevent accidental UI regressions.
        ]]>
      </Content>
      <BasicSnapshotTest id="18-1-basic-snapshot-test" title="18.1 Basic snapshot test">
        <Content>
          <![CDATA[
          ~~~rust
          use insta::assert_snapshot;
          use ratatui::{backend::TestBackend, Terminal};
          
          #[test]
          fn renders_dashboard() -> color_eyre::Result<()> {
              let backend = TestBackend::new(80, 24);
              let mut terminal = Terminal::new(backend)?;
              let app = App::with_sample_data();
          
              terminal.draw(|frame| app.render(frame))?;
          
              assert_snapshot!(terminal.backend());
              Ok(())
          }
          ~~~
          ]]>
        </Content>
      </BasicSnapshotTest>
      <SnapshotRules id="18-2-snapshot-rules" title="18.2 Snapshot rules">
        <Content>
          <![CDATA[
          - Use fixed terminal dimensions.
          - Use deterministic sample data.
          - Avoid current timestamps unless injected/frozen.
          - Snapshot small focused widgets and important full screens.
          - Review snapshots intentionally; do not blindly accept changes.
          - Test tiny sizes separately.
          - Be aware that some snapshot formats may not fully capture color/styling depending on tool support.
          ]]>
        </Content>
      </SnapshotRules>
      <UnitTestsForUpdateLogic id="18-3-unit-tests-for-update-logic" title="18.3 Unit tests for update logic">
        <Content>
          <![CDATA[
          ~~~rust
          #[test]
          fn q_quits_in_normal_mode() {
              let mut app = App::default();
              app.update(Action::Quit);
              assert!(app.should_quit);
          }
          ~~~
          
          Test:
          
          - Event-to-action mapping.
          - State transitions.
          - Selection clamping.
          - Search/filter behavior.
          - Route changes.
          - Error states.
          - Shutdown transitions.
          
          ---
          ]]>
        </Content>
      </UnitTestsForUpdateLogic>
    </SnapshotTesting>

    <ErrorHandlingAndLogging id="19-error-handling-and-logging" title="19. Error Handling and Logging">
      <UseColorEyre id="19-1-use-color-eyre" title="19.1 Use color-eyre">
        <Content>
          <![CDATA[
          ~~~rust
          fn main() -> color_eyre::Result<()> {
              color_eyre::install()?;
              ratatui::run(|terminal| App::default().run(terminal))
          }
          ~~~
          ]]>
        </Content>
      </UseColorEyre>
      <LogToFile id="19-2-log-to-file" title="19.2 Log to file">
        <Content>
          <![CDATA[
          ~~~rust
          fn init_tracing() -> color_eyre::Result<()> {
              use tracing_subscriber::{fmt, prelude::*, EnvFilter};
          
              let file_appender = tracing_appender::rolling::daily("logs", "app.log");
              let (non_blocking, _guard) = tracing_appender::non_blocking(file_appender);
          
              let filter = EnvFilter::try_from_default_env()
                  .unwrap_or_else(|_| EnvFilter::new("info"));
          
              tracing_subscriber::registry()
                  .with(filter)
                  .with(fmt::layer().with_writer(non_blocking).with_ansi(false))
                  .init();
          
              // Store _guard somewhere that lives for the full app lifetime.
              Ok(())
          }
          ~~~
          
          Rules:
          
          - Keep the non-blocking logging guard alive.
          - Do not log to stdout/stderr while in alternate screen.
          - Surface important user-facing errors in the UI.
          - Keep internal error details in logs.
          ]]>
        </Content>
      </LogToFile>
      <ErrorStatesInUI id="19-3-error-states-in-ui" title="19.3 Error states in UI">
        <Content>
          <![CDATA[
          ~~~rust
          #[derive(Debug)]
          struct App {
              error: Option<String>,
          }
          ~~~
          
          Render errors in a status line or modal, not as panics, unless the app cannot continue safely.
          
          ---
          ]]>
        </Content>
      </ErrorStatesInUI>
    </ErrorHandlingAndLogging>

    <Performance id="20-performance" title="20. Performance">
      <RenderFrequency id="20-1-render-frequency" title="20.1 Render frequency">
        <Content>
          <![CDATA[
          Rules:
          
          - Render on input, state change, or animation tick.
          - Do not render in a tight loop.
          - Do not redraw at 60 FPS unless there is actual animation.
          - Use lower tick rates for dashboards and logs.
          - Batch frequent updates where possible.
          ]]>
        </Content>
      </RenderFrequency>
      <AvoidExpensiveRenderWork id="20-2-avoid-expensive-render-work" title="20.2 Avoid expensive render work">
        <Content>
          <![CDATA[
          Avoid in `render`:
          
          - Disk IO.
          - Network IO.
          - Subprocess calls.
          - Large sorting/filtering.
          - Complex regex work.
          - Parsing large documents.
          - Lock contention.
          - Repeated allocation of large strings/vectors.
          
          Do instead:
          
          - Precompute derived state in `update`.
          - Cache filtered lists.
          - Use references and iterators.
          - Use incremental updates for large logs or streams.
          - Debounce search input.
          ]]>
        </Content>
      </AvoidExpensiveRenderWork>
      <LayoutPerformance id="20-3-layout-performance" title="20.3 Layout performance">
        <Content>
          <![CDATA[
          - Keep default layout caching enabled unless intentionally building `no_std` or a minimal feature set.
          - Reuse layout functions; do not over-nest unnecessary layouts.
          - Avoid impossible constraints that force weird solver behavior.
          ]]>
        </Content>
      </LayoutPerformance>
      <LargeListsLogs id="20-4-large-lists-logs" title="20.4 Large lists/logs">
        <Content>
          <![CDATA[
          For large content:
          
          - Render only visible rows when possible.
          - Keep scroll offset explicit.
          - Avoid cloning every row every frame.
          - Truncate long lines deliberately.
          - Consider ring buffers for logs.
          - Consider search indexes for repeated filtering.
          ]]>
        </Content>
      </LargeListsLogs>
      <FlickerPrevention id="20-5-flicker-prevention" title="20.5 Flicker prevention">
        <Content>
          <![CDATA[
          - Let Ratatui diff buffers; do not manually clear the whole screen every frame.
          - Avoid `Clear` except for overlays/popups.
          - Render stable layouts.
          - Keep terminal writes inside Ratatui backend.
          - Avoid mixing `println!` or direct ANSI writes with Ratatui rendering.
          
          ---
          ]]>
        </Content>
      </FlickerPrevention>
    </Performance>

    <CodeReviewChecklist id="28-code-review-checklist" title="28. Code Review Checklist">
      <Content>
        <![CDATA[
        Use this checklist when reviewing Ratatui code.
        ]]>
      </Content>
      <TerminalLifecycle id="terminal-lifecycle" title="Terminal lifecycle">
        <Content>
          <![CDATA[
          - [ ] Terminal initialization is clear.
          - [ ] Terminal restore is guaranteed on normal exit.
          - [ ] Panic/error handling avoids leaving raw mode active.
          - [ ] No `?` exits between `init()` and `restore()` without cleanup.
          - [ ] Mouse/focus capture, if enabled, is disabled on teardown.
          ]]>
        </Content>
      </TerminalLifecycle>
      <EventHandling id="event-handling" title="Event handling">
        <Content>
          <![CDATA[
          - [ ] App does not mix incompatible event APIs.
          - [ ] Key events are filtered by `KeyEventKind::Press` when appropriate.
          - [ ] Resize events are handled or safely ignored.
          - [ ] Paste events are bounded/validated if accepted.
          - [ ] Keybindings are discoverable and testable.
          - [ ] Ctrl+C behavior is defined.
          ]]>
        </Content>
      </EventHandling>
      <StateAndArchitecture id="state-and-architecture" title="State and architecture">
        <Content>
          <![CDATA[
          - [ ] App state is explicit and typed.
          - [ ] Modes/routes are enums, not scattered booleans or strings.
          - [ ] Stateful widget state is stored outside widgets.
          - [ ] Selection is clamped after data changes.
          - [ ] Background work sends actions/results back to UI.
          - [ ] Components are not overused for tiny apps.
          ]]>
        </Content>
      </StateAndArchitecture>
      <Rendering id="rendering" title="Rendering">
        <Content>
          <![CDATA[
          - [ ] Full UI is drawn each frame.
          - [ ] Render functions avoid IO and heavy work.
          - [ ] Layout handles small terminal sizes.
          - [ ] Render order is intentional.
          - [ ] Popups use `Clear`.
          - [ ] Cursor is set explicitly in input modes.
          - [ ] ANSI escape sequences are not shoved into widget text.
          ]]>
        </Content>
      </Rendering>
      <Async id="async" title="Async">
        <Content>
          <![CDATA[
          - [ ] Channels are bounded unless unbounded is justified.
          - [ ] Spawned tasks are cancellable or safe to abandon.
          - [ ] Shutdown closes channels and stops important tasks.
          - [ ] No UI state is mutated directly from worker tasks.
          - [ ] No locks are held across `.await` without careful reason.
          ]]>
        </Content>
      </Async>
      <Testing id="testing" title="Testing">
        <Content>
          <![CDATA[
          - [ ] Update/event logic has unit tests.
          - [ ] Important screens/widgets have snapshot tests.
          - [ ] Snapshot dimensions are fixed.
          - [ ] Tests cover empty state, small terminal, and error state.
          - [ ] CI runs fmt, clippy, tests, and snapshots if used.
          ]]>
        </Content>
      </Testing>
      <Performance id="performance" title="Performance">
        <Content>
          <![CDATA[
          - [ ] No tight render loop.
          - [ ] Expensive derived data is cached or computed outside render.
          - [ ] Large lists render only what is needed where possible.
          - [ ] Logs/debug output do not corrupt terminal screen.
          - [ ] Layout caching is not accidentally disabled.
          ]]>
        </Content>
      </Performance>
      <UXAccessibility id="ux-accessibility" title="UX/accessibility">
        <Content>
          <![CDATA[
          - [ ] Keyboard-only use is complete.
          - [ ] Help/keymap is available.
          - [ ] Critical states are not color-only.
          - [ ] Destructive actions require confirmation.
          - [ ] Works on narrow and short terminals.
          
          ---
          ]]>
        </Content>
      </UXAccessibility>
    </CodeReviewChecklist>

    <TroubleshootingGuide id="29-troubleshooting-guide" title="29. Troubleshooting Guide">
      <TerminalIsStuckInRawModeOrAlternateScreen id="terminal-is-stuck-in-raw-mode-or-alternate-screen" title="Terminal is stuck in raw mode or alternate screen">
        <Content>
          <![CDATA[
          Likely causes:
          
          - App panicked after `init()` and before `restore()`.
          - App returned early with `?` before cleanup.
          - Manual terminal setup missed teardown.
          
          Fix:
          
          - Prefer `ratatui::run`.
          - Or use a cleanup guard / explicit `restore()` path.
          - Run `reset` in shell to recover the current terminal.
          ]]>
        </Content>
      </TerminalIsStuckInRawModeOrAlternateScreen>
      <KeyFiresTwice id="key-fires-twice" title="Key fires twice">
        <Content>
          <![CDATA[
          Likely cause:
          
          - Handling key press, repeat, and release the same way.
          
          Fix:
          
          ~~~rust
          if key.kind != KeyEventKind::Press {
              return Ok(());
          }
          ~~~
          ]]>
        </Content>
      </KeyFiresTwice>
      <UIDoesNotUpdateAfterAsyncWork id="ui-does-not-update-after-async-work" title="UI does not update after async work">
        <Content>
          <![CDATA[
          Likely cause:
          
          - Background task updated data outside the UI loop or did not trigger a render.
          
          Fix:
          
          - Send `Action::Loaded(...)` back through the action channel.
          - Mutate state in `update`.
          - Request/render a frame after update.
          ]]>
        </Content>
      </UIDoesNotUpdateAfterAsyncWork>
      <MouseEventsAreMissing id="mouse-events-are-missing" title="Mouse events are missing">
        <Content>
          <![CDATA[
          Likely cause:
          
          - Mouse capture was not enabled.
          
          Fix:
          
          - Enable mouse capture manually if needed.
          - Disable it during teardown.
          ]]>
        </Content>
      </MouseEventsAreMissing>
      <LogsAreNotVisible id="logs-are-not-visible" title="Logs are not visible">
        <Content>
          <![CDATA[
          Likely cause:
          
          - App is in alternate screen.
          
          Fix:
          
          - Log to a file.
          - Display user-facing logs inside a widget.
          ]]>
        </Content>
      </LogsAreNotVisible>
      <ANSITextRendersAsEscapeCharacters id="ansi-text-renders-as-escape-characters" title="ANSI text renders as escape characters">
        <Content>
          <![CDATA[
          Likely cause:
          
          - Ratatui text widgets do not parse arbitrary ANSI styling.
          
          Fix:
          
          - Convert ANSI input to Ratatui `Text` using a conversion crate.
          ]]>
        </Content>
      </ANSITextRendersAsEscapeCharacters>
      <LayoutLooksWeirdOrPanesDisappear id="layout-looks-weird-or-panes-disappear" title="Layout looks weird or panes disappear">
        <Content>
          <![CDATA[
          Likely causes:
          
          - Impossible constraints.
          - Parent area too small.
          - Percentages applied relative to nested parent, not whole screen.
          - Borders consumed the available space.
          
          Fix:
          
          - Add small-area guards.
          - Use simpler nested layouts.
          - Use `Min(0)` / flexible constraints deliberately.
          - Snapshot test small sizes.
          ]]>
        </Content>
      </LayoutLooksWeirdOrPanesDisappear>
      <Flicker id="flicker" title="Flicker">
        <Content>
          <![CDATA[
          Likely causes:
          
          - Manually clearing whole screen.
          - Writing directly to stdout outside Ratatui.
          - Expensive render loop.
          - Full-screen `Clear` abuse.
          
          Fix:
          
          - Let Ratatui diff buffers.
          - Remove direct terminal writes.
          - Reduce render frequency.
          - Use `Clear` only for overlay regions.
          ]]>
        </Content>
      </Flicker>
      <AppFreezesDuringSearchLoad id="app-freezes-during-search-load" title="App freezes during search/load">
        <Content>
          <![CDATA[
          Likely cause:
          
          - Blocking work in event or render loop.
          
          Fix:
          
          - Move work to a background task/thread.
          - Send result back as an action.
          - Show loading state.
          
          ---
          ]]>
        </Content>
      </AppFreezesDuringSearchLoad>
    </TroubleshootingGuide>

```
