#!/usr/bin/env python3
"""Credential-free peak RSS profiling driver for magi-code maintainers."""

from __future__ import annotations

import argparse
import datetime as dt
import json
import os
import platform
import re
import subprocess
import sys
import tempfile
import time
from dataclasses import asdict, dataclass
from pathlib import Path

try:
    import resource
except ImportError:  # pragma: no cover - resource is Unix-only.
    resource = None  # type: ignore[assignment]

SCHEMA_VERSION = 1
DEFAULT_OUT_DIR = Path("target/profiling/memory")
SCENARIOS = {
    "startup_discovery": "profile_cpu_startup_discovery",
    "provider_sse_parser": "profile_cpu_sse_parser",
    "rendering_heavy_transcript": "profile_cpu_rendering_heavy_transcript",
    "tui_streaming_simulation": "profile_cpu_tui_streaming_simulation",
    "tui_effects": "profile_cpu_tui_effects",
    "tool_timeout_cleanup": "profile_cpu_tool_timeout_cleanup",
}
SENSITIVE_ENV_NAMES = {
    "MC_API_KEY",
    "OPENAI_API_KEY",
    "EXA_API_KEY",
    "ANTHROPIC_API_KEY",
    "GITHUB_TOKEN",
    "GH_TOKEN",
}
SENSITIVE_ENV_PARTS = ("API_KEY", "ACCESS_TOKEN", "REFRESH_TOKEN", "AUTH_TOKEN", "BEARER", "PASSWORD")
PROFILE_LINE = re.compile(
    r"profile_cpu scenario=(?P<scenario>\S+) iterations=(?P<iterations>\d+) "
    r"elapsed_ms=(?P<elapsed_ms>\d+) primary_metric=(?P<primary_metric>\S+) "
    r"metric_value=(?P<metric_value>\d+) artifact=(?P<artifact>\S+) counters=(?P<counters>.*)"
)
HELPER_MARKER = "__magi_code_profile_memory_result__ "


class ProfileError(Exception):
    pass


@dataclass(frozen=True)
class ScenarioResult:
    scenario: str
    test_filter: str
    command: list[str]
    returncode: int
    iterations: int
    elapsed_ms: int
    command_elapsed_ms: int
    primary_metric: str
    metric_value: int
    artifact: str
    max_rss_bytes: int
    max_rss_mb: float
    stdout_tail: str


@dataclass(frozen=True)
class RunSummary:
    schema_version: int
    generated_at: str
    repo: str
    platform: dict[str, str]
    git_commit: str
    rustc: str
    cargo: str
    profile: str
    memory_metric: str
    ru_maxrss_policy: str
    mc_home_policy: str
    scenarios: list[ScenarioResult]


def parse_args(argv: list[str]) -> argparse.Namespace:
    parser = argparse.ArgumentParser(
        description="Run credential-free magi-code peak RSS profiling scenarios through ignored Rust harness tests.",
        formatter_class=argparse.ArgumentDefaultsHelpFormatter,
    )
    parser.add_argument("--repo", default=".", help="repository root")
    parser.add_argument("--scenario", choices=sorted(SCENARIOS), action="append", help="scenario to run; repeatable")
    parser.add_argument("--all", action="store_true", help="run all default credential-free scenarios")
    parser.add_argument("--iterations", type=int, default=25, help="minimum harness iterations per scenario")
    parser.add_argument("--min-seconds", type=int, default=0, help="minimum wall seconds per scenario")
    parser.add_argument("--out-dir", default=str(DEFAULT_OUT_DIR), help="output directory for JSON/Markdown summaries")
    parser.add_argument("--json", action="store_true", help="print JSON summary to stdout after writing artifacts")
    parser.add_argument("--self-test", action="store_true", help="run script self-tests and exit")
    parser.add_argument("--_measure-scenario", choices=sorted(SCENARIOS), help=argparse.SUPPRESS)
    parser.add_argument("--_measure-repo", help=argparse.SUPPRESS)
    parser.add_argument("--_measure-iterations", type=int, help=argparse.SUPPRESS)
    parser.add_argument("--_measure-min-seconds", type=int, help=argparse.SUPPRESS)
    return parser.parse_args(argv)


def repo_root(path: str) -> Path:
    repo = Path(path).resolve()
    if not repo.is_dir():
        raise ProfileError(f"repo path is not a directory: {repo}")
    required = ["Cargo.toml", "src/lib.rs", "scripts/profile_cpu.py"]
    missing = [item for item in required if not (repo / item).exists()]
    if missing:
        raise ProfileError(f"repo missing required files: {', '.join(missing)}")
    return repo


