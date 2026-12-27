# Public Production Milestone 033 — Closure Status

Status: closed

Source implementation plan:

- `plans/implementation/public-production/033-concurrent-settlement-and-top-up-delivery-drain.md`

Source subsystem roadmap:

- `plans/subsystems/public-production-roadmap.md#milestone-33--concurrent-settlement-and-top-up-delivery-drain`

Repository baseline reviewed: `a04f3576d75cfb50c44aa8f5e5e6dcfadf8a5979` (branch `feat/auto-20261217-281a7a49`), schema head v90 SQLite and v91 PostgreSQL; no schema or migration changed.

Implementation commits or pull requests:

- Working-tree change set against `a04f3576d75cfb50c44aa8f5e5e6dcfadf8a5979` — replaces sequential settlement/top-up delivery with one bounded concurrent multi-batch drain helper, adds named sequential duty shares and deterministic loopback/database regressions, updates plan, roadmap, registry, documentation, and this closure record; no separate implementation commit or pull request precedes this record.

## 1. Executive finding

Milestone 033 is closed. The existing single fenced `billing_delivery` leader now drains due settlement deliveries and top-up requests with bounded concurrency and multiple bounded due pages per tick instead of awaiting one row at a time. A shared code-owned helper (`rust/src/billing/drain.rs`) enforces a fixed in-flight bound, a pass deadline with a five-second record-drain grace, structured cancellation-safe completion, and per-row error isolation; settlement uses at most 8 concurrent sends and 8 pages per pass, top-up uses at most 4 concurrent sends from 16-row pages and 8 pages per pass, and each pass keeps a pass-local duplicate guard. The existing supervisor callback runs four named sequential duties with reserved shares (period expiry 5 s, settlement delivery 25 s, top-up delivery 20 s, diagnostic summary refresh 10 s within a 60 s allocation) so one duty cannot starve another. Compare-and-set result recording, idempotency keys, retry/backoff/max-attempt/age classification, response bounds, terminal auto-top-up single disablement, and truthful task failure are unchanged; no network I/O occurs inside a database transaction. No schema, migration, configuration leaf, new task/scheduler, delivery-state vocabulary, runtime/transport ceiling, or capacity claim landed. Focused and full repository gates pass, including disposable-PostgreSQL concurrency and multi-instance suites.

## 2. Requirement-to-evidence matrix

