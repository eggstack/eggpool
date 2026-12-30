# Public Production M009 — Public-scale qualification evidence index

Status: closed through `plans/closure/public-production/009-status.md`. The
representative-host 51-cell matrix executed on the final corrected release
binary; every cell passed disposition and every applicable correctness audit
passed. Raw load-cell outcomes include measured PostgreSQL degradation and
binding limits and are recorded below without reinterpretation as a zero-error
serving envelope.

Repository baseline: `d61f67aed6958c85000dbabf0c2b41be1279fa72` (branch `feat/auto-20261217-281a7a49`),
`working_tree_dirty: true`; the reports were generated
from the uncommitted worktree state containing the corrective fixes, so
reproduction uses the recorded binary and fixture hashes. Schema head: v90
SQLite and v91 PostgreSQL; no schema or migration changed.

## Retained reports

| Report | Evidence class | Result |
|---|---|---|
| `matrix.json` | `qualification_matrix` | Historical pre-execution report: 51 blocked cells, metrics unset, correctness audits `not_run`; unchanged. |
| `sqlite-functional.json` | `functional_only` | Historical SQLite-single parser/health smoke; `http_health_status: 200`, all 51 matrix cells `not_run`; unchanged. |
| `postgres-single-parser.json` | `functional_only` | Historical parser-only check; runtime and database intentionally not attempted; unchanged. |
| `postgres-multi-parser.json` | `functional_only` | Historical parser-only check; runtime and database intentionally not attempted; unchanged. |
| `matrix-linux-2026-12-24.json` | `representative_linux_qualification` | Pre-M023 defect-trigger matrix: 51 disposition pass with correctness audits passing, but raw PostgreSQL multi-instance load cells returned mostly 503 responses (for example `postgres_multi-finite-c64-per_node` `200:13, 503:115` and `postgres_multi-finite-c256-per_node` `200:32, 503:480`); retained as M023 trigger evidence, not as the closure matrix. |
| `matrix-linux-2026-12-24-final.json` | `representative_linux_qualification` | Final closure matrix: 51 selected, 51 passed disposition, 0 failed, 0 blocked, 0 not_run; 447 correctness-audit `pass` and 216 expected `not_run` single-mode/single-tenant audits; raw load outcomes and scenario observations tabulated below. |

The focused M020 reproduction and its evidence index live under
`artifacts/qualification/public-production-m020/`; M019 functional-only
reports remain under `artifacts/qualification/public-production-m019/` and are
not capacity evidence. The split note and M023 corrective reference are
preserved by their own closure records.

## Host, PostgreSQL, binary, and fixtures

- Report generated: `2026-12-24T16:14:10Z` (unix `1798128850`), run mode `matrix_execution`, evidence class
  `representative_linux_qualification`, `qualification_evidence: true`, schema `qualification-public-scale.v1`.
- Host: Linux `6.8.0-149-generic`, kernel `#149-Ubuntu SMP PREEMPT_DYNAMIC Fri Oct 23 13:21:10 UTC 2026`;
  architecture `x86_64`, 16 logical CPUs,
  `Intel(R) Core(TM) i9-9900K CPU @ 3.60GHz`, 16622407680 bytes memory,
  `Gigabyte Technology Co., Ltd. Z390 AORUS MASTER`; `virtualization: none`,
  `containerized: false`, `representative_linux_hardware_available: true`.
- PostgreSQL: `16.16 (Ubuntu 16.16-0ubuntu0.24.04.1)`, service probe `pass`,
  socket class `unix_socket`, TLS mode `disable`;
  pool maximum connections by topology: `postgres_single=16`,
  `postgres_multi=16`,
  `sqlite_single=None`. No DSN, username, password, or socket path is recorded.
- Final binary: `eggpool`, SHA-256 `5ca697214a45d005d0d08c905f1a5cabfb8bb3a043042adcc7fd21e033f7b35e`, byte size `77986392`.
- Fixtures (each declares `[deployment].capacity = "public"`, public-paid profile,
  loopback placeholders, and environment-variable credentials only):

