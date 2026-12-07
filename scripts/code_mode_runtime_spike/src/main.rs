//! Issue #961 spike harness: QuickJS (production pin) vs Psychoscript for Code Mode. Pure computation and mock data
//! only; no live tools, files, processes (other than itself) or network. See README.md.
// Single-engine builds exist only to measure binary size; they leave parts of the mock unused.
#![cfg_attr(
    not(all(feature = "quickjs", feature = "psychoscript")),
    allow(dead_code)
)]

mod corpus;
mod engines;
mod mock;

use engines::{Engine, Measured, Outcome, RunConfig};
use serde_json::{Value, json};
use std::process::{Command, Stdio};
use std::sync::{Arc, atomic::AtomicBool, atomic::Ordering};
use std::time::{Duration, Instant};

const USAGE: &str = "usage: code-mode-runtime-spike [all|bench|cold|compat|resources|snapshot] [--samples N] [--warmup N] [--out DIR]";

type Section = fn(&Options, &mut String) -> Value;

struct Options {
    samples: usize,
    warmup: usize,
    out: std::path::PathBuf,
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.first().is_some_and(|arg| arg.starts_with("child-")) {
        return child(&args);
    }
    let mode = args.first().map_or("all", String::as_str);
    let flag = |name: &str| {
        args.iter()
            .position(|arg| arg == name)
            .and_then(|index| args.get(index + 1))
    };
    let options = Options {
        samples: flag("--samples").map_or(30, |value| value.parse().expect("--samples number")),
        warmup: flag("--warmup").map_or(5, |value| value.parse().expect("--warmup number")),
        out: flag("--out").map_or_else(|| "results".into(), Into::into),
    };
    let mut report = serde_json::Map::new();
    report.insert("environment".into(), environment());
    report.insert(
        "options".into(),
        json!({"samples": options.samples, "warmup": options.warmup, "seed": mock::SEED}),
    );
    let mut markdown = String::new();
    let sections: &[(&str, Section)] = &[
        ("bench", bench),
        ("cold", cold),
        ("compat", compat),
        ("resources", resources),
        ("snapshot", snapshot),
    ];
    let mut ran = false;
    for (name, section) in sections {
        if mode == "all" || mode == *name {
            eprintln!("== {name}");
            report.insert((*name).into(), section(&options, &mut markdown));
            ran = true;
        }
    }
    if !ran {
        eprintln!("{USAGE}");
        std::process::exit(2);
    }
    std::fs::create_dir_all(&options.out).expect("create output directory");
    let raw = options.out.join(format!("{mode}.json"));
    let summary = options.out.join(format!("{mode}.md"));
    std::fs::write(
        &raw,
        serde_json::to_string_pretty(&Value::Object(report)).unwrap(),
    )
    .expect("write raw results");
    std::fs::write(&summary, &markdown).expect("write summary");
    println!("{markdown}");
    eprintln!("wrote {} and {}", raw.display(), summary.display());
}

fn environment() -> Value {
    let command = |program: &str, args: &[&str]| {
        Command::new(program)
            .args(args)
            .output()
            .ok()
            .map(|output| String::from_utf8_lossy(&output.stdout).trim().to_owned())
            .unwrap_or_default()
    };
    json!({
        "os": std::env::consts::OS, "arch": std::env::consts::ARCH,
        "uname": command("uname", &["-srm"]),
        "cpu": command("sysctl", &["-n", "machdep.cpu.brand_string"]),
        "logical_cpus": std::thread::available_parallelism().map_or(0, usize::from),
        "rustc": command("rustc", &["--version"]),
        "profile": if cfg!(debug_assertions) { "debug" } else { "release" },
        "engines": Engine::all().iter().map(|engine| engine.name()).collect::<Vec<_>>(),
        "pins": {"rquickjs": "=0.14.0 (quickjs-ng 0.16.2)", "psychoscript": "=0.2.1 (cd8bc92361c3baa3ad77349757d45553da1d41cc)",
                 "psychoscript_locale": cfg!(feature = "psychoscript-locale")}
    })
}

