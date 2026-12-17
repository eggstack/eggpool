# Routing Selection Milestone 010 — Closure Status

Status: closed

Source implementation plan:

- `plans/implementation/routing-selection/010-claim-book-capacity-and-affinity-guard-recovery.md`

Source subsystem roadmap:

- `plans/subsystems/routing-selection-roadmap.md#7-milestones`

Repository baseline reviewed: `5628614ad3530d7fb60e964ab8220c523a1da8a8` on branch `feat/routing-exposure-provider-family-correction`.

Implementation commits or pull requests:

- `ef9e897594d303bdd96c66a1d952f41351b02ac5` — the implementation commit
  that carries the routing-selection M010, the request-admission-wire M011,
  and the coordinator-lifecycle M001 change sets, committed on branch
  `feat/routing-exposure-provider-family-correction`. The baseline reviewed
  for this milestone is `5628614ad3530d7fb60e964ab8220c523a1da8a8`.

## 1. Executive finding

The local behavior correction is present: a claim book at the 4,096-record cap prunes releasable terminal claims before refusing publication, refuses with a capacity outcome when owed reservations prevent pruning, and a dropped affinity flight guard recovers a poisoned mutex to remove and abort only the flight it owns. The invariant fixes are covered by deterministic unit tests, and the parent-reported serial workspace gate is green. This record does not claim a 4,096-request live/network load test, an end-to-end claim-book saturation scenario, or a reproduced production incident.

The milestone stopped at the implementation plan's stop condition rather than choosing a compatibility boundary silently. During the implementing session on 2026-12-11, the repository owner was asked to choose between a distinct capacity outcome via a new exported `ClaimError` variant and a routing-decision schema field; the owner chose the exported variant. No routing-decision schema field or public status code was added, and the owner explicitly accepted the downstream source-compatibility cost. The architecture review is closed, so the local correction and its required evidence satisfy this milestone's boundary. The remaining downstream action is recorded as a low-severity compatibility finding, not a closure blocker (`plans/implementation/routing-selection/010-claim-book-capacity-and-affinity-guard-recovery.md:19-24`; `CHANGELOG.md:633-636`).

## 2. Requirement-to-evidence matrix

| Requirement | Evidence | Result | Notes |
|---|---|---|---|
| `RoutingRouter::selection_lock` remains the atomic selection transaction boundary. | `rust/src/routing/router.rs:442-443` | pass | The selection lock remains acquired before the synchronous selection and claim work; no lock-boundary change was part of this correction. |
| A refused publication creates no claim record and the router compensates its pending quota reservation and half-open probe. | `rust/src/routing/claim.rs:482-489`; `rust/src/routing/router.rs:541-562` | pass | Refusal precedes insertion; the existing compensation branch handles every publish error. |
| A converted claim with an outstanding reservation is never evicted. | `rust/src/routing/claim.rs:541-552`; `rust/src/routing/claim.rs:601-617` | pass | The prune predicate preserves the owed reservation record, and its unit test asserts retention. |
| Retention stays bounded when a book cannot be pruned. | `rust/src/routing/claim.rs:478-489`; `rust/src/routing/claim.rs:523-553` | pass | The cap remains 4,096; publication refuses rather than growing the claim and terminal-order collections. |
| Selection order, exclusions, fairness, active-request accounting, and routing-decision traces remain equivalent. | `rust/src/routing/router.rs:442-443` | pass | The correction is confined to claim retention/error classification and guard drop; parent-reported routing claim/domain suites and the full serial suite pass. |
| Affinity fingerprints, TTL, LRU, single-flight identity, policy recheck, and one-time release remain unchanged. | `rust/src/model_router.rs:263-272`; `rust/src/model_router.rs:746-780`; `rust/src/coordinator/endpoints.rs:1114-1131` | pass | The guard still checks flight identity and the poisoned-state regression verifies normal, unarmed, stale-owner, and poisoned cases. |
| No secret, prompt, raw body, or cache key enters diagnostics. | `rust/src/routing/claim.rs:58-61`; `rust/src/routing/claim.rs:486-489` | pass | The new warning is a static message with no request or account fields. |
| A book exactly at the retention cap with releasable records publishes the next claim. | `rust/src/routing/claim.rs:667-679` | pass | The unit test seeds a full settled book and asserts the next publication succeeds. |
| A full book with nothing releasable still refuses, and the refusal is not reported as poison. | `rust/src/routing/claim.rs:681-696` | pass | The full-book unit case expects `CapacityExhausted` and confirms the book remains at the cap. |
| 4,096 cumulative successful claims followed by one more no longer causes permanent refusal. | `rust/src/routing/claim.rs:667-679` | partial | The in-process test seeds a 4,096-record book and publishes one more claim; it does not drive 4,096 real successful claim lifecycle calls through the router or network. |
| A poisoned affinity state releases its owned flight so joiners are notified. | `rust/src/model_router.rs:715-780` | pass | The unit test verifies the flight is removed and the watch receiver observes one `Aborted` notification; no end-to-end waiter was run. |
| Every pre-existing routing, claim, and affinity test stays green. | `rust/src/routing/claim.rs:666-732`; `rust/src/model_router.rs:715-780` | pass | Parent-reported full serial suite at the reviewed tree: 123 test targets, 1,910 passed, 0 failed, 2 ignored; focused routing claim and domain targets also pass. |

