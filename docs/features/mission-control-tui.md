# Mission Control TUI

[Feature docs index](README.md) · [Repository README](../../README.md)

## Purpose

Use the opt-in ratatui Mission Control interface, activity tree, transcript, modals, autocomplete, model/thinking controls, and keyboard shortcuts.

## Details

### Startup and readiness

CLI setup still runs before Mission Control: it loads settings/config and instructions, discovers skills, and performs session setup/discovery. It schedules automatic session pruning before entering the interactive TUI runtime on an unjoined background thread; pruning may overlap interactive startup and is not readiness-critical. The first-frame/edit responsiveness contract begins at that boundary; it is not a whole-process startup guarantee.

At that boundary, `magi-code --tui` draws its first frame before the Mission Control readiness loader finishes. The prompt is focused and editable immediately. The accepted latency gate is a strict controlled `TestBackend` `<50 ms>` measurement from process-side edit receipt through bounded post-drain/state projection to completed Ratatui draw. The `<16 ms>` edit-to-draw target is non-gating and remains unverified on a physical terminal; the measurement does not cover physical terminal write/flush, and no physical TTY test has been performed.

Before a prompt can execute, critical readiness uses the current settings/policy snapshot, resolves the selected primary-agent profile (or explicit no-selection), loads enabled subagent profiles, and connects, initializes, and runs `tools/list` for every configured enabled MCP server. Autocomplete candidates, session titles, Git/branch lookup, and other display-only decoration do not hold execution. Decoration is best effort and may be detached after a short shutdown grace. Failures in the selected primary agent, enabled subagent profiles, or strict MCP startup prevent execution; non-selected/disabled profile diagnostics and decoration warn without blocking. Mission Control's MCP startup gate is intentionally stricter than `magi-code mcp list`, classic shell, and other best-effort MCP diagnostics; see [MCP stdio and HTTP tools](mcp-stdio-tools.md).

### Startup prompt queue

During readiness, one normal prompt can be accepted. The accepted prompt is immutable; the editor clears, and later typing continues as a separate draft. A second normal submission is rejected without replacing either the queued prompt or the draft. `Alt-C` cancels the queued prompt and preserves the draft. `/help` and `/quit` remain immediate; all other slash commands are blocked until readiness. After readiness, an input fence confirms that no later input changed the queue decision, then the queued prompt runs exactly once. An untouched `--prompt` follows this same queue and fence rather than a separate eager-submit path.

If an execution-critical startup item fails, Mission Control restores the terminal, exits nonzero, and never runs the queued prompt. The one-item startup queue is separate from active-run steering. For non-interactive use, pipes, or automation, use `--print`.

### Provider connection

`/login` opens one staged **Connect Provider** modal. Its first stage lists OpenAI Codex, Anthropic, and Custom Provider with current status; `Up`/`Down` selects a row and `Enter` starts setup.

- **OpenAI Codex:** OAuth stays in the modal. `Ctrl-Y` copies the authorization URL; `Ctrl-O` opens it in the browser. Paste the final redirect URL or authorization code into the transient, redacted fallback field and press `Enter`. `Esc` cancels active OAuth.
- **Anthropic:** The modal shows environment/API-key setup guidance instead of requesting or storing the key.
- **Custom Provider:** Enter a label, base URL, and optional API-key environment-variable name. The form never accepts the key value. `Tab` and `Shift-Tab` move between fields. Reusing an existing provider id requires explicit replacement confirmation; `Enter` replaces it and `Esc` returns to the form.
- **Outcomes:** Success closes with `Enter` or `Esc`. An error offers `Enter` to retry, `Backspace` or `Left` to go back, and `Esc` to close. Before Saving, cancel preserves existing credentials and settings; OAuth cancellation stops active OAuth. Saving is non-cancellable once durable custom-provider persistence begins: the modal stays open and reconciles completion.

### Prompt editing and paste

Mission Control uses one `PromptEditor` backed by a canonical `tui-textarea-2` `TextArea`. The dependency is pinned as:

```toml
tui-textarea = { package = "tui-textarea-2", version = "=0.13.2", default-features = false, features = ["no-backend", "search"] }
```

