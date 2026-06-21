{
    "tool_name": "write",
    "tool_description": "Create directories or write content to a file. Relative paths are resolved under cwd. Absolute paths are likely allowed",
    "tool_arguments": {
        "path": {
            "required": true,
            "type": "string"
        },
        "content": {
            "required": false,
            "type": "string",
            "max": "1MiB"
        }
    }
}
