# Routing Policy and Capacity Milestone 4 — Policy enforcement and discovery projection correction

Status: implemented

Repository baseline: `69247df781ca191e3d85e68bf1a832e2ac43b8b4`

Corrective pass over:

- `plans/implementation/routing-policy-capacity/001-policy-store-and-exposure-modes.md`
- `plans/closure/routing-policy-capacity/001-status.md`

Source roadmap:

- `plans/subsystems/routing-policy-capacity-roadmap.md#7-milestones` (Milestone 4)

Long-term requirements:

- `plans/000-long-term-specification.md` — deterministic, load-based selection; generation-owned execution; single SQLite gate
- `plans/001-terminology-and-domain-model.md` — provider, account, and model identity
- `plans/002-long-term-roadmap.md` — sustaining work preserves a working proxy and current compatibility

Applicable ADRs:

- None required. This pass restores behavior that the M001 plan already specified. It changes no reload classification, authentication semantics, generation or lease ownership, wire behavior, or public protocol.

Primary class: capability

## 1. Objective

Make M001's operator policy actually hold on every request path and in both
discovery modes: correct the catalog pair order that empties separate-mode
discovery, capture one policy snapshot per request on the compact and selector
dispatch paths, complete the metadata page, and land the acceptance evidence
M001 claimed but never executed.

## 2. Why this milestone is ready

No hard dependency. M001 landed the v69 store, the revision snapshot, the
enablement gate, the discovery projection, and the audited admin surface; the
corrective edits those surfaces. The interface dependencies are unchanged:
`RoutingRequestFacts`, `ModelCatalogCache::provider_model_key_pairs`,
`RoutingRouter::catalog_snapshot`, and the dashboard CSRF/admin helpers.

An independent audit at baseline `69247df7` found four defects and a set of
missing acceptance items. This milestone is the corrective pass for that audit;
it adds no policy capability and no schema.

### Why M001 verification missed these

- The projection test built its fixture in the order the helper assumed
  `(provider_id, model_id)`, while the producer
  `ModelCatalogCache::provider_model_key_pairs` emits `(model_id, provider_id)`.
  Producer and consumer were never exercised together, so the test asserted the
  inversion and passed.
- The snapshot and the eligibility gate were tested separately. No test
  enumerated the production sites that construct `RoutingRequestFacts`, so the
  compact path and the selector dispatch, which build facts outside the two
  edited sites, were invisible to the suite.
- The renderer tests asserted escaping and the empty state, not that every
  stored field renders. The closure matrix also reworded the plan's "source
  tag" criterion as "source scope", so the missing tag was not visible as a
  miss.
- The WP C acceptance items were inferred from reading the implementation
  rather than executed, and the conditional closure named only three gaps.

## 3. Current implementation evidence

- **Pair order.** `rust/src/catalog/cache.rs:849` builds
  `provider_model_keys` as `(model_id, provider_id)`; the pre-existing consumer
  `rust/src/operations/status.rs:914-917` destructures that order.
  `rust/src/coordinator/endpoints.rs:1716-1728` destructures
  `(provider_id, model_id)` and tests `known_providers.contains(provider_id)`,
  so every real pair is dropped and separate mode returns only virtual aliases.
  `rust/src/server/dashboard/admin.rs:431-436` feeds the same field into
  `rust/src/server/dashboard/render/routing_policy.rs:26`, which swaps the
  provider and model datalists. The unit test at
  `rust/src/coordinator/endpoints.rs:1869-1898` encodes the swapped order.
- **Snapshot capture.** `rust/src/coordinator/endpoints.rs:1387` builds compact
  routing facts and sets only `provider_id`; the gate in
  `rust/src/routing/eligibility.rs:386-391` applies
  `model_disabled_for_provider` only when `routing_policy` is `Some`.
  `rust/src/coordinator/semantic.rs:721-729` builds the selector dispatch facts
  the same way, and `SemanticSelector::new` at
  `rust/src/coordinator/endpoints.rs:954` runs before the concrete facts are
  built at `rust/src/coordinator/endpoints.rs:1256`. Chat and streaming already
  capture the snapshot; their paths do not need rework.
- **Metadata page.** The form accepts `input_tokens`
  (`rust/src/server/dashboard/admin.rs:215-226`), the row stores it, but the
  table prints only context and output
  (`rust/src/server/dashboard/render/routing_policy.rs:92-93`) under a header
  with no Input column (`:158`). The page also shows no upstream fact or
  source tag; `ModelCatalogCache::get_effective_limits`
  (`rust/src/catalog/cache.rs:970`) already returns per-field
  `context_source`, `input_source`, and `output_source` tags but has no
  consumer.
