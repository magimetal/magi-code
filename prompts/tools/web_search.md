{
    "tool_name": "web_search",
    "tool_description": "Search current information from the web. Query for 1, Queries for batched.",
    "tool_arguments": {
        "query": {
            "required": false,
            "type": "string",
            "min": 1,
            "max": 512
        },
        "queries": {
            "required": false,
            "type": "array",
            "items": "string",
            "min": 1,
            "max": 5
        },
        "numResults": {
            "required": false,
            "type": "integer",
            "min": 1,
            "max": 10
        },
        "includeContent": {
            "required": false,
            "type": "boolean"
        },
        "recencyFilter": {
            "required": false,
            "type": "string",
            "enum": ["day", "week", "month", "year"]
        },
        "domainFilter": {
            "required": false,
            "type": "array",
            "items": "string",
            "max": 20
        }
    }
}
