use super::{
    args::{
        BASH_STDERR_MAX_BYTES, BASH_STDOUT_MAX_BYTES, CODE_SEARCH_DEFAULT_MAX_TOKENS,
        CODE_SEARCH_MAX_MAX_TOKENS, CODE_SEARCH_MIN_MAX_TOKENS, FILE_EDIT_MAX_COUNT,
        FILE_EDIT_TARGET_MAX_BYTES, FILE_EDIT_TEXT_MAX_BYTES, FILE_READ_MAX_BYTES,
        FILE_READ_MAX_LINES, FILE_WRITE_MAX_BYTES, WEB_SEARCH_MAX_DOMAINS, WEB_SEARCH_MAX_QUERIES,
        WEB_SEARCH_MAX_RESULTS,
    },
    contract::{BASH_DISPATCH_ALIASES, arg_key, tool_name},
};
use serde_json::{Value, json};
use std::sync::OnceLock;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ToolCapability {
    Read,
    Bash,
    Edit,
    Write,
    Ffgrep,
    Skill,
    ParallelSubagents,
    WebSearch,
    CodeSearch,
}

pub(crate) const MVP_TOOL_CAPABILITIES: [ToolCapability; 9] = [
    ToolCapability::Read,
    ToolCapability::Bash,
    ToolCapability::Edit,
    ToolCapability::Write,
    ToolCapability::Ffgrep,
    ToolCapability::Skill,
    ToolCapability::ParallelSubagents,
    ToolCapability::WebSearch,
    ToolCapability::CodeSearch,
];

