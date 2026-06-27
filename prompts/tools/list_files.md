### List Files Tool
**Tool Name**: `list_files`
**Tool Description**: List direct child files in a directory. Returns sorted file names (not recursive, directories excluded), capped at 1000 returned files with `truncated: true` metadata when more files exist. Use for quick directory inspection.
**Tool Arguments**:
- `path`: required, string, min: 1
