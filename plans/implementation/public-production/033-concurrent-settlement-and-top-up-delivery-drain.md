# Public Production Milestone 33 — Concurrent settlement and top-up delivery drain

Status: implemented

Repository baseline: `a04f3576d75cfb50c44aa8f5e5e6dcfadf8a5979` (branch `feat/auto-20261217-281a7a49`), schema head v90 SQLite and v91 PostgreSQL.

Source roadmap:

- `plans/subsystems/public-production-roadmap.md#milestone-33--concurrent-settlement-and-top-up-delivery-drain`

Long-term requirements:

- `plans/000-long-term-specification.md#2-end-state-invariants-normative` — invariants 4, 13, and 14 keep explicit storage topology, fail-closed public gates, and truthful settlement evidence intact.
- `plans/000-long-term-specification.md#5-performance-posture` — no capacity or latency claim is created; this milestone removes avoidable serialization inside the existing fenced duty.
- `plans/001-terminology-and-domain-model.md` — keep settlement, delivery, top-up, and operator payment-boundary vocabulary unchanged.

Applicable ADRs:

- Accepted: `plans/adrs/ADR-0014-billing-settlement-record-and-endpoint-contract.md` — settlement evidence and the operator payment boundary remain authoritative.
- Accepted: `plans/adrs/ADR-0015-prepaid-balance-plan-allowance-and-operator-payment-boundary.md` — payment and top-up semantics remain intact.
- Accepted: `plans/adrs/ADR-0042-shared-persistence-contract-with-interchangeable-backends.md` — typed persistence and atomic compare-and-set semantics remain the storage authority.
- Accepted: `plans/adrs/ADR-0043-multi-instance-public-serving-over-shared-postgresql.md` — one fenced leader per global task; strict money state never lease-cached.
- Accepted: `plans/adrs/ADR-0039-public-serving-concurrency-is-a-capacity-fact.md` and `plans/adrs/ADR-0040-public-serving-concurrency-supports-no-change.md` — no runtime, ceiling, or capacity-claim change.

Primary class: infrastructure

## 1. Objective

Make the existing single fenced `billing_delivery` leader drain due settlement deliveries and top-up requests with bounded concurrency and multiple bounded due batches per tick, without introducing another scheduler, schema change, configuration leaf, queue, or delivery semantics change. Preserve idempotency keys, compare-and-set attempt/state transitions, retry/backoff/max-attempt/age classification, terminal-failure auto-top-up disablement, response-size bounds, truthful task outcome, no network I/O inside a database transaction, and a reserved bounded share for plan-period expiry and each other duty so one duty cannot starve another.

## 2. Why this milestone is ready

The settlement delivery and top-up delivery paths are implemented and closed through `public-production` M004, M008, M015, M020, M022, M023, M028, and M031. The single `billing_delivery` global task, leader lease/fencing, compare-and-set delivery result recording, idempotency headers, and retry/backoff rules are already in place.

The milestone has no hard dependency beyond those closed milestones. Its interface dependency on M034 is the shared `rust/src/task_supervisor.rs` billing callback: M034 owns leader lease TTL/renewal cadence and callback abort-on-lease-loss; M033 owns only the bounded delivery-loop structure inside the callback and respects cancellation/lease-loss abort. M035 later adds a bounded read-model refresh duty behind the same named-duty seam; M033 must leave that seam explicit. Existing loopback HTTP fixtures and database tests provide observable barriers for concurrency, duplicate snapshots, deadline, cancellation, and error-isolation evidence without fixed sleeps.

## 3. Current implementation evidence

