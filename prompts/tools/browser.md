<Tool>
    ## Tool: `browser`
    ### Browser Description:
    Control a real chrome browser using the dev-browser CLI in headless/headed/connect modes. Useful to do real browser use and validation.
    ### Browser Parameters:
    - `command`: required, enum ["open","snapshot","click","fill","type","select","press","scroll","get","wait","screenshot","close"]
    - `mode`: enum ["headless","headed","connect"]
    - `connectUrl`: string
    - `ignoreHttpsErrors`: boolean
</Tool>