### Find Tool
**Tool Name**: `find`
**Tool Description**: Search cwd-relative file and directory paths by name/glob. Use for path discovery before `read`, `edit`, `write`. Does not search file contents — use `grep` (text) or `ast_grep` (code structure) for that. Relative paths are resolved under cwd. Does not read file contest - use `read` for that.
**Tool Arguments**:
- `query`: required, string, min: 1, max: 512
- `path`: optional, string, example: `src/tests`
- `kind`: optional, string, enum: `files`, `directories`, `mixed`
- `limit`: optional, integer, min: 1, max: 200
- `offset`: optional, integer, min: 0
