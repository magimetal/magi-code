#!/usr/bin/env python3
"""Optional live cold/warm prompt-cache checker.

Offline by default. Sends one JSON body byte buffer repeatedly only when
--allow-network is explicit.
"""

from __future__ import annotations

import argparse
import hashlib
import json
import os
import re
import sys
import time
import urllib.error
import urllib.request
from pathlib import Path
from typing import Any

SECRET_HEADER_NAMES = {
    "authorization",
    "api-key",
    "x-api-key",
    "cookie",
    "set-cookie",
    "chatgpt-account-id",
}
GENERIC_CACHE_KEYS = {
    "cached_tokens",
    "cache_read_input_tokens",
    "cache_write_tokens",
    "cachedContentTokenCount",
}


class LiveCheckError(Exception):
    exit_code = 2


class LiveRuntimeError(LiveCheckError):
    exit_code = 3


class SecretReader:
    def read_env(self, name: str) -> str:
        value = os.environ.get(name)
        if value is None or value == "":
            raise LiveRuntimeError(f"required environment variable is unset or empty: {name}")
        return value


def parse_args(argv: list[str]) -> argparse.Namespace:
    parser = argparse.ArgumentParser(
        description=(
            "Opt-in live cold/warm prompt-cache checker. Reads --body-file once, "
            "reuses exact bytes for every POST, and reports cached-token usage fields."
        ),
        epilog=(
            "Examples:\n"
            "  python3 scripts/check_prompt_cache_live.py --help\n"
            "  python3 scripts/check_prompt_cache_live.py --url https://example.invalid --shape responses --body-file /tmp/body.json\n"
            "  python3 scripts/check_prompt_cache_live.py --allow-network --url '$URL' --shape responses --body-file /tmp/body.json --bearer-env OPENAI_API_KEY --repeat 2 --expect-warm-cache\n\n"
            "Network is refused unless --allow-network is present. Secrets are read only "
            "from named env vars after the offline gate. Output redacts bearer tokens, "
            "API keys, cookies, and account IDs. Exit codes: 0 success; 2 usage/offline/"
            "body errors; 3 network/auth/response expectation failure."
        ),
        formatter_class=argparse.RawDescriptionHelpFormatter,
    )
    parser.add_argument("--allow-network", action="store_true", help="explicitly permit POST requests")
    parser.add_argument("--url", help="provider endpoint URL to POST")
    parser.add_argument("--shape", choices=["responses", "chat-completions", "codex"], help="provider response shape")
    parser.add_argument("--body-file", help="JSON request body file; read exactly once after network opt-in")
    parser.add_argument("--bearer-env", help="environment variable containing bearer token")
    parser.add_argument("--account-id-env", help="environment variable containing Codex account id")
    parser.add_argument("--header", action="append", default=[], help="additional non-secret header as name=value; repeatable")
    parser.add_argument("--repeat", type=int, default=2, help="number of identical sends; default 2")
    parser.add_argument("--timeout-seconds", type=float, default=60.0, help="HTTP timeout per attempt")
    parser.add_argument("--delay-seconds", type=float, default=0.0, help="delay between attempts")
    parser.add_argument("--expect-warm-cache", action="store_true", help="exit 3 unless second response has cached_tokens > 0")
    parser.add_argument("--json", action="store_true", help="emit machine-readable JSON only")
    parser.add_argument("--self-test", action="store_true", help="run stdlib self-tests and exit")
    return parser.parse_args(argv)


def redact(text: str, secrets: list[str] | None = None) -> str:
    redacted = text
    for secret in secrets or []:
        if secret:
            redacted = redacted.replace(secret, "<redacted>")
    patterns = [
        r"Bearer\s+[A-Za-z0-9._~+/=-]+",
        r"sk-[A-Za-z0-9_-]{8,}",
        r"(?i)(api[_-]?key|token|authorization|cookie|account[_-]?id)([\"'\s:=]+)([^\s\"',}]+)",
    ]
    for pattern in patterns:
        redacted = re.sub(pattern, lambda m: f"{m.group(1)}{m.group(2)}<redacted>" if m.lastindex and m.lastindex >= 3 else "<redacted>", redacted)
    return redacted


