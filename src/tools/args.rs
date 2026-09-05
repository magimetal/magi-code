use crate::subagents::{SubagentTask, profiles::validate_subagent_identity_id};
use serde::Deserialize;
use std::{collections::BTreeSet, path::PathBuf};

pub(crate) const WEB_SEARCH_MAX_QUERIES: usize = 5;
pub(crate) const WEB_SEARCH_DEFAULT_INCLUDE_CONTENT: bool = false;
pub(crate) const WEB_SEARCH_MAX_DOMAIN_CHARS: usize = 253;
pub(crate) const WEB_SEARCH_MAX_DOMAIN_FILTER_ITEM_CHARS: usize = WEB_SEARCH_MAX_DOMAIN_CHARS + 1;
pub(crate) const WEB_SEARCH_DEFAULT_RESULTS: u64 = 5;
pub(crate) const WEB_SEARCH_MAX_RESULTS: u64 = 10;
pub(crate) const WEB_SEARCH_MAX_DOMAINS: usize = 20;
pub(crate) const CODE_SEARCH_DEFAULT_MAX_TOKENS: u64 = 5_000;
pub(crate) const CODE_SEARCH_MIN_MAX_TOKENS: u64 = 1_000;
pub(crate) const CODE_SEARCH_MAX_MAX_TOKENS: u64 = 10_000;
pub(crate) const WEB_EXTRACT_MAX_URL_CHARS: usize = 2_048;
pub(crate) const WEB_EXTRACT_MAX_QUERY_CHARS: usize = 512;
pub(crate) const WEB_EXTRACT_MAX_SELECTOR_CHARS: usize = 512;
pub(crate) const WEB_EXTRACT_MAX_ATTRIBUTE_CHARS: usize = 128;
pub(crate) const WEB_EXTRACT_MAX_FIELD_NAME_CHARS: usize = 64;
pub(crate) const WEB_EXTRACT_MAX_FIELDS: usize = 16;
pub(crate) const WEB_EXTRACT_MAX_LIMIT: usize = 200;
pub(crate) const WEB_EXTRACT_MAX_OFFSET: usize = 1_000_000;
pub(crate) const WEB_EXTRACT_MAX_INPUT_BYTES: usize = 2 * 1024 * 1024;
pub(crate) const WEB_EXTRACT_STDOUT_MAX_BYTES: usize = 64 * 1024;
pub(crate) const WEB_EXTRACT_STDERR_MAX_BYTES: usize = 16 * 1024;
pub(crate) const WEB_EXTRACT_TIMEOUT_SECS: u64 = 30;

#[derive(Debug, Clone, Copy, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub(crate) enum WebExtractOperation {
    Outline,
    Locate,
    Text,
    Attribute,
    Count,
    Rows,
    Table,
}

impl WebExtractOperation {
    pub(crate) const OUTLINE_NAME: &'static str = "outline";
    pub(crate) const LOCATE_NAME: &'static str = "locate";
    pub(crate) const TEXT_NAME: &'static str = "text";
    pub(crate) const ATTRIBUTE_NAME: &'static str = "attribute";
    pub(crate) const COUNT_NAME: &'static str = "count";
    pub(crate) const ROWS_NAME: &'static str = "rows";
    pub(crate) const TABLE_NAME: &'static str = "table";
    pub(crate) const EXTERNAL_NAMES: &'static [&'static str] = &[
        Self::OUTLINE_NAME,
        Self::LOCATE_NAME,
        Self::TEXT_NAME,
        Self::ATTRIBUTE_NAME,
        Self::COUNT_NAME,
        Self::ROWS_NAME,
        Self::TABLE_NAME,
    ];

    pub(crate) fn external_names() -> impl Iterator<Item = &'static str> {
        Self::EXTERNAL_NAMES.iter().copied()
    }

    pub(crate) fn as_str(self) -> &'static str {
        match self {
            Self::Outline => Self::OUTLINE_NAME,
            Self::Locate => Self::LOCATE_NAME,
            Self::Text => Self::TEXT_NAME,
            Self::Attribute => Self::ATTRIBUTE_NAME,
            Self::Count => Self::COUNT_NAME,
            Self::Rows => Self::ROWS_NAME,
            Self::Table => Self::TABLE_NAME,
        }
    }
}

#[derive(Debug, Clone, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub(crate) struct WebExtractField {
    pub(crate) name: String,
    pub(crate) selector: String,
    pub(crate) attribute: Option<String>,
}

#[derive(Debug, Clone, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub(crate) struct WebExtractArgs {
    pub(crate) url: String,
    pub(crate) operation: WebExtractOperation,
    pub(crate) query: Option<String>,
    pub(crate) selector: Option<String>,
    pub(crate) attribute: Option<String>,
    pub(crate) fields: Option<Vec<WebExtractField>>,
    pub(crate) limit: Option<usize>,
    pub(crate) offset: Option<usize>,
}

