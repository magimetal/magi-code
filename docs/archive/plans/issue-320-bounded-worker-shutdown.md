# Issue #320 — bounded provider, subagent, and hook worker shutdown

## Objective
Resolve GitHub issue #320 without widening concurrency limits. Make cancellation/timeout cleanup bounded across provider transport workers, subagent scheduler workers, and hook subprocess pipe/writer workers. Preserve cancellation causes, surface cleanup/detached-worker diagnostics, and retain successful results that race cancellation.

## Evidence

- **Observed:** `src/providers/transport.rs:318-386` uses a 100 ms join attempt for header-wait workers, then returns timeout/cancellation while a blocking request worker may still own one of the fixed worker slots. `src/providers/transport.rs:416-500` applies the same bounded drop cleanup to stream readers, but does not expose worker-detached state to callers.
- **Observed:** `src/subagents/scheduler.rs:231-365` calls `cancel_and_drain_workers`, which delegates to `wait_for_worker_shutdown_blocking`; `wait_for_worker_shutdown_until` drains until every `JoinHandle` exits, with no absolute shutdown deadline.
- **Observed:** `src/hooks/runtime.rs:612-739` starts an stdin writer plus stdout/stderr pipe readers. On cancellation at lines 668-673 it terminates the child and returns `AgentRunCanceled` before stdin and pipe cleanup handling executes.
- **Observed:** `src/tools/process.rs:18-20,354-440` already provides shared bounded pipe-reader cleanup, retry join, and explicit `join_timed_out`/warning reporting. Reuse this seam instead of adding another process cleanup implementation.
- **Observed:** Existing tests already use controllable blocked readers in `src/tools/process.rs:617-665`, process groups in `src/tools/process.rs:677-736`, and subagent coverage is centralized in `src/subagents/tests.rs`; hook tests are centralized in `src/hooks/tests.rs` per `src/hooks/AGENTS.md`.
- **Observed:** `CHANGELOG.md:7-13` has an Unreleased/Fixed section and recent entries identify issue numbers.
- **Observed:** Prior fixes in history (`56d769200`, `a98e31e00`, `c7744e409`) addressed adjacent provider/subagent lifecycle behavior but did not establish one bounded contract for all three surfaces.

## Implementation tasks

### 1. Define shared shutdown contract and diagnostics

- **What:** Choose one documented internal grace bound and explicit terminal outcomes for worker shutdown: completed/joined, bounded cleanup warning with worker still attached or detached, and cancellation/timeout cause preserved as primary error/status.
- **Where:** Start from existing constants/types in `src/providers/transport.rs:18-28`, `src/subagents/scheduler.rs:23-25`, and `src/tools/process.rs:18-25`; add only the smallest shared/internal helpers needed by affected callers.
- **Why:** Consistent bounds prevent one stalled worker class from blocking indefinitely and make capacity/cleanup state observable.
- **Acceptance criteria:** Every affected cancellation/timeout path has an absolute deadline; diagnostics identify incomplete cleanup without exposing request payloads, credentials, or raw hook output; no concurrency limit is increased.
- **Guardrails:** Keep runtime blocking/threaded architecture. Do not detach silently. Do not replace cancellation cause with cleanup warning. Do not widen provider, scheduler, or pipe worker limits.
- **Verification:** Focused unit tests assert elapsed time is below the configured bound plus scheduler/test margin and assert diagnostic/status text is sanitized and stable enough for contract checks.

### 2. Bound provider header and stream worker shutdown while preserving capacity/result races

