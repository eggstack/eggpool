# Public Production M019 — Functional public-scale qualification evidence index

Status: closed as a functional-only milestone through
`plans/closure/public-production/019-status.md`. At this local qualification
baseline `public-production` M009 remained blocked on the `public-production`
M008 full-closure condition, representative Linux hardware, and a real
PostgreSQL service; M009 subsequently closed on 2026-12-24 through
`plans/closure/public-production/009-status.md` after M020–M023. These
functional-only reports remain unchanged and make no capacity or
serving-envelope claim.

Repository baseline: `d61f67aed6958c85000dbabf0c2b41be1279fa72` (branch
`feat/auto-20261217-281a7a49`). Each retained report records
`working_tree_dirty: true` because the M019 change set was generated against the
uncommitted worktree above this baseline. Schema head: v90 SQLite and v91
PostgreSQL; no schema or migration changed.

## Retained reports

| Report | Evidence class | Result |
|---|---|---|
| `sqlite-functional.json` | `functional_only` | SQLite-single parser and HTTP health smoke completed; status `pass`, `status_category: sqlite_health_smoke_completed`, `nodes_started: 1`, `nodes_healthy: 1`, `http_health_status: 200`, `database_connection_tested: true`, `child_reaped: true`, `database_target_supplied: false`. |
| `postgres-single-functional.json` | `functional_only` | PostgreSQL-single parser and HTTP/database health smoke completed; status `pass`, `status_category: postgresql_functional_health_smoke_completed`, `nodes_started: 1`, `nodes_healthy: 1`, `node_health_statuses: [200]`, `database_connection_tested: true`, `child_reaped: true`, `database_target_supplied: true`. |
| `postgres-multi-functional.json` | `functional_only` | PostgreSQL two-node multi parser and HTTP/database health smoke completed; status `pass`, `status_category: postgresql_functional_health_smoke_completed`, `nodes_started: 2`, `nodes_healthy: 2`, `node_health_statuses: [200, 200]`, `database_connection_tested: true`, `child_reaped: true`, `database_target_supplied: true`. |

All three reports carry `evidence_class: functional_only`,
`qualification_evidence: false`, and a 51-cell `matrix` in which every cell is
`not_run` with `status_category: functional_only_is_not_qualification`;
per-node and fleet metrics are unset and correctness audits are `not_run`. Each
report also records `fixture_parser_status: pass` and retains only the boolean
`database_target_supplied` (never the database URL, username, password, or DSN).

No report claims capacity, latency, throughput, failover, reconciliation, or a
serving envelope. The PostgreSQL reports record
`postgresql.service_version: not_measured`; the local disposable service used
for the smoke was Homebrew PostgreSQL 17.12 (observed outside the report).

## Host and binary

- Host reported by the runner: Darwin 25.6.0, arm64, 14 logical CPUs;
  `representative_linux_hardware_available: false`.
- PostgreSQL service: local disposable Homebrew PostgreSQL 17.12 on the local
  macOS host, with the default local socket directory `/tmp`; each run created a
  fresh temporary database and dropped it after the smoke. The retained reports
  record `postgresql.service_version: not_measured`.
- Binary: `rust/target/release/eggpool`, SHA-256
  `8cf4c7f248ac606288af961aff9ea14da9f7657b03f67b9643a928d0ffaf1b52`,
  byte size `64938320`.
- Build command: `cargo build --manifest-path rust/Cargo.toml --locked --release`
  against the unchanged Rust tree at commit `d61f67ae`.

## Fixtures

Fixtures live under `tests/tooling/fixtures/qualification/` and declare
`[deployment].capacity = "public"`, a public deployment profile, loopback
listener/provider placeholders, and credentials only through named environment
variables. No fixture contains a real credential or DSN.

| Topology | Fixture | SHA-256 |
|---|---|---|
| `sqlite_single` | `public-scale-sqlite.toml` | `5fcd2957b3631e76b2a653e2fffa2108b93688822f1f4ea07aef95c1e627704c` |
| `postgres_single` | `public-scale-postgres-single.toml` | `f100b5438acc3ac80fac45a0da36b55935cd2098272b2b4a98541bd657145ca3` |
| `postgres_multi` | `public-scale-postgres-multi.toml` | `68b52ea539cde47c22e59cd7a938b95ae0cd24d2b17498ccc03aec857525aa3b` |

