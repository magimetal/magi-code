use crate::{
    persistence::atomic_write,
    sessions::{record_session_event, Session, SessionEvent},
    ChatMessage, Usage,
};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::{
    fs,
    path::{Path, PathBuf},
};

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct ContextBudget {
    #[serde(default = "default_context_enabled")]
    pub enabled: bool,
    #[serde(default = "default_max_tokens")]
    pub max_tokens: usize,
    #[serde(default = "default_reserve_tokens")]
    pub reserve_tokens: usize,
    #[serde(default = "default_keep_recent_tokens")]
    pub keep_recent_tokens: usize,
}

impl Default for ContextBudget {
    fn default() -> Self {
        Self {
            enabled: true,
            max_tokens: default_max_tokens(),
            reserve_tokens: default_reserve_tokens(),
            keep_recent_tokens: default_keep_recent_tokens(),
        }
    }
}

fn default_context_enabled() -> bool {
    true
}
fn default_max_tokens() -> usize {
    128_000
}
fn default_reserve_tokens() -> usize {
    16_384
}
fn default_keep_recent_tokens() -> usize {
    20_000
}

impl ContextBudget {
    pub fn threshold_tokens(&self) -> usize {
        self.max_tokens.saturating_sub(self.reserve_tokens)
    }
}

pub fn estimate_text_tokens(text: &str) -> usize {
    text.chars().count().div_ceil(4).max(1)
}

pub fn estimate_messages_tokens(messages: &[ChatMessage]) -> usize {
    messages
        .iter()
        .map(|message| estimate_text_tokens(&message.content) + 4)
        .sum()
}

