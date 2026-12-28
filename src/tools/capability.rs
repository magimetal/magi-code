use super::exa::OUTPUT_MAX_BYTES;
use super::{
    args::{
        BASH_DEFAULT_TIMEOUT_SECS, BASH_MAX_TIMEOUT_SECS, BASH_STDERR_MAX_BYTES,
        BASH_STDOUT_MAX_BYTES, FILE_EDIT_TARGET_MAX_BYTES, FILE_EDIT_TEXT_MAX_BYTES,
        FILE_READ_DEFAULT_LINES, FILE_READ_MAX_BYTES, FILE_READ_MAX_FILES, FILE_WRITE_MAX_BYTES,
        GREP_DEADLINE_SECS, GREP_DEFAULT_LIMIT, GREP_MAX_CONTEXT, GREP_MAX_FILE_BYTES,
        GREP_MAX_FILES, GREP_MAX_LIMIT, GREP_MAX_OFFSET, GREP_MAX_PATTERN_BYTES,
        GREP_MAX_PATTERN_CHARS, GREP_MAX_PATTERN_TOTAL_BYTES, GREP_MAX_PATTERNS,
        GREP_MAX_SCAN_BYTES, GREP_OUTPUT_MAX_BYTES, GREP_RANKED_PER_FILE,
        VIEW_IMAGE_RESPONSE_MAX_BYTES,
    },
    contract::{
        BASH_DISPATCH_ALIASES, EDIT_DISPATCH_ALIASES, GREP_DISPATCH_ALIASES, arg_key, tool_name,
    },
};
use crate::config::{DEFAULT_VIEW_IMAGE_MAX_IMAGE_BYTES, MAX_VIEW_IMAGE_MAX_IMAGE_BYTES};
use crate::subagents::{
    DEFAULT_SUBAGENT_CONCURRENCY, MAX_SUBAGENT_CONCURRENCY, MAX_SUBAGENT_TASK_CONTEXT_BYTES,
    MAX_SUBAGENT_TASK_INTENT_BYTES, MAX_SUBAGENT_TASKS,
};
use serde_json::{Value, json};
use std::{collections::HashSet, sync::OnceLock};

pub(crate) const MAGI_CONTROL_CONTEXT_MAX_CHARS: usize = 12_000;
const HASH_EDIT_INPUT_DESCRIPTION: &str = "Hashline patch text. Form [PATH#TAG] from a non-raw read's File path and tag attributes (decode XML attribute escapes), a previous edit result header, or a rejection's tagged context. Line anchors are interpreted against the content TAG identifies. Anchors taken from current content (grep, other tool output) need the tag of the current content. No prior read of the anchor lines is required, but know the text of every line you change. REM has no reusable tag. After an error or unexpected result, inspect touched files and rebuild the patch instead of replaying it. If the file changed after TAG, a retained snapshot may be merged into current content with a warning; otherwise the edit is rejected with tagged context. Review it before submitting a new edit.\n\nEach file section starts [PATH#TAG].\n\nBody operations:\nSWAP N.=M: replaces inclusive lines N..M.\nSWAP.BLK N: replaces the syntax block starting at N.\nINS.PRE N: and INS.POST N: insert around line N.\nINS.BLK.POST N: inserts after the block starting at N.\nINS.HEAD: and INS.TAIL: insert at file boundaries.\n\nBodyless operations:\nDEL N or DEL N.=M deletes lines. A trailing colon is accepted with a warning only when no body follows.\nDEL.BLK N deletes a syntax block.\nMV DEST moves the file after line edits.\nREM deletes the file and must be the section's only operation.\n\nAll line numbers refer to the original tagged snapshot; never shift later hunk numbers. .BLK supports Rust, Python, JavaScript/JSX, TypeScript/TSX, and Go.\n\nEvery body row is +TEXT. The first + is removed. + means a blank line; use ++text or +-text for content beginning with + or -. Bodies contain final content, never diff context, -old rows, hashline prefixes, or unchanged surrounding lines.\n\nExample:\n[src/app.rs#A1B2]\nSWAP 10.=12:\n+fn main() {\n+    println!(\"ok\");\n+}\nDEL 25:";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ToolCapability {
    Read,
    ViewImage,
    ListenAudio,
    Bash,
    BashJob,
    HashEdit,
    Write,
    Grep,
    Subagents,
    Web,
    MagiControl,
    SessionHistory,
}