| Topology | Fixture | SHA-256 |
|---|---|---|
| `sqlite_single` | `public-scale-sqlite.toml` | `2924166a09f45f24f0e512a1648ddcecdab51003e40d62798e8e7e9b8295dbad` |
| `postgres_single` | `public-scale-postgres-single.toml` | `91ced9f3b9deb754a40346fffddcbe608894a97b2c6862b622aa8e4fa964c289` |
| `postgres_multi` | `public-scale-postgres-multi.toml` | `fed4ab955f68c0c5ab94e6adf12af7b5bc0cd8f83b42693c34f0ee8bf88b4510` |

## Exact commands and results

Run from the repository root on the representative Linux host with a loopback
fixture/provider/billing context and `ulimit -n 65535`. The PostgreSQL URL is
supplied only through the parent environment and is never placed in report,
docs, or command output; each PostgreSQL cell creates and drops its own
disposable database.

```bash
cargo build --manifest-path rust/Cargo.toml --locked --release
ulimit -n 65535
python3 scripts/qualification_public_scale.py --m008-reproduction \
  --binary rust/target/release/eggpool --stabilization-seconds 30 \
  --output artifacts/qualification/public-production-m020/reproduction.json
EGGPOOL_QUALIFICATION_DATABASE_URL=<ephemeral-disposable-local-postgresql-url> \
  python3 scripts/qualification_public_scale.py --run-matrix \
  --binary rust/target/release/eggpool \
  --output artifacts/qualification/public-production-m009/matrix-linux-2026-12-24-final.json
```

Execution summary from the final report: selected `51`,
passed `51`, failed `0`,
blocked `0`, not run `0`,
filtered out `0`, `stopped_early: false`,
topologies selected `sqlite_single, postgres_single, postgres_multi`. The matrix covers
14 SQLite-single cells, 15 PostgreSQL-single cells, and 22 PostgreSQL-multi
cells across finite/paced-stream workloads at 64/256/1,024 client concurrency
per node, per-node and fleet-distributed load shapes for multi, and explicit
failure scenarios.

## Final correctness audits

All applicable audits pass; `not_run` entries are the declared single-mode or
single-tenant exclusions, not failures.

| Topology | Cells | Passing audits | Audit coverage |
|---|---:|---|---|
| `sqlite_single` | 14 | 98 pass / 84 not run | Access control, active reservations, balance cache, credits, ledger postings, pending requests, and settlements pass in every cell; capacity permits, lease fencing, plan periods, PostgreSQL outage, shared limits, and task leader fencing are single-mode/single-tenant `not_run`. |
| `postgres_single` | 15 | 106 pass / 89 not run | The same seven checks plus `postgres_outage_fail_closed` on the outage cell pass; lease/capacity/shared-limit/leader checks remain single-mode `not_run`, and plan periods are `not_run`. |
| `postgres_multi` | 22 | 243 pass / 43 not run | Access control, active reservations, balance cache, capacity permits, credits, lease fencing, ledger postings, pending requests, settlements, shared limits, and task leader fencing pass in every cell; `postgres_outage_fail_closed` passes on the outage cell; plan periods remain `not_run`. |

Totals: `447` pass and `216` not run. No audit reported a violation; the matrix
records no stranded active reservation, pending request, or active split, no
ledger or balance-cache divergence, and no duplicate task leader.

## Final raw load-cell outcomes

`disposition: pass` on a load cell means the runner's cell expectations and
correctness audits passed, with bounded convergence; it does not mean zero
errors or a capacity guarantee. Status counts are exact HTTP/transport outcome
counts; `none` is a transport error without an HTTP status. Pool wait is the
fleet-reported total milliseconds of PostgreSQL acquire wait and, in
parentheses, the maximum single node wait maximum observed; `—` means the
metric does not apply (SQLite) or was not populated.

