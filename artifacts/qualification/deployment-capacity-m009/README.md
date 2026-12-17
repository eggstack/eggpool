# M009 public-serving concurrency evidence

This directory holds the retained, machine-readable evidence for
`plans/implementation/deployment-capacity/009-evidence-gated-public-serving-concurrency.md`.
It supports the negative outcome recorded in
`plans/closure/deployment-capacity/009-status.md` and the decision in
`plans/adrs/ADR-0040-public-serving-concurrency-supports-no-change.md`.

**The outcome is a no-go: no production runtime, transport ceiling, or
configuration change shipped.** Every binary measured here is disposable;
none of them is a shipped artifact, and none of them is a build of the
current tree.

## What was compared

ADR-0039 requires a comparable comparison under an explicitly declared
`[deployment].capacity = "public"` posture before any production change.
The comparison ran two arms at client concurrency 64, 256, and 1024, with
three repetitions per cell, interleaved and order-alternated so that host
drift affects both arms of every pair. It is not a full 2x2 factorial over
the grid: the two 4,096-ceiling arms ran only at concurrency 1025, the
four-thread/1,024-ceiling arm has no 1025 cell, and six local cells ran at
concurrency 16.

| Arm | Runtime flavour | Transport ceilings | Binary |
|---|---|---|---|
| control | `current_thread` | 1024 / 1024 | `eggpool-ctl-rt0-c1024` |
| candidate A | worker pool, 4 threads | 1024 / 1024 | `eggpool-cand-rt4-c1024` |
| candidate B | `current_thread` | 4096 / 4096 | `eggpool-cand-rt0-c4096` |
| candidate C | worker pool, 4 threads | 4096 / 4096 | `eggpool-cand-rt4-c4096` |

Constants were compiled into each binary rather than delivered through the
environment, because the runner's server environment is closed and drops
unknown variables. Each binary therefore carries exactly one configuration,
and every cell was verified from the server's own startup line and its
operating-system thread count. See `binaries.sha256`.

The shipped baseline binary (`eggpool`, built from the unmodified tree) was
measured separately as `baseline/`; it is reported for context, not used for
the decision, because it was measured about an hour before the paired grid.

## Workload

- Declared posture: `[deployment].capacity = "public"` (recorded in 69 of
  the 108 retained JSON files' own `environment.declared_capacity_posture`;
  the 39 that carry none are the failed cells and the discarded stubs).
- Fixture: `tests/tooling/fixtures/qualification/sbc-benchmark-public.toml`,
  two enabled accounts, one provider with `max_connections = 32`.
- Provider latency profile: `paced-stream`.
- Client concurrency cells: 64, 256, 1024, and 1025 (one above the
  configured in-flight ceiling).
- Storage: a dedicated NVMe namespace inside the measurement host.

## Files

| Path | Contents |
|---|---|
| `baseline/` | The shipped baseline binary's matrix: the declared-public paced-stream cells (concurrency 1, 2, 4, 8, 16, 64, 256, 1024) and the local-posture finite control (concurrency 1, 2, 4, 8, 16). |
| `grid/` | The paired control/candidate grid: 33 cells, each with its runner report and its monitor transcript (`*.monitor.txt`). |
| `diag/` | The stabilization diagnostic: 10 cells named `-stab30-`, to test whether the convergence failures at concurrency 1024 and 1025 were caused by the runner's stabilization window. The runner applied its 3.0-second window throughout; the names state the 30-second window the diagnostic intended to test, and no retained report records a duration. |
| `preauth/` | The pre-authentication occupancy probes: three runs with their own startup transcript (`*.txt`). |
| `attribution/` | The failure-attribution cells: a pristine build of repository baseline `c5a7b4ed` measured at concurrency 1024 (three repetitions, 1,024 workers and 1,024 requests each), 1,025 (one repetition, 1,025 workers and 1,025 requests), and 256 (one repetition, 256 workers and 256 requests). |
| `discarded/` | Measurements that were **not** used, kept for the trail. See "Discarded measurements" below. |
| `binaries.sha256` | The SHA-256 identity and role of every measured binary. |
| `physical-attestation.md` | The measurement host's facts, including why it is not representative hardware. |

## Result summary

Paired cells, declared-public posture, paced-stream workload, three
repetitions per cell. A cell that did not converge is recorded as a failure
and is never counted as a pass.

| Client concurrency | Control (single-threaded, 1024) | Candidate A (4 threads, 1024) |
|---|---|---|
| 64 | 3/3 pass; stream p50 241 ms, p95 401 ms, ttft p95 322 ms; finite 583 req/s; peak RSS 55.5 MB | 3/3 pass; stream p50 222 ms, p95 350 ms, ttft p95 270 ms; finite 557 req/s; peak RSS 59.8 MB |
| 256 | 3/3 pass; stream p50 1038 ms, p95 1316 ms, ttft p95 1239 ms; finite 626 req/s; peak RSS 81.9 MB | 3/3 pass; stream p50 1006 ms, p95 1365 ms, ttft p95 1283 ms; finite 509 req/s; peak RSS 89.5 MB |
| 1024 | 2/3 pass; stream p50 2000 ms, p95 3114 ms, ttft p95 3033 ms; finite 352 req/s; peak RSS 152.4 MB | 1/3 pass; stream p50 2260 ms, p95 3931 ms, ttft p95 3850 ms; finite 774 req/s; peak RSS 167.3 MB |
| 1025 | 0/3 pass (convergence failure) | not run (the ceiling is identical to the control) |

