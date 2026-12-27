# Public Production Milestone 34 — Bounded global task leader failover

Status: implemented

Repository baseline: `a04f3576d75cfb50c44aa8f5e5e6dcfadf8a5979` (branch `feat/auto-20261217-281a7a49`), schema head v90 SQLite and v91 PostgreSQL.

Source roadmap:

- `plans/subsystems/public-production-roadmap.md#milestone-34--bounded-global-task-leader-failover`

Long-term requirements:

- `plans/000-long-term-specification.md#2-end-state-invariants-normative` — invariants 4, 13, and 14 keep explicit storage topology, fail-closed public gates, and truthful settlement evidence intact.
- `plans/000-long-term-specification.md#5-performance-posture` — failover cadence is a bounded operational fact, not a capacity guarantee.
- `plans/001-terminology-and-domain-model.md` — keep leader, lease, fencing epoch, global task, and generation vocabulary unchanged.

Applicable ADRs:

- Accepted: `plans/adrs/ADR-0042-shared-persistence-contract-with-interchangeable-backends.md` — shared coordination state remains behind the typed persistence contract.
- Accepted: `plans/adrs/ADR-0043-multi-instance-public-serving-over-shared-postgresql.md` — one fenced leader per global task, database-time expiry, and no lease-cached money/auth state.
- Accepted: `plans/adrs/ADR-0039-public-serving-concurrency-is-a-capacity-fact.md` and `plans/adrs/ADR-0040-public-serving-concurrency-supports-no-change.md` — no runtime, transport-ceiling, or capacity-claim change.

Primary class: infrastructure

## 1. Objective

Tighten the single code-owned global-task leader lease cadence so failover after loss of a leader is bounded to a short lease window rather than minutes. Set one production TTL of 60 seconds and derive renewal at TTL/3 (20 seconds) in one owner, keep database-time expiry and fencing semantics intact, renew continuously while a callback is active, abort the callback and refuse further writes on renewal failure, and let exactly one new leader acquire only after the old lease expires. No schema, migration, configuration leaf, second scheduler, runtime/ceiling, or global-task semantics change.

## 2. Why this milestone is ready

The shared coordination owner, PostgreSQL persistence backend, node/leader leases, fencing epochs, `with_leader_fence`, task supervisor inventory, and global-task callback cancellation path are implemented and closed through `public-production` M006, M007, M014, M020, M023, M025, M028, and M031. The leader lease table, expiry fixture, and single-leader fence tests already exist in the coordination and PostgreSQL test surfaces.

This milestone has no hard dependency beyond those closed milestones and accepted ADRs. Its interface dependency on M033 is the existing `task_supervisor.rs::run_callback` renewal/abort loop and the billing callback's cancellation behavior; M033 owns bounded delivery duty structure and must keep cancellation/lease-loss prompt, while M034 owns the lease TTL and renewal cadence and does not change delivery semantics. A short internal TTL parameter already exists on the coordination acquisition API for tests; production must use one code-owned constant, not a configuration leaf. Tests synchronize on database lease state, expiry fixtures, and fixture barriers with bounded timeouts, never fixed sleeps.

## 3. Current implementation evidence

