use std::borrow::Cow;
use std::env;

use eval_core::{Agent, EvalError, RunArtifacts, ToolCall};

use crate::fixture::{PromptFixture, PromptFixtureLoader};
use crate::providers::{
    AnthropicConfig, AnthropicProvider, ClaudeCodeConfig, ClaudeCodeProvider, OpenAiCodexConfig,
    OpenAiCodexProvider, OpenAiCompatibleConfig, OpenAiCompatibleProvider, claude_code,
};

#[derive(Debug)]
pub struct MagiCodeAgent {
    fixture: PromptFixture,
    provider: MagiCodeProvider,
}

#[derive(Debug)]
enum MagiCodeProvider {
    Anthropic(AnthropicProvider),
    ClaudeCode(ClaudeCodeProvider),
    OpenAiCodex(OpenAiCodexProvider),
    OpenAiCompatible(OpenAiCompatibleProvider),
}

impl MagiCodeProvider {
    fn run_continuation(
        &self,
        fixture: &PromptFixture,
        instruction: &str,
        prior_tool_calls: &[ToolCall],
    ) -> Result<RunArtifacts, EvalError> {
        match self {
            MagiCodeProvider::Anthropic(provider) => {
                provider.run_continuation(fixture, instruction, prior_tool_calls)
            }
            MagiCodeProvider::ClaudeCode(provider) => {
                provider.run_continuation(fixture, instruction, prior_tool_calls)
            }
            MagiCodeProvider::OpenAiCodex(provider) => {
                provider.run_continuation(fixture, instruction, prior_tool_calls)
            }
            MagiCodeProvider::OpenAiCompatible(provider) => {
                provider.run_continuation(fixture, instruction, prior_tool_calls)
            }
        }
        .map_err(EvalError::agent)
    }
}

impl MagiCodeAgent {
    pub fn for_provider(
        provider: impl AsRef<str>,
        model: impl Into<String>,
    ) -> Result<Self, EvalError> {
        Self::for_provider_with_base_url(provider, model, None)
    }

    pub fn for_provider_with_base_url(
        provider: impl AsRef<str>,
        model: impl Into<String>,
        base_url: Option<&str>,
    ) -> Result<Self, EvalError> {
        let model = model.into();
        match provider.as_ref() {
            "anthropic" => Self::anthropic(model),
            "claude-code" => Self::claude_code(model),
            "openai-codex" => Self::openai_codex(model),
            "openai-compatible" => Self::openai_compatible_with_optional_base_url(model, base_url),
            "zai" => Self::zai(model),
            provider => Err(EvalError::agent(format!(
                "unsupported provider `{provider}`; supported providers: `anthropic`, `claude-code`, `openai-codex`, `openai-compatible`, `zai`"
            ))),
        }
    }

    pub fn anthropic(model: impl Into<String>) -> Result<Self, EvalError> {
        let mut loader = PromptFixtureLoader::new().map_err(EvalError::agent)?;
        let fixture = loader
            .load_provider("anthropic")
            .map_err(EvalError::agent)?;
        Self::anthropic_with_fixture(fixture, model)
    }

    pub fn anthropic_with_fixture(
        fixture: PromptFixture,
        model: impl Into<String>,
    ) -> Result<Self, EvalError> {
        let api_key = env::var("ANTHROPIC_API_KEY")
            .map_err(|_| EvalError::agent("ANTHROPIC_API_KEY is required for Anthropic evals"))?;
        Ok(Self::anthropic_with_provider(
            fixture,
            AnthropicProvider::new(AnthropicConfig::new(model, api_key)),
        ))
    }

    pub fn anthropic_with_provider(fixture: PromptFixture, provider: AnthropicProvider) -> Self {
        Self {
            fixture,
            provider: MagiCodeProvider::Anthropic(provider),
        }
    }

    pub fn claude_code(model: impl Into<String>) -> Result<Self, EvalError> {
        let mut loader = PromptFixtureLoader::new().map_err(EvalError::agent)?;
        let fixture = loader
            .load_provider("claude-code")
            .map_err(EvalError::agent)?;
        Self::claude_code_with_fixture(fixture, model)
    }

    pub fn claude_code_with_fixture(
        fixture: PromptFixture,
        model: impl Into<String>,
    ) -> Result<Self, EvalError> {
        let config = ClaudeCodeConfig::from_env_or_auth_store(model).map_err(EvalError::agent)?;
        Ok(Self::claude_code_with_provider(
            fixture,
            ClaudeCodeProvider::new(config),
        ))
    }

