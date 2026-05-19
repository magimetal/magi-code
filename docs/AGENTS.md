<!--THIS IS A GENERATED FILE - DO NOT MODIFY DIRECTLY, FOR MANUAL ADJUSTMENTS UPDATE `AGENTS_CUSTOM.MD`-->
# docs KNOWLEDGE BASE

## OVERVIEW
Governance memory. PRDs define product scope, ADRs record technical decisions, RFCs hold design narrative, and plans are historical execution aids. Current indexes: PRD through 0017, ADR through 0012.

## STRUCTURE
```text
docs/
├── prd/    # product requirements, lifecycle policy, status index
├── adr/    # accepted/superseded architecture decisions and index
├── rfc/    # implementation-oriented design notes
└── plans/  # historical plans; verify before trusting
```

## WHERE TO LOOK
| Task | Location | Notes |
|------|----------|-------|
| PRD policy/index | `docs/prd/README.md` | Trigger rubric, lifecycle, status table. |
| Feature scope | `docs/prd/NNNN-*.md` | Acceptance criteria before feature behavior changes. |
| ADR policy/index | `docs/adr/README.md` | Trigger rubric, lifecycle, accepted/superseded state. |
| Architecture rationale | `docs/adr/NNNN-*.md` | Why/tradeoffs/reversals. |
| Design narrative | `docs/rfc/README.md`, `docs/rfc/0001-magi-code-mvp-architecture.md` | Implemented historical architecture. |
| Execution history | `docs/plans/*.md` | Sequencing evidence only; source/README/tests win. |

## CONVENTIONS
- Number governance docs as `NNNN-short-slug.md`; templates use `0000-template.md`.
- PRDs start `Draft`, become `Active` when implementation begins, and `Completed` only after acceptance criteria ship.
- ADRs are `Accepted` on creation; material reversals require a new ADR and old status `Superseded by ADR-XXXX`.
- Status changes require document body and README index row to agree.
- Cross-link PRDs and ADRs when product scope and architecture decision cover the same work.
- Mission Control spans PRD-0004 through PRD-0015 and ADR-0007/0009/0010/0011; read newest matching doc first.
- OpenAI Codex OAuth/model behavior spans PRD-0015 through PRD-0017 and ADR-0006/0011/0012.

## ANTI-PATTERNS
- Do not duplicate root source/build/provider/TUI rules here; this file is governance-only.
- Do not change PRD, ADR, or RFC status without updating the corresponding README index.
- Do not treat `docs/plans` as proof of shipped behavior without source, README, and PRD/ADR index support.
- Do not hide durable requirements, acceptance criteria, or architecture reversals only in plans.
- Do not add real API keys, OAuth tokens, refresh tokens, account ids, or credential output to examples.
