### Web Fetch Tool
**Tool Name**: `web_fetch`
**Tool Description**: Fetch one public HTTP(S) URL, extract readable page text, and return bounded Markdown/text.
**Tool Arguments**:
- `url`: required, string, absolute http/https URL with host
- `maxTokens`: optional, integer, min: 1000, max: 10000
**Safety/behavior**:
- One GET only; no custom headers, auth, cookies, request body, POST, JavaScript rendering, or redirects.
- Blocks local/private/link-local/loopback/multicast resolved IPs and pins validated DNS addresses into request.
- HTML uses readability extraction first, then HTML-to-Markdown fallback. Non-HTML returns raw text.
- Output is redacted and capped; metadata includes URL, status, content type, title, byte count, and truncation state.