| Cell | Status counts | Errors | Refusals | RPS | p50 / p95 / p99 ms | TTFT p95 ms | Pool wait ms (max wait ms) | Converged s |
|---|---|---:|---:|---:|---|---:|---|---:|
| `sqlite_single-finite-c64-per_node` | `{"200": 64}` | 0 | 0 | 134.802 | 356.648 / 453.118 / 454.43 | — | — | 0.006 |
| `sqlite_single-finite-c256-per_node` | `{"200": 256}` | 0 | 0 | 125.227 | 1567.528 / 1914.132 / 1914.592 | — | — | 0.005 |
| `sqlite_single-finite-c1024-per_node` | `{"200": 1024}` | 0 | 0 | 106.324 | 7600.266 / 9270.161 / 9414.872 | — | — | 0.006 |
| `sqlite_single-paced_stream-c64-per_node` | `{"200": 64}` | 0 | 0 | 106.956 | 470.543 / 478.166 / 580.759 | 345.415 | — | 0.005 |
| `sqlite_single-paced_stream-c256-per_node` | `{"200": 256}` | 0 | 0 | 99.853 | 1258.694 / 1278.331 / 2499.885 | 1122.363 | — | 0.006 |
| `sqlite_single-paced_stream-c1024-per_node` | `{"200": 1024}` | 0 | 0 | 314.181 | 2435.062 / 2922.859 / 2974.806 | 2274.772 | — | 0.518 |
| `postgres_single-finite-c64-per_node` | `{"200": 64}` | 0 | 0 | 52.973 | 965.552 / 1171.353 / 1205.892 | — | 44104.0 (max 527) | 0.072 |
| `postgres_single-finite-c256-per_node` | `{"200": 256}` | 0 | 0 | 59.032 | 3551.259 / 4212.735 / 4319.189 | — | 836341.0 (max 2429) | 0.073 |
| `postgres_single-finite-c1024-per_node` | `{"200": 564, "500": 460}` | 460 | 0 | 53.251 | 7432.117 / 10108.869 / 10295.667 | — | 7267150.0 (max 5002) | 0.081 |
| `postgres_single-paced_stream-c64-per_node` | `{"200": 64}` | 0 | 0 | 70.104 | 601.354 / 906.115 / 907.249 | 731.295 | 35987.0 (max 518) | 0.399 |
| `postgres_single-paced_stream-c256-per_node` | `{"200": 256}` | 0 | 0 | 60.896 | 2679.763 / 4132.529 / 4137.002 | 2665.518 | 830465.0 (max 2235) | 0.4 |
| `postgres_single-paced_stream-c1024-per_node` | `{"200": 574, "500": 450}` | 450 | 0 | 44.411 | 7196.473 / 8206.565 / 12523.673 | 6900.748 | 8056564.0 (max 5002) | 0.904 |
| `postgres_multi-finite-c64-per_node` | `{"200": 128}` | 0 | 0 | 36.267 | 1552.871 / 1778.958 / 1804.853 | — | 150547.0 (max 371) | 0.074 |
| `postgres_multi-finite-c64-fleet_distributed` | `{"200": 128}` | 0 | 0 | 37.856 | 2957.67 / 3319.195 / 3346.908 | — | 287407.0 (max 737) | 0.072 |
| `postgres_multi-finite-c256-per_node` | `{"200": 512}` | 0 | 0 | 22.736 | 9332.583 / 12695.578 / 12995.391 | — | 5164633.0 (max 3547) | 0.073 |
| `postgres_multi-finite-c256-fleet_distributed` | `{"200": 476, "500": 10, "503": 26}` | 36 | 0 | 20.264 | 19833.64 / 23052.03 / 23326.504 | — | 10007199.0 (max 5001) | 0.072 |
| `postgres_multi-finite-c1024-per_node` | `{"200": 709, "500": 879, "503": 460}` | 1339 | 0 | 15.16 | 18968.238 / 22734.039 / 23202.53 | — | 35190344.0 (max 5044) | 0.075 |
| `postgres_multi-finite-c1024-fleet_distributed` | `{"200": 345, "500": 532, "503": 1132, "none": 39}` | 1703 | 0 | 11.385 | 10930.21 / 27800.168 / 30030.267 | — | 29754908.0 (max 5020) | 2.027 |
| `postgres_multi-paced_stream-c64-per_node` | `{"200": 120, "503": 8}` | 8 | 0 | 15.114 | 2993.019 / 4741.559 / 4862.458 | 3156.69 | 381556.0 (max 1214) | 0.464 |
| `postgres_multi-paced_stream-c64-fleet_distributed` | `{"200": 114, "503": 14}` | 14 | 0 | 21.456 | 4065.782 / 5183.247 / 5269.398 | 4074.683 | 454485.0 (max 1209) | 0.73 |
| `postgres_multi-paced_stream-c256-per_node` | `{"200": 512}` | 0 | 0 | 22.202 | 9355.227 / 11416.185 / 11849.314 | 8105.363 | 5840861.0 (max 2771) | 0.406 |
| `postgres_multi-paced_stream-c256-fleet_distributed` | `{"200": 488, "500": 20, "503": 4}` | 24 | 0 | 25.659 | 15264.304 / 18399.693 / 18846.115 | 14468.739 | 9218112.0 (max 5001) | 0.397 |
| `postgres_multi-paced_stream-c1024-per_node` | `{"200": 958, "500": 718, "503": 372}` | 1090 | 0 | 20.16 | 19072.321 / 21832.587 / 23907.582 | 19072.877 | 39965475.0 (max 5002) | 1.711 |
| `postgres_multi-paced_stream-c1024-fleet_distributed` | `{"200": 485, "500": 243, "503": 1320}` | 1563 | 0 | 18.668 | 5015.804 / 22465.283 / 25539.274 | 20430.107 | 25363067.0 (max 5002) | 0.401 |

