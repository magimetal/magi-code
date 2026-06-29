use std::{error::Error, fmt};

use crate::providers::CODEX_RESPONSES_URL;

pub(crate) const CODEX_SESSION_EXPIRED_MESSAGE: &str =
    "Your ChatGPT session expired before this request finished.";

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum ProviderErrorKind {
    HttpStatus { status: u16 },
    Transport,
    StreamTerminal,
    StreamFailedIncomplete,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct ProviderError {
    kind: ProviderErrorKind,
    message: String,
}

impl ProviderError {
    pub(crate) fn http_status(status: u16, message: impl Into<String>) -> Self {
        Self {
            kind: ProviderErrorKind::HttpStatus { status },
            message: message.into(),
        }
    }

    pub(crate) fn transport(message: impl Into<String>) -> Self {
        Self {
            kind: ProviderErrorKind::Transport,
            message: message.into(),
        }
    }

    pub(crate) fn stream_terminal(message: impl Into<String>) -> Self {
        Self {
            kind: ProviderErrorKind::StreamTerminal,
            message: message.into(),
        }
    }

    pub(crate) fn stream_failed_incomplete(message: impl Into<String>) -> Self {
        Self {
            kind: ProviderErrorKind::StreamFailedIncomplete,
            message: message.into(),
        }
    }

    pub(crate) fn is_incomplete_semantic_progress_timeout(&self) -> bool {
        self.kind == ProviderErrorKind::StreamFailedIncomplete
            && self
                .message
                .contains("provider stream no semantic progress before timeout")
            && !self.message.contains("unsafe tool-call progress")
    }

    pub(crate) fn http_status_code(&self) -> Option<u16> {
        match self.kind {
            ProviderErrorKind::HttpStatus { status } => Some(status),
            ProviderErrorKind::Transport
            | ProviderErrorKind::StreamTerminal
            | ProviderErrorKind::StreamFailedIncomplete => None,
        }
    }

    pub(crate) fn is_codex_session_expired_401(&self) -> bool {
        self.http_status_code() == Some(401)
            && self.message.contains(CODEX_RESPONSES_URL)
            && self.message.contains(CODEX_SESSION_EXPIRED_MESSAGE)
    }

    pub(crate) fn is_retryable(&self) -> bool {
        match self.kind {
            ProviderErrorKind::HttpStatus { status } => {
                matches!(status, 408 | 425 | 429 | 500 | 502 | 503 | 504)
            }
            ProviderErrorKind::Transport
            | ProviderErrorKind::StreamTerminal
            | ProviderErrorKind::StreamFailedIncomplete => true,
        }
    }
}

impl fmt::Display for ProviderError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(&self.message)
    }
}

impl Error for ProviderError {}

pub(crate) fn retryable_provider_error(error: &anyhow::Error) -> bool {
    error
        .downcast_ref::<ProviderError>()
        .is_some_and(ProviderError::is_retryable)
}

pub(crate) fn codex_session_expired_provider_error(error: &anyhow::Error) -> bool {
    error
        .downcast_ref::<ProviderError>()
        .is_some_and(ProviderError::is_codex_session_expired_401)
}

pub(crate) fn incomplete_semantic_progress_timeout_error(error: &anyhow::Error) -> bool {
    error
        .downcast_ref::<ProviderError>()
        .is_some_and(ProviderError::is_incomplete_semantic_progress_timeout)
}

#[cfg(test)]
mod tests {
    use super::{CODEX_SESSION_EXPIRED_MESSAGE, ProviderError};

    #[test]
    fn incomplete_semantic_progress_timeout_recovery_is_narrow() {
        assert!(ProviderError::stream_failed_incomplete(
            "provider stream ended prematurely after partial response; response is incomplete: provider stream no semantic progress before timeout"
        )
        .is_incomplete_semantic_progress_timeout());
        assert!(!ProviderError::stream_failed_incomplete(
            "provider stream ended prematurely after partial response; response is incomplete: connection reset"
        )
        .is_incomplete_semantic_progress_timeout());
        assert!(!ProviderError::stream_failed_incomplete(
            "provider stream ended prematurely after partial response; response is incomplete: provider stream no semantic progress before timeout; unsafe tool-call progress observed"
        )
        .is_incomplete_semantic_progress_timeout());
        assert!(
            !ProviderError::stream_terminal("provider stream no semantic progress before timeout")
                .is_incomplete_semantic_progress_timeout()
        );
    }

    #[test]
    fn provider_http_status_retryability_is_scoped() {
        assert!(ProviderError::http_status(503, "unavailable").is_retryable());
        assert!(ProviderError::http_status(429, "rate limit").is_retryable());
        let auth = ProviderError::http_status(401, "auth");
        assert!(!auth.is_retryable());
        assert_eq!(auth.http_status_code(), Some(401));
        assert!(!auth.is_codex_session_expired_401());
        assert!(!ProviderError::http_status(404, "missing").is_retryable());
        assert!(
            ProviderError::http_status(
                401,
                format!(
                    "provider request failed for {} with status 401 Unauthorized: {}",
                    crate::providers::CODEX_RESPONSES_URL,
                    CODEX_SESSION_EXPIRED_MESSAGE
                ),
            )
            .is_codex_session_expired_401()
        );
    }
}
