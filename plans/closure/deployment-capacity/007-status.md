# Deployment Capacity Milestone 007 — Closure Status

Status: closed

Source implementation plan:

- `plans/implementation/deployment-capacity/007-closure-evidence-and-roadmap-reconciliation.md`

Source subsystem roadmap:

- `plans/subsystems/deployment-capacity-roadmap.md#milestone-7--closure-evidence-and-roadmap-reconciliation-corrective`

Repository baseline reviewed: `163ed77a` on branch
`feat/routing-exposure-provider-family-correction`. The plan's stated baseline
is `e7cd7f05`; `163ed77a` added the plan itself and its registry rows and
changed no runtime code.

Implementation commits or pull requests:

- `c57bd140` — the commit that carries this record: the implementation plan's
  status change, the four corrected closure records, the roadmap row and its
  resolutions block, the registry rows, and the new tests. It changes no
  runtime behavior.

## 1. Executive finding

Milestone 007 is closed. The four closed milestones' records now state exactly
what their evidence shows, and the roadmap states the design those milestones
shipped. Six corrections were made to the records and the roadmap, and one
durable guard was added so the retention index assertion can no longer pass
against a copy of the statement instead of the statement itself.

No production behavior changed. No default, timeout, pool size, admission
decision, response status, retention window, or stored row moved. The only
production-adjacent edit is a crate-private statement seam in
`rust/src/db/connection.rs`: the request-retirement predicate and its ordering
became named constants that `cleanup_retention` and a unit test both read. The
SQL text is byte-identical, and the per-batch transaction boundary and the
stop conditions are untouched.

Two matrix cells that were marked `pass` on thinner evidence than their
wording claimed now rest on evidence that matches their wording. The M002
denial cell names the five refusal paths and the status and body each one
returns. The M003 never-delete cell states the guarantee the code provides,
and a pending request that holds an active reservation proves it.

The roadmap's own design sentences are corrected. The four statements the
closures replaced are gone, and one `Implementation resolutions (M001–M004)`
block names what each milestone shipped. A tooling guard fails if the block
disappears, if a resolution is dropped, or if a superseded statement returns.

## 2. Requirement-to-evidence matrix

| Requirement | Evidence | Result | Notes |
|---|---|---|---|
| The M002 denial cell names every refusal path the milestone enumerated, with the status and body each path returns | `rust/tests/fused_admission_read.rs` | pass | Five paths, five named assertions, and no production change: a revoked credential, a credential without the `inference` scope, an auth-epoch change between the verification and the publication, an exceeded user budget, and a member without a profile. The matrix is in section 13 of this record. |
| The M003 never-delete cell states the guarantee the code provides | `rust/tests/runtime_lifecycle_r008.rs` | pass | The cell now reads "a pending request and the active reservation it holds survive a tick; a terminal request and its settled reservation may be retired together; a consumed registration row is never selected", and both halves are proved. |
| The M002 acquisition sentence and the three registry summaries name the optional funding read | `plans/closure/deployment-capacity/002-status.md` and `plans/registry.md` | pass | The wording is "two gate acquisitions before publication instead of the four always-on reads plus the optional funding read", in the record's executive finding, in the deployment-capacity subsystem row, in the M002 plan row, and in the M002 closed-milestone row. |
| The M001 and M002 ignored counts agree with the recorded run and with M003 and M004 | `plans/closure/deployment-capacity/001-status.md` and `002-status.md` | pass | Both records now report two ignored tests and name them, as M003 and M004 already did. |
| The M004 command list names the runtime-package-boundary validator it reports | `plans/closure/deployment-capacity/004-status.md` | pass | `uv run python scripts/validate_runtime_package_boundary.py` is in the command list, beside the release-document validator it already named. |
| The retention index guard reads the shipped statement | `rust/src/db/connection.rs` | pass | The predicate and the ordering are crate-private constants that `cleanup_retention` and the unit test both read; the hand-written copy in the integration target is gone. |
| The roadmap states the design the four closed milestones shipped | `plans/subsystems/deployment-capacity-roadmap.md` | pass | The five-read hot path, the `declared` field, the deployment-profile refusal variant, the overflow-vocabulary dependency, and the fused-read access-state placement are corrected, and the resolutions block names what each milestone shipped. |
| The resolutions block cannot silently disappear | `tests/tooling/test_deployment_capacity_resolutions.py` | pass | The guard fails when the block is removed, when one resolution's marker is removed, and when a superseded statement is restored. |
| No production behavior changed | `rust/src/db/connection.rs` | pass | The statement text is byte-identical; the change is a named constant and a shared builder. No default, timeout, pool size, admission decision, response status, retention window, or stored row moved. |
| The four closure dispositions stay `closed` and no finding became critical or high | `plans/closure/deployment-capacity/001-status.md` through `004-status.md` | pass | The corrections are factual. Every closure record still reads `Status: closed`, and every unresolved-findings table still carries low findings only. |