- **Documentation.** `architecture/deep-dive-routing.md:79-80` states that a
  no-op mutation writes no audit row. `set_exposure_mode`
  (`rust/src/routing_policy.rs:196`) and `set_model_policy` (`:219`) audit
  every save and advance the revision, including an unchanged value; only a
  delete of an absent row writes nothing.
- **Acceptance evidence.** `rust/tests/routing_policy.rs:181-205` observes a
  single direct INSERT on `provider_model_policy`. No test observes an UPDATE
  or DELETE trigger on either policy table, a failed-audit rollback, a repeated
  `snapshot()` returning the same `Arc`, a typed read failure, a concurrent
  reader, or a secret-free `Debug`. The original plan's WP D also required an
  invariant that the selection critical section performs no I/O; no such guard
  exists.

## 4. Invariants that must not regress

- Selection stays deterministic and load based; policy never introduces price
  into ranking and never becomes a second ranking authority.
- The semantic selector still cannot pin an account or bypass health,
  quarantine, quota, or capacity.
- `RoutingRouter::selection_lock` remains the atomic synchronous boundary; the
  snapshot carries no await and no store access into it.
- One immutable snapshot per request. A mutation during an in-flight request
  does not change that request's decisions, and a request that runs the
  selector does not resolve a second, different snapshot for its concrete
  dispatch.
- Policy absence and policy failure stay distinct: absent rows inherit, and an
  unreadable snapshot fails closed with `RoutingPolicyUnavailable` on every
  inference surface.
- Exclusion reason codes stay bounded, ordered, and secret-free.
- Migrations stay append-only. This pass adds no migration and changes no
  checksum.
- Every configuration key stays parseable; `models.expose_mode` stays inert.
- The `/v1/models` response shape is unchanged; only the id set differs by
  mode.

## 5. Scope

### In scope

- Correct the pair destructure in the discovery projection and the admin
  datalists, with a regression test fed by the producer's order.
- Capture one policy snapshot per request and share it between the selector
  dispatch and the concrete routing facts; add the compact capture; keep the
  fail-closed mapping.
- Render the stored input-token override, and render each stored override
  beside the effective upstream value and its source tag.
- Narrow the deep-dive sentence that overstates no-op audit behavior.
- Add the missing acceptance tests and guards named in section 7.
- Record the discovery end-to-end, restart, and revision-read timing evidence
  the M001 closure named as outstanding.

### Explicitly out of scope

- Per-model ranks and active windows (roadmap Milestone 2).
- Concurrency caps, queue, and overflow (roadmap Milestone 3).
- Projecting per-account catalog freshness into separate-mode discovery. The
  M001 plan records this as an implementation deviation; this pass does not
  reopen it.
- Filtering consolidated-mode discovery by enablement. The M001 plan specifies
  consolidated ids "as today"; this pass does not change that contract.
- Any schema or migration change; v69 is already applied.
- Skipping audit rows for identical-value saves. The deep-dive sentence is
  corrected instead; every committed save stays audited once.
- Removing `models.expose_mode` or any configuration key.
- Changing the selector protocol, fingerprint, affinity cache, quota, health,
  backoff, transport, or wire behavior.
- A policy poller task or a per-request database write.

## 6. Required production changes

- **Discovery projection.** `rust/src/coordinator/endpoints.rs`: destructure
  the catalog pair as `(model_id, provider_id)` in `qualified_model_ids` and
  keep `known_providers.contains(provider_id)`. Do not introduce a new pair
  type; the producer's tuple order is the contract.
- **Admin datalists.** `rust/src/server/dashboard/admin.rs` and
  `rust/src/server/dashboard/render/routing_policy.rs`: use the same
  `(model_id, provider_id)` order so the provider datalist contains provider
  ids and the model datalist contains model ids.
- **Snapshot capture.** `rust/src/coordinator/endpoints.rs`: resolve the
  snapshot once per request at the earliest point it is needed, carry that
  `Arc` into the selector dispatch, and reuse the same `Arc` in the routing
  facts built for the concrete request. Cover
  `execute_endpoint_attributed`, `execute_compact_finite_attributed`, and
  `execute_embeddings_attributed`. `rust/src/coordinator/semantic.rs`: the
  selector dispatch must carry that snapshot and must refuse a provider pin
  that the snapshot disables. Do not resolve twice; the internal signature is
  the implementer's choice.
