---
name: magi-code-release-process
description: Use when executing or planning a normal magi-code crates.io release, version bump, immutable tag, or reviewed GitHub Release. Covers verification, licensing, ownership follow-up, and incidents.
---

<Magi-Code-Release-Process>
  <Purpose>
    Execute normal magi-code releases: crates.io first, then immutable SemVer tag and reviewed GitHub Release. This is guidance, not publication authority.
    Determine publication state from observed crates.io exact CRATE/VERSION and repository refs (VERSION/TAG/GitHub Release); never assume state from this skill or PUBLISH.md. If CRATE is unpublished, follow the PUBLISH.md first-publication runbook. If published, follow the normal release path below. PUBLISH.md may retain historical pre-publication wording; observed external state controls routing, and this skill does not rewrite authoritative docs.
  </Purpose>
  <Trigger-Conditions>
    - Release, version bump, crates.io publication, immutable tag, GitHub Release, or release-process guidance request.
    - Installation/update guidance for released versions.
    - Not ordinary changelog edits or GitHub-only releases unrelated to crates.io.
  </Trigger-Conditions>
  <Inputs-And-Evidence>
    - Require exact `VERSION=X.Y.Z`; derive `TAG=v${VERSION}` and `CRATE=magi-code`. If VERSION missing, ask one targeted question and stop.
    - Read [PUBLISH.md](../../../PUBLISH.md), [docs/release.md](../../../docs/release.md), [ADR-0054](../../../docs/adr/0054-apache-2-with-commons-clause-for-magi-code.md), and current changelog.
    - Label evidence observed, supplied, or inferred. Never infer legal, business, account, ownership, human approval, or crates.io acceptance.
  </Inputs-And-Evidence>
  <Release-Authorization-Contract>
    - This contract applies only to normal releases for an existing CRATE. First publication follows PUBLISH.md checkpoints unchanged.
    - Valid authorization is an explicit human instruction in the active release run that names exact VERSION and authorizes one or both scoped actions: one `cargo publish --locked` attempt for CRATE; or the matching GitHub release flow, comprising immutable TAG creation/push, draft creation, and stable GitHub Release publication. Planning, preparation, verification, prior-run authorization, or inferred intent is not publication authority.
    - Active release run means the current conversation/execution while the original authorization remains available verbatim. It ends when authorized actions finish, the human revokes authorization, or execution resumes with only inferred or summarized approval. Tool calls and subagent delegation do not end the run while the controlling agent retains the verbatim instruction.
    - Record supplied authorization fingerprint: VERSION, CRATE/TAG, authorized actions, intended content scope, and release-note basis. Bind COMMIT and archive identity as observed evidence when established; first binding within authorized scope does not alter the fingerprint. Metadata preparation within intended scope does not invalidate authorization.
    - Valid authorization remains effective through reversible gates and later checkpoints while its fingerprint and note substance remain unchanged, bound COMMIT/archive evidence remains identical to its first recorded values and matches authorized scope, and no uncertainty exists. MUST NOT request confirmation again solely because an authorized irreversible action is imminent.
    - Stop and obtain renewed explicit authorization before the next irreversible action if fingerprint scope or note substance changes materially; bound COMMIT/archive evidence changes or mismatches authorized scope; another publish attempt is needed; or authorization, legal/business approval, ownership, account/authentication state, or crates.io acceptance becomes uncertain. Material note changes add or remove shipped changes or alter impact, compatibility, security, or license claims; formatting and grammar corrections that preserve substance are not material.
    - Authorization never waives gates, evidence requirements, reviewed notes, collision checks, or stop conditions.
  </Release-Authorization-Contract>
  <Hard-Rules>
    - crates.io is normal distribution. `main` is development-only; stable installs use exact crate versions or immutable tags.
    - Never release from dirty, unmerged, or non-main state. Never force-push, move, delete, reuse, or retag published VERSION/TAG.
    - Never use `--allow-dirty`, `--generate-notes`, blind publish retry, or inspect/expose Cargo credentials, tokens, account IDs, or provider credentials.
    - Follow the Release-Authorization-Contract for crates.io and GitHub publication. Each crates.io authorization covers one `cargo publish` attempt. A further attempt requires renewed authorization, observed exact-version non-acceptance, and rerunning the full gate, archive inspection, and dry-run.
    - License wording: Apache License 2.0 plus Commons Clause License Condition v1.0; source-available and non-OSI. Never call it plain Apache-2.0 or open source. Cargo uses `license-file = "LICENSE"`, not combined SPDX.
    - Failed gates stop release. Fix forward and rerun required gates. Never claim completion without evidence.
  </Hard-Rules>
  <Normal-Release-Ownership>
    - Verify CRATE exists, VERSION is unused, and intended owner is authorized without exposing credentials. Existing crate is normal; existing VERSION/TAG/release is collision.
    - After successful publication and final alignment, perform backup-owner follow-up when an approved account identity is supplied. Verify identity before `cargo owner --add OWNER "$CRATE"`, then verify with `cargo owner --list "$CRATE"` without exposing tokens.
    - If no approved identity exists, do not guess an owner. Report backup-owner follow-up as blocked/deferred and record that approval or identity was not supplied.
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
      Confirm no VERSION/TAG/GitHub Release collision and correct crate/owner state. Review merged changes and SemVer classification. Update required release metadata in Cargo.toml, Cargo.lock, CHANGELOG.md, README.md, and docs/release.md per authoritative docs. Non-empty VERSION changelog section stays below `Unreleased`. Review diff, `git diff --check`, commit metadata, and record `COMMIT=git rev-parse HEAD`.
    </Phase>
    <Phase name="2-full-locked-gate" reversible="true">
      ```sh
      cargo fmt --check
      cargo check --locked
      cargo test --quiet --locked
      cargo clippy --locked -- -D warnings
      cargo run --locked --bin magi-code -- --help
      cargo run --locked --bin magi-code -- --version
      ```
      Require `magi-code VERSION`, no `--update`, clean tree, and no unexplained lockfile changes.
    </Phase>
    <Phase name="3-archive-inspection-dry-run" reversible="true">
      Run from same clean commit. Archive remains at `target/package/${CRATE}-${VERSION}.crate`; extraction MUST use a temporary directory outside repository:
      ```sh
      cargo package --list
      cargo package --locked
      ARCHIVE="target/package/${CRATE}-${VERSION}.crate"
      test -f "$ARCHIVE"
      tar -tzf "$ARCHIVE"
      TMP_DIR="$(mktemp -d)"
      tar -xzf "$ARCHIVE" -C "$TMP_DIR"
      find "$TMP_DIR" -type f -print | sort
      rg -n --hidden --glob '!target/**' '(Bearer[[:space:]]+[A-Za-z0-9._-]{20,}|sk-[A-Za-z0-9]{20,}|(api[_-]?key|token|secret|password|private[_-]?key)[[:space:]]*[:=][[:space:]]*["'"'"']?[A-Za-z0-9_./+=-]{16,})' "$TMP_DIR" || true
      ```
      Manually classify every match. Assigned secret-shaped value is a stop condition; documented names, `<REDACTED>`, empty assignments, and examples are allowed only after classification. Confirm required source/runtime inputs, LICENSE, README, prompts, docs/features, and applicable assets; exclude credentials, private fixtures, ignored files, and unrelated artifacts. Clean extraction with `trash "$TMP_DIR" 2>/dev/null || true` after inspection. Then run:
      ```sh
      cargo publish --dry-run --locked
      ```
      Record archive identity, secret-scan classification, cleanup, and dry-run success.
    </Phase>
    <Phase name="4-publication-checkpoint" irreversible="true">
      Revalidate recorded crates.io authorization and confirm clean merged-main COMMIT, VERSION/CRATE/owner, unused VERSION, secure auth readiness, archive/dry-run evidence, and supplied legal/business approval. If authorization remains valid, MUST NOT request another confirmation; proceed. If authorization is absent, invalidated, or uncertain, stop and obtain renewed explicit authorization. Never automate or infer approval.
    </Phase>
    <Phase name="5-publish" irreversible="true">
      Under valid crates.io authorization, make one attempt:
      ```sh
      cargo publish --locked
      ```
      Query crates.io exact CRATE/VERSION and owner/status after any ambiguity or timeout. A further attempt requires renewed explicit authorization and is permitted only after exact VERSION is observed not accepted, any cause is fixed, and phases 2 and 3 are rerun in full. Never retry blindly or reuse an accepted VERSION.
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
      Revalidate GitHub release-flow authorization, then reconfirm clean tree and HEAD equals published COMMIT. If authorization is absent, invalidated, or uncertain, stop before creating TAG. Create annotated TAG once, then push main before tag:

      ```sh
      git tag -a "$TAG" -m "magi-code $TAG"
      git show --no-patch --format=fuller "$TAG"
      git rev-list -n 1 "$TAG"
      git push origin main
      git push origin "$TAG"
      ```
      Build non-empty notes from the reviewed VERSION changelog section. Create a draft with `gh release create "$TAG" --draft --notes-file ...`; inspect exact title, tag, body, and status against the reviewed basis. Formatting or grammar corrections may proceed without renewed authorization; material note changes invalidate authorization. Never use `--generate-notes`.
    </Phase>
    <Phase name="8-draft-validation-final-alignment" irreversible="true">
      Compare the inspected draft with authorized VERSION/TAG, release scope, and reviewed note basis. If aligned and GitHub Release authorization remains valid, MUST NOT request another confirmation; run `gh release edit "$TAG" --draft=false`. Otherwise stop and obtain renewed explicit authorization before finalization. Verify clean tree, HEAD/tag/published COMMIT equality, remote TAG, crates.io VERSION, and published stable GitHub URL/status. Perform approved backup-owner follow-up or report blocked/deferred rationale when no approved identity exists. Report evidence and unknowns.
    </Phase>
  </Release-State-Machine>
  <Incident-Handling>
    - Rejected before acceptance: fix cause, observe exact VERSION remains unpublished, rerun full gate/archive/dry-run, then make another attempt only under the rule above.
    - Possibly accepted/timeout: query crates.io exact VERSION and owner/status first; never blind retry.
    - Incorrect accepted package: preserve history; no republish. Assess yank/support, fix forward with new VERSION, and never present replacement as original.
    - Tag/push/GitHub failure after publication: leave crate/history unchanged; tag only published COMMIT, push main before TAG, create matching reviewed draft. Never retag another commit or force-push.
    - Legal, ownership, account, or business uncertainty: stop and escalate; skill grants no approval.
  </Incident-Handling>
  <References>
    - [PUBLISH.md](../../../PUBLISH.md): first-publication runbook when observed crates.io state shows CRATE is unpublished; external state overrides historical wording in this file.
    - [ADR-0054](../../../docs/adr/0054-apache-2-with-commons-clause-for-magi-code.md): license wording.
    - [LICENSE](../../../LICENSE): license text.
  </References>
  <Output-Contract>
    Return VERSION, TAG, CRATE, published commit, crates.io URL/version/status, tag target, pushed refs, GitHub URL/status, verification evidence, final tree state, ownership follow-up, and skipped/unverified steps. Distinguish observed/supplied/inferred evidence. Never include credentials or secret-bearing output.
  </Output-Contract>
</Magi-Code-Release-Process>
