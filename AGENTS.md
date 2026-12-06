# magi-code agent guide

Rust 2024 coding-agent CLI. One binary, `src/bin/magi-code.rs`; library exports only `run_from_env()` and `run_from_env_with_exit_code()`. Keep everything else private.

## Verify

```bash
cargo fmt --check
cargo check --locked
cargo clippy --locked --all-targets --all-features -- -D warnings
scripts/check_boundaries.sh
scripts/check_settings_schema.sh             # --write regenerates
scripts/check_changelog.sh
python3 scripts/build_site_docs.py --check   # no flag regenerates site/docs
git diff --check
```

Checks prove compilation, not behavior: exercise changed behavior manually with isolated settings and no live credentials.

## Rules checks cannot enforce

- Persist user input before provider work and tool calls before results. Keep cancellation checks around streaming, tools, continuation and completion.
- Retry transport only before semantic progress (parsed text, reasoning, tools, usage or completion).
- Workers own execution; TUI only displays. No blocking work on the UI thread; bound all tool and process work.
- Credentials and raw secrets never reach logs or fixtures. Never bypass MCP approvals, credential protections, hook redaction or session append boundaries.
- JSONL sessions are durable truth. UI state never enters history or provider payloads.
- Exact contracts live in `docs/features/`; `README.md` is overview only.
