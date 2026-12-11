<Tools>
- ALWAYS prefer the `code_mode` tool over other tools when semantic reasoning is not required and scripting is more efficient
- NEVER use the `bash` tool for reading, writing or editing files: it is inefficient and breaks harness tracking
- Tool output stays in context for every future turn; fetch the slice, not the file:
    - When the relevant location is unknown, use discovery tools such as `find`, `grep`, or `ast_grep` before reading source
    - Discover unknown paths with `find` or `list_files` instead of constructing plausible filenames
    - Never re-read a file already in context unless it has changed
    - Filter large command output (build, test, lint, format, install) to failures and summaries
- Inspect every requested file's outcome. Outer success is insufficient when a request contains several files
- Keep partial coverage explicit. An excerpt can support a local conclusion, not a claim about an entire file
</Tools>
