use regex::Regex;
use std::sync::OnceLock;

pub(crate) fn redact_sensitive_text(text: &str) -> String {
    let out = data_url_base64_regex().replace_all(text, "data:<redacted>;base64,<redacted>");
    let out = secret_token_regex().replace_all(&out, "<redacted>");
    let out = bearer_regex().replace_all(&out, "${prefix}<redacted>");
    assignment_regex()
        .replace_all(&out, "${key}${sep}<redacted>")
        .into_owned()
}

#[derive(Debug, Default, Clone)]
pub(crate) struct StreamingRedactor {
    pending: String,
    suppressing_secret_until_delimiter: bool,
}

impl StreamingRedactor {
    const HOLD_BACK_CHARS: usize = 96;
    // ponytail: fixed cap bounds delimiter-free streams without rewriting redaction as a parser.
    // Ceiling: one long credential value is suppressed until delimiter/flush; upgrade path is token-state redaction.
    const MAX_PENDING_CHARS: usize = Self::HOLD_BACK_CHARS * 8;

    pub(crate) fn push(&mut self, text: &str) -> String {
        self.pending.push_str(text);
        if self.suppressing_secret_until_delimiter {
            return self.drain_suppressed_secret();
        }
        let char_count = self.pending.chars().count();
        if char_count <= Self::HOLD_BACK_CHARS {
            return String::new();
        }
        let emit_chars = char_count - Self::HOLD_BACK_CHARS;
        let split = char_split_index(&self.pending, emit_chars);
        let candidate = &self.pending[..split];
        let safe_split = candidate
            .rfind(|ch: char| ch.is_whitespace() || matches!(ch, ',' | ';' | '}' | ']'))
            .map(|index| index + self.pending[index..].chars().next().unwrap().len_utf8())
            .unwrap_or(0);
        if safe_split == 0 {
            if char_count <= Self::MAX_PENDING_CHARS {
                return String::new();
            }
            let forced_split = char_split_index(&self.pending, char_count - Self::HOLD_BACK_CHARS);
            let emitted = self.pending.drain(..forced_split).collect::<String>();
            let redacted = redact_sensitive_text(&emitted);
            if redacted.contains("<redacted>") && redacted != emitted {
                self.suppressing_secret_until_delimiter = true;
            }
            return redacted;
        }
        let emitted = self.pending.drain(..safe_split).collect::<String>();
        redact_sensitive_text(&emitted)
    }

    fn drain_suppressed_secret(&mut self) -> String {
        let delimiter = self
            .pending
            .find(|ch: char| ch.is_whitespace() || matches!(ch, ',' | ';' | '}' | ']'));
        match delimiter {
            Some(index) => {
                let split = index + self.pending[index..].chars().next().unwrap().len_utf8();
                self.pending.drain(..split);
                self.suppressing_secret_until_delimiter = false;
                String::new()
            }
            None => {
                let char_count = self.pending.chars().count();
                if char_count > Self::HOLD_BACK_CHARS {
                    let split = char_split_index(&self.pending, char_count - Self::HOLD_BACK_CHARS);
                    self.pending.drain(..split);
                }
                String::new()
            }
        }
    }

    pub(crate) fn flush(&mut self) -> String {
        if self.pending.is_empty() {
            return String::new();
        }
        let pending = std::mem::take(&mut self.pending);
        if self.suppressing_secret_until_delimiter {
            self.suppressing_secret_until_delimiter = false;
            return String::new();
        }
        redact_sensitive_text(&pending)
    }
}

fn char_split_index(text: &str, chars: usize) -> usize {
    text.char_indices()
        .nth(chars)
        .map(|(index, _)| index)
        .unwrap_or(text.len())
}

pub(crate) fn is_credential_like_key(key: &str) -> bool {
    let normalized = key.to_ascii_lowercase().replace('-', "_");
    matches!(
        normalized.as_str(),
        "authorization"
            | "api_key"
            | "apikey"
            | "password"
            | "passwd"
            | "secret"
            | "token"
            | "access_token"
            | "accesstoken"
            | "refresh_token"
            | "refreshtoken"
            | "auth_token"
            | "authtoken"
            | "id_token"
            | "idtoken"
            | "client_secret"
            | "clientsecret"
            | "account_id"
            | "accountid"
            | "code"
            | "chatgpt_account_id"
    ) || normalized.ends_with("_api_key")
        || normalized.ends_with("_secret")
}

