# Public Production M009 — Public-scale qualification evidence index

Status: not closed. The non-shipping runner, fixtures, and functional-only
smoke evidence exist; the qualification matrix remains blocked on the
`public-production` M008 hard dependency and representative Linux hardware with
a real PostgreSQL service.

Repository baseline: `94a73be5226a3f2f82f26cce4a32a727a1afff11` (generated from
the branch working tree with the M009 tooling changes present, so each report
records `working_tree_dirty: true`). Schema head: v87.

## Retained reports

| Report | Evidence class | Result |
|---|---|---|
| `matrix.json` | `qualification_matrix` | 51 cells, all `blocked` with `representative_linux_hardware_unavailable`; no load run, metrics unset, correctness audits `not_run`. |
| `sqlite-functional.json` | `functional_only` | SQLite-single parser and HTTP health smoke completed; `http_health_status: 200`, one node started, database connection tested, child reaped. All 51 matrix cells remain `not_run` with `functional_only_is_not_qualification`. |
| `postgres-single-parser.json` | `functional_only` | Rendered PostgreSQL-single fixture passes the shipped config parser; runtime and database connection intentionally not attempted; status `blocked`. |
| `postgres-multi-parser.json` | `functional_only` | Rendered PostgreSQL-multi fixture passes the shipped config parser; runtime and database connection intentionally not attempted; status `blocked`. |

No report claims capacity, latency, throughput, failover, reconciliation, or a
serving envelope. The PostgreSQL reports validate configuration shape only; they
do not contact a database.

## Host and binary

- Host reported by the runner: Darwin 25.6.0, arm64, 14 logical CPUs;
  `representative_linux_hardware_available: false`.
- PostgreSQL service version: `not_measured`; no PostgreSQL service was
  contacted.
- Binary: `rust/target/release/eggpool`, SHA-256
  `ae1744a36cc28805f5b5cd22a523ec1356be6b3a242adba9d491eae2cd798328`,
  byte size `54273824`.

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

The PostgreSQL fixture parser check supplies only an obvious synthetic,
unconnected loopback DSN through `EGGPOOL_QUALIFICATION_DATABASE_URL` so the
shipped config parser can validate the file; no connection is opened.

## Exact commands and results

Run from the repository root on the host above:

```bash
python3 scripts/qualification_public_scale.py --help
python3 scripts/qualification_public_scale.py \
  --binary rust/target/release/eggpool \
  --output artifacts/qualification/public-production-m009/matrix.json
python3 scripts/qualification_public_scale.py --functional-only \
  --binary rust/target/release/eggpool --topology sqlite_single \
  --output artifacts/qualification/public-production-m009/sqlite-functional.json
python3 scripts/qualification_public_scale.py --functional-only \
  --binary rust/target/release/eggpool --topology postgres_single \
  --output artifacts/qualification/public-production-m009/postgres-single-parser.json
python3 scripts/qualification_public_scale.py --functional-only \
  --binary rust/target/release/eggpool --topology postgres_multi \
  --output artifacts/qualification/public-production-m009/postgres-multi-parser.json
python3 -m pytest tests/tooling/test_qualification_public_scale.py \
  tests/tooling/test_qualification_public_candidate_comparison.py -q --tb=short
```

Results:

- `--help`: exit 0.
- Matrix generation: exit 0, `cell_count: 51`, all cells blocked as above.
- SQLite functional smoke: exit 0, status `pass`.
- PostgreSQL-single and PostgreSQL-multi parser checks: parser status `pass`;
  each command exits 2 because the functional-only result is `blocked` before
  runtime is attempted by design. Both reports were still written.
- Focused tooling tests: 31 passed.

## Matrix cells and dispositions

The matrix covers 51 cells across:

- SQLite single, PostgreSQL single, and PostgreSQL multi topologies;
- `finite` and `paced_stream` workloads at 64, 256, and 1,024 client
  concurrency per node, with per-node and fleet-distributed load shapes for the
  multi topology;
- explicit failure scenarios: node stop, node kill, leader failover, database
  outage, pool saturation, capacity cap, and provider failure (per topology where
  declared).

Every cell records unset metrics and `not_run` correctness audits. The runner
declines to execute load cells until representative Linux hardware and a real
PostgreSQL service are available and `public-production` M008 has fully closed.

## Binding constraints and unmeasured cells

- Unmeasured: every load cell, failure scenario, database-contention/pool-wait
  measurement, shared-limit/lease overhead, failover time, reconciliation
  bound, per-node/fleet throughput, latency, and time-to-first-token figure.
- Not supported: any fleet capacity extrapolation, throughput or latency
  guarantee, serving envelope, runtime/transport-ceiling change, or claim that
  SQLite can serve multi-instance public load.
- Binding limits cannot be named until the matrix executes on representative
  hardware with a real PostgreSQL service.

## Reproduction boundary

The runner is non-shipping and non-CI. It does not replace
`scripts/qualification_sbc.py` or weaken that runner's physical Linux/aarch64
refusal. `public-production` M009 remains `blocked` in the roadmap and
registry; no closure record is written from these reports.