## Exact sanitized commands and results

Run from the repository root on the host above. The database name and local DSN
below are placeholders; the real disposable database name and database URL were
supplied only through the parent environment for the run and were not written to
any report or document.

```bash
# SQLite single
python3 scripts/qualification_public_scale.py --functional-only \
  --binary rust/target/release/eggpool --topology sqlite_single \
  --output artifacts/qualification/public-production-m019/sqlite-functional.json

# PostgreSQL single, fresh disposable local database
DB=eggpool_m019_artifact_single_<pid>
createdb -h /tmp "$DB"
EGGPOOL_QUALIFICATION_DATABASE_URL="postgresql://<local-user>@%2Ftmp/$DB?sslmode=disable" \
  python3 scripts/qualification_public_scale.py --functional-only \
  --binary rust/target/release/eggpool --topology postgres_single \
  --output artifacts/qualification/public-production-m019/postgres-single-functional.json
dropdb -h /tmp "$DB"

# PostgreSQL two-node multi, fresh disposable local database
DB=eggpool_m019_artifact_multi_<pid>
createdb -h /tmp "$DB"
EGGPOOL_QUALIFICATION_DATABASE_URL="postgresql://<local-user>@%2Ftmp/$DB?sslmode=disable" \
  python3 scripts/qualification_public_scale.py --functional-only \
  --binary rust/target/release/eggpool --topology postgres_multi \
  --output artifacts/qualification/public-production-m019/postgres-multi-functional.json
dropdb -h /tmp "$DB"
```

Results:

- SQLite single: exit 0, status `pass`, one node healthy, health probe count
  `908`, child reaped.
- PostgreSQL single: exit 0, status `pass`, one node healthy, health probe count
  `6914`, database connection tested, child reaped.
- PostgreSQL two-node multi: exit 0, status `pass`, two nodes healthy with
  `[200, 200]`, health probe count `3444`, database connection tested, child
  reaped.

Additional checks run for this change set (recorded in detail in the closure
record):

- `uv run pytest tests/tooling/test_qualification_public_scale.py -q --tb=short --maxfail=1`:
  23 passed.
- `uv run pytest tests/tooling/ -q --tb=short --maxfail=1`: 642 passed, 1 skipped.
- `uv run ruff format --check scripts/ tests/tooling/`,
  `uv run ruff check scripts/ tests/tooling/`, `uv run pyright scripts/`,
  `uv run python scripts/validate_release_docs.py`, and `git diff --check`:
  pass.
- Sanitization scan: the three reports contain no DSN scheme, password, API key,
  token, or credential value; only the boolean `database_target_supplied` and a
  redacted fixture identifier are retained.

## Qualification boundary and reproduction limits

- This is functional startup/health evidence only: parser validation of every
  rendered node configuration, HTTP health, database connection/migration
  readiness, and child reaping on the local host. It is not load, capacity,
  latency, throughput, failover, lease, reconciliation, settlement, or
  serving-envelope evidence.
- It does not close `public-production` M008's Linux paced-stream 1,025
  condition and does not satisfy `public-production` M009's representative
  Linux hardware and real PostgreSQL service envelope gate. At this record's
  baseline M009 remained blocked; it subsequently closed through
  `plans/closure/public-production/009-status.md`, and these functional-only
  reports remain unchanged and are not capacity evidence.
- PostgreSQL runs use only a disposable local database supplied via
  `EGGPOOL_QUALIFICATION_DATABASE_URL`; without that variable the
  `--functional-only` PostgreSQL path stops after parser validation as blocked.
  Every node uses private temporary paths, unique reserved loopback ports, and
  short per-node runtime directories (`r0`, `r1`) to stay under macOS
  Unix-socket path limits.
- The runner is non-shipping and non-CI, does not replace
  `scripts/qualification_sbc.py`, does not weaken its physical Linux/aarch64
  refusal, and adds no qualification-only server path. No production runtime,
  schema, migration, configuration leaf, protocol, route, status, dependency, or
  ceiling changed.
- Reports were generated from a worktree with the M019 change set present but
  uncommitted (`working_tree_dirty: true`); the shipped binary was built from
  the unchanged Rust tree at commit `d61f67ae`.
