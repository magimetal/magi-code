### Ffgrep Tool
**Tool Name**: `ffgrep`
**Tool Description**: Best for searching file contents for text or code. Relative paths are resolved under cwd. Absolute paths are likely allowed
**Tool Arguments**:
- `pattern`: required, string, example: `TODO|FIXME`
- `path`: optional, string, example: `src/tests`
- `limit`: optional, integer, min: 1
- `context`: optional, integer, min: 0
