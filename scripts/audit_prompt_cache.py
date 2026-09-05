#!/usr/bin/env python3
"""Static prompt-cache readiness audit for magi-code providers.

Credential-free, offline audit. Checks source evidence only; does not prove live
provider cache hits.
"""

from __future__ import annotations

import argparse
import datetime as _dt
import json
import re
import sys
import tempfile
from dataclasses import dataclass, asdict
from pathlib import Path
from typing import Iterable

SCHEMA_VERSION = 1

REQUIRED_FILES = {
    "agent_mod": Path("src/agent/mod.rs"),
    "agent_prompt": Path("src/agent/prompt.rs"),
    "provider_openai_bodies": Path("src/providers/openai/bodies.rs"),
    "provider_openai_compatible": Path("src/providers/openai/compatible.rs"),
    "provider_openai_headers": Path("src/providers/openai/headers.rs"),
    "provider_request": Path("src/providers/request.rs"),
    "provider_stream": Path("src/providers/stream/mod.rs"),
}

STATUS_ORDER = {"FAIL": 0, "WARN": 1, "PASS": 2, "N/A": 3}


@dataclass(frozen=True)
class Finding:
    id: str
    status: str
    severity: str
    category: str
    provider: str
    file: str
    line: int
    symbol: str
    evidence: str
    expected: str
    impact: str
    suggested_fix: str
    references: list[str]
    matched_text: str | None = None
    metadata: dict[str, object] | None = None

    def to_json(self) -> dict[str, object]:
        raw = asdict(self)
        return {key: value for key, value in raw.items() if value is not None}


class AuditError(Exception):
    pass


@dataclass(frozen=True)
class SourceFile:
    relative: str
    original: str
    production: str
    code: str

    def line_for(self, needle: str, fallback: int = 1) -> int:
        haystack = self.production if self.production else self.original
        index = haystack.find(needle)
        if index < 0:
            return fallback
        return haystack.count("\n", 0, index) + 1


def parse_args(argv: list[str]) -> argparse.Namespace:
    parser = argparse.ArgumentParser(
        description=(
            "Offline static audit for magi-code prompt-cache readiness across "
            "openai-codex and custom OpenAI-compatible providers."
        ),
        epilog=(
            "Examples:\n"
            "  python3 scripts/audit_prompt_cache.py --repo .\n"
            "  python3 scripts/audit_prompt_cache.py --repo . --json > /tmp/audit.json\n"
            "  python3 scripts/audit_prompt_cache.py --repo . --strict\n\n"
            "Statuses: PASS required static evidence exists; FAIL required evidence is "
            "missing; WARN evidence is incomplete or optional; N/A does not apply.\n"
            "Exit codes: 0 no FAIL; 1 FAIL or --strict WARN; 2 usage/internal/missing "
            "source file. JSON findings include id, status, severity, file, line, "
            "evidence, impact, and suggested_fix. Comments and cfg(test) code are not "
            "counted as implementation evidence."
        ),
        formatter_class=argparse.RawDescriptionHelpFormatter,
    )
    parser.add_argument("--repo", default=".", help="repository root to audit")
    parser.add_argument("--json", action="store_true", help="emit machine-readable JSON only")
    parser.add_argument("--strict", action="store_true", help="make WARN findings exit 1")
    parser.add_argument(
        "--include-warn-failures",
        action="store_true",
        help="include WARN in human summary failure count without changing JSON statuses",
    )
    parser.add_argument("--self-test", action="store_true", help="run stdlib self-tests and exit")
    return parser.parse_args(argv)


def strip_cfg_test_modules(text: str) -> str:
    marker = re.search(r"(?m)^\s*#\s*\[\s*cfg\s*\(\s*test\s*\)\s*\]\s*\n\s*mod\s+tests\s*\{", text)
    if marker:
        return text[: marker.start()]
    return text


