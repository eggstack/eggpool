# Deployment and Packaging Milestone 015 — Native 0.9.0 release candidate preparation

Status: implemented

Repository baseline: `107735971e187fa00ab4cbba945c70277fe14cd4`

Source roadmap:

- `plans/subsystems/deployment-packaging-roadmap.md#7-milestones`
- `plans/subsystems/deployment-packaging-roadmap.md#12-milestone-status`

Long-term requirements:

- `plans/000-long-term-specification.md#2-end-state-invariants-normative`
- `plans/000-long-term-specification.md#3-ownership-boundaries-normative`
- `plans/002-long-term-roadmap.md#phase-4--operations-integrations-and-deployment`

Applicable ADRs:

- `plans/adrs/ADR-0001-binary-first-quick-install-authority.md` — the candidate keeps the raw binary as the install authority and does not alter existing wheel/raw helpers.
- None required. This is release metadata and release-candidate preparation: no runtime, wire, config, storage, auth, reload/restart, generation, or compatibility contract changes.

Primary class: infrastructure

## 1. Objective

Prepare the repository's next native release candidate as `0.9.0` so the maintainer can create the immutable `v0.9.0` tag and run the existing release workflow for a release that contains the post-0.8.3 public serving, member, billing, model-directory, container, and qualification work. This milestone stops before tag creation and publication; it updates the version authority, candidate catalog entry, changelog, and version-coupled test/tool expectations, then proves every pre-tag validator passes.

## 2. Why this milestone is ready

This milestone is blocked until Deployment and Packaging M013 and M014 are closed, because the 0.9.0 release candidate must include the container image channel and the packaged public-surface qualification rather than cutting a candidate that leaves either planned delivery gap open. Its other dependencies already exist:

- `docs/releasing.md` defines the candidate-tag contract: the catalog entry is staged with era `rust`, `public_release_status: unavailable`, `pypi_presence: false`, deterministic wheel filenames, an all-zero `source_commit` placeholder, and no claimed published hashes; the post-publication follow-up flips to published and records real tag/source/hashes.
- `scripts/validate_release_identity.py`, `scripts/check_release_catalog.py`, `scripts/validate_release_docs.py`, `scripts/validate_release_workflow.py`, and `scripts/validate_runtime_package_boundary.py` already define and check the release identity contract.
- The next version is already named in shipped retirement notices: `rust/src/config.rs` declares retired keys tolerated through `0.9.0` and rejected from `0.9.1`; docs repeating those notices state the same. If the maintainer selects a different release version, stop and report before editing; do not guess a version.
- No runtime behavior or dependency version changes are required for the bump. The embedded catalog and tests contain version assumptions that this milestone must make authority-derived where they are not fixture data.

## 3. Current implementation evidence

At baseline:

- `rust/Cargo.toml` declares `eggpool` version `0.8.3`; `rust/Cargo.lock` contains the root `eggpool` package at `0.8.3`.
- `rust/assets/catalog/installable-releases.json` has `publication_status: published`, `native_release_version: 0.8.3`, `native_release_tag: v0.8.3`, `native_release_source_commit: 04a5902658cb9f1795ec280907cfe4ab6254246b`, `rust_cargo_version: 0.8.3`, 60 releases ending in 0.8.3, and `official_inventory.latest_stable_version: 0.8.3`. `version_authority.native_release_version` is the version authority consumed by the release scripts and workflows.
- `CHANGELOG.md` has a large `## [Unreleased]` section; the next release heading required by `scripts/validate_release_docs.py` is `## [0.9.0]`.
- `docs/releasing.md` states that changes developed after `0.8.3` are unreleased until a new native release is qualified and published, that the immutable 0.8.3 artifacts must not be relabelled or replaced, and that release cuts update Cargo, the catalog candidate authority, and the changelog together before building/qualifying every target and smoke-testing new API surfaces.
- `packaging/release/release-manifest.json` is the published 0.8.3 manifest. For a candidate release, `scripts/validate_release_docs.py` explicitly expects the staged manifest to stay at the latest stable release (`0.8.3`); the new manifest is written only after publication from the exact published bytes.
- Version-coupled assumptions that should not stay literal across releases include:
  - `rust/src/operations/catalog.rs:245` asserts the embedded latest release is `0.8.3`;
  - `scripts/qualify_quick_installer.py::_release_manifest_case` asserts raw filenames at `0.8.3` instead of deriving them from manifest `release_version`;
  - `scripts/qualify_release_wheel.py` defaults `--version` to stale `0.8.0` (M014 may remove it; if M014 does not, this milestone must);
  - `tests/tooling/test_release_packaging.py`, `tests/tooling/test_release_supply_chain.py`, `tests/tooling/test_release_artifacts.py`, `tests/tooling/test_release_docs.py`, `tests/tooling/test_runtime_package_boundary.py`, and `tests/tooling/test_connect_release.py` mix fixture versions with current-authority assertions. Fixture versions stay as fixtures; assertions about the current authority must derive from the catalog/Cargo version rather than a hardcoded release.
