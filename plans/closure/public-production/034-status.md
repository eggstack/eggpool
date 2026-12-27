# Public Production Milestone 034 — Closure Status

Status: closed

Source implementation plan:

- `plans/implementation/public-production/034-bounded-global-task-leader-failover.md`

Source subsystem roadmap:

- `plans/subsystems/public-production-roadmap.md#milestone-34--bounded-global-task-leader-failover`

Repository baseline reviewed: `a04f3576d75cfb50c44aa8f5e5e6dcfadf8a5979` (branch `feat/auto-20261217-281a7a49`), schema head v90 SQLite and v91 PostgreSQL; no schema or migration changed.

Implementation commits or pull requests:

- Working-tree change set against `a04f3576d75cfb50c44aa8f5e5e6dcfadf8a5979` — sets one code-owned 60-second leader lease TTL with derived TTL/3 renewal cadence, removes the independent supervisor renewal constant, extends renewal/abort/failover tests, updates plan, roadmap, registry, documentation, and this closure record; no separate implementation commit or pull request precedes this record.

## 1. Executive finding

Milestone 034 is closed. Global-task leadership failover is now bounded by a short code-owned lease window rather than minutes: `rust/src/coordination/mod.rs` owns the single production leader-lease TTL constant at 60 seconds and derives the renewal cadence as TTL/3 (20 seconds) through one helper consumed by the task supervisor and acquisition tests. `rust/src/task_supervisor.rs::run_callback` schedules the first renewal on that derived cadence, renews continuously while the callback runs, aborts the active callback and returns `LeaderUnavailable` when renewal fails, cancels and awaits the renewal task on every exit path, and keeps the existing `with_leader_fence` wrapper. Database-time expiry, holder/epoch/holder-id fencing, single-leader takeover, node-lease ownership, capacity permits, and strict money/auth transactionality are unchanged. No schema, migration, configuration leaf, environment override, task inventory/interval, second scheduler, runtime/transport ceiling, or capacity claim landed. Focused and full repository gates pass, including disposable-PostgreSQL leadership/fencing and multi-instance suites.

## 2. Requirement-to-evidence matrix

| Requirement | Evidence | Result | Notes |
|---|---|---|---|
| One code-owned production leader TTL (60 s) and derived TTL/3 renewal cadence with no independent supervisor constant | `rust/src/coordination/mod.rs:32`, `rust/src/coordination/mod.rs:36`, `rust/src/coordination/mod.rs:586`, `rust/src/coordination/mod.rs:1112`, `rust/src/task_supervisor.rs:2478` | pass | Unit tests pin the 60-second TTL, cadence no greater than TTL/3, at least two renewal attempts per lease window, and a source guard against a second supervisor renewal-interval constant; the acquisition API keeps its test-only TTL parameter. |
| Renewal loop renews during active callbacks and aborts the callback on renewal failure | `rust/src/task_supervisor.rs:2097`, `rust/src/task_supervisor.rs:2112`, `rust/src/task_supervisor.rs:2122`, `rust/src/task_supervisor.rs:2148`, `rust/src/task_supervisor.rs:2166`, `rust/src/task_supervisor.rs:2478` | pass | The renewal task starts on the derived cadence, renews independently of callback progress, notifies `lease_lost` on error, aborts and awaits the callback with `LeaderUnavailable`, and is aborted and awaited on success, error, timeout, panic, or external cancellation. |
| Follower cannot acquire before database-time expiry; expired holder cannot renew/release/commit; exactly one takeover winner and no duplicate callback | `rust/src/coordination/postgres_tests.rs:866`, `rust/src/coordination/postgres_tests.rs:932`, `rust/src/coordination/postgres_tests.rs:980`, `rust/src/task_supervisor.rs:3000` | pass | Disposable-PostgreSQL leadership test uses fixture-expiry updates rather than sleeps to prove database-time expiry, expired-holder renew rejection, fenced stale writes, single takeover epoch, and no duplicate leader callback; the supervisor PostgreSQL renewal fixture runs child checks on the same invariants. |
| Callback cancellation and lease-loss behavior preserve `with_leader_fence` and truthful outcome | `rust/src/task_supervisor.rs:1901`, `rust/src/task_supervisor.rs:2061`, `rust/src/task_supervisor.rs:2169`, `rust/src/task_supervisor.rs:2527` | pass | Existing leader-fence and post-callback verification tests remain green; the renewal failure path returns `LeaderUnavailable` and no callback writes after lease loss because fenced writes verify the epoch atomically. |
| Documentation states bounded failover policy, rollout limit, and outage/scheduling boundary | `docs/deployment.md:687`, `architecture/deep-dive-deployment.md:67`, `architecture/deep-dive-background.md:35`, `architecture/deep-dive-database.md:495` | pass | Documents state the 60-second TTL/20-second renewal, abort/awaited renewal behavior, mixed-version rollout caveat, and that failover is not bounded during database outage, partition, or host stall. |
| Plan, roadmap, registry, and closure citation guard agree | `plans/implementation/public-production/034-bounded-global-task-leader-failover.md:3`, `plans/subsystems/public-production-roadmap.md:2225`, `plans/registry.md:493`, `tests/tooling/test_closure_record_citations.py` | pass | The plan declares implemented; roadmap and registry record public-production M034 closed with this closure link; this record is registered in the closure citation guard. |
| Verification gates pass | Section 4 below | pass | Format, strict Clippy default and no-default, no-default check, full serial workspace suite, focused coordination/supervisor unit tests, disposable PostgreSQL suites, Ruff, Pyright, tooling pytest, release-doc validation, and diff checks pass. PostgreSQL results are labelled disposable/local. |
| No out-of-scope schema, configuration, task, runtime, ceiling, or capacity-claim change | Section 4 commands and diff checks against `a04f3576d75cfb50c44aa8f5e5e6dcfadf8a5979` | pass | No schema, migration, checksum, configuration leaf, environment override, new task/scheduler, node-lease/capacity-permit change, runtime/transport ceiling, or capacity claim landed; schema heads remain v90/v91. |