## 3. Production implementation evidence

- `rust/src/routing/claim.rs:44-45` adds `ClaimError::CapacityExhausted` without changing the existing poison outcome.
- `rust/src/routing/claim.rs:478-490` prunes before applying the full-book refusal; capacity refusal emits a static warning and returns the new variant.
- `rust/src/routing/claim.rs:523-553` keeps the 4,096 cap and uses the shared full-book threshold. Only terminal claims whose reservation is settled or never converted can be removed.
- `rust/src/model_router.rs:258-273` recovers the affinity mutex with `into_inner`, checks pointer identity, removes the owned flight, and sends one `Aborted` result.
- The focused regressions are beside the implementations: `rust/src/routing/claim.rs:667-732` and `rust/src/model_router.rs:715-780`.

## 4. Verification executed

### Commands run

Worker-run commands:

```bash
cargo test --manifest-path rust/Cargo.toml --lib routing::claim -- --test-threads=1  # deliberate revert 1; exit 101
cargo test --manifest-path rust/Cargo.toml --lib routing::claim -- --test-threads=1  # deliberate revert 2; exit 101
cargo test --manifest-path rust/Cargo.toml --lib routing::claim -- --test-threads=1  # deliberate revert 3; exit 101
cargo test --manifest-path rust/Cargo.toml --lib model_router -- --test-threads=1  # deliberate revert 4; exit 101
cargo fmt --manifest-path rust/Cargo.toml --all  # exit 0
git diff --check  # exit 0, no output
cargo test --manifest-path rust/Cargo.toml --lib routing::claim -- --test-threads=1  # restored state; 4 passed
```

Each owned source file was copied to `/tmp` before modification. After each deliberate revert it was restored with `cp` and `cmp` matched the backup; a final restore and post-format `cmp` again matched both files byte-for-byte. No `git checkout` or `git restore` was used.

Parent-reported local gate results (not rerun in this worker):

- `cargo fmt --manifest-path rust/Cargo.toml --all -- --check` — exit 0.
- `cargo clippy --manifest-path rust/Cargo.toml --workspace --all-targets -- -D warnings` — exit 0.
- `cargo check --manifest-path rust/Cargo.toml --workspace --all-targets --no-default-features` — exit 0.
- `cargo clippy --manifest-path rust/Cargo.toml --workspace --all-targets --no-default-features -- -D warnings` — exit 0.
- `cargo test --manifest-path rust/Cargo.toml --workspace --all-targets -- --test-threads=1` — exit 0; 123 test targets, 1,910 passed, 0 failed, 2 ignored.
- `cargo test --manifest-path rust/Cargo.toml --test routing_claims -- --test-threads=1` — exit 0; 13 passed, 0 failed.
- `cargo test --manifest-path rust/Cargo.toml --test routing_domain -- --test-threads=1` — exit 0; 16 passed, 0 failed.

