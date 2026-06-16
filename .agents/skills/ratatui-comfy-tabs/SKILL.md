---
name: ratatui-comfy-tabs
description: Use when developing, modifying, reviewing, or debugging ratatui-comfy-tabs tab navigation in magi-code. Covers vertical/horizontal tab bars, mouse interaction, reorder, and selection flash for the tui2 redesign.
---

<Ratatui-Comfy-Tabs>
  <Overview>
    ratatui-comfy-tabs (v0.5.9) provides advanced tab-bar navigation for Ratatui 0.30.
    Used in `src/tui2/mod.rs` for the vertical Workspaces/Nexus tab rail.
    Stateful `StatefulWidget` using `ratatui_core::widgets::StatefulWidget` (NOT `ratatui::widgets`).
    Docs: https://docs.rs/ratatui-comfy-tabs/0.5.9/ratatui_comfy_tabs/
    Source: `repos/comfy-tabs/` (example: `examples/demo.rs`)
  </Overview>

  <Dependency>
    ```toml
    ratatui-comfy-tabs = "0.5.9"
    ratatui-core = "0.1.0"  # required: imports use ratatui_core::widgets::StatefulWidget
    ```
    Depends on `ratatui-core = "0.1.0"` and `unicode-width = "0.2"` — both already in magi-code dep tree via ratatui 0.30.
    `ratatui-core` must be a direct dependency because comfy-tabs types resolve through `ratatui_core::` paths.
  </Dependency>

  <Critical-Import-Note>
    Comfy-tabs is a `ratatui_core::widgets::StatefulWidget`, NOT a `ratatui::widgets::StatefulWidget`.
    Must import and render explicitly:
    ```rust
    use ratatui_core::widgets::StatefulWidget;
    StatefulWidget::render(nav, area, frame.buffer_mut(), &mut state);
    ```
    Cheese widgets use `ratatui::widgets::StatefulWidget`. Do NOT mix the two import paths.
  </Critical-Import-Note>

  <Vertical-Label>
    Vertical tabs require pre-processed labels where each character is stacked vertically (newline-separated).
    ```rust
    use ratatui_comfy_tabs::vertical_label;
    let label = vertical_label("Workspaces"); // "W\no\nr\nk\ns\np\na\nc\ne\ns"
    ```
    Pass these stacked strings to `TabNav::new(&labels, selected)`. The widget renders them vertically.
    Store pre-computed `Vec<String>` of vertical labels — do NOT recompute every frame.
  </Vertical-Label>

  <TabNav-Builder>
    `TabNav` is the widget (appearance + config). `TabNavState` holds mutable selection/scroll.

    ```rust
    use ratatui_comfy_tabs::{
        TabNav, TabOrientation, VerticalPosition, tab_border,
    };

    let nav = TabNav::new(&labels, state.selected)
        .orientation(TabOrientation::Vertical)
        .vertical_position(VerticalPosition::Left)
        .style(Style::default().fg(Color::DarkGray).bg(app_bg))
        .highlight_style(Style::default().fg(Color::LightBlue).bg(app_bg))
        .border_style(Style::default().fg(border_color).bg(app_bg))
        .border_set(tab_border::Rnd)     // or tab_border::Sqr
        .mouse_click(true)
        .mouse_wheel(true);
    ```

    Builder methods:
    - `TabNav::new(tabs: &[&str], selected: usize)` — entry
    - `.orientation(TabOrientation::Horizontal | .Vertical)` — default Horizontal
    - `.horizontal_position(HorizontalPosition::Top | .Bottom)`
    - `.vertical_position(VerticalPosition::Left | .Right)`
    - `.style(Style)` — inactive tab text/bg
    - `.highlight_style(Style)` — active tab text/bg
    - `.highlight_bold(bool)` — bold active tab
    - `.border_style(Style)` — border color
    - `.border_set(tab_border::Rnd | tab_border::Sqr)` — rounded or square corners
    - `.indicator(Option<&str>)` — symbol beside active tab, default `▸` horizontal / `None` vertical
    - `.tab_bar_align(TabBarAlign)` — alignment within strip
    - `.margin(TabMargin)` — spacing around tabs
    - `.padding(TabPadding)` — inner tab padding
    - `.overflow(OverflowPolicy::Scroll | .Truncate)` — behavior when tabs exceed space
    - `.scroll_offset(usize)` — manual scroll position for Scroll overflow
    - `.overflow_affordance(bool)` — show `‹`/`›`/`…` markers when clipped
    - `.mouse_click(bool)` — enable click selection (default true)
    - `.mouse_wheel(bool)` — enable wheel cycling (default true)
    - `.tab_widths(&[u16])` — override horizontal tab widths
    - `.tab_heights(&[u16])` — override vertical tab heights
    - `.reorder_policy(TabReorderPolicy::AllPinned | .SomePinned | .None)`
    - `.tab_pinned(&[bool])` — per-tab pin flags for SomePinned
    - `.mouse_reorder(bool)` — enable drag-to-reorder
    - `.reorder_drag_style(Style)` — drag highlight style
    - `.selection_flash(bool)` — enable border flash on selection
    - `.selection_flash_style(Style)` — flash visual style
    - `.all_caps(bool)` — uppercase labels
  </TabNav-Builder>

  <Layout-Helpers>
    Compute rail/strip dimensions BEFORE splitting layout.

    ```rust
    // Vertical: rail width
    let rail_width = nav.vertical_rail_width();
    let [tabs_area, content_area] =
        Layout::horizontal([Constraint::Length(rail_width), Constraint::Fill(1)])
            .areas(body_area);

    // Horizontal: strip height
    let strip_height = nav.horizontal_strip_height();
    let [tabs_area, content_area] =
        Layout::vertical([Constraint::Length(strip_height), Constraint::Fill(1)])
            .areas(body_area);
    ```

    Must call `state.ensure_selected_visible(&nav, area)` before render to clamp scroll offset.
    Hit testing: `nav.tab_index_at(area, scroll_offset, col, row)` → `Option<usize>`.
  </Layout-Helpers>

  <TabNavState>
    Mutable state: selected index, scroll offset, reorder drag, selection flash.

    ```rust
    let mut state = TabNavState::default();
    ```

    Selection methods:
    - `.selected` → usize (public field, read directly)
    - `.select(index, tab_count)` — jump, clamped
    - `.select_direction(TabDirection::Next | .Previous, tab_count)` — no wrap
    - `.select_direction_wrapping(TabDirection::Next | .Previous, tab_count)` — wraps around
    - `.select_direction_visible(direction, nav, area)` / `.select_direction_wrapping_visible(...)` — scroll-aware

    Scroll methods:
    - `.scroll_offset` → usize (public field)
    - `.scroll_prev()` — decrement
    - `.scroll_next(&nav, area)` — increment (respects visible bounds)
    - `.ensure_selected_visible(&nav, area)` — clamp so selected tab is in view

    Mouse methods (call from event handler, not render):
    - `.handle_mouse_click(&nav, area, col, row)` — select tab at position
    - `.handle_mouse_wheel(&nav, strip_area, col, row, TabWheelDirection::Up | .Down)` — cycle tabs
    - `.handle_mouse_reorder_press(&nav, area, col, row)` — start drag
    - `.handle_mouse_reorder_drag(&nav, area, col, row)` — update drag hover
    - `.handle_mouse_reorder_release(&nav)` → `Option<TabReorder>` — commit reorder
    - `.cancel_reorder_drag()` — abort drag

    Selection flash:
    - `.flash_selection(tab_index)` — trigger two-blink border flash
    - `.selection_flash_active()` → bool — true while flashing (use for poll timeout)
    - `.cancel_selection_flash()`

    Reorder drag state:
    - `.reorder_drag` → `Option<TabReorderDrag>` (public field: `source`, `hover`, `armed`)
  </TabNavState>

  <Mouse-Handling-Pattern>
    Mouse events require rebuilding the TabNav to pass to state methods.

    ```rust
    use crossterm::event::{Event, MouseEventKind, MouseButton};

    Event::Mouse(mouse) => {
        let nav = TabNav::new(&labels, state.selected)
            .orientation(TabOrientation::Vertical)
            .vertical_position(VerticalPosition::Left)
            .mouse_click(true)
            .mouse_wheel(true);
        match mouse.kind {
            MouseEventKind::Down(MouseButton::Left) => {
                state.handle_mouse_click(&nav, tab_hit_area, mouse.column, mouse.row);
            }
            MouseEventKind::ScrollDown => {
                state.handle_mouse_wheel(&nav, tab_hit_area, mouse.column, mouse.row,
                    TabWheelDirection::Down);
            }
            MouseEventKind::ScrollUp => {
                state.handle_mouse_wheel(&nav, tab_hit_area, mouse.column, mouse.row,
                    TabWheelDirection::Up);
            }
            _ => {}
        }
    }
    ```

    Store `tab_hit_area: Rect` during draw so mouse handler knows where tabs are.
  </Mouse-Handling-Pattern>

  <Render-Pattern>
    ```rust
    use ratatui_core::widgets::StatefulWidget;

    // Build nav, compute layout, render
    let nav = TabNav::new(&tab_refs, state.selected)
        .orientation(TabOrientation::Vertical)
        .vertical_position(VerticalPosition::Left)
        .style(/* ... */)
        .highlight_style(/* ... */)
        .border_style(/* ... */)
        .border_set(tab_border::Rnd)
        .mouse_click(true)
        .mouse_wheel(true);
    let rail_width = nav.vertical_rail_width();
    let [tabs_area, content_area] =
        Layout::horizontal([Constraint::Length(rail_width), Constraint::Fill(1)])
            .areas(body_area);

    state.ensure_selected_visible(&nav, tabs_area);
    StatefulWidget::render(nav, tabs_area, frame.buffer_mut(), &mut state);
    ```
  </Render-Pattern>

  <No-Hover-State>
    Comfy-tabs has NO built-in visual hover/mouseover styling.
    - `wheel_hover()` checks if pointer is over strip (gates wheel scrolling only)
    - `TabReorderDrag.hover` is drag-reorder drop target index (not visual hover)
    To add hover highlighting: catch `MouseEventKind::Moved`, use `tab_index_at()` to find hovered tab, draw overlay after render.
  </No-Hover-State>

  <Selection-Flash-Timing>
    When `selection_flash_active()` is true, poll with short timeout (~50ms) to animate.
    Otherwise poll can be long (seconds) for efficiency.
    Constants: `SELECTION_FLASH_SEGMENT = 150ms`, `SELECTION_FLASH_TOTAL = 600ms` (four segments = two blinks).
  </Selection-Flash-Timing>

  <Hard-Rules>
    - Uses `ratatui_core::widgets::StatefulWidget` — must import from `ratatui_core`, not `ratatui`.
    - Vertical tabs need `vertical_label()` pre-processing — pass stacked strings, not raw labels.
    - Store pre-computed vertical labels in a `Vec<String>`, reuse across frames.
    - Must rebuild TabNav for mouse handling (state methods take `&TabNav`).
    - Store `tab_hit_area: Rect` during draw for mouse hit testing.
    - Always call `ensure_selected_visible(&nav, area)` before render.
    - No built-in hover state — must implement manually if needed.
    - All items in a vertical rail are flush (no gap between tabs).
  </Hard-Rules>
</Ratatui-Comfy-Tabs>
