# Public Production Milestone 036 — Closure Status

Status: closed

Source implementation plan:

- `plans/implementation/public-production/036-shared-authentication-throttle-and-hash-worker-concurrency.md`

Source subsystem roadmap:

- `plans/subsystems/public-production-roadmap.md#milestone-36--shared-authentication-throttle-and-hash-worker-concurrency`

Repository baseline reviewed: `a04f3576d75cfb50c44aa8f5e5e6dcfadf8a5979` (branch `feat/auto-20261217-281a7a49`), schema head v90 SQLite and v91 PostgreSQL; no schema or migration changed.

Implementation commits or pull requests:

- Working-tree change set against `a04f3576d75cfb50c44aa8f5e5e6dcfadf8a5979` — replaces the global shared authentication-throttle advisory locks with hashed namespace-scoped keyed locks and narrow login/registration bucket gates, and replaces the fixed two-worker Argon2 semaphore with one code-owned CPU-derived bounded worker budget; adds focused unit, integration, and disposable-PostgreSQL concurrency evidence, updates plan, roadmap, registry, documentation, and this closure record; no separate implementation commit or pull request precedes this record.

## 1. Executive finding

Milestone 036 is closed. Shared authentication throttles no longer serialize unrelated accounts, client addresses, registration keys, or personal-token keys behind one global advisory lock. `rust/src/db/domains/coordination.rs` uses the existing hashed keyed-lock discipline with distinct login-account, login-IP, personal-token, registration, login-bucket, and registration-bucket namespaces, sorted and deduplicated session lock sets, and narrow namespace gates only when a missing or expired bucket needs the exact live-count or oldest-row eviction check. Exact account and IP limits, the fifteen-minute window, registration and personal-token limits, the 2048-bucket capacity, oldest-row eviction order, clear behavior, typed verdicts, HTTP statuses, `Retry-After`, CSRF, cookies, and enumeration resistance are unchanged. `rust/src/identity.rs` sizes one process-wide Argon2 semaphore from available CPU parallelism clamped to a code-owned floor of two and ceiling of eight, waits at most five seconds before the existing typed `HashWorker` refusal, keeps the permit inside the blocking closure across caller cancellation, and preserves Argon2id v19 parameters `(m=19456, t=2, p=1)`, the dummy-hash unknown-user path, and current-thread responsiveness. No schema, migration, configuration leaf, environment override, route, protocol, authentication weakening, runtime/transport-ceiling, cap/queue/refusal, or capacity claim landed. Focused and full repository gates pass; no representative-hardware contention measurement is claimed because M038 remains blocked.

## 2. Requirement-to-evidence matrix

