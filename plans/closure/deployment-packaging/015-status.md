# Deployment and Packaging Milestone M015 — Closure Status

Status: closed

Source implementation plan:

- `plans/implementation/deployment-packaging/015-native-0-9-0-release-candidate-preparation.md`

Source subsystem roadmap:

- `plans/subsystems/deployment-packaging-roadmap.md#12-milestone-status`

Repository baseline reviewed: `107735971e187fa00ab4cbba945c70277fe14cd4`.

Implementation commits or pull requests:

- Uncommitted working tree on baseline `107735971e187fa00ab4cbba945c70277fe14cd4` — native `0.9.0` release-candidate metadata, additive catalog candidate, changelog candidate section, version-derived test/tool updates, and release verification. No tag, push, upload, registry publication, or production release workflow run was performed.

## 1. Executive finding

The repository is staged as a truthful `0.9.0` native release candidate. `rust/Cargo.toml`, the root `eggpool` package entry in `rust/Cargo.lock`, the catalog version authority and additive candidate entry, and the `CHANGELOG.md` candidate heading all agree on `0.9.0`, while `packaging/release/release-manifest.json` intentionally remains the published `0.8.3` manifest. The candidate catalog entry uses the required all-zero source-commit placeholder, `unavailable` status, no PyPI artifacts, deterministic wheel names, and no fabricated hashes; all existing release entries and hashes are unchanged. Version-coupled release tooling and Rust tests now derive the current release version from the release authority instead of hard-coding `0.8.3`, and two test-only metadata failures found during the full Rust suite (runtime asset catalog hash and the update-checker next-version fixture) were corrected and verified. All pre-tag validators, the full tooling suite, strict lint/type checks, and the full default/no-default Rust verification matrix pass. The milestone stops before tag creation and publication; the release owner receives the post-publication checklist in section 11.

## 2. Requirement-to-evidence matrix

| Requirement | Evidence | Result | Notes |
|---|---|---|---|
| `rust/Cargo.toml`, `rust/Cargo.lock`, catalog version authority/entry, and changelog agree on `0.9.0` | §4 validators; `git diff` inspection; `tests/tooling/test_release_catalog.py`, `tests/tooling/test_release_packaging.py`, `tests/tooling/test_release_supply_chain.py`, `tests/tooling/test_release_docs.py` | pass | Cargo and lock root package are `0.9.0`; catalog authority is candidate `0.9.0`; changelog is `## [0.9.0] - Unreleased (release candidate)` with no false date or publication claim. |
| Candidate catalog entry is additive, has the all-zero source-commit placeholder, `unavailable`/no-PyPI status, deterministic wheel names, and no fabricated hash | `rust/assets/catalog/installable-releases.json`; `scripts/check_release_catalog.py`; `tests/tooling/test_release_catalog.py` (including candidate mutation tests) | pass | Validator reports 61 releases, native release `0.9.0` candidate, 8 rollback-compatible. Candidate has `source_commit` of 40 zeroes, `public_release_status: unavailable`, `pypi_presence: false`, empty `pypi_files`, `yanked: false`, `unavailable: true`, and the three deterministic wheel names. |
| Existing release entries, published hashes, tags, and the `0.8.3` release manifest remain unchanged | `git diff -- rust/assets/catalog/installable-releases.json`; repository status; validator and full tooling results in §4 | pass | Catalog diff is limited to the candidate authority/status/inventory additions and the appended 0.9.0 entry; the existing 0.8.3 entry content is unchanged. `packaging/release/release-manifest.json` is not modified and still describes the published `0.8.3` release. |
| Changelog candidate wording preserves all Unreleased entries and historical sections | `CHANGELOG.md`; `scripts/validate_release_docs.py`; `tests/tooling/test_release_docs.py` | pass | `[Unreleased]` contains only `_No unreleased changes yet._`; the previous entries move under `## [0.9.0] - Unreleased (release candidate)` with a candidate-only sentence; historical sections are untouched. |
| Current-release assertions and fixtures derive from the release authority instead of hard-coded `0.8.3`; fixture-only historical versions remain | `rust/src/operations/catalog.rs`; `rust/tests/operations_o008.rs`; `scripts/check_release_catalog.py`; `scripts/qualify_quick_installer.py`; updated files under `tests/tooling/`; §4 | pass | Catalog Rust test uses `env!("CARGO_PKG_VERSION")`; update-checker test derives the next patch from the current package version; quick-installer manifest case derives raw names from the loaded manifest; connect/artifacts/authority tests derive current version. Historical `0.8.3` fixture values remain where they are fixture data. |
| Embedded catalog and runtime asset lock agree with the candidate data | `rust/assets/runtime-manifest.json`; `cargo test --test build_manifest`; full serial workspace suite in §4 | pass | Release-catalog asset SHA-256 updated to `33a647e96cc2228b03420cba9ec31c702507916114971e5df373856e64e37ef6`; `build_manifest` reports 4 passed, including `rust_owned_runtime_assets_are_complete_and_hash_locked`; embedded catalog test passes. |
| No tag, push, upload, registry publication, or production workflow run occurs in M015 | Repository status and command history; §4 | pass | No `git tag`, push, upload, registry publish, or production release workflow was run. The working tree remains uncommitted for review; M013 registry/container evidence condition remains separate. |
| Required pre-tag validators, full tooling suite, lint/type checks, Rust default/no-default matrix, and whitespace check pass | §4 | pass | All named commands exited 0; Rust default suite reports 2,467 passed, 0 failed, 72 ignored; no-default check and Clippy pass. |
| Post-publication follow-up is handed to the release owner | Section 11 checklist | pass | Checklist names tag creation, production workflow, asset verification, catalog publication flip, manifest update, current-release wording/tests, and validator rerun. |

