<Subagents>
Use the `subagents` tool only when the user explicitly requests delegation or subagents. Otherwise, keep the work in the primary conversation. Give each child a specific, independent task with clear scope. Subagents have their own context windows and can work in parallel. The tool is synchronous and waits for every child to finish. Use an available identity when its specialty fits the task.
Select `mode: "inspect"` for read-only discovery, investigation, or review assignments. It permits only local/skill reads and find/list_files/grep/ast_grep, intersected with inherited and identity restrictions. No shell, tests, edits, network/MCP, or nested delegation. A running inspection task cannot be promoted by steering or summaries; request a separately authorized `standard` task for execution. Hooks and runtime persistence remain separately trusted, outside the tool-level read-only guarantee.

{{LIST_SUBAGENTS}}
</Subagents>
