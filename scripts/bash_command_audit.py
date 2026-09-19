#!/usr/bin/env python3
"""Find repeated Bash tool-call patterns in magi-code session history."""

from __future__ import annotations

import argparse
import hashlib
import json
import re
import sys
from collections import Counter, defaultdict
from dataclasses import dataclass, field
from datetime import datetime, timezone
from pathlib import Path

DEFAULT_SESSIONS = Path.home() / ".magi-code" / "sessions"
DEFAULT_OUTPUT = Path.cwd() / "bash-command-audit.md"
MODEL = "jev-latest"


@dataclass
class Command:
    text: str
    normalized: str
    session: str
    source: Path
    timestamp: str
    cwd: str


@dataclass
class Cluster:
    representative: str
    commands: list[Command] = field(default_factory=list)
    reusable_scores: list[float] = field(default_factory=list)
    script_scores: list[float] = field(default_factory=list)
    batch_scores: list[float] = field(default_factory=list)


def normalize(command: str) -> str:
    value = command.strip()
    value = re.sub(r"/Users/[^/\s'\"]+", "$HOME", value)
    value = re.sub(r"\b[0-9a-f]{8}-[0-9a-f-]{27,}\b", "<UUID>", value, flags=re.I)
    value = re.sub(r"\b[0-9a-f]{12,}\b", "<HEX>", value, flags=re.I)
    value = re.sub(r"(?<![\w.])-?\d+(?:\.\d+)?(?![\w.])", "<N>", value)
    return re.sub(r"[ \t]+", " ", value)


def session_files(root: Path) -> list[Path]:
    return sorted(path for path in root.rglob("*.jsonl") if path.is_file())


def extract_commands(root: Path) -> tuple[list[Command], int]:
    commands: list[Command] = []
    invalid_lines = 0
    for path in session_files(root):
        with path.open(encoding="utf-8", errors="replace") as stream:
            for line in stream:
                try:
                    event = json.loads(line)
                except json.JSONDecodeError:
                    invalid_lines += 1
                    continue
                if event.get("event_type") != "tool_call":
                    continue
                payload = event.get("payload", {})
                if payload.get("name") != "bash":
                    continue
                command = payload.get("arguments", {}).get("command")
                if not isinstance(command, str) or not command.strip():
                    continue
                commands.append(Command(
                    text=command.strip(),
                    normalized=normalize(command),
                    session=str(event.get("session_id", path.stem)),
                    source=path,
                    timestamp=str(event.get("timestamp", "")),
                    cwd=str(event.get("cwd", "")),
                ))
    return commands, invalid_lines


def classify(
    unique_commands: list[tuple[str, list[Command]]],
    cache_path: Path,
    max_candidates: int,
) -> list[Cluster]:
    try:
        from typesafe_sdk import Choice, Noul, TypeSafeClient
    except ModuleNotFoundError as error:
        raise SystemExit("Missing typesafe-sdk. Install with: python3 -m pip install typesafe-sdk") from error

    cache: dict[str, dict] = {}
    if cache_path.exists():
        cache = json.loads(cache_path.read_text(encoding="utf-8"))

    clusters: list[Cluster] = []
    with TypeSafeClient(model=MODEL) as client:
        for index, (normalized, occurrences) in enumerate(unique_commands, 1):
            key = hashlib.sha256(normalized.encode()).hexdigest()
            cached = cache.get(key)
            candidate_clusters = sorted(
                range(len(clusters)),
                key=lambda item: len(clusters[item].commands),
                reverse=True,
            )[:max_candidates]
            criteria = {
                f"cluster_{item}": clusters[item].representative[:500]
                for item in candidate_clusters
            }
            criteria["new_pattern"] = "No existing pattern performs substantially the same task."

            if cached is None or cached.get("candidates") != criteria:
                response = client.system_one(
                    state={"bash_command": normalized},
                    questions={
                        "pattern": Choice(
                            instructions=(
                                "Which existing Bash command pattern performs substantially the same task as "
                                "`bash_command`? Ignore concrete paths, filenames, identifiers, and numeric values. "
                                "Choose new_pattern when intent or workflow differs."
                            ),
                            criteria=criteria,
                        ),
                        "reusable": Noul(instructions=(
                            "Would replacing `bash_command` with a durable parameterized script likely save repeated "
                            "custom shell logic across coding-agent sessions? Routine single commands do not qualify."
                        )),
                        "embedded_script": Noul(instructions=(
                            "Does `bash_command` embed a Python, Ruby, Node, Perl, awk, or other substantial inline program?"
                        )),
                        "shell_batch": Noul(instructions=(
                            "Does `bash_command` batch multiple meaningful operations using shell control flow, pipelines, "
                            "heredocs, loops, or fail-fast setup such as set -e?"
                        )),
                    },
                )
                selected = response.answers["pattern"]
                cached = {
                    "candidates": criteria,
                    "choice": selected.choice,
                    "confidence": selected.confidence,
                    "reusable": response.answers["reusable"].noul,
                    "embedded_script": response.answers["embedded_script"].noul,
                    "shell_batch": response.answers["shell_batch"].noul,
                }
                cache[key] = cached
                cache_path.parent.mkdir(parents=True, exist_ok=True)
                cache_path.write_text(json.dumps(cache, indent=2, sort_keys=True) + "\n", encoding="utf-8")

            choice = cached["choice"]
            if choice == "new_pattern" or choice not in criteria:
                cluster = Cluster(representative=normalized)
                clusters.append(cluster)
            else:
                cluster = clusters[int(choice.removeprefix("cluster_"))]
            cluster.commands.extend(occurrences)
            cluster.reusable_scores.append(float(cached["reusable"]))
            cluster.script_scores.append(float(cached["embedded_script"]))
            cluster.batch_scores.append(float(cached["shell_batch"]))
            print(f"[{index}/{len(unique_commands)}] {len(occurrences)} use(s) -> {choice}", file=sys.stderr)
    return clusters