- `rust/src/operations/update.rs` has `NATIVE_RELEASE_VERSION = "0.8.3"` used as the minimum floor for `Latest` update acceptance. It is not the current release authority; do not blindly bump it to 0.9.0. If its role is ambiguous, add a comment/test proving it remains the native-era floor rather than changing update behavior.
- `rust/src/operations/catalog.rs` requires the embedded catalog's latest non-yanked, non-unavailable Rust entry to equal `version_authority.native_release_version`. Validate the candidate catalog with both the Python validators and `cargo test` so the runtime and tooling agree.

## 4. Invariants that must not regress

- **Existing immutable history.** Do not modify any existing catalog release entry, wheel hash, source commit, tag, `packaging/release/release-manifest.json` published 0.8.3 bytes, or existing historical documentation that accurately describes 0.8.3. The candidate is additive.
- **No false publication claim.** At candidate time `publication_status` is `candidate`, `native_release_source_commit` is null/unset, the 0.9.0 release entry has `source_commit` all zeroes as required by the contract, `public_release_status` is `unavailable`, `pypi_presence` is false, and no real wheel hash is claimed. The release manifest stays at the latest published version (`0.8.3`) until the post-publication follow-up.
- **One version authority.** Cargo, the catalog native version/tag/Cargo mirror, and the candidate release entry agree on `0.9.0`; release workflows derive the version and carry no literal. Do not introduce a second version file or script constant.
- **No tag/publication in this milestone.** No `git tag`, tag push, GitHub release, PyPI upload, crates.io publish, or registry image publication is part of this plan. The maintainer owns the tag and publication run after closure.
- **No runtime behavior change.** No Rust logic, migrations, config semantics, routes, dependencies, or tests' behavioral expectations change except version-derived test assertions and the candidate catalog embedded data. If a change to `update.rs` logic is proposed, stop for review rather than altering update semantics.
- **Release docs remain truthful.** Current published release wording stays 0.8.3 until the post-publication follow-up; do not tell users to update to an unpublished version in user-facing examples. `docs/releasing.md` may state the candidate version explicitly without claiming publication.
- **Compatibility floor.** `db_config_compatibility` for the candidate accurately describes the schema/config contract (the existing native compat string, e.g. `schema54`, only if still the documented current value; do not invent a new compatibility label or claim PostgreSQL migration support that does not exist).
- **Guards stay enforced.** Existing release validators, workflow pin/permission guards, tooling tests, and serial Rust tests must pass against the candidate; never weaken a guard, silence a test, or add an ignore to make the bump pass.

## 5. Scope

### In scope

- Confirm the release version is `0.9.0` against the repository's own release authority and retirement notices; stop if a maintainer decision names another version.
- Bump `rust/Cargo.toml` package version to `0.9.0` and update the root `eggpool` package version in `rust/Cargo.lock` so a locked Cargo command accepts the workspace.
- Update `rust/assets/catalog/installable-releases.json`: switch `version_authority` to the documented candidate state for `0.9.0`, add the additive 0.9.0 release entry in the exact schema accepted by `scripts/check_release_catalog.py` (era rust, `source_tag: v0.9.0`, all-zero placeholder source commit, `public_release_status: unavailable`, `pypi_presence: false`, supported target classes/wheels consistent with the release contract, no claimed real hashes), keep `latest_stable_version: 0.8.3` and update the inventory counts only in the way the validator and contract require. Do not alter any existing release entry. If the validator and `docs/releasing.md` disagree about candidate inventory counts, resolve the contract by fixing the validator/test and documenting it; do not invent a false published hash/count.
- Move the `CHANGELOG.md` `Unreleased` content under `## [0.9.0]` with candidate-release wording accepted by `scripts/validate_release_docs.py` (the validator rejects candidate wording once the entry is published; leave an empty `Unreleased` section if the repository convention requires it), preserving all entries and not adding false release dates or published claims.
- Update `docs/releasing.md` only where needed to describe the candidate cut (candidate version and what stays at 0.8.3 until publication); run `scripts/validate_release_docs.py`.
- Update current-authority test/script assumptions listed in §3 so a later post-publication bump does not fail on hardcoded 0.8.3: derive expected raw/manifest filenames from manifest `release_version`, derive catalog/Cargo current-version assertions from the authority, and update `rust/src/operations/catalog.rs` to assert against `env!("CARGO_PKG_VERSION")` or the embedded authority rather than a literal, while keeping fixture-only historical values intact. Update `scripts/qualify_release_wheel.py` only if M014 left its stale default.
- Add or adjust tests that prove the candidate catalog entry, Cargo version, changelog heading, manifest staging rule, and release identity agree.
- Run all release checks, the full tooling suite, and the focused/full Rust checks needed for a Cargo version change; record the exact results.

