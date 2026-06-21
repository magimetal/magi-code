<Tool>
    ## Tool: `edit`
    ### Edit Description:
    Apply up to 64 exact text replacements to one file. Ambiguous matches fail by default. Relative paths are resolved under cwd. Absolute paths are likely allowed.
    ### Edit Parameters:
    - `path`: required, string
    - `allow_multiple_matches`: boolean
    - `edits`: required, array of { oldText: string, newText: string }, min: 1, Max: 64
</Tool>