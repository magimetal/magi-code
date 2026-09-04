use super::{AppError, AppResult, CliArgs, CliCommand, SessionsCommand};
use std::io::{self, IsTerminal};

fn usage_error(message: impl Into<String>) -> AppError {
    AppError::usage(anyhow::anyhow!(message.into()))
}

pub(super) fn validate_app_launch(args: &CliArgs) -> AppResult<()> {
    if args.app.is_none() {
        return Ok(());
    }
    if args.print {
        return Err(usage_error(
            "--app cannot be combined with --print; use one mode per invocation",
        ));
    }
    if args.tui {
        return Err(usage_error(
            "--app cannot be combined with --tui; use one mode per invocation",
        ));
    }
    if args.initial_prompt.is_some() {
        return Err(usage_error(
            "--app cannot be combined with --prompt; service mode does not accept an initial prompt",
        ));
    }
    if args.model.is_some() {
        return Err(usage_error(
            "--app cannot be combined with --model; service mode does not select a model",
        ));
    }
    if args.provider.is_some() {
        return Err(usage_error(
            "--app cannot be combined with --provider; service mode does not select a provider",
        ));
    }
    if args.api_key.is_some() {
        return Err(usage_error(
            "--app cannot be combined with --api-key; service mode does not accept credentials",
        ));
    }
    if args.color.is_some() {
        return Err(usage_error(
            "--app cannot be combined with --color; service mode does not render terminal output",
        ));
    }
    if args.theme.is_some() {
        return Err(usage_error(
            "--app cannot be combined with --theme; service mode does not render terminal output",
        ));
    }
    if args.no_session {
        return Err(usage_error(
            "--app cannot be combined with --no-session; service mode does not attach sessions",
        ));
    }
    if args.continue_session {
        return Err(usage_error(
            "--app cannot be combined with --continue; service mode does not attach sessions",
        ));
    }
    if args.resume.is_some() {
        return Err(usage_error(
            "--app cannot be combined with --resume; service mode does not attach sessions",
        ));
    }
    if args.command.is_some() {
        return Err(usage_error(
            "--app cannot be combined with subcommands; use one mode per invocation",
        ));
    }
    if !args.prompt.is_empty() {
        return Err(usage_error(
            "--app does not accept trailing PROMPT arguments",
        ));
    }
    Ok(())
}

pub(super) fn validate_subcommand_launch(args: &CliArgs) -> AppResult<()> {
    if args.print {
        return Err(usage_error(
            "subcommands cannot be combined with --print; use one mode per invocation",
        ));
    }
    if args.theme.is_some() {
        return Err(usage_error(
            "subcommands cannot be combined with --theme; appearance is only used by normal startup",
        ));
    }
    if args.tui {
        return Err(usage_error(
            "subcommands cannot be combined with --tui; use one mode per invocation",
        ));
    }
    if args.continue_session {
        return Err(usage_error(
            "subcommands cannot be combined with --continue; diagnostics do not attach to sessions",
        ));
    }
    if args.resume.is_some() {
        return Err(usage_error(
            "subcommands cannot be combined with --resume; diagnostics do not attach to sessions",
        ));
    }
    if args.no_session {
        return Err(usage_error(
            "subcommands cannot be combined with --no-session; diagnostics never create sessions",
        ));
    }
    if args.provider.is_some() {
        return Err(usage_error(
            "subcommands cannot be combined with --provider; diagnostics do not use provider auth",
        ));
    }
    if args.model.is_some() {
        return Err(usage_error(
            "subcommands cannot be combined with --model; diagnostics do not use provider models",
        ));
    }
    if args.api_key.is_some() {
        return Err(usage_error(
            "subcommands cannot be combined with --api-key; diagnostics do not authenticate",
        ));
    }
    if !args.prompt.is_empty() {
        return Err(usage_error(
            "subcommands do not accept trailing PROMPT arguments",
        ));
    }
    if let Some(CliCommand::Sessions {
        command:
            SessionsCommand::MeasureCompression {
                model,
                max_files,
                max_bytes,
            },
    }) = args.command.as_ref()
    {
        if !crate::tool_output_measurement::is_valid_measurement_model(model) {
            return Err(usage_error(
                "measure-compression --model must name a supported openai-codex text model",
            ));
        }
        if !crate::tool_output_measurement::MeasurementLimits::is_valid_file_count(*max_files) {
            return Err(usage_error(
                "measure-compression --max-files must be between 1 and 10000",
            ));
        }
        if !crate::tool_output_measurement::MeasurementLimits::is_valid_byte_limit(*max_bytes) {
            return Err(usage_error(
                "measure-compression --max-bytes must be between 1048576 and 1073741824",
            ));
        }
    }

    Ok(())
}

