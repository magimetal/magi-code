---
name: ratatui-cheese
description: Use when developing, modifying, reviewing, or debugging ratatui-cheese widgets in magi-code. Covers Select, Input, List, and other Bubbletea-inspired widgets for the tui2 redesign.
---

<Ratatui-Cheese>
  <Overview>
    ratatui-cheese (v0.7.0) provides Bubbletea/huh-inspired form widgets for Ratatui 0.30.
    Used in `src/tui2/` for workspace selector, path input, and worktree list.
    All widgets are stateful `StatefulWidget`s — widget holds config, state holds mutable data.
    Docs: https://docs.rs/ratatui-cheese/0.7.0/ratatui_cheese/
    Source: `repos/ratatui-cheese/` (examples in `crates/ratatui-cheese/examples/`)
  </Overview>

  <Dependency>
    ```toml
    ratatui-cheese = "0.7.0"
    ```
    Depends on `ratatui = "0.30"` and `unicode-width = "0.2"` — already in magi-code Cargo.toml.
    No conflicts with existing deps.
  </Dependency>

  <Modules>
    - `select` — single-selection list picker
    - `input` — single-line text input with validation
    - `list` — generic list with custom items, headers, pagination
    - `multi_select` — multi-selection list
    - `field` / `fieldset` — form field composition
    - `help` — keybinding help bar
    - `paginator` — page navigation widget
    - `spinner` — loading spinner
    - `theme` — `Palette` color system (dark/light/charm presets)
    - `tree` — tree view widget
  </Modules>

  <Render-Pattern>
    All widgets are `StatefulWidget`s. Render via:
    ```rust
    use ratatui::widgets::StatefulWidget;
    StatefulWidget::render(&widget, area, buf, &mut state);
    ```
    Or in a frame closure:
    ```rust
    frame.render_stateful_widget(&widget, area, &mut state);
    ```
  </Render-Pattern>

  <Select-Widget>
    Single-selection from a vertical list of options.

    ```rust
    use ratatui_cheese::select::{Select, SelectOption, SelectState};

    let options: Vec<SelectOption> = vec!["Apple".into(), "Banana".into()];
    let select = Select::new("Pick a fruit", &options)
        .description("Choose wisely")
        .cursor_indicator("→");

    let mut state = SelectState::new(options.len());
    state.set_focused(true);
    StatefulWidget::render(&select, area, buf, &mut state);
    ```

    Key methods:
    - `Select::new(title, &[SelectOption])` — builder entry
    - `.description(text)` — subtitle below title
    - `.cursor_indicator(str)` — default `>`, use `→` etc
    - `.styles(SelectStyles)` or `.palette(&Palette)` — theming
    - `SelectOption::new(label).enabled(false)` — disabled option
    - `SelectOption: From<&str>` — `"label".into()` shorthand

    State methods:
    - `SelectState::new(count)` — init with option count
    - `SelectState::from_options(&opts)` — init from options slice
    - `.sync_options(&opts)` — update options after creation
    - `.selected()` → usize
    - `.next()` / `.prev()` — cursor navigation (skips disabled)
    - `.set_cursor(usize)` — jump to index
    - `.set_focused(bool)` — controls cursor visibility
    - `.validator(closure)` — `Fn(usize) -> Result<Option<String>, String>`
    - `.set_validation(Option<(ValidationKind, String)>)` — manual validation
    - `.validate()` → bool — runs validator

    ValidationKind: `Error` or `Success`.
  </Select-Widget>

  <Input-Widget>
    Single-line text input with optional validation and password masking.

    ```rust
    use ratatui_cheese::input::{Input, InputState};

    let input = Input::new("Add Workspace")
        .description("Enter absolute path")
        .placeholder("~/Dev/my-project")
        .prompt("→");

    let mut state = InputState::new();
    state.set_focused(true);
    StatefulWidget::render(&input, area, buf, &mut state);
    ```

    Key methods:
    - `Input::new(title)` — builder entry
    - `.description(text)` — subtitle
    - `.placeholder(text)` — shown when empty
    - `.prompt(str)` — default `>`, character before input
    - `.password_mode(bool)` — masks input with `.password_char`
    - `.styles(InputStyles)` or `.palette(&Palette)`

    State methods:
    - `InputState::new()` — init empty
    - `.value()` → `&str`
    - `.set_value(String)` — programmatic set
    - `.cursor_pos()` → usize
    - `.insert_char(char)` — insert at cursor
    - `.delete_before()` — backspace
    - `.delete_at()` — delete key
    - `.move_left()` / `.move_right()` — cursor movement
    - `.home()` / `.end()` — jump cursor
    - `.set_focused(bool)` — controls cursor block visibility
    - `.validator(closure)` — `Fn(&str) -> Result<Option<String>, String>`
    - `.set_validation(Option<(ValidationKind, String)>)` — manual
    - `.char_limit(usize)` — max input length
    - Input auto-scrolls horizontally when text exceeds width
  </Input-Widget>

  <List-Widget>
    Generic list with custom item rendering, optional headers, and pagination.

    ```rust
    use ratatui_cheese::list::{List, ListItem, ListItemContext, ListState};

    // Implement ListItem trait for custom rendering
    struct MyItem { name: String }
    impl ListItem for MyItem {
        fn height(&self) -> u16 { 1 }
        fn render(&self, area: Rect, buf: &mut Buffer, ctx: &ListItemContext) {
            let style = if ctx.selected {
                Style::default().fg(Color::LightBlue)
            } else {
                Style::default().fg(Color::Gray)
            };
            buf.set_string(area.x, area.y, &self.name, style);
        }
    }

    let items = vec![MyItem { name: "x".into() }];
    let list = List::new(&items)
        .selection_indicator("›")
        .item_spacing(0);

    let mut state = ListState::new(items.len());
    StatefulWidget::render(&list, area, buf, &mut state);
    ```

    ListItemContext fields:
    - `index: usize` — item position in full list
    - `selected: bool` — whether this item is active
    - `page: usize` — current page number
    - `palette: &Palette` — theming reference

    List builder methods:
    - `List::new(&[T])` — items slice
    - `.header(&dyn ListHeader)` — custom header
    - `.selection_indicator(str)` — default `▸`
    - `.item_spacing(u16)` — rows between items
    - `.infinite_scrolling(bool)` — wrap-around nav
    - `.show_paginator(bool)` — pagination footer
    - `.styles(ListStyles)` or `.palette(Palette)`

    ListState methods:
    - `ListState::new(total_items)` — init
    - `.selected()` → usize
    - `.select(index, item_count)` — jump
    - `.select_next(item_count, infinite)` / `.select_prev(...)` — nav
    - `.next_page(item_count)` / `.prev_page(item_count)` — pagination
    - `.page()` / `.total_pages()` — pagination state

    Custom ListItem notes:
    - All items in a list MUST return same `height()` value
    - For multi-row items, render at `area.y` (row 1), `area.y + 1` (row 2), etc.
    - Background fill for selected: iterate cells and `cell.set_bg(color)` or use `.set_string` with bg style
    - Truncate text to `area.width` to prevent overflow — use `…` ellipsis
  </List-Widget>

  <Theme-Palette>
    ```rust
    use ratatui_cheese::theme::Palette;

    let palette = Palette::dark();   // or .light(), .charm()
    // Fields: primary, secondary, foreground, muted, faint,
    //          highlight, on_highlight, surface, error, success
    ```
    Pass to any widget via `.palette(&palette)` or derive styles via `Styles::from_palette(&palette)`.
  </Theme-Palette>

  <Hard-Rules>
    - Widget holds appearance config; State holds mutable data. Never mix.
    - Call `sync_options` on SelectState when option list changes after init.
    - Always `set_focused(true)` before first render or cursor/validation won't display.
    - For List, all items must return identical `height()`.
    - Truncate custom ListItem text to `area.width` to prevent buffer overflow.
    - These widgets use `ratatui::widgets::StatefulWidget`, NOT `ratatui_core::widgets` (unlike comfy-tabs).
  </Hard-Rules>
</Ratatui-Cheese>
