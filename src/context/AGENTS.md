# Context guide

Projects session history into provider conversations and estimates request budgets.

## Where to look

| Task | Path |
| --- | --- |
| Context types and event visibility | `../context.rs` |
| Turn reconstruction and compaction cutoff | `replay.rs`; turn builder: `replay/builder.rs`; incomplete-stream recovery: `replay/recovery.rs` |
| Session replay reuse | `replay_cache.rs` |
| Test-only replay material | `cache.rs` |
| Token projection | `tokens.rs` |
| Behavioral coverage | `tests/replay.rs`, `tests/replay_cache.rs`, `tests/cache.rs`, `tests/tokens.rs` |

## Local rules

- Keep replay filtering separate from tolerant JSONL parsing in `../sessions/read.rs`. Local-only events and reasoning summaries are not ordinary provider messages.
- Reconstruct ordered turns and matched tool calls/results, not a flat event-payload list. Preserve cancelled/failed assistant text from terminal status records.
- Apply shared prompt-injection projection before output compaction. Match subsequent `ToolResultAssessment` records by unique result id, session, call, and enforcement mode, allowing intervening background events. Require complete assessment coverage and matching persisted-content bytes/hash after storage redaction. Enforced pending output and unmatched protected results stay withheld; surface unassessed-history warnings locally without adding them to provider context.
- User-input `reasoning_selection` replays immediately before its user message. Preserve it through partial-turn replay, and let compaction cutoffs reset its baseline with the retained prefix.
- Replay a checkpoint's bounded `execution_effects` as separate recorded evidence after its model summary. Do not recompute or rewrite that prefix from later tool results, and do not infer no writes from a clean final diff.
- `ConversationReplayCache` checks session identity, replay generation, file stamps and a content digest; file size alone is insufficient.
- `cache.rs` is test-only. Normal runs do not read/write disk conversation snapshots; existing snapshots stay untouched.
- Budget estimates are not observed provider usage. Check projection changes against agent request construction as well as local token tests.