## 3. Production implementation evidence

- The statement seam: `rust/src/db/connection.rs` declares
  `REQUEST_RETIREMENT_TABLE`, `REQUEST_RETIREMENT_ID_COLUMN`,
  `REQUEST_RETIREMENT_ORDER`, and `REQUEST_RETIREMENT_PREDICATE` as
  crate-private constants, and one shared `delete_old_ordered_sql` builder
  holds the `DELETE FROM` template that both `delete_old_ordered` and the
  guard read. The predicate constant reproduces the shipped multi-line
  literal byte for byte, including the newline and the indentation, so the
  SQL text is unchanged.
- The shipped-statement guard: the `retention_statement_tests` module in the
  same file prepares `EXPLAIN QUERY PLAN` from those constants against a
  migrated database and asserts the plan names `idx_requests_started`, and a
  second test asserts a zero target retires nothing.
- The per-denial matrix: `rust/tests/fused_admission_read.rs` drives five
  refusal paths through the real router and asserts the status and the body
  each owning handler already returns. The revoked-credential path reuses the
  existing revocation helper, the scope path narrows the credential's own
  scope column, the epoch path installs a test-local SQLite trigger that
  advances the member's `auth_epoch` when the verification stamps its
  last-used mark, the budget path sets a request ceiling the day's usage
  already exceeds, and the missing-policy path removes the member's profile
  assignment. No production path was widened to make a path reachable.
- The active-reservation case: `rust/tests/runtime_lifecycle_r008.rs` seeds a
  pending request that holds an active reservation and asserts that both rows
  survive a tick. The terminal case stays as the retired-together case, and
  the hand-written query-plan copy is removed from that target.
- The record corrections: the four closure records and the three registry
  summaries carry the corrected cells and counts.
- The roadmap block and its guard: the
  `Implementation resolutions (M001–M004)` block names the M001 refusal
  vocabulary and declaration field, the M002 access-state split, the M003
  batch limit, ordering, and never-delete guarantee, and the M004 interface
  discharge and rate-ceiling move; `tests/tooling/test_deployment_capacity_resolutions.py`
  keeps it.

## 4. Verification executed

### Commands run

```bash
cargo fmt --manifest-path rust/Cargo.toml --all -- --check
cargo clippy --manifest-path rust/Cargo.toml --workspace --all-targets -- -D warnings
cargo test --manifest-path rust/Cargo.toml --test fused_admission_read -- --test-threads=1
cargo test --manifest-path rust/Cargo.toml --test runtime_lifecycle_r008 -- --test-threads=1
cargo test --manifest-path rust/Cargo.toml --lib db:: -- --test-threads=1
cargo test --manifest-path rust/Cargo.toml --workspace --all-targets --no-fail-fast -- --test-threads=1
cargo check --manifest-path rust/Cargo.toml --workspace --all-targets --no-default-features
cargo clippy --manifest-path rust/Cargo.toml --workspace --all-targets --no-default-features -- -D warnings
uv run ruff format --check scripts/ tests/tooling/
uv run ruff check scripts/ tests/tooling/
uv run pyright scripts/
uv run pytest tests/tooling/ -q --tb=short --maxfail=1
uv run python scripts/validate_release_docs.py
uv run python scripts/validate_runtime_package_boundary.py
git diff --check
```

