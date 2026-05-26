<!--THIS IS A GENERATED FILE - DO NOT MODIFY DIRECTLY, FOR MANUAL ADJUSTMENTS UPDATE `AGENTS_CUSTOM.MD`-->
# docs KNOWLEDGE BASE

## OVERVIEW
Governance memory. PRDs define product scope, ADRs record technical decisions, RFCs hold design narrative, and plans are historical execution aids.

## STRUCTURE
```text
docs/
├── prd/      # product requirements, lifecycle policy, status index through 0041
├── adr/      # accepted/superseded architecture decisions, index through 0023
├── rfc/      # implementation-oriented design notes
├── plans/    # historical execution plans; verify before trusting
└── release.md
```

## WHERE TO LOOK
| Task | Location | Notes |
|------|----------|-------|
| PRD policy/index | `docs/prd/README.md` | Trigger rubric, lifecycle, current status table. |
| Feature scope | `docs/prd/NNNN-*.md` | Acceptance criteria before user-visible behavior changes. |
| ADR policy/index | `docs/adr/README.md` | Trigger rubric, lifecycle, accepted/superseded state. |
| Architecture rationale | `docs/adr/NNNN-*.md` | Why/tradeoffs/reversals. |
| Design narrative | `docs/rfc/README.md`, `docs/rfc/0001-magi-code-mvp-architecture.md` | Historical architecture. |
| Release/update policy | `docs/release.md` | Maintainer release checklist and stable update behavior. |
| Execution history | `docs/plans/*.md` | Sequencing evidence only; source/README/tests win. |

## CONVENTIONS
- Number governance docs as `NNNN-short-slug.md`; templates use `0000-template.md`.
- PRDs start `Draft`, become `Active` when implementation begins, and `Completed` only after acceptance criteria ship.
- ADRs are `Accepted` on creation; material reversals require a new ADR and old status `Superseded by ADR-XXXX`.
- Status changes require document body and README index row to agree.
- Cross-link PRDs and ADRs when product scope and architecture decision cover same work.
- Current completed product surface includes primary agents, tool absolute-path settings, hooks, session titles, self-update, file/skill autocomplete, thinking level, and full structured history replay.

## ANTI-PATTERNS
- Do not duplicate source/build/provider/TUI rules here; this file is governance-only.
- Do not change PRD, ADR, or RFC status without updating corresponding README index.
- Do not treat `docs/plans` as proof of shipped behavior without source, README, and PRD/ADR index support.
- Do not hide durable requirements, acceptance criteria, or architecture reversals only in plans.
- Do not add real API keys, OAuth tokens, refresh tokens, account ids, auth codes, bearer headers, or credential output to examples.
