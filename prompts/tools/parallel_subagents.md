<Tool>
    ## Tool: `parallel_subagents`
    ### Parallel Subagents Description:
    Run isolated, first-class subagent tasks in parallel. Task cwd values may be absolute by default.
    ### Parallel Subagents Parameters:
    - `tasks`: required, array of { 
            intent: string<required>, 
            identity: "string-id of subagent", 
            context: "string of exact instructions and relevant context for subagent", 
            cwd: string
        }
    - `concurrency`: integer, min: 1, max: 4
</Tool>