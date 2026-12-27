# Public Production Milestone 36 — Shared authentication throttle and hash worker concurrency

Status: implemented

Repository baseline: `a04f3576d75cfb50c44aa8f5e5e6dcfadf8a5979` (branch `feat/auto-20261217-281a7a49`), schema head v90 SQLite and v91 PostgreSQL.

Source roadmap:

- `plans/subsystems/public-production-roadmap.md#milestone-36--shared-authentication-throttle-and-hash-worker-concurrency`

Long-term requirements:

- `plans/000-long-term-specification.md#2-end-state-invariants-normative` — invariants 4, 13, and 14 keep explicit storage topology, fail-closed public gates, and truthful settlement evidence intact.
- `plans/000-long-term-specification.md#5-performance-posture` — authentication concurrency is bounded and evidence-backed without weakening security or publishing an unmeasured guarantee.
- `plans/001-terminology-and-domain-model.md` — keep login throttle, registration throttle, personal-token failure, session, CSRF, and Argon2 worker vocabulary unchanged.

Applicable ADRs:

- Accepted: `plans/adrs/ADR-0004-browser-session-csrf-delivery-and-account-scoped-sign-in-throttling.md` — account-scoped sign-in throttling, CSRF, cookies, and session semantics remain authoritative.
- Accepted: `plans/adrs/ADR-0042-shared-persistence-contract-with-interchangeable-backends.md` — shared coordination SQL remains behind typed persistence and one schema authority.
- Accepted: `plans/adrs/ADR-0043-multi-instance-public-serving-over-shared-postgresql.md` — shared auth state is fenced per node; strict authorization/session outcomes are never lease-cached.
- Accepted: `plans/adrs/ADR-0039-public-serving-concurrency-is-a-capacity-fact.md` and `plans/adrs/ADR-0040-public-serving-concurrency-supports-no-change.md` — no runtime, transport-ceiling, or capacity-claim change.

Primary class: infrastructure

## 1. Objective

Remove the global shared advisory locks that serialize unrelated authentication throttle operations, while preserving exact account and IP limits, windows, bucket capacity, evictions, typed verdicts, HTTP statuses, `Retry-After`, CSRF/cookie behavior, and enumeration resistance. Replace the fixed two-worker Argon2 semaphore with one code-owned bounded CPU-derived worker budget and bounded refusal while keeping Argon2id v19 parameters, unknown-user dummy-hash behavior, permit lifetime across blocking work/cancellation, and current-thread runtime responsiveness intact. No schema, migration, configuration leaf, auth weakening, route, status, or protocol change.

## 2. Why this milestone is ready

The shared coordination owner, v88 coordination throttle tables/indexes, PostgreSQL persistence backend, registration/login/session/personal-token flows, Argon2 worker gate, browser CSRF/session tests, and multi-instance fenced task/shared requirements are implemented and closed through `public-production` M002–M007, M014, M018, M020–M028, and M031. The keyed-lock helper planned by M032 provides the internal pattern for hashed keyed locks and narrow namespace gates without adding schema.

This milestone has no hard dependency beyond those closed milestones and accepted ADRs. Its interface dependency on M032 is one shared internal keyed-lock/namespace-gate helper identity/hash namespace; M036 uses distinct throttle namespaces and does not alter admission fairness/raw-body semantics. Existing local and PostgreSQL auth/session/registration tests plus fixture-barrier hooks provide deterministic concurrency evidence without fixed sleeps. A disposable PostgreSQL service is needed for shared-throttle concurrency tests; representative hardware is M038's operational dependency, not this plan's.

## 3. Current implementation evidence

