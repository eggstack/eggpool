# Deep Dive: Runtime and Process Management

Back to [Architecture](README.md). See also [overview.md §§2,10](overview.md), [Control](deep-dive-control.md), and [Background](deep-dive-background.md).

## Ownership

- `rust/src/runtime.rs` adapts CLI commands to `operations/*` services; it owns prompts, presentation, and exit-code mapping only.
- `rust/src/operations/lifecycle.rs` composes start/stop/restart/ensure-running/watchdog workflows over `process.rs`, `paths.rs`, and `control.rs`.
- `rust/src/server/mod.rs` owns the pre-bound listener, route assembly, shared `AppState`, auth, body admission, signals, and shutdown reporting. Downstream HTTP/1 transport is EggServe-owned (`eggserve-server =0.4.0`, `tower` feature).
- `rust/src/runtime_lifecycle/` owns the generation state machine; `rust/src/task_supervisor.rs` owns supervised background tasks; `rust/src/reload.rs` plus `rust/src/config_reload_policy.rs` own live publication.
- `rust/src/operations/status.rs` owns the compact proxy/provider health snapshot (shared readiness evaluation with `readyz`, no outbound probes).
- `rust/src/db/mod.rs` is the persistence facade; typed SQL owners live under `rust/src/db/domains/`, with shared repository DTOs in `rust/src/db/types.rs`.

## Process model

`eggpool serve` runs one native process on Tokio's `current_thread` runtime (`rust/src/main.rs`). `[server].threads` remains a validated compatibility key in diagnostics but does not select Tokio workers; its reload disposition stays restart-required. The performance campaign keeps the single-thread runtime, streaming bridge, SQLite gate, and routing lock unless comparable loopback evidence justifies a narrow change.

## Shared coordination selection

Configuration validation accepts `cluster.mode = "multi"` only with an
operator-public deployment profile, `[database].backend = "postgres"`, and
the compiled `postgres` feature. `cluster.mode` is restart-required so a
running process cannot switch between local and shared limiters.
`ProcessRuntime::start_coordination` leaves `single` mode on its existing
process-local implementations; in `multi` it constructs
`SharedCoordination` before serving and installs it for the process and task
supervisor.

Each multi-mode process generates its own node ID and maintains a
database-time node lease with a 30-second TTL (renewed at most every ten
seconds while task ticks run). The renewal task is the sole writer of the node
lease row, under the exclusive node session lock; hot coordination operations
take a shared node lock and verify holder, epoch, and expiry read-only. If
renewal does not run within the TTL, operations fail closed with the lease-lost
classification rather than extending the lease; `consume_token_rate` is the
documented point-in-time exception inside the READ COMMITTED publication
transaction. Session lock modes, per-slot prepared-statement caches, lazy
identity lookup, expiry-filtered reads, and the bounded prune are owned by
[database](deep-dive-database.md). A restart creates a new process identity;
the old lease expires. Startup diagnostics report only cluster mode, node ID,
backend, schema version, and coordination status; they do not include the
database URL or credentials. Global task leadership is a separate fenced
lease with a code-owned 60-second database-time TTL and derived 20-second
renewal cadence, described in [Background](deep-dive-background.md).

## Server transport boundary

`serve_listener` builds the Axum router, derives `eggserve_runtime_config`, chains `Server::builder().runtime(config).from_listener(listener).build()`, wraps the router with `TowerToEggserve::with_policy` using `RequestBodyPolicy::Stream { max_bytes: 1 GiB }` (`EGG_SERVE_REQUEST_BODY_LIMIT`), and drives it with `start_with_service`. The handle splits into a shutdown control plus passive typed completion (`into_parts` / `completion.wait()`). EggServe owns HTTP/1 parsing, connection admission, and bounded drain: at most 1024 connections and 1024 in-flight requests, explicit header/parser ceilings, and a five-second graceful connection drain inside the ten-second foreground deadline (`GRACEFUL_SHUTDOWN_TIMEOUT`). Those transport ceilings and the `current_thread` runtime are ADR-0039/ADR-0040 capacity facts and remain unchanged. PostgreSQL pool saturation (`DatabaseError::BackendBusy`) maps on direct publication/finalization paths to `503` with `Retry-After: 5` and the stable `service_busy` code; generic database failures, SQLite busy, and internal errors keep their existing status, and no shared capacity queue or retry engine is introduced. See the scaling and overload boundaries in [deployment.md](../docs/deployment.md).

