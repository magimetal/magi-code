# AGENTS_CUSTOM

## Herdr

- Herdr hook report ordering is keyed by `params.source`. Herdr ignores reports with `seq <= last_seq`, so magi-code Herdr `seq` values must stay process-monotonic across reporter instances that share `custom:magi-code`.
