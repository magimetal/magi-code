{
    "tool_name": "browser",
    "tool_description": "Control a real chrome browser using the dev-browser CLI in headless/headed/connect modes. Useful to do real browser use and validation.",
    "tool_arguments": {
        "command": {
            "required": true,
            "type": "string",
            "enum": ["open", "snapshot", "click", "fill", "type", "select", "press", "scroll", "get", "wait", "screenshot", "close"],
            "examples": [
                {"tool_arguments": {"command": "open https://example.com"}, "use": "Open a URL in the default headless managed browser, then print the page URL and title."},
                {"tool_arguments": {"command": "snapshot"}, "use": "Capture the current accessibility snapshot; use returned refs such as @e12 for later actions."},
                {"tool_arguments": {"command": "click @e12"}, "use": "Click an element by a ref returned from snapshot."},
                {"tool_arguments": {"command": "fill @e12 \"Ada Lovelace\""}, "use": "Replace an input or textarea value by ref."},
                {"tool_arguments": {"command": "type @e12 \" more text\""}, "use": "Type text into an element by ref without clearing the existing value."},
                {"tool_arguments": {"command": "select @e12 \"United States\""}, "use": "Select a native option by label or value."},
                {"tool_arguments": {"command": "press Enter"}, "use": "Press a keyboard key on the current page."},
                {"tool_arguments": {"command": "scroll down 500"}, "use": "Scroll the page in a direction by pixels; pixels default to 500 when omitted."},
                {"tool_arguments": {"command": "get text @e12"}, "use": "Read text from a referenced element; use 'get text' for full body text, or 'get url'/'get title' for page state."},
                {"tool_arguments": {"command": "wait @e12"}, "use": "Wait for a referenced element to become visible; use 'wait 1000' to wait milliseconds."},
                {"tool_arguments": {"command": "screenshot --full"}, "use": "Save a full-page screenshot for visual evidence; omit --full for viewport only."},
                {"tool_arguments": {"command": "open https://localhost:3000", "ignoreHttpsErrors": true}, "use": "Use ignoreHttpsErrors only with managed headless/headed browser modes, not connect mode."},
                {"tool_arguments": {"command": "snapshot", "mode": "headed"}, "use": "Use headed mode only when a visible managed browser is needed."},
                {"tool_arguments": {"command": "snapshot", "mode": "connect", "connectUrl": "http://localhost:9222"}, "use": "Use connect mode only when explicitly attaching to an already-running CDP browser."},
                {"tool_arguments": {"command": "close"}, "use": "Close the managed browser page when validation is complete."}
            ]
        },
        "mode": {
            "required": false,
            "type": "string",
            "enum": ["headless", "headed", "connect"]
        },
        "connectUrl": {
            "required": false,
            "type": "string"
        },
        "ignoreHttpsErrors": {
            "required": false,
            "type": "boolean"
        }
    }
}
