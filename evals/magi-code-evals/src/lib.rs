pub mod agent;
pub mod cases;
pub mod error;
pub mod fixture;
pub mod matrix;
pub mod mock_exa;
pub mod providers;
pub mod runner;
mod upload;

pub use agent::MagiCodeAgent;
pub use error::{EvalHarnessError, Result};
pub use fixture::{PromptFixture, PromptFixtureLoader};
pub use mock_exa::{MockExaResponse, MockExaResult, MockExaServer};
pub use providers::{
    AnthropicConfig, AnthropicProvider, ClaudeCodeConfig, ClaudeCodeProvider, OpenAiCodexConfig,
    OpenAiCodexProvider, OpenAiCompatibleConfig, OpenAiCompatibleProvider,
};
