//! Workloads. Every script is pure computation over literal data or the deterministic mock bridge.

use std::time::Duration;

pub struct Bench {
    pub name: &'static str,
    pub what: &'static str,
    pub source: &'static str,
    pub latency: Duration,
}

const fn bench(name: &'static str, what: &'static str, source: &'static str) -> Bench {
    Bench {
        name,
        what,
        source,
        latency: Duration::ZERO,
    }
}

pub const BENCHES: &[Bench] = &[
    bench(
        "short_return",
        "smallest script: setup + prelude + wrapper",
        "return 1 + 1;",
    ),
    bench(
        "loop_1e6",
        "tight integer loop",
        "let s = 0; for (let i = 0; i < 1000000; i++) s = (s + i * 7) % 1000003; return s;",
    ),
    bench(
        "large_transform",
        "20k records: build, filter, group, reduce, flatMap, sort",
        r#"let seed = 961; const rnd = () => (seed = (seed * 48271) % 2147483647) / 2147483647;
const rows = [];
for (let i = 0; i < 20000; i++) rows.push({id: i, group: 'g' + Math.floor(rnd() * 50), score: Math.floor(rnd() * 1000), tags: ['a', 'b', 'c'].filter(() => rnd() > 0.5)});
const groups = {};
for (const r of rows.filter(r => r.score > 100)) (groups[r.group] ??= []).push(r);
const summary = Object.entries(groups).map(([k, v]) => ({k, n: v.length, avg: Math.round(v.reduce((a, r) => a + r.score, 0) / v.length), tags: v.flatMap(r => r.tags).length}))
  .sort((a, b) => b.n - a.n || (a.k < b.k ? -1 : 1));
return {count: rows.length, groups: summary.length, top: summary.slice(0, 3)};"#,
    ),
    bench(
        "json_roundtrip",
        "5 x JSON.stringify + JSON.parse of ~0.5 MB with Unicode",
        r#"const data = {items: Array.from({length: 5000}, (_, i) => ({id: i, name: 'item-' + i + '-naïve-日本-🎉', values: [i, i * 2, i / 4], nested: {ok: i % 2 === 0, s: null}}))};
let text = '', total = 0;
for (let k = 0; k < 5; k++) { text = JSON.stringify(data); total += JSON.parse(text).items.length; }
return {chars: text.length, total};"#,
    ),
    bench(
        "string_regex",
        "200k-char string: split, regex replace, match, join",
        r#"const words = ['alpha', 'beta', 'gamma', 'delta', 'café', 'TODO'];
let parts = []; for (let i = 0; i < 30000; i++) parts.push(words[i % 6] + i);
const text = parts.join(' ');
const replaced = text.replace(/([a-z]+)(\d+)/g, (_, w, n) => w.toUpperCase() + ':' + (n % 97));
const todos = (replaced.match(/TODO:\d+/g) || []).length;
return {length: replaced.length, todos, head: replaced.slice(0, 40)};"#,
    ),
    bench(
        "mock_call_x100",
        "100 sequential tools.call('find') round trips",
        "let n = 0; for (let i = 0; i < 100; i++) { const r = tools.call('find', {intent: 'bench', limit: 10, offset: i}); n += r.content.files.length; } return n;",
    ),
    bench(
        "mock_callall_32",
        "one tools.callAll of 32 grep calls (50 lines each)",
        "const calls = []; for (let i = 0; i < 32; i++) calls.push({name: 'grep', args: {intent: 'bench', pattern: 'p' + i, limit: 50}}); const r = tools.callAll(calls); return r.reduce((n, x) => n + x.content.text.split('\\n').length, 0);",
    ),
    bench(
        "mock_readmany_64",
        "tools.readMany of 64 paths (8 read calls, 2 KiB each)",
        "const paths = []; for (let i = 0; i < 64; i++) paths.push('src/file' + i + '.rs'); const r = tools.readMany({paths, intent: 'bench'}); return {outcome: r.content.outcome, files: r.content.files.length, chars: r.content.files.reduce((n, f) => n + f.text.length, 0)};",
    ),
    bench(
        "mock_large_result",
        "one grep result of 10k lines (~0.75 MB) parsed and scanned",
        "const r = tools.call('grep', {intent: 'bench', pattern: 'x', limit: 10000}); const lines = r.content.text.split('\\n'); return {lines: lines.length, todo: lines.filter(l => l.includes('TODO')).length};",
    ),
    Bench {
        name: "mock_latency_20x1ms",
        what: "20 tools.call with 1 ms simulated host latency each",
        source: "let n = 0; for (let i = 0; i < 20; i++) n += tools.call('find', {intent: 'bench', limit: 5, offset: i}).content.files.length; return n;",
        latency: Duration::from_millis(1),
    },
];

