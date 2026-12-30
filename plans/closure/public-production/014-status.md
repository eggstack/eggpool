# Public Production Milestone 014 — Closure Status

Status: closed

Source implementation plan:

- `plans/implementation/public-production/014-multi-instance-leadership-and-upstream-boundary-corrective.md`

Source subsystem roadmap:

- `plans/subsystems/public-production-roadmap.md#milestone-14--multi-instance-leadership-upstream-boundary-and-convergence-corrective`

Repository baseline reviewed: `6c6913b8` (branch `feat-auto-20261217-281a7a49`), schema head v88; this milestone claims no migration and no schema change.

Implementation commits or pull requests:

- Working-tree change set against `6c6913b8` — M014 implementation and this closure record land together in one corrective commit; no separate implementation commit precedes this record.

## 1. Executive finding

Milestone 014 is closed. Active roadmap and architecture wording now limits the multi-mode personal-upstream refusal to member self-service mutation while administrator/operator/CLI provisioning and removal with `require_self_service: false` remains available and tested. Deployment-wide task callbacks carry a leader epoch/fence, and durable task effects verify the task kind, holder, epoch, and unexpired lease atomically in the transaction that commits the effect; stale callbacks commit nothing and node-local flush work remains unfenced. The finalization supervisor owns its captured runtime handle and retained command for finite and streaming drops, one pending-registration count covers waiting/handoff/admission transitions, and `reconcile_once` either redrives retained work or reports an honest unsettled snapshot. Startup `CrashReconciler` remains the durable reconciliation authority.

No schema, migration, schema manifest version, configuration leaf, public route, transport ceiling, or settlement behavior changed. M007 and M008 historical closure records were not rewritten; M008 remains conditionally closed on its Linux paced-stream reproduction, and public-production M009 remains blocked. Public-production M017 remains blocked on `routing-policy-capacity` M003 closure.

## 2. Requirement-to-evidence matrix

