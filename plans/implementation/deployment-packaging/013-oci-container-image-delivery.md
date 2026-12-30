# Deployment and Packaging Milestone 013 — OCI container image delivery

Status: implemented

Repository baseline: `107735971e187fa00ab4cbba945c70277fe14cd4`

Source roadmap:

- `plans/subsystems/deployment-packaging-roadmap.md#7-milestones`
- `plans/subsystems/deployment-packaging-roadmap.md#12-milestone-status`

Long-term requirements:

- `plans/000-long-term-specification.md#1-product-definition`
- `plans/000-long-term-specification.md#2-end-state-invariants-normative`
- `plans/000-long-term-specification.md#3-ownership-boundaries-normative`
- `plans/002-long-term-roadmap.md#phase-4--operations-integrations-and-deployment`

Applicable ADRs:

- `plans/adrs/ADR-0001-binary-first-quick-install-authority.md` — the raw native release remains the executable authority; an image must package the already-qualified executable rather than become a second build or installation authority.
- None required. The image executes the same binary, configuration, data layout, and foreground lifecycle contract. No reload/restart boundary, protocol, auth semantic, generation ownership, persistence contract, or transport ceiling changes. Stop for architecture review if an image requires a new CLI command, runtime mode, or configuration leaf.

Primary class: capability

## 1. Objective

Add a reproducible OCI container distribution channel for the supported Linux proxy targets, built from the exact qualified raw release artifacts and published only by the existing release workflow at an exact version tag, with a non-root runtime, explicit configuration and data volumes, graceful foreground lifecycle, and a documented single-host Compose reference.

## 2. Why this milestone is ready

The native release path, build-once aggregation, and immutable tag trigger are already established and guarded:

- Deployment and Packaging M001–M003, M006–M009, and M012 are closed. M001 establishes the binary-first executable authority; M006–M008 establish version derivation, workflow validation, and lock discipline; M012 leaves the release toolchain audited.
- `.github/workflows/release.yml` builds the raw/wheel pair once per supported target, validates the exact aggregated bundle in `aggregate-release-manifest`, and calls the existing publication jobs without rebuilding. The Linux raw artifacts are `eggpool-<version>-linux-x86_64` and `eggpool-<version>-linux-aarch64`.
- The Linux proxy targets map directly to the two OCI platforms this milestone needs: `linux/amd64` and `linux/arm64`. The supported proxy target matrix does not change.
- `rust/src/runtime.rs::serve` already has a foreground path: `serve --verbose` runs `server::run_with_digest` in the current process, while bare `serve` detaches a child. The service unit uses the same binary and configuration model; no new lifecycle command is needed for a PID 1 container process.
- The TLS path uses `webpki-roots` through the pinned transport stack, so an image does not need to add a shell or certificate-management package merely to carry provider roots. The qualification must still prove the actual image can start without network access.
- Release documentation consistently keeps ingress TLS, reverse-proxy configuration, PostgreSQL HA, backups, and multi-instance secret replication operator-owned (`docs/deployment.md`, `docs/releasing.md`). The image channel must not widen those boundaries.

No package or container publication exists at baseline: `packaging/` contains only PyPI, connect-helper, and aggregate release metadata; `deploy/` contains the systemd unit, logrotate configuration, and environment template. No Dockerfile, Compose file, or registry job exists in `.github/workflows/release.yml`.

## 3. Current implementation evidence

