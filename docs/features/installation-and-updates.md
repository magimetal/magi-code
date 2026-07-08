# Installation and updates

[Feature docs index](README.md) · [Repository README](../../README.md)

## Purpose

Install, run, update, and alias the `magi-code` binary from a source checkout, Cargo install, or GitHub release tag.

## Requirements

- Rust 1.88.0+ toolchain with Cargo: <https://rustup.rs/>
- Network access for live provider calls.
- Credentials for at least one provider:
  - ChatGPT/Codex OAuth for `openai-codex`;
  - or a configured OpenAI-compatible custom provider.
- Content search is in-process; external `rg`/ripgrep is not required for `ffgrep`.

Check your local tools:

```sh
rustc --version
cargo --version
rg --version   # optional
```

## Quick start

```sh
git clone https://github.com/magimetal/magi-code.git
cd magi-code
cargo build
cargo run --bin magi-code -- --help
```

Start an interactive shell through Cargo:

```sh
cargo run --bin magi-code --
```

Authenticate from the interactive shell:

```text
/login openai-codex
```

Run a script-safe one-shot prompt:

```sh
cargo run --bin magi-code -- --print "Summarize this repository."
```

Launch Mission Control:

```sh
cargo run --bin magi-code -- --tui
```

## Install and run

### Run through Cargo

```sh
cargo run --bin magi-code
cargo run --bin magi-code -- --print "Find the main entrypoints."
cargo run --bin magi-code -- --tui
```

A trailing prompt without `--print` uses the same one-shot print path:

```sh
cargo run --bin magi-code -- "Summarize the current directory."
```

### Run a built binary

```sh
cargo build
./target/debug/magi-code

cargo build --release
./target/release/magi-code
```

### Install from this clone

```sh
cargo install --path . --locked
magi-code
```

Make sure Cargo's bin directory is on `PATH`:

```sh
export PATH="$HOME/.cargo/bin:$PATH"
```

### Install from GitHub

Install a release tag when one is available. The authenticated SSH form is recommended for protected distribution:

```sh
cargo install --git ssh://git@github.com/magimetal/magi-code.git --tag vX.Y.Z --locked magi-code
```

Update an installed Cargo binary to the latest stable release with:

```sh
magi-code --update
```

`magi-code --update` discovers newest stable SemVer release tag, resolves that tag through authenticated SSH `git ls-remote`, then installs pinned commit SHA equivalent of:

```sh
cargo install --git ssh://git@github.com/magimetal/magi-code.git --rev <commit-sha> --locked --force magi-code
```

Tag stays user-facing for clarity; install target is immutable commit SHA. Updater subprocess clears inherited environment, then re-adds only Cargo/Git/SSH/toolchain essentials such as `PATH`, `HOME`, `CARGO_HOME`, `RUSTUP_HOME`, `SSH_AUTH_SOCK`, temp, shell/user, and locale values.

If an older installed updater exits with Cargo's multiple binary package ambiguity, run tagged install once with desired release tag, then use `magi-code --update` again for future releases.

SSH authentication is delegated to your existing Git/GitHub SSH setup. Provider credentials such as Codex OAuth tokens, `OPENAI_API_KEY`, `MC_API_KEY`, custom-provider keys, and `--api-key` are not install credentials and are not reused for updates.

The command reinstalls into Cargo's active install root/bin directory for the invoking environment. If you are running a source-checkout binary, or another `magi-code` appears earlier on `PATH`, the next shell invocation may still use that other binary.

For a moving development snapshot:

```sh
cargo install --git ssh://git@github.com/magimetal/magi-code.git --branch main --locked --force magi-code
```

### Recommended aliases

```sh
alias mc='magi-code'
alias mcp='magi-code --print'
alias mcc='magi-code --continue'
```

For a checked-out development copy that you do not want to install:

```sh
alias magi-code-dev='cargo run --manifest-path /absolute/path/to/magi-code/Cargo.toml --bin magi-code --'
```

Use it from any repository:

```sh
magi-code-dev
magi-code-dev --print "Summarize this repo."
```

---

[Back to feature docs](README.md) · [Back to repository README](../../README.md)
