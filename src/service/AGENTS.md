# Application service agent guide

## Overview

Local frontend protocol and streamed turns. The contract is `docs/features/application-service.md` (repository-relative).

## Where to look

| Change | Local file |
| --- | --- |
| Envelopes, safe identities, limits, encoding | `protocol.rs` |
| Initialization, capabilities, readiness, request guards | `dispatcher.rs` |
| Request routing, worker queue, turn lifecycle | `coordinator.rs` |
| JSONL framing, output batches, shutdown draining | `stdio.rs` |
| Session admission, agent workers, assistant sink, terminal persistence | `turns.rs` |

## Local conventions

- Keep framing and output in adapters; `ServiceCoordinator` owns routing, active turns, and the worker queue. New adapters should reuse it rather than copy turn orchestration.
- Keep each `ServiceOutbound` alive through encoding, writing, and flushing. For worker terminal output, call `finish_worker_output` only after the write attempt; the turn's request ID and session reservation must survive that attempt.
- Encode the entire batch before writing any message. Encoding failure must not emit a replacement response or lose event correlation; this is not a guarantee against partial physical writes on I/O failure.
- Preserve per-turn order: acceptance response, `turn.started`, ordered assistant deltas, exactly one `turn.terminal`. A cancellation response is separate, not terminal completion.
- Validate accumulated assistant text against the encoded terminal envelope before accepting another delta; do not silently truncate. Terminal `assistant_text` is the authoritative final value.
- For parseable malformed records, check safe request IDs for duplicates before returning decoder errors. Do not release the original reservation when rejecting a duplicate.
- Evaluate provider auth readiness on each valid initialized `status` request. Readiness checks must not refresh credentials, write auth, or use the network; read failures use the fixed sanitized error.

## Boundaries and verification

- Stdout is protocol JSONL only. EOF cancels active turns and drains workers; after output failure, continue cleanup without further output attempts.
- Keep the started turn on the normal agent path. Tool, reasoning, MCP, and diagnostic events are not frontend assistant events.
- Extend the existing inline tests for framing recovery, batch encoding failure, guard lifetime, cancellation races, and encoded terminal limits when changing these contracts.