Key measured facts:

- **SQLite single:** all six load cells returned HTTP 200 with zero errors and
  zero refusals; throughput ranged 99.853–314.181 rps and p99 latency
  454.430–9,414.872 ms across the requested concurrency grid. All cells
  converged within 0.518 s.
- **PostgreSQL single:** finite and paced-stream 64/256 cells returned HTTP 200
  with zero errors but showed substantial pool waiting (single-node 16-connection
  pool; c256 finite p99 4,319.189 ms and 836,341 ms total pool wait). At 1,024
  clients, finite `200:564, 500:460` (460 errors; p50/p95/p99
  7,432.117/10,108.869/10,295.667 ms; pool wait 7,267,150 ms, max 5,002 ms;
  53.251 rps) and paced `200:574, 500:450` (450 errors; p50/p95/p99
  7,196.473/8,206.565/12,523.673 ms; pool wait 8,056,564 ms, max 5,002 ms;
  44.411 rps). All cells converged within 0.904 s with zero stranded requests,
  reservations, or splits.
- **PostgreSQL multi:** finite 64-client per-node and fleet cells returned HTTP
  200 with zero errors (p99 1,804.853/3,346.908 ms). Residual failures appear
  under other cells: paced 64 per-node `200:120, 503:8` and fleet
  `200:114, 503:14`; finite 256 fleet `200:476, 500:10, 503:26` (36 errors);
  paced 256 fleet `200:488, 500:20, 503:4` (24 errors); finite 1,024 per-node
  `200:709, 500:879, 503:460` (1,339 errors) and fleet
  `200:345, 500:532, 503:1132, none:39` (1,703 errors); paced 1,024 per-node
  `200:958, 500:718, 503:372` (1,090 errors) and fleet
  `200:485, 500:243, 503:1320` (1,563 errors). Aggregate pool wait reaches
  39,965,475 ms with per-node maximum waits up to 5,044 ms; p99 latency ranges
  from 1,804.853 ms to 30,030.267 ms and throughput 11.385–37.856 rps across
  the multi load cells. All cells converged within 2.027 s with zero stranded
  requests, reservations, or splits and all applicable correctness audits
  passing.
- **Pre-M023 trigger evidence:** `matrix-linux-2026-12-24.json` remains as the
  defect-trigger report; its raw multi cells were mostly 503
  (`postgres_multi-finite-c64-per_node` `200:13, 503:115` and
  `postgres_multi-paced_stream-c64-per_node` `200:13, 503:115`, 0 refusals).
  M023 removed that retry-storm failure mode, but the final raw cells above
  show the remaining degraded envelope and are not evidence of an all-200
  envelope.

## Final raw failure-scenario outcomes

