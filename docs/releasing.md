# Current Rust release procedure

Current EggPool releases are built and published by the pinned
`.github/workflows/release.yml` workflow. The workflow is the production
authority; it consumes `packaging/pypi/pyproject.toml` and packages only the
Rust executable plus distribution metadata/assets.

## Release checks

Before creating a release tag:

~~~bash
uv run python scripts/check_release_catalog.py
uv run python scripts/validate_release_identity.py
uv run python scripts/validate_release_workflow.py \
  .github/workflows/release.yml \
  .github/workflows/qualification-release-artifacts.yml \
  .github/workflows/qualification-public-release.yml
uv run python scripts/validate_release_docs.py
uv run python scripts/validate_runtime_package_boundary.py
git diff --check
~~~

The checks must agree on the release catalog's native version (0.9.0 is the
staged release candidate; 0.8.3 is the current published release), Cargo
version, package metadata, supported targets, changelog heading, and source
commit. The staged candidate keeps `packaging/release/release-manifest.json`
at 0.8.3 until the tag workflow succeeds and the release owner records the
published bytes. The root `pyproject.toml` is tooling-only and
cannot be built or uploaded as an EggPool release. `Requires-Python >=3.11` on
the Rust wheel exists for package-manager compatibility when an operator
explicitly selects a historical Python target, not because the Rust process
imports or spawns Python.

The release workflow validator also runs on every push and pull request
through `.github/workflows/ci.yml`, so the release workflow contract is
checked in ordinary review and not only when a tag is about to publish. The
single-file invocation `scripts/validate_release_workflow.py
.github/workflows/release.yml` remains valid.

The release set is exactly:

- Linux x86_64 wheel/raw executable (`eggpool-<version>-linux-x86_64`);
- Linux aarch64 wheel/raw executable (`eggpool-<version>-linux-aarch64`);
- macOS arm64 wheel/raw executable (`eggpool-<version>-macos-aarch64`).

There is no Rust sdist, universal wheel, Windows proxy asset, or
source-build fallback. (Windows appears only as an `eggpool-connect` helper
asset below.)

The stable `SHA256SUMS` release asset is the shell-friendly discovery surface
for the binary-first quick installer. The installer selects exactly one raw
EggPool entry matching the detected target, derives the version from the
filename, and fetches the version-pinned asset after selection so a moving
`latest` pointer cannot mix releases. Wheel and `eggpool-connect` entries in
the sidecar are never accepted as proxy candidates.

## crates.io publication

The same version is published to crates.io for `cargo install eggpool`
(users need Rust 1.89 or newer; the installer script and PyPI wheels are
unchanged). Published crates, in dependency order:

- `eggpool-wire 0.1.1`, `eggpool-model-routing 0.1.0`,
  `eggpool-client-config 0.1.0` (neutral library crates);
- `eggpool-provider-profile 0.1.0` (secret-free provider-profile contract;
  depends on `eggpool-wire`);
- `eggpool 0.8.3` (the proxy binary; depends on the four libraries above).

```bash
cargo publish --manifest-path rust/crates/eggpool-wire/Cargo.toml
cargo publish --manifest-path rust/crates/eggpool-model-routing/Cargo.toml
cargo publish --manifest-path rust/crates/eggpool-client-config/Cargo.toml
cargo publish --manifest-path rust/crates/eggpool-provider-profile/Cargo.toml
cargo publish --manifest-path rust/Cargo.toml
```

The wire crate owns its data file (`rust/crates/eggpool-wire/assets/`)
so the published package is self-contained; `eggpool-connect` stays
unpublished (GitHub helper asset only). Crate versions are independent of
the proxy release version. Verify with `cargo search eggpool` (or
`cargo install eggpool --version <X.Y.Z> --dry-run`) after publishing.

## Derived release version

No release-related workflow carries a version literal. Every covered workflow
learns the release version from the repository's version authority:
`scripts/validate_release_identity.py` resolves the version from the release
catalog and cross-checks `rust/Cargo.toml`, and the workflow publishes the
result as a job output.

`release.yml` derives the version in its `validate-release` job and consumes
`needs.validate-release.outputs.version` in every artifact glob, every
validator argument, and every publication gate. The two qualification
workflows derive the version the same way in a `resolve-version` job and
consume `needs.resolve-version.outputs.version`. The public-release
qualification workflow additionally derives the historical Python rollback
version from the catalog's `version_authority.historical_python_project_version`,
so its dispatch inputs default to the repository's own versions instead of a
copied literal.

The derivation fails closed. A disagreement between the catalog and
`rust/Cargo.toml` fails the version-resolution job; a built artifact that
does not carry the derived version fails the wheel qualification and the
artifact globs. The release artifact naming, the manifest schema, the
packaging layout, and the publication gate are unchanged.