- `rust/src/db/domains/coordination.rs` defines `LOGIN_THROTTLE_LOCK_KEY = "eggpool:throttle:login"` and `REGISTRATION_THROTTLE_LOCK_KEY = "eggpool:throttle:registration"`. `check_registration_throttle`, `login_allowed`, `record_login_failure`, `clear_login_failures`, `personal_token_allowed`, and `record_personal_token_failure` use those global advisory locks. `record_login_failure` calls `record_login_bucket` twice (account and IP) under the login lock; `record_login_bucket` checks bucket capacity and evicts the oldest row by `window_started, throttle_kind, throttle_key`, while `check_registration_throttle` returns `AtCapacity` when the registration throttle kind is full. `login_allowed` reads both account and IP attempts under the same login lock.
- `rust/src/coordination/mod.rs` owns shared throttle policy defaults (`LOGIN_WINDOW_SECONDS = 15 minutes`, `LOGIN_USERNAME_LIMIT = 10`, `LOGIN_IP_LIMIT = 30`, `LOGIN_BUCKET_LIMIT = 2048`), selects shared coordination in multi mode, and passes through typed verdicts. `rust/src/server/registration.rs` selects the shared throttle when coordination exists; login/session handlers preserve CSRF, cookies, generic error responses, and Retry-After behavior.
- `rust/src/identity.rs` defines `HASH_CONCURRENCY = 2`, `HASH_PERMIT_WAIT = 5s`, and a process-global `HASH_SLOTS` semaphore. `verify_password` loads a dummy hash for unknown users and verifies Argon2id `Version::V0x13` params `(m=19_456 KiB, t=2, p=1)`; `hash_password` creates the same Argon2id params. `run_hash_worker` acquires a permit with a bounded timeout, moves it into `tokio::task::spawn_blocking`, and keeps it until the blocking closure exits, including async caller cancellation. The current fixed two-permit budget can bottleneck login/registration bursts on larger CPUs and is not derived from one code-owned budget authority.
- Existing tests in `rust/tests/on_prem_identity.rs`, `rust/tests/on_prem_sessions.rs`, `rust/tests/public_registration.rs`, `rust/tests/postgres_concurrency.rs`, `rust/tests/multi_instance.rs`, and auth/server unit tests cover hash correctness, unknown-user/dummy behavior, sessions/CSRF, throttling, registration, and shared coordination. No current test proves key-scoped independent progress under held keys, exact concurrent bucket capacity/eviction, or a CPU-derived hash worker budget under a burst on the current-thread runtime.
- The v88 shared coordination schema already owns `coordination_throttles` and its expiry index; no schema change is needed. Existing coordination helpers take sorted/deduplicated session advisory locks before `BEGIN` and verify the live node lease inside the transaction; those mechanics must remain.

## 4. Invariants that must not regress

- Login and registration throttle semantics stay exact: account and IP limits counters, 15-minute window, bucket limit, oldest-row eviction order, registration `AtCapacity` behavior, and every typed verdict/boolean outcome remain unchanged. Concurrent failures cannot undercount, exceed limits, or exceed tracked bucket capacity.
- `clear_login_failures` still removes only the matching login account key; no IP/personal-token row is deleted or overwritten. Personal-token failure throttling preserves its existing limits and window.
- All auth/session/CSRF/cookie semantics and responses remain unchanged: no new route/field/status, no weaker password rule, no error-message account enumeration, and unknown usernames still take the dummy-hash verification path with the same Argon2id parameters. Session and CSRF outcomes are never decided by a lease/cache.
- Argon2id v19 parameters `(19_456 KiB, t=2, p=1)` and hash/verify behavior remain unchanged. One semaphore gate covers both hashing and verification; a permit is held until the actual blocking CPU work exits even if the async caller is cancelled; waiting for a permit is bounded and returns the existing typed error/refusal rather than spawning unbounded blocking work.
- One code-owned hash worker budget is derived once from available CPU parallelism with a documented bounded floor/ceiling and memory footprint; no configuration leaf, environment override, or per-request resizing exists. The current-thread runtime stays responsive while hashing saturates the budget; no `spawn_blocking` queue grows unbounded.
- Shared throttle operations remain fenced by the live node lease, use database time, fail closed on lease/database/cancellation errors, and use sorted/deduplicated hashed lock keys. No local fallback in multi mode.
- No schema, migration, checksum, configuration leaf, cap/queue/refusal, runtime flavour, transport ceiling, provider, route, protocol, or capacity claim changes. The `routing-policy-capacity` M003 cap vocabulary, `providers/client_pool.rs`, and `routing.inflight_penalty` remain untouched. Historical closures/evidence remain immutable.