impl WebExtractArgs {
    pub(crate) fn validate(mut self) -> anyhow::Result<Self> {
        self.url = self.url.trim().to_string();
        validate_text(&self.url, "url", WEB_EXTRACT_MAX_URL_CHARS, false)?;
        let parsed = reqwest::Url::parse(&self.url)
            .map_err(|_| anyhow::anyhow!("url must be an http(s) URL with a host"))?;
        if !matches!(parsed.scheme(), "http" | "https") || parsed.host_str().is_none() {
            anyhow::bail!("url must be an http(s) URL with a host");
        }
        if !parsed.username().is_empty() || parsed.password().is_some() {
            anyhow::bail!("url must not include credentials");
        }

        if let Some(query) = self.query.as_mut() {
            *query = query.trim().to_string();
            validate_text(query, "query", WEB_EXTRACT_MAX_QUERY_CHARS, false)?;
        }
        if let Some(selector) = self.selector.as_mut() {
            *selector = selector.trim().to_string();
            validate_text(selector, "selector", WEB_EXTRACT_MAX_SELECTOR_CHARS, false)?;
        }
        if let Some(attribute) = self.attribute.as_mut() {
            *attribute = attribute.trim().to_string();
            validate_text(
                attribute,
                "attribute",
                WEB_EXTRACT_MAX_ATTRIBUTE_CHARS,
                false,
            )?;
            reject_row_grammar_delimiters(attribute, "attribute")?;
        }
        if let Some(fields) = self.fields.as_mut() {
            if fields.len() > WEB_EXTRACT_MAX_FIELDS {
                anyhow::bail!("fields must contain at most {WEB_EXTRACT_MAX_FIELDS} items");
            }
            let mut field_names = BTreeSet::new();
            for (index, field) in fields.iter_mut().enumerate() {
                field.name = field.name.trim().to_string();
                validate_field_name(&field.name)?;
                if !field_names.insert(field.name.clone()) {
                    anyhow::bail!(
                        "fields[{index}].name must be unique; duplicate name {:?}",
                        field.name
                    );
                }

                field.selector = field.selector.trim().to_string();
                validate_text(
                    &field.selector,
                    "field selector",
                    WEB_EXTRACT_MAX_SELECTOR_CHARS,
                    true,
                )?;
                reject_row_grammar_delimiters(&field.selector, "field selector")?;

                if let Some(attribute) = field.attribute.as_mut() {
                    *attribute = attribute.trim().to_string();
                    validate_text(
                        attribute,
                        "field attribute",
                        WEB_EXTRACT_MAX_ATTRIBUTE_CHARS,
                        false,
                    )?;
                    reject_row_grammar_delimiters(attribute, "field attribute")?;
                }
            }
        }
        if let Some(limit) = self.limit {
            if limit == 0 {
                anyhow::bail!("limit must be at least 1");
            }
            if limit > WEB_EXTRACT_MAX_LIMIT {
                anyhow::bail!("limit must be at most {WEB_EXTRACT_MAX_LIMIT}");
            }
        }
        if let Some(offset) = self.offset
            && offset > WEB_EXTRACT_MAX_OFFSET
        {
            anyhow::bail!("offset must be at most {WEB_EXTRACT_MAX_OFFSET}");
        }

        let operation_name = self.operation.as_str();
        match self.operation {
            WebExtractOperation::Outline => {
                reject_present(self.query.is_some(), operation_name, "query")?;
                reject_present(self.selector.is_some(), operation_name, "selector")?;
                reject_present(self.attribute.is_some(), operation_name, "attribute")?;
                reject_present(self.fields.is_some(), operation_name, "fields")?;
            }
            WebExtractOperation::Locate => {
                require_present(self.query.is_some(), operation_name, "query")?;
                reject_present(self.selector.is_some(), operation_name, "selector")?;
                reject_present(self.attribute.is_some(), operation_name, "attribute")?;
                reject_present(self.fields.is_some(), operation_name, "fields")?;
            }
            WebExtractOperation::Text => {
                require_present(self.selector.is_some(), operation_name, "selector")?;
                reject_present(self.query.is_some(), operation_name, "query")?;
                reject_present(self.attribute.is_some(), operation_name, "attribute")?;
                reject_present(self.fields.is_some(), operation_name, "fields")?;
            }
            WebExtractOperation::Attribute => {
                require_present(self.selector.is_some(), operation_name, "selector")?;
                require_present(self.attribute.is_some(), operation_name, "attribute")?;
                reject_present(self.query.is_some(), operation_name, "query")?;
                reject_present(self.fields.is_some(), operation_name, "fields")?;
            }
            WebExtractOperation::Count => {
                require_present(self.selector.is_some(), operation_name, "selector")?;
                reject_present(self.query.is_some(), operation_name, "query")?;
                reject_present(self.attribute.is_some(), operation_name, "attribute")?;
                reject_present(self.fields.is_some(), operation_name, "fields")?;
                if self.limit.is_some() || self.offset.is_some() {
                    anyhow::bail!("{operation_name} does not support limit or offset");
                }
            }
            WebExtractOperation::Rows => {
                require_present(self.selector.is_some(), operation_name, "selector")?;
                require_present(
                    self.fields
                        .as_ref()
                        .is_some_and(|fields| !fields.is_empty()),
                    operation_name,
                    "at least one field",
                )?;
                reject_present(self.query.is_some(), operation_name, "query")?;
                reject_present(self.attribute.is_some(), operation_name, "attribute")?;
            }
            WebExtractOperation::Table => {
                require_present(self.selector.is_some(), operation_name, "selector")?;
                reject_present(self.query.is_some(), operation_name, "query")?;
                reject_present(self.attribute.is_some(), operation_name, "attribute")?;
                reject_present(self.fields.is_some(), operation_name, "fields")?;
            }
        }
        Ok(self)
    }
}

