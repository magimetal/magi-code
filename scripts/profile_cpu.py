#!/usr/bin/env python3
"""Credential-free CPU profiling driver for magi-code maintainers."""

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
from dataclasses import asdict, dataclass
from pathlib import Path

SCHEMA_VERSION = 1
DEFAULT_OUT_DIR = Path("target/profiling/issue-48")
SCENARIOS = {
    "startup_discovery": "profile_cpu_startup_discovery",
    "provider_sse_parser": "profile_cpu_sse_parser",
    "rendering_heavy_transcript": "profile_cpu_rendering_heavy_transcript",
    "tui_render_pipeline": "profile_tui_render_pipeline",
    "tui_streaming_simulation": "profile_cpu_tui_streaming_simulation",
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


class ProfileError(Exception):
    pass


RENDER_PIPELINE_JSON_PREFIX = "tui_render_pipeline "


@dataclass(frozen=True)
class ScenarioResult:
    scenario: str
    test_filter: str
    command: list[str]
    returncode: int
    iterations: int
    elapsed_ms: int
    primary_metric: str
    metric_value: int
    artifact: str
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
    mc_home_policy: str
    scenarios: list[ScenarioResult]


def parse_args(argv: list[str]) -> argparse.Namespace:
    parser = argparse.ArgumentParser(
        description="Run credential-free magi-code CPU profiling scenarios through ignored Rust harness tests.",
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


def safe_child_env(mc_home: Path, iterations: int, min_seconds: int) -> dict[str, str]:
    env: dict[str, str] = {}
    for key in os.environ:
        upper = key.upper()
        if upper in SENSITIVE_ENV_NAMES or any(part in upper for part in SENSITIVE_ENV_PARTS):
            continue
        env[key] = os.environ[key]
    env.update(
        {
            "MC_HOME": str(mc_home),
            "PROFILE_CPU_ITERATIONS": str(iterations),
            "PROFILE_CPU_MIN_SECONDS": str(min_seconds),
            "MAGI_CODE_PROFILE_CPU": "1",
            "CARGO_TERM_COLOR": "never",
            "PROFILE_TUI_RENDER_BACKEND": "test",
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


def parse_render_pipeline_summaries(output: str) -> list[dict[str, object]]:
    summaries: list[dict[str, object]] = []
    for line in output.splitlines():
        if line.startswith(RENDER_PIPELINE_JSON_PREFIX):
            summaries.append(json.loads(line[len(RENDER_PIPELINE_JSON_PREFIX) :]))
    return summaries


def write_render_pipeline_artifact(output: str, path: Path) -> None:
    summaries = parse_render_pipeline_summaries(output)
    if not summaries:
        return
    path.write_text(json.dumps({"schema_version": SCHEMA_VERSION, "scenarios": summaries}, indent=2) + "\n", encoding="utf-8")


def run_scenario(repo: Path, scenario: str, out_dir: Path, iterations: int, min_seconds: int) -> ScenarioResult:
    test_filter = SCENARIOS[scenario]
    with tempfile.TemporaryDirectory(prefix="magi-code-profile-mc-home-") as temp:
        mc_home = Path(temp) / "mc-home"
        seed_mc_home(mc_home)
        env = safe_child_env(mc_home, iterations, min_seconds)
        env["PROFILE_TUI_RENDER_BACKEND"] = "test"
        test_filter = f"test_support::profile_harness::render::{test_filter}" if scenario == "tui_render_pipeline" else test_filter
        command = ["cargo", "test", "--release", test_filter, "--", "--ignored", "--nocapture"]
        if scenario == "tui_render_pipeline":
            command.append("--exact")
        completed = run_capture(command, repo, env=env)
    scenario_artifact = out_dir / f"{scenario}.log"
    scenario_artifact.parent.mkdir(parents=True, exist_ok=True)
    scenario_artifact.write_text(completed.stdout, encoding="utf-8")
    if scenario == "tui_render_pipeline":
        write_render_pipeline_artifact(completed.stdout, out_dir / "tui-render-pipeline.json")
    if completed.returncode != 0:
        raise ProfileError(
            f"scenario {scenario} cargo command failed with exit {completed.returncode}; see {scenario_artifact}"
        )
    profile = parse_profile_line(completed.stdout, scenario)
    return ScenarioResult(
        scenario=scenario,
        test_filter=test_filter,
        command=command,
        returncode=completed.returncode,
        iterations=int(profile["iterations"]),
        elapsed_ms=int(profile["elapsed_ms"]),
        primary_metric=str(profile["primary_metric"]),
        metric_value=int(profile["metric_value"]),
        artifact=str(scenario_artifact),
        stdout_tail="\n".join(completed.stdout.splitlines()[-20:]),
    )


def write_markdown(summary: RunSummary, path: Path) -> None:
    lines = [
        "# CPU Profiling Summary",
        "",
        f"Generated: {summary.generated_at}",
        f"Repo: `{summary.repo}`",
        f"Git commit: `{summary.git_commit}`",
        f"Rust: `{summary.rustc}`",
        f"Cargo: `{summary.cargo}`",
        f"Platform: `{summary.platform['system']} {summary.platform['release']} {summary.platform['machine']}`",
        "",
        "Default run is credential-free: temp `MC_HOME`, synthetic fixtures, no auth file, provider credential env removed from child process, no live provider/network command.",
        "",
        "| scenario | command | iterations | elapsed ms | primary metric | metric value | artifact |",
        "| --- | --- | ---: | ---: | --- | ---: | --- |",
    ]
    for result in summary.scenarios:
        lines.append(
            f"| {result.scenario} | `{command_text(result.command)}` | {result.iterations} | {result.elapsed_ms} | {result.primary_metric} | {result.metric_value} | `{result.artifact}` |"
        )
    lines.append("")
    path.write_text("\n".join(lines), encoding="utf-8")


def run(args: argparse.Namespace) -> int:
    if args.self_test:
        self_test()
        print("profile_cpu self-test PASS")
        return 0
    repo = repo_root(args.repo)
    if args.iterations <= 0:
        raise ProfileError("--iterations must be positive")
    if args.min_seconds < 0:
        raise ProfileError("--min-seconds must be non-negative")
    out_dir = (repo / args.out_dir).resolve() if not Path(args.out_dir).is_absolute() else Path(args.out_dir)
    out_dir.mkdir(parents=True, exist_ok=True)
    scenarios = selected_scenarios(args)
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
                f"{result.scenario}: iterations={result.iterations} elapsed_ms={result.elapsed_ms} {result.primary_metric}={result.metric_value}"
            )
    return 0


def self_test() -> None:
    with tempfile.TemporaryDirectory() as temp:
        mc_home = Path(temp) / "mc"
        env = safe_child_env(mc_home, 3, 0)
        if env.get("PROFILE_TUI_RENDER_BACKEND") != "test":
            raise AssertionError("PROFILE_TUI_RENDER_BACKEND not forced to test")
        for key in env:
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
        render_sample = 'tui_render_pipeline {"scenario":"idle","frames_per_sec":10.0}'
        render_parsed = parse_render_pipeline_summaries(render_sample)
        assert render_parsed[0]["scenario"] == "idle"
        seed_mc_home(mc_home)
        assert (mc_home / "settings.json").exists()
        assert not (mc_home / "auth.json").exists()


if __name__ == "__main__":
    try:
        raise SystemExit(run(parse_args(sys.argv[1:])))
    except ProfileError as error:
        print(f"profile_cpu error: {error}", file=sys.stderr)
        raise SystemExit(2)