## 5. Scope

### In scope

- Reuse one private keyed-lock/namespace-gate helper (shared with M032) to replace global login/registration advisory locks with hashed key-scoped locks: sorted/deduplicated account+IP keys for login operations, one key for registration/personal-token/clear operations, and a narrow namespace gate only for exact new-key capacity/eviction replacement checks.
- Preserve all throttle policy constants/windows/limits/typed verdicts/status/Retry-After/bucket capacity/eviction/CSRF/cookie/enumeration behavior; no new refusal vocabulary.
- Replace the fixed two-worker Argon2 concurrency with one code-owned CPU-derived bounded worker budget and one shared semaphore sized from a pure testable derivation, preserving bounded permit wait, cancellation-safe permit lifetime, dummy hash, and exact Argon2id params.
- Add deterministic unit/integration/multi-instance tests for independent-key progress, exact concurrent throttle limits/capacity/expiry/clear, lease loss, hash burst bounds, cancellation/permit retention, and current-thread responsiveness.
- Update auth/security/database/deployment architecture and operator docs.

### Explicitly out of scope

- No schema/migration, new throttle kind, changed limits/windows, CAPTCHA/rate-limit redesign, session/cookie/CSRF change, password policy/Argon2 parameter change, or account-enumeration behavior change.
- No new configuration leaf or operator tuning knob for hash concurrency or permit wait; no new external limiter/queue/cache.
- No change to admission fairness/raw-body coordination semantics (M032), leader cadence (M034), summary reads (M035), or financial write paths (M037).
- No runtime/transport-ceiling/default/cap/provider/route/capacity claim; no representative-hardware qualification (M038).

## 6. Required production changes

- **Key-scoped shared throttles:** in `rust/src/db/domains/coordination.rs`, replace `LOGIN_THROTTLE_LOCK_KEY` and `REGISTRATION_THROTTLE_LOCK_KEY` use with hashed, namespace-separated keys derived through the shared M032 keyed-lock helper (for example distinct throttle/account/IP/personal-token namespaces; lock names must not reveal raw account names or IP addresses). `login_allowed` locks the account and IP keys sorted/deduplicated (plus shared node key) and reads both; `record_login_failure` locks both keys sorted/deduplicated and updates both atomically; `check_registration_throttle` and personal-token operations lock only their key. `clear_login_failures` acquires the account key lock before deleting so it cannot race a failure insert. Where a new key requires an exact tracked-bucket count or oldest-row eviction, acquire a narrow throttle namespace gate, recheck count/expiry under database time, and perform the insert/eviction under that gate; preserve exact registration `AtCapacity` and login/token eviction order and limits. Existing-key updates must not take the namespace gate.
- **Preserve lifecycle and fencing:** retain `sql_coordination_transaction_by_name` sorted/deduplicated session locks, live node-lease verification, database-time windows/expiry, typed verdicts (`Admitted`, `Exceeded`, `AtCapacity`), and fail-closed error mapping. Do not add a lock for unrelated throttle kinds, and do not weaken checks or change the server's status/Retry-After/CSRF/cookie/enumeration responses.
- **Hash worker budget:** in `rust/src/identity.rs`, replace fixed `HASH_CONCURRENCY = 2` with one code-owned derivation from `std::thread::available_parallelism` (handling unavailable/zero safely) bounded by a documented floor and hard ceiling (at minimum preserve two slots when available; cap at a memory-conscious small number such as eight, with the exact ceiling pinned in code/tests and justified against the ~19 MiB Argon2 working set per active worker). Initialize the single process semaphore once; keep one shared gate for both `hash_password` and `verify_password`; preserve `HASH_PERMIT_WAIT` bounded refusal and the permit-owned-by-blocking-worker lifetime across cancellation. Do not add a config leaf or read environment overrides. Add a pure budget helper tested for CPU counts and a guard that Argon2 params and dummy-hash path are unchanged.
- **Tests and guards:** add deterministic PostgreSQL concurrency tests holding one hashed throttle key and proving an unrelated key completes while the same key waits/returns fail-closed within lock wait; concurrent account failures across IPs never exceed the account limit, concurrent IP failures across accounts never exceed the IP limit, concurrent registration/personal-token failures never exceed limits/capacity, eviction order is preserved, and no residual advisory locks remain. Add auth tests with a barrier-synchronized loopback/fixture for concurrent hashing/verification showing the derived worker bound, third+ requests waiting/knowingly refusing within the bounded wait, permits held until blocking closures finish after caller cancellation, unknown-user dummy verification unchanged, and the current-thread runtime still servicing an independent request while hashing saturates. Add a guard against reintroducing global throttle lock keys or an unconfigured/unbounded spawn loop.
- **Documentation:** update `architecture/deep-dive-on-prem-user-access.md`, `architecture/deep-dive-security.md`, `architecture/deep-dive-database.md`, `architecture/deep-dive-deployment.md`, and `docs/deployment.md` for keyed shared throttle scope, residual capacity-gate/bucket serialization, CPU-derived hash worker bounds/memory posture, bounded refusal, and unchanged auth/cookie/CSRF/enumeration guarantees.

