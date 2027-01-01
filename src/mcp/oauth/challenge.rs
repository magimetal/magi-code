use crate::mcp::{McpError, McpResult};
use reqwest::header::{HeaderMap, WWW_AUTHENTICATE};

const MAX_HEADER_BYTES: usize = 8192;

#[derive(Default)]
pub(super) struct BearerChallenge {
    pub(super) metadata: Option<String>,
    pub(super) scopes: Vec<String>,
    error: Option<String>,
}

pub(super) fn bearer_challenge(headers: &HeaderMap) -> McpResult<Option<BearerChallenge>> {
    let invalid = || McpError::Config("invalid or ambiguous OAuth Bearer challenge".to_owned());
    let mut bearer = None;
    let mut size = 0usize;
    for line in headers.get_all(WWW_AUTHENTICATE) {
        size = size.saturating_add(line.as_bytes().len());
        if size > MAX_HEADER_BYTES {
            return Err(invalid());
        }
        let line = line.as_bytes();
        let mut current = None;
        let mut saw_scope = false;
        let mut quoted = false;
        let mut escaped = false;
        let mut start = 0;
        let mut parts = Vec::new();
        for (i, byte) in line.iter().copied().enumerate() {
            if escaped {
                escaped = false;
                continue;
            }
            match byte {
                b'\\' if quoted => escaped = true,
                b'"' => quoted = !quoted,
                b',' if !quoted => {
                    parts.push(&line[start..i]);
                    start = i + 1;
                }
                _ => {}
            }
        }
        if quoted || escaped {
            return Err(invalid());
        }
        parts.push(&line[start..]);
        for part in parts {
            let part = part.trim_ascii();
            if part.is_empty() {
                continue;
            }
            let end = part
                .iter()
                .position(|c| c.is_ascii_whitespace() || *c == b'=')
                .unwrap_or(part.len());
            let rest = part[end..].trim_ascii_start();
            let mut param = part;
            if !rest.starts_with(b"=") {
                if let Some(challenge) = current.take()
                    && bearer.replace(challenge).is_some()
                {
                    return Err(invalid());
                }
                if !part[..end].eq_ignore_ascii_case(b"Bearer") {
                    continue;
                }
                current = Some(BearerChallenge::default());
                saw_scope = false;
                param = rest;
            }
            let Some(challenge) = &mut current else {
                continue;
            };
            let Some(separator) = param.iter().position(|byte| *byte == b'=') else {
                continue;
            };
            let key = param[..separator].trim_ascii();
            let raw = param[separator + 1..].trim_ascii();
            if key.eq_ignore_ascii_case(b"resource_metadata") {
                let value = parameter_value(raw)
                    .filter(|value| !value.is_empty())
                    .ok_or_else(invalid)?;
                if challenge.metadata.replace(value).is_some() {
                    return Err(invalid());
                }
            } else if key.eq_ignore_ascii_case(b"scope") {
                if std::mem::replace(&mut saw_scope, true) {
                    return Err(invalid());
                }
                challenge.scopes = parameter_value(raw)
                    .map(|value| parsed_scopes(&value))
                    .unwrap_or_default();
            } else if key.eq_ignore_ascii_case(b"error") {
                let value = parameter_value(raw).ok_or_else(invalid)?;
                if challenge.error.replace(value).is_some() {
                    return Err(invalid());
                }
            }
        }
        if let Some(challenge) = current
            && bearer.replace(challenge).is_some()
        {
            return Err(invalid());
        }
    }
    Ok(bearer)
}

fn parameter_value(raw: &[u8]) -> Option<String> {
    let raw = std::str::from_utf8(raw).ok()?;
    if let Some(raw) = raw.strip_prefix('"') {
        let raw = raw.strip_suffix('"')?;
        let mut result = String::new();
        let mut chars = raw.chars();
        while let Some(c) = chars.next() {
            match c {
                '\\' => result.push(chars.next()?),
                '"' => return None,
                _ => result.push(c),
            }
        }
        Some(result)
    } else if raw.bytes().all(|b| matches!(b, 0x21..=0x7e) && b != b'"') {
        Some(raw.to_owned())
    } else {
        None
    }
}

pub(super) fn parsed_scopes(value: &str) -> Vec<String> {
    value
        .split_whitespace()
        .filter(|scope| valid_scope(scope))
        .map(str::to_owned)
        .collect()
}

pub(super) fn valid_scope(scope: &str) -> bool {
    !scope.is_empty()
        && scope
            .bytes()
            .all(|b| matches!(b, 0x21 | 0x23..=0x5b | 0x5d..=0x7e))
}

pub(super) fn displayed_scopes<'a>(scopes: impl Iterator<Item = &'a String>) -> Vec<String> {
    let mut total = 0;
    scopes
        .filter(|scope| scope.len() <= 128 && valid_scope(scope))
        .take(32)
        .take_while(|scope| {
            total += scope.len() + 1;
            total <= 1024
        })
        .cloned()
        .collect()
}

pub(crate) fn has_bearer_challenge(headers: &HeaderMap) -> bool {
    bearer_challenge(headers).ok().flatten().is_some()
}

pub(crate) fn insufficient_scope(headers: &HeaderMap) -> Option<Vec<String>> {
    let challenge = bearer_challenge(headers).ok().flatten()?;
    (challenge.error.as_deref() == Some("insufficient_scope"))
        .then(|| displayed_scopes(challenge.scopes.iter()))
}
