# src/service agent guide

## Overview

The application service exposes bounded JSONL operations through a transport-neutral coordinator. Its contract is in `docs/features/application-service.md`.

## Where to look

| Need | Path |
| --- | --- |
| Request validation, envelopes, limits | `protocol.rs` |
| Initialization, capabilities, request-ID guards | `dispatcher.rs` |
| Routing, worker output, shutdown | `coordinator.rs` |
| Auth status, login worker, confirmed logout | `auth.rs` |
| Full-runtime turn workers | `turns.rs` |
| JSONL framing and output ownership | `stdio.rs` |

## Local conventions

- Keep start-request guards alive through terminal output, not just worker completion. Adapters must write every outbound message before dropping its guard.
- Auth supports one login worker, a bounded progress queue, and one transient manual callback. Drain auth and turn workers during EOF and output-failure shutdown.
- Auth status reads current shared credentials without refreshing. Provider configuration remains the startup snapshot.
- OAuth belongs in `login.rs`; protected auth commits and generation checks belong in `config`. The service only coordinates these boundaries.
- Authorization URLs are transient progress events. Never echo callback input or forward underlying auth/provider errors; use fixed protocol errors and lifecycle labels.
- Logout removes local credentials only. It does not unset environment variables or revoke credentials already handed to running turns.
