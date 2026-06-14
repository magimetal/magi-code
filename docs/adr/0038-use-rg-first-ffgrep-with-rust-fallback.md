# ADR-0038: Use `rg`-First `ffgrep` with Rust Fallback

- **Status:** Accepted
- **Date:** 2026-06-14
- **Decision Maker:** Magi Metal
- **Related:** [`src/tools/grep.rs`](../../src/tools/grep.rs); [`src/tools/fff.rs`](../../src/tools/fff.rs); [Tools and safety model](../features/tools-and-safety.md); [FFF benchmarks](../features/fff-benchmarks.md)
- **Supersedes:** ADR-0034

## Context

Production `ffgrep` no longer uses an FFF content-search backend or a `fff-search` dependency. The shipped implementation in `src/tools/grep.rs` tries `rg` first and falls back to a bounded Rust regex walker when `rg` is unavailable or cannot run.

`fffind` remains a separate local bounded Rust path-search tool in `src/tools/fff.rs`. It discovers cwd-relative file and directory paths and does not read file contents.

ADR-0034 accepted a deterministic contract for a future FFF-backed `ffgrep` path. That backend was removed, so keeping ADR-0034 as the active decision would make prompts, feature docs, and governance contradict the live implementation.

## Decision Drivers

- Keep provider-visible tool docs aligned with shipped code.
- Preserve the existing `ffgrep` name, schema, bounded output, cwd-relative paths, and metadata.
- Avoid a production dependency on `fff-search` or an in-process FFF content-search adapter.
- Keep `fffind` path discovery separate from `ffgrep` content search.
- Keep fallback behavior simple and credential-free.

## Options Considered

### Option A: Keep ADR-0034 active and document FFF-first `ffgrep`

- Pros: Preserves previous architectural intent.
- Cons: Contradicts shipped code, lockfile/dependency state, prompt text, and feature docs.

### Option B: Supersede ADR-0034 with the shipped `rg`/Rust-only contract

- Pros: Governance matches live behavior; no stale dependency/backend claim; prompt and user docs stay truthful.
- Cons: Removes the previously accepted FFF-first content-search path from active architecture.

### Option C: Reintroduce an FFF content-search backend

- Pros: Restores ADR-0034 direction.
- Cons: Adds dependency/backend risk and reverses the crash fix; outside current objective.

## Decision

Chosen: **Supersede ADR-0034 with the shipped `rg`/Rust-only contract**.

`ffgrep` uses `rg` first. If `rg` cannot spawn or run, `ffgrep` uses the bounded Rust regex walker. There is no `fff-search` dependency, no FFF content-search backend, and no FFF-first `ffgrep` production path.

Accepted contract:

- Output content remains newline-separated visible result lines in `path:line:content` form.
- `path` remains cwd-relative, slash-normalized, and scoped under runtime cwd when results are under cwd.
- `limit` remains a hard visible-line cap applied after context expansion.
- `context` may add before/after visible lines.
- Result ordering follows the active backend (`rg` or Rust fallback) and is not stable API across backends.
- Metadata continues to report `engine`, safe counts where available, truncation, and safe diagnostics without matched content or absolute path leaks.
- `fffind` remains a separate path-discovery tool and does not become `ffgrep` content search.

## Consequences

- **Positive:** Docs, prompts, ADR index, Cargo dependency state, and live code agree.
- **Positive:** Crash-prone FFF content-search adapter path stays removed.
- **Positive:** `ffgrep` fallback behavior remains available without adding dependencies.
- **Negative:** Any future FFF content-search backend needs a new ADR and fresh verification instead of relying on ADR-0034.
- **Follow-on constraints:** Keep prompt docs and feature docs clear that `ffgrep` is `rg` first with bounded Rust fallback, while `fffind` is local Rust path search only.

## Implementation Impact

- **Tools:** `src/tools/grep.rs` remains the `ffgrep` implementation boundary: `rg` first, bounded Rust regex fallback.
- **Path search:** `src/tools/fff.rs` remains `fffind` path discovery only.
- **Dependencies:** Do not add `fff-search` for this crash fix path.
- **Documentation:** Provider prompt text, feature docs, README references, and ADR index must not describe current `ffgrep` as FFF-first or FFF-backed.
- **Migration/ops:** No config format, persistence model, or release behavior changes.

## Verification

- **Automated:** `cargo test ffgrep`; `cargo test fffind`; `cargo clippy --all-targets --all-features -- -D warnings`; targeted `rg` checks for stale FFF-first/`fff-search` claims.
- **Manual:** Compare prompt/docs wording against `src/tools/grep.rs`, `src/tools/fff.rs`, `Cargo.toml`, and `Cargo.lock` before release.

## Notes

ADR-0034 is preserved as superseded history. It is not the current accepted behavior for `ffgrep`.

## Status History

- 2026-06-14: Accepted; supersedes ADR-0034 after production `ffgrep` settled on `rg` first with bounded Rust fallback and no `fff-search` dependency.