pub struct Compat {
    pub area: &'static str,
    pub name: &'static str,
    pub source: &'static str,
    /// Run without the prelude and function wrapper.
    pub raw: bool,
}

const fn case(area: &'static str, name: &'static str, source: &'static str) -> Compat {
    Compat {
        area,
        name,
        source,
        raw: false,
    }
}

pub const COMPAT: &[Compat] = &[
    case(
        "core",
        "numbers_strings",
        "return [1 + 2, 'a'.padStart(3, '-'), (0.1 + 0.2).toFixed(2), 2 ** 53 + 1, parseInt('0x1f'), `t${1}`];",
    ),
    case(
        "core",
        "destructuring_spread_rest",
        "const {a, ...rest} = {a: 1, b: 2, c: 3}; const [x, , y = 9] = [1, 2]; const f = (p, ...q) => q.length; return [a, rest, x, y, f(1, 2, 3), {...rest, d: 4}];",
    ),
    case(
        "core",
        "closures_this_arguments",
        "function f() { return [typeof this, arguments.length]; } const counter = (() => { let n = 0; return () => ++n; })(); counter(); return [f(1, 2), counter()];",
    ),
    case(
        "core",
        "classes_inheritance_getters",
        "class A { constructor(x) { this.x = x; } get double() { return this.x * 2; } static make() { return new this(3); } } class B extends A { get double() { return super.double + 1; } } return [B.make().double, new B(1) instanceof A];",
    ),
    case(
        "core",
        "private_fields",
        "class C { #v = 1; inc() { return ++this.#v; } } return new C().inc();",
    ),
    case(
        "core",
        "static_block",
        "class C { static n; static { C.n = 7; } } return C.n;",
    ),
    case(
        "core",
        "generators_iterators",
        "function* g() { yield 1; yield* [2, 3]; } const it = {[Symbol.iterator]: () => ({i: 0, next() { return {done: this.i > 2, value: this.i++}; }})}; return [[...g()], [...it]];",
    ),
    case(
        "core",
        "labels_switch_forin",
        "const out = []; outer: for (let i = 0; i < 3; i++) { for (let j = 0; j < 3; j++) { if (j === 1) continue outer; if (i === 2) break outer; out.push(i + ':' + j); } } const keys = []; for (const k in {b: 1, a: 2, 1: 3}) keys.push(k); switch (2) { case 1: out.push('one'); break; case 2: out.push('two'); } return [out, keys];",
    ),
    case(
        "core",
        "optional_nullish_logical_assign",
        "const o = {a: null}; o.a ??= 5; o.b ||= 6; o.c &&= 7; return [o, o?.x?.y, o.x ?? 'd', o.m?.()];",
    ),
    case(
        "core",
        "exceptions_custom_errors",
        "class E extends Error { constructor(m) { super(m); this.name = 'E'; } } try { throw new E('boom'); } catch (e) { return [e.name, e.message, e instanceof Error, String(e)]; } finally { }",
    ),
    case(
        "core",
        "uncaught_error",
        "throw new RangeError('expected failure');",
    ),
    case(
        "core",
        "strict_frozen_assignment",
        "const o = Object.freeze({a: 1}); try { o.a = 2; return 'no throw'; } catch (e) { return e.constructor.name; }",
    ),
    case(
        "core",
        "define_property_accessors",
        "const o = {}; Object.defineProperty(o, 'v', {get() { return 42; }, enumerable: false}); return [o.v, Object.keys(o), JSON.stringify(o)];",
    ),
    case(
        "core",
        "tagged_template_raw",
        "const tag = (s, ...v) => s.raw.join('|') + v.join(','); return [tag`a${1}b\\n${2}`, String.raw`x\\y`];",
    ),
    case(
        "builtins",
        "map_set_weakmap",
        "const m = new Map([[1, 'a']]); m.set('k', 2); const s = new Set([1, 1, 2]); const w = new WeakMap(); const key = {}; w.set(key, 3); return [[...m], [...s], w.get(key), m.size];",
    ),
    case(
        "builtins",
        "array_es2023",
        "const a = [3, 1, 2]; return [a.toSorted(), a, a.at(-1), a.findLast(x => x > 1), [[1], [2, [3]]].flat(Infinity), a.with(0, 9), Array.from({length: 3}, (_, i) => i * i)];",
    ),
    case(
        "builtins",
        "object_groupby_es2024",
        "return Object.groupBy([1, 2, 3, 4], x => x % 2 ? 'odd' : 'even');",
    ),
    case(
        "builtins",
        "object_statics",
        "const o = {b: 2, a: 1}; return [Object.entries(o), Object.fromEntries([['x', 1]]), Object.assign({}, o), Object.getOwnPropertyNames(o), Object.isFrozen(Object.freeze({}))];",
    ),
    case(
        "builtins",
        "json_replacer_reviver_indent",
        "const t = JSON.stringify({a: 1, b: [1, 2], d: new Date(0)}, (k, v) => k === 'a' ? undefined : v, 2); return [t, JSON.parse('{\"x\":1,\"y\":2}', (k, v) => typeof v === 'number' ? v * 10 : v)];",
    ),
    case(
        "builtins",
        "json_edge_values",
        "return [JSON.stringify({u: undefined, f() {}, n: NaN, i: -Infinity, z: -0}), JSON.stringify('\\u2028\\ud800'), JSON.parse('[1e400]')];",
    ),
    case(
        "builtins",
        "regexp_features",
        "const m = /(?<y>\\d{4})-(?<m>\\d{2})/u.exec('on 2026-12'); const sticky = /a/y; sticky.lastIndex = 1; return [m.groups.y, 'aXbX'.replaceAll('X', '-'), /(?<=\\$)\\d+/.exec('cost $42')[0], sticky.test('ba'), [...'a1b2'.matchAll(/\\d/g)].map(x => x[0]), /\\p{L}+/u.exec('123 café')[0]];",
    ),
    case(
        "builtins",
        "unicode_strings",
        "const s = '🎉naïve'; return [s.length, [...s].length, s.codePointAt(0), 'e\\u0301'.normalize('NFC').length, 'ß'.toUpperCase(), s.at(-1), 'İ'.toLowerCase().length];",
    ),
    case(
        "builtins",
        "locale_compare_sort",
        "return [['b', 'a', 'é', 'z'].sort((x, y) => x.localeCompare(y)), (1234.5).toLocaleString()];",
    ),
    case(
        "builtins",
        "date_fixed",
        "const d = new Date(Date.UTC(2026, 11, 6, 12, 30)); return [d.toISOString(), d.getUTCDay(), new Date(0).getTime(), typeof Date.now(), isNaN(new Date('nope'))];",
    ),
    case(
        "builtins",
        "bigint",
        "return [(2n ** 64n).toString(), typeof 1n, BigInt.asUintN(8, 257n).toString()];",
    ),
    case(
        "builtins",
        "typed_arrays_dataview",
        "const b = new ArrayBuffer(8); const v = new DataView(b); v.setUint32(0, 0xdeadbeef); const u = new Uint8Array(b); return [Array.from(u.slice(0, 4)), new Float64Array([1.5])[0], u.byteLength];",
    ),
    case(
        "builtins",
        "math_random_shape",
        "const r = Math.random(); return [r >= 0 && r < 1, Math.max(...[1, 5, 3]), Math.hypot(3, 4), Math.trunc(-1.5)];",
    ),
    case(
        "builtins",
        "intl_number_format",
        "return new Intl.NumberFormat('en-US').format(1234.5);",
    ),
    case(
        "builtins",
        "timers_absent",
        "return [typeof setTimeout, typeof queueMicrotask, typeof structuredClone];",
    ),
    case("builtins", "global_this", "return typeof globalThis;"),
    case(
        "builtins",
        "symbol_constructor",
        "const s = Symbol('x'); return [typeof s, s.description];",
    ),
    case(
        "builtins",
        "symbol_for_well_known",
        "return [typeof Symbol.iterator, Symbol.for('k') === Symbol.for('k')];",
    ),
    case(
        "dynamic",
        "proxy",
        "const p = new Proxy({}, {get: (_, k) => k + '!'}); return p.hi;",
    ),
    case(
        "dynamic",
        "reflect",
        "return Reflect.ownKeys({a: 1, [Symbol.iterator]: 0}).length;",
    ),
    case("dynamic", "eval", "return eval('1 + 1');"),
    case(
        "dynamic",
        "function_constructor",
        "return new Function('a', 'return a * 2')(4);",
    ),
    case(
        "dynamic",
        "set_prototype_of",
        "const o = Object.setPrototypeOf({}, {hi: 1}); return o.hi;",
    ),
    case(
        "dynamic",
        "proto_accessor",
        "const o = {}; return Object.getPrototypeOf(o) === Object.prototype && typeof o.__proto__;",
    ),
    case(
        "dynamic",
        "new_plain_function",
        "function P(x) { this.x = x; } return new P(5).x;",
    ),
    case(
        "dynamic",
        "with_statement_sloppy",
        "with ({a: 1}) { return a; }",
    ),
    case(
        "async",
        "async_inside_sync",
        "async function f() { return 1; } const p = f(); return [p instanceof Promise, typeof p.then];",
    ),
    case(
        "async",
        "returned_promise_rejected",
        "return Promise.resolve(1);",
    ),
    case(
        "async",
        "async_iife_returned",
        "return (async () => { await null; return 2; })();",
    ),
    case("result", "result_undefined", "return undefined;"),
    case("result", "result_function", "return () => 1;"),
    case(
        "result",
        "result_map_set",
        "return [new Map([[1, 2]]), new Set([1])];",
    ),
    case(
        "result",
        "result_nan_infinity_negzero",
        "return [NaN, Infinity, -0];",
    ),
    case(
        "result",
        "result_sparse_array",
        "const a = [1]; a[3] = 4; return a;",
    ),
    case(
        "result",
        "result_depth_31",
        "let v = 1; for (let i = 0; i < 31; i++) v = [v]; return v;",
    ),
    case(
        "result",
        "result_depth_40",
        "let v = 1; for (let i = 0; i < 40; i++) v = {v}; return v;",
    ),
    case("result", "result_cycle", "const o = {}; o.o = o; return o;"),
    case(
        "result",
        "result_key_order",
        "return {b: 1, a: 2, 10: 3, 2: 4, z: {y: 1, x: 2}};",
    ),
    case("result", "result_lone_surrogate", "return '\\ud800x';"),
    case(
        "result",
        "result_to_json_hook",
        "return {toJSON() { return 'custom'; }};",
    ),
    case(
        "sdk",
        "sdk_list_describe_budget",
        "return [tools.list().length, tools.describe('read').name, tools.budget().inner_calls.limit, tools.search('re').length];",
    ),
    case(
        "sdk",
        "sdk_call_and_missing_intent",
        "return [tools.call('find', {intent: 'x', limit: 2}).content.files.length, tools.call('find', {limit: 2}).error.code];",
    ),
    case(
        "sdk",
        "sdk_callall",
        "return tools.callAll([{name: 'find', args: {intent: 'a', limit: 1}}, {name: 'nope', args: {intent: 'b'}}]).map(r => r.success);",
    ),
    case(
        "sdk",
        "sdk_readmany_validation",
        "try { tools.readMany({paths: ['a'], intent: ' '}); } catch (e) { return [e.name, e.message, tools.readMany({paths: ['a', 'b'], intent: 'r'}).content.outcome]; }",
    ),
    case(
        "sdk",
        "sdk_frozen",
        "try { tools.call = null; return 'mutated'; } catch (e) { return [e.name, Object.isFrozen(tools)]; }",
    ),
    case(
        "sdk",
        "sdk_reassign_global",
        "try { tools = 1; return 'reassigned'; } catch (e) { return e.name; }",
    ),
    case("sdk", "sdk_bridge_hidden", "return typeof __bridge;"),
    case("sdk", "sdk_shadow_tools", "const tools = 5; return tools;"),
    Compat {
        area: "raw",
        name: "raw_top_level_return",
        source: "return 1;",
        raw: true,
    },
    Compat {
        area: "raw",
        name: "raw_completion_value",
        source: "1 + 1",
        raw: true,
    },
    Compat {
        area: "raw",
        name: "raw_sloppy_mode",
        source: "x = 5; typeof x",
        raw: true,
    },
];