## 7. Ordered work packages

### Work package A — Shared keyed throttle locks and namespace capacity

Intent: unrelated login/registration/personal-token keys no longer serialize behind one global auth lock while exact limits and capacity stay intact.

Required changes: integrate M032's keyed-lock/gate helper; rewrite login/registration/personal-token/clear operations with hashed sorted/deduplicated keys and narrow new-key gate; preserve policy/verdict/lease behavior.

Acceptance evidence: deterministic held-key tests show independent account/IP/registration keys make progress; same account+IP serializes exactly; concurrent races cannot exceed account/IP/registration/token limits or bucket capacity; eviction order, expiry, clear behavior, lease loss, cancellation, and empty residual locks are pinned. Existing registration/login/session tests stay green.

### Work package B — Code-owned CPU-derived Argon2 budget

Intent: login/registration bursts use available CPU within one bounded, memory-aware budget without starving the runtime or weakening Argon2.

Required changes: add pure budget derivation and one semaphore initialization; keep bounded permit wait, blocking-worker permit ownership on cancellation, shared hash/verify gate, exact Argon2id params, and dummy-hash path.

Acceptance evidence: unit tests pin derivation across parallelism values/floor/ceiling; barrier-synchronized burst test shows maximum active workers equal the derived bound, bounded refusal failure path works, permits are not released early on cancellation, current-thread responsiveness is observed while saturated, and Argon2 params/dummy path guards pass.

### Work package C — PostgreSQL/multi-instance throttle and hash integration

Intent: shared throttles operate exactly across nodes and auth behavior stays identical on SQLite and PostgreSQL.

Required changes: extend PostgreSQL concurrency and multi-instance tests; verify shared throttle selection in `server/registration.rs`, login/session paths, and no SQLite fallback/lease-cache authorization.

Acceptance evidence: disposable-PostgreSQL and multi-instance tests prove cross-node exact limits, keyed independent progress, capacity/eviction races, lease loss fail-closed behavior, no residual locks, and unchanged HTTP statuses/Retry-After/CSRF/cookies. SQLite local auth tests stay green.

### Work package D — Guards, docs, and regression gates

Intent: pin security invariants and document bounded concurrency without a capacity claim.

Required changes: add guards against global auth lock keys and Argon2 weakening; update architecture/deployment docs; preserve historical closures/evidence.

Acceptance evidence: focused/full default/no-default Rust gates, PostgreSQL/multi-instance, tooling, release-doc validation, and `git diff --check` pass; no schema/config/runtime/ceiling/cap/route change exists.

## 8. Failure, cancellation, restart, contention semantics