- `rust/src/coordination/mod.rs` defines `LEADER_LEASE_TTL_SECONDS = 300.0`. `SharedCoordination::acquire_leader`, `LeaderLease::renew`, and `release` delegate to `rust/src/db/domains/coordination.rs` functions `acquire_leader`, `renew_leader`, and `release_leader`.
- `rust/src/task_supervisor.rs` defines `TASK_LEADER_RENEW_INTERVAL_S = 60`. `run_callback` spawns a renewal task that waits on a Tokio interval, calls `lease.renew(LEADER_LEASE_TTL_SECONDS)`, and notifies `lease_lost` on error; the callback selects on `lease_lost`, aborts the active callback future, and returns `TaskOutcome::LeaderUnavailable`. The renewal task is aborted and awaited when the callback finishes. The supervisor passes `LEADER_LEASE_TTL_SECONDS` when acquiring the leader at task start.
- The coordination lease SQL uses database-time expiry and rejects renew/release when holder id, fencing epoch, or expiry no longer match. `with_leader_fence` in `rust/src/db/connection.rs` fences durable writes by the leader epoch. Existing tests cover single leader acquisition, expiry takeover, renew rejection, fenced stale writes, cancellation while waiting, and off-runtime renewal; `rust/tests/postgres_concurrency.rs` and `rust/src/coordination/postgres_tests.rs` use fixture-expiry updates rather than wall-clock sleeps.
- Historical `public-production` M009 evidence observed leader failover taking 299.862 seconds after leader loss, consistent with the 300-second TTL and 60-second renewal cadence. That measurement was on a prior binary and is not a current-HEAD result; no test currently pins a production TTL ceiling or ties renewal cadence to one computed authority.
- The existing 300-second TTL is a fixed code constant, not a configuration leaf. Shortening it increases renewal frequency and must be evaluated against database write load and callback duration in M038; it must not introduce lease-cached authorization or money state.

## 4. Invariants that must not regress

- There is exactly one fenced leader per global task kind. Acquisition, renewal, release, expiry, holder id, and fencing epoch semantics in the coordination persistence owner are unchanged except for the code-owned TTL/cadence values and cadence derivation.
- Lease expiry is calculated from database time. A stale or expired leader can never renew, commit a fenced write, or release another holder's lease.
- Renewal continues concurrently while the callback runs, starts early enough that the first renewal occurs well before TTL expiry, and is cancelled and awaited when the callback ends. Renewal failure aborts the active callback and reports `LeaderUnavailable`; no callback continues writing after lease loss.
- A follower cannot acquire the leader lease before the current lease expires. When the old leader disappears, the next leader is whichever eligible node acquires after database-time expiry; there is no leadership handoff outside the lease table and no duplicated callback execution under a live lease.
- Node-lease ownership, capacity permit fencing, shared coordination transaction lock ordering, and `with_leader_fence` semantics remain unchanged. Strict money/auth state never uses leader or node leases as a decision cache.
- No schema, migration, checksum, configuration leaf, task inventory/interval/ownership, runtime flavour, transport ceiling, route, protocol, or capacity-claim change. The `routing-policy-capacity` M003 cap vocabulary, `providers/client_pool.rs`, and `routing.inflight_penalty` remain untouched.
- Existing closed closure records and historical M009/M020 evidence remain immutable. M038 owns representative current-HEAD failover measurement, not this milestone's unit tests.

## 5. Scope

### In scope

- One code-owned leader lease TTL (60 seconds) and one derived renewal cadence (TTL/3 = 20 seconds) in the coordination owner, consumed by task supervisor and acquisition tests without a config leaf.
- A renewal loop that begins on the derived cadence without an avoidable skipped first interval, continues through long callbacks, cancels when the callback ends, and aborts the callback on renewal failure.
- Tests proving single-leader/fencing semantics under the production TTL bound, conservative renewal cadence bounds, active-callback renewal, abort-on-lease-loss, expiry takeover, no duplicate callback, and database-time behavior using short test TTLs/fixture expiry where appropriate.
- Architecture and deployment documentation updates describing the bounded failover window and its database-availability limits.

### Explicitly out of scope

- No schema/migration, new lease row, trigger, index, configuration leaf, environment override, task interval, scheduler, or leader-election protocol.
- No change to node-lease TTL/renewal (30s/10s), capacity permit TTL/renewal, wait-timeout, lock ordering, or advisory-lock behavior.
- No change to the set or ownership of global tasks, billing callback duty logic, or leader-fenced write rules.
- No cross-node stream forwarding, config replication, or distributed lock service.
- No capacity or latency guarantee; no claim that failover is bounded during database outage, partition, or host stall.

## 6. Required production changes

