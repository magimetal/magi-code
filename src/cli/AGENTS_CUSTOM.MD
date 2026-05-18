# src/cli Boundary Guidance

- CLI owns Clap/env/settings/auth/session mode selection and routes into print, shell, or TUI execution. Runtime provider/session/tool semantics stay in their source modules.
- Recoverable user configuration and auth problems should return actionable diagnostics, not panics.
- Keep `run_from_env()` binary behavior stable; the shipped `magi-code` binary enters through the library crate.
- User-visible flags, slash-command behavior, auth flow changes, and limitations need README and foundation-test coverage.
- Do not move shell command execution, provider transport, session persistence, or TUI worker semantics into CLI helpers as part of cleanup.
