---
name: magi-code-release-process
description: Use when executing or planning a normal magi-code crates.io release, version bump, immutable tag, or reviewed GitHub Release. Covers verification, licensing, ownership follow-up, and incidents.
---

<Magi-Code-Release-Process>
  <Purpose>
    Execute normal magi-code releases: crates.io first, then immutable SemVer tag and reviewed GitHub Release. This is guidance; it does not replace the first-publication runbook or infer an execution instruction.
    Determine publication state from observed crates.io exact CRATE/VERSION and repository refs (VERSION/TAG/GitHub Release); never assume state from this skill or historical records. If CRATE is unpublished, follow the archived docs/archive/first-publication.md runbook. If published, follow the normal release path below and docs/release.md. The archive retains historical pre-publication wording; observed external state controls routing, and this skill does not rewrite authoritative docs.
  </Purpose>
  <Trigger-Conditions>
    - Release, version bump, crates.io publication, immutable tag, GitHub Release, or release-process guidance request.
    - Installation/update guidance for released versions.
    - Not ordinary changelog edits or GitHub-only releases unrelated to crates.io.
  </Trigger-Conditions>
  <Inputs-And-Evidence>
    - Require exact `VERSION=X.Y.Z`; derive `TAG=v${VERSION}` and `CRATE=magi-code`. If VERSION is missing, ask one targeted question and stop.
    - Read [docs/release.md](../../../docs/release.md), [ADR-0054](../../../docs/adr/0054-apache-2-with-commons-clause-for-magi-code.md), and the current changelog. For an unpublished CRATE, also read the [first-publication runbook](../../../docs/archive/first-publication.md).
    - Read the [release-notes guide](../../../docs/features/release-notes.md) and [template](../../../docs/features/release-notes/TEMPLATE.md). The approved `docs/features/release-notes/${VERSION}.md` is the single source for bundled welcome notes and GitHub release text.
    - Label evidence observed, supplied, or inferred. Never infer legal, business, account, ownership, authentication, release-instruction, or crates.io-acceptance facts.
    - Preserve the controlling user instruction verbatim for the active run. Record its exact VERSION, CRATE/TAG, requested irreversible actions, intended shipped scope, and release-note basis.
    - Keep technical candidate evidence separate from instruction scope. `COMMIT` and `ARCHIVE_SHA256` identify the current candidate package; neither grants, expands, or invalidates the requested action set by itself.
  </Inputs-And-Evidence>
  <Release-Execution-Contract>
    - This run-scoped contract applies only to normal releases for an existing CRATE. First publication follows docs/archive/first-publication.md checkpoints unchanged and never uses this contract to bypass them.
    - A valid execution instruction is an explicit user instruction in the active run that names exact VERSION and every requested irreversible action. It may name one `cargo publish --locked` attempt for CRATE, the matching GitHub flow (push main, create and push immutable TAG, create and inspect a draft, and publish that draft as stable), or both.
    - Planning, preparation, verification, a prior run, a summary, or inferred intent is not an execution instruction and cannot publish, tag, push, create a draft, or make a release stable. A Cargo-only instruction does not include GitHub actions; a GitHub-only instruction does not include crates.io publication.
    - One exact end-to-end instruction may cover the whole normal existing-crate run: metadata preparation, locked gates, harmless remediation, amended or replacement release commits, rebuilt archives, one publish attempt, acceptance/install checks, tag push, draft creation and inspection, formatting-only note fixes, and `gh release edit "$TAG" --draft=false`. These steps remain in scope while VERSION/CRATE/TAG, requested action-scope, substantive shipped scope, and release-note substance stay unchanged.
    - The active run ends when its named actions finish or the user revokes the instruction. Tool calls and delegation do not end it while the controlling instruction remains available verbatim. Do not replace it with inferred, summarized, or silently changed scope.
    - Record the instruction fingerprint as VERSION, CRATE/TAG, irreversible action set, intended shipped scope, and release-note basis. `COMMIT` and archive hash are replaceable technical candidate evidence, not fingerprint fields or instruction scope.
    - If harmless pre-publish remediation changes COMMIT or archive hash without changing VERSION, requested action-scope, substantive shipped scope, or release-note substance, record the replacement, invalidate the old evidence, rerun every affected gate, archive inspection, and dry-run, and continue under the same instruction without asking for confirmation.
    - Stop before the next irreversible action only for a missing initial execution instruction, user revocation, VERSION/CRATE/TAG change, any material requested action-scope change, or material shipped-scope, note, license, security, or compatibility change. After revocation, execution remains stopped unless the user later supplies a new explicit instruction. For any changed scope, require an updated explicit instruction covering the changed scope before continuing; do not seek abstract approval.
    - Dirty/non-main state, collisions, archive contents, license presentation, current ownership, authentication readiness, external acceptance, and draft alignment are resolved with evidence and remediation, not a confirmation prompt. A failed gate still stops the release until it is fixed and rerun.
    - The instruction never waives gates, evidence requirements, explicit agreement on proposed official notes, collision checks, ownership checks, or stop conditions. A general release instruction does not approve unwritten notes. Once the proposed text is explicitly agreed in phase 1, this exact execution instruction satisfies the publication approval wording in docs/release.md; no later duplicate confirmation is due. A separate legal/business checkpoint is asked for only when the user explicitly requests that checkpoint.
  </Release-Execution-Contract>
  <Hard-Rules>
    - crates.io is normal distribution. `main` is development-only; stable installs use exact crate versions or immutable tags.
    - Never release from dirty, unmerged, or non-main state. Never force-push, move, delete, reuse, or retag published VERSION/TAG.
    - Never use `--allow-dirty`, `--generate-notes`, blind publish retry, or inspect/expose Cargo credentials, tokens, account IDs, or provider credentials.
    - Follow the Release-Execution-Contract for normal crates.io and GitHub publication. One initial execution instruction permits exactly one real `cargo publish --locked` attempt. A second attempt after observed exact-version non-acceptance is a distinct action and requires a new explicit retry command naming the exact VERSION and retry action, plus a full rerun of the locked gate, archive inspection, and dry-run. Never retry blindly.
    - License wording: Apache License 2.0 plus Commons Clause License Condition v1.0; source-available and non-OSI. Never call it plain Apache-2.0 or open source. Cargo uses `license-file = "LICENSE"`, not combined SPDX.
    - Technical uncertainty is not a reason to ask for confirmation: gather evidence, remediate, replace invalidated candidate evidence, and rerun affected checks. Failed gates stop release. Never claim completion without evidence.
  </Hard-Rules>
  <Normal-Release-Ownership>
    - Verify CRATE exists, VERSION is unused, matching TAG/GitHub Release do not collide, the current owner is correct, and secure authentication is ready without exposing credentials. Existing crate is normal; existing VERSION/TAG/release is a collision.
    - After successful publication and final alignment, perform backup-owner follow-up only when the user supplies an exact account identity for that action. Verify the identity before `cargo owner --add OWNER "$CRATE"`, then verify with `cargo owner --list "$CRATE"` without exposing tokens.
    - If no exact identity is supplied, defer backup-owner follow-up. It is not a release blocker; do not guess an owner or treat the absent identity as a reason to stop.
  </Normal-Release-Ownership>
  <Release-State-Machine>
    <Phase name="1-preflight-preparation" reversible="true">
      From fresh clean merged `main`:
      ```sh
      git fetch origin --prune
      git switch main
      git pull --ff-only origin main
      git status --short
      git branch --show-current
      git rev-parse HEAD
      ```
      Confirm no VERSION/TAG/GitHub Release collision and correct crate, current-owner, and authentication state. Review merged changes and SemVer classification. Update required release metadata in Cargo.toml, Cargo.lock, CHANGELOG.md, README.md, and docs/release.md per authoritative docs. Non-empty VERSION changelog section stays below `Unreleased`.
      Before any release gates or packaging, present a complete official-notes proposal for VERSION based on reviewed shipped changes. Follow the release-notes guide/template: new features first with exact commands, settings, or workflow steps to access and use them, then brief fixes and other changes. Ask for explicit user agreement on that text and record the proposal and approval in the active release record. Silence, generated summaries, changelog review, and a general release instruction are not approval. A single reply may approve the presented notes and authorize exact release actions; notes approval alone authorizes no irreversible action.
      Save only agreed text to `NOTES_FILE="docs/features/release-notes/${VERSION}.md"`, using the exact Cargo package version without a `v` prefix. Keep unapproved proposals outside that versioned bundle path. Missing notes are acceptable in development and mean no welcome display, but block release. Never fabricate current-version notes or bump a version just to populate the welcome screen.
      Review diff, `git diff --check`, commit metadata and approved notes only when authorized, and record candidate `COMMIT=git rev-parse HEAD`. Formatting/grammar-only corrections before publication may proceed under the same approval; record the final text and rerun affected gates. Substantive note changes require renewed agreement and an updated execution instruction for changed scope. A harmless fix may create an amended or replacement candidate under the same instruction; replace the recorded COMMIT and invalidate its downstream evidence.
    </Phase>
    <Phase name="2-full-locked-gate" reversible="true">
      ```sh
      NOTES_FILE="docs/features/release-notes/${VERSION}.md"
      test -s "$NOTES_FILE"
      cargo fmt --check
      cargo check --locked
      cargo check --release --locked
      cargo test --quiet --locked
      cargo clippy --locked -- -D warnings
      cargo run --locked --bin magi-code -- --help
      cargo run --locked --bin magi-code -- --version
      ```
      Require `magi-code VERSION`, no `--update`, clean tree, and no unexplained lockfile changes. If remediation changes the candidate commit, rerun this complete phase and all later affected evidence without asking.
      Require VERSION to equal the Cargo package version and NOTES_FILE to contain the agreed text, not whitespace, placeholders, or a proposal. A nonempty file alone is not approval evidence.
    </Phase>
    <Phase name="3-archive-inspection-dry-run" reversible="true">
      Run from the same clean candidate commit. Archive remains at `target/package/${CRATE}-${VERSION}.crate`; extraction MUST use a temporary directory outside repository:
      ```sh
      cargo package --list
      cargo package --locked
      ARCHIVE="target/package/${CRATE}-${VERSION}.crate"
      test -f "$ARCHIVE"
      tar -tzf "$ARCHIVE"
      if command -v sha256sum >/dev/null 2>/dev/null; then
        ARCHIVE_SHA256="$(sha256sum "$ARCHIVE" | awk '{print $1}')"
      elif command -v shasum >/dev/null 2>/dev/null; then
        ARCHIVE_SHA256="$(shasum -a 256 "$ARCHIVE" | awk '{print $1}')"
      else
        printf '%s\n' 'error: neither sha256sum nor shasum is available'
        exit 1
      fi
      if [ "${#ARCHIVE_SHA256}" -ne 64 ]; then
        printf '%s\n' 'error: expected a 64-character SHA-256 digest'
        exit 1
      fi
      printf '%s  %s\n' "$ARCHIVE_SHA256" "$ARCHIVE"
      TMP_DIR=
      INSTALL_ROOT=
      INSTALL_TARGET=
      cleanup_install_check() {
        cleanup_status=$?
        cleanup_failed=0
        if [ -n "$INSTALL_TARGET" ] && [ -d "$INSTALL_TARGET" ]; then
          if ! trash "$INSTALL_TARGET" >/dev/null 2>&1; then
            cleanup_failed=1
          fi
        fi
        if [ -n "$INSTALL_ROOT" ] && [ -d "$INSTALL_ROOT" ]; then
          if ! trash "$INSTALL_ROOT" >/dev/null 2>&1; then
            cleanup_failed=1
          fi
        fi
        if [ -n "$TMP_DIR" ] && [ -d "$TMP_DIR" ]; then
          if ! trash "$TMP_DIR" >/dev/null 2>&1; then
            cleanup_failed=1
          fi
        fi
        if [ "$cleanup_failed" -ne 0 ]; then
          printf '%s\n' 'error: failed to clean temporary package directories' >&2
          if [ "$cleanup_status" -eq 0 ]; then
            return 1
          fi
        fi
        return "$cleanup_status"
      }
      TMP_DIR="$(mktemp -d 2>/dev/null)"
      TMP_DIR_STATUS=$?
      trap 'cleanup_install_check || exit $?' EXIT
      if [ "$TMP_DIR_STATUS" -ne 0 ]; then
        printf '%s\n' 'error: failed to create temporary extraction directory' >&2
        exit "$TMP_DIR_STATUS"
      fi
      if [ -z "$TMP_DIR" ] || [ ! -d "$TMP_DIR" ]; then
        printf '%s\n' 'error: temporary extraction directory is invalid' >&2
        exit 1
      fi
      if tar -xzf "$ARCHIVE" -C "$TMP_DIR" >/dev/null 2>&1; then
        :
      else
        EXTRACTION_STATUS=$?
        printf '%s\n' 'error: package extraction failed' >&2
        exit "$EXTRACTION_STATUS"
      fi
      PACKAGE_ROOT="$TMP_DIR/${CRATE}-${VERSION}"
      if [ ! -d "$PACKAGE_ROOT" ]; then
        printf '%s\n' 'error: extracted package root is missing' >&2
        exit 1
      fi
      if find "$TMP_DIR" -type f -print; then
        :
      else
        FIND_STATUS=$?
        printf '%s\n' 'error: failed to list extracted package files' >&2
        exit "$FIND_STATUS"
      fi
      if rg -n --hidden --glob '!target/**' '(Bearer[[:space:]]+[A-Za-z0-9._-]{20,}|sk-[A-Za-z0-9]{20,}|(api[_-]?key|token|secret|password|private[_-]?key)[[:space:]]*[:=][[:space:]]*["'"'"']?[A-Za-z0-9_./+=-]{16,})' "$TMP_DIR" 2>/dev/null; then
        :
      else
        SECRET_SCAN_STATUS=$?
        if [ "$SECRET_SCAN_STATUS" -ne 1 ]; then
          printf '%s\n' 'error: secret scan failed' >&2
          exit "$SECRET_SCAN_STATUS"
        fi
      fi
      ```
      Manually classify every match. The cleanup trap remains active during this pause. Assigned secret-shaped value is a stop condition; documented names, `REDACTED`, empty assignments, and examples are allowed only after classification. Confirm required source/runtime inputs, LICENSE, README, prompts, docs/features, and applicable assets; exclude credentials, private fixtures, ignored files, and unrelated artifacts.
      Require the extracted `docs/features/release-notes/${VERSION}.md` to be nonempty and byte-for-byte equal to NOTES_FILE from the approved candidate. Confirm the exact-version notes are bundled; another version, the template, or generated notes cannot substitute.
      In the same shell, after that pause and before cleanup, install from the exact extracted package source in Cargo's default release mode. Do not add `--debug` or `--update`; use isolated install and target directories, and verify help and the exact version:
      ```sh
      INSTALL_ROOT="$(mktemp -d 2>/dev/null)"
      INSTALL_ROOT_STATUS=$?
      if [ "$INSTALL_ROOT_STATUS" -ne 0 ]; then
        printf '%s\n' 'error: failed to create isolated install root' >&2
        exit "$INSTALL_ROOT_STATUS"
      fi
      if [ -z "$INSTALL_ROOT" ] || [ ! -d "$INSTALL_ROOT" ]; then
        printf '%s\n' 'error: isolated install root is invalid' >&2
        exit 1
      fi
      INSTALL_TARGET="$(mktemp -d 2>/dev/null)"
      INSTALL_TARGET_STATUS=$?
      if [ "$INSTALL_TARGET_STATUS" -ne 0 ]; then
        printf '%s\n' 'error: failed to create isolated install target' >&2
        exit "$INSTALL_TARGET_STATUS"
      fi
      if [ -z "$INSTALL_TARGET" ] || [ ! -d "$INSTALL_TARGET" ]; then
        printf '%s\n' 'error: isolated install target is invalid' >&2
        exit 1
      fi
      if cargo install --path "$PACKAGE_ROOT" --locked \
        --root "$INSTALL_ROOT" --target-dir "$INSTALL_TARGET" >/dev/null 2>&1; then
        :
      else
        CARGO_INSTALL_STATUS=$?
        printf '%s\n' 'error: cargo install failed' >&2
        exit "$CARGO_INSTALL_STATUS"
      fi
      if INSTALL_HELP="$("$INSTALL_ROOT/bin/magi-code" --help 2>/dev/null)"; then
        :
      else
        HELP_STATUS=$?
        printf '%s\n' 'error: installed --help failed' >&2
        exit "$HELP_STATUS"
      fi
      if printf '%s\n' "$INSTALL_HELP"; then
        :
      else
        HELP_OUTPUT_STATUS=$?
        printf '%s\n' 'error: failed to print installed help' >&2
        exit "$HELP_OUTPUT_STATUS"
      fi
      case "$INSTALL_HELP" in
        *--update*)
          printf '%s\n' 'error: installed help unexpectedly advertises --update' >&2
          exit 1
          ;;
      esac
      if INSTALL_VERSION="$("$INSTALL_ROOT/bin/magi-code" --version 2>/dev/null)"; then
        :
      else
        VERSION_STATUS=$?
        printf '%s\n' 'error: installed --version failed' >&2
        exit "$VERSION_STATUS"
      fi
      if [ "$INSTALL_VERSION" = "magi-code $VERSION" ]; then
        :
      else
        printf '%s\n' 'error: installed version does not match requested version' >&2
        exit 1
      fi
      cleanup_install_check
      cleanup_status=$?
      if [ "$cleanup_status" -ne 0 ]; then
        exit "$cleanup_status"
      fi
      trap - EXIT
      ```
      After the successful install checks, the explicit cleanup above removes all three temporary directories and disables the trap. Then run:
      ```sh
      if cargo publish --dry-run --locked; then
        :
      else
        DRY_RUN_STATUS=$?
        printf '%s\n' 'error: cargo publish dry-run failed' >&2
        exit "$DRY_RUN_STATUS"
      fi
      ```
      Record archive path/hash, secret-scan classification, cleanup, and dry-run success. If the candidate changes, discard old archive/hash evidence, rebuild the archive, rerun all affected gates and this entire inspection/dry-run phase, and continue without another prompt.
    </Phase>
    <Phase name="4-publication-readiness" irreversible="true">
      Under the controlling exact execution instruction, revalidate clean merged-main candidate COMMIT, VERSION/CRATE/current owner, unused VERSION, secure authentication readiness, archive/hash and dry-run evidence, license presentation, and all required gates. This is an evidence gate, not a confirmation checkpoint: when the instruction is present and its scope is unchanged, proceed without a duplicate, imminent-action, legal/business, or artifact-change question. If the instruction is missing or revoked, or there is any material requested action-scope change or material shipped-scope, note, license, security, or compatibility change, stop under the contract. After revocation, execution remains stopped unless the user later supplies a new explicit instruction; for any changed scope, require an updated explicit instruction covering the changed scope before continuing, and do not seek abstract approval.
    </Phase>
    <Phase name="5-publish" irreversible="true">
      If the controlling execution instruction includes crates.io publication, make exactly one real attempt for the initial instruction:
      ```sh
      cargo publish --locked
      ```
      Query crates.io exact CRATE/VERSION and owner/status after any ambiguity or timeout. A further attempt is a distinct action: first observe that exact VERSION was not accepted, fix the cause, obtain a new explicit retry command naming exact VERSION and the retry, and rerun phases 2 and 3 in full. Never retry blindly or reuse an accepted VERSION.
    </Phase>
    <Phase name="6-acceptance-install" reversible="false">
      Verify crates.io exact VERSION, owner, archive, README, and license presentation. License must not appear plain Apache/open source. In isolated root:
      ```sh
      INSTALL_ROOT="$(mktemp -d)"
      cargo install "$CRATE" --version "$VERSION" --locked --root "$INSTALL_ROOT"
      "$INSTALL_ROOT/bin/magi-code" --help
      "$INSTALL_ROOT/bin/magi-code" --version
      ```
      Require `magi-code VERSION`. Wrong page, archive, license, install, help, or version stops tagging; fix forward, never republish VERSION.
    </Phase>
    <Phase name="7-tag-push-draft" irreversible="true">
      If the controlling instruction includes the end-to-end GitHub flow, use that same instruction for tag push, draft creation, draft inspection, formatting-only note fixes, and later draft-to-stable publication; do not ask another prompt. Revalidate clean tree and HEAD equals published COMMIT. Create annotated TAG once, then push main before tag:

      ```sh
      git tag -a "$TAG" -m "magi-code $TAG"
      git show --no-patch --format=fuller "$TAG"
      git rev-list -n 1 "$TAG"
      git push origin main
      git push origin "$TAG"
      ```
      Reuse `NOTES_FILE="docs/features/release-notes/${VERSION}.md"` from the accepted archive without changing it. Create a draft with `gh release create "$TAG" --draft --title "magi-code $TAG" --notes-file "$NOTES_FILE"`; inspect exact title, tag, body, and status against the approved bundled text. Never compose a fresh summary or use `--generate-notes`. Published notes are immutable, including formatting; corrections belong in a later release. Repair draft-body differences by restoring the bundled approved file, not rewriting it. Any material requested action-scope change or material shipped-scope, note, license, security, or compatibility change requires an updated explicit instruction covering the changed scope before continuing. A revocation stops execution unless the user later supplies a new explicit instruction.
    </Phase>
    <Phase name="8-draft-validation-final-alignment" irreversible="true">
      Compare the inspected draft with the exact VERSION/TAG, release scope, and approved bundled NOTES_FILE. Restore any body differences from that file with `gh release edit "$TAG" --notes-file "$NOTES_FILE"`; do not change published notes. Then, when aligned, run `gh release edit "$TAG" --draft=false` under the same end-to-end instruction without another prompt. A material requested action-scope change or material shipped-scope, note, license, security, or compatibility change requires stopping; require an updated explicit instruction covering the changed scope before continuing, and do not seek abstract approval. After revocation, execution remains stopped unless the user later supplies a new explicit instruction. Verify clean tree, HEAD/tag/published COMMIT equality, remote TAG, crates.io VERSION, and published stable GitHub URL/status. Perform backup-owner follow-up only with the supplied exact identity or report it deferred when none was supplied. Report evidence and unknowns.
    </Phase>
  </Release-State-Machine>
  <Incident-Handling>
    - Rejected before acceptance: fix the cause, observe exact VERSION remains unpublished, rerun the full gate/archive/dry-run, then make another attempt only after a new explicit retry command naming that exact VERSION and action.
    - Possibly accepted/timeout: query crates.io exact VERSION and owner/status first; never blind retry. If exact VERSION is accepted, preserve it and continue alignment; if exact non-acceptance is observed, use the distinct retry rule.
    - Incorrect accepted package: preserve history; no republish. Assess yank/support, fix forward with new VERSION, and never present replacement as original.
    - Tag/push/GitHub failure after publication: leave crate/history unchanged; tag only published COMMIT, push main before TAG, create matching reviewed draft. Never retag another commit or force-push.
    - Concrete license presentation, ownership, authentication, collision, archive, acceptance, and draft-alignment uncertainty requires evidence or remediation. Do not convert it into a confirmation prompt; if the gate cannot be satisfied, stop and report the exact blocker.
    - Do not ask a separate legal/business confirmation unless the user explicitly requested that named checkpoint. Normal execution uses the concrete license and release-safety gates above; no abstract legal/business escalation is implied.
  </Incident-Handling>
  <References>
    - [docs/release.md](../../../docs/release.md): authoritative current release procedure.
    - [Release notes](../../../docs/features/release-notes.md) and [template](../../../docs/features/release-notes/TEMPLATE.md): proposal, approval, bundled welcome display, and content format.
    - [First-publication archive](../../../docs/archive/first-publication.md): runbook when observed crates.io state shows CRATE is unpublished; external state overrides historical wording.
    - [ADR-0054](../../../docs/adr/0054-apache-2-with-commons-clause-for-magi-code.md): license wording.
    - [LICENSE](../../../LICENSE): license text.
  </References>
  <Output-Contract>
    Return VERSION, TAG, CRATE, published commit, crates.io URL/version/status, tag target, pushed refs, GitHub URL/status, verification evidence, final tree state, ownership follow-up, and skipped/unverified steps. Distinguish observed/supplied/inferred evidence. Never include credentials or secret-bearing output.
    Include the official NOTES_FILE path, explicit user-agreement evidence, and confirmation that the archived notes and GitHub body match it.
  </Output-Contract>
</Magi-Code-Release-Process>
