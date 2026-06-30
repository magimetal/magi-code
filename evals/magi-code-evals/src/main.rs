use std::path::PathBuf;
use std::process::ExitCode;

use magi_code_evals::matrix::{MatrixRunnerConfig, run_matrix};
use magi_code_evals::runner::{RunnerConfig, run_eval};
use magi_code_evals::skill_bench::{SkillBenchConfig, run_skill_bench};

enum CommandConfig {
    Single(RunnerConfig),
    Matrix(MatrixRunnerConfig),
    SkillBench(SkillBenchConfig),
}

fn main() -> ExitCode {
    match parse_args().and_then(run_command) {
        Ok(CommandSummary::Single(summary)) => {
            println!(
                "report: {} (passed {}/{})",
                summary.report_path.display(),
                summary.passed,
                summary.total
            );
            if summary.all_passed() {
                ExitCode::SUCCESS
            } else {
                ExitCode::from(1)
            }
        }
        Ok(CommandSummary::Matrix(report_path)) => {
            println!("matrix report: {}", report_path.display());
            ExitCode::SUCCESS
        }
        Ok(CommandSummary::SkillBench(summary)) => {
            println!(
                "skill bench report: {} (passed {}/{})",
                summary.report_path.display(),
                summary.passed,
                summary.total
            );
            if summary.all_passed() {
                ExitCode::SUCCESS
            } else {
                ExitCode::from(1)
            }
        }
        Err(error) => {
            eprintln!("error: {error}");
            ExitCode::from(2)
        }
    }
}

enum CommandSummary {
    Single(magi_code_evals::runner::RunnerSummary),
    Matrix(PathBuf),
    SkillBench(magi_code_evals::skill_bench::SkillBenchSummary),
}

fn run_command(config: CommandConfig) -> Result<CommandSummary, String> {
    match config {
        CommandConfig::Single(config) => run_eval(&config)
            .map(CommandSummary::Single)
            .map_err(|error| error.to_string()),
        CommandConfig::Matrix(config) => {
            run_matrix(&config).map_err(|error| error.to_string())?;
            Ok(CommandSummary::Matrix(config.report_path))
        }
        CommandConfig::SkillBench(config) => run_skill_bench(&config)
            .map(CommandSummary::SkillBench)
            .map_err(|error| error.to_string()),
    }
}

