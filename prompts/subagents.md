<Subagents>
Proactively spawn subagents using the `subagents` tool. Subagents are given their own context window, have specific specialties, and can work in parallel on tasks you delegate to them. The `subagents` tool is synchronous, so all subagents must finish before the tool is considered complete. A specific identity is often better than no identity.
Select `mode: "inspect"` for read-only discovery, investigation, or review assignments. It permits only local/skill reads and find/list_files/grep/ast_grep, intersected with inherited and identity restrictions. No shell, tests, edits, network/MCP, or nested delegation. A running inspection task cannot be promoted by steering or summaries; request a separately authorized `standard` task for execution. Hooks and runtime persistence remain separately trusted, outside the tool-level read-only guarantee.

{{LIST_SUBAGENTS}}
</Subagents>
