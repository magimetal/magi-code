# Architecture Events Async

This reference file contains material moved verbatim from `../SKILL.md` to keep the live skill contract concise while preserving the Ratatui technical guidance.

## Source Sections

- 8. Architecture Selection (`8-architecture-selection`)
- 9. Event Handling (`9-event-handling`)
- 10. Async and Background Work (`10-async-and-background-work`)
- 11. State Management (`11-state-management`)
- 24. Routing and Multi-Screen Apps (`24-routing-and-multi-screen-apps`)

## Moved Reference Material

```xml
    <ArchitectureSelection id="8-architecture-selection" title="8. Architecture Selection">
      <Content>
        <![CDATA[
        Choose the simplest architecture that can support the app.
        ]]>
      </Content>
      <TinyApp id="8-1-tiny-app" title="8.1 Tiny app">
        <Content>
          <![CDATA[
          Use when the app is one or two screens with a few keys.
          
          Shape:
          
          ~~~rust
          struct App {
              state: State,
              exit: bool,
          }
          
          impl App {
              fn run(&mut self, terminal: &mut DefaultTerminal) -> Result<()>;
              fn render(&self, frame: &mut Frame<'_>);
              fn handle_event(&mut self, event: Event) -> Result<()>;
          }
          ~~~
          
          Avoid unnecessary channels, components, or Tokio.
          ]]>
        </Content>
      </TinyApp>
      <ActionMessageApp id="8-2-action-message-app" title="8.2 Action/message app">
        <Content>
          <![CDATA[
          Use when inputs, ticks, background results, and commands need one consistent flow.
          
          ~~~rust
          #[derive(Debug, Clone)]
          enum Action {
              Tick,
              Render,
              Quit,
              Increment,
              Decrement,
              Search(String),
              SearchFinished(Result<Vec<SearchResult>, String>),
              Resize(u16, u16),
          }
          ~~~
          
          Flow:
          
          1. Convert backend events to `Action`.
          2. Feed actions into `update`.
          3. `update` mutates state and may enqueue follow-up actions.
          4. Render from state.
          
          This keeps input handling, business state, and rendering separated.
          ]]>
        </Content>
      </ActionMessageApp>
      <ElmArchitectureTEA id="8-3-elm-architecture-tea" title="8.3 Elm Architecture / TEA">
        <Content>
          <![CDATA[
          Use for apps where predictability matters more than object-style encapsulation.
          
          Shape:
          
          ~~~rust
          struct Model {
              route: Route,
              query: String,
              results: Vec<ResultItem>,
              selected: usize,
          }
          
          enum Message {
              Input(Event),
              QueryChanged(String),
              ResultsLoaded(Vec<ResultItem>),
              Quit,
          }
          
          fn update(model: &mut Model, message: Message) -> Vec<Message> {
              match message {
                  Message::Quit => model.route = Route::Exiting,
                  _ => {}
              }
              Vec::new()
          }
          
          fn view(model: &Model, frame: &mut Frame<'_>) {
              // Render full UI from model.
          }
          ~~~
          
          Use TEA when:
          
          - The app has many state transitions.
          - You need easy unit tests for update logic.
          - You want screens to be predictable and message-driven.
          ]]>
        </Content>
      </ElmArchitectureTEA>
      <ComponentArchitecture id="8-4-component-architecture" title="8.4 Component architecture">
        <Content>
          <![CDATA[
          Use for large apps with independently maintained screens or panels.
          
          ~~~rust
          trait Component {
              fn register_action_handler(&mut self, _tx: tokio::sync::mpsc::Sender<Action>) {}
              fn init(&mut self) -> color_eyre::Result<()> { Ok(()) }
              fn handle_events(&mut self, _event: Option<Event>) -> color_eyre::Result<Option<Action>> { Ok(None) }
              fn update(&mut self, _action: Action) -> color_eyre::Result<Option<Action>> { Ok(None) }
              fn draw(&mut self, frame: &mut Frame<'_>, area: Rect) -> color_eyre::Result<()>;
          }
          ~~~
          
          Use component architecture when:
          
          - Screens are independently complex.
          - Panels need their own local state.
          - You need reusable UI modules.
          - Multiple developers or agents will work on separate components.
          
          Risks:
          
          - Too much indirection for small apps.
          - Harder global state coordination.
          - Overuse can create borrow-checker friction and action spaghetti.
          ]]>
        </Content>
      </ComponentArchitecture>
      <RecommendedDefault id="8-5-recommended-default" title="8.5 Recommended default">
        <Content>
          <![CDATA[
          For most serious apps:
          
          - `App` owns global state and current route.
          - `Action` enum represents all meaningful events.
          - `update(action)` mutates state.
          - Rendering is split into pure-ish functions by screen/panel.
          - Use components only where local encapsulation pays for itself.
          
          ---
          ]]>
        </Content>
      </RecommendedDefault>
    </ArchitectureSelection>

    <EventHandling id="9-event-handling" title="9. Event Handling">
      <BlockingInputLoop id="9-1-blocking-input-loop" title="9.1 Blocking input loop">
        <Content>
          <![CDATA[
          Good for simple apps.
          
          ~~~rust
          use std::time::Duration;
          use ratatui::crossterm::event::{self, Event, KeyCode, KeyEventKind};
          
          fn handle_events(app: &mut App) -> color_eyre::Result<()> {
              if event::poll(Duration::from_millis(250))? {
                  match event::read()? {
                      Event::Key(key) if key.kind == KeyEventKind::Press => match key.code {
                          KeyCode::Char('q') | KeyCode::Esc => app.exit = true,
                          KeyCode::Char('j') | KeyCode::Down => app.select_next(),
                          KeyCode::Char('k') | KeyCode::Up => app.select_previous(),
                          _ => {}
                      },
                      Event::Resize(width, height) => app.resize(width, height),
                      Event::Mouse(mouse) => app.handle_mouse(mouse),
                      Event::Paste(text) => app.paste(text),
                      _ => {}
                  }
              }
              Ok(())
          }
          ~~~
          
          Rules:
          
          - Use `poll` when you need ticks, timeouts, or periodic redraws.
          - Use `read` when blocking until input is acceptable.
          - Do not mix blocking `read` with async `EventStream` in another task.
          - Filter key events by `KeyEventKind::Press` unless release/repeat is intentional.
          ]]>
        </Content>
      </BlockingInputLoop>
      <ActionConversion id="9-2-action-conversion" title="9.2 Action conversion">
        <Content>
          <![CDATA[
          Prefer mapping raw events into app actions.
          
          ~~~rust
          fn event_to_action(event: Event) -> Option<Action> {
              match event {
                  Event::Key(key) if key.kind == KeyEventKind::Press => match key.code {
                      KeyCode::Char('q') | KeyCode::Esc => Some(Action::Quit),
                      KeyCode::Char('j') | KeyCode::Down => Some(Action::SelectNext),
                      KeyCode::Char('k') | KeyCode::Up => Some(Action::SelectPrevious),
                      KeyCode::Enter => Some(Action::Submit),
                      _ => None,
                  },
                  Event::Resize(width, height) => Some(Action::Resize(width, height)),
                  _ => None,
              }
          }
          ~~~
          
          Benefits:
          
          - Keybindings are testable.
          - Rendering is not coupled to backend events.
          - Multiple inputs can map to the same app intent.
          - Help text can be generated from the same keymap data.
          ]]>
        </Content>
      </ActionConversion>
      <MouseAndFocusEvents id="9-3-mouse-and-focus-events" title="9.3 Mouse and focus events">
        <Content>
          <![CDATA[
          Mouse and focus events are usually not enabled by default.
          
          When enabling them manually, disable them on teardown.
          
          ~~~rust
          use crossterm::{
              event::{DisableFocusChange, DisableMouseCapture, EnableFocusChange, EnableMouseCapture},
              execute,
          };
          use std::io::stdout;
          
          fn enable_extra_events() -> std::io::Result<()> {
              execute!(stdout(), EnableMouseCapture, EnableFocusChange)
          }
          
          fn disable_extra_events() -> std::io::Result<()> {
              execute!(stdout(), DisableMouseCapture, DisableFocusChange)
          }
          ~~~
          
          Rules:
          
          - Do not require mouse for core workflows.
          - Keyboard-only navigation should remain complete.
          - If mouse support is partial, communicate that in help text.
          ]]>
        </Content>
      </MouseAndFocusEvents>
      <PasteEvents id="9-4-paste-events" title="9.4 Paste events">
        <Content>
          <![CDATA[
          Treat paste as user input, but validate and sanitize it.
          
          Do not assume paste content is small.
          
          ~~~rust
          Event::Paste(text) => {
              let truncated = text.chars().take(MAX_PASTE_CHARS).collect::<String>();
              app.insert_text(&truncated);
          }
          ~~~
          
          ---
          ]]>
        </Content>
      </PasteEvents>
    </EventHandling>

    <AsyncAndBackgroundWork id="10-async-and-background-work" title="10. Async and Background Work">
      <Content>
        <![CDATA[
        Use async for real concurrency needs:
        
        - Network requests.
        - File watching.
        - Process management.
        - Long-running searches.
        - Timers and ticks.
        - Streaming logs.
        - LLM/agent operations.
        
        Do not block the UI loop with expensive work.
        ]]>
      </Content>
      <ActionChannelPattern id="10-1-action-channel-pattern" title="10.1 Action channel pattern">
        <Content>
          <![CDATA[
          Use a channel to send actions into the UI loop.
          
          ~~~rust
          use tokio::sync::mpsc;
          
          #[derive(Debug)]
          enum Action {
              Tick,
              Render,
              Quit,
              LoadRequested,
              LoadFinished(Result<Vec<Item>, String>),
          }
          
          struct App {
              action_tx: mpsc::Sender<Action>,
              action_rx: mpsc::Receiver<Action>,
              items: Vec<Item>,
              should_quit: bool,
          }
          ~~~
          
          Prefer bounded channels by default:
          
          ~~~rust
          let (action_tx, action_rx) = tokio::sync::mpsc::channel::<Action>(128);
          ~~~
          
          Use unbounded channels only when:
          
          - Events are low volume.
          - You have clear shutdown behavior.
          - Dropping messages would be worse than memory growth.
          ]]>
        </Content>
      </ActionChannelPattern>
      <SpawningWork id="10-2-spawning-work" title="10.2 Spawning work">
        <Content>
          <![CDATA[
          ~~~rust
          fn request_load(&self) {
              let tx = self.action_tx.clone();
          
              tokio::spawn(async move {
                  let result = load_items()
                      .await
                      .map_err(|err| err.to_string());
          
                  let _ = tx.send(Action::LoadFinished(result)).await;
              });
          }
          ~~~
          
          Rules:
          
          - Send results back as actions.
          - Store `JoinHandle`s when tasks need cancellation or graceful shutdown.
          - Do not hold locks across `.await`.
          - Keep spawned task data `Send + 'static` when using `tokio::spawn`.
          - Do not update UI state directly from worker tasks.
          ]]>
        </Content>
      </SpawningWork>
      <AsyncEventStream id="10-3-async-event-stream" title="10.3 Async event stream">
        <Content>
          <![CDATA[
          For async input, use Crossterm `EventStream` with the `event-stream` feature.
          
          Sketch:
          
          ~~~rust
          use crossterm::event::{Event, EventStream};
          use futures_util::StreamExt;
          use tokio::sync::mpsc;
          
          async fn forward_events(tx: mpsc::Sender<Action>) {
              let mut events = EventStream::new();
          
              while let Some(event) = events.next().await {
                  match event {
                      Ok(Event::Key(key)) => {
                          if let Some(action) = key_to_action(key) {
                              if tx.send(action).await.is_err() {
                                  break;
                              }
                          }
                      }
                      Ok(Event::Resize(width, height)) => {
                          if tx.send(Action::Resize(width, height)).await.is_err() {
                              break;
                          }
                      }
                      Ok(_) => {}
                      Err(err) => {
                          let _ = tx.send(Action::Error(err.to_string())).await;
                          break;
                      }
                  }
              }
          }
          ~~~
          
          Rules:
          
          - Do not also call blocking `event::read()` elsewhere.
          - Rate-limit high-frequency actions.
          - Close the channel on shutdown.
          - Stop tasks before terminal restore if they could write to terminal state.
          ]]>
        </Content>
      </AsyncEventStream>
      <TicksAndRenders id="10-4-ticks-and-renders" title="10.4 Ticks and renders">
        <Content>
          <![CDATA[
          Separate logical ticks from rendering.
          
          ~~~rust
          #[derive(Debug)]
          enum Action {
              Tick,
              Render,
              Quit,
          }
          ~~~
          
          Use:
          
          - `Tick` for time-based state changes.
          - `Render` for a redraw request.
          - Immediate render after state changes for responsive apps.
          - Lower render rates for static apps.
          
          Do not redraw at 60 FPS unless animation needs it.
          
          ---
          ]]>
        </Content>
      </TicksAndRenders>
    </AsyncAndBackgroundWork>

    <StateManagement id="11-state-management" title="11. State Management">
      <AppState id="11-1-app-state" title="11.1 App state">
        <Content>
          <![CDATA[
          Keep state explicit.
          
          ~~~rust
          #[derive(Debug, Default)]
          struct App {
              route: Route,
              mode: Mode,
              input: String,
              selected_index: usize,
              items: Vec<Item>,
              list_state: ratatui::widgets::ListState,
              table_state: ratatui::widgets::TableState,
              error: Option<String>,
              should_quit: bool,
          }
          ~~~
          
          Rules:
          
          - Store business state in app structs.
          - Store widget interaction state in Ratatui state structs.
          - Do not store constructed widgets as primary state unless there is a deliberate reason.
          - Prefer IDs over indexes when items can be reordered or filtered.
          - Use saturating math for navigation.
          - Clamp selection after list changes.
          
          ~~~rust
          fn clamp_selection(&mut self) {
              if self.items.is_empty() {
                  self.selected_index = 0;
                  self.list_state.select(None);
                  return;
              }
          
              self.selected_index = self.selected_index.min(self.items.len() - 1);
              self.list_state.select(Some(self.selected_index));
          }
          ~~~
          ]]>
        </Content>
      </AppState>
      <Modes id="11-2-modes" title="11.2 Modes">
        <Content>
          <![CDATA[
          Use explicit modes instead of scattered booleans.
          
          ~~~rust
          #[derive(Debug, Clone, Copy, PartialEq, Eq)]
          enum Mode {
              Normal,
              Insert,
              Command,
              Help,
              ConfirmQuit,
          }
          ~~~
          
          Mode-specific keybindings should be obvious and testable.
          
          ~~~rust
          fn handle_key(&mut self, key: KeyEvent) -> Option<Action> {
              match self.mode {
                  Mode::Normal => self.handle_normal_key(key),
                  Mode::Insert => self.handle_insert_key(key),
                  Mode::Command => self.handle_command_key(key),
                  Mode::Help => self.handle_help_key(key),
                  Mode::ConfirmQuit => self.handle_confirm_quit_key(key),
              }
          }
          ~~~
          ]]>
        </Content>
      </Modes>
      <RoutesScreens id="11-3-routes-screens" title="11.3 Routes/screens">
        <Content>
          <![CDATA[
          Use an enum for route state.
          
          ~~~rust
          #[derive(Debug, Clone, PartialEq, Eq)]
          enum Route {
              Dashboard,
              Search,
              Details(ItemId),
              Settings,
          }
          ~~~
          
          Do not encode app navigation as strings unless loading config or user commands.
          
          ---
          ]]>
        </Content>
      </RoutesScreens>
    </StateManagement>

    <RoutingAndMultiScreenApps id="24-routing-and-multi-screen-apps" title="24. Routing and Multi-Screen Apps">
      <Content>
        <![CDATA[
        Basic route model:
        
        ~~~rust
        #[derive(Debug, Clone)]
        enum Route {
            Dashboard,
            List,
            Details { id: ItemId },
            Settings,
        }
        ~~~
        
        Render:
        
        ~~~rust
        fn render(&self, frame: &mut Frame<'_>) {
            match &self.route {
                Route::Dashboard => self.render_dashboard(frame, frame.area()),
                Route::List => self.render_list_screen(frame, frame.area()),
                Route::Details { id } => self.render_details(frame, frame.area(), *id),
                Route::Settings => self.render_settings(frame, frame.area()),
            }
        }
        ~~~
        
        Navigation rules:
        
        - Prefer typed route enums over string route names.
        - Keep back-stack explicit if needed.
        - Screen-local state can be stored in route variants or in a screen state map.
        - Avoid global mutable flags for route-specific UI.
        
        ---
        ]]>
      </Content>
    </RoutingAndMultiScreenApps>

```
