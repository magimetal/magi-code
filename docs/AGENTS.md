<!--THIS IS A GENERATED FILE - DO NOT MODIFY DIRECTLY, FOR MANUAL ADJUSTMENTS UPDATE `AGENTS_CUSTOM.MD`-->
# docs KNOWLEDGE BASE

## OVERVIEW
Governance memory: PRDs define scope, ADRs record decisions, RFCs explain design, and plans are historical execution aids. Current PRD index reaches 0008 for Mission Control `/new`.

## STRUCTURE
```
docs/
├── prd/    # product scope, acceptance criteria, status table; 0001-0008 completed
├── adr/    # accepted architecture decisions and supersession history; 0003 superseded by 0005
├── rfc/    # implementation-oriented design narrative
└── plans/  # historical plans; verify before trusting
```

## WHERE TO LOOK
| Task | Location | Notes |
|------|----------|-------|
| PRD policy and index | `prd/README.md` | Trigger rubric, lifecycle, status table. |
| Product scope | `prd/NNNN-*.md` | Read acceptance criteria before changing feature behavior. |
| ADR policy and index | `adr/README.md` | Trigger rubric, lifecycle, accepted/superseded state. |
| Architecture rationale | `adr/NNNN-*.md` | Use for why, alternatives, reversals, and constraints. |
| Design narrative | `rfc/README.md`, `rfc/0001-magi-code-mvp-architecture.md` | Implemented historical architecture context. |
| Execution history | `plans/*.md` | Sequencing evidence only; source and current docs win. |

## CONVENTIONS
- Numbered governance docs use `NNNN-short-slug.md`; templates use `0000-template.md` where present.
- PRDs start `Draft`, become `Active` when work begins, and become `Completed` only after acceptance criteria ship.
- ADRs are `Accepted` on creation; material reversals require a new ADR and old-status `Superseded by ADR-XXXX`.
- RFC rows carry status plus related PRD/ADR links; keep `rfc/README.md` aligned with RFC files.
- Mission Control feature docs now span PRD-0004 through PRD-0008; read the newest matching PRD first for TUI behavior.
- Status changes require the document body and the matching README index row to agree.
- Cross-link PRDs and ADRs when product scope and architecture decision cover the same work.
- If docs conflict, prefer current source plus README indexes over old plan text.

## ANTI-PATTERNS
- Do not edit root `AGENTS.md` while regenerating this child file.
- Do not duplicate root source/build/provider/TUI rules here; this file is governance-only.
- Do not change PRD, ADR, or RFC status without updating the corresponding README index.
- Do not treat `docs/plans` as proof of shipped behavior without source, README, and PRD/ADR index support.
- Do not hide durable requirements, acceptance criteria, or architecture reversals only in plans.
- Do not add real API keys, OAuth tokens, refresh tokens, account ids, or credential output to examples.
- Do not create symlinks for generated docs unless explicitly requested.
