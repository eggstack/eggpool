# Deep Dive: Deployment & Operations

Back to [Architecture](README.md). See also [overview.md §11](overview.md) (operations and local lifecycle) and [Backup/restore](deep-dive-lifecycle.md).

## Purpose

Production deployment, systemd integration, operational scripts, and the tools needed to run the native EggPool executable.

## Deployment Artifacts

### `deploy/`

The checked-in `deploy/` directory is the deployed-artifact reference (it
exists: `eggpool.service`, `eggpool-logrotate.conf`, `env.example`). Do not
copy a unit from memory; read `deploy/eggpool.service` or regenerate via
the CLI.

| File | Purpose |
|------|---------|
| `eggpool.service` | Systemd unit file |
| `eggpool-logrotate.conf` | Logrotate configuration |
| `env.example` | Production env example |

### `rust/src/operations/deploy.rs`

Rust-owned systemd/logrotate/cron snippets for CLI output
(`render_personal_systemd`, `render_production_systemd`, `render_logrotate`,
`render_watchdog_cron`, `render_backup_cron`, `render_backup_script`,
`write_atomic`, `install_systemd`/`install_logrotate`/cron-block helpers,
`uninstall`, `remove_artifact`). Deployment
rendering and process commands are implemented in `rust/src/operations/`.

### `rust/src/operations/lifecycle.rs`

Detached startup (`spawn_detached`), safe stop/restart
(`stop`/`restart`/`restart_for_mutation`), independent EggPool identity proof, and
the watchdog start workflow (`ensure_running`, `ensure_start_safe`) are composed here from `process.rs`, `paths.rs`,
and `control.rs`. Restart-after-mutation is also owned here, so operations do
not depend on the CLI runtime adapter. The CLI adapter in
`rust/src/runtime.rs` retains prompts, human output, and exit-code mapping.
`eggpool serve` runs detached by default; `--verbose` selects foreground mode.

## Server startup and database prerequisite

Every server entry path runs the shared startup database preparation before
coordination, lease acquisition, background-task setup, or serving. The normal
`run_with_digest` path opens and validates the configured database, runs and
validates migrations, then binds its listener; a database/schema/migration
failure aborts before that bind and never falls back to SQLite. The embedded
`serve_listener` paths receive an already-open database and a caller-owned,
already-bound listener, then run the same migration preparation before
coordination/tasks or accepting traffic; they cannot order the caller's prior
bind.

A valid multi-mode instance (operator-public profile, PostgreSQL backend, and
compiled `postgres` feature) also uses the existing v88 coordination store for
shared capacity permits. The router acquires a shared permit set after M003's
local lease and the probe check, before shared hard-quota reservation and
upstream submission. Permit usage is tied to the current unexpired node lease
and fencing epoch; database-time expiry, renewal, and bounded cleanup recover
permits after failure. A store or lease failure fails closed for new attempts,
while an already-admitted stream may drain during lease loss. Single mode and
SQLite retain the process-owned in-memory registry and run no shared capacity
SQL.

Global background tasks use a separate fenced PostgreSQL leader lease per
task kind, with one code-owned 60-second database-time TTL and a derived
TTL/3 (20-second) renewal cadence in the coordination owner; no schema or
configuration leaf carries the cadence. The supervisor renews during an active
callback, aborts the callback and reports `LeaderUnavailable` on renewal
failure, and aborts/awaits the renewal task on every callback exit. A follower
can acquire only after database-time expiry and a stale holder cannot renew,
release the new holder, or commit a fenced write. Failover is bounded by the
lease window only while database time and the scheduler are healthy; an outage
or host stall prevents both renewal and takeover. Mixed-version fleets may
observe different TTLs until all nodes are upgraded together. The same leader owns the
fenced `billing_delivery` callback's bounded duties (plan-period expiry,
settlement delivery, top-up delivery, and billing diagnostic summary refresh),
so only one node advances or publishes the diagnostic snapshot at a time. The
snapshot is derived diagnostic state; strict money and auth state is never
lease-cached, and no request handler scans full billing history.

