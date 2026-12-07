//! Two Code Mode engines behind one shape. QuickJS mirrors `src/code_mode/engine.rs` (production prelude, function
//! wrapper, 512 KiB native stack, interrupt deadline extended by host time, promise rejection, `JSON.stringify`
//! result). Psychoscript runs the same scripts through an adapted prelude, because it has no `globalThis`.

use crate::mock;
use serde_json::{Value, json};
use std::sync::{
    Arc,
    atomic::{AtomicBool, AtomicU64, Ordering},
};
use std::time::{Duration, Instant};

/// Production prelude, read from the magi-code source tree so the spike tests the exact bytes production evaluates.
pub const SDK_PRELUDE: &str = include_str!("../../../src/code_mode/engine/sdk.js");
/// `crate::tools::FILE_READ_MAX_FILES` and `code_mode::limits::MAX_CALL_ALL_ENTRIES` in production.
pub const READ_BATCH_SIZE: usize = 8;
pub const MAX_BATCH_CALLS: usize = 32;
pub const SYNC_REQUIRED: &str = "Code Mode requires synchronous JavaScript";

#[derive(Clone)]
pub struct RunConfig {
    pub timeout_ms: u64,
    pub memory_bytes: usize,
    pub latency: Duration,
    pub cancel: Option<Arc<AtomicBool>>,
}

impl Default for RunConfig {
    fn default() -> Self {
        // Production defaults: 60 s JavaScript time, 32 MiB memory.
        Self {
            timeout_ms: 60_000,
            memory_bytes: 32 << 20,
            latency: Duration::ZERO,
            cancel: None,
        }
    }
}

#[derive(Default)]
pub struct BridgeStats {
    calls: AtomicU64,
    host_ns: AtomicU64,
    marshal_ns: AtomicU64,
}

impl BridgeStats {
    /// Runs one mock bridge request. Host time is the mock handler plus simulated latency; marshal time is the rest of
    /// the Rust side of the call (argument JSON parse and response JSON serialization).
    fn call(&self, operation: &str, name: &str, arguments: &str, latency: Duration) -> String {
        let began = Instant::now();
        let (response, host_ns) = mock::bridge(operation, name, arguments, latency);
        let total = began.elapsed().as_nanos() as u64;
        self.calls.fetch_add(1, Ordering::Relaxed);
        self.host_ns.fetch_add(host_ns, Ordering::Relaxed);
        self.marshal_ns
            .fetch_add(total.saturating_sub(host_ns), Ordering::Relaxed);
        response
    }
}

#[derive(Clone, Debug)]
pub enum Outcome {
    Ok(Value),
    Err { kind: &'static str, message: String },
}

#[derive(Clone, Debug)]
pub struct Measured {
    pub outcome: Outcome,
    pub total_ns: u64,
    pub host_ns: u64,
    pub marshal_ns: u64,
    pub result_ns: u64,
    pub cpu_us: u64,
    pub bridge_calls: u64,
}

impl Measured {
    /// Engine time: setup, parse, execution and in-engine JSON work; host latency, Rust marshalling and result
    /// conversion removed.
    pub fn interpreter_ns(&self) -> u64 {
        self.total_ns
            .saturating_sub(self.host_ns + self.marshal_ns + self.result_ns)
    }

