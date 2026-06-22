### Fffind Tool
**Tool Name**: `fffind`
**Tool Description**: Search cwd-relative file and directory paths. Best for path discovery before `read`, `edit`, `write` if path is unknown. Relative paths are resolved under cwd.
**Tool Arguments**:
- `query`: required, string, min: 1, max: 512
- `path`: optional, string, example: `src/tests`
- `kind`: optional, string, enum: `files`, `directories`, `mixed`
- `limit`: optional, integer, min: 1, max: 200
- `offset`: optional, integer, min: 0
