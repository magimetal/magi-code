pub mod agent;
pub mod cases;
pub mod error;
pub mod fixture;
pub mod matrix;
pub mod mock_exa;
pub mod providers;
pub mod runner;
pub mod skill_bench;
mod upload;

pub use agent::MagiCodeAgent;
pub use error::{EvalHarnessError, Result};
pub use fixture::{PromptFixture, PromptFixtureLoader};
pub use mock_exa::{MockExaResponse, MockExaResult, MockExaServer};
pub use providers::{
    AnthropicConfig, AnthropicProvider, ClaudeCodeConfig, ClaudeCodeProvider, OpenAiCodexConfig,
    OpenAiCodexProvider, OpenAiCompatibleConfig, OpenAiCompatibleProvider,
};
pub use skill_bench::{
    ExpectedFinding, ResolvedSkill, SkillBenchCase, SkillBenchConfig, SkillBenchReport,
    SkillBenchSummary, SkillRoots, load_skill_cases, resolve_skill, run_skill_bench,
    run_skill_bench_with_agent, score_case,
};
