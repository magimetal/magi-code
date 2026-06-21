{
    "tool_name": "bash",
    "tool_description": "Run a non-interactive shell command from cwd using the host shell. Configured cwd-scope preflight, timeout, and bounded stdout/stderr capture.",
    "tool_arguments": {
        "command": {
            "required": true,
            "type": "string"
        },
        "timeout": {
            "required": false,
            "type": "integer",
            "min": 1,
            "max": 300
        }
    }
}