### Explicitly out of scope

- Creating the `v0.9.0` tag, pushing it, running the production release workflow, publishing to PyPI/GitHub/crates.io/GHCR, or updating `packaging/release/release-manifest.json` to 0.9.0 with real hashes (post-publication follow-up).
- Changing any runtime behavior, feature flag, config schema, migration, route, API shape, capacity posture, or dependency version.
- Rewriting old release entries, historical changelog sections, historical manifest, or closure records.
- Changing the version of independent library crates (`eggpool-wire`, `eggpool-model-routing`, `eggpool-client-config`, `eggpool-provider-profile`) or `eggpool-connect` unless a current guard proves the release identity contract requires it; their existing versions are independent.
- Backfilling container images for older releases or changing supported targets.

## 6. Required production changes

1. **Version authority.** Update `rust/Cargo.toml` to `version = "0.9.0"`. Update the root package version in `rust/Cargo.lock` to 0.9.0 using the narrowly scoped Cargo mechanism (for example `cargo check --manifest-path rust/Cargo.toml --locked` after the manifest update if Cargo refreshes the root package, or a one-package lock edit if required); confirm no dependency package moves in the lock diff. Do not run an unrestricted `cargo update`.
2. **Candidate catalog.** Follow `docs/releasing.md` and `scripts/check_release_catalog.py`'s accepted schema exactly. The candidate must preserve all existing published entries and hashes. Validate the runtime embedded catalog too, because `rust/src/operations/catalog.rs` parses the catalog and has its own latest-release invariant.
3. **Changelog.** Keep all existing `[Unreleased]` entries and produce the new `## [0.9.0]` section with candidate wording accepted by `scripts/validate_release_docs.py`. Do not change historical release sections. If the validator rejects candidate wording or requires a date, use the repository's candidate convention; never fabricate a publication date.
4. **Authority-derived tests and fixture fixes.** Audit the version-coupled places in §3. Convert current-release assertions to derive from the release authority/manifest; leave historical fixtures (for example `operations_o008` fixtures using v0.8.3 and `test_connect_release.py` fixture payloads) alone unless they assert the current release. Add regression tests showing a hypothetical next version does not require editing a literal in those current-version assertions where practical.
5. **Documentation.** Update only candidate/release documentation needed; keep user install examples for the currently published release unless the docs validator requires a change. Run `scripts/validate_release_docs.py`, `scripts/validate_release_identity.py` (without `--tag`), all release catalog/catalog-consistency checks, and workflow validators.
6. **Planning records.** Update roadmap and registry entries for M015 and record closure evidence. Do not modify accepted ADRs or closed records.

## 7. Ordered work packages

### Work package A — Confirm the candidate version and catalog contract

Intent: establish `0.9.0` as the repository's next version and read the exact candidate-entry contract before editing.

Required changes: verify the retirement notices and current authorities still name 0.9.0/0.9.1; inspect `scripts/check_release_catalog.py`, `scripts/validate_release_docs.py`, `scripts/validate_release_identity.py`, and `docs/releasing.md` for the exact candidate fields/counts and manifest-staging rule. If any source names a different next version, stop and report.

Acceptance evidence: short written determination naming the version and the validators consulted; no files edited if version conflicts.

### Work package B — Update the version, candidate catalog, lockfile, and changelog

Intent: make the repository a valid 0.9.0 candidate without claiming publication.

Required changes: bump Cargo root version and lock entry; update catalog authority/candidate release entry and inventory according to contract; move Unreleased content to `[0.9.0]` candidate heading; leave the 0.8.3 manifest unchanged.

Acceptance evidence: `uv run python scripts/check_release_catalog.py`, `uv run python scripts/validate_release_identity.py`, `uv run python scripts/validate_release_docs.py`, and `uv run python scripts/validate_runtime_package_boundary.py` pass; `git diff rust/assets/catalog/installable-releases.json` shows only the new candidate/authority/inventory changes and no existing entry mutation; Cargo lock diff shows only the root package version.