fn validate_text(
    value: &str,
    field: &str,
    max_chars: usize,
    allow_empty: bool,
) -> anyhow::Result<()> {
    if !allow_empty && value.is_empty() {
        anyhow::bail!("{field} must not be empty");
    }
    if value.chars().count() > max_chars {
        anyhow::bail!("{field} must be at most {max_chars} characters");
    }
    if value.chars().any(char::is_control) {
        anyhow::bail!("{field} must not contain control characters");
    }
    Ok(())
}

fn validate_field_name(name: &str) -> anyhow::Result<()> {
    if name.is_empty() {
        anyhow::bail!("field name must not be empty");
    }
    if name.chars().count() > WEB_EXTRACT_MAX_FIELD_NAME_CHARS {
        anyhow::bail!("field name must be at most {WEB_EXTRACT_MAX_FIELD_NAME_CHARS} characters");
    }
    let mut bytes = name.bytes();
    let Some(first) = bytes.next() else {
        anyhow::bail!("field name must not be empty");
    };
    if !(first.is_ascii_alphabetic() || first == b'_')
        || !bytes.all(|byte| byte.is_ascii_alphanumeric() || byte == b'_')
    {
        anyhow::bail!("field name must be an ASCII identifier");
    }
    Ok(())
}

fn reject_row_grammar_delimiters(value: &str, field: &str) -> anyhow::Result<()> {
    for (delimiter, description) in [
        (',', "commas"),
        ('=', "equals signs"),
        ('@', "at signs"),
        ('\n', "newlines"),
        ('\r', "carriage returns"),
    ] {
        if value.contains(delimiter) {
            anyhow::bail!("{field} must not contain {description} used by ax row syntax");
        }
    }
    Ok(())
}

fn require_present(present: bool, operation: &str, field: &str) -> anyhow::Result<()> {
    if !present {
        anyhow::bail!("{operation} requires {field}");
    }
    Ok(())
}

fn reject_present(present: bool, operation: &str, field: &str) -> anyhow::Result<()> {
    if present {
        anyhow::bail!("{operation} does not accept {field}");
    }
    Ok(())
}

pub(crate) const BROWSER_TIMEOUT_SECS: u64 = 60;
pub(crate) const BROWSER_STDOUT_MAX_BYTES: usize = 64 * 1024;
pub(crate) const BROWSER_STDERR_MAX_BYTES: usize = 16 * 1024;

pub(crate) const BASH_STDOUT_MAX_BYTES: usize = 64 * 1024;
pub(crate) const BASH_STDERR_MAX_BYTES: usize = 16 * 1024;
pub(crate) const FILE_READ_MAX_BYTES: u64 = 1024 * 1024;
pub(crate) const FILE_READ_DEFAULT_LINES: usize = 400;
pub(crate) const FILE_READ_MAX_LINES: usize = 2_000;
pub(crate) const FILE_READ_MAX_FILES: usize = 8;
pub(crate) const FILE_WRITE_MAX_BYTES: usize = 1024 * 1024;
pub(crate) const FILE_EDIT_TARGET_MAX_BYTES: u64 = 1024 * 1024;
pub(crate) const FILE_EDIT_TEXT_MAX_BYTES: usize = 256 * 1024;
pub(crate) const FIND_DEFAULT_LIMIT: usize = 50;
pub(crate) const FIND_MAX_LIMIT: usize = 200;
pub(crate) const AST_GREP_STDOUT_MAX_BYTES: usize = 64 * 1024;
pub(crate) const AST_GREP_STDERR_MAX_BYTES: usize = 16 * 1024;
pub(crate) const AST_GREP_TIMEOUT_SECS: u64 = 30;
pub(crate) const AST_GREP_DEFAULT_LIMIT: usize = 100;
pub(crate) const AST_GREP_MAX_LIMIT: usize = 500;

pub(crate) const VIEW_IMAGE_RESPONSE_MAX_BYTES: usize = 64 * 1024;

#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct ViewImageArgs {
    pub(crate) path: String,
    pub(crate) prompt: String,
}

impl ViewImageArgs {
    pub(crate) fn validate(mut self) -> anyhow::Result<Self> {
        self.path = self.path.trim().to_string();
        self.prompt = self.prompt.trim().to_string();
        if self.path.is_empty() {
            anyhow::bail!("path must not be empty");
        }
        if self.prompt.is_empty() {
            anyhow::bail!("prompt must not be empty");
        }
        if !PathBuf::from(&self.path).is_absolute() {
            anyhow::bail!("view_image path must be absolute");
        }
        Ok(self)
    }
}

#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct ReadArgs {
    pub(crate) path: Option<String>,
    pub(crate) paths: Option<Vec<String>>,
    pub(crate) offset: Option<usize>,
    pub(crate) limit: Option<usize>,
}

