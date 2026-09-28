"""Offline checks for PTY measurement validity and fixture cleanup.

Run: python3 -m unittest discover -s scripts -p 'test_profile_interaction.py'
"""
import contextlib
import io
import json
import os
from pathlib import Path
import pstats
import subprocess
import sys
import tempfile
import threading
import time
from types import SimpleNamespace
import unittest

from fixtures.interaction_screen import MarkerScreen
from fixtures.interaction_lifecycle import process_resource_counts
from profile_interaction import FixtureServer, process_exists, run, validation_errors


class InteractionChecks(unittest.TestCase):
    def test_differential_output_across_chunk_boundaries(self):
        output = (
            "\x1b[?1049h\x1b[?2026h\x1b[2J\x1b[2;1Hπ old reply"
            "\x1b[4;1HDRAFT_123\x1b[?2026l"
            "\x1b[?2026h\x1b[4;1H\x1b[2K\x1b[4;1HDRAFT_456"
            "\x1b[6n\x1b[?2026l"
        ).encode()
        for split in range(len(output) + 1):
            screen = MarkerScreen(40, 8)
            screen.feed(output[:split])
            screen.feed(output[split:])
            self.assertTrue(screen.contains("DRAFT_456"))
            self.assertFalse(screen.contains("DRAFT_123"))
            self.assertTrue(screen.contains("π old reply"))
            self.assertEqual(screen.cursor_queries, 1)
        screen = MarkerScreen()
        for byte in output:
            screen.feed(bytes([byte]))
        self.assertTrue(screen.contains("DRAFT_456"))
        screen.feed(b"\x1b[?1049l")
        self.assertFalse(screen.alternate)

    def test_unfinished_or_unsupported_output_cannot_confirm_feedback(self):
        screen = MarkerScreen()
        screen.feed(b"old prompt canceled\x1b[?2026h\x1b[3;1Hcanceling: NEW")
        self.assertFalse(screen.contains("canceling: NEW"))
        screen.feed(b"\x1b[?2026")
        self.assertFalse(screen.contains("canceling: NEW"))
        screen.feed(b"l")
        self.assertTrue(screen.contains("canceling: NEW"))
        with self.assertRaises(ValueError):
            screen.feed(b"\x1b[1L")  # Unsupported insert-line operation.

    def test_helpers_finish_and_cleanup_without_signaling_reported_pids(self):
        helper = Path(__file__).resolve().parent / "fixtures/interaction_process.py"
        with tempfile.TemporaryDirectory() as directory:
            stop_file = Path(directory) / "stop"
            with FixtureServer(helper, stop_file) as server:
                thread = threading.Thread(target=server.serve_forever, daemon=True)
                thread.start()
                try:
                    for mode in ("quick", "tree"):
                        stop_file.unlink(missing_ok=True)
                        identifier = "a" * 16 if mode == "quick" else "b" * 16
                        server.record("request", identifier)
                        process = subprocess.Popen(
                            [sys.executable, str(helper), mode, str(server.server_port), identifier, str(stop_file)],
                            stdout=subprocess.DEVNULL,
                        )
                        try:
                            if mode == "tree":
                                deadline = time.monotonic() + 5
                                while len(server.matching("process_started", identifier)) < 2 and time.monotonic() < deadline:
                                    time.sleep(0.01)
                                self.assertEqual(len(server.matching("process_started", identifier)), 2)
                                self.assertTrue(all(process_exists(e["pid"]) for e in server.matching("process_started", identifier)))
                                stop_file.touch()
                            self.assertEqual(process.wait(timeout=10), 0)
                            events = server.matching("process_started", identifier)
                            self.assertTrue(events)
                            self.assertTrue(all(not process_exists(e["pid"]) for e in events))
                            if mode == "quick":
                                self.assertEqual(len(server.matching("tool_finishing", identifier)), 1)
                        finally:
                            stop_file.touch()
                            process.wait(timeout=10)
                finally:
                    server.shutdown()
                    thread.join(timeout=3)

    def test_failed_application_produces_invalid_report_and_reaps_child(self):
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            binary = root / "failed-app"
            binary.write_text(
                f"#!{sys.executable}\nimport sys\n"
                "if '--version' in sys.argv:\n    print('fixture 0.0.0')\n"
                "else:\n    print('deliberate startup failure', flush=True)\n    sys.exit(7)\n"
            )
            binary.chmod(0o700)
            out = root / "report"
            args = SimpleNamespace(binary=str(binary), out_dir=str(out), cycles=1, idle_seconds=1,
                                   diagnostics=sys.platform == "darwin", trace_timing=True)
            with contextlib.redirect_stdout(io.StringIO()), contextlib.redirect_stderr(io.StringIO()):
                self.assertEqual(run(args), 1)
            report = json.loads((out / "results.json").read_text())
            self.assertFalse(report["valid"])
            self.assertEqual(report["shutdown"]["exit_code"], 7)
            self.assertFalse(report["shutdown"]["forced_kill"])
            self.assertEqual(report["survivors_after_fixture_cleanup"], [])
            self.assertIn("deliberate startup failure", report["error"])
            self.assertTrue((out / "failed-output.bin").exists())
            if args.diagnostics:
                # Startup failures still leave a readable observer profile.
                self.assertGreater(pstats.Stats(str(out / "observer.prof")).total_calls, 0)
            with self.assertRaises(FileExistsError):
                run(args)  # Failed evidence is not overwritten either.

    def test_requested_workflows_and_traces_must_complete_before_report_is_valid(self):
        report = {
            "cycles": [{}], "typing": [{}] * 10, "cancellations": [{}, {}],
            "plain_buffering": {}, "final_idle": {},
            "shutdown": {"exit_code": 0, "alternate_screen_left": True,
                         "terminal_modes_restored": True},
        }
        self.assertEqual(validation_errors(report, 1), [])
        report["lifecycle_rounds"] = 6
        for lifecycle in ({}, {"completed": False}):
            report["lifecycle"] = lifecycle
            self.assertIn("lifecycle workflows did not complete", validation_errors(report, 1))
        report["lifecycle"]["completed"] = True
        self.assertEqual(validation_errors(report, 1), [])
        report["timing_trace_dropped"] = 1
        self.assertIn("observer timing trace exceeded its row bound", validation_errors(report, 1))
        report["timing_trace_dropped"] = 0
        report["trace_timing"] = True
        self.assertIn("observer timing traces did not cover every requested operation", validation_errors(report, 1))
        report["timing_traces"] = [{"observed_at": 1}] * (1 + 2 + 24 * 6)
        self.assertEqual(validation_errors(report, 1), [])
        report["stall_capture"] = {"error": "sampler failed"}
        self.assertIn("sampler failed", validation_errors(report, 1))

    @unittest.skipUnless(sys.platform == "darwin", "macOS ps/lsof counters")
    def test_resource_counts_follow_live_thread_and_pipe_lifetimes(self):
        before = process_resource_counts(os.getpid())
        stopped = threading.Event()
        started = threading.Event()

        def wait_for_cleanup():
            started.set()
            stopped.wait(timeout=15)

        pipe = os.pipe()
        worker = threading.Thread(target=wait_for_cleanup)
        worker.start()
        try:
            self.assertTrue(started.wait(timeout=5))
            during = process_resource_counts(os.getpid())
            self.assertEqual(during["threads"], before["threads"] + 1)
            self.assertEqual(during["file_descriptors"], before["file_descriptors"] + 2)
        finally:
            stopped.set()
            worker.join(timeout=5)
            for descriptor in pipe:
                os.close(descriptor)
        after = process_resource_counts(os.getpid())
        self.assertEqual(after["threads"], before["threads"])
        self.assertEqual(after["file_descriptors"], before["file_descriptors"])


if __name__ == "__main__":
    unittest.main()