Every scenario cell passed its expectation with `converged: true` within 2.027 s;
the status counts and scenario observations are exact report facts. Expected
refusals (such as shared-limit `429` or capacity-cap `503`) and expected
provider failures are part of the scenario, while any unexpected non-2xx count is
still shown below rather than hidden.

| Cell | Status counts | Errors | Refusals | Converged s | Scenario observations (exact JSON) |
|---|---|---:|---:|---:|---|
| `sqlite_single-paced_stream-c64-scenario-node_stop` | `{"200": 18, "none": 46}` | 46 | 0 | 0.005 | `{"active_stream_observed": true, "down_probe_status": null, "expired_node_lease_observed": false, "ready_after_restart": true, "restarted_healthy": true, "scenario": "node_stop", "survivor_completed": 0, "survivor_total": 0}` |
| `sqlite_single-paced_stream-c64-scenario-node_kill` | `{"none": 64}` | 64 | 0 | 0.005 | `{"active_stream_observed": true, "down_probe_status": null, "expired_node_lease_observed": false, "ready_after_restart": true, "restarted_healthy": true, "scenario": "node_kill", "survivor_completed": 0, "survivor_total": 0}` |
| `sqlite_single-paced_stream-c64-scenario-client_cancellation` | `{"200": 64}` | 0 | 0 | 0.006 | `{"cancelled_count": 64, "scenario": "client_cancellation", "total": 64}` |
| `sqlite_single-paced_stream-c64-scenario-stream_backpressure` | `{"200": 64}` | 0 | 0 | 0.005 | `{"completed_count": 64, "scenario": "stream_backpressure", "slow_reader_delay_seconds": 0.05, "total": 64}` |
| `sqlite_single-finite-c64-scenario-pool_saturation` | `{"200": 64}` | 0 | 0 | 0.005 | `{"completed_count": 64, "scenario": "pool_saturation", "total": 64}` |
| `sqlite_single-finite-c64-scenario-provider_failure_timeout` | `{"200": 8, "503": 56}` | 8 | 48 | 0.005 | `{"provider_completed_delta": 8, "provider_failed_delta": 8, "scenario": "provider_failure_timeout"}` |
| `sqlite_single-finite-c64-scenario-shared_limit` | `{"200": 11, "429": 53}` | 0 | 53 | 0.005 | `{"completed_count": 11, "global_limit": 12, "refused_count": 53, "scenario": "shared_limit", "total": 64}` |
| `sqlite_single-finite-c64-scenario-capacity_cap` | `{"200": 2, "503": 62}` | 0 | 62 | 0.005 | `{"capacity_policy_rows": 1, "completed_count": 2, "provider_peak_active_requests": 2, "refused_count": 62, "scenario": "capacity_cap", "total": 64}` |
| `postgres_single-paced_stream-c64-scenario-node_stop` | `{"200": 64}` | 0 | 0 | 0.118 | `{"active_stream_observed": true, "down_probe_status": null, "expired_node_lease_observed": false, "ready_after_restart": true, "restarted_healthy": true, "scenario": "node_stop", "survivor_completed": 0, "survivor_total": 0}` |
| `postgres_single-paced_stream-c64-scenario-node_kill` | `{"none": 64}` | 64 | 0 | 0.072 | `{"active_stream_observed": true, "down_probe_status": null, "expired_node_lease_observed": false, "ready_after_restart": true, "restarted_healthy": true, "scenario": "node_kill", "survivor_completed": 0, "survivor_total": 0}` |
| `postgres_single-finite-c64-scenario-postgres_outage` | `{"503": 64}` | 64 | 0 | 0.073 | `{"outage_all_nodes_fail_closed": true, "outage_observed": true, "outage_ready_status": 503, "outage_ready_statuses": [503], "outage_requests_delta": 0, "outage_wave_completed": 0, "outage_wave_total": 64, "ready_after_restore": true, "recovery_wave_completed": 64, "recovery_wave_total": 64, "scenario": "postgres_outage"}` |
| `postgres_single-paced_stream-c64-scenario-client_cancellation` | `{"200": 64}` | 0 | 0 | 0.405 | `{"cancelled_count": 64, "scenario": "client_cancellation", "total": 64}` |
| `postgres_single-paced_stream-c64-scenario-stream_backpressure` | `{"200": 64}` | 0 | 0 | 0.398 | `{"completed_count": 64, "scenario": "stream_backpressure", "slow_reader_delay_seconds": 0.05, "total": 64}` |
| `postgres_single-finite-c64-scenario-pool_saturation` | `{"200": 64}` | 0 | 0 | 0.072 | `{"completed_count": 64, "scenario": "pool_saturation", "total": 64}` |
| `postgres_single-finite-c64-scenario-provider_failure_timeout` | `{"200": 32, "503": 32}` | 32 | 0 | 0.071 | `{"provider_completed_delta": 32, "provider_failed_delta": 32, "scenario": "provider_failure_timeout"}` |
| `postgres_single-finite-c64-scenario-shared_limit` | `{"200": 11, "429": 53}` | 0 | 53 | 0.07 | `{"completed_count": 11, "global_limit": 12, "refused_count": 53, "scenario": "shared_limit", "total": 64}` |
| `postgres_single-finite-c64-scenario-capacity_cap` | `{"200": 2, "503": 62}` | 0 | 62 | 0.071 | `{"capacity_policy_rows": 1, "completed_count": 2, "provider_peak_active_requests": 2, "refused_count": 62, "scenario": "capacity_cap", "total": 64}` |
| `postgres_multi-paced_stream-c64-scenario-node_stop` | `{"200": 63, "503": 1}` | 1 | 0 | 0.069 | `{"active_stream_observed": true, "down_probe_status": null, "expired_node_lease_observed": false, "ready_after_restart": true, "restarted_healthy": true, "scenario": "node_stop", "survivor_completed": 8, "survivor_total": 8}` |
| `postgres_multi-paced_stream-c64-scenario-node_kill` | `{"none": 64}` | 64 | 0 | 0.069 | `{"active_stream_observed": true, "down_probe_status": null, "expired_node_lease_observed": true, "ready_after_restart": true, "restarted_healthy": true, "scenario": "node_kill", "survivor_completed": 8, "survivor_total": 8}` |
| `postgres_multi-paced_stream-c64-scenario-leader_failover` | `{"200": 16}` | 0 | 0 | 0.145 | `{"down_probe_status": null, "failover_verified": true, "killed_node_index": 1, "leader_tick_observed": true, "new_fencing_epoch": 2, "old_fencing_epoch": 1, "pre_convergence_waited_seconds": 0.07, "ready_after_restart": true, "restarted_healthy": true, "scenario": "leader_failover", "stale_leader_row_observed": true, "survivor_completed": 8, "survivor_total": 8, "takeover_waited_seconds": 299.862}` |
| `postgres_multi-finite-c64-scenario-postgres_outage` | `{"503": 128}` | 128 | 0 | 0.147 | `{"outage_all_nodes_fail_closed": true, "outage_observed": true, "outage_ready_status": 503, "outage_ready_statuses": [503, 503], "outage_requests_delta": 0, "outage_wave_completed": 0, "outage_wave_total": 128, "ready_after_restore": true, "recovery_wave_completed": 128, "recovery_wave_total": 128, "scenario": "postgres_outage"}` |
| `postgres_multi-paced_stream-c64-scenario-client_cancellation` | `{"200": 128}` | 0 | 0 | 0.6 | `{"cancelled_count": 128, "scenario": "client_cancellation", "total": 128}` |
| `postgres_multi-paced_stream-c64-scenario-stream_backpressure` | `{"200": 117, "503": 11}` | 11 | 0 | 0.557 | `{"completed_count": 117, "scenario": "stream_backpressure", "slow_reader_delay_seconds": 0.05, "total": 128}` |
| `postgres_multi-finite-c64-scenario-pool_saturation` | `{"200": 128}` | 0 | 0 | 0.121 | `{"completed_count": 128, "scenario": "pool_saturation", "total": 128}` |
| `postgres_multi-finite-c64-scenario-provider_failure_timeout` | `{"200": 48, "503": 80}` | 53 | 27 | 0.076 | `{"provider_completed_delta": 48, "provider_failed_delta": 48, "scenario": "provider_failure_timeout"}` |
| `postgres_multi-finite-c64-scenario-shared_limit` | `{"200": 11, "429": 117}` | 0 | 117 | 0.071 | `{"completed_count": 11, "global_limit": 12, "refused_count": 117, "scenario": "shared_limit", "total": 128}` |
| `postgres_multi-finite-c64-scenario-capacity_cap` | `{"200": 7, "500": 2, "503": 119}` | 5 | 116 | 0.106 | `{"capacity_policy_rows": 1, "completed_count": 7, "provider_peak_active_requests": 2, "refused_count": 116, "scenario": "capacity_cap", "total": 128}` |