def mean(values: list[float]) -> float:
    return sum(values) / len(values) if values else 0.0


def display_scores(cluster: Cluster) -> tuple[float, float, float]:
    if cluster.reusable_scores:
        return mean(cluster.reusable_scores), mean(cluster.script_scores), mean(cluster.batch_scores)
    text = cluster.representative
    embedded = float(bool(re.search(r"(?:python\d*|node|ruby|perl)\s+-|(?:python\d*|node|ruby|perl).*<<|\bawk\b", text)))
    batch = float(bool(re.search(r"\bset\s+-[^\n]*e|<<['\"]?\w+|\b(?:for|while|if)\b|\n|&&|;", text)))
    return max(embedded, batch), embedded, batch


def fence(text: str) -> str:
    marker = "```" if "```" not in text else "````"
    return f"{marker}bash\n{text}\n{marker}"


def serialize(clusters: list[Cluster], command_count: int, file_count: int, invalid_lines: int) -> dict:
    ranked = sorted(
        clusters,
        key=lambda cluster: (len(cluster.commands), display_scores(cluster)[0]),
        reverse=True,
    )
    return {
        "generated": datetime.now(timezone.utc).isoformat(),
        "semantic_scores": any(cluster.reusable_scores for cluster in clusters),
        "summary": {
            "sessions": file_count,
            "commands": command_count,
            "patterns": len(ranked),
            "malformed_lines": invalid_lines,
        },
        "patterns": [
            {
                "rank": rank,
                "uses": len(cluster.commands),
                "sessions": len({command.session for command in cluster.commands}),
                "reusable": display_scores(cluster)[0],
                "embedded_script": display_scores(cluster)[1],
                "shell_batch": display_scores(cluster)[2],
                "representative": cluster.representative,
                "variants": [
                    {"command": command, "uses": count}
                    for command, count in Counter(item.text for item in cluster.commands).most_common()
                ],
            }
            for rank, cluster in enumerate(ranked, 1)
        ],
    }


def render(clusters: list[Cluster], command_count: int, file_count: int, invalid_lines: int) -> str:
    ranked = sorted(
        clusters,
        key=lambda cluster: (len(cluster.commands), mean(cluster.reusable_scores)),
        reverse=True,
    )
    lines = [
        "# Bash command repetition audit",
        "",
        f"Generated: {datetime.now(timezone.utc).isoformat()}",
        f"Sessions scanned: {file_count}",
        f"Bash tool calls: {command_count}",
        f"Semantic patterns: {len(ranked)}",
        f"Malformed JSONL lines skipped: {invalid_lines}",
        "",
        "Ranked by total occurrences, then reusable-script score. Jev groups intent while code counts exact usage.",
        "",
    ]
    for rank, cluster in enumerate(ranked, 1):
        exact = Counter(command.text for command in cluster.commands)
        sessions = {command.session for command in cluster.commands}
        lines.extend([
            f"## {rank}. {len(cluster.commands)} uses across {len(sessions)} sessions",
            "",
            f"- Reusable-script likelihood: {mean(cluster.reusable_scores):.2f}",
            f"- Embedded-program likelihood: {mean(cluster.script_scores):.2f}",
            f"- Shell-batch likelihood: {mean(cluster.batch_scores):.2f}",
            f"- Exact variants: {len(exact)}",
            "",
            "Representative:",
            "",
            fence(cluster.representative),
            "",
            "Variants:",
            "",
        ])
        for command, count in exact.most_common(10):
            lines.extend([f"**{count}×**", "", fence(command), ""])
        if len(exact) > 10:
            lines.extend([f"_{len(exact) - 10} additional variants omitted._", ""])
    return "\n".join(lines)


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--sessions", type=Path, default=DEFAULT_SESSIONS)
    parser.add_argument("--output", type=Path, default=DEFAULT_OUTPUT)
    parser.add_argument("--json-output", type=Path, help="Write reusable viewer data as JSON")
    parser.add_argument("--cache", type=Path, default=Path.home() / ".cache/magi-bash-audit/jev.json")
    parser.add_argument("--max-candidates", type=int, default=200, choices=range(1, 255), metavar="1..254")
    parser.add_argument("--extract-only", action="store_true", help="Skip Jev and report exact normalized commands")
    args = parser.parse_args()

    if not args.sessions.is_dir():
        parser.error(f"sessions directory not found: {args.sessions}")
    files = session_files(args.sessions)
    commands, invalid_lines = extract_commands(args.sessions)
    grouped: dict[str, list[Command]] = defaultdict(list)
    for command in commands:
        grouped[command.normalized].append(command)
    unique = sorted(grouped.items(), key=lambda item: len(item[1]), reverse=True)

    if args.extract_only:
        clusters = [Cluster(representative=key, commands=value) for key, value in unique]
    else:
        clusters = classify(unique, args.cache, args.max_candidates)

    args.output.parent.mkdir(parents=True, exist_ok=True)
    args.output.write_text(render(clusters, len(commands), len(files), invalid_lines), encoding="utf-8")
    if args.json_output:
        args.json_output.parent.mkdir(parents=True, exist_ok=True)
        args.json_output.write_text(
            json.dumps(serialize(clusters, len(commands), len(files), invalid_lines), indent=2) + "\n",
            encoding="utf-8",
        )
    print(args.output)
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
