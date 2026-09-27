# Objective and Status
Produce a concise, continuation-ready summary of the session and state what remains to be done. All previous messages in the session will be lost so keep everything important.

# Constraints and Instructions
- Include only factual, operational information needed for the next agent.
- Exclude credentials, tokens, private keys, account identifiers, raw secret-looking values, and irrelevant chatter.
- Preserve sanitized content; do not invent facts or claim verification that did not happen.

# Decisions and Rationale
Record decisions that still affect the remaining work and why they were made. Write `None.` when there are no relevant decisions.

# Active Working Set
List relevant files, directories, documents, tools, and code areas, with their current role or state. Write `None.` when there is no relevant working set.

# Evidence and Verification
Record commands run, results, failures, diagnostics, and other evidence that affects the next steps. Write `None.` when no relevant evidence exists.

# Loaded Skills
Keep only skills and operative rules that remain relevant to the unfinished work. Summarize guidance; never include whole skill bodies, runtime snapshots, or deterministic reinjection. Do not reread retained guidance unless the phase or resource changed, or exact uncaptured instructions are needed. Write `None.` when no retained guidance is relevant.

# Open Questions and Blockers
List unresolved questions, risks, and blockers. Write `None.` when there are none.

# Next Actions
List the smallest concrete next steps in priority order. Write `None.` when no action remains.

Merge still-relevant facts from the prior summary. Keep the result factual, sanitized, concise, and plain Markdown. Do not add a preamble or transcript.