pub struct Resource {
    pub name: &'static str,
    pub what: &'static str,
    pub source: &'static str,
    pub timeout_ms: u64,
    /// Set the cancellation flag this many milliseconds after start.
    pub cancel_after_ms: Option<u64>,
}

pub const RESOURCES: &[Resource] = &[
    Resource {
        name: "timeout_pure_loop",
        what: "for(;;){} with a 250 ms limit",
        source: "for (;;) {}",
        timeout_ms: 250,
        cancel_after_ms: None,
    },
    Resource {
        name: "memory_growth",
        what: "unbounded array of 1 KiB strings, 32 MiB limit",
        source: "const a = []; for (;;) a.push('x'.repeat(1024) + a.length);",
        timeout_ms: 20_000,
        cancel_after_ms: None,
    },
    Resource {
        name: "single_large_alloc",
        what: "'x'.repeat(64 MiB), 32 MiB limit",
        source: "return 'x'.repeat(1 << 26).length;",
        timeout_ms: 20_000,
        cancel_after_ms: None,
    },
    Resource {
        name: "deep_recursion",
        what: "unbounded recursion",
        source: "function f(n) { return f(n + 1) + 1; } return f(0);",
        timeout_ms: 20_000,
        cancel_after_ms: None,
    },
    Resource {
        name: "regex_backtracking",
        what: "/^(a+)+$/ on 27 a's + '!', 1000 ms limit",
        source: "return /^(a+)+$/.test('a'.repeat(27) + '!');",
        timeout_ms: 1000,
        cancel_after_ms: None,
    },
    Resource {
        name: "cancel_pure_loop",
        what: "for(;;){} cancelled at 50 ms (5 s limit)",
        source: "for (;;) {}",
        timeout_ms: 5000,
        cancel_after_ms: Some(50),
    },
    Resource {
        name: "cancel_host_loop",
        what: "for(;;) tools.budget() cancelled at 50 ms",
        source: "for (;;) tools.budget();",
        timeout_ms: 5000,
        cancel_after_ms: Some(50),
    },
];

/// Program the snapshot evaluation suspends mid-loop; `KEEP` is replaced with the retained row count.
pub const SNAPSHOT_PROGRAM: &str =
    "const keep = Array.from({length: KEEP}, (_, i) => ({id: i, text: 'row ' + i + ' café'}));
let s = 0; for (let i = 0; i < 4000000; i++) s = (s + i * 7) % 1000003;
return {n: keep.length, s, last: keep.length ? keep[keep.length - 1].text : null};";
