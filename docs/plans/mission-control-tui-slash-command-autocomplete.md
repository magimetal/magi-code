# Mission Control TUI Slash-Command Autocomplete Plan

## Objective

Add custom slash-command autocomplete to the Mission Control TUI using the existing `ratatui`/`crossterm` stack and candidates from `CommandRegistry::list()`, without adding dependencies or enabling full classic-shell slash-command execution beyond the existing `/quit` behavior.

## Key Decisions

- Matching: prefix-only, case-sensitive matching against the active token after `/`.
- Scope of active token: first whitespace-delimited token only for v1, and the prompt must begin with `/`. Leading whitespace hides autocomplete. Autocomplete is hidden once the cursor is outside that first token.
- Candidate labels: render command names with a leading slash, e.g. `/model`, even though registry names omit the slash.
- Accept key: `Tab` accepts the selected suggestion when autocomplete is visible and prompt is focused.
- Navigation keys: `Up`/`Down` move through autocomplete suggestions when visible and prompt is focused; existing prompt vertical cursor movement remains active when autocomplete is hidden.
- Dismiss key: `Esc` dismisses autocomplete first when visible; otherwise it keeps the current global behavior of focusing the prompt and closing help.
- Submit key: `Enter` keeps submitting the prompt and does not accept suggestions.
- Popup size: bounded list near the prompt, capped to a small visible count, with graceful clipping in small terminals.
- State ownership: autocomplete state is display-only inside `MissionControlState` in `src/tui/state.rs`; it must not be written to JSONL sessions, provider messages, settings/config, cache structures, or any serde-serialized data.

## Implementation Tasks

### 1. Add TUI-only autocomplete data model and reducer helpers

**What**

Add small display-only structs and methods to `src/tui/state.rs`:

- `AutocompleteCandidate { name: String, description: String }`.
- `AutocompleteState { candidates: Vec<AutocompleteCandidate>, selected: usize, token_start: usize, token_end: usize, dismissed_for_token: Option<String> }` or equivalent.
- `MissionControlState::autocomplete: Option<AutocompleteState>`.
- Helper methods to:
  - identify the first-token slash command range around `prompt_cursor` using byte indices on char boundaries only when `prompt_input` begins with `/` and the cursor is inside that first whitespace-delimited token;
  - recompute visible candidates from a borrowed candidate slice after prompt edits/cursor moves;
  - dismiss suggestions for the current token;
  - move selection up/down with clamping or wrapping, and clamp/reset `selected` whenever candidates are recomputed so it never indexes past the visible candidate list;
  - accept the selected suggestion by replacing only `token_start..token_end` with `/{name}` and preserving surrounding text;
  - clear autocomplete from `clear_prompt_input()` and `take_prompt_for_submit()`.

**References**

- `src/tui/state.rs`
- `src/commands/mod.rs`

**Acceptance criteria**

- `/mo` with cursor in the first token can produce a candidate for `/model`.
- ` /mo` and other leading-whitespace prompts keep autocomplete hidden.
- `/mo extra` shows autocomplete only while the cursor is inside `/mo`; moving the cursor into whitespace or later tokens hides it.
- The active token range is byte-safe for UTF-8 prompt text.
- Accepting a suggestion replaces only the active slash-command token and preserves text before/after the token.
- Autocomplete closes when the active token no longer begins with `/`, the prompt no longer begins with `/`, the cursor leaves the first token, no candidates match, dismissed for the same token, or after acceptance.
- Selection is reset or clamped after filtering so recomputation cannot leave `selected` out of bounds.
- Existing prompt cursor, prompt scroll, transcript, activity tree, and detail state behavior remains unchanged when autocomplete is absent.

**Guardrails**

- Do not serialize autocomplete state or add any autocomplete type/field to session records, provider messages, settings/config, cache structures, or serde-serialized data.
- Do not add fuzzy matching, ranking, aliases, or command execution.
- Do not introduce new dependencies or unsafe code.
- Keep helpers unit-testable without a terminal.

**Verification**

- Add/update `#[cfg(test)]` tests in `src/tui/state.rs` covering:
  - prefix filtering;
  - hidden state for non-slash input, leading whitespace before `/`, cursor outside the first whitespace-delimited token, no matches, and dismissed token;
  - UTF-8-safe token replacement;
  - preserving surrounding prompt text;
  - selection clamping/reset after filtering reduces or changes candidate lists;
  - clearing autocomplete on submit/clear.
- Future command: `cargo test tui::state`.

### 2. Pass registry-derived candidates into the TUI state update path

**What**

Update `src/tui/mod.rs` so `MissionControlApp::run` builds a stable TUI autocomplete candidate list from `self.commands.list()` once before the event loop, then passes it into input handling. Keep `CommandRegistry` as the source of truth; no registry contract change should be needed.

Suggested shape:

- Map each `SlashCommand` into `state::AutocompleteCandidate` with cloned `name` and `description`.
- Replace calls to `input::handle_key_with_viewport(key, &mut state, prompt_viewport)` with a new signature that also receives `&autocomplete_candidates`.
- After initialization of `MissionControlState`, call a recompute helper if needed only when prompt text changes; initial empty prompt should remain hidden.

**References**

- `src/tui/mod.rs`
- `src/tui/input.rs`
- `src/tui/state.rs`
- `src/commands/mod.rs`

**Acceptance criteria**

- TUI suggestions come from `CommandRegistry::list()` and include built-in plus registered skill commands.
- No extra registry is constructed in the TUI layer.
- Existing status text can continue to report command count from `self.commands.list().len()`.

**Guardrails**

- Do not change classic shell command behavior.
- Do not add persistent state to `ShellState`, session records, provider messages, settings/config, cache structures, or serde-serialized data.
- Do not change `CommandRegistry::list()` unless implementation evidence proves it necessary.

**Verification**

- Add a focused test in `src/tui/mod.rs` only if a new adapter/helper is introduced there; otherwise cover through input/state tests.
- Future command: `cargo test tui`.

### 3. Update prompt key handling for autocomplete navigation, accept, and dismiss

**What**

Modify `src/tui/input.rs` to make autocomplete consume prompt-focused keys before normal prompt/activity actions when visible:

- `Tab`: accept selected suggestion; do not toggle focus while autocomplete is visible.
- `Up`/`Down`: move autocomplete selection; do not move prompt cursor while autocomplete is visible.
- `Esc`: dismiss autocomplete first; if no autocomplete is visible, keep existing focus-prompt/help-close behavior.
- Prompt edits (`Char`, `Backspace`, `Delete`, cursor movement, newline insertion, clear) should recompute or clear autocomplete after mutating input/cursor.
- `Enter`: keep current submit semantics; submit should clear autocomplete through `take_prompt_for_submit()`.

Update `help_text()` and/or keybinding descriptions so users can discover `Tab` accept, `Up`/`Down` navigate, and `Esc` dismiss behavior.

**References**

- `src/tui/input.rs`
- `src/tui/state.rs`

**Acceptance criteria**

- Existing `Tab` focus toggle still works when autocomplete is hidden.
- Existing prompt `Up`/`Down` cursor movement still works when autocomplete is hidden.
- Existing activity `Up`/`Down` selection still works when activity is focused.
- Existing `/quit` submit-to-exit behavior is preserved.
- Autocomplete state updates after every prompt mutation relevant to the active token.

**Guardrails**

- Avoid duplicate keybindings in the static keymap; handle autocomplete as a visible-state override rather than adding conflicting `Prompt` bindings for `Tab`/`Esc`/arrows.
- Do not make `Enter` accept suggestions.
- Do not regress `Ctrl-C`, `Ctrl-D`, `Shift-Enter`, prompt scrolling, or help toggling.

**Verification**

- Update `src/tui/input.rs` tests covering:
  - `Tab` accepts when autocomplete is visible;
  - `Tab` still toggles focus when hidden;
  - `Up`/`Down` navigate suggestions when visible and move cursor when hidden;
  - `Esc` dismisses autocomplete before focus/help behavior;
  - `/quit` still exits on `Enter`;
  - prompt edits recompute/hide suggestions as expected.
- Future command: `cargo test tui::input`.

### 4. Render the autocomplete popup near the prompt

**What**

Update `src/tui/render.rs` to draw a `ratatui` popup when `state.autocomplete` is visible:

- Draw after `draw_prompt` and before any help overlay/final overlay pass so it overlays nearby UI without changing persisted state, while help remains visually authoritative if open.
- Use `Clear` plus `Paragraph`/`Line`/`Span` inside a `Block` titled something like `Slash commands`.
- Show up to a bounded number of candidates, e.g. 5 or 6.
- Each row should include `/{name}` and the description.
- Highlight the selected candidate with `Modifier::REVERSED`.
- Place above the prompt when there is room; otherwise place just below/over the prompt area with bounded height. Keep coordinates saturating for small terminals.
- Preserve render ordering: base layout first, prompt, autocomplete popup, then help/other overlays last so help can cover autocomplete.

**References**

- `src/tui/render.rs`
- `src/tui/state.rs`

**Acceptance criteria**

- Popup appears near the prompt when suggestions are visible.
- Popup displays command name and description.
- Selected suggestion is visually distinct.
- Small terminal dimensions do not panic or produce invalid rectangles.
- Existing layout heights for prompt/transcript/activity/detail are not changed solely to fit the popup.

**Guardrails**

- Do not change terminal lifecycle or raw-mode handling.
- Do not rely on browser/DOM validation; this is a terminal UI.
- Do not expand rendering into command execution state.

**Verification**

- Update `src/tui/render.rs` `TestBackend` tests covering:
  - popup title and candidate labels render when autocomplete is visible;
  - popup is absent when autocomplete is hidden;
  - selected row styling can be asserted from buffer cell modifiers if practical, otherwise assert selected candidate text is present and covered by input/state tests;
  - small terminal render does not panic.
