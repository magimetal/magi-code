# PRD-0063: Built-in view_image Tool

- **Status:** Completed
- **Date:** 2026-06-20
- **Author:** Magi Metal
- **Related:** [ADR-0044](../adr/0044-view-image-tool-uses-tool-internal-vision-http-requests.md)
- **Supersedes:** N/A

## Problem Statement

Magi-code can inspect text files, run local tools, search public sources, and delegate subagents, but it has no first-class tool for asking a configured vision model to inspect a local image. When a task depends on screenshots, diagrams, UI captures, or image-based error output, the assistant must ask the user to describe the image or use ad hoc shell/browser workarounds that do not provide model vision.

Users need a built-in `view_image` tool that accepts an absolute local image path plus a user prompt, sends a controlled system markdown prompt, the image, and the user prompt to a settings-configured vision model, then returns the model's text response as the tool result.

## User Stories

- As a user, I want the assistant to inspect a local image file by path so that screenshots and diagrams can inform coding and debugging tasks.
- As an assistant using built-in tools, I want a predictable `view_image` schema with an image path and prompt so that image analysis does not require improvised shell commands.
- As a maintainer, I want vision-model selection to come from settings so that image analysis uses explicit user configuration instead of hidden defaults.
- As a security-conscious user, I want path validation, bounded image handling, and sanitized diagnostics so that the tool does not become an arbitrary binary exfiltration or secret-leaking surface.

## Scope

### In Scope

- Add a provider-visible built-in tool named exactly `view_image`.
- Tool arguments are an absolute local image path and a prompt string describing what to inspect or answer.
- Validate the image path before provider submission: absolute path required, readable regular file required, supported image type required, and directory/non-file targets rejected.
- Read the local image and send it to the settings-configured vision model with:
  - a controlled system markdown prompt for image analysis behavior,
  - the image payload,
  - the user-supplied tool prompt.
- Return the vision model's text response as the `view_image` tool result.
- Provide clear errors for missing/invalid arguments, missing vision-model configuration, unreadable files, unsupported image types, oversized images, provider failures, and empty model responses.
- Keep outputs and diagnostics bounded and sanitized; do not expose credentials, raw provider headers, or unrelated absolute paths in errors.
- Add user-facing documentation for tool purpose, arguments, vision-model configuration, limits, and examples.
- Add focused tests for schema validation, path validation, settings resolution, provider request construction, response mapping, error redaction, output bounding, and tool display metadata.

### Out of Scope

- Editing, generating, resizing, OCR post-processing, or writing image files.
- Multi-image batch input in v1.
- Remote image URLs, browser screenshots, camera capture, clipboard image capture, or file discovery UI.
- Video, PDF, SVG rendering, archives, or non-image binary analysis.
- Automatic use of the main chat model when no vision model is configured.
- Storing image bytes in settings, docs, logs, sessions, or test fixtures beyond controlled synthetic fixtures.
- Adding a new interactive image picker or Mission Control modal in v1.

## Acceptance Criteria

- [x] Provider tool definitions include a built-in tool named exactly `view_image` with required string arguments for absolute image path and prompt, rejecting unknown properties.
- [x] The tool rejects relative paths, empty paths, directory targets, missing files, unreadable files, unsupported image types, and oversized images with clear bounded diagnostics.
- [x] The tool resolves the vision model only from documented settings and fails clearly when no vision model is configured.
- [x] The provider request to the vision model includes the controlled system markdown prompt, exactly the requested image payload, and the user-supplied prompt.
- [x] The tool returns the vision model's text response as the tool result and handles empty responses as errors.
- [x] Provider errors, malformed responses, timeouts, and cancellation paths return sanitized bounded errors without leaking credentials or raw headers.
- [x] Session persistence, hook payloads, display metadata, and docs do not store or expose image bytes or credentials.
- [x] Classic shell and Mission Control displays show concise `view_image` labels including sanitized path/file metadata and success/error status.
- [x] README or equivalent user-facing docs describe `view_image`, required settings, arguments, supported images, limits, and examples.
- [x] Focused automated tests cover tool schema, path validation, settings resolution, provider request construction, response mapping, error redaction, output bounds, display metadata, and no-secret/no-image-byte persistence guarantees.
- [x] Standard verification commands pass for implementation: `cargo fmt --check`, `cargo check`, `cargo test`, `cargo clippy -- -D warnings`, and `cargo run --bin magi-code -- --help`.

