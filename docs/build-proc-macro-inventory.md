# Build-script / proc-macro dependency inventory

cargo-deny 0.19.8 has no native lint for build-time code (build scripts, proc-macros, native-link crates); see [archived ADR-0036](archive/adr/0036-add-cargo-deny-supply-chain-ci-gate.md). This inventory keeps that surface visible and reproducible.

## Regenerate

```sh
sh scripts/build-deps-inventory.sh
```

[Release verification](release.md#2-verify-once) runs this script so drift appears before publication. Review the output when adding dependencies that compile code at build time (derive macros, `build.rs` crates, native build chains like aws-lc-sys/ring, phf_macros, cssparser-macros).
