---
name: magi-code-release-process
description: Use when executing or planning a normal magi-code crates.io release, version bump, immutable tag, or reviewed GitHub Release. Covers verification, licensing, ownership follow-up, and incidents.
---

<Magi-Code-Release-Process>
  <Purpose>
    Execute normal magi-code releases: crates.io first, then immutable SemVer tag and reviewed GitHub Release. This is guidance; it does not replace the first-publication runbook or infer an execution instruction.
    Determine publication state from observed crates.io exact CRATE/VERSION and repository refs (VERSION/TAG/GitHub Release); never assume state from this skill or PUBLISH.md. If CRATE is unpublished, follow the PUBLISH.md first-publication runbook. If published, follow the normal release path below. PUBLISH.md may retain historical pre-publication wording; observed external state controls routing, and this skill does not rewrite authoritative docs.
  </Purpose>
  <Trigger-Conditions>
    - Release, version bump, crates.io publication, immutable tag, GitHub Release, or release-process guidance request.
    - Installation/update guidance for released versions.
    - Not ordinary changelog edits or GitHub-only releases unrelated to crates.io.
  </Trigger-Conditions>
  <Inputs-And-Evidence>
    - Require exact `VERSION=X.Y.Z`; derive `TAG=v${VERSION}` and `CRATE=magi-code`. If VERSION is missing, ask one targeted question and stop.
    - Read [PUBLISH.md](../../../PUBLISH.md), [docs/release.md](../../../docs/release.md), [ADR-0054](../../../docs/adr/0054-apache-2-with-commons-clause-for-magi-code.md), and the current changelog.
    - Label evidence observed, supplied, or inferred. Never infer legal, business, account, ownership, authentication, release-instruction, or crates.io-acceptance facts.
    - Preserve the controlling user instruction verbatim for the active run. Record its exact VERSION, CRATE/TAG, requested irreversible actions, intended shipped scope, and release-note basis.
    - Keep technical candidate evidence separate from instruction scope. `COMMIT` and `ARCHIVE_SHA256` identify the current candidate package; neither grants, expands, or invalidates the requested action set by itself.
  </Inputs-And-Evidence>
  <Release-Execution-Contract>
    - This run-scoped contract applies only to normal releases for an existing CRATE. First publication follows PUBLISH.md checkpoints unchanged and never uses this contract to bypass them.
    - A valid execution instruction is an explicit user instruction in the active run that names exact VERSION and every requested irreversible action. It may name one `cargo publish --locked` attempt for CRATE, the matching GitHub flow (push main, create and push immutable TAG, create and inspect a draft, and publish that draft as stable), or both.
    - Planning, preparation, verification, a prior run, a summary, or inferred intent is not an execution instruction and cannot publish, tag, push, create a draft, or make a release stable. A Cargo-only instruction does not include GitHub actions; a GitHub-only instruction does not include crates.io publication.
    - One exact end-to-end instruction may cover the whole normal existing-crate run: metadata preparation, locked gates, harmless remediation, amended or replacement release commits, rebuilt archives, one publish attempt, acceptance/install checks, tag push, draft creation and inspection, formatting-only note fixes, and `gh release edit "$TAG" --draft=false`. These steps remain in scope while VERSION/CRATE/TAG, requested action-scope, substantive shipped scope, and release-note substance stay unchanged.
    - The active run ends when its named actions finish or the user revokes the instruction. Tool calls and delegation do not end it while the controlling instruction remains available verbatim. Do not replace it with inferred, summarized, or silently changed scope.
    - Record the instruction fingerprint as VERSION, CRATE/TAG, irreversible action set, intended shipped scope, and release-note basis. `COMMIT` and archive hash are replaceable technical candidate evidence, not fingerprint fields or instruction scope.
    - If harmless pre-publish remediation changes COMMIT or archive hash without changing VERSION, requested action-scope, substantive shipped scope, or release-note substance, record the replacement, invalidate the old evidence, rerun every affected gate, archive inspection, and dry-run, and continue under the same instruction without asking for confirmation.
    - Stop before the next irreversible action only for a missing initial execution instruction, user revocation, VERSION/CRATE/TAG change, any material requested action-scope change, or material shipped-scope, note, license, security, or compatibility change. After revocation, execution remains stopped unless the user later supplies a new explicit instruction. For any changed scope, require an updated explicit instruction covering the changed scope before continuing; do not seek abstract approval.
    - Dirty/non-main state, collisions, archive contents, license presentation, current ownership, authentication readiness, external acceptance, and draft alignment are resolved with evidence and remediation, not a confirmation prompt. A failed gate still stops the release until it is fixed and rerun.
    - The instruction never waives gates, evidence requirements, reviewed notes, collision checks, ownership checks, or stop conditions. For a normal existing-crate release, this exact execution instruction satisfies the general approval wording in docs/release.md; no later confirmation is due. A separate legal/business checkpoint is asked for only when the user explicitly requests that checkpoint.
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
      Confirm no VERSION/TAG/GitHub Release collision and correct crate, current-owner, and authentication state. Review merged changes and SemVer classification. Update required release metadata in Cargo.toml, Cargo.lock, CHANGELOG.md, README.md, and docs/release.md per authoritative docs. Non-empty VERSION changelog section stays below `Unreleased`. Review diff, `git diff --check`, commit metadata, and record candidate `COMMIT=git rev-parse HEAD`. A harmless fix may create an amended or replacement candidate under the same instruction; replace the recorded COMMIT and invalidate its downstream evidence.
    </Phase>
    <Phase name="2-full-locked-gate" reversible="true">
      ```sh
      cargo fmt --check
      cargo check --locked
      cargo check --release --locked
      cargo test --quiet --locked
      cargo clippy --locked -- -D warnings
      cargo run --locked --bin magi-code -- --help
      cargo run --locked --bin magi-code -- --version
      ```
      Require `magi-code VERSION`, no `--update`, clean tree, and no unexplained lockfile changes. If remediation changes the candidate commit, rerun this complete phase and all later affected evidence without asking.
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
      TMP_DIR="$(mktemp -d)"
      tar -xzf "$ARCHIVE" -C "$TMP_DIR"
      find "$TMP_DIR" -type f -print | sort
      rg -n --hidden --glob '!target/**' '(Bearer[[:space:]]+[A-Za-z0-9._-]{20,}|sk-[A-Za-z0-9]{20,}|(api[_-]?key|token|secret|password|private[_-]?key)[[:space:]]*[:=][[:space:]]*["'"'"']?[A-Za-z0-9_./+=-]{16,})' "$TMP_DIR" || true
      ```
      Manually classify every match. Assigned secret-shaped value is a stop condition; documented names, `REDACTED`, empty assignments, and examples are allowed only after classification. Confirm required source/runtime inputs, LICENSE, README, prompts, docs/features, and applicable assets; exclude credentials, private fixtures, ignored files, and unrelated artifacts.
      Before cleanup, install from the exact extracted package source in Cargo's default release mode. Do not add `--debug` or `--update`; use isolated install and target directories, verify help and the exact version, and safely clean only those temporary directories:
      ```sh
      INSTALL_ROOT="$(mktemp -d)"
      INSTALL_TARGET="$(mktemp -d)"
      cleanup_install_check() {
        trash "$INSTALL_ROOT" 2>/dev/null || true
        trash "$INSTALL_TARGET" 2>/dev/null || true
      }
      trap cleanup_install_check EXIT
      cargo install --path "$TMP_DIR/${CRATE}-${VERSION}" --locked \
        --root "$INSTALL_ROOT" --target-dir "$INSTALL_TARGET"
      INSTALL_HELP="$("$INSTALL_ROOT/bin/magi-code" --help)"
      printf '%s\n' "$INSTALL_HELP"
      if printf '%s\n' "$INSTALL_HELP" | grep -F -- '--update' >/dev/null; then
        printf '%s\n' 'error: installed help unexpectedly advertises --update'
        exit 1
      fi
      test "$("$INSTALL_ROOT/bin/magi-code" --version)" = "magi-code $VERSION"
      cleanup_install_check
      trap - EXIT
      ```
      Clean extraction with `trash "$TMP_DIR" 2>/dev/null || true` after inspection. Then run:
      ```sh
      cargo publish --dry-run --locked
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
      Build non-empty notes from the reviewed VERSION changelog section. Create a draft with `gh release create "$TAG" --draft --notes-file ...`; inspect exact title, tag, body, and status against the reviewed basis. Formatting or grammar corrections that preserve note substance may proceed under the same instruction without another prompt; any material requested action-scope change or material shipped-scope, note, license, security, or compatibility change requires an updated explicit instruction covering the changed scope before continuing, and do not seek abstract approval. A revocation stops execution unless the user later supplies a new explicit instruction. Never use `--generate-notes`.
    </Phase>
    <Phase name="8-draft-validation-final-alignment" irreversible="true">
      Compare the inspected draft with the exact VERSION/TAG, release scope, and reviewed note basis. Repair formatting-only or grammar-only differences within the same scope, then, when aligned, run `gh release edit "$TAG" --draft=false` under the same end-to-end instruction without another prompt. A material requested action-scope change or material shipped-scope, note, license, security, or compatibility change requires stopping; require an updated explicit instruction covering the changed scope before continuing, and do not seek abstract approval. After revocation, execution remains stopped unless the user later supplies a new explicit instruction. Verify clean tree, HEAD/tag/published COMMIT equality, remote TAG, crates.io VERSION, and published stable GitHub URL/status. Perform backup-owner follow-up only with the supplied exact identity or report it deferred when none was supplied. Report evidence and unknowns.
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
    - [PUBLISH.md](../../../PUBLISH.md): first-publication runbook when observed crates.io state shows CRATE is unpublished; external state overrides historical wording in this file.
    - [ADR-0054](../../../docs/adr/0054-apache-2-with-commons-clause-for-magi-code.md): license wording.
    - [LICENSE](../../../LICENSE): license text.
  </References>
  <Output-Contract>
    Return VERSION, TAG, CRATE, published commit, crates.io URL/version/status, tag target, pushed refs, GitHub URL/status, verification evidence, final tree state, ownership follow-up, and skipped/unverified steps. Distinguish observed/supplied/inferred evidence. Never include credentials or secret-bearing output.
  </Output-Contract>
</Magi-Code-Release-Process>