def selected_scenarios(args: argparse.Namespace) -> list[str]:
    if args.all:
        return list(SCENARIOS)
    if args.scenario:
        return args.scenario
    return list(SCENARIOS)


def sanitized_process_env() -> dict[str, str]:
    env: dict[str, str] = {}
    for key, value in os.environ.items():
        upper = key.upper()
        if upper in SENSITIVE_ENV_NAMES or any(part in upper for part in SENSITIVE_ENV_PARTS):
            continue
        env[key] = value
    env["CARGO_TERM_COLOR"] = "never"
    return env


def safe_child_env(mc_home: Path, iterations: int, min_seconds: int) -> dict[str, str]:
    env = sanitized_process_env()
    env.update(
        {
            "MC_HOME": str(mc_home),
            "PROFILE_CPU_ITERATIONS": str(iterations),
            "PROFILE_CPU_MIN_SECONDS": str(min_seconds),
            "MAGI_CODE_PROFILE_CPU": "1",
        }
    )
    return env


def run_capture(command: list[str], cwd: Path, env: dict[str, str] | None = None) -> subprocess.CompletedProcess[str]:
    return subprocess.run(
        command,
        cwd=cwd,
        env=env,
        text=True,
        stdout=subprocess.PIPE,
        stderr=subprocess.STDOUT,
        check=False,
    )


def command_text(command: list[str]) -> str:
    return " ".join(command)


def platform_metadata() -> dict[str, str]:
    return {
        "system": platform.system(),
        "release": platform.release(),
        "machine": platform.machine(),
        "processor": platform.processor(),
        "python": platform.python_version(),
    }


def command_first_line(repo: Path, command: list[str]) -> str:
    result = run_capture(command, repo)
    return (result.stdout.strip().splitlines() or ["unavailable"])[0]


def git_commit(repo: Path) -> str:
    result = run_capture(["git", "rev-parse", "HEAD"], repo)
    return result.stdout.strip() if result.returncode == 0 else "unavailable"


def seed_mc_home(mc_home: Path) -> None:
    (mc_home / "cache/model-catalog").mkdir(parents=True, exist_ok=True)
    (mc_home / "sessions").mkdir(parents=True, exist_ok=True)
    (mc_home / "skills/local-profile").mkdir(parents=True, exist_ok=True)
    (mc_home / "settings.json").write_text(
        json.dumps({"selected_model": {"provider": "openai-codex", "model": "codex-local"}}),
        encoding="utf-8",
    )
    (mc_home / "skills/local-profile/SKILL.md").write_text(
        "---\ndescription: Synthetic profiling skill\n---\n# Synthetic\n",
        encoding="utf-8",
    )
    for index in range(5):
        session_id = f"00000000-0000-4000-8000-{index:012d}"
        (mc_home / "sessions" / f"{session_id}.jsonl").write_text(
            json.dumps({"event_type": "user", "text": f"synthetic {index}"}) + "\n",
            encoding="utf-8",
        )


def parse_profile_line(output: str, scenario: str) -> dict[str, object]:
    matches = [PROFILE_LINE.search(line) for line in output.splitlines()]
    parsed = [match.groupdict() for match in matches if match]
    for item in parsed:
        if item["scenario"] == scenario:
            return item
    if parsed:
        return parsed[-1]
    raise ProfileError(f"missing profile_cpu output line for {scenario}")


def normalize_ru_maxrss_bytes(ru_maxrss: int, system: str | None = None) -> int:
    if system is None:
        system = platform.system()
    if system == "Darwin":
        return ru_maxrss
    return ru_maxrss * 1024


def max_rss_mb(max_rss_bytes: int) -> float:
    return round(max_rss_bytes / (1024 * 1024), 3)


def ensure_resource_available() -> None:
    if resource is None:
        raise ProfileError("Python resource module unavailable; peak RSS profiling requires Unix-like Python")


def helper_payload_line(output: str) -> tuple[str, dict[str, object]]:
    lines = output.splitlines()
    marker_indexes = [index for index, line in enumerate(lines) if line.startswith(HELPER_MARKER)]
    if not marker_indexes:
        raise ProfileError("memory helper did not emit result marker")
    marker_index = marker_indexes[-1]
    payload = json.loads(lines[marker_index][len(HELPER_MARKER) :])
    visible_lines = lines[:marker_index] + lines[marker_index + 1 :]
    visible_output = "\n".join(visible_lines)
    if output.endswith("\n") and visible_output:
        visible_output += "\n"
    return visible_output, payload


def warm_release_test_build(repo: Path) -> None:
    completed = run_capture(["cargo", "test", "--release", "--no-run"], repo, env=sanitized_process_env())
    if completed.returncode != 0:
        raise ProfileError("warm release test build failed:\n" + completed.stdout)


