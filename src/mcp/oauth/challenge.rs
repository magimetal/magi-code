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
        let Ok(line) = line.to_str() else {
            continue;
        };
        let mut current = None;
        let mut quoted = false;
        let mut escaped = false;
        let mut start = 0;
        let mut parts = Vec::new();
        for (i, byte) in line.bytes().enumerate() {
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
            let part = part.trim();
            if part.is_empty() {
                continue;
            }
            let end = part
                .find(|c: char| c.is_ascii_whitespace() || c == '=')
                .unwrap_or(part.len());
            let rest = part[end..].trim_start();
            let mut param = part;
            if !rest.starts_with('=') {
                if let Some(challenge) = current.take()
                    && bearer.replace(challenge).is_some()
                {
                    return Err(invalid());
                }
                if !part[..end].eq_ignore_ascii_case("Bearer") {
                    continue;
                }
                current = Some(BearerChallenge::default());
                param = rest;
            }
            let Some(challenge) = &mut current else {
                continue;
            };
            let Some((key, raw)) = param.split_once('=') else {
                continue;
            };
            let raw = raw.trim();
            if key.trim().eq_ignore_ascii_case("resource_metadata") {
                let value = parameter_value(raw)
                    .filter(|value| !value.is_empty())
                    .ok_or_else(invalid)?;
                if challenge.metadata.replace(value).is_some() {
                    return Err(invalid());
                }
            } else if key.trim().eq_ignore_ascii_case("scope") {
                let value = parameter_value(raw).ok_or_else(invalid)?;
                if !challenge.scopes.is_empty() {
                    return Err(invalid());
                }
                challenge.scopes = scope_list(&value)
                    .filter(|scopes| !scopes.is_empty())
                    .ok_or_else(invalid)?;
            } else if key.trim().eq_ignore_ascii_case("error") {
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

fn parameter_value(raw: &str) -> Option<String> {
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

pub(super) fn scope_list(value: &str) -> Option<Vec<String>> {
    if value.len() > 1024 {
        return None;
    }
    if value.is_empty() {
        return Some(Vec::new());
    }
    let scopes = value.split(' ').map(str::to_owned).collect::<Vec<_>>();
    valid_scopes(&scopes).then_some(scopes)
}

pub(super) fn valid_scopes(scopes: &[String]) -> bool {
    scopes.len() <= 32
        && scopes.iter().map(String::len).sum::<usize>() <= 992
        && scopes.iter().all(|scope| {
            !scope.is_empty()
                && scope.len() <= 128
                && scope
                    .bytes()
                    .all(|b| matches!(b, 0x21 | 0x23..=0x5b | 0x5d..=0x7e))
        })
}

pub(crate) fn has_bearer_challenge(headers: &HeaderMap) -> bool {
    bearer_challenge(headers).ok().flatten().is_some()
}

pub(crate) fn insufficient_scope(headers: &HeaderMap) -> Option<Vec<String>> {
    let challenge = bearer_challenge(headers).ok().flatten()?;
    (challenge.error.as_deref() == Some("insufficient_scope")).then_some(challenge.scopes)
}
