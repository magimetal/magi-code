<!--THIS IS A GENERATED FILE - DO NOT MODIFY DIRECTLY, FOR MANUAL ADJUSTMENTS UPDATE `../AGENTS_CUSTOM.MD`-->
# prompts KNOWLEDGE BASE

## OVERVIEW
Provider-visible prompt templates; edits change model, tool, skill, subagent, and compaction behavior without Rust edits.

## WHERE TO LOOK
| Prompt file | Role |
|-------------|------|
| `system.md` | Base system contract, user environment placeholders, critical instruction prelude. |
| `tools.md` | Available-tools wrapper around runtime-generated tool list. |
| `tools/*.md` | Per-tool provider descriptions; names/args must match runtime schemas. |
| `skills.md` | Available-skills wrapper around discovered skill list. |
| `subagents.md` | Subagent identity list wrapper and parent dispatch guidance. |
| `compact.md` | Continuation-summary prompt for session compaction. |
| `view_image_system.md` | Vision-model inspection prompt context. |
| `../src/agent/prompt.rs` | Prompt assembly and ordering. |
| `../src/instructions/` | Instruction loading sources. |
| `../src/tools/` | Tool names, args, limits, descriptions, runtime behavior. |
| `../src/skills/` | Skill discovery and provider-visible skill text. |
| `../src/subagents/` | Subagent profiles, limits, task dispatch. |

## CONVENTIONS
- Treat prompts as code; small wording changes can alter provider behavior.
- Keep prompt claims aligned with schemas, tool names, runtime limits, safety rules.
- Preserve placeholders exactly: `{{TOOLS_LIST}}`, `{{SKILLS_LIST}}`, `{{LIST_SUBAGENTS}}`, env placeholders.
- Tool prompt text must match provider-facing schemas and runtime names.
- Skill, subagent, compact prompts map to runtime assembly; update paired Rust/tests when semantics move.
- Run focused prompt/tool tests after tool descriptions, prompt assembly, or placeholder changes.
- Keep provider-visible text secret-free: no keys, tokens, auth bodies, account ids.
- Use exact capability language; describe current behavior only.

## ANTI-PATTERNS
- Schema mismatch: prompt says arg/name exists but `src/tools` rejects it.
- Capability promises: prompt advertises absent browser, network, write, subagent, or skill behavior.
- Placeholder drift: renamed token leaves literal braces in provider prompt.
- Generic root-rule duplication: child doc repeats repo-wide policy instead of prompt-specific facts.
- Hidden-data exposure: reasoning internals, hook payloads, bearer headers, OAuth tokens, API keys.