impl ReadArgs {
    pub(crate) fn validate(self) -> anyhow::Result<Self> {
        if self.offset == Some(0) {
            anyhow::bail!("offset must be at least 1");
        }
        if self.limit == Some(0) {
            anyhow::bail!("limit must be at least 1");
        }
        if self.limit.is_some_and(|limit| limit > FILE_READ_MAX_LINES) {
            anyhow::bail!("limit must be at most {FILE_READ_MAX_LINES} lines");
        }
        match (&self.path, &self.paths) {
            (Some(_), Some(_)) => anyhow::bail!("provide either path or paths, not both"),
            (None, None) => anyhow::bail!("read requires paths"),
            (Some(path), None) => {
                if path.trim().is_empty() {
                    anyhow::bail!("path must not be empty");
                }
            }
            (None, Some(paths)) => {
                if paths.is_empty() {
                    anyhow::bail!("paths must contain at least one file");
                }
                if paths.len() > FILE_READ_MAX_FILES {
                    anyhow::bail!("paths must contain at most {FILE_READ_MAX_FILES} files");
                }
                if paths.iter().any(|path| path.trim().is_empty()) {
                    anyhow::bail!("paths must not contain empty items");
                }
            }
        }
        Ok(self)
    }

    pub(crate) fn is_multi_file(&self) -> bool {
        self.paths.is_some()
    }

    pub(crate) fn requested_paths(&self) -> &[String] {
        if let Some(paths) = self.paths.as_ref() {
            return paths;
        }
        self.path.as_slice()
    }
}

#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct ListFilesArgs {
    pub(crate) path: String,
    #[serde(default)]
    pub(crate) include_directories: bool,
}

impl ListFilesArgs {
    pub(crate) fn validate(mut self) -> anyhow::Result<Self> {
        self.path = self.path.trim().to_string();
        if self.path.is_empty() {
            anyhow::bail!("path must not be empty");
        }
        Ok(self)
    }
}

#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct BashArgs {
    pub(crate) command: Option<String>,
    pub(crate) cmd: Option<String>,
    pub(crate) timeout: Option<u64>,
}

impl BashArgs {
    pub(crate) fn effective_command(&self) -> Option<&str> {
        self.command.as_deref().or(self.cmd.as_deref())
    }

    pub(crate) fn validate(&self) -> anyhow::Result<()> {
        let command = self
            .effective_command()
            .ok_or_else(|| anyhow::anyhow!("missing command"))?;
        if command.trim().is_empty() {
            anyhow::bail!("command must not be empty");
        }
        if let Some(timeout) = self.timeout
            && !(1..=300).contains(&timeout)
        {
            anyhow::bail!("timeout must be between 1 and 300 seconds");
        }
        Ok(())
    }
}

#[derive(Debug, Clone, Copy, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub(crate) enum BrowserModeArg {
    Headless,
    Headed,
    Connect,
}

impl BrowserModeArg {
    pub(crate) const HEADLESS_NAME: &'static str = "headless";
    pub(crate) const HEADED_NAME: &'static str = "headed";
    pub(crate) const CONNECT_NAME: &'static str = "connect";
    pub(crate) const EXTERNAL_NAMES: &'static [&'static str] =
        &[Self::HEADLESS_NAME, Self::HEADED_NAME, Self::CONNECT_NAME];

    pub(crate) fn external_names() -> impl Iterator<Item = &'static str> {
        Self::EXTERNAL_NAMES.iter().copied()
    }

    pub(crate) fn as_str(self) -> &'static str {
        match self {
            Self::Headless => Self::HEADLESS_NAME,
            Self::Headed => Self::HEADED_NAME,
            Self::Connect => Self::CONNECT_NAME,
        }
    }
}

#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct BrowserArgs {
    pub(crate) command: String,
    pub(crate) mode: Option<BrowserModeArg>,
    #[serde(rename = "connectUrl")]
    pub(crate) connect_url: Option<String>,
    #[serde(rename = "ignoreHttpsErrors")]
    pub(crate) ignore_https_errors: Option<bool>,
}

impl BrowserArgs {
    pub(crate) fn validate(mut self) -> anyhow::Result<Self> {
        self.command = self.command.trim().to_string();
        if self.command.is_empty() {
            anyhow::bail!("command must not be empty");
        }
        if let Some(connect_url) = self.connect_url.take() {
            let connect_url = connect_url.trim().to_string();
            if !connect_url.is_empty() {
                validate_browser_connect_url(&connect_url)?;
                self.connect_url = Some(connect_url);
            }
        }
        if self.connect_url.is_some() && self.mode != Some(BrowserModeArg::Connect) {
            anyhow::bail!(
                "connectUrl requires mode \"{}\"",
                BrowserModeArg::CONNECT_NAME
            );
        }
        if self.mode == Some(BrowserModeArg::Connect) && self.connect_url.is_none() {
            anyhow::bail!(
                "connectUrl is required when mode is '{}'",
                BrowserModeArg::CONNECT_NAME
            );
        }
        if self.mode == Some(BrowserModeArg::Connect) && self.ignore_https_errors == Some(true) {
            anyhow::bail!(
                "ignoreHttpsErrors cannot be enabled with mode \"{}\"",
                BrowserModeArg::CONNECT_NAME
            );
        }
        Ok(self)
    }
}

