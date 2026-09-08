use std::{
    fs,
    process::{Command, Stdio},
};

#[test]
fn help_lists_stable_cli_modes_and_session_flags() {
    let output = Command::new(env!("CARGO_BIN_EXE_magi-code"))
        .arg("--help")
        .output()
        .unwrap();
    assert!(output.status.success());
    assert!(output.stderr.is_empty());
    let stdout = String::from_utf8(output.stdout).unwrap();
    #[cfg(any(target_os = "macos", target_os = "linux"))]
    assert!(stdout.contains("daemon"));
    for expected in [
        "Coding agent with Mission Control",
        "Usage: magi-code [OPTIONS]",
        "--prompt <PROMPT>",
        "--model <MODEL>",
        "--provider <PROVIDER>",
        "--api-key <API_KEY>",
        "--no-session",
        "--continue",
        "--resume <SESSION_ID>",
        "--version",
        "/fast [on|off|status]",
        "--update",
        "/update",
    ] {
        assert!(
            stdout.contains(expected),
            "missing {expected:?} in help output"
        );
    }
    for removed in [
        "--app",
        "--tui-experimental",
        "--dump-prompt",
        "--print",
        "--tui",
        "--color",
        "[PROMPT]...",
    ] {
        assert!(
            !stdout.contains(removed),
            "legacy option in help: {removed}"
        );
    }
}

#[test]
fn update_maintenance_rejects_uninstalled_binary_before_tty_or_runtime_initialization() {
    let temp = tempfile::tempdir().unwrap();
    let home = temp.path().join("must-not-be-created");
    let output = Command::new(env!("CARGO_BIN_EXE_magi-code"))
        .arg("--update")
        .env("MC_HOME", &home)
        .env("PATH", "")
        .current_dir(temp.path())
        .stdin(Stdio::null())
        .output()
        .unwrap();
    assert_eq!(output.status.code(), Some(1));
    let error = String::from_utf8_lossy(&output.stderr);
    assert!(error.contains("not a Cargo installation"), "{error}");
    assert!(!error.contains("TTY"));
    assert!(output.stdout.is_empty());
    assert!(!home.exists());
}

#[test]
fn removed_service_launch_fails_before_state_setup() {
    let temp = tempfile::tempdir().unwrap();
    let mc_home = temp.path().join("mc-home");
    let mut first_error = None;
    for extra in [vec![], vec!["--prompt", "hello"], vec!["--model", "unused"]] {
        let output = Command::new(env!("CARGO_BIN_EXE_magi-code"))
            .env_clear()
            .env("MC_HOME", &mc_home)
            .args(["--app", "service"])
            .args(extra)
            .output()
            .unwrap();
        assert_eq!(output.status.code(), Some(2));
        assert!(output.stdout.is_empty());
        assert!(!mc_home.exists());
        let error = String::from_utf8(output.stderr).unwrap();
        assert!(error.contains("wire v1 stdio) has been removed"), "{error}");
        assert!(error.contains("magi-code daemon start"), "{error}");
        assert!(error.contains("wire v2"), "{error}");
        if let Some(expected) = &first_error {
            assert_eq!(&error, expected);
        } else {
            first_error = Some(error);
        }
    }
    fs::write(&mc_home, "unchanged").unwrap();
    let output = Command::new(env!("CARGO_BIN_EXE_magi-code"))
        .env_clear()
        .env("MC_HOME", &mc_home)
        .args(["--app", "service"])
        .output()
        .unwrap();
    assert_eq!(output.status.code(), Some(2));
    assert!(output.stdout.is_empty());
    assert_eq!(
        String::from_utf8(output.stderr).unwrap(),
        first_error.unwrap()
    );
    assert_eq!(fs::read_to_string(mc_home).unwrap(), "unchanged");
}

#[test]
fn legacy_launch_arguments_fail_before_state_setup() {
    for args in [
        vec!["--tui-experimental"],
        vec!["--dump-prompt"],
        vec!["--print"],
        vec!["--tui"],
        vec!["--color", "always"],
        vec!["hello"],
    ] {
        let temp = tempfile::tempdir().unwrap();
        let mc_home = temp.path().join("mc-home");
        let output = Command::new(env!("CARGO_BIN_EXE_magi-code"))
            .env_clear()
            .env("MC_HOME", &mc_home)
            .args(&args)
            .output()
            .unwrap();
        assert_eq!(output.status.code(), Some(2), "{args:?}");
        assert!(output.stdout.is_empty());
        assert!(!mc_home.exists());
        if args[0].starts_with("--") {
            assert!(String::from_utf8_lossy(&output.stderr).contains("unexpected argument"));
        }
    }
}

#[test]
fn default_launch_requires_terminal_before_state_setup() {
    for args in [
        vec![],
        vec!["--prompt", "hello"],
        vec!["--continue"],
        vec!["--resume", "existing"],
    ] {
        let temp = tempfile::tempdir().unwrap();
        let mc_home = temp.path().join("mc-home");
        let output = Command::new(env!("CARGO_BIN_EXE_magi-code"))
            .env_clear()
            .env("MC_HOME", &mc_home)
            .args(args)
            .output()
            .unwrap();
        assert_eq!(output.status.code(), Some(2));
        assert!(output.stdout.is_empty());
        assert!(!mc_home.exists());
        let stderr = String::from_utf8(output.stderr).unwrap();
        assert!(
            stderr.contains("Mission Control requires both stdin and stdout to be TTYs"),
            "{stderr}"
        );
        assert!(stderr.contains("magi-code daemon start"));
    }
}

