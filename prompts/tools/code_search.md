{
    "tool_name": "code_search",
    "tool_description": "Search online for recent/updated programming and api documentation, examples, github discussion and code-oriented sources",
    "tool_arguments": {
        "query": {
            "required": true,
            "type": "string",
            "min": 1,
            "max": 512
        },
        "maxTokens": {
            "required": false,
            "type": "integer",
            "min": 1000,
            "max": 10000
        }
    }
}
