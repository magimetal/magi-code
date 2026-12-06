# Verification

Repository retains only co-located benchmark/profiling workloads and support they use. No unit, integration, doctest or correctness-test suites. Do not add tests or test CI.

## Local checks

```sh
cargo fmt --check
cargo check --locked
cargo clippy --locked --all-targets --all-features -- -D warnings
scripts/check_boundaries.sh
scripts/check_settings_schema.sh
scripts/check_changelog.sh
python3 scripts/build_site_docs.py --check
git diff --check
```

- `clippy.toml` rejects unbounded channel constructors.
- `build.rs` fails when `prompts/skills.md` or `prompts/subagents.md` loses its required placeholder.
- `scripts/check_boundaries.sh` checks import boundaries for `support`, `cancellation` and `config`. It rejects `#[path]` modules, `#[test]` functions that are not `#[ignore]`d, `tests/` and `benches/` directories, and agent guides other than a root `AGENTS.md` of at most 1536 bytes.
- `scripts/check_settings_schema.sh` compares `state/settings.schema.json` with the schema generated from current settings types in an empty temporary `MC_HOME`. `--write` regenerates it.
- `scripts/check_changelog.sh [base]` fails when `src/`, `prompts/`, `build.rs` or `Cargo.toml` changed without a `CHANGELOG.md` change.
- `build_site_docs.py --check` fails when `site/docs` is out of date with `docs/features`.

These checks establish formatting and compilation, not runtime correctness. Review changed behavior and perform relevant manual checks with isolated settings and synthetic data. Do not require live credentials for ordinary checks.

## Release checks

No CI workflows. Release-profile compilation, dependency policy, build/proc-macro inventory and public Rust API compatibility run locally during [release verification](../release.md#2-verify-once). No automated test jobs or test-health artifacts.

The `magi_code` library exposes only `run_from_env()` and `run_from_env_with_exit_code()` for launching the CLI. Settings, context, sessions and provider data are internal implementation details, not supported library interfaces. New public exports require intended external use. Preserve runtime interfaces while removing test-only adapters.

## Performance measurements

[Profiling benchmarks](profiling-benchmarks.md) lists retained workloads and exact manual commands. Workloads use Rust's test runner but remain ignored, opt-in performance measurements. Their assertions validate measurement inputs; they do not provide correctness coverage.