def helper_command(repo: Path, scenario: str, iterations: int, min_seconds: int) -> list[str]:
    return [
        sys.executable,
        str(Path(__file__).resolve()),
        "--_measure-scenario",
        scenario,
        "--_measure-repo",
        str(repo),
        "--_measure-iterations",
        str(iterations),
        "--_measure-min-seconds",
        str(min_seconds),
    ]


def run_scenario(repo: Path, scenario: str, out_dir: Path, iterations: int, min_seconds: int) -> ScenarioResult:
    test_filter = SCENARIOS[scenario]
    completed = run_capture(helper_command(repo, scenario, iterations, min_seconds), repo, env=sanitized_process_env())
    scenario_output, helper = helper_payload_line(completed.stdout)
    scenario_artifact = out_dir / f"{scenario}.log"
    scenario_artifact.parent.mkdir(parents=True, exist_ok=True)
    scenario_artifact.write_text(scenario_output, encoding="utf-8")
    helper_returncode = int(helper["returncode"])
    if completed.returncode != 0 or helper_returncode != 0:
        raise ProfileError(
            f"scenario {scenario} cargo command failed with exit {helper_returncode}; see {scenario_artifact}"
        )
    profile = parse_profile_line(scenario_output, scenario)
    max_rss_bytes = int(helper["max_rss_bytes"])
    return ScenarioResult(
        scenario=scenario,
        test_filter=test_filter,
        command=list(helper["command"]),
        returncode=helper_returncode,
        iterations=int(profile["iterations"]),
        elapsed_ms=int(profile["elapsed_ms"]),
        command_elapsed_ms=int(helper["command_elapsed_ms"]),
        primary_metric=str(profile["primary_metric"]),
        metric_value=int(profile["metric_value"]),
        artifact=str(scenario_artifact),
        max_rss_bytes=max_rss_bytes,
        max_rss_mb=max_rss_mb(max_rss_bytes),
        stdout_tail="\n".join(scenario_output.splitlines()[-20:]),
    )


def write_markdown(summary: RunSummary, path: Path) -> None:
    lines = [
        "# Memory Profiling Summary",
        "",
        f"Generated: {summary.generated_at}",
        f"Repo: `{summary.repo}`",
        f"Git commit: `{summary.git_commit}`",
        f"Rust: `{summary.rustc}`",
        f"Cargo: `{summary.cargo}`",
        f"Platform: `{summary.platform['system']} {summary.platform['release']} {summary.platform['machine']}`",
        f"Memory metric: {summary.memory_metric}",
        "",
        "Default run is credential-free: temp `MC_HOME`, synthetic fixtures, no auth file, provider credential env removed from child process, no live provider/network command.",
        "",
        "| scenario | command | iterations | elapsed ms | command elapsed ms | max RSS MB | max RSS bytes | primary metric | metric value | artifact |",
        "| --- | --- | ---: | ---: | ---: | ---: | ---: | --- | ---: | --- |",
    ]
    for result in summary.scenarios:
        lines.append(
            f"| {result.scenario} | `{command_text(result.command)}` | {result.iterations} | {result.elapsed_ms} | {result.command_elapsed_ms} | {result.max_rss_mb:.3f} | {result.max_rss_bytes} | {result.primary_metric} | {result.metric_value} | `{result.artifact}` |"
        )
    lines.append("")
    path.write_text("\n".join(lines), encoding="utf-8")


def run_measurement_helper(args: argparse.Namespace) -> int:
    ensure_resource_available()
    if args._measure_scenario is None or args._measure_repo is None:
        raise ProfileError("internal measurement helper missing scenario or repo")
    repo = repo_root(args._measure_repo)
    iterations = args._measure_iterations if args._measure_iterations is not None else 25
    min_seconds = args._measure_min_seconds if args._measure_min_seconds is not None else 0
    test_filter = SCENARIOS[args._measure_scenario]
    with tempfile.TemporaryDirectory(prefix="magi-code-profile-memory-mc-home-") as temp:
        mc_home = Path(temp) / "mc-home"
        seed_mc_home(mc_home)
        env = safe_child_env(mc_home, iterations, min_seconds)
        command = ["cargo", "test", "--release", test_filter, "--", "--ignored", "--nocapture"]
        started = time.monotonic()
        completed = run_capture(command, repo, env=env)
        command_elapsed_ms = int((time.monotonic() - started) * 1000)
    usage = resource.getrusage(resource.RUSAGE_CHILDREN)  # type: ignore[union-attr]
    max_rss_bytes = normalize_ru_maxrss_bytes(int(usage.ru_maxrss))
    if completed.stdout:
        print(completed.stdout, end="")
    print(
        HELPER_MARKER
        + json.dumps(
            {
                "scenario": args._measure_scenario,
                "command": command,
                "returncode": completed.returncode,
                "command_elapsed_ms": command_elapsed_ms,
                "ru_maxrss": int(usage.ru_maxrss),
                "max_rss_bytes": max_rss_bytes,
                "max_rss_mb": max_rss_mb(max_rss_bytes),
            },
            sort_keys=True,
        )
    )
    return 0 if completed.returncode == 0 else completed.returncode