def strip_rust_comments_preserve_offsets(text: str) -> str:
    out: list[str] = []
    i = 0
    state = "normal"
    while i < len(text):
        ch = text[i]
        nxt = text[i + 1] if i + 1 < len(text) else ""
        if state == "normal":
            if ch == '"':
                state = "string"
                out.append(ch)
                i += 1
            elif ch == "'":
                state = "char"
                out.append(ch)
                i += 1
            elif ch == "/" and nxt == "/":
                state = "line_comment"
                out.extend("  ")
                i += 2
            elif ch == "/" and nxt == "*":
                state = "block_comment"
                out.extend("  ")
                i += 2
            else:
                out.append(ch)
                i += 1
        elif state == "string":
            out.append(ch)
            if ch == "\\" and i + 1 < len(text):
                out.append(text[i + 1])
                i += 2
            elif ch == '"':
                state = "normal"
                i += 1
            else:
                i += 1
        elif state == "char":
            out.append(ch)
            if ch == "\\" and i + 1 < len(text):
                out.append(text[i + 1])
                i += 2
            elif ch == "'":
                state = "normal"
                i += 1
            else:
                i += 1
        elif state == "line_comment":
            if ch == "\n":
                state = "normal"
                out.append("\n")
            else:
                out.append(" ")
            i += 1
        elif state == "block_comment":
            if ch == "*" and nxt == "/":
                state = "normal"
                out.extend("  ")
                i += 2
            else:
                out.append("\n" if ch == "\n" else " ")
                i += 1
    return "".join(out)


def load_sources(repo: Path) -> dict[str, SourceFile]:
    if not repo.exists() or not repo.is_dir():
        raise AuditError(f"repo path is not a directory: {repo}")
    sources: dict[str, SourceFile] = {}
    for key, relative in REQUIRED_FILES.items():
        full_path = (repo / relative).resolve()
        try:
            full_path.relative_to(repo)
        except ValueError as exc:
            raise AuditError(f"resolved source file escapes repo: {relative}") from exc
        if not full_path.exists():
            raise AuditError(f"missing required source file: {relative}")
        try:
            original = full_path.read_text(encoding="utf-8")
        except OSError as exc:
            raise AuditError(f"failed to read {relative}: {exc}") from exc
        production = strip_cfg_test_modules(original)
        sources[key] = SourceFile(
            relative=relative.as_posix(),
            original=original,
            production=production,
            code=strip_rust_comments_preserve_offsets(production),
        )
    return sources


def extract_function(source: SourceFile, name: str) -> tuple[str, int]:
    match = re.search(rf"\bfn\s+{re.escape(name)}\s*\(", source.code)
    if not match:
        return "", 1
    brace = source.code.find("{", match.end())
    if brace < 0:
        return "", source.production.count("\n", 0, match.start()) + 1
    depth = 0
    for index in range(brace, len(source.code)):
        ch = source.code[index]
        if ch == "{":
            depth += 1
        elif ch == "}":
            depth -= 1
            if depth == 0:
                line = source.production.count("\n", 0, match.start()) + 1
                return source.code[match.start() : index + 1], line
    return source.code[match.start() :], source.production.count("\n", 0, match.start()) + 1


def has_all(text: str, needles: Iterable[str]) -> bool:
    return all(needle in text for needle in needles)


def finding(
    id_: str,
    status: str,
    severity: str,
    category: str,
    provider: str,
    source: SourceFile,
    line: int,
    symbol: str,
    evidence: str,
    expected: str,
    impact: str,
    suggested_fix: str,
    references: list[str],
    matched_text: str | None = None,
    metadata: dict[str, object] | None = None,
) -> Finding:
    return Finding(
        id=id_,
        status=status,
        severity=severity,
        category=category,
        provider=provider,
        file=source.relative,
        line=max(line, 1),
        symbol=symbol,
        evidence=evidence,
        expected=expected,
        impact=impact,
        suggested_fix=suggested_fix,
        references=references,
        matched_text=matched_text,
        metadata=metadata,
    )