fn validate_browser_connect_url(url: &str) -> anyhow::Result<()> {
    if url.starts_with('-') {
        anyhow::bail!("connectUrl must be an http(s) or ws(s) URL with a host");
    }
    if url.contains("://") {
        let after_scheme = url.split_once("://").unwrap().1;
        if after_scheme.starts_with('/') || after_scheme.starts_with('?') || after_scheme.is_empty()
        {
            anyhow::bail!("connectUrl must be an http(s) or ws(s) URL with a host");
        }
    }
    let parsed = reqwest::Url::parse(url)
        .map_err(|_| anyhow::anyhow!("connectUrl must be an http(s) or ws(s) URL with a host"))?;
    if !matches!(parsed.scheme(), "http" | "https" | "ws" | "wss")
        || parsed.host_str().map(|h| h.is_empty()).unwrap_or(true)
    {
        anyhow::bail!("connectUrl must be an http(s) or ws(s) URL with a host");
    }
    Ok(())
}

#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct WriteArgs {
    pub(crate) path: String,
    pub(crate) content: String,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct HashEditArgs {
    pub(crate) input: String,
}

impl HashEditArgs {
    pub(crate) fn validate(mut self) -> anyhow::Result<Self> {
        self.input = self.input.trim().to_string();
        if self.input.is_empty() {
            anyhow::bail!("input must not be empty");
        }
        Ok(self)
    }
}

pub(crate) const GREP_MAX_PATTERNS: usize = 8;
pub(crate) const GREP_MAX_PATTERN_CHARS: usize = 512;
pub(crate) const GREP_MAX_PATTERN_BYTES: usize = 1024;
pub(crate) const GREP_MAX_PATTERN_TOTAL_BYTES: usize = 4096;
pub(crate) const GREP_DEFAULT_LIMIT: usize = 50;
pub(crate) const GREP_MAX_LIMIT: usize = 200;
pub(crate) const GREP_MAX_OFFSET: usize = 10_000;
pub(crate) const GREP_MAX_CONTEXT: usize = 20;
pub(crate) const GREP_MAX_FILE_BYTES: usize = 4 * 1024 * 1024;
pub(crate) const GREP_MAX_SCAN_BYTES: usize = 128 * 1024 * 1024;
pub(crate) const GREP_MAX_FILES: usize = 10_000;
pub(crate) const GREP_DEADLINE_SECS: u64 = 10;
pub(crate) const GREP_RANKED_PER_FILE: usize = 5;
pub(crate) const GREP_OUTPUT_MAX_BYTES: usize = 65_536;

#[derive(Debug, Clone, Copy, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub(crate) enum GrepMode {
    Ranked,
    Raw,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct GrepArgs {
    pub(crate) patterns: Option<Vec<String>>,
    pub(crate) pattern: Option<String>,
    pub(crate) path: Option<String>,
    pub(crate) limit: Option<usize>,
    pub(crate) offset: Option<usize>,
    pub(crate) context: Option<usize>,
    pub(crate) mode: Option<GrepMode>,
}

impl GrepArgs {
    pub(crate) fn validate(mut self) -> anyhow::Result<Self> {
        if self.patterns.is_some() && self.pattern.is_some() {
            anyhow::bail!("provide either patterns or legacy pattern, not both");
        }
        if self.patterns.is_none() {
            self.patterns = self.pattern.as_ref().map(|p| vec![p.clone()]);
        }
        let patterns = self
            .patterns
            .as_mut()
            .ok_or_else(|| anyhow::anyhow!("patterns is required"))?;
        if patterns.is_empty() || patterns.len() > GREP_MAX_PATTERNS {
            anyhow::bail!("patterns must contain 1 to {GREP_MAX_PATTERNS} items");
        }
        let mut total = 0;
        for (index, pattern) in patterns.iter().enumerate() {
            if pattern.trim().is_empty() {
                anyhow::bail!("patterns[{index}] must not be blank");
            }
            if pattern.chars().any(char::is_control) {
                anyhow::bail!("patterns[{index}] must not contain control characters");
            }
            if pattern.chars().count() > GREP_MAX_PATTERN_CHARS
                || pattern.len() > GREP_MAX_PATTERN_BYTES
            {
                anyhow::bail!("patterns[{index}] exceeds pattern bounds");
            }
            total += pattern.len();
        }
        if total > GREP_MAX_PATTERN_TOTAL_BYTES {
            anyhow::bail!("patterns exceed 4096 UTF-8 bytes");
        }
        if self.limit.is_some_and(|n| n == 0 || n > GREP_MAX_LIMIT) {
            anyhow::bail!("limit must be 1..{GREP_MAX_LIMIT}");
        }
        if self.offset.is_some_and(|n| n > GREP_MAX_OFFSET) {
            anyhow::bail!("offset must be at most {GREP_MAX_OFFSET}");
        }
        if self.context.is_some_and(|n| n > GREP_MAX_CONTEXT) {
            anyhow::bail!("context must be at most {GREP_MAX_CONTEXT}");
        }
        Ok(self)
    }
}