/// Peak resident set size of this process, in bytes.
fn max_rss_bytes() -> u64 {
    // SAFETY: getrusage writes into a zeroed rusage owned by this frame.
    let usage = unsafe {
        let mut usage: libc::rusage = std::mem::zeroed();
        libc::getrusage(libc::RUSAGE_SELF, &mut usage);
        usage
    };
    let raw = usage.ru_maxrss as u64;
    if cfg!(target_os = "macos") {
        raw
    } else {
        raw * 1024
    }
}

fn percentile(values: &[u64], fraction: f64) -> u64 {
    let mut sorted = values.to_vec();
    sorted.sort_unstable();
    if sorted.is_empty() {
        return 0;
    }
    let rank = ((fraction * sorted.len() as f64).ceil() as usize).clamp(1, sorted.len());
    sorted[rank - 1]
}

fn stat(values: &[u64]) -> Value {
    json!({"n": values.len(), "median": percentile(values, 0.5), "p95": percentile(values, 0.95),
           "min": values.iter().min(), "max": values.iter().max()})
}

fn ms(nanos: u64) -> String {
    format!("{:.3}", nanos as f64 / 1e6)
}

fn mib(bytes: u64) -> String {
    format!("{:.1}", bytes as f64 / (1 << 20) as f64)
}

fn outcome_text(outcome: &Outcome) -> String {
    let text = match outcome {
        Outcome::Ok(value) => format!("ok {value}"),
        Outcome::Err { kind, message } => format!("ERR[{kind}] {message}"),
    };
    let text: String = text.chars().take(110).collect();
    text.replace('|', "\\|").replace('\n', " ")
}

fn run_child(args: &[String]) -> (Value, Duration, String) {
    let began = Instant::now();
    let output = Command::new(std::env::current_exe().expect("current executable"))
        .args(args)
        .stdin(Stdio::null())
        .output()
        .expect("spawn child");
    let elapsed = began.elapsed();
    let status = match (
        output.status.code(),
        std::os::unix::process::ExitStatusExt::signal(&output.status),
    ) {
        (Some(code), _) => format!("exit {code}"),
        (None, Some(signal)) => format!("signal {signal}"),
        _ => "unknown".into(),
    };
    let value = serde_json::from_slice(&output.stdout).unwrap_or_else(|_| {
        json!({"crashed": true, "status": status, "stderr": String::from_utf8_lossy(&output.stderr).chars().take(400).collect::<String>()})
    });
    (value, elapsed, status)
}

/// Child-process entry points: each engine and workload runs in a fresh process so peak RSS stays separate.
fn child(args: &[String]) {
    let engine = || Engine::parse(&args[1]).expect("engine name");
    let result = match args[0].as_str() {
        "child-bench" => {
            let bench = &corpus::BENCHES[args[2].parse::<usize>().expect("bench index")];
            let (samples, warmup): (usize, usize) =
                (args[3].parse().unwrap(), args[4].parse().unwrap());
            let config = RunConfig {
                latency: bench.latency,
                ..RunConfig::default()
            };
            let rss_start = max_rss_bytes();
            let first = engine().run(bench.source, &config);
            for _ in 1..warmup {
                engine().run(bench.source, &config);
            }
            let rss_warm = max_rss_bytes();
            let runs: Vec<Measured> = (0..samples)
                .map(|_| engine().run(bench.source, &config))
                .collect();
            json!({"first": first.to_json(), "runs": runs.iter().map(|run| {
                    let mut value = run.to_json();
                    value.as_object_mut().unwrap().remove("outcome");
                    value
                }).collect::<Vec<_>>(),
                "rss_start": rss_start, "rss_after_warmup": rss_warm, "rss_peak": max_rss_bytes()})
        }
        "child-cold" => {
            let rss_start = max_rss_bytes();
            let run =
                (args[1] != "none").then(|| engine().run("return 1 + 1;", &RunConfig::default()));
            json!({"first": run.map(|run| run.to_json()), "rss_start": rss_start, "rss_peak": max_rss_bytes()})
        }
        "child-resource" => {
            let resource = &corpus::RESOURCES[args[2].parse::<usize>().expect("resource index")];
            let cancel = Arc::new(AtomicBool::new(false));
            let config = RunConfig {
                timeout_ms: resource.timeout_ms,
                cancel: resource.cancel_after_ms.map(|_| cancel.clone()),
                ..RunConfig::default()
            };
            let cancel_at = resource.cancel_after_ms.map(|after| {
                let flag = cancel.clone();
                let fired = Arc::new(std::sync::Mutex::new(None));
                let fired_at = fired.clone();
                std::thread::spawn(move || {
                    std::thread::sleep(Duration::from_millis(after));
                    *fired_at.lock().unwrap() = Some(Instant::now());
                    flag.store(true, Ordering::SeqCst);
                });
                fired
            });
            let run = engine().run(resource.source, &config);
            let ended = Instant::now();
            let cancel_latency_ns = cancel_at
                .and_then(|fired| *fired.lock().unwrap())
                .map(|fired| ended.saturating_duration_since(fired).as_nanos() as u64);
            json!({"run": run.to_json(), "cancel_latency_ns": cancel_latency_ns, "rss_peak": max_rss_bytes()})
        }
        other => panic!("unknown child mode {other}"),
    };
    println!("{result}");
}

