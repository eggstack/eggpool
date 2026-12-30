# Deployment and Packaging Milestone M013 — Closure Status

Status: conditionally closed

Source implementation plan:

- `plans/implementation/deployment-packaging/013-oci-container-image-delivery.md`

Source subsystem roadmap:

- `plans/subsystems/deployment-packaging-roadmap.md#12-milestone-status`

Repository baseline reviewed: `107735971e187fa00ab4cbba945c70277fe14cd4`.

Implementation commits or pull requests:

- Uncommitted working tree on baseline `107735971e187fa00ab4cbba945c70277fe14cd4` — OCI container image delivery assets, release workflow jobs and validator, container qualifier, tests, and documentation. No commit, tag, registry image, or hosted workflow run was performed.

## 1. Executive finding

The OCI container distribution channel is implemented as a thin packaging of the exact validated raw Linux release executable. The image definition, reference Compose deployment, context preparation, qualification and publication scripts, release-workflow build and publication jobs, validator rules, tests, and operator documentation are present and statically verified. The milestone is conditionally closed because no Docker/OCI runtime is available on this host and no hosted workflow run was authorized: live image build, image start, non-root/volume/health/SIGTERM qualification on `linux/amd64` and `linux/arm64`, and registry publication have not been executed. Those missing observations are the named condition in sections 10 and 11; no live image or registry result is claimed.

## 2. Requirement-to-evidence matrix

| Requirement | Evidence | Result | Notes |
|---|---|---|---|
| Minimal digest-pinned OCI image with fixed non-root identity, exact raw executable, no baked config/secrets, and foreground PID 1 entrypoint/default command | `packaging/container/Dockerfile`; `tests/tooling/test_container_packaging.py` (182 passed) | pass | Static definition and focused tests cover the base digest, UID/GID, copy semantics, environment, entrypoint, default command, and absence of shell, package manager, HEALTHCHECK, config, secrets, and database. |
| Single-host reference Compose deployment with exact image requirement, non-privileged runtime, read-only configuration, writable data volume, loopback port, and no in-container healthcheck | `deploy/compose.yaml`; `tests/tooling/test_container_packaging.py` (182 passed) | pass | Compose uses fixed non-root user, read-only root, dropped capabilities, no-new-privileges, read-only config bind, `eggpool-data` volume, loopback port, and external `/v1/healthz` and `/v1/readyz` probes. Runtime orchestration was not executed locally. |
| Context preparation, qualification, and publication scripts fail closed and preserve build-once exact bytes | `scripts/prepare_container_context.py`; `scripts/qualify_container_image.py`; `scripts/publish_container_image.py`; `tests/tooling/test_container_packaging.py` (182 passed) | pass | Unit and fixture tests cover exact raw artifact staging, manifest/digest checks, qualifier checks and fail-closed cases, multi-architecture index assembly, existing-tag refusal, and bounded secret-free output. |
| Release workflow builds both Linux images without compiling, qualifies each, publishes only on an exact tag, isolates `packages: write` to publication, pins actions, records digests, and never publishes a floating tag | `.github/workflows/release.yml`; `scripts/validate_release_workflow.py`; workflow validator result in §4 | pass | Validator reports 16 jobs, 65 actions, `container_platforms` `linux/amd64` and `linux/arm64`, and the pinned base digest; both container build jobs consume the exact validated bundle and the publication job is tag-only. |
| Live OCI image build and qualification on both supported architectures | Local Docker/OCI runtime qualification; hosted tag or manual validation workflow | not run | `docker` executable was not found on the macOS host; qualifier returned explicit skipped JSON for both platforms. No hosted workflow was run and no registry image was published. |
| Existing supported target matrix and wheel/raw/connect channels remain unchanged; M013 introduces no Rust runtime, schema, or configuration behavior change | Repository change inspection; `scripts/validate_release_workflow.py`; full tooling suite in §4 | pass | Only the two Linux proxy targets gain container packaging; no Rust runtime source, migration, configuration leaf, transport ceiling, or existing artifact byte changed by M013. Separate 0.9.0 release metadata is owned by Deployment and Packaging M015. |
| Documentation, validators, lint, type-check, full tooling suite, and whitespace check pass | §4 | pass | Release-docs validator passes with `docs_checked: 7`; focused container suite passes; full tooling suite passes with one host-dependent skip; Ruff, Pyright, and `git diff --check` pass. |

