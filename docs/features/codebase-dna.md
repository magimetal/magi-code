# Codebase DNA fingerprint

[Feature docs index](README.md) · [Repository README](../../README.md)

## Purpose

Generate a deterministic DNA fingerprint and ASCII-art double-helix visualization of a codebase's language distribution, file structure, and scale.

## Details

```sh
magi-code dna                       # analyze current directory
magi-code dna --path repos/ratatui  # analyze a specific path
```

### What it computes

The `dna` subcommand walks the target directory (respecting `.gitignore`) and collects:

| Metric | Description |
| --- | --- |
| Fingerprint | Deterministic FNV-1a hash of relative file paths, sizes, and language distribution. Same codebase snapshot always produces the same 16-character hex fingerprint. |
| Files | Total count of non-ignored files, capped at 50,000. |
| Lines | Total non-blank lines across all files. |
| Size | Aggregate file size in human-readable units. |
| Max depth | Deepest directory nesting level found. |
| Languages | Number of distinct languages detected. |

### Supported languages

Rust, TypeScript, TSX, JavaScript, Python, Go, Markdown, JSON, YAML, TOML, Shell, HTML, CSS, C, C++, Java, and Other (catch-all for unrecognized extensions).

### DNA helix rendering

The double-helix encodes language distribution as rungs:

- Each language gets rungs proportional to its file share (minimum one rung per language).
- The gap between strands oscillates sinusoidally to simulate 3D twist.
- Bracket characters `[ ]` and `{ }` flip every half-turn to show strand crossover.
- Outer markers `│` and `·` represent the sugar-phosphate backbone fading in and out.
- Each rung is labeled with the language's single-character code.

Legend markers appear at strand start, half-turn, and full-turn positions.

### Language distribution table

Below the helix, a ranked table shows each language with file count, line count, and a proportional bar chart normalized to the most-represented language.

### Example output

```text
┌─────────────────────────────────────────────┐
│  MAGI-CODE CODEBASE DNA
├─────────────────────────────────────────────┤
│  Fingerprint: d89b359ed30f73d1
│  Files: 3446     Lines: 985235    Size: 83.1 MB
│  Max depth: 9     Languages: 14
└─────────────────────────────────────────────┘

  │[r────r]│   ← strand start
  │[r──────r]│
  │[r───────r]│
  ·[r───────r]·
  │{r───────r}│
  │{r──────r}│
  ...

  LANGUAGE DISTRIBUTION
  ───────────────────────────────────────────
  r Rust          990 files   430189 lines  ████████████████········
  m Markdown      553 files    84931 lines  █████████···············
  ...
```

### Determinism

The fingerprint is content-addressable: adding, removing, or modifying files changes file sizes and paths in the hash input, producing a new fingerprint. The helix shape shifts when language proportions change. Two identical directory snapshots produce identical output.

### Limits

- Hidden files are included by default; `.gitignore` and `.git/info/exclude` rules are respected.
- Binary files contribute to file counts and sizes but contribute zero non-blank lines.
- File scan is capped at 50,000 entries to bound runtime on large monorepos.