def audit_sources(sources: dict[str, SourceFile]) -> list[Finding]:
    findings: list[Finding] = []
    agent = sources["agent_mod"]
    prompt = sources["agent_prompt"]
    bodies = sources["provider_openai_bodies"]
    compatible = sources["provider_openai_compatible"]
    headers = sources["provider_openai_headers"]
    request = sources["provider_request"]
    stream = sources["provider_stream"]

    initial_fn, initial_line = extract_function(agent, "build_initial_conversation")
    system_idx = initial_fn.find("ChatMessage::system")
    extend_idx = initial_fn.find("conversation.extend(replay.items)")
    user_idx = initial_fn.find("ChatMessage::user")
    if initial_fn and system_idx >= 0 and (extend_idx < 0 or system_idx < extend_idx) and (user_idx < 0 or system_idx < user_idx):
        status, severity, evidence = "PASS", "info", "system message is pushed before replay and current user items"
        matched = "ChatMessage::system"
    else:
        status, severity, evidence = "FAIL", "error", "system message is not statically proven before replay/current user items"
        matched = None
    findings.append(
        finding(
            "stable_prefix.system_first",
            status,
            severity,
            "stable_prefix",
            "all",
            agent,
            agent.line_for("ChatMessage::system", initial_line),
            "build_initial_conversation",
            evidence,
            "system prompt is first stable provider conversation item",
            "Unstable ordering reduces provider prompt-cache hit probability and can shift cache prefix boundaries.",
            "Push ChatMessage::system(self.system_prompt.clone()) before replay and user items.",
            ["src/agent/mod.rs"],
            matched,
        )
    )

    if initial_fn and extend_idx >= 0 and user_idx >= 0 and extend_idx < user_idx:
        status, severity, evidence = "PASS", "info", "current user prompt is appended after replay items"
        matched = "conversation.extend(replay.items)"
    else:
        status, severity, evidence = "FAIL", "error", "current user prompt is not statically proven after replay items"
        matched = None
    findings.append(
        finding(
            "stable_prefix.user_after_replay",
            status,
            severity,
            "stable_prefix",
            "all",
            agent,
            agent.line_for("conversation.extend(replay.items)", initial_line),
            "build_initial_conversation",
            evidence,
            "current user prompt follows stable system/replay material",
            "Putting volatile current input before stable material breaks cacheable prefix reuse.",
            "Append ChatMessage::user(prompt.to_string()) only after replay items are extended.",
            ["src/agent/mod.rs"],
            matched,
        )
    )

    prompt_fn, prompt_line = extract_function(prompt, "build_system_prompt_from_templates")
    ephemeral_pattern = re.compile(
        r"\b(SystemTime|Instant::now|thread_rng|random|Uuid|session_id|account_id|auth|current_dir|env::var|chrono|Utc::now)\b",
        re.IGNORECASE,
    )
    ephemeral = ephemeral_pattern.search(prompt_fn)
    if prompt_fn and not ephemeral:
        status, severity, evidence = "PASS", "info", "prompt builder has no obvious timestamp/random/session/account/cwd insertion"
        matched = "build_system_prompt_from_templates"
        line = prompt_line
    else:
        status, severity = "FAIL", "error"
        evidence = "prompt builder contains obvious ephemeral prefix material"
        matched = ephemeral.group(0) if ephemeral else None
        line = prompt.production.count("\n", 0, ephemeral.start()) + 1 if ephemeral else prompt_line
    findings.append(
        finding(
            "stable_prefix.no_obvious_ephemeral_prefix",
            status,
            severity,
            "stable_prefix",
            "all",
            prompt,
            line,
            "build_system_prompt_from_templates",
            evidence,
            "system prompt builder avoids volatile values in stable prefix",
            "Ephemeral prefix values cause cache misses even when semantic instructions do not change.",
            "Keep timestamps, random IDs, auth/account IDs, cwd-specific runtime data, and session IDs out of stable prompt fragments.",
            ["src/agent/prompt.rs"],
            matched,
        )
    )

    provider_request_struct, provider_request_line = extract_struct(request, "ProviderRequest")
    request_scope_pattern = re.compile(r"\b(prompt_cache_key|cache_scope|provider_cache|cache_key|cache_session|prompt_cache_scope)\b")
    request_scope = request_scope_pattern.search(provider_request_struct)
    if request_scope:
        status, severity, evidence, matched = "PASS", "info", "ProviderRequest exposes provider cache scope evidence", request_scope.group(0)
        line = request.production.count("\n", 0, request.code.find(request_scope.group(0))) + 1
    else:
        status, severity, evidence, matched = "FAIL", "error", "ProviderRequest lacks provider cache/session scope field or accessor", None
        line = provider_request_line
    findings.append(
        finding(
            "request.cache_scope",
            status,
            severity,
            "request_model",
            "all",
            request,
            line,
            "ProviderRequest",
            evidence,
            "request model carries stable non-secret provider cache scope",
            "Provider body builders cannot emit prompt_cache_key or equivalent cache scope without request-level data.",
            "Add a stable non-secret ProviderRequest cache scope field/accessor and propagate it from agent request construction.",
            ["src/providers/request.rs", "src/agent/mod.rs"],
            matched,
        )
    )

    responses_fn, responses_line = extract_function(bodies, "openai_compatible_responses_body")
    has_prompt_cache_key = '"prompt_cache_key"' in responses_fn or "prompt_cache_key" in responses_fn
    if has_prompt_cache_key and "request" in responses_fn:
        status, severity, evidence, matched = "PASS", "info", "custom Responses body includes prompt_cache_key evidence", "prompt_cache_key"
        line = bodies.line_for("prompt_cache_key", responses_line)
    else:
        status, severity, evidence, matched = "FAIL", "error", "prompt_cache_key not found in custom Responses body builder", None
        line = responses_line
    findings.append(
        finding(
            "responses.prompt_cache_key",
            status,
            severity,
            "provider_body",
            "custom-responses",
            bodies,
            line,
            "openai_compatible_responses_body",
            evidence,
            "request cache scope propagates as prompt_cache_key when available",
            "Responses providers cannot get provider-side prompt-cache hits from stable scope.",
            "Emit prompt_cache_key from ProviderRequest cache scope in openai_compatible_responses_body.",
            ["src/providers/request.rs", "src/providers/openai/bodies.rs"],
            matched,
        )
    )

    codex_fn, codex_line = extract_function(bodies, "codex_responses_body")
    codex_headers_fn, _ = extract_function(headers, "codex_sse_headers")
    codex_scope_pattern = re.compile(r"prompt_cache_key|prompt-cache|cache_scope|cache-scope|prompt_cache_scope|cache_session")
    codex_scope = codex_scope_pattern.search(codex_fn + "\n" + codex_headers_fn)
    if codex_scope:
        status, severity, evidence, matched = "WARN", "warning", "Codex body/header includes prompt_cache_key, but backend cache-key contract is not publicly verified", codex_scope.group(0)
        line = codex_line + codex_fn.count("\n", 0, codex_scope.start()) if codex_scope.group(0) in codex_fn else codex_line
    else:
        status, severity, evidence, matched = "FAIL", "error", "Codex request body/headers lack chosen stable cache-scope field or header", None
        line = codex_line
    findings.append(
        finding(
            "codex.cache_scope",
            status,
            severity,
            "provider_body",
            "openai-codex",
            bodies,
            line,
            "codex_responses_body/codex_sse_headers",
            evidence,
            "Codex cache scope is documented but its backend acceptance and scope are unverified",
            "Static source evidence must not be presented as verified Codex cache behavior.",
            "Obtain an authoritative Codex contract or scrubbed credentialed capture before changing wire shape.",
            ["src/providers/request.rs", "src/providers/openai/bodies.rs", "src/providers/openai/headers.rs"],
            matched,
        )
    )

    chat_fn, chat_line = extract_function(bodies, "openai_compatible_chat_completions_body")
    if "stream_options" in chat_fn and "include_usage" in chat_fn:
        status, severity, evidence, matched = "PASS", "info", "Chat Completions body requests stream usage telemetry", "stream_options.include_usage"
        line = bodies.line_for("stream_options", chat_line)
    else:
        status, severity, evidence, matched = "WARN", "warning", "Chat Completions body does not explicitly request stream_options.include_usage", None
        line = chat_line
    findings.append(
        finding(
            "chat.stream_usage",
            status,
            severity,
            "provider_body",
            "custom-chat-completions",
            bodies,
            line,
            "openai_compatible_chat_completions_body",
            evidence,
            "streaming Chat Completions request asks provider to include usage telemetry",
            "Some providers omit final usage blocks unless stream_options.include_usage is set, hiding cached-token telemetry.",
            "Add stream_options: {include_usage: true} for streaming Chat Completions if provider-compatible.",
            ["src/providers/openai/bodies.rs", "src/providers/stream/mod.rs"],
            matched,
        )
    )

    parse_usage_fn, parse_usage_line = extract_function(stream, "parse_usage")
    if "input_tokens_details" in parse_usage_fn and "cached_tokens" in parse_usage_fn:
        status, severity, evidence, matched = "PASS", "info", "usage parser reads input_tokens_details.cached_tokens", "input_tokens_details.cached_tokens"
        line = stream.line_for("input_tokens_details", parse_usage_line)
    else:
        status, severity, evidence, matched = "FAIL", "error", "usage parser does not read input_tokens_details.cached_tokens", None
        line = parse_usage_line
    findings.append(
        finding(
            "usage.cached_tokens.responses",
            status,
            severity,
            "usage_parser",
            "responses",
            stream,
            line,
            "parse_usage",
            evidence,
            "Responses cached token telemetry maps to Usage.cache_read",
            "Provider cache hits may occur but remain invisible in runtime usage reporting.",
            "Parse usage.input_tokens_details.cached_tokens and response.usage.input_tokens_details.cached_tokens into cache_read.",
            ["src/providers/stream/mod.rs"],
            matched,
        )
    )

    if "prompt_tokens_details" in parse_usage_fn and "cached_tokens" in parse_usage_fn:
        status, severity, evidence, matched = "PASS", "info", "usage parser reads prompt_tokens_details.cached_tokens", "prompt_tokens_details.cached_tokens"
        line = stream.line_for("prompt_tokens_details", parse_usage_line)
    else:
        status, severity, evidence, matched = "FAIL", "error", "usage parser does not read prompt_tokens_details.cached_tokens", None
        line = parse_usage_line
    findings.append(
        finding(
            "usage.cached_tokens.chat",
            status,
            severity,
            "usage_parser",
            "custom-chat-completions",
            stream,
            line,
            "parse_usage",
            evidence,
            "Chat Completions cached token telemetry maps to Usage.cache_read",
            "Chat Completions prompt-cache hits are not reflected in Usage.cache_read.",
            "Parse usage.prompt_tokens_details.cached_tokens into cache_read, falling back alongside input_tokens_details.",
            ["src/providers/stream/mod.rs"],
            matched,
        )
    )

    if "cache_write_tokens" in parse_usage_fn and "input_tokens_details" in parse_usage_fn and "prompt_tokens_details" in parse_usage_fn:
        status, severity, evidence, matched = "PASS", "info", "usage parser reads root and nested cache-write token locations", "cache_write_tokens"
        line = parse_usage_line + parse_usage_fn.count("\n", 0, parse_usage_fn.find("cache_write_tokens"))
    else:
        status, severity, evidence, matched = "FAIL", "error", "usage parser does not read cache_write_tokens", None
        line = parse_usage_line
    findings.append(
        finding(
            "usage.cache_write",
            status,
            severity,
            "usage_parser",
            "responses",
            stream,
            line,
            "parse_usage",
            evidence,
            "provider cache-write token telemetry maps to Usage.cache_write",
            "Cache population telemetry remains hidden from users and diagnostics.",
            "Parse cache_write_tokens into Usage.cache_write.",
            ["src/providers/stream/mod.rs"],
            matched,
        )
    )

    context_fn, context_line = extract_function(agent, "record_context_cache")
    local_context_evidence = "ContextCache" in agent.code and "SessionEventKind::ContextCache" in context_fn
    if local_context_evidence:
        status, severity, evidence, matched = "PASS", "info", "ContextCache is present only in local record_context_cache/session event path", "ContextCache"
        line = agent.line_for("record_context_cache", context_line)
    elif not context_fn and "ContextCache" not in agent.code:
        status, severity, evidence, matched = "N/A", "info", "no automatic local ContextCache recorder found in agent source; local snapshots are not provider prompt-cache evidence", None
        line = 1
    else:
        status, severity, evidence, matched = "WARN", "warning", "local ContextCache separation evidence not found", None
        line = context_line
    findings.append(
        finding(
            "context_cache.separation",
            status,
            severity,
            "local_cache",
            "local-only",
            agent,
            line,
            "record_context_cache",
            evidence,
            "local ContextCache is classified separately from provider prompt cache",
            "Confusing local persistence with provider prompt cache can mask missing provider-side implementation.",
            "Keep local context cache diagnostics separate; do not count ContextCache as prompt_cache_key/cache-scope support.",
            ["src/agent/mod.rs", "src/context"],
            matched,
            {"classification": "local-only"},
        )
    )

    has_route_split = has_all(compatible.code, ["use_responses_endpoint", "chat_completions_url", "responses_url"])
    if has_route_split:
        status, severity, evidence, matched = "PASS", "info", "custom provider route split uses use_responses_endpoint for Responses vs Chat Completions", "use_responses_endpoint"
        line = compatible.line_for("use_responses_endpoint")
    else:
        status, severity, evidence, matched = "FAIL", "error", "custom provider Responses vs Chat Completions route split not found", None
        line = 1
    findings.append(
        finding(
            "custom.provider.classification",
            status,
            severity,
            "provider_routing",
            "custom",
            compatible,
            line,
            "OpenAiCompatibleProvider::build_http_request",
            evidence,
            "custom provider shape is classifiable as Responses or Chat Completions",
            "Audit would mislabel Chat-only custom providers as missing Responses prompt_cache_key support.",
            "Keep use_responses_endpoint split explicit and report chat/responses criteria separately.",
            ["src/providers/openai/compatible.rs"],
            matched,
        )
    )

    return findings


