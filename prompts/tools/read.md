{
    "tool_name": "read",
    "tool_description": "Read up to 8 files at a time. Relative paths are resolved under cwd; absolute paths are likely allowed.",
    "tool_arguments": {
        "paths": {
            "required": true,
            "type": "array",
            "items": "string",
            "min": 1,
            "max": 8
        },
        "offset": {
            "required": false,
            "type": "integer",
            "min": 1
        },
        "limit": {
            "required": false,
            "type": "integer",
            "min": 1,
            "max": 2000
        }
    }
}
