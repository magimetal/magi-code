#!/usr/bin/env python3
"""Bounded, credential-free PTY workflows against a loopback scripted provider.

Observes terminal OUTPUT, not terminal-emulator pixels. No third-party packages.
"""
from __future__ import annotations

import argparse
import cProfile
import errno
import fcntl
import hashlib
import http.server
import json
import os
from pathlib import Path
import platform
import pty
import re
import select
import shlex
import shutil
import signal
import struct
import subprocess
import sys
import tempfile
import termios
import threading
import time
import uuid

from fixtures.interaction_screen import MarkerScreen
MAX_OUTPUT = 2 * 1024 * 1024
MAX_TIMING_TRACE_ROWS = 20000


class FixtureServer(http.server.ThreadingHTTPServer):
    daemon_threads = True

    def __init__(self, helper: Path, stop_file: Path):
        super().__init__(("127.0.0.1", 0), FixtureHandler)
        self.helper = helper
        self.stop_file = stop_file
        self.events = []
        self.previous_request = None
        self.stopping = threading.Event()
        self.lock = threading.Lock()

    def record(self, kind, identifier="", **fields):
        event = {"kind": kind, "id": identifier, "at": time.monotonic(), **fields}
        with self.lock:
            if len(self.events) >= 10000:
                self.stopping.set()
                raise RuntimeError("fixture event limit exceeded")
            self.events.append(event)
        return event

    def matching(self, kind, identifier):
        with self.lock:
            return [e.copy() for e in self.events if e["kind"] == kind and e["id"] == identifier]

    def handle_error(self, _request, _address):
        self.record("fixture_error", error=str(sys.exc_info()[1]))


