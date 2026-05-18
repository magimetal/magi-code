# Baseline And Setup

This reference file contains material moved verbatim from `../SKILL.md` to keep the live skill contract concise while preserving the Ratatui technical guidance.

## Source Sections

- 0. Mission (`0-mission`)
- 1. Current Ratatui Baseline (`1-current-ratatui-baseline`)
- 2. When To Use This Skill (`2-when-to-use-this-skill`)
- 3. Mental Model (`3-mental-model`)
- 4. Project Setup (`4-project-setup`)
- 5. Cargo Features and Crate Selection (`5-cargo-features-and-crate-selection`)
- 6. Minimal Working App (`6-minimal-working-app`)
- 7. Manual Lifecycle Pattern (`7-manual-lifecycle-pattern`)

## Moved Reference Material

```xml
    <Mission id="0-mission" title="0. Mission">
      <Content>
        <![CDATA[
        Use this skill to produce production-quality Rust terminal user interfaces with Ratatui.
        
        Optimize in this order unless the user explicitly says otherwise:
        
        1. Correct terminal lifecycle and cleanup.
        2. Correct state transitions and event handling.
        3. Clear architecture that matches the app size.
        4. Readable, idiomatic Rust.
        5. Responsive rendering and predictable performance.
        6. Terminal portability and user ergonomics.
        
        Ratatui is an immediate-mode terminal UI library. Treat it as the rendering layer, not as a complete application framework. The application owns state, event handling, async work, routing, persistence, logging, and shutdown.
        
        ---
        ]]>
      </Content>
    </Mission>

    <CurrentRatatuiBaseline id="1-current-ratatui-baseline" title="1. Current Ratatui Baseline">
      <Content>
        <![CDATA[
        When this skill was written, the current Ratatui docs target **Ratatui 0.30.x**.
        
        Always inspect the project before applying advice:
        
        ~~~bash
        rg '^ratatui|^crossterm|^tokio|^color-eyre|^insta' Cargo.toml Cargo.lock
        cargo tree -i ratatui
        ~~~
        
        Rules:
        
        - Obey the version pinned in `Cargo.toml` / `Cargo.lock`.
        - If the user is on an older version, check the version-specific docs or migration guide before changing APIs.
        - Do not blindly apply 0.30 APIs to 0.26/0.27/0.28/0.29 projects.
        - If creating a new app, prefer the latest stable Ratatui unless the user gives a constraint.
        - Prefer the main `ratatui` crate for applications.
        - For reusable widget libraries, consider `ratatui-core` to avoid forcing app-level features.
        - Ratatui was forked from `tui-rs`; do not use stale `tui` crate patterns unless maintaining an old codebase.
        
        Official source-of-truth URLs:
        
        - https://ratatui.rs/
        - https://ratatui.rs/installation/
        - https://ratatui.rs/concepts/rendering/
        - https://ratatui.rs/concepts/event-handling/
        - https://ratatui.rs/concepts/layout/
        - https://ratatui.rs/concepts/widgets/
        - https://ratatui.rs/concepts/application-patterns/
        - https://ratatui.rs/templates/
        - https://ratatui.rs/testing/
        - https://docs.rs/ratatui/latest/ratatui/
        - https://docs.rs/ratatui/latest/ratatui/fn.run.html
        - https://docs.rs/ratatui/latest/ratatui/fn.init.html
        - https://docs.rs/ratatui/latest/ratatui/fn.restore.html
        - https://docs.rs/crossterm/latest/crossterm/event/
        
        ---
        ]]>
      </Content>
    </CurrentRatatuiBaseline>

    <WhenToUseThisSkill id="2-when-to-use-this-skill" title="2. When To Use This Skill">
      <Content>
        <![CDATA[
        Use this skill for:
        
        - New Ratatui app scaffolding.
        - Refactoring existing terminal UI apps.
        - Designing TUI architecture.
        - Debugging raw mode, alternate screen, broken terminal state, flicker, missing input, or layout issues.
        - Building custom widgets.
        - Building stateful widgets, lists, tables, forms, popups, dashboards, logs, command palettes, or multi-pane tools.
        - Adding async background work to a TUI.
        - Writing snapshot tests with `TestBackend` and `insta`.
        - Migrating from `tui-rs` / `tui` to Ratatui.
        - Reviewing Ratatui code for correctness, performance, and maintainability.
        
        Do not use this skill as the primary guide for unrelated Rust backend work unless it touches terminal UI integration.
        
        ---
        ]]>
      </Content>
    </WhenToUseThisSkill>

    <MentalModel id="3-mental-model" title="3. Mental Model">
      <ImmediateModeRendering id="3-1-immediate-mode-rendering" title="3.1 Immediate-mode rendering">
        <Content>
          <![CDATA[
          Ratatui renders like this:
          
          1. Application state exists outside the widget tree.
          2. Every frame, the app maps state to widgets.
          3. Widgets write into a frame buffer.
          4. Ratatui diffs the current buffer against the previous buffer.
          5. Ratatui sends only changed cells to the terminal backend.
          
          Implications:
          
          - Draw the entire visible UI every frame.
          - Do not mutate business state inside rendering code unless using explicit widget state like `ListState` or `TableState`.
          - Do not rely on widgets being retained between frames.
          - Render order matters. Later widgets overwrite earlier widgets.
          - Popups and overlays usually need `Clear` before drawing the popup body.
          - Expensive derived data should be cached outside render, not recomputed every frame.
          ]]>
        </Content>
      </ImmediateModeRendering>
      <RatatuiDoesNotOwnInputHandling id="3-2-ratatui-does-not-own-input-handling" title="3.2 Ratatui does not own input handling">
        <Content>
          <![CDATA[
          Ratatui renders UI. It does not provide a full event runtime.
          
          Use a backend/event library, usually Crossterm, for:
          
          - Keyboard input.
          - Mouse input.
          - Resize events.
          - Paste events.
          - Focus events.
          - Raw mode / alternate screen details when not using Ratatui helpers.
          ]]>
        </Content>
      </RatatuiDoesNotOwnInputHandling>
      <TerminalLifecycleIsNonNegotiable id="3-3-terminal-lifecycle-is-non-negotiable" title="3.3 Terminal lifecycle is non-negotiable">
        <Content>
          <![CDATA[
          A TUI must reliably restore the terminal.
          
          Correct lifecycle:
          
          1. Install error/panic hooks before terminal takeover when needed.
          2. Initialize terminal raw mode and alternate screen.
          3. Run app loop.
          4. Restore terminal on success, error, and panic.
          5. Log to a file, not stdout, while in alternate screen.
          
          Prefer `ratatui::run` for simple apps. Use `ratatui::init` + `ratatui::restore` when custom error handling or app setup is needed. Use manual `Terminal::new` / `Terminal::with_options` for custom backends or advanced terminal control.
          
          ---
          ]]>
        </Content>
      </TerminalLifecycleIsNonNegotiable>
    </MentalModel>

    <ProjectSetup id="4-project-setup" title="4. Project Setup">
      <NewSimpleApp id="4-1-new-simple-app" title="4.1 New simple app">
        <Content>
          <![CDATA[
          ~~~bash
          cargo new my-tui
          cd my-tui
          cargo add ratatui
          cargo add color-eyre
          ~~~
          
          The default Ratatui features usually select the Crossterm backend.
          ]]>
        </Content>
      </NewSimpleApp>
      <ExplicitCrosstermApp id="4-2-explicit-crossterm-app" title="4.2 Explicit Crossterm app">
        <Content>
          <![CDATA[
          ~~~bash
          cargo add ratatui crossterm color-eyre
          ~~~
          
          Use explicit `crossterm` if you need event APIs directly from the `crossterm` crate.
          ]]>
        </Content>
      </ExplicitCrosstermApp>
      <AsyncApp id="4-3-async-app" title="4.3 Async app">
        <Content>
          <![CDATA[
          ~~~bash
          cargo add ratatui crossterm color-eyre tokio futures-util
          cargo add tokio --features full
          cargo add crossterm --features event-stream
          ~~~
          
          Use async only when needed for background work, network calls, subprocesses, timers, or streams. Do not add Tokio just to read a single key in a small app.
          ]]>
        </Content>
      </AsyncApp>
      <TestingDependencies id="4-4-testing-dependencies" title="4.4 Testing dependencies">
        <Content>
          <![CDATA[
          ~~~bash
          cargo add --dev insta
          ~~~
          
          Use `insta` snapshot tests with Ratatui's `TestBackend` for UI regressions.
          ]]>
        </Content>
      </TestingDependencies>
      <LoggingAndDiagnostics id="4-5-logging-and-diagnostics" title="4.5 Logging and diagnostics">
        <Content>
          <![CDATA[
          ~~~bash
          cargo add tracing tracing-subscriber tracing-appender
          cargo add color-eyre
          ~~~
          
          Log to a file. Avoid `println!`, `eprintln!`, and `dbg!` while the app owns the alternate screen.
          ]]>
        </Content>
      </LoggingAndDiagnostics>
      <AppTemplate id="4-6-app-template" title="4.6 App template">
        <Content>
          <![CDATA[
          For a generated starter:
          
          ~~~bash
          cargo install cargo-generate
          cargo generate ratatui/templates
          ~~~
          
          Prefer the official Ratatui templates over older archived templates.
          
          Template selection guide:
          
          - **Hello World**: one-screen demo or learning.
          - **Simple**: small synchronous app.
          - **Simple Async**: small async app with minimal structure.
          - **Event Driven**: action/message-oriented app.
          - **Event Driven Async**: real background tasks and async input.
          - **Component**: larger app with screens/widgets that own state and behavior.
          
          ---
          ]]>
        </Content>
      </AppTemplate>
    </ProjectSetup>

    <CargoFeaturesAndCrateSelection id="5-cargo-features-and-crate-selection" title="5. Cargo Features and Crate Selection">
      <AppCrateDefault id="5-1-app-crate-default" title="5.1 App crate default">
        <Content>
          <![CDATA[
          For normal applications:
          
          ~~~toml
          [dependencies]
          ratatui = "0.30"
          ~~~
          
          Do this unless there is a clear reason not to.
          ]]>
        </Content>
      </AppCrateDefault>
      <ManualBackendSelection id="5-2-manual-backend-selection" title="5.2 Manual backend selection">
        <Content>
          <![CDATA[
          For an alternative backend or reduced feature set, disable defaults deliberately:
          
          ~~~toml
          [dependencies]
          ratatui = { version = "0.30", default-features = false, features = ["crossterm"] }
          ~~~
          
          Do not disable default features casually. You may lose useful behavior such as the layout cache, widgets, serde support, or backend conveniences depending on the feature set.
          ]]>
        </Content>
      </ManualBackendSelection>
      <WidgetLibraryCrate id="5-3-widget-library-crate" title="5.3 Widget library crate">
        <Content>
          <![CDATA[
          For reusable widget crates:
          
          ~~~toml
          [dependencies]
          ratatui-core = "0.1"
          ~~~
          
          Use the exact compatible version for the Ratatui version in the project. The goal is to avoid forcing application-level features onto downstream users.
          ]]>
        </Content>
      </WidgetLibraryCrate>
      <CrosstermEventStream id="5-4-crossterm-event-stream" title="5.4 Crossterm event stream">
        <Content>
          <![CDATA[
          For async event streams:
          
          ~~~toml
          [dependencies]
          crossterm = { version = "0.29", features = ["event-stream"] }
          ~~~
          
          Do not mix `crossterm::event::read` / `poll` with `EventStream` from different threads or loops.
          ]]>
        </Content>
      </CrosstermEventStream>
      <NoStd id="5-5-no-std" title="5.5 no_std">
        <Content>
          <![CDATA[
          Ratatui has `no_std` support in modern versions, but normal apps should not start there.
          
          Only use `no_std` when required by the target environment. Expect to handle allocator, backend, and feature constraints deliberately.
          
          ---
          ]]>
        </Content>
      </NoStd>
    </CargoFeaturesAndCrateSelection>

    <MinimalWorkingApp id="6-minimal-working-app" title="6. Minimal Working App">
      <Content>
        <![CDATA[
        Use this for a new small synchronous app.
        
        ~~~rust
        use color_eyre::eyre::Result;
        use ratatui::{
            crossterm::event::{self, Event, KeyCode, KeyEventKind},
            layout::Alignment,
            style::Stylize,
            widgets::{Block, Paragraph},
            DefaultTerminal, Frame,
        };
        
        fn main() -> Result<()> {
            color_eyre::install()?;
            ratatui::run(|terminal| App::default().run(terminal))
        }
        
        #[derive(Debug, Default)]
        struct App {
            counter: u64,
            exit: bool,
        }
        
        impl App {
            fn run(mut self, terminal: &mut DefaultTerminal) -> Result<()> {
                while !self.exit {
                    terminal.draw(|frame| self.render(frame))?;
                    self.handle_event()?;
                }
                Ok(())
            }
        
            fn render(&self, frame: &mut Frame<'_>) {
                let text = format!(
                    "Counter: {}\n\nPress + to increment, - to decrement, q or Esc to quit.",
                    self.counter
                );
        
                let widget = Paragraph::new(text)
                    .block(Block::bordered().title("Ratatui App"))
                    .alignment(Alignment::Center)
                    .blue();
        
                frame.render_widget(widget, frame.area());
            }
        
            fn handle_event(&mut self) -> Result<()> {
                let Event::Key(key) = event::read()? else {
                    return Ok(());
                };
        
                if key.kind != KeyEventKind::Press {
                    return Ok(());
                }
        
                match key.code {
                    KeyCode::Char('+') | KeyCode::Char('=') => self.counter += 1,
                    KeyCode::Char('-') => self.counter = self.counter.saturating_sub(1),
                    KeyCode::Char('q') | KeyCode::Esc => self.exit = true,
                    _ => {}
                }
        
                Ok(())
            }
        }
        ~~~
        
        Notes:
        
        - `ratatui::run` initializes and restores the default terminal.
        - `color_eyre::install()` improves error and panic reports.
        - Filter `KeyEventKind::Press` to avoid double-triggering on terminals that emit release/repeat events.
        - Keep rendering as a pure view of `self` where possible.
        
        ---
        ]]>
      </Content>
    </MinimalWorkingApp>

    <ManualLifecyclePattern id="7-manual-lifecycle-pattern" title="7. Manual Lifecycle Pattern">
      <Content>
        <![CDATA[
        Use this when you need more explicit error handling, setup, teardown, or logging.
        
        ~~~rust
        use color_eyre::eyre::Result;
        
        fn main() -> Result<()> {
            color_eyre::install()?;
            init_logging()?;
        
            let mut terminal = ratatui::init();
            let result = App::default().run(&mut terminal);
            ratatui::restore();
        
            result
        }
        
        fn init_logging() -> Result<()> {
            // Prefer tracing_appender to write logs to a file.
            Ok(())
        }
        ~~~
        
        Rules:
        
        - Always call `restore()` after `init()`.
        - Avoid `?` between `init()` and `restore()` unless cleanup is guaranteed.
        - If the app can panic, use panic hooks or `ratatui::run` to avoid leaving the terminal broken.
        - If the terminal gets stuck, users can usually run `reset` in their shell, but the app should not require that.
        
        ---
        ]]>
      </Content>
    </ManualLifecyclePattern>

```
