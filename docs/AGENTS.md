<!--THIS IS A GENERATED FILE - DO NOT MODIFY DIRECTLY, FOR MANUAL ADJUSTMENTS UPDATE `../AGENTS_CUSTOM.MD`-->
# docs KNOWLEDGE BASE

## OVERVIEW
Governance docs and shipped user docs. PRD=scope, ADR=decision, RFC=design narrative, features=user behavior, plans=history.

## STRUCTURE
```text
docs/
├── prd/       # product requirements, statuses, README index
├── adr/       # architecture decisions, statuses, README index
├── rfc/       # design narratives and RFC index
├── features/  # user-facing behavior docs
└── plans/     # historical sequencing; non-authoritative
```

## WHERE TO LOOK
| Doc type | Directory | Use |
|----------|-----------|-----|
| PRD | `prd/` | Product scope, acceptance criteria, lifecycle state. |
| ADR | `adr/` | Architecture choice, tradeoffs, supersession trail. |
| RFC | `rfc/` | Longer design narrative before/around implementation. |
| Feature doc | `features/` | Shipped CLI, auth, settings, TUI, tools, sessions, prompts, limits. |
| Plan | `plans/` | Execution history only; verify against source, README, tests. |

## CONVENTIONS
- Keep PRD README index synchronized with every PRD status change.
- Keep ADR README index synchronized with every ADR status change.
- Cross-link PRD and ADR when product scope drives architecture decision.
- Update README/features when shipped flags, slash commands, settings, auth, TUI, tools, sessions, prompts, or limits change.
- Prefer current source, root README, and tests over stale design text.
- Keep examples secret-free. Use placeholders, never live credentials.

## ANTI-PATTERNS
- Do not treat `docs/plans` as shipped truth.
- Do not bury active requirements only in plans.
- Do not change PRD/ADR/RFC status without matching index update.
- Do not document flags, settings, auth flows, or tool limits without verifying shipped behavior.
- Do not include API keys, OAuth tokens, refresh tokens, account ids, auth codes, bearer headers, or credential dumps.
