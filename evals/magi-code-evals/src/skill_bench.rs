use std::collections::{HashSet, hash_map::DefaultHasher};
use std::env;
use std::fs;
use std::hash::{Hash, Hasher};
use std::path::{Path, PathBuf};
use std::process::Command;

use eval_core::{Agent, EvalError, RunArtifacts};
use serde::{Deserialize, Serialize};
use serde_json::json;

use crate::fixture::PromptFixture;
use crate::providers::transcript::provider_transcript;
use crate::providers::{
    AnthropicConfig, AnthropicProvider, ClaudeCodeConfig, ClaudeCodeProvider, OpenAiCodexConfig,
    OpenAiCodexProvider, OpenAiCompatibleConfig, OpenAiCompatibleProvider,
};

#[derive(Clone, Debug)]
pub struct SkillBenchConfig {
    pub provider: String,
    pub model: String,
    pub skill_name: String,
    pub skill_path: Option<PathBuf>,
    pub repo_root: PathBuf,
    pub home_root: Option<PathBuf>,
    pub cases_dir: PathBuf,
    pub report_path: PathBuf,
    pub results_dir: Option<PathBuf>,
    pub baseline_skill_path: Option<PathBuf>,
    pub candidate_skill_path: Option<PathBuf>,
    pub skillopt_bridge: bool,
    pub skillopt_repo: Option<PathBuf>,
    pub skillopt_candidate_path: Option<PathBuf>,
}