## 3. Production implementation evidence

- `rust/src/coordination/mod.rs`: sets `LEADER_LEASE_TTL_SECONDS = 60.0` as the sole production leader-lease TTL constant, adds `leader_renewal_interval(ttl)` returning TTL/3, derives `LeaderLease::renewal_interval()` from the same helper, and keeps `acquire_leader(ttl_seconds)` for focused short-TTL tests.
- `rust/src/task_supervisor.rs`: removes the independent `TASK_LEADER_RENEW_INTERVAL_S` authority, consumes the derived cadence in `run_callback`, schedules renewal on the cadence without an extra skipped interval, aborts the callback and returns `LeaderUnavailable` on renewal error, aborts and awaits the renewal task on every exit path, and keeps `with_leader_fence` around callback execution.
- `rust/src/coordination/postgres_tests.rs` and `rust/src/task_supervisor.rs` tests: assert production TTL/cadence bounds, single-cadence source guard, active-callback renewal across intervals, abort-on-lease-loss, renewal-task cleanup, expiry-only takeover with one winner, no duplicate callback, and fenced stale writes using fixture-expiry and database-state synchronization rather than fixed sleeps.
- `rust/tests/postgres_concurrency.rs` and `rust/tests/multi_instance.rs`: remaining shared leadership/fencing and multi-node scenarios stay green against the tightened TTL.
- `docs/deployment.md`, `architecture/deep-dive-background.md`, `architecture/deep-dive-deployment.md`, and `architecture/deep-dive-database.md`: document the 60-second TTL/20-second renewal policy, observed-bounded failover under healthy database/scheduler, rollout note for mixed-version fleets, abort/fencing behavior, and the no-guarantee boundary.
- `plans/implementation/public-production/034-bounded-global-task-leader-failover.md`, `plans/subsystems/public-production-roadmap.md`, and `plans/registry.md`: record implementation and closure; `tests/tooling/test_closure_record_citations.py` registers this record.

Not implemented by this milestone: schema/migration or new lease rows, configuration or environment TTL/renewal override, task inventory/interval changes, a second election mechanism or scheduler, node-lease TTL/renewal changes, capacity-permit changes, runtime/transport-ceiling changes, or representative failover timing measurement (owned by M038).

## 4. Verification executed

### Commands run

```bash
cargo fmt --manifest-path rust/Cargo.toml --all -- --check
cargo clippy --manifest-path rust/Cargo.toml --workspace --all-targets -- -D warnings
cargo check --manifest-path rust/Cargo.toml --workspace --all-targets --no-default-features
cargo clippy --manifest-path rust/Cargo.toml --workspace --all-targets --no-default-features -- -D warnings
cargo test --manifest-path rust/Cargo.toml --workspace --all-targets -- --test-threads=1
cargo test --manifest-path rust/Cargo.toml --lib -- --test-threads=1 coordination::tests:: --skip db::domains::coordination::tests
cargo test --manifest-path rust/Cargo.toml --lib -- --test-threads=1 task_supervisor::leader_fence_tests
cargo test --manifest-path rust/Cargo.toml --lib -- --ignored --exact --test-threads=1 task_supervisor::postgres_leader_renewal_tests::postgres_leader_renewal_fixture_uses_a_disposable_schema_and_unique_url_env
cargo test --manifest-path rust/Cargo.toml --test postgres_concurrency -- --ignored --test-threads=1 --skip postgres_concurrency_case_worker
cargo test --manifest-path rust/Cargo.toml --test multi_instance -- --ignored --test-threads=1
uv run ruff format --check scripts/ tests/tooling/
uv run ruff check scripts/ tests/tooling/
uv run pyright scripts/
uv run pytest tests/tooling/ -q --tb=short --maxfail=1
uv run python scripts/validate_release_docs.py
git diff --check
```

