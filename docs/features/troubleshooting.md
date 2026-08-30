# Troubleshooting

[Feature docs index](README.md) · [Repository README](../../README.md)

## Purpose

Diagnose common launch, authentication, provider, session, context, and skill problems.

## Details

### Build or launch problems

- `cargo: command not found`: install Rust from <https://rustup.rs/> and restart your shell.
- `magi-code: command not found`: run through Cargo, install with `cargo install --path . --locked`, or add `~/.cargo/bin` to `PATH`.
- Alias runs in the wrong project: use `--manifest-path /absolute/path/to/magi-code/Cargo.toml` in the alias and keep the trailing `--` before CLI flags.
- `rg: command not found`: no external search binary is required; `grep` and `ffgrep` use the native bounded engine.

### Auth and provider problems

- `missing auth for provider 'openai-codex'`: run `/login openai-codex` or add provider-keyed OAuth credentials under `~/.magi-code/auth.json`.
- `missing ChatGPT account id`: add `accountId` to the `openai-codex` auth record or use an access token that carries the account id claim.
- `provider 'openai-codex' requires provider-keyed OAuth auth`: do not use `--api-key` or `MC_API_KEY` for Codex OAuth.
- `missing auth for provider 'openai'`: configure `openai` as a custom provider first, or select `openai-codex` after `/login openai-codex`.
- `401`/`403` from Codex backend: token may be expired, scoped incorrectly, or from a mismatched account. Re-run `/login openai-codex`; do not paste tokens into logs.
- Wrong provider selected: check `--provider`, `MC_PROVIDER`, and `~/.magi-code/settings.json` in precedence order.
- Retired `claude-code` selection: stale selections fail; use `anthropic/<model>` and an Anthropic API key from `ANTHROPIC_API_KEY` or provider-keyed `anthropic` API-key auth. No model/auth migration occurs, and Claude Code OAuth/subscription credentials are not reused.

### Session, context, and skill problems

- Resume fails: verify the session id exists under `~/.magi-code/sessions`.

- Broad session permissions on Unix: run `magi-code sessions repair-permissions --dry-run` to inspect eligibility, then run command interactively or with `--yes`. It resolves `MC_HOME`, repairs only validated existing legacy layout, never recurses or follows links, and fails closed on unsafe layouts; inspect those manually. Default confirmation requires TTYs.
- Broken skills: validate each `SKILL.md` is readable and located under a supported skill root.
- Unexpected instructions: check both `~/.magi-code/AGENTS.md` and `AGENTS.md` in the directory where you launched `magi-code`.

---

[Back to feature docs](README.md) · [Back to repository README](../../README.md)