#[derive(Debug, Clone, Copy, Default, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub(crate) enum AstGrepOperation {
    #[default]
    Search,
    Outline,
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct AstGrepArgs {
    #[serde(default)]
    pub(crate) operation: AstGrepOperation,
    pub(crate) pattern: Option<String>,
    pub(crate) language: Option<String>,
    pub(crate) path: Option<String>,
    pub(crate) rewrite: Option<String>,
    pub(crate) limit: Option<usize>,
    pub(crate) items: Option<String>,
    pub(crate) view: Option<String>,
    pub(crate) name: Option<String>,
    pub(crate) symbol_type: Option<String>,
    pub(crate) pub_members: Option<bool>,
}

impl AstGrepArgs {
    pub(crate) fn validate(mut self) -> anyhow::Result<Self> {
        match self.operation {
            AstGrepOperation::Search => {
                let pattern = self
                    .pattern
                    .as_mut()
                    .ok_or_else(|| anyhow::anyhow!("pattern is required for search"))?;
                *pattern = pattern.trim().to_string();
                if pattern.is_empty() {
                    anyhow::bail!("pattern must not be empty");
                }
                if self.items.is_some()
                    || self.view.is_some()
                    || self.name.is_some()
                    || self.symbol_type.is_some()
                    || self.pub_members.is_some()
                {
                    anyhow::bail!(
                        "items, view, name, symbol_type and pub_members require operation outline"
                    );
                }
            }
            AstGrepOperation::Outline => {
                if self.pattern.is_some() || self.rewrite.is_some() {
                    anyhow::bail!("pattern and rewrite are not supported for outline");
                }
                if !matches!(
                    self.items.as_deref(),
                    None | Some("structure" | "exports" | "imports" | "all")
                ) {
                    anyhow::bail!("items must be structure, exports, imports or all");
                }
                if !matches!(
                    self.view.as_deref(),
                    None | Some("names" | "signatures" | "digest" | "expanded")
                ) {
                    anyhow::bail!("view must be names, signatures, digest or expanded");
                }
                for (label, value) in [("name", &self.name), ("symbol_type", &self.symbol_type)] {
                    if let Some(value) = value
                        && (value.trim().is_empty() || value.len() > 512)
                    {
                        anyhow::bail!("{label} must contain 1–512 bytes");
                    }
                }
                if let Some(name) = &self.name {
                    regex::Regex::new(name)
                        .map_err(|error| anyhow::anyhow!("invalid name regex: {error}"))?;
                }
            }
        }
        if let Some(limit) = self.limit {
            if limit == 0 {
                anyhow::bail!("limit must be at least 1");
            }
            if limit > AST_GREP_MAX_LIMIT {
                anyhow::bail!("limit must be at most {AST_GREP_MAX_LIMIT}");
            }
        }
        if let Some(language) = &self.language
            && language.trim().is_empty()
        {
            anyhow::bail!("language must not be empty when provided");
        }
        self.rewrite = self
            .rewrite
            .take()
            .filter(|rewrite| !rewrite.trim().is_empty());
        Ok(self)
    }
}
#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct FindArgs {
    pub(crate) query: String,
    pub(crate) path: Option<String>,
    pub(crate) kind: Option<FindKindArg>,
    pub(crate) limit: Option<usize>,
    pub(crate) offset: Option<usize>,
}

impl FindArgs {
    pub(crate) fn validate(mut self) -> anyhow::Result<Self> {
        self.query = self.query.trim().to_string();
        if self.query.is_empty() {
            anyhow::bail!("query must not be empty");
        }
        if self.query.chars().count() > 512 {
            anyhow::bail!("query must be at most 512 characters");
        }
        if self.limit == Some(0) {
            anyhow::bail!("limit must be at least 1");
        }
        if self.limit.is_some_and(|limit| limit > FIND_MAX_LIMIT) {
            anyhow::bail!("limit must be at most {FIND_MAX_LIMIT}");
        }
        Ok(self)
    }
}

