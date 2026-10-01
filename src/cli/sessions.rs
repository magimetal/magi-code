#[cfg(unix)]
use crate::sessions::{apply_repair_plan, discover_repair_plan};
#[cfg(unix)]
use std::fs;
#[cfg(unix)]
use std::io::{self, BufRead, IsTerminal, Read, Write};
use std::path::Path;
#[cfg(unix)]
#[derive(Clone, Copy)]
struct TerminalState {
    stdin_is_tty: bool,
    stderr_is_tty: bool,
}

pub(crate) fn run(root: &Path, yes: bool, dry_run: bool) -> anyhow::Result<()> {
    #[cfg(not(unix))]
    {
        let _ = (root, yes, dry_run);
        anyhow::bail!(
            "session permission repair is unsupported on this platform; no permissions changed"
        )
    }
    #[cfg(unix)]
    {
        let mut stdout = io::stdout().lock();
        let mut stderr = io::stderr().lock();
        run_with_io(
            root,
            yes,
            dry_run,
            &mut io::stdin().lock(),
            &mut stdout,
            &mut stderr,
            TerminalState {
                stdin_is_tty: io::stdin().is_terminal(),
                stderr_is_tty: io::stderr().is_terminal(),
            },
        )
    }
}

#[cfg(unix)]
fn run_with_io<R: BufRead, W: Write, E: Write>(
    root: &Path,
    yes: bool,
    dry_run: bool,
    input: &mut R,
    stdout: &mut W,
    stderr: &mut E,
    terminal: TerminalState,
) -> anyhow::Result<()> {
    use std::os::unix::fs::MetadataExt;
    let metadata = match fs::symlink_metadata(root) {
        Ok(metadata) => metadata,
        Err(error) if error.kind() == io::ErrorKind::NotFound => {
            writeln!(stdout, "No session root exists; nothing to repair.")?;
            return Ok(());
        }
        Err(error) => return Err(error.into()),
    };
    if metadata.file_type().is_symlink() || !metadata.file_type().is_dir() {
        anyhow::bail!(
            "session root is not a non-symlink directory: {}",
            root.display()
        );
    }
    if metadata.uid() != unsafe { libc::geteuid() } {
        anyhow::bail!("session root owner is not current user: {}", root.display());
    }
    let plan = discover_repair_plan(root).map_err(|_| {
        anyhow::anyhow!(
            "session layout is unsafe, unreadable, or unrecognized (including incompatible history formats); no permissions changed; inspect {} manually",
            root.display()
        )
    })?;
    if plan.permissions_are_secure()? {
        writeln!(
            stdout,
            "Session permissions already secure; nothing to repair."
        )?;
        return Ok(());
    }
    let count = plan.target_count();
    if dry_run {
        writeln!(
            stdout,
            "Would repair permissions for {count} recognized session objects under {}.",
            root.display()
        )?;
        return Ok(());
    }
    if !yes && (!terminal.stdin_is_tty || !terminal.stderr_is_tty) {
        anyhow::bail!("interactive confirmation requires TTYs; use --yes or --dry-run")
    }
    if !yes {
        writeln!(
            stdout,
            "Found {count} recognized session objects under {}.",
            root.display()
        )?;
        write!(stderr, "Repair these permissions? [y/N] ")?;
        stderr.flush()?;
        let mut answer = String::new();
        input.take(4096).read_line(&mut answer)?;
        if !matches!(answer.trim().to_ascii_lowercase().as_str(), "y" | "yes") {
            writeln!(stdout, "Cancelled; no permissions changed.")?;
            return Ok(());
        }
    }
    match apply_repair_plan(&plan) {
        Ok(changed) => {
            writeln!(
                stdout,
                "Repaired permissions for {changed} recognized session objects."
            )?;
            Ok(())
        }
        Err(error) => Err(error),
    }
}

#[cfg(test)]
mod clap_tests {
    use clap::{CommandFactory, Parser};

    #[test]
    fn command_flags_are_represented_by_clap() {
        let args = crate::cli::CliArgs::parse_from([
            "magi-code",
            "sessions",
            "repair-permissions",
            "--yes",
        ]);
        assert!(matches!(
            args.command,
            Some(crate::cli::CliCommand::Sessions {
                command: crate::cli::SessionsCommand::RepairPermissions {
                    yes: true,
                    dry_run: false
                }
            })
        ));
    }

    #[test]
    fn measure_compression_parses_model_and_keeps_global_model_rejected() {
        let args = crate::cli::CliArgs::parse_from([
            "magi-code",
            "sessions",
            "measure-compression",
            "--model",
            "gpt-4o",
        ]);
        assert!(matches!(
            args.command,
            Some(crate::cli::CliCommand::Sessions {
                command: crate::cli::SessionsCommand::MeasureCompression { ref model, .. }
            }) if model == "gpt-4o"
        ));

        let args = crate::cli::CliArgs::parse_from([
            "magi-code",
            "--model",
            "gpt-4o",
            "sessions",
            "measure-compression",
            "--model",
            "gpt-4o",
        ]);
        let error = crate::cli::validation::validate_subcommand_launch(&args)
            .unwrap_err()
            .to_string();
        assert!(error.contains("--model"));
    }