Shared admission fairness and raw-body reservation coordination use
namespace-scoped hashed advisory keys (M032). Independent principals do not
serialize behind one global coordination lock, while a configured exact global
fairness limit still serializes its own global token bucket by contract. A
new tracked fairness or raw-body principal takes a narrow namespace gate so
concurrent first-time principals cannot exceed `max_tracked_principals`;
existing-principal operations do not take that gate. The gate pre-lock is
acquired before `BEGIN`, so the serializable snapshot still follows every
lock wait. Lock keys carry namespace + hash, not raw principal identifiers.
Limits, refusals, retry-after values, node-lease fencing, the five-second
`lock_timeout`, and residual-lock cleanup are unchanged; this is a lock-scope
correction, not a capacity claim.

Shared authentication throttles follow the same keyed-lock discipline (M036):
login account/IP, registration, and personal-token operations lock hashed
namespace keys instead of one global auth lock, while exact limits, windows,
bucket capacity, oldest-row eviction, typed verdicts, HTTP statuses, CSRF and
cookie behavior, and `Retry-After` stay unchanged. New or expired keys take
only the narrow login-bucket or registration-bucket namespace gate before
`BEGIN`; existing active keys do not. Shared throttle state remains fenced by
the live node lease and fails closed, and single mode/SQLite keeps the
process-local throttle. Each serving process also owns one Argon2 hash/verify
worker budget derived from available CPU parallelism, clamped to 2–8 workers
with roughly 19 MiB per active worker (at most about 152 MiB at the ceiling)
and a bounded five-second permit wait that returns the existing typed refusal
when saturated. There is no configuration or environment knob, permits stay
owned by the blocking worker across caller cancellation, and no capacity
envelope is claimed; representative hardware measurement remains M038's job.
A mixed-version fleet keeps the same throttle rows and policy, but upgrading
all nodes together is needed for uniform lock scope and worker budgets.

## Installation

### `scripts/install.sh`

Binary-first one-shot installer for the verified GitHub raw executable. Fresh
current-native installs resolve the matching raw asset from the stable
`SHA256SUMS` sidecar, verify SHA-256 before execution, staged self-check, and
commit atomically as `standalone-rust` without Python, uv, pipx, pip, Cargo,
or a source checkout. Existing native installs delegate to `eggpool update`
and retain their owner; legacy Python-era installs use their owning manager.
It recognizes existing package manager and standalone installations, refuses
ambiguous ownership, collisions, unsupported targets, and unsafe
symlink/special-file destinations, and preserves configuration (seeding only
after the command is committed and verified). Ordinary standalone updates
remain standalone; `--adopt-standalone` is an explicit advanced migration to
 wheel ownership only. Native releases start at `NATIVE_RELEASE_VERSION =
"0.8.3" (`rust/src/operations/update.rs`; `rust/Cargo.toml` `version =
"0.8.3"); historical Python versions are catalogued exact-only targets and
never the default.

## Operational tooling

The `scripts/` directory (28 `.py` modules besides `__init__.py`, plus
`install.sh`/`smoke_codex_compat.sh`) and `tests/tooling/` (31 `.py` files:
30 `test_*` modules plus `__init__.py`) contain release,
package-boundary, installer, portability, and qualification tooling only.
There is no Python runtime fallback; never import the retired application.
The most relevant commands are
`qualify_quick_installer.py`, `validate_runtime_package_boundary.py`,
`validate_release_workflow.py`, `build_release_artifacts.py`,
`build_connect_artifacts.py`, `inspect_connect_artifact.py`,
`create_release_manifest.py`,
`validate_release_artifacts.py`, and `verify_published_release.py`.

The native wheel is defined by `packaging/pypi/pyproject.toml` (metadata plus
executable/assets only; `Requires-Python >=3.11` is package-manager
compatibility, not a production interpreter dependency). The repository-root
`pyproject.toml` is tooling-only (`project_role = "repository-tooling-only"`,
`package = false`).