class FixtureHandler(http.server.BaseHTTPRequestHandler):
    def setup(self):
        self.request.settimeout(5)
        super().setup()

    def log_message(self, *_args):
        pass

    def do_CONNECT(self):
        self.server.record("blocked_external_request")
        self.send_error(403, "Offline profiling fixture")

    def do_GET(self):
        self.send_error(404, "No catalog refresh in this fixture")

    def send_event(self, delta, finish=None):
        value = {"id": "synthetic", "object": "chat.completion.chunk", "model": "fixture-model",
                 "choices": [{"index": 0, "delta": delta, "finish_reason": finish}]}
        if finish:
            value["usage"] = {"prompt_tokens": 128, "completion_tokens": 32, "total_tokens": 160}
        self.wfile.write(b"data: " + json.dumps(value).encode() + b"\n\n")
        self.wfile.flush()

    def do_POST(self):
        try:
            size = int(self.headers.get("Content-Length", "0"))
            if not 0 < size <= 4 * 1024 * 1024:
                self.send_error(413)
                return
            value = json.loads(self.rfile.read(size))
            if not isinstance(value, dict):
                raise ValueError("expected an object")
        except (ValueError, TimeoutError):
            self.send_error(400, "Invalid fixture request")
            return
        parts = self.path.strip("/").split("/")
        if len(parts) == 2 and parts[0] in ("process_started", "tool_finishing"):
            if not re.fullmatch(r"[a-f0-9]{16}", parts[1]) or not self.server.matching("request", parts[1]):
                self.send_error(400, "Unknown fixture turn")
                return
            pid = int(value["pid"])
            if pid <= 1:
                self.send_error(400, "Invalid fixture process")
                return
            self.server.record(parts[0], parts[1], pid=pid)
            self.send_response(204)
            self.end_headers()
            return
        if self.path != "/v1/chat/completions":
            self.send_error(404)
            return
        messages = value.get("messages", [])
        if not isinstance(messages, list) or not messages or any(not isinstance(m, dict) for m in messages):
            self.send_error(400, "Invalid fixture messages")
            return
        match = next((m for message in reversed(messages) if message.get("role") == "user"
                      for m in [re.search(r"MEASURE (text|plain|stream|quick|tree|compact) ([a-f0-9]{16})", str(message.get("content")))] if m), None)
        if not match:
            self.send_error(400, "Unrecognized synthetic prompt")
            return
        mode, identifier = match.groups()
        continuation = messages[-1].get("role") == "tool"
        with self.server.lock:
            previous = self.server.previous_request
            preserved_prefix = (previous is not None
                and messages[:len(previous["messages"])] == previous["messages"]
                and value.get("tools") == previous.get("tools"))
            self.server.previous_request = value
        self.server.record("request", identifier, mode=mode, continuation=continuation, bytes=size,
            preserved_request_prefix=preserved_prefix, tool_count=len(value.get("tools", [])),
            summary_ids=sorted(set(re.findall(r"COMPACTED_([a-f0-9]{16})", json.dumps(messages)))),
            user_turn_ids=[m for message in messages if message.get("role") == "user"
                           for m in re.findall(r"MEASURE \w+ ([a-f0-9]{16})", str(message.get("content")))])
        self.send_response(200)
        self.send_header("Content-Type", "text/event-stream")
        self.send_header("Connection", "close")
        self.end_headers()
        self.close_connection = True
        try:
            if mode in ("quick", "tree") and not continuation:
                command = shlex.join([sys.executable, str(self.server.helper), mode,
                                      str(self.server.server_port), identifier, str(self.server.stop_file)])
                self.send_event({"tool_calls": [{"index": 0, "id": f"call_{identifier}", "type": "function",
                    "function": {"name": "bash", "arguments": json.dumps({"command": command,
                        "intent": "Run disposable profiling fixture", "timeout": 120})}}]}, "tool_calls")
            else:
                self.server.record("first_delta", identifier)
                marker = f"COMPACTED_{identifier}" if mode == "compact" else f"REPLY_{identifier}"
                prefix = "</think>" if mode == "stream" else ""
                self.send_event({"content": prefix + marker + "\n" + "Synthetic response for local measurement. " * 16})
                if mode == "plain":
                    self.server.stopping.wait(0.5)
                if mode == "stream":
                    deadline = time.monotonic() + 120
                    while time.monotonic() < deadline and not self.server.stopping.wait(0.02):
                        self.send_event({"content": "More synthetic output for responsiveness measurement.\n"})
                self.send_event({}, "stop")
            self.wfile.write(b"data: [DONE]\n\n")
            self.wfile.flush()
            self.server.record("response_finished", identifier)
        except (BrokenPipeError, ConnectionResetError):
            self.server.record("connection_closed", identifier)
        except OSError as error:
            self.server.record("fixture_error", identifier, error=str(error))


