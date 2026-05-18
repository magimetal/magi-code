# Rendering Layout Widgets

This reference file contains material moved verbatim from `../SKILL.md` to keep the live skill contract concise while preserving the Ratatui technical guidance.

## Source Sections

- 12. Rendering Rules (`12-rendering-rules`)
- 13. Layout (`13-layout`)
- 14. Styling and Text (`14-styling-and-text`)
- 15. Built-in Widgets (`15-built-in-widgets`)
- 16. Stateful Widgets (`16-stateful-widgets`)
- 17. Custom Widgets (`17-custom-widgets`)
- 21. Accessibility and Terminal Portability (`21-accessibility-and-terminal-portability`)
- 22. Forms and Text Input (`22-forms-and-text-input`)
- 23. Popups, Modals, and Overlays (`23-popups-modals-and-overlays`)

## Moved Reference Material

```xml
    <RenderingRules id="12-rendering-rules" title="12. Rendering Rules">
      <CoreRenderingShape id="12-1-core-rendering-shape" title="12.1 Core rendering shape">
        <Content>
          <![CDATA[
          ~~~rust
          impl App {
              fn render(&self, frame: &mut Frame<'_>) {
                  let area = frame.area();
                  self.render_root(frame, area);
              }
          
              fn render_root(&self, frame: &mut Frame<'_>, area: Rect) {
                  match self.route {
                      Route::Dashboard => self.render_dashboard(frame, area),
                      Route::Search => self.render_search(frame, area),
                      Route::Details(id) => self.render_details(frame, area, id),
                      Route::Settings => self.render_settings(frame, area),
                  }
              }
          }
          ~~~
          
          Rules:
          
          - Render from immutable state where possible.
          - For stateful widgets, pass mutable widget state deliberately.
          - Do not perform file IO, network calls, sleeps, blocking locks, or subprocess calls during render.
          - Avoid `String` allocation in hot paths when cheap borrowed text is possible.
          - Make rendering deterministic for easier testing.
          ]]>
        </Content>
      </CoreRenderingShape>
      <WidgetImplementationForAppState id="12-2-widget-implementation-for-app-state" title="12.2 Widget implementation for app state">
        <Content>
          <![CDATA[
          A useful Ratatui idiom is implementing `Widget` for a borrowed app or model.
          
          ~~~rust
          use ratatui::{buffer::Buffer, layout::Rect, widgets::Widget};
          
          impl Widget for &App {
              fn render(self, area: Rect, buf: &mut Buffer) {
                  let widget = self.dashboard_widget();
                  widget.render(area, buf);
              }
          }
          ~~~
          
          Then:
          
          ~~~rust
          frame.render_widget(&self, frame.area());
          ~~~
          
          Use this when it improves testability or keeps render code close to the data it displays.
          ]]>
        </Content>
      </WidgetImplementationForAppState>
      <RenderOrder id="12-3-render-order" title="12.3 Render order">
        <Content>
          <![CDATA[
          Render from background to foreground:
          
          1. Base layout blocks.
          2. Main content.
          3. Sidebars/status bars.
          4. Overlays.
          5. Modals/popups.
          6. Cursor.
          
          For popups:
          
          ~~~rust
          use ratatui::widgets::Clear;
          
          let area = centered_rect(60, 30, frame.area());
          frame.render_widget(Clear, area);
          frame.render_widget(popup, area);
          ~~~
          
          `Clear` is important because Ratatui otherwise preserves cells from earlier widgets in the same frame.
          ]]>
        </Content>
      </RenderOrder>
      <CursorPlacement id="12-4-cursor-placement" title="12.4 Cursor placement">
        <Content>
          <![CDATA[
          Set cursor explicitly for text input modes.
          
          ~~~rust
          if self.mode == Mode::Insert {
              let x = input_area.x + self.cursor_column as u16 + 1;
              let y = input_area.y + 1;
              frame.set_cursor_position((x, y));
          }
          ~~~
          
          Rules:
          
          - Clamp cursor within area bounds.
          - Account for borders and prompt prefixes.
          - Unicode grapheme width is not equal to byte length.
          - Use unicode-aware crates for serious text input.
          
          ---
          ]]>
        </Content>
      </CursorPlacement>
    </RenderingRules>

    <Layout id="13-layout" title="13. Layout">
      <BasicVerticalLayout id="13-1-basic-vertical-layout" title="13.1 Basic vertical layout">
        <Content>
          <![CDATA[
          ~~~rust
          use ratatui::layout::{Constraint, Direction, Layout};
          
          let [header, body, footer] = Layout::vertical([
              Constraint::Length(3),
              Constraint::Min(0),
              Constraint::Length(1),
          ])
          .areas(frame.area());
          ~~~
          
          Use `Length` for fixed bars, `Min` / `Fill` for flexible areas, and nested layouts for complex screens.
          ]]>
        </Content>
      </BasicVerticalLayout>
      <HorizontalPanes id="13-2-horizontal-panes" title="13.2 Horizontal panes">
        <Content>
          <![CDATA[
          ~~~rust
          let [sidebar, main] = Layout::horizontal([
              Constraint::Length(28),
              Constraint::Min(0),
          ])
          .areas(body);
          ~~~
          ]]>
        </Content>
      </HorizontalPanes>
      <NestedLayouts id="13-3-nested-layouts" title="13.3 Nested layouts">
        <Content>
          <![CDATA[
          ~~~rust
          let [main_top, main_bottom] = Layout::vertical([
              Constraint::Percentage(65),
              Constraint::Percentage(35),
          ])
          .areas(main);
          ~~~
          
          Rules:
          
          - Compose simple nested layouts instead of one overly clever layout.
          - Avoid impossible constraints.
          - Remember `Percentage` and `Ratio` are relative to the parent area, not the whole terminal.
          - Test tiny terminal sizes.
          - Use `Min(0)` or `Fill(1)` for areas that may shrink to nothing.
          - Avoid assuming all areas have usable interior after borders.
          ]]>
        </Content>
      </NestedLayouts>
      <CenteredPopupHelper id="13-4-centered-popup-helper" title="13.4 Centered popup helper">
        <Content>
          <![CDATA[
          ~~~rust
          use ratatui::layout::{Constraint, Flex, Layout, Rect};
          
          fn centered_rect(percent_x: u16, percent_y: u16, area: Rect) -> Rect {
              let [area] = Layout::vertical([Constraint::Percentage(percent_y)])
                  .flex(Flex::Center)
                  .areas(area);
          
              let [area] = Layout::horizontal([Constraint::Percentage(percent_x)])
                  .flex(Flex::Center)
                  .areas(area);
          
              area
          }
          ~~~
          ]]>
        </Content>
      </CenteredPopupHelper>
      <SmallAreaGuards id="13-5-small-area-guards" title="13.5 Small area guards">
        <Content>
          <![CDATA[
          ~~~rust
          fn render_panel(frame: &mut Frame<'_>, area: Rect) {
              if area.width < 3 || area.height < 3 {
                  return;
              }
          
              frame.render_widget(Block::bordered().title("Panel"), area);
          }
          ~~~
          
          Always handle:
          
          - Narrow terminals.
          - Short terminals.
          - Split panes that collapse to zero.
          - Borders consuming all available space.
          
          ---
          ]]>
        </Content>
      </SmallAreaGuards>
    </Layout>

    <StylingAndText id="14-styling-and-text" title="14. Styling and Text">
      <PreferRatatuiTextPrimitives id="14-1-prefer-ratatui-text-primitives" title="14.1 Prefer Ratatui text primitives">
        <Content>
          <![CDATA[
          Use:
          
          - `Span` for styled inline text.
          - `Line` for one row of spans.
          - `Text` for multiple lines.
          - `Style` and `Stylize` for styling.
          
          ~~~rust
          use ratatui::{
              style::{Color, Modifier, Stylize},
              text::{Line, Span},
          };
          
          let line = Line::from(vec![
              Span::raw("Status: "),
              Span::styled("connected", Color::Green),
              Span::raw(" "),
              Span::raw("Ctrl+C").bold(),
          ]);
          ~~~
          ]]>
        </Content>
      </PreferRatatuiTextPrimitives>
      <DoNotPrintANSIEscapeStringsIntoWidgets id="14-2-do-not-print-ansi-escape-strings-into-widgets" title="14.2 Do not print ANSI escape strings into widgets">
        <Content>
          <![CDATA[
          Ratatui does not interpret arbitrary ANSI styling inside widget text.
          
          If input already contains ANSI sequences, convert it before rendering with a crate such as `ansi-to-tui`.
          ]]>
        </Content>
      </DoNotPrintANSIEscapeStringsIntoWidgets>
      <TerminalSafeStyling id="14-3-terminal-safe-styling" title="14.3 Terminal-safe styling">
        <Content>
          <![CDATA[
          Rules:
          
          - Do not rely only on color to communicate state.
          - Provide text labels or symbols for important status.
          - Avoid excessive truecolor dependency unless the app targets modern terminals.
          - Check light and dark terminal themes if colors are user-facing.
          - Be careful with emoji and wide glyphs.
          - Prefer configurable themes for serious tools.
          ]]>
        </Content>
      </TerminalSafeStyling>
      <ThemeStructure id="14-4-theme-structure" title="14.4 Theme structure">
        <Content>
          <![CDATA[
          ~~~rust
          #[derive(Debug, Clone)]
          struct Theme {
              normal: Style,
              selected: Style,
              muted: Style,
              error: Style,
              warning: Style,
              success: Style,
              border: Style,
          }
          ~~~
          
          Keep style constants centralized. Do not scatter color choices throughout render code.
          
          ---
          ]]>
        </Content>
      </ThemeStructure>
    </StylingAndText>

    <BuiltInWidgets id="15-built-in-widgets" title="15. Built-in Widgets">
      <Content>
        <![CDATA[
        Common widgets:
        
        - `Block`: borders, titles, surrounding structure.
        - `Paragraph`: wrapped or raw text.
        - `List`: selectable vertical items.
        - `Table`: rows and columns.
        - `Tabs`: navigation tabs.
        - `Gauge` / `LineGauge`: progress.
        - `BarChart`: bar visualizations.
        - `Chart`: plotted datasets.
        - `Sparkline`: compact time series.
        - `Canvas`: drawing primitives.
        - `Scrollbar`: scrolling affordance.
        - `Clear`: overlay clearing.
        - Calendar widget if the relevant feature is enabled.
        
        Widget rules:
        
        - Use built-ins first.
        - Use custom widgets when rendering logic becomes repeated or non-trivial.
        - Keep widget construction cheap.
        - Store state separately from widgets.
        - Give every major panel a border/title only when it helps orientation; too many boxes create noise.
        
        ---
        ]]>
      </Content>
    </BuiltInWidgets>

    <StatefulWidgets id="16-stateful-widgets" title="16. Stateful Widgets">
      <Content>
        <![CDATA[
        Stateful widgets need external state.
        ]]>
      </Content>
      <ListState id="16-1-list-state" title="16.1 List state">
        <Content>
          <![CDATA[
          ~~~rust
          use ratatui::widgets::{List, ListItem, ListState};
          
          #[derive(Debug, Default)]
          struct App {
              items: Vec<String>,
              list_state: ListState,
          }
          
          impl App {
              fn select_next(&mut self) {
                  if self.items.is_empty() {
                      self.list_state.select(None);
                      return;
                  }
          
                  let next = match self.list_state.selected() {
                      Some(i) => (i + 1).min(self.items.len() - 1),
                      None => 0,
                  };
          
                  self.list_state.select(Some(next));
              }
          
              fn select_previous(&mut self) {
                  if self.items.is_empty() {
                      self.list_state.select(None);
                      return;
                  }
          
                  let previous = match self.list_state.selected() {
                      Some(i) => i.saturating_sub(1),
                      None => 0,
                  };
          
                  self.list_state.select(Some(previous));
              }
          
              fn render_list(&mut self, frame: &mut Frame<'_>, area: Rect) {
                  let items = self
                      .items
                      .iter()
                      .map(|item| ListItem::new(item.as_str()))
                      .collect::<Vec<_>>();
          
                  let list = List::new(items)
                      .block(Block::bordered().title("Items"))
                      .highlight_symbol("› ");
          
                  frame.render_stateful_widget(list, area, &mut self.list_state);
              }
          }
          ~~~
          
          Rules:
          
          - Clamp selection after data changes.
          - Do not assume selected index exists after filtering.
          - Keep list navigation behavior consistent across screens.
          ]]>
        </Content>
      </ListState>
      <TableState id="16-2-table-state" title="16.2 Table state">
        <Content>
          <![CDATA[
          Use `TableState` for selected rows. Keep column widths layout-aware.
          
          ~~~rust
          let widths = [
              Constraint::Length(12),
              Constraint::Percentage(40),
              Constraint::Min(10),
          ];
          ~~~
          
          Rules:
          
          - Avoid fixed widths for every column unless the data is truly fixed.
          - Truncate or wrap long content deliberately.
          - Show sort/filter state in title or status bar.
          ]]>
        </Content>
      </TableState>
      <ScrollState id="16-3-scroll-state" title="16.3 Scroll state">
        <Content>
          <![CDATA[
          Use explicit scroll offsets for text and panels.
          
          ~~~rust
          #[derive(Debug, Default)]
          struct ScrollState {
              offset: u16,
          }
          ~~~
          
          Rules:
          
          - Clamp scroll offsets to content length.
          - Consider page-up/page-down behavior.
          - Show a scrollbar for long content.
          
          ---
          ]]>
        </Content>
      </ScrollState>
    </StatefulWidgets>

    <CustomWidgets id="17-custom-widgets" title="17. Custom Widgets">
      <WhenToCreateAWidget id="17-1-when-to-create-a-widget" title="17.1 When to create a widget">
        <Content>
          <![CDATA[
          Create a custom widget when:
          
          - Rendering code is repeated.
          - A UI element has clear inputs and output area.
          - It can be snapshot tested independently.
          - The visual concept is stable enough to name.
          - You are building a reusable UI library.
          
          Do not create a custom widget merely to hide three lines of code.
          ]]>
        </Content>
      </WhenToCreateAWidget>
      <StatelessWidget id="17-2-stateless-widget" title="17.2 Stateless widget">
        <Content>
          <![CDATA[
          ~~~rust
          use ratatui::{
              buffer::Buffer,
              layout::Rect,
              style::Stylize,
              widgets::{Block, Paragraph, Widget},
          };
          
          pub struct CounterWidget<'a> {
              pub title: &'a str,
              pub value: u64,
          }
          
          impl Widget for CounterWidget<'_> {
              fn render(self, area: Rect, buf: &mut Buffer) {
                  let text = format!("{}", self.value);
                  Paragraph::new(text)
                      .block(Block::bordered().title(self.title))
                      .centered()
                      .green()
                      .render(area, buf);
              }
          }
          ~~~
          ]]>
        </Content>
      </StatelessWidget>
      <BorrowedWidget id="17-3-borrowed-widget" title="17.3 Borrowed widget">
        <Content>
          <![CDATA[
          Prefer borrowed widgets when rendering from existing state.
          
          ~~~rust
          pub struct Counter {
              pub label: String,
              pub value: u64,
          }
          
          impl Widget for &Counter {
              fn render(self, area: Rect, buf: &mut Buffer) {
                  Paragraph::new(self.value.to_string())
                      .block(Block::bordered().title(self.label.as_str()))
                      .render(area, buf);
              }
          }
          ~~~
          ]]>
        </Content>
      </BorrowedWidget>
      <StatefulCustomWidget id="17-4-stateful-custom-widget" title="17.4 Stateful custom widget">
        <Content>
          <![CDATA[
          ~~~rust
          use ratatui::{buffer::Buffer, layout::Rect, widgets::StatefulWidget};
          
          #[derive(Debug, Default)]
          pub struct PagerState {
              pub page: usize,
          }
          
          pub struct Pager<'a> {
              pub pages: &'a [&'a str],
          }
          
          impl StatefulWidget for Pager<'_> {
              type State = PagerState;
          
              fn render(self, area: Rect, buf: &mut Buffer, state: &mut Self::State) {
                  let page = self.pages.get(state.page).copied().unwrap_or_default();
                  Paragraph::new(page).render(area, buf);
              }
          }
          ~~~
          
          Rules:
          
          - Keep state structs small and serializable if useful.
          - Do not hide business state in widget state.
          - Use `StatefulWidget` for interaction state, not data ownership.
          ]]>
        </Content>
      </StatefulCustomWidget>
      <WidgetTesting id="17-5-widget-testing" title="17.5 Widget testing">
        <Content>
          <![CDATA[
          Custom widgets should have focused tests.
          
          ~~~rust
          #[test]
          fn renders_counter_widget() {
              let mut buffer = Buffer::empty(Rect::new(0, 0, 12, 3));
              CounterWidget { title: "Count", value: 42 }.render(buffer.area, &mut buffer);
          
              // Assert with insta or expected Buffer depending on project style.
          }
          ~~~
          
          ---
          ]]>
        </Content>
      </WidgetTesting>
    </CustomWidgets>

    <AccessibilityAndTerminalPortability id="21-accessibility-and-terminal-portability" title="21. Accessibility and Terminal Portability">
      <Content>
        <![CDATA[
        A robust TUI should work in constrained terminals.
        
        Checklist:
        
        - Works at 80x24.
        - Degrades gracefully below 80x24.
        - Works without mouse.
        - Shows key help or a help screen.
        - Does not require color to understand critical state.
        - Avoids unexplained icons.
        - Handles narrow Unicode/wide Unicode carefully.
        - Provides ASCII fallbacks if using box-drawing-heavy or icon-heavy themes.
        - Avoids assumptions about truecolor support unless documented.
        - Avoids hiding errors only in logs.
        
        Key UX rules:
        
        - `q` or `Esc` should usually quit/back out depending on context.
        - `?` often opens help.
        - Arrow keys should work even if Vim keys also work.
        - `Tab` / `Shift+Tab` should move between focusable panels when relevant.
        - `Enter` should activate/submit.
        - `Ctrl+C` should quit or trigger graceful shutdown.
        - Destructive actions should require confirmation.
        
        ---
        ]]>
      </Content>
    </AccessibilityAndTerminalPortability>

    <FormsAndTextInput id="22-forms-and-text-input" title="22. Forms and Text Input">
      <Content>
        <![CDATA[
        Ratatui is not a full text editor. For serious input, build or use a dedicated input abstraction.
        
        Basic input state:
        
        ~~~rust
        #[derive(Debug, Default)]
        struct TextInput {
            value: String,
            cursor: usize,
        }
        ~~~
        
        Rules:
        
        - Do not treat byte index as visual column for Unicode-heavy input.
        - Handle left/right/home/end/backspace/delete.
        - Clamp cursor after edits.
        - Consider `unicode-segmentation` and `unicode-width` for real text editing.
        - For passwords/secrets, mask display and avoid logging.
        - For multi-line editing, consider using a specialized crate or external editor integration.
        
        Basic insert-mode handling:
        
        ~~~rust
        fn handle_insert_key(input: &mut TextInput, key: KeyEvent) -> Option<Action> {
            match key.code {
                KeyCode::Esc => Some(Action::SetMode(Mode::Normal)),
                KeyCode::Char(c) => {
                    input.value.insert(input.cursor, c);
                    input.cursor += c.len_utf8();
                    None
                }
                KeyCode::Backspace => {
                    if input.cursor > 0 {
                        // Byte-safe only for ASCII. Use grapheme-aware editing for real text.
                        input.cursor -= 1;
                        input.value.remove(input.cursor);
                    }
                    None
                }
                _ => None,
            }
        }
        ~~~
        
        Do not ship naive byte-index editing if users may enter non-ASCII text.
        
        ---
        ]]>
      </Content>
    </FormsAndTextInput>

    <PopupsModalsAndOverlays id="23-popups-modals-and-overlays" title="23. Popups, Modals, and Overlays">
      <Content>
        <![CDATA[
        Use explicit modal state.
        
        ~~~rust
        #[derive(Debug)]
        enum Modal {
            Help,
            ConfirmQuit,
            Error(String),
        }
        
        #[derive(Debug, Default)]
        struct App {
            modal: Option<Modal>,
        }
        ~~~
        
        Rendering pattern:
        
        ~~~rust
        fn render_modal(&self, frame: &mut Frame<'_>, modal: &Modal) {
            let area = centered_rect(70, 60, frame.area());
            frame.render_widget(Clear, area);
        
            match modal {
                Modal::Help => frame.render_widget(self.help_widget(), area),
                Modal::ConfirmQuit => frame.render_widget(self.confirm_quit_widget(), area),
                Modal::Error(message) => frame.render_widget(error_widget(message), area),
            }
        }
        ~~~
        
        Rules:
        
        - Modal input should usually intercept global screen input.
        - `Esc` should close non-destructive modals.
        - Confirmation modals should make the default safe path obvious.
        - Clear the modal area before rendering.
        - Center or place predictably.
        
        ---
        ]]>
      </Content>
    </PopupsModalsAndOverlays>

```