Note: Live provider smoke testing with real credentials and a real image was not exercised in this closure pass.

## Technical Surface

- **Tool capability and schema (`src/tools/*`):** Add `view_image` capability, strict argument parsing, path validation, image-size/type checks, dispatch, bounded output, and metadata.
- **Vision model configuration (`src/config/*`, provider/model selection code):** Add or reuse documented settings for selecting the vision-capable provider/model used by this tool.
- **Provider request construction (`src/providers/*`, `src/agent/*` as needed):** Send a separate vision-model request containing system markdown prompt, image payload, and user prompt while preserving main conversation/tool lifecycle boundaries.
- **Prompt assets (`prompts/*` or source constant):** Define controlled system markdown prompt for image analysis.
- **Sessions/hooks/display (`src/sessions/*`, `src/hooks/*`, `src/tool_display.rs`, `src/output.rs`, `src/tui/*`):** Persist only text results and sanitized metadata; prevent image bytes or secret-bearing provider diagnostics from leaking into logs, hooks, or UI.
- **Documentation/tests (`README.md`, focused module tests, integration tests as appropriate):** Document behavior and verify safety boundaries.
- **Related ADR:** [ADR-0044](../adr/0044-view-image-tool-uses-tool-internal-vision-http-requests.md) (tool-internal vision HTTP requests, `tools.view_image` settings, provider support, image byte boundary).

## UX Notes

Suggested tool-call shape for documentation:

```json
{ "path": "/absolute/path/to/screenshot.png", "prompt": "Describe the visible error and suggest the likely cause." }
```

Tool result text should be concise and source-aware: it should answer the prompt using visible image evidence, avoid pretending certainty about unreadable regions, and mention when the image is too blurry or incomplete.

Errors should be actionable: missing configuration, invalid path, unsupported image, oversized image, provider unavailable, or no text response.

## Open Questions

Resolved by accepted implementation plan and [ADR-0044](../adr/0044-view-image-tool-uses-tool-internal-vision-http-requests.md):

- Settings keys: `tools.view_image.vision_model.provider`, `tools.view_image.vision_model.model`, `tools.view_image.absolute_paths`, and `tools.view_image.max_image_bytes`.
- Supported v1 formats: `.png`, `.jpg`, `.jpeg`, `.gif`, and `.webp` inferred by extension.
- Default image byte limit: `5_242_880`; hard cap: `20_971_520`.
- Path access: absolute image path required; `tools.view_image.absolute_paths = false` limits accepted absolute paths to files within runtime cwd.
- Controlled system prompt: `prompts/view_image_system.md`; provider-visible tool description: `prompts/tools/view_image.md`.

## Revision History

- 2026-08-23: Claude Code-specific `view_image` provider and OAuth scope described by [ADR-0044](../adr/0044-view-image-tool-uses-tool-internal-vision-http-requests.md) is superseded by [ADR-0057](../adr/0057-remove-claude-code-subscription-provider.md); historical requirements remain retained, and current `view_image` routing excludes Claude Code.
- 2026-08-13: Aligned the completed path-policy contract with the normalized per-tool behavior: `absolute_paths = false` keeps absolute image paths cwd-bounded instead of disabling path input.

- 2026-06-20: Marked PRD Completed after implementation finished, execution review passed, and standard verification passed (`cargo fmt --check`, `cargo check`, `cargo test --quiet` with 1702 passed/0 failed/10 ignored, `cargo clippy -- -D warnings`, and `cargo run --bin magi-code -- --help`); live provider smoke test requiring real credentials and image was not exercised.

- 2026-06-20: Activated after accepted implementation plan; linked ADR-0042 and resolved planning-stage open questions.

- 2026-06-20: Reconciled UX tool-call example to use `path` argument name matching accepted schema and existing tool conventions.
- 2026-06-20: Draft created for built-in `view_image` tool scope before implementation planning.
