# Installation and updates

[Feature docs index](README.md) · [Repository README](../../README.md)

## Install and start

You need [Rust 1.88.0+ with Cargo](https://rustup.rs/), network access for live provider calls, and a configured provider. Built-in content search does not require ripgrep; `ffgrep` remains an alias for `grep`.

```sh
rustc --version
cargo --version
cargo install magi-code --locked
```

This installs the latest published version. To select the README's release explicitly:

```sh
cargo install magi-code --version 0.74.2 --locked
```

Make sure Cargo's bin directory is on `PATH`, then launch from the repository you want to work in:

```sh
export PATH="$HOME/.cargo/bin:$PATH"
cd /path/to/your/repository
magi-code
```

Connect a provider in the interactive shell or Mission Control:

```text
/login
/login openai-codex
```

Use ChatGPT/Codex OAuth, an Anthropic API key, or a configured OpenAI-compatible provider. See [Provider authentication](provider-authentication.md).

```sh
magi-code --print "Summarize this repository."
magi-code --tui
```

A trailing prompt without `--print` uses the same one-shot print path:

```sh
magi-code "Summarize the current directory."
```

## Update manually

Choose a published version and reinstall it:

```sh
cargo install magi-code --version X.Y.Z --locked --force
```

Publication and updates are manual. There is no self-update command. Cargo uses its own authentication; magi-code neither accesses Cargo credentials nor uses provider credentials for installation.

## Build or install from source

```sh
git clone https://github.com/magimetal/magi-code.git
cd magi-code
cargo build
cargo run --bin magi-code -- --help
cargo run --bin magi-code --
cargo run --bin magi-code -- --print "Find the main entrypoints."
cargo run --bin magi-code -- --tui
```

Run a built binary or install the checkout:

```sh
./target/debug/magi-code
cargo build --release
./target/release/magi-code
cargo install --path . --locked
```

### Install from a GitHub tag

Tags are release references and a source-install fallback:

```sh
cargo install --git ssh://git@github.com/magimetal/magi-code.git --tag vX.Y.Z --locked magi-code
```

Use `main` only for a moving development snapshot, not a normal release install:

```sh
cargo install --git ssh://git@github.com/magimetal/magi-code.git --branch main --locked --force magi-code
```

## Optional aliases

The crate ships one binary, `magi-code`, not `mc`. Add aliases in your shell if useful:

```sh
alias mc='magi-code'
alias mcp='magi-code --print'
alias mcc='magi-code --continue'
```

To run an uninstalled development checkout from another repository:

```sh
alias magi-code-dev='cargo run --manifest-path /absolute/path/to/magi-code/Cargo.toml --bin magi-code --'
magi-code-dev
magi-code-dev --print "Summarize this repo."
```
