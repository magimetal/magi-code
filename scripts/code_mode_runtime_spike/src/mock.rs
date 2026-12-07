//! Deterministic mock of the Code Mode host bridge. Every response derives from a fixed seed and the request text,
//! so both engines receive byte-identical data. Nothing here touches files, processes or the network.

use serde_json::{Value, json};
use std::time::{Duration, Instant};

pub const SEED: u64 = 961;
const WORDS: &[&str] = &[
    "alpha",
    "beta",
    "gamma",
    "delta",
    "naïve",
    "café",
    "日本語",
    "données",
    "🎉",
    "Ωmega",
    "TODO",
    "FIXME",
    "let",
    "const",
    "return",
    "fn",
    "struct",
    "impl",
    "self",
    "match",
];

struct Rng(u64);

impl Rng {
    fn new(parts: &[&str]) -> Self {
        // FNV-1a over the request, mixed with the fixed seed.
        let mut hash = 0xcbf2_9ce4_8422_2325u64 ^ SEED;
        for part in parts {
            for byte in part.bytes().chain([0xff]) {
                hash = (hash ^ u64::from(byte)).wrapping_mul(0x100_0000_01b3);
            }
        }
        Self(hash | 1)
    }

    fn next(&mut self) -> u64 {
        // xorshift64*
        let mut x = self.0;
        x ^= x >> 12;
        x ^= x << 25;
        x ^= x >> 27;
        self.0 = x;
        x.wrapping_mul(0x2545_f491_4f6c_dd1d)
    }

    fn below(&mut self, n: usize) -> usize {
        (self.next() % n as u64) as usize
    }

    fn sentence(&mut self, words: usize) -> String {
        (0..words)
            .map(|_| WORDS[self.below(WORDS.len())])
            .collect::<Vec<_>>()
            .join(" ")
    }
}

/// The bridge contract the production SDK prelude uses: operation, name and JSON arguments in, JSON text out.
/// Returns the response and the nanoseconds spent inside the mock handler, including the simulated host latency that
/// tool calls (`call`, `call_all`) wait. Argument parsing and response serialization fall outside that figure.
pub fn bridge(operation: &str, name: &str, arguments: &str, latency: Duration) -> (String, u64) {
    let arguments: Value = serde_json::from_str(arguments).unwrap_or(Value::Null);
    let started = Instant::now();
    if operation.starts_with("call") && !latency.is_zero() {
        std::thread::sleep(latency);
    }
    let response = handle(operation, name, &arguments);
    let host_ns = started.elapsed().as_nanos() as u64;
    (
        serde_json::to_string(&response).unwrap_or_else(|_| "null".into()),
        host_ns,
    )
}

fn handle(operation: &str, name: &str, arguments: &Value) -> Value {
    match operation {
        "list" => Value::Array(catalog()),
        "search" => Value::Array(
            catalog()
                .into_iter()
                .filter(|entry| entry["name"].as_str().is_some_and(|tool| tool.contains(name)))
                .collect(),
        ),
        "describe" => catalog()
            .into_iter()
            .find(|entry| entry["name"] == name)
            .map(|entry| json!({"name": entry["name"], "description": entry["description"], "parameters": {"type": "object"}}))
            .unwrap_or(Value::Null),
        "budget" => json!({
            "inner_calls": {"used": 0, "limit": 200, "remaining": 200},
            "result_bytes": {"used": 0, "limit": 8388608, "remaining": 8388608},
            "runtime_ms": {"used": 0, "limit": 60000, "remaining": 60000},
            "memory_bytes": {"used": 0, "limit": 33554432, "remaining": 33554432},
            "batch_history_bytes": null,
            "session_history_bytes": null,
            "inner_result_bytes_limit": 1048576,
            "return_bytes_limit": 262144
        }),
        "call" => call_tool(name, arguments),
        "call_all" => Value::Array(
            arguments
                .as_array()
                .map(|calls| {
                    calls
                        .iter()
                        .map(|call| call_tool(call["name"].as_str().unwrap_or(""), &call["args"]))
                        .collect()
                })
                .unwrap_or_default(),
        ),
        other => json!({"success": false, "error": {"code": "unknown_operation", "message": format!("Unknown operation {other}")}}),
    }
}

fn catalog() -> Vec<Value> {
    ["read", "grep", "find"]
        .into_iter()
        .map(|name| json!({"name": name, "description": format!("Mock {name} tool")}))
        .collect()
}

fn call_tool(name: &str, arguments: &Value) -> Value {
    if !arguments["intent"]
        .as_str()
        .is_some_and(|intent| !intent.trim().is_empty())
    {
        return json!({"success": false, "error": {"code": "invalid_arguments", "message": "intent is required"}});
    }
    let mut rng = Rng::new(&[name, &arguments.to_string()]);
    match name {
        "read" => {
            let bytes = arguments["bytes"].as_u64().unwrap_or(1024).min(1 << 20) as usize;
            let files: Vec<Value> = arguments["paths"]
                .as_array()
                .map(Vec::as_slice)
                .unwrap_or_default()
                .iter()
                .map(|path| {
                    let mut text = String::new();
                    let mut line = 1;
                    while text.len() < bytes {
                        text.push_str(&format!("{line}: {}\n", rng.sentence(6)));
                        line += 1;
                    }
                    json!({"path": path, "text": text, "success": true, "complete": true, "request_complete": true})
                })
                .collect();
            json!({"success": true, "content": {"files": files, "complete": true, "request_complete": true, "outcome": "complete"}})
        }
        "grep" => {
            let limit = arguments["limit"].as_u64().unwrap_or(50).min(20_000);
            let text = (0..limit)
                .map(|_| {
                    let (module, file, line) = (rng.below(40), rng.below(25), 1 + rng.below(900));
                    format!("src/mod{module}/file{file}.rs:{line}:{}", rng.sentence(7))
                })
                .collect::<Vec<_>>()
                .join("\n");
            json!({"success": true, "content": {"text": text}})
        }
        "find" => {
            let limit = arguments["limit"].as_u64().unwrap_or(20).min(1000);
            let files: Vec<String> = (0..limit)
                .map(|index| {
                    let extension = ["rs", "md", "toml", "json"][rng.below(4)];
                    format!("src/mod{}/file{index}.{extension}", rng.below(40))
                })
                .collect();
            json!({"success": true, "content": {"files": files, "complete": true, "next_offset": null, "has_more": false}})
        }
        _ => {
            json!({"success": false, "error": {"code": "unknown_tool", "message": format!("Unknown tool {name}")}})
        }
    }
}