- **Admin page.** `rust/src/server/dashboard/render/routing_policy.rs`: add the
  Input column and render each stored field beside the effective value and its
  source tag. Reach the existing
  `ModelCatalogCache::get_effective_limits` projection through a read-only
  accessor on `RoutingRouter`; an orphaned row shows "orphaned" rather than an
  invented fact.
- **Documentation.** `architecture/deep-dive-routing.md`: replace the no-op
  audit sentence with the actual rule — a refused mutation or a revert of an
  absent row writes nothing, and a repeated save of an existing value is
  audited like any committed mutation.

No migration, configuration key, wire codec, or CLI command changes.

## 7. Ordered work packages

### Work package A — Correct the catalog pair order

Intent: make separate mode advertise the pairs the catalog actually holds.

Required changes: the two consumers in section 6 use
`(model_id, provider_id)`. The projection test obtains its pairs from the
producer's order — a `CacheSnapshot` fixture or a helper that takes
`CacheSnapshot` — rather than hand-writing a fixture in the helper's assumed
order.

Acceptance evidence: with model `m` at providers `a` and `b`, separate mode
returns `m/a` and `m/b`; an unknown provider id and a disabled pair are
dropped; consolidated mode is unchanged. The regression test fails if the
destructure is swapped back — show that failure once during implementation and
record it in the closure. The admin page's provider datalist contains `a`,
`b` and its model datalist contains `m`.

### Work package B — Capture one snapshot per request on every dispatch

Intent: a configured disable applies to chat, streaming, compact, embeddings,
and the selector's internal dispatch, and a store failure fails all of them
closed.

Required changes: resolve the snapshot once per request; pass the same `Arc`
into the selector dispatch and the concrete routing facts. `SemanticSelector`
must refuse to dispatch to a provider-model pin the snapshot disables (falling
back through its existing bounded fallback path rather than issuing the call).
The compact entry point must set the field. Prefer one helper for production
fact construction so a new surface cannot silently omit the capture; the
per-surface tests below are the required guard either way.

Acceptance evidence: one test per surface (chat/streaming, compact, embeddings,
selector dispatch) shows a disabled pair is excluded or refused with
`model_disabled_for_provider`; an enabled pair still routes. A snapshot
resolution failure maps to `RoutingPolicyUnavailable` (503) on each surface
before submission. A test or a structural check shows the selector and the
concrete request share one snapshot for a virtual-model request.

### Work package C — Complete the metadata page

Intent: every stored field is visible, and an operator can see what each
override departs from.

Required changes: add the Input column; render `input_tokens` with the other
limits; render the effective value and source tag for each stored field using
`get_effective_limits`; show "orphaned" when the catalog has no fact for the
row. Keep escaping and the existing revert actions.

Acceptance evidence: a renderer test with a row that sets all four fields shows
all four values and the three source tags, and escapes each identifier. An
orphaned row renders "orphaned" and no invented value. A row saved with only a
display name still shows the inherited effective limits and their sources.

### Work package D — Correct the audit documentation

Intent: the documented rule matches the code.

Required changes: the sentence at `architecture/deep-dive-routing.md:79-80`
only. No code change.

Acceptance evidence: the docs validator passes; the page and the deep dive
agree that a committed save is audited once.

### Work package E — Restore the missing acceptance evidence

Intent: the M001 acceptance items that were claimed but not executed become
executable guards.

Required changes and evidence:

- **Triggers.** A test observes the revision advance on INSERT, UPDATE, and
  DELETE for `provider_model_policy` and `model_metadata_override`, plus the
  manual mode bump. A direct UPDATE with an unchanged value still advances the
  revision exactly once.
- **Rollback.** A test writes a policy row and then forces an audit insert
  failure in the same transaction (an action longer than the CHECK allows);
  the transaction returns an error, the policy row is absent, and the revision
  is unchanged. The rollback mechanism already exists through
  `Database::with_transaction`; the test proves the composition.
- **Snapshot identity and failure.** Two `snapshot()` calls with no mutation
  return `Arc::ptr_eq` snapshots. A service over a database that has not
  applied v69 returns `RoutingPolicyError::Unavailable`, and
  `EndpointError::RoutingPolicyUnavailable` maps to 503.