`build_router` (`rust/src/server/mod.rs:1033-1090`) always mounts health/readiness (`/v1/healthz`, `/v1/readyz`), `/v1/models`, the authenticated integrations/profile plus runtime/update/status projections (`/api/integrations/v1/profile`, `/api/stats/runtime`, `/api/stats/update`, `/api/status`), the four inference routes (`/v1/chat/completions`, `/v1/messages`, `/v1/responses`, `/v1/responses/compact`), and `/static/*`. Dashboard pages (`/`, `/accounts`, `/models`, `/models/{*model_id}`, `/latency`, `/events`, `/timeseries`, `/bandwidth`, `/pings`, `/reliability`, `/routing`, `/traces`, `/runtime`, `/cache`) and the observability JSON (`/api/stats/summary`, `/api/stats/transcoding`, `/api/stats/cache-observability`, `/api/stats/canonical-request-segmentation`, `/api/stats/cache-stability`, `/api/stats/request-shaping`, `/api/timeseries`, `/api/timeseries/grouped`) mount only when `dashboard.enabled`.

Inference handlers (`rust/src/server/inference.rs:119-154`) make exactly one `coordinator::endpoints::execute_endpoint` call per request (`rust/src/coordinator/endpoints.rs:777`); `execute_finite` (`endpoints.rs:750`) and `execute_stream` (`endpoints.rs:929`) are thin wrappers over it, and `/v1/responses/compact` uses the finite-only `execute_compact_finite` (`endpoints.rs:865`).

## Local process lifecycle safety

`rust/src/operations/process.rs` owns the local process primitives, including the rules below. `rust/src/operations/lifecycle.rs` composes them into the start/stop/restart/watchdog workflows; `rust/src/runtime.rs` maps them onto CLI exit categories.

**Lock ownership.** The watchdog start guard (`<state>/eggpool.ensure-running.lock`) is published with an exclusive create-new, so only one start enters the guarded section. The file may be removed only when it was read successfully and either names an owner that is confirmed absent or names no owner at all. An unreadable file and a file whose contents do not parse yield an *undeterminable* owner: they are reported as `ProcessError::LockHeld` and the file is left in place, never treated as stale. An **empty** file is a separate case: a publisher creates the file before it writes its owner into it, so an empty file names no owner and is a publication that never completed. An empty file is therefore reclaimable, and the reclaim is closed against both races — the reclaiming process re-reads the file after moving it aside and restores it if a publisher named an owner in the meantime, and the publishing process confirms that the path still names its own file after it writes and reports `ProcessError::LockHeld` rather than claiming ownership if it does not. The removal of a stale owner is closed against the time-of-check-to-time-of-use window the same way: the stale file is moved aside with an atomic rename, its file identity is re-verified against the identity observed at read time, and only that verified file is deleted. A lock published by another process after the ownership check is therefore moved back to its original name and the acquisition fails with a held lock. A lock that vanishes between the observation and the removal is free, not held. The genuine stale case still recovers, and the start path never blocks.

**Checked deadlines.** `operations::process::checked_deadline(Duration) -> Result<Instant, ProcessError>` is the single deadline helper owned by the local process lifecycle. `Instant::now() + duration` panics when the result is not representable, so every local-lifecycle deadline is computed through the helper and each caller converts `ProcessError::Deadline` into its own existing failure category: `LifecycleError::Process` for the watchdog start confirmation, `ServerError::Process` for the server shutdown deadline, the forced flag for `RuntimeManager::close_for_shutdown`, and the timed-out flag for `RuntimeTaskSupervisor::shutdown_with_timeout`. `rust/src/server/mod.rs` and `rust/src/runtime_lifecycle/manager.rs` consume the helper as a stable contract; they do not own it.

**Non-finite seconds.** The floating-point seconds conversions in `rust/src/runtime.rs` reject non-finite and out-of-range values instead of coercing them. `lifecycle_timeout` rejects a non-finite, non-positive, or out-of-range timeout through the existing validation exit path, and the status duration renderers reject a non-finite or out-of-range seconds value through the existing unknown-value rendering, so a `NaN` never reads as a zero delay and an infinite value never saturates to the `u64` maximum.