impl ToolCapability {
    pub fn canonical_name(self) -> &'static str {
        match self {
            Self::Read => tool_name::READ,
            Self::Bash => tool_name::BASH,
            Self::Edit => tool_name::EDIT,
            Self::Write => tool_name::WRITE,
            Self::Ffgrep => tool_name::FFGREP,
            Self::Skill => tool_name::SKILL,
            Self::ParallelSubagents => tool_name::PARALLEL_SUBAGENTS,
            Self::WebSearch => tool_name::WEB_SEARCH,
            Self::CodeSearch => tool_name::CODE_SEARCH,
        }
    }

    pub fn aliases(self) -> &'static [&'static str] {
        match self {
            Self::Bash => BASH_DISPATCH_ALIASES,
            _ => &[],
        }
    }

    pub fn from_dispatch_name(name: &str) -> Option<Self> {
        MVP_TOOL_CAPABILITIES
            .iter()
            .copied()
            .find(|tool| tool.canonical_name() == name || tool.aliases().contains(&name))
    }

    pub(crate) fn description(self) -> &'static str {
        match self {
            Self::Read => {
                "Read a bounded UTF-8 text file. Relative paths are resolved under the current working directory; absolute paths are allowed by default and can be disabled in settings.json."
            }
            Self::Bash => {
                "Run a non-interactive shell command from the current working directory using the host shell (bash on Unix, PowerShell on Windows) with conservative cwd-scope preflight, timeout, and bounded stdout/stderr capture; this is not an OS sandbox."
            }
            Self::Edit => {
                "Apply a bounded number of exact unique non-overlapping text replacements to one bounded-size UTF-8 file. Relative paths are resolved under the current working directory; absolute paths are allowed by default and can be disabled in settings.json."
            }
            Self::Write => {
                "Create parent directories as needed and write bounded UTF-8 content to a file. Relative paths are resolved under the current working directory; absolute paths are allowed by default and can be disabled in settings.json."
            }
            Self::Ffgrep => {
                "Search files using ripgrep when available, otherwise a Rust regex walker. Relative paths are resolved under the current working directory; absolute paths are allowed by default and can be disabled in settings.json."
            }
            Self::Skill => {
                "Load the full SKILL.md for a skill listed in the system prompt, or one UTF-8 reference file relative to that selected skill directory, with traversal, symlink, non-regular-file, and size checks."
            }
            Self::ParallelSubagents => {
                "Run up to 10 isolated first-class subagent tasks in parallel with main-agent tool, skill, AGENTS.md, context/cache, and model parity. Each task may include optional identity selecting a discovered subagent profile id advertised in the system prompt; agent is only a label/persona hint, not an identity selector. Task cwd values may be absolute by default and can be disabled in settings.json. Results are returned in input order with stable ids g1..gN."
            }
            Self::WebSearch => {
                "Search current public web information through EXA. Use query for one search or queries for up to 5 batched searches; identical duplicate single query/query+queries input is normalized, divergent input is rejected. Supports optional result count, recency/domain filters, and bounded inline content."
            }
            Self::CodeSearch => {
                "Search programming/API documentation, examples, GitHub discussions, and code-oriented sources through EXA. Returns bounded source/context output."
            }
        }
    }

    fn parameters_json(self) -> Value {
        match self {
            Self::Read => json!({
                "type": "object",
                "properties": {
                    (arg_key::PATH): {"type": "string"},
                    (arg_key::OFFSET): {"type": "integer", "minimum": 1},
                    (arg_key::LIMIT): {"type": "integer", "minimum": 1, "maximum": FILE_READ_MAX_LINES}
                },
                "required": [arg_key::PATH],
                "additionalProperties": false,
                "x-maxBytes": FILE_READ_MAX_BYTES,
                "x-maxLines": FILE_READ_MAX_LINES
            }),
            Self::Bash => json!({
                "type": "object",
                "properties": {
                    (arg_key::COMMAND): {"type": "string"},
                    (arg_key::TIMEOUT): {"type": "integer", "minimum": 1, "maximum": 300}
                },
                "required": [arg_key::COMMAND],
                "additionalProperties": false,
                "x-stdoutMaxBytes": BASH_STDOUT_MAX_BYTES,
                "x-stderrMaxBytes": BASH_STDERR_MAX_BYTES,
                "x-notSandboxed": true
            }),
            Self::Edit => json!({
                "type": "object",
                "properties": {
                    (arg_key::PATH): {"type": "string"},
                    (arg_key::EDITS): {
                        "type": "array",
                        "minItems": 1,
                        "maxItems": FILE_EDIT_MAX_COUNT,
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
                "required": [arg_key::PATH, arg_key::EDITS],
                "additionalProperties": false,
                "x-targetMaxBytes": FILE_EDIT_TARGET_MAX_BYTES,
                "x-editTextMaxBytes": FILE_EDIT_TEXT_MAX_BYTES,
                "x-writeMaxBytes": FILE_WRITE_MAX_BYTES
            }),
            Self::Write => json!({
                "type": "object",
                "properties": {
                    (arg_key::PATH): {"type": "string"},
                    (arg_key::CONTENT): {"type": "string", "maxLength": FILE_WRITE_MAX_BYTES}
                },
                "required": [arg_key::PATH, arg_key::CONTENT],
                "additionalProperties": false
            }),
            Self::Ffgrep => json!({
                "type": "object",
                "properties": {
                    (arg_key::PATTERN): {"type": "string"},
                    (arg_key::PATH): {"type": "string"},
                    (arg_key::LIMIT): {"type": "integer", "minimum": 1},
                    (arg_key::CONTEXT): {"type": "integer", "minimum": 0}
                },
                "required": [arg_key::PATTERN],
                "additionalProperties": false
            }),
            Self::Skill => json!({
                "type": "object",
                "properties": {
                    (arg_key::NAME): {"type": "string"},
                    (arg_key::REFERENCE): {"type": "string"}
                },
                "required": [arg_key::NAME],
                "additionalProperties": false,
                "x-maxBytes": FILE_READ_MAX_BYTES
            }),
            Self::ParallelSubagents => json!({
                "type": "object",
                "properties": {
                    (arg_key::TASKS): {
                        "type": "array",
                        "minItems": 1,
                        "maxItems": 10,
                        "items": {
                            "type": "object",
                            "properties": {
                                "intent": {"type": "string"},
                                "agent": {"type": "string", "description": "Optional display/persona label included in the delegated task prompt; does not select a discovered identity."},
                                (arg_key::IDENTITY): {"type": "string", "description": "Optional discovered subagent identity id from the system prompt metadata, e.g. frontend-dev. Omit for generic subagent behavior."},
                                "context": {"type": "string"},
                                "cwd": {"type": "string"}
                            },
                            "required": ["intent"],
                            "additionalProperties": false
                        }
                    },
                    (arg_key::CONCURRENCY): {"type": "integer", "minimum": 1, "maximum": 4}
                },
                "required": [arg_key::TASKS],
                "additionalProperties": false
            }),
            Self::WebSearch => json!({
                "type": "object",
                "properties": {
                    (arg_key::QUERY): {"type": "string", "minLength": 1, "maxLength": 512},
                    (arg_key::QUERIES): {"type": "array", "minItems": 1, "maxItems": WEB_SEARCH_MAX_QUERIES, "items": {"type": "string", "minLength": 1, "maxLength": 512}},
                    (arg_key::NUM_RESULTS): {"type": "integer", "minimum": 1, "maximum": WEB_SEARCH_MAX_RESULTS},
                    (arg_key::INCLUDE_CONTENT): {"type": "boolean"},
                    (arg_key::RECENCY_FILTER): {"type": "string", "enum": ["day", "week", "month", "year"]},
                    (arg_key::DOMAIN_FILTER): {"type": "array", "maxItems": WEB_SEARCH_MAX_DOMAINS, "items": {"type": "string", "minLength": 1, "maxLength": 253}}
                },
                "additionalProperties": false,
                "x-outputMaxBytes": 49152
            }),
            Self::CodeSearch => json!({
                "type": "object",
                "properties": {
                    (arg_key::QUERY): {"type": "string", "minLength": 1, "maxLength": 512},
                    (arg_key::MAX_TOKENS): {"type": "integer", "minimum": CODE_SEARCH_MIN_MAX_TOKENS, "maximum": CODE_SEARCH_MAX_MAX_TOKENS}
                },
                "required": [arg_key::QUERY],
                "additionalProperties": false,
                "x-defaultMaxTokens": CODE_SEARCH_DEFAULT_MAX_TOKENS,
                "x-outputMaxBytes": 49152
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

static MVP_TOOL_DEFINITIONS_JSON: OnceLock<Value> = OnceLock::new();

fn build_mvp_tool_definitions_json() -> Value {
    Value::Array(
        MVP_TOOL_CAPABILITIES
            .iter()
            .map(|tool| tool.provider_definition_json())
            .collect(),
    )
}

pub fn mvp_tool_definitions_json() -> Value {
    MVP_TOOL_DEFINITIONS_JSON
        .get_or_init(build_mvp_tool_definitions_json)
        .clone()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cached_provider_definitions_match_uncached_builder_and_preserve_order() {
        let cached = mvp_tool_definitions_json();
        let rebuilt = build_mvp_tool_definitions_json();

        assert_eq!(cached, rebuilt);
        assert_eq!(mvp_tool_definitions_json(), cached);
        let names = cached
            .as_array()
            .unwrap()
            .iter()
            .map(|definition| definition["name"].as_str().unwrap())
            .collect::<Vec<_>>();
        assert_eq!(
            names,
            MVP_TOOL_CAPABILITIES
                .iter()
                .map(|tool| tool.canonical_name())
                .collect::<Vec<_>>()
        );
    }

    #[test]
    fn provider_definitions_use_canonical_names_and_shared_descriptions() {
        let definitions = mvp_tool_definitions_json();
        let definitions = definitions.as_array().unwrap();

        for tool in MVP_TOOL_CAPABILITIES {
            let definition = definitions
                .iter()
                .find(|definition| definition["name"] == tool.canonical_name())
                .unwrap_or_else(|| panic!("missing definition for {}", tool.canonical_name()));
            assert_eq!(definition["description"], tool.description());
        }
    }
}