Changes developed after 0.8.3, including embeddings, are unreleased until a
new native release is qualified and published. The MCP gateway and hosted
tool runner from that window are withdrawn and are not release surfaces.
Do not relabel or replace the immutable 0.8.3 artifacts. At release cut, update `rust/Cargo.toml`, the catalog's candidate
version authority, and the changelog together; then build and qualify every
supported target and smoke-test the new API surfaces before publishing. The
release identity validator must pass against that candidate before a tag is
created.

## Qualification artifact retention

`artifacts/qualification/` holds retained closure evidence: the qualification
runs that back the plan closure records, and the committed tooling tests that
read them (`tests/tooling/test_persistence_m004_evidence.py` and
`tests/tooling/test_on_prem_mmc_tail_attribution.py`). The retained set is
tracked, so the ignore rule is narrowed to generated run output only:
`/artifacts/qualification/*` stays ignored except for the retained evidence
directories and files, which are re-included. No path in the repository is
simultaneously ignored and tracked, and the closure records that reference
the retained artifacts still resolve.

Fresh qualification output written by `scripts/qualification_*.py` still lands
in an ignored path and stays out of the repository unless an operator
deliberately retains it; `scripts/qualification_ordinary_server.py` is the
exception, because it writes into the retained
`artifacts/qualification/on-prem-concurrency-performance/ordinary-server/`
corpus by default. Retaining new evidence means adding it to the allow-list
in `.gitignore` and recording the closure reference that needs it.

## Desktop helper release assets (`eggpool-connect`)

The same release workflow additionally publishes the `eggpool-connect`
desktop configurator as GitHub release assets (never PyPI wheels):

- `eggpool-connect-<version>-linux-x86_64`;
- `eggpool-connect-<version>-linux-aarch64`;
- `eggpool-connect-<version>-macos-arm64`;
- `eggpool-connect-<version>-windows-x86_64.exe`;
- `eggpool-connect.sh` (POSIX bootstrap) and `eggpool-connect.ps1`
  (PowerShell bootstrap), both reviewed static files with no client
  mutation logic.

Helper identity is distinct from proxy identity: the release manifest keeps
the exact three proxy wheel/raw records under `artifacts` (kind
`eggpool`) and lists helper outputs separately under `connect_artifacts`
(kinds `eggpool-connect` / `connect-bootstrap`, each with version, target
class, filename, SHA-256, size, and executable expectation). Validators
check the proxy set independently, so helper additions cannot look like
extra server binaries. Helper executables are built with plain Cargo from
the same clean release commit (`scripts/build_connect_artifacts.py`),
aggregated into the exact release bundle without rebuilding, hashed into
the manifest (`--connect-artifact-dir`), and attached to the GitHub
release alongside `SHA256SUMS`. The post-publication verifier
(`scripts/verify_published_release.py`) checks helper digests the same way
it checks raw assets.

Publishing a Windows `eggpool-connect` binary does not imply Windows
proxy/server support. The proxy matrix above is unchanged; only the helper
(a small client-side configurator with no Axum/SQLite/Eggress/server
dependencies) ships for Windows desktops. `eggpool configremote` renders
bootstrap commands pinned to these immutable asset URLs; see
[Agent Configuration](agent-configuration.md).

## Staged rehearsal

Use release rehearsal's local wheelhouse/staged-index workflow before any public upload.
Staged commands must use explicit EGGPOOL_INSTALL_FIND_LINKS or
EGGPOOL_INSTALL_INDEX_URL together with
EGGPOOL_INSTALL_ALLOW_NONPRODUCTION_INDEX=1. Do not persist those variables
in operator configuration.

~~~bash
uv run python scripts/qualification_release_rehearsal.py \
  --manifest packaging/release/upgrade-rehearsal.json
~~~

The rehearsal is not a production publication and cannot make a missing
target artifact acceptable.

## Production workflow

Candidate releases after the first native release carry their catalog entry in
the tag commit: era `rust`, `public_release_status: unavailable`,
`pypi_presence: false`, deterministic wheel filenames, and an all-zero
`source_commit` placeholder. The post-publication follow-up flips the catalog
to `published`, records the real tag source commit and wheel hashes, and runs
the verifier below. Never invent hashes or a source commit pre-publication.

The workflow uses a clean, immutable vX.Y.Z tag, maintainer approval, the
protected PyPI Trusted Publisher environment, and the exact downloaded
artifact bundle. The production jobs build and qualify each target, aggregate
the hashes, then publish PyPI wheels and matching GitHub raw assets. They do
not rebuild in a publish job and do not consume a long-lived PyPI token.

After publication, verify the public metadata and release asset digests:

~~~bash
uv run python scripts/verify_published_release.py \
  packaging/release/release-manifest.json
~~~

Do not call a release complete until all required targets are public and
the post-publication verifier passes. A partial immutable upload is stopped,
recorded, and recovered by a new reviewed release; filenames are never reused.

If a tag run builds and attaches the exact GitHub assets but the PyPI publisher
fails before uploading any wheel, a maintainer may use the manual
`pypi-resume` destination with that failed run ID. The recovery job downloads
that run's immutable bundle, verifies the matching tag, source commit, release
manifest, and sidecar hashes, and publishes only those wheels through the
protected PyPI environment. This is a recovery path for the same release, not
a normal release trigger or a substitute for the post-publication verifier.

