### Edit Tool
**Tool Name**: `edit`
**Tool Description**: Apply up to 64 exact text replacements to one file. Ambiguous matches fail by default. Relative paths are resolved under cwd. Absolute paths are likely allowed.
**Tool Arguments**:
- `path`: required, string
- `allow_multiple_matches`: optional, boolean
- `edits`: required, array, min: 1, max: 64, items: object with `oldText` string and `newText` string