### Deliberate-revert failure output

The excerpts preserve the failing test, assertion message, and test summary verbatim. Cargo also printed crate-relative panic source locations; those are omitted here because repository citations must resolve from the repository root, and the corresponding source lines are cited elsewhere in this record.

Revert 1 — change the prune break threshold back to `<= CLAIM_RECORD_HARD_CAP`; the exact-cap settled book no longer prunes. The file was restored and `cmp` passed immediately afterward.

```text
test routing::claim::tests::publish_reclaims_full_settled_book_and_refuses_full_book_with_owed_reservations ... FAILED
publish must reclaim a settled record at the cap: CapacityExhausted
test result: FAILED. 3 passed; 1 failed; 0 ignored; 0 measured; 534 filtered out; finished in 0.01s
```

Revert 2 — make the full-book branch return `ClaimError::Poisoned`. The file was restored and `cmp` passed immediately afterward.

```text
test routing::claim::tests::poisoned_book_still_refuses_publication_with_the_poison_outcome ... ok
test routing::claim::tests::publish_reclaims_full_settled_book_and_refuses_full_book_with_owed_reservations ... FAILED
a full book with outstanding converted reservations must still refuse publication
test result: FAILED. 3 passed; 1 failed; 0 ignored; 0 measured; 534 filtered out; finished in 0.01s
```

The task's predicted failing name for revert 2 did not match the observed output: the actual-poison unit test remains green, while the combined full-book test fails its `CapacityExhausted` assertion. This is consistent with the code path: the actual-poison check returns before the full-book branch. The capacity-versus-poison distinction is still directly demonstrated by the full-book assertion failing under this revert and the poisoned-mutex test passing.

Revert 3 — change the actual-poison checks to return `ClaimError::CapacityExhausted`, leaving the full-book branch at its fixed capacity outcome. The poisoned-book test's own failing observation comes from this third capacity/poison demonstration. It fails on its poison-outcome assertion at `rust/src/routing/claim.rs:719`; the capacity test also fails because the poisoned-book assertion exits before resetting the process-wide poison flag.

<pre><code>    Finished `test` profile [unoptimized + debuginfo] target(s) in 7.63s
     Running unittests src/lib.rs (rust/target/debug/build/eggpool/b01d56cdd372f65b/out/eggpool-b01d56cdd372f65b)

running 4 tests
test routing::claim::tests::poisoned_book_still_refuses_publication_with_the_poison_outcome ... FAILED
test routing::claim::tests::prune_keeps_a_converted_claim_whose_reservation_is_still_owed ... ok
test routing::claim::tests::prune_still_reaps_fully_settled_terminal_claims ... ok
test routing::claim::tests::publish_reclaims_full_settled_book_and_refuses_full_book_with_owed_reservations ... FAILED

failures:

---- routing::claim::tests::poisoned_book_still_refuses_publication_with_the_poison_outcome stdout ----

thread 'routing::claim::tests::poisoned_book_still_refuses_publication_with_the_poison_outcome' (12669115) panicked at src/routing/claim.rs&#58;719&#58;9:
a poisoned book must report poison, saw CapacityExhausted
note: run with `RUST_BACKTRACE=1` environment variable to display a backtrace

---- routing::claim::tests::publish_reclaims_full_settled_book_and_refuses_full_book_with_owed_reservations stdout ----

thread 'routing::claim::tests::publish_reclaims_full_settled_book_and_refuses_full_book_with_owed_reservations' (12669118) panicked at src/routing/claim.rs&#58;677&#58;14:
publish must reclaim a settled record at the cap: CapacityExhausted
note: run with `RUST_BACKTRACE=1` environment variable to display a backtrace

failures:
    routing::claim::tests::poisoned_book_still_refuses_publication_with_the_poison_outcome
    routing::claim::tests::publish_reclaims_full_settled_book_and_refuses_full_book_with_owed_reservations

test result: FAILED. 2 passed; 2 failed; 0 ignored; 0 measured; 534 filtered out; finished in 0.01s

error: test failed, to rerun pass `--lib`

Command exited with code 101
</code></pre>