## Binding constraints and unmeasured boundaries

- **Binding limits measured:** shared coordination serializes on its keys, and
  the recorded PostgreSQL fixtures configure a pool of 16 connections per node;
  the final matrix shows pool waits around the 5,000 ms acquire timeout
  (per-node maximum observed 5,044 ms), elevated p95/p99
  tails, and 500/503/transport outcomes that increase with workload and
  concurrency, especially at 1,024 clients. These are binding limits of the
  measured configuration, not a request to change runtime flavour, transport
  ceilings, pool defaults, or coordination semantics.
- **Correctness is separate from error-free capacity:** every cell's applicable
  correctness audits pass and every cell converges with no stranded reservation,
  pending request, or active split, but the raw error counts mean no zero-error
  serving envelope is claimed for PostgreSQL single or multi topologies.
- **Leader failover:** the multi leader-failover cell observed a stale leader row
  after killing the leader, then a new fencing epoch 2 takeover after the
  bounded lease expiry (`takeover_waited_seconds: 299.862`), with 8/8 survivor
  requests completed and restoration healthy. This is the measured lease-expiry
  boundary, not an instantaneous failover guarantee.
- **Outage behavior:** the PostgreSQL outage cells observed all nodes failing
  closed with `503` readiness and zero completed outage-wave requests, then
  full recovery (64/64 single and 128/128 multi recovery wave). This is the
  measured fail-closed/recovery behavior for the disposable local PostgreSQL
  socket outage scenario.
