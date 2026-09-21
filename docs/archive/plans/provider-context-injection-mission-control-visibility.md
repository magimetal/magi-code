# Provider Context Injection Mission Control Visibility Plan

## Objective

Make hook `provider_context_injection` visible in Mission Control in both transcript and activity tree, controlled by new settings:

- `hooks.injected_content.show_in_transcript` (`bool`)
- `hooks.injected_content.show_in_activity_tree` (`bool`)
- `hooks.injected_content.style` (`content | metadata`, default `content`)

Visibility is display-only. Provider-context injection behavior, provider request ordering, local-only audit semantics, and hook execution gates stay unchanged.

## Evidence Snapshot

- **Observed:** `HookSettings` currently has `provider_context_injection` and `provider_context_max_bytes`, but no `injected_content` display sub-config in `src/config/hooks.rs`.
- **Observed:** `ToolLifecycle` already records local-only `HookContextInjection` audit events and provider-visible `ProviderContextItem` replay events in `src/agent/tool_lifecycle.rs`.
- **Observed:** `ActivityKind::Hook` already exists in `src/output.rs`; add a more specific injection activity kind or typed metadata rather than reusing generic diagnostics.
- **Observed:** Activity rows are applied through `MissionControlState::apply_activity_event` in `src/tui/state/activity_state.rs`.
- **Observed:** Existing TUI hook lifecycle visibility is gated by `hooks.show_in_tui`; this feature must not use that gate.
- **Inferred:** Best live emit point is `src/agent/tool_lifecycle.rs` where both injection audit records and provider context items are visible before turn state append.
- **Inferred:** Replay hydration belongs in `src/tui/sessions/history.rs` because live events are absent on resumed sessions.

## Documentation Decision

- **PRD:** Skipped. This is a scoped extension to existing hook provider-context injection and Mission Control hook visibility, not a new standalone product domain. Existing docs/plans and shipped feature docs already define both surfaces.
- **ADR:** Skipped. No architecture boundary changes: still blocking/sync runtime, same hook/session/provider event paths, same TUI-only display ownership.
- **RFC:** Skipped. User decisions resolve approach: both surfaces, three exact settings, content vs metadata style.

## Naming Decisions

- Config struct: `InjectedContentSettings` under `HookSettings.injected_content`.
- Style enum: `InjectedContentStyle::{Content, Metadata}` with `#[serde(rename_all = "snake_case")]`, default `Content`.
- Output event: `OutputEvent::ProviderContextInjection { metadata: ProviderContextInjectionDisplay, content: Option<String> }`.
- Activity kind: prefer `ActivityKind::ProviderContextInjection` for reducer exhaustiveness and clear theming. If implementation wants fewer enum variants, use `ActivityKind::Hook` plus typed metadata field `kind = provider_context_injection`; still must not parse labels.
- Display model: `ProviderContextInjectionDisplay` with phase, label, status, item_count, byte_count, tool/message target, and style-derived content presence.

## Phase 1 — Settings model

### Task 1.1: Add nested injected-content settings
- **What:** Add `InjectedContentSettings` struct and `InjectedContentStyle` enum, then add `pub injected_content: InjectedContentSettings` to `HookSettings`.
- **Where:** `src/config/hooks.rs:12-31` (`HookSettings` fields), `src/config/hooks.rs:42-58` (`Default`), enum area near `HookPayloadMode` / `HookFailurePolicy`.
- **Why:** User needs per-surface display gates independent from `hooks.show_in_tui` and style control for content vs metadata.
- **Acceptance criteria:** Missing settings deserialize as `show_in_transcript=false`, `show_in_activity_tree=false`, `style=content`; explicit booleans and `metadata` deserialize; serialization preserves non-default values.
- **Guardrails:** Do not change `provider_context_injection` default, `provider_context_max_bytes`, hook enablement, failure policy, or `hooks.show_in_tui` behavior.
- **Verification:** Add focused config tests in `src/config/hooks.rs` or existing config tests for defaults, explicit content style, explicit metadata style, and unknown style rejection.

### Task 1.2: Ensure JSON schema covers new fields
- **What:** Derive `Serialize`, `Deserialize`, `JsonSchema`, `PartialEq`, `Eq`, `Default` where appropriate on new struct/enum.
- **Where:** `src/config/hooks.rs`; schema generation callers if tests expose snapshots/fixtures.
- **Why:** User-visible settings must appear in generated schema/config docs automatically.
- **Acceptance criteria:** Schema includes `hooks.injected_content.show_in_transcript`, `hooks.injected_content.show_in_activity_tree`, and style enum values `content` / `metadata`.
- **Guardrails:** Do not hand-edit generated schema unless repo already stores schema fixtures.
- **Verification:** Run focused config/schema tests, then full `cargo test`.

