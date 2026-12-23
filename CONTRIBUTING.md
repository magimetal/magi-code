# Contributing

Only invited collaborators can open pull requests. Everyone else: [open an issue](https://github.com/magimetal/magi-code/issues) for bugs and ideas. Report vulnerabilities through the [security policy](SECURITY.md), not a public issue.

## Start here

1. Read the [project guide](AGENTS.md); it lists the checks every change must pass.
2. Follow [source setup](docs/features/installation-and-updates.md#build-or-install-from-source) to clone, build, and run the checkout.
3. Use [verification](docs/features/verification.md#local-checks) for local checks and [profiling benchmarks](docs/features/profiling-benchmarks.md) for optional performance measurements. No CI workflows run; [release verification](docs/release.md#2-verify-once) owns release-profile, dependency and API checks.

## Find the right place

| Location | Contents |
| --- | --- |
| [src/](src/) | Runtime code and co-located profiling workloads. |
| [prompts/](prompts/) | Shipped agent instructions. |
| [scripts/](scripts/) | Development helpers and automation. |
| [docs/](docs/) | Feature guides, architecture decisions, requirements, and historical plans. |

Each `src/<module>.rs` facade owns its `src/<module>/` directory.

Only benchmark/profiling workloads and their required support belong in this repository. Do not add unit, integration or correctness tests, doctests or test CI.

## Keep docs current

[User guides](docs/user/README.md) cover workflows and practical configuration. [Technical references](docs/features/README.md) define shipped contracts. Archived ADRs, PRDs, plans, and RFCs record historical intent, not current requirements or proof that a feature shipped. Resolve disagreements with current source.

Link to existing instructions rather than copying them. Release work follows the canonical [release checklist](docs/release.md).

## License

Magi-code is licensed under [AGPL-3.0-or-later](LICENSE). By submitting a contribution, you agree to license it under the same terms and confirm that you have the right to do so.
