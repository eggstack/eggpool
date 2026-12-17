# Operations CLI Milestone 005 — Backup archive assembly off the reactor

Status: implemented

Repository baseline: `4571f26b` (branch `feat/routing-exposure-provider-family-correction`), schema head v86. The only working-tree change at baseline is the pre-existing dirty submodule `artifacts/eggpool-eggfetch-030`, which this milestone neither stages nor touches.

Source roadmap:

- `plans/subsystems/operations-cli-roadmap.md#milestone-005--backup-archive-assembly-off-the-reactor`

Long-term requirements:

- `plans/000-long-term-specification.md#2-end-state-invariants-normative` — a published backup is complete and atomic, and a failed or cancelled creation leaves no partial archive.
- `plans/000-long-term-specification.md#5-performance-posture` — the Tokio `current_thread` runtime, single SQLite gate, and streaming bridge stay unchanged; blocking work is moved off the reactor rather than widening the runtime.
- `plans/001-terminology-and-domain-model.md` — backup archive, snapshot, and operator surface vocabulary.

Applicable ADRs:

- None required. The archive format, members, permissions, collision naming, restore path, and backup timeout contract are unchanged in kind. The tenure of the SQLite gate during `database.backup_to` is explicitly unchanged; any change to that tenure or to the persistence boundary needs its own accepted decision and is not part of this milestone.

Primary class: polish

## 1. Objective

Asynchronous backup creation performs its synchronous filesystem and ZIP archive work on a blocking task instead of the Tokio `current_thread` reactor, so a multi-hundred-megabyte backup does not stall HTTP request handling, streaming polls, or other scheduled tasks while the staged snapshot is packed and synced. The automatic backup path's synchronous retention prune is moved off the reactor as well. Archive bytes, members, permissions, collision suffixes, atomic publication, timeout behavior, and restore semantics stay the same.

## 2. Why this milestone is ready

No hard dependency is open. The backup module already separates the async SQLite online-backup step from synchronous file and ZIP helpers, and Tokio's `spawn_blocking` is available in the existing runtime without a feature change. The blocking calls are concentrated in `BackupService::create`, `write_archive`, and `prune`. No schema, configuration, ADR, or provider change is needed. The existing backup tests (`rust/tests/operations_o006.rs` and the module's unit tests) already pin the archive format and restore behavior.

Stable interfaces and owners:

- Backup creation and archive helpers: `rust/src/operations/backup.rs` (`BackupService::create`, `write_archive`, `prune`, `BackupError`, `BACKUP_TIMEOUT`, `MAX_DATABASE_BYTES`).
- Automatic backup callback: `rust/src/task_supervisor.rs` (`register_automatic_backup`).
- Runtime entry: `rust/src/main.rs:3` (Tokio `current_thread`); architecture description in `architecture/deep-dive-core.md:9` and `architecture/deep-dive-runtime.md:15`.
- Existing tests: `rust/tests/operations_o006.rs` and `rust/src/operations/backup.rs` unit tests.

## 3. Current implementation evidence

