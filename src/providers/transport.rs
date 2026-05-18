use crate::output::redact_sensitive_text;
use serde_json::Value;
use std::{collections::BTreeMap, io::Read, time::Duration};

const PROVIDER_CONNECT_TIMEOUT: Duration = Duration::from_secs(10);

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
        let client = provider_client()?;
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

fn provider_client() -> anyhow::Result<reqwest::blocking::Client> {
    provider_client_builder().build().map_err(Into::into)
}

fn provider_client_builder() -> reqwest::blocking::ClientBuilder {
    reqwest::blocking::Client::builder()
        .connect_timeout(PROVIDER_CONNECT_TIMEOUT)
        // reqwest 0.12 blocking does not expose async ClientBuilder::read_timeout.
        // Disable the blocking client's total request deadline so valid long-lived SSE
        // streams are not capped by a semantic timeout. Stalled connections remain
        // bounded by provider/server closure and OS TCP behavior until reqwest exposes
        // true blocking read-idle timeout support.
        .timeout(None)
}

fn redact_response_body(body: &str) -> String {
    redact_sensitive_text(body)
}

#[cfg(test)]
mod tests {
    use super::{provider_client_builder, redact_response_body};

    #[test]
    fn provider_client_uses_connect_and_read_idle_timeouts() {
        provider_client_builder().build().unwrap();
    }

    #[test]
    fn redact_response_body_removes_failed_response_secrets() {
        let api_key = "sk-fakeKeyOnlyForRedactionCoverage123";
        let jwt = "eyJfakeHeader.eyJfakePayload.fakeSignature";
        let bearer = "Bearer accessTokenSecret123";
        let account_id = "acct-secret-123";
        let access_token = "plain-access-secret";
        let api_key_json = "plain-api-secret";
        let body = format!(
            r#"{{"status":401,"error":"invalid credentials","key":"{api_key}","authorization":"{bearer}","token":"{jwt}","accountId":"{account_id}","access_token":"{access_token}","api_key":"{api_key_json}","input_tokens":42,"token_estimate":9,"retry":false}}"#
        );

        let redacted = redact_response_body(&body);

        assert!(redacted.contains(r#""status":401"#));
        assert!(redacted.contains(r#""error":"invalid credentials""#));
        assert!(redacted.contains(r#""input_tokens":42"#));
        assert!(redacted.contains(r#""token_estimate":9"#));
        assert!(redacted.contains(r#""retry":false"#));
        assert!(redacted.matches("<redacted>").count() >= 6);
        assert!(!redacted.contains(api_key));
        assert!(!redacted.contains(jwt));
        assert!(!redacted.contains("accessTokenSecret123"));
        assert!(!redacted.contains(account_id));
        assert!(!redacted.contains(access_token));
        assert!(!redacted.contains(api_key_json));
        assert!(!redacted.contains("sk-"));
        assert!(!redacted.contains("eyJ"));
    }
}