    pub fn to_json(&self) -> Value {
        let outcome = match &self.outcome {
            Outcome::Ok(value) => json!({"ok": true, "value": value}),
            Outcome::Err { kind, message } => {
                json!({"ok": false, "kind": kind, "message": message})
            }
        };
        json!({
            "outcome": outcome, "total_ns": self.total_ns, "interpreter_ns": self.interpreter_ns(),
            "host_ns": self.host_ns, "marshal_ns": self.marshal_ns, "result_ns": self.result_ns,
            "cpu_us": self.cpu_us, "bridge_calls": self.bridge_calls
        })
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Engine {
    QuickJs,
    Psychoscript,
}

impl Engine {
    pub fn all() -> Vec<Engine> {
        let mut engines = Vec::new();
        if cfg!(feature = "quickjs") {
            engines.push(Engine::QuickJs);
        }
        if cfg!(feature = "psychoscript") {
            engines.push(Engine::Psychoscript);
        }
        engines
    }

    pub fn name(self) -> &'static str {
        match self {
            Engine::QuickJs => "quickjs",
            Engine::Psychoscript => "psychoscript",
        }
    }

    pub fn parse(name: &str) -> Option<Engine> {
        Engine::all()
            .into_iter()
            .find(|engine| engine.name() == name)
    }

    pub fn run(self, source: &str, config: &RunConfig) -> Measured {
        let stats = Arc::new(BridgeStats::default());
        let cpu_before = cpu_us();
        let began = Instant::now();
        let (outcome, result_ns) = match self {
            #[cfg(feature = "quickjs")]
            Engine::QuickJs => quickjs::run(source, config, &stats),
            #[cfg(feature = "psychoscript")]
            Engine::Psychoscript => psycho::run(&psycho::wrap(source), config, &stats),
            #[allow(unreachable_patterns)]
            _ => unreachable!("engine feature disabled"),
        };
        Measured {
            outcome,
            total_ns: began.elapsed().as_nanos() as u64,
            host_ns: stats.host_ns.load(Ordering::Relaxed),
            marshal_ns: stats.marshal_ns.load(Ordering::Relaxed),
            result_ns,
            cpu_us: cpu_us().saturating_sub(cpu_before),
            bridge_calls: stats.calls.load(Ordering::Relaxed),
        }
    }

    /// Runs source exactly as given, without the prelude or wrapper. Used for compatibility probes of raw syntax.
    pub fn run_raw(self, source: &str, config: &RunConfig) -> Outcome {
        let stats = Arc::new(BridgeStats::default());
        match self {
            #[cfg(feature = "quickjs")]
            Engine::QuickJs => quickjs::run_raw(source, config, &stats),
            #[cfg(feature = "psychoscript")]
            Engine::Psychoscript => psycho::run(source, config, &stats).0,
            #[allow(unreachable_patterns)]
            _ => unreachable!("engine feature disabled"),
        }
    }
}

/// Process user plus system CPU time, in microseconds.
pub fn cpu_us() -> u64 {
    // SAFETY: getrusage writes into a zeroed rusage owned by this frame.
    let usage = unsafe {
        let mut usage: libc::rusage = std::mem::zeroed();
        libc::getrusage(libc::RUSAGE_SELF, &mut usage);
        usage
    };
    let micros = |time: libc::timeval| time.tv_sec as u64 * 1_000_000 + time.tv_usec as u64;
    micros(usage.ru_utime) + micros(usage.ru_stime)
}

fn classify(message: &str) -> &'static str {
    let lower = message.to_lowercase();
    if lower.contains("requires synchronous") {
        "sync_required"
    } else if lower.contains("out of memory") {
        "memory"
    } else if lower.contains("stack overflow") || lower.contains("call stack") {
        "stack"
    } else if message.starts_with("SyntaxError") {
        "parse"
    } else {
        "error"
    }
}

fn shorten(message: &str) -> String {
    message
        .lines()
        .next()
        .unwrap_or("")
        .chars()
        .take(240)
        .collect()
}

#[cfg(feature = "quickjs")]
mod quickjs {
    use super::*;
    use rquickjs::{CatchResultExt, Context, Function, Runtime, Value as JsValue};
    use std::cell::Cell;
    use std::rc::Rc;

    pub fn run(source: &str, config: &RunConfig, stats: &Arc<BridgeStats>) -> (Outcome, u64) {
        let prelude = format!("({SDK_PRELUDE})({READ_BATCH_SIZE}, {MAX_BATCH_CALLS})");
        let wrapped = format!("(function() {{ 'use strict';\n{source}\n}})()");
        execute(Some(&prelude), &wrapped, true, config, stats)
    }

    pub fn run_raw(source: &str, config: &RunConfig, stats: &Arc<BridgeStats>) -> Outcome {
        execute(None, source, false, config, stats).0
    }