class TerminalProcess:
    def __init__(self, binary: Path, root: Path, port: int):
        self.raw = bytearray()
        self.output_bytes = 0
        self.master, slave = pty.openpty()
        self.initial_terminal_modes = termios.tcgetattr(slave)
        proxy = f"http://127.0.0.1:{port}"
        env = {"HOME": str(root), "MC_HOME": str(root / "mc-home"),
               "PATH": "/usr/bin:/bin:/usr/sbin:/sbin", "TERM": "xterm-256color",
               "LANG": "en_US.UTF-8", "HTTP_PROXY": proxy, "HTTPS_PROXY": proxy,
               "ALL_PROXY": proxy, "NO_PROXY": "127.0.0.1,localhost", "CARGO_TERM_COLOR": "never"}
        self.started = time.monotonic()
        self.screen = MarkerScreen()
        self.screen_error = None
        self.eof = False
        self.diagnostics_dir = None
        self.timing_trace = None
        self.timing_traces = None
        self.timing_trace_rows = 0
        self.timing_trace_dropped = 0
        self.trace_marker = b""
        self.trace_tail = b""
        try:
            fcntl.ioctl(slave, termios.TIOCSWINSZ, struct.pack("HHHH", 48, 160, 0, 0))
            self.process = subprocess.Popen([str(binary), "--provider", "fixture", "--model", "fixture-model"],
                stdin=slave, stdout=slave, stderr=slave, cwd=root, env=env, start_new_session=True)
        except BaseException:
            os.close(self.master)
            raise
        finally:
            os.close(slave)

    def begin_timing_trace(self, operation, marker):
        if self.timing_traces is None:
            return
        if self.timing_trace is not None:
            raise RuntimeError("overlapping observer timing traces")
        self.trace_marker = marker.encode()
        self.trace_tail = b""
        self.timing_trace = {"operation": operation, "id": marker,
                             "started_at": time.monotonic(), "observer_cpu_start": time.thread_time(),
                             "first_reply_bytes_at": None, "pumps": []}
        self.timing_traces.append(self.timing_trace)

    def end_timing_trace(self, observed):
        if self.timing_trace is not None:
            self.timing_trace.update(observed_at=observed,
                observer_thread_cpu_ms=(time.thread_time() - self.timing_trace["observer_cpu_start"]) * 1000)
            self.timing_trace = None

    def pump(self, seconds=0.01):
        if self.eof:
            time.sleep(seconds)
            return
        trace = self.timing_trace
        started = time.monotonic() if trace is not None else 0
        ready = select.select([self.master], [], [], seconds)[0]
        selected = time.monotonic() if trace is not None else 0
        chunk = b""
        read_at = selected
        parse_cpu = 0
        if ready:
            try:
                chunk = os.read(self.master, 65536)
            except OSError as error:
                if error.errno == errno.EIO:
                    self.eof = True
                    return
                raise
            self.output_bytes += len(chunk)
            if trace is not None:
                read_at = time.monotonic()
                if trace["first_reply_bytes_at"] is None and self.trace_marker in self.trace_tail + chunk:
                    trace["first_reply_bytes_at"] = read_at
                self.trace_tail = (self.trace_tail + chunk)[-len(self.trace_marker):]
            self.raw.extend(chunk)
            if len(self.raw) > MAX_OUTPUT:
                del self.raw[:-MAX_OUTPUT]
            if not chunk:
                self.eof = True
            if self.screen_error is None:
                parse_cpu = time.thread_time() if trace is not None else 0
                try:
                    self.screen.feed(chunk)
                except ValueError as error:
                    self.screen_error = str(error)
                    raise
                for _ in range(self.screen.cursor_queries):
                    os.write(self.master, b"\x1b[1;1R")
                self.screen.cursor_queries = 0
                if trace is not None:
                    parse_cpu = (time.thread_time() - parse_cpu) * 1000
        if trace is not None:
            if self.timing_trace_rows < MAX_TIMING_TRACE_ROWS:
                trace["pumps"].append({"started_at": started, "selected_at": selected,
                    "read_at": read_at, "finished_at": time.monotonic(), "bytes": len(chunk),
                    "parse_thread_cpu_ms": parse_cpu,
                    "synchronized_output_pending": self.screen.synchronized})
                self.timing_trace_rows += 1
            else:
                self.timing_trace_dropped += 1

    def wait(self, predicate, label, seconds=15):
        deadline = time.monotonic() + seconds
        while not predicate():
            if self.process.poll() is not None:
                self.settle(0.05)  # Drain diagnostics written just before exit.
                raise RuntimeError(f"application exited while waiting for {label}: {self.text().rstrip()[-1500:]}")
            if time.monotonic() >= deadline:
                raise TimeoutError(f"waiting for {label}: {self.text().rstrip()[-1500:]}")
            self.pump()
        return time.monotonic()

    def text(self):
        return self.screen.text()

    def marker(self, text):
        return self.wait(lambda: self.screen.contains(text), text)

    def send(self, value):
        started = time.monotonic()
        os.write(self.master, value)
        if self.timing_trace is not None:
            self.timing_trace["input_written_at"] = time.monotonic()
        return started

    def settle(self, seconds):
        deadline = time.monotonic() + seconds
        while time.monotonic() < deadline:
            self.pump(min(0.02, max(0, deadline - time.monotonic())))

    def clear(self, marker):
        self.send(b"\x03")  # Ctrl-C clears this verified nonempty draft.
        self.wait(lambda: not self.screen.synchronized and not self.screen.escape and marker not in self.text(), "draft cleared")
        self.settle(0.1)

    def close(self):
        errors = []
        forced = False
        try:
            if self.process.poll() is None:
                self.send(b"\x1b")  # Close a session picker left open by a failed workflow.
                self.settle(0.1)
                self.send(b"\x04")
                deadline = time.monotonic() + 5
                while self.process.poll() is None and time.monotonic() < deadline:
                    try:
                        self.pump()
                    except ValueError as error:
                        errors.append(str(error))
        except OSError as error:
            errors.append(str(error))
        finally:
            try:
                if self.process.poll() is None:
                    forced = True
                    os.killpg(self.process.pid, signal.SIGKILL)
                code = self.process.wait(timeout=5)
                try:
                    self.settle(0.1)
                except (OSError, ValueError) as error:
                    errors.append(str(error))
                terminal_modes_restored = termios.tcgetattr(self.master) == self.initial_terminal_modes
            finally:
                os.close(self.master)
        tail = bytes(self.raw[-4000:]).decode("utf-8", "replace")
        return {"exit_code": code, "forced_kill": forced, "alternate_screen_left": not self.screen.alternate,
                "terminal_modes_restored": terminal_modes_restored,
                "screen_error": self.screen_error, "errors": errors, "error_tail": tail if code else None}


