# Routing Selection Milestone 010 — Claim-book capacity and affinity flight-guard recovery

Status: implemented

Repository baseline: `5628614ad3530d7fb60e964ab8220c523a1da8a8`

Source roadmap:

- `plans/subsystems/routing-selection-roadmap.md#7-milestones`

Long-term requirements:

- `plans/000-long-term-specification.md` — §2 end-state invariants, §3 ownership boundaries, §5 performance posture
- `plans/001-terminology-and-domain-model.md` — normative language for a selection claim, pending ownership, and semantic affinity
- `plans/002-long-term-roadmap.md` — sustaining work must preserve a working proxy and current compatibility

Applicable ADRs:

- None required. Every change preserves the routing decision, the
  selection-lock boundary, the exported claim lifecycle, and the
  routing-decision schema. Stop for architecture review if the correction
  needs a new exported `ClaimError` variant, a routing-decision schema field,
  or a public status code: the enum is exported and an added variant is a
  downstream breaking change.

Primary class: invariant

## 1. Objective

Selection-owned state never converts a bounded retention limit or a panic
during release into a permanent, unrecoverable refusal: a full claim book
reclaims what is releasable before it refuses and reports capacity as
capacity, and a poisoned affinity state still releases the flight its guard
owns.

## 2. Why this milestone is ready

No dependencies. Both defects are local to `rust/src/routing/claim.rs` and
`rust/src/model_router.rs`, have a deterministic failing case that needs no
provider, database, or network, and require no new dependency, schema,
configuration leaf, or physical target.

## 3. Current implementation evidence

**A full claim book refuses every later selection and calls it poison.**
`rust/src/routing/claim.rs:472` prunes, then `:473` refuses at
`state.claims.len() >= CLAIM_RECORD_HARD_CAP` with `ClaimError::Poisoned`.
The cap is 4,096 (`:509`). The pruner is the only code that removes a
record, and its loop stops as soon as the book is at or below the cap:
`rust/src/routing/claim.rs:517` breaks on
`book.claims.len() <= CLAIM_RECORD_HARD_CAP`. At exactly 4,096 records the
loop therefore breaks on its first iteration, removes nothing, and the next
statement refuses.

`publish` inserts only below the cap, so `claims.len()` never exceeds 4,096
in production and the over-cap state the pruner exists for is unreachable
there. It is reachable only from the test that seeds 4,097 records directly
(`rust/src/routing/claim.rs:576`). Every published claim pushes its id onto
`terminal_order` (`:502`) and keeps its record when it reaches a terminal
state (`Released`, `RolledBack` at `:25`–`:28`), so 4,096 cumulative claims
— including retries and rolled-back capability misses — fill the book, and
every selection after that fails.

The refusal reaches the request as an ordinary attempt failure:
`rust/src/routing/router.rs:541` compensates the pending quota reservation
and returns the error, and `rust/src/coordinator/finite.rs:223` carries it as
`Claim(#[from] ClaimError)`. Nothing rebuilds the book; `book()`
(`rust/src/routing/claim.rs:437`) runs when the router is constructed, so
recovery means a restart or a generation rebuild.

The condition is also misreported. The same variant carries a genuinely
poisoned mutex, whose message is `claim book is poisoned; new claims are refused
until restart` (`rust/src/routing/claim.rs:39`–`:40`), and claim-id exhaustion
(`:479`). Capacity exhaustion has no distinct outcome, metric, or status, so an
operator sees a poison that no panic produced.

**The regression test cannot fail.** `rust/src/routing/claim.rs:596` seeds
exactly the cap and asserts `book.claims.len() <= CLAIM_RECORD_HARD_CAP`
after pruning (`:605`), which holds when nothing is pruned. The sibling test
(`:576`) seeds one record past the cap precisely because pruning only
engages above it. No test drives `publish` from a full book.

**A poisoned affinity state strands a flight.**
`rust/src/model_router.rs:258`–`:275` releases the flight in
`FlightGuard::drop` only under `if let Ok(mut state) = self.owner.lock()`.
When the mutex is poisoned the branch is skipped, the flight stays
registered under its key, and the `send_replace(Some(FlightResult::Aborted))`
that wakes the joiners never runs. Every other affinity path recovers the
same mutex with `unwrap_or_else(|e| e.into_inner())`
(`rust/src/model_router.rs:349`, `:375`, `:436`, `:547`, `:631`, `:646`), so
this is the one path that treats poison as `do nothing`.

Existing tests: `rust/tests/routing_claims.rs`, `rust/tests/routing_domain.rs`,
`rust/tests/routing_domain_d008.rs`, and the unit tests beside both modules.

## 4. Invariants that must not regress

- `RoutingRouter::selection_lock` stays the atomic async mutex around
  synchronous selection, claim, quota, and fairness mutation; no await,
  SQLite, filesystem, or network call enters it.