### Results

- `cargo fmt --manifest-path rust/Cargo.toml --all -- --check`: pass.
- Strict Clippy default and no-default, and no-default `cargo check`: pass.
- Full serial Rust workspace suite: pass — 2,345 passed, 0 failed, 70 ignored across 140 test binaries; exit code 0.
- Focused unit tests: pass — `coordination::tests::` 5 passed (including the 60-second TTL/cadence authority test); `task_supervisor::leader_fence_tests` 3 passed; 0 failed.
- Disposable PostgreSQL leadership fixture parent test: pass — 1 passed, 0 failed, 4.47s (executes the child checks for single leader, database-time expiry, expired-holder fencing, single-winner takeover, no duplicate callback, and release/renew behavior).
- Disposable PostgreSQL `postgres_concurrency` URL-gated suite: pass — 15 passed, 0 failed, 1 worker helper filtered out, 5.48s.
- Full ignored `multi_instance` PostgreSQL suite: pass — 22 passed, 0 failed, 0 ignored, 145.27s against disposable local PostgreSQL; the pre-existing cleanup wait in `wait_for_capacity_rows` at `rust/tests/multi_instance.rs:421` was bounded at 90 seconds instead of 30 so it exceeds the code-owned 60-second maintenance prune interval, with no production-code change..
- `uv run ruff format --check scripts/ tests/tooling/`, `uv run ruff check scripts/ tests/tooling/`, `uv run pyright scripts/`, `uv run pytest tests/tooling/ -q --tb=short --maxfail=1`, `uv run python scripts/validate_release_docs.py`: pass — Ruff format/check clean (126 files already formatted), Pyright 0 errors / 0 warnings, full tooling pytest 749 passed / 1 skipped in 155.98s (including the closure citation guard and capacity-audit tests), release-document validation pass (7 documents checked)..
- `git diff --check`: pass.
- Historical preservation: no change to closed M001–M031 closure records, accepted ADRs, retained M009/M020 evidence, or `scripts/qualification_sbc.py`.
- Environment classification: the PostgreSQL service used for these results is a disposable local macOS PostgreSQL instance addressed only through `EGGPOOL_TEST_POSTGRES_URL`; it is not representative Linux hardware and no representative capacity evidence is claimed.

## 5. Invariant review

- **Single leader per task kind:** exactly one fenced leader exists per global task kind; acquisition, renewal, release, expiry, holder-id, and fencing-epoch semantics in the coordination persistence owner are unchanged apart from the code-owned TTL and derived cadence.
- **Database-time expiry:** expiry and takeover use database time; a stale or expired leader cannot renew, commit a fenced write, or release another holder's lease.
- **Renewal lifetime:** renewal continues concurrently while the callback runs, starts on the derived cadence, and is aborted and awaited on every callback exit; a renewal failure aborts the callback and reports `LeaderUnavailable`.
- **Follower takeover:** a follower cannot acquire before the current lease expires; after expiry exactly one eligible node acquires the next fencing epoch and no duplicate callback runs under a live lease.
- **Unchanged boundaries:** node-lease ownership, capacity permit fencing, shared-coordination lock ordering, `with_leader_fence`, and strict money/auth transactionality are unchanged; strict money/auth state never uses a leader or node lease as a decision cache.
- **No out-of-scope change:** no schema, migration, checksum, configuration leaf, environment override, task inventory/interval, runtime flavour, transport ceiling, route, protocol, cap/queue/refusal, or capacity claim changed; `providers/client_pool.rs` and `routing.inflight_penalty` remain untouched.

## 6. Failure and recovery review