def resources(pid):
    output = subprocess.check_output(["ps", "-p", str(pid), "-o", "rss=,time="], text=True, timeout=3).strip().split()
    rss, cpu = output
    parts = cpu.split(":")
    cpu_seconds = float(parts[-1]) + 60 * int(parts[-2])
    if len(parts) == 3:
        cpu_seconds += 3600 * int(parts[0])
    return {"at": time.monotonic(), "rss_bytes": int(rss) * 1024, "cpu_seconds": cpu_seconds}


def measure_idle(terminal, seconds, phase):
    terminal.raw.clear()
    start = resources(terminal.process.pid)
    observer_cpu_start = time.thread_time()
    bytes_before = terminal.output_bytes
    terminal.settle(seconds)
    observer_cpu_seconds = time.thread_time() - observer_cpu_start
    end = resources(terminal.process.pid)
    elapsed = end["at"] - start["at"]
    result = {"start": start, "end": end, "output_bytes": terminal.output_bytes - bytes_before,
              "observer_thread_cpu_seconds": observer_cpu_seconds,
              "cpu_percent_one_core": 100 * (end["cpu_seconds"] - start["cpu_seconds"]) / elapsed}
    if terminal.diagnostics_dir:
        (terminal.diagnostics_dir / f"{phase}-output.bin").write_bytes(terminal.raw)
        (terminal.diagnostics_dir / f"{phase}-screen.txt").write_text(terminal.text())
        result["captured_bytes"] = len(terminal.raw)
        result["capture_truncated"] = len(terminal.raw) < result["output_bytes"]
    return result


def process_exists(pid):
    try:
        os.kill(pid, 0)
        return True
    except ProcessLookupError:
        return False


def seed(root, port, version, reduced_motion=False):
    home = root / "mc-home"
    home.mkdir(mode=0o700)
    settings = {"schema_version": 2,
        "agent": {"model": {"provider": "fixture", "model": "fixture-model"}},
        "providers": {"custom": {"fixture": {"label": "Local fixture", "base_url": f"http://127.0.0.1:{port}/v1",
            "use_responses_endpoint": False, "extra_models": ["fixture-model"]}}},
        "internal_tooling": {"jev": {"enabled": False}},
        "capabilities": {"tools": {"code_mode": {"enabled": False}}},
        "interface": {"appearance": {"reduced_motion": reduced_motion}},
        "welcome_release_notes_seen": {version: True}}
    (home / "settings.json").write_text(json.dumps(settings))