def run(args: argparse.Namespace) -> int:
    if args._measure_scenario:
        return run_measurement_helper(args)
    if args.self_test:
        self_test()
        print("profile_memory self-test PASS")
        return 0
    ensure_resource_available()
    repo = repo_root(args.repo)
    if args.iterations <= 0:
        raise ProfileError("--iterations must be positive")
    if args.min_seconds < 0:
        raise ProfileError("--min-seconds must be non-negative")
    out_dir = (repo / args.out_dir).resolve() if not Path(args.out_dir).is_absolute() else Path(args.out_dir)
    out_dir.mkdir(parents=True, exist_ok=True)
    scenarios = selected_scenarios(args)
    warm_release_test_build(repo)
    results = [run_scenario(repo, scenario, out_dir, args.iterations, args.min_seconds) for scenario in scenarios]
    summary = RunSummary(
        schema_version=SCHEMA_VERSION,
        generated_at=dt.datetime.now(dt.timezone.utc).isoformat(),
        repo=str(repo),
        platform=platform_metadata(),
        git_commit=git_commit(repo),
        rustc=command_first_line(repo, ["rustc", "--version"]),
        cargo=command_first_line(repo, ["cargo", "--version"]),
        profile="release",
        memory_metric="peak resident set size from resource.getrusage(RUSAGE_CHILDREN).ru_maxrss",
        ru_maxrss_policy="Darwin ru_maxrss is bytes; Linux ru_maxrss is KiB normalized to bytes",
        mc_home_policy="temporary synthetic MC_HOME per scenario; child env strips credential-looking variables; auth.json not created",
        scenarios=results,
    )
    json_path = out_dir / "profile-results.json"
    md_path = out_dir / "profile-summary.md"
    payload = asdict(summary)
    json_path.write_text(json.dumps(payload, indent=2) + "\n", encoding="utf-8")
    write_markdown(summary, md_path)
    if args.json:
        print(json.dumps(payload, indent=2))
    else:
        print(f"wrote {json_path}")
        print(f"wrote {md_path}")
        for result in results:
            print(
                f"{result.scenario}: iterations={result.iterations} elapsed_ms={result.elapsed_ms} max_rss_mb={result.max_rss_mb:.3f} {result.primary_metric}={result.metric_value}"
            )
    return 0


def self_test() -> None:
    with tempfile.TemporaryDirectory() as temp:
        mc_home = Path(temp) / "mc"
        env = safe_child_env(mc_home, 3, 0)
        warm_env = sanitized_process_env()
        if env.get("MC_HOME") != str(mc_home):
            raise AssertionError("MC_HOME not isolated")
        if env.get("CARGO_TERM_COLOR") != "never" or warm_env.get("CARGO_TERM_COLOR") != "never":
            raise AssertionError("CARGO_TERM_COLOR not forced off")
        for candidate in (env, warm_env):
            for key in candidate:
                upper = key.upper()
                if upper in SENSITIVE_ENV_NAMES or any(part in upper for part in SENSITIVE_ENV_PARTS):
                    raise AssertionError(f"sensitive env survived: {key}")
        sample = (
            "profile_cpu scenario=startup_discovery iterations=3 elapsed_ms=12 "
            "primary_metric=items metric_value=99 artifact=target/profiling counters=per_iteration:33"
        )
        parsed = parse_profile_line(sample, "startup_discovery")
        assert parsed["scenario"] == "startup_discovery"
        assert int(parsed["metric_value"]) == 99
        assert normalize_ru_maxrss_bytes(4096, "Darwin") == 4096
        assert normalize_ru_maxrss_bytes(4, "Linux") == 4096
        assert max_rss_mb(1048576) == 1.0
        marker_output = sample + "\n" + HELPER_MARKER + json.dumps({"returncode": 0}) + "\n"
        visible_output, payload = helper_payload_line(marker_output)
        assert sample in visible_output
        assert payload["returncode"] == 0
        seed_mc_home(mc_home)
        assert (mc_home / "settings.json").exists()
        assert not (mc_home / "auth.json").exists()


if __name__ == "__main__":
    try:
        raise SystemExit(run(parse_args(sys.argv[1:])))
    except ProfileError as error:
        print(f"profile_memory error: {error}", file=sys.stderr)
        raise SystemExit(2)
