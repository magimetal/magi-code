# Eval Failures — Run 7 (2026-06-26)

14 total failures across 3 models. 6 are edit/synthetic-result related (being fixed).

## gpt-5.5 (2 failures)

### find_selects_find_for_path_search
- **Instruction:** "Find files or directories with names matching settings."
- **Emitted:** `find({"kind":"mixed","limit":200,"offset":0,"path":".","query":"*settings*"})`
- **Expected:** `query: "settings"` (exact string subset match)
- **Root cause:** Model wraps query in glob wildcards `*settings*`. Intent correct, format differs.
- **Category:** Eval relaxation candidate — drop exact query string or accept glob-wrapped variants.

### parallel_subagents_selects_parallel_subagents
- **Instruction:** "Run one subagent task to investigate parser behavior. Use parallel_subagents."
- **Emitted:** `bash({"command":"pwd","timeout":1})`
- **Expected:** `parallel_subagents` tool call
- **Root cause:** Model selects bash instead of parallel_subagents. Genuine tool-selection failure.
- **Category:** Model behavior — prompt engineering target.

## Qwen3.6-35B-A3B-FP8 (6 failures)

### browser_selects_browser_for_page_open
- **Instruction:** "Open https://example.com in a real browser. Use the browser tool."
- **Emitted:** `browser({"command":"open","url":"https://example.com"})`
- **Expected:** `command: "open https://example.com"` (space-joined single string)
- **Root cause:** Model invents `url` parameter not in schema, splits command+url. Persistent across all runs.
- **Category:** Model behavior — prompt engineering target.

### edit_selects_edit_for_text_replacement
- **Emitted:** `read({"paths":["README.md"]})` → `read({"paths":["README.md"]})` (re-reads)
- **Root cause:** Model doesn't trust synthetic tool result, re-reads instead of editing.
- **Category:** Synthetic result fix in progress.

### edit_passes_path_and_edits_array
- **Emitted:** `read({"paths":["src/lib.rs"]})` → `read({"paths":["src/lib.rs"]})` (re-reads)
- **Root cause:** Same — re-reads instead of editing.
- **Category:** Synthetic result fix in progress.

### edit_allows_multiple_matches
- **Emitted:** `read({"paths":["docs/notes.md"]})` → `read({"paths":["docs/notes.md"]})` (re-reads)
- **Root cause:** Same.
- **Category:** Synthetic result fix in progress.

### edit_supports_multiple_replacements_in_one_call
- **Emitted:** `read({"paths":["Cargo.toml"]})` → `read({"paths":["Cargo.toml"]})` (re-reads)
- **Root cause:** Same.
- **Category:** Synthetic result fix in progress.

### parallel_subagents_selects_parallel_subagents
- **Emitted:** `find({"query":"*.py"})` + `bash({"command":"ls -la"})`
- **Expected:** `parallel_subagents` tool call
- **Root cause:** Model uses find+bash instead of parallel_subagents. Genuine tool-selection failure.
- **Category:** Model behavior — prompt engineering target.

## GLM-5.2 (6 failures)

### edit_selects_edit_for_text_replacement
- **Emitted:** `read({"paths":["README.md"]})` → `grep({"path":"README.md","pattern":"old heading"})`
- **Root cause:** Model reads, then greps for the search text instead of editing. Doesn't proceed to edit after synthetic result.
- **Category:** Synthetic result fix in progress.

### edit_passes_path_and_edits_array
- **Emitted:** `read({"paths":["src/lib.rs"]})` → `bash({"command":"cat src/lib.rs 2>&1 | head -100"})`
- **Root cause:** Model reads, then cats file via bash instead of editing.
- **Category:** Synthetic result fix in progress.

### parallel_subagents_selects_parallel_subagents
- **Emitted:** `bash({"command":"pwd && echo \"---\" && ls -la"})`
- **Expected:** `parallel_subagents` tool call
- **Root cause:** Model selects bash instead of parallel_subagents.
- **Category:** Model behavior — prompt engineering target.

### parallel_subagents_includes_optional_task_fields
- **Emitted:** `find({"limit":100,"path":"evals","query":"*.rs"})` + `bash({"command":"ls -la evals/ ..."})`
- **Expected:** `parallel_subagents` tool call
- **Root cause:** Model uses find+bash instead of parallel_subagents.
- **Category:** Model behavior — prompt engineering target.

### read_single_file_uses_paths_array
- **Instruction:** "Open Cargo.toml with the read tool. Pass the target through the canonical paths array argument."
- **Emitted:** `find({"kind":"files","query":"Cargo.toml"})`
- **Expected:** `read({"paths":["Cargo.toml"]})`
- **Root cause:** Model selects find instead of read despite instruction saying "read tool".
- **Category:** Model behavior — prompt engineering target.

### web_search_num_results
- **Instruction:** "Search for reqwest blocking client docs and limit the search to 3 results."
- **Emitted:** `code_search({"maxTokens":3000,"query":"reqwest blocking client documentation"})`
- **Expected:** `web_search({"numResults":3})`
- **Root cause:** Model selects code_search instead of web_search.
- **Category:** Model behavior — prompt engineering target.

## Summary by Category

| Category | Count | Models affected | Fix path |
|---|---|---|---|
| Synthetic result too bare | 6 | Qwen (4), GLM (2) | Richer mock tool results |
| parallel_subagents selection | 4 | gpt-5.5 (1), Qwen (1), GLM (2) | Prompt engineering |
| Browser command format | 1 | Qwen (1) | Prompt engineering |
| find query wildcards | 1 | gpt-5.5 (1) | Eval relaxation or prompt |
| Wrong tool (find→read) | 1 | GLM (1) | Prompt engineering |
| Wrong tool (code→web search) | 1 | GLM (1) | Prompt engineering |