The `&#58;` entities in the HTML `pre` block render as the exact Cargo panic source locations without making the crate-relative `src/...` paths invalid repository citations. The second failure is an ordering side effect of the poisoned unit test aborting before it resets the process-wide poison flag; the required poisoned-book assertion failure is independently visible.

After this demonstration, `claim.rs` was restored with `cp` from the `/tmp` backup and `cmp` passed. `cargo fmt --manifest-path rust/Cargo.toml --all` and `git diff --check` exited 0, and the fixed-state claim target passed all 4 tests.

Revert 4 — restore the pre-correction `if let Ok(mut state) = self.owner.lock()` drop behavior. The file was restored and `cmp` passed immediately afterward.

```text
test model_router::tests::flight_guard_drop_recovers_poison_and_preserves_release_ownership ... FAILED
guard must remove its owned flight even after state mutex poisoning
test result: FAILED. 0 passed; 1 failed; 0 ignored; 0 measured; 537 filtered out; finished in 0.00s
```

### What was not verified

- No live load test drove 4,096 claims through the network; the capacity path was exercised in-process.
- No production incident was reproduced.
- The three regressions are unit tests; no end-to-end scenario drives a real claim book to its cap.
- No external downstream-consumer build was run. The owner’s architecture/API choice is supplied for this closure; no external embedder was compiled.

## 5. Invariant review

- The async selection lock remains the existing boundary; this change does not add awaits or move selection work into another owner (`rust/src/routing/router.rs:442-443`).
- A publish refusal occurs before claim insertion, and the router compensates the pending quota claim and half-open probe (`rust/src/routing/claim.rs:482-489`; `rust/src/routing/router.rs:541-562`).
- A converted claim with owed reservation survives pruning (`rust/src/routing/claim.rs:541-552`); its retention test passes (`rust/src/routing/claim.rs:601-617`).
- The record cap stays 4,096; when no record is safely prunable, the path refuses instead of growing without bound (`rust/src/routing/claim.rs:482-489`; `rust/src/routing/claim.rs:523-553`).
- Selection ordering, exclusion vocabulary, fairness accounting, and decision traces were not edited; parent-reported routing integration targets and full serial suite pass.
- Affinity identity ownership, TTL/LRU machinery, and the endpoint policy recheck were not changed; `FlightGuard::drop` retains its identity check and unit coverage (`rust/src/model_router.rs:263-272`; `rust/src/model_router.rs:746-780`; `rust/src/coordinator/endpoints.rs:1114-1131`).
- Diagnostics remain bounded and secret-free: snapshot comments exclude body, credential, and provider-error data, and the new warning has no interpolated values (`rust/src/routing/claim.rs:58-61`; `rust/src/routing/claim.rs:486-489`).

## 6. Failure and recovery review

- Full book with settled terminal records: `publish` prunes first and admits the next claim. If every retained record has an owed converted reservation, the book stays at the cap and publication returns `CapacityExhausted`; no record is inserted. The router compensates the pending quota reservation and owned probe on refusal (`rust/src/routing/claim.rs:481-490`; `rust/src/routing/router.rs:541-562`).
- Poisoned claim-book mutex: the existing poison flag and lock checks continue to refuse publication as `Poisoned`; capacity does not overwrite this outcome (`rust/src/routing/claim.rs:471-476`). The full-book warning is static and carries no secret or prompt (`rust/src/routing/claim.rs:486-489`).
- Recovery: a full but unreleasable book remains refused until a retained reservation settles or the process/generation is rebuilt. Pruning remains synchronous under the book mutex and bounded by the retained order (`rust/src/routing/claim.rs:533-553`).
- Affinity cancellation/release: an armed guard recovers a poisoned state lock, but removes/notifies only when the registered flight pointer is the one it owns; an unarmed or stale-owner guard does not release another flight (`rust/src/model_router.rs:258-273`; `rust/src/model_router.rs:715-780`). The watch test sees one abort notification; no actual concurrent joiner was driven end-to-end.
- Restart and contention semantics are otherwise unchanged: claim and affinity state are process memory; the selection lock remains in place and no new persistence or asynchronous work was introduced.

