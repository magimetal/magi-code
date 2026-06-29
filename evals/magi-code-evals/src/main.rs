use std::path::PathBuf;
use std::process::ExitCode;

use magi_code_evals::matrix::{MatrixRunnerConfig, run_matrix};
use magi_code_evals::runner::{RunnerConfig, run_eval};

enum CommandConfig {
    Single(RunnerConfig),
    Matrix(MatrixRunnerConfig),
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
        Err(error) => {
            eprintln!("error: {error}");
            ExitCode::from(2)
        }
    }
}

enum CommandSummary {
    Single(magi_code_evals::runner::RunnerSummary),
    Matrix(PathBuf),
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

    let mut args = std::env::args().skip(1);
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--help" | "-h" => {
                print_help();
                std::process::exit(0);
            }
            "--matrix" => matrix_mode = true,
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
            unknown => return Err(format!("unknown argument `{unknown}`")),
        }
    }

    if matrix_mode {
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
        "magi-code-evals\n\nUsage: magi-code-evals [OPTIONS]\n\nOptions:\n  --matrix               Run model matrix from matrix.toml\n  --matrix-config <PATH> Matrix TOML path (default: matrix.toml)\n  --matrix-cases <DIR>   Root containing tool case directories (default: cases)\n  --matrix-report <PATH> Text comparison report output path (default: reports/model-comparison.txt)\n  --matrix-results <DIR> HTML/JSON matrix results directory\n  --provider <PROVIDER>  Provider adapter to use: anthropic, claude-code, openai-codex, openai-compatible, framework, zai (default: anthropic)\n  --model <MODEL>        Model id (default: claude-sonnet-4-20250514)\n  --cases <DIR>          Directory containing *.ron eval cases (default: cases/read)\n  --report <PATH>        Text report output path (default: reports/read.txt)\n  --results <DIR>        HTML/JSON single-run results directory\n  --upload-project-id <UUID> Upload run report to EvalForge project (requires EVALFORGE_API_KEY)\n  -h, --help             Print help"
    );
}