| Requirement | Evidence | Result | Notes |
|---|---|---|---|
| Active roadmap and architecture wording says only member self-service personal-upstream mutation is refused in multi mode; administrator/operator/CLI provisioning and removal with `require_self_service: false` remains available | `plans/subsystems/public-production-roadmap.md:53-54`, `plans/subsystems/public-production-roadmap.md:84-86`, `plans/subsystems/public-production-roadmap.md:235-237`, `plans/subsystems/public-production-roadmap.md:304-307`, `plans/subsystems/public-production-roadmap.md:589-591`, `plans/subsystems/public-production-roadmap.md:1013-1020`, `architecture/deep-dive-on-prem-user-access.md:548-554` | pass | The overbroad refusal wording was corrected at every active current-state, target-architecture, cross-cutting, and completion-definition occurrence; historical M007/M008 closure text is unchanged. |
| Member self-service add/remove refuses before database or file writes with a typed secret-free error; admin HTTP and CLI add/remove with `require_self_service: false` succeed across nodes | `rust/tests/on_prem_identity.rs:389`, `rust/tests/multi_instance.rs:3015`, `rust/src/server/dashboard/admin.rs:1979`, `rust/src/server/dashboard/admin.rs:2009` | pass | `multi_mode_operator_upstream_http_and_cli_mutations_remain_available` and the on-prem identity tests verify the member refusal and operator provisioning paths without partial grant, binding, config, or `.env` state. |
| A deployment-wide task has one leader lease with a monotonic epoch/fence; the callback receives the epoch and every durable effect verifies task kind, holder, epoch, and unexpired lease atomically; stale callbacks commit nothing; node-local flush work is not leader-fenced | `rust/src/task_supervisor.rs:478`, `rust/src/task_supervisor.rs:487`, `rust/src/task_supervisor.rs:1881`, `rust/src/task_supervisor.rs:2262`, `rust/src/task_supervisor.rs:2367` | pass | `callback_receives_epoch_and_stale_effect_is_refused_atomically` and the fenced-effect unit tests cover live and stale epochs; no transaction or row lock spans provider, stream, or file I/O. |
| Two-node PostgreSQL lease loss during a global task callback fences the stale effect and lets the new leader commit once; fixture synchronization uses observable lease/barrier state and bounded timeouts | `rust/tests/multi_instance.rs:2371`, `rust/tests/multi_instance.rs:2827`, `rust/tests/multi_instance.rs:966`, `rust/tests/multi_instance.rs:1047`, `rust/tests/multi_instance.rs:1059` | pass | `leader_lease_loss_during_callback_fences_the_stale_effect` passed in the full ignored `multi_instance` run with 14 tests against disposable local PostgreSQL 17.12. |
| A live finalization supervisor owns a captured runtime handle and retains the command for finite and streaming drop paths without requiring a current runtime context; one pending count owns waiting/handoff/admission transitions; drain waits for the retained set | `rust/src/coordinator/finalization.rs:1173`, `rust/src/coordinator/finalization.rs:1306`, `rust/src/coordinator/finalization.rs:1364`, `rust/src/coordinator/finalization.rs:1452`, `rust/src/coordinator/finalization.rs:1491`, `rust/src/coordinator/finalization.rs:1602`, `rust/src/coordinator/finalization.rs:1676`, `rust/src/coordinator/finite.rs:2746`, `rust/src/coordinator/streaming/execution.rs:749` | pass | `finite_and_streaming_drop_handoffs_use_captured_runtime_without_current_context` and the capacity-wait/drain tests prove no live command is dropped or double-counted across handoff. |
| `FinalizationSupervisor::reconcile_once` performs observable bounded reconciliation of retained work or reports unsettled work truthfully; it never yields and reports an empty snapshot as convergence; startup `CrashReconciler` remains the durable reconciliation authority | `rust/src/coordinator/finalization.rs:1173`, `rust/src/coordinator/finalization.rs:1306`, `rust/tests/coordinator_finalization.rs:614`, `rust/tests/coordinator_finalization.rs:660`, `rust/tests/coordinator_finalization.rs:676` | pass | `reconcile_once_redrives_retained_work_before_reporting_an_empty_snapshot`, `reconcile_once_returns_a_truthful_empty_snapshot_when_no_work_is_retained`, and `unadmitted_finalization_survives_runtime_shutdown_for_crash_reconciliation` pass; `CrashReconciler` remains the startup owner. |
| Baseline-failing regression evidence for the epoch/fence, retained-handoff, one-counter, and `reconcile_once` defects | `plans/implementation/public-production/014-multi-instance-leadership-and-upstream-boundary-corrective.md:53-66`, `plans/implementation/public-production/014-multi-instance-leadership-and-upstream-boundary-corrective.md:83-116`, `rust/src/task_supervisor.rs:2262`, `rust/tests/coordinator_finalization.rs:431` | partial | The new epoch/handoff test API does not exist at baseline `6c6913b8`, so the added tests cannot compile there. The equivalent baseline reproduction is recorded from the baseline code behavior: pre/post-callback lease checks only, `Drop` `Handle::try_current()` fallback, separate pending atomics, and a yield-only `reconcile_once`. |
| M007/M008 closure records remain immutable; M008 stays conditionally closed on its Linux paced-stream reproduction and M009 stays blocked; no schema, migration, public route, config leaf, or settlement change | `plans/subsystems/public-production-roadmap.md:866-867`, `plans/closure/public-production/007-status.md:1`, `plans/closure/public-production/008-status.md:1` | pass | This closure records the correction without rewriting either historical closure; M008's condition is unchanged and M009 remains visibly blocked. |
| Focused, default/no-default strict Clippy, isolated serial workspace, selected PostgreSQL, tooling, release-document, and whitespace gates pass | Section 4 below; `rust/tests/multi_instance.rs:2371`, `rust/tests/coordinator_finalization.rs:431` | pass | Full default suite: 2,202 passed, 0 failed, 49 ignored across 137 binaries; full ignored `multi_instance` run: 14 passed, 0 failed against local PostgreSQL 17.12. |

## 3. Production implementation evidence

