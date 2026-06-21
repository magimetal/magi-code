<Tool>
    ## Tool: `web_search`
    ### Web Search Tool Description:
    Search current information from the web. Query for 1, Queries for batched.
    ### Web Search Tool Parameters:
    - `query`: string, min: 1, max: 512
    - `queries`: array of string, min: 1, max: 5
    - `numResults`: integer, min: 1, max: 10
    - `includeContent`: boolean
    - `recencyFilter`: enum ["day","week","month","year"]
    - `domainFilter`: array of string, max: 20
</Tool>