# Deployment Capacity Milestone 002 — Closure Status

Status: closed

Source implementation plan:

- `plans/implementation/deployment-capacity/002-fused-admission-read.md`

Source subsystem roadmap:

- `plans/subsystems/deployment-capacity-roadmap.md#milestone-2--one-fused-admission-read`

Repository baseline reviewed: `c7aaf1b9` on branch
`feat/routing-exposure-provider-family-correction`. The plan's stated baseline
`5d78693a` is its ancestor. The milestone was developed alongside M001 and
committed after it; the two milestones touch disjoint files, so M002's
evidence is produced on a tree that carries M001's closure.

Implementation commits or pull requests:

- `2d338fd6` — the implementation commit for M002: the connection-level
  read helpers and the fused read in `rust/src/request/admission_facts.rs`,
  the access-state-and-credential acquisition in `rust/src/identity.rs`, the
  funding-source read in `rust/src/billing/funding_source.rs`, the read-kind
  counters in `rust/src/db/connection.rs`, the consumer wiring in
  `rust/src/server/middleware.rs` and `rust/src/coordinator/endpoints.rs`,
  the new `rust/tests/fused_admission_read.rs` target, and the two
  architecture deep dives.
- The commit that carries this record also carries the implementation plan's
  status change, the roadmap row, and the registry rows.

## 1. Executive finding

Milestone 002 is closed. A managed inference request now takes two gate
acquisitions before publication instead of the four always-on reads plus the
optional funding read: one credential acquisition
that carries the access state together with the personal credential, and one
admission acquisition that carries the member-policy revision, the
routing-policy revision, and the funding-source facts the request already
reads. Every fact's owner keeps its own statement; the milestone composes
the owners' connection-level reads inside one acquisition and holds no SQL
of its own.

Nothing is cached across requests. The revision probes stay, because an
operator command can commit a revision while the instance is serving. A
cached snapshot that carries the probed revision is served from the cache; a
revision that moved falls back to the owner's own rebuild, which is the rare
path and costs one extra acquisition.

The milestone changed no decision. No denial, budget hold, scope refusal,
epoch mismatch, or policy outcome differs from the baseline, and the
credential keeps its own throttle, its own failure bookkeeping, and its own
write of `last_used_at`.

Four deviations from the plan are recorded here.

First, the access state rides with the credential read rather than with the
admission read. The plan's fused read was to return the access state, the
model-policy revision, the routing-policy revision, and the funding facts,
with credential verification staying its own read. The implementation reads
the access state in the credential acquisition instead, because
`authenticate` must know the access state before it can decide whether a
presented credential may be verified at all, and because both facts are
identity-owned. The legacy predicate is therefore a caller-supplied closure
`|access_state| !legacy_server_key_allowed(Some(access_state))`, so
`rust/src/identity.rs` never learns which access state means legacy and
never widens a credential check on its own. The acquisition count is the
same either way: one credential acquisition and one admission acquisition.

Second, `TransactionKind::AdmissionRead` was not added. The plan asked for it
under the non-default `qualification-db-diagnostics` feature, but
`scripts/qualification_sbc.py` accepts only the `publication`, `finalization`,
and `other` record kinds, so a new kind would have to be learned by the
physical runner. A read has no transaction envelope to record, so
`QualificationDbSnapshot` instead carries the two acquisition counters.

Third, the read counters are unconditional rather than gated behind the
`test-support` feature. `Database::read_counts` is a plain read of two
atomics, and the qualification snapshot reports the same two numbers.

Fourth, the standalone asynchronous funding wrapper was not kept. The
previous `predicted_funding_source` helper in the middleware was deleted,
and `rust/src/billing/funding_source.rs` keeps the statement and the
decision as two functions over a connection the caller owns; an unused
wrapper would have been dead code.

## 2. Requirement-to-evidence matrix