def validation_errors(report, cycles):
    errors = [report["error"]] if report.get("error") else []
    if report.get("lifecycle_rounds") and not report.get("lifecycle", {}).get("completed"):
        errors.append("lifecycle workflows did not complete")
    shutdown = report.get("shutdown", {})
    if (shutdown.get("exit_code") != 0 or shutdown.get("forced_kill")
            or not shutdown.get("alternate_screen_left") or not shutdown.get("terminal_modes_restored")
            or shutdown.get("screen_error") or shutdown.get("errors")):
        errors.append("application did not exit cleanly with terminal restored")
    if report.get("surviving_fixture_processes"):
        errors.append("fixture processes survived application shutdown")
    if any(event["kind"] == "fixture_error" for event in report.get("fixture_events", [])):
        errors.append("fixture server failed")
    if report.get("diagnostics_error"):
        errors.append(report["diagnostics_error"])
    if report.get("timing_trace_dropped", 0):
        errors.append("observer timing trace exceeded its row bound")
    if report.get("stall_capture", {}).get("error"):
        errors.append(report["stall_capture"]["error"])
    if report.get("trace_timing"):
        rounds = report.get("lifecycle_rounds", 0)
        expected = cycles + (2 + 24 * rounds if rounds else 0)
        traces = report.get("timing_traces", [])
        if len(traces) != expected or any("observed_at" not in trace for trace in traces):
            errors.append("observer timing traces did not cover every requested operation")
    if (len(report["cycles"]) != cycles or len(report["typing"]) != 10
            or len(report["cancellations"]) != 2 or "plain_buffering" not in report or "final_idle" not in report):
        errors.append("incomplete workflow measurements")
    return errors