## Phase 2 — Display event model

### Task 2.1: Add injection display metadata type
- **What:** Add a small display-safe struct for injection UI data.
- **Where:** `src/output.rs` near `OutputEvent` and activity metadata types.
- **Why:** Transcript and activity tree need same sanitized facts without re-parsing session payloads.
- **Acceptance criteria:** Struct carries phase, label, target (`tool:<name>` or message id), status, item count, byte count, and optional redacted content.
- **Guardrails:** Redact content with existing `redact_sensitive_text`; never include hook command, raw stdout/stderr, hook stdin payload, tool args/results, credentials, or provider auth metadata.
- **Verification:** Unit test helper formatting/redaction using secret-shaped strings.

### Task 2.2: Add output/activity variants
- **What:** Add `OutputEvent::ProviderContextInjection` and `ActivityKind::ProviderContextInjection`.
- **Where:** `src/output.rs:141-190` (`OutputEvent`), `src/output.rs:224-232` (`ActivityKind`).
- **Why:** Transcript reducer and activity tree need typed events; enum exhaustiveness catches missed renderers.
- **Acceptance criteria:** All `match` sites compile; classic renderers either no-op or render only if current output mode expects it; Mission Control consumes variant.
- **Guardrails:** Do not make provider-visible request structs or session replay structs depend on TUI-only display types.
- **Verification:** `cargo check` plus focused reducer tests.

## Phase 3 — Live emit design

### Task 3.0: Thread display settings to injection emitters
- **What:** Expose a copyable/read-only `InjectedContentSettings` snapshot from `HookRuntime` or include it in hook outcomes, then pass it into tool/message lifecycle display emitters.
- **Where:** `src/hooks/mod.rs` (`HookRuntime` construction/outcome types), `src/agent/tool_lifecycle.rs` after-hook and message-hook paths.
- **Why:** `tool_lifecycle.rs` cannot evaluate `hooks.injected_content.*` gates/style from audit records alone today.
- **Acceptance criteria:** Emit code can read `show_in_transcript`, `show_in_activity_tree`, and `style` without reading global settings directly; tests prove `hooks.show_in_tui=false` plus `show_in_activity_tree=true` still emits injection activity.
- **Guardrails:** Display settings must not affect hook execution, provider injection eligibility, failure policy, or provider request contents.
- **Verification:** Unit test on hook/runtime settings plumbing and lifecycle event capture.

### Task 3.1: Build joined injection display rows after outcome join
- **What:** Add a helper that receives `context_injection_records`, validated `context_items`, `InjectedContentSettings`, parent activity id, and activity sender, then emits transcript/activity display events.
- **Where:** `src/agent/tool_lifecycle.rs:269-324`, replacing record-only display assumptions around `emit_hook_context_injection_records` / `record_provider_context_item` call sites.
- **Why:** `emit_hook_context_injection_records` only has metadata records; `style=content` can only be correct after joining with validated provider-visible items.
- **Acceptance criteria:** Metadata rows come from `HookContextInjectionRecord`; content rows come only from matching validated `ProviderConversationItem::Message` values; invalid/failed records never display raw stdout.
- **Guardrails:** Do not emit content from `emit_hook_context_injection_records` unless paired validated items are explicitly passed in; do not use raw hook stdout.
- **Verification:** Tool lifecycle/output sink test captures metadata-only failed record, successful content record, and disabled gates.

### Task 3.2: Emit transcript event from joined rows
- **What:** Emit `OutputEvent::ProviderContextInjection` when `settings.show_in_transcript` is true.
- **Where:** New joined helper in `src/agent/tool_lifecycle.rs`.
- **Why:** Transcript visibility follows dedicated surface gate, independent from activity tree.
- **Acceptance criteria:** Transcript visibility follows only `show_in_transcript`; `hooks.show_in_tui` has no effect; status/count/bytes show for all records; content appears only for successful provider-visible items when style is `content`.
- **Guardrails:** Do not emit transcript event when `show_in_transcript=false`; do not leak content for invalid JSON/shape/failed hook.
- **Verification:** Tool lifecycle/output sink test captures events for true/false gate and content/metadata style.

