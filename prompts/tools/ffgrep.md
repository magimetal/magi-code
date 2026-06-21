{
    "tool_name": "ffgrep",
    "tool_description": "Best for searching file contents for text or code. Relative paths are resolved under cwd. Absolute paths are likely allowed",
    "tool_arguments": {
        "pattern": {
            "required": true,
            "type": "string",
            "example": "TODO|FIXME"
        },
        "path": {
            "required": false,
            "type": "string",
            "example": "src/tests"
        },
        "limit": {
            "required": false,
            "type": "integer",
            "min": 1
        },
        "context": {
            "required": false,
            "type": "integer",
            "min": 0
        }
    }
}