- `eggpool` runs one Tokio `current_thread` runtime (`rust/src/main.rs:3`; `architecture/deep-dive-runtime.md:15`). Blocking a task thread therefore blocks every task and in-flight response on that process.
- `BackupService::create` (`rust/src/operations/backup.rs:127-183`) is an async function that first validates source files and prepares a private staging directory synchronously (`:129-138`), then awaits `tokio::time::timeout(BACKUP_TIMEOUT, database.backup_to(staged_db.clone()))` (`:141`, with `BACKUP_TIMEOUT = 60s` at `:37`), awaits `validate_sqlite_snapshot(&staged_db).await` (`:142`), and then performs synchronous file reads and metadata assembly on the async task: `stable_read` for the config and optional env file (`:143-156`), then `write_archive(...)` (`:157-165`), then synchronous staging cleanup (`:167`).
- `write_archive` (`rust/src/operations/backup.rs:333-390`) is synchronous. It creates a temporary `.eggpool-backup-*.tmp` file, builds a stored (uncompressed) ZIP with `META`, `config.toml`, optional `.env`, and `usage.sqlite3` members, copies the staged database with `io::copy` (`:371`), finishes and calls `file.sync_all()` (`:376`), and publishes with a create-new hard link in a collision-suffix loop `0..10_000` (`:377`, loop `:339-343`). The staged database may be up to `MAX_DATABASE_BYTES` = 512 MiB (`:33`), so the copy and fsync can hold the single reactor thread for a noticeable fraction of a second or longer.
- The automatic backup callback (`rust/src/task_supervisor.rs:761-790`) runs in the server's runtime scheduler and calls `service.create(&database).await` and then the synchronous `service.prune(retain_count)` (`:783-788`). `prune` (`rust/src/operations/backup.rs:189-205`) lists the backup directory and removes files synchronously on the same thread.
- `database.backup_to` itself holds the single SQLite gate and is already bounded by `BACKUP_TIMEOUT`; its gate tenure is a storage-boundary question and is not changed here.
- `write_archive` already removes its temporary file on every exit path and relies on the create-new hard link to publish an archive atomically; `create` removes the staging directory after the archive result. Any refactor must preserve those cleanup paths, including cancellation.

## 4. Invariants that must not regress

- One Tokio `current_thread` runtime, one SQLite gate, and one connection owner; no dedicated backup runtime, no second storage connection, no transport change.
- Archive format is unchanged: stored ZIP, the same member names and order, `META` metadata text, config and optional env bytes, and the consistent SQLite snapshot.
- Permissions are unchanged: private output directory and staging directory, `0600` archive and temp file permissions, private member permissions.
- Publication remains atomic and create-new: a complete `.tmp` file is synced before the hard link; existing archive names are never overwritten; collision suffixes continue to be used; the final archive never contains partial bytes.
- Every error, timeout, and cancellation path removes its temporary archive and staging directory; no partial archive is ever published.
- Restore, validation, and wiring of `BackupService` are unchanged; the SQLite online-backup timeout (`BACKUP_TIMEOUT`) and gate tenure during `backup_to` are unchanged.
- No secret from config or env is logged or included in diagnostics; archive temp paths may appear only where existing errors already report I/O failures.
- No new configuration leaf and no schema change.

## 5. Scope

### In scope

- Moving all synchronous filesystem and ZIP work of `BackupService::create` into `tokio::task::spawn_blocking`, including preflight validation, private staging directory preparation, stable reads of config/env, metadata assembly, chunked archive copy, fsync, atomic publish, and staging cleanup.
- A cancellation flag/guard so dropping or timing out the async create future stops a chunked archive copy promptly and cleans up staging and temp artifacts instead of leaving orphan blocking work publishing later.
- A `spawn_blocking`-based prune path for asynchronous callers (the automatic backup task and any async backup command path), preserving the existing synchronous `prune` behavior for sync callers.
- Correcting the timeout error text if the deadline covers archive assembly as well as snapshot creation, while keeping the variant and mapping.
- Deterministic tests proving the reactor makes progress while archive work is parked at a test boundary, and that cancellation/timeout cleans up.

### Explicitly out of scope

- Changing `database.backup_to`, its gate tenure, its timeout, or the SQLite snapshot mechanism.
- Changing the archive format, adding compression, encryption, streaming upload, or remote backup destinations.
- Changing restore behavior, restore path conversion, or backup file naming/retention policy.
- Changing the runtime flavor or adding a worker thread pool.
- Changing automatic backup scheduling or configuration leaves.

## 6. Required production changes

**Offload create's blocking sections.** Keep the async sequence in `BackupService::create` but run every synchronous filesystem operation inside `tokio::task::spawn_blocking` closures. The SQLite online backup step (`database.backup_to` with its existing timeout) and the awaited snapshot validation stay in the async function between blocking phases, or the validated staging paths are passed to the next blocking closure. Move source validation and staging directory creation into a blocking closure; move stable config/env reads and `write_archive` into a blocking closure (they can be one blocking phase after snapshot validation if staged paths are known); keep ownership of the staging directory cleanup inside the blocking closure so a cancelled caller cannot remove a directory the blocking task is still reading. Convert a `JoinError` into the existing `BackupError` vocabulary without panicking; do not unwrap a join result.