fn bench(options: &Options, markdown: &mut String) -> Value {
    markdown.push_str(&format!(
        "## Warm runs\n\nFresh runtime per run, as production. {} warmups, n={} samples per cell, one child process per cell. Times in ms. interp = total - host - marshal - result conversion.\n\n| workload | engine | total median | total p95 | interp median | interp p95 | host median | marshal median | CPU median | peak RSS MiB | first run | result |\n|---|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|---|\n",
        options.warmup, options.samples
    ));
    let mut cells = Vec::new();
    for (index, workload) in corpus::BENCHES.iter().enumerate() {
        for engine in Engine::all() {
            eprintln!("bench {} {}", workload.name, engine.name());
            let args = [
                "child-bench".into(),
                engine.name().into(),
                index.to_string(),
                options.samples.to_string(),
                options.warmup.max(1).to_string(),
            ];
            let (value, _, _) = run_child(&args);
            let series = |field: &str| -> Vec<u64> {
                value["runs"].as_array().map_or_else(Vec::new, |runs| {
                    runs.iter().filter_map(|run| run[field].as_u64()).collect()
                })
            };
            let (total, interp, host, marshal, cpu) = (
                series("total_ns"),
                series("interpreter_ns"),
                series("host_ns"),
                series("marshal_ns"),
                series("cpu_us"),
            );
            let first = &value["first"];
            let result = match first["outcome"]["ok"].as_bool() {
                Some(true) => format!("ok {}", first["outcome"]["value"])
                    .chars()
                    .take(60)
                    .collect::<String>(),
                Some(false) => format!(
                    "ERR[{}] {}",
                    first["outcome"]["kind"].as_str().unwrap_or(""),
                    first["outcome"]["message"].as_str().unwrap_or("")
                )
                .chars()
                .take(90)
                .collect(),
                None => format!("crashed {}", value["status"]),
            }
            .replace('|', "\\|");
            markdown.push_str(&format!(
                "| {} | {} | {} | {} | {} | {} | {} | {} | {} | {} | {} | {} |\n",
                workload.name,
                engine.name(),
                ms(percentile(&total, 0.5)),
                ms(percentile(&total, 0.95)),
                ms(percentile(&interp, 0.5)),
                ms(percentile(&interp, 0.95)),
                ms(percentile(&host, 0.5)),
                ms(percentile(&marshal, 0.5)),
                ms(percentile(&cpu, 0.5) * 1000),
                mib(value["rss_peak"].as_u64().unwrap_or(0)),
                ms(first["total_ns"].as_u64().unwrap_or(0)),
                result
            ));
            cells.push(
                json!({"workload": workload.name, "what": workload.what, "engine": engine.name(),
                "latency_ms": workload.latency.as_millis() as u64,
                "total_ns": stat(&total), "interpreter_ns": stat(&interp), "host_ns": stat(&host),
                "marshal_ns": stat(&marshal), "cpu_us": stat(&cpu), "child": value}),
            );
        }
    }
    markdown.push('\n');
    Value::Array(cells)
}