Release footprint qualification keeps the reviewed Maturin 1.14.1 setting
in `packaging/pypi/pyproject.toml`
`strip = false` / `--strip false` unless an otherwise equivalent stripped
artifact passes executable, wheel, runtime, manifest, and target qualification.
ThinLTO is an ephemeral comparison only; it is not enabled in the Cargo release
profile without reproducible size/runtime benefit and complete supported-target
qualification. SBC characterization is descriptive, not hardware-CI or a
release threshold.

The separate `scripts/qualification_public_scale.py` runner is tooling-only: it
records a three-topology finite/paced-stream matrix and failure scenarios, runs
the bounded functional smoke, and owns the additive M038 capacity-audit mode.
`--functional-only` checks rendered fixtures with the shipped parser and only
starts a local SQLite health smoke; PostgreSQL stops after parser validation so
no non-disposable database is contacted. `--capacity-audit` renders the M038
SQLite or PostgreSQL multi-node fixture to private temporary paths with unique
loopback ports, starts the shipped binary and controlled loopback provider and
billing fixtures, and exercises the six cross-surface scenarios (admission
coordination and node-lease loss, settlement/top-up drain and leader failover,
operator/billing reads, public surfaces, authentication throttles and hash
workers, and financial write concurrency) with machine-readable correctness
audits. Representative mode also runs the existing 51-cell matrix against the
operator-supplied PostgreSQL endpoint for PostgreSQL cells.

Capacity evidence is classified only from observed host, PostgreSQL probe,
database-environment-name, clean-commit, and binary facts; the report validator
recomputes the class and rejects a forged or inconsistent report. The mode
writes schema `qualification-public-production-capacity.v1` under
`artifacts/qualification/public-production-m038/` by default, uses the shared
fail-closed sanitizer/validator before publication, reaps every child with
bounded teardown, aborts without a report on cleanup or validation failure, and
withholds a scenario capacity fact on any failed correctness audit. A
developer/functional run stays `functional_only`/`qualification_failed` with
`qualification_evidence: false`; representative execution requires Linux host
facts, a real PostgreSQL service, and a clean commit, and remains an operator
step. Measured limits, residual degradation, and explicit unmeasured surfaces
will be recorded in `docs/deployment.md` only from the retained representative
report. Missing capacity evidence stays blocked/not-run. This tool does not
replace `qualification_sbc.py` or weaken its physical Linux/aarch64 refusal;
see the retained [M009 result](../artifacts/qualification/public-production-m009/README.md).

## Desktop helper release pipeline

The release workflow builds the proxy wheel/raw pairs (Linux x86_64/aarch64,
macOS arm64; exactly three raw artifacts) plus four `eggpool-connect` helper binaries (same three targets
plus Windows x86_64) from the same clean tag commit. Helpers build with plain
Cargo (`scripts/build_connect_artifacts.py`, never Maturin; target classes in
`scripts/inspect_connect_artifact.py::CONNECT_TARGETS`) and upload as
`connect-*` CI artifacts so they cannot mix with the wheel pipeline; the
aggregate job stages the reviewed `packaging/connect/` bootstraps
(`eggpool-connect.sh`, `eggpool-connect.ps1`) next to
them, binds everything into the manifest `connect_artifacts` section
(`scripts/create_release_manifest.py --connect-artifact-dir`), validates
digests (`scripts/validate_release_artifacts.py --connect-artifact-dir`),
and publishes the exact bytes under `dist/publish/connect/` with
`SHA256SUMS`. The checked-in `packaging/release/release-manifest.json`
carries exactly three proxy artifacts (`kind = "eggpool"`: Linux
x86_64/aarch64, macOS arm64) plus a `connect_artifacts` list (four
`kind = "eggpool-connect"` helper executables plus two
`kind = "connect-bootstrap"` helper assets, `eggpool-connect.sh` /
`eggpool-connect.ps1`, typed separately from the proxy triple). An absent
or empty `connect_artifacts` list remains valid for a proxy-only bundle.
Nothing is rebuilt in a publish job. Each bootstrap block verifies SHA-256
against the release `SHA256SUMS` before executing anything. The Windows helper is a
desktop-only asset and never implies Windows proxy support; the proxy matrix and its validators are unchanged, and
`validate_release_workflow.py` scopes the word “windows” to the single
helper build job so a helper binary can never read as proxy support.
macOS x86_64 was evaluated and deferred: no Intel runner exists to
execute-qualify that binary, and publishing an unexecuted binary would
violate the per-target qualification rule (Intel Mac operators build the
 helper from source with `cargo build --bin eggpool-connect --release`).
