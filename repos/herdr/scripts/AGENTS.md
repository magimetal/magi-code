<!--THIS IS A GENERATED FILE - DO NOT MODIFY DIRECTLY, FOR MANUAL ADJUSTMENTS UPDATE `../../../AGENTS_CUSTOM.MD`-->
# scripts

## OVERVIEW
Release, documentation, key-capture, vendor-maintenance, and Python test helpers used by `just` recipes and CI.

## STRUCTURE
- `test_changelog.py`, `test_preview.py`, `test_vendor_libghostty_vt.py`: maintenance test suites.
- `changelog.py`, `preview.py`, `conventional_commits.py`: release-note and channel tooling.
- `vendor_libghostty_vt.py`, `build_vendored_libghostty_vt.sh`: vendored source/patch maintenance and build.
- `capture_keys.py`, `capture_key_matrix.py`, `verify_suspicious_keys.py`: terminal input diagnostics.
- `seed_navigator_demo.sh`, `smoke_live_handoff_sessions.sh`: focused local demos and smoke checks.

## WHERE TO LOOK
| Task | Location | Notes |
|------|----------|-------|
| Run maintenance tests | `test_*.py` | Invoke through `just test` or `just check`; keep temp state isolated. |
| Change release behavior | `changelog.py`, `preview.py`, `justfile` | Stable/preview channels and manifests have release ownership. |
| Update vendor source | `vendor_libghostty_vt.py`, `build_vendored_libghostty_vt.sh` | Keep vendor JSON, patch index, and patch files synchronized. |

## CONVENTIONS
- Prefer the documented `just` recipe over an undocumented one-off command.
- Shell helpers fail clearly, quote paths, and stay portable across documented macOS/Linux flows.
- Maintenance output is bounded and never prints credentials or full environments.
- Release scripts preserve stable/next mirrors and do not publish as an incidental test.

## ANTI-PATTERNS (THIS PROJECT)
- Do not bypass vendor patch/index validation.
- Do not mutate release metadata, tags, or channel artifacts during a test-only run.
- Do not make a helper depend on a live user config, session, or network when a fixture is available.

## COMMANDS
- `just test`
- `just check`
- `python3 -m unittest scripts.test_changelog scripts.test_preview scripts.test_vendor_libghostty_vt`