| Client concurrency | Control (single-threaded, 1024) | Candidate B (single-threaded, 4096) | Candidate C (4 threads, 4096) |
|---|---|---|---|
| 1025 | 0/3 pass (convergence failure) | 0/3 pass (convergence failure) | 1/3 pass; stream p50 2503 ms, p95 4192 ms, ttft p95 4103 ms; finite 474 req/s; peak RSS 173.2 MB |

Local-posture controls (finite, concurrency 16) are unchanged by the
candidates: control 822 req/s (median), candidate C 810 req/s (median), and
the shipped baseline 812 req/s (median).

### The two facts that decide the outcome

1. **The transport ceilings were never the binding constraint.** The client
   concurrency in these cells is a *request* concurrency. The paced-stream
   fixture's own observed peak stayed at or below 34 active streams in any
   cell at any concurrency, because the provider fan-in is 32 upstream
   connections; that figure is the fixture's counter, not a server-side
   connection count. At
   client concurrency 1025 the 1024-ceiling control admitted every one of the
   1,025 requests — the cell transcripts show 2,161 request rows with 7 to
   35 left pending — and the one completed 1025 cell under the 4,096
   ceilings records client-side status counts of `{"200": 1025}`. No cell at
   any concurrency records a status other than `200`, so no request was ever
   refused by the ceiling. Raising the ceilings to 4096 therefore addresses a
   limit the measured workload never reaches.
2. **The runtime-flavour candidate produced no consistent difference.** At
   64 the candidate was slightly better on latency and slightly worse on
   throughput; at 256 it was a wash on latency and worse on throughput; at
   1024 it passed fewer repetitions and its latency percentiles were worse.
   The differences sit inside the run-to-run spread of the cells.

### Pre-authentication occupancy

Three probes opened unauthenticated TCP connections and then classified each
connection from the client side.

| Build | Ceiling | Offered | Held open | Closed with EOF and no HTTP response | Answered with any bytes | Server fd peak | RSS first -> peak | Threads |
|---|---|---|---|---|---|---|---|---|
| `eggpool-ctl-rt0-c1024` | 1024 | 1200 | 630 | 570 | 0 | 584 | 24.8 MB -> 29.6 MB | 2 |
| `eggpool-cand-rt0-c4096` | 4096 | 4500 | 2877 | 1623 | 0 | 1637 | 28.5 MB -> 42.6 MB | 2 |
| `eggpool-cand-rt4-c4096` | 4096 | 4500 | 3183 | 1317 | 0 | 1331 | 28.9 MB -> 39.2 MB | 6 |

The refusal is a silent transport-level close below authentication: no
connection ever received an HTTP status. In every build the server's
accepted-connection count plateaued *below* its own configured ceiling, and
a higher ceiling bought proportionally more pre-auth occupancy (and about
twice the resident memory) for no measured workload benefit.

### The convergence failures

The cells that failed at client concurrency 1024 and 1025 failed with
`benchmark state did not converge after stabilization`: a small number of
admitted requests remained `pending` with an active reservation after the
run. The failure affects every arm equally, survives the runner's
3.0-second stabilization window (`diag/`), and reproduces with a build that
carries none of the M009 code path. The `-stab30-` names state the window
the diagnostic intended to test; the runner never applied 30 seconds, and the
retained reports record no duration.

`attribution/` settles where it comes from. A pristine build of repository
baseline `c5a7b4ed` (`eggpool-head-c5a7b4ed`) was measured on the same host
with the same procedure:

| Cell | Result | Workers / requests per cell | Requests left pending with an active reservation |
|---|---|---|---|
| concurrency 1024, three repetitions | 3 of 3 failed | 1,024 / 1,024 | 104, 1, 78 |
| concurrency 1025, one repetition | failed | 1,025 / 1,025 | 16 |
| concurrency 256, one repetition | passed | 256 / 256 | 0 |

The attribution matrix is not a matched pair with the grid: the grid's
concurrency-256 cells issued 1,000 requests where the attribution cell
issued 256, and its concurrency-1024 cells issued 1,024. Every cell records
its own `request_count` and `client_concurrency`, so an attribution row is
read as its own matrix and is never compared with a grid cell of a different
count.

So the failure is a property of the shipped baseline at the top of the
measured concurrency range, not of any candidate and not of the M009 work.
It is recorded as an unresolved finding, not as a pass, and it is out of
M009's scope: M009 does not change durable budget or generation-lease
semantics.

## Discarded measurements

`discarded/` holds measurements that are not evidence for this decision.
They are retained so the trail is complete.

- `cand-rt4-ceil1024-*.json` and `ceiling-public-paced-c1025-*.json`: the
  first candidate grid. The first prototype delivered its knobs through
  environment variables read inside the server process, and the runner's
  server environment is closed, so the knobs never reached the spawned
  server. Every cell in that grid measured the shipped constants. The grid
  was rebuilt with compile-time constants and re-run; the discarded cells
  are kept only to show the correction.
- `preauth-*.json`: the first pre-authentication probe. Its own
  classification step failed with a Python traceback, so the files hold no
  measurement. The probe was corrected and re-run; `preauth/` holds the
  re-run.