- On callback completion (success, error, timeout, panic, or external cancellation), the renewal task is aborted and awaited before `run_callback` returns; lease ownership does not outlive the callback.
- Renewal failure immediately notifies the active callback, which aborts its work and returns `LeaderUnavailable`; fenced writes still verify the epoch atomically, so a stale leader commits no partial money or auth state.
- A leader process crash stops renewal; the lease expires at database time after at most the TTL under a healthy database and scheduler, and the next eligible node acquires the next epoch. A delayed old leader cannot renew, release the new holder, or commit a fenced write.
- A renewal delay within TTL is tolerated; renewal contention on the lease row is bounded by the existing database lock wait and fails closed beyond it. Database outage or host stall prevents both renewal and takeover, and failover is not claimed during an outage.
- The shorter TTL adds roughly one renewal write per active global task every 20 seconds; that load is bounded per active leader task and remains a representative-measurement item for M038. No lease state is cached as an authorization or monetary outcome.

## 7. Migration and compatibility review

No schema, migration, checksum, configuration leaf, on-disk task inventory, or stored-data change; SQLite head v90 and PostgreSQL head v91 remain. The `coordination_leases` table and lease kind/key/epoch fields are unchanged; only the TTL passed and the derived renewal cadence change in code. Old and new nodes sharing a database remain schema-compatible because each caller supplies its own TTL; a mixed-version fleet may observe different TTLs during rollout, so operators are told to upgrade all serving nodes together to observe the 60-second bound. Rollback is a code revert; stale leases expire naturally by database time.

## 8. Security review

- No authentication, authorization, session, route, status, or disclosure change landed. The leader lease remains a scheduling/fencing mechanism only and is never used as an authorization or monetary decision cache.
- Holder-id and fencing-epoch predicates on renew/release and `with_leader_fence` on durable effects remain intact, so a stale leader cannot write after expiry.
- No credential, prompt, request body, or secret enters persistence, logs, diagnostics, or documentation. PostgreSQL test access is supplied only through an environment variable and never embedded in a command, file, or output.

## 9. Documentation and operations

- `docs/deployment.md` documents the 60-second leader TTL, 20-second derived renewal, healthy-database failover bound, mixed-version rollout note, and outage/scheduling limits.
- `architecture/deep-dive-background.md` documents the supervisor renewal loop, abort-on-lease-loss, and callback lifetime.
- `architecture/deep-dive-deployment.md` documents shared task leadership, failover semantics, and the fenced callback's bounded duties.
- `architecture/deep-dive-database.md` documents database-time expiry and fencing invariants under the tightened TTL.
- `plans/implementation/public-production/034-bounded-global-task-leader-failover.md` declares implemented; the roadmap and registry record public-production M034 closed; `tests/tooling/test_closure_record_citations.py` registers this record.

## 10. Unresolved findings

| Severity | Finding | Impact | Required action |
|---|---|---|---|
| low | The PostgreSQL evidence was produced on a disposable local macOS PostgreSQL instance rather than representative Linux hardware. | Leadership/fencing correctness is verified, but no representative failover timing or renewal-load measure exists for this change on this host. | Run the M038 representative current-HEAD qualification on representative Linux hardware with a real PostgreSQL service when available. |
| low | M038 remains blocked, so no representative current-HEAD failover-window measurement is retained. | The 60-second failover bound is a code-owned policy under a healthy database and scheduler, not a measured representative fact; no capacity claim is published. | Complete M038 representative execution after prerequisites are available; any ceiling or cadence change requires fresh evidence and a separate accepted ADR. |

No critical or high finding is open. No corrective plan is named or open.

## 11. Roadmap disposition

Milestone closed. `public-production` M034 is implemented and closed: one code-owned 60-second leader lease TTL and derived TTL/3 renewal cadence govern global-task leadership, active callbacks renew continuously and abort with `LeaderUnavailable` on renewal loss, renewal tasks never outlive callbacks, and database-time expiry/fencing still allow exactly one takeover winner with no duplicate callback. Focused, disposable-PostgreSQL, full serial Rust, and tooling/documentation gates pass. No schema, migration, configuration, task-inventory, runtime, transport-ceiling, or capacity-claim change landed. M032, M033, and M035–M037 are closed through their own records; M038 remains blocked on representative Linux hardware and a real PostgreSQL service.

## 12. Registry updates

Applied in the same change set as this record:

- `plans/implementation/public-production/034-bounded-global-task-leader-failover.md` declares implemented.
- `plans/subsystems/public-production-roadmap.md` marks public-production M034 closed with this closure link and adds the M032–M037 closure note.
- `plans/registry.md` records public-production M034 as implemented/closed with this closure link and updates the Public production summary row.
- `tests/tooling/test_closure_record_citations.py` includes this record in `CLOSURE_RECORDS`.