## Runtime generations

`rust/src/runtime_lifecycle/` splits by ownership, re-exported from `mod.rs` so callers never depend on file layout:

- `process.rs` — `ProcessRuntime`: database handle, affinity, wire resolver, task supervisor, metrics coalescer, update-checker state, and the process-owned `CapacityRegistry` (`capacity_registry()` clones the same handle for every generation). Built via `new` / `new_with_config` / `with_config_path_and_config` (and `with_config_path_and_config_without_backup` for short-lived operator generations that resolve config-adjacent secrets without registering the automatic-backup callback).
- `generation.rs` — `RuntimeGeneration` (immutable snapshot: config, digest, inference state, provider pool, finalization), `RuntimeGenerationFactory::prepare` / `prepare_with_durable_accounts` (single construction path), `PreparedGeneration` (`transfer` exactly once, `abort` with wire-preference rollback), `CandidateOwnership` (`Prepared`/`Transferred`/`Aborting`/`Aborted`).
- `lease.rs` — `GenerationSlot` (`GenerationSlotState`: `Active`/`Retiring`/`DrainingFinalization`/`Closing`/`Closed`/`FailedClose`), `GenerationLease` (pins one generation across awaits), `GenerationFinalizationGuard` (retained terminal reference, rejected once drain begins), `GenerationAcquireError`, `GenerationStageError`, `GenerationSwapError`.
- `manager.rs` — `RuntimeManager` (`ArcSwap` active pointer, publication epoch, retiring queue, retirement tasks): `acquire` (gated lease), `stage` (closes admission, transfers candidate), `StagedGenerationSwap` (`commit_pointer` → `accept` / `rollback`, plus `accept_during_shutdown` and fail-closed `fail_closed`), `schedule_retirement`, `close_for_shutdown`, `drain_retirements_with_deadline`.
- `recovery.rs` — `reconcile` plus `StartupRecoveryReport` / `StartupRecoveryError`.
- `diagnostics.rs` — secret-free projections (`RuntimeDiagnosticsSnapshot`, `ActiveGenerationDiagnostics`, `PublicationDiagnostics`, `RetiringGenerationDiagnostics`, `ReloadDiagnostics`, `TaskDiagnostics`, `ShutdownDiagnostics`, `RuntimeDiagnosticCounters`, `CapacityDiagnostics`).

State machine: `candidate built -> staged -> pointer committed -> accepted` (or `rolled back`); `old active -> retiring -> lease/finalization drain -> close -> retired`. Publishing a replacement never interrupts leases held on the retiring generation. Bounded constants in `rust/src/runtime_lifecycle/mod.rs:52-56`: `MAX_RETIRING_GENERATIONS` (4), `DEFAULT_GENERATION_CLOSE_TIMEOUT` (1s), `MAX_STARTUP_RECONCILIATION_PASSES` (1024). Slot states (`Active`/`Retiring`/`DrainingFinalization`/`Closing`/`Closed`/`FailedClose`) live at `rust/src/runtime_lifecycle/lease.rs:21-28`.