- `docs/releasing.md` defines exactly three proxy wheel/raw targets (Linux x86_64, Linux aarch64, macOS arm64), build-once publication, the immutable tag trigger, and the post-publication verifier. It has no image asset, tag, or digest contract.
- `scripts/validate_release_workflow.py` enumerates the required release jobs, requires explicit least-privilege job permissions, requires immutable action pins, rejects repository secrets, and rejects rebuilding in publication jobs. Any container job and publication gate must extend this validator instead of becoming an ungoverned path.
- `.github/workflows/release.yml` currently sets `contents: read` at top level and `contents: write` only on `publish-github-release`; `aggregate-release-manifest` produces `dist/publish` with exactly three wheels, three raw binaries, six connect artifacts, the aggregate manifest, and `SHA256SUMS`.
- `scripts/qualify_release_wheel.py` qualifies package-manager install and starts the binary with `rust/config.sbc.example.toml`. That is a local-profile smoke only; it never mounts a read-only config directory, never exercises a container exit signal, and never verifies the image's UID or data-volume behavior.
- `deploy/eggpool.service` documents the production filesystem shape: `/etc/eggpool/config.toml` with an adjacent environment file and `/var/lib/eggpool` for data and backups. `docs/deployment.md` states that TLS and ingress belong to the operator and that multi-instance nodes need the same config and secret files copied by deployment tooling.
- `rust/src/runtime.rs::serve` at `3863` selects the foreground server path only when `args.verbose` is true; otherwise it calls `lifecycle::spawn_detached` and prints a PID. A container entrypoint must therefore invoke the existing foreground path, not bare `serve`, and must not rely on daemon mode.
- `rust/src/operations/paths.rs` defines the production `/etc/eggpool/config.toml` and `/var/lib/eggpool` path layout, and `rust/src/config.rs` resolves a relative SQLite database path from the process working directory; the production layout keeps that path under `/var/lib/eggpool`. The image must set that working directory and expose writable runtime paths under the data volume rather than writing into a read-only config mount.
- The repository has no container packaging tests, no container validator, no container release section in `docs/releasing.md`, and no reference Compose file.

## 4. Invariants that must not regress

- **Build once.** The image contains bytes copied from the exact release raw executable validated in `dist/publish`; no container job compiles Rust, runs Maturin, or builds a second executable.
- **Executable authority.** The image's executable SHA-256 and `eggpool version` output match the exact release version and manifest. SHA-256 remains integrity evidence only; no signature or provenance authenticity is claimed. Security hardening M006 remains separate.
- **Supported matrix unchanged.** Only the existing Linux x86_64 and Linux aarch64 proxy targets gain images. Windows proxy support, macOS images, universal multi-platform single-arch claims, and other architectures are not added. The existing wheel/raw/connect channels remain byte-identical.
- **Least privilege and supply-chain hygiene.** Every new workflow action is SHA-pinned, each job declares explicit permissions, only the publication job receives `packages: write`, repository secrets are not consumed, and the top-level workflow permission remains `contents: read`. Base image references are digest-pinned.
- **No credential or config baking.** Images contain no config file, provider secret, server key, admin credential, database, or generated state. Configuration and environment are mounted read-only; data is mounted writable under `/var/lib/eggpool`.
- **Non-root runtime and foreground PID 1.** The image declares a fixed non-root user and group and starts the existing foreground server path as PID 1. No entrypoint runs a shell supervisor, background daemon, root escalation, or package manager.
- **No new runtime behavior.** No Rust runtime source, configuration key, migration, protocol, route, auth rule, admission rule, capacity default, transport ceiling, or recovery contract changes. If the image cannot run with `serve --verbose`, stop rather than adding a CLI or runtime mode.
- **Operator boundaries hold.** TLS termination, reverse proxy, firewall rules, PostgreSQL HA, backups, secret replication, and public-surface configuration remain operator responsibilities. The image does not bundle a reverse proxy, database server, or certificate authority management.
- **Exact version tag only.** The release channel publishes only the exact immutable version tag derived from the release authority. It does not publish a moving `latest`, floating major/minor, or branch tag, and it refuses to overwrite an existing version tag.

## 5. Scope

### In scope

- A minimal OCI image definition under `packaging/container/` using a digest-pinned base and the exact Linux raw release executable.
- A reproducible container qualification script that loads/inspects the built image in a disposable host environment, proves version identity, non-root UID, read-only config, writable data volume, health endpoints, and clean foreground shutdown, and reports machine-readable bounded results.
- Two architecture build jobs in `.github/workflows/release.yml` that consume the validated release bundle, verify the raw executable digest, and produce per-architecture image artifacts without rebuilding the proxy.
- A tag-only multi-architecture publication job that creates the exact version tag only after both architecture images are verified and records the resulting image digest; no manual repository secret is required.
- Workflow-validator rules and tooling tests for build-once consumption, least privilege, digest pinning, exact-tag immutability, platform set, and absence of container references in forbidden jobs.
- A reference single-host `deploy/compose.yaml` and operator documentation for configuration initialization, bootstrap, volumes, probing, upgrade by exact image tag, shutdown, and reverse-proxy/TLS ownership.
- Release-documentation updates describing the container assets, tags, digests, and the unchanged signing boundary.

### Explicitly out of scope