- `publish` refuses before the claim exists in the book, so a refusal leaves
  no record, no `pending_*` reservation, and no half-open probe behind; the
  compensation at `rust/src/routing/router.rs:541` stays.
- A converted claim whose reservation is still owed is never evicted
  (`rust/src/routing/claim.rs:517`–`:531`), because a later
  `release_quota_reservation` must still resolve it.
- Retention stays bounded: a book that cannot be pruned still refuses rather
  than growing without bound.
- Selection order, exclusion reason codes, fairness state, `active_requests`
  accounting, and the routing-decision trace stay equivalent for every input
  that was handled before.
- Affinity fingerprints, TTL, LRU order, single-flight identity, and the
  policy recheck in `rust/src/coordinator/endpoints.rs:1114` and `:1131` are
  unchanged; a flight is released exactly once.
- No secret, prompt, raw body, or cache key enters diagnostics.

## 5. Scope

### In scope

- The claim book's capacity behaviour at and above the retention cap,
  including when pruning can and cannot free a record.
- A distinguishable outcome for capacity exhaustion.
- The affinity flight guard's release under a poisoned state mutex.
- Regression tests and one guard per defect.

### Explicitly out of scope

- The cap value, the retention policy, the claim lifecycle vocabulary, and
  the pending-claim compensation protocol.
- Making the claim book lock-free, per-account, or capacity-configurable.
- Fairness, quota scoring, eligibility, health, and the affinity cache's
  size, keying, or TTL.
- Any durable or operator-visible surface beyond existing diagnostics.

## 6. Required production changes

- `rust/src/routing/claim.rs`: make the pruner able to free records at
  exactly the cap, so the threshold at which pruning starts is the threshold
  at which publication refuses. A full-but-prunable book must publish instead
  of refusing.
- Give capacity exhaustion an outcome the caller can tell apart from a
  poisoned mutex. A distinct error variant, a capacity-specific status in the
  existing diagnostic, or both are acceptable; a full healthy book must not be
  reported as poison. Keep the refusal when nothing is prunable, and keep the
  compensation path for both outcomes.
- `rust/src/model_router.rs`: release the flight under a poisoned state
  mutex, matching the recovery the module's other six lock sites already use,
  so the guard's release is unconditional with respect to poison.
- Diagnostics: capacity and poison are distinguishable in logs and metrics
  without per-request high-cardinality labels or message content.

## 7. Ordered work packages

### Work package A — Prune at the cap, refuse only when nothing can be freed

Intent:

A healthy book at exactly the retention cap keeps accepting claims after
reclaiming what is releasable.

Required changes:

Align `prune_terminal_claims` (`rust/src/routing/claim.rs:515`–`:537`) with the
publish guard (`:473`) so one threshold decides both. Keep the early exit
that bounds the loop's work.

Acceptance evidence:

- A unit test that seeds exactly `CLAIM_RECORD_HARD_CAP` fully settled
  records, calls `publish`, and observes success with the count still within
  the cap. The test fails against the pre-correction code.
- A unit test that seeds the cap with records that cannot be pruned (a
  converted claim whose reservation is owed) and asserts the refusal remains,
  so the correction does not trade a wedge for unbounded growth.

### Work package B — Report capacity as capacity

Intent:

An operator can tell a full book from a poisoned one.

Required changes:

Give the capacity refusal its own outcome, or a typed status carried by the
existing error, and log it distinctly. Leave the poisoned-lock message and
its meaning unchanged. If the chosen outcome needs a new exported
`ClaimError` variant, stop and report instead: the enum is exported and the
variant is a downstream breaking change.

Acceptance evidence:

- A test asserting the two conditions are distinguishable from the returned
  outcome.
- A test asserting a poisoned mutex still refuses every later publish with
  the poison outcome, so the new capacity path does not weaken the existing
  fail-closed behaviour.

### Work package C — Release the flight under a poisoned state

Intent:

A panic in one affinity section never leaves joiners waiting on a flight
that will never resolve.

Required changes:

Replace the fallible lock in `FlightGuard::drop`
(`rust/src/model_router.rs:258`–`:275`) with the module's poison-recovering
form, keeping the `Arc::ptr_eq` identity check and the abort notification.

Acceptance evidence:

- A unit test that poisons the affinity state mutex, drops an armed
  `FlightGuard`, and asserts the flight is gone from the registry and its
  receiver observes `FlightResult::Aborted`. The test fails against the
  pre-correction code.
- A test asserting a non-poisoned drop still releases exactly once and an
  unarmed guard still does nothing.

### Work package D — Gates and records

Intent:

The correction is verified by the repository's own gates and recorded where
the next reader looks.

Required changes:

Run the focused targets and the full serial suite, and record the commands
actually run in the closure record. State the cap, the prune threshold, and
the refusal condition in one place in the module's own documentation so a
later change cannot move one without the other.

Acceptance evidence:

- Strict workspace Clippy clean, `fmt --check` clean, the full serial
  workspace suite green, and `--no-default-features` check and clippy parity
  green.
- A comment or doc paragraph in `rust/src/routing/claim.rs` that states the
  single threshold and names both readers.

## 8. Failure, cancellation, restart, contention semantics

- A refusal leaves no trace: no claim record, no pending reservation, no
  half-open probe. The compensation at `rust/src/routing/router.rs:541` runs
  for the capacity outcome as well.
- Pruning is synchronous under the book lock. It must not await and stays
  bounded by the retained records and the existing early exit.
- A book whose records are all unreleasable stays refused until the process
  or generation is rebuilt. That is the intended bound and stays documented.
- Poison behaviour is unchanged: a poisoned mutex still refuses new publishes
  until restart, while conversion and release on preserved counts still drain.
- The guard's release races with a joiner registering on the same key. The
  identity check keeps a guard from releasing a flight it does not own and
  must not be removed.

## 9. Compatibility and migration

No schema, migration, configuration, or wire change. `ClaimError` is
exported, so a new variant is a downstream breaking change; work package B
stops for review instead of choosing one silently. The routing-decision
schema and the exported `SelectionSnapshot` fields are unchanged.

## 10. Required tests

- `rust/src/routing/claim.rs` unit tests: publish from a full releasable
  book; refusal from a full unreleasable book; capacity outcome
  distinguishable from poison; poison still refuses.
- `rust/src/model_router.rs` unit tests: poisoned-state guard release; normal
  release; unarmed guard; identity check.
- `rust/tests/routing_claims.rs` and `rust/tests/routing_domain.rs` for
  non-regression of the exported claim lifecycle.

Rust tests run serial with `--test-threads=1`.

## 11. Required verification commands

```bash
cargo fmt --manifest-path rust/Cargo.toml --all -- --check
cargo clippy --manifest-path rust/Cargo.toml --workspace --all-targets -- -D warnings
cargo test --manifest-path rust/Cargo.toml --test routing_claims -- --test-threads=1
cargo test --manifest-path rust/Cargo.toml --test routing_domain -- --test-threads=1
cargo test --manifest-path rust/Cargo.toml --workspace --all-targets -- --test-threads=1
cargo check --manifest-path rust/Cargo.toml --workspace --all-targets --no-default-features
cargo clippy --manifest-path rust/Cargo.toml --workspace --all-targets --no-default-features -- -D warnings
```

## 12. Documentation updates

None required in `docs/` or `architecture/`: the retention cap and the
affinity flight lifecycle are internal invariants that no operator document
states. If the implementation surfaces a capacity status on the operator
surface, name it in the owning architecture deep dive
(`architecture/deep-dive-routing.md`) in the same change.

## 13. Acceptance criteria

- A book holding exactly the retention cap with releasable records publishes
  the next claim instead of refusing.
- A book with nothing releasable still refuses, and the refusal is not
  reported as poison.
- 4,096 cumulative successful claims followed by one more claim no longer
  produces a permanent refusal.
- A poisoned affinity state mutex still releases the flight its guard owns,
  and no joiner waits on it.
- Every pre-existing routing, claim, and affinity test stays green.

## 14. Stop conditions

Stop and report rather than improvise when:

- the distinguishable capacity outcome needs a new exported `ClaimError`
  variant or a routing-decision schema field;
- a correction would evict a converted claim whose reservation is owed, or
  otherwise change the pending-claim protocol;
- the cap value, the retention policy, or the claim lifecycle vocabulary
  would change;
- the fix grows into fairness, quota, health, eligibility, or the affinity
  cache's keying and TTL.

## 15. Closure evidence required

- The failing pre-correction observation for each defect: test name and the
  assertion that failed before the change.
- The two publish tests and the capacity/poison distinction test, each shown
  failing on a deliberate revert.
- The affinity guard tests, each shown failing on a deliberate revert of the
  poison recovery.
- Results of `fmt --check`, strict Clippy, the full serial workspace suite,
  and no-default check and clippy, with the commands actually run.
- A statement of what was not verified: no live load test drove 4,096 claims
  through the network, and no production incident was reproduced.

## 16. Handoff notes

- Rust tests are serial; do not parallelize them.
- The book is reachable as `RoutingRouter::state.claims`; a test that needs a
  fresh book constructs one rather than resetting a global.
- `CLAIM_RECORD_HARD_CAP_TEST` exists only for tests. Do not make the
  production cap configurable to write a test.
- Keep the existing doc comments that explain why a converted claim with an
  outstanding reservation survives pruning: they are the reason a full book
  can have nothing releasable.