**Chunked copy and cancellation.** Replace the single `io::copy` with a bounded-buffer chunk loop (for example 256 KiB) around `Read`/`Write` that checks an `AtomicBool` cancellation flag between chunks and before `sync_all` and the final `hard_link`. Keep the ZIP options, member order, and error mapping identical. Wrap the blocking wait so that a timeout or dropped caller future sets the flag and returns promptly; the blocking closure then removes its temporary file and staging directory and exits without publishing. If cancellation is observed after the hard link has already succeeded, the archive is complete and valid; a caller that timed out at that exact boundary may see `Timeout` while a valid archive exists, which is an unavoidable deadline race and must be documented rather than "fixed" by deleting a published complete backup. Do not use a fixed sleep or a polling loop as the test synchronization mechanism; use a test seam.

**Prune off the reactor.** Add an async wrapper that executes the existing synchronous pruning work on `spawn_blocking`, and have the automatic backup callback (`rust/src/task_supervisor.rs:781-788`) and any async CLI backup path await that wrapper. Keep `BackupService::prune` available for synchronous callers and tests; do not change its semantics. The prune failure remains best-effort after a successful publication as today.

**Timeout and error mapping.** Decide and state whether the 60-second `BACKUP_TIMEOUT` covers only `database.backup_to` (existing behavior) or the whole create including archive assembly. If the deadline now bounds archive work too, keep the existing `BackupError::Timeout` variant, correct its display text from "backup snapshot exceeded its time budget" to a truthful "backup exceeded its time budget" (or similar) and update every test asserting the old text. Do not leave the snapshot-only wording on an error that can now mean archive assembly timed out. Cancellation from a dropped caller future needs no new public variant if the caller never observes it; if an internal variant is needed, keep it non-public and map it before returning.

**Test-only seam.** Under `#[cfg(test)]` (or a crate-private test hook that costs nothing in release), allow a test to observe and park the blocking task at a known point inside the archive write (for example before copying a chunk or before the publish step) using a standard channel/notification. The seam is absent from production behavior and adds no configuration. Tests synchronize on channel/notification handshakes with bounded `tokio::time::timeout` wrappers, never on fixed millisecond sleeps or yield loops.

## 7. Ordered work packages

### Work package A — Move create's file and archive work to spawn_blocking

Intent: remove the reactor stall from backup creation.

Required changes:

- Split `create` into async snapshot stages and blocking filesystem/archive stages; move preflight, staging, stable reads, `write_archive`, and cleanup into blocking closures with owned data.
- Keep `validate_sqlite_snapshot` awaited between stages if it requires async DB access; otherwise keep its current behavior.
- Map blocking join failures into `BackupError` without panics.

Acceptance evidence: existing archive/restore tests pass with identical archive contents, member order, permissions, and collision naming; no synchronous filesystem call remains in the async portion of `create` (review the function to confirm every sync call is inside a blocking closure).

### Work package B — Chunked copy, cancellation guard, and cleanup

Intent: ensure a timeout or dropped future stops work promptly and leaves no partial artifacts.

Required changes:

- Implement bounded-buffer copy with cancellation checks before chunks and before sync/publish; keep ZIP stored options and final hard-link semantics.
- Own the cancellation flag with a guard whose drop sets it; ensure staging/temp cleanup always runs in the blocking task on success, error, or cancellation.
- Document and test the exact hard-link/timeout boundary race.

Acceptance evidence: timeout and cancellation tests prove temp archive and staging directory are removed and no partial archive appears; a normal create produces a complete archive; an existing archive filename still yields the next collision suffix.

### Work package C — Offload prune from the automatic task

Intent: remove the synchronous directory listing/removal from the scheduler path.

