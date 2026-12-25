# Public Production M020 — Finalization-supervisor and PostgreSQL pool diagnostics evidence index

Status: closed through `plans/closure/public-production/020-status.md`.

Repository baseline: `d61f67aed6958c85000dbabf0c2b41be1279fa72` (branch
`feat/auto-20261217-281a7a49`). The report records `working_tree_dirty: true`
because it was generated against the uncommitted M020 change set above this
baseline. Schema head: v90 SQLite and v91 PostgreSQL; no schema or migration
changed.

## Retained report

| Report | Evidence class | Result |
|---|---|---|
| `reproduction.json` | `representative_linux_qualification` | `run_mode: m008_reproduction`, `run_status: pass`, `all_passed: true`, `all_converged: true`, grid `[1024, 1025]`; both SQLite paced-stream runs observed zero pending requests, zero active reservations, and zero active splits after the bounded convergence window. The 51-cell matrix entries in this report are `not_run` with `m008_reproduction_only_not_matrix_execution`; full matrix evidence is recorded under the closed `public-production` M009 evidence and closure. |

The report records `qualification_evidence: true` for the M008 paced-stream
convergence reproduction only. It makes no PostgreSQL throughput, fleet,
latency, failover, or serving-envelope claim.

## Host and binary

- Host reported by the runner: Linux `6.8.0-149-generic`
  (`#149-Ubuntu SMP PREEMPT_DYNAMIC Fri Oct 23 13:21:10 UTC 2026`), x86_64,
  16 logical CPUs, 16,622,407,680 bytes total memory, Intel Core i9-9900K,
  Gigabyte Z390 AORUS MASTER, `virtualization: none`, `containerized: false`,
  `representative_linux_hardware_available: true`.
- PostgreSQL service probe recorded by the runner:
  `service_probe_status: not_measured`, `service_version: not_measured`; this
  reproduction mode performs no PostgreSQL query.
- Binary: `rust/target/release/eggpool`, SHA-256
  `5ca697214a45d005d0d08c905f1a5cabfb8bb3a043042adcc7fd21e033f7b35e`,
  byte size `77986392`.
- Build command: `cargo build --manifest-path rust/Cargo.toml --locked --release`
  against the working tree at baseline `d61f67ae` with the M020 diagnostics and
  runner changes plus the M021 shared-SQL, M022 crash-reconciliation, and M023
  shared-coordination corrective fixes present, so the reproduction binary
  matches the final M009 matrix binary.
- The retained report was rerun after the M023 fix so it matches the final
  M009 matrix binary; its recorded fields are summarized in the table below.

## Fixtures

Fixtures live under `tests/tooling/fixtures/qualification/` and declare
`[deployment].capacity = "public"`, a public deployment profile, loopback
listener/provider placeholders, and credentials only through named environment
variables. No fixture contains a real credential or DSN.

| Topology | Fixture | SHA-256 |
|---|---|---|
| `sqlite_single` | `public-scale-sqlite.toml` | `2924166a09f45f24f0e512a1648ddcecdab51003e40d62798e8e7e9b8295dbad` |
| `postgres_single` | `public-scale-postgres-single.toml` | `91ced9f3b9deb754a40346fffddcbe608894a97b2c6862b622aa8e4fa964c289` |
| `postgres_multi` | `public-scale-postgres-multi.toml` | `fed4ab955f68c0c5ab94e6adf12af7b5bc0cd8f83b42693c34f0ee8bf88b4510` |

## Exact sanitized command and results

Run from the repository root on the Linux host. The host name and paths are
placeholders; the reproduction uses only loopback fixtures and needs no database
URL. The stage limit was raised to `65535` because the 1,025-client run opens
more than the default descriptor limit.

```bash
cargo build --manifest-path rust/Cargo.toml --locked --release
ulimit -n 65535
python3 scripts/qualification_public_scale.py --m008-reproduction \
  --binary rust/target/release/eggpool --stabilization-seconds 30 \
  --output artifacts/qualification/public-production-m020/reproduction.json
```

| Concurrency | Status counts | Completed / errors | Supervisor `capacity_waits` before → after | `abandoned_registrations` before → after | Convergence | Latency p50 / p95 / p99 ms | Rate req/s | TTFT p95 ms |
|---|---|---|---|---|---|---|---|---|
| 1024 | `{"200": 1024}` | 1024 / 0 | 0 → 744 | 0 → 0 | `converged: true`, waited 0.526 s of 30 s; pending 0, active reservations 0, active splits 0 | 1706.663 / 2085.315 / 2151.749 | 410.361 | 1468.58 |
| 1025 | `{"200": 1024, "none": 1}` | 1024 / 1 (`transport_error`) | 0 → 750 | 0 → 0 | `converged: true`, waited 2.563 s of 30 s; pending 0, active reservations 0, active splits 0 | 5995.917 / 6967.425 / 7432.536 | 117.766 | 5546.278 |

Both runs ended with `active_jobs: 0`, `waiting_registrations: 0`,
`failed_jobs: 0`, `refused_registrations: 0`, and
`last_failure_present: false`. At 1,025, 1,024 requests completed with HTTP 200
and one request ended as a transport error with no HTTP status; this is the
observed shipped `max_connections` ceiling behavior, not a claim that every
request returned 200, and no ceiling was changed.

The correctness audit reported `pending_requests`, `active_reservations`,
`settlements`, `ledger_postings`, `balance_cache`, `credits`, and `access_control`
`pass` for both runs; single-mode-only entries (`lease_fencing`,
`capacity_permits`, `task_leader_fencing`, `shared_limits`) are `not_run` with
their single-mode categories, and PostgreSQL outage is `not_run` as expected.

## Reproduction boundary

This evidence reproduces the `public-production` M008 focused paced-stream grid
on representative Linux hardware using the SQLite single-node topology. It does
not replace `scripts/qualification_sbc.py`, does not establish a PostgreSQL or
multi-instance serving envelope, and changes no runtime, transport ceiling,
default, schema, migration, configuration leaf, protocol, route, status, or
dependency. The full 51-cell matrix is retained separately under the
`public-production` M009 evidence directory.
