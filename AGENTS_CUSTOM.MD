# AGENTS_CUSTOM

- Session replay policy: cancelled/failed partial assistant text is provider-visible history. Persist terminal state with `turn_status` payload `status=cancelled|failed` and `assistant_text`; replay should include user + assistant message text, not drop as uncommitted EOF activity.
- Stream delta ordering: `OutputEvent::AssistantDelta` sink acceptance must happen before mutating `AgentRunOutput`, `AgentTurnState`, or assistant chunk batch. Sink rejection means internal/session state must not advance for that delta.
- Harness note: use `cargo test --quiet` for full-suite verification in magi-code; plain `cargo test` can hit bounded-output broken pipe while listing many tests even when suite itself is healthy.