- `rust/src/billing/delivery.rs` owns `BillingDeliveryClient` (default batch clamp 1–128), `send_one`, `run_pass`, `DELIVERY_PASS_DEADLINE = 60s`, `DELIVERY_BASE_BACKOFF = 30s`, `DELIVERY_MAX_BACKOFF = 24h`, `DELIVERY_MAX_ATTEMPTS = 10`, `DELIVERY_MAX_AGE = 7 days`, and `RESPONSE_BODY_LIMIT = 16 KiB`. `run_pass` reads one due batch and awaits `send_one` then `record_result` sequentially for each row. A single slow receiver blocks every later row in the batch and prevents another due batch from being read before the next task tick.
- `rust/src/billing/payments.rs` owns `TOPUP_TIMEOUT = 10s`, `TOPUP_BATCH_SIZE = 16`, `TOPUP_PASS_DEADLINE = 60s`, and `run_topup_pass`, which reads one due top-up batch and sequentially awaits `send_topup` and `record_topup_result`. Top-up requests carry their idempotency key and contract header to the operator payment boundary; successful delivery is not a credit.
- `rust/src/db/domains/billing_delivery.rs::read_due` selects pending due settlement/delivery rows; `record_result` re-reads delivery state and attempts under a row lock and advances only when `state == pending` and the observed `attempts` still match. It updates delivered, retryable backoff, max-attempt, and cycle-expiry outcomes. `record_topup_result` has the same compare-and-set shape and disables auto-top-up atomically on terminal failure.
- `rust/src/task_supervisor.rs` registers the single `billing_delivery` task with 15-second inventory interval and calls, sequentially inside one lease-fenced callback, `expire_due_periods(database, 256)` when accounting is on, `billing::delivery::run_pass` when the paid profile is deliverable, and `billing::payments::run_topup_pass` when accounting and payments are configured. It records a single `failed` flag and returns `TaskCallbackError::Failed` if any duty fails. `run_callback` wraps the callback in `with_leader_fence`, renews the leader lease concurrently, and aborts the callback on cancellation or lease loss.
- Existing tests in `rust/tests/billing_settlement.rs`, `rust/tests/billing_payments.rs`, `rust/tests/billing_ledger.rs`, `rust/tests/postgres_concurrency.rs`, `rust/tests/multi_instance.rs`, and `rust/src/db/domains/billing_write_path_tests.rs` cover delivery classification, retryable/terminal transitions, idempotency, payments, ledger, fencing, and multi-instance behavior. No test currently proves concurrent drain, bounded in-flight work, slow-row isolation, or multi-batch fairness per duty.
- Historical `public-production` M009/M020 evidence predates this baseline and did not exercise a large due-backlog drain or the current leader callback shape; M038 owns current-HEAD evidence.

## 4. Invariants that must not regress

- Settlement and top-up delivery remain driven by one fenced `billing_delivery` leader per global task. No second scheduler, process-local delivery task, lease-free writer, or cross-node parallel leader is introduced.
- Every settlement request keeps its `settlement_id` idempotency key and `eggpool-contract: 1` header; every top-up request keeps its existing idempotency key and contract behavior. Bounded concurrent sends must not change request bodies, headers, target selection, response parsing, or the 16 KiB settlement response cap.
- `record_result` and `record_topup_result` compare-and-set semantics remain the only transition authority. A stale due snapshot or duplicate worker cannot advance a row twice; a terminal top-up failure disables auto-top-up in the same transaction; retries keep their attempt, backoff, max-age, and cycle-expiry outcomes.
- No SQL transaction is held across network I/O. Each result is recorded in its own bounded transaction after its send completes or fails; an aborted callback leaves the row pending/due rather than inventing a delivery result.
- Delivery work never blocks request admission/finalization or holds the SQLite gate/runtime thread across network waits. SQLite local behavior and PostgreSQL shared behavior remain unchanged.
- Plan-period expiry, settlement delivery, and top-up delivery each keep a bounded budget/share per tick; a slow or large settlement backlog cannot starve top-up delivery or period expiry, and vice versa.
- The callback returns failure truthfully when a duty fails, while isolating one row's transport/classification failure from other rows. Cancellation or leader-lease loss aborts in-flight work promptly with no panic, no leaked task, and no false success.
- No schema, migration, checksum, configuration leaf, new task, runtime flavour, transport ceiling, provider, route, protocol, cap, queue, or capacity-claim change.
- The `routing-policy-capacity` M003 cap vocabulary, `providers/client_pool.rs`, `routing.inflight_penalty`, shared capacity permits, and strict money/auth transactionality are untouched.

