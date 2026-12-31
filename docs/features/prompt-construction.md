# Prompt construction

[Feature docs index](README.md) · [Repository README](../../README.md)

Magi-code assembles provider instructions from prompt templates, runtime facts, repository instructions, and available skills and agent profiles. Tool definitions travel separately from this text.

## Prompt assembly

`AgentSession::new_with_prompt_dir_and_subagents` builds one assistant system prompt before each agent session starts. `src/agent/prompt.rs` renders sections in this order:

1. `prompts/system.md`
2. `prompts/tools.md`, or `prompts/codemode_only.md` instead when Code-mode Only (`capabilities.tools.code_mode.code_mode_only`) is on and `code_mode` is available
3. optional generated subagent identity section
4. `prompts/skills.md`
5. generated dynamic `AGENTS.md` context files

Empty sections are skipped. Non-empty sections are joined with one blank line and the final prompt ends with `\n`.

Prompt structure:

```xml
<SYSTEM>
  Core magi-code behavior rules.
</SYSTEM>

<USER-SYSTEM>
  - operating system
  - terminal indicators
</USER-SYSTEM>

<Tools>
  General tool-use guidance; provider-native tool definitions are supplied separately.
</Tools>

<Subagent-Identities>
  Optional identity metadata when configured.
</Subagent-Identities>

<Available-Skills>
  - skill-name: frontmatter description
</Available-Skills>

<Additional-Context-Files>
  These files are automatically injected and MUST ALWAYS be remembered and considered in every action, do NOT read these files again:
  <Context File=/Users/example/.magi-code/AGENTS.md>
raw user instruction file
  </Context>
  <Context File=/repo/AGENTS.md>
raw repo instruction file
  </Context>
</Additional-Context-Files>
```

## Template fragments

Bundled defaults live in `prompts/`. User overrides live in `$MC_HOME/prompts/` or `~/.magi-code/prompts/` and are selected per fragment; missing overrides fall back independently to bundled defaults.

| Fragment | Role | Variables |
| --- | --- | --- |
| `system.md` | Core assistant identity, global behavior, bounded runtime facts and session context. | `{{operating_system}}`, `{{terminal_environment}}`, `{{session_id}}`, `{{cwd}}` |
| `tools.md` | General built-in tool-use guidance; it does not enumerate tool definitions. Omitted with Code-mode Only. | runtime fact and session variables, `{{SKILLS_LIST}}` |
| `codemode_only.md` | Replaces `tools.md` with Code-mode Only: tool guidance where `code_mode`, `magi_control` and `session_history` are the only direct tools. | runtime fact and session variables, `{{SKILLS_LIST}}` |
| `subagents.md` | Template for generated subagent identity metadata. | `{{LIST_SUBAGENTS}}` at generation site |
| `skills.md` | Human-readable enabled skill list and skill-use rule. | runtime fact and session variables, `{{SKILLS_LIST}}` |
| `compact.md` | `/compact` summary instruction prompt, not part of normal system prompt. | runtime fact and session variables |

`{{TOOLS_LIST}}` is unsupported. A custom prompt fragment containing it fails fast as an unsupported variable.

Template variables are exact and case-sensitive. Extra whitespace inside braces is invalid. Unknown or malformed variables fail prompt construction with fragment name and offending token.

Runtime facts are local and bounded:

- `{{operating_system}}`: friendly Rust target OS name.
- `{{terminal_environment}}`: sanitized `TERM_PROGRAM`, `TERM`, and `COLORTERM` values only.

Session context is supplied by the owning run before provider work starts:

- `{{session_id}}`: current durable session ID, or `unspecified` without a session.
- `{{cwd}}`: run working directory, not the process-wide working directory.

Child sessions bind their own ID and working directory without re-expanding instruction text or other inserted values. `/system-prompt` previews use the active session and working directory.

## Dynamic `AGENTS.md` context

Instruction discovery is intentionally narrow and ordered:

1. user file: `$MC_HOME/AGENTS.md` / `~/.magi-code/AGENTS.md`
2. repository file: active working directory `AGENTS.md`
3. absolute readable UTF-8 `.md` files in `knowledge.instructions.additional_markdown_paths`, in array order

Discovered files are appended after tool, subagent, and skill sections inside `<Additional-Context-Files>`. Each file uses:

```xml
<Context File=PATH>
raw file content
</Context>
```

The delimiters identify injected files:

- `Additional-Context-Files` separates injected file material from the static product prompt.
- `Context File=PATH` preserves the source path directly beside the raw content.
- Raw content remains unescaped, so author `AGENTS.md` as trusted instruction text, not data.
- The prompt explicitly tells the model not to read the same files again because their content is already injected.

If no files are discovered, the prompt contains `No AGENTS.md instruction files were discovered.`

## Tools in prompt vs provider schema

Tool-use guidance and tool definitions are separate surfaces:

| Surface | Source | Purpose |
| --- | --- | --- |
| Prompt text | Bundled or overridden `prompts/tools.md` guidance | Explain how to use the bounded tool interfaces. |
| Provider-native tool descriptions and JSON schemas | `mvp_tool_definitions_json_with_subagents(...)` | Let the provider emit validated function/tool calls. |

Tool names, descriptions, and schemas come from `src/tools/capability.rs` for provider requests. They are not copied into prompt text. Disabled tools are enforced in provider schemas and dispatch; the shared `<Tools>` guidance is not filtered.

## Skills

Skill discovery reads local frontmatter but retains no body. The normal system prompt includes only enabled skill names and non-empty descriptions:

```text
- review: Review code changes for correctness.
- zed-themes
```

Full skill content enters context only when the model calls `read` on `skill://<name>` or `skill://<name>/<relative-reference>`. This keeps the base prompt compact while listing available capabilities.

Skill root priority, highest last-write wins:

1. `$MC_HOME/skills`
2. absolute configured `knowledge.skills.additional_paths` in listed order
3. repo `.agents/skills`

Discovery accepts direct `<skill>/SKILL.md` and one-level grouped `<group>/<skill>/SKILL.md` layouts.

## Subagents

Subagent identity metadata is optional. When available, generated identity text is inserted between tools and skills. Child agent sessions receive the same prompt guidance; disabled tools narrow their provider schemas and dispatch without changing that guidance.
A selected subagent profile appends its trimmed body in the same exact `<Your-Role Persona=...>` wrapper as a primary profile. The filename stem remains the selection/list id, while frontmatter `name` supplies `Persona`; nested selected profiles append after inherited ancestor wrappers.
`subagents` tool calls return bounded aggregate parent-visible output; raw child transcript details stay in child sessions.

## Provider request mapping

The constructed system prompt is stored as a system message in `ProviderRequest` conversation items, then mapped per provider API mode:

| Provider API mode | Mapping |
| --- | --- |
| Chat completions | System prompt stays in `messages[]` as role `system`; non-system messages, tool calls, and tool results also remain in `messages[]`. Tool schemas use Chat format: `{ "type": "function", "function": { ... } }`. |
| Responses API, custom providers | All system messages are joined with blank lines into top-level `instructions`; non-system conversation items go into top-level `input`. Tool schemas use Responses format: `{ "type": "function", "name": ..., "parameters": ... }`. |
| OpenAI Codex Responses | Same `instructions` + `input` split, with Codex defaults such as `text.verbosity=low`, reasoning insertion when supported, and `parallel_tool_calls=true` when tools are enabled. |
| Anthropic Messages | All system messages are joined with blank lines into top-level `system`; user and assistant turns go into `messages[]`. Tool schemas use `{ "name", "description", "input_schema" }`. |
| Claude subscription | Uses an Anthropic Messages body with host history and an `mcp__magi__` tool-name prefix. Claude Code supplies authentication; magi-code executes tools. See [Claude subscription](claude-subscription.md). |

Chat completions keeps each system message where it appears in the conversation. Responses, Anthropic, and Claude subscription merge every system message into one system text, so a later system message loses its position.

Prompt cache material includes provider id, model, system prompt, and conversation items, so changing templates, `AGENTS.md`, tools/skills text, or provider model changes cache identity.

### Repeated read bodies

Provider requests replace later identical skill and local-file read bodies with references to earlier bodies still fully present in that request. Stored tool output and hashline snapshots remain unchanged. Rebuilding after compaction, rewind or replay restores full bodies when their earlier witnesses disappear.

Local-file witnesses require successful structured entries with `complete` and `request_complete` set, matching canonical path, selector and hashline tag, and byte-identical delivered bodies. Tags alone are not content identity: they are short, normalized hashes. The overlay preserves each `<File path="..." tag="...">` wrapper and replaces only repeated section bodies. Raw reads, partial source reads, clipped replay, missing metadata and ambiguous call IDs retain full output. Mixed multi-path reads are handled per section.

Native Chat Completions histories currently retain full bodies: their call representation does not satisfy the overlay's unambiguous-call guard. Responses histories can use the overlay.

Only later occurrences change, keeping retained request prefixes stable. Shared limits are 256 witnesses, 4,096 candidate calls, eight sections per call and 1 MiB of owned replacement payloads; outputs without admitted evidence remain full. Code Mode inner results are not witnesses: its context items currently carry injected instructions or hook text, not structured read bodies. Arbitrary script return values are not parsed as trusted read evidence.

### Reused tool call IDs

Some providers restart their tool call IDs in each response, or send none. In a provider request, each answered call and its result have an ID that no other call has. A call keeps the provider's ID unless an earlier call already uses it, including under an ID that magi-code made. It then gets a new ID, derived from the original one. IDs are chosen in call order from earlier items only, so a growing conversation keeps the IDs it already sent. Requests without a clash do not change. Saved history keeps the provider's IDs.