fn cold(options: &Options, markdown: &mut String) -> Value {
    markdown.push_str(&format!(
        "## Cold start\n\nNew process per sample running `return 1 + 1;` once. n={} per engine; `none` = same binary, no engine run. Times in ms.\n\n| engine | process wall median | p95 | in-process first run median | p95 | peak RSS MiB median |\n|---|---:|---:|---:|---:|---:|\n",
        options.samples
    ));
    let mut rows = Vec::new();
    let names: Vec<&str> = std::iter::once("none")
        .chain(Engine::all().into_iter().map(Engine::name))
        .collect();
    for _ in 0..options.warmup.min(3) {
        for name in &names {
            run_child(&["child-cold".into(), (*name).into()]);
        }
    }
    for name in names {
        let (mut wall, mut first, mut rss) = (Vec::new(), Vec::new(), Vec::new());
        for _ in 0..options.samples {
            let (value, elapsed, _) = run_child(&["child-cold".into(), name.into()]);
            wall.push(elapsed.as_nanos() as u64);
            first.extend(value["first"]["total_ns"].as_u64());
            rss.push(value["rss_peak"].as_u64().unwrap_or(0));
        }
        markdown.push_str(&format!(
            "| {name} | {} | {} | {} | {} | {} |\n",
            ms(percentile(&wall, 0.5)),
            ms(percentile(&wall, 0.95)),
            ms(percentile(&first, 0.5)),
            ms(percentile(&first, 0.95)),
            mib(percentile(&rss, 0.5))
        ));
        rows.push(json!({"engine": name, "process_wall_ns": stat(&wall), "first_run_ns": stat(&first), "rss_peak_bytes": stat(&rss)}));
    }
    markdown.push('\n');
    Value::Array(rows)
}

fn compat(_: &Options, markdown: &mut String) -> Value {
    markdown.push_str("## Compatibility\n\nSame script, production prelude/wrapper (adapted prelude for Psychoscript). `same` compares JSON results or error kinds.\n\n| area | case | quickjs | psychoscript | same |\n|---|---|---|---|---|\n");
    let mut rows = Vec::new();
    let config = RunConfig {
        timeout_ms: 5000,
        ..RunConfig::default()
    };
    for case in corpus::COMPAT {
        let outcomes: Vec<(Engine, Outcome)> = Engine::all()
            .into_iter()
            .map(|engine| {
                let outcome = if case.raw {
                    engine.run_raw(case.source, &config)
                } else {
                    engine.run(case.source, &config).outcome
                };
                (engine, outcome)
            })
            .collect();
        let find = |wanted: Engine| {
            outcomes
                .iter()
                .find(|(engine, _)| *engine == wanted)
                .map(|(_, outcome)| outcome)
        };
        let (quickjs, psycho) = (find(Engine::QuickJs), find(Engine::Psychoscript));
        let same = match (quickjs, psycho) {
            (Some(Outcome::Ok(left)), Some(Outcome::Ok(right))) => {
                // Key order counts: compare serialized text, since map equality ignores order.
                Some(format!("{left}") == format!("{right}"))
            }
            (Some(Outcome::Err { kind: left, .. }), Some(Outcome::Err { kind: right, .. })) => {
                Some(left == right)
            }
            (Some(_), Some(_)) => Some(false),
            _ => None,
        };
        let cell = |outcome: Option<&Outcome>| outcome.map_or_else(|| "n/a".into(), outcome_text);
        markdown.push_str(&format!(
            "| {} | {} | {} | {} | {} |\n",
            case.area,
            case.name,
            cell(quickjs),
            cell(psycho),
            same.map_or("n/a", |same| if same { "yes" } else { "**no**" })
        ));
        let json_of = |outcome: Option<&Outcome>| match outcome {
            Some(Outcome::Ok(value)) => json!({"ok": true, "value": value}),
            Some(Outcome::Err { kind, message }) => {
                json!({"ok": false, "kind": kind, "message": message})
            }
            None => Value::Null,
        };
        rows.push(
            json!({"area": case.area, "case": case.name, "source": case.source, "raw": case.raw,
            "quickjs": json_of(quickjs), "psychoscript": json_of(psycho), "same": same}),
        );
    }
    markdown.push('\n');
    Value::Array(rows)
}