    fn execute(
        prelude: Option<&str>,
        source: &str,
        reject_promise: bool,
        config: &RunConfig,
        stats: &Arc<BridgeStats>,
    ) -> (Outcome, u64) {
        let failure = |message: String| Outcome::Err {
            kind: classify(&message),
            message: shorten(&message),
        };
        let Ok(runtime) = Runtime::new() else {
            return (failure("runtime creation failed".into()), 0);
        };
        // Production meters every allocation through a bounded allocator; the QuickJS limit is the closest stock knob.
        runtime.set_memory_limit(config.memory_bytes);
        runtime.set_max_stack_size(512 * 1024);
        let deadline = Rc::new(Cell::new(
            Instant::now() + Duration::from_millis(config.timeout_ms),
        ));
        let stopped: Rc<Cell<Option<&'static str>>> = Rc::new(Cell::new(None));
        let (handler_deadline, handler_stopped, cancel) =
            (deadline.clone(), stopped.clone(), config.cancel.clone());
        runtime.set_interrupt_handler(Some(Box::new(move || {
            if cancel
                .as_ref()
                .is_some_and(|flag| flag.load(Ordering::SeqCst))
            {
                handler_stopped.set(Some("cancelled"));
            } else if Instant::now() >= handler_deadline.get() {
                handler_stopped.set(Some("timeout"));
            }
            handler_stopped.get().is_some()
        })));
        let Ok(context) = Context::full(&runtime) else {
            return (failure("context creation failed".into()), 0);
        };
        let mut result_ns = 0;
        let outcome = context.with(|ctx| {
            let (bridge_stats, latency, bridge_deadline) =
                (stats.clone(), config.latency, deadline.clone());
            let bridge = Function::new(
                ctx.clone(),
                move |operation: String, name: String, arguments: String| {
                    let waiting = Instant::now();
                    let response = bridge_stats.call(&operation, &name, &arguments, latency);
                    // Host waiting spends no JavaScript time, as in production.
                    bridge_deadline.set(bridge_deadline.get() + waiting.elapsed());
                    response
                },
            );
            let setup = bridge
                .and_then(|bridge| ctx.globals().set("__bridge", bridge))
                .catch(&ctx)
                .map_err(|error| error.to_string())
                .and_then(|()| match prelude {
                    Some(prelude) => ctx
                        .eval::<(), _>(prelude)
                        .catch(&ctx)
                        .map_err(|error| error.to_string()),
                    None => Ok(()),
                });
            if let Err(message) = setup {
                return failure(format!("prelude: {message}"));
            }
            let value = match ctx.eval::<JsValue, _>(source).catch(&ctx) {
                Ok(value) => value,
                Err(error) => {
                    return match stopped.get() {
                        Some(kind) => Outcome::Err {
                            kind,
                            message: shorten(&error.to_string()),
                        },
                        None => failure(error.to_string()),
                    };
                }
            };
            if reject_promise && value.is_promise() {
                return failure(SYNC_REQUIRED.into());
            }
            let converting = Instant::now();
            let text = ctx
                .json_stringify(value)
                .catch(&ctx)
                .map_err(|error| error.to_string())
                .and_then(|text| {
                    text.map(|text| text.to_string().map_err(|error| error.to_string()))
                        .transpose()
                });
            let outcome = match text {
                Ok(Some(text)) => serde_json::from_str(&text)
                    .map_or_else(|error| failure(error.to_string()), Outcome::Ok),
                Ok(None) => Outcome::Ok(Value::Null),
                Err(message) => failure(message),
            };
            result_ns = converting.elapsed().as_nanos() as u64;
            outcome
        });
        (outcome, result_ns)
    }
}

#[cfg(feature = "psychoscript")]
pub mod psycho {
    use super::*;
    use psychoscript::{DiagnosticKind, HostFunction, HostResult, HostValue, Limits, Runtime};

    /// The production prelude with its three `globalThis` uses rewritten, since Psychoscript has no `globalThis`:
    /// read `__bridge` directly, skip the `delete`, and return the frozen SDK instead of defining a global.
    pub fn adapted_prelude() -> String {
        let replacements = [
            (
                "const nativeBridge = globalThis.__bridge;",
                "const nativeBridge = __bridge;",
            ),
            ("    delete globalThis.__bridge;\n", ""),
            (
                "Object.defineProperty(globalThis, 'tools', {value: Object.freeze({",
                "return Object.freeze({",
            ),
            ("    }), writable: false, configurable: false});", "    });"),
        ];
        replacements
            .iter()
            .fold(SDK_PRELUDE.to_owned(), |text, (from, to)| {
                assert!(
                    text.contains(from),
                    "production prelude changed; update the adaptation for {from:?}"
                );
                text.replacen(from, to, 1)
            })
    }

