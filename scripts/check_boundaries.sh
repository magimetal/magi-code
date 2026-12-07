#!/usr/bin/env bash
# Mechanical repository-boundary checks. Prints violations and exits nonzero on any.
set -uo pipefail
cd "$(dirname "$0")/.."
status=0

report() { # report <description> <hits>
    if [ -n "$2" ]; then
        printf '%s\n%s\n\n' "$1" "$2"
        status=1
    fi
}

report "support helpers must not import subsystem modules" \
    "$(grep -rnE --include='*.rs' 'crate::[a-z_]+' src/support src/support.rs src/cancellation.rs |
        grep -vE 'crate::(support|cancellation)\b')"
report "config must not import auth or sessions" \
    "$(grep -rnE --include='*.rs' 'crate::(auth|sessions)\b' src/config src/config.rs)"
report "use foo.rs + foo/ module layout, never #[path]" \
    "$(grep -rnE --include='*.rs' '#\[path[[:space:]]*=' src)"
# Credential env names live in src/auth/credential_env.rs, so native agents can remove them all.
# Any literal ending in KEY/TOKEN/SECRET/PASSWORD elsewhere is a violation, however it is read.
# Allowlist: Google names that only the Antigravity provider removes from `agy`.
report "credential env names belong in src/auth/credential_env.rs (use crate::auth constants)" \
    "$(grep -rnE --include='*.rs' '"[A-Z][A-Z0-9_]*(KEY|TOKEN|SECRET|PASSWORD)"' src |
        grep -v '^src/auth/credential_env.rs:' |
        grep -vE '^src/providers/antigravity_subscription.rs:[0-9]+:[[:space:]]*"(GEMINI|GOOGLE)_API_KEY",$')"
# Only #[ignore]d profiling workloads may use the test runner; no tests/ or benches/ trees.
report "#[test] must be followed by #[ignore] within 3 lines (profiling workloads only)" \
    "$(grep -rn --include='*.rs' -A3 '^[[:space:]]*#\[test\]' src |
        awk 'function flush() { if (t != "" && !ok) print t; t = "" }
             /#\[test\]/ { flush(); t = $0; ok = 0; n = 0; next }
             /^--$/ { flush(); next }
             t != "" { if ($0 ~ /#\[ignore/) ok = 1; if (++n == 3) flush() }
             END { flush() }')"
report "no tests/ or benches/ directories" "$(ls -d tests benches 2>/dev/null)"
# Agent text stays one short root guide; enforceable rules belong in these checks instead.
report "only the root AGENTS.md is allowed" \
    "$(git ls-files --cached --others --exclude-standard '*AGENTS.md' '*CLAUDE.md' | grep -vx 'AGENTS.md')"
report "root AGENTS.md must stay at or under 1536 bytes" \
    "$([ "$(wc -c <AGENTS.md)" -le 1536 ] || echo "AGENTS.md is $(wc -c <AGENTS.md | tr -d ' ') bytes")"

[ "$status" -eq 0 ] && echo "boundaries ok"
exit "$status"
