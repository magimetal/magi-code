#!/usr/bin/env sh
# Build-script and proc-macro dependency inventory for the locked graph.
# cargo-deny 0.19.8 has no native lint for build-time code (build scripts, proc-macros,
# native-link crates); see docs/supply-chain/build-proc-macro-inventory.md and ADR-0036.
# Run from repo root. CI runs this in the rust job so build-time dep drift is visible.
set -eu
# Proc-macro dependencies are included by default; Cargo only supports excluding
# them (`no-proc-macro`), not selecting them as an edge kind.
cargo tree --locked -e normal,build
