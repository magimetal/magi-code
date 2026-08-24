<!--THIS IS A GENERATED FILE - DO NOT MODIFY DIRECTLY, FOR MANUAL ADJUSTMENTS UPDATE `../AGENTS_CUSTOM.MD`-->
# docs KNOWLEDGE BASE

## OVERVIEW
`docs/` records shipped feature contracts, product scope, architecture decisions, release policy, and implementation history for `magi-code`.

## STRUCTURE
```text
docs/
├── prd/          # product scope, acceptance criteria, lifecycle index
├── adr/          # architecture decisions and supersession history
├── features/     # current CLI, auth, tools, sessions, TUI, and workflow contracts
├── plans/        # implementation/audit history; not runtime authority
├── rfc/          # design notes and historical rationale
├── release.md    # crates.io release and verification policy
└── supply-chain/ # dependency/build inventory notes
```

## WHERE TO LOOK
| Need | Location | Notes |
|------|----------|-------|
| Shipped behavior | `../README.md`, `../src/`, `features/` | Source/tests win when records disagree. |
| Product scope | `prd/` | Read lifecycle/index rows with the record. |
| Architecture rationale | `adr/` | Decisions, consequences, and verification. |
| User/maintainer contracts | `features/` | Bounded examples and troubleshooting. |
| History | `rfc/`, `plans/` | Context only; plans are never runtime truth. |
| Release/dependencies | `release.md`, `supply-chain/` | Follow exact scripts and approval gates. |

## CONVENTIONS
- PRDs and ADRs use numbered filenames plus synchronized README indexes and status history.
- User-visible behavior changes update the root README and the relevant feature contract together.
- Preserve historical wording; use supersession/status notes instead of rewriting old decisions into present tense.
- Keep examples, evidence, and snapshots free of keys, tokens, account ids, auth codes, bearer headers, and raw session/provider data.
- Check source and tests before copying a historical constraint into current guidance.

## ANTI-PATTERNS
- Do not treat `docs/plans` or historical `docs/rfc` text as shipped behavior.
- Do not copy retired `~/.mc`, TachyonFX, LSP-query, or Phase-1-only MCP claims without current source evidence.
- Do not change a PRD/ADR status without its index update and required status-history entry.
- Do not silently merge retained duplicate numeric records; use full filenames and index context.
- Do not put secrets in docs or verification artifacts.

## NOTES
`~/.magi-code` and `MC_HOME` are current configuration paths; older `~/.mc` wording may be intentional historical record. The four high-volume governance directories have no local generated guide in this hierarchy; this parent is their applicable guidance.

## COMMANDS
```bash
sh scripts/build-deps-inventory.sh
git diff --check
```
