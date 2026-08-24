<!--THIS IS A GENERATED FILE - DO NOT MODIFY DIRECTLY, FOR MANUAL ADJUSTMENTS UPDATE `../../../AGENTS_CUSTOM.MD`-->
# ratatui-widgets/canvas

Read [`../../AGENTS.md`](../../AGENTS.md) first.

## OVERVIEW
Canvas maps a floating-point world coordinate system into terminal cells and paints `Shape`s
through a marker-specific grid. It supports layers, labels, custom shapes, and world-map data.

## STRUCTURE
- `../canvas.rs`: `Canvas`, `Context`, `Painter`, `Shape`, grids, layers, and rendering.
- `circle.rs`, `line.rs`, `points.rs`, `rectangle.rs`: primitive shapes and clipping/rasterization.
- `map.rs`: low/high-resolution world map shape and resolution selection.
- `world.rs`: static world coordinate datasets; keep data-only changes isolated.

## WHERE TO LOOK
| Concern | Location |
|---------|----------|
| World-to-grid conversion | `../canvas.rs`, `Painter::get_point` |
| Shape contract | `Shape::draw` and `Painter` in `../canvas.rs` |
| Marker resolution | `Context::marker_to_grid` and core `symbols::Marker` |
| Layer and label composition | `Context::layer`, `Context::print`, `Canvas` rendering |
| Rendered regressions | inline canvas tests and `../../../ratatui/tests/widgets_canvas.rs` |

## COORDINATE MODEL
- Canvas bounds are `[left, right]` and `[bottom, top]`; world origin is lower-left. Grid origin is
  top-left, so `Painter::get_point` reverses the y axis, clips out-of-bounds points, and rounds to
  the nearest grid cell.
- `Context` dimensions are terminal columns/rows, not pseudo-pixel resolution. Braille and Octant
  grids are 2x4; Quadrant is 2x2; Sextant is 2x3; HalfBlock is 1x2; CharGrid/custom markers are 1x1.
- Shapes draw only through `Painter`; lines clip to world bounds before Bresenham grid rasterization.
  `Context::layer` saves the current grid and later layers override only values they provide.
- `Context::print` labels are projected using the same bounds but rendered after layers, always on top.

## ANTI-PATTERNS
- Do not confuse world coordinates, pseudo-pixel coordinates, and terminal-cell indices.
- Do not index private grids or bypass `Painter` bounds conversion from a shape.
- Do not change marker resolution, y-axis mapping, layer precedence, or label placement without
  rendered buffer coverage.
- Do not reformat or casually edit the static `world.rs` datasets.
