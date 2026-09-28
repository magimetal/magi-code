"""Bounded real-CLI compaction/session-switch workflows and macOS resource counts."""
from collections import Counter
import json
import re
import subprocess
import time
import uuid


def session_events(path):
    if path.stat().st_size > 32 * 1024 * 1024:
        raise RuntimeError("synthetic session exceeded 32 MiB inspection bound")
    # Only called after completed workflows, never edits application history.
    return [json.loads(line) for line in path.read_text().splitlines() if line.strip()]


def process_resource_counts(pid):
    started = time.monotonic()
    threads = subprocess.check_output(["ps", "-M", "-p", str(pid)], text=True, timeout=5).splitlines()[1:]
    if not threads or any(not re.match(rf"^(?:\S+\s+)?\s*{pid}\s", line) for line in threads):
        raise RuntimeError("unrecognized macOS thread listing")
    listing = subprocess.check_output(
        ["/usr/sbin/lsof", "-nP", "-a", "-p", str(pid), "-Fft"], text=True, timeout=5,
    )
    descriptors = {}
    current = None
    for line in listing.splitlines():
        if line.startswith("f"):
            current = int(line[1:]) if line[1:].isdigit() else None
            if current is not None:
                descriptors[current] = "unknown"
        elif line.startswith("t") and current is not None:
            descriptors[current] = line[1:]
    if not descriptors:
        raise RuntimeError("no numeric descriptors in macOS lsof output")
    return {"threads": len(threads), "file_descriptors": len(descriptors),
            "descriptor_types": dict(Counter(descriptors.values())),
            "counter_collection_ms": (time.monotonic() - started) * 1000}