## 3. Production implementation evidence

The candidate preparation changes are release metadata, release tooling, tests, documentation, and planning records only:

- `rust/Cargo.toml` changes the `eggpool` package version from `0.8.3` to `0.9.0`.
- `rust/Cargo.lock` changes only the root `eggpool` package version from `0.8.3` to `0.9.0`; no dependency package entry moves.
- `rust/assets/catalog/installable-releases.json` updates the catalog status sentence, switches `version_authority` to `publication_status: candidate`, `native_release_version: 0.9.0`, `native_release_tag: v0.9.0`, `native_release_source_commit: null`, and `rust_cargo_version: 0.9.0`; updates inventory stable counts to 61 while keeping `latest_stable_version: 0.8.3`; and appends the single 0.9.0 release entry in the accepted contract schema with all-zero `source_commit`, `public_release_status: unavailable`, `pypi_presence: false`, empty `pypi_files`, `supported_target_classes` and deterministic `supported_wheels` for the three targets, `yanked: false`, `unavailable: true`, and the candidate reason. Existing release entries retain their existing data and hashes.
- `rust/assets/runtime-manifest.json` updates the `release-catalog` asset SHA-256 to `33a647e96cc2228b03420cba9ec31c702507916114971e5df373856e64e37ef6` for the changed catalog file; no other runtime asset hash changes.
- `rust/src/operations/catalog.rs` changes only the test assertion from the literal `0.8.3` to `env!("CARGO_PKG_VERSION")`; embedded catalog runtime parsing and release selection behavior are unchanged.
- `rust/tests/operations_o008.rs` adds a test-only `next_patch_version()` helper derived from `env!("CARGO_PKG_VERSION")` for the update-checker fixture and assertion, while historical `v0.8.3` metadata fixtures remain unchanged. This corrects the current-release coupling exposed by the `0.9.0` bump without changing update behavior or the `update.rs::NATIVE_RELEASE_VERSION` floor.
- `CHANGELOG.md` adds `_No unreleased changes yet._` under `[Unreleased]` and creates `## [0.9.0] - Unreleased (release candidate)` with the candidate-only sentence, preserving all previous Unreleased entries and historical sections.
- `scripts/check_release_catalog.py` understands and validates the candidate authority/entry contract; `scripts/qualify_quick_installer.py` derives expected raw filenames from the loaded manifest; `scripts/validate_release_docs.py` accepts the candidate changelog/status wording while the manifest remains `0.8.3`.
- `scripts/qualify_release_wheel.py` requires the explicit release version (no stale default) as prepared with M014; the workflow and validator pass derived versions.
- Current-authority test updates: `tests/tooling/test_release_catalog.py`, `tests/tooling/test_release_docs.py`, `tests/tooling/test_release_packaging.py`, `tests/tooling/test_release_supply_chain.py`, `tests/tooling/test_runtime_package_boundary.py`, `tests/tooling/test_connect_release.py`, and `tests/tooling/test_release_artifacts.py` derive current release values from the catalog/manifest authority while retaining fixture-only historical values.
- `docs/releasing.md` updates the pre-tag wording to identify `0.9.0` as the staged candidate and `0.8.3` as the current published release, and retains the manifest-at-0.8.3 staging rule. No installation example or published-release claim was advanced to `0.9.0`.
- `packaging/release/release-manifest.json`, existing catalog release entries, existing wheel hashes, and historical release documentation remain unchanged at the published `0.8.3` state.
- No dependency version, feature flag, runtime logic, migration, configuration key, route, API shape, capacity posture, or independent library crate version changed.

