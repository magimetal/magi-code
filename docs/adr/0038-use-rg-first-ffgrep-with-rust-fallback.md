# ADR-0038: Use `rg`-First `ffgrep` with Rust Fallback (Superseded)

- **Status:** Superseded by ADR-0062
- **Date:** 2026-06-14
- **Decision Maker:** Magi Metal
- **Related:** [ADR-0034](0034-accept-deterministic-ffgrep-contract-for-future-fff-backend.md); [ADR-0062](0062-native-bounded-ranked-grep.md); [Tools and safety model](../features/tools-and-safety.md); [FFF benchmarks](../features/fff-benchmarks.md)
- **Supersedes:** ADR-0034

> Historical decision. ADR-0062 defines the current native bounded `grep`/`ffgrep` contract and supersedes this ADR for content-search behavior.

## Context

At acceptance, production `ffgrep` no longer used an FFF content-search backend or a `fff-search` dependency. The then-shipped implementation tried `rg` first and fell back to a bounded Rust regex walker.

`fffind` remains a separate local bounded Rust path-search tool in `src/tools/find.rs`. It discovers cwd-relative file and directory paths and does not read file contents.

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

Chosen: **Supersede ADR-0034 with the shipped `rg`/Rust-only contract**. This remains a historical record; ADR-0062 supersedes it for the current content-search engine.

At the time, `ffgrep` used `rg` first and a bounded Rust regex walker when `rg` could not run. There was no `fff-search` dependency, no FFF content-search backend, and no FFF-first `ffgrep` production path.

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
- **Follow-on constraints:** Keep prompt docs and feature docs clear that the current `grep`/`ffgrep` implementation is defined by ADR-0062, while `fffind` remains local Rust path search only.

## Implementation Impact

- **Tools:** This historical implementation boundary used `rg` first with a bounded Rust regex fallback; the current boundary is `src/tools/grep/` under ADR-0062.
- **Path search:** `src/tools/find.rs` remains `fffind` path discovery only.
- **Dependencies:** Do not add `fff-search` for this crash fix path.
- **Documentation:** Provider prompt text, feature docs, README references, and ADR index must not describe current `ffgrep` as FFF-first or FFF-backed.
- **Migration/ops:** No config format, persistence model, or release behavior changes.

## Verification

- **Automated:** `cargo test grep`; `cargo test find`; `cargo clippy --all-targets --all-features -- -D warnings`; targeted `rg` checks for stale FFF-first/`fff-search` claims.
- **Manual:** Compare prompt/docs wording against `src/tools/grep/`, `src/tools/find.rs`, `Cargo.toml`, and `Cargo.lock` before release.

## Notes

ADR-0034 is preserved as superseded history. It is not the current accepted behavior for `ffgrep`.

## Status History

- 2026-06-14: Accepted; supersedes ADR-0034 after production `ffgrep` settled on `rg` first with bounded Rust fallback and no `fff-search` dependency.
- 2026-08-29: Superseded by ADR-0062 when content search moved to the native bounded ranked/raw engine.