fn resources(options: &Options, markdown: &mut String) -> Value {
    let repeats = options.samples.clamp(1, 5);
    markdown.push_str(&format!(
        "## Resource limits and cancellation\n\nOne child process per run, {repeats} runs each; medians shown. Cancel latency = flag set -> run returned.\n\n| case | engine | outcome | elapsed ms | cancel latency ms | peak RSS MiB |\n|---|---|---|---:|---:|---:|\n"
    ));
    let mut rows = Vec::new();
    for (index, resource) in corpus::RESOURCES.iter().enumerate() {
        for engine in Engine::all() {
            eprintln!("resource {} {}", resource.name, engine.name());
            let runs: Vec<Value> = (0..repeats)
                .map(|_| {
                    run_child(&[
                        "child-resource".into(),
                        engine.name().into(),
                        index.to_string(),
                    ])
                    .0
                })
                .collect();
            let series = |pick: &dyn Fn(&Value) -> Option<u64>| {
                runs.iter().filter_map(pick).collect::<Vec<u64>>()
            };
            let elapsed = series(&|run| run["run"]["total_ns"].as_u64());
            let latency = series(&|run| run["cancel_latency_ns"].as_u64());
            let rss = series(&|run| run["rss_peak"].as_u64());
            let first = &runs[0];
            let outcome = if first["crashed"].as_bool() == Some(true) {
                format!(
                    "CRASH {} {}",
                    first["status"].as_str().unwrap_or(""),
                    first["stderr"]
                        .as_str()
                        .unwrap_or("")
                        .lines()
                        .next()
                        .unwrap_or("")
                )
            } else if first["run"]["outcome"]["ok"].as_bool() == Some(true) {
                format!("ok {}", first["run"]["outcome"]["value"])
            } else {
                format!(
                    "ERR[{}] {}",
                    first["run"]["outcome"]["kind"].as_str().unwrap_or(""),
                    first["run"]["outcome"]["message"].as_str().unwrap_or("")
                )
            };
            let outcome: String = outcome
                .chars()
                .take(100)
                .collect::<String>()
                .replace('|', "\\|");
            markdown.push_str(&format!(
                "| {} | {} | {} | {} | {} | {} |\n",
                resource.name,
                engine.name(),
                outcome,
                ms(percentile(&elapsed, 0.5)),
                if latency.is_empty() {
                    "-".into()
                } else {
                    ms(percentile(&latency, 0.5))
                },
                mib(percentile(&rss, 0.5))
            ));
            rows.push(json!({"case": resource.name, "what": resource.what, "engine": engine.name(),
                "timeout_ms": resource.timeout_ms, "cancel_after_ms": resource.cancel_after_ms,
                "elapsed_ns": stat(&elapsed), "cancel_latency_ns": stat(&latency), "rss_peak_bytes": stat(&rss), "runs": runs}));
        }
    }
    markdown.push('\n');
    Value::Array(rows)
}

#[cfg(not(feature = "psychoscript"))]
fn snapshot(_: &Options, markdown: &mut String) -> Value {
    markdown.push_str("## Snapshots\n\nPsychoscript feature disabled.\n\n");
    Value::Null
}

