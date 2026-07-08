#!/usr/bin/env python3
"""Deterministic fake LSP server for magi-code tests.

Modes: normal, none, delay, stale, stale_unversioned, crash_after_initialize,
malformed_response, inbound_request, env_report, spawn_tree, slow_initialize,
slow_references, slow_shutdown.
"""
import json
import os
import subprocess
import sys
import time

mode = sys.argv[1] if len(sys.argv) > 1 else "normal"
root_uri = None
child = None


def read_msg():
    header = b""
    while not header.endswith(b"\r\n\r\n"):
        chunk = sys.stdin.buffer.readline()
        if not chunk:
            return None
        header += chunk
    length = 0
    for line in header.decode().splitlines():
        if line.lower().startswith("content-length:"):
            length = int(line.split(":", 1)[1].strip())
    return json.loads(sys.stdin.buffer.read(length).decode())


def send(value):
    body = json.dumps(value, separators=(",", ":")).encode()
    sys.stdout.buffer.write(b"Content-Length: " + str(len(body)).encode() + b"\r\n\r\n" + body)
    sys.stdout.buffer.flush()


def publish(uri, version, message="fake diagnostic"):
    params = {
        "uri": uri,
        "diagnostics": [{
            "range": {"start": {"line": 0, "character": 0}, "end": {"line": 0, "character": 1}},
            "severity": 1,
            "source": "fake",
            "message": message,
        }],
    }
    if version is not None:
        params["version"] = version
    send({"jsonrpc": "2.0", "method": "textDocument/publishDiagnostics", "params": params})


if mode == "spawn_tree":
    child = subprocess.Popen([sys.executable, "-c", "import subprocess,sys,time; subprocess.Popen([sys.executable,'-c','import time; time.sleep(30)']); time.sleep(30)"])

while True:
    msg = read_msg()
    if msg is None:
        break
    method = msg.get("method")
    if method == "initialize":
        root_uri = msg.get("params", {}).get("rootUri")
        if mode == "slow_initialize":
            time.sleep(1)
        if mode == "inbound_request":
            send({"jsonrpc": "2.0", "id": "server-1", "method": "workspace/configuration", "params": {"items": [{}]}})
            read_msg()
        if mode == "malformed_response":
            sys.stdout.buffer.write(b"Content-Length: 6\r\n\r\n{nope}")
            sys.stdout.buffer.flush()
            continue
        send({"jsonrpc": "2.0", "id": msg["id"], "result": {"capabilities": {"textDocumentSync": 1, "referencesProvider": True}}})
        if mode == "crash_after_initialize":
            sys.exit(7)
    elif method == "initialized":
        if mode == "env_report":
            send({"jsonrpc": "2.0", "method": "fake/env", "params": dict(os.environ)})
        if mode == "stale_unversioned" and root_uri:
            publish(root_uri.rstrip("/") + "/lib.rs", None, "old unversioned")
    elif method in ("textDocument/didOpen", "textDocument/didChange"):
        if mode in ("none", "stale_unversioned"):
            continue
        if mode == "delay":
            time.sleep(0.25)
        td = msg["params"].get("textDocument", {})
        version = td.get("version")
        if mode == "stale" and version is not None:
            version -= 1
        publish(td.get("uri"), version)
    elif method == "textDocument/references":
        if mode == "slow_references":
            time.sleep(1)
        uri = msg["params"]["textDocument"]["uri"]
        send({"jsonrpc": "2.0", "id": msg["id"], "result": [{"uri": uri, "range": {"start": {"line": 1, "character": 0}, "end": {"line": 1, "character": 1}}}]})
    elif method == "shutdown":
        if mode == "slow_shutdown":
            time.sleep(1)
        send({"jsonrpc": "2.0", "id": msg["id"], "result": None})
    elif method == "exit":
        break

if child is not None:
    child.terminate()
