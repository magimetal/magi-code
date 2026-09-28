#!/usr/bin/env python3
"""Synthetic process tree for profile_interaction.py; never targets user processes."""
import json
import os
from pathlib import Path
import subprocess
import sys
import time
import urllib.request


def notify(port, event, identifier):
    body = json.dumps({"pid": os.getpid()}).encode()
    request = urllib.request.Request(
        f"http://127.0.0.1:{port}/{event}/{identifier}", data=body,
        headers={"Content-Type": "application/json"},
    )
    with urllib.request.build_opener(urllib.request.ProxyHandler({})).open(request, timeout=5) as response:
        response.read()


if __name__ == "__main__":
    mode, port, identifier, stop_file = sys.argv[1:]
    notify(port, "process_started", identifier)
    if mode == "quick":
        print("Synthetic tool completed.", flush=True)
        notify(port, "tool_finishing", identifier)
    elif mode == "tree":
        child = subprocess.Popen([sys.executable, __file__, "wait", port, identifier, stop_file])
        try:
            child.wait(timeout=120)
        finally:
            if child.poll() is None:
                child.kill()
            child.wait()
    elif mode == "wait":
        deadline = time.monotonic() + 120
        while time.monotonic() < deadline and not Path(stop_file).exists():
            time.sleep(0.05)
    else:
        raise SystemExit("unknown fixture mode")
