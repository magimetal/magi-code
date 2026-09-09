# README Slimming Plan

> **Historical compression references:** Production curated compression has been removed. Old paths and observations below are preserved as history; current documentation is [Offline tool-output measurement](../features/tool-output-measurement.md).

## Objective

Slim root `README.md` into project overview, quick start, concise feature map, and links to detailed docs. Move no implementation behavior; preserve discoverability by routing detailed tool/config/command/security material to existing `docs/features/*` pages.

## Status update — 2026-06-10

Completed: root `README.md` is now a concise project overview, quick-start path, feature-doc gateway, compact configuration/security summary, and repository orientation. Detailed tool contracts, slash-command/customization tables, and configuration schema prose remain routed to existing `docs/features/*` pages.

## Evidence

- Observed: `README.md` is 332 lines.
- Observed: `README.md:35-111` starts as feature overview but then embeds detailed built-in tool contracts for `read`, `fffind`, `ffgrep`, `edit`, `bash`, `browser`, tool output compression, and `parallel_subagents`.
- Observed: `README.md:113-197` quick start includes install/run/auth/TUI/print/update plus detailed slash-command and customization-file tables.
- Observed: `README.md:220-282` configuration essentials duplicates detailed settings, precedence, prompt-template variables, custom providers, hooks, Herdr, TUI effects, and session/cache paths already covered by `docs/features/configuration.md`.
- Observed: `docs/features/README.md` already defines feature docs as comprehensive user-facing docs and says README stays overview.
- Observed: `docs/features/tools-and-safety.md`, `commands-and-interfaces.md`, `configuration.md`, `parallel-subagents.md`, `tool-output-compression.md`, `security.md`, and `installation-and-updates.md` already cover detailed content currently duplicated in README.
- Inferred: no new feature page is required for first slimming pass; existing docs can receive traffic from shorter README links.
- Unknown: exact final line count until rewrite, but target should be materially slimmer than current 332 lines.

## Documentation Decisions

- PRD: skipped. Documentation reorganization only; no new product behavior or user-facing feature semantics.
- ADR: skipped. No architecture/config/persistence/runtime decision.
- RFC: skipped. One obvious low-risk docs path: reduce duplicate README detail and link existing feature docs.

## Scope

In:
- Root `README.md` rewrite only, unless link/readback reveals a missing existing doc target.
- Preserve logo, badges, TL;DR, quick start commands, concise capability table, feature-doc links, security essentials, repo layout, project docs, license.
- Remove or shrink duplicated detailed tool/config/slash-command/customization prose from README.

Out:
- Code changes, tests, Cargo commands, generated docs, PRD/ADR/RFC edits.
- Broad docs taxonomy redesign.
- New feature page creation unless existing docs cannot preserve removed README details.

## Target README Shape

1. Header/logo/badges/TL;DR — keep.
2. Table of contents — update to surviving headings.
3. What it does — keep concise capability table; remove embedded tool schemas/examples.
4. Quick start — keep install, run, login, TUI, print, context tags, update; replace slash-command table with short pointer to commands doc.
5. Feature documentation — keep as main routing table; add/update links for tools, commands, configuration, auth, sessions, TUI, security.
6. Configuration essentials — reduce to `~/.mc`, `MC_HOME`, `settings.json` vs `auth.json`, precedence summary, link to full config.
7. Security essentials — keep short bullets and links.
8. Repository layout / Project docs / License — keep concise.

## Task 1 — Rewrite README feature overview

### What

Keep `## What it does` as concise capability map, then delete detailed built-in tool subsections currently embedded after the table.

### Where

- `README.md:35-111`
- Link targets:
  - `docs/features/tools-and-safety.md`
  - `docs/features/tool-output-compression.md`
  - `docs/features/parallel-subagents.md`
  - `docs/features/commands-and-interfaces.md`

### Why

README should answer “what exists?” and route users to detailed contracts. Current tool schemas/examples make overview heavy and duplicate feature docs.

### Acceptance Criteria

- Capability table remains.
- Tool details shrink to one concise sentence or a short “built-in tools” row with links.
- JSON snippets for `read`, `fffind`, `ffgrep`, `edit`, `browser` are removed from README.
- `parallel_subagents` depth/concurrency detail moves out of README body and is linked.

### Guardrails

- Do not remove statement that binary is `magi-code` and no `mc` binary ships.
- Do not weaken safety language; link to tools/security docs where detail now lives.
- Do not introduce new behavior claims.