    pub fn claude_code_with_provider(fixture: PromptFixture, provider: ClaudeCodeProvider) -> Self {
        Self {
            fixture,
            provider: MagiCodeProvider::ClaudeCode(provider),
        }
    }

    pub fn openai_codex(model: impl Into<String>) -> Result<Self, EvalError> {
        let mut loader = PromptFixtureLoader::new().map_err(EvalError::agent)?;
        let fixture = loader
            .load_provider("openai-codex")
            .map_err(EvalError::agent)?;
        Self::openai_codex_with_fixture(fixture, model)
    }

    pub fn openai_codex_with_fixture(
        fixture: PromptFixture,
        model: impl Into<String>,
    ) -> Result<Self, EvalError> {
        let config = OpenAiCodexConfig::from_env_or_auth_store(model).map_err(EvalError::agent)?;
        Ok(Self::openai_codex_with_provider(
            fixture,
            OpenAiCodexProvider::new(config),
        ))
    }

    pub fn openai_codex_with_provider(
        fixture: PromptFixture,
        provider: OpenAiCodexProvider,
    ) -> Self {
        Self {
            fixture,
            provider: MagiCodeProvider::OpenAiCodex(provider),
        }
    }
    pub fn openai_compatible(model: impl Into<String>) -> Result<Self, EvalError> {
        Self::openai_compatible_with_optional_base_url(model, None)
    }

    pub fn openai_compatible_with_optional_base_url(
        model: impl Into<String>,
        base_url: Option<&str>,
    ) -> Result<Self, EvalError> {
        let mut loader = PromptFixtureLoader::new().map_err(EvalError::agent)?;
        let fixture = loader
            .load_provider("openai-compatible")
            .map_err(EvalError::agent)?;
        let model = model.into();
        let mut config =
            OpenAiCompatibleConfig::from_env_or_auth_store(model).map_err(EvalError::agent)?;
        if let Some(base_url) = base_url {
            config = config.with_base_url(base_url);
        }
        Ok(Self::openai_compatible_with_provider(
            fixture,
            OpenAiCompatibleProvider::new(config),
        ))
    }

    pub fn openai_compatible_with_fixture(
        fixture: PromptFixture,
        model: impl Into<String>,
    ) -> Result<Self, EvalError> {
        let config =
            OpenAiCompatibleConfig::from_env_or_auth_store(model).map_err(EvalError::agent)?;
        Ok(Self::openai_compatible_with_provider(
            fixture,
            OpenAiCompatibleProvider::new(config),
        ))
    }

    pub fn openai_compatible_with_provider(
        fixture: PromptFixture,
        provider: OpenAiCompatibleProvider,
    ) -> Self {
        Self {
            fixture,
            provider: MagiCodeProvider::OpenAiCompatible(provider),
        }
    }

    pub fn zai(model: impl Into<String>) -> Result<Self, EvalError> {
        let mut loader = PromptFixtureLoader::new().map_err(EvalError::agent)?;
        let fixture = loader
            .load_provider("openai-compatible")
            .map_err(EvalError::agent)?;
        let api_key = env::var("ZAI_API_KEY")
            .map_err(|_| EvalError::agent("ZAI_API_KEY is required for ZAI evals"))?;
        let config = OpenAiCompatibleConfig::new(model, api_key)
            .with_base_url("https://api.z.ai/api/coding/paas/v4");
        Ok(Self::openai_compatible_with_provider(
            fixture,
            OpenAiCompatibleProvider::new(config),
        ))
    }

    pub fn effective_system_prompt(&self) -> Cow<'_, str> {
        match &self.provider {
            MagiCodeProvider::ClaudeCode(_) => {
                Cow::Owned(claude_code::effective_system_prompt(&self.fixture))
            }
            MagiCodeProvider::Anthropic(_)
            | MagiCodeProvider::OpenAiCodex(_)
            | MagiCodeProvider::OpenAiCompatible(_) => Cow::Borrowed(&self.fixture.system_prompt),
        }
    }
    fn run_single(&self, instruction: &str) -> Result<RunArtifacts, EvalError> {
        match &self.provider {
            MagiCodeProvider::Anthropic(provider) => provider.run(&self.fixture, instruction),
            MagiCodeProvider::ClaudeCode(provider) => provider.run(&self.fixture, instruction),
            MagiCodeProvider::OpenAiCodex(provider) => provider.run(&self.fixture, instruction),
            MagiCodeProvider::OpenAiCompatible(provider) => {
                provider.run(&self.fixture, instruction)
            }
        }
        .map_err(EvalError::agent)
    }
}

