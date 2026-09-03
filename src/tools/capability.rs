use super::exa::{TOOL_OUTPUT_MAX_BYTES, WEB_INLINE_QUERY_MAX_BYTES, WEB_INLINE_SOURCE_MAX_BYTES};
use super::repo_map::OUTPUT_BYTES_PER_TOKEN;
use super::{
    args::{
        AST_GREP_DEFAULT_LIMIT, AST_GREP_MAX_LIMIT, AST_GREP_STDERR_MAX_BYTES,
        AST_GREP_STDOUT_MAX_BYTES, AST_GREP_TIMEOUT_SECS, BASH_STDERR_MAX_BYTES,
        BASH_STDOUT_MAX_BYTES, BROWSER_STDERR_MAX_BYTES, BROWSER_STDOUT_MAX_BYTES,
        BROWSER_TIMEOUT_SECS, BrowserModeArg, CODE_SEARCH_DEFAULT_MAX_TOKENS,
        CODE_SEARCH_MAX_MAX_TOKENS, CODE_SEARCH_MIN_MAX_TOKENS, FILE_EDIT_TARGET_MAX_BYTES,
        FILE_EDIT_TEXT_MAX_BYTES, FILE_READ_DEFAULT_LINES, FILE_READ_MAX_BYTES,
        FILE_READ_MAX_FILES, FILE_READ_MAX_LINES, FILE_WRITE_MAX_BYTES, FIND_DEFAULT_LIMIT,
        FIND_MAX_LIMIT, GREP_DEADLINE_SECS, GREP_DEFAULT_LIMIT, GREP_MAX_CONTEXT,
        GREP_MAX_FILE_BYTES, GREP_MAX_FILES, GREP_MAX_LIMIT, GREP_MAX_OFFSET,
        GREP_MAX_PATTERN_BYTES, GREP_MAX_PATTERN_CHARS, GREP_MAX_PATTERN_TOTAL_BYTES,
        GREP_MAX_PATTERNS, GREP_MAX_SCAN_BYTES, GREP_OUTPUT_MAX_BYTES, GREP_RANKED_PER_FILE,
        REPO_MAP_DEFAULT_MAX_TOKENS, REPO_MAP_MAX_FILE_BYTES, REPO_MAP_MAX_FILES,
        REPO_MAP_MAX_MAX_TOKENS, REPO_MAP_MAX_REFS_PER_FILE, REPO_MAP_MAX_SYMBOLS_PER_FILE,
        REPO_MAP_MIN_MAX_TOKENS, VIEW_IMAGE_RESPONSE_MAX_BYTES, WEB_EXTRACT_MAX_ATTRIBUTE_CHARS,
        WEB_EXTRACT_MAX_FIELD_NAME_CHARS, WEB_EXTRACT_MAX_FIELDS, WEB_EXTRACT_MAX_INPUT_BYTES,
        WEB_EXTRACT_MAX_LIMIT, WEB_EXTRACT_MAX_OFFSET, WEB_EXTRACT_MAX_QUERY_CHARS,
        WEB_EXTRACT_MAX_SELECTOR_CHARS, WEB_EXTRACT_MAX_URL_CHARS, WEB_EXTRACT_STDERR_MAX_BYTES,
        WEB_EXTRACT_STDOUT_MAX_BYTES, WEB_EXTRACT_TIMEOUT_SECS, WEB_SEARCH_DEFAULT_INCLUDE_CONTENT,
        WEB_SEARCH_DEFAULT_RESULTS, WEB_SEARCH_MAX_DOMAIN_CHARS,
        WEB_SEARCH_MAX_DOMAIN_FILTER_ITEM_CHARS, WEB_SEARCH_MAX_DOMAINS, WEB_SEARCH_MAX_QUERIES,
        WEB_SEARCH_MAX_RESULTS, WebExtractOperation,
    },
    contract::{
        BASH_DISPATCH_ALIASES, FIND_DISPATCH_ALIASES, GREP_DISPATCH_ALIASES, arg_key, tool_name,
    },
    descriptions,
};
use crate::config::{DEFAULT_VIEW_IMAGE_MAX_IMAGE_BYTES, MAX_VIEW_IMAGE_MAX_IMAGE_BYTES};
use crate::subagents::{
    DEFAULT_SUBAGENT_CONCURRENCY, MAX_SUBAGENT_CONCURRENCY, MAX_SUBAGENT_TASK_CONTEXT_BYTES,
    MAX_SUBAGENT_TASK_INTENT_BYTES, MAX_SUBAGENT_TASKS,
};
use serde_json::{Value, json};
use std::{collections::HashSet, sync::OnceLock};
const HASH_EDIT_INPUT_DESCRIPTION: &str = "Hashline patch text. Before editing, read each target without :raw. Use the latest [PATH#TAG] from that read and only line anchors displayed under that tag. Before another anchored edit, re-read the affected file. REM has no reusable tag. After an error or unexpected result, inspect touched files, re-read them, and rebuild the patch instead of replaying it.\n\nEach file section starts [PATH#TAG].\n\nBody operations:\nSWAP N.=M: replaces inclusive lines N..M.\nSWAP.BLK N: replaces the syntax block starting at N.\nINS.PRE N: and INS.POST N: insert around line N.\nINS.BLK.POST N: inserts after the block starting at N.\nINS.HEAD: and INS.TAIL: insert at file boundaries.\n\nBodyless operations:\nDEL N or DEL N.=M deletes lines.\nDEL.BLK N deletes a syntax block.\nMV DEST moves the file after line edits.\nREM deletes the file and must be the section's only operation.\n\nAll line numbers refer to the original tagged snapshot; never shift later hunk numbers. .BLK supports Rust, Python, TypeScript/TSX, and Go.\n\nEvery body row is +TEXT. The first + is removed. + means a blank line; use ++text or +-text for content beginning with + or -. Bodies contain final content, never diff context, -old rows, hashline prefixes, or unchanged surrounding lines.\n\nExample:\n[src/app.rs#A1B2]\nSWAP 10.=12:\n+fn main() {\n+    println!(\"ok\");\n+}\nDEL 25:";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ToolCapability {
    Read,
    ViewImage,
    Bash,
    HashEdit,
    Write,
    Grep,
    Find,
    ListFiles,
    RepoMap,
    Subagents,
    Browser,
    WebSearch,
    CodeSearch,
    AstGrep,
    WebExtract,
}

pub(crate) const ALL_TOOL_CAPABILITIES: [ToolCapability; 15] = [
    ToolCapability::Read,
    ToolCapability::ViewImage,
    ToolCapability::Bash,
    ToolCapability::Browser,
    ToolCapability::HashEdit,
    ToolCapability::Write,
    ToolCapability::Grep,
    ToolCapability::Find,
    ToolCapability::ListFiles,
    ToolCapability::RepoMap,
    ToolCapability::Subagents,
    ToolCapability::WebSearch,
    ToolCapability::CodeSearch,
    ToolCapability::AstGrep,
    ToolCapability::WebExtract,
];

pub(crate) const MVP_TOOL_CAPABILITIES: [ToolCapability; 14] = [
    ToolCapability::Read,
    ToolCapability::ViewImage,
    ToolCapability::Bash,
    ToolCapability::Browser,
    ToolCapability::HashEdit,
    ToolCapability::Write,
    ToolCapability::Grep,
    ToolCapability::Find,
    ToolCapability::ListFiles,
    ToolCapability::RepoMap,
    ToolCapability::Subagents,
    ToolCapability::WebSearch,
    ToolCapability::CodeSearch,
    ToolCapability::AstGrep,
];

