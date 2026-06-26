### Grep Tool
**Tool Name**: `grep`
**Tool Description**: Literal text and regex search over file contents (source, configs, logs, prose). Relative paths are resolved under cwd. Use for substrings, comment markers (TODO/FIXME), non-source files. For code structure queries ("all unwrap() calls", "function definitions", control-flow shapes), use `ast_grep` instead — it avoids false positives in comments/strings.
**Tool Arguments**:
- `pattern`: required, string, example: `TODO|FIXME`
- `path`: optional, string, example: `src/tests`
- `limit`: optional, integer, min: 1
- `context`: optional, integer, min: 0