### Verification

- `! rg -n 'Built-in `read`|Built-in `fffind`|Built-in `ffgrep`|Built-in `edit`|dev-browser install|parallel_subagents can delegate' README.md` returns no old detailed blocks.
- Manual readback of `README.md` feature overview confirms each capability still has a detail link.

## Task 2 — Preserve quick start, trim detailed command/customization tables

### What

Keep executable quick start path and replace detailed slash-command/customization tables with short pointers to full docs.

### Where

- `README.md:113-197`
- Detail targets:
  - `docs/features/installation-and-updates.md`
  - `docs/features/commands-and-interfaces.md`
  - `docs/features/configuration.md`
  - `docs/features/instructions-prompts-skills-and-agents.md`

### Why

Quick start should get user running. Full command matrix and customization file inventory belongs in feature docs.

### Acceptance Criteria

- README still includes:
  - requirements
  - `cargo install --git ... --tag v0.31.1 --locked magi-code`
  - `magi-code`
  - `magi-code --version`
  - `/login` and `/login openai-codex`
  - `magi-code --tui`
  - `magi-code --print "Summarize this repository."`
  - `#git-status` and `#tree` examples or a concise mention plus command-doc link
  - `magi-code --update`
- Slash-command table is replaced by a compact “Common commands” list or one sentence linking `commands-and-interfaces.md`.
- User customization file table is replaced by one sentence linking configuration and instructions/skills docs.

### Guardrails

- Do not remove quick start install/update path.
- Do not bury provider setup; `/login` must remain visible.
- Do not duplicate full command docs in README.

### Verification

- `rg -n "cargo install|/login|--tui|--print|#git-status|#tree|--update" README.md`
- Manual readback of `## Quick start` confirms it fits on one screen-ish section and routes deeper docs.

## Task 3 — Keep feature-doc gateway as primary navigation

### What

Make `## Feature documentation` the main table for detailed docs. Remove duplicates between this table and nearby prose.

### Where

- `README.md:198-218`
- Existing index: `docs/features/README.md`
- Expected feature table targets:
  - Install/update: `docs/features/installation-and-updates.md`
  - Commands/interfaces: `docs/features/commands-and-interfaces.md`
  - Configuration: `docs/features/configuration.md`
  - Provider auth: `docs/features/provider-authentication.md`
  - Mission Control: `docs/features/mission-control-tui.md`
  - Sessions/context/cache: `docs/features/sessions-context-cache.md`
  - Tools/safety: `docs/features/tools-and-safety.md`
  - Tool output compression: `docs/features/tool-output-compression.md`
  - Hooks: `docs/features/tool-call-hooks.md`
  - Subagents: `docs/features/parallel-subagents.md`
  - Troubleshooting: `docs/features/troubleshooting.md`
  - Security: `docs/features/security.md`

### Why

User wants README to show what exists and how to reach other documents. Feature table is correct routing surface.

### Acceptance Criteria

- Table includes links for install/update, commands/interfaces, configuration, provider auth, Mission Control, sessions/context/cache, tools/safety, tool output compression, hooks, subagents, troubleshooting, security.
- Optional maintainer-only docs (CPU profiling, prompt-cache audit) stay in table only if current README already treats them as public feature docs; otherwise leave discoverable through `docs/features/README.md`.
- `Feature docs index: [docs/features/]` remains or equivalent link exists.

### Guardrails

- Do not add broad docs restructuring.
- Do not create duplicate link tables elsewhere in README.

### Verification

- `rg -n "docs/features/" README.md`
- Manual click/readback check of changed links.

## Task 4 — Collapse configuration essentials

### What

Replace detailed configuration section with compact essentials: default state root, `MC_HOME`, `settings.json` non-secret, `auth.json` secret, precedence summary, and links.

### Where

- `README.md:220-282`
- Detail target: `docs/features/configuration.md`
- Related targets: `docs/features/security.md`, `docs/features/instructions-prompts-skills-and-agents.md`

### Why

Current configuration block is largest README detail chunk and duplicates dedicated configuration docs.

### Acceptance Criteria

- README still states:
  - runtime state defaults to `~/.mc`
  - `MC_HOME` isolates runs/profiles/tests
  - `settings.json` is non-secret
  - `auth.json` holds provider-keyed credentials and must stay private
  - precedence is CLI flags > env vars > settings/auth > defaults
  - full schema/examples live in `docs/features/configuration.md`
