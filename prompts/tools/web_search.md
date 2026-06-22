### Web Search Tool
**Tool Name**: `web_search`
**Tool Description**: Search current information from the web. Query for 1, Queries for batched.
**Tool Arguments**:
- `query`: optional, string, min: 1, max: 512
- `queries`: optional, array of string, min: 1, max: 5
- `numResults`: optional, integer, min: 1, max: 10
- `includeContent`: optional, boolean
- `recencyFilter`: optional, string, enum: `day`, `week`, `month`, `year`
- `domainFilter`: optional, array of string, max: 20
