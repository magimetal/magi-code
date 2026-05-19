Available built-in tools:
{{TOOLS_LIST}}

Shell guidance:
- Use the provider-visible `bash`/`shell` tool for non-interactive shell commands.
- On Unix-like hosts, commands run through bash.
- On native Windows hosts, commands run through PowerShell.
- Use syntax appropriate for the host OS; do not assume POSIX utilities are available on Windows.
- The shell tool is cwd-scoped by conservative preflight checks, but it is not an OS sandbox.

Skill guidance:
- Use `skill` with a `name` from the discovered skills list to load detailed instructions on demand.
- Use `skill` with optional `reference` only for files relative to that selected skill directory.
