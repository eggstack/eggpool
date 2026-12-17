# Operations CLI Milestone 005 — Closure Status

Status: closed

Source implementation plan:

- `plans/implementation/operations-cli/005-backup-archive-off-the-reactor.md`

Source subsystem roadmap:

- `plans/subsystems/operations-cli-roadmap.md#milestone-005--backup-archive-assembly-off-the-reactor`

Repository baseline reviewed: `4571f26b` on branch `feat/routing-exposure-provider-family-correction`.

Implementation commits or pull requests:

- None yet — the implementation and this record are uncommitted working-tree
  changes on top of `4571f26b`. The commit that carries them also carries the
  roadmap and registry rows.

## 1. Executive finding

Backup creation and automatic backup pruning no longer run synchronous
filesystem or ZIP work on the Tokio `current_thread` reactor. Preflight and
staging, stable reads and archive assembly, and cleanup run inside
`tokio::task::spawn_blocking`, while the 60-second create budget wraps the
whole create operation including archive assembly. A cancellation guard and
chunked copy stop work between bounded chunks on timeout or drop; temporary
archives and staging directories are removed on every error, timeout, and
cancellation path, and a cancellation that arrives after the hard link still
keeps only a complete archive. Archive format, member order, permissions,
collision naming, restore behavior, database gate tenure during `backup_to`,
and the sync `prune` API are unchanged.

## 2. Requirement-to-evidence matrix

| Requirement | Evidence | Result | Notes |
|---|---|---|---|
| Move synchronous backup work off the reactor | `rust/src/operations/backup.rs:160`, `rust/src/operations/backup.rs:169`, `rust/src/operations/backup.rs:229` | pass | Preflight/staging and archive assembly run in owned `spawn_blocking` closures; `create` keeps the 60-second outer bound (`rust/src/operations/backup.rs:131`). |
| Keep the 60-second create budget and `backup_to` gate shape | `rust/src/operations/backup.rs:35`, `rust/src/operations/backup.rs:195` | pass | The outer `BACKUP_TIMEOUT` covers the whole create; the database copy keeps its own timeout and gate tenure. |
| Stop cooperative archive work between chunks | `rust/src/operations/backup.rs:598`, `rust/src/operations/backup.rs:618` | pass | `copy_cancelable` checks the cancellation flag between 256 KiB chunks and before sync/hard-link; `write_archive` preserves Stored ZIP, member names and order, 0600 permissions, and collision suffixes. |
| Cancellation guard cleans timeout and drop paths | `rust/src/operations/backup.rs:438`, `rust/src/operations/backup.rs:451`, `rust/src/operations/backup.rs:510`, `rust/src/operations/backup.rs:518` | pass | The guard sets the shared atomic on timeout/drop; cleanup runs on blocking workers; post-hard-link cancellation keeps a complete published archive. |
| Automatic prune does not block the reactor | `rust/src/operations/backup.rs:302`, `rust/src/task_supervisor.rs:786` | pass | `prune_async` wraps the existing sync `prune` in `spawn_blocking` with explicit `JoinError` mapping; the automatic backup task awaits it. |
| Deterministic reactor-progress proof, not timing guesses | `rust/src/operations/backup.rs:1580`, `rust/src/operations/backup.rs:542` | pass | Handshake test seam and bounded `tokio::time::timeout` on a `current_thread` runtime. |
| Archive parity, collision naming, restore, and traversal rejection | `rust/tests/operations_o006.rs:44`, `rust/tests/operations_o006.rs:151`, `rust/tests/operations_o006.rs:174`, `rust/src/operations/backup.rs:1539` | pass | Snapshot/Stored archive/collision/restore, async prune retention count, and traversal rejection are covered. |
| Automatic backup wiring stays within the supervisor | `rust/tests/operations_o006.rs:208` | pass | Vacuum and automatic backup continue to use the existing database and supervisor boundaries. |
| Full verification matrix and docs | Section 4; Section 9 | pass | Matrix green; operator guide and lifecycle deep dive state the off-reactor behavior and cleanup boundary. |