The capacity registry is process-owned and shared across generation handles:
a request queued on a capacity cap holds its generation lease across the
wait, so the wait adds at most `wait_budget_ms` to that generation's
retirement and waiters drain under the cap they admitted with before the old
generation closes. `RuntimeDiagnosticsSnapshot.capacity` carries the bounded
`CapacityDiagnostics` projection (rendered as the runtime panel's "Routing
capacity", with "No capacity activity recorded." when empty).

## Reload and publication

`rust/src/config.rs` owns TOML shape and validation. `config_reload_policy.rs::classify_transition` is the only reload-vs-restart authority: pure, deterministic, redacted; mixed changes are wholly restart-required; `[integrations].advertise_base_url` is `Live` profile output only and never changes the listen socket. `ReloadService` (`reload` / `reload_path` / `reload_bytes`) revalidates, reclassifies, builds the complete candidate, reconciles durable provider/account rows in a caller-owned transaction, stages task/wire deltas, commits pointer plus transaction, and retires the old generation. `ReloadResultCategory` (`Applied`/`Noop`/`RestartRequired`/`ValidationFailed`/`StaleDigest`/`Busy`/`RetirementBacklog`/`Aborted`/`CompensationFailed`) is the typed outcome; failure leaves the active generation and process-owned state unchanged.

## Background work and shutdown

`task_supervisor.rs` supervises fixed-delay `RuntimeTaskSpec` tasks (`rust/src/task_supervisor.rs:132-145`) with `TaskOwnership::{Process, ActiveGenerationLeased}` over the canonical inventory (`RUNTIME_TASK_NAMES`, `task_supervisor.rs:101-108`; specs at `:216-301`): process-owned (`checkpoint`, `metrics_flush`, `update_checker`, `automatic_backup`) versus generation-leased (`catalog_refresh`, `retention_cleanup`). Details in [Background](deep-dive-background.md).

Shutdown starts with quiesce (`ServerRuntimeHandle::request_shutdown`, `rust/src/server/mod.rs:584-609`: phase to `Quiescing`, admission closed via `manager.shutdown()` plus task-supervisor `begin_shutdown`). `serve_listener` (`server/mod.rs:927`) then runs EggServe control shutdown plus `completion.wait()`, then control-socket `close`. `close_runtime_resources_until` (`server/mod.rs:495-577`) continues with supervised-task `shutdown_with_timeout` on the remaining deadline, bounded metrics flush, body-task drain (aborted only when forced/timed out), generation-manager `close_for_shutdown`, and finally the process-owned database `close`. `ShutdownPhase` (`Running` → `Quiescing` → `Draining` → `Closing`/`ForcedClosing` → `Stopped`) and `ShutdownReport` (forced flag, leases/terminal references/body tasks at deadline, task counts, database outcome) are the bounded evidence.

## Recovery and diagnostics

Startup reconciliation is a one-shot bounded repair (`rust/src/runtime_lifecycle/recovery.rs:57`, max 1024 passes) of unfinished request, attempt, reservation, budget-hold, and billing-split rows; it never resurrects routing, quota, health, wire, or supervisor state. Within a live process, a cancelled finalization waiter is re-driven by `FinalizationSupervisor` rather than abandoned, and no new scheduler task or reconciliation cadence is added. `eggpool status` / `GET /api/status` expose the compact health snapshot; `eggpool runtime-status --json` and `GET /api/stats/runtime` expose the bounded redacted topology above. Diagnostics observe; they are never a second runtime authority. The additive top-level `finalization_supervisor` and `database_pool` objects on `/api/stats/runtime` project bounded scalar supervisor and PostgreSQL pool counters; each is `null` when the process has no active generation supervisor or the database has no PostgreSQL pool. The PostgreSQL `database_pool` snapshot is read from one coherent pool state, so `idle + in_use <= capacity` holds at every observation.

## Invariants

- One process, one `current_thread` runtime, one `ArcSwap` active generation.
- Complete validated candidates publish atomically; in-flight leases drain on the retiring generation.
- At most 4 retiring generations; failed closes stay resident for diagnosis (process exit may force them).
- Process-owned state is bounded, in memory, and secret-free (no credentials, prompts, raw bodies, cache keys).
- All transitions fail closed; startup repair is the process-death safety net.
- Only PostgreSQL `DatabaseError::BackendBusy` on a direct publication or finalization path maps to the `503` overload response with `Retry-After: 5`; generic database failures, SQLite busy, and compensation failures stay non-overload.
- The watchdog start guard is removed only for an owner that was read, parsed, and confirmed absent; an undeterminable lock is held and left in place, and a lock published during the stale decision is never deleted.
- Local lifecycle deadlines are computed through the checked-deadline helper; an unrepresentable interval fails closed through the caller's existing failure category and never panics.

## Verification

```bash
cargo test --manifest-path rust/Cargo.toml --test process_lock_ownership -- --test-threads=1
cargo test --manifest-path rust/Cargo.toml --test runtime_lifecycle_r002 -- --test-threads=1
cargo test --manifest-path rust/Cargo.toml --test runtime_lifecycle_r009 -- --test-threads=1
cargo test --manifest-path rust/Cargo.toml --test server_transport -- --test-threads=1
cargo test --manifest-path rust/Cargo.toml --test coordinator_publication -- --test-threads=1
```
