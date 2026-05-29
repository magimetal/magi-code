use std::process::Command;

#[test]
fn help_lists_stable_cli_modes_and_session_flags() {
    let output = Command::new(env!("CARGO_BIN_EXE_magi-code"))
        .arg("--help")
        .output()
        .expect("failed to run magi-code --help");

    assert!(output.status.success(), "status: {}", output.status);
    assert!(
        output.stderr.is_empty(),
        "stderr should be empty for --help: {}",
        String::from_utf8_lossy(&output.stderr)
    );

    let stdout = String::from_utf8(output.stdout).expect("help output should be utf-8");
    for expected in [
        "Local CLI coding agent MVP foundation",
        "Usage: magi-code [OPTIONS] [PROMPT]...",
        "--update",
        "--print",
        "--tui",
        "--model <MODEL>",
        "--provider <PROVIDER>",
        "--api-key <API_KEY>",
        "--no-session",
        "--continue",
        "--resume <SESSION_ID>",
    ] {
        assert!(
            stdout.contains(expected),
            "missing {expected:?} in help output"
        );
    }
}
