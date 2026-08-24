**Tool Name**: `read`
Read ordered local, URL, or internal text resources. Use public unauthenticated URLs when text, Markdown, or JSON is enough; this tool does not run JavaScript or support interaction. Local files return current-session `[PATH#TAG]` and 1-based `LINE:TEXT` anchors by default; `TAG` covers the whole file. For `hash_edit`, use only anchors returned by the latest non-raw read. Follow truncation and omission notices.