- Kubernetes manifests, Helm charts, operators, service meshes, or a multi-node Compose deployment.
- A reverse-proxy implementation, ACME/TLS termination, WAF/CDN, PostgreSQL container, database HA, or backup service.
- Artifact signing, key custody, provenance attestations, or signature verification (security hardening M006 remains blocked).
- A moving `latest` tag, registry mirror, or third-party registry publication.
- New CLI commands, a new foreground flag, daemon supervision inside the image, or changes to `deploy/eggpool.service`, cron, logrotate, or native self-update.
- Changing the supported target matrix or publishing macOS/Windows proxy images.
- Public-profile runtime or public-site changes; packaged public-surface qualification is Deployment and Packaging M014.

## 6. Required production changes

### Packaging assets

Add `packaging/container/Dockerfile` (or equivalent single canonical OCI build file) and whatever minimal build context it needs. The image must:

- use a minimal base image pinned by immutable digest that supplies the runtime libraries required by the qualified Linux binary; do not add a shell, package manager, curl/wget, or other utilities unless the binary cannot start without a required runtime library, and justify any such addition in the plan's closure record;
- copy the exact raw executable to a fixed executable path with mode `0755`;
- create and own a writable data directory for a fixed non-root UID/GID, with a documented numeric UID/GID, and set the working directory and runtime path environment so database, WAL, backups, and state files land under that data volume;
- expose the configured listener port through the existing configuration, not a new container-only port contract; the image default should document the standard `11300` listener while honoring the mounted config;
- set `ENTRYPOINT` to the EggPool executable and a default command equivalent to `serve --verbose` with `EGGPOOL_CONFIG=/etc/eggpool/config.toml`, so one-off init/bootstrap calls can override the command with the same binary;
- declare OCI labels for version, source revision, title, and license derived at build time from the release identity; labels must not embed secrets;
- contain no config file, `.env`, database, or default credential.

The exact base image name and digest belong in the implementation and closure record. The qualification must prove actual startup on both target architectures.

### Release workflow integration

Extend `.github/workflows/release.yml` with two native-architecture container build jobs (`build-container-linux-x86-64` and `build-container-linux-aarch64`) and one publication job. The build jobs:

- depend on `validate-release` and `aggregate-release-manifest`;
- download the exact `release-release-bundle` (or the exact validated raw artifact plus aggregate manifest) and verify the raw executable SHA-256 against the aggregate manifest before building;
- build the OCI image with the release version and source revision labels, qualify it with `scripts/qualify_container_image.py`, and upload the image archive/digest artifact; they never rebuild the binary;
- have explicit read-only permissions and consume no repository secrets.

The publication job:

- runs only for a tag push in `eggstack/eggpool` matching the derived release version; manual `workflow_dispatch` builds qualify images but never publish;
- depends on both container build jobs and `aggregate-release-manifest`;
- has explicit `contents: read` and `packages: write` (or equivalent minimal package permission) and no other write permission;
- assembles a multi-architecture OCI index from the exact two verified architecture images without rebuilding, publishes the exact version tag derived from the release authority, verifies that tag did not already exist, and records the resulting digest;
- refuses publication if either architecture image, manifest digest, label identity, or qualification result disagrees with the release manifest;
- does not publish a moving `latest`, minor, or major tag.

If the registry requires per-architecture references before creating an index, those references must be exact, architecture-qualified names; no floating tag may be created, and a failure between architecture uploads must leave no exact version tag pointing at an incomplete image. The release concurrency group already serializes release workflow runs; keep it.

Extend `scripts/validate_release_workflow.py` to enforce the container jobs, dependency edges, tag-only condition, permissions, action pins, raw-bundle consumption, absence of build commands in container jobs, exact platform set, and publication immutability. Update the workflow-contract tests to cover both passing and deliberately mutated workflows.

### Container qualification

Add `scripts/qualify_container_image.py` (Python stdlib only where possible) that operates on a locally loaded or OCI-layout image and a disposable temp directory. It must verify, with bounded timeouts and process cleanup in `finally`:

1. image config declares a non-root user and no privileged entrypoint, shell wrapper, package manager, or baked config/secret;
2. `eggpool version` inside the image equals the expected release version and executable digest matches the release artifact;
3. mounting a config directory read-only and a data directory writable lets the server start in foreground, answer `/v1/healthz` and `/readyz`, and write its database/state only under the data directory;
4. a configured listener on a loopback-only test port serves the local profile without touching an external network;
5. sending SIGTERM to PID 1 exits cleanly within a bounded timeout, leaves no surviving child process, and preserves the data volume across a restart;
6. a missing or unreadable config fails closed with a bounded non-zero exit and no secret in output;
7. a second start over the persisted data volume observes the expected data without requiring re-bootstrap.

The script must not use fixed sleeps as proof of state; poll an observable port/process invariant with a bounded deadline. It may skip with an explicit reason when Docker/OCI tooling is unavailable on a developer host, but the release build job must fail if the builder/runtime needed for its own target is unavailable.

### Reference Compose and documentation

Add a single-host `deploy/compose.yaml` reference that:

- pins the image by exact version tag or digest placeholder documented for the operator, not `latest`;
- runs as the fixed non-root UID/GID, mounts configuration read-only, and persists the data volume;
- binds the published port to loopback by default so the operator terminates TLS and routes the public origin as documented;
- omits an in-container healthcheck that would require adding a shell/HTTP client; documents external probes of `/v1/healthz` and `/readyz`;
- does not start a database or reverse proxy and documents that PostgreSQL/multi-instance and secret replication remain operator-owned;
- documents the init/bootstrap sequence using the same image with an overridden command.

Update `docs/deployment.md` with a container deployment section, `docs/releasing.md` with the container asset/tag/digest contract and no-signature statement, `docs/upgrading.md` with image-tag replacement and volume preservation, and `README.md` with a concise pointer if the release-docs validator requires the channel to be discoverable. Do not add a public-surface promise or change the existing binary-first/package-manager authority.

## 7. Ordered work packages

### Work package A — Define the image contract and packaging assets

Intent: make the image a thin packaging of the raw release executable with an explicit non-root, read-only-config, writable-data contract.

Required changes: add the digest-pinned image build file, fixed non-root identity, data directory ownership, entrypoint/default command using `serve --verbose`, OCI labels, and no baked state. Keep the build context minimal and free of repository secrets.

Acceptance evidence: static inspection shows the raw artifact path is copied without compilation; the image has a numeric non-root `USER`; no config, `.env`, database, shell, curl, or package manager is present unless a recorded runtime-library necessity exists; the entrypoint uses only existing CLI flags.

### Work package B — Build the container qualifier and its tests

Intent: prove the image runs, persists, probes, and stops correctly rather than only inspecting a Dockerfile.

Required changes: add `scripts/qualify_container_image.py` and focused tooling tests using a fake OCI/image fixture or an available local Docker daemon. Cover identity/version mismatch, non-root check, read-only config failure, writable data persistence across restart, health/readiness polling, SIGTERM cleanup, missing config refusal, and no external network requirement.

Acceptance evidence: focused tests pass; a deliberate mutation of the image user, entrypoint, config mount mode, or signal path fails the corresponding check; qualification output is bounded JSON with no secret.

### Work package C — Integrate exact-byte image builds and publication into the release workflow

Intent: let the tag-triggered release workflow publish the exact image without creating a second build path or a moving tag.

Required changes: add the two Linux build jobs, the tag-only multi-architecture publication job, exact version tag immutability check, and the `packages: write` job-scoped permission. Verify raw executable hashes against the aggregate manifest before building. Keep all action pins immutable and add any needed setup action only after pinning its reviewed SHA.

Acceptance evidence: `scripts/validate_release_workflow.py` passes on the updated workflow and rejects mutations that rebuild the proxy in a container job, publish on dispatch, grant write permission outside the publication job, add an unsupported platform, drop digest pinning, or publish a floating tag. Manual `workflow_dispatch validate` (where run) builds and qualifies both images without registry publication.

### Work package D — Add the reference Compose file and operator documentation

Intent: give an operator a clean, non-privileged single-host path without taking ownership of ingress, TLS, PostgreSQL, or secrets.

Required changes: add `deploy/compose.yaml`, document initialization/bootstrap with the exact image, volumes, read-only config, external health probes, reverse-proxy/TLS boundary, shutdown/restart, PostgreSQL/multi-instance caveat, exact-tag upgrade, and digest verification. Add container release information to `docs/releasing.md` and update `docs/deployment.md`, `docs/upgrading.md`, and `README.md` as needed.

