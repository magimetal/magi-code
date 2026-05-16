use serde_json::{json, Value};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ToolCapability {
    Read,
    Bash,
    Edit,
    Write,
    Ffgrep,
    ParallelSubagents,
}

pub(crate) const MVP_TOOL_CAPABILITIES: [ToolCapability; 6] = [
    ToolCapability::Read,
    ToolCapability::Bash,
    ToolCapability::Edit,
    ToolCapability::Write,
    ToolCapability::Ffgrep,
    ToolCapability::ParallelSubagents,
];

impl ToolCapability {
    pub fn canonical_name(self) -> &'static str {
        match self {
            Self::Read => "read",
            Self::Bash => "bash",
            Self::Edit => "edit",
            Self::Write => "write",
            Self::Ffgrep => "ffgrep",
            Self::ParallelSubagents => "parallel_subagents",
        }
    }

    pub fn aliases(self) -> &'static [&'static str] {
        match self {
            Self::Bash => &["shell"],
            _ => &[],
        }
    }

    pub fn from_dispatch_name(name: &str) -> Option<Self> {
        MVP_TOOL_CAPABILITIES
            .iter()
            .copied()
            .find(|tool| tool.canonical_name() == name || tool.aliases().contains(&name))
    }

    fn description(self) -> &'static str {
        match self {
            Self::Read => "Read a UTF-8 text file under the current working directory with optional 1-based line offset and limit.",
            Self::Bash => "Run a non-interactive shell command from the current working directory with conservative cwd-scope preflight; this is not a complete filesystem sandbox.",
            Self::Edit => "Apply exact unique non-overlapping text replacements to one UTF-8 file under the current working directory.",
            Self::Write => "Create parent directories as needed and write full UTF-8 content to a file under the current working directory.",
            Self::Ffgrep => "Search files under the current working directory using ripgrep when available, otherwise a Rust regex walker.",
            Self::ParallelSubagents => "Run up to 10 isolated first-class subagent tasks in parallel with main-agent tool, skill, AGENTS.md, context/cache, and model parity. Results are returned in input order with stable ids g1..gN.",
        }
    }

    fn parameters_json(self) -> Value {
        match self {
            Self::Read => json!({
                "type": "object",
                "properties": {
                    "path": {"type": "string"},
                    "offset": {"type": "integer", "minimum": 1},
                    "limit": {"type": "integer", "minimum": 1}
                },
                "required": ["path"],
                "additionalProperties": false
            }),
            Self::Bash => json!({
                "type": "object",
                "properties": {
                    "command": {"type": "string"},
                    "timeout": {"type": "integer", "minimum": 1, "maximum": 300}
                },
                "required": ["command"],
                "additionalProperties": false
            }),
            Self::Edit => json!({
                "type": "object",
                "properties": {
                    "path": {"type": "string"},
                    "edits": {
                        "type": "array",
                        "items": {
                            "type": "object",
                            "properties": {
                                "oldText": {"type": "string"},
                                "newText": {"type": "string"}
                            },
                            "required": ["oldText", "newText"],
                            "additionalProperties": false
                        }
                    }
                },
                "required": ["path", "edits"],
                "additionalProperties": false
            }),
            Self::Write => json!({
                "type": "object",
                "properties": {
                    "path": {"type": "string"},
                    "content": {"type": "string"}
                },
                "required": ["path", "content"],
                "additionalProperties": false
            }),
            Self::Ffgrep => json!({
                "type": "object",
                "properties": {
                    "pattern": {"type": "string"},
                    "path": {"type": "string"},
                    "limit": {"type": "integer", "minimum": 1},
                    "context": {"type": "integer", "minimum": 0}
                },
                "required": ["pattern"],
                "additionalProperties": false
            }),
            Self::ParallelSubagents => json!({
                "type": "object",
                "properties": {
                    "tasks": {
                        "type": "array",
                        "minItems": 1,
                        "maxItems": 10,
                        "items": {
                            "type": "object",
                            "properties": {
                                "intent": {"type": "string"},
                                "agent": {"type": "string"},
                                "context": {"type": "string"},
                                "cwd": {"type": "string"}
                            },
                            "required": ["intent"],
                            "additionalProperties": false
                        }
                    },
                    "concurrency": {"type": "integer", "minimum": 1, "maximum": 4}
                },
                "required": ["tasks"],
                "additionalProperties": false
            }),
        }
    }

    fn provider_definition_json(self) -> Value {
        json!({
            "type": "function",
            "name": self.canonical_name(),
            "description": self.description(),
            "parameters": self.parameters_json()
        })
    }
}

pub fn mvp_tool_definitions_json() -> Value {
    Value::Array(
        MVP_TOOL_CAPABILITIES
            .iter()
            .map(|tool| tool.provider_definition_json())
            .collect(),
    )
}