## 3. Production implementation evidence

- `rust/src/operations/backup.rs:131` keeps `BackupService::create` as the
  async entry point and spawns `create_inner` under one `BACKUP_TIMEOUT`
  (60 seconds, `rust/src/operations/backup.rs:35`). The database copy keeps
  its own timeout and gate tenure at `rust/src/operations/backup.rs:195`.
- Preflight and staging run in `spawn_blocking`
  (`rust/src/operations/backup.rs:169`); stable reads and ZIP assembly run in
  a second owned blocking closure (`rust/src/operations/backup.rs:229`).
  `write_archive` at `rust/src/operations/backup.rs:618` keeps Stored ZIP,
  member names and order, `0600` archive permissions, private staging, and
  collision-safe create-new publication.
- `CancellationGuard` at `rust/src/operations/backup.rs:438` sets the
  shared `AtomicBool` when the future is dropped or the outer timeout fires.
  `copy_cancelable` at `rust/src/operations/backup.rs:598` observes it
  between 256 KiB chunks and before sync/hard-link, so a timeout or drop
  removes temporary files and staging directories; cleanup itself runs on
  blocking workers (`rust/src/operations/backup.rs:510`,
  `rust/src/operations/backup.rs:518`). Cancellation after the hard link
  keeps the complete archive rather than removing a published result.
- `rust/src/operations/backup.rs:302` adds `prune_async`, which preserves
  the synchronous `prune` API at `:285` for sync callers and maps blocking
  task failures explicitly. `rust/src/task_supervisor.rs:786` now awaits
  `prune_async`.
- The test-only `ArchiveTestHook` at `rust/src/operations/backup.rs:542`
  provides the deterministic handshake boundary for the reactor-progress and
  cancellation tests. No production hook or new configuration leaf exists.
- `BackupError::Timeout` text was corrected to describe the whole create
  budget; no error variant, schema, migration, or restore behavior changed.

## 4. Verification executed

### Commands run

```bash
cargo fmt --manifest-path rust/Cargo.toml --all -- --check
cargo clippy --manifest-path rust/Cargo.toml --workspace --all-targets -- -D warnings
cargo check --manifest-path rust/Cargo.toml --workspace --all-targets --no-default-features
cargo clippy --manifest-path rust/Cargo.toml --workspace --all-targets --no-default-features -- -D warnings
cargo test --manifest-path rust/Cargo.toml --workspace --all-targets -- --test-threads=1
uv run ruff format --check scripts/ tests/tooling/
uv run ruff check scripts/ tests/tooling/
uv run pyright scripts/
uv run pytest tests/tooling/ -q --tb=short --maxfail=1
uv run python scripts/validate_release_docs.py
git diff --check
```

### Results

All required checks passed on the final working tree:

- `cargo fmt --manifest-path rust/Cargo.toml --all -- --check` — exit 0.
- `cargo clippy --manifest-path rust/Cargo.toml --workspace --all-targets -- -D warnings` — exit 0.
- `cargo check --manifest-path rust/Cargo.toml --workspace --all-targets --no-default-features` — exit 0.
- `cargo clippy --manifest-path rust/Cargo.toml --workspace --all-targets --no-default-features -- -D warnings` — exit 0.
- `cargo test --manifest-path rust/Cargo.toml --workspace --all-targets -- --test-threads=1` — exit 0; 128 test-binary result lines, 2,080 passed, 0 failed, 2 ignored (the pre-existing `dashboard_ttft_qualification` manual 10k/100k run and the Ollama-dependent `embeddings_api` test).
- `uv run ruff format --check scripts/ tests/tooling/` — exit 0; 118 files already formatted.
- `uv run ruff check scripts/ tests/tooling/` — exit 0; all checks passed.
- `uv run pyright scripts/` — exit 0; 0 errors, 0 warnings, 0 informations.
- `uv run pytest tests/tooling/ -q --tb=short --maxfail=1` — exit 0; 586 passed, 1 skipped.
- `uv run python scripts/validate_release_docs.py` — exit 0; `status: pass`, `docs_checked: 7`, version 0.8.3.
- `git diff --check` — exit 0; no whitespace errors.