def extract_struct(source: SourceFile, name: str) -> tuple[str, int]:
    match = re.search(rf"\bstruct\s+{re.escape(name)}\b", source.code)
    if not match:
        return "", 1
    brace = source.code.find("{", match.end())
    if brace < 0:
        return "", source.production.count("\n", 0, match.start()) + 1
    depth = 0
    for index in range(brace, len(source.code)):
        ch = source.code[index]
        if ch == "{":
            depth += 1
        elif ch == "}":
            depth -= 1
            if depth == 0:
                line = source.production.count("\n", 0, match.start()) + 1
                return source.code[match.start() : index + 1], line
    return source.code[match.start() :], source.production.count("\n", 0, match.start()) + 1


def overall_status(findings: list[Finding], strict: bool) -> str:
    if any(f.status == "FAIL" for f in findings):
        return "FAIL"
    if strict and any(f.status == "WARN" for f in findings):
        return "FAIL"
    if any(f.status == "WARN" for f in findings):
        return "WARN"
    return "PASS"


def audit(repo: Path, strict: bool) -> dict[str, object]:
    sources = load_sources(repo)
    findings = audit_sources(sources)
    return {
        "schema_version": SCHEMA_VERSION,
        "repo": str(repo),
        "generated_at": _dt.datetime.now(_dt.timezone.utc).replace(microsecond=0).isoformat().replace("+00:00", "Z"),
        "overall_status": overall_status(findings, strict),
        "strict": strict,
        "findings": [f.to_json() for f in findings],
    }


