{
    "tool_name": "skill",
    "tool_description": "Load the full SKILL.md file or a reference file from a SKILL.md file. Use when the user refences a skill with `$` like `$frontend-dev` should use `frontend-dev` as a name",
    "tool_arguments": {
        "name": {
            "required": true,
            "type": "string"
        },
        "reference": {
            "required": false,
            "type": "string",
            "description": "relative not absolute, only if you are loading a file referenced in a SKILL.md file"
        }
    }
}