impl ToolCapability {
    pub fn canonical_name(self) -> &'static str {
        match self {
            Self::Read => tool_name::READ,
            Self::ViewImage => tool_name::VIEW_IMAGE,
            Self::Bash => tool_name::BASH,
            Self::Browser => tool_name::BROWSER,
            Self::HashEdit => tool_name::HASH_EDIT,
            Self::Write => tool_name::WRITE,
            Self::Grep => tool_name::GREP,
            Self::Find => tool_name::FIND,
            Self::ListFiles => tool_name::LIST_FILES,
            Self::RepoMap => tool_name::REPO_MAP,
            Self::Subagents => tool_name::SUBAGENTS,
            Self::WebSearch => tool_name::WEB_SEARCH,
            Self::CodeSearch => tool_name::CODE_SEARCH,
            Self::AstGrep => tool_name::AST_GREP,
            Self::WebExtract => tool_name::WEB_EXTRACT,
        }
    }

    pub fn aliases(self) -> &'static [&'static str] {
        match self {
            Self::Bash => BASH_DISPATCH_ALIASES,
            Self::Grep => GREP_DISPATCH_ALIASES,
            Self::Find => FIND_DISPATCH_ALIASES,
            _ => &[],
        }
    }

    pub fn from_dispatch_name(name: &str) -> Option<Self> {
        ALL_TOOL_CAPABILITIES
            .iter()
            .copied()
            .find(|tool| tool.canonical_name() == name || tool.aliases().contains(&name))
    }

    pub(crate) fn description(self) -> &'static str {
        descriptions::get(self)
    }

    pub(crate) fn description_with_web_extract_available(
        self,
        web_extract_available: bool,
    ) -> &'static str {
        if web_extract_available {
            return descriptions::get_with_web_extract_available(self, true);
        }
        self.description()
    }

    fn parameters_json_with_web_extract_available(self, web_extract_available: bool) -> Value {
        match self {
            Self::Read => json!({
                "type": "object",
                "properties": {
                    (arg_key::PATHS): {
                        "type": "array",
                        "minItems": 1,
                        "maxItems": FILE_READ_MAX_FILES,
                        "items": {"type": "string", "minLength": 1},
                        "description": if web_extract_available {
                            "Ordered targets: local files, http(s) URLs, skill://<name>[/relative-reference], session://<id>, issue://<number>, or pr://<number>. Selectors: :N, :N-M, :-M, :N+, :N+K, and :raw; combine :raw with one line selector, such as :raw:N-M. Any selector overrides offset and limit for that target. :raw disables local hashline formatting and anchors only; safety processing, limits, and multi-resource framing remain. Aggregate output reports truncated or omitted targets. For static HTML DOM/selectors, rows, or tables, use web_extract; use browser for JavaScript or interaction."
                        } else {
                            "Ordered targets: local files, http(s) URLs, skill://<name>[/relative-reference], session://<id>, issue://<number>, or pr://<number>. Selectors: :N, :N-M, :-M, :N+, :N+K, and :raw; combine :raw with one line selector, such as :raw:N-M. Any selector overrides offset and limit for that target. :raw disables local hashline formatting and anchors only; safety processing, limits, and multi-resource framing remain. Aggregate output reports truncated or omitted targets."
                        }
                    },
                    (arg_key::OFFSET): {"type": "integer", "minimum": 1, "description": "Legacy 1-based starting line for local files without selectors; defaults to 1."},
                    (arg_key::LIMIT): {"type": "integer", "minimum": 1, "maximum": FILE_READ_MAX_LINES, "description": "Legacy line count per local file without selectors; defaults to 400, maximum 2000."}
                },
                "required": [arg_key::PATHS],
                "additionalProperties": false,
                "x-defaultOffset": 1,
                "x-defaultLimit": FILE_READ_DEFAULT_LINES,
                "x-maxBytes": FILE_READ_MAX_BYTES,
                "x-maxLines": FILE_READ_MAX_LINES,
                "x-maxFiles": FILE_READ_MAX_FILES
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
                        "description": if web_extract_available {
                            "Shell command to run. For HTTP, use this only for explicit/custom methods, headers, bodies, redirect control, binary/downloads, or private/local services; do not use bash for static HTML extraction; use web_extract instead. Never block or rewrite curl."
                        } else {
                            "Shell command to run."
                        }
                    },
                    (arg_key::TIMEOUT): {"type": "integer", "minimum": 1, "maximum": 300, "description": "Timeout in seconds; defaults to 30."}
                },
                "required": [arg_key::COMMAND],
                "additionalProperties": false,
                "x-stdoutMaxBytes": BASH_STDOUT_MAX_BYTES,
                "x-stderrMaxBytes": BASH_STDERR_MAX_BYTES,
                "x-notSandboxed": true
            }),
            Self::Browser => json!({
                "type": "object",
                "properties": {
                    (arg_key::COMMAND): {
                        "type": "string",
                        "minLength": 1,
                        "description": if web_extract_available {
                            "One command: open <url>; snapshot; click <@ref>; fill|type <@ref> <text>; select <@ref> <value>; press <key>; scroll <up|down|left|right> [px]; get text [@ref]|url|title; wait <@ref|ms>; screenshot [--full]; close. Use snapshot refs for actions and re-snapshot after page changes. Page state persists across calls. Screenshots return a path; inspect it with view_image. Close managed pages, but do not close an attached browser unless requested. Prefer web_extract for static HTML DOM/selectors, rows, or tables."
                        } else {
                            "One command: open <url>; snapshot; click <@ref>; fill|type <@ref> <text>; select <@ref> <value>; press <key>; scroll <up|down|left|right> [px]; get text [@ref]|url|title; wait <@ref|ms>; screenshot [--full]; close. Use snapshot refs for actions and re-snapshot after page changes. Page state persists across calls. Screenshots return a path; inspect it with view_image. Close managed pages, but do not close an attached browser unless requested."
                        }
                    },
                    (arg_key::MODE): {"type": ["string", "null"], "enum": BrowserModeArg::external_names().map(Value::from).chain(std::iter::once(Value::Null)).collect::<Vec<_>>(), "description": "Transport for this call. Use null for the default headless mode, headed for requested visible UI, or connect for an existing browser. Repeat non-default transport settings on follow-up calls."},
                    (arg_key::CONNECT_URL): {"type": ["string", "null"], "minLength": 1, "description": "Existing CDP http(s) or ws(s) endpoint. Use a URL with connect mode and null otherwise; repeat the URL on every connect call."},
                    (arg_key::IGNORE_HTTPS_ERRORS): {"type": ["boolean", "null"], "description": "Ignore certificate errors in managed headless or headed mode. Use true to enable and false or null for the default. Connect mode accepts false or null; true is invalid."}
                },
                "required": [arg_key::COMMAND, arg_key::MODE, arg_key::CONNECT_URL, arg_key::IGNORE_HTTPS_ERRORS],
                "additionalProperties": false,
                "x-timeoutSeconds": BROWSER_TIMEOUT_SECS,
                "x-stdoutMaxBytes": BROWSER_STDOUT_MAX_BYTES,
                "x-stderrMaxBytes": BROWSER_STDERR_MAX_BYTES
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
                    (arg_key::MODE): {"type": "string", "enum": ["ranked", "raw"], "description": format!("Optional output mode; defaults to ranked. Ranked results are grouped by file, heuristically ordered, and limited to {GREP_RANKED_PER_FILE} primary matches per file. Raw results are deterministic path/line records and exhaustive only within read, traversal, scan-time, and output budgets; raw pagination uses one extra match as lookahead.")},
                    (arg_key::LIMIT): {"type": "integer", "minimum": 1, "maximum": GREP_MAX_LIMIT, "description": format!("primary matching lines per page; defaults to {GREP_DEFAULT_LIMIT}. Context rows do not consume this limit.")},
                    (arg_key::OFFSET): {"type": "integer", "minimum": 0, "maximum": GREP_MAX_OFFSET, "description": format!("Number of primary matching lines to skip for pagination; defaults to 0 and is capped at {GREP_MAX_OFFSET}. has_more and next_offset count primary rows only.")},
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
            Self::Find => json!({
                "type": "object",
                "properties": {
                    (arg_key::QUERY): {"type": "string", "minLength": 1, "maxLength": 512, "description": "Case-insensitive fuzzy terms matched against full paths; every whitespace-separated term must match. Glob syntax is unsupported."},
                    (arg_key::PATH): {"type": "string", "description": "Existing directory to search; defaults to cwd. Relative paths resolve from cwd; outside-cwd absolute paths follow tools.find.absolute_paths."},
                    (arg_key::KIND): {"type": "string", "enum": ["files", "directories", "mixed"], "description": "Path kinds to return; defaults to files."},
                    (arg_key::LIMIT): {"type": "integer", "minimum": 1, "maximum": FIND_MAX_LIMIT, "description": "Maximum ranked matches returned; defaults to 50."},
                    (arg_key::OFFSET): {"type": "integer", "minimum": 0, "description": "Ranked matches to skip for pagination; defaults to 0."}
                },
                "required": [arg_key::QUERY],
                "additionalProperties": false,
                "x-defaultLimit": FIND_DEFAULT_LIMIT
            }),
            Self::ListFiles => json!({
                "type": "object",
                "properties": {
                    (arg_key::PATH): {"type": "string", "minLength": 1, "description": "Existing directory to list. Relative paths resolve from cwd; outside-cwd absolute paths follow tools.list_files.absolute_paths."},
                    (arg_key::INCLUDE_DIRECTORIES): {"type": "boolean", "description": "Also return direct child directories; defaults to false."}
                },
                "required": [arg_key::PATH],
                "additionalProperties": false
            }),
            Self::RepoMap => json!({
                "type": "object",
                "properties": {
                    (arg_key::PATH): {"type": "string", "minLength": 1, "description": "Optional existing file or directory to scan; defaults to the active cwd. Relative paths resolve from cwd; absolute paths follow tools.repo_map.absolute_paths. Recognized source files are Rust, Python, TypeScript, TSX, and Go."},
                    (arg_key::QUERY): {"type": "string", "minLength": 1, "maxLength": 512, "description": "Optional case-insensitive substring ranking boost for symbol names and relative paths; it is not a filter. Whitespace-only values are ignored. Schema maxLength is 512 characters; runtime also rejects values exceeding 512 UTF-8 bytes."},
                    (arg_key::MAX_TOKENS): {"type": "integer", "minimum": REPO_MAP_MIN_MAX_TOKENS, "maximum": REPO_MAP_MAX_MAX_TOKENS, "description": "Optional approximate output budget; defaults to 4096. Range 512–20000. Output may be truncated; rendering uses roughly maxTokens × 4 UTF-8 bytes."}
                },
                "additionalProperties": false,
                "x-defaultMaxTokens": REPO_MAP_DEFAULT_MAX_TOKENS,
                "x-maxFiles": REPO_MAP_MAX_FILES,
                "x-maxFileBytes": REPO_MAP_MAX_FILE_BYTES,
                "x-maxSymbolsPerFile": REPO_MAP_MAX_SYMBOLS_PER_FILE,
                "x-maxReferencesPerFile": REPO_MAP_MAX_REFS_PER_FILE,
                "x-outputBytesPerToken": OUTPUT_BYTES_PER_TOKEN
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
            Self::WebSearch => json!({
                "type": "object",
                "properties": {
                    (arg_key::QUERIES): {"type": "array", "minItems": 1, "maxItems": WEB_SEARCH_MAX_QUERIES, "description": "Queries are trimmed and nonblank at runtime; use one item for a single search or multiple items to batch searches. Multiple items are processed sequentially in input order.", "items": {"type": "string", "minLength": 1, "maxLength": 512}},
                    (arg_key::NUM_RESULTS): {"type": "integer", "minimum": 1, "maximum": WEB_SEARCH_MAX_RESULTS, "description": "Optional results per query; defaults to 5."},
                    (arg_key::INCLUDE_CONTENT): {"type": "boolean", "description": "Optional inclusion of bounded inline source content; normal search-result snippets still exist. Defaults to false."},
                    (arg_key::RECENCY_FILTER): {"type": "string", "enum": ["day", "week", "month", "year"], "description": "Optional publication recency window."},
                    (arg_key::DOMAIN_FILTER): {"type": "array", "maxItems": WEB_SEARCH_MAX_DOMAINS, "description": "Up to 20 bare ASCII domains; each query item is at most 512 characters. A domain portion is at most 253 characters; an optional leading '-' for exclusions adds one character (254 total). Runtime rejects a 254-character bare include domain.", "items": {"type": "string", "minLength": 1, "maxLength": WEB_SEARCH_MAX_DOMAIN_FILTER_ITEM_CHARS}}
                },
                "required": [arg_key::QUERIES],
                "additionalProperties": false,
                "x-defaultNumResults": WEB_SEARCH_DEFAULT_RESULTS,
                "x-defaultIncludeContent": WEB_SEARCH_DEFAULT_INCLUDE_CONTENT,
                "x-maxInlineSourceBytes": WEB_INLINE_SOURCE_MAX_BYTES,
                "x-maxInlineQueryBytes": WEB_INLINE_QUERY_MAX_BYTES,
                "x-maxDomainChars": WEB_SEARCH_MAX_DOMAIN_CHARS,
                "x-outputMaxBytes": TOOL_OUTPUT_MAX_BYTES
            }),
            Self::CodeSearch => json!({
                "type": "object",
                "properties": {
                    (arg_key::QUERY): {"type": "string", "minLength": 1, "maxLength": 512, "description": "Programming topic or question to research; maxTokens is an approximate output budget and may be truncated at roughly 4 UTF-8 bytes per unit."},
                    (arg_key::MAX_TOKENS): {"type": "integer", "minimum": CODE_SEARCH_MIN_MAX_TOKENS, "maximum": CODE_SEARCH_MAX_MAX_TOKENS, "description": "Approximate output budget; defaults to 5000. Rendering uses roughly maxTokens × 4 UTF-8 bytes and may truncate."}
                },
                "required": [arg_key::QUERY],
                "additionalProperties": false,
                "x-defaultMaxTokens": CODE_SEARCH_DEFAULT_MAX_TOKENS,
                "x-outputMaxBytes": 49152
            }),
            Self::AstGrep => json!({
                "type": "object",
                "properties": {
                    (arg_key::PATTERN): {"type": "string", "minLength": 1, "description": "AST pattern. $X matches one named node; $$$X matches zero or more nodes."},
                    (arg_key::LANGUAGE): {"type": "string", "description": "Language hint; inferred from file extensions when omitted."},
                    (arg_key::PATH): {"type": "string", "description": "File or directory to search; relative paths and the default resolve from cwd."},
                    (arg_key::REWRITE): {"type": "string", "description": "Replacement pattern; may reuse pattern metavariables. Previews a diff without modifying files."},
                    (arg_key::LIMIT): {"type": "integer", "minimum": 1, "maximum": AST_GREP_MAX_LIMIT}
                },
                "required": [arg_key::PATTERN],
                "additionalProperties": false,
                "x-defaultLimit": AST_GREP_DEFAULT_LIMIT,
                "x-timeoutSeconds": AST_GREP_TIMEOUT_SECS,
                "x-stdoutMaxBytes": AST_GREP_STDOUT_MAX_BYTES,
                "x-stderrMaxBytes": AST_GREP_STDERR_MAX_BYTES
            }),
            Self::WebExtract => json!({
                "type": "object",
                "properties": {
                    (arg_key::URL): {
                        "type": "string",
                        "minLength": 1,
                        "maxLength": WEB_EXTRACT_MAX_URL_CHARS,
                        "description": "Public http(s) URL for a successful HTML response; credentials are not allowed."
                    },
                    (arg_key::OPERATION): {
                        "type": "string",
                        "enum": WebExtractOperation::external_names().collect::<Vec<_>>(),
                        "description": "Extraction operation. Runtime enforces which query, selector, attribute, fields, limit, and offset combinations each operation accepts."
                    },
                    (arg_key::QUERY): {"type": ["string", "null"], "minLength": 1, "maxLength": WEB_EXTRACT_MAX_QUERY_CHARS, "description": "Text query for locate; use null for other operations."},
                    (arg_key::SELECTOR): {"type": ["string", "null"], "minLength": 1, "maxLength": WEB_EXTRACT_MAX_SELECTOR_CHARS, "description": "CSS selector for text, attribute, count, rows, or table extraction; use null for outline and locate."},
                    (arg_key::ATTRIBUTE): {"type": ["string", "null"], "minLength": 1, "maxLength": WEB_EXTRACT_MAX_ATTRIBUTE_CHARS, "description": "HTML attribute name for attribute extraction; use null for other operations."},
                    (arg_key::FIELDS): {
                        "type": ["array", "null"],
                        "minItems": 1,
                        "maxItems": WEB_EXTRACT_MAX_FIELDS,
                        "description": "Structured row fields; use an array for rows and null for other operations.",
                        "items": {
                            "type": "object",
                            "properties": {
                                "name": {"type": "string", "minLength": 1, "maxLength": WEB_EXTRACT_MAX_FIELD_NAME_CHARS},
                                (arg_key::SELECTOR): {"type": "string", "maxLength": WEB_EXTRACT_MAX_SELECTOR_CHARS},
                                (arg_key::ATTRIBUTE): {"type": ["string", "null"], "minLength": 1, "maxLength": WEB_EXTRACT_MAX_ATTRIBUTE_CHARS, "description": "Attribute to extract for this field; use null for text content."}
                            },
                            "required": ["name", arg_key::SELECTOR, arg_key::ATTRIBUTE],
                            "additionalProperties": false
                        }
                    },
                    (arg_key::LIMIT): {"type": ["integer", "null"], "minimum": 1, "maximum": WEB_EXTRACT_MAX_LIMIT, "description": "Bounded result count; use null when omitted or for count."},
                    (arg_key::OFFSET): {"type": ["integer", "null"], "minimum": 0, "maximum": WEB_EXTRACT_MAX_OFFSET, "description": "Bounded result offset; use null when omitted or for count."}
                },
                "required": [arg_key::URL, arg_key::OPERATION, arg_key::QUERY, arg_key::SELECTOR, arg_key::ATTRIBUTE, arg_key::FIELDS, arg_key::LIMIT, arg_key::OFFSET],
                "additionalProperties": false,
                "x-inputMaxBytes": WEB_EXTRACT_MAX_INPUT_BYTES,
                "x-timeoutSeconds": WEB_EXTRACT_TIMEOUT_SECS,
                "x-stdoutMaxBytes": WEB_EXTRACT_STDOUT_MAX_BYTES,
                "x-stderrMaxBytes": WEB_EXTRACT_STDERR_MAX_BYTES
            }),
        }
    }

    pub(crate) fn provider_definition_json(self) -> Value {
        json!({
            "type": "function",
            "name": self.canonical_name(),
            "description": self.description(),
            "parameters": self.parameters_json_with_web_extract_available(false)
        })
    }

    pub(crate) fn provider_definition_json_with_web_extract_available(
        self,
        web_extract_available: bool,
    ) -> Value {
        if !web_extract_available {
            return self.provider_definition_json();
        }
        json!({
            "type": "function",
            "name": self.canonical_name(),
            "description": self.description_with_web_extract_available(true),
            "parameters": self.parameters_json_with_web_extract_available(true)
        })
    }
}

static MVP_TOOL_DEFINITIONS_JSON: OnceLock<Value> = OnceLock::new();
static MVP_TOOL_DEFINITIONS_WITHOUT_SUBAGENTS_JSON: OnceLock<Value> = OnceLock::new();

fn build_tool_definitions_json(
    include_subagents: bool,
    disabled_tools: &HashSet<String>,
    web_extract_available: bool,
) -> Value {
    Value::Array(
        MVP_TOOL_CAPABILITIES
            .iter()
            .filter(|tool| {
                (include_subagents || **tool != ToolCapability::Subagents)
                    && !disabled_tools.contains(tool.canonical_name())
            })
            .map(|tool| {
                tool.provider_definition_json_with_web_extract_available(web_extract_available)
            })
            .collect(),
    )
}

fn build_mvp_tool_definitions_json() -> Value {
    build_tool_definitions_json(true, &HashSet::new(), false)
}

fn build_mvp_tool_definitions_without_subagents_json() -> Value {
    build_tool_definitions_json(false, &HashSet::new(), false)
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
    let web_extract_available = dynamic_definitions.iter().any(|definition| {
        definition
            .get("name")
            .and_then(Value::as_str)
            .is_some_and(|name| {
                name == ToolCapability::WebExtract.canonical_name()
                    && !disabled_tools.contains(name)
            })
    });
    let mut definitions =
        build_tool_definitions_json(include_subagents, disabled_tools, web_extract_available)
            .as_array()
            .cloned()
            .unwrap_or_default();
    definitions.extend(dynamic_definitions.iter().filter_map(|definition| {
        let name = definition.get("name")?.as_str()?;
        (!disabled_tools.contains(name)).then(|| definition.clone())
    }));
    Value::Array(definitions)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn expected_markdown_description(tool: ToolCapability) -> &'static str {
        match tool {
            ToolCapability::Read => include_str!("../../prompts/tools/read.md").trim(),
            ToolCapability::ViewImage => include_str!("../../prompts/tools/view_image.md").trim(),
            ToolCapability::Bash => include_str!("../../prompts/tools/bash.md").trim(),
            ToolCapability::Browser => include_str!("../../prompts/tools/browser.md").trim(),
            ToolCapability::HashEdit => include_str!("../../prompts/tools/hash_edit.md").trim(),
            ToolCapability::Write => include_str!("../../prompts/tools/write.md").trim(),
            ToolCapability::Grep => include_str!("../../prompts/tools/grep.md").trim(),
            ToolCapability::Find => include_str!("../../prompts/tools/find.md").trim(),
            ToolCapability::ListFiles => include_str!("../../prompts/tools/list_files.md").trim(),
            ToolCapability::RepoMap => include_str!("../../prompts/tools/repo_map.md").trim(),
            ToolCapability::Subagents => include_str!("../../prompts/tools/subagents.md").trim(),
            ToolCapability::WebSearch => include_str!("../../prompts/tools/web_search.md").trim(),
            ToolCapability::CodeSearch => include_str!("../../prompts/tools/code_search.md").trim(),
            ToolCapability::AstGrep => include_str!("../../prompts/tools/ast_grep.md").trim(),
            ToolCapability::WebExtract => include_str!("../../prompts/tools/web_extract.md").trim(),
        }
    }

    #[test]
    fn web_search_prompt_is_exactly_two_non_empty_lines() {
        let prompt = include_str!("../../prompts/tools/web_search.md");
        assert_eq!(
            prompt,
            "**Tool Name**: `web_search`\nSearch current public web information; use one `queries` item for a single search or multiple items to batch searches.\n"
        );
        assert_eq!(
            prompt
                .lines()
                .filter(|line| !line.trim().is_empty())
                .count(),
            2
        );
    }

    #[test]
    fn write_prompt_is_exactly_two_non_empty_lines() {
        let prompt = include_str!("../../prompts/tools/write.md");
        assert_eq!(
            prompt,
            "**Tool Name**: `write`\nCreate or fully replace a file, creating parent directories as needed. Use `hash_edit` for anchored changes to existing files.\n"
        );
        assert_eq!(
            prompt
                .lines()
                .filter(|line| !line.trim().is_empty())
                .count(),
            2
        );
    }

    #[test]
    fn write_schema_matches_prompt_to_schema_contract() {
        let parameters = &ToolCapability::Write.provider_definition_json()["parameters"];
        assert_eq!(parameters["required"], json!(["path", "content"]));
        assert_eq!(parameters["additionalProperties"], false);
        assert_eq!(parameters["x-maxContentBytes"], json!(FILE_WRITE_MAX_BYTES));
        assert_eq!(parameters["properties"]["path"]["type"], "string");
        assert_eq!(parameters["properties"]["path"]["minLength"], json!(1));
        assert_eq!(parameters["properties"]["content"]["type"], "string");
        assert!(
            parameters["properties"]["content"]
                .get("maxLength")
                .is_none()
        );
        assert!(parameters["properties"]["content"].get("default").is_none());
    }

    #[test]
    fn descriptions_match_bundled_markdown_sources() {
        for tool in ALL_TOOL_CAPABILITIES {
            assert_eq!(tool.description(), expected_markdown_description(tool));
        }
    }

    #[test]
    fn mvp_definitions_omit_conditional_web_extract_and_routing_references() {
        let definitions = mvp_tool_definitions_json();
        let text = definitions.to_string();
        assert!(!text.contains("web_extract"), "{text}");
        assert!(!text.contains("static HTML"), "{text}");
        assert!(!text.contains("DOM/selectors"), "{text}");
        assert!(
            definitions
                .as_array()
                .unwrap()
                .iter()
                .all(|definition| definition["name"] != "web_extract")
        );
    }

    #[test]
    fn conditional_web_extract_definition_is_strict_and_routes_once() {
        let conditional_definition =
            ToolCapability::WebExtract.provider_definition_json_with_web_extract_available(true);
        let definitions = tool_definitions_json_with_dynamic(
            true,
            std::slice::from_ref(&conditional_definition),
            &HashSet::new(),
        );
        let definitions = definitions.as_array().unwrap();
        assert_eq!(
            definitions
                .iter()
                .filter(|definition| definition["name"] == "web_extract")
                .count(),
            1
        );

        for name in ["read", "bash", "browser"] {
            let definition = definitions
                .iter()
                .find(|definition| definition["name"] == name)
                .unwrap();
            assert!(
                definition["description"]
                    .as_str()
                    .unwrap()
                    .contains("web_extract")
            );
            assert!(definition["parameters"].to_string().contains("web_extract"));
        }

        let web_extract = definitions
            .iter()
            .find(|definition| definition["name"] == "web_extract")
            .unwrap();
        let parameters = &web_extract["parameters"];
        assert_eq!(parameters["type"], "object");
        assert_eq!(
            parameters["required"],
            json!([
                "url",
                "operation",
                "query",
                "selector",
                "attribute",
                "fields",
                "limit",
                "offset"
            ])
        );
        assert_eq!(parameters["additionalProperties"], false);
        assert_eq!(
            parameters["properties"]["operation"]["enum"],
            json!([
                "outline",
                "locate",
                "text",
                "attribute",
                "count",
                "rows",
                "table"
            ])
        );
        let properties = parameters["properties"].as_object().unwrap();
        assert_eq!(properties.len(), 8);
        for name in [
            "url",
            "operation",
            "query",
            "selector",
            "attribute",
            "fields",
            "limit",
            "offset",
        ] {
            assert!(properties.contains_key(name), "missing property {name}");
        }
        assert_eq!(
            properties["url"]["maxLength"],
            json!(WEB_EXTRACT_MAX_URL_CHARS)
        );
        assert_eq!(
            properties["query"]["maxLength"],
            json!(WEB_EXTRACT_MAX_QUERY_CHARS)
        );
        assert_eq!(
            properties["selector"]["maxLength"],
            json!(WEB_EXTRACT_MAX_SELECTOR_CHARS)
        );
        assert_eq!(
            properties["attribute"]["maxLength"],
            json!(WEB_EXTRACT_MAX_ATTRIBUTE_CHARS)
        );
        assert_eq!(properties["fields"]["minItems"], json!(1));
        assert_eq!(
            properties["fields"]["maxItems"],
            json!(WEB_EXTRACT_MAX_FIELDS)
        );
        assert_eq!(
            properties["fields"]["items"]["required"],
            json!(["name", "selector", "attribute"])
        );
        assert_eq!(properties["fields"]["items"]["additionalProperties"], false);
        assert_eq!(
            properties["fields"]["items"]["properties"]["name"]["maxLength"],
            json!(WEB_EXTRACT_MAX_FIELD_NAME_CHARS)
        );
        assert_eq!(properties["limit"]["maximum"], json!(WEB_EXTRACT_MAX_LIMIT));
        assert_eq!(
            properties["offset"]["maximum"],
            json!(WEB_EXTRACT_MAX_OFFSET)
        );

        let validator = jsonschema::validator_for(parameters).unwrap();
        assert!(validator.is_valid(&json!({
            "url": "https://example.com/article",
            "operation": "rows",
            "query": null,
            "selector": "article",
            "attribute": null,
            "fields": [{"name": "title", "selector": "h1", "attribute": null}],
            "limit": null,
            "offset": null
        })));
        assert!(validator.is_valid(&json!({
            "url": "https://example.com/article",
            "operation": "outline",
            "query": null,
            "selector": null,
            "attribute": null,
            "fields": null,
            "limit": 20,
            "offset": 0
        })));
        assert!(!validator.is_valid(&json!({
            "url": "https://example.com/article",
            "operation": "outline"
        })));
        assert!(!validator.is_valid(&json!({
            "url": "https://example.com/article",
            "operation": "outline",
            "query": null,
            "selector": null,
            "attribute": null,
            "fields": null,
            "limit": null,
            "offset": null,
            "flags": ["--unsafe"]
        })));
        assert!(!validator.is_valid(&json!({
            "url": "https://example.com/article",
            "operation": "invalid",
            "query": null,
            "selector": null,
            "attribute": null,
            "fields": null,
            "limit": null,
            "offset": null
        })));

        let disabled = HashSet::from(["web_extract".to_string()]);
        let disabled_definitions = tool_definitions_json_with_dynamic(
            true,
            std::slice::from_ref(&conditional_definition),
            &disabled,
        );
        let disabled_text = disabled_definitions.to_string();
        assert!(!disabled_text.contains("web_extract"), "{disabled_text}");
    }

    #[test]
    fn web_extract_schema_names_map_to_exact_runtime_variants() {
        let definition =
            ToolCapability::WebExtract.provider_definition_json_with_web_extract_available(true);
        let operation_enum = &definition["parameters"]["properties"]["operation"]["enum"];
        let expected = [
            ("outline", WebExtractOperation::Outline),
            ("locate", WebExtractOperation::Locate),
            ("text", WebExtractOperation::Text),
            ("attribute", WebExtractOperation::Attribute),
            ("count", WebExtractOperation::Count),
            ("rows", WebExtractOperation::Rows),
            ("table", WebExtractOperation::Table),
        ];

        assert_eq!(
            operation_enum,
            &json!([
                "outline",
                "locate",
                "text",
                "attribute",
                "count",
                "rows",
                "table"
            ])
        );
        let expected_names = expected.iter().map(|(name, _)| *name).collect::<Vec<_>>();
        let canonical_names = WebExtractOperation::external_names().collect::<Vec<_>>();
        assert_eq!(canonical_names, expected_names);
        let schema_names = operation_enum
            .as_array()
            .expect("operation enum array")
            .iter()
            .map(|value| value.as_str().expect("operation enum string"))
            .collect::<Vec<_>>();
        assert_eq!(schema_names, expected_names);

        for &(name, expected_variant) in &expected {
            let actual = serde_json::from_value::<WebExtractOperation>(json!(name)).unwrap();
            assert_eq!(
                actual, expected_variant,
                "wrong operation variant for {name:?}"
            );
            assert_eq!(
                expected_variant.as_str(),
                name,
                "wrong external name for {name:?}"
            );
        }
        assert!(
            serde_json::from_value::<WebExtractOperation>(json!("unknown")).is_err(),
            "unknown operation names must be rejected"
        );
    }

    #[test]
    fn browser_mode_schema_names_map_to_exact_runtime_variants_and_preserve_null() {
        let definition = ToolCapability::Browser.provider_definition_json();
        let mode_enum = &definition["parameters"]["properties"]["mode"]["enum"];
        let expected = [
            ("headless", BrowserModeArg::Headless),
            ("headed", BrowserModeArg::Headed),
            ("connect", BrowserModeArg::Connect),
        ];

        assert_eq!(mode_enum, &json!(["headless", "headed", "connect", null]));
        let values = mode_enum.as_array().expect("browser mode enum array");
        let expected_names = expected.iter().map(|(name, _)| *name).collect::<Vec<_>>();
        let canonical_names = BrowserModeArg::external_names().collect::<Vec<_>>();
        assert_eq!(canonical_names, expected_names);
        let schema_names = values
            .iter()
            .take(expected.len())
            .map(|value| value.as_str().expect("browser mode enum string"))
            .collect::<Vec<_>>();
        assert_eq!(schema_names, expected_names);
        assert_eq!(values.len(), expected.len() + 1);
        assert_eq!(values.last(), Some(&Value::Null));

        for &(name, expected_variant) in &expected {
            let actual = serde_json::from_value::<BrowserModeArg>(json!(name)).unwrap();
            assert_eq!(
                actual, expected_variant,
                "wrong browser mode variant for {name:?}"
            );
            assert_eq!(
                expected_variant.as_str(),
                name,
                "wrong external name for {name:?}"
            );
        }
        assert!(
            serde_json::from_value::<BrowserModeArg>(json!("unknown")).is_err(),
            "unknown browser mode names must be rejected"
        );
        assert!(serde_json::from_value::<BrowserModeArg>(Value::Null).is_err());
        let mode: Option<BrowserModeArg> = serde_json::from_value(Value::Null).unwrap();
        assert_eq!(mode, None);
    }

    #[test]
    fn subagents_prompt_is_exactly_two_non_empty_lines() {
        let prompt = include_str!("../../prompts/tools/subagents.md");
        assert_eq!(
            prompt,
            "**Tool Name**: `subagents`\nDelegate independent or parallel work to child agents with self-contained context. Use a listed `identity` for specialized work; the call returns after every task finishes.\n"
        );
        assert_eq!(
            prompt
                .lines()
                .filter(|line| !line.trim().is_empty())
                .count(),
            2
        );
    }

    #[test]
    fn view_image_prompt_is_exactly_two_non_empty_lines() {
        let prompt = include_str!("../../prompts/tools/view_image.md");
        assert_eq!(
            prompt,
            "**Tool Name**: `view_image`\nInspect one local image with the configured vision model; provide an absolute path and specific visual details to report.\n"
        );
        assert_eq!(
            prompt
                .lines()
                .filter(|line| !line.trim().is_empty())
                .count(),
            2
        );
    }

    #[test]
    fn view_image_schema_matches_prompt_to_schema_contract() {
        let parameters = &ToolCapability::ViewImage.provider_definition_json()["parameters"];
        assert_eq!(parameters["type"], "object");
        assert_eq!(parameters["required"], json!(["path", "prompt"]));
        assert_eq!(parameters["additionalProperties"], false);
        assert_eq!(
            parameters["x-defaultMaxImageBytes"],
            json!(DEFAULT_VIEW_IMAGE_MAX_IMAGE_BYTES)
        );
        assert_eq!(
            parameters["x-maxConfigurableImageBytes"],
            json!(MAX_VIEW_IMAGE_MAX_IMAGE_BYTES)
        );
        assert_eq!(
            parameters["x-outputMaxBytes"],
            json!(VIEW_IMAGE_RESPONSE_MAX_BYTES)
        );
        assert!(parameters.get("x-maxImageBytes").is_none());
        let properties = &parameters["properties"];
        assert_eq!(properties["path"]["type"], "string");
        assert_eq!(properties["path"]["minLength"], json!(1));
        assert_eq!(
            properties["path"]["description"],
            "Absolute path to one existing regular local PNG, JPEG, GIF, or WebP image; extensions are case-insensitive and the file signature must match the extension. The path is canonicalized; outside-cwd access follows tools.view_image.absolute_paths."
        );
        assert_eq!(properties["prompt"]["type"], "string");
        assert_eq!(properties["prompt"]["minLength"], json!(1));
        assert_eq!(
            properties["prompt"]["description"],
            "Required nonblank instructions identifying the visual details to inspect and report. Runtime trimming remains authoritative."
        );
        assert!(properties["path"].get("default").is_none());
        assert!(properties["prompt"].get("default").is_none());
    }

    #[test]
    fn subagents_schema_matches_prompt_to_schema_contract() {
        let parameters = &ToolCapability::Subagents.provider_definition_json()["parameters"];
        assert_eq!(parameters["type"], "object");
        assert_eq!(parameters["required"], json!(["tasks"]));
        assert_eq!(parameters["additionalProperties"], false);
        assert_eq!(
            parameters["x-defaultConcurrency"],
            json!(DEFAULT_SUBAGENT_CONCURRENCY)
        );
        assert_eq!(parameters["x-maxTasks"], json!(MAX_SUBAGENT_TASKS));
        assert_eq!(
            parameters["x-maxConcurrency"],
            json!(MAX_SUBAGENT_CONCURRENCY)
        );
        assert_eq!(
            parameters["x-taskIntentMaxBytes"],
            json!(MAX_SUBAGENT_TASK_INTENT_BYTES)
        );
        assert_eq!(
            parameters["x-taskContextMaxBytes"],
            json!(MAX_SUBAGENT_TASK_CONTEXT_BYTES)
        );
        assert_eq!(
            parameters
                .as_object()
                .unwrap()
                .keys()
                .map(String::as_str)
                .collect::<Vec<_>>(),
            [
                "additionalProperties",
                "properties",
                "required",
                "type",
                "x-defaultConcurrency",
                "x-maxConcurrency",
                "x-maxTasks",
                "x-taskContextMaxBytes",
                "x-taskIntentMaxBytes",
            ]
        );

        let properties = &parameters["properties"];
        let tasks = &properties["tasks"];
        assert_eq!(tasks["type"], "array");
        assert_eq!(tasks["minItems"], json!(1));
        assert_eq!(tasks["maxItems"], json!(MAX_SUBAGENT_TASKS));
        assert_eq!(
            tasks["description"],
            "Independent tasks; may run concurrently. Results are returned in input order."
        );
        let item = &tasks["items"];
        assert_eq!(item["required"], json!(["intent"]));
        assert_eq!(item["additionalProperties"], false);
        let item_properties = &item["properties"];
        assert_eq!(item_properties["intent"]["type"], "string");
        assert_eq!(item_properties["intent"]["minLength"], json!(1));
        assert_eq!(
            item_properties["intent"]["description"],
            format!(
                "Required nonblank objective; runtime maximum is {MAX_SUBAGENT_TASK_INTENT_BYTES} UTF-8 bytes."
            )
        );
        assert_eq!(
            item_properties["agent"]["description"],
            "Optional label/persona included with the task; it does not select an identity profile."
        );
        assert_eq!(
            item_properties["identity"]["description"],
            "Optional profile ID from available identities listed in the system prompt. IDs use ASCII letters, digits, `_`, or `-`; availability is dynamic."
        );
        assert_eq!(
            item_properties["context"]["description"],
            format!(
                "Optional self-contained exact instructions and relevant context; runtime maximum is {MAX_SUBAGENT_TASK_CONTEXT_BYTES} UTF-8 bytes."
            )
        );
        assert_eq!(
            item_properties["cwd"]["description"],
            "Optional existing child directory; defaults to the parent cwd. Relative paths resolve from the parent cwd; absolute behavior follows tools.subagents.absolute_paths."
        );
        assert_eq!(properties["concurrency"]["minimum"], json!(1));
        assert_eq!(
            properties["concurrency"]["maximum"],
            json!(MAX_SUBAGENT_CONCURRENCY)
        );
        assert_eq!(
            properties["concurrency"]["description"],
            format!(
                "Optional worker count from 1 to {MAX_SUBAGENT_CONCURRENCY}; defaults to {DEFAULT_SUBAGENT_CONCURRENCY}. Effective workers are capped by task count."
            )
        );
    }

    #[test]
    fn repo_map_prompt_is_exactly_two_non_empty_lines() {
        let prompt = include_str!("../../prompts/tools/repo_map.md");
        assert_eq!(
            prompt,
            "**Tool Name**: `repo_map`\nMap repository structure, important files, symbols, and architecture entry points before deeper reads. Use `read`, `grep`, or `ast_grep` for exact contents, text matches, or structural matches.\n"
        );
        let non_empty_lines = prompt
            .lines()
            .filter(|line| !line.is_empty())
            .collect::<Vec<_>>();
        assert_eq!(non_empty_lines.len(), 2);
        assert!(non_empty_lines.iter().all(|line| !line.trim().is_empty()));
    }

    #[test]
    fn repo_map_schema_describes_optional_inputs_and_caps() {
        let definition = ToolCapability::RepoMap.provider_definition_json();
        let parameters = &definition["parameters"];
        assert_eq!(parameters["type"], "object");
        assert_eq!(parameters["additionalProperties"], false);
        assert!(parameters.get("required").is_none());
        assert!(parameters.get("x-defaultPath").is_none());
        assert_eq!(
            parameters["x-defaultMaxTokens"],
            json!(REPO_MAP_DEFAULT_MAX_TOKENS)
        );
        assert_eq!(parameters["x-maxFiles"], json!(REPO_MAP_MAX_FILES));
        assert_eq!(parameters["x-maxFileBytes"], json!(REPO_MAP_MAX_FILE_BYTES));
        assert_eq!(
            parameters["x-maxSymbolsPerFile"],
            json!(REPO_MAP_MAX_SYMBOLS_PER_FILE)
        );
        assert_eq!(
            parameters["x-maxReferencesPerFile"],
            json!(REPO_MAP_MAX_REFS_PER_FILE)
        );
        assert_eq!(
            parameters["x-outputBytesPerToken"],
            json!(OUTPUT_BYTES_PER_TOKEN)
        );

        let properties = &parameters["properties"];
        assert_eq!(properties["path"]["type"], "string");
        assert_eq!(properties["path"]["minLength"], json!(1));
        assert_eq!(
            properties["path"]["description"],
            "Optional existing file or directory to scan; defaults to the active cwd. Relative paths resolve from cwd; absolute paths follow tools.repo_map.absolute_paths. Recognized source files are Rust, Python, TypeScript, TSX, and Go."
        );
        assert_eq!(properties["query"]["type"], "string");
        assert_eq!(properties["query"]["minLength"], json!(1));
        assert_eq!(properties["query"]["maxLength"], json!(512));
        assert_eq!(
            properties["query"]["description"],
            "Optional case-insensitive substring ranking boost for symbol names and relative paths; it is not a filter. Whitespace-only values are ignored. Schema maxLength is 512 characters; runtime also rejects values exceeding 512 UTF-8 bytes."
        );
        assert_eq!(properties["maxTokens"]["type"], "integer");
        assert_eq!(
            properties["maxTokens"]["minimum"],
            json!(REPO_MAP_MIN_MAX_TOKENS)
        );
        assert_eq!(
            properties["maxTokens"]["maximum"],
            json!(REPO_MAP_MAX_MAX_TOKENS)
        );
        assert_eq!(
            properties["maxTokens"]["description"],
            "Optional approximate output budget; defaults to 4096. Range 512–20000. Output may be truncated; rendering uses roughly maxTokens × 4 UTF-8 bytes."
        );
    }

    #[test]
    fn provider_parameter_schemas_are_top_level_objects_without_forbidden_keywords() {
        let definitions = mvp_tool_definitions_json();
        let definitions = definitions.as_array().unwrap();
        let forbidden_top_level_keywords = ["oneOf", "anyOf", "allOf", "enum", "not"];

        for definition in definitions {
            let name = definition["name"].as_str().unwrap();
            let parameters = &definition["parameters"];
            assert_eq!(
                parameters["type"], "object",
                "{name} parameters must be a top-level object schema"
            );
            for keyword in forbidden_top_level_keywords {
                assert!(
                    parameters.get(keyword).is_none(),
                    "{name} parameters must not use top-level {keyword}"
                );
            }
        }
    }

    #[test]
    fn read_schema_describes_selectors_and_legacy_defaults() {
        let definition = ToolCapability::Read.provider_definition_json();
        let parameters = &definition["parameters"];
        assert_eq!(parameters["required"], json!(["paths"]));
        assert_eq!(parameters["additionalProperties"], false);
        assert_eq!(parameters["x-defaultOffset"], json!(1));
        assert_eq!(parameters["x-defaultLimit"], json!(FILE_READ_DEFAULT_LINES));
        assert_eq!(parameters["x-maxBytes"], json!(FILE_READ_MAX_BYTES));
        assert_eq!(parameters["x-maxLines"], json!(FILE_READ_MAX_LINES));
        assert_eq!(parameters["x-maxFiles"], json!(FILE_READ_MAX_FILES));

        let properties = &parameters["properties"];
        let paths = &properties["paths"];
        assert_eq!(paths["type"], "array");
        assert_eq!(paths["minItems"], json!(1));
        assert_eq!(paths["maxItems"], json!(FILE_READ_MAX_FILES));
        assert_eq!(paths["items"]["type"], "string");
        assert_eq!(paths["items"]["minLength"], json!(1));
        assert_eq!(
            paths["description"],
            "Ordered targets: local files, http(s) URLs, skill://<name>[/relative-reference], session://<id>, issue://<number>, or pr://<number>. Selectors: :N, :N-M, :-M, :N+, :N+K, and :raw; combine :raw with one line selector, such as :raw:N-M. Any selector overrides offset and limit for that target. :raw disables local hashline formatting and anchors only; safety processing, limits, and multi-resource framing remain. Aggregate output reports truncated or omitted targets."
        );
        assert_eq!(properties["offset"]["type"], "integer");
        assert_eq!(properties["offset"]["minimum"], json!(1));
        assert_eq!(
            properties["offset"]["description"],
            "Legacy 1-based starting line for local files without selectors; defaults to 1."
        );
        assert_eq!(properties["limit"]["type"], "integer");
        assert_eq!(properties["limit"]["minimum"], json!(1));
        assert_eq!(properties["limit"]["maximum"], json!(FILE_READ_MAX_LINES));
        assert_eq!(
            properties["limit"]["description"],
            "Legacy line count per local file without selectors; defaults to 400, maximum 2000."
        );
    }

    #[test]
    fn web_search_schema_requires_queries_array_contract() {
        let definition = ToolCapability::WebSearch.provider_definition_json();
        let parameters = &definition["parameters"];
        assert_eq!(parameters["required"], json!(["queries"]));
        assert_eq!(parameters["additionalProperties"], false);
        assert!(parameters["properties"].get("query").is_none());
        let queries = &parameters["properties"]["queries"];
        assert_eq!(queries["minItems"], json!(1));
        assert_eq!(queries["maxItems"], json!(5));
        assert_eq!(queries["items"]["minLength"], json!(1));
        assert_eq!(queries["items"]["maxLength"], json!(512));
    }

    #[test]
    fn web_search_schema_matches_prompt_to_schema_contract() {
        let parameters = &ToolCapability::WebSearch.provider_definition_json()["parameters"];
        assert_eq!(parameters["required"], json!(["queries"]));
        assert_eq!(parameters["additionalProperties"], false);
        assert_eq!(
            parameters["x-defaultNumResults"],
            json!(WEB_SEARCH_DEFAULT_RESULTS)
        );
        assert_eq!(
            parameters["x-defaultIncludeContent"],
            json!(WEB_SEARCH_DEFAULT_INCLUDE_CONTENT)
        );
        assert_eq!(
            parameters["x-maxInlineSourceBytes"],
            json!(WEB_INLINE_SOURCE_MAX_BYTES)
        );
        assert_eq!(
            parameters["x-maxInlineQueryBytes"],
            json!(WEB_INLINE_QUERY_MAX_BYTES)
        );
        assert_eq!(parameters["x-outputMaxBytes"], json!(TOOL_OUTPUT_MAX_BYTES));
        let properties = &parameters["properties"];
        assert_eq!(properties["queries"]["type"], "array");
        assert_eq!(
            properties["queries"]["maxItems"],
            json!(WEB_SEARCH_MAX_QUERIES)
        );
        assert_eq!(
            properties["numResults"]["maximum"],
            json!(WEB_SEARCH_MAX_RESULTS)
        );
        assert_eq!(properties["includeContent"]["type"], "boolean");
        assert_eq!(
            properties["recencyFilter"]["enum"],
            json!(["day", "week", "month", "year"])
        );
        assert_eq!(
            properties["domainFilter"]["maxItems"],
            json!(WEB_SEARCH_MAX_DOMAINS)
        );
    }

    #[test]
    fn code_search_schema_describes_bounded_query_and_context_budget() {
        let definition = ToolCapability::CodeSearch.provider_definition_json();
        let parameters = &definition["parameters"];
        assert_eq!(parameters["required"], json!(["query"]));
        assert_eq!(parameters["additionalProperties"], false);
        assert_eq!(
            parameters["x-defaultMaxTokens"],
            json!(CODE_SEARCH_DEFAULT_MAX_TOKENS)
        );
        assert_eq!(parameters["x-outputMaxBytes"], json!(49152));
        let properties = &parameters["properties"];
        assert_eq!(properties["query"]["type"], "string");
        assert_eq!(properties["query"]["minLength"], json!(1));
        assert_eq!(properties["query"]["maxLength"], json!(512));
        assert_eq!(
            properties["query"]["description"],
            "Programming topic or question to research; maxTokens is an approximate output budget and may be truncated at roughly 4 UTF-8 bytes per unit."
        );
        assert_eq!(properties["maxTokens"]["type"], "integer");
        assert_eq!(
            properties["maxTokens"]["minimum"],
            json!(CODE_SEARCH_MIN_MAX_TOKENS)
        );
        assert_eq!(
            properties["maxTokens"]["maximum"],
            json!(CODE_SEARCH_MAX_MAX_TOKENS)
        );
        assert_eq!(
            properties["maxTokens"]["description"],
            "Approximate output budget; defaults to 5000. Rendering uses roughly maxTokens × 4 UTF-8 bytes and may truncate."
        );
    }

    #[test]
    fn find_schema_describes_search_contract_and_bounds() {
        let definition = ToolCapability::Find.provider_definition_json();
        let parameters = &definition["parameters"];
        assert_eq!(parameters["required"], json!(["query"]));
        assert_eq!(parameters["additionalProperties"], false);
        assert_eq!(parameters["x-defaultLimit"], json!(FIND_DEFAULT_LIMIT));

        let properties = &parameters["properties"];
        assert_eq!(properties["query"]["type"], "string");
        assert_eq!(properties["query"]["minLength"], json!(1));
        assert_eq!(properties["query"]["maxLength"], json!(512));
        assert_eq!(
            properties["query"]["description"],
            "Case-insensitive fuzzy terms matched against full paths; every whitespace-separated term must match. Glob syntax is unsupported."
        );
        assert_eq!(properties["path"]["type"], "string");
        assert_eq!(
            properties["path"]["description"],
            "Existing directory to search; defaults to cwd. Relative paths resolve from cwd; outside-cwd absolute paths follow tools.find.absolute_paths."
        );
        assert_eq!(properties["kind"]["type"], "string");
        assert_eq!(
            properties["kind"]["enum"],
            json!(["files", "directories", "mixed"])
        );
        assert_eq!(
            properties["kind"]["description"],
            "Path kinds to return; defaults to files."
        );
        assert_eq!(properties["limit"]["type"], "integer");
        assert_eq!(properties["limit"]["minimum"], json!(1));
        assert_eq!(properties["limit"]["maximum"], json!(FIND_MAX_LIMIT));
        assert_eq!(
            properties["limit"]["description"],
            "Maximum ranked matches returned; defaults to 50."
        );
        assert_eq!(properties["offset"]["type"], "integer");
        assert_eq!(properties["offset"]["minimum"], json!(0));
        assert_eq!(
            properties["offset"]["description"],
            "Ranked matches to skip for pagination; defaults to 0."
        );
    }

    #[test]
    fn list_files_schema_includes_optional_directory_flag() {
        let definitions = mvp_tool_definitions_json();
        let list_files = definitions
            .as_array()
            .unwrap()
            .iter()
            .find(|definition| definition["name"] == "list_files")
            .expect("list_files definition");
        let parameters = &list_files["parameters"];
        let properties = &parameters["properties"];

        assert_eq!(parameters["required"], json!(["path"]));
        assert_eq!(parameters["additionalProperties"], false);
        assert_eq!(properties["path"]["type"], "string");
        assert_eq!(properties["path"]["minLength"], 1);
        assert_eq!(
            properties["path"]["description"],
            "Existing directory to list. Relative paths resolve from cwd; outside-cwd absolute paths follow tools.list_files.absolute_paths."
        );
        assert_eq!(properties["include_directories"]["type"], "boolean");
        assert_eq!(
            properties["include_directories"]["description"],
            "Also return direct child directories; defaults to false."
        );
    }

    #[test]
    fn browser_dispatch_name_and_schema_are_registered() {
        assert_eq!(
            ToolCapability::from_dispatch_name("browser"),
            Some(ToolCapability::Browser)
        );
        let definitions = mvp_tool_definitions_json();
        let browser = definitions
            .as_array()
            .unwrap()
            .iter()
            .find(|definition| definition["name"] == "browser")
            .expect("browser definition");
        let parameters = &browser["parameters"];
        assert_eq!(
            parameters["required"],
            json!(["command", "mode", "connectUrl", "ignoreHttpsErrors"])
        );
        assert_eq!(parameters["additionalProperties"], false);
        let properties = &parameters["properties"];
        assert_eq!(properties["command"]["type"], "string");
        assert_eq!(properties["command"]["minLength"], 1);
        assert_eq!(
            properties["command"]["description"],
            "One command: open <url>; snapshot; click <@ref>; fill|type <@ref> <text>; select <@ref> <value>; press <key>; scroll <up|down|left|right> [px]; get text [@ref]|url|title; wait <@ref|ms>; screenshot [--full]; close. Use snapshot refs for actions and re-snapshot after page changes. Page state persists across calls. Screenshots return a path; inspect it with view_image. Close managed pages, but do not close an attached browser unless requested.",
        );
        assert_eq!(properties["mode"]["type"], json!(["string", "null"]));
        assert_eq!(
            properties["mode"]["enum"],
            json!(["headless", "headed", "connect", null])
        );
        assert_eq!(
            properties["mode"]["description"],
            "Transport for this call. Use null for the default headless mode, headed for requested visible UI, or connect for an existing browser. Repeat non-default transport settings on follow-up calls."
        );
        assert_eq!(properties["connectUrl"]["type"], json!(["string", "null"]));
        assert_eq!(properties["connectUrl"]["minLength"], 1);
        assert_eq!(
            properties["connectUrl"]["description"],
            "Existing CDP http(s) or ws(s) endpoint. Use a URL with connect mode and null otherwise; repeat the URL on every connect call."
        );
        assert_eq!(
            properties["ignoreHttpsErrors"]["type"],
            json!(["boolean", "null"])
        );
        assert_eq!(
            properties["ignoreHttpsErrors"]["description"],
            "Ignore certificate errors in managed headless or headed mode. Use true to enable and false or null for the default. Connect mode accepts false or null; true is invalid."
        );

        let validator = jsonschema::validator_for(parameters).expect("valid browser schema");
        assert!(validator.is_valid(&json!({
            "command": "open https://example.com",
            "mode": null,
            "connectUrl": null,
            "ignoreHttpsErrors": null
        })));
        assert!(validator.is_valid(&json!({
            "command": "snapshot -i",
            "mode": "connect",
            "connectUrl": "http://localhost:9222",
            "ignoreHttpsErrors": null
        })));
        assert!(!validator.is_valid(&json!({
            "command": "snapshot -i",
            "mode": "connect",
            "connectUrl": "http://localhost:9222"
        })));
    }
    #[test]
    fn grep_schema_describes_search_contract_and_defaults() {
        let parameters = &ToolCapability::Grep.provider_definition_json()["parameters"];
        let properties = &parameters["properties"];
        assert_eq!(parameters["required"], json!(["patterns"]));
        assert_eq!(parameters["additionalProperties"], false);
        assert!(properties.get("pattern").is_none());
        assert_eq!(properties["patterns"]["type"], "array");
        assert_eq!(properties["patterns"]["maxItems"], json!(GREP_MAX_PATTERNS));
        assert_eq!(
            properties["patterns"]["items"]["maxLength"],
            json!(GREP_MAX_PATTERN_CHARS)
        );
        let patterns_description = properties["patterns"]["description"].as_str().unwrap();
        assert!(patterns_description.contains("1024 UTF-8 bytes"));
        assert!(patterns_description.contains("4096 UTF-8 bytes"));
        assert!(
            properties["mode"]["description"]
                .as_str()
                .unwrap()
                .contains("one extra match as lookahead")
        );
        assert!(
            properties["limit"]["description"]
                .as_str()
                .unwrap()
                .contains("primary matching lines per page")
        );
        assert_eq!(properties["offset"]["maximum"], json!(GREP_MAX_OFFSET));
        assert!(
            properties["context"]["description"]
                .as_str()
                .unwrap()
                .contains("capped at 20")
        );
        assert_eq!(parameters["x-defaultLimit"], json!(GREP_DEFAULT_LIMIT));
        assert_eq!(parameters["x-defaultOffset"], json!(0));
        assert_eq!(parameters["x-defaultContext"], json!(0));
        assert_eq!(
            parameters["x-maxPatternBytes"],
            json!(GREP_MAX_PATTERN_BYTES)
        );
        assert_eq!(
            parameters["x-maxPatternTotalBytes"],
            json!(GREP_MAX_PATTERN_TOTAL_BYTES)
        );
        assert_eq!(parameters["x-maxFileBytes"], json!(GREP_MAX_FILE_BYTES));
        assert_eq!(parameters["x-maxScanBytes"], json!(GREP_MAX_SCAN_BYTES));
        assert_eq!(parameters["x-maxFiles"], json!(GREP_MAX_FILES));
        assert_eq!(parameters["x-deadlineSeconds"], json!(GREP_DEADLINE_SECS));
        assert_eq!(parameters["x-rankedPerFile"], json!(GREP_RANKED_PER_FILE));
        assert_eq!(parameters["x-outputMaxBytes"], json!(GREP_OUTPUT_MAX_BYTES));
    }

    #[test]
    fn hash_edit_dispatch_name_and_schema_are_registered() {
        assert_eq!(
            ToolCapability::from_dispatch_name("hash_edit"),
            Some(ToolCapability::HashEdit)
        );
        let definitions = mvp_tool_definitions_json();
        let hash_edit = definitions
            .as_array()
            .unwrap()
            .iter()
            .find(|definition| definition["name"] == "hash_edit")
            .expect("hash_edit definition");
        let parameters = &hash_edit["parameters"];
        assert_eq!(parameters["required"], json!(["input"]));
        assert_eq!(parameters["additionalProperties"], false);
        let input = &parameters["properties"]["input"];
        assert_eq!(input["type"], "string");
        assert_eq!(input["minLength"], json!(1));
        assert_eq!(input["description"], HASH_EDIT_INPUT_DESCRIPTION);
        assert_eq!(
            parameters["x-targetMaxBytes"],
            json!(FILE_EDIT_TARGET_MAX_BYTES)
        );
        assert_eq!(
            parameters["x-editTextMaxBytes"],
            json!(FILE_EDIT_TEXT_MAX_BYTES)
        );
        assert_eq!(parameters["x-writeMaxBytes"], json!(FILE_WRITE_MAX_BYTES));
    }

    #[test]
    fn grep_and_find_dispatch_aliases_map_to_canonical_capabilities() {
        assert_eq!(
            ToolCapability::from_dispatch_name("grep"),
            Some(ToolCapability::Grep)
        );
        assert_eq!(
            ToolCapability::from_dispatch_name("ffgrep"),
            Some(ToolCapability::Grep)
        );
        assert_eq!(
            ToolCapability::from_dispatch_name("find"),
            Some(ToolCapability::Find)
        );
        assert_eq!(
            ToolCapability::from_dispatch_name("fffind"),
            Some(ToolCapability::Find)
        );
    }
}
