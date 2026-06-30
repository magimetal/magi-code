use std::path::PathBuf;

pub type Result<T> = std::result::Result<T, EvalHarnessError>;

#[derive(Debug, thiserror::Error)]
pub enum EvalHarnessError {
    #[error("failed to resolve magi-code repository root from {manifest_dir}")]
    RepoRoot { manifest_dir: PathBuf },

    #[error("failed to run prompt dump command `{program}`: {source}")]
    PromptDumpSpawn {
        program: String,
        #[source]
        source: std::io::Error,
    },

    #[error("prompt dump command failed for provider `{provider}` with status {status}: {stderr}")]
    PromptDumpFailed {
        provider: String,
        status: String,
        stderr: String,
    },

    #[error(
        "failed to parse prompt dump JSON for provider `{provider}`: {source}. stderr: {stderr}"
    )]
    PromptDumpJson {
        provider: String,
        #[source]
        source: serde_json::Error,
        stderr: String,
    },

    #[error("provider auth failed: {0}")]
    ProviderAuth(String),

    #[error("provider `{provider}` HTTP request failed: {source}")]
    ProviderHttp {
        provider: String,
        #[source]
        source: reqwest::Error,
    },

    #[error("provider `{provider}` HTTP {operation} failed after {attempts} attempt(s): {source}")]
    ProviderHttpWithContext {
        provider: String,
        operation: &'static str,
        attempts: usize,
        #[source]
        source: reqwest::Error,
    },

    #[error("provider `{provider}` returned HTTP {status}: {body}")]
    ProviderStatus {
        provider: String,
        status: u16,
        body: String,
    },

    #[error("provider SSE parse failed: {0}")]
    ProviderSse(String),
}