def run_lifecycle(terminal, server, root, rounds, pause_seconds, turn, resources, report):
    result = {"requested_rounds": rounds, "pause_seconds": pause_seconds, "turns_per_round": 20,
              "started_at": time.monotonic(), "rounds": [], "resources": []}
    report["lifecycle"] = result  # Preserve partial evidence if any later check fails.
    session_root = root / "mc-home" / "sessions"
    sessions = sorted(session_root.glob("*.jsonl"))
    if len(sessions) != 1:
        raise RuntimeError(f"expected one initial fixture session, found {len(sessions)}")
    active = sessions[0]

    def snapshot(phase):
        terminal.settle(0.1)
        row = {"phase": phase, "session_id": active.stem, **resources(terminal.process.pid),
               **process_resource_counts(terminal.process.pid)}
        row["session_bytes"] = {p.stem: p.stat().st_size for p in sessions}
        result["resources"].append(row)
        return row

    def idle(phase):
        deadline = time.monotonic() + pause_seconds
        while time.monotonic() < deadline:
            terminal.settle(min(5, max(0, deadline - time.monotonic())))
            snapshot(phase)

    def verify_turn(mode, expected_session, summary_id=None, excluded_id=None):
        identifier, start, request = turn(mode, "lifecycle_turn")
        observed = terminal.marker(f"REPLY_{identifier}")
        terminal.end_timing_trace(observed)
        terminal.settle(0.25)
        terminal.wait(lambda: bool(server.matching("response_finished", identifier)), "lifecycle response finished")
        if expected_session is None:
            added = [p for p in session_root.glob("*.jsonl") if p not in sessions]
            if len(added) != 1:
                raise RuntimeError("first prompt after /new did not persist exactly one new session")
            expected_session = added[0]
        events = session_events(expected_session)
        if not any(e["event_type"] == "user_input" and identifier in json.dumps(e["payload"]) for e in events):
            raise RuntimeError("submitted prompt missing from expected durable session")
        if not any(e["event_type"] == "assistant_output" and f"REPLY_{identifier}" in json.dumps(e["payload"]) for e in events):
            raise RuntimeError("completed reply missing from expected durable session")
        if summary_id and summary_id not in request["summary_ids"]:
            raise RuntimeError("compaction summary absent from next provider request")
        if excluded_id and excluded_id in request["user_turn_ids"]:
            raise RuntimeError("pre-compaction user turn still present beyond summary boundary")
        delta = server.matching("first_delta", identifier)[0]
        return {"id": identifier, "submitted_at": start, "observed_at": observed,
                "submit_to_output_ms": (observed - start) * 1000,
                "submit_to_request_ms": (request["at"] - start) * 1000,
                "provider_delta_to_output_ms": (observed - delta["at"]) * 1000,
                "request_bytes": request["bytes"], "summary_ids": request["summary_ids"]}

    def command(text, trace_label=None, marker=None):
        terminal.settle(1)
        terminal.send(text.encode())
        terminal.marker(text)
        terminal.send(b"\x1b")  # Dismiss slash autocomplete before Enter.
        terminal.settle(0.1)
        if trace_label:
            terminal.begin_timing_trace(trace_label, marker)
        return terminal.send(b"\r")

    snapshot("initial_session")
    command("/new", "lifecycle_new", "new session:")
    terminal.end_timing_trace(terminal.marker("new session:"))
    terminal.settle(0.25)
    result["new_session_turn"] = verify_turn("text", None)
    new_sessions = sorted(session_root.glob("*.jsonl"))
    added = [p for p in new_sessions if p not in sessions]
    if len(added) != 1:
        raise RuntimeError("/new did not create exactly one persisted session")
    sessions = new_sessions
    active = added[0]
    snapshot("new_session")
    summaries = {}
    for index in range(rounds):
        row = {"round": index, "session_id": active.stem, "turns": []}
        result["rounds"].append(row)
        for n in range(20):
            row["turns"].append(verify_turn("quick" if n % 5 == 4 else "text", active))
        snapshot(f"round_{index}_before_compaction")
        compact_id = uuid.uuid4().hex[:16]
        marker = f"compaction complete: session {active.stem}"
        start = command(f"/compact MEASURE compact {compact_id}", "lifecycle_compaction", marker)
        terminal.wait(lambda: bool(server.matching("response_finished", compact_id)), "compaction provider response", 30)
        observed = terminal.marker(marker)
        terminal.end_timing_trace(observed)
        row.update(compaction_ms=(observed - start) * 1000,
                   compaction_submitted_at=start, compaction_observed_at=observed)
        terminal.settle(0.25)
        if not any(e["event_type"] == "compaction" and f"COMPACTED_{compact_id}" in json.dumps(e["payload"])
                   for e in session_events(active)):
            raise RuntimeError("compaction checkpoint missing from durable history")
        row["compaction_id"] = compact_id
        summaries[active.stem] = compact_id
        row["after_compaction"] = verify_turn("text", active, compact_id, row["turns"][-1]["id"])
        snapshot(f"round_{index}_after_compaction")
        idle(f"round_{index}_compacted_idle")

        target = next(p for p in sessions if p != active)
        short_id = target.stem[:4] + "..." + target.stem[-4:]
        command("/sessions")
        terminal.marker("Sessions • Preview")
        terminal.marker(short_id)
        terminal.settle(0.25)
        # Exactly two sessions; inspect actual selection, not filesystem sort order.
        def target_selected():
            return any("> " in cell and short_id in cell
                       for line in terminal.text().splitlines() for cell in line.split("│"))

        if not target_selected():
            terminal.send(b"\x1b[B")
            terminal.wait(target_selected, "target session selected")
        terminal.begin_timing_trace("lifecycle_switch", f"switched session: {short_id}")
        start = terminal.send(b"\r")
        observed = terminal.marker(f"switched session: {short_id}")
        terminal.end_timing_trace(observed)
        row.update(switch_ms=(observed - start) * 1000,
                   switch_submitted_at=start, switch_observed_at=observed)
        terminal.settle(0.25)
        active = target
        row["switched_to"] = active.stem
        row["after_switch"] = verify_turn("text", active, summaries.get(active.stem))
        snapshot(f"round_{index}_after_switch")
        idle(f"round_{index}_switched_idle")
    result["completed_at"] = time.monotonic()
    result["completed"] = True
