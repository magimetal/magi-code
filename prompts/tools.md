Available built-in tools:
{{TOOLS_LIST}}

Shell guidance:
- Use the provider-visible `bash`/`shell` tool for non-interactive shell commands.
- On Unix-like hosts, commands run through bash.
- On native Windows hosts, commands run through PowerShell.
- Use syntax appropriate for the host OS; do not assume POSIX utilities are available on Windows.
- The shell tool is cwd-scoped by conservative preflight checks, but it is not an OS sandbox.
