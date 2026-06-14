<!--THIS IS A GENERATED FILE - DO NOT MODIFY DIRECTLY, FOR MANUAL ADJUSTMENTS UPDATE `../AGENTS_CUSTOM.MD`-->
# docs KNOWLEDGE BASE

## OVERVIEW
Governance and shipped user documentation. PRDs define product scope, ADRs record technical decisions, RFCs hold design narrative, feature docs describe user-visible behavior, and plans are historical execution aids.

## STRUCTURE
```text
docs/
├── prd/        # product requirements, lifecycle policy, status index
├── adr/        # accepted/superseded architecture decisions and index
├── rfc/        # design narratives
├── features/   # README-linked user-facing feature docs
├── plans/      # historical sequencing; verify before trusting
└── release.md  # release checklist and update policy
```

## WHERE TO LOOK
| Task | Location | Notes |
|------|----------|-------|
| PRD policy/index | `prd/README.md` | Trigger rubric, lifecycle, status table. |
| Product scope | `prd/NNNN-*.md` | Acceptance criteria before user-visible behavior changes. |
| ADR policy/index | `adr/README.md` | Trigger rubric, lifecycle, accepted/superseded state. |
| Architecture rationale | `adr/NNNN-*.md` | Why/tradeoffs/reversals. |
| User docs | `features/*.md`, root `README.md` | Must match shipped flags, settings, auth, TUI, tools, sessions. |
| Design narrative | `rfc/README.md`, `rfc/*.md` | Historical architecture detail. |
| Release/update | `release.md` | Maintainer release flow and stable update behavior. |
| Execution history | `plans/*.md` | Sequencing evidence only; source/README/tests win. |

## CONVENTIONS
- Number governance docs as `NNNN-short-slug.md`; templates use `0000-template.md`.
- PRD/ADR status changes require document body and README index row agreement.
- Cross-link PRDs and ADRs when product scope and architecture decision cover same work.
- Feature docs and README must change with user-visible CLI flags, slash commands, auth, settings, sessions, tools, prompts, skills, rendering, or limits.
- Keep examples secret-free and reproducible without live credentials unless clearly labeled.

## ANTI-PATTERNS
- Do not treat `docs/plans` as proof of shipped behavior without source, README, and PRD/ADR index support.
- Do not hide durable requirements, acceptance criteria, or architecture reversals only in plans.
- Do not change PRD, ADR, or RFC status without updating matching README index.
- Do not add real API keys, OAuth tokens, refresh tokens, account ids, auth codes, bearer headers, or credential output to examples.
