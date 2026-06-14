<!--THIS IS A GENERATED FILE - DO NOT MODIFY DIRECTLY, FOR MANUAL ADJUSTMENTS UPDATE `../AGENTS_CUSTOM.MD`-->
# prompts KNOWLEDGE BASE

## OVERVIEW
Bundled provider-visible prompt templates for system behavior, skills, subagents, compaction, and individual tool descriptions. Runtime code loads these as prompt inputs; edits can alter model/tool behavior without Rust changes.

## STRUCTURE
```text
prompts/
├── system.md       # base provider instructions
├── tools.md        # tool section wrapper
├── skills.md       # skills section wrapper
├── subagents.md    # parallel subagent instructions
├── compact.md      # compaction prompt
└── tools/*.md      # per-tool provider descriptions
```

## WHERE TO LOOK
| Task | Location | Notes |
|------|----------|-------|
| Prompt loading | `../src/agent/prompt.rs`, `../src/instructions/mod.rs` | Assembly and instruction source order. |
| Tool schemas | `../src/tools/args.rs`, `../src/tools/descriptions.rs` | Prompt text must match actual schema and tool names. |
| Skill exposure | `../src/skills/mod.rs`, `skills.md` | Discovery/filtering and provider-visible skill list. |
| Subagent behavior | `../src/subagents/`, `subagents.md` | Parent-visible child task contract. |
| Compaction | `../src/compaction.rs`, `compact.md` | Session summary generation. |

## CONVENTIONS
- Treat prompt files as code: keep claims aligned with schemas, tool limits, safety behavior, and output contracts.
- Mention exact tool names used by provider schemas; preserve aliases only when runtime supports them.
- Keep instructions secret-free and provider-safe; never include local credentials, auth outputs, or live account identifiers.
- Run focused prompt/tool tests when changing tool descriptions or assembly behavior.

## ANTI-PATTERNS
- Do not promise capabilities absent from `src/tools` or provider code.
- Do not duplicate long generic agent rules already enforced by runtime instructions.
- Do not expose hidden reasoning, raw hook payloads, bearer headers, OAuth tokens, API keys, or auth codes.