## 5. Scope

### In scope

- Replace sequential per-row delivery in `run_pass` and `run_topup_pass` with one code-owned bounded in-flight loop per duty, with deterministic max-batch and deadline behavior.
- Allow a duty to drain multiple due batches in one tick while keeping per-duty deadline, batch, and concurrency bounds and reserving bounded time for every enabled duty.
- Deduplicate rows by settlement/top-up identifier within a pass, record each completed result once through the existing CAS repository operation, and isolate per-row errors.
- Add an explicit named duty seam in the existing billing callback so M034/M035 can integrate renewal cadence and summary refresh without a second scheduler.
- Add loopback and database tests for concurrent progress, exact bounded in-flight count, slow-row isolation, CAS duplicate protection, deadline cutoff, error isolation, auto-top-up single disable, duty fairness, cancellation, and lease-loss behavior.
- Update billing/background/deployment architecture and operator docs.

### Explicitly out of scope

- No schema or migration; no new delivery retry policy, status, route, idempotency-key scheme, response format, or external payment integration.
- No new configuration leaf for concurrency, batch size, or deadline; limits are code-owned constants validated by tests and M038 evidence.
- No new queue, durable outbox, task type, background runtime, or separate top-up scheduler.
- No change to request-path settlement creation, finalization, ledger accounting, operator billing boundary, or `docs/payment-boundary.md` semantics.
- No change to leader lease TTL/renewal values (M034 owns that) or summary read model (M035 owns that).
- No runtime/transport-ceiling/default/capacity claim.

## 6. Required production changes

- **Bounded delivery runner:** in `rust/src/billing/delivery.rs`, make `run_pass` drain due settlement batches in bounded pages until no due row remains, a code-owned max-batches-per-duty bound is reached, or the per-duty deadline expires. Send rows concurrently only up to a code-owned in-flight bound; use structured concurrency (`JoinSet`/bounded stream or equivalent) so the bound is provable and cancellation aborts all in-flight sends. Never spawn unbounded tasks per row. Read the next page only after the prior page's rows have been processed and recorded (or otherwise prove no row id can be in flight twice); keep a pass-local set to deduplicate ids defensively. Use existing `send_one` classification and `record_result` per completed row, never inside a network transaction.
- **Top-up parity:** in `rust/src/billing/payments.rs`, apply the same bounded multi-batch concurrent drain to `run_topup_pass`, with its own code-owned bounds (preserving the existing 10-second top-up request timeout and response/classification behavior). Keep `TOPUP_BATCH_SIZE` semantics or replace only with an explicitly bounded page size in the same owner; do not add a config leaf. Deduplicate `topup_request_id` within a pass and record each result once through `record_topup_result`.
- **Deadline and cancellation:** each row send and result record must honor a pass deadline. Once the deadline is reached, stop launching new sends, abort or drain in-flight sends deterministically, and still record results that completed before cancellation. If cancellation/lease loss aborts a send after the receiver may have accepted it, leave the row pending and rely on the unchanged idempotency key and CAS retry; never mark it delivered on ambiguity. Do not hold a join handle/task beyond the callback's lifetime.
- **Per-row error isolation and task outcome:** a transport/parse/classification outcome is recorded as that row's existing `DeliveryClass`/`TopupClass`; an unexpected row error must not prevent other completed rows from being recorded. Return a duty error to the callback when a duty cannot complete its repository read/record or configuration/client construction fails, preserving the current truthful `TaskCallbackError::Failed` behavior; do not report success for a pass that skipped work due to an internal error.
- **Duty fairness in the existing callback:** in `rust/src/task_supervisor.rs`, structure the three duties as named sequential phases with a bounded per-duty deadline/share, so period expiry, settlement delivery, and top-up delivery each receive a turn within a tick even when another duty has a large backlog. Do not move them into a new task, add a schema claim, or remove the leader fence. Coordinate the seam with M034's renewal/abort semantics: leader renewal continues concurrently, lease loss/cancellation aborts the active duty and the callback without a false success. Keep the callback's public task inventory, interval, and error type unchanged.
- **Tests and guards:** add a deterministic loopback receiver fixture with barriers/notifications to prove concurrent sends, bounded maximum in-flight count, slow-row isolation, deadline stop, per-row error isolation, and no duplicate row id within a pass. Add database tests for CAS duplicate snapshots (two workers recording the same observed attempt), idempotency key reuse on retry, single auto-top-up disable, cancellation leaving rows pending, and leader fencing. Add a source/guard test that delivery loops never call `send_one`/`send_topup` inside a SQL transaction and that the in-flight bound is a code-owned constant/helper rather than unbounded spawning.
- **Documentation:** update `architecture/deep-dive-billing.md`, `architecture/deep-dive-background.md`, `architecture/deep-dive-deployment.md`, `docs/deployment.md`, and `docs/payment-boundary.md` where the delivery drain, bounded concurrency, duty fairness, and operator-visible behavior are described.

