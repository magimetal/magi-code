{
    "tool_name": "view_image",
    "tool_description": "Inspect one local image and return a text answer about the image",
    "tool_arguments": {
        "path": {
            "required": true,
            "type": "string",
            "extensions": ["png", "jpg", "jpeg", "gif", "webp"]
        },
        "prompt": {
            "required": true,
            "type": "string",
            "description": "exact and detailed prompt describing exactly what details to inspect"
        }
    }
}
