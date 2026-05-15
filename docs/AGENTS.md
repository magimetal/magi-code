<!--THIS IS A GENERATED FILE - DO NOT MODIFY DIRECTLY, FOR MANUAL ADJUSTMENTS UPDATE `AGENTS_CUSTOM.MD`-->
# docs KNOWLEDGE BASE

## OVERVIEW
Governance and design record. PRDs define product scope, ADRs record architecture decisions, RFCs capture larger design narrative, and plans are execution history.

## STRUCTURE
```
docs/
├── prd/    # product requirements; numbered and indexed
├── adr/    # architecture decisions; numbered and indexed
├── rfc/    # design proposals / architecture narrative
└── plans/  # implementation plans; verify against source
```

## WHERE TO LOOK
| Task | Location | Notes |
|------|----------|-------|
| MVP scope | `prd/0001-magi-code-cli-coding-agent-mvp.md` | Completed product baseline. |
| Streaming/TUI scope | `prd/0002-*` through `prd/0005-*` | Completed follow-up feature slices. |
| Runtime architecture | `rfc/0001-magi-code-mvp-architecture.md` | High-level module/flow rationale. |
| Accepted decisions | `adr/0001-*` through `adr/0007-*` | Rust runtime, `~/.mc`, providers/tools/subagents, context, auth split, TUI. |
| Indexes | `prd/README.md`, `adr/README.md`, `rfc/README.md` | Keep status rows synchronized. |
| Execution plans | `plans/*.md` | Useful sequencing; not guaranteed current truth. |

## CONVENTIONS
- Governance filenames: `NNNN-short-slug.md`.
- PRDs start Draft, move Active on implementation, Completed when acceptance criteria ship.
- ADRs are Accepted on creation; material reversals get a new ADR and supersede the old one.
- Cross-link related PRDs/ADRs/RFCs when scope and decision touch the same work.
- README plus source beats stale plan text.

## ANTI-PATTERNS
- Do not change governance status without updating the matching README index.
- Do not bury durable product requirements only in `docs/plans`.
- Do not add live secrets, account ids, auth output, or real tokens to examples.
- Do not treat plan guardrails as implemented behavior without source verification.

## NOTES
- ADR-0006 controls OpenAI API-key vs Codex OAuth separation.
- ADR-0007 controls opt-in ratatui Mission Control TUI boundaries.
