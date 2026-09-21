# Remove legacy web_fetch, edit, and skill tool remnants

> **Historical compression reference:** The former compression feature document has been replaced by [Offline tool-output measurement](../features/tool-output-measurement.md). The old path below is preserved as historical evidence.

## Objective
Remove all remaining standalone-tool remnants for `web_fetch`, `edit`, and `skill` after replacement by `read` and `hash_edit`.

Observed scope:
- `web_fetch` still has live standalone tool wiring and shared URL-fetch logic used by `read`.
- `edit` standalone wiring is gone, but stale config/docs/tests/settings compatibility handling remain.
- `skill` standalone wiring is gone, but prompt/docs still describe direct skill tool usage.

Implementation readiness: YES, if extraction happens before removal.

## Non-goals / do-not-touch
- Do not remove `src/tools/skill.rs`; it backs `read skill://`.
- Do not remove `metadata_key::SKILL` in `src/tools/contract.rs` or `src/tools/skill.rs`.
- Do not delete evals using `skill://` or skill-bench harness.
- Do not delete historical docs: `docs/plans/web-fetch-tool.md`, `docs/plans/unified-read-eval-cases.md`, `docs/adr/0024-*`.
- Do not widen URL/tool safety behavior.
- Do not preserve backwards compatibility for removed standalone tools.

## Sequenced tasks

### 1. Extract URL fetching from standalone `web_fetch` tool
What:
- Create non-tool URL fetch module, recommended path `src/tools/url_fetch.rs`.
- Move reusable URL validation/fetch/extraction logic out of `src/tools/web_fetch.rs` into `url_fetch.rs`.
- Rename internal reusable types/functions away from `web_fetch` naming. Suggested names:
  - `fetch_url(...)`
  - `UrlFetchInput` or direct params if smaller
  - `UrlFetchOutput`
  - `UrlFetchError` only if existing error shape needs it
- Keep tool-only DTO `WebFetchArgs` out of new module; it is removed later.

Where:
- Source extraction from `src/tools/web_fetch.rs:39-60` and supporting helpers in same file.
- New module registration in `src/tools/mod.rs` as `pub(crate) mod url_fetch;` or private module consistent with current tool module visibility.
- `src/tools/fs.rs:524-550` read URL path: replace call into `web_fetch.rs` with call into `url_fetch.rs`.
- `prompts/tools/read.md:26`: rewrite provider-visible wording from “web_fetch guards” to URL-read/URL-fetch safety guards after rename.

Why:
- `read` currently calls web_fetch internals for `http://`/`https://`. Removing `web_fetch.rs` first breaks URL reads.

Acceptance criteria:
- `read` URL path compiles without `src/tools/web_fetch.rs` tool dependency.
- No reusable internal identifiers named `web_fetch` remain except history/docs explicitly listed as do-not-touch.
- URL safety behavior remains equivalent: scheme limits, SSRF guards, redaction, byte caps, extraction behavior.

Guardrails:
- Do not change accepted URL schemes.
- Do not bypass existing safety checks.
- Do not introduce async runtime; keep blocking/synchronous style.
- Do not add dependency.

Verification:
- `cargo check` after extraction before standalone removal.
- Focused read URL tests, including existing `src/tools/tests/read.rs:441-451`, updated if wording/identifiers mention `web_fetch` rather than URL-fetch guards.
- Manual or test-backed assertion: `read` supports direct `https://...` and rejects unsafe URLs same as before.

### 2. Remove standalone `web_fetch` tool wiring
What:
- Delete standalone web_fetch capability, args, dispatch, prompt, display metadata, and docs listings.

Where:
- `src/tools/capability.rs`
  - Remove `ToolCapability::WebFetch` variant at `36,44-57,82-96,113-118`.
  - Remove provider schema/prompt-description mapping at `271-283,429-443`.
  - Remove/update WebFetch capability tests at `568-581`.
  - Remove skill negative regression test `skill_dispatch_name_and_provider_definition_are_removed` at current `621-630`; preserve `read skill://` tests and `src/tools/skill.rs` helper tests.
- `src/tools/descriptions.rs:14,34`
  - Remove `web_fetch` description mapping.
- `src/tools/dispatch.rs:3-7,160-163`
  - Remove `WebFetchArgs` import and `ToolCapability::WebFetch` dispatch arm.
- `src/tools/contract.rs:181-193`
  - Remove canonical standalone `web_fetch` tool-name constant.
