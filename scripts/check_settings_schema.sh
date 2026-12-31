#!/usr/bin/env bash
# Compare state/settings.schema.json with the schema generated from current Rust settings types.
# Usage: scripts/check_settings_schema.sh [--write]
# Startup runs in an empty temporary MC_HOME; no user settings or credentials are read.
set -euo pipefail
root="$(cd "$(dirname "$0")/.." && pwd)"
cd "$root"
cargo build --locked --quiet --bin magi-code
home="$(mktemp -d)"
trap 'rm -rf "$home"' EXIT
frame='{"protocol":"magi-code.local-agent","version":1,"id":"%s","method":"%s","params":%s}\n'
generated="$home/mc/state/settings.schema.json"
# Keep stdin open until startup writes the schema. An immediate shutdown or EOF
# can cancel the startup worker before it loads settings.
{
    printf "$frame" init initialize '{"required_capabilities":[]}'
    deadline=$((SECONDS + 15))
    while [ ! -f "$generated" ] && [ "$SECONDS" -lt "$deadline" ]; do
        sleep 0.1
    done
    printf "$frame" stop shutdown '{}'
} | (cd "$home" && env -i PATH="$PATH" HOME="$home" MC_HOME="$home/mc" "$root/target/debug/magi-code" serve --stdio | cat >/dev/null) || true
[ -f "$generated" ] || { echo "schema was not generated" >&2; exit 1; }
if [ "${1:-}" = "--write" ]; then
    cp "$generated" state/settings.schema.json
    echo "wrote state/settings.schema.json"
elif ! diff -u state/settings.schema.json "$generated"; then
    echo "state/settings.schema.json is stale; run scripts/check_settings_schema.sh --write" >&2
    exit 1
else
    echo "settings schema up to date"
fi