### Results

The workspace run exited 0 over this milestone’s own change set. Its 127
test binaries reported `test result: ok`; the whole workspace reported 1,986
passed with 0 failed and 2 ignored. The two ignored tests are pre-existing,
environment-gated qualifications — a manual file-backed dashboard
time-to-first-token query-plan and gate-contention run, and a live Ollama
embedding run — and neither is in this milestone’s scope. No target
reported a failure, a panic, or an error, and the run used `--no-fail-fast`
so one target’s failure could not hide another’s.

The focused targets were run separately as well. `fused_admission_read`
passed 10 tests with 0 failed, including the five per-denial outcome
equivalence cases this milestone added. `runtime_lifecycle_r008` passed 10
tests with 0 failed, including the pending-request-with-active-reservation
case. The library’s `db::` group passed 20 tests with 0 failed, including
the two shipped-statement retention guards in
`rust/src/db/connection.rs::retention_statement_tests`; the whole library
passed 569 tests with 0 failed.

Strict Clippy reported no finding on the default feature set and on the
`--no-default-features` set, the `--no-default-features` check compiled clean,
and `cargo fmt --check` was clean.

The tooling suite passed 541 tests with 2 skipped. Ruff reported no error and
113 files already formatted, Pyright reported 0 errors over `scripts/`, the
release-document validator reported `status: pass` over seven documents, the
runtime-package-boundary validator reported `status: pass`, and the
whitespace check was clean.

### What was not verified

No refusal path outside the five enumerated ones was exercised. The matrix
covers the paths the milestone names, and the remaining surface is a refusal
whose handler did not change; the milestone changed no refusal path, and the
consumers keep their own error mapping and their own response shapes.

No retention rate was measured and no throughput figure is claimed. The
corrective adds no work to the request path and no work to the tick.

The startup notice for an inherited capacity posture was not captured from a
running `serve` invocation. That is M001's own unresolved finding and this
corrective does not change it.

## 5. Invariant review

- No decision changed. The only production-adjacent edit names a statement the
  tick already ran.
- The SQL text is unchanged. The predicate constant reproduces the shipped
  multi-line literal byte for byte, including its newline and its
  indentation.
- No closed milestone is reopened. The four dispositions stay `closed`, and no
  finding became critical or high.
- A corrected cell is `pass` only where the cited evidence supports the whole
  restated statement. The two cells that had to be restated were restated, and
  the rest of the matrices were left alone.
- The roadmap resolutions describe the shipped code. They authorize no new
  design, and the guard keeps them from being dropped.
- The concurrency authorities are untouched. The single SQLite gate, the
  streaming bridge, the `current_thread` runtime, and the routing selection
  lock are unchanged, and ADR-0013 decision 7 is preserved.
- No second refusal vocabulary, no second limiter, and no concurrency
  authority change.

## 6. Failure and recovery review

- The corrective adds no runtime path, no task, no state, and no failure mode.
- The statement seam cannot change what the tick does. The constants are read
  by the same call that read the literal, and the unit test asserts the
  statement's plan rather than its execution.
- A denial path that could not be constructed from the existing fixtures was
  to be reported with its cell left `partial` and no production surface
  widened. All five paths were constructible, so no cell is `partial`.
- The tests run serially (`--test-threads=1`).

## 7. Migration and compatibility review

No migration, no schema change, no configuration leaf, no protocol change, and
no stored state. The closure-record edits are factual corrections and keep the
`closed` disposition. The roadmap resolutions are documentation and do not
change a milestone disposition. The `db` constants are crate-private and are
not a public compatibility surface. The registry and roadmap status rows are
the only control-surface changes.

The operator-visible surface is unchanged: no `eggpool check-config` line, no
startup notice, no response body, and no status code differs from the
baseline. The evidence for that is the per-denial matrix, which asserts the
exact body each refusal returns.

## 8. Security review

- Authentication and authorization are untouched. The corrective adds no route,
  no principal, and no credential.