| Requirement | Evidence | Result | Notes |
|---|---|---|---|
| Shared throttle operations use hashed, namespace-scoped keys and narrow bucket gates instead of one global auth lock | `rust/src/db/domains/coordination.rs:300`, `rust/src/db/domains/coordination.rs:318`, `rust/src/db/domains/coordination.rs:349`, `rust/src/db/domains/coordination.rs:354`, `rust/src/db/domains/coordination.rs:357`, `rust/src/db/domains/coordination.rs:361`, `rust/src/db/domains/coordination.rs:366`, `rust/src/db/domains/coordination.rs:2511`, `rust/src/db/domains/coordination.rs:2564` | pass | Lock keys are derived from an explicit namespace plus hash and never contain raw subjects; source guards reject reintroduction of the old global auth lock constants. |
| Login, registration, personal-token, and clear operations hold only their keyed locks with two-pass outer gate retry and live-lease fencing | `rust/src/db/domains/coordination.rs:1514`, `rust/src/db/domains/coordination.rs:1585`, `rust/src/db/domains/coordination.rs:1624`, `rust/src/db/domains/coordination.rs:1661`, `rust/src/db/domains/coordination.rs:1730`, `rust/src/db/domains/coordination.rs:1754`, `rust/src/db/domains/coordination.rs:1784`, `rust/src/db/domains/coordination.rs:1812`, `rust/src/db/domains/coordination.rs:1861`, `rust/src/db/domains/coordination.rs:2158` | pass | Existing active keys skip the gate and update under the subject key; new or expired keys return without writing on the first attempt and take the narrow login-bucket or registration-bucket gate before `BEGIN` on retry. Every operation verifies the live node lease and locks/clears only the matching subject. |
| Exact limits, windows, capacity, eviction order, clear scope, verdicts, and shared selection semantics are preserved | `rust/src/coordination/mod.rs:440`, `rust/src/coordination/mod.rs:464`, `rust/src/coordination/mod.rs:483`, `rust/src/coordination/mod.rs:506`, `rust/src/coordination/mod.rs:516`, `rust/src/coordination/mod.rs:526`, `rust/src/coordination/postgres_tests.rs:4540`, `rust/src/coordination/postgres_tests.rs:4684`, `rust/src/coordination/postgres_tests.rs:4836`, `rust/src/coordination/postgres_tests.rs:4954`, `rust/src/coordination/postgres_tests.rs:5039`, `rust/src/coordination/postgres_tests.rs:5218`, `rust/src/coordination/postgres_tests.rs:5315` | pass | Disposable-PostgreSQL tests prove held keys bound only their subjects, independent keys proceed, concurrent limits and registration capacity stay exact, the gate blocks only new keys, eviction preserves capacity and oldest-row order, and clear is account-scoped and lease-fenced. |
| Cross-node HTTP behavior preserves statuses, Retry-After, CSRF, cookies, and enumeration resistance | `rust/src/coordination/postgres_tests.rs:150`, `rust/src/coordination/postgres_tests.rs:156`, `rust/tests/multi_instance.rs:4484`, `rust/tests/multi_instance.rs:4681`, `rust/tests/on_prem_sessions.rs:1674`, `rust/tests/public_registration.rs:1674` | pass | Two-node tests prove account/IP and personal-token throttles apply across nodes with neutral responses and no provider submission; existing registration, login, CSRF, cookie, and clear tests remain green. |
| One code-owned CPU-derived Argon2 worker budget replaces the fixed two-worker semaphore with bounded wait and cancellation-safe permit lifetime | `rust/src/identity.rs:25`, `rust/src/identity.rs:29`, `rust/src/identity.rs:32`, `rust/src/identity.rs:34`, `rust/src/identity.rs:41`, `rust/src/identity.rs:47`, `rust/src/identity.rs:1261`, `rust/src/identity.rs:1269`, `rust/src/identity.rs:1346`, `rust/src/identity.rs:1383`, `rust/src/identity.rs:1420` | pass | Tests pin the floor/ceiling clamp and five-second wait, a single `HASH_SLOTS` semaphore with no configuration or environment override, permit retention after caller cancellation until blocking work exits, bounded `HashWorker` refusal under saturation, and independent task progress on a current-thread runtime. |
| Argon2id parameters, dummy-hash path, authentication semantics, and no auth weakening | `rust/tests/on_prem_identity.rs:564`, `rust/src/identity.rs:1383`, `architecture/deep-dive-security.md:49`, `architecture/deep-dive-on-prem-user-access.md:62` | pass | Stored hashes retain the exact `$argon2id$v=19$m=19456,t=2,p=1$` contract; unknown users take the lazy dummy-hash path; wrong, correct, and missing-user verification behavior is unchanged. |
| Plan, roadmap, registry, and closure citation guard agree | `plans/implementation/public-production/036-shared-authentication-throttle-and-hash-worker-concurrency.md:3`, `plans/subsystems/public-production-roadmap.md:2227`, `plans/registry.md:495`, `tests/tooling/test_closure_record_citations.py` | pass | The plan declares implemented; roadmap and registry record public-production M036 closed with this closure link; this record is registered in the closure citation guard. |
| Verification gates pass | Section 4 below | pass | Format, strict Clippy default and no-default, no-default check, full serial workspace suite, focused auth tests, disposable PostgreSQL suites, Ruff, Pyright, tooling pytest, release-doc validation, and diff checks pass. PostgreSQL results are labelled disposable/local. |
| No out-of-scope schema, configuration, auth-policy, runtime, ceiling, cap, or capacity-claim change | Section 4 commands and diff checks against `a04f3576d75cfb50c44aa8f5e5e6dcfadf8a5979` | pass | No schema, migration, checksum, configuration leaf, environment override, new throttle kind, route, status, field, runtime/ceiling, cap/queue/refusal, or capacity claim changed; schema heads remain v90/v91. |

