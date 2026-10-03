//! Private wire boundary, deliberately independent of runtime/display/session enums.
#[cfg(unix)]
mod transport;

#[cfg(unix)]
use serde::Deserialize;
#[cfg(unix)]
use serde_json::{Value, json};
#[cfg(unix)]
use std::collections::HashSet;

#[cfg(unix)]
const PROTOCOL: &str = "magi-code.local-agent";
#[cfg(unix)]
const VERSION: u32 = 1;
#[cfg(unix)]
const MAX_FRAME_BYTES: usize = 65_536;
#[cfg(unix)]
const MAX_REQUESTS: usize = 4096;
#[cfg(unix)]
const CAPABILITIES: [&str; 3] = ["initialize", "status", "shutdown"];

#[derive(Debug)]
pub(crate) struct TransportStopped;

impl std::fmt::Display for TransportStopped {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str("local-agent transport stopped")
    }
}

impl std::error::Error for TransportStopped {}

pub(crate) fn run() -> anyhow::Result<()> {
    #[cfg(unix)]
    {
        // Fail silently: even a fixed stderr diagnostic could block child cleanup.
        transport::run().map_err(|_| TransportStopped.into())
    }
    #[cfg(not(unix))]
    anyhow::bail!("serve --stdio currently requires Unix pipes")
}

#[cfg(unix)]
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Request {
    protocol: String,
    version: u32,
    id: String,
    method: String,
    params: Box<serde_json::value::RawValue>,
}

#[cfg(unix)]
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Initialize {
    required_capabilities: Vec<String>,
}

#[cfg(unix)]
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct EmptyParams {}

#[cfg(unix)]
fn empty_params(params: &serde_json::value::RawValue) -> bool {
    params.get().starts_with('{') && serde_json::from_str::<EmptyParams>(params.get()).is_ok()
}

#[cfg(unix)]
struct Connection {
    instance_id: String,
    context_id: String,
    initialized: bool,
    request_ids: HashSet<String>,
    sequence: u64,
}

#[cfg(unix)]
impl Connection {
    fn new() -> anyhow::Result<Self> {
        use sha2::{Digest, Sha256};
        let cwd = std::env::current_dir()?.canonicalize()?;
        let paths = crate::config::McPaths::resolve_read_only()?;
        // Opaque resolved context identity: never return credential paths or path contents.
        let identity = serde_json::to_vec(&(cwd, paths.root))?;
        Ok(Self {
            instance_id: uuid::Uuid::new_v4().to_string(),
            context_id: crate::hex::lower_hex(Sha256::digest(identity)),
            initialized: false,
            request_ids: HashSet::new(),
            sequence: 0,
        })
    }

    fn response(&mut self, id: Option<&str>, result: Result<Value, &'static str>) -> Vec<u8> {
        self.sequence += 1;
        let mut frame = json!({
            "protocol": PROTOCOL, "version": VERSION, "type": "response",
            "instance_id": self.instance_id, "seq": self.sequence, "id": id,
        });
        match result {
            Ok(value) => frame["result"] = value,
            Err(code) => frame["error"] = json!({"code": code}),
        }
        let mut bytes = serde_json::to_vec(&frame).expect("wire values are serializable");
        bytes.push(b'\n');
        bytes
    }

    // The boolean requests connection closure after bounded output draining.
    fn receive(&mut self, frame: &[u8]) -> (Vec<u8>, bool) {
        if !bounded_json_depth(frame) {
            return (self.response(None, Err("invalid_frame")), false);
        }
        if frame.iter().find(|byte| !byte.is_ascii_whitespace()) != Some(&b'{') {
            return (self.response(None, Err("invalid_request")), false);
        }
        let request: Request = match serde_json::from_slice(frame) {
            Ok(request) => request,
            Err(_) => return (self.response(None, Err("invalid_request")), false),
        };
        if !valid_id(&request.id) || !valid_id(&request.method) {
            return (self.response(None, Err("invalid_request")), false);
        }
        let id = Some(request.id.as_str());
        if request.protocol != PROTOCOL || request.version != VERSION {
            return (self.response(id, Err("protocol_mismatch")), true);
        }
        if self.request_ids.contains(&request.id) {
            return (self.response(id, Err("duplicate_id")), false);
        }
        if self.request_ids.len() == MAX_REQUESTS {
            return (self.response(id, Err("request_limit")), true);
        }
        self.request_ids.insert(request.id.clone());
        let result = match request.method.as_str() {
            "shutdown" if empty_params(&request.params) => {
                return (self.response(id, Ok(json!({"state": "stopping"}))), true);
            }
            "initialize" => self.initialize(&request.params),
            "status" if !self.initialized => Err("not_initialized"),
            "status" if empty_params(&request.params) => Ok(self.status()),
            "status" | "shutdown" => Err("invalid_params"),
            _ => Err("unsupported_method"),
        };
        (self.response(id, result), false)
    }

    fn initialize(&mut self, params: &serde_json::value::RawValue) -> Result<Value, &'static str> {
        if self.initialized {
            return Err("already_initialized");
        }
        if !params.get().starts_with('{') {
            return Err("invalid_params");
        }
        let params: Initialize =
            serde_json::from_str(params.get()).map_err(|_| "invalid_params")?;
        if params.required_capabilities.len() > 16
            || params
                .required_capabilities
                .iter()
                .any(|name| !valid_id(name))
        {
            return Err("invalid_params");
        }
        if params
            .required_capabilities
            .iter()
            .any(|name| !CAPABILITIES.contains(&name.as_str()))
        {
            return Err("unsupported_capability");
        }
        self.initialized = true;
        Ok(json!({
            "capabilities": CAPABILITIES,
            "limits": {
                "frame_bytes": MAX_FRAME_BYTES, "json_depth": 32, "id_bytes": 64,
                "prompt_bytes": 16_384, "history_page_bytes": 32_768,
                "history_page_entries": 100, "content_chunk_bytes": 16_384,
                "pending_responses": 32, "requests_per_child": MAX_REQUESTS,
                "output_deadline_ms": 2000,
            },
            "status": self.status(),
        }))
    }

    fn status(&self) -> Value {
        json!({
            "state": "idle", "readiness": "runtime_unavailable",
            "provider": null, "model": null, "context_id": self.context_id,
            "session_id": null, "run_id": null,
        })
    }
}

#[cfg(unix)]
fn valid_id(value: &str) -> bool {
    !value.is_empty()
        && value.len() <= 64
        && value
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || b"._-".contains(&byte))
}

#[cfg(unix)]
fn bounded_json_depth(bytes: &[u8]) -> bool {
    let (mut depth, mut quoted, mut escaped) = (0usize, false, false);
    for &byte in bytes {
        if quoted {
            if escaped {
                escaped = false;
            } else if byte == b'\\' {
                escaped = true;
            } else if byte == b'"' {
                quoted = false;
            }
        } else {
            match byte {
                b'"' => quoted = true,
                b'{' | b'[' => {
                    depth += 1;
                    if depth > 32 {
                        return false;
                    }
                }
                b'}' | b']' => {
                    let Some(next) = depth.checked_sub(1) else {
                        return false;
                    };
                    depth = next;
                }
                _ => {}
            }
        }
    }
    depth == 0 && !quoted
}
