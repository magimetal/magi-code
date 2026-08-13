### List Files Tool
**Tool Name**: `list_files`
**Tool Description**: List direct child files in a directory. Returns sorted file names (not recursive, directories excluded by default), capped at 1000 returned entries with `truncated: true` metadata when more entries exist. Set `include_directories: true` to include direct child directories alongside files. Use for quick directory inspection. Relative paths resolve from cwd; absolute paths follow `tools.list_files.absolute_paths`.
**Tool Arguments**:
- `path`: required, string, min: 1
- `include_directories`: optional, boolean, default false