## 3. Production implementation evidence

- `rust/src/db/domains/coordination.rs`: defines the six shared throttle namespaces and derived key helpers; rewrites registration, login-allowed, login-failure, clear-login-failure, personal-token-allowed, and personal-token-failure paths with sorted/deduplicated session lock sets, narrow namespace gates, two-pass outer retry, live-lease verification, and in-transaction reentrant locks; keeps `login_bucket_is_active` as the gate trigger and preserves bucket recording, capacity/eviction, expiry, and error mapping. Adds unit tests for namespaced hashed keys, subject redaction, and absence of the old global auth lock.
- `rust/src/coordination/mod.rs`: passes the node identity through shared throttle operations, including `clear_login_failures`, while preserving policy constants, retry-after token math, and typed verdict conversion. Single-mode and SQLite keep the existing process-local throttle path unchanged.
- `rust/src/identity.rs`: replaces `HASH_CONCURRENCY` with `HASH_WORKER_FLOOR = 2`, `HASH_WORKER_CEILING = 8`, `HASH_PERMIT_WAIT = 5s`, `hash_worker_budget`, one `HASH_SLOTS` semaphore, and `run_hash_worker`/`run_hash_worker_waiting`; moves the permit into the `spawn_blocking` closure so cancellation cannot release it early; keeps Argon2id parameters, dummy hash, and query paths unchanged.
- `rust/src/coordination/postgres_tests.rs`: adds seven scoped-throttle fixture checks covering held-key subject isolation, independent-key progress, exact concurrent limits, exact registration capacity, gate behavior for new versus existing keys, eviction capacity/order, and lease-fenced account-scoped clear; registers them in the existing disposable-schema parent fixture.
- `rust/tests/multi_instance.rs`: adds `shared_login_throttle_scopes_account_and_ip_across_nodes` and `shared_personal_token_throttle_refuses_other_node` proving fleet-wide account/IP and personal-token throttling across two real nodes without provider submission.
- `rust/tests/on_prem_identity.rs`, `rust/tests/on_prem_sessions.rs`, and `rust/tests/public_registration.rs`: add Argon2id/dummy-path, account-scoped throttle clear, and shared-selector fail-closed regressions while preserving existing auth/session/CSRF/cookie tests.
- `architecture/deep-dive-database.md`, `architecture/deep-dive-deployment.md`, `architecture/deep-dive-security.md`, `architecture/deep-dive-on-prem-user-access.md`, and `docs/deployment.md`: document namespace-scoped shared throttle keys, narrow gates, exact limits, Argon2 worker budget/memory posture, bounded refusal, and no capacity guarantee.
- `plans/implementation/public-production/036-shared-authentication-throttle-and-hash-worker-concurrency.md`, `plans/subsystems/public-production-roadmap.md`, and `plans/registry.md`: record implementation and closure; `tests/tooling/test_closure_record_citations.py` registers this record.

Not implemented by this milestone: schema or migration changes, shared throttle table/index changes, new throttle kinds or windows, configuration leaves or environment overrides for hash concurrency, Argon2 parameter or dummy-hash changes, route/status/Retry-After/CSRF/cookie changes, runtime or transport-ceiling changes, cap-vocabulary/queue/refusal changes, or representative capacity measurement (owned by the blocked M038 qualification).

## 4. Verification executed

### Commands run