The `TextArea` owns the visible prompt projection, cursor, selection, private viewport/screen mapping, and native edit state. `PromptEditor` keeps collapsed paste atoms in a private sidecar: each atom stores its normalized payload and visible range, while its label contains only a local id and logical line count. Payloads are never included in the label or `PromptEditor` debug output. Ordinary text, including typed text that merely looks like a paste label, remains ordinary text.

`Enter` still submits, `Shift-Enter` inserts a newline, and autocomplete/modal handling takes precedence before prompt editing. The startup queue and paint fence, active-run steering, and rejected-submit restoration remain application-level behavior. The existing OSC52 clipboard path copies non-empty selected prompt text. Prompt rendering uses only the visible projection, preserves focus/blink behavior, and grows dynamically from 1 to 5 visual rows. Mouse prompt selection and hit-testing use the mapping from the rendered textarea; mouse-wheel events over Prompt are ignored, so use cursor keys to navigate long prompts.

The pinned `TextArea` keeps its native bounded default of 50 history entries for ordinary drafts. Once a collapsed atom is present, `PromptEditor` uses a bounded semantic history with the same 50-edit limit so the atom payload is restored as one undo/redo edit; no second mirrored history index is exposed to the application.

The pinned release has an upstream viewport-size limitation: logical prompt text, cursor, selection, and history remain lossless, but measured screen rows and private viewport coordinates are stored as `u16`. The `search` feature is an internal fallback only for logical zero-width scalar positions; its temporary pattern is cleared after movement. It does not provide grapheme safety or remove the viewport limitation. If the rendered cursor row exceeds `u16::MAX`, the visible window, native cursor, or mouse hit-testing may be wrong. A reviewed upstream release with a lossless viewport-row fix is required before the ignored real-render diagnostic is enabled; the exact dependency pin remains in force until then. Prompt wheel input is intentionally ignored because the public textarea scroll API changes cursor/selection state and no independent private viewport API is exposed; use cursor keys for long prompts.

Terminal paste is routed explicitly from `Crossterm Event::Paste`; the Windows text-burst fallback remains explicit as well. Both paths use the same classifier and reducer. Input and paste normalize CRLF and lone CR to `\n`, preserve tabs and newlines, and strip other C0 controls, `ESC`, and `DEL`. A normalized paste collapses when it has at least 3 logical lines or more than 800 UTF-8 bytes, and is displayed as `[Pasted #N · X lines]`. Slash-leading text after optional leading whitespace and bang-leading text remain ordinary prompt text so slash and shell commands keep their existing behavior. The complete normalized prompt is capped at 1 MiB UTF-8 bytes; the hidden payload length, rather than the label length, is used for this check. An edit that would exceed the resulting total is rejected atomically rather than truncated, with visible status `Prompt is limited to 1 MiB; edit rejected`.

Collapse thresholds are fixed policy; no setting controls them.

Collapsed atoms are indivisible for cursor movement, backspace/delete, selection, mouse hit-testing, and semantic undo/redo. Submit, selected copy, history restoration, and agent/provider input use the expanded normalized payload. Autocomplete uses only the visible prompt projection and visible offsets; it never reads or expands hidden atom content. Rejected submission restores both the visible label and its private payload atomically.

The editor adds undo/redo, word movement/deletion, and selection controls listed below. Movement follows the selected crate's character-based model; Mission Control does not claim grapheme-cluster-safe movement.

### Fast mode

`/fast`, `/fast on`, `/fast off`, and `/fast status` are available in Mission Control. Mutations (`/fast`, `/fast on`, and `/fast off`) are idle-only; `/fast status` and invalid usage remain usable while a provider run is active. Persistence runs off the UI loop, and Mission Control changes its in-memory setting only after disk write succeeds. While persistence is pending, a second Fast mutation and a new prompt or compaction launch are blocked and input is restored; status, help, and quit remain usable. Accepted persistence is settled during cleanup. The startup settings snapshot is authoritative; a successful `/fast` write updates it for later work.