Acceptance evidence: `uv run python scripts/validate_release_docs.py` passes; local-link checks pass; the Compose reference parses as YAML with the expected image, user, volumes, and loopback port; no doc claims image signing, bundled TLS, managed PostgreSQL, or a served capacity envelope.

### Work package E — Verify, reconcile planning, and close

Intent: leave one coherent contract and an honest evidence record.

Required changes: run the tooling and documentation verification below; record the exact Docker/OCI builder availability and whether live image qualification ran locally or in a hosted workflow; update the roadmap status row and register closure evidence; do not mark unused registry publication as exercised if no tag push occurred.

Acceptance evidence: focused tests, full tooling tests, lint/type checks, release validators, and `git diff --check` pass; closure record states the base digest, UID/GID, tested architectures, whether image build/qualification ran live, and that actual registry publication waits for the later release tag. No production Rust code changed.

## 8. Failure, cancellation, restart, contention semantics

- Missing or unreadable config fails startup closed with no secret output. An unwritable data directory fails closed rather than falling back to a temporary directory.
- The image runs the server as PID 1 in foreground. SIGTERM triggers the existing graceful shutdown path; SIGKILL or an unclean container stop may lose in-flight work but must not corrupt the persisted database contract. Restart must recover from the existing SQLite WAL/startup-recovery behavior; the container adds no second recovery mechanism.
- Read-only config means live configuration mutation from inside the container is not available; operators update the mounted file and restart the container, matching the documented restart-required semantics. Do not add a signal-based reload shim.
- Concurrent image builds are independent per architecture and deterministic over the exact raw bytes and pinned base digest. The release workflow concurrency group serializes releases. Publication refuses an existing exact version tag and never overwrites a published image.
- If one architecture build fails, publication does not run and no exact version tag exists. If publication fails after an intermediate architecture artifact is uploaded, rerunning the same release workflow from the same immutable artifacts must either complete the exact tag from matching digests or fail closed; it must never make an exact version tag point to only one architecture.
- Registry unavailability, authentication failure, an unpinned base image, or a missing OCI builder fails the job and is reported; it never triggers a source rebuild or fallback to another channel.

## 9. Compatibility and migration

No schema, configuration, protocol, or runtime behavior changes. The container uses the same config file, `.env` lookup, SQLite file/PostgreSQL backend selection, and data semantics as the existing binary. Existing binary, PyPI, crates.io, and connect channels stay unchanged. Existing systemd deployments do not migrate automatically; container adoption is an operator choice with explicit volumes and config. Image tags are exact-version only; no historical image is backfilled and no existing release asset is modified. Base image updates require an explicit reviewed digest change and re-qualification.

## 10. Required tests

- New tooling tests for the container build file, Compose reference, entrypoint/user/volume contract, base image digest pin, forbidden baked files/secrets, and supported architecture set.
- New or expanded tests for `scripts/qualify_container_image.py` covering success and each fail-closed case in §6; where a real daemon is unavailable, unit-test the pure checks and explicitly record the skip.
- Expanded `tests/tooling/test_release_supply_chain.py` and `tests/tooling/test_release_workflow_versions.py` (or a new focused workflow test) for the two build jobs, tag-only publish condition, permissions, action pins, build-once raw-bundle consumption, exact tag, and no floating tag.
- Static guard that the container publication path does not consume repository secrets or run build commands.
- Documentation validator and local-link checks. No Rust test target changes are expected because no Rust source changes; if any Rust file becomes necessary, run the focused and full serial suites per the development skill and stop if a runtime contract must move.

## 11. Required verification commands

```bash
cd /Users/davidbowman/projects/gorouter/.worktrees/feat-auto-20261227-6c81a78f
uv run python scripts/validate_release_workflow.py .github/workflows/release.yml
uv run python scripts/validate_release_docs.py
uv run pytest tests/tooling/test_container_packaging.py tests/tooling/test_release_supply_chain.py tests/tooling/test_release_workflow_versions.py -q --tb=short
uv run pytest tests/tooling/ -q --tb=short
uv run ruff format --check scripts/ tests/tooling/
uv run ruff check scripts/ tests/tooling/
uv run pyright scripts/
/usr/bin/git diff --check
```

When an OCI builder/runtime is available, run the new qualifier against both built Linux architecture images and record the image digests and results. A manual `workflow_dispatch` with `destination: validate` may serve as hosted build/qualification evidence if available; it must not publish a registry tag.