def parse_header(raw: str) -> tuple[str, str]:
    if "=" not in raw:
        raise LiveCheckError(f"invalid --header {raw!r}; expected name=value")
    name, value = raw.split("=", 1)
    name = name.strip()
    if not name:
        raise LiveCheckError("invalid --header with empty name")
    if name.lower() in SECRET_HEADER_NAMES:
        raise LiveCheckError(f"refusing secret-bearing --header {name}; use named env flags")
    return name, value


def validate_required(args: argparse.Namespace) -> None:
    if args.self_test:
        return
    missing = [flag for flag, value in [("--url", args.url), ("--shape", args.shape), ("--body-file", args.body_file)] if not value]
    if missing:
        raise LiveCheckError(f"missing required argument(s): {', '.join(missing)}")
    if args.repeat < 1:
        raise LiveCheckError("--repeat must be >= 1")
    if args.expect_warm_cache and args.repeat < 2:
        raise LiveCheckError("--expect-warm-cache requires --repeat >= 2")
    if args.timeout_seconds <= 0:
        raise LiveCheckError("--timeout-seconds must be > 0")
    if args.delay_seconds < 0:
        raise LiveCheckError("--delay-seconds must be >= 0")


def offline_gate(args: argparse.Namespace) -> None:
    if not args.allow_network:
        raise LiveCheckError("network disabled: pass --allow-network to send live prompt-cache check requests")


def read_body_once(body_file: str) -> bytes:
    path = Path(body_file).expanduser().resolve()
    if not path.exists() or not path.is_file():
        raise LiveCheckError(f"body file does not exist: {path}")
    try:
        body = path.read_bytes()
    except OSError as exc:
        raise LiveCheckError(f"failed to read body file {path}: {exc}") from exc
    try:
        json.loads(body.decode("utf-8"))
    except (UnicodeDecodeError, json.JSONDecodeError) as exc:
        raise LiveCheckError(f"body file must contain valid UTF-8 JSON: {exc}") from exc
    return body


def build_headers(args: argparse.Namespace, secret_reader: SecretReader) -> tuple[dict[str, str], list[str]]:
    headers = {
        "content-type": "application/json",
        "accept": "text/event-stream, application/json",
        "user-agent": "magi-code-prompt-cache-live-check/1",
    }
    secrets: list[str] = []
    for raw in args.header:
        name, value = parse_header(raw)
        headers[name] = value
    if args.bearer_env:
        token = secret_reader.read_env(args.bearer_env)
        secrets.append(token)
        headers["authorization"] = f"Bearer {token}"
    if args.account_id_env:
        account_id = secret_reader.read_env(args.account_id_env)
        secrets.append(account_id)
        headers["chatgpt-account-id"] = account_id
    if args.shape == "codex":
        headers.setdefault("originator", "pi")
        headers.setdefault("openai-beta", "responses=experimental")
    return headers, secrets


def post_once(url: str, headers: dict[str, str], body: bytes, timeout: float, secrets: list[str]) -> dict[str, Any]:
    request = urllib.request.Request(url=url, data=body, headers=headers, method="POST")
    try:
        with urllib.request.urlopen(request, timeout=timeout) as response:
            response_body = response.read()
            content_type = response.headers.get("content-type", "")
            status_code = response.status
    except urllib.error.HTTPError as exc:
        response_body = exc.read()
        message = redact(response_body.decode("utf-8", errors="replace")[:1000], secrets)
        raise LiveRuntimeError(f"HTTP {exc.code} from provider: {message}") from exc
    except urllib.error.URLError as exc:
        raise LiveRuntimeError(redact(f"network error: {exc}", secrets)) from exc
    except TimeoutError as exc:
        raise LiveRuntimeError("network timeout") from exc
    parsed_events = parse_response_body(response_body, content_type)
    usage = collect_usage(parsed_events)
    cached = max_positive([field["value"] for field in usage["fields"] if is_cache_read_field(field["path"])])
    return {
        "status_code": status_code,
        "content_type": content_type,
        "cached_tokens": cached,
        "usage": usage,
    }