fn data_url_base64_regex() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| {
        Regex::new(r"data:[A-Za-z0-9.+_-]+/[A-Za-z0-9.+_-]+;base64,[A-Za-z0-9+/=_-]+").unwrap()
    })
}

fn secret_token_regex() -> &'static Regex {
    static REGEX: OnceLock<Regex> = OnceLock::new();
    REGEX.get_or_init(|| Regex::new(r"\b(?:sk-[A-Za-z0-9_.-]+|eyJ[A-Za-z0-9_.-]+)\b").unwrap())
}

fn bearer_regex() -> &'static Regex {
    static REGEX: OnceLock<Regex> = OnceLock::new();
    REGEX.get_or_init(|| Regex::new(r"(?i)(?P<prefix>\bbearer\s+)[A-Za-z0-9._~+/=-]{8,}").unwrap())
}

fn assignment_regex() -> &'static Regex {
    static REGEX: OnceLock<Regex> = OnceLock::new();
    REGEX.get_or_init(|| {
        Regex::new(
            r#"(?ix)
            (?P<key>["']?\b(?:authorization|exa[_-]?api[_-]?key|api[_-]?key|key|password|passwd|secret|token|access[_-]?token|refresh[_-]?token|auth[_-]?token|id[_-]?token|client[_-]?secret|account[_-]?id|accountId|chatgpt-account-id|code)\b["']?)
            (?P<sep>\s*[:=]\s*)
            (?P<value>"[^"]*"|'[^']*'|[^\s,;}]+)
            "#,
        )
        .unwrap()
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn redact_sensitive_text_redacts_base64_data_urls() {
        let text = redact_sensitive_text("before data:image/png;base64,YWJj after");
        assert_eq!(text, "before data:<redacted>;base64,<redacted> after");
        assert!(!text.contains("data:image/png;base64"));
        assert!(!text.contains("YWJj"));
    }

    #[test]
    fn streaming_redactor_emits_long_delimiter_free_text_before_flush() {
        let mut redactor = StreamingRedactor::default();
        let mut emitted = String::new();
        for _ in 0..10 {
            emitted.push_str(&redactor.push(&"x".repeat(StreamingRedactor::MAX_PENDING_CHARS)));
        }
        emitted.push_str(&redactor.flush());
        assert!(!emitted.is_empty());
        assert_eq!(emitted.len(), StreamingRedactor::MAX_PENDING_CHARS * 10);
    }

    #[test]
    fn streaming_redactor_suppresses_long_delimiter_free_secret_value() {
        let mut redactor = StreamingRedactor::default();
        let secret = "s".repeat(StreamingRedactor::MAX_PENDING_CHARS * 3);
        let mut emitted = String::new();
        emitted.push_str(&redactor.push("api_key="));
        for chunk in secret.as_bytes().chunks(StreamingRedactor::HOLD_BACK_CHARS) {
            emitted.push_str(&redactor.push(std::str::from_utf8(chunk).unwrap()));
        }
        emitted.push_str(&redactor.flush());
        assert!(emitted.contains("api_key=<redacted>"), "{emitted}");
        assert!(
            !emitted.contains(&secret[..StreamingRedactor::MAX_PENDING_CHARS]),
            "{emitted}"
        );
    }

    #[test]
    fn redact_sensitive_text_handles_common_secret_shapes_without_counts() {
        let redacted = redact_sensitive_text(
            r#"Bearer abcdefghijk password = "open sesame" token=tokensecret {"accountId":"acct-secret-123","access_token":"plain-secret","api_key":"api-secret","input_tokens":42,"token_estimate":9,"status":"error"} cwd=/tmp/project id=call_123"#,
        );
        assert!(redacted.contains("Bearer <redacted>"));
        assert!(redacted.contains("password = <redacted>"));
        assert!(redacted.contains("token=<redacted>"));
        assert!(redacted.contains(r#""input_tokens":42"#));
        assert!(redacted.contains(r#""token_estimate":9"#));
        assert!(!redacted.contains("abcdefghijk"));
        assert!(!redacted.contains("open sesame"));
        assert!(!redacted.contains("tokensecret"));
    }

    #[test]
    fn credential_like_key_does_not_match_usage_counts() {
        assert!(!is_credential_like_key("input_tokens"));
        assert!(!is_credential_like_key("output_token_count"));
        assert!(!is_credential_like_key("token_estimate"));
        assert!(is_credential_like_key("access_token"));
        assert!(is_credential_like_key("api_key"));
        assert!(!is_credential_like_key("key"));
    }
}
