<!--THIS IS A GENERATED FILE - DO NOT MODIFY DIRECTLY, FOR MANUAL ADJUSTMENTS UPDATE `../../../../AGENTS_CUSTOM.MD`-->
# ALWAYS READ THESE FILE(S)
- @../../../../AGENTS_CUSTOM.MD

# tests/support KNOWLEDGE BASE

## OVERVIEW
Shared integration-test helpers for process cleanup, sockets, runtime directories, terminal fixtures, and frame assertions.

## STRUCTURE
- `mod.rs`: helper exports and common temporary-resource setup.
- Test binaries under `tests/` own scenario-specific assertions; this directory owns reusable lifecycle seams.
- Fixtures under `tests/fixtures/` remain deterministic data, not live user state.

## WHERE TO LOOK
| Task | Location | Notes |
|------|----------|-------|
| Add a process fixture | `mod.rs` | Register children and make cleanup run on success and failure. |
| Add socket/runtime setup | `mod.rs` | Use isolated paths and private permissions. |
| Add frame/test data | `tests/fixtures/`, test module | Keep wire expectations tied to the current protocol contract. |

## CONVENTIONS
- Helpers must be hermetic: temporary config, runtime, socket, CWD, and process state only.
- Cleanup is part of every helper contract; tolerate already-exited children without hiding live leaks.
- Gate Unix-only resources explicitly so other targets do not compile Unix imports.
- Assert public CLI, JSON, protocol, and lifecycle behavior rather than private implementation layout.

## ANTI-PATTERNS (THIS PROJECT)
- Do not leave servers, PTYs, sockets, or temp directories behind.
- Do not use real credentials, user config, live agent sessions, or network-dependent fixtures.
- Do not weaken timeouts or cleanup to mask a race.
- Do not encode a protocol version or field expectation without checking matching source and fixtures.
