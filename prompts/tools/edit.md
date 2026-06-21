{
    "tool_name": "edit",
    "tool_description": "Apply up to 64 exact text replacements to one file. Ambiguous matches fail by default. Relative paths are resolved under cwd. Absolute paths are likely allowed.",
    "tool_arguments": {
        "path": {
            "required": true,
            "type": "string"
        },
        "allow_multiple_matches": {
            "required": false,
            "type": "boolean"
        },
        "edits": {
            "required": true,
            "type": "array",
            "items": {
                "type": "object",
                "properties": {
                    "oldText": "string",
                    "newText": "string"
                }
            },
            "min": 1,
            "max": 64
        }
    }
}