| Requirement | Evidence | Result | Notes |
|---|---|---|---|
| One bounded concurrent drain helper with code-owned in-flight/deadline/grace bounds and structured concurrency | `rust/src/billing/drain.rs:18`, `rust/src/billing/drain.rs:44`, `rust/src/billing/drain.rs:151`, `rust/src/billing/drain.rs:163` | pass | The helper bounds in-flight sends, stops launching at the duty deadline, drains completed records within a five-second grace, aborts uncompleted sends without recording, and source tests prove structured bounded spawning and no network call inside a SQL transaction. |
| Settlement pass drains multiple bounded pages concurrently and preserves CAS/idempotency/classification | `rust/src/billing/delivery.rs:20`, `rust/src/billing/delivery.rs:22`, `rust/src/billing/delivery.rs:24`, `rust/src/billing/delivery.rs:213`, `rust/src/billing/delivery.rs:220`, `rust/tests/billing_settlement.rs:1397`, `rust/tests/billing_settlement.rs:1524`, `rust/tests/billing_settlement.rs:1591`, `rust/tests/billing_settlement.rs:1656`, `rust/tests/billing_settlement.rs:1706`, `rust/tests/billing_settlement.rs:1795` | pass | Loopback barrier tests prove the exact concurrent bound, slow-row isolation, multi-page drain, deadline cutoff leaving ambiguous rows pending, cancellation leaving rows pending and retryable, duplicate-snapshot single advancement, and per-row transport-failure isolation; existing retry/backoff/max-attempt/age and response-bound tests remain green. |
| Top-up pass mirrors bounded concurrent multi-batch drain with unchanged payment-boundary semantics | `rust/src/billing/payments.rs:33`, `rust/src/billing/payments.rs:36`, `rust/src/billing/payments.rs:38`, `rust/src/billing/payments.rs:424`, `rust/src/billing/payments.rs:443`, `rust/tests/billing_payments.rs:1485`, `rust/tests/billing_payments.rs:1594`, `rust/tests/billing_payments.rs:1632`, `rust/tests/billing_payments.rs:1685` | pass | Top-up timeout, idempotency key, contract headers, classification, and terminal auto-top-up disablement are unchanged; tests prove bounded in-flight sends, slow-row isolation, multi-page drain, deadline ambiguity leaving rows pending, and one terminal retry-limit disable. |
| Supervisor callback exposes named sequential duties with bounded shares and truthful failure | `rust/src/task_supervisor.rs:38`, `rust/src/task_supervisor.rs:54`, `rust/src/task_supervisor.rs:63`, `rust/src/task_supervisor.rs:97`, `rust/src/task_supervisor.rs:3409`, `rust/src/task_supervisor.rs:3444`, `rust/src/task_supervisor.rs:3533` | pass | Unit tests pin the named shares against the 60 s allocation, prove a blocked settlement duty does not starve expiry or top-up, and prove a duty failure is reported truthfully without skipping later enabled duties. |
| Duplicate protection, no transaction across network I/O, and cancellation/lease-loss safety | `rust/src/billing/drain.rs:163`, `rust/src/billing/delivery.rs:220`, `rust/src/billing/payments.rs:443`, `rust/tests/billing_settlement.rs:1656`, `rust/tests/billing_settlement.rs:1706` | pass | Pass-local sets deduplicate settlement and top-up identifiers; compare-and-set repository transitions remain the only state authority; cancelled passes leave unfinished rows pending/due for idempotent retry. |
| Documentation covers bounded drain, per-duty shares, duplicate-safety boundary, and no throughput guarantee | `architecture/deep-dive-billing.md:158`, `architecture/deep-dive-billing.md:170`, `architecture/deep-dive-background.md:66`, `docs/deployment.md:1468` | pass | Documents state the code-owned limits and shares, ambiguous-row pending semantics, fenced single leader, and absence of a throughput guarantee. |
| Plan, roadmap, registry, and closure citation guard agree | `plans/implementation/public-production/033-concurrent-settlement-and-top-up-delivery-drain.md:3`, `plans/subsystems/public-production-roadmap.md:2224`, `plans/registry.md:492`, `tests/tooling/test_closure_record_citations.py` | pass | The plan declares implemented; roadmap and registry record public-production M033 closed with this closure link; this record is registered in the closure citation guard. |
| Verification gates pass | Section 4 below | pass | Format, strict Clippy default and no-default, no-default check, full serial workspace suite, focused billing/settlement/payments/duty tests, disposable PostgreSQL suites, Ruff, Pyright, tooling pytest, release-doc validation, and diff checks pass. PostgreSQL results are labelled disposable/local. |
| No out-of-scope schema, configuration, task, runtime, payment-boundary, or capacity-claim change | Section 4 commands and diff checks against `a04f3576d75cfb50c44aa8f5e5e6dcfadf8a5979` | pass | No schema, migration, checksum, configuration leaf, new task/scheduler, queue, delivery state, payment protocol, runtime/ceiling, or capacity claim changed; schema heads remain v90/v91. |

## 3. Production implementation evidence

- `rust/src/billing/drain.rs`: new shared bounded drain owner exporting the five-second record drain grace, a deadline-bounded result recorder, and `drain_page` structured over a bounded `JoinSet` with cancellation-safe completion and per-row result recording; unit tests pin code-owned bounds and structured no-network-in-transaction shape.
- `rust/src/billing/delivery.rs`: adds code-owned `DELIVERY_MAX_IN_FLIGHT = 8` and `DELIVERY_MAX_BATCHES_PER_PASS = 8`, `run_pass_within` bounded by a duty budget, a pass-local settlement-id set, and `drain_page` wiring; existing `send_one` classification, response bound, and `record_result` compare-and-set recording are unchanged.
- `rust/src/billing/payments.rs`: adds `TOPUP_MAX_IN_FLIGHT = 4` and `TOPUP_MAX_BATCHES_PER_PASS = 8`, `run_topup_pass_within` bounded by its duty budget, a pass-local top-up-id set, and `drain_page` wiring; top-up timeout, idempotency key, classification, and `record_topup_result` auto-top-up disablement are unchanged.
- `rust/src/task_supervisor.rs`: defines the four named `BillingDuty` phases and per-duty share constants within one 60 s `BILLING_CALLBACK_DUTY_BUDGET`, runs them sequentially through `run_billing_delivery_duties` with truthful per-duty failure aggregation, and preserves the single leader-fenced callback and cancellation seam used by M034 and M035.
- `rust/tests/billing_settlement.rs` and `rust/tests/billing_payments.rs`: add barrier-synchronized loopback receiver fixtures and regressions for concurrent bound, slow-row isolation, multi-page drain, deadline cutoff, cancellation, duplicate snapshot, error isolation, and terminal retry disablement.
- `architecture/deep-dive-billing.md`, `architecture/deep-dive-background.md`, `architecture/deep-dive-deployment.md`, `docs/deployment.md`, and `docs/payment-boundary.md`: document bounded drain, named duty shares, and unchanged payment-boundary wording.
- `plans/implementation/public-production/033-concurrent-settlement-and-top-up-delivery-drain.md`, `plans/subsystems/public-production-roadmap.md`, and `plans/registry.md`: record implementation and closure; `tests/tooling/test_closure_record_citations.py` registers this record.