When provider/model metadata is available, the prompt always shows a persistent `Fast: <state>` marker. It reports `Off` when Fast is disabled, `Unavailable` when Fast is enabled but the current provider/model has no Fast capability, `WillRequest` when Fast is on and an eligible request will be sent, `Confirmed` when the requested tier was returned, `Different (tier "<reported-tier>")` when the provider reports another tier, and `Unconfirmed` when no processing tier was reported. Fast is effective only for eligible provider/models; Codex follows its catalog/fallback rules, while a custom provider must declare a matching nested `fast_mode` capability explicitly. Color-enabled terminals may add a deterministic right-to-left rainbow animation to only the provider/model text at about 83 ms per frame; rainbow is decoration, and the text marker remains the accessibility cue when color is disabled. Thinking, context, separators, spaces, and hotkeys retain normal styles. During a running prompt, `Alt-M` is hidden but the animation remains paced. Fast applies to eligible primary turns, subagents, and blocking compaction; session-title requests are excluded.

### Exit and cleanup limits

Mission Control restores the terminal before worker cleanup. On exit or critical failure, cancellation is requested first; critical startup and provider workers each have a 2 s cleanup join bound before detach/error. Cleanup waits for accepted Fast persistence workers; that final join has no fixed total bound if filesystem work after lock acquisition stalls. Decorative work has only a short shutdown grace and may be detached. A detached non-cooperative startup or provider worker is not covered by a no-side-effects guarantee; user-facing behavior is limited to terminal restoration and bounded worker handling.
Export workers are cancelled on shutdown and joined before cleanup completes, so archive publication cannot continue after the TUI has torn down.

HTTP MCP uses blocking POST/body operations. Once an HTTP POST is in flight it cannot be interrupted by cancellation, and `notifications/initialized` uses the same path. The 2 s critical join may detach a worker before the server's configured request timeout; that detached worker can remain in the call until the timeout (30 s by default, 300 s maximum), so cancellation is not observed in flight. The terminal is restored first. Cancellation before the request starts, and stdio/pending-response paths, remain responsive.

The prompt border displays running status/cancel actions on upper left and prompt/agent controls on lower left. Lower-right metadata keeps right alignment and shows live context usage as `Ctx   5%/272k`, followed by provider/model/thinking metadata when available; `[Alt-M]` changes model. Context usage remains visible while a new prompt starts, then refreshes as estimates arrive; switching models or sessions hides usage until the new context is known. Login fallback remains visible when no provider is ready. Footer left shows `Cwd: <cwd> • Branch: <branch>` when a branch is available; footer right shows `MAGI-CODE vX.Y.Z`.
The right column is visible by default. When space permits, its far-right vertical rail contains `Activity` and `Summary` click targets; the Activity tab shows the Activity Tree and Selected Activity Detail, while Summary currently shows a placeholder. `Alt-1` selects Activity and `Alt-2` selects Summary; when the right column is visible, either shortcut focuses the selected tab's pane. When the rail is present, clicking a label does the same. In normal context, `Tab` cycles focus through Prompt, Transcript, and the selected tab's primary pane—Activity Tree or Summary. Reaching that primary pane reveals the right column if it was hidden. Autocomplete and modals keep their own `Tab` behavior. `Alt-A` hides or shows the entire right column, including the rail; when hidden, the transcript title provides the show action. `Ctrl-T` focuses Activity Tree.

Transcript title starts at pane top with horizontal inset, followed by one blank row before transcript content when space permits. Transcript keeps visual scrollbar and scroll behavior without textual scroll-position labels.

Transcript entries render as full-width cards with role-specific headers and status marks. Tool cards use bounded, sanitized summaries tailored to browser, bash, read, grep/AST grep, web/code search, find, list-files, repo-map, write, `hash_edit`, and `view_image` calls; the Activity tree and Selected Activity Detail remain the route to complete captured tool detail. `write` and `hash_edit` cards appear while running, then reconcile in place to success, cancellation, or failure. A successful `hash_edit` card includes at most four changed diff lines and marks a limited preview; Selected Activity Detail retains the larger display-only applied diff.

Live `subagents` calls render as a subagent card with aggregate settled/running/failed/waiting counts, clickable task chips, the selected task's intent and a configurable number of most recent activity lines (five by default), `[Follow live]`, and `[View Subagent ↗]`. Task chips include the configured agent name when available, falling back to the task identity; the selected task also shows its identity and resolved provider/model/reasoning level when available. Selecting a chip pins that task, Follow live toggles automatic selection of the most recently updated task, and turning it off restores the preserved pinned task. View Subagent opens a display-only live viewer for the clicked task and its sibling tasks from the same batch; the viewer updates from the in-memory activity projection, supports tab switching and bounded timeline scrolling, and closes without changing the underlying Mission Control selection or scroll state. Stalled tasks suppress late task-start events after terminal failure. These controls are display-only and do not alter provider or session data.

