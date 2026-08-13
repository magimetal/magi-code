### Find Tool
**Tool Name**: `find`
**Tool Description**: Search file and directory paths by name/glob. Use for path discovery. NEVER search file contents, use `grep` (text) or `ast_grep` (code structure) tools for that. Relative paths resolve from cwd; absolute paths follow `tools.find.absolute_paths`. Does not read file contents - use `read` for that.
**Tool Arguments**:
- `query`: required, string, min: 1, max: 512
- `path`: optional, string, example: `src/tests`
- `kind`: optional, string, enum: `files`, `directories`, `mixed`
- `limit`: optional, integer, min: 1, max: 200
- `offset`: optional, integer, min: 0