- Long bullet list covering custom providers, hooks, Herdr, TUI effects, prompt variables, compression, parallel depth, and session pruning is removed from README and linked instead.

### Guardrails

- Keep credential boundary visible.
- Do not copy full settings schema into README.
- Do not update `docs/features/configuration.md` unless README removal exposes missing detail.

### Verification

- `! rg -n 'Mission Control effects|Hook commands|models_dev_provider|Prompt-template variables|integrations.herdr|tools.parallel_subagents.max_depth' README.md` returns no detailed config notes.
- Manual readback confirms full config link is near essentials.

## Task 5 — Retain compact security, layout, project docs, license

### What

Keep tail sections but remove redundant wording where links suffice.

### Where

- `README.md:283-329`
- Detail targets:
  - `docs/features/security.md`
  - `docs/features/tools-and-safety.md`
  - `docs/release.md`
  - `docs/prd/`
  - `docs/adr/`
  - `docs/rfc/`

### Why

README still needs trust boundaries and repo orientation, but not full policy prose.

### Acceptance Criteria

- Security essentials remain 4-6 bullets max and link full security/tools docs.
- Repository layout remains concise and accurate.
- Project docs links remain.
- License paragraph remains and links `LICENSE`.

### Guardrails

- Do not remove explicit warning not to commit credentials.
- Do not alter license meaning.

### Verification

- `rg -n "auth.json|OPENAI_API_KEY|EXA_API_KEY|LICENSE|docs/release|docs/prd|docs/adr|docs/rfc" README.md`
- Manual readback of tail sections.

## Task 6 — Link and anchor sanity

### What

After README rewrite, verify local markdown links and heading anchors used by README table of contents.

### Where

- `README.md`
- Local targets under `docs/features/`, `docs/prd/`, `docs/adr/`, `docs/rfc/`, `docs/release.md`, `LICENSE`

### Why

Slimming changes headings and links; broken navigation would defeat README as docs gateway.

### Acceptance Criteria

- README table of contents matches surviving headings.
- All local markdown/file links in README point to existing files/directories.
- No stale self-anchor links remain.
- README line count is materially smaller; target `<= 190` lines unless preserving requested quick start/feature links requires slightly more.

### Guardrails

- Do not run Cargo verification for docs-only edit.
- Do not add link-check dependencies.

### Verification

```sh
wc -l README.md
rg -n "^## |^### |\]\(#" README.md
python3 - <<'PY'
from pathlib import Path
import re
root = Path('.')
text = Path('README.md').read_text()
failed = []
for m in re.finditer(r'\[[^\]]+\]\(([^)#][^)]*)\)', text):
    target = m.group(1).split('#', 1)[0]
    if '://' in target or target.startswith('mailto:'):
        continue
    if target and not (root / target).exists():
        failed.append(target)
if failed:
    raise SystemExit('\n'.join(failed))
PY
```

## Final Verification Commands

Docs-only expected verification:

```sh
wc -l README.md
rg -n "^## |^### |\]\(#" README.md
! rg -n 'Built-in `read`|Mission Control effects|models_dev_provider|Hook commands|Prompt-template variables' README.md
python3 - <<'PY'
from pathlib import Path
import re
root = Path('.')
text = Path('README.md').read_text()
failed = []
for m in re.finditer(r'\[[^\]]+\]\(([^)#][^)]*)\)', text):
    target = m.group(1).split('#', 1)[0]
    if '://' in target or target.startswith('mailto:'):
        continue
    if target and not (root / target).exists():
        failed.append(target)
if failed:
    raise SystemExit('\n'.join(failed))
PY
```

Manual readback:
- Read `README.md` start to finish.
- Confirm new README answers: what it is, how to install/run/login, what features exist, where detailed docs live, how config/security basics work.

## Risks / Unknowns

- Risk: over-trimming hides critical first-run auth/config info. Mitigation: keep `/login`, `~/.mc`, `settings.json`, `auth.json`, and provider-auth/security links visible.
- Risk: removed README detail might not exist in feature docs. Mitigation: before deleting a block, confirm equivalent detail in `docs/features/*`; if missing, add minimal detail to existing feature doc, not README.
- Risk: existing external links may point to README anchors removed by slimming. Unknown from repo-only evidence. Mitigation: keep stable high-level anchors where practical (`#quick-start`, `#feature-documentation`, `#configuration-essentials`, `#security-essentials`).

## Ready For Implementation

YES