- `plans/subsystems/public-production-roadmap.md` and `architecture/deep-dive-on-prem-user-access.md` now state that multi mode refuses only member self-service personal-upstream mutation; administrator/operator/CLI provisioning and removal with `require_self_service: false` remains available. `rust/tests/on_prem_identity.rs` and `rust/tests/multi_instance.rs` verify the member pre-write refusal and the operator HTTP/CLI paths.
- `rust/src/task_supervisor.rs` carries the leader epoch/fence into `TaskTickContext` and global task callbacks. The atomic durable-effect helper verifies task kind, holder, epoch, and unexpired lease in the committing transaction; a stale epoch is refused and leaves no effect. Node-local flush work remains node/event identified and unfenced.
- `rust/src/coordinator/finalization.rs` now owns the captured runtime handle and retains commands for `WaitingRegistration`, `PendingFinalization`, and `PendingStreamFinalization` drops. One pending-registration count covers waiting, handoff, and admission transitions; finite and streaming handoff paths share the retained-work helper; capacity wait and drain observe the same retained set.
- `reconcile_once` redrives retained work and reports an honest snapshot; it no longer yields and reports an empty snapshot as convergence. Startup `CrashReconciler` remains the durable authority, and `unadmitted_finalization_survives_runtime_shutdown_for_crash_reconciliation` covers runtime shutdown followed by restart reconciliation.
- `rust/tests/multi_instance.rs` adds the two-node PostgreSQL lease-loss-during-callback witness and the operator HTTP/CLI provisioning boundary. `rust/tests/coordinator_finalization.rs` adds the no-current-context drop, retained-work reconciliation, and runtime-shutdown/restart tests.

## 4. Verification executed

### Commands run

```bash
cargo fmt --manifest-path rust/Cargo.toml --all -- --check
cargo clippy --manifest-path rust/Cargo.toml --workspace --all-targets -- -D warnings
cargo check --manifest-path rust/Cargo.toml --workspace --all-targets --no-default-features
cargo clippy --manifest-path rust/Cargo.toml --workspace --all-targets --no-default-features -- -D warnings
TMPH=$(mktemp -d /tmp/eggpool-full.XXXX)
XDG_STATE_HOME=$TMPH/state EGGPOOL_RUNTIME_DIR=$TMPH/runtime cargo test --manifest-path rust/Cargo.toml --workspace --all-targets -- --test-threads=1
uv run ruff format --check scripts/ tests/tooling/
uv run ruff check scripts/ tests/tooling/
uv run pyright scripts/
uv run pytest tests/tooling/ -q --tb=short --maxfail=1
uv run python scripts/validate_release_docs.py
git diff --check
```

The selected PostgreSQL run used a fresh disposable local PostgreSQL 17.12 database through `EGGPOOL_TEST_POSTGRES_URL`; the URL is omitted because it is environment-only:

```bash
EGGPOOL_TEST_POSTGRES_URL=<ephemeral-disposable-database> cargo test --manifest-path rust/Cargo.toml --test multi_instance -- --ignored --test-threads=1
```

Focused runs also included:

```bash
cargo test --manifest-path rust/Cargo.toml --lib task_supervisor::leader_fence_tests -- --test-threads=1
cargo test --manifest-path rust/Cargo.toml --test coordinator_finalization -- --test-threads=1
cargo test --manifest-path rust/Cargo.toml --test on_prem_identity -- --test-threads=1
cargo test --manifest-path rust/Cargo.toml --lib server::tests:: -- --test-threads=1
```

### Results

- Formatting, strict Clippy in both profiles, and the no-default check and Clippy: exit 0.
- Isolated serial workspace suite: 137 test binaries; 2,202 passed, 0 failed, 49 ignored. The ignored set includes 45 PostgreSQL-URL-gated tests and four intentional manual/subprocess tests; no M014 test was suppressed.
- Focused default runs: `task_supervisor::leader_fence_tests` 2 passed; `coordinator_finalization` 19 passed; `on_prem_identity` 7 passed; selected `server::tests::` 11 passed.
- Full ignored `multi_instance` run with disposable local PostgreSQL 17.12: 14 passed, 0 failed in 57.39 s, including `leader_lease_loss_during_callback_fences_the_stale_effect` and `multi_mode_operator_upstream_http_and_cli_mutations_remain_available`.
- Baseline evidence: the epoch/handoff and retained-command APIs are absent at baseline `6c6913b8`, so the new regression tests are not compilable there. The equivalent baseline reproduction is documented from the baseline code behavior rather than claimed as an executed baseline test; the new tests pass on the corrective tree and the two-node PostgreSQL witness passes.
- Tooling and docs: `ruff format --check` reported 125 files already formatted; `ruff check` passed; `pyright scripts/` reported 0 errors; `validate_release_docs.py` passed over 7 documents; the full tooling suite passed 638 tests with 1 skipped; the closure-citation guard covers this record after the planning update; `git diff --check` exited 0.
- Environment scope: PostgreSQL evidence is from the selected disposable local run only; no hosted-CI or representative-Linux hardware result is claimed.