```bash
cargo fmt --manifest-path rust/Cargo.toml --all -- --check
cargo clippy --manifest-path rust/Cargo.toml --workspace --all-targets -- -D warnings
cargo check --manifest-path rust/Cargo.toml --workspace --all-targets --no-default-features
cargo clippy --manifest-path rust/Cargo.toml --workspace --all-targets --no-default-features -- -D warnings
cargo test --manifest-path rust/Cargo.toml --workspace --all-targets -- --test-threads=1
cargo test --manifest-path rust/Cargo.toml --lib -- --test-threads=1 identity::hash_worker_tests
cargo test --manifest-path rust/Cargo.toml --lib -- --test-threads=1 db::domains::coordination::tests
cargo test --manifest-path rust/Cargo.toml --test on_prem_identity -- --test-threads=1
cargo test --manifest-path rust/Cargo.toml --test on_prem_sessions -- --test-threads=1
cargo test --manifest-path rust/Cargo.toml --test public_registration -- --test-threads=1
cargo test --manifest-path rust/Cargo.toml --test postgres_concurrency -- --ignored --test-threads=1 --skip postgres_concurrency_case_worker
cargo test --manifest-path rust/Cargo.toml --test multi_instance -- --ignored --test-threads=1
cargo test --manifest-path rust/Cargo.toml --lib -- --ignored --exact --test-threads=1 coordination::postgres_tests::postgres_coordination_fixture_uses_a_disposable_schema
uv run ruff format --check scripts/ tests/tooling/
uv run ruff check scripts/ tests/tooling/
uv run pyright scripts/
uv run pytest tests/tooling/ -q --tb=short --maxfail=1
uv run python scripts/validate_release_docs.py
git diff --check
```

Supply `EGGPOOL_TEST_POSTGRES_URL` only from the caller's environment; never embed a credential or URL in a command, report, log, or file. Run Rust tests serially with `--test-threads=1`.

### Results

- `cargo fmt --manifest-path rust/Cargo.toml --all -- --check`: pass.
- Strict Clippy default and no-default, and no-default `cargo check`: pass.
- Full serial Rust workspace suite: pass — 2,345 passed, 0 failed, 70 ignored across 140 test binaries; exit code 0.
- Focused hash-worker tests: pass — `identity::hash_worker_tests` 3 passed, 0 failed.
- Focused coordination DB domain tests: pass — `db::domains::coordination::tests` 7 passed, 0 failed.
- Focused integration tests: pass — `on_prem_identity` 8 passed, `on_prem_sessions` 18 passed, `public_registration` 18 passed, 0 failed.
- Disposable PostgreSQL `postgres_concurrency` URL-gated suite: pass — 15 passed, 0 failed, 1 worker helper filtered out, 5.48s.
- Disposable PostgreSQL coordination fixture: pass — `postgres_coordination_fixture_uses_a_disposable_schema` 1 passed, 0 failed, 5.91s; the fixture executed all seven scoped-throttle checks at `rust/src/coordination/postgres_tests.rs:150-156` together with the existing fairness, raw-body, and coordination checks.
- Full ignored `multi_instance` PostgreSQL suite: pass — 22 passed, 0 failed, 0 ignored, 145.27s against disposable local PostgreSQL; the pre-existing cleanup wait in `wait_for_capacity_rows` at `rust/tests/multi_instance.rs:421` was bounded at 90 seconds instead of 30 so it exceeds the code-owned 60-second maintenance prune interval, with no production-code change..
- `uv run ruff format --check scripts/ tests/tooling/`, `uv run ruff check scripts/ tests/tooling/`, `uv run pyright scripts/`, `uv run pytest tests/tooling/ -q --tb=short --maxfail=1`, `uv run python scripts/validate_release_docs.py`: pass — Ruff format/check clean (126 files already formatted), Pyright 0 errors / 0 warnings, full tooling pytest 749 passed / 1 skipped in 155.98s (including the closure citation guard and capacity-audit tests), release-document validation pass (7 documents checked)..
- `git diff --check`: pass.
- Historical preservation: no change to closed M001–M031 closure records, accepted ADRs, retained M009/M020 evidence, or `scripts/qualification_sbc.py`.
- Environment classification: the PostgreSQL service used for these results is a disposable local macOS PostgreSQL instance addressed only through `EGGPOOL_TEST_POSTGRES_URL`; it is not representative Linux hardware and no representative capacity evidence is claimed.

