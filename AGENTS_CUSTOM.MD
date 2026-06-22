# AGENTS_CUSTOM

- Session replay policy: cancelled/failed partial assistant text is provider-visible history. Persist terminal state with `turn_status` payload `status=cancelled|failed` and `assistant_text`; replay should include user + assistant message text, not drop as uncommitted EOF activity.
- Provider stream timeout diagnostics: `provider stream idle timeout after 120s without bytes` comes from `src/providers/transport.rs` read-idle watchdog; `provider stream no semantic progress before timeout` comes from `src/providers/openai_stream.rs` 60s semantic-progress watchdog after chunks that do not parse into text/reasoning/tool/usage/done events. Both can be wrapped as incomplete partial responses after any semantic progress.
- Stream delta ordering: `OutputEvent::AssistantDelta` sink acceptance must happen before mutating `AgentRunOutput`, `AgentTurnState`, or assistant chunk batch. Sink rejection means internal/session state must not advance for that delta.
- Harness note: use `cargo test --quiet` for full-suite verification in magi-code; plain `cargo test` can hit bounded-output broken pipe while listing many tests even when suite itself is healthy.
- Prompt edit note: generated root `AGENTS.md` asks to read `prompts/AGENTS.md` before prompt edits, but that file is currently absent; use root guidance plus existing prompt file patterns.
