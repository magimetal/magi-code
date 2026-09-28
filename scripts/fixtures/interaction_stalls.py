"""Opt-in, bounded concurrent native samples during slow synthetic PTY operations.

Watchdog shares observer's Python process: scheduling/GIL delays remain possible.
Launch/completion timestamps bound aggregate samples; they are not stack timestamps.
"""
import os
import subprocess
import threading
import time


class StallCapture:
    def __init__(self, terminal, out, threshold_ms):
        self.terminal = terminal
        self.out = out
        self.threshold = threshold_ms / 1000
        self.report = {"threshold_ms": threshold_ms, "max_captures": 4,
                       "duration_seconds": 1, "interval_ms": 1, "captures": []}
        self.stopped = threading.Event()
        self.thread = threading.Thread(target=self.watch, name="stall-capture")
        self.thread.start()

    def watch(self):
        previous = None
        try:
            while not self.stopped.wait(0.01):
                trace = self.terminal.timing_trace
                if (trace is None or trace is previous
                        or time.monotonic() - trace["started_at"] < self.threshold):
                    continue
                previous = trace
                capture = {"operation": trace["operation"], "id": trace["id"],
                           "operation_started_at": trace["started_at"],
                           "triggered_at": time.monotonic(), "samples": []}
                self.report["captures"].append(capture)
                self.capture_pair(capture)
                # May finish after operation; retain this fact rather than calling
                # the entire aggregate a sample of the stall.
                capture["operation_observed_at"] = trace.get("observed_at")
                if len(self.report["captures"]) >= self.report["max_captures"]:
                    break
        except Exception as error:
            self.report["error"] = f"{type(error).__name__}: {error}"

    def capture_pair(self, capture):
        children = []
        try:
            for label, pid in (("application", self.terminal.process.pid), ("observer", os.getpid())):
                prefix = f"stall-{len(self.report['captures'])}-{label}"
                output = self.out / f"{prefix}.sample.txt"
                command = ["/usr/bin/sample", str(pid), "1", "1", "-mayDie", "-file", str(output)]
                sample = {"target": label, "pid": pid, "command": command,
                          "launch_wall_time": time.time(), "launch_started_at": time.monotonic()}
                capture["samples"].append(sample)
                with (self.out / f"{prefix}.log").open("x") as log:
                    child = subprocess.Popen(command, stdout=log, stderr=log)
                children.append((child, sample, output))
                sample["launch_finished_at"] = time.monotonic()
            deadline = time.monotonic() + 15
            for child, sample, output in children:
                sample["exit_code"] = child.wait(timeout=max(0.01, deadline - time.monotonic()))
                sample["reaped_at"] = time.monotonic()
                sample["output_bytes"] = output.stat().st_size if output.is_file() else 0
                if sample["exit_code"] or not sample["output_bytes"]:
                    raise RuntimeError(f"failed {sample['target']} sample; see capture log")
        finally:
            for child, sample, _ in children:
                if child.poll() is None:
                    child.kill()
                    child.wait(timeout=5)
                    sample["forced_kill"] = True

    def close(self):
        self.stopped.set()
        self.thread.join(timeout=25)
        if self.thread.is_alive():
            self.report["error"] = "stall capture did not stop within cleanup bound"
        return self.report