- **Not measured:** other hardware, PostgreSQL versions or TLS/network topologies,
  multi-host network latency, longer soaks, workloads beyond the fixed
  finite/paced-stream fixtures, concurrency above the declared grid, long-term
  retention, backup/restore, and production load-balancer behavior. The matrix
  used loopback provider/billing fixtures and fixed bounded request bodies.
- **Functional-only boundary:** the retained M019 functional-only reports and the
  original blocked `matrix.json` make no load, capacity, latency, failover,
  reconciliation, or serving-envelope claim.

## Reproduction boundary

The runner is non-shipping and non-CI. It does not replace
`scripts/qualification_sbc.py` or weaken that runner's physical Linux/aarch64
refusal; no qualification-only server path or SQLite fallback exists. The
final matrix and M020 reproduction were generated from the operator-supplied
representative Linux host with disposable local PostgreSQL databases and
sanitized loopback fixtures. The evidence contains no DSN, credential, token,
password, prompt, body, raw endpoint/address, upstream account, or provider
payload. `public-production` M009 is closed through
`plans/closure/public-production/009-status.md`; the roadmap and registry record
the closure and the measured degradation and binding limits.

## Corrective evidence erratum — M024

Added by `public-production` M024 without modifying any retained report or any
historical closure record. The M009 correctness conclusions stand: all 51
cells executed, passed disposition, and every applicable correctness audit
passed (447 `pass`, 216 `not_run`) with zero stranded pending request, active
reservation, or active split. This erratum corrects interpretation of retained
columns and records the code/tooling fix; no full matrix rerun is claimed for
M024.

- **Sanitizer depth defect.** The report sanitizer used `MAX_JSON_DEPTH = 6`
  when this matrix was written. Every per-node `status_counts` leaf value
  (117 of 117) and per-node `category_counts` leaf value (110 of 110) was
  written as `null` even though the fleet-level counts were retained. M024
  raised the bound to 8 and added retention tests, so future reports keep
  those per-node leaves; the retained JSON remains unchanged and still shows
  `null` for those leaves. The rendered per-node error counts in this index
  come from `error_count` scalars, not the nulled count maps.