pub(crate) const ALL_TOOL_CAPABILITIES: [ToolCapability; 12] = MVP_TOOL_CAPABILITIES;

pub(crate) const MVP_TOOL_CAPABILITIES: [ToolCapability; 12] = [
    ToolCapability::Read,
    ToolCapability::ViewImage,
    ToolCapability::ListenAudio,
    ToolCapability::Bash,
    ToolCapability::BashJob,
    ToolCapability::HashEdit,
    ToolCapability::Write,
    ToolCapability::Grep,
    ToolCapability::Subagents,
    ToolCapability::Web,
    ToolCapability::MagiControl,
    ToolCapability::SessionHistory,
];

impl ToolCapability {
    pub(crate) fn output_schema(self) -> Value {
        let content = match self {
            Self::Read => json!({"type":"object", "properties":{"files":{"type":"array","items":{
                "type":"object", "properties":{"path":{"type":"string"},"text":{"type":"string"},"complete":{"type":"boolean"},"error":{"type":"string"}},
                "required":["path","text","complete"]
            }},"complete":{"type":"boolean"}},"required":["files"]}),
            Self::Bash => json!({"type":"object","properties":{
                "text":{"type":"string"},"stdout":{"type":"string"},"stderr":{"type":"string"},
                "exit_code":{"type":["integer","null"]},"timed_out":{"type":"boolean"},
                "stdout_truncated":{"type":"boolean"},"stderr_truncated":{"type":"boolean"}
            },"required":["text"]}),
            _ => {
                json!({"type":"object","properties":{"text":{"type":"string"}},"required":["text"]})
            }
        };
        json!({"type":"object","properties":{
            "success":{"type":"boolean"},"content":content,
            "error":{"type":"object","properties":{"code":{"type":"string"},"message":{"type":"string"}},"required":["code","message"]}
        },"required":["success"]})
    }