- **`Debug`.** The service's `Debug` output names the cached revision and
  contains no display name, actor id, or metadata content.
- **Concurrent readers.** Two readers racing a rebuild each observe a complete
  snapshot with a consistent revision; neither observes a partially built one.
- **Selection boundary guard.** A tooling guard under
  `tests/tooling/` fails when `rust/src/routing/` references
  `RoutingPolicyService`, `Database`, or `crate::db::`, and asserts
  `RoutingRequestFacts::routing_policy` is an `Arc` snapshot rather than a
  service handle. This replaces the original plan's unexecutable "selection
  performs no I/O" assertion with a guard that reads the repository.
- **Reason code.** A candidate-level test asserts a disabled pair is excluded
  with `model_disabled_for_provider` and an enabled pair is not.
- **Admin refusals.** For each mutation class (mode, model-policy set/remove,
  metadata set/remove), a wrong or missing CSRF token writes nothing and a
  non-admin principal is denied.

### Work package F — Close the M001 evidence gaps

Intent: discharge the three gaps the M001 closure named.

Required changes: none beyond A–E.

Acceptance evidence:

- **Discovery end to end.** Start a server with an isolated home and one
  cataloged pair; `GET /v1/models` returns the canonical id in consolidated
  mode and the qualified id in separate mode, with an unchanged response shape.
- **Restart.** Mutate the mode and a pair; stop the process; start it again;
  the next `/v1/models` and the next request observe the stored policy.
- **Revision-read timing.** Record the added per-request snapshot cost against
  the baseline on loopback, labelled local, with the measurement method.

## 8. Failure, cancellation, restart, contention semantics

- A snapshot read or decode failure returns `RoutingPolicyUnavailable` before
  selection on every surface; the request does not proceed.
- One snapshot is resolved per request and reused; a mutation during the
  request changes the next request, not the current one.
- The selector dispatch refuses a disabled pin without issuing the internal
  call and follows its existing bounded fallback, so the parent request still
  receives a typed decision.
- A mutation is one SQLite transaction: rows and audit commit together or not
  at all, and the revision advances only on commit.
- Concurrent admin mutations serialize on the single database gate; the
  revision is monotonic and last-writer-wins per row.
- Restart reloads rows from SQLite; the first request rebuilds the snapshot.
  Reload does not transfer policy state.
- Orphan rows stay tolerated and displayed as orphaned; they are never
  auto-deleted.
- This pass adds no queue, waiter, or permit, so cancellation and generation
  retirement are unchanged.

## 9. Compatibility and migration

- No schema change. v69 remains the latest migration; its SQL, checksum, and
  manifest entries are untouched.
- `/v1/models` keeps its response shape; only the id set changes by mode.
- `models.expose_mode` stays parseable and inert; `routing.strategy` stays
  `quota_fair`-only.
- `RoutingRequestFacts`, `FiniteRequest`, and `CompactAdmittedRequest` keep
  their existing shapes; the snapshot capture is an internal wiring change.
- The admin page gains columns; its routes, CSRF contract, and admin gate are
  unchanged.
- Rollback is a revert of the corrective commit. There is no data migration.

## 10. Required tests

- `rust/tests/routing_policy.rs`: trigger coverage, rollback, same-`Arc`,
  typed failure, `Debug`, concurrent readers, reason code.
- `rust/tests/routing_domain.rs`: the enablement gate and the reason code at
  the candidate level.
- `rust/tests/catalog_refresh.rs` or a focused unit: the pair-order projection
  from the producer's own order.
- `rust/tests/on_prem_admin_ui.rs` and the dashboard inline tests: CSRF and
  role refusals for the five mutation classes; the metadata renderer's
  complete-field and source-tag output.
- `rust/tests/gateway_audit.rs`: no audit row for a refused mutation.
- `tests/tooling/`: the selection-boundary guard.
- No-default parity: the same focused tests under `--no-default-features`.

All Rust suites run with `--test-threads=1`.

## 11. Required verification commands