def parse_response_body(body: bytes, content_type: str = "") -> list[Any]:
    text = body.decode("utf-8", errors="replace")
    stripped = text.lstrip()
    if "text/event-stream" in content_type or stripped.startswith("data:") or "\ndata:" in text:
        return parse_sse_json_events(text)
    if not stripped:
        return []
    try:
        return [json.loads(text)]
    except json.JSONDecodeError as exc:
        raise LiveRuntimeError(f"provider response was neither JSON nor parseable SSE JSON: {exc}") from exc


def parse_sse_json_events(text: str) -> list[Any]:
    events: list[Any] = []
    chunks = re.split(r"\r?\n\r?\n", text.strip())
    for chunk in chunks:
        data_lines = []
        for line in chunk.splitlines():
            if line.startswith("data:"):
                data_lines.append(line[5:].strip())
        if not data_lines:
            continue
        data = "\n".join(data_lines)
        if data == "[DONE]":
            continue
        try:
            events.append(json.loads(data))
        except json.JSONDecodeError as exc:
            raise LiveRuntimeError(f"malformed SSE data JSON: {exc}") from exc
    return events


def collect_usage(events: list[Any]) -> dict[str, Any]:
    fields: list[dict[str, Any]] = []
    for event_index, event in enumerate(events):
        if not isinstance(event, dict):
            continue
        for path in [
            "/usage/input_tokens_details/cached_tokens",
            "/response/usage/input_tokens_details/cached_tokens",
            "/usage/cache_write_tokens",
            "/response/usage/cache_write_tokens",
            "/usage/prompt_tokens_details/cached_tokens",
            "/usage/prompt_tokens",
            "/usage/completion_tokens",
            "/usage/total_tokens",
        ]:
            value = json_pointer(event, path)
            if isinstance(value, int):
                fields.append({"event_index": event_index, "path": path, "value": value, "source": "known"})
        for key, value, path in walk_nested(event):
            if key in GENERIC_CACHE_KEYS and isinstance(value, int):
                fields.append({"event_index": event_index, "path": path, "value": value, "source": "generic"})
    deduped: list[dict[str, Any]] = []
    seen = set()
    for field in fields:
        marker = (field["event_index"], field["path"], field["value"], field["source"])
        if marker not in seen:
            seen.add(marker)
            deduped.append(field)
    return {"fields": deduped}


def json_pointer(value: Any, pointer: str) -> Any:
    current = value
    for part in pointer.strip("/").split("/") if pointer else []:
        if isinstance(current, dict) and part in current:
            current = current[part]
        else:
            return None
    return current


def walk_nested(value: Any, path: str = ""):
    if isinstance(value, dict):
        for key, child in value.items():
            child_path = f"{path}/{key}"
            yield key, child, child_path
            yield from walk_nested(child, child_path)
    elif isinstance(value, list):
        for index, child in enumerate(value):
            yield from walk_nested(child, f"{path}/{index}")


def is_cache_read_field(path: str) -> bool:
    return path.endswith("/cached_tokens") or path.endswith("/cache_read_input_tokens") or path.endswith("/cachedContentTokenCount")


def max_positive(values: list[int]) -> int:
    positives = [value for value in values if value > 0]
    return max(positives) if positives else 0


def run_check(args: argparse.Namespace, secret_reader: SecretReader | None = None) -> dict[str, Any]:
    validate_required(args)
    offline_gate(args)
    body = read_body_once(args.body_file)
    body_sha256 = hashlib.sha256(body).hexdigest()
    headers, secrets = build_headers(args, secret_reader or SecretReader())
    attempts = []
    for index in range(args.repeat):
        if index > 0 and args.delay_seconds > 0:
            time.sleep(args.delay_seconds)
        response = post_once(args.url, headers, body, args.timeout_seconds, secrets)
        response["attempt"] = index + 1
        response["body_sha256"] = body_sha256
        response["body_bytes"] = len(body)
        attempts.append(response)
    result = {
        "shape": args.shape,
        "url": redact(args.url, secrets),
        "repeat": args.repeat,
        "body_sha256": body_sha256,
        "body_bytes": len(body),
        "attempts": attempts,
    }
    if args.expect_warm_cache and args.repeat >= 2 and attempts[1].get("cached_tokens", 0) <= 0:
        raise LiveRuntimeError("expected warm cache evidence but attempt 2 had no positive cached-token field")
    return result