Within one turn, an ID that a later response repeats still counts as a duplicate: the second call does not run and is left out of later requests. A call of the older `function_call` field without an ID, and a Gemma inline call, gets a new generated ID, so such calls are never repeats of each other. Saved history keeps the generated ID.

Tools run only after the whole response has arrived and was checked. A call with a blank ID fails the response before any of its tools run, because no result could name it. So does a call that never gets an ID or a name, a call whose ID, name or finished arguments change, a declared call that a completed response leaves unfinished, one ID for two calls, a call that takes the place of an earlier one, an item of another type with the position or ID of a call, calls in more than one of the `tool_calls` field, the older `function_call` field and Gemma inline text, and a new call after the response was complete, also at the position of an empty entry or in text after the end. Only the item of a Responses call finishes it: a message, a reasoning item, a call item with the status `incomplete` or `in_progress`, an announced call item, or argument events alone never do. A response that was cut off or filtered runs none of its calls, also if a later chunk gives another finish reason, and unfinished arguments in it do not fail it. Every Chat Completions finish reason other than `stop`, `tool_calls` and `function_call` counts as a cut. The turn then ends without an automatic request, also if the response holds only reasoning or text that says a tool will be used. An Anthropic refusal fails the turn, and is never retried or continued. A broken stream, a malformed frame or a stream error after a cut or a refusal changes neither. Complete Anthropic arguments that are not valid JSON, and an Anthropic tool block that is still open at `message_stop`, fail the turn without a continuation. Servers can still send the ID or name late, repeat it, leave it blank in later chunks, change only the ID of a Responses item, announce a Responses call without IDs and give them only in the completed item of `response.completed`, or leave the arguments out when they repeat a finished call. A Responses item without IDs finishes the open call whose arguments it repeats; if it could finish several calls and the choice would change what runs, the response fails. Calls run, and are saved, in stream order. The order of `response.completed` and the order in which its items are matched never change it. Arguments that are not yet finished can still be replaced by that completed item. A null field counts as missing. The older `function_call` field of Chat Completions needs no ID, and it is no call if it is null or has no content. Saved history and later requests hold the arguments that ran. The response is not requested again automatically, however the stream was split. Saved calls with a missing or blank ID, or with an ID that was hidden because it looks like a secret, are left out of requests, and their saved results are sent as notes. Such a note says that it is a record, and gives the tool, the reported outcome and the output. The output has the same size limit and protection as any other saved result. Internal session data is never part of it. [Unfinished host work](local-agent-service-turns.md#continue-after-unfinished-work) can still pair such a result if only one call can own it.

### Parallel tool calls

In Chat Completions requests, calls that follow each other without a result between them share one assistant message, and their results come directly after it. Context that was saved between those results is sent after the last one. In Anthropic requests, tool results come before other content in the same user message.

## Customization points

- Edit `$MC_HOME/AGENTS.md` for user-wide behavior.
- Edit repo `AGENTS.md` for project behavior.
- Override prompt fragments in `$MC_HOME/prompts/<fragment>.md`.
- Add skills under `$MC_HOME/skills`, configured absolute paths, or repo `.agents/skills`.
- Add subagent identity profiles under `$MC_HOME/subagents`.
- Add primary-agent profiles under `$MC_HOME/agents`; the selected primary-agent body is appended only to the main assistant system prompt, not child subagent prompts.


## Source map

| Behavior | Source |
| --- | --- |
| Prompt section order, template loading, variable rendering, dynamic context delimiters | `src/agent/prompt.rs` |
| Agent session prompt creation and primary-agent append hook | `src/agent.rs` |
| `AGENTS.md` discovery order | `src/instructions.rs` |
| Bundled prompt text | `prompts/system.md`, `prompts/tools.md`, `prompts/codemode_only.md`, `prompts/skills.md`, `prompts/subagents.md`, `prompts/compact.md` |
| Tool names, descriptions, provider schemas | `src/tools/capability.rs` |
| Skill discovery, frontmatter parsing, priority | `src/skills.rs` |
| Chat/Responses/Codex request bodies | `src/providers/openai.rs` |
| Anthropic Messages request body | `src/providers/anthropic.rs` |
| Claude subscription projection, CLI launch, inert tool inventory | `src/providers/claude_projection.rs`, `src/providers/claude_subscription.rs`, `src/providers/claude_inert.rs` |
| Related feature overview | `docs/features/instructions-prompts-skills-and-agents.md` |

## Related docs

- [Instructions, prompts, skills, and primary agents](instructions-prompts-skills-and-agents.md)
- [Tools and safety model](tools-and-safety.md)
- [Parallel subagents](parallel-subagents.md)
- [Sessions, context, and cache](sessions-context-cache.md)
