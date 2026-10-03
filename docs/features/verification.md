# Verification

Repository retains only co-located benchmark/profiling workloads and support they use. No unit, integration, doctest or correctness-test suites. Do not add tests or test CI.

## Local checks

```sh
cargo fmt --check
cargo check --locked
cargo clippy --locked --all-targets --all-features -- -D warnings
git diff --check
```

These checks establish formatting and compilation, not runtime correctness. Review changed behavior and perform relevant manual checks with isolated settings and synthetic data. Do not require live credentials for ordinary checks.

## CI

[CI](../../.github/workflows/ci.yml) checks formatting, debug/release compilation, strict Clippy, dependencies and build/proc-macro inventory. Pull requests also check public Rust API compatibility against their base branch with `cargo semver-checks`. No automated test jobs or test-health artifacts.

New public exports require intended external use. Preserve runtime interfaces while removing test-only adapters.

## Performance measurements

[Profiling benchmarks](profiling-benchmarks.md) lists retained workloads and exact manual commands. Workloads use Rust's test runner but remain ignored, opt-in performance measurements. Their assertions validate measurement inputs; they do not provide correctness coverage.