See `docs/releasing.md` for the release/rollback operator boundary.

## Release workflow validation

`scripts/validate_release_workflow.py` owns the release workflow contract and
covers three release-related workflows: `.github/workflows/release.yml`,
`.github/workflows/qualification-release-artifacts.yml`, and
`.github/workflows/qualification-public-release.yml`. The release workflow
keeps the full publication contract (tag trigger, pinned actions, separated
publish authority, exact-bundle PyPI recovery); the two qualification
workflows keep the derived-version contract (dispatch-only, read-only, no
repository secrets). `.github/workflows/ci.yml` invokes the validator for all
three on every push and pull request, so a drift in the release contract is
caught in ordinary review instead of only when a tag is about to publish. The
single-file invocation `scripts/validate_release_workflow.py
.github/workflows/release.yml` still works and is what `release.yml` itself
runs.

The shared rule is the derived version. A covered workflow must take its
version from the repository's version authority
(`scripts/validate_release_identity.py`, which resolves the release catalog
and cross-checks `rust/Cargo.toml`), publish it as a job output, and consume
it in the artifact globs and the version assertions. A catalogued EggPool
version literal in any covered workflow fails validation, and a workflow that
omits the version gate fails validation. The release identity rules, the
publication gate, the action pins, the release artifact format, the manifest
schema, and the installed-owner detection are unchanged.

`artifacts/qualification/` is retained closure evidence, not generated
output: the closure records cite the qualification runs and two committed
tooling tests read them. The `.gitignore` rule is narrowed accordingly, so
the ignored generated run output and the tracked evidence no longer overlap.
The same reasoning applies to the dashboard parity tooling's default report
paths under `migration-rs/closure/qualification/`, which are tracked so a
clean clone resolves them.

## Native tests (not a runtime fallback)

Native tests live in `rust/tests/` (57 targets, serial
`--test-threads=1`), including `build_manifest.rs`. Coordinator coverage is
`coordinator_c007`–`c011` plus `c013`–`c014`: there is no `coordinator_c012`.
`unsafe_code = "forbid"` is a repo invariant (`rust/src/lib.rs`,
`rust/Cargo.toml`, both portable crates).

## Systemd Integration

The deployed unit lives at `deploy/eggpool.service`. CLI-rendered snippets
are owned by `rust/src/operations/deploy.rs` (`render_production_systemd` and
related renderers for personal/production layouts, logrotate, and cron). The
production unit and renderer share a directive-level hardening contract guarded
by `rust/tests/operations_o009.rs`; the guard permits only the documented
`ExecStart` and `ReadWritePaths` differences. The rendered `ExecStart` adds
`--verbose`, and its writable paths additionally include `/var/backups/eggpool`
for the production backup-cron layout. The tracked unit retains its narrower
writable-path set. The tracked artifact also carries environment settings,
start-limit directives, and the SIGHUP-is-not-reload comment. Do not copy a unit
from this document; read `deploy/eggpool.service` or regenerate via the CLI.

## Configuration

### `config.toml`

Runtime configuration. Selected sections (see `rust/config.example.toml` and
`rust/src/config.rs` for the full contract):
- `[server]` — host (canonical default `0.0.0.0` for LAN access; the SBC
  profile deliberately overrides to loopback-only), port (`11300`), and
  compatibility/diagnostic settings