Planning records updated: `plans/registry.md` moves M015 from blocked to recently closed, updates the Deployment and Packaging subsystem summary, and adds the M013–M015 closure audit; `plans/subsystems/deployment-packaging-roadmap.md` records M015 as closed in section 12 with this closure record and the post-publication tag/publication note; `plans/implementation/deployment-packaging/015-native-0-9-0-release-candidate-preparation.md` status is `implemented`; this closure record.

## 4. Verification executed

### Commands run

```bash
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

### Results

- `check_release_catalog.py`: `release catalog valid: 61 releases; native release 0.9.0 candidate; 8 rollback-compatible` (exit 0).
- `validate_release_identity.py`: `{"source_commit": "107735971e187fa00ab4cbba945c70277fe14cd4", "status": "pass", "version": "0.9.0"}` (exit 0).
- `validate_release_workflow.py`: release contract passed with 65 actions and 16 jobs, container platforms `linux/amd64` and `linux/arm64`, pinned base digest, and both qualification workflows passed (exit 0).
- `validate_release_docs.py`: `{"docs_checked": 7, "production_release": "guarded until publication", "python_reference": "historical external artifacts", "status": "pass", "targets": ["linux-aarch64", "linux-x86_64", "macos-arm64"], "version": "0.9.0"}` (exit 0).
- `validate_runtime_package_boundary.py`: `{"current_runtime": "rust", "historical_python_version": "0.7.4", "native_release_version": "0.9.0", "publication_manifest": "packaging/pypi/pyproject.toml", "status": "pass"}` (exit 0).
- Focused release tooling suite (catalog, docs, packaging, supply-chain, workflow-version tests): 54 passed, 1 skipped. The skip is the artifact-level inspection in `test_release_packaging.py` (`run the release packaging build before artifact-level inspection`), which needs prebuilt release artifact output. Full tooling suite: 1008 passed, 1 skipped (the same artifact-level skip; confirmed by the final full-suite run).
- Ruff format check: 131 files already formatted; Ruff check: `All checks passed!`; Pyright: `0 errors, 0 warnings, 0 informations`; `/usr/bin/git diff --check`: exit 0.
- `cargo fmt --manifest-path rust/Cargo.toml --all -- --check`: exit 0.
- Default Clippy (`--workspace --all-targets -- -D warnings`): exit 0.
- `cargo check --workspace --all-targets --no-default-features`: exit 0; no-default Clippy with `-D warnings`: exit 0.
- Full default serial workspace suite (`cargo test --workspace --all-targets -- --test-threads=1`): exit 0 (`=== ALL_OK ===`), 2,467 passed, 0 failed, 72 ignored across the retained log's test-result summaries. The earlier two runs stopped at `build_manifest` (stale runtime asset hash) and `operations_o008` (update-checker fixture hard-coded `v0.8.4`); both version-derived fixes are described in section 6 and were followed by this complete passing run.
- No `git tag`, push, PyPI/GitHub/crates.io upload, registry publication, or production release workflow run was performed. `packaging/release/release-manifest.json` remains at `0.8.3`.

## 5. Invariant review

- **Existing immutable history.** No existing catalog release entry, historical hash, tag, source commit, published `0.8.3` manifest byte, or historical documentation was changed; the candidate entry is additive and the catalog's 0.8.3 entry content is unchanged.
- **No false publication claim.** The candidate has `publication_status: candidate`, null authority source commit, all-zero entry source commit, `public_release_status: unavailable`, `pypi_presence: false`, empty `pypi_files`, and no fabricated hash. Changelog wording states no tag or artifact has been published.
- **One version authority.** Cargo, lock, catalog authority/entry, changelog, and the workflow/validator derived-version checks agree on `0.9.0`; no second version file or script constant was introduced. `packaging/release/release-manifest.json` remains the latest published `0.8.3` manifest as the staging rule requires.
- **No tag or publication.** No tag, push, GitHub release, PyPI upload, crates.io publish, or registry image publication occurred; the release owner performs those actions after closure.
- **No runtime behavior change.** Runtime logic, migrations, configuration semantics, routes, dependencies, and behavioral expectations are unchanged; the only Rust source edit is a test assertion, plus a test-only fixture helper and the runtime asset hash lock for the embedded catalog data.
- **Release docs remain truthful.** Current published-release wording stays `0.8.3`; `docs/releasing.md` states `0.9.0` is the staged candidate and `0.8.3` remains published; user-facing installation examples were not advanced to an unpublished version.
- **Compatibility floor.** The candidate catalog uses `db_config_compatibility: schema54` without inventing a new label; `rust/src/operations/update.rs::NATIVE_RELEASE_VERSION` remains `0.8.3` untouched as the native-era floor.
- **Guards stay enforced.** All release validators, workflow/version guards, full tooling tests, and default/no-default Rust checks pass; no guard was weakened, silenced, or given an ignore.

## 6. Failure and recovery review

The first full serial Rust test run exposed two test-only release-metadata couplings caused by moving the candidate to `0.9.0`. `tests/build_manifest.rs` observed that `rust/assets/runtime-manifest.json` still pinned the old catalog SHA-256; updating the release-catalog asset hash to `33a647e96cc2228b03420cba9ec31c702507916114971e5df373856e64e37ef6` made all four `build_manifest` tests pass. The next complete run stopped at `operations_o008.rs::checker_is_check_only_bounded_and_retains_latest_on_failure` because its fake update release was hard-coded to `v0.8.4`, which is older than the new `0.9.0` current package version; the test now derives the next patch version from `CARGO_PKG_VERSION` and asserts the derived value. Both failures were metadata/test-assumption defects rather than runtime or public-surface regressions, were fixed before closure, and were followed by the complete passing default serial workspace run. The earlier Python test fixture mismatches (hard-coded `0.8.3` in `test_connect_release.py` and `test_release_artifacts.py`, plus the stale 13-job workflow assertion) were likewise corrected to derive the current release version and expected 16-job container-inclusive workflow. No unresolved failure remains. Cargo commands used the existing lock and no unrestricted `cargo update` was run; the lock diff moves only the root package version.

## 7. Migration and compatibility review

This milestone changes release metadata and validation, not runtime configuration, database schema, migrations, or API behavior. Existing installations continue to resolve the catalog/update contract; the candidate identity is additive until publication and the published `0.8.3` catalog entry and manifest remain available for rollback and staging checks. The update path's native-era floor remains unchanged, and independent crate versions (`eggpool-wire`, `eggpool-model-routing`, `eggpool-client-config`, `eggpool-provider-profile`, and `eggpool-connect`) are untouched. The post-publication follow-up is intentionally separate: flipping the candidate to published requires a real tag source commit and real artifact hashes, updating the manifest to `0.9.0` via the documented procedure, and updating current-published-release wording/tests only after publication. No historical asset or closure record is rewritten, and the future tag must be immutable.

## 8. Security review

The milestone introduces no secrets, credentials, or runtime auth changes. The candidate metadata is secret-free and makes no false integrity claim: source commit is the required all-zero placeholder, no artifact hash is claimed, and the candidate is marked unavailable until publication. The catalog asset hash in the runtime manifest is pinned and verified by `build_manifest`. Release validators retain immutable action pins, least-privilege permissions, and the separation of publication authority. Release artifact signing remains `security-hardening M006`; neither the candidate metadata nor a future image digest is described as a signature. No tag or publication credential or long-lived secret is introduced.

## 9. Documentation and operations

`CHANGELOG.md` adds the candidate `0.9.0` heading while preserving all Unreleased entries and historical sections. `docs/releasing.md` states the candidate/published distinction, the manifest staging rule, the container release contract, and the packaged public-surface qualification; `scripts/validate_release_docs.py` passes with `docs_checked: 7` and `version: 0.9.0`. No operator CLI command, configuration leaf, diagnostic, or runtime operation changed. The release owner's operational handoff is the section 11 checklist, to be executed after M015 closure and after the working-tree change set is committed.

## 10. Unresolved findings

| Severity | Finding | Impact | Required action |
|---|---|---|---|
| low | Candidate metadata is staged at `0.9.0` while the published manifest and current published release remain `0.8.3`, and the catalog authority is `candidate` | Users remain on the published `0.8.3` release until the release owner completes publication; this is intentional staging and not a release defect. | Complete the post-publication checklist in section 11 after creating the immutable `v0.9.0` tag and running the production workflow. |
| low | The production tag workflow was not run during M015 because no tag, push, or publication was permitted in this milestone | Hosted Linux wheel/container build qualification and final published asset verification remain release-owner actions; no live `0.9.0` release artifact is claimed yet. | Create the immutable `v0.9.0` tag on the candidate commit, run the production release workflow, verify all published assets and digests, and rerun the post-publication validators as listed in section 11. |

## 11. Roadmap disposition

Milestone closed. The `0.9.0` candidate is ready for the release owner: version authority, additive candidate catalog entry, changelog, current-release-derived tooling/tests, docs, and all pre-tag verification are complete, and all guards remain enforced. The release owner performs the following post-publication checklist after this milestone closes and after the working-tree change set is committed:

1. Create the immutable `v0.9.0` tag on the candidate commit and push the exact tag; do not move or replace the tag.
2. Run the production release workflow and verify that it derives `0.9.0`, builds and qualifies all wheel/raw/connect artifacts plus the `linux/amd64` and `linux/arm64` container images, records image digests and qualification results, publishes the GitHub release and PyPI artifacts, and refuses any pre-existing exact version tag.
3. Run the post-publication verifier and confirm published wheel/raw/connect bytes, hashes, source commit, release tags, and container digests agree with the release manifest and catalog contract.
4. Flip `rust/assets/catalog/installable-releases.json` from candidate to published for `0.9.0` with the real tag source commit and real published wheel hashes; update the inventory fields as the contract requires while preserving all earlier entries and hashes.
5. Update `packaging/release/release-manifest.json` to `0.9.0` only through the documented post-publication procedure using the exact published bytes and hashes; then update current published-release wording and current-authority tests from `0.8.3` to `0.9.0` where they mean the current release.
6. Re-run all release validators (catalog, identity including the tag check, workflow, docs, runtime package boundary), focused and full tooling tests, and required Rust checks; record the published-release verification evidence and close the candidate follow-up.

Deployment and Packaging M010 remains proposed and M011 remains blocked for independent reasons; Deployment and Packaging M013 remains conditionally closed on its hosted container-build evidence, which the first tag workflow run may also supply.

## 12. Registry updates

`plans/registry.md` removes M015 from the blocked table, records it in the recently-closed table with this evidence summary, updates the Deployment and Packaging subsystem summary, and carries the M013–M015 closure audit. `plans/subsystems/deployment-packaging-roadmap.md` records M015 as closed in section 12 with this closure record and the post-publication note. The implementation plan status is `implemented`. These updates are applied in the same uncommitted working-tree change set.