- **What:** Refactor provider worker cleanup so cancellation/timeout uses an absolute shutdown deadline, reports whether the worker joined or remains detached/attached, and releases capacity when worker actually exits. Handle a result delivered concurrently with cancellation as a successful completion when observed before terminal cancellation is committed.
- **Where:** `src/providers/transport.rs:318-386` (`run_provider_header_wait_with_idle_timeout`, `join_provider_worker_with_timeout`) and `src/providers/transport.rs:416-500` (`stream_reader_with_idle_timeout`, `StreamReaderCleanup`). Update adjacent provider stream tests, likely `src/providers/openai_stream.rs` tests or transport-local tests.
- **Why:** Repeated blocked header/stream requests currently consume fixed worker capacity after caller returns; race handling must not discard a completed provider result.
- **Acceptance criteria:** Repeated controllably blocked requests return within documented bound; after workers exit, header/stream capacity becomes reusable; stalled worker state is reported when deadline expires; completion racing cancellation is retained rather than converted to a lost result; existing idle/semantic timeout diagnostics remain intact.
- **Guardrails:** Preserve redaction and sanitized endpoint diagnostics. Preserve `ProviderError`/cancellation identity. Do not make blocking reqwest I/O run on caller thread. Do not treat a detached worker as capacity recovered before its slot guard drops.
- **Verification:** Add deterministic blocked operation/read tests using channels/custom `Read`, assert bounded return latency, worker-limit recovery after release, terminal error/cancellation identity, and result retention in cancellation/completion races. Run focused provider tests and `cargo fmt --check`.

### 3. Bound subagent cancellation drain and reconcile late terminal events

- **What:** Replace unbounded cancellation drain with an absolute deadline. During bounded drain, continue consuming terminal events so already-completed `TaskFinished` results win over cancellation; after deadline, mark unfinished tasks with bounded failed/canceled results and explicit cleanup warning/detached-worker state, while retaining ownership/reporting semantics required by current scheduler safety behavior.
- **Where:** `src/subagents/scheduler.rs:231-365` (`run`, `wait_for_worker_shutdown_until`, `cancel_and_drain_workers`) and result/status helpers around `fail_task`/`output_from_results`; tests in `src/subagents/tests.rs`.
- **Why:** A non-cooperative child currently blocks parent cancellation indefinitely. Late events must not overwrite or erase successful results.
- **Acceptance criteria:** Canceled scheduler returns within absolute deadline with a blocked worker; terminal status and partial results are deterministic; cleanup warning identifies incomplete worker shutdown; a `TaskFinished` event received before deadline is preserved even when cancellation was requested; unstarted tasks remain represented.
- **Guardrails:** Do not change configured concurrency as workaround. Do not allow detached workers to mutate parent-visible state after terminal return unless existing ownership/late-event design explicitly contains it. Keep bounded event channel and durable terminal event sends.
- **Verification:** Add a scheduler test with a controllable blocked worker/channel, cancellation trigger, elapsed-time assertion, terminal result/status and warning assertions, plus a race test where `TaskFinished` arrives during cancellation drain. Run `cargo test --quiet subagents` or exact scheduler test filters.

### 4. Complete bounded hook pipe/writer cleanup before cancellation return

- **What:** Route cancellation through the same bounded cleanup phase as timeout/normal completion: terminate process tree, wait boundedly for stdin writer, collect stdout/stderr readers with existing bounded helper, aggregate cleanup warnings, then return the original cancellation error. Ensure successful child/pipe completion observed during cancellation is not discarded.
- **Where:** `src/hooks/runtime.rs:564-740` (`run_command`) and existing process helpers in `src/tools/process.rs:354-440`; tests in `src/hooks/tests.rs`.
- **Why:** Current early return at lines 668-673 skips stdin writer and pipe completion handling, allowing cleanup work to outlive hook cancellation and hiding diagnostics.
- **Acceptance criteria:** Hook cancellation returns within documented bound after bounded child/pipe/writer cleanup; blocked stdin/stdout/stderr workers produce explicit cleanup diagnostics; cancellation category/cause remains primary; completed hook result observed before cancellation is retained; payload-ref cleanup warnings still surface.
- **Guardrails:** Preserve hook failure-policy behavior, redaction, payload bounds, process-group cleanup, and provider-context injection boundaries. Never inject raw stdout or credentials into diagnostics. Do not unboundedly join any worker.
- **Verification:** Add deterministic blocked stdin/reader/process tests using controllable pipes/channels or Unix shell processes; assert bounded latency, cleanup warning presence, cancellation status, and successful-result race behavior. Run focused hook/process tests.