## 12. Documentation updates

- `docs/deployment.md`: container deployment section, image configuration/init/bootstrap, non-root UID/GID, read-only config and writable data volume, probes, shutdown/restart, PostgreSQL/multi-instance caveat, TLS/reverse-proxy ownership, exact-tag upgrade.
- `docs/releasing.md`: image platforms, exact tags/digests, build-once provenance from raw artifacts, tag-only publication, no signature claim, and no moving `latest`.
- `docs/upgrading.md`: replacing an image tag/digest while preserving config and data volumes; container restart semantics.
- `README.md`: concise container installation pointer only if needed to keep the release-documentation contract accurate.
- `plans/subsystems/deployment-packaging-roadmap.md` and `plans/registry.md`: add M013 to the roadmap milestone body/status table and the dependency-ready list.

## 13. Acceptance criteria

- `packaging/container/` builds a minimal image for `linux/amd64` and `linux/arm64` containing the exact raw release executable, with a fixed non-root user, no baked config/secrets, no shell/package-manager requirement beyond justified runtime libraries, and a digest-pinned base.
- `deploy/compose.yaml` gives a non-privileged single-host reference with read-only config, writable data volume, loopback port binding, exact image reference, and no in-container shell-only healthcheck.
- `scripts/qualify_container_image.py` proves version/digest identity, non-root execution, read-only config behavior, writable-data persistence, health/readiness responses, clean SIGTERM shutdown with no child survivor, and fail-closed missing-config behavior.
- Release workflow validation rejects any container path that rebuilds the proxy, publishes outside tag push, publishes on manual dispatch, uses floating tags, adds a write permission to a build job, drops a digest pin, or adds an unsupported platform.
- Release workflow builds both images only after the exact bundle is validated, publishes only the exact version tag after both architectures verify, and records the final image digest; it never publishes a moving tag.
- Existing wheel/raw/connect artifacts, systemd deployment, public profile behavior, and runtime tests are unchanged; no Rust source or migration changes.
- Documentation and tooling guards pass, and closure evidence records exactly which checks ran and whether live image/registry work was exercised.

## 14. Stop conditions

Stop and report rather than improvise if:

- the image cannot start using the existing foreground `serve --verbose` path without a new CLI flag, runtime mode, or configuration leaf;
- the service writes outside the documented writable data volume or requires a writable config mount to serve;
- the raw executable cannot run on a minimal digest-pinned base without adding a materially larger runtime/toolchain;
- build-once cannot be preserved, or the release workflow would need to compile inside a container job;
- publishing an exact version tag cannot be made immutably checkable or requires a long-lived repository secret;
- the work expands into TLS ingress, reverse-proxy configuration, PostgreSQL/HA, secret replication, Kubernetes, or signing;
- adding container publication requires changing the existing release manifest schema, published release verifier, or security-hardening M006 decision.

## 15. Closure evidence required

The closure record must name:

- exact changed paths and no-change statement for Rust runtime/schema/config;
- base image name and digest, non-root UID/GID, image platforms, exact entrypoint/default command, and volume/config layout;
- container qualifier command and results for each architecture, or the explicit reason a local check was skipped and the hosted workflow evidence if any;
- release workflow validator result and focused tooling test results;
- the exact tag/publication condition and confirmation that no registry image was published unless a real tag run occurred;
- docs validation, lint, type-check, full tooling suite, and `git diff --check` results;
- confirmation that no existing wheel/raw/connect bytes, supported target matrix, runtime ceiling, signature claim, or closed milestone changed.

## 16. Handoff notes

- Docker/OCI builder availability is an environment constraint; do not claim a live image run from static tests. Record tool version and digest in evidence.
- `rust/src/runtime.rs::serve` foreground mode is triggered by `serve --verbose`; bare `serve` detaches. Do not alter that behavior in this milestone.
- The binary's relative database path resolves from the working directory; keep `WORKDIR /var/lib/eggpool` and explicit runtime paths under the data volume.
- No shell in the image means no Dockerfile `HEALTHCHECK` command; document external HTTP probes instead.
- Security hardening M006 remains blocked and separate; never describe the image digest as a signature or trusted provenance.
- Release publication is tag-only; local/manual validation must not push to GHCR. M015 prepares the release candidate that will exercise the publication path.
