# Contributing

## Start here

1. Read the [project guide](AGENTS.md), [manual invariants](AGENTS_CUSTOM.MD), and the nearest `AGENTS.md` for the area you change.
2. Follow [source setup](docs/features/installation-and-updates.md#build-or-install-from-source) to clone, build, and run the checkout.
3. Use the [testing guide](docs/features/risk-based-testing.md#local-checks) for local checks and test selection. [CI](.github/workflows/ci.yml) is the source for exact automated checks.

## Find the right place

| Location | Contents |
| --- | --- |
| [src/](src/) | Runtime code and nearby unit tests; see the [source guide](src/AGENTS.md) for ownership. |
| [tests/](tests/) | Integration tests, including public API contracts in `foundation.rs` and CLI behavior in `cli_smoke.rs`. |
| [prompts/](prompts/) | Shipped agent instructions. |
| [scripts/](scripts/) and [.github/workflows/](.github/workflows/) | Development helpers and automation. |
| [docs/](docs/) | Feature guides, architecture decisions, requirements, and historical plans. |
| [repos/](repos/) | Independent reference projects, outside the root Cargo package. |

For a detailed folder map, see the [project guide](AGENTS.md#where-to-look).

## Keep docs current

[Feature guides](docs/features/README.md) describe shipped behavior. [Architecture decisions](docs/adr/) explain design choices; plans and RFCs record intent, not proof that a feature shipped. Resolve disagreements using current source and tests, following the [documentation guide](docs/AGENTS.md).

Link to existing instructions rather than copying them. Release work follows the canonical [release checklist](docs/release.md).
