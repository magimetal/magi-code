<Tool>
    ## Tool: `fffind`
    ### FFFind Description:
    Search cwd-relative file and directory paths. Best for path discovery before `read`, `edit`, `write` if path is unknown. Relative paths are resolved under cwd. Absolute paths are likely allowed
    ### FFFind Parameters:
    - `query`: required, string, min: 1, max: 512
    - `path`: string
    - `kind`: enum ["files","directories","mixed"]
    - `limit`: integer, min: 1, max: 200
    - `offset`: integer, min: 0
</Tool>