- `[upstream]` — default upstream settings
- `[database]` — SQLite path, WAL mode
- `[routing]` — fairness mode/epsilon/scope, plus `[routing.wire_negotiation]` and `[routing.trace]`
- `[models]` — collapse_models, catalog withdrawal
- `[providers.<id>]` — per-provider config
- `[transcoder]` — protocol transcoding
- `[limits]` — request/media/token bounds
- `[pricing]` — accounting-only pricing catalogs
- `[readiness_probe]` — readiness gating
- `[model_info]` — bounded local provider-catalog materialization, TTL/cap settings, operator facts, and inert external-source declarations (three retired keys tolerated through 0.9.0)
- `[update_checker]` — background freshness probes
- `[dashboard]` — theme, auth policy (public read-only by default; inference,
  integration, and runtime/update/status routes stay authenticated)
- `[metrics]` — buffering, flush modes
- `[security]` — header redaction and exact trusted reverse-proxy peers
- `[backup]` — automatic backup schedule
- `[model_overrides]` / `[model_capabilities]` / `[model_routers]` — per-model and semantic routing policy

### `.env`

API key storage. Never committed.

## Live Reload

`eggpool rehash` applies supported changes without restart:
- Control socket at `<runtime_dir>/eggpool.sock`, resolved by the native path helpers from `$EGGPOOL_RUNTIME_DIR`, suitable `$XDG_RUNTIME_DIR`, private state, and UID-scoped `/tmp` fallbacks. The server requires the runtime directory to be an owner-only `0o700` directory and the socket to be an owner-only `0o600` socket.
- Live vs. restart-required is owned solely by `rust/src/config_reload_policy.rs::classify_transition`. Mutation paths classify before atomic replacement and `rust/src/reload.rs` reclassifies server-side before generation publication; mixed transitions are wholly restart-required. Do not maintain a separate field list here.
- JSON output pinned at 9 keys

## Monitoring

### Dashboard

Self-updating HTML dashboard with 50 named theme files plus a built-in default (51 choices in `THEME_NAMES`):
- `/` — Overview
- `/accounts` — Account health
- `/models` — Model catalog (plus `/models/{*model_id}` detail)
- `/latency` — TTFT/latency breakdown
- `/events` — Operational events
- `/timeseries` — Usage timeseries
- `/bandwidth` — Transfer totals
- `/pings` — Catalog probe history
- `/reliability` — Attempts and retry distribution
- `/routing` — Routing decisions and selection distribution
- `/traces` — Recent requests
- `/runtime` — Runtime snapshot
- `/cache` — Cache observations
- `GET /api/stats/summary` — JSON summary for the selected period

### JSON API

Comprehensive stats endpoints under `/api/stats/`.

### CLI Diagnostics

- `eggpool accounts explain` — routing eligibility
- `eggpool modelinfo` — bounded local model-info reads and refresh plus operator fact, benchmark, and visibility maintenance
- `eggpool stats` — statistics commands
- `eggpool status` — concise proxy/provider health (one row per provider)
- `eggpool runtime-status` — detailed process/runtime diagnostics

### Manual SBC characterization