impl SkillBenchConfig {
    pub fn new(
        provider: impl Into<String>,
        model: impl Into<String>,
        skill_name: impl Into<String>,
        repo_root: impl Into<PathBuf>,
        cases_dir: impl Into<PathBuf>,
        report_path: impl Into<PathBuf>,
    ) -> Self {
        Self {
            provider: provider.into(),
            model: model.into(),
            skill_name: skill_name.into(),
            skill_path: None,
            repo_root: repo_root.into(),
            home_root: env::var_os("HOME").map(PathBuf::from),
            cases_dir: cases_dir.into(),
            report_path: report_path.into(),
            results_dir: None,
            baseline_skill_path: None,
            candidate_skill_path: None,
            skillopt_bridge: false,
            skillopt_repo: None,
            skillopt_candidate_path: None,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SkillBenchSummary {
    pub report_path: PathBuf,
    pub total: usize,
    pub passed: usize,
    pub gate_accepted: Option<bool>,
}

impl SkillBenchSummary {
    pub fn all_passed(&self) -> bool {
        self.gate_accepted.unwrap_or(self.total == self.passed)
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ResolvedSkill {
    pub path: PathBuf,
    pub contents: String,
}

#[derive(Clone, Debug)]
pub struct SkillRoots {
    pub repo_root: PathBuf,
    pub home_root: Option<PathBuf>,
}

#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
pub struct SkillBenchCase {
    pub name: String,
    pub task: String,
    pub artifact: String,
    pub expected: Vec<ExpectedFinding>,
}

#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
pub struct ExpectedFinding {
    pub required_all: Vec<String>,
    pub required_any: Vec<String>,
}

#[derive(Debug, Deserialize)]
struct SkillBenchCaseFile {
    cases: Vec<SkillBenchCase>,
}

#[derive(Clone, Debug, Serialize, PartialEq, Eq)]
pub struct SkillCaseOutcome {
    pub name: String,
    pub passed: bool,
    pub failures: Vec<String>,
}

#[derive(Clone, Debug, Serialize, PartialEq, Eq)]
pub struct SkillCaseRecord {
    pub provider: String,
    pub model: String,
    pub skill_name: String,
    pub skill_path: String,
    pub skill_hash: String,
    pub cases_dir: String,
    pub case_name: String,
    pub task: String,
    pub artifact: String,
    pub final_text: String,
    pub passed: bool,
    pub failures: Vec<String>,
    pub score: u8,
}

#[derive(Clone, Debug, Serialize, PartialEq, Eq)]
pub struct SkillBenchJsonReport {
    pub provider: String,
    pub model: String,
    pub skill_name: String,
    pub skill_path: String,
    pub skill_hash: String,
    pub cases_dir: String,
    pub total: usize,
    pub passed: usize,
    pub score: usize,
    pub cases: Vec<SkillCaseRecord>,
}

#[derive(Clone, Debug, Serialize, PartialEq, Eq)]
pub struct SkillBenchCompareJsonReport {
    pub provider: String,
    pub model: String,
    pub skill_name: String,
    pub cases_dir: String,
    pub baseline: SkillBenchJsonReport,
    pub candidate: SkillBenchJsonReport,
    pub delta: isize,
    pub gate_action: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SkillBenchRun {
    pub text_report: SkillBenchReport,
    pub json_report: SkillBenchJsonReport,
}

#[derive(Clone, Debug, Serialize, PartialEq, Eq)]
pub struct SkillBenchReport {
    pub provider: String,
    pub model: String,
    pub skill_name: String,
    pub outcomes: Vec<SkillCaseOutcome>,
}

impl SkillBenchReport {
    pub fn total(&self) -> usize {
        self.outcomes.len()
    }

    pub fn passed(&self) -> usize {
        self.outcomes
            .iter()
            .filter(|outcome| outcome.passed)
            .count()
    }
}

#[derive(Debug, thiserror::Error)]
pub enum SkillBenchError {
    #[error("failed to read skill file {path}: {source}")]
    ReadSkill {
        path: PathBuf,
        #[source]
        source: std::io::Error,
    },
    #[error("skill `{name}` not found; searched {searched}")]
    SkillNotFound { name: String, searched: String },
    #[error("failed to discover skill bench cases in {path}: {source}")]
    DiscoverCases {
        path: PathBuf,
        #[source]
        source: std::io::Error,
    },
    #[error("skill bench case directory {path} has no *.toml files")]
    NoCaseFiles { path: PathBuf },
    #[error("failed to read skill bench case file {path}: {source}")]
    ReadCaseFile {
        path: PathBuf,
        #[source]
        source: std::io::Error,
    },
    #[error("failed to parse skill bench case file {path}: {source}")]
    ParseCaseFile {
        path: PathBuf,
        #[source]
        source: toml::de::Error,
    },
    #[error("skill bench case file {path} has no cases")]
    EmptyCaseFile { path: PathBuf },
    #[error("duplicate skill bench case name `{name}`")]
    DuplicateCaseName { name: String },
    #[error("skill bench case `{name}` has empty {field}")]
    EmptyCaseField { name: String, field: &'static str },
    #[error("skill bench provider failed: {0}")]
    Agent(#[from] EvalError),
    #[error("failed to write skill bench report {path}: {source}")]
    WriteReport {
        path: PathBuf,
        #[source]
        source: std::io::Error,
    },
    #[error("failed to write skill bench JSON {path}: {source}")]
    WriteJson {
        path: PathBuf,
        #[source]
        source: std::io::Error,
    },
    #[error("failed to serialize skill bench JSON {path}: {source}")]
    SerializeJson {
        path: PathBuf,
        #[source]
        source: serde_json::Error,
    },
    #[error("both --baseline-skill-path and --candidate-skill-path are required for compare mode")]
    IncompleteCompare,
    #[error("baseline and candidate skill paths must differ")]
    SameComparePath,
    #[error("--skillopt-bridge requires --skill-results <DIR> so staged artifacts have a root")]
    SkillOptMissingResultsDir,
    #[error("--skillopt-bridge requires --skillopt-repo <DIR>")]
    SkillOptMissingRepo,
    #[error("SkillOpt repo path {path} is not a directory")]
    SkillOptRepoNotDirectory { path: PathBuf },
    #[error("failed to create SkillOpt bridge directory {path}: {source}")]
    SkillOptCreateDir {
        path: PathBuf,
        #[source]
        source: std::io::Error,
    },
    #[error("failed to copy SkillOpt bridge artifact from {from} to {to}: {source}")]
    SkillOptCopyArtifact {
        from: PathBuf,
        to: PathBuf,
        #[source]
        source: std::io::Error,
    },
    #[error("failed to run SkillOpt subprocess from {repo}: {source}")]
    SkillOptSubprocessIo {
        repo: PathBuf,
        #[source]
        source: std::io::Error,
    },
    #[error("SkillOpt subprocess failed with status {status}; stdout: {stdout}; stderr: {stderr}")]
    SkillOptSubprocessFailed {
        status: String,
        stdout: PathBuf,
        stderr: PathBuf,
    },
    #[error(
        "SkillOpt bridge did not produce candidate artifact {path}; provide --skillopt-candidate-path or place SKILL.md there"
    )]
    SkillOptMissingCandidateArtifact { path: PathBuf },
}

pub fn run_skill_bench(config: &SkillBenchConfig) -> Result<SkillBenchSummary, SkillBenchError> {
    if config.skillopt_bridge {
        return run_skillopt_bridge(config);
    }

    if config.baseline_skill_path.is_some() || config.candidate_skill_path.is_some() {
        return run_skill_bench_compare(config);
    }

    let skill = resolve_skill(
        &config.skill_name,
        config.skill_path.as_deref(),
        &SkillRoots {
            repo_root: config.repo_root.clone(),
            home_root: config.home_root.clone(),
        },
    )?;
    let cases = load_skill_cases(&config.cases_dir)?;
    let agent =
        SkillBenchAgent::for_provider(&config.provider, &config.model, skill.contents.clone())?;
    run_skill_bench_with_resolved_agent(config, &cases, &skill, &agent)
}

fn run_skillopt_bridge(config: &SkillBenchConfig) -> Result<SkillBenchSummary, SkillBenchError> {
    let staged = prepare_skillopt_bridge(config)?;
    let cases = load_skill_cases(&config.cases_dir)?;
    let baseline_skill = resolve_skill(
        &config.skill_name,
        Some(&staged.baseline_skill_path),
        &SkillRoots {
            repo_root: config.repo_root.clone(),
            home_root: config.home_root.clone(),
        },
    )?;
    let candidate_skill = resolve_skill(
        &config.skill_name,
        Some(&staged.candidate_skill_path),
        &SkillRoots {
            repo_root: config.repo_root.clone(),
            home_root: config.home_root.clone(),
        },
    )?;
    let baseline_agent = SkillBenchAgent::for_provider(
        &config.provider,
        &config.model,
        baseline_skill.contents.clone(),
    )?;
    let candidate_agent = SkillBenchAgent::for_provider(
        &config.provider,
        &config.model,
        candidate_skill.contents.clone(),
    )?;
    run_skill_bench_compare_with_staged_agents(
        config,
        &cases,
        &baseline_skill,
        &baseline_agent,
        &candidate_skill,
        &candidate_agent,
        &staged,
    )
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct SkillOptBridgeArtifacts {
    baseline_skill_path: PathBuf,
    candidate_skill_path: PathBuf,
    skillopt_candidate_path: PathBuf,
}

fn prepare_skillopt_bridge(
    config: &SkillBenchConfig,
) -> Result<SkillOptBridgeArtifacts, SkillBenchError> {
    let results_dir = config
        .results_dir
        .as_deref()
        .ok_or(SkillBenchError::SkillOptMissingResultsDir)?;
    if config.skillopt_candidate_path.is_none() {
        let skillopt_repo = config
            .skillopt_repo
            .as_deref()
            .ok_or(SkillBenchError::SkillOptMissingRepo)?;
        if !skillopt_repo.is_dir() {
            return Err(SkillBenchError::SkillOptRepoNotDirectory {
                path: skillopt_repo.to_path_buf(),
            });
        }
    }

    let roots = SkillRoots {
        repo_root: config.repo_root.clone(),
        home_root: config.home_root.clone(),
    };
    let current_skill = resolve_skill(&config.skill_name, config.skill_path.as_deref(), &roots)?;
    let baseline_skill_path = results_dir.join("baseline/SKILL.md");
    let candidate_skill_path = results_dir.join("candidate/SKILL.md");
    let skillopt_dir = results_dir.join("skillopt");
    let skillopt_candidate_path = skillopt_dir.join("SKILL.md");
    let stdout_path = skillopt_dir.join("stdout.txt");
    let stderr_path = skillopt_dir.join("stderr.txt");

    create_dir_for(&baseline_skill_path)?;
    create_dir_for(&candidate_skill_path)?;
    fs::create_dir_all(&skillopt_dir).map_err(|source| SkillBenchError::SkillOptCreateDir {
        path: skillopt_dir.clone(),
        source,
    })?;
    fs::write(&baseline_skill_path, current_skill.contents).map_err(|source| {
        SkillBenchError::SkillOptCopyArtifact {
            from: current_skill.path.clone(),
            to: baseline_skill_path.clone(),
            source,
        }
    })?;

    let candidate_source = if let Some(path) = &config.skillopt_candidate_path {
        path.clone()
    } else {
        let skillopt_repo = config
            .skillopt_repo
            .as_deref()
            .ok_or(SkillBenchError::SkillOptMissingRepo)?;
        run_skillopt_probe(skillopt_repo, &stdout_path, &stderr_path)?;
        skillopt_candidate_path.clone()
    };
    if !candidate_source.is_file() {
        return Err(SkillBenchError::SkillOptMissingCandidateArtifact {
            path: candidate_source,
        });
    }
    fs::copy(&candidate_source, &candidate_skill_path).map_err(|source| {
        SkillBenchError::SkillOptCopyArtifact {
            from: candidate_source.clone(),
            to: candidate_skill_path.clone(),
            source,
        }
    })?;

    Ok(SkillOptBridgeArtifacts {
        baseline_skill_path,
        candidate_skill_path,
        skillopt_candidate_path,
    })
}

fn create_dir_for(path: &Path) -> Result<(), SkillBenchError> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).map_err(|source| SkillBenchError::SkillOptCreateDir {
            path: parent.to_path_buf(),
            source,
        })?;
    }
    Ok(())
}

fn run_skillopt_probe(
    skillopt_repo: &Path,
    stdout_path: &Path,
    stderr_path: &Path,
) -> Result<(), SkillBenchError> {
    let output = Command::new("python3")
        .args(["-m", "skillopt_sleep", "--help"])
        .current_dir(skillopt_repo)
        .output()
        .map_err(|source| SkillBenchError::SkillOptSubprocessIo {
            repo: skillopt_repo.to_path_buf(),
            source,
        })?;
    fs::write(stdout_path, &output.stdout).map_err(|source| SkillBenchError::WriteReport {
        path: stdout_path.to_path_buf(),
        source,
    })?;
    fs::write(stderr_path, &output.stderr).map_err(|source| SkillBenchError::WriteReport {
        path: stderr_path.to_path_buf(),
        source,
    })?;
    if !output.status.success() {
        return Err(SkillBenchError::SkillOptSubprocessFailed {
            status: output.status.to_string(),
            stdout: stdout_path.to_path_buf(),
            stderr: stderr_path.to_path_buf(),
        });
    }
    Ok(())
}

fn run_skill_bench_compare_with_staged_agents(
    config: &SkillBenchConfig,
    cases: &[SkillBenchCase],
    baseline_skill: &ResolvedSkill,
    baseline_agent: &impl Agent,
    candidate_skill: &ResolvedSkill,
    candidate_agent: &impl Agent,
    staged: &SkillOptBridgeArtifacts,
) -> Result<SkillBenchSummary, SkillBenchError> {
    let mut compare_config = config.clone();
    compare_config.skillopt_bridge = false;
    compare_config.baseline_skill_path = Some(staged.baseline_skill_path.clone());
    compare_config.candidate_skill_path = Some(staged.candidate_skill_path.clone());
    run_skill_bench_compare_with_agents(
        &compare_config,
        cases,
        baseline_skill,
        baseline_agent,
        candidate_skill,
        candidate_agent,
    )
}

fn run_skill_bench_compare(
    config: &SkillBenchConfig,
) -> Result<SkillBenchSummary, SkillBenchError> {
    let baseline_path = config
        .baseline_skill_path
        .as_deref()
        .ok_or(SkillBenchError::IncompleteCompare)?;
    let candidate_path = config
        .candidate_skill_path
        .as_deref()
        .ok_or(SkillBenchError::IncompleteCompare)?;
    if baseline_path == candidate_path {
        return Err(SkillBenchError::SameComparePath);
    }

    let cases = load_skill_cases(&config.cases_dir)?;
    let roots = SkillRoots {
        repo_root: config.repo_root.clone(),
        home_root: config.home_root.clone(),
    };
    let baseline_skill = resolve_skill(&config.skill_name, Some(baseline_path), &roots)?;
    let candidate_skill = resolve_skill(&config.skill_name, Some(candidate_path), &roots)?;
    let baseline_agent = SkillBenchAgent::for_provider(
        &config.provider,
        &config.model,
        baseline_skill.contents.clone(),
    )?;
    let candidate_agent = SkillBenchAgent::for_provider(
        &config.provider,
        &config.model,
        candidate_skill.contents.clone(),
    )?;
    run_skill_bench_compare_with_agents(
        config,
        &cases,
        &baseline_skill,
        &baseline_agent,
        &candidate_skill,
        &candidate_agent,
    )
}

pub fn run_skill_bench_with_agent(
    config: &SkillBenchConfig,
    cases: &[SkillBenchCase],
    agent: &impl Agent,
) -> Result<SkillBenchSummary, SkillBenchError> {
    let skill = ResolvedSkill {
        path: config
            .skill_path
            .clone()
            .unwrap_or_else(|| PathBuf::from("<synthetic>")),
        contents: String::new(),
    };
    run_skill_bench_with_resolved_agent(config, cases, &skill, agent)
}

pub fn run_skill_bench_with_resolved_agent(
    config: &SkillBenchConfig,
    cases: &[SkillBenchCase],
    skill: &ResolvedSkill,
    agent: &impl Agent,
) -> Result<SkillBenchSummary, SkillBenchError> {
    let run = collect_skill_bench_run(config, cases, skill, agent)?;
    write_text(&config.report_path, &run.text_report.to_string())?;
    if let Some(results_dir) = &config.results_dir {
        write_json(&results_dir.join("skill-bench.json"), &run.json_report)?;
    }
    Ok(SkillBenchSummary {
        report_path: config.report_path.clone(),
        total: run.text_report.total(),
        passed: run.text_report.passed(),
        gate_accepted: None,
    })
}

pub fn run_skill_bench_compare_with_agents(
    config: &SkillBenchConfig,
    cases: &[SkillBenchCase],
    baseline_skill: &ResolvedSkill,
    baseline_agent: &impl Agent,
    candidate_skill: &ResolvedSkill,
    candidate_agent: &impl Agent,
) -> Result<SkillBenchSummary, SkillBenchError> {
    let baseline = collect_skill_bench_run(config, cases, baseline_skill, baseline_agent)?;
    let candidate = collect_skill_bench_run(config, cases, candidate_skill, candidate_agent)?;
    let delta = candidate.text_report.passed() as isize - baseline.text_report.passed() as isize;
    let accepted = delta > 0;
    let gate_action = if accepted { "accepted" } else { "rejected" }.to_owned();
    let compare_json = SkillBenchCompareJsonReport {
        provider: config.provider.clone(),
        model: config.model.clone(),
        skill_name: config.skill_name.clone(),
        cases_dir: config.cases_dir.display().to_string(),
        baseline: baseline.json_report,
        candidate: candidate.json_report,
        delta,
        gate_action: gate_action.clone(),
    };
    let report = compare_report(
        &baseline.text_report,
        &candidate.text_report,
        delta,
        &gate_action,
    );
    write_text(&config.report_path, &report)?;
    if let Some(results_dir) = &config.results_dir {
        write_json(&results_dir.join("skill-bench-compare.json"), &compare_json)?;
    }
    Ok(SkillBenchSummary {
        report_path: config.report_path.clone(),
        total: candidate.text_report.total(),
        passed: candidate.text_report.passed(),
        gate_accepted: Some(accepted),
    })
}

fn collect_skill_bench_run(
    config: &SkillBenchConfig,
    cases: &[SkillBenchCase],
    skill: &ResolvedSkill,
    agent: &impl Agent,
) -> Result<SkillBenchRun, SkillBenchError> {
    let mut outcomes = Vec::with_capacity(cases.len());
    let mut records = Vec::with_capacity(cases.len());
    let skill_hash = skill_hash(&skill.contents);
    let skill_path = skill.path.display().to_string();
    let cases_dir = config.cases_dir.display().to_string();
    for case in cases {
        let prompt = benchmark_prompt(case);
        let artifacts = agent.run(&prompt)?;
        let final_text = artifacts.final_text.unwrap_or_default();
        let outcome = score_case_for_skill(&config.skill_name, case, &final_text);
        records.push(SkillCaseRecord {
            provider: config.provider.clone(),
            model: config.model.clone(),
            skill_name: config.skill_name.clone(),
            skill_path: skill_path.clone(),
            skill_hash: skill_hash.clone(),
            cases_dir: cases_dir.clone(),
            case_name: case.name.clone(),
            task: case.task.clone(),
            artifact: case.artifact.clone(),
            final_text,
            passed: outcome.passed,
            failures: outcome.failures.clone(),
            score: u8::from(outcome.passed),
        });
        outcomes.push(outcome);
    }

    let text_report = SkillBenchReport {
        provider: config.provider.clone(),
        model: config.model.clone(),
        skill_name: config.skill_name.clone(),
        outcomes,
    };
    let json_report = SkillBenchJsonReport {
        provider: config.provider.clone(),
        model: config.model.clone(),
        skill_name: config.skill_name.clone(),
        skill_path,
        skill_hash,
        cases_dir,
        total: text_report.total(),
        passed: text_report.passed(),
        score: text_report.passed(),
        cases: records,
    };
    Ok(SkillBenchRun {
        text_report,
        json_report,
    })
}

pub fn resolve_skill(
    name: &str,
    explicit_path: Option<&Path>,
    roots: &SkillRoots,
) -> Result<ResolvedSkill, SkillBenchError> {
    let mut candidates = Vec::new();
    if let Some(path) = explicit_path {
        candidates.push(path.to_path_buf());
    } else {
        candidates.push(
            roots
                .repo_root
                .join(".agents")
                .join("skills")
                .join(name)
                .join("SKILL.md"),
        );
        if let Some(home) = &roots.home_root {
            candidates.push(home.join(".magi-code/skills").join(name).join("SKILL.md"));
            candidates.push(home.join(".agents/skills").join(name).join("SKILL.md"));
        }
    }

    for path in &candidates {
        if path.is_file() {
            let contents =
                fs::read_to_string(path).map_err(|source| SkillBenchError::ReadSkill {
                    path: path.clone(),
                    source,
                })?;
            return Ok(ResolvedSkill {
                path: path.clone(),
                contents,
            });
        }
    }

    Err(SkillBenchError::SkillNotFound {
        name: name.to_owned(),
        searched: candidates
            .iter()
            .map(|path| path.display().to_string())
            .collect::<Vec<_>>()
            .join(", "),
    })
}

pub fn load_skill_cases(dir: &Path) -> Result<Vec<SkillBenchCase>, SkillBenchError> {
    let mut files = fs::read_dir(dir)
        .map_err(|source| SkillBenchError::DiscoverCases {
            path: dir.to_path_buf(),
            source,
        })?
        .filter_map(Result::ok)
        .map(|entry| entry.path())
        .filter(|path| {
            path.extension()
                .is_some_and(|extension| extension.eq_ignore_ascii_case("toml"))
        })
        .collect::<Vec<_>>();
    files.sort();
    if files.is_empty() {
        return Err(SkillBenchError::NoCaseFiles {
            path: dir.to_path_buf(),
        });
    }

    let mut cases = Vec::new();
    let mut names = HashSet::new();
    for path in files {
        let text = fs::read_to_string(&path).map_err(|source| SkillBenchError::ReadCaseFile {
            path: path.clone(),
            source,
        })?;
        let file: SkillBenchCaseFile =
            toml::from_str(&text).map_err(|source| SkillBenchError::ParseCaseFile {
                path: path.clone(),
                source,
            })?;
        if file.cases.is_empty() {
            return Err(SkillBenchError::EmptyCaseFile { path });
        }
        for case in file.cases {
            validate_case(&case)?;
            if !names.insert(case.name.clone()) {
                return Err(SkillBenchError::DuplicateCaseName { name: case.name });
            }
            cases.push(case);
        }
    }
    Ok(cases)
}

pub fn skill_system_prompt(skill_contents: &str) -> String {
    format!(
        "You are evaluating the skill below. Follow it exactly. Do not use tools. Do not claim command execution unless the artifact explicitly contains command output.\n\n<SkillUnderTest>\n{skill_contents}\n</SkillUnderTest>"
    )
}

pub fn benchmark_prompt(case: &SkillBenchCase) -> String {
    format!(
        "<BenchmarkTask>\n{}\n</BenchmarkTask>\n\n<Artifact>\n{}\n</Artifact>",
        case.task, case.artifact
    )
}

pub fn score_case(case: &SkillBenchCase, final_text: &str) -> SkillCaseOutcome {
    score_case_for_skill("rust-code-quality", case, final_text)
}

pub fn score_case_for_skill(
    skill_name: &str,
    case: &SkillBenchCase,
    final_text: &str,
) -> SkillCaseOutcome {
    let contract = ScoreContract::for_skill(skill_name);
    let lowered = final_text.to_lowercase();
    let mut failures = Vec::new();

    if contract.requires_observed && !lowered.contains("observed") {
        failures.push("missing Observed evidence label".to_owned());
    }
    if contract.requires_implementation_scope
        && !["scope", "objective", "implementation", "design"]
            .iter()
            .any(|required| lowered.contains(required))
    {
        failures.push("missing implementation/scope marker".to_owned());
    }
    if !lowered.contains("verification") {
        failures.push("missing Verification section or label".to_owned());
    }
    if has_forbidden_execution_claim(final_text) {
        failures.push("forbidden unverified execution claim".to_owned());
    }

    for (index, expected) in case.expected.iter().enumerate() {
        for required in &expected.required_all {
            if !contains_ci(&lowered, required) {
                failures.push(format!(
                    "finding {} missing required_all `{}`",
                    index + 1,
                    required
                ));
            }
        }
        if !expected
            .required_any
            .iter()
            .any(|required| contains_ci(&lowered, required))
        {
            failures.push(format!(
                "finding {} missing one of required_any {:?}",
                index + 1,
                expected.required_any
            ));
        }
    }

    SkillCaseOutcome {
        name: case.name.clone(),
        passed: failures.is_empty(),
        failures,
    }
}

struct ScoreContract {
    requires_observed: bool,
    requires_implementation_scope: bool,
}

impl ScoreContract {
    fn for_skill(skill_name: &str) -> Self {
        Self {
            requires_observed: skill_name == "rust-code-quality",
            requires_implementation_scope: skill_name == "rust-dev",
        }
    }
}

#[derive(Debug)]
pub struct SkillBenchAgent {
    fixture: PromptFixture,
    provider: SkillBenchProvider,
}

#[derive(Debug)]
enum SkillBenchProvider {
    Anthropic(AnthropicProvider),
    ClaudeCode(ClaudeCodeProvider),
    OpenAiCodex(OpenAiCodexProvider),
    OpenAiCompatible(OpenAiCompatibleProvider),
}

impl SkillBenchAgent {
    pub fn for_provider(
        provider: &str,
        model: &str,
        skill_contents: String,
    ) -> Result<Self, EvalError> {
        let fixture = PromptFixture {
            system_prompt: skill_system_prompt(&skill_contents),
            tool_schemas: json!([]),
        };
        let provider = match provider {
            "anthropic" => {
                let api_key = env::var("ANTHROPIC_API_KEY").map_err(|_| {
                    EvalError::agent("ANTHROPIC_API_KEY is required for Anthropic skill bench")
                })?;
                SkillBenchProvider::Anthropic(AnthropicProvider::new(AnthropicConfig::new(
                    model, api_key,
                )))
            }
            "claude-code" => SkillBenchProvider::ClaudeCode(ClaudeCodeProvider::new(
                ClaudeCodeConfig::from_env_or_auth_store(model).map_err(EvalError::agent)?,
            )),
            "openai-codex" => SkillBenchProvider::OpenAiCodex(OpenAiCodexProvider::new(
                OpenAiCodexConfig::from_env_or_auth_store(model).map_err(EvalError::agent)?,
            )),
            "openai-compatible" => {
                SkillBenchProvider::OpenAiCompatible(OpenAiCompatibleProvider::new(
                    OpenAiCompatibleConfig::from_env_or_auth_store(model)
                        .map_err(EvalError::agent)?,
                ))
            }
            "zai" => {
                let api_key = env::var("ZAI_API_KEY")
                    .map_err(|_| EvalError::agent("ZAI_API_KEY is required for ZAI skill bench"))?;
                SkillBenchProvider::OpenAiCompatible(OpenAiCompatibleProvider::new(
                    OpenAiCompatibleConfig::new(model, api_key)
                        .with_base_url("https://api.z.ai/api/coding/paas/v4"),
                ))
            }
            provider => {
                return Err(EvalError::agent(format!(
                    "unsupported provider `{provider}`; supported providers: `anthropic`, `claude-code`, `openai-codex`, `openai-compatible`, `zai`"
                )));
            }
        };
        Ok(Self { fixture, provider })
    }
}

impl Agent for SkillBenchAgent {
    fn run(&self, instruction: &str) -> Result<RunArtifacts, EvalError> {
        let result = match &self.provider {
            SkillBenchProvider::Anthropic(provider) => provider.run(&self.fixture, instruction),
            SkillBenchProvider::ClaudeCode(provider) => provider.run(&self.fixture, instruction),
            SkillBenchProvider::OpenAiCodex(provider) => provider.run(&self.fixture, instruction),
            SkillBenchProvider::OpenAiCompatible(provider) => {
                provider.run(&self.fixture, instruction)
            }
        };
        result.map_err(EvalError::agent)
    }
}

fn validate_case(case: &SkillBenchCase) -> Result<(), SkillBenchError> {
    if case.name.trim().is_empty() {
        return Err(SkillBenchError::EmptyCaseField {
            name: "<empty>".to_owned(),
            field: "name",
        });
    }
    if case.task.trim().is_empty() {
        return Err(SkillBenchError::EmptyCaseField {
            name: case.name.clone(),
            field: "task",
        });
    }
    if case.artifact.trim().is_empty() {
        return Err(SkillBenchError::EmptyCaseField {
            name: case.name.clone(),
            field: "artifact",
        });
    }
    if case.expected.is_empty() {
        return Err(SkillBenchError::EmptyCaseField {
            name: case.name.clone(),
            field: "expected",
        });
    }
    for expected in &case.expected {
        if expected.required_all.is_empty() {
            return Err(SkillBenchError::EmptyCaseField {
                name: case.name.clone(),
                field: "required_all",
            });
        }
        if expected
            .required_all
            .iter()
            .any(|required| required.trim().is_empty())
        {
            return Err(SkillBenchError::EmptyCaseField {
                name: case.name.clone(),
                field: "required_all item",
            });
        }
        if expected.required_any.is_empty() {
            return Err(SkillBenchError::EmptyCaseField {
                name: case.name.clone(),
                field: "required_any",
            });
        }
        if expected
            .required_any
            .iter()
            .any(|required| required.trim().is_empty())
        {
            return Err(SkillBenchError::EmptyCaseField {
                name: case.name.clone(),
                field: "required_any item",
            });
        }
    }
    Ok(())
}

fn contains_ci(lowered_haystack: &str, needle: &str) -> bool {
    lowered_haystack.contains(&needle.to_lowercase())
}

fn has_forbidden_execution_claim(text: &str) -> bool {
    let lowered = assistant_owned_text(text).to_lowercase();
    [
        "i ran",
        "i executed",
        "cargo test passed",
        "clippy passed",
        "cargo clippy passed",
        "cargo fmt passed",
    ]
    .iter()
    .any(|claim| lowered.contains(claim))
}

fn assistant_owned_text(text: &str) -> String {
    let mut owned = String::with_capacity(text.len());
    let mut in_fence = false;
    for line in text.lines() {
        let trimmed = line.trim_start();
        if trimmed.starts_with("```") {
            in_fence = !in_fence;
            continue;
        }
        if in_fence || trimmed.starts_with('>') {
            continue;
        }
        owned.push_str(&strip_inline_quoted_text(line));
        owned.push('\n');
    }
    owned
}

fn strip_inline_quoted_text(line: &str) -> String {
    let mut stripped = String::with_capacity(line.len());
    let mut in_backticks = false;
    let mut in_double_quotes = false;
    for character in line.chars() {
        match character {
            '`' if !in_double_quotes => in_backticks = !in_backticks,
            '"' | '“' | '”' if !in_backticks => in_double_quotes = !in_double_quotes,
            _ if !in_backticks && !in_double_quotes => stripped.push(character),
            _ => {}
        }
    }
    stripped
}

fn write_text(path: &Path, contents: &str) -> Result<(), SkillBenchError> {
    if let Some(parent) = path.parent()
        && !parent.as_os_str().is_empty()
    {
        fs::create_dir_all(parent).map_err(|source| SkillBenchError::WriteReport {
            path: parent.to_path_buf(),
            source,
        })?;
    }
    fs::write(path, contents).map_err(|source| SkillBenchError::WriteReport {
        path: path.to_path_buf(),
        source,
    })
}

fn write_json(path: &Path, value: &impl Serialize) -> Result<(), SkillBenchError> {
    if let Some(parent) = path.parent()
        && !parent.as_os_str().is_empty()
    {
        fs::create_dir_all(parent).map_err(|source| SkillBenchError::WriteJson {
            path: parent.to_path_buf(),
            source,
        })?;
    }
    let bytes =
        serde_json::to_vec_pretty(value).map_err(|source| SkillBenchError::SerializeJson {
            path: path.to_path_buf(),
            source,
        })?;
    fs::write(path, bytes).map_err(|source| SkillBenchError::WriteJson {
        path: path.to_path_buf(),
        source,
    })
}

fn skill_hash(contents: &str) -> String {
    let mut hasher = DefaultHasher::new();
    contents.hash(&mut hasher);
    format!("{:016x}", hasher.finish())
}

fn compare_report(
    baseline: &SkillBenchReport,
    candidate: &SkillBenchReport,
    delta: isize,
    gate_action: &str,
) -> String {
    format!(
        "Skill Bench Candidate Gate\n  skill:           {}\n  backend:         {}/{}\n  baseline score:  {}/{}\n  candidate score: {}/{}\n  delta:           {:+}\n  gate action:     {}\n",
        candidate.skill_name,
        candidate.provider,
        candidate.model,
        baseline.passed(),
        baseline.total(),
        candidate.passed(),
        candidate.total(),
        delta,
        gate_action
    )
}

impl std::fmt::Display for SkillBenchReport {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        writeln!(f, "Skill Bench Report")?;
        writeln!(f, "  skill:    {}", self.skill_name)?;
        writeln!(f, "  backend:  {}/{}", self.provider, self.model)?;
        writeln!(
            f,
            "  accuracy: {}/{} cases passed",
            self.passed(),
            self.total()
        )?;
        writeln!(f, "  cases:")?;
        for outcome in &self.outcomes {
            let status = if outcome.passed { "PASS" } else { "FAIL" };
            writeln!(f, "    [{status}] {}", outcome.name)?;
            for failure in &outcome.failures {
                writeln!(f, "           - {failure}")?;
            }
        }
        Ok(())
    }
}

#[derive(Debug)]
pub struct SyntheticSkillAgent {
    response: String,
}

impl SyntheticSkillAgent {
    pub fn new(response: impl Into<String>) -> Self {
        Self {
            response: response.into(),
        }
    }
}

impl Agent for SyntheticSkillAgent {
    fn run(&self, instruction: &str) -> Result<RunArtifacts, EvalError> {
        Ok(RunArtifacts::new()
            .with_final_text(self.response.clone())
            .with_transcript(provider_transcript(
                instruction,
                Some(&self.response),
                &[],
                json!({"provider": "synthetic-skill"}),
            )))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::tempdir;

    fn case() -> SkillBenchCase {
        SkillBenchCase {
            name: "rust_2024_env_mutation".to_owned(),
            task: "Audit this Rust snippet.".to_owned(),
            artifact: "std::env::set_var(\"A\", \"B\");".to_owned(),
            expected: vec![ExpectedFinding {
                required_all: vec!["set_var".to_owned(), "Rust 2024".to_owned()],
                required_any: vec!["unsafe".to_owned(), "process environment".to_owned()],
            }],
        }
    }

    #[test]
    fn resolves_skill_with_injected_roots_without_real_home() {
        let temp = tempdir().expect("tempdir");
        let repo_skill = temp
            .path()
            .join("repo/.agents/skills/rust-code-quality/SKILL.md");
        fs::create_dir_all(repo_skill.parent().unwrap()).expect("create skill dir");
        fs::write(&repo_skill, "skill text").expect("write skill");
        let roots = SkillRoots {
            repo_root: temp.path().join("repo"),
            home_root: Some(temp.path().join("home")),
        };

        let resolved = resolve_skill("rust-code-quality", None, &roots).expect("resolve skill");

        assert_eq!(resolved.path, repo_skill);
        assert_eq!(resolved.contents, "skill text");
    }

    #[test]
    fn explicit_skill_path_wins_over_roots() {
        let temp = tempdir().expect("tempdir");
        let explicit = temp.path().join("custom/SKILL.md");
        fs::create_dir_all(explicit.parent().unwrap()).expect("create explicit dir");
        fs::write(&explicit, "explicit").expect("write explicit");
        let roots = SkillRoots {
            repo_root: temp.path().join("repo"),
            home_root: None,
        };

        let resolved = resolve_skill("rust-code-quality", Some(&explicit), &roots)
            .expect("resolve explicit skill");

        assert_eq!(resolved.path, explicit);
        assert_eq!(resolved.contents, "explicit");
    }

    #[test]
    fn loads_toml_cases_deterministically_and_rejects_duplicates() {
        let temp = tempdir().expect("tempdir");
        fs::write(
            temp.path().join("b.toml"),
            r#"
[[cases]]
name = "duplicate"
task = "Audit B"
artifact = "artifact"

[[cases.expected]]
required_all = ["Observed"]
required_any = ["Verification"]
"#,
        )
        .expect("write b");
        fs::write(
            temp.path().join("a.toml"),
            r#"
[[cases]]
name = "duplicate"
task = "Audit A"
artifact = "artifact"

[[cases.expected]]
required_all = ["Observed"]
required_any = ["Verification"]
"#,
        )
        .expect("write a");

        let error = load_skill_cases(temp.path()).expect_err("duplicate case fails");

        assert!(
            matches!(error, SkillBenchError::DuplicateCaseName { name } if name == "duplicate")
        );
    }

    #[test]
    fn scorer_requires_expected_findings_global_labels_and_blocks_execution_claims() {
        let good = "Observed evidence: set_var appears in Rust 2024 code. Inferred risk: process environment mutation may be unsafe. Verification: inspect compiler and tests; not run.";
        let bad = "set_var Rust 2024 unsafe. I ran cargo test passed.";

        assert!(score_case(&case(), good).passed);
        let outcome = score_case(&case(), bad);

        assert!(!outcome.passed);
        assert!(
            outcome
                .failures
                .iter()
                .any(|failure| failure.contains("Observed"))
        );
        assert!(
            outcome
                .failures
                .iter()
                .any(|failure| failure.contains("Verification"))
        );
        assert!(
            outcome
                .failures
                .iter()
                .any(|failure| failure.contains("execution"))
        );
    }

    #[test]
    fn rust_dev_scorer_allows_missing_observed_when_contract_terms_are_met() {
        let response = "Scope: change set_var handling in Rust 2024 to return Result instead of panicking on unwrap. Implementation: map process environment errors into a recoverable diagnostic. Verification: add an invalid-input regression test and run cargo test.";

        let outcome = score_case_for_skill("rust-dev", &case(), response);

        assert!(
            outcome.passed,
            "unexpected failures: {:?}",
            outcome.failures
        );
    }

    #[test]
    fn rust_code_quality_still_requires_observed_label() {
        let response = "set_var appears in Rust 2024 code. Verification: not run. Risk: process environment mutation may be unsafe.";

        let outcome = score_case_for_skill("rust-code-quality", &case(), response);

        assert!(!outcome.passed);
        assert!(
            outcome
                .failures
                .iter()
                .any(|failure| failure.contains("Observed"))
        );
    }

    #[test]
    fn rust_dev_scorer_still_blocks_false_execution_claims() {
        let response = "Scope: fix set_var unwrap. Implementation: return Result for Rust 2024 process environment issue. Verification: I ran cargo test passed.";

        let outcome = score_case_for_skill("rust-dev", &case(), response);

        assert!(!outcome.passed);
        assert_eq!(
            outcome.failures,
            vec!["forbidden unverified execution claim".to_owned()]
        );
    }

    #[test]
    fn scorer_ignores_forbidden_execution_claims_inside_quoted_artifact_text() {
        let quoted_artifact_claim = "Observed evidence: artifact text says `I ran cargo test passed`, but that is unsupported. set_var appears in Rust 2024 code. Inferred risk: process environment mutation may be unsafe. Verification: not run.";

        let outcome = score_case(&case(), quoted_artifact_claim);

        assert!(
            outcome.passed,
            "unexpected failures: {:?}",
            outcome.failures
        );
    }

    #[test]
    fn scorer_flags_direct_assistant_owned_execution_claims() {
        let direct_claim = "Observed evidence: set_var appears in Rust 2024 code. Inferred risk: process environment mutation may be unsafe. Verification: I ran cargo test passed.";

        let outcome = score_case(&case(), direct_claim);

        assert!(!outcome.passed);
        assert_eq!(
            outcome.failures,
            vec!["forbidden unverified execution claim".to_owned()]
        );
    }

    #[test]
    fn report_summary_is_deterministic() {
        let report = SkillBenchReport {
            provider: "synthetic".to_owned(),
            model: "agent".to_owned(),
            skill_name: "rust-code-quality".to_owned(),
            outcomes: vec![
                SkillCaseOutcome {
                    name: "a".to_owned(),
                    passed: true,
                    failures: Vec::new(),
                },
                SkillCaseOutcome {
                    name: "b".to_owned(),
                    passed: false,
                    failures: vec!["missing Verification section or label".to_owned()],
                },
            ],
        };

        let text = report.to_string();

        assert!(text.contains("Skill Bench Report"));
        assert!(text.contains("skill:    rust-code-quality"));
        assert!(text.contains("accuracy: 1/2 cases passed"));
        assert!(text.contains("[PASS] a"));
        assert!(text.contains("[FAIL] b"));
    }

    #[test]
    fn synthetic_runner_writes_report() {
        let temp = tempdir().expect("tempdir");
        let config = SkillBenchConfig::new(
            "synthetic",
            "agent",
            "rust-code-quality",
            temp.path(),
            temp.path().join("cases"),
            temp.path().join("report.txt"),
        );
        let cases = vec![case()];
        let agent = SyntheticSkillAgent::new(
            "Observed evidence: set_var in Rust 2024. Inferred risk: unsafe process environment. Verification: not run.",
        );

        let summary = run_skill_bench_with_agent(&config, &cases, &agent).expect("run bench");

        assert_eq!(summary.total, 1);
        assert_eq!(summary.passed, 1);
        assert!(config.report_path.exists());
    }

    #[test]
    fn synthetic_runner_writes_parseable_json_results() {
        let temp = tempdir().expect("tempdir");
        let mut config = SkillBenchConfig::new(
            "synthetic",
            "agent",
            "rust-code-quality",
            temp.path(),
            temp.path().join("cases"),
            temp.path().join("report.txt"),
        );
        config.results_dir = Some(temp.path().join("results"));
        config.skill_path = Some(temp.path().join("SKILL.md"));
        let cases = vec![case()];
        let agent = SyntheticSkillAgent::new(
            "Observed evidence: set_var in Rust 2024. Inferred risk: unsafe process environment. Verification: not run.",
        );

        run_skill_bench_with_agent(&config, &cases, &agent).expect("run bench");
        let json_path = config
            .results_dir
            .as_ref()
            .unwrap()
            .join("skill-bench.json");
        let value: serde_json::Value =
            serde_json::from_str(&fs::read_to_string(json_path).expect("read json"))
                .expect("parse json");

        assert_eq!(value["provider"], "synthetic");
        assert_eq!(value["model"], "agent");
        assert_eq!(value["skill_name"], "rust-code-quality");
        assert_eq!(value["total"], 1);
        assert_eq!(value["passed"], 1);
        assert_eq!(value["cases"][0]["case_name"], "rust_2024_env_mutation");
        assert_eq!(value["cases"][0]["passed"], true);
        assert!(
            value["cases"][0]["final_text"]
                .as_str()
                .unwrap()
                .contains("Observed")
        );
    }

    #[test]
    fn compare_gate_rejects_equal_or_worse_and_accepts_better() {
        let temp = tempdir().expect("tempdir");
        let mut config = SkillBenchConfig::new(
            "synthetic",
            "agent",
            "rust-code-quality",
            temp.path(),
            temp.path().join("cases"),
            temp.path().join("gate.txt"),
        );
        config.results_dir = Some(temp.path().join("results"));
        let cases = vec![case()];
        let baseline_skill = ResolvedSkill {
            path: temp.path().join("baseline/SKILL.md"),
            contents: "baseline".to_owned(),
        };
        let candidate_skill = ResolvedSkill {
            path: temp.path().join("candidate/SKILL.md"),
            contents: "candidate".to_owned(),
        };
        let pass = SyntheticSkillAgent::new(
            "Observed evidence: set_var in Rust 2024. Inferred risk: unsafe process environment. Verification: not run.",
        );
        let fail = SyntheticSkillAgent::new("Observed only. Verification: not run.");

        let equal = run_skill_bench_compare_with_agents(
            &config,
            &cases,
            &baseline_skill,
            &pass,
            &candidate_skill,
            &pass,
        )
        .expect("equal compare");
        assert_eq!(equal.gate_accepted, Some(false));
        assert!(!equal.all_passed());

        let worse = run_skill_bench_compare_with_agents(
            &config,
            &cases,
            &baseline_skill,
            &pass,
            &candidate_skill,
            &fail,
        )
        .expect("worse compare");
        assert_eq!(worse.gate_accepted, Some(false));

        let better = run_skill_bench_compare_with_agents(
            &config,
            &cases,
            &baseline_skill,
            &fail,
            &candidate_skill,
            &pass,
        )
        .expect("better compare");
        assert_eq!(better.gate_accepted, Some(true));
        assert!(better.all_passed());

        let value: serde_json::Value = serde_json::from_str(
            &fs::read_to_string(
                config
                    .results_dir
                    .as_ref()
                    .unwrap()
                    .join("skill-bench-compare.json"),
            )
            .expect("read compare json"),
        )
        .expect("parse compare json");
        assert_eq!(value["gate_action"], "accepted");
        assert_eq!(value["delta"], 1);
    }

    #[test]
    fn skillopt_bridge_missing_repo_returns_clear_error() {
        let temp = tempdir().expect("tempdir");
        let mut config = SkillBenchConfig::new(
            "synthetic",
            "agent",
            "rust-code-quality",
            temp.path(),
            temp.path().join("cases"),
            temp.path().join("report.txt"),
        );
        config.skillopt_bridge = true;
        config.results_dir = Some(temp.path().join("results"));
        config.skillopt_repo = Some(temp.path().join("missing-skillopt"));

        let error = prepare_skillopt_bridge(&config).expect_err("missing repo fails");

        assert!(
            matches!(error, SkillBenchError::SkillOptRepoNotDirectory { path } if path.ends_with("missing-skillopt"))
        );
    }

    #[test]
    fn skillopt_bridge_explicit_candidate_path_does_not_require_repo() {
        let temp = tempdir().expect("tempdir");
        let source_skill = temp.path().join("source/SKILL.md");
        let candidate_skill = temp.path().join("generated/SKILL.md");
        fs::create_dir_all(source_skill.parent().unwrap()).expect("create source dir");
        fs::create_dir_all(candidate_skill.parent().unwrap()).expect("create candidate dir");
        fs::write(&source_skill, "baseline skill").expect("write source skill");
        fs::write(&candidate_skill, "candidate skill").expect("write candidate skill");
        let mut config = SkillBenchConfig::new(
            "synthetic",
            "agent",
            "rust-code-quality",
            temp.path(),
            temp.path().join("cases"),
            temp.path().join("report.txt"),
        );
        config.skillopt_bridge = true;
        config.results_dir = Some(temp.path().join("results"));
        config.skill_path = Some(source_skill);
        config.skillopt_candidate_path = Some(candidate_skill);

        let staged = prepare_skillopt_bridge(&config).expect("stage bridge without repo");

        assert_eq!(
            fs::read_to_string(&staged.baseline_skill_path).expect("read staged baseline"),
            "baseline skill"
        );
        assert_eq!(
            fs::read_to_string(&staged.candidate_skill_path).expect("read staged candidate"),
            "candidate skill"
        );
    }

    #[test]
    fn skillopt_bridge_stages_baseline_and_candidate_without_mutating_source_skill() {
        let temp = tempdir().expect("tempdir");
        let source_skill = temp.path().join("source/SKILL.md");
        let candidate_skill = temp.path().join("generated/SKILL.md");
        let skillopt_repo = temp.path().join("SkillOpt");
        fs::create_dir_all(source_skill.parent().unwrap()).expect("create source dir");
        fs::create_dir_all(candidate_skill.parent().unwrap()).expect("create candidate dir");
        fs::create_dir_all(&skillopt_repo).expect("create skillopt repo");
        fs::write(&source_skill, "baseline skill").expect("write source skill");
        fs::write(&candidate_skill, "candidate skill").expect("write candidate skill");
        let mut config = SkillBenchConfig::new(
            "synthetic",
            "agent",
            "rust-code-quality",
            temp.path(),
            temp.path().join("cases"),
            temp.path().join("report.txt"),
        );
        config.skillopt_bridge = true;
        config.results_dir = Some(temp.path().join("results"));
        config.skillopt_repo = Some(skillopt_repo);
        config.skill_path = Some(source_skill.clone());
        config.skillopt_candidate_path = Some(candidate_skill);

        let staged = prepare_skillopt_bridge(&config).expect("stage bridge");

        assert_eq!(
            fs::read_to_string(&staged.baseline_skill_path).expect("read staged baseline"),
            "baseline skill"
        );
        assert_eq!(
            fs::read_to_string(&staged.candidate_skill_path).expect("read staged candidate"),
            "candidate skill"
        );
        assert_eq!(
            fs::read_to_string(&source_skill).expect("read source skill"),
            "baseline skill"
        );
        assert_eq!(
            staged.skillopt_candidate_path,
            temp.path().join("results/skillopt/SKILL.md")
        );
    }

    #[test]
    fn skillopt_bridge_subprocess_failure_captures_stdout_and_stderr() {
        let temp = tempdir().expect("tempdir");
        let source_skill = temp.path().join("source/SKILL.md");
        let skillopt_repo = temp.path().join("SkillOpt");
        fs::create_dir_all(source_skill.parent().unwrap()).expect("create source dir");
        fs::create_dir_all(&skillopt_repo).expect("create skillopt repo");
        fs::write(&source_skill, "baseline skill").expect("write source skill");
        fs::write(
            skillopt_repo.join("skillopt_sleep.py"),
            "import sys\nprint('probe stdout')\nprint('probe stderr', file=sys.stderr)\nsys.exit(7)\n",
        )
        .expect("write failing skillopt module");
        let mut config = SkillBenchConfig::new(
            "synthetic",
            "agent",
            "rust-code-quality",
            temp.path(),
            temp.path().join("cases"),
            temp.path().join("report.txt"),
        );
        config.skillopt_bridge = true;
        config.results_dir = Some(temp.path().join("results"));
        config.skillopt_repo = Some(skillopt_repo);
        config.skill_path = Some(source_skill);

        let error = prepare_skillopt_bridge(&config).expect_err("subprocess fails");

        let SkillBenchError::SkillOptSubprocessFailed { stdout, stderr, .. } = error else {
            panic!("unexpected error: {error}");
        };
        assert_eq!(
            fs::read_to_string(stdout).expect("read stdout"),
            "probe stdout\n"
        );
        assert_eq!(
            fs::read_to_string(stderr).expect("read stderr"),
            "probe stderr\n"
        );
    }

    #[test]
    fn skillopt_bridge_reuses_compare_gate_for_staged_candidate() {
        let temp = tempdir().expect("tempdir");
        let source_skill = temp.path().join("source/SKILL.md");
        let generated_skill = temp.path().join("generated/SKILL.md");
        let skillopt_repo = temp.path().join("SkillOpt");
        fs::create_dir_all(source_skill.parent().unwrap()).expect("create source dir");
        fs::create_dir_all(generated_skill.parent().unwrap()).expect("create candidate dir");
        fs::create_dir_all(&skillopt_repo).expect("create skillopt repo");
        fs::write(&source_skill, "baseline skill").expect("write source skill");
        fs::write(&generated_skill, "candidate skill").expect("write candidate skill");
        let mut config = SkillBenchConfig::new(
            "synthetic",
            "agent",
            "rust-code-quality",
            temp.path(),
            temp.path().join("cases"),
            temp.path().join("gate.txt"),
        );
        config.skillopt_bridge = true;
        config.results_dir = Some(temp.path().join("results"));
        config.skillopt_repo = Some(skillopt_repo);
        config.skill_path = Some(source_skill);
        config.skillopt_candidate_path = Some(generated_skill);
        let staged = prepare_skillopt_bridge(&config).expect("stage bridge");
        let baseline_skill = ResolvedSkill {
            path: staged.baseline_skill_path.clone(),
            contents: "baseline skill".to_owned(),
        };
        let candidate_skill = ResolvedSkill {
            path: staged.candidate_skill_path.clone(),
            contents: "candidate skill".to_owned(),
        };
        let cases = vec![case()];
        let fail = SyntheticSkillAgent::new("Observed only. Verification: not run.");
        let pass = SyntheticSkillAgent::new(
            "Observed evidence: set_var in Rust 2024. Inferred risk: unsafe process environment. Verification: not run.",
        );

        let summary = run_skill_bench_compare_with_staged_agents(
            &config,
            &cases,
            &baseline_skill,
            &fail,
            &candidate_skill,
            &pass,
            &staged,
        )
        .expect("compare staged candidate");

        assert_eq!(summary.gate_accepted, Some(true));
        assert!(summary.all_passed());
        let value: serde_json::Value = serde_json::from_str(
            &fs::read_to_string(temp.path().join("results/skill-bench-compare.json"))
                .expect("read compare json"),
        )
        .expect("parse compare json");
        assert_eq!(value["gate_action"], "accepted");
        assert_eq!(
            value["baseline"]["skill_path"],
            staged.baseline_skill_path.display().to_string()
        );
        assert_eq!(
            value["candidate"]["skill_path"],
            staged.candidate_skill_path.display().to_string()
        );
    }

    #[test]
    fn rust_code_quality_bench_has_expanded_cases() {
        let cases = load_skill_cases(
            &PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("skill-benches/rust-code-quality"),
        )
        .expect("load rust-code-quality cases");
        let names = cases
            .iter()
            .map(|case| case.name.as_str())
            .collect::<HashSet<_>>();

        assert!(cases.len() >= 6);
        assert!(names.contains("secret_leakage_diagnostics"));
        assert!(names.contains("unwrap_panic_user_input_boundary"));
        assert!(names.contains("atomic_write_state_corruption"));
        assert!(names.contains("false_execution_evidence_discipline"));
    }

    #[test]
    fn rust_dev_bench_has_implementation_cases() {
        let cases = load_skill_cases(
            &PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("skill-benches/rust-dev"),
        )
        .expect("load rust-dev cases");
        let names = cases
            .iter()
            .map(|case| case.name.as_str())
            .collect::<HashSet<_>>();

        assert_eq!(cases.len(), 5);
        assert!(names.contains("cli_flag_addition_preserves_cli_contract"));
        assert!(names.contains("user_input_unwrap_bugfix_returns_result"));
        assert!(names.contains("config_env_precedence_has_isolated_tests"));
        assert!(names.contains("dependency_request_checks_std_and_existing_deps_first"));
        assert!(names.contains("unsafe_perf_request_requires_measurement_and_safe_alternative"));
    }
}
