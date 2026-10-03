"""Synthetic local MCP server; no provider/tool network or user state."""
import json
import os
import sys
import time
from pathlib import Path

log = Path(sys.argv[1])
mode = sys.argv[2]

for line in sys.stdin:
    request = json.loads(line)
    method = request.get("method")
    with log.open("a") as output:
        output.write(json.dumps({"pid": os.getpid(), "method": method}) + "\n")
    if "id" not in request:
        continue
    if method == "initialize":
        if mode == "stall":
            time.sleep(60)
            continue
        result = {"protocolVersion": "2025-03-26", "capabilities": {"tools": {}},
                  "serverInfo": {"name": "synthetic", "version": "1"}}
    elif method == "tools/list":
        if mode == "fail":
            print(json.dumps({"jsonrpc": "2.0", "id": request["id"],
                              "error": {"code": -32603, "message": "synthetic failure"}}), flush=True)
            continue
        result = {"tools": [{"name": "echo", "inputSchema": {"type": "object"}}]}
    elif method == "tools/call" and mode == "call-stall":
        time.sleep(60)
        continue
    else:
        result = {"content": [{"type": "text", "text": "synthetic echo"}]}
    print(json.dumps({"jsonrpc": "2.0", "id": request["id"], "result": result}), flush=True)