#[derive(Debug, Clone, Copy, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub(crate) enum FindKindArg {
    Files,
    Directories,
    Mixed,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct SubagentsArgs {
    pub(crate) tasks: Vec<SubagentTaskArgs>,
    pub(crate) concurrency: Option<usize>,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct SubagentTaskArgs {
    pub(crate) intent: String,
    pub(crate) agent: Option<String>,
    pub(crate) identity: Option<String>,
    pub(crate) context: Option<String>,
    pub(crate) cwd: Option<String>,
}

impl TryFrom<SubagentsArgs> for crate::subagents::SubagentsArgs {
    type Error = anyhow::Error;

    fn try_from(args: SubagentsArgs) -> anyhow::Result<Self> {
        let tasks = args
            .tasks
            .into_iter()
            .map(|task| {
                if let Some(identity) = task.identity.as_deref() {
                    validate_subagent_identity_id(identity)?;
                }
                Ok(SubagentTask {
                    intent: task.intent,
                    agent: task.agent,
                    identity: task.identity,
                    context: task.context,
                    cwd: task.cwd.map(PathBuf::from),
                })
            })
            .collect::<anyhow::Result<Vec<_>>>()?;
        Self::from_validated_parts(tasks, args.concurrency)
    }
}

#[derive(Debug, Clone, Copy, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub(crate) enum RecencyFilter {
    Day,
    Week,
    Month,
    Year,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct WebSearchArgs {
    pub(crate) queries: Vec<String>,
    #[serde(rename = "numResults")]
    pub(crate) num_results: Option<u64>,
    #[serde(rename = "includeContent")]
    pub(crate) include_content: Option<bool>,
    #[serde(rename = "recencyFilter")]
    pub(crate) recency_filter: Option<RecencyFilter>,
    #[serde(rename = "domainFilter")]
    pub(crate) domain_filter: Option<Vec<String>>,
}

impl WebSearchArgs {
    pub(crate) fn validate(mut self) -> anyhow::Result<Self> {
        self.queries = self
            .queries
            .into_iter()
            .map(|query| query.trim().to_string())
            .collect();
        if self.queries.is_empty() {
            anyhow::bail!("web_search requires at least one query");
        }
        if self.queries.len() > WEB_SEARCH_MAX_QUERIES {
            anyhow::bail!("queries must contain at most {WEB_SEARCH_MAX_QUERIES} items");
        }
        for query in &self.queries {
            if query.is_empty() {
                anyhow::bail!("queries must not contain empty items");
            }
            if query.chars().count() > 512 {
                anyhow::bail!("each query must be at most 512 characters");
            }
        }
        if let Some(num_results) = self.num_results
            && !(1..=WEB_SEARCH_MAX_RESULTS).contains(&num_results)
        {
            anyhow::bail!("numResults must be between 1 and {WEB_SEARCH_MAX_RESULTS}");
        }
        if let Some(domains) = self.domain_filter.take() {
            if domains.len() > WEB_SEARCH_MAX_DOMAINS {
                anyhow::bail!("domainFilter must contain at most {WEB_SEARCH_MAX_DOMAINS} domains");
            }
            let domains = domains
                .into_iter()
                .map(|domain| validate_domain_filter(domain.trim()))
                .collect::<anyhow::Result<Vec<_>>>()?;
            self.domain_filter = Some(domains);
        }
        Ok(self)
    }

    pub(crate) fn normalized_queries(&self) -> Vec<String> {
        self.queries.clone()
    }

    pub(crate) fn num_results(&self) -> u64 {
        self.num_results.unwrap_or(WEB_SEARCH_DEFAULT_RESULTS)
    }

    pub(crate) fn include_content(&self) -> bool {
        self.include_content
            .unwrap_or(WEB_SEARCH_DEFAULT_INCLUDE_CONTENT)
    }
}

fn validate_domain_filter(domain: &str) -> anyhow::Result<String> {
    let domain = domain.trim();
    let Some(domain_without_prefix) = domain.strip_prefix('-') else {
        return validate_domain_name(domain).map(|()| domain.to_string());
    };
    if domain_without_prefix.starts_with('-') {
        anyhow::bail!("domainFilter exclusions may use only one leading '-'");
    }
    validate_domain_name(domain_without_prefix)?;
    Ok(format!("-{domain_without_prefix}"))
}

fn validate_domain_name(domain: &str) -> anyhow::Result<()> {
    if domain.is_empty() {
        anyhow::bail!("domainFilter entries must not be empty");
    }
    if domain.len() > WEB_SEARCH_MAX_DOMAIN_CHARS {
        anyhow::bail!(
            "domainFilter domain portion must be at most {WEB_SEARCH_MAX_DOMAIN_CHARS} characters"
        );
    }
    if domain.contains("://")
        || domain.contains('/')
        || domain.contains('\\')
        || domain.contains(':')
        || domain.chars().any(char::is_whitespace)
    {
        anyhow::bail!(
            "domainFilter entries must be bare domains without schemes, ports, paths, or whitespace"
        );
    }
    if domain.starts_with('.') || domain.ends_with('.') || domain.contains("..") {
        anyhow::bail!("domainFilter entries must not contain empty labels");
    }
    for label in domain.split('.') {
        if label.is_empty() {
            anyhow::bail!("domainFilter entries must not contain empty labels");
        }
        if label.len() > 63 {
            anyhow::bail!("domainFilter labels must be at most 63 characters");
        }
        if label.starts_with('-') || label.ends_with('-') {
            anyhow::bail!("domainFilter labels must not start or end with '-'");
        }
        if !label
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || byte == b'-')
        {
            anyhow::bail!(
                "domainFilter entries must contain only ASCII letters, digits, dots, and hyphens"
            );
        }
    }
    Ok(())
}

#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct CodeSearchArgs {
    pub(crate) query: String,
    #[serde(rename = "maxTokens")]
    pub(crate) max_tokens: Option<u64>,
}