def render_human(result: dict[str, Any]) -> str:
    lines = [
        "Prompt Cache Live Check",
        f"Shape: {result['shape']}",
        f"URL: {result['url']}",
        f"Body: bytes={result['body_bytes']} sha256={result['body_sha256']}",
        "Attempts:",
    ]
    for attempt in result["attempts"]:
        lines.append(
            f"  {attempt['attempt']}: status={attempt['status_code']} cached_tokens={attempt.get('cached_tokens', 0)} fields={len(attempt['usage']['fields'])}"
        )
        for field in attempt["usage"]["fields"]:
            lines.append(f"    {field['path']}={field['value']} ({field['source']})")
    return "\n".join(lines) + "\n"


def run_self_test() -> None:
    fixture_root = Path(__file__).resolve().parent / "fixtures" / "prompt_cache_audit"
    assert json.loads((fixture_root / "live_offline_body.json").read_text(encoding="utf-8"))["model"] == "test-model"
    fixture_sse = (fixture_root / "live_sse_usage.txt").read_text(encoding="utf-8")
    secret = "sk-testSecretOnlyForRedaction123"
    assert secret not in redact(f"Authorization: Bearer {secret}", [secret])
    assert parse_header("x-test=value") == ("x-test", "value")
    try:
        parse_header("authorization=Bearer nope")
    except LiveCheckError:
        pass
    else:
        raise AssertionError("secret header was accepted")
    sse = fixture_sse
    events = parse_sse_json_events(sse)
    usage = collect_usage(events)
    paths = {field["path"]: field["value"] for field in usage["fields"]}
    assert paths["/response/usage/input_tokens_details/cached_tokens"] == 7, paths
    assert paths["/response/usage/cache_write_tokens"] == 11, paths
    chat = parse_response_body(b'{"usage":{"prompt_tokens_details":{"cached_tokens":5},"total_tokens":9}}', "application/json")
    chat_usage = collect_usage(chat)
    assert any(field["path"] == "/usage/prompt_tokens_details/cached_tokens" and field["value"] == 5 for field in chat_usage["fields"]), chat_usage
    body = b'{"model":"test","input":"stable"}'
    assert hashlib.sha256(body).hexdigest() == hashlib.sha256(body).hexdigest()
    ns = argparse.Namespace(
        self_test=False,
        url="https://example.invalid",
        shape="responses",
        body_file="/should/not/read",
        repeat=2,
        timeout_seconds=1,
        delay_seconds=0,
        allow_network=False,
        expect_warm_cache=False,
    )
    try:
        validate_required(ns)
        offline_gate(ns)
    except LiveCheckError as exc:
        assert "network disabled" in str(exc)
    else:
        raise AssertionError("offline gate did not fire")
    invalid_warm = argparse.Namespace(
        self_test=False,
        url="https://example.invalid",
        shape="responses",
        body_file="/should/not/read",
        repeat=1,
        timeout_seconds=1,
        delay_seconds=0,
        allow_network=True,
        expect_warm_cache=True,
    )
    try:
        run_check(invalid_warm, SecretReader())
    except LiveCheckError as exc:
        assert str(exc) == "--expect-warm-cache requires --repeat >= 2", str(exc)
        assert exc.exit_code == 2
    else:
        raise AssertionError("invalid warm-cache repeat was accepted")


def main(argv: list[str] | None = None) -> int:
    args = parse_args(sys.argv[1:] if argv is None else argv)
    if args.self_test:
        try:
            run_self_test()
        except AssertionError as exc:
            print(f"self-test failed: {exc}", file=sys.stderr)
            return 2
        print("live checker self-test passed")
        return 0
    try:
        result = run_check(args)
    except LiveCheckError as exc:
        print(redact(str(exc)), file=sys.stderr)
        return exc.exit_code
    if args.json:
        print(json.dumps(result, indent=2, sort_keys=True))
    else:
        print(render_human(result), end="")
    return 0


if __name__ == "__main__":
    sys.exit(main())