## 3. Production implementation evidence

The production packaging surface is:

- `packaging/container/Dockerfile`: digest-pinned `gcr.io/distroless/cc-debian12:nonroot@sha256:9dac0a79194e45a7da0158a9c6da57b217585af0786db3845d1f0ec1a0dd182f`; OCI labels; exact raw executable copied to `/usr/local/bin/eggpool` with mode `0755`; empty data seed copied to `/var/lib/eggpool` owned by `65532:65532`; `EGGPOOL_CONFIG` targeting the mounted `etc/eggpool/config.toml`; runtime environment under `/var/lib/eggpool`; `USER 65532:65532`; `WORKDIR /var/lib/eggpool`; `EXPOSE 11300`; `ENTRYPOINT ["/usr/local/bin/eggpool"]`; `CMD ["serve", "--verbose"]`. There is no `RUN` instruction, shell, package manager, healthcheck, configuration file, credential, database, or generated state in the image.
- `deploy/compose.yaml`: requires an exact `EGGPOOL_IMAGE` value, runs the server as `65532:65532` with a read-only root filesystem, `cap_drop: ALL`, `no-new-privileges:true`, a `/tmp` tmpfs, a read-only bind of the operator configuration directory, the `eggpool-data` volume at `/var/lib/eggpool`, and a loopback-only `127.0.0.1:11300:11300` port binding. It deliberately has no in-container healthcheck and starts neither a database nor a reverse proxy; comments document the same-image init/check-config/bootstrap override and external health probes.
- `scripts/prepare_container_context.py`: validates the exact raw executable and stages the container build context from the release bundle without compiling or downloading.
- `scripts/qualify_container_image.py`: performs identity, version/digest, declared non-root user, read-only configuration, writable data persistence, loopback health/readiness, SIGTERM shutdown, missing/unreadable configuration, and auxiliary inspection checks, and emits bounded JSON. With no local runtime it emits an explicit `skipped` result instead of a false pass.
- `scripts/publish_container_image.py`: validates both architecture results, records/assembles the exact multi-architecture index, refuses an existing exact tag, and writes the bounded publication result.
- `.github/workflows/release.yml`: adds `build-container-linux-x86-64`, `build-container-linux-aarch64`, and `publish-container-image`; the build jobs consume the validated release bundle and never compile or run Maturin; publication is gated on a pushed exact version tag and both architecture builds, with job-scoped `packages: write`, fixed `ghcr.io/eggstack/eggpool` repository, exact version and architecture-qualified tags, existing-tag refusal, no floating tags, and a recorded final digest.
- `scripts/validate_release_workflow.py`: validates required container jobs, dependency edges, tag-only publication, job permissions, pinned actions, absence of container rebuilds, exact platform set, digest pin, no floating tag, and fixed publication boundary.
- `tests/tooling/test_container_packaging.py`: static and fake-runtime coverage for the image, Compose file, context staging, qualifier fail-closed cases, publication checks, and workflow mutations.
- Documentation: `docs/deployment.md` container deployment section; `docs/upgrading.md` container image section; `docs/releasing.md` container release section; `README.md` concise install/deployment pointer.

Planning records updated: `plans/subsystems/deployment-packaging-roadmap.md` milestone body and section 12 row 13; `plans/registry.md` dependency-ready, recently-closed, and subsystem summary; `plans/implementation/deployment-packaging/013-oci-container-image-delivery.md` status `implemented`; this closure record.

## 4. Verification executed

### Commands run

