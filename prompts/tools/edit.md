### Edit Tool
**Tool Name**: `edit`
**Tool Description**: Apply up to 64 exact text replacements as edits to one file. Ambiguous matches fail by default. Relative paths are resolved under cwd. Absolute paths are likely allowed. Use the `read` tool first if you don't have the file's context.
**Tool Arguments**:
- `path`: required, string
- `allow_multiple_matches`: optional, boolean, allow multiple matches/replacements of an edit
- `edits`: required, array, min: 1, max: 64, items: object with `oldText` string and `newText` string, use exact strings, partial-line edits are okay. Exactly one edit per array item.