## Container image release

The release workflow builds and publishes OCI images for Linux x86_64
(`linux/amd64`) and Linux aarch64 (`linux/arm64`) from the exact validated raw
Linux release artifacts in the tag bundle. Each container build job verifies
the raw executable SHA-256 against the aggregate manifest, stages the exact
bytes with `scripts/prepare_container_context.py`, and builds
`packaging/container/Dockerfile` without compiling the proxy or invoking
Maturin. The image uses a digest-pinned distroless base, fixed non-root user
`65532:65532`, no shell, no baked configuration, secrets, or database, a
read-only configuration mount, a writable `/var/lib/eggpool` data volume, and
the existing foreground `serve --verbose` entrypoint as PID 1. The reference
single-host Compose file is `deploy/compose.yaml`.

Publication runs only on a pushed exact `vX.Y.Z` tag; manual
`workflow_dispatch` validation builds and qualifies both architecture images
without publishing. The tag-only publication job runs under the fixed
`ghcr.io/eggstack/eggpool` repository with a job-scoped `packages: write`
permission, combines both verified architecture images into one
multi-architecture OCI index, and publishes only the exact version tag
`:<version>` with the architecture-qualified tags `:<version>-linux-amd64` and
`:<version>-linux-arm64`. It refuses an existing tag and never publishes a
floating `latest`, minor, or major tag, so a version tag never points at only
one architecture or moves after publication. The workflow records the final
multi-architecture index digest in its summary.

Images are qualified by `scripts/qualify_container_image.py` on each supported
architecture: identity and `eggpool version` against the release manifest,
numeric non-root execution, read-only configuration behavior, persistent data
across restart, `/v1/healthz` and `/v1/readyz`, clean SIGTERM shutdown with no
surviving child, and fail-closed missing or unreadable configuration. Local
builder or OCI runtime unavailability is recorded as unavailable rather than
reported as a pass; hosted qualification provides the architecture-specific
runtime evidence. The image digest proves byte integrity only and is not a
signature or trusted-provenance claim; `security-hardening` M006 remains the
separate signing authority. TLS, reverse proxy, PostgreSQL HA, backups, and
secret replication remain operator-owned, and no served capacity envelope is
published by the container channel.

## Packaged public-surface qualification

Every release wheel build job passes `--version` with the derived release
version and `--public-surface-smoke` to `scripts/qualify_release_wheel.py`;
the qualifier requires an explicit version (there is no default). The
validator rejects a wheel target job that omits the flag, omits the explicit
version, or invokes only the local packaged smoke, and ordinary CI runs the
release-workflow validator.

After installing the built wheel through the package-manager path, the
qualifier starts the packaged binary in isolated temporary roots with the
existing admin bootstrap and `serve --verbose`. Its local-profile fixture
still proves anonymous `/site` is refused. It then starts a generated
`public-invited` fixture whose configuration is loopback-only and offline:
a loopback server and origin, a loopback provider and email endpoint with
verification and invitation sending disabled, an isolated database under the
temporary root, and no explicit `capacity` declaration (the profile inherits
the ordinary posture). The smoke asserts `/v1/healthz`, `/v1/readyz`, the
public site, code-owned documentation pages, public model and pricing pages,
`robots.txt` and `sitemap.xml`, the registration form, and the public sign-in
page, with expected status, public-shell markers, and the public content
security policy header. Output is bounded JSON with no configuration content
or secrets; no external network, SMTP, provider inference, billing, payment,
DNS, or credential is required or contacted; child processes are reaped and
temporary roots are discarded; readiness and shutdown use bounded polling.

The packaged public-surface smoke qualifies only that the built wheel starts
the public profile and serves the public shell and headers. It does not prove
live SMTP verification or invitation delivery, provider inference, seeded
public model data, billing or payment flows, browser session flows, capacity
or open-stream behavior (`public-production` M038 and `public-deployment` M008
own that evidence), or signing (`security-hardening` M006). It is not a
publication or capacity claim.

## Historical exact-version compatibility

Historical Python releases remain immutable external PyPI artifacts. They may
be selected only by an explicit exact version when the release catalog, Python
environment, and database/config compatibility checks allow it. They are not
rebuilt, uploaded, or used as a current source package. The root
`pyproject.toml` is tooling-only and contains no EggPool application package;
the current publication authority is `packaging/pypi/pyproject.toml`.

Use a non-publishing rehearsal before any upload:

```bash
uv run python scripts/qualification_release_rehearsal.py \
  --manifest packaging/release/upgrade-rehearsal.json
```

Manual `workflow_dispatch` with `destination: validate` builds and validates
the complete supported artifact set without publishing. `testpypi` is an
explicit staged destination, while `pypi-resume` is reserved for recovery of
one failed immutable tag run. Never modify, yank, delete, or re-upload files
belonging to an existing historical release.