### Work package C — Remove version literals from current-release assertions

Intent: keep the release guard honest across this cut and the post-publication follow-up.

Required changes: update `rust/src/operations/catalog.rs` current-version assertion; update Python current-version assertions to derive from catalog/manifest; update `scripts/qualify_quick_installer.py::_release_manifest_case` to derive its expected raw filenames from the loaded manifest; ensure M014 removed the stale qualifier default. Keep historical fixture versions unchanged.

Acceptance evidence: focused release tooling tests pass; the embedded catalog Rust test passes; a grep/guard review shows no remaining current-release literal in the named assertions (historical fixture literals explicitly named as intentional).

### Work package D — Run full pre-tag verification and record candidate state

Intent: prove the candidate is ready for a maintainer-created tag without performing the tag.

Required changes: run §11 commands; write closure evidence naming exact results and any not-run host-specific commands (for example no live tag build). Update roadmap/registry status and hand off the post-tag publication follow-up steps.

Acceptance evidence: all §11 commands pass with actual output recorded; no tag, release, upload, or registry publication occurred; closure record states the candidate identity and the post-publication checklist remains for the release owner.

## 8. Failure, cancellation, restart, contention semantics

- This milestone is metadata/tests only and has no server, database, or runtime concurrency state. Cargo commands must use the existing lock (`--locked`) so a failed version edit cannot silently re-resolve dependencies.
- If any validator rejects the candidate because of a contract contradiction (for example inventory counts versus candidate availability), stop and report the contradiction with the exact validator message; do not invent hashes, flip publication status early, or mutate historical entries. A tiny validator/test correction is allowed only when it matches the documented candidate rule; an unclear contract is a stop condition.
- The concurrent release/rehearsal concern is ownership: do not run the production tag workflow or publish; M015 leaves the tag to the release owner, and the release workflow's concurrency group controls the later run.
- A failed check leaves the working tree uncommitted and reported. Do not amend/rewrite existing commits or tags.

## 9. Compatibility and migration

No runtime configuration, database, or API migration. Existing installations continue to update through the release catalog/update contract; the candidate's identity is additive until publication. The published 0.8.3 artifact manifest remains the staging baseline for `validate_release_docs.py`; after publication the separate follow-up flips the catalog to `published`, records the real tag source commit and wheel hashes, updates the manifest to 0.9.0 via the post-publication procedure, and updates current-release docs/tests accordingly. The update path's `NATIVE_RELEASE_VERSION` floor remains compatible; do not change update behavior. Independent crate versions stay unchanged.

## 10. Required tests

- `scripts/check_release_catalog.py` on the candidate catalog; add/update focused tests in `tests/tooling/test_release_catalog.py` for candidate fields, additive history, and invalid candidate claims (published status, non-placeholder commit, real hash claims).
- `scripts/validate_release_docs.py` and `tests/tooling/test_release_docs.py` for the candidate changelog/catalog/manifest staging relationship.
- `scripts/validate_release_identity.py` pre-tag and tests in `tests/tooling/test_release_supply_chain.py` / `test_release_workflow_versions.py` for version authority agreement and no workflow version literals.
- Current-release-filename/authority assertions in `scripts/qualify_quick_installer.py` and its tests; update tests only where they currently pin the current release literal rather than a historical fixture.
- Rust `operations::catalog` embedded-catalog test and `operations` focused tests for update/catalog behavior; run the focused serial target(s) plus full serial workspace and no-default checks because Cargo metadata changed and the embedded catalog is compiled in.
- No schema/database tests are expected to change; if any migration or DB file changes unexpectedly, stop and report scope expansion.

## 11. Required verification commands

```bash
cd /Users/davidbowman/projects/gorouter/.worktrees/feat-auto-20261227-6c81a78f
uv run python scripts/check_release_catalog.py
uv run python scripts/validate_release_identity.py
uv run python scripts/validate_release_workflow.py .github/workflows/release.yml .github/workflows/qualification-release-artifacts.yml .github/workflows/qualification-public-release.yml
uv run python scripts/validate_release_docs.py
uv run python scripts/validate_runtime_package_boundary.py
uv run pytest tests/tooling/test_release_catalog.py tests/tooling/test_release_docs.py tests/tooling/test_release_packaging.py tests/tooling/test_release_supply_chain.py tests/tooling/test_release_workflow_versions.py -q --tb=short
uv run pytest tests/tooling/ -q --tb=short
uv run ruff format --check scripts/ tests/tooling/
uv run ruff check scripts/ tests/tooling/
uv run pyright scripts/
cargo fmt --manifest-path rust/Cargo.toml --all -- --check
cargo clippy --manifest-path rust/Cargo.toml --workspace --all-targets -- -D warnings
cargo test --manifest-path rust/Cargo.toml --workspace --all-targets -- --test-threads=1
cargo check --manifest-path rust/Cargo.toml --workspace --all-targets --no-default-features
cargo clippy --manifest-path rust/Cargo.toml --workspace --all-targets --no-default-features -- -D warnings
/usr/bin/git diff --check
```