```bash
uv run python scripts/validate_release_workflow.py .github/workflows/release.yml .github/workflows/qualification-release-artifacts.yml .github/workflows/qualification-public-release.yml
uv run python scripts/validate_release_docs.py
uv run pytest tests/tooling/test_container_packaging.py -q --tb=short
uv run python scripts/qualify_container_image.py --image eggpool:0.9.0 --version 0.9.0 --platform linux/amd64 --raw-artifact packaging/container/Dockerfile
uv run python scripts/qualify_container_image.py --image eggpool:0.9.0 --version 0.9.0 --platform linux/arm64 --raw-artifact packaging/container/Dockerfile
uv run pytest tests/tooling/ -q --tb=short
uv run ruff format --check scripts/ tests/tooling/
uv run ruff check scripts/ tests/tooling/
uv run pyright scripts/
/usr/bin/git diff --check
```

### Results

- Release workflow validator: `pass` for the release contract with 65 actions and 16 jobs, including `build-container-linux-x86-64`, `build-container-linux-aarch64`, and `publish-container-image`; `container_platforms` is `["linux/amd64", "linux/arm64"]` and `container_base_digest` is `sha256:9dac0a79194e45a7da0158a9c6da57b217585af0786db3845d1f0ec1a0dd182f`. Both qualification workflows also pass.
- Release documentation validator: `pass`, `docs_checked: 7`, `version: 0.9.0`, targets `linux-aarch64`, `linux-x86_64`, `macos-arm64`, and the guarded production-release state.
- Container packaging focused suite: 182 passed.
- Local qualifier invocations: both exited 0 with explicit skip JSON before artifact inspection: `{"platform": "linux/amd64", "reason": "docker executable not found", "status": "skipped", "version": "0.9.0"}` and the corresponding `linux/arm64` result. This is a recorded host-environment skip, not a live image qualification.
- Full tooling suite: 1008 passed, 1 skipped. The skip is the artifact-level inspection in `test_release_packaging.py` (`run the release packaging build before artifact-level inspection`), which needs prebuilt release artifact output and is unrelated to container packaging. The 182-test container suite had no skips.
- Ruff format check: exit 0, 131 files already formatted. Ruff check: `All checks passed!`. Pyright: `0 errors, 0 warnings, 0 informations`. `/usr/bin/git diff --check`: exit 0.
- No Docker/OCI builder or daemon was used, no hosted workflow was run, and no registry image was pushed or published.

## 5. Invariant review

- **Build once.** The Dockerfile has no `RUN` instruction and copies `eggpool` from the prepared context; the release workflow validator rejects compile or Maturin commands in container jobs, and tests cover raw-bundle consumption and SHA-256 verification against the aggregate manifest.
- **Executable authority.** The image executes the existing `eggpool` binary and adds no second build or installation authority. Static tests cover identity/version/digest expectations; live executable identity inside a built image remains part of the named runtime-evidence condition.
- **Supported matrix unchanged.** Only `linux/amd64` and `linux/arm64` map to the existing Linux x86_64 and aarch64 proxy targets. No macOS or Windows image, no other platform, and no wheel/raw/connect target change is introduced by M013.
- **Least privilege and supply-chain hygiene.** The base is digest-pinned; every workflow action is SHA-pinned; each job has explicit permissions and only the publication job carries `packages: write`; no repository secret is consumed; the image contains no baked config, credential, or state.
- **Non-root runtime and foreground PID 1.** The image declares `USER 65532:65532` and foreground `serve --verbose`; the Compose reference keeps read-only root, capability drop, and no-new-privileges. No shell supervisor, daemon, root escalation, or package manager is added.
- **Operator boundaries hold.** TLS, reverse proxy, firewall, PostgreSQL HA, backups, secret replication, and public-origin configuration remain operator-owned; the Compose reference starts only the proxy and a named data volume.
- **Exact version tag only.** Publication is tag-gated and uses the exact derived version plus architecture-qualified tags; there is no `latest`, floating minor/major tag, or overwrite path. Live registry immutability behavior was not executed.
- **No new runtime behavior.** M013 adds no Rust runtime source, migration, configuration key, route, auth rule, capacity default, or transport ceiling.

## 6. Failure and recovery review

The container qualification script reports an unavailable Docker executable as an explicit skipped result unless runtime qualification is required, and its fail-closed checks cover version/digest mismatch, non-root violation, read-only or missing configuration, persistence, health/readiness failure, SIGTERM cleanup, and surviving children. These paths are exercised by fake-runtime tests and static checks; no live daemon, builder, registry, or signal-path observation occurred on this host. Publication logic is designed to refuse existing exact tags and avoid creating an exact version tag from incomplete architecture uploads, with unit tests covering those guards; failure-between-architecture uploads remains unobserved against a real registry. No database, daemon supervision, or persistent state is introduced.