    /// Same function wrapper as production, plus an explicit promise check: Psychoscript awaits a returned promise
    /// natively, while the Code Mode contract rejects it.
    pub fn wrap(source: &str) -> String {
        format!(
            "const tools = ({})({READ_BATCH_SIZE}, {MAX_BATCH_CALLS});\nconst __result = (function() {{ 'use strict';\n{source}\n}})();\nif (__result instanceof Promise) throw new TypeError('{SYNC_REQUIRED}');\nreturn __result;",
            adapted_prelude()
        )
    }

    pub fn limits(config: &RunConfig) -> Limits {
        Limits {
            timeout_ms: Some(config.timeout_ms),
            max_heap_bytes: Some(config.memory_bytes as u64),
            ..Limits::default()
        }
    }

    pub fn runtime(config: &RunConfig, stats: &Arc<BridgeStats>) -> Runtime {
        let (stats, latency, cancel) = (stats.clone(), config.latency, config.cancel.clone());
        Runtime::make()
            .globals(move |_| {
                let (stats, cancel) = (stats.clone(), cancel.clone());
                let bridge = HostFunction::new(
                    move |arguments: Vec<HostValue>, _: &psychoscript::Call| -> HostResult {
                        // The only cooperative stop point a host gets during a run: one of its own calls.
                        if cancel
                            .as_ref()
                            .is_some_and(|flag| flag.load(Ordering::SeqCst))
                        {
                            return Err(HostValue::Interrupt);
                        }
                        let text = |index: usize| {
                            arguments
                                .get(index)
                                .and_then(HostValue::as_str)
                                .unwrap_or("")
                                .to_owned()
                        };
                        Ok(HostValue::from(stats.call(
                            &text(0),
                            &text(1),
                            &text(2),
                            latency,
                        )))
                    },
                );
                [("__bridge", HostValue::from(bridge))]
            })
            .limits(limits(config))
    }

    pub fn run(code: &str, config: &RunConfig, stats: &Arc<BridgeStats>) -> (Outcome, u64) {
        let runtime = runtime(config, stats);
        let outcome = match &config.cancel {
            None => runtime.execute(code),
            Some(cancel) => match run_until_cancelled(&runtime, code, cancel) {
                Some(outcome) => outcome,
                None => {
                    return (
                        Outcome::Err {
                            kind: "cancelled",
                            message: "future dropped after cancel".into(),
                        },
                        0,
                    );
                }
            },
        };
        let converting = Instant::now();
        let result = match outcome.result {
            Ok(data) => Outcome::Ok(data.to_json()),
            Err(diagnostic) => {
                let message = diagnostic.message_lossy();
                let kind = match diagnostic.kind {
                    DiagnosticKind::TimeoutExceeded | DiagnosticKind::SliceExceeded => "timeout",
                    DiagnosticKind::MemoryLimitExceeded => "memory",
                    DiagnosticKind::ParseError => "parse",
                    DiagnosticKind::UnsupportedSyntax => "unsupported",
                    _ => classify(&message),
                };
                Outcome::Err {
                    kind,
                    message: shorten(&format!("{}: {message}", diagnostic.kind.name())),
                }
            }
        };
        (result, converting.elapsed().as_nanos() as u64)
    }

    struct ThreadWaker(std::thread::Thread);

    impl std::task::Wake for ThreadWaker {
        fn wake(self: Arc<Self>) {
            self.0.unpark();
        }
    }

    /// Psychoscript has no host-settable interrupt flag. Its documented external stop is dropping the run's future,
    /// which asks the offload worker to stop at a safe point and joins it. This polls `execute_async` on the calling
    /// thread and drops it once the flag is set. `None` = cancelled (dropped, or a host call returned `Interrupt`).
    fn run_until_cancelled(
        runtime: &Runtime,
        code: &str,
        cancel: &AtomicBool,
    ) -> Option<psychoscript::Outcome> {
        let options = psychoscript::ProgramOptions::new();
        let mut future = std::pin::pin!(runtime.execute_async(code, &options));
        let waker = std::task::Waker::from(Arc::new(ThreadWaker(std::thread::current())));
        let mut context = std::task::Context::from_waker(&waker);
        loop {
            if let std::task::Poll::Ready(result) = future.as_mut().poll(&mut context) {
                return result.ok();
            }
            if cancel.load(Ordering::SeqCst) {
                return None;
            }
            std::thread::park_timeout(Duration::from_millis(1));
        }
    }
}
