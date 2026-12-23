# Manual Claude process fixture (Windows)

In a fresh PowerShell at the repo root, use a disposable settings directory and no live credentials:

```powershell
cargo build --locked --bin magi-code
cargo build --manifest-path scripts/fixtures/fake_claude/Cargo.toml
$env:MC_HOME = Join-Path $env:TEMP ([guid]::NewGuid())
$env:PATH = "$(Resolve-Path scripts/fixtures/fake_claude/target/debug);$env:PATH"
Remove-Item Env:CLAUDE_CODE_OAUTH_TOKEN,Env:ANTHROPIC_API_KEY -ErrorAction SilentlyContinue
(Get-Command claude.exe).Source  # verify fake_claude, do not launch it directly
$env:FAKE_CLAUDE_MODE = 'before'
.\target\debug\magi-code.exe
```

Select a Claude subscription model and send a short prompt. Restart magi-code with a new `FAKE_CLAUDE_MODE` for each check:

- `before`: cancel while waiting for output, or let the startup deadline expire.
- `during`: emits a native assistant record and hangs. Cancel or force-close only the test magi-code PID. The fixture does not contact the relay, so no upstream text appears in the UI.
- `exit`: exits leaving a descendant holding both pipes. Expect a missing relay response, not a successful generation.
- `auth-timeout`: the login check hangs until its 10-second timeout.
- `signed-out`: check the login guidance. Other modes return synthetic signed-in auth status and leave a descendant for probe cleanup.

In a second PowerShell, compare the following before, during and after each case. Expect two fixture processes during a hang and none after cleanup:

```powershell
Get-Process claude -ErrorAction SilentlyContinue | Where-Object Path -like '*fake_claude*' | Select-Object Id,ProcessName
```

Close the test shell to restore PATH. Use the real native install separately for end-to-end streaming, tools and quota checks.