def render_human(result: dict[str, object], include_warn_failures: bool) -> str:
    findings = [Finding(**{k: v for k, v in item.items() if k in Finding.__dataclass_fields__}) for item in result["findings"]]  # type: ignore[index]
    counts = {status: sum(1 for finding in findings if finding.status == status) for status in ["PASS", "WARN", "FAIL", "N/A"]}
    failure_count = counts["FAIL"] + (counts["WARN"] if include_warn_failures else 0)
    lines = [
        "Prompt Cache Static Audit",
        f"Repo: {result['repo']}",
        f"Overall: {result['overall_status']}",
        f"Findings: PASS={counts['PASS']} WARN={counts['WARN']} FAIL={counts['FAIL']} N/A={counts['N/A']} failure_count={failure_count}",
        "",
    ]
    for item in sorted(findings, key=lambda f: (STATUS_ORDER.get(f.status, 9), f.id)):
        lines.extend(
            [
                f"[{item.status}] {item.id} ({item.severity})",
                f"  where: {item.file}:{item.line} {item.symbol}",
                f"  evidence: {item.evidence}",
                f"  impact: {item.impact}",
                f"  fix: {item.suggested_fix}",
            ]
        )
    return "\n".join(lines) + "\n"


def exit_code_for(result: dict[str, object], strict: bool) -> int:
    findings = result["findings"]  # type: ignore[index]
    if any(item["status"] == "FAIL" for item in findings):  # type: ignore[index]
        return 1
    if strict and any(item["status"] == "WARN" for item in findings):  # type: ignore[index]
        return 1
    return 0