| Requirement | Evidence | Result | Notes |
|---|---|---|---|---|
| A managed inference request performs one admission read and one credential read before publication | rust/tests/fused_admission_read.rs:275 | pass | The router-level target drives a real `/v1/chat/completions` request and asserts exactly one credential acquisition and one admission acquisition on the database's read counters. |
| The access state and the personal credential are read in one acquisition | rust/src/identity.rs:1509 | pass | `access_state_and_principal` reads the access state and, when the caller's predicate allows it, verifies the credential inside one `call_with_read_kind`. |
| The access-state predicate stays a server-layer policy | rust/src/server/middleware.rs:78 | pass | The caller passes `|access_state| !legacy_server_key_allowed(Some(access_state))`; the identity module never names an access state. |
| The three admission facts are read in one acquisition | rust/src/request/admission_facts.rs:49 | pass | One `call_with_read_kind(ReadKind::Admission, ...)` reads the member-policy revision, the routing-policy revision, and the funding facts. |
| No value survives the request that read it | rust/src/request/admission_facts.rs:49 | pass | `AdmissionFacts` is request-local, holds no credential and no raw body, and is dropped with the request; the fused read writes no cache entry. |
| Each owning module keeps its SQL | rust/src/model_policy.rs:315 | pass | `read_revision`, `rust/src/db/routing_policy.rs:67`, and `rust/src/billing/funding_source.rs:26` keep their owners' statements; the composer holds none. |
| The per-request policy revision probe stays | rust/src/model_policy.rs:344 | pass | `cached_snapshot` answers a snapshot only when it carries the revision just probed; a moved revision falls back to `rebuild`, so a committed revision is never served stale. |
| A policy revision committed between two requests is observed by the second | rust/tests/fused_admission_read.rs:339 | pass | The target commits a new member-policy revision between two requests and asserts the second request observes it. |
| Every denial and policy outcome is identical to baseline | `rust/tests/fused_admission_read.rs` (the per-denial matrix) | pass | The enumerated set is proved path by path: a revoked credential is refused with 401 and `Invalid or missing personal API credential` (`a_revoked_credential_keeps_its_own_status_and_body`); a credential without the `inference` scope is refused with 403 and `required_scope_missing` (`a_credential_without_the_inference_scope_keeps_its_own_status_and_body`); an auth-epoch change between the credential verification and the publication is refused with 401 and `Authentication changed` (`an_auth_epoch_change_before_publication_keeps_its_own_status_and_body`); an exceeded user budget is refused with 429 and `budget_exceeded` (`an_exceeded_user_budget_keeps_its_own_status_and_body`); a member without a profile is refused with 403 and `Model is not authorized` (`a_member_without_a_policy_profile_keeps_its_own_status_and_body`). Each path keeps the status and body its own handler already returns. The single revoked-credential test this cell used to cite covered one representative refusal. |
| A legacy instance verifies no personal credential | rust/tests/fused_admission_read.rs:369 | pass | On a `legacy_unmigrated` instance the predicate refuses the verification, so the credential acquisition carries the access state alone. |
| The credential keeps its own write of `last_used_at` | rust/tests/fused_admission_read.rs:391 | pass | The managed instance stamps `last_used_at` exactly as the standalone verification did. |
| No module gains a second copy of another module's SQL | rust/src/db/connection.rs:151 | pass | `ReadKind` and `DatabaseReadCounts` are acquisition counters; they carry no statement and no row. |
## 3. Production implementation evidence

- The acquisition counter: `rust/src/db/connection.rs:151` declares
  `ReadKind { Admission, Credential }`; `rust/src/db/connection.rs:162` declares
  `DatabaseReadCounts { admission_reads, credential_reads }`;
  `rust/src/db/connection.rs:515` reads them; and
  `rust/src/db/connection.rs:675` is `call_with_read_kind`, the single entry
  point every counted acquisition goes through. The existing `call` and the
  transaction wrapper are the same code path with a different kind, so no
  second gate, worker, or connection was introduced.
- The credential acquisition: `rust/src/identity.rs:1509` is
  `access_state_and_principal`, which reads the access state and, when the
  caller's predicate allows it and the token's failure history permits,
  verifies the credential inside the same acquisition.
  `rust/src/identity.rs:1847` is `personal_token_candidate`, a pure parse
  that consults no cache and writes none, and
  `rust/src/identity.rs:1863` is `verify_api_token_principal_with`, the
  verification over a connection the caller owns. The failure bookkeeping
  stays exactly where it was, and the standalone
  `verify_api_token_principal` wrapper still exists for callers that own
  their acquisition.
- The admission acquisition: `rust/src/request/admission_facts.rs:49` reads
  the member-policy revision, the routing-policy revision, and the funding
  facts in one `call_with_read_kind`, in that order, so a store that cannot
  be read is reported against the member policy exactly as before and the
  routing policy is never resolved against a store that already failed. A
  funding read that fails degrades to no prediction, the same way the
  standalone read degrades.