    #[test]
    fn measure_compression_rejects_embedding_model() {
        let args = crate::cli::CliArgs::parse_from([
            "magi-code",
            "sessions",
            "measure-compression",
            "--model",
            "text-embedding-3-small",
        ]);

        let error = crate::cli::validation::validate_subcommand_launch(&args).unwrap_err();

        assert_eq!(error.exit_code(), std::process::ExitCode::from(2));
        assert!(
            error
                .to_string()
                .contains("supported openai-codex text model")
        );
    }

    #[test]
    fn measure_compression_rejects_provider_auth_and_session_overrides() {
        for (flag, value) in [("--provider", "openai"), ("--api-key", "placeholder")] {
            let args = crate::cli::CliArgs::parse_from([
                "magi-code",
                flag,
                value,
                "sessions",
                "measure-compression",
                "--model",
                "gpt-4o",
            ]);
            let error = crate::cli::validation::validate_subcommand_launch(&args)
                .unwrap_err()
                .to_string();
            assert!(error.contains(flag), "{flag}: {error}");
        }

        let args = crate::cli::CliArgs::parse_from([
            "magi-code",
            "--no-session",
            "sessions",
            "measure-compression",
            "--model",
            "gpt-4o",
        ]);
        let error = crate::cli::validation::validate_subcommand_launch(&args)
            .unwrap_err()
            .to_string();
        assert!(error.contains("--no-session"));
    }

    #[test]
    fn measure_compression_help_describes_model_and_command() {
        let mut command = <crate::cli::CliArgs as CommandFactory>::command();
        let sessions = command
            .find_subcommand_mut("sessions")
            .expect("sessions subcommand");
        let measure = sessions
            .find_subcommand_mut("measure-compression")
            .expect("measure-compression subcommand");
        let help = measure.render_long_help().to_string();

        assert!(help.contains("measure-compression"));
        assert!(help.contains("--model <MODEL>"));
        assert!(help.contains("local BPE"));
    }
}

#[cfg(all(test, unix))]
mod tests {
    use super::{TerminalState, run_with_io};
    use std::io::Cursor;
    use std::os::unix::fs::MetadataExt;
    use tempfile::TempDir;

    fn broad_root() -> TempDir {
        use std::os::unix::fs::PermissionsExt;
        let temp = TempDir::new().unwrap();
        let root = temp.path().join("sessions");
        std::fs::create_dir(&root).unwrap();
        std::fs::write(root.join("id.jsonl"), b"{\"format_version\":1,session").unwrap();
        std::fs::set_permissions(&root, std::fs::Permissions::from_mode(0o755)).unwrap();
        std::fs::set_permissions(
            root.join("id.jsonl"),
            std::fs::Permissions::from_mode(0o644),
        )
        .unwrap();
        temp
    }

    #[test]
    fn private_root_repairs_children_and_rejects_unsafe_retry() {
        use std::os::unix::fs::{PermissionsExt, symlink};
        let temp = broad_root();
        let root = temp.path().join("sessions");
        std::fs::set_permissions(&root, std::fs::Permissions::from_mode(0o700)).unwrap();
        let mut output = Vec::new();
        let mut run = || {
            run_with_io(
                &root,
                true,
                false,
                &mut Cursor::new(Vec::new()),
                &mut output,
                &mut Vec::new(),
                TerminalState {
                    stdin_is_tty: false,
                    stderr_is_tty: false,
                },
            )
        };
        run().unwrap();
        assert_eq!(
            std::fs::metadata(root.join("id.jsonl")).unwrap().mode() & 0o777,
            0o600
        );
        symlink(temp.path().join("outside"), root.join("unsafe.jsonl")).unwrap();
        assert!(run().unwrap_err().to_string().contains("unsafe"));
        std::fs::remove_file(root.join("unsafe.jsonl")).unwrap();
        std::fs::set_permissions(
            root.join("id.jsonl"),
            std::fs::Permissions::from_mode(0o644),
        )
        .unwrap();
        run().unwrap();
        assert_eq!(
            std::fs::metadata(root.join("id.jsonl")).unwrap().mode() & 0o777,
            0o600
        );
    }

    #[test]
    fn prompt_accepts_yes_and_reads_one_line() {
        let temp = broad_root();
        let mut input = Cursor::new(b"yes\nignored".to_vec());
        let mut stdout = Vec::new();
        let mut stderr = Vec::new();
        run_with_io(
            &temp.path().join("sessions"),
            false,
            false,
            &mut input,
            &mut stdout,
            &mut stderr,
            TerminalState {
                stdin_is_tty: true,
                stderr_is_tty: true,
            },
        )
        .unwrap();
        assert_eq!(
            std::fs::symlink_metadata(temp.path().join("sessions/id.jsonl"))
                .unwrap()
                .mode()
                & 0o777,
            0o600
        );
        assert!(String::from_utf8(stderr).unwrap().contains("[y/N]"));
        assert_eq!(
            input.position(),
            4,
            "prompt must consume only the answer line"
        );
    }

