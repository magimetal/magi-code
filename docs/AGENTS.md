# Documentation agent guide

Feature contracts, product requirements, architecture decisions, and historical plans have different authority here.

## Where to look

| Need | Location |
| --- | --- |
| Detailed shipped behavior and troubleshooting | `features/README.md` and linked contracts |
| Product scope and acceptance criteria | `prd/README.md`, `prd/0000-template.md` |
| Architectural decisions and rationale | `adr/README.md`, `adr/0000-template.md` |
| Prior investigations and implementation plans | `plans/`, `rfc/` |
| Release gates | `release.md` |
| Historical benchmarks, acceptance evidence and release records | `archive/index.md` |
| Dependency/build inventory notes | `supply-chain/build-proc-macro-inventory.md` |

## Local conventions

- Use current source and tests to resolve disagreements. Historical plans and RFCs explain intent, not proof that behavior shipped.
- The repository README is an overview; detailed behavior, examples, and troubleshooting belong in the matching feature contract. Keep both consistent when visible behavior changes.
- PRDs and ADRs use `NNNN-short-slug.md`, their local templates, and synchronized README indexes. Check full filenames: retained duplicate numeric prefixes are not permission to merge records.
- PRDs begin as `Draft`, then `Active`; shipped work becomes `Completed`. Narrowing the same intent updates Revision History; materially changed scope gets a new PRD and a supersession note.
- ADRs begin as `Accepted`, not `Proposed`. Material decision changes get a new ADR; deprecation needs a date and reason in Status History.
- Preserve superseded records and cross-link replacements rather than rewriting old decisions as current policy. Keep record status/history and index rows aligned.
- Treat old `~/.mc`, provider, MCP, and effects descriptions as historical until current source confirms them; current configuration uses `MC_HOME` and `~/.magi-code`.
- Follow release and inventory instructions at their source documents rather than copying commands into additional guides where they can drift.