## 7. Ordered work packages

### Work package A — Settlement bounded concurrent drain

Intent: one slow settlement receiver or a backlog no longer serializes an entire due batch or waits a full task interval.

Required changes: implement bounded concurrent send and per-result recording, multi-batch looping within deadline/max-batch bounds, pass-local deduplication, deadline cancellation, and truthful error propagation in `billing/delivery.rs`.

Acceptance evidence: loopback barrier test shows at least two due rows send concurrently up to the fixed bound while a blocked row does not prevent another row from completing; a large due backlog drains over multiple bounded pages within the per-duty budget; a deadline test stops launches and records only completed results; duplicate-snapshot test advances each row once; no network call occurs inside a SQL transaction.

### Work package B — Top-up bounded concurrent drain

Intent: top-up requests receive the same concurrency/fairness treatment without changing the payment boundary or auto-top-up semantics.

Required changes: mirror the bounded multi-batch concurrent runner in `billing/payments.rs` with its own code-owned limit and existing classifications; preserve top-up timeout, idempotency key, and terminal single-disable transaction.

Acceptance evidence: concurrent top-up barrier test, bounded in-flight proof, duplicate CAS test, terminal max-attempt/terminal reason disables auto-top-up once, and a slow settlement backlog cannot prevent due top-up rows from being processed in the same tick.

### Work package C — Callback duty fairness and cancellation seam

Intent: one duty cannot consume the whole leader tick and leader loss still aborts promptly.

Required changes: extract named duty phases and bounded per-duty shares in `task_supervisor.rs`; integrate M034 leader renewal/cancellation behavior and prepare a clean seam for M035's bounded refresh duty; preserve task interval, callback kind, and failure result.

Acceptance evidence: deterministic callback test with expired periods, a blocked settlement batch, and a due top-up proves all enabled duties make bounded progress in one tick; cancellation/lease-loss test observes in-flight work aborted and no task leaked; error in one duty is reported truthfully while other unlocked duties still run.

### Work package D — Regression tests, guards, and docs

Intent: pin concurrency/CAS behavior and document operator-visible characteristics without a capacity claim.

Required changes: complete loopback/database tests and guards, update the listed architecture/payment docs, and preserve existing payment-boundary wording. Record no new config or schema.

Acceptance evidence: focused and full default/no-default gates, billing/payment/compatibility suites, tooling checks, release-doc validation where applicable, and `git diff --check` pass; historical M009/M020 evidence and closures remain unchanged.

## 8. Failure, cancellation, restart, contention semantics

