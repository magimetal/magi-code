<!--THIS IS A GENERATED FILE - DO NOT MODIFY DIRECTLY, FOR MANUAL ADJUSTMENTS UPDATE `../../../AGENTS_CUSTOM.MD`-->
# NPM CLI KNOWLEDGE BASE

## OVERVIEW
`@ast-grep/cli` is the published npm wrapper for the native `ast-grep` and `sg` CLI binaries.
The package installs an optional platform binary, then links or copies it beside the two bin shims.

## WHERE TO LOOK
| Task | Location | Notes |
|------|----------|-------|
| Package metadata and optional binaries | `package.json` | Keep versions and platform package names aligned. |
| Platform selection and install | `postinstall.js` | Detects OS, CPU, and Linux libc; falls back to local `target/`. |
| CLI bin shims | `ast-grep`, `sg` | Preserve Windows wrapper behavior and signal forwarding. |
| Platform package manifests | `platforms/*/package.json` | Published package `os`, `cpu`, and Linux `libc` selectors. |
| Release assembly | `../.github/workflows/release.yml` | Rust target-to-platform directory mapping and npm publish order. |

## CONVENTIONS
- Supported selectors are Darwin arm64/x64, Linux arm64/x64 glibc, and Windows arm64/ia32/x64 MSVC.
- Linux musl intentionally has no optional package; `detect-libc` returns no selector and local release/debug paths are the fallback.
- `postinstall` prefers the installed optional package, then `../target/release` and `../target/debug`; it creates both `ast-grep` and `sg` names.
- The extensionless shims must remain available on Windows because npm global wrappers execute them through Node.

## ANTI-PATTERNS
- Do not add a platform selector in one manifest or workflow only; update `package.json`, `platforms/*`, postinstall detection, and release mapping together.
- Do not publish binaries under a platform package whose `os`, `cpu`, or `libc` constraints do not match the Rust target.
- Do not assume `--no-optional` installs a native binary; the runtime shim reports that missing dependency clearly.
- Do not hand-edit release versions independently of `xtask`'s version update flow.

## COMMANDS
```bash
npm install
node postinstall.js
npm publish --dry-run
```

## NOTES
Keep the package wrapper thin: CLI behavior belongs to `crates/cli`; this directory owns npm resolution and publication wiring.
