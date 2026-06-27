### Parallel Subagents Tool
**Tool Name**: `parallel_subagents`
**Tool Description**: Run isolated, first-class subagent tasks in parallel. Task cwd values may be absolute by default. If asked to use subagents or spawn subagents - use this tool immediately.
**Tool Arguments**:
- `tasks`: required, array, items: object with `intent` string required, `identity` string-id of subagent, `context` string of exact instructions and relevant context for subagent, and `cwd` string
- `concurrency`: optional, integer, min: 1, max: 4