- Secret handling is unchanged. The new trigger is a test-local SQLite
  trigger over `users.auth_epoch`, and it carries no secret.
- The per-denial matrix asserts the bodies the owning handlers already return,
  so a refusal that started leaking a detail would fail the matrix.
- Denial of service: the corrective removes work from the review, not from the
  request path. The tick's work is unchanged.
- Audit behavior is unchanged. No audit event was added or removed.

## 9. Documentation and operations

- The four closure records named in the matrix carry the corrected cells, the
  corrected counts, and the corrected command list.
- `plans/subsystems/deployment-capacity-roadmap.md` carries the
  `Implementation resolutions (M001–M004)` block and the corrected design
  sentences.
- `plans/registry.md` carries the three corrected M002 summaries, the M007
  rows, and the closed-milestone row.
- `CHANGELOG.md` is not touched: this milestone changes no operator-visible
  behavior.
- Guards: `tests/tooling/test_deployment_capacity_resolutions.py` keeps the
  resolutions block and the absence of the superseded statements.

## 10. Unresolved findings

| Severity | Finding | Impact | Required action |
|---|---|---|---|
| low | No refusal path outside the five enumerated ones was exercised | The matrix covers the paths the milestone names; the rest of the refusal surface runs through handlers that did not change | None required; a path that changed its status or its body would fail the matrix |
| low | The retention index guard asserts the statement's query plan, not its result | The plan names the index, which is the property the milestone claimed; the tick's behavior is proved by the existing retention targets | None required |

No critical, high, or medium finding is open.

## 11. Roadmap disposition

Milestone 007 is closed, and the next dependency may proceed. The milestone's
exit conditions are met: every corrected cell is supported by a cited test or
a cited code path, the roadmap's resolutions name the shipped design, no
production behavior moved, and the full serial matrix passes.

Milestone 005 depends on its own accepted decision, which this milestone
neither accepts nor implements; Milestone 006 stays blocked on
`public-deployment` M008.

## 12. Registry updates

The registry and the source roadmap are updated in the same commit as this
record: `plans/registry.md` moves the M007 plan row from `ready` to
`implemented`, adds a closed-milestone row pointing at
`plans/closure/deployment-capacity/007-status.md`, and names the milestone in
the deployment-capacity subsystem row;
`plans/subsystems/deployment-capacity-roadmap.md` moves row 7 from `ready` to
`closed` and fills in the closure-record path; and
`plans/implementation/deployment-capacity/007-closure-evidence-and-roadmap-reconciliation.md`
moves its status from `ready` to `implemented`.

## 13. The per-denial matrix

| Path | Status | Body | Test |
|---|---|---|---|
| A revoked personal credential | 401 | `{"detail":"Invalid or missing personal API credential"}` | `a_revoked_credential_keeps_its_own_status_and_body` |
| A credential without the `inference` scope | 403 | `{"detail":{"code":"required_scope_missing"}}` | `a_credential_without_the_inference_scope_keeps_its_own_status_and_body` |
| An auth-epoch change between the credential verification and the publication | 401 | `{"error":{"message":"Authentication changed","type":"upstream_error"}}` | `an_auth_epoch_change_before_publication_keeps_its_own_status_and_body` |
| An exceeded user budget | 429 | `{"error":{"message":"User budget limit reached","type":"upstream_error","code":"budget_exceeded"}}` | `an_exceeded_user_budget_keeps_its_own_status_and_body` |
| A member without a policy profile | 403 | `{"error":{"message":"Model is not authorized","type":"upstream_error"}}` | `a_member_without_a_policy_profile_keeps_its_own_status_and_body` |

Each path is driven through the real router in
`rust/tests/fused_admission_read.rs`, and each assertion states the status and
the body the owning handler already returns. No production surface was
widened to make a path reachable: the revocation uses the existing
administrative helper, the scope refusal narrows the credential's own scope
column, the epoch mismatch is produced by a test-local SQLite trigger that
advances `users.auth_epoch` when the verification stamps its last-used mark,
the budget refusal is a request ceiling the day's recorded usage already
exceeds, and the missing policy is a member whose profile assignment is
removed.