- `src/tools/args.rs:508-539,738-782`
  - Remove `WebFetchArgs` DTO and validation tests.
- `src/tools/mod.rs:30-32`
  - Remove `web_fetch` module wiring after URL extraction is complete.
- `src/tool_display.rs:486-498,755-757,773-789,816-819,1162-1175,1796-1811,1848-1878`
  - Remove web_fetch icon/name/pending/summary/test cases.
- `prompts/tools/web_fetch.md`
  - Delete file.
- `prompts/tools/bash.md:3`
  - Remove web_fetch from available-tool guidance.
- `docs/features/tools-and-safety.md:28,32,63`
  - Remove web_fetch from standalone tool lists.
- `docs/features/security.md:19`
  - Remove web_fetch as standalone tool; if URL-read safety remains relevant, describe under `read`.
- `prompts/tools/read.md:26`
  - Rewrite stale “URL reads reuse web_fetch guards” wording to renamed URL-fetch/URL-read safety wording.
- `src/tools/AGENTS.md`
  - Update generated-doc web_fetch module wording to `url_fetch.rs`/URL-read bridge. Preferred durable fix is generator/source memory or `AGENTS_CUSTOM.MD`; direct generated-file update is acceptable if no source is in scope.

Why:
- Standalone tool is obsolete; `read` owns URL reads.

Acceptance criteria:
- Provider schemas no longer expose `web_fetch`.
- Dispatcher can no longer execute `web_fetch` as tool.
- No prompt file advertises `web_fetch` as callable tool.
- Tool display has no `web_fetch` metadata path.

Guardrails:
- Historical docs under `docs/plans/**` and ADRs remain unchanged.
- Keep URL fetch implementation reachable only through `read` URL resource handling.

Verification:
- `grep -R "web_fetch" src prompts docs/features config tests` should show only allowed history/updated wording, ideally none in live wiring.
- `cargo check`.
- `cargo test --quiet`.

### 3. Remove stale `edit` config/docs/negative tests
What:
- Remove stale `edit` compatibility/config handling and tests that assert `edit` is unknown.

Where:
- `config/example.settings.json:68-75`
  - Remove `tools.edit.absolute_paths` config block.
- `src/tools/AGENTS.md:16,33,44-45,57`
  - Update stale generated doc wording that references edit tool. Note: file is generated; preferred durable fix is generator/source memory or `AGENTS_CUSTOM.MD` if present. If no generator source is found during implementation, direct generated-file update is acceptable per task.
- `src/tools/capability.rs:549`
  - Remove edit negative assertion inside `hash_edit_dispatch_name_and_schema_are_registered`; keep positive `hash_edit` schema coverage.
- `src/tools/tests/edit_write.rs:4-9`
  - Remove negative regression test asserting `edit` unknown; delete file if empty and unreferenced.
- `src/tools/tests/settings.rs:371-377`
  - Remove stale config key test.
- `src/tools/tests/settings.rs:390-396`
  - Remove skill unknown-tool negative regression assertion; keep legitimate `read skill://` settings/disable tests.
- `src/config/settings.rs:2753-2767`
  - Remove stale edit config key handling.
- `src/providers/openai/tests.rs:93-126`
  - Remove test asserting edit unknown.

Why:
- User chose full removal, including negative regression tests. Unknown-tool compatibility guards become stale behavior artifacts.

Acceptance criteria:
- No settings schema/example accepts or documents `tools.edit.absolute_paths`.
- No tests exist only to assert legacy `edit` or `skill` standalone tools are unknown.
- No generated/source docs advertise edit tool behavior.

Guardrails:
- Remove only legacy `edit` references, not `hash_edit`.
- If deleting a test file, verify no module reference remains.

Verification:
- `grep -R "tools.edit\|\bedit\b" config src/tools src/config src/providers/openai/tests.rs` and manually classify remaining hits; `hash_edit` allowed.
- `cargo test --quiet`.

### 4. Update stale `skill` prompt/docs to `read skill://`
What:
- Rewrite standalone skill-tool references to `read` with `skill://` resource scheme.

Where:
- `prompts/skills.md:1-3`
  - Replace “use skill tool” guidance with “use `read` on `skill://<name>` or `skill://<name>/<relative-reference>`”.
- `docs/features/instructions-prompts-skills-and-agents.md:71`
  - Update built-in skill tool wording to `read skill://`.
- `docs/features/prompt-construction.md:122,165`
  - Same update.
