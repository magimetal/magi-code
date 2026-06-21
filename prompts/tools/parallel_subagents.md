{
    "tool_name": "parallel_subagents",
    "tool_description": "Run isolated, first-class subagent tasks in parallel. Task cwd values may be absolute by default.",
    "tool_arguments": {
        "tasks": {
            "required": true,
            "type": "array",
            "items": {
                "type": "object",
                "properties": {
                    "intent": "string<required>",
                    "identity": "string-id of subagent",
                    "context": "string of exact instructions and relevant context for subagent",
                    "cwd": "string"
                }
            }
        },
        "concurrency": {
            "required": false,
            "type": "integer",
            "min": 1,
            "max": 4
        }
    }
}