Required changes:

- Add the async prune wrapper around the existing logic; switch the automatic backup callback and async CLI callers to it; leave sync `prune` intact for synchronous callers.

Acceptance evidence: automatic backup path performs no synchronous directory I/O on the runtime thread; retention pruning still removes the right files and remains best-effort after publication.

### Work package D — Deterministic reactor-progress and cancellation tests, docs

Intent: prove non-blocking behavior without timing sleeps and keep operator documentation truthful.

Required changes:

- Add the test seam and two tests on a current-thread Tokio runtime: (1) park the blocking archive work at a handshake, run a second async task on the same runtime and assert it completes while the backup is parked (bounded by `tokio::time::timeout`), then release and assert creation succeeds; (2) drop/time out the create future while parked, release, await the blocking completion signal, assert cleanup and no archive.
- Add a prune test that exercises the async wrapper and confirms files are removed; retain existing archive/restore integration coverage.
- Update the deployment/operator guide's backup section: automatic backups run in the background off the request runtime; a backup timeout/cancellation leaves no partial archive; no format or restore change. Update any architecture sentence that lists backup as blocking if present.

Acceptance evidence: the reactor-progress test fails if `write_archive` is called inline (can be demonstrated by running it before the patch if practical), passes after; cancellation test passes; docs diff limited to the backup section.

## 8. Failure, cancellation, restart, contention semantics

The async online-backup step continues to hold the single SQLite gate only for `database.backup_to`'s existing bounded duration; archive assembly never holds the gate and never blocks the connection worker. On a staging, read, ZIP, sync, or hard-link error, the blocking task removes its temp file and staging directory and returns the existing error variant; the final path is untouched. A timeout or dropped caller future sets the cancellation flag; the blocking task observes it between chunks or before sync/publish, removes its temp/staging artifacts, and exits; if cancellation arrives after a successful hard link, the published archive is complete and valid and may coexist with a caller-side timeout outcome (retry uses the next collision suffix and never overwrites it). On process restart, leftover `.eggpool-backup-*.tmp` files and staging directories are not referenced by any index; restore validation rejects invalid archives, and existing behavior for orphan temp files is unchanged unless the code already cleans them on startup. Multiple backups serialize on the existing backup task schedule rather than on a new lock; `create` remains safe if called concurrently because each uses its own staging directory and collision-suffixed temp/final names, and the create-new link arbitrates names. `prune` runs after a successful publication only and remains best-effort; its failure never invalidates the archive.

## 9. Compatibility and migration

No schema, migration, configuration leaf, CLI argument, archive format, or restore behavior changes. `BackupService::create` keeps its public async signature and `BackupResult` shape (`archive`, `members`, `size_bytes`, `duration_ms`). `BackupService::prune` keeps its synchronous signature; the new async wrapper is additive. If `BackupError::Timeout`'s message text is corrected because the deadline now covers archive work, that is an operator-visible diagnostic wording change only; the variant and error mapping stay. Existing backup archives remain restorable by the unchanged restore path, and new archives are byte-compatible in structure with old ones (ZIP metadata may still include timestamps from the same fixture clock). The database gate tenure during `backup_to` is unchanged; this milestone claims no improvement to snapshot duration.

## 10. Required tests

- Unit/integration in `rust/src/operations/backup.rs` and `rust/tests/operations_o006.rs`: successful create archive contents, members, size, permissions, collision suffix, and restore round-trip.
- Reactor-progress test with the test seam on a `current_thread` runtime, using handshake + `tokio::time::timeout` (no fixed sleeps or yield loops).
- Cancellation and timeout tests: drop or time out while parked; assert cancellation observed, temp and staging removed, no partial archive; assert a complete archive is either absent or valid in the hard-link boundary case.
- Error tests for source validation, stable-read, archive write, and sync failures leave no artifacts; join-error path maps without panic.
- Prune async wrapper test: retention count honored and best-effort failure behavior preserved.
- Automatic backup path compiles and existing task-supervisor tests pass; all Rust tests serial with `--test-threads=1`.

