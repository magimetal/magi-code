# Psychoscript as a Code Mode runtime: spike results for #961

Date: 6 December 2026. Status: research record. It is not a requirement or a plan.

## Decision

**No-go.** Keep QuickJS (`rquickjs =0.14.0`) as the Code Mode runtime. Look at Psychoscript again when the trigger
conditions in [Follow-ups](#follow-ups) are met.

Psychoscript was faster in 8 of 10 warm workloads. It was 2.4 times faster on JSON and 1.2 times faster on object
transforms. But Code Mode time comes mostly from host tools, not from the interpreter. These gains do not pay for
the losses below:

| Area | QuickJS (production) | Psychoscript 0.2.1 | Effect on Code Mode |
|---|---|---|---|
| Regex backtracking | Stopped at the 1,000 ms limit | Ran 1,554 ms (p50 of 5) with a 1,000 ms limit, then finished | A script can exceed the runtime limit. This breaks the "bound all tool and process work" rule. |
| Language compatibility | Baseline | 46 of 65 cases match; 19 differ | Valid scripts that use `Proxy`, `Reflect`, `eval`, `new` on a plain function, `#private` fields or `Symbol()` fail. |
| Production SDK prelude | Runs unchanged | Fails (`globalThis` is not defined). The adapted prelude cannot hide `__bridge`. | The SDK must be rewritten, and the raw bridge stays visible to scripts. |
| Memory cap | Production: bounded allocator. Harness (`set_memory_limit`): peak RSS 38 MiB at a 32 MiB cap. | Size model, not real allocation. Peak RSS 69 MiB at a 32 MiB cap. | The cap allows about 2.2 times more real memory than its value. |
| Result depth | No limit below the native stack | 32 by default (configurable to 256) | Results nested more than 32 levels deep fail unless the limit is raised. |
| Binary size (stripped, macOS arm64) | +1.2 MB | +6.6 MB without locale, +12.3 MB with locale | The release binary gets larger. |
| New crates | +7 over the harness base | +91 over the harness base. 36 of them are not in magi-code's graph. | More supply-chain surface (`oxc_*`, `regress`, `icu_segmenter`, `tz-rs` and others). |
| `serde_json` | No change | Forces `preserve_order` on the whole crate graph | JSON key order changes in all of magi-code, not only in Code Mode. |
| Maturity | quickjs-ng is established | Crate 0.2.1 published 4 December 2026. Repository created November 2026. Upstream CI runs on Linux only. | High churn. Every upgrade makes saved snapshots invalid. |
| Suspend/resume | Not available | Works and is integrity-checked. Refused during a synchronous host call. | This is the only new capability. Code Mode does not need it today, and the production bridge is synchronous. |

## Scope and safety

- This is a research spike only. Production code is not changed (see [Proof of no production change](#proof-of-no-production-change)).
- All workloads use pure computation, literal data and a deterministic mock bridge with seed 961. The spike has no live
  tool bridge, file reads, network access or credentials.
- Harness: `scripts/code_mode_runtime_spike/`. It is a standalone Cargo project with its own `[workspace]`. It is not
  in the published package.
- Raw measurements: [`code-mode-psychoscript-spike-961.json`](code-mode-psychoscript-spike-961.json). This is the
  complete output of the run in these tables. The earlier full run cited under run-to-run variation is in
  [`code-mode-psychoscript-spike-961-earlier-run.json`](code-mode-psychoscript-spike-961-earlier-run.json).

## Pins and environment

| Item | Value |
|---|---|
| QuickJS | `rquickjs =0.14.0`, `default-features = false`, `features = ["std"]` (same as magi-code). Vendors quickjs-ng 0.16.2. |
| Psychoscript | `psychoscript =0.2.1` (crates.io, MIT), `default-features = false`. Source commit `cd8bc92361c3baa3ad77349757d45553da1d41cc`, path `rust/crates/psychoscript`. Snapshot build ID `0.2.1+03fceec90ed58e7e`. |
| Upstream reviewed | `anomalyco/psychoscript`, tag `v0.14.3`, commit `dbb7cfcb3e9d862e510c9d0ac947886ca7efc3a0`. The 0.2.1 crate source differs from this tag in 16 files. |
| Machine | Apple M5 Pro, 18 logical CPUs, 64 GiB RAM, macOS (Darwin 27.0.0 arm64) |
| Toolchain | rustc 1.99.1, release profile |
| Settings | 5 warmup runs, 30 samples per cell, seed 961, fresh runtime per run (as in production) |

## Upstream review

Psychoscript is a confined language that is close to JavaScript. It has a TypeScript reference implementation (npm)
and a Rust crate that claims parity with it. The crate embeds natively and does not need Node.js.

| Fact | Evidence |
|---|---|
| Age and activity | Repository created 2026-11-13 (git history starts 2026-07-03). 448 commits, 16 contributors, 576 stars, 10 open issues. Tags v0.8.0 to v0.14.3 were released in about 3 weeks. 8 commits landed in the 2 days before this review. |
| Rust crate | Versions 0.1.0-alpha.1 (2026-11-25) to 0.2.1 (2026-12-04). Crate size 658,198 bytes. MSRV 1.99.1 (magi-code declares 1.99.0). |
| npm package | `psychoscript` 0.14.3, 1,425,912 bytes unpacked, needs Node ≥24 or Bun ≥1.4. Not usable here: magi-code ships one native binary. |
| Conformance | TS reference: 19,802 test262 passes, 2,667 skips, 22,469 files kept. test262 runs only on demand. The Rust parity claim was not checked independently. |
| CI | ubuntu-24.04 only. No macOS or Windows CI. |
| Documented limits | Strict mode only. No `eval`, `Function`, `with`, `Proxy`, `Reflect`, `setPrototypeOf`, `__proto__`, `#private`, static blocks, `new` on plain functions, `Symbol()` or `Intl`. Regex backtracking cannot be interrupted. Default source limit 256 KiB. Call depth limit 10,000. Value depth limit 32 (range 1 to 256). Snapshots are tied to the build, and a forged snapshot may panic on resume. The heap cap exists only in Rust and uses a size model. |
| `preserve_order` | 0.2.1 turns on `serde_json/preserve_order` with no option to disable it. Upstream #258 adds a feature gate, but it is not in 0.2.1. magi-code's runtime graph does not use `preserve_order` today. |

## Benchmarks

Run with `code-mode-runtime-spike all --samples 30 --warmup 5`. All times are in milliseconds, n = 30 per cell, and
each engine and workload pair ran in its own child process. `interp` is total time minus mock host time, Rust JSON
marshalling and result conversion. It includes runtime setup, prelude evaluation, parsing and execution.

### Warm runs

| Workload | Engine | Total p50 | Total p95 | Interp p50 | Interp p95 | Host p50 | Marshal p50 | CPU p50 | Peak RSS MiB |
|---|---|---:|---:|---:|---:|---:|---:|---:|---:|
| short_return | quickjs | 0.168 | 0.185 | 0.168 | 0.184 | 0 | 0 | 0.168 | 4.3 |
| short_return | psychoscript | 0.095 | 0.172 | 0.095 | 0.172 | 0 | 0 | 0.096 | 6.6 |
| loop_1e6 | quickjs | 18.664 | 20.930 | 18.657 | 20.914 | 0 | 0 | 18.100 | 4.3 |
| loop_1e6 | psychoscript | 16.435 | 17.752 | 16.434 | 17.751 | 0 | 0 | 15.979 | 6.6 |
| large_transform (20k rows) | quickjs | 24.103 | 27.008 | 24.089 | 26.970 | 0 | 0 | 23.612 | 13.2 |
| large_transform (20k rows) | psychoscript | 20.409 | 20.824 | 20.408 | 20.822 | 0 | 0 | 19.931 | 22.4 |
| json_roundtrip (5 × 0.5 MB) | quickjs | 42.886 | 43.572 | 42.877 | 43.553 | 0 | 0 | 41.874 | 14.2 |
| json_roundtrip (5 × 0.5 MB) | psychoscript | 17.658 | 17.968 | 17.655 | 17.967 | 0 | 0 | 17.210 | 30.6 |
| string_regex (270k chars) | quickjs | 14.295 | 14.773 | 14.281 | 14.753 | 0 | 0 | 13.968 | 15.7 |
| string_regex (270k chars) | psychoscript | 14.957 | 15.614 | 14.954 | 15.613 | 0 | 0 | 14.601 | 40.1 |
| mock_call_x100 | quickjs | 0.529 | 0.834 | 0.361 | 0.600 | 0.100 | 0.068 | 0.529 | 4.4 |
| mock_call_x100 | psychoscript | 0.388 | 0.576 | 0.234 | 0.391 | 0.093 | 0.065 | 0.388 | 7.5 |
| mock_callall_32 | quickjs | 1.062 | 1.566 | 0.732 | 1.083 | 0.258 | 0.064 | 1.063 | 5.7 |
| mock_callall_32 | psychoscript | 0.688 | 1.047 | 0.363 | 0.615 | 0.255 | 0.062 | 0.669 | 8.0 |
| mock_readmany_64 | quickjs | 0.909 | 1.407 | 0.528 | 0.886 | 0.309 | 0.051 | 0.909 | 5.7 |
| mock_readmany_64 | psychoscript | 0.654 | 0.889 | 0.287 | 0.451 | 0.289 | 0.051 | 0.648 | 7.8 |
| mock_large_result (0.75 MB) | quickjs | 6.937 | 7.405 | 4.848 | 5.392 | 1.634 | 0.289 | 6.710 | 16.1 |
| mock_large_result (0.75 MB) | psychoscript | 6.358 | 6.722 | 4.352 | 4.827 | 1.570 | 0.282 | 6.201 | 17.0 |
| mock_latency_20x1ms | quickjs | 25.943 | 26.469 | 0.679 | 1.061 | 25.183 | 0.054 | 0.922 | 4.4 |
| mock_latency_20x1ms | psychoscript | 25.987 | 26.322 | 0.718 | 0.879 | 25.274 | 0.049 | 1.027 | 7.0 |

All workloads gave the same result on both engines.

- Mock-call overhead: (`mock_call_x100` interp − `short_return` interp) / 100 is about 1.9 µs per call for QuickJS
  and 1.4 µs for Psychoscript. One real tool call takes milliseconds, so this difference is too small to matter.
- With 1 ms of simulated host latency per call, total times are within 0.2% of each other. Host waiting is most of
  the time.
- Psychoscript peak RSS was higher in every workload: 1.0 to 2.6 times QuickJS, and up to 40.1 MiB against 15.7 MiB
  for `string_regex`.
- Run-to-run variation: an earlier full run on the same machine measured `json_roundtrip` QuickJS at 65.8 ms and
  `loop_1e6` at 21.3 / 21.9 ms. Absolute numbers changed by up to about 55% between invocations. The engine order did not
  change, except for `loop_1e6`, which had QuickJS slightly faster in the earlier run. Compare cells only within one
  run.

### Cold start

New process per sample, running `return 1 + 1;` once. n = 30. The `none` row is the same binary with no engine run.

| Engine | Process wall p50 | p95 | First run p50 | p95 | Peak RSS MiB p50 |
|---|---:|---:|---:|---:|---:|
| none | 2.618 | 3.358 | 0 | 0 | 2.4 |
| quickjs | 3.117 | 3.762 | 0.362 | 0.568 | 3.7 |
| psychoscript | 3.151 | 3.992 | 0.476 | 0.681 | 5.6 |

## Compatibility matrix

Each script ran through the production function wrapper and SDK prelude. QuickJS used `src/code_mode/engine/sdk.js`
unchanged. Psychoscript used an adapted copy (see [SDK prelude](#sdk-prelude)). 46 of 65 cases matched. The table
lists only the cases that differ; the raw JSON has all 65.

| Area | Case | QuickJS | Psychoscript |
|---|---|---|---|
| core | `#private` fields | `2` | UnsupportedSyntax |
| core | class `static {}` block | `7` | UnsupportedSyntax |
| builtins | `typeof globalThis` | `"object"` | `"undefined"` |
| builtins | `queueMicrotask` / `structuredClone` | function / undefined | undefined / function |
| builtins | `Symbol('x')` | symbol | TypeError: Symbol is not callable |
| builtins | `Symbol.for` | works | TypeError: not a function |
| dynamic | `Proxy` | works | ReferenceError |
| dynamic | `Reflect` | works | ReferenceError |
| dynamic | `eval` | works | ReferenceError |
| dynamic | `new Function(...)` | works | TypeError: not supported |
| dynamic | `Object.setPrototypeOf` | works | TypeError: not a function |
| dynamic | `o.__proto__` | `"object"` | `"undefined"` |
| dynamic | `new` on a plain function | works | TypeError: only classes can be constructed |
| dynamic | `with` statement | SyntaxError | ParseError (both reject it, with different error kinds) |
| result | returned `Map` / `Set` | `{}` / `{}` | `{}` / `[1]` |
| result | object nested 40 levels deep | works | RangeError: maximum depth of 32 |
| result | lone surrogate `'\ud800x'` | conversion error in harness | `"\ufffdx"` (replaced) |
| sdk | `typeof __bridge` after prelude | `"undefined"` (deleted) | `"function"` (cannot delete) |
| raw | top-level `return` without wrapper | SyntaxError | allowed |

These cases matched: destructuring, closures, classes with `super` and getters, generators and iterators, labels,
`for-in` order, optional chaining and nullish assignment, custom errors, frozen-object assignment in strict mode,
accessors, tagged templates, `Map`/`Set`/`WeakMap`, ES2023 array methods, `Object.groupBy`, JSON replacer, reviver
and edge values, named groups and lookbehind in regex, Unicode property escapes, Unicode string operations,
`localeCompare` without ICU, fixed dates, `BigInt`, typed arrays and `DataView`, rejection of a returned promise,
`undefined` and function results, `NaN`/`Infinity`/`-0`, sparse arrays, cycle detection, result key order, `toJSON`,
and every SDK case (`list`, `search`, `describe`, `budget`, `call`, missing intent, `callAll`, `readMany` validation,
frozen `tools`, global reassignment, shadowing). Both engines also lack `Intl` and `setTimeout`.

### SDK prelude

The production prelude fails under Psychoscript with `ReferenceError: Unknown identifier 'globalThis'`. The harness
changes three things (`engines::psycho::adapted_prelude`):

1. It reads `__bridge` directly instead of `globalThis.__bridge`.
2. It removes `delete globalThis.__bridge`. Host globals cannot be deleted, so scripts can still call `__bridge` and
   skip the SDK's JavaScript validation. Production also validates in Rust, so this risk is moderate, but it is a
   change to the defense-in-depth design.
3. It returns the frozen SDK object and binds it with `const tools = ...`, instead of `Object.defineProperty`.

Psychoscript awaits a returned promise natively. The wrapper adds an explicit `instanceof Promise` check to keep the
synchronous-only contract.

## Resources and cancellation

One child process per run, 5 runs, medians.

| Case | Engine | Outcome | Elapsed ms | Cancel latency ms | Peak RSS MiB |
|---|---|---|---:|---:|---:|
| `for(;;){}`, 250 ms limit | quickjs | interrupted | 250.1 | - | 3.7 |
| `for(;;){}`, 250 ms limit | psychoscript | TimeoutExceeded | 250.5 | - | 5.6 |
| Growing array, 32 MiB cap | quickjs | uncatchable null exception (harness limitation) | 62.9 | - | 38.2 |
| Growing array, 32 MiB cap | psychoscript | MemoryLimitExceeded | 11.7 | - | 69.3 |
| `'x'.repeat(64 MiB)` | quickjs | out of memory | 0.3 | - | 3.7 |
| `'x'.repeat(64 MiB)` | psychoscript | RangeError: Invalid string length | 0.5 | - | 5.7 |
| Unbounded recursion | quickjs | Maximum call stack size exceeded | 0.4 | - | 4.2 |
| Unbounded recursion | psychoscript | Maximum call stack size exceeded | 0.8 | - | 7.1 |
| `/^(a+)+$/` on 27 a's + `!`, 1,000 ms limit | quickjs | interrupted | 1000.2 | - | 3.8 |
| `/^(a+)+$/` on 27 a's + `!`, 1,000 ms limit | psychoscript | **finished with `false`; limit not enforced** | 1554.3 | - | 6.0 |
| Pure loop, cancelled at 50 ms | quickjs | interrupted | 55.1 | 0.124 | 3.7 |
| Pure loop, cancelled at 50 ms | psychoscript | future dropped | 54.7 | 0.918 | 5.7 |
| `tools.budget()` loop, cancelled at 50 ms | quickjs | interrupted | 56.5 | 1.667 | 4.2 |
| `tools.budget()` loop, cancelled at 50 ms | psychoscript | future dropped | 54.8 | 0.331 | 21.3 |

- **Cancellation:** Psychoscript has no host-settable interrupt flag like the QuickJS interrupt handler. A host
  function can return `HostValue::Interrupt`, but that only works during a host call: the first attempt, which used
  only that path, ran a pure loop to its 5,000 ms timeout. The documented stop is to drop the run's future. The
  harness polls `execute_async` and drops it when the flag is set. That gives cancel latency below 1 ms. Production
  would need an async driver for this, while the current engine is synchronous.
- **Memory:** `max_heap_bytes` counts a size model of reachable values, not real allocations. Peak RSS reached
  2.2 times the cap. QuickJS in this harness uses `set_memory_limit`; production uses a bounded allocator, so the
  QuickJS memory row shows an rquickjs error message, not production behavior.
- **Regex:** the timeout is not checked during regex backtracking. The run time grows exponentially with input
  length, so a slightly longer input can run for minutes.

## Snapshot lifecycle

Psychoscript only; QuickJS has no suspend or resume. A pure loop was suspended 30 ms after start, serialized,
deserialized, resumed in a fresh runtime and compared with an uninterrupted run. n = 10 per size.

| Retained rows | Snapshot bytes | Suspend p50 | p95 | `to_bytes` p50 | `from_bytes` + resume p50 | Resumed run p50 | Result matches |
|---:|---:|---:|---:|---:|---:|---:|---|
| 0 | 1,655 | 0.596 | 1.067 | 0.005 | 0.072 | 23.833 | yes |
| 1,000 | 92,315 | 2.001 | 2.841 | 0.099 | 0.747 | 24.604 | yes |
| 10,000 | 952,803 | 13.082 | 18.753 | 0.983 | 7.688 | 25.561 | yes |

| Lifecycle check | Result |
|---|---|
| Unmodified snapshot | Resumed with the correct result |
| Changed build ID | Rejected: saved by another build |
| Changed source text | Rejected: source does not match its hash |
| Tampered state | Rejected: state does not match its hash |
| Truncated bytes | Rejected: invalid JSON |
| Different host globals | Rejected: saved with other host globals |
| Suspend during a synchronous host call | Refused while `__bridge` is running. The run then finished normally. |

The snapshot is JSON of about 95 bytes per retained small object. The hashes detect damage, not forgery; upstream
says a forged snapshot may panic on resume. Snapshots work only within one build, so each upgrade makes stored
snapshots invalid. To suspend during a tool call, the bridge must become async and idempotent, and Code Mode would
need a design for durable tool calls. That is a larger change than a runtime swap.

## Distribution and dependencies

| Build (harness, stripped, macOS arm64) | Size | Normal crates |
|---|---:|---:|
| No engine | 566,208 B | 7 |
| QuickJS only | 1,771,608 B (+1.2 MB) | 14 |
| Psychoscript only, no locale | 7,216,280 B (+6.6 MB) | 99 |
| Psychoscript only, with locale | 12,884,688 B (+12.3 MB) | 121 |

- 36 of the 91 crates that Psychoscript adds are not in magi-code's current normal graph of 384 crates. They include
  `oxc_*` (15 crates), `regress`, `icu_segmenter`, `icu_locale_fallback`, `tz-rs`, `unicode-normalization`,
  `textwrap`, `smawk` and `zmij_ecma`. Full list: `cow-utils`, `icu_locale_fallback`, `icu_locale_fallback_data`,
  `icu_segmenter`, `icu_segmenter_data`, `idna_mapping`, `nonmax`, `oxc_allocator`, `oxc_ast`, `oxc_ast_macros`,
  `oxc_ast_visit`, `oxc_data_structures`, `oxc_diagnostics`, `oxc_ecmascript`, `oxc_estree`, `oxc_index`,
  `oxc_parser`, `oxc_regular_expression`, `oxc_semantic`, `oxc_span`, `oxc_str`, `oxc_syntax`, `psychoscript`,
  `regress`, `self_cell`, `seq-macro`, `smawk`, `textwrap`, `tinyvec`, `tz-rs`, `unicode-bidi`, `unicode-id-start`,
  `unicode-joining-type`, `unicode-normalization`, `utf_types`, `zmij_ecma`.
- Method: crate names from `cargo tree -e normal` for the no-engine harness build (7), the Psychoscript-only build
  (98) and magi-code (384). The 91 added crates are Psychoscript-only names that are not in the no-engine build.
- `cargo deny check licenses bans sources`, run with the repository `deny.toml`, passes for the harness graph.
- Cross-compilation: Psychoscript type-checks for `x86_64-unknown-linux-gnu`. Windows targets fail only in harness
  code that uses Unix `getrusage`; the Psychoscript crate type-checked there. Upstream does not test macOS or
  Windows.
- Psychoscript's MSRV is 1.99.1; magi-code declares 1.99.0. Adoption would raise magi-code's MSRV.
- The npm option would need Node ≥24 or Bun ≥1.4 on every user machine. It does not fit a single native binary.

## Remaining unknowns

- Performance on Linux and Windows. Only macOS arm64 was measured.
- Behavior on other regex patterns, and whether upstream will add regex interruption.
- Garbage collection and RSS over long or repeated runs in one process.
- Whether the Rust crate's test262 parity holds. Only the TS reference has published counts.
- `Clock::ThreadCpu` and `slice_ms` were not tested.
- Hardening of snapshot resume against forged input (upstream says a forged snapshot may panic).

## Harness limitations

- The QuickJS adapter copies the production setup (prelude, wrapper, 512 KiB stack, deadline extended during host
  waits, promise rejection, `JSON.stringify` result). It does not copy the bounded allocator, the inner-call and
  result-byte limits, or the error message format.
- RSS is process peak (`getrusage`), so it includes the harness and mock data.
- Interpreter time still includes runtime creation and prelude evaluation.

## Follow-ups

Look at Psychoscript again only when all of these are true:

1. Regex execution is interruptible or bounded by the timeout.
2. A release includes upstream #258, so `preserve_order` is optional.
3. The crate has a stable release (1.0 or a stated compatibility policy) and CI on macOS and Windows.
4. Code Mode has a real need for durable suspend and resume across processes.

To re-check: `cd scripts/code_mode_runtime_spike && cargo build --release --locked && ./target/release/code-mode-runtime-spike all --samples 30 --warmup 5`.
Update the `psychoscript` pin in the harness `Cargo.toml`, then compare the new tables with this record.

## Proof of no production change

- `git diff --stat -- src Cargo.toml Cargo.lock build.rs prompts` is empty on this branch.
- `cargo package --list --locked` lists no `scripts/code_mode_runtime_spike` files.
- The harness reads `src/code_mode/engine/sdk.js` with `include_str!` at build time. It does not change the file.