pub fn usage_input_tokens(usage: &Usage) -> usize {
    usize::try_from(usage.input).unwrap_or(usize::MAX)
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct FileFingerprint {
    pub path: PathBuf,
    pub len: u64,
    pub modified_nanos: u128,
    pub content_hash: u64,
}

impl FileFingerprint {
    pub fn from_path(path: impl AsRef<Path>) -> anyhow::Result<Self> {
        let path = path.as_ref();
        let metadata = fs::metadata(path)?;
        let modified_nanos = metadata
            .modified()?
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap_or_default()
            .as_nanos();
        let content = fs::read(path)?;
        Ok(Self {
            path: path.to_path_buf(),
            len: metadata.len(),
            modified_nanos,
            content_hash: stable_hash(&content),
        })
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct ContextCacheEntry {
    pub key: String,
    pub token_estimate: usize,
    pub messages: Vec<ChatMessage>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ContextCache {
    root: PathBuf,
}

impl ContextCache {
    pub fn new(root: PathBuf) -> Self {
        Self { root }
    }

    pub fn key(
        provider: &str,
        model: &str,
        system_prompt: &str,
        messages: &[ChatMessage],
        files: &[FileFingerprint],
    ) -> String {
        let mut data = String::new();
        data.push_str(provider);
        data.push('\0');
        data.push_str(model);
        data.push('\0');
        data.push_str(system_prompt);
        for message in messages {
            data.push('\0');
            data.push_str(&format!("{:?}:{}", message.role, message.content));
        }
        for file in files {
            data.push('\0');
            data.push_str(&format!(
                "{}:{}:{}:{}",
                file.path.display(),
                file.len,
                file.modified_nanos,
                file.content_hash
            ));
        }
        format!("{:016x}", stable_hash(data.as_bytes()))
    }

    pub fn read(&self, key: &str) -> anyhow::Result<Option<ContextCacheEntry>> {
        let path = self.path_for_key(key)?;
        if !path.exists() {
            return Ok(None);
        }
        Ok(Some(serde_json::from_str(&fs::read_to_string(path)?)?))
    }

    pub fn write(&self, entry: &ContextCacheEntry) -> anyhow::Result<()> {
        fs::create_dir_all(&self.root)?;
        let path = self.path_for_key(&entry.key)?;
        atomic_write(&path, serde_json::to_string_pretty(entry)?.as_bytes())?;
        Ok(())
    }

    fn path_for_key(&self, key: &str) -> anyhow::Result<PathBuf> {
        validate_cache_key(key)?;
        let path = self.root.join(format!("{key}.json"));
        let normalized_root = lexical_normalize(&self.root);
        let normalized_path = lexical_normalize(&path);
        if !normalized_path.starts_with(&normalized_root) {
            anyhow::bail!("context cache key escapes cache root");
        }
        Ok(path)
    }
}

fn validate_cache_key(key: &str) -> anyhow::Result<()> {
    if key.len() != 16 || !key.chars().all(|ch| ch.is_ascii_hexdigit()) {
        anyhow::bail!("invalid context cache key");
    }
    Ok(())
}

fn lexical_normalize(path: &Path) -> PathBuf {
    let mut normalized = PathBuf::new();
    for component in path.components() {
        match component {
            std::path::Component::CurDir => {}
            std::path::Component::ParentDir => {
                normalized.pop();
            }
            other => normalized.push(other.as_os_str()),
        }
    }
    normalized
}

pub fn latest_compaction_summary(session: &Session) -> anyhow::Result<Option<String>> {
    Ok(session
        .read_recent_events(10_000, 2 * 1024 * 1024)?
        .into_iter()
        .rev()
        .find(|event| event.event_type == "context_compaction")
        .and_then(|event| {
            event
                .payload
                .get("summary")
                .and_then(Value::as_str)
                .map(str::to_string)
        }))
}

pub fn recent_events_context(
    session: &Session,
    keep_recent_tokens: usize,
) -> anyhow::Result<String> {
    let mut selected = Vec::new();
    let mut tokens = 0;
    for event in session
        .read_recent_events(10_000, 2 * 1024 * 1024)?
        .into_iter()
        .rev()
    {
        if event.event_type == "context_compaction" {
            break;
        }
        let line = event_line(&event);
        let line_tokens = estimate_text_tokens(&line);
        if !selected.is_empty() && tokens + line_tokens > keep_recent_tokens {
            break;
        }
        tokens += line_tokens;
        selected.push(line);
    }
    selected.reverse();
    Ok(selected.join("\n"))
}

pub fn session_context_block(
    session: Option<&Session>,
    budget: &ContextBudget,
) -> anyhow::Result<String> {
    let Some(session) = session else {
        return Ok(String::new());
    };
    let mut block = String::new();
    if let Some(summary) = latest_compaction_summary(session)? {
        block.push_str("Latest compacted session summary:\n");
        block.push_str(&summary);
        block.push_str("\n\n");
    }
    let recent = recent_events_context(session, budget.keep_recent_tokens)?;
    if !recent.trim().is_empty() {
        block.push_str("Recent session events:\n");
        block.push_str(&recent);
        block.push('\n');
    }
    Ok(block)
}

pub fn compact_session(
    session: &Session,
    cwd: &Path,
    budget: &ContextBudget,
) -> anyhow::Result<String> {
    // Compaction intentionally reads the full source history to summarize it.
    let events = session.read_events()?;
    let source = events
        .iter()
        .filter(|event| event.event_type != "context_compaction")
        .map(event_line)
        .collect::<Vec<_>>()
        .join("\n");
    if source.trim().is_empty() {
        anyhow::bail!("cannot compact empty session history");
    }
    let source_tokens = estimate_text_tokens(&source);
    let target_tokens = budget
        .keep_recent_tokens
        .min(budget.threshold_tokens())
        .max(1);
    let header = "Deterministic extractive summary of earlier session history:\n";
    let header_tokens = estimate_text_tokens(header);
    if header_tokens >= source_tokens || header_tokens >= target_tokens {
        anyhow::bail!("context compaction cannot produce reduced context within target budget");
    }
    let mut max_chars = target_tokens
        .saturating_sub(header_tokens)
        .saturating_mul(4)
        .min(source.len().saturating_sub(1));
    if max_chars == 0 {
        anyhow::bail!("context compaction cannot reduce session history");
    }
    let mut reduced_summary = None;
    while max_chars > 0 {
        let summary = format!("{header}{}", extractive_summary(&source, max_chars));
        let summary_tokens = estimate_text_tokens(&summary);
        if summary_tokens < source_tokens && summary_tokens <= target_tokens {
            reduced_summary = Some((summary, summary_tokens));
            break;
        }
        max_chars -= 1;
    }
    let Some((summary, summary_tokens)) = reduced_summary else {
        anyhow::bail!("context compaction cannot produce reduced context within target budget");
    };
    record_session_event(
        Some(session),
        cwd,
        "context_compaction",
        json!({
            "summary": summary,
            "source_tokens": source_tokens,
            "summary_tokens": summary_tokens,
        }),
    )?;
    Ok(summary)
}

fn extractive_summary(source: &str, max_chars: usize) -> String {
    if source.len() <= max_chars {
        return source.to_string();
    }
    let head_budget = max_chars / 2;
    let tail_budget = max_chars.saturating_sub(head_budget + 32);
    let head = safe_prefix(source, head_budget);
    let tail = safe_suffix(source, tail_budget);
    format!("{head}\n... compacted ...\n{tail}")
}

fn event_line(event: &SessionEvent) -> String {
    let compact_payload = if let Some(text) = event.payload.get("text").and_then(Value::as_str) {
        text.to_string()
    } else if let Some(message) = event.payload.get("message").and_then(Value::as_str) {
        message.to_string()
    } else {
        event.payload.to_string()
    };
    format!(
        "{}: {}",
        event.event_type,
        compact_payload.replace('\n', "\\n")
    )
}

fn safe_prefix(text: &str, max_bytes: usize) -> &str {
    let mut end = max_bytes.min(text.len());
    while end > 0 && !text.is_char_boundary(end) {
        end -= 1;
    }
    &text[..end]
}

fn safe_suffix(text: &str, max_bytes: usize) -> &str {
    let mut start = text.len().saturating_sub(max_bytes);
    while start < text.len() && !text.is_char_boundary(start) {
        start += 1;
    }
    &text[start..]
}

fn stable_hash(bytes: &[u8]) -> u64 {
    let mut hash = 0xcbf29ce484222325_u64;
    for byte in bytes {
        hash ^= u64::from(*byte);
        hash = hash.wrapping_mul(0x100000001b3);
    }
    hash
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::TempDir;

    #[test]
    fn token_estimator_uses_usage_or_chars_fallback() {
        assert_eq!(estimate_text_tokens("abcd"), 1);
        assert_eq!(estimate_text_tokens("abcde"), 2);
        assert_eq!(
            usage_input_tokens(&Usage {
                input: 42,
                ..Usage::default()
            }),
            42
        );
    }

    #[test]
    fn context_cache_key_is_provider_aware() {
        let messages = vec![ChatMessage::user("hello")];
        let openai = ContextCache::key("openai", "m", "sys", &messages, &[]);
        let codex = ContextCache::key("openai-codex", "m", "sys", &messages, &[]);
        assert_ne!(openai, codex);
    }

    #[test]
    fn cache_key_is_stable_and_invalidates_on_file_change() {
        let temp = TempDir::new().unwrap();
        let file = temp.path().join("a.txt");
        fs::write(&file, "one").unwrap();
        let fp1 = FileFingerprint::from_path(&file).unwrap();
        let messages = vec![ChatMessage::user("hello")];
        let key1 = ContextCache::key("p", "m", "sys", &messages, std::slice::from_ref(&fp1));
        let key2 = ContextCache::key("p", "m", "sys", &messages, &[fp1]);
        assert_eq!(key1, key2);
        fs::write(&file, "two").unwrap();
        let fp2 = FileFingerprint::from_path(&file).unwrap();
        let key3 = ContextCache::key("p", "m", "sys", &messages, &[fp2]);
        assert_ne!(key1, key3);
    }

    #[test]
    fn cache_read_write_round_trip() {
        let temp = TempDir::new().unwrap();
        let cache = ContextCache::new(temp.path().join("cache"));
        let entry = ContextCacheEntry {
            key: "0123456789abcdef".to_string(),
            token_estimate: 3,
            messages: vec![ChatMessage::user("hi")],
        };
        assert!(cache.read("0123456789abcdef").unwrap().is_none());
        cache.write(&entry).unwrap();
        assert_eq!(cache.read("0123456789abcdef").unwrap(), Some(entry));
    }

    #[test]
    fn cache_accepts_valid_generated_key_round_trip() {
        let temp = TempDir::new().unwrap();
        let cache = ContextCache::new(temp.path().join("cache"));
        let key = ContextCache::key("p", "m", "sys", &[ChatMessage::user("hi")], &[]);
        let entry = ContextCacheEntry {
            key: key.clone(),
            token_estimate: 1,
            messages: vec![ChatMessage::user("hi")],
        };
        cache.write(&entry).unwrap();
        assert_eq!(cache.read(&key).unwrap(), Some(entry));
    }

    #[test]
    fn cache_rejects_traversal_keys() {
        let temp = TempDir::new().unwrap();
        let cache = ContextCache::new(temp.path().join("cache"));
        for key in ["", "..", "../escape", "abc/def", "not-hex-value"] {
            assert!(cache.read(key).is_err(), "accepted {key}");
        }
    }

    #[test]
    fn cache_rejects_absolute_or_prefixed_keys() {
        let temp = TempDir::new().unwrap();
        let cache = ContextCache::new(temp.path().join("cache"));
        for key in ["/tmp/escape", "C:\\escape", "0123456789abcdeg"] {
            assert!(cache.read(key).is_err(), "accepted {key}");
        }
    }

    #[test]
    fn manual_compaction_appends_event_and_context_includes_summary() {
        let temp = TempDir::new().unwrap();
        let manager = crate::sessions::SessionManager::new(temp.path().join("sessions"));
        let session = manager.create().unwrap();
        session
            .append(&SessionEvent::new(
                "user_input",
                session.id().to_string(),
                temp.path().to_path_buf(),
                json!({"text":"x".repeat(200)}),
            ))
            .unwrap();
        let budget = ContextBudget {
            keep_recent_tokens: 40,
            ..ContextBudget::default()
        };
        let summary = compact_session(&session, temp.path(), &budget).unwrap();
        assert!(summary.contains("Deterministic extractive summary"));
        let events = session.read_events().unwrap();
        assert_eq!(events.last().unwrap().event_type, "context_compaction");
        let block = session_context_block(Some(&session), &budget).unwrap();
        assert!(block.contains("Latest compacted session summary"));
    }

    #[test]
    fn bounded_context_reads_keep_recent_events() {
        let temp = TempDir::new().unwrap();
        let manager = crate::sessions::SessionManager::new(temp.path().join("sessions"));
        let session = manager.create().unwrap();
        for index in 0..50 {
            session
                .append(&SessionEvent::new(
                    "user_input",
                    session.id().to_string(),
                    temp.path().to_path_buf(),
                    json!({"text": format!("event-{index}")}),
                ))
                .unwrap();
        }
        let recent = recent_events_context(&session, 8).unwrap();
        assert!(recent.contains("event-49"));
        assert!(!recent.contains("event-0"));
    }

    #[test]
    fn compaction_rejects_final_summary_that_is_not_reduced() {
        let temp = TempDir::new().unwrap();
        let manager = crate::sessions::SessionManager::new(temp.path().join("sessions"));
        let session = manager.create().unwrap();
        session
            .append(&SessionEvent::new(
                "user_input",
                session.id().to_string(),
                temp.path().to_path_buf(),
                json!({"text":"short"}),
            ))
            .unwrap();
        let budget = ContextBudget {
            keep_recent_tokens: 20,
            ..ContextBudget::default()
        };

        let error = compact_session(&session, temp.path(), &budget).unwrap_err();

        assert!(error
            .to_string()
            .contains("cannot produce reduced context within target budget"));
        let events = session.read_events().unwrap();
        assert!(!events
            .iter()
            .any(|event| event.event_type == "context_compaction"));
    }
}
