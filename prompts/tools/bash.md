### Bash Tool
**Tool Name**: `bash`
**Tool Description**: Run a non-interactive shell command from cwd using the host shell. Configured cwd-scope preflight, timeout, and bounded stdout/stderr capture. NEVER use this tool if there is a better tool specific for the job. Prefer `browser`, `code_search`, `hash_edit`, `find`, `grep`, `read`, `web_search`, and `write` tools over bash. NEVER use `awk` or `sed` to write or edit files, prefer `hash_edit` or` write`.
**Tool Arguments**:
- `command`: required, string
- `timeout`: optional, integer, min: 1, max: 300