```bash
cargo fmt --manifest-path rust/Cargo.toml --all -- --check
cargo clippy --manifest-path rust/Cargo.toml --workspace --all-targets -- -D warnings
cargo check --manifest-path rust/Cargo.toml --workspace --all-targets --no-default-features
cargo clippy --manifest-path rust/Cargo.toml --workspace --all-targets --no-default-features -- -D warnings
cargo test --manifest-path rust/Cargo.toml --workspace --all-targets -- --test-threads=1
cargo test --manifest-path rust/Cargo.toml --workspace --all-targets --no-default-features -- --test-threads=1
cargo test --manifest-path rust/Cargo.toml --test routing_policy -- --test-threads=1
cargo test --manifest-path rust/Cargo.toml --test routing_domain -- --test-threads=1
cargo test --manifest-path rust/Cargo.toml --test routing_fail_closed -- --test-threads=1
cargo test --manifest-path rust/Cargo.toml --test catalog_refresh -- --test-threads=1
cargo test --manifest-path rust/Cargo.toml --test on_prem_admin_ui -- --test-threads=1
cargo test --manifest-path rust/Cargo.toml --test gateway_audit -- --test-threads=1
cargo build --manifest-path rust/Cargo.toml --locked --release
uv run python scripts/validate_release_docs.py
uv run pytest tests/tooling/ -q --tb=short
```

## 12. Documentation updates

- `architecture/deep-dive-routing.md`: the audit rule, the selector-dispatch
  capture, and the one-snapshot-per-request statement.
- `architecture/deep-dive-models.md`: only if the metadata projection wording
  changes; the discovery mode contract is unchanged.
- `CHANGELOG.md`: an operator-facing line for the separate-mode and
  compact/selector enforcement correction.
- `plans/registry.md` and the roadmap status table: this milestone's
  registration and, at closure, its disposition.

## 13. Acceptance criteria

- Separate mode lists one `model/provider` id per enabled catalog pair and
  keeps virtual aliases; the admin datalists hold the right identifiers.
- A disabled pair is never selected or dispatched on chat, streaming, compact,
  embeddings, or the selector's internal dispatch, and the exclusion carries
  `model_disabled_for_provider`.
- An unreadable policy store fails each inference surface closed with
  `RoutingPolicyUnavailable` (503); it never routes with an empty policy.
- One snapshot is resolved per request and shared by the selector and the
  concrete request.
- A metadata row shows all four stored fields, the effective upstream value,
  and its source tag; deleting the row restores inheritance; an orphaned row
  says so.
- The deep dive no longer claims that a repeated save writes no audit row.
- Every acceptance item in section 7 has a test or a recorded command, and each
  guard was shown failing on a deliberate perturbation.
- The three M001 evidence gaps are recorded with executed output.

## 14. Stop conditions

Stop and report rather than improvise when:

- the selector fix would require changing the selector protocol, fingerprint,
  or affinity cache;
- the one-snapshot requirement cannot be met without changing the public
  `FiniteRequest` or `CompactAdmittedRequest` shapes;
- the metadata page would need a new catalog write surface or a schema change;
- a fix expands into freshness projection, consolidated-mode filtering, ranks,
  windows, capacity, or any other subsystem;
- an acceptance item cannot be tested without inventing a seam that weakens an
  invariant.

## 15. Closure evidence required

- Implementation commits and the exact baseline they landed on.
- Command output for the full matrix, labelled local or CI truthfully.
- The pair-order regression shown failing on a deliberate swap and passing
  after the fix.
- One test per inference surface proving the disable applies, plus the typed
  503 on an unreadable store.
- The trigger, rollback, same-`Arc`, typed-failure, `Debug`, concurrent-reader,
  reason-code, and admin-refusal evidence.
- The selection-boundary tooling guard, shown failing on a deliberate
  `RoutingPolicyService` reference under `rust/src/routing/`.
- Discovery end to end for both modes, process stop/start, and the recorded
  revision-read timing.
- Documentation and registry updates, including the roadmap status table and
  the M001 closure pointer.

## 16. Handoff notes

- Baseline `69247df7`; the tree carries four pre-existing untracked
  `artifacts/` directories that must stay untracked.
- Rust tests are serial. Strict Clippy and no-default parity are invariants.
- The catalog pair order is `(model_id, provider_id)`. Do not add a pair type;
  fix the consumers and pin the order with a test fed by the producer.
- Do not resolve the policy snapshot twice for a virtual-model request.
- Do not skip audit rows for identical-value saves; correct the sentence
  instead.
- Do not reopen the recorded freshness deviation or consolidated-mode listing.
- No migration, no new configuration key, no wire change.
- Keep one `Status:` line in this plan, one in the roadmap, and one in the
  M001 closure record; the tooling guard treats every such line as a
  declaration.
- Do not edit `plans/implementation/routing-policy-capacity/001-policy-store-and-exposure-modes.md`
  or rewrite the M001 closure matrix.