- A retryable transport/status outcome keeps the existing attempt increment/backoff; terminal/max-attempt/cycle-expiry outcomes keep their existing failed state and top-up auto-disable transaction. Concurrent or duplicate snapshots cannot advance a row twice because CAS checks state and attempts under the row lock.
- Duplicate network delivery is possible if a process crashes after the receiver accepted a request but before `record_result` commits; this is already the contract and is safe only through the existing idempotency key and receiver semantics. The milestone must not claim exactly-once external delivery.
- If the leader loses its lease or the callback is cancelled, in-flight send futures are aborted/dropped and unfinished rows remain pending/due. The next leader safely retries with the same idempotency key; no local fallback, fabricated success, or lease-cached money state is introduced.
- A single row's transport, parse, or status classification failure is isolated to that row; repository read/record failure or client configuration failure is reported to the task supervisor as a duty failure. Already recorded results stay recorded.
- Per-duty bounds prevent starvation: settlement work yields at its share so top-up and expiry can run, and vice versa. Bounded in-flight work limits concurrent sockets/tasks and database transitions; no unbounded spawning or background leak is allowed.
- SQLite's single gate and PostgreSQL shared coordination are never held across outbound HTTP. SQLite local tests and PostgreSQL multi-instance tests both remain serial with `--test-threads=1`; synchronization uses receiver notifications, database barriers, and bounded timeouts, never fixed sleeps.

## 9. Compatibility and migration

No schema, migration, checksum, configuration schema, or persisted vocabulary changes. Existing due tables, state strings, attempt counters, backoff rules, idempotency keys, and delivery payload contract remain authoritative. Existing operators see the same task name/interval and delivery states; only internal concurrency/drain and duty budgeting change. A code revert is safe because no new persistent state exists.

Shared SQL and result transitions remain portable to SQLite and PostgreSQL via the existing persistence contract and portability guard. No new SQL dialect or driver import is introduced in domain or server code.

## 10. Required tests

- `rust/tests/billing_settlement.rs` and `rust/tests/billing_payments.rs`: existing delivery/payment regressions plus new loopback receiver tests for concurrent progress, exact bounded in-flight count, slow-row isolation, multi-batch drain, deadline cutoff, per-row error isolation, retry/backoff/max-age, response-body bound, and top-up auto-disable behavior.
- `rust/tests/postgres_concurrency.rs` (ignored unless `EGGPOOL_TEST_POSTGRES_URL` is supplied) and `rust/tests/multi_instance.rs`: CAS duplicate snapshots, leader fence, cancellation/lease-loss on the delivery callback, concurrent settlement/top-up recording on shared storage, and multi-instance single-leader behavior.
- `rust/src/db/domains/billing_write_path_tests.rs`, `rust/tests/billing_ledger.rs`, `rust/tests/coordinator_finalization.rs`: unchanged ledger, finalization, settlement creation, and no-network-in-transaction guards.
- Deterministic unit/helper tests for code-owned bounds and per-duty deadline allocation; synchronization must use observable barriers/database state and bounded timeouts, never fixed sleeps.

## 11. Required verification commands

```bash
cargo fmt --manifest-path rust/Cargo.toml --all -- --check
cargo clippy --manifest-path rust/Cargo.toml --workspace --all-targets -- -D warnings
cargo check --manifest-path rust/Cargo.toml --workspace --all-targets --no-default-features
cargo clippy --manifest-path rust/Cargo.toml --workspace --all-targets --no-default-features -- -D warnings
cargo test --manifest-path rust/Cargo.toml --workspace --all-targets -- --test-threads=1
cargo test --manifest-path rust/Cargo.toml --test billing_settlement -- --test-threads=1
cargo test --manifest-path rust/Cargo.toml --test billing_payments -- --test-threads=1
cargo test --manifest-path rust/Cargo.toml --test postgres_concurrency -- --ignored --test-threads=1 --skip postgres_concurrency_case_worker
cargo test --manifest-path rust/Cargo.toml --test multi_instance -- --ignored --test-threads=1
uv run ruff format --check scripts/ tests/tooling/
uv run ruff check scripts/ tests/tooling/
uv run pyright scripts/
uv run pytest tests/tooling/ -q --tb=short --maxfail=1
uv run python scripts/validate_release_docs.py
git diff --check
```