### Task 3.3: Emit activity events from joined rows
- **What:** Emit mandatory `ActivityEvent::Started` followed by `ActivityEvent::Finished` for each injection display row when `settings.show_in_activity_tree` is true.
- **Where:** New joined helper in `src/agent/tool_lifecycle.rs`, using `ToolDispatchContext.parent_activity_id` and `activity_sender`.
- **Why:** Activity tree should show injection rows as children of related tool/message activity with normal lifecycle semantics.
- **Acceptance criteria:** Tool `after_tool` injection rows attach under parent tool activity; `after_assistant` / `after_reasoning` rows attach under message activity id only when parent exists, otherwise appear as safe root rows; no panic when parent id missing.
- **Guardrails:** Do not gate with `hooks.show_in_tui`; do not emit when `activity_sender` is absent; do not change existing hook lifecycle events.
- **Verification:** Activity event capture test asserts parent id, kind, status, metadata fields.

### Task 3.4: Add stable display correlation for replay/content pairing
- **What:** Add UI-only/local-only correlation data to injection audit/display records: `injection_id` or deterministic tuple `(phase, target_id, hook_index, sequence)` plus item count.
- **Where:** `src/hooks/mod.rs` `HookContextInjectionRecord` creation and `to_session_payload`; `src/agent/tool_lifecycle.rs` display helper.
- **Why:** Replay cannot safely pair `hook_context_injection` metadata with following `provider_context_item` content when multiple hooks/items exist without correlation or deterministic sequence.
- **Acceptance criteria:** Local-only audit payload includes stable display correlation/target id; provider-visible `ProviderContextItem` remains unchanged except if internal replay metadata already supports safe non-provider fields.
- **Guardrails:** Do not pollute provider request/replay semantics with hook metadata; correlation is for local UI/session audit only.
- **Verification:** Session payload test asserts correlation exists in `hook_context_injection` and absent from provider-visible content.

### Task 3.5: Source content from validated provider items only
- **What:** For `style=content`, populate content display from joined `outcome.context_items` / `ProviderContextItem` records, not raw hook stdout.
- **Where:** `src/agent/tool_lifecycle.rs:312-324` (`record_provider_context_item`) and call sites appending `after_hook_context_items` / message hook context items.
- **Why:** Validated provider-visible content is safe source and matches what provider actually receives.
- **Acceptance criteria:** Content display equals provider-visible injected message text after redaction/truncation; metadata style displays only counts/status/label/bytes.
- **Guardrails:** Do not read raw stdout for UI content; do not show content for rejected injection attempts.
- **Verification:** Test with valid content and invalid stdout sentinel proves only valid item content can display.

## Phase 4 — Transcript rendering

### Task 4.1: Reduce new output event into transcript rows
- **What:** Add Mission Control transcript reducer branch for `OutputEvent::ProviderContextInjection`.
- **Where:** `src/tui/state/mod.rs:1401-1495`.
- **Why:** Live Mission Control transcript must show injection visibility independent from activity tree.
- **Acceptance criteria:** With `style=content`, transcript shows concise header plus redacted injected content; with `style=metadata`, transcript shows label/status/item count/byte count only.
- **Guardrails:** Do not render raw markdown as trusted UI; run content through existing transcript sanitization/redaction. Keep row bounded/truncated using existing transcript preview helpers.
- **Verification:** Add reducer tests for content style, metadata style, disabled gate no row.

### Task 4.2: Choose transcript presentation
- **What:** Render as a distinct local/system-style transcript entry, not assistant/user conversation text.
- **Where:** `src/tui/transcript.rs` and `src/tui/state/mod.rs` if a new transcript item kind is needed.
- **Why:** UI must reveal injection without implying assistant authored it or user typed it.
- **Acceptance criteria:** Header resembles `provider context injection · <label> · success · 1 item · 42 bytes`; content body appears below only for `style=content`.
- **Guardrails:** Do not feed this UI row into provider replay or sessions as conversation text; display-only.
- **Verification:** Snapshot/unit test for transcript item text.

## Phase 5 — Activity tree rendering