When tool-call hooks are enabled and `automation.hooks.show_in_tui` is `true`, matching before/after hooks appear as child activity rows under the related tool with running, success, or failure status plus sanitized phase/label/tool metadata; default `false` keeps successful hook runs quiet. Provider context injection rows use separate `automation.hooks.injected_content` gates: `show_in_transcript` displays distinct local/system transcript rows, `show_in_activity_tree` displays activity rows under the related tool/message when available or as root rows otherwise, and both gates default to `false`. `automation.hooks.show_in_tui` does not control provider context injection visibility. `automation.hooks.injected_content.style` defaults to `content`, showing redacted/truncated injected content; `metadata` hides injected content and shows only label, status, item count, and byte count. These settings only affect Mission Control display and do not enable provider context injection itself. Typing `/` as the first prompt character opens slash-command suggestions for `/help`, `/login`, `/logout`, `/fast`, `/setmodel`, `/models`, `/skills`, `/sessions`, `/system-prompt`, `/new`, `/export`, and `/quit`. Typing `@` anywhere in the prompt opens fuzzy file-tag suggestions for regular files under the active working directory; accepted suggestions insert slash-normalized relative tags such as `@src/lib.rs`. Typing `$` anywhere in the prompt opens fuzzy skill-tag suggestions for enabled discovered skills; accepted suggestions insert literal tags such as `$rust-dev`. Skill tags are prompt text only: they do not auto-load skills or add provider/session metadata. Typing `#` anywhere in the prompt opens context-tag suggestions for `#tree` and `#git-status`; accepted suggestions insert literal tags and never execute commands or submit the prompt. Context tags expand only after prompt submission in top-level `--print`, classic shell, and Mission Control prompts: `#tree` injects bounded `tree` output, `#git-status` injects bounded `git status` output, commands run in the active working directory through guarded bash execution, and command failures appear as bounded context blocks.
The slash-command suggestions also include `/export`. `/export` requires an active persisted session, runs only while idle, and writes the private archive under `$MC_HOME/exports`; its completion status is shown in the normal TUI status area.

## Controls