## 5. Invariant review

- Active roadmap and architecture wording refuses only member self-service personal-upstream mutation in multi mode. Operator/admin/CLI provisioning and removal with `require_self_service: false` remain available; refusal leaves no partial grant, binding, config file, or `.env` write and returns a typed secret-free error. Single mode keeps its existing behavior.
- Personal-upstream secrets remain operator-process files; no secret is copied into the database, logs, diagnostics, or a plan/closure record. Operator provisioning is not disabled or hidden to simplify the wording.
- A deployment-wide task has one leader lease with a monotonic epoch/fence. The epoch rides in the callback execution context, and every durable task effect verifies task kind, holder, epoch, and unexpired lease atomically in the transaction that commits the effect. A stale callback cannot commit after lease loss or reassignment. Node-local flush work carries node/event identity and does not take a leader fence.
- No database transaction, row lock, or pooled connection is held across provider, stream, or file I/O. Post-callback lease verification remains diagnostic, never the correctness claim.
- Finalization registration is owned by one holder until admitted, refused, or durably left for startup reconciliation. A live supervisor captures its runtime handle, retains the command, and re-drives it without a current runtime context; a live command is not described as lost. `waiting_registrations` is one consistent count across waiting, handoff, and admission transitions; drain and snapshots never observe a retained registration as zero or double-counted.
- `reconcile_once` either performs bounded reconciliation of retained work or returns an honest unsettled result; it never yields and reports an empty snapshot as successful convergence. `CrashReconciler` remains the durable startup reconciliation authority.
- M007 and M008 closure records are unchanged; M008 stays conditionally closed on its Linux paced-stream reproduction and M009 stays blocked. No schema, migration, configuration leaf, public route, dependency, runtime/transport ceiling, or settlement behavior changed. Strict Clippy remains `-D warnings`; all Rust tests run serially with `--test-threads=1` and synchronize on observable fixtures, never fixed sleeps or yield-count loops.

## 6. Failure and recovery review

- Member self-service refusal is evaluated before validation, database work, or file writes; a refusal leaves no partial grant, binding, config file, or `.env` write. Operator/admin/CLI provisioning is not refused; a failed operator write keeps its existing rollback and error behavior.
- A leader callback with a missing, expired, or superseded epoch commits no durable effect and returns lease-lost. Lease acquisition and expiry use database time; there is no local-clock fallback. Node crash releases or expires the lease, and a new epoch fences every later old-node effect.
- No transaction or row lock spans provider, stream, or file I/O. Cancellation after I/O and before commit rolls back; cancellation after commit retains the idempotent effect and writes no duplicate. A later fenced effect re-checks the epoch and fails closed.
- A dropped registration with a live supervisor transfers to retained supervisor work and is re-driven; it is not lost and does not release its claim early. Drain waits on the one pending count. If the supervisor runtime is gone, the durable attempt remains for startup `CrashReconciler`; no live retry is promised after runtime shutdown.
- Finalization capacity contention uses observable admission/queue state and bounded timeouts. `reconcile_once` never reports zero retained work before retained work is admitted or refused. Startup reconciliation keeps its bounded re-guarded updates and idempotence.
- No fixed sleep or yield-count loop establishes a result; tests synchronize on lease rows, barriers, channel state, or durable fixture state.

## 7. Migration and compatibility review

This milestone claims no schema change, migration, checksum, configuration leaf, public route, request/response shape, status code, or settlement behavior change. The leader epoch already exists in the coordination lease rows; M014 carries it into callback execution and fenced durable-effect verification without adding a table, column, index, or coordination service.