impl CodeSearchArgs {
    pub(crate) fn validate(mut self) -> anyhow::Result<Self> {
        self.query = self.query.trim().to_string();
        if self.query.is_empty() {
            anyhow::bail!("query must not be empty");
        }
        if self.query.chars().count() > 512 {
            anyhow::bail!("query must be at most 512 characters");
        }
        if let Some(max_tokens) = self.max_tokens
            && !(CODE_SEARCH_MIN_MAX_TOKENS..=CODE_SEARCH_MAX_MAX_TOKENS).contains(&max_tokens)
        {
            anyhow::bail!(
                "maxTokens must be between {CODE_SEARCH_MIN_MAX_TOKENS} and {CODE_SEARCH_MAX_MAX_TOKENS}"
            );
        }
        Ok(self)
    }

    pub(crate) fn max_tokens(&self) -> u64 {
        self.max_tokens.unwrap_or(CODE_SEARCH_DEFAULT_MAX_TOKENS)
    }
}

#[cfg(test)]
mod lsp_arg_tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn find_query_boundaries_count_characters() {
        for query in ["a".repeat(512), "é".repeat(512)] {
            assert!(
                FindArgs {
                    query,
                    path: None,
                    kind: None,
                    limit: None,
                    offset: None
                }
                .validate()
                .is_ok()
            );
        }
        for query in ["a".repeat(513), "é".repeat(513)] {
            assert!(
                FindArgs {
                    query,
                    path: None,
                    kind: None,
                    limit: None,
                    offset: None
                }
                .validate()
                .is_err()
            );
        }
    }
    #[test]
    fn web_search_requires_queries_array_and_trims_items() {
        let args = serde_json::from_value::<WebSearchArgs>(json!({"queries":[" rust ", "cargo"]}))
            .unwrap()
            .validate()
            .unwrap();
        assert_eq!(args.normalized_queries(), vec!["rust", "cargo"]);
        assert!(serde_json::from_value::<WebSearchArgs>(json!({"query":"rust"})).is_err());
        assert!(serde_json::from_value::<WebSearchArgs>(json!({})).is_err());
        assert!(
            serde_json::from_value::<WebSearchArgs>(json!({"queries":[]}))
                .unwrap()
                .validate()
                .is_err()
        );
        assert!(
            serde_json::from_value::<WebSearchArgs>(json!({"queries":["   "]}))
                .unwrap()
                .validate()
                .is_err()
        );

        let max_ascii =
            serde_json::from_value::<WebSearchArgs>(json!({"queries":["a".repeat(512)]}))
                .unwrap()
                .validate()
                .unwrap();
        assert_eq!(max_ascii.queries[0].chars().count(), 512);
        assert!(
            serde_json::from_value::<WebSearchArgs>(json!({"queries":["a".repeat(513)]}))
                .unwrap()
                .validate()
                .is_err()
        );
        let max_unicode =
            serde_json::from_value::<WebSearchArgs>(json!({"queries":["é".repeat(512)]}))
                .unwrap()
                .validate()
                .unwrap();
        assert_eq!(max_unicode.queries[0].chars().count(), 512);
        assert!(
            serde_json::from_value::<WebSearchArgs>(json!({"queries":["é".repeat(513)]}))
                .unwrap()
                .validate()
                .is_err()
        );
    }

    #[test]
    fn web_extract_rows_reject_duplicate_field_names_after_normalization() {
        let args = serde_json::from_value::<WebExtractArgs>(json!({
            "url": "https://example.test/article",
            "operation": "rows",
            "selector": ".item",
            "fields": [
                {"name": " title ", "selector": "h2"},
                {"name": "title", "selector": "h3"}
            ]
        }))
        .unwrap();

        let error = args.validate().unwrap_err().to_string();
        assert!(error.contains("fields[1].name"), "{error}");
        assert!(error.contains("title"), "{error}");
    }

    #[test]
    fn web_extract_accepts_required_null_placeholders_from_provider_schema() {
        let outline = serde_json::from_value::<WebExtractArgs>(json!({
            "url": "https://example.test/article",
            "operation": "outline",
            "query": null,
            "selector": null,
            "attribute": null,
            "fields": null,
            "limit": null,
            "offset": null
        }))
        .unwrap()
        .validate()
        .unwrap();
        assert_eq!(outline.operation, WebExtractOperation::Outline);

        let rows = serde_json::from_value::<WebExtractArgs>(json!({
            "url": "https://example.test/article",
            "operation": "rows",
            "query": null,
            "selector": ".item",
            "attribute": null,
            "fields": [{"name": "title", "selector": "h2", "attribute": null}],
            "limit": 10,
            "offset": 0
        }))
        .unwrap()
        .validate()
        .unwrap();
        assert_eq!(rows.operation, WebExtractOperation::Rows);
        assert_eq!(rows.fields.unwrap()[0].attribute, None);
    }

    #[test]
    fn code_search_query_boundaries_count_characters() {
        for query in ["a".repeat(512), "é".repeat(512)] {
            assert!(
                CodeSearchArgs {
                    query,
                    max_tokens: None
                }
                .validate()
                .is_ok()
            );
        }
        for query in ["a".repeat(513), "é".repeat(513)] {
            assert!(
                CodeSearchArgs {
                    query,
                    max_tokens: None
                }
                .validate()
                .is_err()
            );
        }
    }
}