pub(super) fn validate_session_launch(args: &CliArgs) -> AppResult<()> {
    if args.no_session && (args.continue_session || args.resume.is_some()) {
        return Err(usage_error(
            "--no-session cannot be combined with --continue or --resume",
        ));
    }
    if args.continue_session && args.resume.is_some() {
        return Err(usage_error(
            "--continue cannot be combined with --resume; choose one session target",
        ));
    }
    Ok(())
}

pub(super) fn validate_initial_prompt_launch(args: &CliArgs) -> AppResult<()> {
    if args.initial_prompt.is_some() && !args.tui {
        return Err(usage_error("--prompt requires --tui"));
    }
    if args
        .initial_prompt
        .as_deref()
        .is_some_and(|prompt| prompt.trim().is_empty())
    {
        return Err(usage_error("--prompt requires non-whitespace text"));
    }
    Ok(())
}

pub(super) fn validate_print_prompt_launch(args: &CliArgs) -> AppResult<()> {
    if args.print && args.prompt.join(" ").trim().is_empty() {
        return Err(usage_error("print mode requires a prompt"));
    }
    Ok(())
}

pub(super) fn validate_tui_launch(args: &CliArgs) -> AppResult<()> {
    if !args.tui {
        return Ok(());
    }
    if args.print {
        return Err(usage_error(
            "--tui cannot be combined with --print; use one mode per invocation",
        ));
    }
    if !args.prompt.is_empty() {
        return Err(usage_error(
            "--tui does not support trailing PROMPT arguments in the Phase 4 MVP; launch --tui and type the prompt in Mission Control",
        ));
    }
    let stdin_is_tty = io::stdin().is_terminal();
    let stdout_is_tty = io::stdout().is_terminal();
    if !stdin_is_tty || !stdout_is_tty {
        return Err(usage_error(
            "--tui requires both stdin and stdout to be TTYs; use classic mode or --print for pipes/non-interactive use",
        ));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use clap::Parser;

    #[test]
    fn service_app_accepts_only_the_service_mode_flags() {
        let args = CliArgs::parse_from(["magi-code", "--app", "service"]);

        assert!(validate_app_launch(&args).is_ok());
    }

    #[test]
    fn service_app_rejects_other_launch_modes_and_inputs() {
        let cases = [
            (vec!["magi-code", "--app", "service", "--print"], "--print"),
            (vec!["magi-code", "--app", "service", "--tui"], "--tui"),
            (
                vec!["magi-code", "--app", "service", "--provider", "anthropic"],
                "--provider",
            ),
            (vec!["magi-code", "--app", "service", "prompt"], "PROMPT"),
        ];
        for (argv, expected) in cases {
            let args = CliArgs::parse_from(argv);
            let error = validate_app_launch(&args).unwrap_err().to_string();
            assert!(error.contains(expected), "{expected}: {error}");
        }
    }

    #[test]
    fn initial_prompt_requires_tui() {
        let args = CliArgs::parse_from(["magi-code", "--prompt", "hello"]);

        let error = validate_initial_prompt_launch(&args)
            .unwrap_err()
            .to_string();

        assert_eq!(error, "--prompt requires --tui");
    }

    #[test]
    fn initial_prompt_rejects_whitespace_only_text() {
        let args = CliArgs::parse_from(["magi-code", "--tui", "--prompt", " \t\n"]);

        let error = validate_initial_prompt_launch(&args)
            .unwrap_err()
            .to_string();

        assert_eq!(error, "--prompt requires non-whitespace text");
    }

    #[test]
    fn initial_prompt_accepts_non_whitespace_tui_text() {
        let args = CliArgs::parse_from(["magi-code", "--tui", "--prompt", "hello"]);

        assert!(validate_initial_prompt_launch(&args).is_ok());
    }
    #[test]
    fn positional_prompt_remains_valid_without_tui() {
        let args = CliArgs::parse_from(["magi-code", "hello"]);

        assert_eq!(args.prompt, vec!["hello"]);
        assert!(validate_initial_prompt_launch(&args).is_ok());
        assert!(validate_tui_launch(&args).is_ok());
    }

    #[test]
    fn tui_rejects_positional_prompt() {
        let args = CliArgs::parse_from(["magi-code", "--tui", "hello"]);

        let error = validate_tui_launch(&args).unwrap_err().to_string();

        assert!(error.contains("does not support trailing PROMPT"));
    }
}