## 7. Migration and compatibility review

No schema migration, database compatibility change, configuration migration, protocol change, or CLI change accompanies M013. Existing wheel, raw binary, connect-helper, systemd, and native self-update channels remain unchanged. The container channel is additive and uses the existing production path layout (`EGGPOOL_CONFIG` for the read-only configuration file and the `/var/lib/eggpool` data volume). Rollback is by recreating an earlier exact image tag or digest while preserving configuration and data; no automatic in-container migration, rehash, or update command is introduced. Multi-instance PostgreSQL and secret replication remain operator-owned.

## 8. Security review

Container hardening is expressed in both the Dockerfile and Compose reference: digest-pinned distroless base, no shell or package manager, fixed non-root UID/GID, read-only root and configuration mount, dropped capabilities, no-new-privileges, and writable state confined to the data volume. The release workflow consumes no repository secrets; `packages: write` is confined to the publication job; action pins are immutable. Qualifier output is bounded JSON and does not include configuration content, environment values, tokens, or credentials. The image digest is presented only as integrity evidence, never as a signature or trusted-provenance claim; `security-hardening M006` remains the separate signing authority. Live image inspection could not be performed without a Docker/OCI runtime, which is the named condition rather than inferred success.

## 9. Documentation and operations

`docs/deployment.md` adds the container deployment section covering the image contract, digest-pinned base, fixed UID/GID, platforms, foreground entrypoint, read-only configuration and writable data volume, same-image `check-config` and `users bootstrap` commands, external health/readiness probes, SIGTERM/PID 1 behavior, operator-owned TLS/reverse proxy/PostgreSQL/HA/backups/secrets, exact tag/digest upgrades, and the absence of a capacity envelope or signature claim. `docs/upgrading.md` adds container image replacement and volume-preservation guidance. `docs/releasing.md` documents the container asset contract, build-once provenance, tag-only publication, exact tags and digests, no floating tags, qualifier scope, and the non-claims. `README.md` points to the container install path and deployment documentation. `scripts/validate_release_docs.py` passes; no new CLI command, config leaf, diagnostic, or runtime option was added.

## 10. Unresolved findings

| Severity | Finding | Impact | Required action |
|---|---|---|---|
| medium | Live OCI image build and qualification on `linux/amd64` and `linux/arm64` was not executed locally or in a hosted workflow | The image definition, Compose reference, qualifier, scripts, and workflow are statically verified, but actual image build, non-root execution, read-only config behavior, data-volume persistence, health/readiness responses, and SIGTERM shutdown on both architectures remain unobserved. | Run the first hosted exact-tag release workflow or a `workflow_dispatch` validation build; record the resulting image digests and qualifier results for both architectures, then remove this condition. |
| low | The reference Compose file was exercised only through static tests and inspection | Host orchestration behavior (volume ownership, read-only bind, loopback binding) has not been observed with a real container runtime. | Exercise the reference Compose file during the same hosted or operator validation and record the observed result. |

## 11. Roadmap disposition

Conditionally closed with named outstanding evidence: the first hosted exact-tag release workflow or `workflow_dispatch` validation build must build and qualify both `linux/amd64` and `linux/arm64` images and record their image digests and qualification results. No registry image has been published, and no live image runtime result is claimed until that evidence exists. Production implementation is complete; Deployment and Packaging M014 and M015 are not blocked by this local host evidence gap. Deployment and Packaging M010 remains proposed and M011 remains blocked for independent reasons.

## 12. Registry updates

`plans/registry.md` removes M013 from the dependency-ready table, records it in the recently-closed table with the conditional disposition and named blocker, and updates the Deployment and Packaging subsystem summary. `plans/subsystems/deployment-packaging-roadmap.md` records M013 as conditionally closed in section 12 with this closure record and the same named blocker. The implementation plan status is `implemented`. These updates are applied in the same uncommitted working-tree change set.