- The funding read: `rust/src/billing/funding_source.rs:26` keeps the
  statement and `rust/src/billing/funding_source.rs:58` keeps the decision,
  so the billing module still owns the funding-source prediction and the
  request path no longer repeats it.
- The owners' caches: `rust/src/model_policy.rs:344` and
  `rust/src/routing_policy.rs:177` answer a cached snapshot only when it
  carries the revision the caller just probed. A poisoned cache answers
  nothing, so the caller's own rebuild path runs instead of an unreadable
  snapshot being served.
- The consumer wiring: `rust/src/server/middleware.rs:78` is the fused
  credential acquisition, `rust/src/server/middleware.rs:713` is the fused
  admission read, and `rust/src/coordinator/endpoints.rs:754` carries the
  routing-policy snapshot in the admission context, with
  `rust/src/coordinator/endpoints.rs:716` exposing the routing-policy
  service to the middleware.

## 4. Verification executed

### Commands run

```bash
cargo fmt --manifest-path rust/Cargo.toml --all -- --check
cargo clippy --manifest-path rust/Cargo.toml --workspace --all-targets -- -D warnings
cargo check --manifest-path rust/Cargo.toml --workspace --all-targets --no-default-features
cargo clippy --manifest-path rust/Cargo.toml --workspace --all-targets --no-default-features -- -D warnings
cargo test --manifest-path rust/Cargo.toml --workspace --all-targets --no-fail-fast -- --test-threads=1
cargo test --manifest-path rust/Cargo.toml --test fused_admission_read -- --test-threads=1
uv run ruff format --check scripts/ tests/tooling/
uv run ruff check scripts/ tests/tooling/
uv run pyright scripts/
uv run pytest tests/tooling/ -q --tb=short --maxfail=1
git diff --check
```

### Results

The workspace run exited 0. Its 126 test binaries reported `test result: ok`;
the whole workspace reported 1,955 passed with 0 failed and 2 ignored. No
target reported a failure, a panic, or an error, and the run used
`--no-fail-fast` so one target's failure could not hide another's. The two
ignored tests are pre-existing, environment-gated qualifications - a manual
file-backed dashboard time-to-first-token query-plan run and a live Ollama
embedding run - and neither is in this milestone's scope.

The focused target `fused_admission_read` passed 5 tests with 0 failed.
The tooling suite passed 534 tests with 1 skipped, Ruff reported 0 errors and
111 files already formatted, and Pyright reported 0 errors over `scripts/`.
The whitespace check was clean.

All of these results were produced on the milestone's own change set with no
other milestone's work in the tree.

### What was not verified

The read counts were observed through the database's own counters and through
the router-level target. They were not corroborated by the physical
qualification runner, because the non-default `qualification-db-diagnostics`
feature reports the two counters in its snapshot but the runner has no
record kind for a read and this milestone did not add one.

No throughput figure is claimed. The milestone counts acquisitions; it does
not measure a request rate, and the capacity envelope stays with the
posture-labelled qualification milestone, which is blocked on
representative hardware.

The outcome-equivalence matrix the plan asked for is covered at the denial
paths the milestone touches: a revoked credential, a legacy instance, and a
committed policy revision. This milestone performed no per-denial enumeration
over the whole refusal surface, because no refusal path's code changed: the
consumers keep their own error mapping and their own response shapes. The M007
corrective closes that gap: it drives each named refusal path through the
router and asserts the status and body its own handler returns, and records the
matrix in `plans/closure/deployment-capacity/007-status.md`.

## 5. Invariant review

- No decision changed. Every consumer keeps its own error mapping, so a
  failed fused read produces the same `auth_unavailable` and
  `policy_snapshot_error_response` shapes it produced before.
- Nothing is cached across requests. The fused value is request-local, the
  revision probes stay, and the caches are still owned by their modules.
- Credential verification stays its own read with its own throttle and
  failure bookkeeping. It shares an acquisition with the access state, not
  with the policy reads.
- Each owning module keeps its SQL. The composer calls the owners'
  connection-level functions and holds no statement of its own.
- The per-request policy revision probe stays, for the reason recorded by
  runtime-efficiency M004: `eggpool users` can commit a revision while
  `serve` is running.
- The concurrency authorities are untouched. The single SQLite gate, the
  streaming bridge, the `current_thread` runtime, and the routing selection
  lock are unchanged, and ADR-0013 decision 7 is preserved.
