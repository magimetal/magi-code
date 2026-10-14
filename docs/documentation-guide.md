# Documentation guide

Magi-code documentation has two current layers and one historical layer.

## User guides

`docs/user/` explains available features from a user's point of view: what each feature does, how to configure it, what happens during normal use, and which safety, privacy, cost, or persistence effects matter.

A user guide should answer:

1. When would I use this feature?
2. What do I need first?
3. How do I enable and configure it?
4. What should I expect?
5. What can go wrong?
6. Where is the full technical contract?

Use short procedures, working examples, and labels people can see in Mission Control. Include practical settings. Leave worker internals, serialization details, source maps, and exhaustive limits to technical references unless they change a user's decision.

## Technical references

`docs/features/` defines current behavior: settings and precedence, file formats, provider mappings, limits, security boundaries, persistence, failures, and implementation landmarks.

Technical pages should link to a matching user guide when one exists. Avoid repeating the same contract in both places; explain the workflow in the user guide and link to the reference for exact behavior.

## Historical records

Release notes and `docs/archive/` preserve dated decisions, requirements, plans, measurements, and retired processes. RFCs also record historical designs. Do not use them as current instructions.

Keep upgrade history and compatibility notes out of current user and feature documentation. If historical context still matters, preserve it in release notes or the archive.

## Accuracy rules

- Verify commands against current CLI help.
- Verify settings against current schema and source.
- Treat current source as authoritative when docs disagree. Use manual checks to verify behavior; this repository does not retain correctness-test suites.
- Avoid release numbers in installation commands unless documenting a release.
- Keep examples free of real credentials, account IDs, auth output, and private session data.
- Check local links after moving or renaming documentation.
- Regenerate the website with `python3 scripts/build_site_docs.py` after changing feature references. Assign new pages to a category in that script.
- Write directly. Prefer concrete verbs and short sections over generic "Purpose" or "Details" headings.
