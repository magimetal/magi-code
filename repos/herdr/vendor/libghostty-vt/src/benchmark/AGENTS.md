<!--THIS IS A GENERATED FILE - DO NOT MODIFY DIRECTLY, FOR MANUAL ADJUSTMENTS UPDATE `../../../../../../AGENTS_CUSTOM.MD`-->
# vendor/libghostty-vt/src/benchmark KNOWLEDGE BASE

## OVERVIEW
`ghostty-gen` creates synthetic corpora; `ghostty-bench` consumes them. Generation stays outside the measured benchmark step.

## WHERE TO LOOK
| Need | Location | Notes |
|------|----------|-------|
| Build wiring | `src/build/GhosttyBench.zig` | Builds and installs both tools with the benchmark optimization path. |
| Entry points | `src/main_gen.zig`, `src/main_bench.zig` | Separate corpus generation from measurement. |
| Benchmark cases | `src/benchmark/` | Width, grapheme, screen clone, terminal parse/stream, symbols, and OSC cases. |
| CLI/data options | `cli.zig`, `options.zig` | Input paths, flags, and terminal dimensions. |

## DATA AND MEASUREMENT
- Generate data first, then run `ghostty-bench ... --data <path>`; `-` means stdin.
- An omitted data path is an intentional no-op, not an implicit blocking read.
- Never pipe generator output directly into the benchmark for comparisons.
- Reuse the exact corpus, flags, and dimensions across revisions; keep large corpora outside the repository unless required.
- Setup and teardown stay outside the measured step. Preserve intentional allocation/loop behavior.

## WORKFLOW
- Build with `zig build -Demit-bench -Doptimize=ReleaseFast`.
- Use `hyperfine` warmups and repeated runs; compare medians, not one sample.
- Do not run benchmark processes concurrently on the same machine.
- For branch comparisons, build and rename each branch's binary before identical runs.

## ANTI-PATTERNS (THIS PROJECT)
- Do not change corpus, dimensions, flags, or setup timing while claiming a performance comparison.
- Do not simplify a measured case without understanding the metric it isolates.