def write_fixture_repo(root: Path, *, user_first: bool = False, ephemeral: bool = False) -> None:
    (root / "src/agent").mkdir(parents=True)
    (root / "src/providers").mkdir(parents=True)
    conversation = """
fn build_initial_conversation(&self, prompt: &str, session: Option<&Session>) -> anyhow::Result<InitialConversation> {
    let replay = build_conversation_replay(session)?;
    let mut conversation = Vec::new();
    conversation.push(ProviderConversationItem::Message(ChatMessage::system(self.system_prompt.clone())));
    conversation.extend(replay.items);
    conversation.push(ProviderConversationItem::Message(ChatMessage::user(prompt.to_string())));
    Ok(InitialConversation { conversation, session_read_diagnostics: replay.session_read_diagnostics })
}
"""
    if user_first:
        conversation = conversation.replace(
            "conversation.push(ProviderConversationItem::Message(ChatMessage::system(self.system_prompt.clone())));\n    conversation.extend(replay.items);\n    conversation.push(ProviderConversationItem::Message(ChatMessage::user(prompt.to_string())));",
            "conversation.push(ProviderConversationItem::Message(ChatMessage::user(prompt.to_string())));\n    conversation.push(ProviderConversationItem::Message(ChatMessage::system(self.system_prompt.clone())));\n    conversation.extend(replay.items);",
        )
    (root / "src/agent/mod.rs").write_text(conversation, encoding="utf-8")
    ephem = "let _now = SystemTime::now();" if ephemeral else ""
    (root / "src/agent/prompt.rs").write_text(
        f"""
fn build_system_prompt_from_templates(prompt_dir: Option<&Path>, defaults: &PromptTemplateDefaults<'_>, instructions: &[InstructionFile], skills: &SkillDiscovery, subagents_section: Option<&str>) -> anyhow::Result<String> {{
    {ephem}
    let system = String::from("SYSTEM");
    Ok(join_prompt_sections([system]))
}}
""",
        encoding="utf-8",
    )
    (root / "src/providers/request.rs").write_text(
        "pub struct ProviderRequest { pub model: String, pub prompt_cache_key: Option<String> }",
        encoding="utf-8",
    )
    (root / "src/providers/openai").mkdir(parents=True)
    (root / "src/providers/openai/bodies.rs").write_text(
        """
pub(crate) fn openai_compatible_chat_completions_body(model: &str, request: &ProviderRequest) -> Value {
    json!({"model": model, "stream_options": {"include_usage": true}})
}
pub(crate) fn openai_compatible_responses_body(model: &str, request: &ProviderRequest) -> Value {
    json!({"model": model, "prompt_cache_key": request.prompt_cache_key})
}
pub(crate) fn codex_responses_body(model: &str, request: &ProviderRequest) -> Value {
    json!({"model": model, "prompt_cache_key": request.prompt_cache_key})
}
""",
        encoding="utf-8",
    )
    (root / "src/providers/openai/headers.rs").write_text(
        """
fn codex_sse_headers(token: &str, account_id: &str) -> BTreeMap<String, String> { BTreeMap::new() }
""",
        encoding="utf-8",
    )
    (root / "src/providers/openai/compatible.rs").write_text(
        """
struct OpenAiCompatibleProvider { use_responses_endpoint: bool, chat_completions_url: String, responses_url: String }
""",
        encoding="utf-8",
    )
    (root / "src/providers/stream").mkdir()
    (root / "src/providers/stream/mod.rs").write_text(
        """
fn parse_usage(value: &Value) -> Option<Usage> {
    let usage = value.pointer("/usage")?;
    let cache_read = usage.get("input_tokens_details").and_then(|d| d.get("cached_tokens"))
        .or_else(|| usage.get("prompt_tokens_details").and_then(|d| d.get("cached_tokens")))?;
    let cache_write = usage.get("cache_write_tokens")
        .or_else(|| usage.get("input_tokens_details").and_then(|d| d.get("cache_write_tokens")))
        .or_else(|| usage.get("prompt_tokens_details").and_then(|d| d.get("cache_write_tokens")));
    Some(Usage::default())
}
""",
        encoding="utf-8",
    )