    #[test]
    fn prompt_decline_and_eof_do_not_mutate() {
        for response in [b"no\n".as_slice(), b"".as_slice()] {
            let temp = broad_root();
            let mut input = Cursor::new(response.to_vec());
            let mut stdout = Vec::new();
            let mut stderr = Vec::new();
            run_with_io(
                &temp.path().join("sessions"),
                false,
                false,
                &mut input,
                &mut stdout,
                &mut stderr,
                TerminalState {
                    stdin_is_tty: true,
                    stderr_is_tty: true,
                },
            )
            .unwrap();
            assert_eq!(
                std::fs::symlink_metadata(temp.path().join("sessions/id.jsonl"))
                    .unwrap()
                    .mode()
                    & 0o777,
                0o644
            );
        }
    }

    #[test]
    fn default_mode_rejects_non_tty() {
        let temp = broad_root();
        let mut input = Cursor::new(b"yes\n".to_vec());
        let mut stdout = Vec::new();
        let mut stderr = Vec::new();
        let error = run_with_io(
            &temp.path().join("sessions"),
            false,
            false,
            &mut input,
            &mut stdout,
            &mut stderr,
            TerminalState {
                stdin_is_tty: false,
                stderr_is_tty: false,
            },
        )
        .unwrap_err();
        assert!(error.to_string().contains("--yes or --dry-run"));
    }

    fn unreadable_root() -> TempDir {
        use std::os::unix::fs::PermissionsExt;
        let temp = TempDir::new().unwrap();
        let root = temp.path().join("sessions");
        std::fs::create_dir(&root).unwrap();
        let file = root.join("id.jsonl");
        std::fs::write(&file, b"{\"format_version\":1,session").unwrap();
        std::fs::set_permissions(&root, std::fs::Permissions::from_mode(0o755)).unwrap();
        std::fs::set_permissions(&file, std::fs::Permissions::from_mode(0o044)).unwrap();
        temp
    }

    #[test]
    fn unreadable_entry_fails_closed_before_prompt_or_apply() {
        for (yes, dry_run, terminal) in [
            (
                false,
                false,
                TerminalState {
                    stdin_is_tty: true,
                    stderr_is_tty: true,
                },
            ),
            (
                false,
                true,
                TerminalState {
                    stdin_is_tty: false,
                    stderr_is_tty: false,
                },
            ),
            (
                true,
                false,
                TerminalState {
                    stdin_is_tty: false,
                    stderr_is_tty: false,
                },
            ),
        ] {
            let temp = unreadable_root();
            let root = temp.path().join("sessions");
            let file = root.join("id.jsonl");
            let mut input = Cursor::new(b"yes\n".to_vec());
            let mut stdout = Vec::new();
            let mut stderr = Vec::new();
            let error = run_with_io(
                &root,
                yes,
                dry_run,
                &mut input,
                &mut stdout,
                &mut stderr,
                terminal,
            )
            .unwrap_err();
            assert!(
                error
                    .to_string()
                    .contains("unsafe, unreadable, or unrecognized")
            );
            assert!(!String::from_utf8(stderr).unwrap().contains("[y/N]"));
            assert_eq!(
                std::fs::symlink_metadata(&root).unwrap().mode() & 0o777,
                0o755
            );
            assert_eq!(
                std::fs::symlink_metadata(file).unwrap().mode() & 0o777,
                0o044
            );
        }
    }
    #[test]
    fn yes_applies_without_prompt_and_dry_run_does_not_mutate() {
        let temp = broad_root();
        let root = temp.path().join("sessions");
        let mut input = Cursor::new(Vec::new());
        let mut stdout = Vec::new();
        let mut stderr = Vec::new();
        run_with_io(
            &root,
            true,
            false,
            &mut input,
            &mut stdout,
            &mut stderr,
            TerminalState {
                stdin_is_tty: false,
                stderr_is_tty: false,
            },
        )
        .unwrap();
        assert!(stderr.is_empty());
        assert_eq!(
            std::fs::symlink_metadata(root.join("id.jsonl"))
                .unwrap()
                .mode()
                & 0o777,
            0o600
        );

        let temp = broad_root();
        let root = temp.path().join("sessions");
        let mut stdout = Vec::new();
        let mut stderr = Vec::new();
        run_with_io(
            &root,
            false,
            true,
            &mut input,
            &mut stdout,
            &mut stderr,
            TerminalState {
                stdin_is_tty: false,
                stderr_is_tty: false,
            },
        )
        .unwrap();
        assert!(stderr.is_empty());
        assert_eq!(
            std::fs::symlink_metadata(root.join("id.jsonl"))
                .unwrap()
                .mode()
                & 0o777,
            0o644
        );
    }
}
