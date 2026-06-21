{
    "tool_name": "fffind",
    "tool_description": "Search cwd-relative file and directory paths. Best for path discovery before `read`, `edit`, `write` if path is unknown. Relative paths are resolved under cwd. Absolute paths are likely allowed",
    "tool_arguments": {
        "query": {
            "required": true,
            "type": "string",
            "min": 1,
            "max": 512
        },
        "path": {
            "required": false,
            "type": "string",
            "example": "src/tests"
        },
        "kind": {
            "required": false,
            "type": "string",
            "enum": ["files", "directories", "mixed"]
        },
        "limit": {
            "required": false,
            "type": "integer",
            "min": 1,
            "max": 200
        },
        "offset": {
            "required": false,
            "type": "integer",
            "min": 0
        }
    }
}