- Future command: `cargo test tui::render`.

### 5. Document TUI autocomplete controls and current execution limitation

**What**

Update README Mission Control TUI guidance and any TUI help text touched in Task 3:

- Mention that typing `/` as the first character of the prompt shows command suggestions for the first whitespace-delimited token only; leading whitespace hides suggestions.
- Document `Up`/`Down` navigation, `Tab` accept, and `Esc` dismiss.
- Preserve and clarify the limitation that suggested classic-shell commands such as `/model`, `/login`, and `/skill:<name>` are not executed in TUI mode yet; `/quit` remains the special TUI exit command.

**References**

- `README.md`
- `src/tui/input.rs`
- `docs/prd/0007-mission-control-tui-slash-command-autocomplete.md`

**Acceptance criteria**

- README matches implemented keybindings and behavior.
- Help text mentions autocomplete controls.
- Documentation does not imply full slash-command execution in TUI mode.

**Guardrails**

- Do not update PRD status in this implementation unless explicitly requested by a documentation-governance task.
- Do not modify generated `AGENTS.md` files.

**Verification**

- Manual read-through of README Mission Control section confirms first-character `/` scope and leading-whitespace hidden behavior.
- Existing `help_text_is_generated_from_keymap` test may need updates if help text gains static autocomplete guidance.

### 6. Add/update integration-level safety coverage only where useful

**What**

Consider adding a small assertion to `tests/foundation.rs` only if public API or registry behavior changes. Preferred outcome: no public API change, so keep most coverage in module tests.

If a registry behavior test is needed, extend `slash_command_registry_contains_mvp_and_skill_commands` to confirm `CommandRegistry::list()` includes skill commands and descriptions used by autocomplete.

**References**

- `tests/foundation.rs`
- `src/commands/mod.rs`

**Acceptance criteria**

- Foundation tests continue to validate registry coverage if touched.
- No public exports are added solely for autocomplete unless externally imported by integration tests or existing crate API conventions require it.

**Guardrails**

- Do not expose TUI-only autocomplete types as public crate API.
- Do not add brittle terminal snapshot tests to foundation coverage.

**Verification**

- Future command if touched: `cargo test slash_command_registry_contains_mvp_and_skill_commands`.

## Implementation Order

1. Add `AutocompleteCandidate`/autocomplete state helpers in `src/tui/state.rs` with unit tests.
2. Update `src/tui/input.rs` signatures and key handling using injected candidates, with unit tests.
3. Wire `MissionControlApp::run` in `src/tui/mod.rs` to derive candidates from `CommandRegistry::list()` and pass them to input handling.
4. Add popup rendering in `src/tui/render.rs` with `TestBackend` coverage.
5. Update README and TUI help text.
6. Run targeted tests, then broad checks.

## Future Verification Commands

Smallest useful verification sequence for implementation:

```sh
cargo test tui::state
cargo test tui::input
cargo test tui::render
cargo test tui
cargo fmt --check
```

Broader final confidence check if time permits:

```sh
cargo test
```

Manual TTY verification after automated checks:

```sh
cargo run --bin mc -- --tui
```

Manual checks:

- Type `/`, `/m`, and `/mo`; confirm suggestions appear and filter to `/model`.
- Type ` /mo`; confirm suggestions remain hidden because the prompt has leading whitespace.
- Type `/mo extra`; confirm suggestions show only while the cursor is inside `/mo` and hide when the cursor moves into whitespace or later tokens.
- Use `Down`/`Up`; confirm selection moves without moving the prompt cursor.
- Press `Tab`; confirm selected command replaces only the first token.
- Press `Esc`; confirm popup closes without exiting.
- Press `Enter` on `/quit`; confirm TUI exits.
- Try `/model`; confirm it is submitted as a prompt or otherwise not executed as a classic-shell command, matching README limitation.
- Resize to a small terminal; confirm no panic and terminal restores correctly on exit.

## Risks / Unknowns

- **Observed:** `Tab` is currently a global focus toggle, so autocomplete must override it only while visible to avoid a regression.
- **Observed:** `Up`/`Down` currently move the prompt cursor when prompt-focused, so autocomplete navigation must be visibility-gated.
- **Observed:** README currently states classic slash commands are not processed in TUI mode; docs must preserve that limitation.
- **Inferred:** Prompt-start, first-token-only autocomplete is the lowest-risk v1 behavior and aligns with command-position semantics.
- **Unknown:** Exact visual placement may need adjustment after manual TTY testing on very small terminals.

## Out of Scope

- Full TUI slash-command execution for `/model`, `/login`, `/logout`, `/session`, `/new`, `/compact`, `/resume`, or `/skill:<name>`.
- Fuzzy matching, history-aware ranking, aliases, or command-specific argument completion.
- New dependencies, async runtime changes, terminal lifecycle changes, or provider/session payload changes.