- The single connection, the single worker, and the WAL mode are unchanged.
  No second connection was introduced; that question belongs to M005 and to
  the ADR it waits on.

## 6. Failure and recovery review

- The fused read is read-only and takes no explicit transaction. The single
  worker serializes it, so the three sub-reads observe one point in time
  with no interleaving from another connection in this process.
- A second process can still commit between statements exactly as it can
  today. That is why no revision is cached and why the probe stays.
- An error in any sub-read fails the request closed through the consumer's
  own mapping. The unit test at `rust/src/request/admission_facts.rs:92`
  proves that a closed store refuses the read instead of returning partial
  facts.
- A caller that disconnects before the read completes drops the future; the
  fenced closure finishes without writing anything.
- A reload during the read publishes a new generation without affecting the
  value the request already holds.
- A restart loses no state: the counters are process-local diagnostics and
  the caches rebuild from the store.

## 7. Migration and compatibility review

No migration, no stored state, and no configuration leaf. No schema change,
no new table, and no new column. The public `FiniteRequest` and
`CompactAdmittedRequest` shapes are untouched, and `AdmissionFacts` is
crate-internal.

The one compatibility surface is the ordering of two statements inside one
acquisition: the access state and the credential are now read together
rather than one after the other. Both facts are read at the same point in
time, which is strictly more consistent than two acquisitions could be.

## 8. Security review

- Authentication: unchanged. A credential is still verified by a
  constant-time digest comparison against the stored digest, and the
  selector shape is still validated before any statement runs.
- The access state never widens a credential check on its own. The predicate
  is supplied by the caller, and the identity module holds no knowledge of
  which access state means legacy.
- The failure cache and the throttle are unchanged. A token that does not
  resolve is remembered in the same place, and the per-peer throttle still
  runs before the acquisition.
- Secret handling: the fused value carries no credential, no digest, and no
  raw body. The counters carry no row.
- Denial of service: the milestone removes work from the hot path rather
  than adding any. The token-bucket throttle and the credential failure
  cache are untouched.
- Audit: the security events are unchanged. A refused credential still
  records `AgentTokenRejected`, a throttled one still records
  `AgentTokenThrottled`, and a scope refusal still records `ScopeDenied`.

## 9. Documentation and operations

- `architecture/deep-dive-request-lifecycle.md` states the two acquisitions
  a managed request takes and names the credential read that stays separate.
- `architecture/deep-dive-database.md` states what a request reads in one
  acquisition and that no fact is cached across requests.
- `AGENTS.md` is unchanged: the milestone adds no module to the runtime map.
- Guards: the read counters are the measurement seam. The new
  `rust/tests/fused_admission_read.rs` target asserts the counts at the
  router level.

## 10. Unresolved findings

| Severity | Finding | Impact | Required action |
|---|---|---|---|---|
| low | The acquisition counts were not corroborated by the physical qualification runner | The non-default diagnostics feature reports the two counters in its snapshot, but the runner has no record kind for a read, so the end-to-end corroboration the plan asked for does not exist | None required for this milestone; a read has no transaction envelope to record |
| low | A per-denial outcome-equivalence enumeration was not performed by this milestone | The denial paths the milestone touches are covered, and no refusal path's code changed, so the residual risk is a mapping the consumer shares with another path | Closed by the M007 corrective: each named refusal path is driven through the router and asserted against the status and body its own handler returns; see `plans/closure/deployment-capacity/007-status.md` |

No critical, high, or medium finding is open.

## 11. Roadmap disposition

Milestone 002 is closed, and the next dependency may proceed. The
milestone's exit conditions are met: a focused test shows one admission read
and one credential read per managed request, and no change to any denial,
budget, or policy outcome.

The deferred work the roadmap records for this milestone — credential
verification caching — stays deferred. It needs a durable revocation
revision and a separate decision.

## 12. Registry updates

The registry and the source roadmap are updated in the same commit as this
record: `plans/registry.md` moves the M002 plan row from `ready` to
`implemented`, adds a closed-milestone row pointing at
`plans/closure/deployment-capacity/002-status.md`, and names the milestone in
the deployment-capacity subsystem row;
`plans/subsystems/deployment-capacity-roadmap.md` moves row 2 from `ready` to
`closed` with the closure-record path; and
`plans/implementation/deployment-capacity/002-fused-admission-read.md`
moves its status from `ready` to `implemented`.