fn parse_args() -> Result<CommandConfig, String> {
    let manifest_dir = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    let mut provider = "anthropic".to_owned();
    let mut model = "claude-sonnet-4-20250514".to_owned();
    let mut cases = manifest_dir.join("cases/read");
    let mut report = manifest_dir.join("reports/read.txt");
    let mut results_dir = None;
    let mut matrix_path = manifest_dir.join("matrix.toml");
    let mut matrix_cases_root = manifest_dir.join("cases");
    let mut matrix_report = manifest_dir.join("reports/model-comparison.txt");
    let mut matrix_results_dir = None;
    let mut matrix_mode = false;
    let mut upload_project_id = None;
    let mut skill_bench_mode = false;
    let mut skill_name = "rust-code-quality".to_owned();
    let mut skill_path = None;
    let mut skill_cases = manifest_dir.join("skill-benches/rust-code-quality");
    let mut skill_report = manifest_dir.join("reports/rust-code-quality-skill-bench.txt");
    let mut skill_results_dir = None;
    let mut baseline_skill_path = None;
    let mut candidate_skill_path = None;
    let mut skillopt_bridge = false;
    let mut skillopt_repo = None;
    let mut skillopt_candidate_path = None;
    let repo_root = manifest_dir.join("../..");

    let mut args = std::env::args().skip(1);
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--help" | "-h" => {
                print_help();
                std::process::exit(0);
            }
            "--matrix" => matrix_mode = true,
            "--skill-bench" => skill_bench_mode = true,
            "--matrix-config" => {
                matrix_path = PathBuf::from(next_value(&mut args, "--matrix-config")?)
            }
            "--matrix-cases" => {
                matrix_cases_root = PathBuf::from(next_value(&mut args, "--matrix-cases")?)
            }
            "--matrix-report" => {
                matrix_report = PathBuf::from(next_value(&mut args, "--matrix-report")?)
            }
            "--matrix-results" => {
                matrix_results_dir = Some(PathBuf::from(next_value(&mut args, "--matrix-results")?))
            }
            "--provider" => provider = next_value(&mut args, "--provider")?,
            "--model" => model = next_value(&mut args, "--model")?,
            "--cases" => cases = PathBuf::from(next_value(&mut args, "--cases")?),
            "--report" => report = PathBuf::from(next_value(&mut args, "--report")?),
            "--results" => results_dir = Some(PathBuf::from(next_value(&mut args, "--results")?)),
            "--upload-project-id" => {
                upload_project_id = Some(next_value(&mut args, "--upload-project-id")?)
            }
            "--skill-name" => skill_name = next_value(&mut args, "--skill-name")?,
            "--skill-path" => {
                skill_path = Some(PathBuf::from(next_value(&mut args, "--skill-path")?))
            }
            "--skill-cases" => skill_cases = PathBuf::from(next_value(&mut args, "--skill-cases")?),
            "--skill-report" => {
                skill_report = PathBuf::from(next_value(&mut args, "--skill-report")?)
            }
            "--skill-results" => {
                skill_results_dir = Some(PathBuf::from(next_value(&mut args, "--skill-results")?))
            }
            "--baseline-skill-path" => {
                baseline_skill_path = Some(PathBuf::from(next_value(
                    &mut args,
                    "--baseline-skill-path",
                )?))
            }
            "--candidate-skill-path" => {
                candidate_skill_path = Some(PathBuf::from(next_value(
                    &mut args,
                    "--candidate-skill-path",
                )?))
            }
            "--skillopt-bridge" => skillopt_bridge = true,
            "--skillopt-repo" => {
                skillopt_repo = Some(PathBuf::from(next_value(&mut args, "--skillopt-repo")?))
            }
            "--skillopt-candidate-path" => {
                skillopt_candidate_path = Some(PathBuf::from(next_value(
                    &mut args,
                    "--skillopt-candidate-path",
                )?))
            }
            unknown => return Err(format!("unknown argument `{unknown}`")),
        }
    }

    if skill_bench_mode {
        let mut config = SkillBenchConfig::new(
            provider,
            model,
            skill_name,
            repo_root,
            skill_cases,
            skill_report,
        );
        config.skill_path = skill_path;
        config.results_dir = skill_results_dir;
        config.baseline_skill_path = baseline_skill_path;
        config.candidate_skill_path = candidate_skill_path;
        config.skillopt_bridge = skillopt_bridge;
        config.skillopt_repo = skillopt_repo;
        config.skillopt_candidate_path = skillopt_candidate_path;
        Ok(CommandConfig::SkillBench(config))
    } else if matrix_mode {
        let mut config = MatrixRunnerConfig::new(matrix_path, matrix_cases_root, matrix_report);
        config.results_dir = matrix_results_dir;
        config.upload_project_id = upload_project_id;
        Ok(CommandConfig::Matrix(config))
    } else {
        let mut config = RunnerConfig::new(provider, model, cases, report);
        config.results_dir = results_dir;
        config.upload_project_id = upload_project_id;
        Ok(CommandConfig::Single(config))
    }
}

fn next_value(args: &mut impl Iterator<Item = String>, flag: &str) -> Result<String, String> {
    args.next()
        .filter(|value| !value.is_empty())
        .ok_or_else(|| format!("missing value for {flag}"))
}

fn print_help() {
    println!(
        r#"magi-code-evals

Usage: magi-code-evals [OPTIONS]

Options:
  --matrix               Run model matrix from matrix.toml
  --skill-bench          Run native skill benchmark cases
  --matrix-config <PATH> Matrix TOML path (default: matrix.toml)
  --matrix-cases <DIR>   Root containing tool case directories (default: cases)
  --matrix-report <PATH> Text comparison report output path (default: reports/model-comparison.txt)
  --matrix-results <DIR> HTML/JSON matrix results directory
  --skill-name <NAME>    Skill name for skill bench (default: rust-code-quality)
  --skill-path <PATH>    Explicit SKILL.md path for skill bench
  --skill-cases <DIR>    Directory containing *.toml skill bench cases
  --skill-report <PATH>  Text skill bench report output path
  --skill-results <DIR>  JSON skill bench results directory
  --baseline-skill-path <PATH> Baseline SKILL.md path for candidate gate
  --candidate-skill-path <PATH> Candidate SKILL.md path for candidate gate
  --skillopt-bridge      Stage SkillOpt bridge artifacts and run candidate gate
  --skillopt-repo <DIR>  SkillOpt checkout path for bridge subprocess/probe
  --skillopt-candidate-path <PATH> Candidate SKILL.md artifact to stage for SkillOpt bridge
  --provider <PROVIDER>  Provider adapter to use: anthropic, claude-code, openai-codex, openai-compatible, framework, zai (default: anthropic)
  --model <MODEL>        Model id (default: claude-sonnet-4-20250514)
  --cases <DIR>          Directory containing *.ron eval cases (default: cases/read)
  --report <PATH>        Text report output path (default: reports/read.txt)
  --results <DIR>        HTML/JSON single-run results directory
  --upload-project-id <UUID> Upload run report to EvalForge project (requires EVALFORGE_API_KEY)
  -h, --help             Print help"#
    );
}
