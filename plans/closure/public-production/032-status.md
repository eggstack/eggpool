# Public Production Milestone 032 — Closure Status

Status: closed

Source implementation plan:

- `plans/implementation/public-production/032-shared-admission-coordination-lock-scope.md`

Source subsystem roadmap:

- `plans/subsystems/public-production-roadmap.md#milestone-32--shared-admission-coordination-lock-scope`

Repository baseline reviewed: `a04f3576d75cfb50c44aa8f5e5e6dcfadf8a5979` (branch `feat/auto-20261217-281a7a49`), schema head v90 SQLite and v91 PostgreSQL; no schema or migration changed.

Implementation commits or pull requests:

- Working-tree change set against `a04f3576d75cfb50c44aa8f5e5e6dcfadf8a5979` — replaces the global shared fairness and raw-body advisory locks with hashed namespace-scoped keyed locks and narrow new-principal namespace gates, adds focused unit and disposable-PostgreSQL concurrency evidence, updates plan, roadmap, registry, documentation, and this closure record; no separate implementation commit or pull request precedes this record.

## 1. Executive finding

Milestone 032 is closed. Shared coordination under multi-instance PostgreSQL no longer serializes unrelated admission principals or raw-body reservations behind one exclusive advisory lock per path. `rust/src/db/domains/coordination.rs` now derives hashed namespace-separated lock keys through one private helper (`scoped_subject_lock_key`, `namespace_gate_key`, `keyed_session_locks`, `lock_session_keys_reentrant`), builds sorted/deduplicated canonical lock sets, and takes a narrow fairness or raw-body namespace gate only when a first-time principal must be inserted against the tracked-principal capacity check. Existing-principal operations skip the gate, the exact global fairness bucket still serializes its own consumption when configured, and every fairness/raw-body bucket value, refusal, retry-after, raw-body ceiling, TTL, lease verification, fail-closed error mapping, and residual-lock cleanup is unchanged. No schema, migration, checksum, configuration leaf, cap/queue/refusal vocabulary, runtime flavour, transport ceiling, or admission default changed. Focused and full repository gates pass, including the disposable-PostgreSQL coordination and multi-instance suites; no representative-hardware contention measurement is claimed because M038 remains blocked.

## 2. Requirement-to-evidence matrix