- `docs/features/tool-call-hooks.md:18,122`
  - Remove `skill` from built-in hook tool list; reference `read` if skill content loading matters.
- `docs/features/tool-output-compression.md:162`
  - Remove `skill` as compression tool; use `read` if applicable.
- `docs/features/tools-and-safety.md:233,237`
  - Update direct skill-tool description to `read skill://`.

Why:
- `skill` standalone tool is gone; correct current contract is `read` URL-like internal scheme.

Acceptance criteria:
- Runtime prompt no longer tells model to call a `skill` tool.
- User docs describe `skill://` via `read`.
- Legitimate `src/tools/skill.rs`, metadata keys, evals, and read tests remain.

Guardrails:
- Do not delete skill helper module.
- Do not remove skill docs entirely; rewrite access path.

Verification:
- `grep -R "skill tool\|built-in skill\|skill_dispatch_name\|\bskill\b" prompts docs/features src/tools` and classify remaining hits; `read skill://`, helper module, metadata, and historical docs allowed.
- `cargo test --quiet`.

### 5. Cleanup dead imports/modules/files
What:
- Remove dead imports, test module entries, constants, prompt paths, schema entries, and doc references caused by tasks 1-4.

Where:
- Affected Rust modules above plus any compiler-reported files.
- Deleted prompt file path references, if any prompt registry exists.

Why:
- Removal is incomplete if orphaned names remain or tests compile only by unused code paths.

Acceptance criteria:
- No unused imports/exports from removed tools.
- No deleted files referenced by module tree, tests, prompt registry, docs index, or build scripts.

Guardrails:
- Do not remove `read`, `hash_edit`, `skill://`, `src/tools/skill.rs`, or metadata keys.

Verification:
- `cargo clippy -- -D warnings`.
- `cargo fmt --check`.

## Final verification sequence
Run in order:
1. `cargo fmt --check`
   - Must pass; if not, run `cargo fmt` then re-run check.
2. `cargo check`
   - Must pass with no references to removed modules/types/constants.
3. `cargo clippy -- -D warnings`
   - Must pass with no dead imports or unreachable match leftovers.
4. `cargo test --quiet`
   - Must pass after removing negative regression tests.
5. Targeted grep checks:
   - `grep -R "web_fetch" src prompts docs/features config tests`
   - `grep -R "WebFetch" src tests`
   - `grep -R "tools.edit\|WebFetchArgs\|TOOL_NAME_WEB_FETCH" src config tests prompts docs/features`
   - `grep -R "skill tool\|built-in skill" prompts docs/features src/tools`
   - `grep -R "skill_dispatch_name\|hash_edit_dispatch_name_and_schema_are_registered\|unknown tool.*skill\|unknown tool.*edit" src/tools src/providers`
   Remaining hits must be either removed, rewritten, or explicitly allowed by non-goals.
6. Read URL preservation check:
   - Existing/updated tests for `read` URL path pass.
   - Manual check if practical: invoke `read` on a safe `https://` URL through test harness or local tool runtime and confirm extraction result plus same guard behavior.

## Risks / controls
- Highest risk: deleting `src/tools/web_fetch.rs` before extracting URL fetch logic breaks `read` HTTP/HTTPS support. Control: extraction first, compile/test before standalone removal.
- Naming risk: leaving `web_fetch` identifiers in new internal module makes removal incomplete. Control: rename module/types/functions to URL-fetch terminology and grep for `web_fetch`/`WebFetch`.
- Safety regression risk: URL fetch extraction can accidentally weaken SSRF/byte-cap/redaction behavior. Control: move logic mechanically first, then only remove tool wiring; keep behavior tests.
- Test deletion risk: removing negative tests can leave module references broken. Control: delete empty files only after checking test module wiring.
- Generated docs risk: `src/tools/AGENTS.md` may be overwritten. Control: prefer generator/source update or `AGENTS_CUSTOM.MD`; direct generated update acceptable if no source is in scope.

## Clear acceptance criteria
- `web_fetch` is not available as provider tool, dispatcher capability, tool args DTO, display item, prompt, or docs-listed standalone tool.
- `read` still supports safe `http://`/`https://` resources through renamed non-tool URL-fetch module.
- `edit` stale config/docs/negative tests are removed; `hash_edit` remains intact.
- Prompt/docs refer to skill content loading through `read skill://`, not standalone `skill` tool.
- No live code references removed standalone tool names except explicitly allowed historical docs or helper internals.
- Full verification sequence passes.