Focused targets:

```bash
cargo test --manifest-path rust/Cargo.toml --lib operations::backup -- --test-threads=1
cargo test --manifest-path rust/Cargo.toml --test operations_o006 -- --test-threads=1
```

## 11. Required verification commands

```bash
cargo fmt --manifest-path rust/Cargo.toml --all -- --check
cargo clippy --manifest-path rust/Cargo.toml --workspace --all-targets -- -D warnings
cargo check --manifest-path rust/Cargo.toml --workspace --all-targets --no-default-features
cargo clippy --manifest-path rust/Cargo.toml --workspace --all-targets --no-default-features -- -D warnings
cargo test --manifest-path rust/Cargo.toml --workspace --all-targets -- --test-threads=1
uv run pytest tests/tooling/ -q --tb=short --maxfail=1
```

## 12. Documentation updates

- Operator deployment guide's backup section: note that automatic/async backup archive assembly runs off the request runtime, the timeout/cancellation cleanup guarantee, and that the database snapshot gate tenure is unchanged.
- Update the architecture deep-dive sentence if it currently lists backup archive work as running on the runtime thread; do not change the documented runtime topology.
- Roadmap `operations-cli` M005 body links this plan; closure record updates the status table. Do not edit closed records or ADRs.

## 13. Acceptance criteria

- While the blocking archive task is parked at the test boundary, a separate async task on the same `current_thread` runtime completes within the bounded test timeout; the same test fails if the archive work is executed inline.
- A completed backup has the same members, content, permissions, collision suffix behavior, and restore result as baseline.
- A timeout or dropped create future leaves no temporary archive and no staging directory (observed via the handshake completion and filesystem assertions), and no partial archive is ever published.
- The automatic backup task does not call synchronous `prune` or `write_archive` on the runtime thread; the sync `prune` API remains for sync callers.
- Database gate tenure and `backup_to` timeout are unchanged; no config leaf, schema, migration, or restore change exists.
- Both Cargo profiles, full serial Rust suite, focused targets, and tooling suite pass; closure evidence lists what was not verified.

## 14. Stop conditions

Stop and report rather than improvise if: moving the work requires changing the SQLite gate tenure or `Database::backup_to`; cancellation cannot guarantee cleanup without blocking the reactor or adopting a new runtime/feature; the archive format, member order, permissions, or collision semantics would change; a synchronous public caller cannot be accommodated by an additive async wrapper; or a test cannot be made deterministic without a fixed sleep (inspect the seam or architecture instead of adding flaky timing). Do not widen into compression, encryption, or restore refactoring.

## 15. Closure evidence required

- Diff summary naming the blocking closures, cancellation guard, chunked copy, async prune wrapper, and test seam.
- Test evidence: reactor-progress test (including a baseline demonstration that inline execution fails it if run), cancellation/timeout cleanup test, archive parity, collision, restore, and prune tests.
- Full serial Rust suite result with real exit code, both Clippy profiles, fmt, and tooling suite result.
- Documentation diff list and explicit timeline/timeout semantics recorded.
- Explicit list of commands not run or anything unverified (for example no wall-clock measurement of a real 512 MiB backup on representative hardware).

## 16. Handoff notes

- Read `BackupService::create`, `write_archive`, `stable_read`, and `prune` in full before editing; every synchronous call in the async body is in scope, including preflight and cleanup.
- Keep staging cleanup owned by the blocking task so cancellation cannot race a directory removal against an active copy.
- Use `tokio::task::spawn_blocking` and handle `JoinError` explicitly; never unwrap.
- Do not change `BACKUP_TIMEOUT` value or the `backup_to` call's timeout shape; only decide/document whether the deadline wraps archive assembly.
- Tests use a handshake seam and bounded `tokio::time::timeout`, not sleeps or yield loops (repository cancellation-test rule).
- Run Rust tests serially; never stage or touch `artifacts/eggpool-eggfetch-030`.