## 5. Invariant review

- **Exact throttle policy:** account limit 10, IP limit 30, personal-token limit 30, registration limits, fifteen-minute window, 2048-bucket capacity, oldest-row eviction order, expiry filtering, and database-time windows are unchanged; unit and disposable-PostgreSQL tests pin exact concurrent limits and capacity.
- **Clear scope:** a successful sign-in clears only the matching login-account budget under its keyed lock and live-lease check; per-peer budgets survive as before, preserving enumeration resistance.
- **Verdict and HTTP contract:** typed verdicts, neutral responses, HTTP statuses, `Retry-After`, CSRF double-submit, cookies, registration flows, and shared-selector fail-closed behavior are unchanged.
- **Lease, lock, and failure safety:** every shared throttle operation verifies the live node lease, pre-locks sorted/deduplicated session keys before `BEGIN`, keeps reentrant in-transaction defense, releases locks in reverse order on every exit, fails closed on lease/busy/database/cancellation loss, and never caches authorization or throttle outcomes.
- **Hash worker budget:** one semaphore sized from available CPU parallelism clamped to 2–8 workers, no configuration leaf or environment override, five-second bounded permit wait, existing typed `HashWorker` refusal, permit retained inside the blocking closure until Argon2 exits, hashing before the SQLite gate, and current-thread runtime responsiveness preserved; at roughly 19 MiB per active worker the ceiling bounds hashing memory near 152 MiB.
- **Argon2 and enumeration:** Argon2id v19 parameters `(m=19456, t=2, p=1)`, stored-hash validation, per-password salt, lazy dummy hash for unknown users, and equal-work failure behavior are unchanged; no authentication weakening or new route/field occurred.
- **Boundary preservation:** no schema, migration, checksum, configuration leaf, new throttle kind, runtime/transport-ceiling, provider fan-in, cap vocabulary, queue, refusal, route, protocol, or public figure changed; single mode and SQLite keep the process-local implementations.

## 6. Failure and recovery review

- A lease loss, database outage, lock timeout, or cancellation fails a shared throttle operation closed with the existing typed error and leaves no residual session advisory locks; no local fallback exists in multi mode.
- A first-attempt gate miss writes nothing and retries once with the narrow namespace gate pre-locked before `BEGIN`; a concurrent first-time key race is decided under that gate with database-time count/eviction checks, so capacity cannot be exceeded and existing active keys never wait on the gate.
- Clearing a login account verifies the live lease and deletes only the matching account row; a stale or failed node cannot clear another node's live throttle state.
- A saturated hash budget waits at most five seconds and returns the existing `HashWorker` refusal rather than queueing unbounded blocking work. Caller cancellation does not release the permit early: the permit remains owned by the blocking closure until Argon2 actually exits, so active workers cannot exceed the derived budget.
- Hashing runs in `spawn_blocking` before any database gate; a slow hash does not hold the SQLite gate or block unrelated current-thread tasks.
- Untrusted stored hashes with different algorithm, version, or parameters are rejected; unknown and wrong-password verification both perform bounded dummy/real work without revealing account existence.

## 7. Migration and compatibility review

No schema, migration, checksum, manifest, configuration, route, or protocol change; SQLite head remains v90 and PostgreSQL head remains v91. The existing v88 `coordination_throttles` table and indexes already hold throttle rows, so state written under old and new lock scopes is identical in shape and accounting. Lock keys are internal advisory names only; existing rows and expiry formulas are unchanged. Shared SQL stays portable under the existing portability guard, and the hash-worker change is process-local in `identity.rs`. Rollback is a code revert with no persistent-data conversion.