def run(args):
    diagnostics = getattr(args, "diagnostics", False)
    reduced_motion = getattr(args, "reduced_motion", False)
    trace_timing = getattr(args, "trace_timing", False)
    stall_threshold_ms = getattr(args, "stall_threshold_ms", None)
    if stall_threshold_ms is not None:
        if sys.platform != "darwin" or not trace_timing or not 25 <= stall_threshold_ms <= 5000:
            raise ValueError("--stall-threshold-ms requires macOS, --trace-timing and 25..5000 ms")
        if diagnostics:
            raise ValueError("use --stall-threshold-ms separately from continuous --diagnostics sampling")
    lifecycle_rounds = getattr(args, "lifecycle_rounds", 0)
    lifecycle_pause = getattr(args, "lifecycle_pause", 30)
    if lifecycle_rounds and sys.platform != "darwin":
        raise ValueError("--lifecycle-rounds requires macOS ps/lsof resource counters")
    if diagnostics and sys.platform != "darwin":
        raise ValueError("--diagnostics requires macOS sample")
    binary = Path(args.binary).resolve(strict=True)
    helper = Path(__file__).resolve().parent / "fixtures/interaction_process.py"
    report = {"schema": 1, "scope": "PTY output observation, not physical display latency",
              "platform": platform.platform(),
              "cycles": [], "typing": [], "resources": [], "cancellations": []}
    report.update(generated_at=time.strftime("%Y-%m-%dT%H:%M:%SZ", time.gmtime()),
                  python=platform.python_version(), terminal_cells=[160, 48],
                  requested_cycles=args.cycles, idle_seconds=args.idle_seconds)
    report.update(diagnostics=diagnostics, reduced_motion=reduced_motion)
    report.update(lifecycle_rounds=lifecycle_rounds, lifecycle_pause=lifecycle_pause)
    report["trace_timing"] = trace_timing
    if trace_timing:
        report["timing_traces"] = []
    script = Path(__file__).resolve()
    report["script_sha256"] = {p.name: hashlib.sha256(p.read_bytes()).hexdigest()
                               for p in (script, helper, helper.with_name("interaction_screen.py"))}
    if lifecycle_rounds:
        from fixtures.interaction_lifecycle import run_lifecycle
        lifecycle_script = helper.with_name("interaction_lifecycle.py")
        report["script_sha256"][lifecycle_script.name] = hashlib.sha256(lifecycle_script.read_bytes()).hexdigest()
    if stall_threshold_ms is not None:
        from fixtures.interaction_stalls import StallCapture
        stall_script = helper.with_name("interaction_stalls.py")
        report["script_sha256"][stall_script.name] = hashlib.sha256(stall_script.read_bytes()).hexdigest()
    out = Path(args.out_dir)
    out.mkdir(parents=True, exist_ok=False)  # Never overwrite earlier evidence.
    profiler = cProfile.Profile() if diagnostics else None
    sampler = None
    stall_capture = None
    with tempfile.TemporaryDirectory(prefix="magi-interaction-") as directory:
        root = Path(directory)
        with FixtureServer(helper, root / "stop-fixtures") as server:
            thread = threading.Thread(target=server.serve_forever, daemon=True)
            thread.start()
            terminal = None
            try:
                # Cargo output may be shared across worktrees. Execute only this private snapshot.
                snapshot = root / "profiled-application"
                shutil.copy2(binary, snapshot)
                report["binary_sha256"] = hashlib.sha256(snapshot.read_bytes()).hexdigest()
                report["binary_snapshot"] = True
                version = subprocess.check_output([str(snapshot), "--version"], text=True, timeout=5).strip().split()[-1]
                report["binary_version"] = version
                if profiler:
                    profiler.enable()  # Main observer thread only, not fixture HTTP threads.
                seed(root, server.server_port, version, reduced_motion)
                terminal = TerminalProcess(snapshot, root, server.server_port)
                terminal.marker("fixture-model")
                terminal.wait(lambda: not termios.tcgetattr(terminal.master)[3] & termios.ECHO, "terminal raw mode")
                if not terminal.screen.alternate:
                    raise RuntimeError("application did not enter alternate screen")
                report["model_label_and_raw_mode_ms"] = (time.monotonic() - terminal.started) * 1000
                terminal.settle(0.5)
                terminal.timing_traces = report.get("timing_traces")
                if stall_threshold_ms is not None:
                    stall_capture = StallCapture(terminal, out, stall_threshold_ms)
                    report["stall_capture"] = stall_capture.report
                if diagnostics:
                    terminal.diagnostics_dir = out
                    sample_command = ["/usr/bin/sample", str(terminal.process.pid), "120", "10", "-mayDie",
                                      "-file", str(out / "application.sample.txt")]
                    report["sample_command"] = sample_command
                    report["sample_started_at"] = time.monotonic()
                    with (out / "sample.log").open("w") as log:
                        sampler = subprocess.Popen(sample_command, stdout=log, stderr=log)

                def type_draft(label):
                    marker = "DRAFT_" + uuid.uuid4().hex[:16]
                    terminal.raw.clear()
                    if termios.tcgetattr(terminal.master)[3] & termios.ECHO:
                        raise RuntimeError("PTY echo would invalidate input feedback measurement")
                    start = terminal.send(marker.encode())
                    finish = terminal.marker(marker)
                    report["typing"].append({"scenario": label, "input_to_output_ms": (finish - start) * 1000})
                    terminal.clear(marker)

                def turn(mode, trace_label=None):
                    if lifecycle_rounds:
                        terminal.settle(1)  # Paced soak, not rapid resubmission/readiness testing.
                    identifier = uuid.uuid4().hex[:16]
                    terminal.raw.clear()
                    if trace_label is not None:
                        terminal.begin_timing_trace(trace_label, f"REPLY_{identifier}")
                    start = terminal.send(f"MEASURE {mode} {identifier}\r".encode())
                    terminal.wait(lambda: server.matching("request", identifier), "provider request")
                    request = server.matching("request", identifier)[0]
                    return identifier, start, request

                for _ in range(5):
                    type_draft("idle")
                report["idle"] = measure_idle(terminal, args.idle_seconds, "idle")
                report["resources"].append({"phase": "before_turns", **report["idle"]["end"]})
                for cycle in range(args.cycles):
                    observer_cpu_start = time.thread_time()
                    identifier, start, request = turn("quick" if cycle % 5 == 4 else "text", f"cycle_{cycle}")
                    observed = terminal.marker(f"REPLY_{identifier}")
                    observer_cpu_ms = (time.thread_time() - observer_cpu_start) * 1000
                    terminal.end_timing_trace(observed)  # Exclude settle and resource counters.
                    terminal.settle(0.15)
                    terminal.wait(lambda: bool(server.matching("response_finished", identifier)), "response completion")
                    delta = server.matching("first_delta", identifier)[0]
                    row = {"cycle": cycle, "mode": request["mode"], "submit_to_request_ms": (request["at"] - start) * 1000,
                        "submit_to_output_ms": (observed - start) * 1000,
                        "provider_delta_to_output_ms": (observed - delta["at"]) * 1000}
                    row.update(submitted_at=start, observed_at=observed, observer_thread_cpu_ms=observer_cpu_ms)
                    finishes = server.matching("tool_finishing", identifier)
                    continuation = [r for r in server.matching("request", identifier) if r["continuation"]]
                    if request["mode"] == "quick":
                        if not finishes or len(continuation) != 1:
                            raise RuntimeError("missing tool continuation evidence")
                        row["tool_finishing_to_request_ms"] = (continuation[0]["at"] - finishes[0]["at"]) * 1000
                    report["cycles"].append(row)
                    if (cycle + 1) % 5 == 0 or cycle + 1 == args.cycles:
                        report["resources"].append({"phase": f"turn_{cycle + 1}", **resources(terminal.process.pid)})
                identifier, start, request = turn("plain")
                observed = terminal.marker(f"REPLY_{identifier}")
                report["plain_buffering"] = {
                    "submit_to_output_ms": (observed - start) * 1000,
                    "first_delta_to_output_ms": (observed - server.matching("first_delta", identifier)[0]["at"]) * 1000,
                    "fixture_completion_delay_ms": 500,
                }
                terminal.settle(0.2)
                for mode in ("stream", "tree"):
                    identifier, _, _ = turn(mode)
                    if mode == "stream":
                        terminal.marker(f"REPLY_{identifier}")
                        for _ in range(5):
                            type_draft("streaming")
                    else:
                        terminal.wait(lambda: len(server.matching("process_started", identifier)) == 2, "tool process tree")
                    feedback = f"canceling: MEASURE {mode} {identifier}"
                    if feedback in terminal.text():
                        raise RuntimeError("cancel feedback already present before cancellation")
                    canceled = terminal.send(b"\x1bc")  # Alt-C, not Ctrl-C.
                    acknowledged = terminal.marker(feedback)
                    if mode == "stream":
                        stopped = terminal.wait(lambda: bool(server.matching("connection_closed", identifier)), "provider socket closed", 20)
                    else:
                        pids = [e["pid"] for e in server.matching("process_started", identifier)]
                        stopped = terminal.wait(lambda: all(not process_exists(pid) for pid in pids), "both tool processes gone", 20)
                    terminal.settle(0.2)
                    next_id, next_start, _ = turn("text")
                    recovered = terminal.marker(f"REPLY_{next_id}")
                    terminal.settle(0.2)
                    report["cancellations"].append({"mode": mode,
                        "cancel_to_feedback_ms": (acknowledged - canceled) * 1000,
                        "cancel_to_observed_stop_ms": (stopped - canceled) * 1000,
                        "next_submit_to_output_ms": (recovered - next_start) * 1000})
                report["resources"].append({"phase": "after_cancellations", **resources(terminal.process.pid)})
                report["final_idle"] = measure_idle(terminal, args.idle_seconds, "final-idle")
                report["resources"].append({"phase": "final_idle", **report["final_idle"]["end"]})
                if lifecycle_rounds:
                    run_lifecycle(terminal, server, root, lifecycle_rounds, lifecycle_pause, turn, resources, report)
            except (Exception, KeyboardInterrupt) as error:
                report["error"] = f"{type(error).__name__}: {error}"
                if terminal:
                    (out / "failed-screen.txt").write_text(terminal.text())
                    (out / "failed-output.bin").write_bytes(terminal.raw)
            finally:
                try:
                    if terminal:
                        terminal.timing_trace = None  # Cleanup must not extend a failed turn's trace.
                        if stall_capture:
                            report["stall_capture"] = stall_capture.close()
                        report["shutdown"] = terminal.close()
                except Exception as error:
                    report["error"] = f"shutdown: {error}"
                finally:
                    pids = {e["pid"] for e in server.events if e["kind"] == "process_started"}
                    report["surviving_fixture_processes"] = [pid for pid in pids if process_exists(pid)]
                    server.stopping.set()
                    # Helpers watch this private file. Never signal callback PIDs: they may be reused.
                    server.stop_file.touch()
                    server.shutdown()
                    thread.join(timeout=3)
                    deadline = time.monotonic() + 5
                    while any(process_exists(pid) for pid in pids) and time.monotonic() < deadline:
                        time.sleep(0.05)
                    report["survivors_after_fixture_cleanup"] = [pid for pid in pids if process_exists(pid)]
                    with server.lock:
                        report["fixture_events"] = list(server.events)
                    if profiler:
                        profiler.disable()
                    if sampler:
                        try:
                            report["sample_exit_code"] = sampler.wait(timeout=10)
                        except subprocess.TimeoutExpired:
                            sampler.kill()
                            sampler.wait(timeout=5)
                            report["diagnostics_error"] = "application sampler did not finish after application exit"
                        if report.get("sample_exit_code") != 0 or not (out / "application.sample.txt").is_file():
                            report["diagnostics_error"] = "application sample missing or sampler failed; see sample.log"
                    if profiler:
                        profiler.dump_stats(str(out / "observer.prof"))
    if trace_timing:
        report["timing_trace_rows"] = terminal.timing_trace_rows if terminal else 0
        report["timing_trace_dropped"] = terminal.timing_trace_dropped if terminal else 0
    report["validation_errors"] = validation_errors(report, args.cycles)
    report["valid"] = not report["validation_errors"]
    (out / "results.json").write_text(json.dumps(report, indent=2) + "\n")
    print(f"wrote {out / 'results.json'}")
    for error in report["validation_errors"]:
        print(error, file=sys.stderr)
    print(f"valid={report['valid']} cycles={len(report['cycles'])} typing={len(report['typing'])} cancellations={len(report['cancellations'])}")
    return int(not report["valid"])


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--binary", default="target/release/magi-code")
    parser.add_argument("--cycles", type=int, default=20)
    parser.add_argument("--idle-seconds", type=float, default=10)
    parser.add_argument("--lifecycle-rounds", type=int, default=0, help="0..12 rounds of 20 turns, compaction, and switching between two sessions (macOS)")
    parser.add_argument("--lifecycle-pause", type=float, default=30, help="1..60 seconds idle after each compaction and switch")
    parser.add_argument("--diagnostics", action="store_true", help="macOS application sample, observer cProfile, and bounded idle captures; perturbs timing")
    parser.add_argument("--trace-timing", action="store_true", help="bounded observer select/read/parse timeline for scheduled and lifecycle operations; perturbs timing")
    parser.add_argument("--stall-threshold-ms", type=float, help="macOS: concurrently sample app and observer above 25..5000 ms; requires --trace-timing; at most four 1s captures")
    parser.add_argument("--reduced-motion", action="store_true", help="disable animation in disposable fixture settings only")
    parser.add_argument("--out-dir", default=f"target/profiling/pty-interaction/{time.strftime('%Y%m%d-%H%M%S')}-{uuid.uuid4().hex[:8]}")
    args = parser.parse_args()
    if not 1 <= args.cycles <= 200 or not 1 <= args.idle_seconds <= 300:
        parser.error("cycles must be 1..200; idle-seconds must be 1..300")
    if not 0 <= args.lifecycle_rounds <= 12 or not 1 <= args.lifecycle_pause <= 60:
        parser.error("lifecycle-rounds must be 0..12; lifecycle-pause must be 1..60")
    raise SystemExit(run(args))