- A failed/cancelled throttle transaction releases its session locks and rolls back counter/eviction changes; no attempt is consumed on failure and no bucket capacity is leaked. Concurrent same-key operations serialize; independent keys proceed unless they contend on the narrow namespace gate for new-key capacity/eviction.
- Lease loss, database outage, lock timeout, cancellation, or invalid state fails closed with the existing error/refusal behavior. No local fallback exists in multi mode; node restart loses no durable throttle rows and stale expiry rows are ignored/pruned by existing paths.
- Hash permit waiting is bounded; when all derived worker permits are busy, excess requests receive the existing bounded `HashWorker` refusal path rather than queueing unboundedly. A blocking Argon2 task cannot lose its permit on caller cancellation and keeps consuming bounded CPU/memory until it exits; no panic or leaked permit occurs.
- The current-thread runtime remains free to accept/serve other requests because all CPU hashing runs in `spawn_blocking` with bounded concurrency. Memory per active worker is bounded by Argon2 params and worker cap; M038 must measure actual CPU/memory saturation on representative hardware before any ceiling conclusion.
- Throttle bucket capacity/eviction is exact only under the narrow namespace gate for new keys; existing-key increments use only their own keys. Tests use database locks/barriers and bounded timeouts, never fixed sleeps.

## 9. Compatibility and migration

No schema, migration, checksum, configuration leaf, or protocol change. Existing v88 `coordination_throttles` rows retain their kinds/keys/windows/attempts and are read/updated by the new scoped locks with identical policy. Single-mode/SQLite process-local auth behavior is unchanged. Rollback is a code revert; throttle rows are schema-compatible and expire normally. Argon2 hashes remain identical and verifiable with unchanged parameters; existing sessions/cookies remain valid. Mixed-version nodes sharing throttle rows remain compatible because policy/row shape is unchanged, though operators should roll all nodes together to get consistent lock scope and worker budgets.

## 10. Required tests

- `rust/tests/on_prem_sessions.rs`, `rust/tests/on_prem_identity.rs`, `rust/tests/public_registration.rs`: existing auth/session/registration/CSRF/cookie/enumeration behavior plus keyed throttle exact-limit/capacity/eviction/expiry/clear, hash budget, bounded refusal, cancellation permit retention, dummy-hash/Argon2 parameter guards, and current-thread responsiveness using barriers.
- `rust/tests/postgres_concurrency.rs` (ignored unless `EGGPOOL_TEST_POSTGRES_URL` is supplied) and `rust/tests/multi_instance.rs`: held-key independent progress, exact cross-node account/IP/registration/personal-token limits, new-key capacity races, lease loss/cancellation fail-closed, no residual advisory locks.
- `rust/src/identity.rs` unit tests for pure worker-budget derivation and gate behavior; `rust/src/db/domains/coordination.rs` unit tests for hashed key/namespace derivation and exact policy outcomes.
- Existing admission/coordination/payment/tooling guards remain green; synchronization uses observable locks/barriers/database state and bounded timeouts, not fixed sleeps.

## 11. Required verification commands

```bash
cargo fmt --manifest-path rust/Cargo.toml --all -- --check
cargo clippy --manifest-path rust/Cargo.toml --workspace --all-targets -- -D warnings
cargo check --manifest-path rust/Cargo.toml --workspace --all-targets --no-default-features
cargo clippy --manifest-path rust/Cargo.toml --workspace --all-targets --no-default-features -- -D warnings
cargo test --manifest-path rust/Cargo.toml --workspace --all-targets -- --test-threads=1
cargo test --manifest-path rust/Cargo.toml --test on_prem_identity -- --test-threads=1
cargo test --manifest-path rust/Cargo.toml --test on_prem_sessions -- --test-threads=1
cargo test --manifest-path rust/Cargo.toml --test public_registration -- --test-threads=1
cargo test --manifest-path rust/Cargo.toml --test postgres_concurrency -- --ignored --test-threads=1 --skip postgres_concurrency_case_worker
cargo test --manifest-path rust/Cargo.toml --test multi_instance -- --ignored --test-threads=1
uv run ruff format --check scripts/ tests/tooling/
uv run ruff check scripts/ tests/tooling/
uv run pyright scripts/
uv run pytest tests/tooling/ -q --tb=short --maxfail=1
uv run python scripts/validate_release_docs.py
git diff --check
```