def run_self_test() -> None:
    fixture_root = Path(__file__).resolve().parent / "fixtures" / "prompt_cache_audit"
    assert (fixture_root / "stable_prefix_good" / "agent_mod.rs").read_text(encoding="utf-8").find("ChatMessage::system") >= 0
    assert (fixture_root / "stable_prefix_bad_user_first" / "agent_mod.rs").read_text(encoding="utf-8").find("ChatMessage::user") >= 0
    assert (fixture_root / "stable_prefix_bad_ephemeral" / "prompt.rs").read_text(encoding="utf-8").find("SystemTime::now") >= 0
    stripped = strip_rust_comments_preserve_offsets('// prompt_cache_key\nlet x = "prompt_cache_key";')
    assert "//" not in stripped
    assert '"prompt_cache_key"' in stripped
    with tempfile.TemporaryDirectory() as temp_dir:
        good = Path(temp_dir) / "good"
        write_fixture_repo(good)
        good_result = audit(good.resolve(), strict=False)
        assert good_result["overall_status"] == "WARN", good_result
        assert sum(item["status"] == "WARN" for item in good_result["findings"]) == 1, good_result
        assert all(item["status"] in {"PASS", "WARN", "N/A"} for item in good_result["findings"]), good_result
        statuses = {item["id"]: item["status"] for item in good_result["findings"]}  # type: ignore[index]
        assert statuses["stable_prefix.system_first"] == "PASS", statuses
        assert statuses["stable_prefix.user_after_replay"] == "PASS", statuses
        assert statuses["stable_prefix.no_obvious_ephemeral_prefix"] == "PASS", statuses
        findings = {item["id"]: item for item in good_result["findings"]}  # type: ignore[index]
        assert findings["codex.cache_scope"]["file"] == "src/providers/openai/bodies.rs", findings["codex.cache_scope"]
        assert findings["codex.cache_scope"]["line"] == 9, findings["codex.cache_scope"]
        assert findings["usage.cached_tokens.responses"]["file"] == "src/providers/stream/mod.rs", findings["usage.cached_tokens.responses"]
        assert findings["usage.cached_tokens.responses"]["line"] == 4, findings["usage.cached_tokens.responses"]
        assert findings["usage.cached_tokens.chat"]["file"] == "src/providers/stream/mod.rs", findings["usage.cached_tokens.chat"]
        assert findings["usage.cached_tokens.chat"]["line"] == 5, findings["usage.cached_tokens.chat"]
        assert findings["usage.cache_write"]["file"] == "src/providers/stream/mod.rs", findings["usage.cache_write"]
        assert findings["usage.cache_write"]["line"] == 6, findings["usage.cache_write"]
        assert statuses["usage.cached_tokens.chat"] == "PASS", statuses
        assert statuses["codex.cache_scope"] == "WARN", statuses
        assert statuses["context_cache.separation"] == "N/A", statuses

        agent_path = good / "src/agent/mod.rs"
        conversation = agent_path.read_text(encoding="utf-8")
        agent_path.write_text(conversation + """
fn record_context_cache() {
    let cache = ContextCache::new(PathBuf::new());
    try_record_session_event(session, cwd, SessionEventKind::ContextCache, json!({"status":"hit"}));
}
""", encoding="utf-8")
        statuses = {item["id"]: item["status"] for item in audit(good.resolve(), strict=False)["findings"]}
        assert statuses["context_cache.separation"] == "PASS", statuses
        agent_path.write_text(conversation + "fn record_context_cache() {}", encoding="utf-8")
        statuses = {item["id"]: item["status"] for item in audit(good.resolve(), strict=False)["findings"]}
        assert statuses["context_cache.separation"] == "WARN", statuses

        bad_user = Path(temp_dir) / "bad_user"
        write_fixture_repo(bad_user, user_first=True)
        statuses = {item["id"]: item["status"] for item in audit(bad_user.resolve(), strict=False)["findings"]}  # type: ignore[index]
        assert statuses["stable_prefix.system_first"] == "FAIL", statuses
        assert statuses["stable_prefix.user_after_replay"] == "FAIL", statuses

        bad_ephemeral = Path(temp_dir) / "bad_ephemeral"
        write_fixture_repo(bad_ephemeral, ephemeral=True)
        statuses = {item["id"]: item["status"] for item in audit(bad_ephemeral.resolve(), strict=False)["findings"]}  # type: ignore[index]
        assert statuses["stable_prefix.no_obvious_ephemeral_prefix"] == "FAIL", statuses


def main(argv: list[str] | None = None) -> int:
    args = parse_args(sys.argv[1:] if argv is None else argv)
    if args.self_test:
        try:
            run_self_test()
        except AssertionError as exc:
            print(f"self-test failed: {exc}", file=sys.stderr)
            return 2
        print("static audit self-test passed")
        return 0
    repo = Path(args.repo).expanduser().resolve()
    try:
        result = audit(repo, args.strict)
    except AuditError as exc:
        print(f"audit error: {exc}", file=sys.stderr)
        return 2
    if args.json:
        print(json.dumps(result, indent=2, sort_keys=True))
    else:
        print(render_human(result, args.include_warn_failures), end="")
    return exit_code_for(result, args.strict)


if __name__ == "__main__":
    sys.exit(main())