Single mode keeps its in-memory leader/task/finalization behavior and node-local config/file mutation. Multi mode keeps operator/admin/CLI provisioning available and refuses only member self-service mutation. Node-local flush work remains node/event identified. M008's conditional closure and M009's blocked state are unchanged. Active roadmap and architecture wording is corrected; historical closure records are not rewritten.

## 8. Security review

- Multi-mode member self-service refusal is enforced before database/file effects and returns a typed secret-free error; no partial grant, binding, config file, `.env` write, or secret appears.
- Operator/admin/CLI provisioning with `require_self_service: false` remains available; the milestone does not widen member privileges or bypass administrator fences or CSRF checks.
- Personal-upstream secrets remain operator-process files. No secret is copied into the database, logs, diagnostics, or this record. Leader epoch/fence data and task kind/holder checks are non-secret coordination facts.
- The stale-callback fence prevents a node that lost leadership from committing a durable effect; lease expiry uses database time and fails closed. No public route, response field, prompt, raw body, or credential boundary changed.
- Tests use synthetic fixtures and disposable local PostgreSQL; no secret or connection URL enters a plan, log, closure record, or diagnostic.

## 9. Documentation and operations

- `plans/subsystems/public-production-roadmap.md` corrects the active personal-upstream refusal wording at the current-state, target-architecture, cross-cutting, and completion-definition lines and marks M014 implemented and closed through this record.
- `architecture/deep-dive-on-prem-user-access.md` states that multi mode refuses only member self-service mutation and that administrator/operator/CLI provisioning/removal with `require_self_service: false` remains available.
- `rust/src/task_supervisor.rs` and `rust/src/coordinator/finalization.rs` module documentation describes epoch-fenced effects, the captured runtime handle, one retained handoff, and truthful `reconcile_once` behavior; no post-callback safety or fake yield reconciliation is claimed.
- `plans/registry.md` records M014 implemented and closed through this record. M007 and M008 closure records remain immutable; M008's conditional Linux reproduction and M009's blocked qualification remain visible.
- Operators run the selected PostgreSQL witness with a disposable database and `EGGPOOL_TEST_POSTGRES_URL`; a missing URL fails rather than skips. Hosted-CI and representative-hardware results remain separately scoped.

## 10. Unresolved findings

| Severity | Finding | Impact | Required action |
|---|---|---|---|
| low | The new epoch/handoff tests cannot compile against baseline `6c6913b8` because the epoch and supervisor-owned handoff APIs are absent there; the baseline defect is reproduced by documented equivalent baseline behavior rather than an executed failing test. | A reviewer cannot rerun the exact new test binary on the baseline commit; the baseline code path is recorded by inspection. | Keep the equivalent baseline reproduction in this record and the regression tests on the corrective tree; add an executable baseline reproduction only if a future isolated fixture supplies the older API surface. |
| low | The hosted GitHub Actions workflow was not executed in this local session; PostgreSQL evidence comes from disposable local PostgreSQL 17.12. | A hosted-runner-specific failure in the two-node witness or workflow wiring would not be observed locally. | Run the workflow on a hosted PostgreSQL runner when available; the local multi-instance run remains the evidence for this closure. |

No critical, high, or medium finding is open. M008's Linux paced-stream condition remains a condition of its own historical closure, not an unresolved finding of M014.

## 11. Roadmap disposition

Milestone closed. M008 remains conditionally closed on its named Linux paced-stream reproduction, public-production M009 remains blocked on representative Linux hardware and PostgreSQL service evidence, and public-production M017 remains blocked on `routing-policy-capacity` M003 closure. M015 and M016 retain their own scopes.

## 12. Registry updates

Applied in the same commit as this record:

- `plans/implementation/public-production/014-multi-instance-leadership-and-upstream-boundary-corrective.md` status `ready` → `implemented`.
- `plans/subsystems/public-production-roadmap.md` section 12 row `public-production M014` status `closed` with this record linked.
- `plans/registry.md` Public production active row, dependency-ready row, and recently-closed table record M014 implemented and closed through `plans/closure/public-production/014-status.md`.
- `tests/tooling/test_closure_record_citations.py` includes this record so the shape, citation, vocabulary, unresolved-finding, and open-corrective-plan checks cover it.
