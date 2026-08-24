<!--THIS IS A GENERATED FILE - DO NOT MODIFY DIRECTLY, FOR MANUAL ADJUSTMENTS UPDATE `../../AGENTS_CUSTOM.MD`-->
# src/skills KNOWLEDGE BASE

## OVERVIEW
Skill discovery and provider-visible invocation guidance. It finds configured skill markdown/reference files and exposes bounded, ordered bundles to the agent.

## STRUCTURE
```text
src/skills/
└── mod.rs       # discovery, validation, rendering, and skill metadata
```

## WHERE TO LOOK
| Need | Location | Notes |
|------|----------|-------|
| Discovery | `mod.rs` | Configured roots, ids, enabled/disabled filtering. |
| Prompt bundle | `mod.rs`, `agent/prompt.rs` | Ordered skill text and source metadata boundary. |
| Tool access | `tools/skill.rs` | Constrained reference reads, not arbitrary file reads. |
| User profiles | `$MC_HOME/skills/` | External markdown inputs; validate before use. |

## CONVENTIONS
- Validate skill ids and source paths, reject unsafe/symlink sources as required by the runtime policy, and keep discovery within configured roots.
- Preserve deterministic ordering, explicit enablement, bounded text, and unique provider-visible source. Local paths/metadata are not model instructions unless intentionally rendered.
- Skill guidance changes are prompt-visible: keep claims aligned with tool schemas, limits, auth lanes, and current CLI behavior.
- Skill invocation does not itself execute tools or shell; selected behavior returns through the normal agent/tool boundary.

## ANTI-PATTERNS
- Do not scan arbitrary filesystem paths, follow unsafe source links, duplicate parent instructions, or include secrets in skill text.
- Do not silently enable every discovered skill, broaden tool permissions, or turn a skill read into command execution.
- Do not document retired providers, effects, flags, or unsupported tools as active guidance.