### Task 5.1: Add labels and state text
- **What:** Add label helpers for injection activity rows and status text.
- **Where:** `src/tui/activity.rs:221-229`, `src/tui/state/activity_state.rs:242-249`.
- **Why:** Activity tree needs stable row text and detail pane fields.
- **Acceptance criteria:** Row label includes `provider context injection` and hook label; details include phase, status, item count, bytes, and target.
- **Guardrails:** Reducers must use `ActivityKind`, not parse label strings.
- **Verification:** Activity state tests assert label/detail fields.

### Task 5.2: Add render marks and theme color
- **What:** Add render mark/icon and theme mapping for injection kind.
- **Where:** `src/tui/render/activity.rs:198-205`, `src/tui/theme.rs:232-244`.
- **Why:** Injection rows should be visually distinct from generic hooks and diagnostics.
- **Acceptance criteria:** Running/success/failure statuses render consistently; metadata style does not affect activity color/mark.
- **Guardrails:** Do not disturb existing hook/tool/subagent theme mappings.
- **Verification:** Existing render tests compile; add focused mark/theme assertion if helpers are testable.

### Task 5.3: Parent assignment and aggregation
- **What:** Attach injection rows under tool/message parent id when that parent exists; otherwise create a root injection row. Update parent aggregation so `ActivityKind::ProviderContextInjection` failures behave like hook child failures and do not falsely fail successful parent tools.
- **Where:** `src/tui/state/activity_state.rs:281-430` and parent aggregation helpers below that file.
- **Why:** Injection is child context, not target tool result.
- **Acceptance criteria:** Successful injection under tool shows as child; invalid injection child can show failed/warn status without overriding successful tool result unless current hook policy already failed the tool/turn; missing message parent produces visible root row, not invisible orphan.
- **Guardrails:** Do not attach child to missing parent; do not change existing hook child aggregation semantics except adding equivalent injection-kind handling.
- **Verification:** Reducer test with parent tool success + child injection failed keeps parent display correct; reducer test with missing message parent shows root row.

## Phase 6 — Session replay hydration

### Task 6.1: Thread injected-content settings into history hydration
- **What:** Change `hydrate_session_history` API/callers so TUI session history receives current `InjectedContentSettings`.
- **Where:** `src/tui/sessions/history.rs` function signature and all callers/tests in `src/tui/**`.
- **Why:** Replay cannot honor `show_in_transcript`, `show_in_activity_tree`, or `style` without current settings.
- **Acceptance criteria:** Replay uses current settings, not persisted UI choices; tests cover settings false/true and content/metadata style.
- **Guardrails:** Do not mutate session JSONL or provider replay based on UI settings.
- **Verification:** History hydration tests invoke both disabled and enabled settings.

### Task 6.2: Hydrate `HookContextInjection` audit events for metadata rows
- **What:** In TUI session history, convert `hook_context_injection` records into transcript/activity display entries when corresponding settings are enabled.
- **Where:** `src/tui/sessions/history.rs:25-150` and relevant session event model helpers.
- **Why:** Resumed sessions should show same metadata visibility as live sessions.
- **Acceptance criteria:** Replayed metadata rows include phase, label, status, item count, bytes, and correlation/target id; local-only audit stays local UI, not provider replay.
- **Guardrails:** Do not make `HookContextInjection` provider-visible; do not mutate session JSONL.
- **Verification:** History hydration test for metadata style.

### Task 6.3: Hydrate `ProviderContextItem` for content style
- **What:** Pair `provider_context_item` session events to `hook_context_injection` success using the new correlation when available, otherwise deterministic ordered counts; fallback to metadata-only if ambiguous.
- **Where:** `src/tui/sessions/history.rs:136-150`; session event enum handling in `src/sessions/mod.rs:51-55`, `src/sessions/mod.rs:1701-1722` for event meanings.
- **Why:** Audit event intentionally omits raw content; provider-visible item is replay source for content display.
- **Acceptance criteria:** Replayed transcript/activity content matches live content style for successful unambiguous injections; metadata style ignores content text; ambiguous pairing never guesses content.
- **Guardrails:** Do not show content for failed/invalid records; do not expose content when current style is metadata.
- **Verification:** History hydration test with `hook_context_injection` + following `provider_context_item` events, plus ambiguous multi-hook fallback test.

## Phase 7 — Documentation