    pub fn canonical_name(self) -> &'static str {
        match self {
            Self::Read => tool_name::READ,
            Self::ViewImage => tool_name::VIEW_IMAGE,
            Self::ListenAudio => tool_name::LISTEN_AUDIO,
            Self::Bash => tool_name::BASH,
            Self::BashJob => tool_name::BASH_JOB,
            Self::HashEdit => tool_name::EDIT,
            Self::Write => tool_name::WRITE,
            Self::Grep => tool_name::GREP,
            Self::Subagents => tool_name::SUBAGENTS,
            Self::Web => tool_name::WEB,
            Self::MagiControl => tool_name::MAGI_CONTROL,
            Self::SessionHistory => tool_name::SESSION_HISTORY,
        }
    }

    pub fn aliases(self) -> &'static [&'static str] {
        match self {
            Self::Bash => BASH_DISPATCH_ALIASES,
            Self::HashEdit => EDIT_DISPATCH_ALIASES,
            Self::Grep => GREP_DISPATCH_ALIASES,
            _ => &[],
        }
    }

    pub fn from_dispatch_name(name: &str) -> Option<Self> {
        ALL_TOOL_CAPABILITIES
            .iter()
            .copied()
            .find(|tool| tool.canonical_name() == name || tool.aliases().contains(&name))
    }

    /// Canonical built-in name for a dispatch alias; other names pass through unchanged.
    pub(crate) fn canonical_dispatch_name(name: &str) -> &str {
        match Self::from_dispatch_name(name) {
            Some(tool) => tool.canonical_name(),
            None => name,
        }
    }

    pub(crate) fn description(self) -> &'static str {
        match self {
            Self::Read => {
                "**Tool Name**: `read`\nRead ordered local files and skills. Prefer focused local-file reads with line selectors instead of reading an entire file. Skills and skill references always load in full and reject line selectors. Local files without a selector return up to 400 lines. Large local files support bounded raw line ranges without edit anchors. Use web open for HTTP(S) URLs. Local files return `<File path=\"PATH\" tag=\"TAG\">` wrappers with 1-based `LINE:TEXT` anchors by default; `TAG` covers the whole file. Raw reads omit tag and line numbers, not the File wrapper. Attribute values are XML-escaped. For `edit`, form `[PATH#TAG]` from a non-raw read's decoded path and tag attributes. Follow truncation and omission notices."
            }
            Self::ListenAudio => {
                "**Tool Name**: `listen_audio`\nSend a user-authorized project WAV or MP3 (up to 5 MiB) to the configured audio model for a text review. May incur charges. Never send private recordings without consent."
            }
            Self::ViewImage => {
                "**Tool Name**: `view_image`\nInspect one local image with the configured vision model; provide an absolute path and specific visual details to report."
            }
            Self::Bash => {
                "**Tool Name**: `bash`\nRun non-interactive commands from cwd. Unix calls start Bash with pipefail so pipeline failures affect exit status. For HTTP, use this only for explicit/custom methods, headers, bodies, redirect control, binary/downloads, private/local services, or when the user explicitly requests `bash` or `curl`; prefer dedicated tools when available. Never block or rewrite `curl`. Use `edit` for anchored changes to existing files and `write` for new files or complete replacements instead of shell-based editing. Excessive output can terminate the command."
            }
            Self::BashJob => {
                "**Tool Name**: `bash_job`\nManage background bash jobs owned by this session. output reads only new stdout/stderr, optionally waiting up to 30 seconds for output or exit. status reports state, uptime and dropped bytes. stop terminates the process group and returns final output; list shows retained jobs. Turn cancellation only cancels waits. Stop jobs when finished. Jobs end on session switch or runtime exit; old and foreign IDs cannot be used."
            }
            Self::HashEdit => {
                "**Tool Name**: `edit`\nEdit existing files using a hashline tag and line anchors into the content that tag identifies. Tags come from non-raw `read`, previous `edit` results or rejection context; a prior read of the anchor lines is not required. Anchors from current content need the current tag. Use `write` for new files."
            }
            Self::Write => {
                "**Tool Name**: `write`\nCreate or fully replace a file, creating parent directories as needed. Use `edit` for anchored changes to existing files."
            }
            Self::Grep => {
                "**Tool Name**: `grep`\nSearch file contents with native bounded search. `patterns` is an OR list (1–8); each item is independently treated as a case-sensitive regex with literal fallback. Results are ranked by default. Use `raw` for path/line records or `files_with_matches` for matching paths only. `limit` and `offset` count matching lines or files, not context. Per-file, scan, traversal, deadline, and output budgets are reported in metadata when results are partial. Use `read` for full source."
            }
            Self::Subagents => {
                "**Tool Name**: `subagents`\nDelegate independent or parallel work to child agents with self-contained context. Use a listed `identity` for specialized work; the call returns after every task finishes."
            }
            Self::Web => {
                "**Tool Name**: `web`\nResearch public web information and programming documentation. Use search with query, or open with either url or a prior cached reference. Omit unused fields or set them to null. URL open returns bounded readable text from public HTTP(S) pages; no credentials, redirects, private networks, JavaScript, or browser interaction. Cached references are temporary, available only in this runtime, and never refresh content. With active openai-codex, search returns synthesized answers with URL citations, not page extracts or cached references; omit domainFilter and recencyFilter. Output supplies no publication/crawl/fetch timestamps, so do not infer freshness."
            }
            Self::MagiControl => {
                "**Tool Name**: `magi_control`\nManage the current agent session through enabled internal actions. Use `context_usage` to inspect current context-window use; pass `action` and required `intent` for this action. The agent operates within a finite context window, so manage tokens proactively to preserve capacity for remaining work. Use `compact` when an operation reaches a good stopping point, a clear path remains, and a summary can preserve enough context to continue reliably. For `compact` only, optionally provide `context` containing facts that must survive compaction. `magi_control` must be the only tool call in its provider response. After compaction, execution automatically continues."
            }
            Self::SessionHistory => {
                "**Tool Name**: `session_history`\nRead this session's saved history through its progressive session maintenance summaries, including turns from before a compaction. Use when a compaction summary lacks a detail you need. `list` returns summary entries newest first; page with `before_event_id` set to `next_cursor`, and narrow with `type` or a case-insensitive literal `query`. `get` returns the full saved record for one listed `event_id`: text for user input and assistant output, name and arguments for tool calls, and with `include_result` the tool result after its saved prompt-injection decision. Long records return 16 KiB pages; pass `next_offset` as `offset`. Requires a saved session with progressive session maintenance summaries. Read-only."
            }
        }
    }

    fn parameters_json(self) -> Value {
        let parameters = match self {
            Self::Read => json!({
                "type": "object",
                "properties": {
                    (arg_key::PATHS): {
                        "type": "array",
                        "minItems": 1,
                        "maxItems": FILE_READ_MAX_FILES,
                        "items": {"type": "string", "minLength": 1},
                        "description": "Ordered targets: local files or skill://<name>[/relative-reference]. Local-file selectors: :N, :N-M, :-M, :N+, :N+K, and :raw; combine :raw with one line selector. Skills and skill references always load in full and reject line selectors. Raw disables hashline formatting only. Use web open for HTTP(S) URLs."
                    }
                },
                "required": [arg_key::PATHS],
                "additionalProperties": false,
                "x-defaultLines": FILE_READ_DEFAULT_LINES,
                "x-maxBytes": FILE_READ_MAX_BYTES,
                "x-maxFiles": FILE_READ_MAX_FILES
            }),
            Self::ListenAudio => json!({
                "type": "object",
                "properties": {
                    (arg_key::PATH): {"type":"string","minLength":1,"description":"One regular WAV or MP3 inside the working directory."},
                    (arg_key::PROMPT): {"type":"string","minLength":1,"maxLength":4000,"description":"What to assess. Include expected visual beats in milliseconds for sync review."}
                },
                "required": [arg_key::PATH, arg_key::PROMPT],
                "additionalProperties": false
            }),
            Self::ViewImage => json!({
                "type": "object",
                "properties": {
                    (arg_key::PATH): {"type": "string", "minLength": 1, "description": "Absolute path to one existing regular local PNG, JPEG, GIF, or WebP image; extensions are case-insensitive and the file signature must match the extension. The path is canonicalized; outside-cwd access follows tools.view_image.absolute_paths."},
                    (arg_key::PROMPT): {"type": "string", "minLength": 1, "description": "Required nonblank instructions identifying the visual details to inspect and report. Runtime trimming remains authoritative."}
                },
                "required": [arg_key::PATH, arg_key::PROMPT],
                "additionalProperties": false,
                "x-defaultMaxImageBytes": DEFAULT_VIEW_IMAGE_MAX_IMAGE_BYTES,
                "x-maxConfigurableImageBytes": MAX_VIEW_IMAGE_MAX_IMAGE_BYTES,
                "x-outputMaxBytes": VIEW_IMAGE_RESPONSE_MAX_BYTES
            }),
            Self::Bash => json!({
                "type": "object",
                "properties": {
                    (arg_key::COMMAND): {
                        "type": "string",
                        "minLength": 1,
                        "description": "Shell command to run."
                    },
                    "background": {"type": "boolean", "description": "Start a session-owned job and return after a 200 ms startup window (or exit). At most 4 running jobs; 256 KiB ring per stream. No lifetime timeout. Incompatible with timeout. Use bash_job to read output or stop; do not background with &/nohup."},
                    (arg_key::TIMEOUT): {"type": ["integer", "null"], "minimum": 1, "maximum": BASH_MAX_TIMEOUT_SECS, "description": format!("Timeout in seconds; defaults to {BASH_DEFAULT_TIMEOUT_SECS}, maximum {BASH_MAX_TIMEOUT_SECS}. Omit or set null for background jobs.")}
                },
                "required": [arg_key::COMMAND],
                "additionalProperties": false,
                "x-stdoutMaxBytes": BASH_STDOUT_MAX_BYTES,
                "x-stderrMaxBytes": BASH_STDERR_MAX_BYTES,
                "x-notSandboxed": true
            }),
            Self::BashJob => json!({
                "type": "object",
                "properties": {
                    "action": {"type": "string", "enum": ["output", "status", "stop", "list"]},
                    "job_id": {"type": ["string", "null"], "minLength": 1, "description": "Required except for list; omit or set null for list. Only IDs owned by this session are accepted."},
                    "wait_seconds": {"type": ["integer", "null"], "minimum": 0, "maximum": 30, "description": "Only for output; omit or set null for other actions. Return early on new output or exit. Cancellation cancels this wait, not the job."}
                },
                "required": ["action"],
                "additionalProperties": false
            }),
            Self::HashEdit => json!({
                "type": "object",
                "properties": {
                    (arg_key::INPUT): {"type": "string", "minLength": 1, "description": HASH_EDIT_INPUT_DESCRIPTION},
                },
                "required": [arg_key::INPUT],
                "additionalProperties": false,
                "x-targetMaxBytes": FILE_EDIT_TARGET_MAX_BYTES,
                "x-editTextMaxBytes": FILE_EDIT_TEXT_MAX_BYTES,
                "x-writeMaxBytes": FILE_WRITE_MAX_BYTES
            }),
            Self::Write => json!({
                "type": "object",
                "properties": {
                    (arg_key::PATH): {"type": "string", "minLength": 1, "description": "Target file path, relative resolves from cwd, outside-cwd absolute behavior follows tools.write.absolute_paths, parent directories created. Final symlink targets are rejected."},
                    (arg_key::CONTENT): {"type": "string", "description": format!("Complete UTF-8 file content, empty allowed, replaces rather than appends, runtime maximum {FILE_WRITE_MAX_BYTES} UTF-8 bytes.")}
                },
                "required": [arg_key::PATH, arg_key::CONTENT],
                "additionalProperties": false,
                "x-maxContentBytes": FILE_WRITE_MAX_BYTES
            }),
            Self::Grep => json!({
                "type": "object",
                "properties": {
                    (arg_key::PATTERNS): {
                        "type": "array",
                        "minItems": 1,
                        "maxItems": GREP_MAX_PATTERNS,
                        "items": {"type": "string", "minLength": 1, "maxLength": GREP_MAX_PATTERN_CHARS},
                        "description": format!("OR semantics; each pattern is an independent case-sensitive regex with literal fallback. Each pattern is limited to {GREP_MAX_PATTERN_CHARS} characters and {GREP_MAX_PATTERN_BYTES} UTF-8 bytes; all patterns together are limited to {GREP_MAX_PATTERN_TOTAL_BYTES} UTF-8 bytes.")
                    },
                    (arg_key::PATH): {"type": "string", "description": "Optional recursive search path; defaults to cwd. Relative paths resolve from cwd; outside-cwd absolute paths follow tools.grep.absolute_paths. Hidden and ignored files, .git, target, binary and special files are skipped."},
                    (arg_key::MODE): {"type": "string", "enum": ["ranked", "raw", "content", "files_with_matches"], "description": format!("Ranked (default) groups up to {GREP_RANKED_PER_FILE} matches per file. Raw (alias content) returns deterministic path/line records. files_with_matches returns each matching path once, without context. Raw and path modes use one extra result for pagination lookahead.")},
                    "output_mode": {"type": "string", "enum": ["ranked", "raw", "content", "files_with_matches"], "description": "Alias for mode. Specify only one of mode or output_mode."},
                    (arg_key::LIMIT): {"type": "integer", "minimum": 1, "maximum": GREP_MAX_LIMIT, "description": format!("Matching lines or files per page; defaults to {GREP_DEFAULT_LIMIT}. Context rows do not consume this limit.")},
                    (arg_key::OFFSET): {"type": "integer", "minimum": 0, "maximum": GREP_MAX_OFFSET, "description": format!("Matching lines or files to skip for pagination; defaults to 0 and is capped at {GREP_MAX_OFFSET}.")},
                    (arg_key::CONTEXT): {"type": "integer", "minimum": 0, "maximum": GREP_MAX_CONTEXT, "description": format!("Optional context lines before and after each primary match; defaults to 0 and is capped at {GREP_MAX_CONTEXT} per side. Context does not consume the primary limit and may be omitted at the output cap.")}
                },
                "required": [arg_key::PATTERNS],
                "additionalProperties": false,
                "x-defaultLimit": GREP_DEFAULT_LIMIT,
                "x-defaultOffset": 0,
                "x-defaultContext": 0,
                "x-maxPatternBytes": GREP_MAX_PATTERN_BYTES,
                "x-maxPatternTotalBytes": GREP_MAX_PATTERN_TOTAL_BYTES,
                "x-maxFileBytes": GREP_MAX_FILE_BYTES,
                "x-maxScanBytes": GREP_MAX_SCAN_BYTES,
                "x-maxFiles": GREP_MAX_FILES,
                "x-deadlineSeconds": GREP_DEADLINE_SECS,
                "x-rankedPerFile": GREP_RANKED_PER_FILE,
                "x-outputMaxBytes": GREP_OUTPUT_MAX_BYTES
            }),
            Self::Subagents => json!({
                "type": "object",
                "properties": {
                    (arg_key::TASKS): {
                        "type": "array",
                        "minItems": 1,
                        "maxItems": MAX_SUBAGENT_TASKS,
                        "description": "Independent tasks; may run concurrently. Results are returned in input order.",
                        "items": {
                            "type": "object",
                            "properties": {
                                "intent": {
                                    "type": "string",
                                    "minLength": 1,
                                    "description": format!("Required nonblank objective; runtime maximum is {MAX_SUBAGENT_TASK_INTENT_BYTES} UTF-8 bytes.")
                                },
                                "mode": {"type": "string", "enum": ["inspect", "standard"], "description": "Select inspect for read-only discovery: only local/skill read and grep; no shell, tests, edits, network, MCP or delegation. Fixed for the task; implementation requires a separate authorized standard task. Omission means standard, still subject to inherited/profile restrictions."},
                                "agent": {"type": "string", "description": "Optional label/persona included with the task; it does not select an identity profile."},
                                (arg_key::IDENTITY): {"type": "string", "description": "Optional profile ID from available identities listed in the system prompt. IDs use ASCII letters, digits, `_`, or `-`; availability is dynamic."},
                                "context": {
                                    "type": "string",
                                    "description": format!("Optional self-contained exact instructions and relevant context; runtime maximum is {MAX_SUBAGENT_TASK_CONTEXT_BYTES} UTF-8 bytes.")
                                },
                                "cwd": {"type": "string", "description": "Optional existing child directory; defaults to the parent cwd. Relative paths resolve from the parent cwd; absolute behavior follows tools.subagents.absolute_paths."}
                            },
                            "required": ["intent"],
                            "additionalProperties": false
                        }
                    },
                    (arg_key::CONCURRENCY): {
                        "type": "integer",
                        "minimum": 1,
                        "maximum": MAX_SUBAGENT_CONCURRENCY,
                        "description": format!("Optional worker count from 1 to {MAX_SUBAGENT_CONCURRENCY}; defaults to {DEFAULT_SUBAGENT_CONCURRENCY}. Effective workers are capped by task count.")
                    }
                },
                "required": [arg_key::TASKS],
                "additionalProperties": false,
                "x-defaultConcurrency": DEFAULT_SUBAGENT_CONCURRENCY,
                "x-maxTasks": MAX_SUBAGENT_TASKS,
                "x-maxConcurrency": MAX_SUBAGENT_CONCURRENCY,
                "x-taskIntentMaxBytes": MAX_SUBAGENT_TASK_INTENT_BYTES,
                "x-taskContextMaxBytes": MAX_SUBAGENT_TASK_CONTEXT_BYTES
            }),
            Self::Web => json!({
                "type": "object",
                "properties": {
                    "operation": {"type":"string", "enum":["search","open"]},
                    "query": {"type":["string","null"], "minLength":1,"maxLength":512,"description":"Required for search. Omit for open."},
                    "domainFilter": {"type":["array","null"], "maxItems":super::exa::MAX_DOMAINS, "items":{"type":"string","minLength":1,"maxLength":super::exa::MAX_DOMAIN_CHARS + 1}, "description":"Exa search only; rejected for active openai-codex. Bare ASCII domains; prefix '-' to exclude. Domain portion at most 253 characters, labels at most 63. No schemes, paths, ports or whitespace."},
                    "recencyFilter": {"type":["string","null"], "enum":["day","week","month","year",null], "description":"Exa search only; rejected for active openai-codex. Publication-date window: past 1, 7, 30 or 365 days, measured from the current UTC date; not crawl freshness."},
                    "url": {"type":["string","null"], "minLength":1,"maxLength":2048,"description":"Public HTTP(S) URL for open; no credentials or private networks."},
                    "reference": {"type":["string","null"], "minLength":1,"maxLength":80,"description":"Stable web reference from a prior result; alternative to URL for cache-only open."},
                    "limit": {"type":["integer","null"], "minimum":1,"maximum":10,"description":"Search results; default 5. Codex search treats this as a source-count target, not a guaranteed count. Omit for open."}
                },
                "required": ["operation"],
                "additionalProperties": false,
                "x-outputMaxBytes": OUTPUT_MAX_BYTES
            }),
            Self::MagiControl => json!({
                "type": "object",
                "properties": {
                    (arg_key::ACTION): {"type": "string", "enum": ["compact", "context_usage"], "description": "Internal action to run immediately."},
                    (arg_key::CONTEXT): {
                        "type": "string",
                        "minLength": 1,
                        "maxLength": MAGI_CONTROL_CONTEXT_MAX_CHARS,
                        "description": "Only used with action compact: optional facts to preserve in the compaction summary. Do not send for context_usage; it will be ignored."
                    }
                },
                "required": [arg_key::ACTION],
                "additionalProperties": false
            }),
            Self::SessionHistory => json!({
                "type": "object",
                "properties": {
                    (arg_key::ACTION): {"type": "string", "enum": ["list", "get"], "description": "list summary entries, or get one saved record."},
                    "before_event_id": {"type": ["string", "null"], "minLength": 1, "description": "list only: return entries older than this entry; use next_cursor from the previous page."},
                    "type": {"type": ["string", "null"], "enum": ["user_input", "assistant_output", "tool_call", null], "description": "list only: return only this entry type."},
                    (arg_key::QUERY): {"type": ["string", "null"], "minLength": 1, "description": "list only: case-insensitive literal text that the summary must contain."},
                    (arg_key::LIMIT): {"type": ["integer", "null"], "minimum": 1, "maximum": super::session_history::LIST_MAX_LIMIT, "description": format!("list only: entries per page; defaults to {}.", super::session_history::LIST_DEFAULT_LIMIT)},
                    "event_id": {"type": ["string", "null"], "minLength": 1, "description": "get only: event_id of a listed entry."},
                    "include_result": {"type": ["boolean", "null"], "description": "get only: for tool_call entries, also return the tool result."},
                    (arg_key::OFFSET): {"type": ["integer", "null"], "minimum": 0, "description": format!("get only: byte offset from next_offset of the previous page; pages hold up to {} bytes.", super::session_history::GET_PAGE_BYTES)}
                },
                "required": [arg_key::ACTION],
                "additionalProperties": false
            }),
        };
        super::contract::with_required_intent(parameters)
    }

    pub(crate) fn provider_definition_json(self) -> Value {
        json!({
            "type": "function",
            "name": self.canonical_name(),
            "description": self.description(),
            "parameters": self.parameters_json()
        })
    }

    /// Compact field list (required first, enum values inline) plus one valid call, for argument errors.
    pub(crate) fn argument_hint(self, include_intent: bool) -> String {
        let mut parameters = self.parameters_json();
        if !include_intent {
            super::contract::remove_intent(&mut parameters);
        }
        let required = parameters["required"]
            .as_array()
            .cloned()
            .unwrap_or_default();
        let mut fields = parameters["properties"]
            .as_object()
            .into_iter()
            .flatten()
            .map(|(name, schema)| {
                let is_required = required.iter().any(|field| field == name);
                let mut field = name.clone();
                if let Some(values) = schema["enum"].as_array() {
                    let values = values
                        .iter()
                        .filter_map(Value::as_str)
                        .map(|value| format!("'{value}'"))
                        .collect::<Vec<_>>();
                    field = format!("{field}: {}", values.join("|"));
                }
                if is_required {
                    field.push_str(" (required)");
                }
                (!is_required, field)
            })
            .collect::<Vec<_>>();
        fields.sort_by_key(|(optional, _)| *optional);
        let fields = fields
            .into_iter()
            .map(|(_, field)| field)
            .collect::<Vec<_>>()
            .join(", ");
        let name = self.canonical_name();
        let example = self.argument_example();
        // Every example starts with intent, so Code Mode drops its first field.
        let example = match example.split_once(',') {
            Some((_, rest)) if !include_intent => format!("{{{rest}"),
            _ => example.to_owned(),
        };
        format!(
            "{name} accepts {{{fields}}}. Example: {example}. In Code Mode, tools.describe('{name}') returns the full schema."
        )
    }

    fn argument_example(self) -> &'static str {
        match self {
            Self::Read => r#"{"intent":"Read the parser","paths":["src/main.rs:1-80"]}"#,
            Self::ListenAudio => {
                r#"{"intent":"Review impact","path":"impact.wav","prompt":"Describe the attack and decay"}"#
            }
            Self::ViewImage => {
                r#"{"intent":"Inspect screenshot","path":"/tmp/screen.png","prompt":"Describe the error dialog"}"#
            }
            Self::Bash => r#"{"intent":"List sources","command":"ls src","timeout":30}"#,
            Self::BashJob => {
                r#"{"intent":"Read new job output","action":"output","job_id":"<job_id>","wait_seconds":5}"#
            }
            Self::HashEdit => {
                r#"{"intent":"Fix a typo","input":"[src/app.rs#A1B2]\nSWAP 10.=10:\n+let total = 1;"}"#
            }
            Self::Write => r#"{"intent":"Create notes","path":"notes.md","content":"text"}"#,
            Self::Grep => {
                r#"{"intent":"Find callers","patterns":["parse_args"],"path":"src","mode":"raw","context":2}"#
            }
            Self::Subagents => {
                r#"{"intent":"Delegate review","tasks":[{"intent":"Review src/tools for bugs","mode":"inspect"}]}"#
            }
            Self::Web => {
                r#"{"intent":"Search docs","operation":"search","query":"serde deny_unknown_fields"}"#
            }
            Self::MagiControl => r#"{"intent":"Check context use","action":"context_usage"}"#,
            Self::SessionHistory => {
                r#"{"intent":"Find the earlier build error","action":"list","type":"tool_call","query":"cargo"}"#
            }
        }
    }
}

