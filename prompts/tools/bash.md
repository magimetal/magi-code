### Bash Tool
**Tool Name**: `bash`
**Tool Description**: Run a non-interactive shell command from cwd using the host shell. Configured cwd-scope preflight, timeout, and bounded stdout/stderr capture. NEVER use this tool if there is a better tool specific for the job. For example, NEVER use bash to run `rg` - use the `ffgrep` tool instead
**Tool Arguments**:
- `command`: required, string
- `timeout`: optional, integer, min: 1, max: 300