### Task 7.1: Update hook feature docs and configuration docs
- **What:** Document the three new settings, defaults, style modes, and per-surface gates.
- **Where:** `docs/features/tool-call-hooks.md`, `docs/features/configuration.md`, `docs/features/mission-control-tui.md` if present.
- **Why:** User-visible settings and Mission Control behavior must be discoverable.
- **Acceptance criteria:** Docs state `hooks.show_in_tui` does not control injection visibility; `style=metadata` hides injected content; default style is `content` but both surface gates default false.
- **Guardrails:** No secrets or real account/token examples.
- **Verification:** `rg -n "injected_content|show_in_transcript|show_in_activity_tree|provider context injection" docs/features README.md`.

### Task 7.2: Update README and example config if they list hook schema
- **What:** Add concise README pointer/summary and example settings snippet if existing config example enumerates hook settings.
- **Where:** `README.md`, `config/example.settings.json` if applicable.
- **Why:** Project convention says user-visible settings update README plus focused tests.
- **Acceptance criteria:** README references new settings or links to docs; example JSON validates if changed.
- **Guardrails:** Do not duplicate full hook docs in README; do not imply settings enable provider injection itself.
- **Verification:** `python3 -m json.tool config/example.settings.json >/dev/null` if edited.

## Phase 8 — Tests and verification

### Task 8.1: Focused tests
- **What:** Add tests for config, output emission, transcript reducer, activity reducer, and session hydration.
- **Where:** `src/config/hooks.rs`, `src/agent/tool_lifecycle.rs`, `src/tui/state/mod.rs`, `src/tui/state/activity_state.rs`, `src/tui/sessions/history.rs`.
- **Why:** New behavior crosses config → runtime events → UI reducers → replay.
- **Acceptance criteria:** Tests prove all five user criteria: transcript gate, activity gate, style toggle, replay matching live, no dependency on `hooks.show_in_tui`.
- **Guardrails:** Keep tests focused; no live provider credentials/network.
- **Verification:** Run exact targeted tests plus full suite.

### Task 8.2: Full verification commands
- **What:** Run final repo checks.
- **Where:** Repository root.
- **Why:** Enum additions and UI reducers have broad match exhaustiveness impact.
- **Acceptance criteria:** Commands pass:
  ```sh
  cargo fmt --check
  cargo check
  cargo test
  cargo clippy -- -D warnings
  cargo run --bin magi-code -- --help
  ```
- **Guardrails:** Only check `--help` for CLI exposure if these settings become CLI-visible; otherwise settings are config/docs-only.
- **Verification:** Paste command outcomes in implementation report.

## Risks / Unknowns

- **Risk:** Enum exhaustiveness across renderers may require no-op arms in classic output renderers. Impact: compile failures until every match is updated.
- **Risk:** Session replay pairing between `hook_context_injection` and `provider_context_item` may be ambiguous with multiple hooks/items. Impact: add correlation id; fallback metadata-only instead of guessing content.
- **Risk:** Activity parent aggregation may treat failed child injection as parent failure. Impact: tool row could look failed despite tool success; add reducer regression.
- **Risk:** Content style can expose injected content in local UI. Impact: intentional user setting, but must redact secret-shaped data and support metadata mode.
- **Unknown:** Exact transcript item model may not have local/system row kind; implementation may add one or reuse closest existing local event row if tests prove distinction.

## Acceptance Criteria

1. `hooks.injected_content.show_in_transcript=true` shows provider-context injection in Mission Control transcript.
2. `hooks.injected_content.show_in_activity_tree=true` shows provider-context injection in Mission Control activity tree.
3. `hooks.injected_content.style=content` shows redacted/truncated injected content; `metadata` shows only label/status/counts/bytes.
4. Visibility gates are independent from `hooks.show_in_tui`.
5. Replayed/resumed sessions match live display as closely as session event ordering permits.
6. Existing provider-context injection semantics, provider replay, hook execution, and local-only audit boundaries remain unchanged.
7. README/docs describe new settings and defaults.
8. Final verification commands pass.

## Recommended Implementation Subagent Dispatch Sequence

1. `TARS-Code-Writing-Execution`: Implement settings model + config tests.
2. `TARS-Code-Writing-Execution`: Implement output/activity display model + live lifecycle emission tests.
3. `TARS-Code-Writing-Execution`: Implement transcript/activity reducers and render/theme updates + UI tests.
4. `TARS-Code-Writing-Execution`: Implement session history hydration + replay tests.
5. `TARS-Code-Writing-Execution`: Update README/docs/config examples.
6. `TARS-Execution-Review`: Review changed files for provider/session leakage, settings defaults, reducer regressions, and dead code.
7. `TARS-Code-Writing-Execution`: Address review findings and run full verification.