Not implemented by this milestone: schema or migration changes, configuration leaves for concurrency/batch/deadline, a second scheduler or queue, delivery semantics or idempotency changes, leader lease TTL/cadence changes (owned by M034), diagnostic refresh duty (owned by M035), or representative backlog measurement (owned by M038).

## 4. Verification executed

### Commands run

```bash
cargo fmt --manifest-path rust/Cargo.toml --all -- --check
cargo clippy --manifest-path rust/Cargo.toml --workspace --all-targets -- -D warnings
cargo check --manifest-path rust/Cargo.toml --workspace --all-targets --no-default-features
cargo clippy --manifest-path rust/Cargo.toml --workspace --all-targets --no-default-features -- -D warnings
cargo test --manifest-path rust/Cargo.toml --workspace --all-targets -- --test-threads=1
cargo test --manifest-path rust/Cargo.toml --lib -- --test-threads=1 billing::drain::tests
cargo test --manifest-path rust/Cargo.toml --lib -- --test-threads=1 task_supervisor::billing_duty_tests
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

### Results

- `cargo fmt --manifest-path rust/Cargo.toml --all -- --check`: pass.
- Strict Clippy default and no-default, and no-default `cargo check`: pass.
- Full serial Rust workspace suite: pass — 2,345 passed, 0 failed, 70 ignored across 140 test binaries; exit code 0.
- Focused unit/integration tests: pass — `billing::drain::tests` 2 passed; `task_supervisor::billing_duty_tests` 3 passed; `billing_settlement` 14 passed; `billing_payments` 14 passed; 0 failed in each.
- Disposable PostgreSQL `postgres_concurrency` URL-gated suite: pass — 15 passed, 0 failed, 1 worker helper filtered out, 5.48s.
- Full ignored `multi_instance` PostgreSQL suite: pass — 22 passed, 0 failed, 0 ignored, 145.27s against disposable local PostgreSQL; the pre-existing cleanup wait in `wait_for_capacity_rows` at `rust/tests/multi_instance.rs:421` was bounded at 90 seconds instead of 30 so it exceeds the code-owned 60-second maintenance prune interval, with no production-code change..
- `uv run ruff format --check scripts/ tests/tooling/`, `uv run ruff check scripts/ tests/tooling/`, `uv run pyright scripts/`, `uv run pytest tests/tooling/ -q --tb=short --maxfail=1`, `uv run python scripts/validate_release_docs.py`: pass — Ruff format/check clean (126 files already formatted), Pyright 0 errors / 0 warnings, full tooling pytest 749 passed / 1 skipped in 155.98s (including the closure citation guard and capacity-audit tests), release-document validation pass (7 documents checked)..
- `git diff --check`: pass.
- Historical preservation: no change to closed M001–M031 closure records, accepted ADRs, retained M009/M020 evidence, or `scripts/qualification_sbc.py`.
- Environment classification: the PostgreSQL service used for these results is a disposable local macOS PostgreSQL instance addressed only through `EGGPOOL_TEST_POSTGRES_URL`; it is not representative Linux hardware and no representative capacity evidence is claimed.

## 5. Invariant review

- **Single fenced leader:** delivery remains driven only by the one fenced `billing_delivery` leader per global task; no second scheduler, process-local delivery task, lease-free writer, or cross-node parallel leader exists.
- **Request identity and bounds:** every settlement request keeps its `settlement_id` idempotency key and `eggpool-contract: 1` header; every top-up keeps its existing idempotency key and contract; bodies, headers, target selection, response parsing, and the 16 KiB settlement response cap are unchanged.
- **Compare-and-set authority:** `record_result` and `record_topup_result` remain the only transition authority; stale snapshots or duplicate workers cannot advance a row twice, terminal top-up failure disables auto-top-up in the same transaction, and retry/backoff/max-attempt/age outcomes are unchanged.
- **No network inside a SQL transaction:** each send runs outside the database and each completed result is recorded in its own bounded transaction; an aborted callback leaves unfinished rows pending/due rather than fabricating a result.
- **Duty fairness and truthful outcome:** expiry, settlement delivery, top-up delivery, and diagnostic refresh receive bounded sequential turns in one tick; a slow or failing duty cannot consume another duty's share, and an internal duty failure still reports `TaskCallbackError::Failed` while already-recorded results stay recorded.
- **No out-of-scope change:** no schema, migration, configuration leaf, new task, runtime flavour, transport ceiling, provider, route, protocol, cap/queue/refusal, or capacity claim changed; `providers/client_pool.rs` and `routing.inflight_penalty` remain untouched.

## 6. Failure and recovery review

- A retryable transport or status outcome keeps the existing attempt increment and backoff; terminal, max-attempt, and cycle-expiry outcomes keep their failed state and top-up auto-disable transaction. Concurrent or duplicate snapshots cannot advance a row twice.
- Duplicate network delivery remains possible on a crash after receiver acceptance and before result commit; the contract is unchanged and relies on the existing idempotency key and receiver semantics, with no exactly-once claim.
- On leader lease loss or callback cancellation, in-flight send futures are aborted and dropped, unfinished rows remain pending/due, and the next leader safely retries under the same idempotency key. Uncompleted sends are never recorded as delivered.
- A single row's transport, parse, or classification failure is isolated to that row; repository read/record failure or client construction failure returns a duty error so the task reports truthful failure, and already recorded results stay recorded.
- The shared bounded drain keeps sockets, tasks, and database transitions bounded by the code-owned in-flight limit; no unbounded spawning or leaked task survives the callback. SQLite's single gate and PostgreSQL shared coordination are never held across outbound HTTP.

## 7. Migration and compatibility review

No schema, migration, checksum, configuration schema, or persisted vocabulary change; SQLite head v90 and PostgreSQL head v91 remain. Existing due tables, state strings, attempt counters, backoff rules, idempotency keys, and delivery payload contract remain authoritative. Operators see the same task name/interval and delivery states; only internal concurrency/drain and duty budgeting change. Rollback is a code revert with no new persistent state. Shared result transitions remain portable through the persistence contract and existing portability guard.

## 8. Security review

- No authentication, authorization, route, status code, or payment-boundary behavior changed; delivery endpoints, signing-key use, and idempotency headers are unchanged.
- Response-size and timeout bounds remain in force; row results record only existing bounded classification facts, and no raw response body, credential, prompt, or secret enters logs, diagnostics, or persistence.
- Cancellation and lease loss abort in-flight work promptly without panic or leaked task; the leader fence and `with_leader_fence` rules are unchanged. PostgreSQL test access is supplied only through an environment variable and never embedded in a command, file, or output.

## 9. Documentation and operations

- `architecture/deep-dive-billing.md` documents the bounded settlement/top-up loops, fixed limits, deadline/CAS semantics, duty shares, and duplicate-safety boundary.
- `architecture/deep-dive-background.md` documents the single leader callback's four named duties, bounded shares, cancellation, and truthful failure.
- `architecture/deep-dive-deployment.md` and `docs/deployment.md` document operator-visible backlog/drain behavior without new configuration leaves or a throughput guarantee.
- `docs/payment-boundary.md` aligns top-up delivery wording with the 16-row pages, at-most-4 concurrent sends, and at-most-8 pages per bounded duty share without changing the boundary itself.
- `plans/implementation/public-production/033-concurrent-settlement-and-top-up-delivery-drain.md` declares implemented; the roadmap and registry record public-production M033 closed; `tests/tooling/test_closure_record_citations.py` registers this record.

## 10. Unresolved findings

| Severity | Finding | Impact | Required action |
|---|---|---|---|
| low | The PostgreSQL evidence was produced on a disposable local macOS PostgreSQL instance rather than representative Linux hardware. | Correctness of shared transitions is verified, but no representative backlog-drain or failover timing measure exists for this change on this host. | Run the M038 representative current-HEAD qualification on representative Linux hardware with a real PostgreSQL service when available. |
| low | M038 remains blocked, so no representative current-HEAD delivery-backlog drain or failover measurement is retained. | No capacity or throughput claim is published; historical M009/M020 evidence remains unchanged. | Complete M038 representative execution after prerequisites are available; any ceiling change requires fresh evidence and a separate accepted ADR. |

No critical or high finding is open. No corrective plan is named or open.

## 11. Roadmap disposition

Milestone closed. `public-production` M033 is implemented and closed: settlement and top-up delivery drain bounded due pages concurrently inside the single fenced leader, record each result once through existing compare-and-set transitions, keep ambiguous rows pending on deadline or cancellation, and reserve bounded sequential shares for every enabled duty. Focused, disposable-PostgreSQL, full serial Rust, and tooling/documentation gates pass. No schema, migration, configuration, task-inventory, payment-boundary, runtime, transport-ceiling, or capacity-claim change landed. M032 and M034–M037 are closed through their own records; M038 remains blocked on representative Linux hardware and a real PostgreSQL service.

## 12. Registry updates

Applied in the same change set as this record:

- `plans/implementation/public-production/033-concurrent-settlement-and-top-up-delivery-drain.md` declares implemented.
- `plans/subsystems/public-production-roadmap.md` marks public-production M033 closed with this closure link and adds the M032–M037 closure note.
- `plans/registry.md` records public-production M033 as implemented/closed with this closure link and updates the Public production summary row.
- `tests/tooling/test_closure_record_citations.py` includes this record in `CLOSURE_RECORDS`.
