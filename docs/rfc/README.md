# RFCs

Implementation-oriented design notes for `magi-code` live here. RFCs are repository documentation only; they are not runtime plugins, extension metadata, package manifests, or skill definitions.

| RFC | Status | Title | Related |
| --- | --- | --- | --- |
| [RFC-0001](0001-magi-code-mvp-architecture.md) | Implemented / Historical | magi-code MVP Architecture | [PRD-0001](../prd/0001-magi-code-cli-coding-agent-mvp.md), [ADR-0001](../adr/0001-use-rust-for-the-mvp-runtime.md), [ADR-0002](../adr/0002-use-mc-for-configuration-and-caches.md), [ADR-0004](../adr/0004-use-token-aware-context-and-local-caching.md), [ADR-0005](../adr/0005-subagent-parity-and-tool-safety-boundaries.md), [ADR-0006](../adr/0006-separate-openai-api-key-and-codex-oauth-transports.md) |
| [RFC-0002](0002-persistent-service-protocol.md) | Implemented; #556 forward retirement update; release gates pending | Persistent application-service protocol v2 only | [#556](https://github.com/magimetal/magi-code/issues/556), [v2 domain contract](../features/application-service.md), [Companion #25](https://github.com/magimetal/magi-companion/issues/25) |
| [RFC-0003](0003-session-client-resources.md) | Approved / Backend complete; Linux and Companion proof pending | Session-scoped application tools and skills (v2) | [#539](https://github.com/magimetal/magi-code/issues/539), [#540](https://github.com/magimetal/magi-code/issues/540), [v1 removal #556](https://github.com/magimetal/magi-code/issues/556) |
