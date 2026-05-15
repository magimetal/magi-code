use serde_json::Value;
use std::{collections::BTreeMap, io::Read};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HttpRequest {
    pub method: String,
    pub url: String,
    pub headers: BTreeMap<String, String>,
    pub body: Value,
}

pub trait HttpTransport {
    fn stream_json(
        &self,
        request: HttpRequest,
        on_chunk: &mut dyn FnMut(&str),
    ) -> anyhow::Result<()>;
}

#[derive(Debug, Clone, Default)]
pub struct ReqwestHttpTransport;

impl HttpTransport for ReqwestHttpTransport {
    fn stream_json(
        &self,
        request: HttpRequest,
        on_chunk: &mut dyn FnMut(&str),
    ) -> anyhow::Result<()> {
        let client = reqwest::blocking::Client::new();
        let mut builder = client.post(&request.url);
        for (name, value) in &request.headers {
            builder = builder.header(name, value);
        }
        let response = builder.json(&request.body).send()?;
        if !response.status().is_success() {
            let status = response.status();
            let body = redact_response_body(&response.text().unwrap_or_default());
            anyhow::bail!(
                "provider request failed for {} with status {status}: {body}",
                request.url
            );
        }
        let mut response = response;
        let mut buffer = [0_u8; 8192];
        let mut pending_utf8 = Vec::new();
        loop {
            let read = response.read(&mut buffer)?;
            if read == 0 {
                break;
            }
            dispatch_utf8_bytes(&mut pending_utf8, &buffer[..read], on_chunk)?;
        }
        if !pending_utf8.is_empty() {
            let chunk = std::str::from_utf8(&pending_utf8)?;
            on_chunk(chunk);
        }
        Ok(())
    }
}

pub(crate) fn dispatch_utf8_bytes(
    pending: &mut Vec<u8>,
    bytes: &[u8],
    on_chunk: &mut dyn FnMut(&str),
) -> anyhow::Result<()> {
    pending.extend_from_slice(bytes);
    match std::str::from_utf8(pending) {
        Ok(chunk) => {
            on_chunk(chunk);
            pending.clear();
            Ok(())
        }
        Err(error) => {
            let valid_up_to = error.valid_up_to();
            if valid_up_to > 0 {
                let valid = std::str::from_utf8(&pending[..valid_up_to])?;
                on_chunk(valid);
                pending.drain(..valid_up_to);
            }
            if error.error_len().is_some() {
                anyhow::bail!("provider stream contained invalid UTF-8");
            }
            Ok(())
        }
    }
}

fn redact_response_body(body: &str) -> String {
    let mut text = body.to_string();
    for marker in ["sk-", "eyJ"] {
        while let Some(index) = text.find(marker) {
            let token_len = text[index..]
                .chars()
                .take_while(|ch| ch.is_ascii_alphanumeric() || matches!(ch, '_' | '-' | '.'))
                .map(char::len_utf8)
                .sum::<usize>();
            text.replace_range(index..index + token_len, "<redacted>");
        }
    }
    text
}

#[cfg(test)]
mod tests {
    use super::redact_response_body;

    #[test]
    fn redact_response_body_removes_failed_response_secrets() {
        let api_key = "sk-fakeKeyOnlyForRedactionCoverage123";
        let jwt = "eyJfakeHeader.eyJfakePayload.fakeSignature";
        let body = format!(
            "request failed: status=401 error=invalid credentials \
             key={api_key} token={jwt} retry=false"
        );

        let redacted = redact_response_body(&body);

        assert!(redacted.contains("status=401"));
        assert!(redacted.contains("error=invalid credentials"));
        assert!(redacted.contains("retry=false"));
        assert_eq!(redacted.matches("<redacted>").count(), 2);
        assert!(!redacted.contains(api_key));
        assert!(!redacted.contains(jwt));
        assert!(!redacted.contains("sk-"));
        assert!(!redacted.contains("eyJ"));
    }
}
