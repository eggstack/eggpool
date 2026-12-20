# Deep Dive: Background Tasks

Back to [Architecture](README.md). See also [overview.md §10](overview.md) and [Runtime](deep-dive-runtime.md).

## Ownership

`rust/src/task_supervisor.rs` is the sole owner of supervised task handles, callback registration, task-spec diffs, and bounded task shutdown. `ProcessRuntime::task_supervisor` holds the single process-owned `RuntimeTaskSupervisor`; `ReloadService` stages `PreparedTaskDiff` values against it, and `close_runtime_resources_until` shuts it down inside the foreground deadline. Business logic lives in callbacks (`TaskCallbackRegistry`); the supervisor owns only scheduling and lifecycle state.

## Task description and ownership

`RuntimeTaskSpec { name, interval_s, initial_delay_s, run_immediately, timeout_s, ownership, enabled, description, reloadable_fields, generation_dependencies, process_dependencies, callback_kind }` is the immutable, secret-free task description. `TaskOwnership::{Process, ActiveGenerationLeased}` (plus reserved `Unsupported`, rejected before commit) decides what one tick receives: `TaskTickContext::Process` runs with a process marker and survives generation swaps, while `TaskTickContext::Generation(lease)` acquires a fresh active-generation lease per tick and drops it before the next sleep. No long-lived loop ever captures a generation.

## Eight-row inventory

`RUNTIME_TASK_NAMES` contains eight rows; `runtime_task_inventory()` sets defaults and `runtime_task_specs_for_config()` applies config gates (disabled rows stay visible for deterministic diffs but own no loop):

| Name | Task ownership | Default cadence | Gate | Multi-mode scope |
|---|---|---|---|
| `catalog_refresh` | generation-leased (`ActiveGenerationLeased`) | 300s, no delay, not immediate | `models.refresh_interval_s` (0 disables) | global; leader lease |
| `retention_cleanup` | generation-leased (`ActiveGenerationLeased`) | 86400s, no delay, not immediate | `metrics.cleanup_interval_s`; one tick guarantees it retires eligible rows up to `metrics.cleanup_max_rows_per_pass`, stops on the target, an empty eligible set, or the maintenance time budget, also retires model-info observations past `[model_info].known_ttl_s` and browser sessions that can no longer authenticate (revoked, expired, or idle beyond the shared twelve-hour window), and records the rows it retired in the runtime retention projection | global; leader lease |
| `checkpoint` | process | 60s (`CHECKPOINT_POLL_INTERVAL_S`), immediate | enabled only with SQLite; disabled under PostgreSQL | node-local |
| `metrics_flush` | process | 30s interval, 5s delay, not immediate | skipped when `metrics.write_mode = "immediate"` | node-local; runs on every node |
| `security_events` | process | 1s, immediate | always on | node-local; runs on every node |
| `update_checker` | process | 86400s, immediate | `update_checker.enabled` (plus `include_update_checker` caller gate) | global; leader lease |
| `automatic_backup` | process | 86400s interval, 300s delay, not immediate | `[backup].enabled`/`interval_s`/`startup_delay_s`; disabled under PostgreSQL | node-local |
| `billing_delivery` | generation-leased (`ActiveGenerationLeased`) | 15s, no delay, not immediate | `public-paid` with deliverable billing, allowance accounting, or configured top-ups | global; leader lease |

`catalog_refresh` is also the bounded model-info enrichment opportunity; there is no separate model-info scheduler.

Global scope is independent of `TaskOwnership`: `catalog_refresh`,
`retention_cleanup`, `update_checker`, and `billing_delivery` acquire
PostgreSQL leader leases with fencing epochs in multi mode; node-local tasks
run on every node. `metrics_flush` and `security_events` record a node-scoped flush-event
identity after each successful batch. The event key includes a per-task
sequence, and the database uniqueness scope includes `node_id`, so repeats of
the same key are idempotent without collapsing identical keys from different
nodes. PostgreSQL disables
SQLite checkpoint and automatic-backup tasks; backup and PITR remain
operator-owned.