impl Agent for MagiCodeAgent {
    fn run(&self, instruction: &str) -> Result<RunArtifacts, EvalError> {
        let first = self.run_single(instruction)?;
        if needs_continuation(&first) {
            match self
                .provider
                .run_continuation(&self.fixture, instruction, &first.tool_calls)
            {
                Ok(second) => Ok(merge_artifacts(first, second)),
                Err(error) => Ok(first.with_error(format!(
                    "continuation failed: {error}"
                ))),
            }
        } else {
            Ok(first)
        }
    }
}

fn needs_continuation(artifacts: &RunArtifacts) -> bool {
    !artifacts.tool_calls.is_empty()
        && artifacts.tool_calls.iter().all(|call| call.name == "read")
}

fn merge_artifacts(first: RunArtifacts, second: RunArtifacts) -> RunArtifacts {
    let mut all_tool_calls = first.tool_calls;
    all_tool_calls.extend(second.tool_calls);
    let tokens = match (first.tokens, second.tokens) {
        (Some(a), Some(b)) => Some(a.saturating_add(b)),
        (Some(a), None) => Some(a),
        (None, Some(b)) => Some(b),
        (None, None) => None,
    };
    let final_text = second.final_text.or(first.final_text);
    let mut transcript = first.transcript;
    transcript.extend(second.transcript);
    let mut artifacts = RunArtifacts::new()
        .with_tool_calls(all_tool_calls)
        .with_transcript(transcript);
    if let Some(tokens) = tokens {
        artifacts = artifacts.with_tokens(tokens);
    }
    if let Some(final_text) = final_text {
        artifacts = artifacts.with_final_text(final_text);
    }
    artifacts
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn fixture() -> PromptFixture {
        PromptFixture {
            system_prompt: "fixture prompt".to_owned(),
            tool_schemas: json!([]),
        }
    }

    #[test]
    fn effective_system_prompt_adds_claude_code_prefix_only_for_claude_code() {
        let claude = MagiCodeAgent::claude_code_with_provider(
            fixture(),
            ClaudeCodeProvider::new(ClaudeCodeConfig::new("claude-test", "token")),
        );
        let anthropic = MagiCodeAgent::anthropic_with_provider(
            fixture(),
            AnthropicProvider::new(AnthropicConfig::new("claude-test", "token")),
        );

        assert_eq!(
            claude.effective_system_prompt(),
            claude_code::effective_system_prompt(&fixture())
        );
        assert!(
            claude
                .effective_system_prompt()
                .starts_with("You are Claude Code")
        );
        assert!(claude.effective_system_prompt().ends_with("fixture prompt"));
        assert_eq!(anthropic.effective_system_prompt(), "fixture prompt");
    }

    #[test]
    fn continuation_predicate_only_accepts_read_only_tool_turns() {
        let read_only = RunArtifacts::new()
            .with_tool_calls(vec![ToolCall::new("read", json!({"paths": ["README.md"]}))]);
        let mixed = RunArtifacts::new().with_tool_calls(vec![
            ToolCall::new("read", json!({"paths": ["README.md"]})),
            ToolCall::new("edit", json!({"path": "README.md"})),
        ]);

        assert!(needs_continuation(&read_only));
        assert!(needs_continuation(
            &read_only.with_final_text("I will read it.")
        ));
        assert!(!needs_continuation(&mixed));
        assert!(!needs_continuation(&RunArtifacts::new()));
    }

    #[test]
    fn merge_artifacts_keeps_second_final_text_and_combines_tokens() {
        let first = RunArtifacts::new()
            .with_tool_calls(vec![ToolCall::new("read", json!({"paths": ["README.md"]}))])
            .with_transcript(vec![json!({"turn": 1})])
            .with_final_text("read first")
            .with_tokens(5);
        let second = RunArtifacts::new()
            .with_tool_calls(vec![ToolCall::new("edit", json!({"path": "README.md"}))])
            .with_transcript(vec![json!({"turn": 2})])
            .with_final_text("edited")
            .with_tokens(7);

        let merged = merge_artifacts(first, second);

        assert_eq!(merged.tool_calls.len(), 2);
        assert_eq!(merged.tool_calls[0].name, "read");
        assert_eq!(merged.tool_calls[1].name, "edit");
        assert_eq!(merged.final_text.as_deref(), Some("edited"));
        assert_eq!(merged.tokens, Some(12));
        assert_eq!(merged.transcript.len(), 2);
    }
}
