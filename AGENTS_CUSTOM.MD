# Root Agent Guidance Customizations

- The crate builds and ships one CLI binary: `magi-code` via `src/bin/magi-code.rs`.
- Do not describe `mc` as an in-repo binary or recommend running Cargo against an `mc` bin target; users who want `mc` may define an external shell alias to `magi-code`.
- Keep generated AGENTS guidance aligned with `Cargo.toml` and README when binary targets or user-facing commands change.