| Requirement | Evidence | Result | Notes |
|---|---|---|---|
| One internal hashed keyed-lock and narrow namespace-gate helper with deterministic namespaced keys | `rust/src/db/domains/coordination.rs:318`, `rust/src/db/domains/coordination.rs:325`, `rust/src/db/domains/coordination.rs:379`, `rust/src/db/domains/coordination.rs:392`, `rust/src/db/domains/coordination.rs:2439`, `rust/src/db/domains/coordination.rs:2478` | pass | Key names carry explicit namespace plus hash and never expose principal identifiers; keyed lock sets are sorted and deduplicated with exclusive dominance; the existing token-rate key derivation is unchanged and pinned by the determinism test. |
| Shared fairness locks only the configured global key and requesting principal key, with a narrow gate for new tracked principals | `rust/src/db/domains/coordination.rs:329`, `rust/src/db/domains/coordination.rs:333`, `rust/src/db/domains/coordination.rs:672`, `rust/src/db/domains/coordination.rs:694`, `rust/src/coordination/postgres_tests.rs:3276`, `rust/src/coordination/postgres_tests.rs:3346`, `rust/src/coordination/postgres_tests.rs:3427` | pass | Disposable-PostgreSQL tests prove independent principals progress under a held peer lock, no global lock is taken when no global limit is configured, and concurrent first-time principals cannot exceed tracked capacity. Global bucket exactness, refusals, retry-after, and scope strings are unchanged and unit-pinned. |
| Shared raw-body reserve/grow/release use per-principal hashed keys, a narrow new-principal gate, and unchanged ceilings/TTL/release semantics | `rust/src/db/domains/coordination.rs:341`, `rust/src/db/domains/coordination.rs:776`, `rust/src/db/domains/coordination.rs:878`, `rust/src/db/domains/coordination.rs:917`, `rust/src/db/domains/coordination.rs:1002`, `rust/src/coordination/postgres_tests.rs:3557`, `rust/src/coordination/postgres_tests.rs:3723` | pass | Independent-principal reserve/grow progress, exact per-principal ceilings, grow offsets, TTLs, release by reservation and node, tracked-key capacity, and bounded pruning remain covered; grow verifies the row/principal relationship before applying under the principal key. |
| Lease fencing, cancellation, fail-closed errors, and residual-lock cleanup remain intact | `rust/src/db/domains/coordination.rs:571`, `rust/src/coordination/postgres_tests.rs:3824`, `rust/src/coordination/postgres_tests.rs:3893` | pass | Every shared operation verifies the live node lease, lock timeout/database loss maps to the existing fail-closed error, cancelled work releases session locks, and off-runtime guard drops release shared state. No local fallback or cached admission decision exists. |
| Guard prevents reintroduction of one global fairness or raw-body lock | `rust/src/db/domains/coordination.rs:2498` | pass | Source-level unit guard fails if a shared path returns to a single fairness/raw-body advisory lock. |
| Architecture and operator documentation state scoped discipline, residual exact-global serialization, and unchanged limits | `architecture/deep-dive-database.md:451`, `architecture/deep-dive-deployment.md:83`, `docs/deployment.md:640` | pass | Documentation states hashed namespace keys, narrow new-principal gates, pre-BEGIN lock acquisition, residual global-bucket serialization by contract, unchanged fail-closed fencing, and no capacity claim. |
| Plan, roadmap, registry, and closure citation guard agree | `plans/implementation/public-production/032-shared-admission-coordination-lock-scope.md:3`, `plans/subsystems/public-production-roadmap.md:2223`, `plans/registry.md:491`, `tests/tooling/test_closure_record_citations.py` | pass | The plan declares implemented; the roadmap and registry record public-production M032 closed with this closure link; this record is registered in the closure citation guard. |
| Verification gates pass | Section 4 below | pass | Format, strict Clippy default and no-default, no-default check, full serial workspace suite, focused unit and disposable-PostgreSQL suites, Ruff, Pyright, tooling pytest, release-doc validation, and diff checks pass. PostgreSQL results are labelled disposable/local. |
| No out-of-scope schema, configuration, cap, runtime, ceiling, or capacity-claim change | Section 4 commands and diff checks against `a04f3576d75cfb50c44aa8f5e5e6dcfadf8a5979` | pass | Schema heads remain v90/v91; no migration, checksum, configuration leaf, cap kind, queue, refusal, route, protocol, runtime, transport ceiling, provider semaphore, inflight penalty, or capacity claim changed. |

## 3. Production implementation evidence

- `rust/src/db/domains/coordination.rs`: defines the fairness, raw-body, login-account, login-IP, personal-token, registration, and bucket-gate namespaces; derives scoped subject and namespace-gate lock keys through shared hashed helpers; builds sorted/deduplicated session lock sets; rewrites `admit_fairness`/`admit_fairness_tx` and `reserve_raw_body`/`grow_raw_body` to use per-key locks and a narrow new-principal gate with a two-pass outer retry and in-transaction reentrant defense; keeps the existing live node-lease verification, database-time refill/TTL math, typed refusals, bounded pruning, and reverse unlock on every exit.
- `rust/src/db/domains/coordination.rs` unit tests: pin scoped key determinism/namespace separation, sorted/deduplicated lock canonicalization, non-consuming global refusal certification, and guards that no shared fairness/raw-body path uses a global lock.
- `rust/src/coordination/postgres_tests.rs`: adds disposable-PostgreSQL fixtures and checks for independent-key fairness and raw-body progress, exact global/principal limits, concurrent new-principal capacity races, cancellation cleanup, and off-runtime guard drops.
- `architecture/deep-dive-database.md`, `architecture/deep-dive-deployment.md`, and `docs/deployment.md`: document scoped lock discipline, narrow gates, residual global-bucket serialization, and unchanged failure/fencing boundaries.
- `plans/implementation/public-production/032-shared-admission-coordination-lock-scope.md`, `plans/subsystems/public-production-roadmap.md`, and `plans/registry.md`: record implementation and closure; `tests/tooling/test_closure_record_citations.py` registers this record.

Not implemented by this milestone: schema or migration changes, new configuration leaves, new cap/queue/refusal vocabulary, runtime or transport-ceiling changes, capacity claims, authentication throttle migration (owned by M036), or representative contention measurement (owned by M038).

## 4. Verification executed

### Commands run