- **Single cadence authority:** in `rust/src/coordination/mod.rs`, make `LEADER_LEASE_TTL_SECONDS = 60.0` the sole production leader-lease TTL constant and expose a single derivation helper for the renewal interval (TTL/3, 20 seconds), with guard tests asserting the TTL is positive, no more than 60 seconds, and the renewal interval is no more than TTL/3 and leaves at least two renewal attempts inside the lease window. Remove the independent `TASK_LEADER_RENEW_INTERVAL_S` authority in `rust/src/task_supervisor.rs` and have `run_callback` consume the derived cadence. Keep `SharedCoordination::acquire_leader`'s `ttl_seconds` parameter so test-only callers can still use short TTLs; production acquisition in `task_supervisor.rs` must pass the single constant.
- **Renewal loop timing and lifetime:** in `task_supervisor.rs::run_callback`, schedule the first renewal on the derived cadence from callback/lease start and never wait a full extra interval before the first attempt. Continue renewing independent of callback progress while the callback runs. On renew error, notify `lease_lost`, abort and await the callback task, and return `LeaderUnavailable`. On normal completion, timeout, or external cancellation, abort and await the renewal task so no renewal survives the callback. Preserve the existing `with_leader_fence` wrapper around the callback execution.
- **Fenced write and acquisition semantics:** do not weaken `acquire_leader`, `renew_leader`, `release_leader`, or `with_leader_fence`. Keep holder/epoch/expiry predicates and database-time comparisons. Ensure a shorter TTL does not cause the leader to renew after its node lease is lost or bypass node-lease checks.
- **Tests and guards:** update coordination/task supervisor tests to consume the production TTL/cadence authority rather than hardcoded 300/60 values. Add deterministic tests that (a) assert production TTL and renewal interval bounds, (b) with a short internal TTL and database-state polling, prove a follower cannot acquire until expiry, the expired leader cannot renew or commit a fenced write, exactly one follower acquires, and no duplicate callback runs, (c) prove an active callback is renewed across at least two intervals while blocked on a fixture barrier and is aborted when renewal fails, and (d) prove renewal tasks do not outlive callbacks. Add a source guard against a second independent renewal-interval constant in `task_supervisor.rs`.
- **Documentation:** update `docs/deployment.md`, `architecture/deep-dive-background.md`, `architecture/deep-dive-deployment.md`, and `architecture/deep-dive-control.md` (or the lease owner's deep dive) to state the 60-second TTL/20-second renewal policy, the observed-bounded failover semantics under a healthy database, the abort/fencing behavior, and the no-guarantee boundary under database outage or scheduling stalls.

## 7. Ordered work packages

### Work package A — One code-owned TTL and renewal derivation

Intent: eliminate the independent TTL/cadence constants and make timing bounds reviewable.

Required changes: set `LEADER_LEASE_TTL_SECONDS = 60.0`; add the derived renewal helper; remove `TASK_LEADER_RENEW_INTERVAL_S` as a separate value; make `task_supervisor` and tests consume the same helper.

Acceptance evidence: unit/guard tests pin the 60-second TTL, TTL/3 renewal bound, at least two renewal attempts per lease window, and no second cadence constant; acquisition production call still passes the same TTL.

### Work package B — Callback renewal, cancellation, and abort correctness

Intent: long callbacks stay alive under the shorter TTL and lease loss still stops writes promptly.

Required changes: adjust `run_callback` interval scheduling so the first renewal happens within the derived cadence; abort and await renewal on every completion path; abort callback on `lease_lost`; preserve `LeaderUnavailable` outcome and `with_leader_fence`.

Acceptance evidence: fixture-barrier tests hold a callback across multiple renewal intervals and observe lease expiry extended; injected renewal failure aborts the blocked callback with `LeaderUnavailable`; no renewal task remains after normal completion/cancellation; callback cancellation and timeout paths stay green.

### Work package C — Fencing and failover concurrency evidence

Intent: a failed leader cannot write or renew and exactly one follower takes over after database-time expiry.

Required changes: extend coordination/postgres tests to consume production cadence bounds and use short internal TTLs plus observable database expiry/takeover; verify old holder renew/release/fenced write rejection and single winner under concurrent follower acquisition.

Acceptance evidence: tests prove no follower acquires before expiry, expired holder cannot renew or commit a fenced write, exactly one new lease epoch wins, no duplicate leader callback is invoked, and multi-instance/fenced-write behavior remains green. No fixed sleeps; synchronization uses fixture expiry updates, barriers, and bounded polling.

### Work package D — Docs and regression gates

Intent: document the bounded failover posture without overclaiming availability.

Required changes: update background/deployment/control docs and operator deployment guidance; preserve M009/M020 historical evidence and ADR-0043.

Acceptance evidence: focused/full default/no-default Rust gates, PostgreSQL/multi-instance tests, tooling, release-doc validation, and `git diff --check` pass; no schema/config/runtime/ceiling/task-inventory change exists.

## 8. Failure, cancellation, restart, contention semantics

- On callback completion (success, error, timeout, or external cancellation), the renewal task is aborted and awaited before `run_callback` returns; ownership of the lease does not outlive the callback.
- Renewal failure immediately notifies the active callback, which aborts its work and returns `LeaderUnavailable`. Any fenced write still checks the epoch under `with_leader_fence` and fails closed; no partial money/auth state is committed by a stale leader.
- A leader process crash stops renewal; the lease expires at database time after at most the TTL (60 seconds under healthy database and scheduling). A follower acquires only after `expires_at <= now`, increments the fencing epoch, and becomes the sole callback owner. A delayed old leader cannot renew or release the new holder because holder id/epoch no longer match.
- A brief renewal delay within TTL is tolerated; renewal contention on the lease row is bounded by the existing database lock wait and fails closed if it exceeds the wait budget. Database outage or host stall prevents both renewal and takeover; failover is not claimed during outage.
- Shorter TTL increases lease-row write frequency (roughly one renewal per active leader task every 20 seconds). This is bounded per active leader task and must be measured in M038; no schema/index change or cross-task leader merge is introduced.
- Tests use fixture expiry updates, database-state barriers, and bounded polling/timeouts rather than fixed sleeps. No lease state is cached as an authorization or monetary outcome.

## 9. Compatibility and migration

No schema, migration, checksum, configuration leaf, or on-disk task inventory change. The `coordination_leases` table and lease kind/key/epoch fields are unchanged; only the TTL value passed and derived renewal cadence change in code. Old and new nodes sharing a database remain compatible because lease semantics are unchanged and each caller supplies its own TTL; a mixed-version fleet during rollout may have different TTLs per node, so the operator rollout note must state that all nodes should be upgraded together to observe the 60-second bound. Rollback is a code revert; stale leases expire naturally by database time.

## 10. Required tests

- `rust/src/coordination/postgres_tests.rs` (or the feature-gated unit test module): production TTL/cadence bounds, single-leader acquisition, renewal after expiry rejection, epoch fencing, release matching, short-TTL takeover, and no residual lease/lock state.
- `rust/src/task_supervisor.rs` tests: renewal during an active blocked callback across multiple intervals, renewal failure aborting the callback with `LeaderUnavailable`, renewal task cancellation on normal/error/timeout/cancel returns, no duplicate callback, and no second cadence constant guard.
- `rust/tests/postgres_concurrency.rs` (ignored unless `EGGPOOL_TEST_POSTGRES_URL` supplies a disposable PostgreSQL database) and `rust/tests/multi_instance.rs`: multi-node acquisition race yields one leader, expired old leader cannot renew/commit fenced write, single callback under live lease, and failover after database-time expiry.
- Existing task supervisor, billing delivery, capacity permit, and shared coordination tests remain green; no test infers lease state from fixed sleeps.

## 11. Required verification commands

```bash
cargo fmt --manifest-path rust/Cargo.toml --all -- --check
cargo clippy --manifest-path rust/Cargo.toml --workspace --all-targets -- -D warnings
cargo check --manifest-path rust/Cargo.toml --workspace --all-targets --no-default-features
cargo clippy --manifest-path rust/Cargo.toml --workspace --all-targets --no-default-features -- -D warnings
cargo test --manifest-path rust/Cargo.toml --workspace --all-targets -- --test-threads=1
cargo test --manifest-path rust/Cargo.toml --test postgres_concurrency -- --ignored --test-threads=1 --skip postgres_concurrency_case_worker
cargo test --manifest-path rust/Cargo.toml --test multi_instance -- --ignored --test-threads=1
uv run ruff format --check scripts/ tests/tooling/
uv run ruff check scripts/ tests/tooling/
uv run pyright scripts/
uv run pytest tests/tooling/ -q --tb=short --maxfail=1
uv run python scripts/validate_release_docs.py
git diff --check
```

Supply `EGGPOOL_TEST_POSTGRES_URL` only from the caller's environment; never put a URL or credential in a command, report, log, or file. Run Rust tests serially with `--test-threads=1`.

## 12. Documentation updates

- `docs/deployment.md` — leader lease cadence (60-second TTL, 20-second renewal), failover expectations under healthy database, rollout note for a mixed-version fleet, and outage/scheduling limits.
- `architecture/deep-dive-background.md` — task supervisor renewal loop, abort-on-lease-loss, and callback lifetime.
- `architecture/deep-dive-deployment.md` — shared task leadership and failover semantics.
- `architecture/deep-dive-control.md` (or the lease owner's deep dive) — database-time expiry and fencing invariants under the tightened TTL.
- Preserve historical closure/evidence records and accepted ADRs.

## 13. Acceptance criteria

- Exactly one production leader-lease TTL authority exists at 60 seconds and one derived renewal cadence at 20 seconds (≤TTL/3), with no config leaf or independent task-supervisor interval constant.
- An active callback is renewed before TTL expiry across multiple intervals; renewal failure aborts it and yields `LeaderUnavailable`; renewal tasks are awaited away on all exits.
- A follower cannot acquire before database-time expiry; an expired leader cannot renew, release the new holder, or commit a fenced write; exactly one new leader acquires; no duplicate callback runs under a live lease.
- No schema, migration, configuration, task inventory/interval, runtime, ceiling, provider, route, or capacity-claim change lands; `with_leader_fence`, node leases, capacity permits, and strict money/auth transactional semantics remain unchanged.
- Focused and full Rust/tooling/docs gates pass, with PostgreSQL results truthfully labelled disposable/local unless representative hardware evidence exists.

## 14. Stop conditions

Stop and report rather than improvise if: shortening the TTL requires schema, config, a new scheduler, lease-cached state, or changed fencing semantics; renewal cadence cannot be derived in one owner without changing task supervisor interfaces beyond the agreed seam; callback cancellation cannot be made prompt/safe with M033's delivery loop; exact single-leader/fencing behavior cannot be preserved; database-time expiry must change; or the change expands into M032–M033 or M035–M038 ownership.

## 15. Closure evidence required

The later closure record must include implementation commits; work-package evidence; exact TTL/cadence constant and derivation guard results; tests for active-callback renewal, abort-on-lease-loss, expired-leader fencing, concurrent takeover single winner, no duplicate callback, and renewal task cleanup; multi-instance and disposable-PostgreSQL command/results; confirmation of no schema/config/task/runtime/ceiling change; full default/no-default Rust, Clippy, tooling, release-doc, and `git diff --check` results; and truthful environment limits. No closure record is created by this plan.

## 16. Handoff notes

- Keep production TTL/cadence in the coordination owner, not the task supervisor or config. The test TTL parameter is for focused tests only and must never become an environment/config override.
- Do not remove renewal during callbacks or assume callbacks finish within one TTL; delivery/expiry callbacks can run longer.
- Do not merge global task leaders or add a second election mechanism; ADR-0043's per-task lease and fencing remain authoritative.
- Coordinate the callback seam with M033 (bounded duty drain) and M035 (bounded refresh duty); M034 owns renewal/cadence, not duty policy.
- Failover is bounded only while database time and scheduler execution are healthy; state that limit honestly in docs and M038 evidence.