## 5. Invariant review

- One `current_thread` runtime, one SQLite gate, and one connection owner:
  backup uses `spawn_blocking` only; no runtime flavor, second connection,
  or transport change exists.
- Archive format is unchanged: Stored ZIP, the same member names and order,
  `META` metadata text, config and optional env bytes, and the consistent
  SQLite snapshot are written by the existing `write_archive`
  (`rust/src/operations/backup.rs:618`).
- Permissions are unchanged: private output/staging directories, `0600`
  archive and temp permissions, private member permissions.
- Publication remains atomic and create-new: temp file sync then hard link;
  existing names are never overwritten; collision suffixes remain
  (`rust/src/operations/backup.rs:1539`).
- Every error, timeout, and cancellation path removes temporary archive and
  staging directory; no partial archive is published. The hard-link boundary
  keeps a complete archive.
- Restore, validation, `BackupService` wiring, `BACKUP_TIMEOUT`, and SQLite
  gate tenure during `backup_to` are unchanged.
- Secret handling is unchanged: no config or env secret is logged or included
  in new diagnostics; error text remains the existing bounded I/O wording.
- No configuration leaf or schema change was added.

## 6. Failure and recovery review

- A dropped create future triggers `CancellationGuard` and removes staging
  and temporary archive through blocking cleanup; the deterministic test at
  `rust/src/operations/backup.rs:1617` asserts cancellation observed and
  cleanup complete.
- A timeout follows the same guard path; if cancellation arrives after the
  hard link succeeds, the published archive is complete and retained.
- Blocking task join failures map to `BackupError` through an explicit
  `JoinError` mapping without `unwrap`, so a panic in a blocking closure
  cannot hang the caller or leak staging ownership.
- Prune failures keep the previous best-effort automatic-task behavior; the
  async wrapper retains the requested retention count
  (`rust/tests/operations_o006.rs:151`).
- No durable state is partially applied: archive publication is the only
  durable effect and is atomic.

## 7. Migration and compatibility review

No schema migration, configuration leaf, reload rule, protocol, or restore
format change. The synchronous `BackupService::prune` API remains for
existing sync callers, while the automatic task uses `prune_async`. Existing
archives, collision names, and restore validation are compatible.

## 8. Security review

The archive contains the existing config, optional env, and database snapshot
with unchanged permissions and atomic publication. Cancellation cleanup uses
the same owned paths captured by the blocking task so a dropped caller cannot
race a directory removal against an active copy. New diagnostics carry no
secret, credential, request body, or archive content. No new outbound or
inbound surface is added.

## 9. Documentation and operations

- `docs/backup-restore.md:26` documents that preflight, staging, stable
  reads, archive assembly, cleanup, and retention pruning run on blocking
  workers; bounded cancellation; the 60-second create budget; cleanup
  guarantees; and the post-hard-link retention rule.
- `architecture/deep-dive-lifecycle.md:9` describes backup/restore ownership
  and the off-reactor sequence.
- `plans/registry.md` and `plans/subsystems/operations-cli-roadmap.md`
  record closure.

## 10. Unresolved findings

| Severity | Finding | Impact | Required action |
|---|---|---|---|
| low | No wall-clock measurement of a real 512 MiB backup on representative hardware was performed. | The reactor-progress and cancellation guarantees were proven deterministically, but no throughput or elapsed-time figure is claimed. | None for this milestone; measure only if a future capacity decision needs the figure. |

## 11. Roadmap disposition

Milestone closed; no next dependency is blocked by it. The reactor no longer
performs synchronous backup archive or prune work, and the sync prune API
stays available to synchronous callers.

## 12. Registry updates

`plans/registry.md` Operations CLI rows and the
`plans/subsystems/operations-cli-roadmap.md` milestone table mark M005 closed
and point at this record. No closed milestone disposition or accepted ADR was
changed.