The existing `scripts/qualification_sbc.py` runner is the sole tooling
boundary for target-class evidence. It refuses non-Linux/non-aarch64 hosts or
hosts without a device-tree board model, uses a private temporary root and a
loopback-only provider, and records no request/response content or
credentials. Ordinary qualification (default, no `--benchmark-samples`) keeps
the Q008 `runtime-q008.v1` contract with the aggressive lifecycle fixture
(`tests/tooling/fixtures/qualification/sbc.toml`). The optional
`--benchmark-samples 30` mode must use the benchmark-only fixture
(`tests/tooling/fixtures/qualification/sbc-benchmark.toml`), which mirrors the
low-wear steady-state profile; it runs bounded native finite, native Responses
streaming, translated Responses-client streaming requiring downstream
`response.completed` plus fixture Messages-path proof, and fixed
client-concurrency-4 finite observations, with aggregate timing, process CPU,
RSS/VmHWM, database/WAL, cadence facts, and ownership-state snapshots under
the extended `runtime-q008.v2` contract. Run it three times
from fresh roots on the same physical board; it is descriptive and non-gating.
The diagnostic-only `--diagnose-finite-tail 10..=200` flag (default off,
requires benchmark mode) appends 60 sequential native finite requests with
monotonic provider-boundary phase timing plus a 30-request direct-provider
control, scalar-only with no p99. On Pi 5 it localized the finite tail to the
pre-provider durable publication / SQLite / storage path (Outcome 1): the
slowest request was pre-provider dominated in all three runs with a stable
direct control, and one RAM-backed temporary-root run removed the tail
entirely. A narrow database/publication follow-up is the only justified next
step; Tokio, routing-lock, and streaming keeps stand.

Plan 238 provides that follow-up's diagnostic tooling without changing the
runtime. `--diagnose-publication-storage 20..=200` uses the benchmark fixture
without the standard benchmark corpus, waits for task quiescence, records
bounded WAL-header/file-size and task-tick scalars, and preserves the same
provider-boundary phases plus direct-provider control. Supplying
`--diagnostic-database-dir DIR` places only the database, WAL, and SHM files
in a temporary child of `DIR`; the runner cleans it up and does not publish
the path. Run three fresh-root MMC passes first, then three database-only
temporary-filesystem passes if the tail reproduces. Treat missing physical
SBC or tmpfs dimensions as `not measured`; any runtime change requires a new
plan.

Plan 239's publication-phase mode is also qualification-only. Build a separate
candidate with the non-default `qualification-db-diagnostics` feature, run
`--diagnose-publication-phases` for the 60-request H0 baseline, and use
`--qualification-wal-autocheckpoint-pages 0` for H1. H2 at `256` is conditional
on the observed H0/H1 result. The feature is never enabled by release/package
workflows; its in-memory records and authenticated runtime projection are not
operator capabilities. Preserve the ordinary release candidate separately and
record unavailable physical dimensions as `not measured`.

Hosted ARM VMs, emulation, Rosetta/translation, and cloud ARM instances are
not physical SBC evidence. If the translated fixture route is not accepted or
a measurement dimension is unavailable, record `not measured`; do not weaken
the runtime capability contract. See [Plan 235](../plans/235-physical-sbc-target-class-benchmark-pass.md)
for the fixed corpus and historical numbers, and [Plan 236](../plans/236-physical-sbc-benchmark-evidence-corrective-pass.md)
for the corrected fixture/terminal/schema pass that supersedes Plan 235's
timing and translated-stream interpretation while preserving its
resource-convergence evidence. See [Plan 126](../plans/126-provider-backed-sbc-characterization.md)
for the earlier provider-backed closure.

## Backup

Automatic backup task (zip archives):
- Config files
- Database
- Scheduled via `[backup]` config
- Disabled in the copyable low-wear SBC profile unless explicitly enabled
- Runtime snapshot, archive assembly, and retention pruning run on blocking workers (`spawn_blocking`), with chunked cancellation-aware copy and remove-on-timeout cleanup; the 60s budget covers the whole create

## Key Invariants

- `eggpool rehash` serializes reload transactions (one at a time)
- `reload_in_progress` uses the stable reload-busy exit code
- `eggpool connect`/`logout` don't silently restart
- Daemon mode is default for `eggpool serve`
- `--verbose` for foreground mode
- The single fenced `billing_delivery` tick drains bounded settlement and top-up pages concurrently under fixed code-owned in-flight/page limits and per-duty shares, and advances at most one bounded diagnostic-summary page per incomplete scan; the bounds are not configuration leaves and imply no throughput or delivery-latency guarantee. Ambiguous deadline/cancellation/lease-loss sends remain pending and retry under the same idempotency key, and a complete diagnostic snapshot is published only when all three scans of one pass finish.
