#!/usr/bin/env bash
# Fail when runtime changes since <base> lack a CHANGELOG.md entry.
# Usage: scripts/check_changelog.sh [base]   (default HEAD: checks uncommitted and untracked changes)
set -euo pipefail
cd "$(dirname "$0")/.."
base="${1:-HEAD}"
changed="$( (git diff --name-only "$base"; git ls-files --others --exclude-standard) | sort -u)"
if grep -qE '^(src/|prompts/|build\.rs$|Cargo\.toml$)' <<<"$changed" && ! grep -qx 'CHANGELOG.md' <<<"$changed"; then
    echo "runtime files changed since $base without a CHANGELOG.md entry under [Unreleased]" >&2
    exit 1
fi
echo "changelog ok"