Supply `EGGPOOL_TEST_POSTGRES_URL` only from the caller's environment; never place a URL or credential in a command, report, log, or repository file. Run Rust tests serially.

## 12. Documentation updates

- `architecture/deep-dive-billing.md` — settlement/top-up delivery loop, concurrency bounds, deadline/CAS semantics, and duplicate-safety boundary.
- `architecture/deep-dive-background.md` — the single leader callback's named duties, bounded per-duty budgets, and cancellation/fencing.
- `architecture/deep-dive-deployment.md` — operator-visible delivery behavior and no capacity-guarantee note.
- `docs/deployment.md` — backlog/drain and leader-task behavior without new configuration leaves.
- `docs/payment-boundary.md` — only if the operator-facing payment/delivery wording needs synchronization; do not change the boundary itself.
- Preserve historical closure/evidence documents and accepted ADRs.

## 13. Acceptance criteria

- `run_pass` and `run_topup_pass` process multiple due rows with a proven code-owned bounded in-flight limit, never unbounded spawning, and never call network I/O inside a database transaction.
- A slow or failing row does not serialize all other due rows; completed results are recorded individually; a pass deadline stops new launches and leaves ambiguous rows pending/due.
- Multi-batch draining is bounded by code-owned max-batch/per-duty time and preserves a turn for plan-period expiry, settlement delivery, and top-up delivery in each tick.
- CAS attempts/state checks prevent duplicate advancement; idempotency keys remain unchanged; terminal top-up failure disables auto-top-up exactly once; task failure is reported truthfully.
- Cancellation and leader loss abort in-flight work without false success, panics, leaked tasks, or stranded active rows; next leader retries safely.
- No schema, migration, configuration, task inventory, payment-boundary, ledger, runtime, ceiling, or capacity-claim change lands.
- Focused/full Rust and tooling gates pass; PostgreSQL results are truthfully labelled disposable/local unless representative hardware evidence exists.

## 14. Stop conditions

Stop and report rather than improvise if: bounded concurrency cannot be implemented without changing persistence schema or adding a queue; exact-once delivery or new idempotency semantics would be required; a per-duty bound cannot prevent starvation without a new scheduler/config leaf; callback cancellation cannot leave pending rows safely retryable; a new payment protocol/status/route is needed; leader lease/fencing semantics would need to change outside M034's interface; or scope expands into M032/M034/M035–M038 ownership.

## 15. Closure evidence required

The later closure record must include implementation commits; work-package evidence; exact loopback concurrent/deadline/CAS/error-isolation/auto-topup and multi-instance/PostgreSQL test commands/results; proof that no network I/O is inside a transaction and in-flight work is bounded; evidence that each duty receives a bounded turn; confirmation of no schema/config/task/runtime/ceiling/payment-boundary/capacity-claim change; full default/no-default Rust, Clippy, tooling, release-doc, and `git diff --check` results; and truthful environment limitations. No closure record is created by this plan.

## 16. Handoff notes

- Existing CAS and idempotency contracts are the safety net for duplicate sends; never replace them with in-memory locks or a new delivery-state vocabulary.
- Coordinate the `task_supervisor.rs` seam with M034 (renewal/cancellation) and M035 (bounded refresh duty); do not create a second billing scheduler or move delivery out of the fenced leader.
- Code-owned bounds must be justified by focused evidence and measured later in M038; do not add configuration leaves or publish a throughput guarantee.
- Keep response-body and timeout bounds intact; do not buffer streams or hold SQLite/PostgreSQL transactions across HTTP.
- Rust tests are serial; PostgreSQL targets require an environment-supplied disposable database URL; no credentials or raw bodies in logs/artifacts.