## Scheduling and supervision

Scheduling is fixed-delay: the next interval starts after the previous tick completes (`run_task` records `TaskOutcome`: `Success`/`Error`/`TimedOut`/`Panicked`/`GenerationUnavailable`/`Cancelled`, then waits). Generation-leased ticks call `manager.acquire()` fresh every tick, run as `TaskTickContext::Generation(lease)`, drop the lease before the next sleep (never retained across ticks), and exit quietly on `ShuttingDown`; admission closure during a staged swap surfaces as `GenerationUnavailable`, never as fabricated success. `prepare_diff` validates specs (names, intervals, callback capabilities, ownership) and pre-allocates callback/channel state; `commit` applies only added/removed/rescheduled rows; `rollback` discards a staged diff synchronously, while `rollback_committed` restores the pre-commit set after a late SQLite compensation. `TaskTransition` and `TaskShutdownReport` are the bounded, secret-free evidence.

## Callbacks

`TaskCallbackRegistry::with_checkpoint` registers the opportunistic WAL-maintenance tick (idle ticks skip via one in-memory transaction counter; busy-gate ticks defer via `try_acquire` rather than queueing). `with_generation_maintenance` adds catalog refresh and retention cleanup; catalog SQL belongs to `db/domains/catalog.rs`, and bounded cleanup SQL belongs to `db/domains/retention.rs`. `register_metrics_flush` (via `operations/metrics.rs::MetricsWriteCoalescer`), `register_update_checker` (via `operations/update.rs::UpdateCheckerState`, check-only probes), and `register_automatic_backup` (re-resolves config per tick so reloads change directory/retention without capturing a retiring generation) complete the set. `capability_inventory` keeps deferred rows explicit instead of silently installing no-ops.

Only the non-default persistence M007 qualification feature lets the existing
checkpoint task also wait for a coalesced successful-commit notification;
the configured timer remains its fallback and cancellation still joins the
same supervised task. Ordinary builds and disabled M007 runs keep timer-only
scheduling. See the M007 plan and closure record for qualification details.

## Checkpoint qualification context

Persistence M004 (`plans/closure/persistence/004-status.md`, closed against HEAD `8113d264`) collected 14 accepted Pi 5 / ext4 / MMC physical artifacts and rejected the periodic 60s/256-frame checkpoint strategy on the target class: maintenance ticks do not fire inside short finite bursts, so the foreground publication `COMMIT` still owns the 1000-page automatic-checkpoint ceiling. The landed mechanism is retained as additive-safe per Plan 240 §9 with no constant retune authorized. M003 then tested commit-driven wakeups on that same gate/worker; it removed publication-COMMIT tails but transferred 1.88–3.30 second stalls into finalization gate wait and was reverted. M007's dedicated-checkpointer qualification and M008's PERSIST/EXTRA qualification were subsequently rejected on Pi 5/MMC evidence. Ordinary builds retain one connection/gate/worker on WAL/NORMAL; see the [M007 closure](../plans/closure/persistence/007-pi5-qualification.md) and [M008 closure](../plans/closure/persistence/008-status.md).

## Invariants

- One supervisor, fixed-delay loops, per-tick leases; generations are never captured.
- Task inventory and operational profiles are bounded diagnostics, not a performance benchmark or runtime authority.
- Backup and metrics tasks use bounded queues and report failures without losing the active generation.
- Shutdown joins supervised work before generation close and database close.

## Verification

```bash
cargo test --manifest-path rust/Cargo.toml --test runtime_lifecycle_r005 -- --test-threads=1
cargo test --manifest-path rust/Cargo.toml --test catalog_refresh -- --test-threads=1
cargo test --manifest-path rust/Cargo.toml --test operations_o002 -- --test-threads=1
```