static MVP_TOOL_DEFINITIONS_JSON: OnceLock<Value> = OnceLock::new();
static MVP_TOOL_DEFINITIONS_WITHOUT_SUBAGENTS_JSON: OnceLock<Value> = OnceLock::new();

fn build_tool_definitions_json(include_subagents: bool, disabled_tools: &HashSet<String>) -> Value {
    Value::Array(
        MVP_TOOL_CAPABILITIES
            .iter()
            .filter(|tool| {
                (include_subagents || **tool != ToolCapability::Subagents)
                    && !disabled_tools.contains(tool.canonical_name())
                    && (**tool != ToolCapability::ListenAudio || super::listen_audio::enabled())
                    && (**tool != ToolCapability::BashJob
                        || !disabled_tools.contains(tool_name::BASH))
            })
            .map(|tool| tool.provider_definition_json())
            .collect(),
    )
}

fn build_mvp_tool_definitions_json() -> Value {
    build_tool_definitions_json(true, &HashSet::new())
}

fn build_mvp_tool_definitions_without_subagents_json() -> Value {
    build_tool_definitions_json(false, &HashSet::new())
}

pub(crate) fn mvp_tool_definitions_json() -> Value {
    MVP_TOOL_DEFINITIONS_JSON
        .get_or_init(build_mvp_tool_definitions_json)
        .clone()
}

pub(crate) fn mvp_tool_definitions_json_with_subagents(include_subagents: bool) -> Value {
    if include_subagents {
        mvp_tool_definitions_json()
    } else {
        MVP_TOOL_DEFINITIONS_WITHOUT_SUBAGENTS_JSON
            .get_or_init(build_mvp_tool_definitions_without_subagents_json)
            .clone()
    }
}

pub(crate) fn tool_definitions_json_with_dynamic(
    include_subagents: bool,
    dynamic_definitions: &[Value],
    disabled_tools: &HashSet<String>,
) -> Value {
    if dynamic_definitions.is_empty() && disabled_tools.is_empty() {
        return mvp_tool_definitions_json_with_subagents(include_subagents);
    }
    let mut definitions = build_tool_definitions_json(include_subagents, disabled_tools)
        .as_array()
        .cloned()
        .unwrap_or_default();
    definitions.extend(dynamic_definitions.iter().filter_map(|definition| {
        let name = definition.get("name")?.as_str()?;
        (!disabled_tools.contains(name)).then(|| definition.clone())
    }));
    Value::Array(definitions)
}