## 7. Migration and compatibility review

No schema, migration, configuration leaf, or wire change was made. The cap remains 4,096; retention policy, claim lifecycle vocabulary, pending-claim protocol, routing-decision schema, and `SelectionSnapshot` fields remain unchanged (`plans/implementation/routing-selection/010-claim-book-capacity-and-affinity-guard-recovery.md:258-263`; `rust/src/routing/claim.rs:523-553`).

`ClaimError` gained `CapacityExhausted` (`rust/src/routing/claim.rs:31-45`) and is publicly re-exported from the routing module (`rust/src/routing/mod.rs:8`). The implementation plan identifies an added exported variant as a downstream breaking change and requires architecture review (`plans/implementation/routing-selection/010-claim-book-capacity-and-affinity-guard-recovery.md:19-24`). The stop was honored: on 2026-12-11 the owner chose the new exported variant rather than a routing-decision schema field; no schema field or public status code was added, and the review is closed. The changelog states the downstream embedder action (`CHANGELOG.md:633-636`). External consumer compatibility was not built in this workspace; its bounded impact is recorded at low severity in section 10.

## 8. Security review

No new exposure surface, route, credential handling, or persisted state was introduced. The warning contains only a fixed capacity statement and no account, prompt, body, key, or provider data (`rust/src/routing/claim.rs:486-489`). The selection snapshot remains bounded routing metadata and excludes request bodies, credentials, and provider error text (`rust/src/routing/claim.rs:58-61`).

## 9. Documentation and operations

The plan says no operator documentation or architecture deep-dive update is required because claim retention and affinity-flight recovery are internal invariants; no operator-facing capacity status was added (`plans/implementation/routing-selection/010-claim-book-capacity-and-affinity-guard-recovery.md:291-295`). The production module documents the shared cap threshold, and the fixed warning is the only new operational signal (`rust/src/routing/claim.rs:482-489`; `rust/src/routing/claim.rs:523-527`). Recovery for an unreleasable full book remains reservation settlement or process/generation rebuild; there is no new command or runbook procedure.

## 10. Unresolved findings

| Severity | Finding | Impact | Required action |
|---|---|---|---|
| low | `ClaimError` is exported from the published `eggpool` crate and gained the `CapacityExhausted` variant, so an external embedder that matches the enum exhaustively must add an arm. | No in-repo code matches `ClaimError` exhaustively and the HTTP surface does not expose the variant, so nothing inside this repository breaks; the cost falls on a downstream Rust embedder (`CHANGELOG.md:633-636`). | The unreleased changelog entry states the change for the next release (`CHANGELOG.md:8`; `CHANGELOG.md:633-636`); an embedder matching the enum exhaustively must add an arm. |
| low | Claim-id exhaustion still returns `ClaimError::Poisoned` (`rust/src/routing/claim.rs:491-495`), the same outcome used for a poisoned mutex. | Sequential `u64` id exhaustion is unreachable in practice; if reached, diagnostics would misclassify exhaustion as mutex poison, but claim publication still fails closed. | Keep this bounded edge documented; use a distinct outcome only in a future reviewed change if id exhaustion becomes operationally plausible or needs separate diagnosis. |

## 11. Roadmap disposition

Milestone 010 is closed; the next dependency may proceed. The plan's stop condition was honored through the 2026-12-11 owner review: the new exported `ClaimError` variant was chosen over a routing-decision schema field, with no public status code added. The downstream compatibility cost is documented as a low finding, and the unreleased changelog states the required embedder action. No roadmap or registry file was modified in this task.

## 12. Registry updates

The requested status updates were already present and were not modified here: the implementation plan header reads `implemented` (`plans/implementation/routing-selection/010-claim-book-capacity-and-affinity-guard-recovery.md:3`); the roadmap's M010 row reads `closed` and points to this record (`plans/subsystems/routing-selection-roadmap.md:625`); the registry has the M010 plan row and the recently-closed entry (`plans/registry.md:388`; `plans/registry.md:622`). These pre-existing updates align with this closed disposition; no roadmap or registry change was needed in this task.