#[test]
fn version_flag_prints_package_version() {
    let output = Command::new(env!("CARGO_BIN_EXE_magi-code"))
        .arg("--version")
        .output()
        .unwrap();
    assert!(output.status.success());
    assert!(output.stderr.is_empty());
    assert_eq!(
        String::from_utf8(output.stdout).unwrap().trim(),
        format!("magi-code {}", env!("CARGO_PKG_VERSION"))
    );
}

#[test]
fn theme_with_subcommand_exits_with_usage_before_subcommand_work() {
    let temp = tempfile::tempdir().unwrap();
    let mc_home = temp.path().join("mc-home");
    let output = Command::new(env!("CARGO_BIN_EXE_magi-code"))
        .env_clear()
        .env("MC_HOME", &mc_home)
        .args(["--theme", "missing-theme", "mcp", "list"])
        .output()
        .unwrap();
    assert_eq!(output.status.code(), Some(2));
    assert!(output.stdout.is_empty());
    assert!(!mc_home.exists());
    assert!(
        String::from_utf8_lossy(&output.stderr)
            .contains("subcommands cannot be combined with --theme")
    );
}

#[test]
fn subcommand_output_is_ansi_free() {
    let temp = tempfile::tempdir().unwrap();
    let mc_home = temp.path().join("mc-home");
    fs::create_dir_all(&mc_home).unwrap();
    fs::write(mc_home.join("settings.json"), "{}").unwrap();
    let output = Command::new(env!("CARGO_BIN_EXE_magi-code"))
        .env_clear()
        .env("MC_HOME", &mc_home)
        .args(["mcp", "list"])
        .output()
        .unwrap();
    assert!(output.status.success());
    assert!(!output.stdout.contains(&0x1b));
    assert!(!output.stderr.contains(&0x1b));
    assert!(output.stdout.starts_with(b"MCP servers\n"));
}

#[test]
fn mcp_diagnostics_list_and_test_use_mock_server_without_provider_auth() {
    let temp = tempfile::TempDir::new().expect("tempdir");
    let mc_home = temp.path().join("mc-home");
    fs::create_dir_all(&mc_home).expect("create mc home");
    let mock = format!(
        "{}/tests/fixtures/mcp/mock_stdio_server.sh",
        env!("CARGO_MANIFEST_DIR")
    );
    let servers = serde_json::json!({"mcpServers": {
        "mock": {"type": "stdio", "command": "sh", "args": [mock], "env": {}, "timeout": 2},
        "off": {"type": "stdio", "command": "sh", "args": ["unused"]}
    }});
    let source = mc_home.join(".mcp.json");
    fs::write(&source, serde_json::to_string_pretty(&servers).unwrap()).unwrap();
    let source = source.canonicalize().unwrap();
    let settings = serde_json::json!({"schema_version": 2, "capabilities": {"mcp_approvals": {
        source.to_str().unwrap(): {"mock": true}
    }}});
    fs::write(
        mc_home.join("settings.json"),
        serde_json::to_string_pretty(&settings).unwrap(),
    )
    .unwrap();
    let list = Command::new(env!("CARGO_BIN_EXE_magi-code"))
        .current_dir(temp.path())
        .env_clear()
        .env("MC_HOME", &mc_home)
        .env("PATH", std::env::var_os("PATH").unwrap_or_default())
        .args(["mcp", "list"])
        .output()
        .unwrap();
    assert!(list.status.success());
    let stdout = String::from_utf8(list.stdout).unwrap();
    assert!(
        stdout.contains("mock (stdio): connected (2 tools)"),
        "{stdout}"
    );
    assert!(stdout.contains("off (stdio): disabled"), "{stdout}");
    assert!(list.stderr.is_empty());
    let test = Command::new(env!("CARGO_BIN_EXE_magi-code"))
        .current_dir(temp.path())
        .env_clear()
        .env("MC_HOME", &mc_home)
        .env("PATH", std::env::var_os("PATH").unwrap_or_default())
        .args(["mcp", "test", "mock"])
        .output()
        .unwrap();
    assert!(test.status.success());
    let stdout = String::from_utf8(test.stdout).unwrap();
    assert!(stdout.contains("server: mock-mcp"), "{stdout}");
    assert!(stdout.contains("- echo: Echo input text"), "{stdout}");
}

#[test]
fn mcp_test_nonexistent_fails_cleanly() {
    let temp = tempfile::tempdir().unwrap();
    let mc_home = temp.path().join("mc-home");
    fs::create_dir_all(&mc_home).unwrap();
    fs::write(mc_home.join("settings.json"), "{}").unwrap();
    let output = Command::new(env!("CARGO_BIN_EXE_magi-code"))
        .current_dir(temp.path())
        .env_clear()
        .env("MC_HOME", &mc_home)
        .args(["mcp", "test", "nonexistent"])
        .output()
        .unwrap();
    assert!(!output.status.success());
    assert!(String::from_utf8_lossy(&output.stderr).contains("nonexistent"));
}
