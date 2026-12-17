# Deployment Capacity Milestone 011 — Closure Status

Status: closed

Source implementation plan:

- `plans/implementation/deployment-capacity/011-retention-completeness.md`

Source subsystem roadmap:

- `plans/subsystems/deployment-capacity-roadmap.md#milestone-11--retention-completeness-for-model-info-observations-and-browser-sessions`

Repository baseline reviewed: `595db2e4` on branch `feat/routing-exposure-provider-family-correction`.

Implementation commits or pull requests:

- None yet — the implementation and this record are uncommitted working-tree
  changes on top of `595db2e4`. The commit that carries them also carries the
  roadmap and registry rows.

## 1. Executive finding

Retention now uses the unit each window is configured in, and covers two
previously unretired tables. Model-info observations are deleted against
`[model_info].known_ttl_s` seconds instead of formatting that value as days;
the bounded retention tick also deletes browser-session rows that can no
longer authenticate (revoked, expired, or idle beyond the shared 12-hour
window). Authentication and retention share one `SESSION_IDLE_WINDOW`
constant, a new additive index-only migration v87 backs both deletion
selections, and the schema census documents move to v87. The single SQLite
connection, one-gate-per-acquisition shape, row target, batch size, time
budget, and never-delete guarantees are unchanged.

## 2. Requirement-to-evidence matrix

| Requirement | Evidence | Result | Notes |
|---|---|---|---|
| Unit-safe observation window | `rust/src/db/connection.rs:40`, `rust/src/db/connection.rs:67`, `rust/src/db/connection.rs:1619` | pass | `RetentionWindow::Seconds` formats a `-N seconds` modifier; every historical table stays `RetentionWindow::Days`. |
| Pass configured `known_ttl_s` seconds from the supervisor | `rust/src/task_supervisor.rs:685` | pass | `model_info_observation_seconds: config.model_info.known_ttl_s`. |
| Retire revoked, expired, and idle-past-validity sessions in bounded batches | `rust/src/db/connection.rs:1655`, `rust/src/db/connection.rs:2353` | pass | `delete_unusable_web_sessions` uses three parameterized, indexed, row-limited statements and sums rows changed. |
| One shared idle-window constant | `rust/src/web_session.rs:23`, `rust/src/web_session.rs:128`, `rust/src/web_session.rs:203` | pass | Authentication, the session fence check, and retention all bind `SESSION_IDLE_WINDOW = "-12 hours"`. |
| Observation TTL boundary test | `rust/src/db/connection.rs:3624` | pass | `the_configured_observation_ttl_is_seconds_not_days` asserts an older-than-86,400-second observation is retired and a newer one is retained; the old days formatting could not satisfy this boundary. |
| Session retention uses authentication predicate as oracle | `rust/src/db/connection.rs:3839` | pass | Covers fresh retained, revoked deleted, expired deleted, idle past 12 hours deleted, inside-window retained, and a zero-eligible second tick. |
| Never-delete guarantees stay intact | `rust/src/db/connection.rs:3578`, Section 5 | pass | Zero target retires nothing; existing pending-request, active-reservation, and consumed-registration tests pass unchanged. |
| Query plans ride indexes; no full scan on empty eligible set | `rust/src/db/connection.rs:3669`, `rust/src/db/connection.rs:3704` | pass | Plan assertions read the shipped statements for `observed_at` and the three session columns. |
| Additive migration and schema census | `rust/assets/db/migrations/0087_retention_retirement_indexes.sql:1` | pass | Four `CREATE INDEX IF NOT EXISTS` statements, no table/column/trigger/row change; census updated to v87. |
| No new config leaf or reload key | `rust/src/config.rs:2334`, `rust/config.example.toml:484` | pass | TTL comes from existing `[model_info].known_ttl_s`; idle window is code-owned. |
| Full verification matrix and docs | Section 4; Section 9 | pass | Matrix green; deployment and persistence docs updated. |

## 3. Production implementation evidence

- `rust/src/db/connection.rs:40` introduces `RetentionWindow::{Days, Seconds}`
  with `modifier()` producing a `-{} days` or `-{} seconds` SQLite modifier.
  `RetentionCleanupPolicy.model_info_observation_seconds` at
  `rust/src/db/connection.rs:67` replaces the ambiguous days field.
  Historical tables pass `RetentionWindow::Days(...)`; the observation
  deletion at `rust/src/db/connection.rs:1619` passes
  `RetentionWindow::Seconds(policy.model_info_observation_seconds)`.
- `rust/src/db/connection.rs:1655` calls
  `delete_unusable_web_sessions(connection, row_limit)` inside the bounded
  retention transaction; the owner at `rust/src/db/connection.rs:2353` runs
  three bounded statements for revoked, expired, and idle-past-validity rows
  while every statement respects the configured row target.
- `rust/src/web_session.rs:23` defines the single
  `SESSION_IDLE_WINDOW` constant used by the session fence check
  (`rust/src/web_session.rs:128`) and authentication
  (`rust/src/web_session.rs:203`), so retention and authentication cannot
  drift.