| Key | Behavior |
| --- | --- |
| `Enter` | Submit prompt when Prompt is focused. During startup, accept one normal prompt into the startup queue. Accept autocomplete when suggestions are visible. |
| `Shift-Enter` | Insert newline in prompt. |
| `Left` / `Right` | Move the prompt cursor by character when Prompt is focused. |
| `Up` / `Down` | Route by focused pane or active modal/autocomplete: in Prompt, move the cursor vertically; elsewhere, scroll or move the focused selection. |
| `Mouse wheel over Prompt` | No-op; the prompt editor is navigated with cursor keys. |
| `Ctrl-Z` / `Ctrl-Y` | Undo or redo a prompt edit when Prompt is focused; in Codex OAuth, `Ctrl-Y` copies the authorization URL. |
| `Ctrl-O` | Open the Codex OAuth URL in the browser while the Connect Provider modal is in its OAuth stage. |
| `Ctrl-Left` / `Ctrl-Right` | Move the prompt cursor by word. |
| `Ctrl-Backspace` / `Ctrl-Delete` | Delete the previous or next prompt word. |
| `Shift-Arrow` | Extend the prompt selection with the arrow direction. |
| `Ctrl-A` | Select all prompt text. |
| `Ctrl-C` | Copy a non-empty selected prompt range through OSC52. With no non-empty selection, clear input, or exit when input is empty. |
| `Ctrl-D` | Exit. |
| `Alt-A` | Hide or show the entire right column, including the vertical Activity/Summary rail. Hiding moves right-column focus to Transcript; showing does not change the current focus. This display-only choice is not persisted. |
| `Alt-P` | Focus Prompt and close help. Subsequent typing edits the prompt. |
| `Esc` | Focus prompt, close help/modal, or cancel active modal action. For provider connection, before Saving, cancel preserves existing credentials and settings; OAuth cancellation stops active OAuth. Saving is non-cancellable once durable custom-provider persistence begins: the modal stays open and reconciles completion. |
| `Tab` | In normal context, cycle focus through Prompt, Transcript, and the selected tab's primary pane (Activity Tree or Summary). Reaching the selected primary pane reveals a hidden right column. Accept autocomplete suggestions when visible. In the Connect Provider custom-provider form, move to the next field; in the `/sessions` modal, move focus between session list and preview. |
| `Alt-1` / `Alt-2` | Select the Activity or Summary tab, respectively, and focus its pane when the right column is visible. Future tabs continue the number sequence. |
| `Shift-Tab` | Cycle primary-agent selection normally; in the Connect Provider custom-provider form, move to the previous field; in the `/sessions` modal, move focus back to the session list when the terminal delivers `BackTab`; terminal-dependent. |
| `Ctrl-T` | Focus Activity Tree. |
| `Ctrl-Shift-Right` / `Ctrl-Shift-Left` | Switch to activity-focused columns, or restore transcript-focused columns. `Alt-Right` / `Alt-Left` remain secondary aliases where terminals deliver them. |
| `F1` or `/help` | Toggle/open help overlay. |
| `Alt-E` / `Alt-C` | Expand or collapse all activities. While a prompt is running, `Alt-C` requests cancellation of that active prompt; during startup, it cancels the queued prompt and preserves the current draft. Neither action submits editor text. |
| `Alt-F` / `Alt-R` | Select the first failed or running activity. |
| Left click / drag | In Prompt, place the cursor or select prompt text using textarea hit-testing; elsewhere select transcript text, expand/collapse Activity Detail metadata, or activate subagent card task, Follow live, and View Subagent controls. While the live subagent viewer is open, mouse input is consumed; wheel scrolls its timeline and clicks switch sibling tabs. |
| Terminal paste | Route explicit `Crossterm Event::Paste` input, or the Windows text-burst fallback, through the prompt normalization and limit policy above. |

During a running prompt, the prompt upper-left border shows `[Alt-C] to cancel` next to the activity/status label while cancellation is still actionable. Cancellation stops at the next safe runtime boundary; an already-started blocking provider request or tool may finish its current blocking call before Mission Control reports the run as settled and accepts the next prompt.

The Activity tree and Selected Activity Detail panes show tool and subagent lifecycle state. The Summary tab remains a placeholder until summary content is implemented. Generic diff activity output remains available in Selected Activity Detail. Footer branch status, `#git-status` context injection, and Git-aware autocomplete remain available; Mission Control does not expose a separate Git list or diff pane.

Selected tool detail uses stable sections: `Status`, `Tool • <actual name> • <label>`, `Metadata / Params`, and `Sanitized Output`; live successful `hash_edit` may add `Applied Diff`. Tool metadata starts collapsed as `▸ Metadata / Params`; other activity metadata follows the same disclosure behavior under `▸ Metadata`. Click the metadata heading to expand it with a `▾` marker, and click again to collapse it. Selecting another activity restores the collapsed default. The pane retains every submitted parameter and result-metadata field while recursively redacting credential-like values and sanitizing terminal controls. Output is complete up to each tool's native capture limits; native truncation metadata stays available when metadata is expanded. Parent `subagents` output is not compacted in this pane. Applied diffs are display-only and are absent after session hydration. Classic/print output and provider-visible tool output keep existing formats and compression behavior.
The `/sessions` modal opens as an expanded session switcher. When terminal space permits, left column lists sessions newest-first and marks current session; right column previews selected session with first and most recent user/assistant conversational messages. Preview ignores tool-only, hook, context-cache, title, and diagnostic events, and displayed text is sanitized/redacted. Controls: `Tab`/terminal-delivered `Shift-Tab` changes modal focus, `Up`/`Down` moves list or scrolls preview by focus, mouse wheel scrolls hovered column, `Enter` switches from either focus, and `Esc` closes without switching.

`/export` runs the local archive writer off the UI loop. It rejects arguments and duplicate requests, requires an active persisted session, and ignores a completion that belongs to a session changed while the export was running. The archive contains raw session data and a manifest; existing destination files are preserved.

---

[Back to feature docs](README.md) · [Back to repository README](../../README.md)
