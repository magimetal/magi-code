#!/usr/bin/env python3
"""Check RFC example structure and a narrow synthetic consumer projection, not a server."""
import copy
import json
from pathlib import Path

ROOT = Path(__file__).resolve().parent


def load_fixture_rows(name):
    rows = [json.loads(line) for line in (ROOT / name).read_text().splitlines()]
    assert len({row["id"] for row in rows}) == len(rows), "duplicate fixture ID"
    assert all(row["fixture_schema"] == 2 for row in rows)
    return rows


def expand_trace_records(trace, edits):
    records = copy.deepcopy(trace["records"])
    for edit in edits:
        parts = edit["path"].split("/")
        parent = records
        for part in parts[:-1]:
            parent = parent[int(part)] if isinstance(parent, list) else parent[part]
        key = int(parts[-1]) if isinstance(parent, list) else parts[-1]
        assert ("value" in edit) != (edit.get("remove") is True)
        if edit.get("remove"):
            del parent[key]
        else:
            parent[key] = edit["value"]
    return records


def validate_json_bounds(value, depth=0):
    assert depth <= 32
    if isinstance(value, str):
        assert len(value.encode()) <= 16384
    elif isinstance(value, dict):
        assert len(value) <= 64
        for key, child in value.items():
            validate_json_bounds(key, depth)
            validate_json_bounds(child, depth + 1)
    elif isinstance(value, list):
        assert len(value) <= 64
        for child in value:
            validate_json_bounds(child, depth + 1)


def consume_trace_segment(records, instance):
    """Only the claim/terminal/lookup/error paths represented by these segments."""
    projection = {"terminal_notifications": 0}
    snapshot = None
    generation = None
    for record in records:
        validate_json_bounds(record)
        assert len((json.dumps(record, separators=(",", ":")) + "\n").encode()) <= 65536
        assert len(json.dumps(record["payload"], separators=(",", ":")).encode()) <= 32768
        assert record["protocol_version"] == 2
        if record["instance_id"] != instance or record["connection_id"] != "connection-B":
            return "identity", projection
        payload = record["payload"]
        if record["kind"] == "response":
            assert all(key in record for key in ("request_id", "session_id", "operation_id", "method", "error"))
            if record["error"] is not None:
                assert payload is None
                projection["error_code"] = record["error"]["code"]
            elif record["method"] == "session.claim":
                snapshot = payload["snapshot"]
                generation = payload["generation"]
                assert snapshot["instance_id"] == instance
                assert snapshot["session_id"] == record["session_id"] == "session-A"
                assert len(json.dumps(snapshot, separators=(",", ":")).encode()) <= 24576
                text_source = snapshot["turn"] or snapshot["terminal"]
                if text_source:
                    projection["assistant_text"] = text_source["assistant_text"]
            else:
                assert record["method"] == "operation.lookup"
                state = payload["state"]
                assert state in {"in_progress", "accepted", "rejected", "terminal", "expired", "unknown"}
                if state in {"expired", "unknown"}:
                    assert all(payload[key] is None for key in ("method", "session_id", "result", "error"))
                elif state == "in_progress":
                    assert payload["result"] is None and payload["error"] is None
                elif state == "rejected":
                    assert payload["result"] is None and payload["error"] is not None
                else:
                    assert payload["result"] is not None
                projection["operation_state"] = state
                if payload["error"]:
                    projection["error_code"] = payload["error"]["code"]
        else:
            assert record["kind"] == "event" and record["event"] == "turn.terminal"
            assert snapshot is not None and snapshot["turn"] is not None
            turn = snapshot["turn"]
            if (record["grant_generation"] != generation
                    or record["session_id"] != snapshot["session_id"]
                    or payload["session_id"] != snapshot["session_id"]
                    or payload["turn_id"] != turn["turn_id"]
                    or record["operation_id"] != turn["operation_id"]):
                return "identity", projection
            if (record["live_sequence"] <= snapshot["live_sequence"]
                    or payload["sequence"] <= turn["sequence"]):
                return "sequence", projection
            if "error" not in payload:
                return "error_shape", projection
            assert payload["status"] in {"completed", "cancelled", "failed"}
            assert payload["persistence"] in {"committed", "failed"}
            assert payload["activity_dropped"] >= turn["activity_dropped"]
            assert payload["activity_replay_available"] is False
            assert payload["replay_required"] is True
            if payload["persistence"] == "failed":
                assert payload["status"] == "failed" and payload["error"]["code"] == "persistence_failed"
            if payload["error"]:
                projection["error_code"] = payload["error"]["code"]
            projection["assistant_text"] = payload["assistant_text"]
            projection["terminal_notifications"] += 1
    return "accept", projection


def main():
    traces = {trace["id"]: trace for trace in load_fixture_rows("traces.jsonl")}
    cases = load_fixture_rows("cases.jsonl")
    for case in cases:
        records = expand_trace_records(traces[case["trace"]], case["edits"])
        # The fresh-daemon segment's setup explicitly initializes against daemon-B.
        instance = "daemon-B" if case["id"] == "fresh_daemon_has_no_execution_evidence" else "daemon-A"
        outcome, projection = consume_trace_segment(records, instance)
        assert outcome == case["outcome"], (case["id"], outcome)
        for key, value in case["expect"].items():
            if key == "automatic_mutations":
                # An obligation for future stateful adapters, not proved by this read-only checker.
                assert value == 0
                continue
            assert projection.get(key) == value, (case["id"], key, projection)
    print(f"Validated {len(traces)} synthetic trace segments and {len(cases)} consumer projections.")
    print("Not verified: server admission/side effects, automatic-resend prevention, auth/config races, sockets or Swift.")


if __name__ == "__main__":
    main()
