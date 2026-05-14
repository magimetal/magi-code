<!--THIS IS A GENERATED FILE - DO NOT MODIFY DIRECTLY, FOR MANUAL ADJUSTMENTS UPDATE `AGENTS_CUSTOM.MD`-->
# docs KNOWLEDGE BASE

## OVERVIEW
Project governance and design history: PRDs define product scope, ADRs record accepted architecture decisions, RFCs capture broader design proposals, and plans are execution artifacts.

## STRUCTURE
```
docs/
├── prd/    # product requirements, numbered and indexed
├── adr/    # architecture decisions, numbered and indexed
├── rfc/    # design proposals and architecture narrative
└── plans/  # implementation plans; not governance status records
```

## WHERE TO LOOK
| Task | Location | Notes |
|------|----------|-------|
| MVP scope | `prd/0001-magi-code-cli-coding-agent-mvp.md` | Product baseline; marked complete in README context. |
| Runtime architecture | `rfc/0001-magi-code-mvp-architecture.md` | High-level module/flow rationale. |
| Accepted decisions | `adr/0001-*` through `adr/0006-*` | Rust runtime, `~/.mc`, providers/tools/subagents, context, auth split. |
| Doc indexes | `prd/README.md`, `adr/README.md`, `rfc/README.md` | Keep tables synchronized with document status. |
| Execution details | `plans/*.md` | Historical implementation sequencing, not always current truth. |

## CONVENTIONS
- Number governance docs with four digits and a slug: `0006-example-title.md`.
- Keep ADR/PRD indexes current when changing statuses or adding documents.
- Cross-link related PRDs, ADRs, and RFCs when one decision implements or constrains another.
- Treat README plus source as current behavior when plans disagree.

## ANTI-PATTERNS
- Do not edit governance status without updating the matching index table.
- Do not put new production requirements only in `docs/plans`; promote durable scope into PRD/ADR/RFC.
- Do not use live secrets in examples; placeholders only.

## NOTES
- `docs/plans/magi-code-mvp-implementation-plan.md` is large historical context; verify against source before following it.
- ADR-0006 is the key reference for OpenAI API-key vs Codex OAuth separation.