## 8. Security review

- Shared throttle lock keys carry explicit namespaces plus SHA-256-derived hashes; raw usernames, client addresses, tokens, registration keys, and personal-token subjects never appear in PostgreSQL advisory lock names or logs.
- Exact account/IP limits, account-scoped clear behavior, per-peer budget survival, neutral refusals, CSRF, cookies, and enumeration resistance are unchanged; no authorization, session, or throttle outcome is lease-cached.
- Argon2id parameters, stored-hash validation, dummy-hash unknown-user verification, and one bounded semaphore are preserved; no configuration leaf or environment override can weaken hashing or enlarge concurrency.
- No credential, token, password, prompt, or request body enters persistence, logs, diagnostics, or documentation. The PostgreSQL test connection is supplied only through an environment variable and never embedded in a command, file, or output.

## 9. Documentation and operations

- `architecture/deep-dive-database.md` documents namespace-scoped throttle lock keys, two-pass narrow bucket gates, shared lease fencing, and residual serialization limits.
- `architecture/deep-dive-deployment.md` and `docs/deployment.md` document shared authentication throttle scope, exact limits, the CPU-derived Argon2 worker budget and memory bound, bounded refusal, and the absence of a capacity guarantee.
- `architecture/deep-dive-security.md` and `architecture/deep-dive-on-prem-user-access.md` document Argon2id parameters, CPU-derived worker sizing, bounded permit wait, cancellation-safe permit ownership, and unchanged enumeration resistance.
- `plans/implementation/public-production/036-shared-authentication-throttle-and-hash-worker-concurrency.md` declares implemented; the roadmap and registry record public-production M036 closed; `tests/tooling/test_closure_record_citations.py` registers this record.
- No operator-facing configuration leaf or operational procedure changed.

## 10. Unresolved findings

| Severity | Finding | Impact | Required action |
|---|---|---|---|
| low | The PostgreSQL evidence was produced on a disposable local macOS PostgreSQL instance rather than representative Linux hardware. | Shared throttle correctness and concurrency are verified, but no representative contention or latency measure exists for this change on this host. | Run the M038 representative current-HEAD qualification on representative Linux hardware with a real PostgreSQL service when that hardware and service are available. |
| low | M038 remains blocked, so no representative current-HEAD throttle or hash-worker measurement is retained. | No capacity, latency, or throughput guarantee is published for authentication paths; historical M009/M020 evidence remains unchanged. | Complete M038 representative execution after prerequisites are available; any ceiling change requires fresh evidence and a separate accepted ADR. |

No critical or high finding is open. No corrective plan is named or open.

## 11. Roadmap disposition

Milestone closed. `public-production` M036 is implemented and closed: shared authentication throttles use hashed namespace-scoped advisory keys with narrow login-bucket and registration-bucket gates, exact existing limits and verdicts, live-lease fencing, and fail-closed cleanup, while password hashing and verification share one code-owned CPU-derived Argon2 worker budget clamped to 2–8 workers with bounded wait and cancellation-safe permit lifetime. Focused, disposable-PostgreSQL, full serial Rust, and tooling/documentation gates pass. No schema, migration, configuration, route, status, authentication policy, runtime, transport-ceiling, or capacity claim changed. M032–M035 and M037 are closed through their own records; M038 remains blocked on representative Linux hardware and a real PostgreSQL service.

## 12. Registry updates

Applied in the same change set as this record:

- `plans/implementation/public-production/036-shared-authentication-throttle-and-hash-worker-concurrency.md` declares implemented.
- `plans/subsystems/public-production-roadmap.md` marks public-production M036 closed with this closure link and adds the M032–M037 closure note.
- `plans/registry.md` records public-production M036 as implemented/closed with this closure link and updates the Public production summary row.
- `tests/tooling/test_closure_record_citations.py` includes this record in `CLOSURE_RECORDS`.