- **Recorded pool snapshots were incoherent.** All 118 PostgreSQL runtime
  snapshots in the retained report (59 `runtime_before` plus 59
  `runtime_after`) were recounted: 36 snapshots exceeded the configured
  capacity, all in `runtime_after`, across 19 cells (2 `postgres_single`
  snapshots and 34 `postgres_multi` snapshots). The maximum recorded idle
  count was 18 for a 16-connection pool
  (`postgres_multi-paced_stream-c64-scenario-stream_backpressure`, node 2,
  `in_use: 0`, `idle: 18`); many snapshots recorded `in_use: 0` with
  `idle: 17` or `18`. The pre-M024 `PostgresLease::drop` released its
  semaphore permit before returning the slot to the idle list and diagnostics
  read permits and idle separately, so these snapshots are evidence of that
  diagnostic/connection-accounting defect, not of a higher pool capacity or
  extra concurrency. M024 makes pool state one locked invariant and reads
  diagnostics from one snapshot; the retained report is not rewritten.
- **Load-cell pass is not an error-free claim.** The 24 load cells all have
  `disposition: pass`, but 10 of the 24 recorded non-200/transport errors,
  totalling 6,687 errors. Load-cell expectation was `fleet_completed >= 1`
  (plus convergence, audits, and runtime diagnostics validity), so a cell can
  pass while most requests fail. See the raw load table above for each cell's
  exact counts; no zero-error serving envelope is claimed.
- **Refusal classifier caveat.** `refusal_count` is derived from status 429 or
  a raw body substring match against the five literal `REFUSAL_MARKERS`
  entries; it is not a structured refusal-code classification. All 10 load
  cells with errors report `refusal_count: 0` (their 500/503 responses do not
  match those markers), so error and refusal columns must be read as
  classifier outputs.
- **`status_key: none` merges timeouts and transport errors.** The status-key
  mapping writes `none` for any outcome without an HTTP status, merging client
  timeouts and transport errors. The retained load cells contain 39 `none`
  outcomes, all in `postgres_multi-finite-c1024-fleet_distributed`; that
  cell's fleet `category_counts` records `timeout: 39` (no transport error)
  and its p99 latency is 30,030.267 ms against the 30 s
  `REQUEST_TIMEOUT_SECONDS`. Because per-node `category_counts` were nulled
  by the sanitizer, the retained per-node status maps cannot make that
  distinction; M024's depth fix preserves `category_counts` in future
  reports.
- **Fleet pool wait is an aggregate sum.** The fleet pool-wait column sums
  per-node `database_pool_wait_ms` acquire-wait deltas across nodes (and
  requests); it is cumulative wait, not a single request latency. The
  parenthetical maximum is the maximum single-node wait maximum. For example,
  the retained `postgres_multi-finite-c1024-fleet_distributed` node snapshots
  show waits of 15,097,640 ms and 14,657,268 ms, which sum to the fleet value
  29,754,908 ms.
- **Convergence timing excludes failover clock.** `converged s` is
  `_wait_for_convergence` measured after the wave or scenario returns; it
  excludes load duration and scenario failover/takeover wait, which are
  recorded separately (for example `takeover_waited_seconds: 299.862` and
  `pre_convergence_waited_seconds` in the leader-failover cell). The table's
  0.005–2.027 s convergence values are post-wave database-drain times only.
- **`not_run` audit labels are not all topology exclusions.** Of the 216
  `not_run` audit rows, 51 are `plan_periods` with category
  `no_plan_period_rows_shipped_plan_grant_zero` (no plan-period rows were
  provisioned by the fixtures), not a single-mode/single-tenant exclusion. The
  remaining 165 are declared exclusions: 29 each for `capacity_permits`,
  `lease_fencing`, `shared_limits`, and `task_leader_fencing` on single-mode
  cells, plus 49 `postgres_outage_fail_closed` non-outage cells.
- **Immutable history.** No retained JSON report, historical closure record
  (`009`, `019`–`023`), accepted ADR, schema, migration, configuration leaf,
  runtime flavour, or transport ceiling changed in M024; this appended
  section is the only change to this evidence index.
