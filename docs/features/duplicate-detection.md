# Duplicate detection

`cargo-dupes` and `jscpd` are maintainer checks for duplicate code. They overlap but catch different shapes.

- `cargo-dupes`: Rust AST duplicate detector. Finds exact and near duplicate Rust code units with structural similarity.
- `jscpd`: token/text duplicate detector. Scans Rust plus Markdown/JSON/TOML repo docs and config through `.jscpd.json`.

## Install

```sh
cargo install cargo-dupes --locked
npm install -g jscpd
```

## Run

Run from repo root:

```sh
cargo dupes stats
cargo dupes report
cargo dupes check
jscpd --config .jscpd.json .
```

Generated `jscpd` JSON reports go under `target/duplicate-reports/jscpd/`; do not commit generated reports.

## Interpret results

`cargo dupes stats` reports exact groups, near groups, duplicate units, duplicate lines, and duplicate percentages. Exact groups are copy-equivalent AST units. Near groups are structurally similar Rust units over configured `similarity_threshold`.

`cargo dupes report` lists duplicate groups and source spans. Use it to identify refactor targets before changing thresholds or ignore lists.

`cargo dupes check` enforces repo thresholds from `dupes.toml`:

- `max_exact_duplicates`
- `max_near_duplicates`
- `max_exact_percent`
- `max_near_percent`

`jscpd --config .jscpd.json .` prints clone spans and writes JSON summary. Its total percentage is duplicated lines divided by analyzed lines. Markdown code fences may be reported by their fenced language, so console rows can include formats such as `bash` even though config targets Markdown files.

## Cleanup metrics

| Tool | Metric | Before cleanup | After cleanup | Change |
| --- | --- | ---: | ---: | ---: |
| cargo-dupes | Exact groups | 1,753 | 172 | -1,581 |
| cargo-dupes | Exact units | 5,730 | 419 | -5,311 |
| cargo-dupes | Exact lines | 43,877 | 6,224 | -37,653 |
| cargo-dupes | Exact percent | 11.48% | 4.88% | -6.60 pp |
| cargo-dupes | Near groups | 462 | 100 | -362 |
| cargo-dupes | Near units | 1,035 | 217 | -818 |
| cargo-dupes | Near lines | 13,796 | 4,729 | -9,067 |
| cargo-dupes | Near percent | 3.61% | 3.71% | +0.10 pp |
| jscpd | Duplication | 10.00% | 9.08% | -0.92 pp |
| jscpd | Cloned blocks | 1,499 | 1,508 | +9 |
| jscpd | Duplicated lines | 15,586 | 15,553 | -33 |
| jscpd | Duplicated tokens | 119,350 | 120,579 | +1,229 |

After metrics were captured with final repo config. `jscpd` final config scans Rust, Markdown, JSON, and TOML, so cloned block/token counts are not one-to-one with provisional Rust-only baseline.

## Policy

Fix duplicates over ignore. Add excludes or ignore fingerprints only when duplicate code is generated, vendored, or intentionally repeated for safety/readability, and document reason in review. Do not ignore actionable source areas to make thresholds pass.
