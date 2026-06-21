# Tool Prompt JSON Format Standardization Plan

## Objective
Convert every non-bash prompt template in `prompts/tools/` from the legacy `<Tool>` markdown wrapper to the JSON-only shape already used by `prompts/tools/bash.md`, preserving each tool's name, description, parameter requirements, and constraints.

## Scope

Reference file, read-only:
- `prompts/tools/bash.md`

Target files:
- `prompts/tools/browser.md`
- `prompts/tools/code_search.md`
- `prompts/tools/edit.md`
- `prompts/tools/fffind.md`
- `prompts/tools/ffgrep.md`
- `prompts/tools/parallel_subagents.md`
- `prompts/tools/read.md`
- `prompts/tools/skill.md`
- `prompts/tools/view_image.md`
- `prompts/tools/web_search.md`
- `prompts/tools/write.md`

Out of scope:
- Do not modify `prompts/tools/bash.md` except to inspect it as the canonical format.
- Do not change runtime tool behavior, schemas, Rust code, tests, or generated settings.
- Do not add a new prompt abstraction or shared schema.

## Format Contract

Each target file should contain exactly one JSON object matching `bash.md` style:

```json
{
    "tool_name": "<tool name>",
    "tool_description": "<existing description>",
    "tool_parameters": {
        "<parameter>": {
            "required": true,
            "type": "string"
        }
    }
}
```

Preserve indentation style from `bash.md`: four spaces, no markdown fence, no `<Tool>` wrapper.

## Implementation Tasks

### 1. Inventory current prompts
- What: Confirm all `prompts/tools/*.md` files and separate `bash.md` from conversion targets.
- Where: `prompts/tools/`
- Why: Prevent missing or accidentally converting the reference file.
- Acceptance criteria: Target list matches the 11 files above; `bash.md` remains unchanged.
- Guardrails: Do not infer hidden files outside `prompts/tools/*.md`.
- Verification: `find prompts/tools -maxdepth 1 -type f -name '*.md' -print | sort`

### 2. Convert each legacy prompt to JSON object
- What: Replace each `<Tool>` markdown prompt with a JSON object using `tool_name`, `tool_description`, and `tool_parameters`.
- Where: The 11 target files listed in Scope.
- Why: Standardizes provider-visible tool prompts to the new compact format.
- Acceptance criteria: Each target file is valid JSON and contains no `<Tool>`, markdown headings, or bullet-list parameter syntax.
- Guardrails: Preserve existing wording unless needed to fit JSON string escaping; do not rewrite descriptions for style.
- Verification: `python3 -m json.tool prompts/tools/<file>.md >/dev/null` for each target.

### 3. Preserve parameter semantics exactly
- What: Encode required flags, types, enum values, min/max bounds, extensions, array item descriptions, and object item shapes from the old markdown into JSON fields.
- Where: `tool_parameters` in each target file.
- Why: Runtime/tool prompt behavior must not change while format changes.
- Acceptance criteria: Every legacy parameter appears under `tool_parameters`; required parameters have `"required": true`; optional parameters either omit `required` or use `"required": false` consistently with `bash.md`.
- Guardrails: Do not invent stricter constraints than the old prompt states. Preserve original capitalization of constraint labels where meaningful only as data values; normalize JSON keys to lowercase only for schema-like keys (`type`, `min`, `max`, `enum`).
- Verification: Manual diff against pre-conversion prompt content plus JSON validation.

### 4. Handle structured parameters plainly
- What: Represent complex parameters without over-building a schema.
- Where:
  - `prompts/tools/edit.md` `edits`: array of `{ oldText, newText }`, min 1, max 64.
  - `prompts/tools/parallel_subagents.md` `tasks`: array of `{ intent, identity, context, cwd }`.
  - `prompts/tools/read.md` `paths`: array of strings, min 1, max 8.
  - `prompts/tools/web_search.md` `queries` and `domainFilter`: arrays with max/min constraints.
- Why: These files need enough structure for AI prompt clarity without introducing a formal JSON Schema migration.
- Acceptance criteria: Nested shape information from markdown remains visible in JSON.
- Guardrails: Do not rename user-facing field names (`oldText`, `newText`, `connectUrl`, `ignoreHttpsErrors`, `maxTokens`).
- Verification: Read converted files and compare each nested/array field to original prompt text.

### 5. Run light verification
- What: Validate JSON parseability and check no legacy wrappers remain in target files.
- Where: `prompts/tools/`
- Why: Prompt files are runtime inputs; malformed JSON-inside-Markdown would degrade tool prompting.
- Acceptance criteria:
  - All `prompts/tools/*.md` files parse as JSON.
  - `grep -R "<Tool>\|</Tool>\|### .* Parameters" prompts/tools` returns no matches.
  - `git diff -- prompts/tools/bash.md` is empty.
- Guardrails: Use read-only commands after edits; no build/test suite needed unless prompt loader tests already exist and are quick.
- Verification:
  - `for f in prompts/tools/*.md; do python3 -m json.tool "$f" >/dev/null || exit 1; done`
  - `! grep -R "<Tool>\|</Tool>\|### .* Parameters" prompts/tools`
  - `git diff -- prompts/tools/bash.md`

## Per-file Preservation Checklist

- `browser.md`: Preserve command enum, mode enum, `connectUrl`, `ignoreHttpsErrors`.
- `code_search.md`: Preserve `query` required/min/max and `maxTokens` min/max.
- `edit.md`: Preserve exact replacement behavior, ambiguous-match note, `edits` array object fields and bounds.
- `fffind.md`: Preserve cwd-relative search description, `kind` enum, numeric bounds.
- `ffgrep.md`: Preserve content-search positioning, `pattern` required, `limit/context` min bounds.
- `parallel_subagents.md`: Preserve isolated subagent wording, task object fields, concurrency 1-4.
- `read.md`: Preserve up-to-8 file limit, `paths` array bounds, offset/limit bounds.
- `skill.md`: Preserve `$frontend-dev` example semantics and relative-reference constraint.
- `view_image.md`: Preserve supported image extensions and exact/detailed prompt requirement.
- `web_search.md`: Preserve single/batched query wording, arrays, result bounds, recency enum.
- `write.md`: Preserve create directories/write content behavior and `content` max `1MiB`.

## Risks / Unknowns

- Observed: `bash.md` is JSON content in a `.md` file, not fenced markdown.
- Observed: Existing non-bash files are all legacy `<Tool>` markdown blocks.
- Inferred: PRD/RFC/ADR are skipped because this is a narrow prompt-format normalization to an existing canonical file, with no new user-facing behavior, architecture decision, or unresolved design proposal.
- Inferred: The implementation should prefer a simple JSON metadata object over a formal JSON Schema because `bash.md` is the source of truth.
- Unknown: Whether tests assert exact prompt strings. Mitigation: keep descriptions/field names unchanged except JSON escaping and verify diff manually.

## Ready For Implementation
YES