Supply `EGGPOOL_TEST_POSTGRES_URL` only from the caller's environment; never embed a credential/URL in a command, report, log, or file. Run Rust tests serially with `--test-threads=1`.

## 12. Documentation updates

- `architecture/deep-dive-on-prem-user-access.md` — keyed shared throttle scope, exact limits/capacity/eviction, and auth flow invariants.
- `architecture/deep-dive-security.md` — Argon2 worker budget/memory posture, bounded refusal, permit lifetime on cancellation, enumeration resistance, and no authentication weakening.
- `architecture/deep-dive-database.md` — shared throttle lock namespaces, narrow capacity gate, lease fencing, residual serialization limits.
- `architecture/deep-dive-deployment.md` and `docs/deployment.md` — operator-facing auth concurrency, hash CPU/memory bounds, shared throttle behavior, and no capacity guarantee.
- Preserve accepted ADRs and historical closure/evidence.

## 13. Acceptance criteria

- Independent login account/IP, registration, and personal-token throttle keys make observable progress without the old global auth advisory lock; same-key operations serialize and exact account/IP/registration/token limits, windows, capacity, eviction order, expiry, clear behavior, verdicts, HTTP statuses, Retry-After, CSRF/cookies, and enumeration resistance remain unchanged.
- New-key capacity/eviction races cannot exceed bucket limits; operations verify live node lease, fail closed on lease/database/cancellation/lock timeout, and leave no residual advisory locks.
- Argon2id v19 parameters and dummy-hash path are unchanged; one code-owned CPU-derived bounded worker budget sizes the single hash/verify semaphore; permit wait is bounded and refusal truthful; permits are held through blocking work/cancellation; the current-thread runtime remains responsive under saturating hashes.
- No schema, migration, configuration leaf, auth weakening, new route/status/field, runtime/ceiling/provider/cap/capacity-claim change lands; cap vocabulary/provider semaphore/inflight penalty stay untouched.
- Focused and full default/no-default Rust, Clippy, PostgreSQL/multi-instance, tooling, release-doc, and `git diff --check` gates pass with truthful environment classification.

## 14. Stop conditions

Stop and report rather than improvise if: key-scoped throttles cannot preserve exact limits/capacity without schema or a new refusal/policy; a new throttle kind/config leaf/queue is required; auth/session/CSRF/cookie/enumeration behavior would change; Argon2 parameters, dummy-hash path, or permit lifetime would weaken; CPU-derived worker bound cannot be made memory-safe/bounded without violating current-thread responsiveness; key derivation would expose raw account/IP data; or scope expands into M032–M035 or M037–M038 ownership.

## 15. Closure evidence required

The later closure record must include implementation commits; work-package evidence; held-key independent-progress and exact concurrent throttle/capacity/eviction/clear/lease-loss lock tests; hash worker budget derivation/guard and burst/cancellation/responsiveness tests; PostgreSQL/multi-instance and SQLite auth regression results; confirmation of unchanged Argon2 params/dummy path/session/CSRF/cookie/enumeration behavior; confirmation of no schema/config/runtime/ceiling/cap/route/capacity claim; full default/no-default Rust, Clippy, tooling, release-doc, and `git diff --check` results; and truthful environment limits. No closure record is created by this plan.

## 16. Handoff notes

- Preserve all auth policy constants and server response mappings; this milestone changes lock scope and worker budgeting only, not security policy.
- Reuse M032's keyed-lock/namespace-gate helper with distinct hash namespaces; never expose raw account names, IPs, or tokens in lock keys or logs.
- Keep one semaphore for hash and verify, and keep the permit inside the blocking closure so cancellation cannot free an in-flight Argon2 slot early.
- Do not add a configuration leaf or environment override for hash concurrency; code-owned bound and tests only, with M038 measurement later.
- Rust tests are serial; PostgreSQL targets require an environment-supplied disposable database URL; never log credentials, session cookies, tokens, prompts, or bodies.