Run long Rust verification serially in the background if needed; never claim a command that was not run. A tag-specific `validate_release_identity.py --tag v0.9.0` is intentionally not run before the maintainer creates the tag; the workflow does that at tag time. Do not run the production release workflow.

## 12. Documentation updates

- `CHANGELOG.md`: candidate `[0.9.0]` section, preserving all Unreleased entries and historical sections.
- `rust/assets/catalog/installable-releases.json`: candidate authority/release entry per contract (data, not documentation).
- `docs/releasing.md`: current published vs candidate wording only if required; keep the existing candidate/release procedure and post-publication follow-up accurate.
- `plans/subsystems/deployment-packaging-roadmap.md` and `plans/registry.md`: record M015 blocked status now, then ready/closing/implemented and closure evidence as the workflow advances; do not add it to the ready list before M013/M014 close.

## 13. Acceptance criteria

- `rust/Cargo.toml`, `rust/Cargo.lock`, the catalog candidate authority/entry, and the changelog agree on `0.9.0`; the candidate entry has the exact contract fields, all-zero source commit placeholder, `unavailable`/no-PyPI status, deterministic wheel names, and no fabricated hash.
- No existing release entry, historical hash, published manifest, or tag is changed; `packaging/release/release-manifest.json` still states 0.8.3 while the candidate is staged.
- All §11 release validators and focused tests pass; full tooling and serial Rust/default/no-default checks pass; no guard is weakened.
- Current-release assertions/tests no longer hardcode 0.8.3 where they mean the current authority; historical fixtures remain unchanged.
- No tag, push, upload, registry publish, or production workflow run occurs in this milestone; closure states the candidate is ready for the maintainer and lists the separate post-publication follow-up.

## 14. Stop conditions

Stop and report rather than improvise if:

- the repository's evidence no longer points to `0.9.0` as the next version or a maintainer selects another version;
- the documented candidate contract and a validator contradict each other on publication status, source_commit sentinel, inventory counts, manifest staging, or changelog wording;
- the candidate catalog breaks the embedded runtime catalog invariant or requires runtime behavior changes beyond version-derived tests;
- a release workflow literal/version guard cannot pass without weakening it;
- `Cargo.lock` would move any dependency package, or a locked check proposes unrelated resolution changes;
- a required test fails due to a real runtime/public-surface regression rather than metadata; stop and register/report the defect instead of masking it;
- the work would require creating a tag, publishing artifacts, or changing historical release data.

## 15. Closure evidence required

- Exact changed paths and the candidate version confirmation.
- The complete diff classification: version/Cargo lock, additive catalog candidate, changelog, current-authority test/script updates, planning status; explicit statement that no existing release entry/hash/manifest changed.
- Actual outputs of all §11 commands, including any skipped host-specific commands; do not claim a tag build or publication.
- The post-publication follow-up checklist handed to the release owner: create immutable `v0.9.0` tag on the candidate commit, run production release workflow, verify public assets/wheels/image digest, flip catalog to published with real source commit and hashes, update manifest to 0.9.0 via the documented procedure, update current published-release wording/tests, and re-run validators/verifier. The release owner performs this after M015 closure; this milestone does not.

## 16. Handoff notes

- This plan is intentionally blocked on Deployment and Packaging M013 and M014 close. Do not start the version bump before both are implemented and their dependencies/gates are in place.
- `rust/src/operations/update.rs`'s `NATIVE_RELEASE_VERSION` is the native-era floor, not the current release authority; do not blindly update it.
- `packaging/release/release-manifest.json` is intentionally 0.8.3 during candidate staging; `validate_release_docs.py` enforces that. The post-publication follow-up changes it only with real published bytes/hashes.
- Keep `rust/src/config.rs`'s `0.9.0` tolerance / `0.9.1` removal constants aligned with docs; do not alter them as part of a release bump.
- Do not run `cargo update`, `git tag`, `git push`, or the release workflow in this milestone. Preserve any user changes in the working tree; this plan assumes a clean baseline.
- Release artifact signing remains `security-hardening` M006 and is not implied by the candidate or its image digest.
