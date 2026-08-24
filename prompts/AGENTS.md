<!--THIS IS A GENERATED FILE - DO NOT MODIFY DIRECTLY, FOR MANUAL ADJUSTMENTS UPDATE `../AGENTS_CUSTOM.MD`-->
# prompts KNOWLEDGE BASE

## OVERVIEW
Provider-visible prompt templates. A wording, ordering, or schema change can alter tool choice, safety boundaries, and replay behavior.

## STRUCTURE
```text
prompts/
├── system.md              # main system contract
├── tools.md               # generated/bundled tool wrapper
├── skills.md              # skill discovery/invocation guidance
├── subagents.md           # child-agent prompt section
├── compact.md             # compaction prompt
├── view_image_system.md   # internal vision request prompt
└── tools/                 # individual built-in tool descriptions; no child guide
```

## WHERE TO LOOK
| Need | Path | Notes |
|------|------|-------|
| Global behavior | `system.md` | Main prompt consumed by prompt assembly. |
| Tool wording | `tools.md`, `tools/*.md` | Match canonical schemas and descriptions. |
| Skill/agent behavior | `skills.md`, `subagents.md` | Discovery, profiles, and provider-visible bundles. |
| Compaction | `compact.md` | Session-summary instructions. |
| Vision | `view_image_system.md` | Tool-internal, not ordinary CLI text. |

## CONVENTIONS
- Keep deterministic ordering, explicit limits, exact tool/argument names, and concise constraints.
- Tool descriptions in `tools/*.md` must match `ToolCapability::description()` and include-string tests.
- If schemas, limits, aliases, or provider-visible fields change, update the matching prompt and focused tests.
- Keep provider-visible source unique; do not duplicate long schemas or hidden local display state in prose.

## ANTI-PATTERNS
- Do not add motivational filler, stale tool claims, unsupported flags, or examples that contradict code.
- Do not include keys, OAuth tokens, account ids, auth codes, bearer headers, or credential bodies.
- Do not edit generated guidance here; manual memory belongs in `../AGENTS_CUSTOM.MD`.
