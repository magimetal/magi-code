# Migration And Patterns

This reference file contains material moved verbatim from `../SKILL.md` to keep the live skill contract concise while preserving the Ratatui technical guidance.

## Source Sections

- 25. Migration from tui-rs / tui (`25-migration-from-tui-rs-tui`)
- 26. no_std and Modular Ratatui (`26-no-std-and-modular-ratatui`)
- 27. File Organization (`27-file-organization`)
- 30. Implementation Patterns (`30-implementation-patterns`)
- 31. Agent Behavior Rules (`31-agent-behavior-rules`)
- 32. Common Good Defaults (`32-common-good-defaults`)
- 33. Final Response Pattern For Ratatui Work (`33-final-response-pattern-for-ratatui-work`)

## Moved Reference Material

```xml
    <MigrationFromTuiRsTui id="25-migration-from-tui-rs-tui" title="25. Migration from tui-rs / tui">
      <Content>
        <![CDATA[
        When migrating old `tui-rs` code:
        
        1. Check current Ratatui migration guide for the exact source and target versions.
        2. Rename crate imports from `tui` to `ratatui`.
        3. Update APIs that changed in newer Ratatui versions.
        4. Replace stale examples with current docs examples.
        5. Validate backend versions, especially Crossterm.
        6. Add tests around key screens before major refactors.
        
        Common modernization direction:
        
        - Prefer `frame.area()` over older size-style APIs where applicable.
        - Prefer `Block::bordered()` for simple bordered blocks.
        - Prefer `Stylize` for concise styling when it improves readability.
        - Prefer `ratatui::run` for simple default lifecycle.
        - Use `ratatui::init` / `ratatui::restore` for explicit lifecycle.
        - Consider `Widget for &Model` for borrowed rendering.
        
        Do not perform broad mechanical migration without compiling and running tests after each chunk.
        
        ---
        ]]>
      </Content>
    </MigrationFromTuiRsTui>

    <NoStdAndModularRatatui id="26-no-std-and-modular-ratatui" title="26. no_std and Modular Ratatui">
      <Content>
        <![CDATA[
        Modern Ratatui has a more modular crate structure and some `no_std` support.
        
        Guidance:
        
        - Normal CLI/TUI apps should use the main `ratatui` crate.
        - Widget libraries should consider `ratatui-core`.
        - `no_std` should be treated as an advanced target constraint.
        - If disabling default features, explicitly re-enable the features the app needs.
        - Check layout-cache behavior if default features are disabled.
        - Expect backend setup to be your responsibility in constrained environments.
        
        Do not recommend `no_std` for normal desktop terminal applications.
        
        ---
        ]]>
      </Content>
    </NoStdAndModularRatatui>

    <FileOrganization id="27-file-organization" title="27. File Organization">
      <Content>
        <![CDATA[
        Small app:
        
        ~~~text
        src/
          main.rs
        ~~~
        
        Medium app:
        
        ~~~text
        src/
          main.rs
          app.rs
          action.rs
          event.rs
          tui.rs
          ui.rs
          theme.rs
        ~~~
        
        Larger app:
        
        ~~~text
        src/
          main.rs
          app.rs
          action.rs
          config.rs
          error.rs
          event.rs
          tui.rs
          theme.rs
          components/
            mod.rs
            command_palette.rs
            status_bar.rs
            help_modal.rs
          screens/
            mod.rs
            dashboard.rs
            details.rs
            settings.rs
          widgets/
            mod.rs
            sparkline_panel.rs
            key_value_table.rs
        ~~~
        
        Recommended module responsibilities:
        
        - `main.rs`: install diagnostics, initialize terminal, run app.
        - `app.rs`: state, update loop, route handling.
        - `action.rs`: action/message enum.
        - `event.rs`: backend event mapping and input loop.
        - `tui.rs`: terminal lifecycle helpers if not using `ratatui::run` directly.
        - `ui.rs`: root rendering composition.
        - `theme.rs`: style constants.
        - `components/`: reusable stateful UI modules.
        - `screens/`: screen-level rendering and screen-local behavior.
        - `widgets/`: pure rendering widgets.
        
        ---
        ]]>
      </Content>
    </FileOrganization>

    <ImplementationPatterns id="30-implementation-patterns" title="30. Implementation Patterns">
      <ActionDrivenAppSkeleton id="30-1-action-driven-app-skeleton" title="30.1 Action-driven app skeleton">
        <Content>
          <![CDATA[
          ~~~rust
          #[derive(Debug, Clone)]
          enum Action {
              Quit,
              Tick,
              Render,
              SelectNext,
              SelectPrevious,
              Submit,
              Resize(u16, u16),
              Error(String),
          }
          
          #[derive(Debug, Default)]
          struct App {
              should_quit: bool,
              selected: usize,
              items: Vec<String>,
              error: Option<String>,
          }
          
          impl App {
              fn update(&mut self, action: Action) {
                  match action {
                      Action::Quit => self.should_quit = true,
                      Action::SelectNext => self.select_next(),
                      Action::SelectPrevious => self.select_previous(),
                      Action::Resize(_, _) => {}
                      Action::Error(message) => self.error = Some(message),
                      Action::Tick | Action::Render | Action::Submit => {}
                  }
              }
          
              fn select_next(&mut self) {
                  if !self.items.is_empty() {
                      self.selected = (self.selected + 1).min(self.items.len() - 1);
                  }
              }
          
              fn select_previous(&mut self) {
                  self.selected = self.selected.saturating_sub(1);
              }
          }
          ~~~
          ]]>
        </Content>
      </ActionDrivenAppSkeleton>
      <RootUIComposition id="30-2-root-ui-composition" title="30.2 Root UI composition">
        <Content>
          <![CDATA[
          ~~~rust
          fn render_app(app: &App, frame: &mut Frame<'_>) {
              let [header, body, footer] = Layout::vertical([
                  Constraint::Length(3),
                  Constraint::Min(0),
                  Constraint::Length(1),
              ])
              .areas(frame.area());
          
              render_header(app, frame, header);
              render_body(app, frame, body);
              render_footer(app, frame, footer);
          
              if let Some(error) = &app.error {
                  render_error_modal(frame, error);
              }
          }
          ~~~
          ]]>
        </Content>
      </RootUIComposition>
      <StatusBar id="30-3-status-bar" title="30.3 Status bar">
        <Content>
          <![CDATA[
          ~~~rust
          fn render_footer(app: &App, frame: &mut Frame<'_>, area: Rect) {
              let mode = format!("{:?}", app.mode);
              let help = " q quit | ? help | ↑/↓ select | Enter open ";
              let text = format!(" {mode} │ {help}");
          
              frame.render_widget(Paragraph::new(text).reversed(), area);
          }
          ~~~
          ]]>
        </Content>
      </StatusBar>
      <LoadingState id="30-4-loading-state" title="30.4 Loading state">
        <Content>
          <![CDATA[
          ~~~rust
          #[derive(Debug)]
          enum LoadState<T> {
              Idle,
              Loading,
              Loaded(T),
              Failed(String),
          }
          ~~~
          
          Render every state explicitly:
          
          ~~~rust
          match &app.items {
              LoadState::Idle => render_empty(frame, area),
              LoadState::Loading => render_loading(frame, area),
              LoadState::Loaded(items) => render_items(frame, area, items),
              LoadState::Failed(message) => render_error(frame, area, message),
          }
          ~~~
          
          ---
          ]]>
        </Content>
      </LoadingState>
    </ImplementationPatterns>

    <AgentBehaviorRules id="31-agent-behavior-rules" title="31. Agent Behavior Rules">
      <Content>
        <![CDATA[
        When acting as a Ratatui development agent:
        
        1. Inspect the existing project version before changing APIs.
        2. Prefer a minimal architecture unless requirements justify complexity.
        3. Preserve terminal cleanup above all else.
        4. Keep raw event handling isolated.
        5. Keep rendering separate from state mutation.
        6. Add tests for update logic and important widgets.
        7. Use snapshots for visual regressions when practical.
        8. Avoid blocking work in the UI loop.
        9. Do not add async runtime unless needed.
        10. Do not over-engineer small demos.
        11. Do not use stale `tui-rs` examples as canonical Ratatui guidance.
        12. Compile mentally and structurally before returning code.
        13. Prefer complete, paste-ready snippets when asked for implementation.
        14. When uncertain about an API, verify against docs.rs for the project version.
        15. If a requested design will make the TUI fragile, state that and choose a safer path.
        
        ---
        ]]>
      </Content>
    </AgentBehaviorRules>

    <CommonGoodDefaults id="32-common-good-defaults" title="32. Common Good Defaults">
      <Content>
        <![CDATA[
        For new production-ish apps:
        
        ~~~toml
        [dependencies]
        ratatui = "0.30"
        crossterm = { version = "0.29", features = ["event-stream"] }
        color-eyre = "0.6"
        tokio = { version = "1", features = ["full"] }
        futures-util = "0.3"
        tracing = "0.1"
        tracing-subscriber = { version = "0.3", features = ["env-filter"] }
        tracing-appender = "0.2"
        clap = { version = "4", features = ["derive"] }
        serde = { version = "1", features = ["derive"] }
        toml = "0.8"
        
        [dev-dependencies]
        insta = "1"
        ~~~
        
        Trim dependencies for small apps:
        
        - Remove Tokio/futures if synchronous.
        - Remove Clap if no CLI flags.
        - Remove Serde/TOML if no config.
        - Remove tracing-appender if no file logging.
        
        ---
        ]]>
      </Content>
    </CommonGoodDefaults>

    <FinalResponsePatternForRatatuiWork id="33-final-response-pattern-for-ratatui-work" title="33. Final Response Pattern For Ratatui Work">
      <Content>
        <![CDATA[
        When returning Ratatui guidance or code:
        
        - State the assumed Ratatui version.
        - Mention any version-sensitive APIs.
        - Provide the minimal working path first.
        - Put caveats after the answer.
        - Include terminal cleanup details when showing app loops.
        - Include test guidance when creating widgets/screens.
        - Do not bury the main answer under framework theory.
        
        Example response shape:
        
        ~~~text
        Assuming Ratatui 0.30.x, use `ratatui::run` for the default lifecycle and keep Crossterm events in one place.
        
        [code]
        
        Important details:
        - filter `KeyEventKind::Press`
        - render full frame every draw
        - store `ListState` / `TableState` on App
        - use `TestBackend` + insta for snapshots
        ~~~
        ]]>
      </Content>
    </FinalResponsePatternForRatatuiWork>

```