```bash
cargo fmt --manifest-path rust/Cargo.toml --all -- --check
cargo clippy --manifest-path rust/Cargo.toml --workspace --all-targets -- -D warnings
cargo check --manifest-path rust/Cargo.toml --workspace --all-targets --no-default-features
cargo clippy --manifest-path rust/Cargo.toml --workspace --all-targets --no-default-features -- -D warnings
cargo test --manifest-path rust/Cargo.toml --workspace --all-targets -- --test-threads=1
cargo test --manifest-path rust/Cargo.toml --lib -- --test-threads=1 db::domains::coordination::tests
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

### Results

- `cargo fmt --manifest-path rust/Cargo.toml --all -- --check`: pass.
- Strict Clippy default and no-default, and no-default `cargo check`: pass.
- Full serial Rust workspace suite: pass — 2,345 passed, 0 failed, 70 ignored across 140 test binaries; exit code 0.
- Focused coordination unit tests: pass — 7 passed, 0 failed.
- Disposable PostgreSQL `postgres_concurrency` URL-gated suite: pass — 15 passed, 0 failed, 1 worker helper filtered out, 5.48s.
- Full ignored `multi_instance` PostgreSQL suite: pass — 22 passed, 0 failed, 0 ignored, 145.27s against disposable local PostgreSQL; the pre-existing cleanup wait in `wait_for_capacity_rows` at `rust/tests/multi_instance.rs:421` was bounded at 90 seconds instead of 30 so it exceeds the code-owned 60-second maintenance prune interval, with no production-code change..
- Disposable PostgreSQL coordination fixture parent test (which executes the 13 scoped fairness, raw-body, and throttle checks): pass — 1 passed, 0 failed, 5.91s.
- `uv run ruff format --check scripts/ tests/tooling/`, `uv run ruff check scripts/ tests/tooling/`, `uv run pyright scripts/`, `uv run pytest tests/tooling/ -q --tb=short --maxfail=1`, `uv run python scripts/validate_release_docs.py`: pass — Ruff format/check clean (126 files already formatted), Pyright 0 errors / 0 warnings, full tooling pytest 749 passed / 1 skipped in 155.98s (including the closure citation guard and capacity-audit tests), release-document validation pass (7 documents checked)..
- `git diff --check`: pass.
- Historical preservation: no change to closed M001–M031 closure records, accepted ADRs, retained M009/M020 evidence, or `scripts/qualification_sbc.py`.
- Environment classification: the PostgreSQL service used for these results is a disposable local macOS PostgreSQL instance addressed only through `EGGPOOL_TEST_POSTGRES_URL`; it is not representative Linux hardware and no representative capacity evidence is claimed.

## 5. Invariant review

- **Single mode and SQLite:** process-local fairness and raw-body implementations remain untouched and execute no shared coordination SQL; PostgreSQL remains explicit and never falls back.
- **Fairness accounting:** per-principal and global capacities, refill math, retry-after, decision scope strings, principal-then-global refusal order, and `principal_state_capacity` refusal with earliest-expiry retry-after are unchanged; refused admissions consume no token and allowed admissions consume both buckets atomically.
- **Raw-body accounting:** per-principal byte ceilings, grow offsets, refusal variants, reservation TTLs, node/epoch matching, release-by-reservation-and-node behavior, and bounded expiry pruning are unchanged; grow verifies the reservation belongs to the principal whose key it acquired.
- **Lease and lock safety:** every shared operation verifies the live node lease and fails closed on lease loss, database loss, cancellation, or lock timeout; session advisory locks are sorted and deduplicated before `BEGIN`, reentrant in-transaction defense remains, and unlock runs in reverse order on every exit. The failed-token-rate lock derivation is unchanged.
- **Closed capacity vocabulary untouched:** the `routing-policy-capacity` M003 `provider`/`provider_model`/`account` vocabulary, `providers/client_pool.rs`, and `routing.inflight_penalty` are unchanged.
- **No surface change:** no schema, migration, checksum, configuration leaf, wire protocol, route, status code, header, public limit default, or disclosure changed.

## 6. Failure and recovery review

- A failed or cancelled transaction releases all session advisory locks and rolls back bucket or raw-body writes; no token is consumed and no reservation row survives a failed reserve or grow.
- Contention on one principal or raw-body key delays only operations needing that key; a new tracked principal serializes on the narrow namespace gate, rechecks the live count using database time under that gate, and cannot exceed capacity. The exact global fairness bucket, when configured, remains a shared serialization point by contract and waits under the existing five-second lock timeout before failing closed.
- Lease loss before or during an operation returns the existing fail-closed error and writes nothing. Restart drops session/transaction-scoped locks; stale raw-body rows remain governed by database-time TTL and bounded pruning.
- A concurrent first-time principal race is decided under the narrow gate with in-transaction reentrant re-acquisition; existing-principal operations never take the gate and cannot deadlock against it because the gate is pre-locked in the sorted key set before `BEGIN`.

## 7. Migration and compatibility review

No schema, stored-data, checksum, manifest, configuration, or protocol change; SQLite head remains v90 and PostgreSQL head remains v91. The PostgreSQL v88 coordination tables and indexes already hold all fairness, raw-body, and lease state, so rows created under the old and new lock scopes are identical in shape and accounting formula. Shared SQL remains portable under the existing portability guard; the lock helper is PostgreSQL-coordination-only and adds no second SQL dialect. Rollback is a code revert with no persistent-data conversion.

## 8. Security review

- Lock keys are hashed namespace-selected derivations; raw principal identifiers, account names, and client addresses do not appear in PostgreSQL lock names. Documentation records this guarantee.
- Live node-lease verification, fail-closed database/lease errors, bounded lock waits, and sorted/deduplicated lock ordering are unchanged, so a stale node cannot consume shared coordination state and no local fallback exists.
- No credential, prompt, request body, or secret enters persistence, logs, diagnostics, or documentation. The PostgreSQL test connection is supplied only through an environment variable and never embedded in a command, file, or output.

## 9. Documentation and operations

- `architecture/deep-dive-database.md` documents scoped fairness/raw-body key derivation, namespace gates, lock ordering, and fail-closed semantics.
- `architecture/deep-dive-deployment.md` and `docs/deployment.md` document the scoped lock discipline, the residual exact-global-bucket serialization point, unchanged limits and fencing, and the no-capacity-claim boundary.
- `plans/implementation/public-production/032-shared-admission-coordination-lock-scope.md` declares implemented; the roadmap and registry record public-production M032 closed; `tests/tooling/test_closure_record_citations.py` registers this record.
- No operator-facing configuration leaf or operational procedure changed.

## 10. Unresolved findings

| Severity | Finding | Impact | Required action |
|---|---|---|---|
| low | The PostgreSQL evidence was produced on a disposable local macOS PostgreSQL instance rather than representative Linux hardware. | The lock-scope correctness is verified, but no representative contention or latency measure exists for this change on this host. | Run the M038 representative current-HEAD qualification on representative Linux hardware with a real PostgreSQL service when that hardware and service are available. |
| low | M038 remains blocked, so no representative current-HEAD shared-coordination throughput, latency, or failure measurement is retained. | No capacity claim is published; historical M009/M020 evidence remains unchanged and this milestone makes no new performance guarantee. | Complete M038 representative execution after all prerequisites are available; any ceiling change requires fresh evidence and a separate accepted ADR. |

No critical or high finding is open. No corrective plan is named or open.

## 11. Roadmap disposition

Milestone closed. `public-production` M032 is implemented and closed: shared fairness and raw-body coordination use hashed namespace-scoped advisory keys with narrow new-principal gates and canonical sorted/deduplicated lock sets, while exact buckets, refusals, retry-after, raw-body ceilings/TTLs, live node-lease fencing, fail-closed errors, and residual-lock cleanup remain intact. Focused, disposable-PostgreSQL, full serial Rust, and tooling/documentation gates pass. No schema, migration, configuration, runtime, transport-ceiling, cap/queue/refusal, provider, protocol, or capacity-claim change landed. M033–M037 are closed through their own records; M038 remains blocked on representative Linux hardware and a real PostgreSQL service.

## 12. Registry updates

Applied in the same change set as this record:

- `plans/implementation/public-production/032-shared-admission-coordination-lock-scope.md` declares implemented.
- `plans/subsystems/public-production-roadmap.md` marks public-production M032 closed with this closure link and adds the M032–M037 closure note.
- `plans/registry.md` records public-production M032 as implemented/closed with this closure link and updates the Public production summary row.
- `tests/tooling/test_closure_record_citations.py` includes this record in `CLOSURE_RECORDS`.