### 5. Update changelog and perform end-to-end verification

- **What:** Add one `CHANGELOG.md` Unreleased/Fixed entry for issue #320 describing bounded provider, subagent, and hook worker shutdown, capacity recovery, cancellation preservation, and cleanup diagnostics.
- **Where:** `CHANGELOG.md:7-14`.
- **Why:** Repository convention requires user-visible reliability fixes to be recorded before commit/PR.
- **Acceptance criteria:** Entry references `#320`, states observable behavior without implementation-only claims, and does not disclose secrets.
- **Guardrails:** No unrelated changelog cleanup or version edits.
- **Verification:** Re-read all changed files. Run, at minimum:
  - `cargo fmt --check`
  - focused provider, subagent, hook, and process tests
  - `cargo test --quiet`
  - `cargo check`
  - `cargo clippy -- -D warnings`
  - `git diff --check`
  - `git status --short`

### 6. Commit, push, and open linked PR

- **What:** After verification passes, create issue-scoped commit, push current `issue-320` branch, and open PR with `Closes #320` in body.
- **Where:** Current worktree `/Users/magimetal/.herdr/worktrees/magi-code/issue-320`, current branch `issue-320`.
- **Why:** User objective requires end-to-end issue closure.
- **Acceptance criteria:** Commit contains only issue-related code/tests/changelog; branch push succeeds; PR title/body summarize bounded lifecycle behavior and include exact `Closes #320`; report commit, PR URL, checks, and remaining risks.
- **Guardrails:** Re-check `gh auth status` and worktree state before GitHub operations. Never include credentials or token output. Do not commit until verification evidence exists.
- **Verification:** `git diff --stat`, `git diff --check`, `git log -1 --oneline`, `git push`, `gh pr create`, then `gh pr view --json url,title,body,state` and confirm `Closes #320`.

## Documentation decision

- PRD: skipped. Issue #320 is a reliability bugfix restoring bounded cleanup behavior, not a new user-facing product surface.
- RFC: skipped. Scope is specified and existing blocking/threaded architecture and cleanup helpers provide the implementation direction.
- ADR: skipped. No new subsystem, persistence/config format, dependency, public API, or runtime architecture is required; preserve established synchronous worker model.

## Risks and unknowns

- **Risk:** A Rust `JoinHandle` cannot be joined with timeout. If a worker remains blocked, implementation must choose explicit ownership/detach semantics and ensure diagnostics/capacity accounting match actual thread exit, not caller return.
- **Risk:** Provider `reqwest` workers may outlive cancellation until transport timeout; tests must prove fixed capacity recovers only after slot guard drops and must not claim immediate recovery when thread remains blocked.
- **Risk:** Scheduler event backpressure or late `TaskFinished` events can race cancellation; drain logic must prioritize already-observed terminal events and avoid duplicate result assignment.
- **Risk:** Hook cleanup involves three pipe workers plus stdin writer; a cancellation error must remain primary while cleanup warnings remain visible and bounded.
- **Unknown:** Exact desired bound value is not stated by issue. Infer from existing 100 ms provider grace, 500 ms pipe grace/retry, and scheduler poll behavior; document selected bound in code/tests rather than introducing user config.
- **Unknown:** Cross-platform process-group behavior differs. Existing code documents Unix process-group cleanup and non-Unix direct-child limitation; preserve platform gates and test Unix deterministic behavior without widening scope.

## Prerequisite evidence

- **Observed:** `gh auth status` passed for authenticated `github.com` account; credential value was redacted by command output.
- **Observed:** `git rev-parse --is-inside-work-tree` returned `true`.
- **Observed:** Worktree is clean on branch `issue-320`; HEAD is `b5f0705d`.
- **Observed:** Issue #320 is OPEN, labeled `bug`, title “Bound provider, subagent, and hook worker shutdown after cancellation”.

## Handoff

Implementation starts only after re-reading current files and confirming no worktree drift. Preserve issue acceptance criteria as test names/assertions. Do not claim issue closure until full verification, changelog update, commit, push, and PR inspection complete.
