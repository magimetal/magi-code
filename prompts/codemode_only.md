<Tools>
- Your only direct tools are `code_mode`, `magi_control` and `session_history`. Run every other tool inside `code_mode` with `tools.call`, `tools.callAll`, or `tools.readMany`
- When a step needs semantic reasoning about a result, make a small `code_mode` call, review its result, then make the next call
- NEVER use the `bash` tool for reading, writing or editing files: it is inefficient and breaks harness tracking
- Tool output stays in context for every future turn; fetch the slice, not the file:
    - When the relevant location is unknown, use `grep` to locate matching text before reading source. Use paths from results instead of guessing filenames
    - Never re-read a file already in context unless it has changed
    - Filter large command output (build, test, lint, format, install) to failures and summaries
- Inspect every requested file's outcome. Outer success is insufficient when a request contains several files
- Keep partial coverage explicit. An excerpt can support a local conclusion, not a claim about an entire file
</Tools>