- `rust/src/task_supervisor.rs:685` maps `config.model_info.known_ttl_s` to
  `model_info_observation_seconds`, preserving the existing configuration
  owner and live-reload policy.
- `rust/assets/db/migrations/0087_retention_retirement_indexes.sql:1` adds
  four additive indexes: `idx_model_info_observations_observed` on
  `model_info_observations(observed_at)`, and
  `idx_web_sessions_revoked`, `idx_web_sessions_expiry`, and
  `idx_web_sessions_last_used`. No table, column, trigger, or row changed.
- Schema census updated in `rust/assets/db/migrations/checksums.json`,
  `rust/assets/runtime-manifest.json`, `AGENTS.md`,
  `architecture/overview.md`, `architecture/deep-dive-database.md:42`,
  `plans/subsystems/persistence-roadmap.md:486`,
  `rust/tests/database_compatibility.rs`, and `rust/tests/build_manifest.rs`;
  field renames applied in `rust/tests/runtime_lifecycle_r008.rs`,
  `rust/tests/public_registration.rs`, and
  `tests/tooling/test_retention_configuration.py`.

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

Commands not run: `cargo test --no-default-features` (repository CI policy runs
`check`/`clippy` for the no-default profile, not tests). A baseline checkout
run of the new observation TTL test was not performed; its assertion pins a
boundary the previous days-formatted SQL could not satisfy.

## 5. Invariant review

- One SQLite connection, one gate, one worker thread, and one transaction per
  retention batch: the tick remains inside the existing gate/transaction
  shape and never holds the gate beyond one bounded batch.
- Pending requests, active reservations, and consumed
  pending-registration rows are never selected; existing never-delete
  regressions pass, and the new session deletion is limited to rows that
  already fail the authentication validity predicate.
- One idle-window owner: `SESSION_IDLE_WINDOW` is the sole `-12 hours`
  literal used by authentication, the fence, and retention
  (`rust/src/web_session.rs:23`).
- Retention stays bounded by the configured row target, batch size, and time
  budget. Empty-eligible selections are backed by v87 indexes and the plan
  assertions at `rust/src/db/connection.rs:3669` and
  `rust/src/db/connection.rs:3704`.
- No new configuration leaf: the observation TTL reads the existing
  `[model_info].known_ttl_s`; the idle window is code-owned.
- Diagnostics remain secret-free: no selector, token digest, cookie value, or
  observation payload enters logs or reports.

## 6. Failure and recovery review

Deletion statements are parameterized and row-limited, and each batch shares
one transaction so a failure rolls back the whole batch cleanly. A session
row that still authenticates at deletion time is not eligible; a row racing
validity checks is excluded by the SQL predicate, and revoked/expired/idle
rows are terminal. Retention is re-run on the existing schedule, and startup
does not depend on a tick having completed. No partial or unbounded cleanup
path was added.

## 7. Migration and compatibility review

Migration v87 is additive and index-only: four `CREATE INDEX IF NOT EXISTS`
statements, no data rewrite, no table rebuild, and an idempotent forward
path. Schema hub statements were moved from v86 to v87 in the inventory
checksums, runtime manifest, tests, tooling configuration test, and
documentation; old databases migrate forward in the existing single atomic
migration transaction. Rollback is the prior binary's schema expectation at
v86, which is compatible with extra indexes if an operator rolls back; no
destructive migration exists.

## 8. Security review

Retention predicates use only server-owned timestamps and the shared
constant, never caller input. SQL takes a bounded row limit parameter and no
string-built identifiers or values from configuration. No credential,
selector, token digest, cookie value, observation payload, or request body is
logged, persisted in new form, or exposed through diagnostics. Deleting only
unusable sessions cannot authenticate a revoked or expired session.

## 9. Documentation and operations

- `docs/deployment.md:362-365` documents model-info observations at
  `known_ttl_s` seconds and browser-session retirement for revoked, expired,
  and 12-hour-idle rows, including that an authenticating session is never
  selected.
- `architecture/deep-dive-database.md:38` and
  `architecture/deep-dive-database.md:42` describe the retention
  completeness and the v87 index-backed selections.
- `architecture/deep-dive-background.md` documents the supervisor's
  configuration handoff; `rust/config.example.toml:484` states the operator
  semantics.
- `plans/subsystems/persistence-roadmap.md:486` and
  `plans/registry.md` record closure and the schema census.

## 10. Unresolved findings

| Severity | Finding | Impact | Required action |
|---|---|---|---|
| low | No large-table vacuum/retention timing measurement was run; plan assertions prove index selection on the shipped statements. | The guarantee is index-backed bounded work per tick, not a measured duration on a large production database. | None for this milestone; measure only if a future retention budget decision requires it. |

## 11. Roadmap disposition

Milestone closed; no next dependency is blocked by it. Both previously
unretired tables now have bounded, indexed retirement under the existing
retention tick, and the schema census is consistent at v87.

## 12. Registry updates

`plans/registry.md` Deployment capacity rows and the
`plans/subsystems/deployment-capacity-roadmap.md` milestone table mark M011
closed and point at this record. The persistence roadmap schema census was
updated for migration v87. No closed milestone disposition or accepted ADR was
changed.