#[cfg(feature = "psychoscript")]
fn snapshot(options: &Options, markdown: &mut String) -> Value {
    use psychoscript::{ProgramOptions, RunOutcome, Runtime, from_bytes, to_bytes};
    let repeats = options.samples.clamp(1, 10);
    let runtime = || Runtime::make().limits(engines::psycho::limits(&RunConfig::default()));
    markdown.push_str(&format!(
        "## Snapshots (Psychoscript only; QuickJS has no suspend/resume)\n\nSuspend a pure loop 30 ms in, serialize, deserialize, resume in a fresh runtime, compare with an uninterrupted run. n={repeats} per size. Times in ms.\n\n| retained rows | snapshot bytes | suspend median | p95 | to_bytes median | from_bytes+resume median | resumed run median | resumed result matches |\n|---:|---:|---:|---:|---:|---:|---:|---|\n"
    ));
    let mut sizes = Vec::new();
    let mut last_bytes = Vec::new();
    for keep in [0usize, 1_000, 10_000] {
        let source = corpus::SNAPSHOT_PROGRAM.replace("KEEP", &keep.to_string());
        let expected = runtime()
            .execute(source.as_str())
            .result
            .map(|data| data.to_json().to_string());
        let (mut suspend, mut encode, mut restore, mut resumed, mut bytes_len, mut matches) = (
            Vec::new(),
            Vec::new(),
            Vec::new(),
            Vec::new(),
            Vec::new(),
            Vec::new(),
        );
        let mut notes = Vec::new();
        for _ in 0..repeats {
            let (sender, receiver) = std::sync::mpsc::sync_channel(1);
            let source_for_thread = source.clone();
            let worker = std::thread::spawn(move || {
                let program = runtime().program(source_for_thread.as_str(), &ProgramOptions::new());
                sender.send(program.suspender()).unwrap();
                program.run_resumable()
            });
            let suspender = receiver.recv().unwrap();
            std::thread::sleep(Duration::from_millis(30));
            let began = Instant::now();
            let reply = suspender.suspend(None);
            suspend.push(began.elapsed().as_nanos() as u64);
            let ran = worker.join().unwrap();
            let state = match (reply, ran) {
                (Ok(RunOutcome::Suspended(suspended)), _) => suspended.state,
                (Ok(RunOutcome::Done(_)), _) => {
                    notes.push("finished before suspend".to_owned());
                    continue;
                }
                (Err(error), _) => {
                    notes.push(format!("suspend refused: {}", error.message));
                    continue;
                }
            };
            let began = Instant::now();
            let bytes = to_bytes(&state);
            encode.push(began.elapsed().as_nanos() as u64);
            bytes_len.push(bytes.len() as u64);
            let began = Instant::now();
            let program = from_bytes(&bytes).and_then(|state| runtime().resume(&state));
            restore.push(began.elapsed().as_nanos() as u64);
            let Ok(program) = program else {
                notes.push(format!("resume failed: {}", program.err().unwrap().message));
                continue;
            };
            let began = Instant::now();
            let outcome = program.run();
            resumed.push(began.elapsed().as_nanos() as u64);
            let actual = outcome
                .ok()
                .and_then(|outcome| outcome.result.ok())
                .map(|data| data.to_json().to_string());
            matches.push(actual.is_some() && actual == expected.clone().ok());
            last_bytes = bytes;
        }
        let all_match = !matches.is_empty() && matches.iter().all(|matched| *matched);
        markdown.push_str(&format!(
            "| {keep} | {} | {} | {} | {} | {} | {} | {}{} |\n",
            percentile(&bytes_len, 0.5),
            ms(percentile(&suspend, 0.5)),
            ms(percentile(&suspend, 0.95)),
            ms(percentile(&encode, 0.5)),
            ms(percentile(&restore, 0.5)),
            ms(percentile(&resumed, 0.5)),
            if all_match { "yes" } else { "**no**" },
            if notes.is_empty() {
                String::new()
            } else {
                format!(" ({})", notes.join("; "))
            }
        ));
        sizes.push(json!({"retained_rows": keep, "snapshot_bytes": stat(&bytes_len), "suspend_ns": stat(&suspend),
            "to_bytes_ns": stat(&encode), "restore_ns": stat(&restore), "resumed_run_ns": stat(&resumed),
            "matches": matches, "notes": notes}));
    }

    // Integrity and lifecycle checks on the last snapshot.
    let mut checks: Vec<(&str, String)> = Vec::new();
    let mut check = |name: &'static str, result: String| checks.push((name, result));
    let original: Value = serde_json::from_slice(&last_bytes).unwrap_or(Value::Null);
    let attempt = |mutate: &dyn Fn(&mut Value)| {
        let mut forged = original.clone();
        mutate(&mut forged);
        match from_bytes(&serde_json::to_vec(&forged).unwrap())
            .and_then(|state| runtime().resume(&state))
        {
            Ok(program) => match program.run() {
                Ok(outcome) => format!(
                    "ACCEPTED, result {:?}",
                    outcome.result.map(|data| data.to_json().to_string())
                ),
                Err(_) => "accepted, then interrupted".into(),
            },
            Err(error) => format!("rejected: {}", error.message),
        }
    };
    check("unmodified", attempt(&|_| {}));
    check(
        "changed build id",
        attempt(&|state| state["header"]["build"] = json!("0.0.0+0000000000000000")),
    );
    check(
        "changed source text",
        attempt(&|state| state["header"]["source"]["code"] = json!("return 1;")),
    );
    check(
        "tampered state (hash mismatch)",
        attempt(&|state| {
            if let Some(object) = state["state"].as_object_mut() {
                object.insert("tampered".into(), json!(1));
            }
        }),
    );
    let truncated = last_bytes.get(..last_bytes.len() / 2).unwrap_or_default();
    check(
        "truncated bytes",
        from_bytes(truncated).map_or_else(
            |error| format!("rejected: {}", error.message),
            |_| "ACCEPTED".into(),
        ),
    );
    let other_hosts = Runtime::make()
        .globals(|_| [("extra", psychoscript::HostValue::from(1.0))])
        .limits(engines::psycho::limits(&RunConfig::default()));
    check(
        "resume under different host globals",
        from_bytes(&last_bytes)
            .and_then(|state| other_hosts.resume(&state))
            .map_or_else(
                |error| format!("rejected: {}", error.message),
                |_| "ACCEPTED".into(),
            ),
    );
    // A run inside a synchronous host call (the production bridge shape) cannot suspend.
    let (sender, receiver) = std::sync::mpsc::sync_channel(1);
    let worker = std::thread::spawn(move || {
        let config = RunConfig {
            latency: Duration::from_millis(200),
            ..RunConfig::default()
        };
        let stats = Arc::new(Default::default());
        let program = engines::psycho::runtime(&config, &stats).program(
            "return __bridge('call', 'find', JSON.stringify({intent: 'x', limit: 1}));",
            &ProgramOptions::new(),
        );
        sender.send(program.suspender()).unwrap();
        program
            .run_resumable()
            .map(|outcome| matches!(outcome, RunOutcome::Done(_)))
    });
    let suspender = receiver.recv().unwrap();
    std::thread::sleep(Duration::from_millis(50));
    let reply = suspender.suspend(None);
    let finished = worker.join().unwrap();
    check(
        "suspend during sync host call",
        match reply {
            Err(error) => format!(
                "refused ({}); run finished normally: {:?}",
                error.message, finished
            ),
            Ok(RunOutcome::Suspended(_)) => "suspended".into(),
            Ok(RunOutcome::Done(_)) => "finished first".into(),
        },
    );
    markdown.push_str("\n| lifecycle check | result |\n|---|---|\n");
    for (name, result) in &checks {
        markdown.push_str(&format!(
            "| {name} | {} |\n",
            result
                .replace('|', "\\|")
                .chars()
                .take(160)
                .collect::<String>()
        ));
    }
    markdown.push('\n');
    let checks: Vec<Value> = checks
        .iter()
        .map(|(name, result)| json!({"check": name, "result": result}))
        .collect();
    json!({"sizes": sizes, "checks": checks, "build_id_sample": original["header"]["build"]})
}
