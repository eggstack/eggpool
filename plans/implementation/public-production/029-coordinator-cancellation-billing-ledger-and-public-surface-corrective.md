# Public Production Milestone 29 — Coordinator cancellation, billing ledger, and public-surface corrective (cycle 3)

Status: implemented

Repository baseline: `bfd61a78` (branch `feat/auto-20261217-281a7a49`), schema head v90 SQLite and v91 PostgreSQL.

Source roadmap:

- `plans/subsystems/public-production-roadmap.md#milestone-29--coordinator-cancellation-billing-ledger-and-public-surface-corrective-cycle-3`
- `plans/subsystems/public-production-roadmap.md#milestone-28--shared-fairness-postgresql-contention-and-lifecycle-corrective-cycle-2`
- `plans/subsystems/public-production-roadmap.md#milestone-27--persistence-qualification-and-guard-corrective-cycle-1`

Improvement references (corrective plan; original plans and closures):

- `plans/implementation/public-production/028-shared-fairness-postgresql-contention-and-lifecycle-corrective.md` and `plans/closure/public-production/028-status.md`
- `plans/implementation/public-production/027-persistence-qualification-and-guard-corrective.md` and `plans/closure/public-production/027-status.md`
- `plans/implementation/public-production/026-overload-backend-busy-mapping-and-scaling-guidance.md` and `plans/closure/public-production/026-status.md`
- `plans/implementation/public-production/015-financial-atomicity-replay-and-hold-expiry-corrective.md` and `plans/closure/public-production/015-status.md`
- `plans/implementation/public-production/009-public-scale-qualification-on-postgresql-and-multi-instance.md` and `plans/closure/public-production/009-status.md`

Long-term requirements:

- `plans/000-long-term-specification.md#2-end-state-invariants-normative` — invariants 4, 13, and 14 keep settlement evidence, fail-closed public gates, and truthful public facts intact.
- `plans/000-long-term-specification.md#5-performance-posture` — no capacity claim changes.
- `plans/001-terminology-and-domain-model.md` — keep persistence, billing, and public-surface vocabulary.

Applicable ADRs:

- Accepted: `plans/adrs/ADR-0014-billing-settlement-record-and-endpoint-contract.md` — settlement evidence and ledger money semantics remain unchanged except the expired-split convergence repair.
- Accepted: `plans/adrs/ADR-0042-shared-persistence-contract-with-interchangeable-backends.md` — shared persistence contract and SQL portability.
- Accepted: `plans/adrs/ADR-0043-multi-instance-public-serving-over-shared-postgresql.md` — shared coordination and finalization ownership.
- Accepted: `plans/adrs/ADR-0039-public-serving-concurrency-is-a-capacity-fact.md` and `plans/adrs/ADR-0040-public-serving-concurrency-supports-no-change.md` — measured ceilings/runtime flavour unchanged.

Primary class: infrastructure

## 1. Objective

Correct the eight evidence-backed defects found in the third post-M028 bug-hunt cycle: keep a published attempt's claim and durable rows converging when the coordinator future is dropped after durable publication, settle an active reservation split even after its admission TTL passed, count only completed/success statuses as public rollup successes, fold every rendered directory field and operator asset digest into the public page validators, include in-period plan adjustments in expiry accounting, replay frozen plan grants before resolving changed plan terms, require canonical calendar-valid period timestamps, and canonicalize IPv4-mapped IPv6 addresses for geography and trusted-proxy resolution. Land regression coverage with no schema, migration, configuration leaf, protocol, route, runtime, transport-ceiling, provider, or capacity-claim change.

## 2. Why this milestone is ready

M009 and M015–M028 are implemented and closed, so the coordinator publication/finalization, billing ledger, public statistics/directory, and ingress-auth surfaces are stable and bounded. Every finding in the cycle-3 audit was reproduced against the current tree. Each repair is locally scoped and testable with focused unit/integration tests, the existing public-site and billing fixtures, deterministic provider fixtures, and the existing serial/gate matrix. No schema migration, new configuration leaf, accepted-ADR change, or external service is required.

## 3. Current implementation evidence and unclosed findings

This corrective plan closes the following findings recorded in the cycle-3 audit. Each finding names why earlier verification missed it:

- **F21 (high) — Dropping a coordinator future after durable publication strands claim, reservation, and durable rows.** `SelectionClaim` has no `Drop` side effects (`rust/src/routing/claim.rs`); `PublishedAttempt` owns the claim (`rust/src/coordinator/publication.rs`), and the finite loop (`rust/src/coordinator/finite.rs`) and streaming loop (`rust/src/coordinator/streaming/coordinator.rs`) hold it across provider submission, body reads, failure effects, retries, and terminal construction. Dropping the future there (the semantic selector timeout at `rust/src/coordinator/semantic.rs` with default `selector_timeout_s = 2.0` is a concrete trigger) strands the claim's active count/reservation and leaves request/attempt/reservation rows non-terminal until restart. Earlier cancellation tests covered publication-worker cancellation and returned-execution drop paths, not coordinator-future abort after provider dispatch.
- **F22 (high) — Expired reservation split settlement silently drops usage.** `rust/src/db/domains/billing_ledger.rs` filters settlement SELECT/UPDATE by `state = 'active' AND expires_at > datetime(now)` and returns `Ok(None)` when the 900-second admission TTL has passed, even though streams can outlive it and delayed finalization/restart recovery can exceed it. `active_holds` excludes expired rows, `release_split` has no expiry predicate, and startup reconciliation only releases splits for `interrupted` requests, so an expired active split stays active indefinitely while its usage is never posted. Earlier verification exercised only live splits and documented expired splits as an intentional no-op.
- **F23 (medium) — Rollup-backed public statistics overstate successes.** `PUBLIC_PERIOD_ROLLUP_TOTALS_SQL` in `rust/src/db/domains/usage.rs` computes successes as `SUM(request_count) - SUM(error_count)`, counting `client_error`, `cancelled`, and historical `completed` statuses incorrectly, while the request-backed query counts only `status = 'completed'`. Earlier tests compared rollup totals with legacy projections that used the same subtraction and omitted week/month successes.
- **F24 (medium) — Public page validators omit rendered non-request inputs.** `rust/src/server/public_site.rs::stamp_directory` folds only `model_id`, `context`, and `price`, omitting `display_name`, `author`, and `output` rendered by `render_model_directory`; `stamp_shell` omits the snapshot's logo and favicon digests rendered by `render_shell` as `/site/static/.../{digest}` URLs. Earlier validator tests covered offering/tariff/state edits but not directory fact-field edits or asset digest changes. While adding the shell asset test, `rust/src/public_site.rs::short_digest` was also found to hex-encode the first four raw bytes instead of the documented SHA-256 prefix, so two operator assets sharing a file-signature prefix produced the same digest, the same validator, and the same `/site/static/.../{digest}` URL.
- **F25 (medium) — Plan-allowance adjustments escape expiry accounting.** `rust/src/db/domains/billing_ledger.rs::apply_adjustment` posts `PlanAllowance` adjustments with `period_id = None`, and `expire_due_periods` computes `used` only from postings tagged with the expiring `period_id`. A positive in-period adjustment therefore survives expiry as an unspendable balance between periods (zero rollover). Earlier expiry tests covered usage postings only.
- **F26 (medium) — Plan-grant replay conflicts after plan terms change.** `rust/src/db/domains/billing_ledger.rs::open_plan_period` loads the current `commercial_plans` row and resolves the grant before looking up the existing rail-reference posting and comparing its amount, so a replay after a plan edit (or removal) returns `GrantConflict` or `UnknownAccountOrPlan` despite a frozen period and posting. Earlier replay tests edited nothing after the first grant.
- **F27 (low) — `valid_period` accepts malformed bounds.** `rust/src/db/domains/billing_ledger.rs::valid_period` checks only non-empty, length <= 32, and lexicographic `end > start`; SQL compares the text bounds against `datetime('now')`, so values such as `zzzz` sort after timestamps and never expire or admit incorrectly. Earlier unit tests used date-only strings and accepted the loose comparison.
- **F28 (low) — IPv4-mapped IPv6 misses geo and trusted-proxy handling.** `rust/src/public_geo.rs::country_for` matches mapped addresses against the IPv6 table (which has no `::ffff:` ranges), and `rust/src/server/auth.rs::trusted_proxy`/`trusted_client_ip` compare exact `IpAddr` values. Mapped peers or forwarded clients therefore miss configured IPv4 trusted proxies and return no country. Earlier tests used only unmapped addresses.

## 4. Invariants that must not regress

- Overload `BackendBusy` mapping stays publication/finalization-only: `EndpointError::BackendBusy` = HTTP 503 + `Retry-After: 5` + stable `service_busy` secret-free body.
- Finalization supervisor dedupe keys stay `(db_request_id, attempt_id)`; retained commands are re-driven on the captured runtime; refusal releases the claim; R004 failed-generation residency remains unchanged.
- A publication worker cancellation still compensates claim and durable rows; a returned pending execution drop still retains its terminal command.
- Billing ledger balance cache equals posting sum; a split settlement posts at most one usage per source; a shortfall never drives a bucket negative; release never posts; admission holds exclude expired rows.
- Public statistics disclosure bounds, period vocabulary, and the request-backed day / rollup-backed week-month split remain unchanged; only status classification changes.
- Public page validators stay request-independent, every published figure remains text, and the script-free public surface rules remain unchanged.
- `PUBLIC_PRESENTATION_REVISION` stays a pinned digest of the normalized renderer sources.
- Trusted-proxy matching stays exact against configured literal proxies; forwarded addresses still fall back to the peer when ambiguous/invalid, and IPv4 handling is unchanged.

## 5. Scope

### In scope

- RAII published-attempt guard and deterministic finite/streaming post-publication abort tests.
- Settlement of expired active splits, regression tests, and billing doc corrections.
- Rollup success SQL correction and status-variant public statistics test.
- Directory and shell validator input folding, presentation revision bump, behavioral tests, and tooling guard.
- Plan-adjustment period tagging, expiry regression tests, and docs.
- Plan-grant replay lookup ordering and replay-after-plan-edit tests.
- Canonical timestamp validation for plan periods and unit tests.
- Shared IPv4-mapped canonicalization for geo/auth and unit tests.
- Plan/closure records, roadmap, registry, and closure citation registration.

### Explicitly out of scope

- Any schema or migration change, new configuration leaf, route, response shape, provider, transport, runtime flavour, or capacity claim.
- Reopening closed M009 qualification evidence or historical closure records.
- Broad refactors of coordinator, billing, public-site, or auth ownership.
- Changing selector timeout semantics or semantic-router design.

## 6. Required production changes

- `rust/src/coordinator/publication.rs` + `rust/src/coordinator/mod.rs`: add `PublishedAttemptGuard` owning a `PublishedAttempt` and a `FinalizationSupervisor`; on armed drop retain `FinalizationCommand::Request` with `FinalizationOutcome::Interrupted`, `error_class = CoordinatorInterrupted`, `release_reason = pending_response_dropped`, and the claim; expose explicit disarm/into-claim/into-parts/hand-off methods.
- `rust/src/coordinator/finite.rs` and `rust/src/coordinator/streaming/coordinator.rs` (and helpers): construct the guard immediately after publication, pass it mutably to `cleanup_failed_attempt` (disarm before awaiting registration), disarm at every terminal `pending_terminal`/`pending_stream` handoff, and disarm before returning retry `None` from streaming helpers.
- `rust/src/db/domains/billing_ledger.rs`: remove the expiry predicate from settlement SELECT/UPDATE while retaining `state = 'active'` and active-hold expiry; tag `Bucket::PlanAllowance` adjustments with the account's open unexpired period when one exists; look up an existing rail-reference grant posting before loading/resolving the current plan; replace `valid_period` with canonical `YYYY-MM-DD HH:MM:SS` calendar validation.
- `rust/src/db/domains/usage.rs`: change rollup success aggregation to `SUM(CASE WHEN status IN ('success','completed') THEN request_count ELSE 0 END)`.
- `rust/src/server/public_site.rs`: fold `display_name`, `author`, `context`, `output`, and `price` (all `ModelFactLine` fields) in `stamp_directory`; fold logo/favicon digest and media type (including absence) in `stamp_shell`; recompute `PUBLIC_PRESENTATION_REVISION`. `rust/src/public_site.rs::short_digest` derives the eight-character digest from SHA-256 over the full content (with `snapshot_digest` reusing the digest prefix without re-hashing).
- `rust/src/public_geo.rs` + `rust/src/server/auth.rs`: add a shared `canonical_ip` helper converting IPv4-mapped IPv6 to IPv4 and apply it in geo lookup, trusted-proxy comparison (both peer and configured proxy), and forwarded-client resolution.
- `plans/`, `architecture/deep-dive-billing.md`, `docs/payment-boundary.md`, and `tests/tooling/test_public_page_validators.py` updates required by the above.

## 7. Ordered work packages

### Work package A — Coordinator publication guard (F21)

Intent: no coordinator future drop after durable publication strands a claim or durable row.

Required changes: `PublishedAttemptGuard`; wire into finite loop, streaming loop, cleanup helpers, and streaming pre-handoff helpers; add deterministic abort tests after provider dispatch for finite and streaming paths.

Acceptance evidence: aborting the request future after the provider observed the request leaves active request count 0, request status terminal (`error`), attempt `completed_at` set, reservation not active, and no extra provider request; all existing cancellation/publication/finalization tests pass.

### Work package B — Billing ledger corrections (F22, F25, F26, F27)

Intent: ledger settlement, adjustment expiry, grant replay, and period validation converge and reject malformed input.

Required changes: settlement expiry predicate removal; adjustment period tagging; replay lookup before plan resolution; canonical timestamp validator; docs updates.

Acceptance evidence: expired active split settles with debit/shortfall and `settled` state; in-period plan adjustment is forfeited at expiry while off-period adjustment remains; rail-reference replay succeeds after plan terms change and still conflicts on rail-amount mismatch; malformed/date-only bounds refused and leap-year accepted.

### Work package C — Public statistics and validators (F23, F24)

Intent: public figures and validators are exact and complete.

Required changes: rollup success SQL; directory fact folding; shell asset folding; presentation revision update; behavioral tests and tooling guard.

Acceptance evidence: status-variant fixture yields exact day/week/month successes; catalog display_name/author/limit changes and logo/favicon changes alter the corresponding page validator; old validator does not return 304; tooling validators guard and revision test pass.

### Work package D — IPv4-mapped canonicalization (F28)

Intent: mapped IPv6 addresses behave as their IPv4 addresses in geo and trusted-proxy handling.

Required changes: shared canonicalization helper applied in `public_geo` and `auth`.

Acceptance evidence: `::ffff:8.8.8.8` resolves to US; a mapped peer matches a configured IPv4 trusted proxy (and mapped proxy entry matches IPv4 peer); forwarded mapped client is returned as IPv4 for throttling/country; existing unmapped tests still pass.

## 8. Failure, cancellation, restart, contention semantics

- Guard drop runs synchronously in `Drop`, retains the command through the supervisor's existing keyed pending queue, and re-drives on the captured runtime; if retention is refused, the refusal releases the claim and the durable row remains for startup reconciliation. Guard disarm points are explicit and occur only when another owner already holds the command/claim or after a retry cleanup owns the attempt row.
- A cancelled `register` inside `cleanup_failed_attempt` leaves the command supervisor-owned because the guard disarms only after the command owns its claim copy and registration retains synchronously on first poll.
- Expired-split settlement keeps the guarded `state = 'active'` transition and single-transaction posting; a conflicting guard still rolls back all postings.
- No new lock ordering, schema, or migration: adjustment period lookup uses the existing account lock; replay lookup stays inside the existing transaction; timestamp validation is pure.
- Validator folding remains request-independent; asset absence is folded distinctly from presence.

## 9. Compatibility and migration

No schema, migration, checksum, config leaf, route, or protocol change. Existing rows remain readable. Plan-period opening becomes stricter: canonical `YYYY-MM-DD HH:MM:SS` is the only accepted new bound format, matching the dashboard placeholder and all existing fixtures. Expired active splits now settle when finalized instead of being ignored; this is a corrected convergence of existing money semantics. Public validators change values (not response shape) for directory/shell inputs and the presentation revision; clients receive a new strong validator and revalidate normally.

## 10. Required tests

- `rust/tests/coordinator_c009.rs`: deterministic finite and streaming abort-after-provider-observed regression tests using a holding local provider and bounded polling on observable rows/counters.
- `rust/src/db/domains/billing_write_path_tests.rs`: expired-split settlement test update; in-period and off-period plan adjustment expiry test.
- `rust/src/db/domains/billing_ledger.rs` unit tests: canonical period validation, malformed/leap-year cases.
- `rust/tests/billing_payments.rs`: plan-grant replay after plan terms change (and mismatch conflict).
- `rust/tests/public_site_stats_period.rs`: status-variant rollup/request fixture asserting exact day/week/month successes.
- `rust/tests/public_site_models.rs`: directory validator changes on catalog display name, author map, and limits edits.
- `rust/tests/public_site.rs`: shell validator changes when logo/favicon assets change; old validator yields 200.
- `rust/src/public_geo.rs` + `rust/src/server/auth.rs` unit tests: mapped IPv4 geo and trusted-proxy/client handling.
- `rust/src/public_site.rs` unit tests: short and snapshot digests cover the full content, not a shared prefix.
- `tests/tooling/test_public_page_validators.py`: pin folded directory fields, asset digests, and revision.
- Run with `--test-threads=1`; no fixed sleeps or yield-count guesses for correctness/cancellation synchronization.

## 11. Required verification commands

```bash
cargo fmt --manifest-path rust/Cargo.toml --all -- --check
cargo clippy --manifest-path rust/Cargo.toml --workspace --all-targets -- -D warnings
cargo check --manifest-path rust/Cargo.toml --workspace --all-targets --no-default-features
cargo clippy --manifest-path rust/Cargo.toml --workspace --all-targets --no-default-features -- -D warnings
cargo test --manifest-path rust/Cargo.toml --workspace --all-targets -- --test-threads=1
uv run ruff format --check scripts/ tests/tooling/
uv run ruff check scripts/ tests/tooling/
uv run pyright scripts/
uv run pytest tests/tooling/ -q --tb=short --maxfail=1
uv run python scripts/validate_release_docs.py
git diff --check
```

Plus focused targets: `coordinator_c009`, `coordinator_finalization`, `coordinator_publication`, `billing_ledger`, `billing_payments`, `public_site`, `public_site_models`, `public_site_stats_period`, and the tooling guard tests for closure citations, plan status, milestone identifiers, PostgreSQL gating/portability, and public page validators. Run live PostgreSQL checks only if shared SQL or coordination code changes make them relevant; this plan changes shared SQL in `usage.rs` only (portable CASE/SUM) and `billing_ledger.rs` (SQLite billing path), so record any live PG checks actually run.

## 12. Documentation updates

- `architecture/deep-dive-billing.md`: expired active splits settle; in-period plan adjustments are tagged with the open period and count in expiry accounting; off-period adjustments remain bucket credit; plan-grant replay uses the frozen posting before resolving current plan terms; period bounds are canonical UTC timestamps.
- `docs/payment-boundary.md`: replace the expired-split non-settlement statement with the converged settlement rule.
- `plans/subsystems/public-production-roadmap.md`, `plans/registry.md`, and `tests/tooling/test_closure_record_citations.py`: register M029 and its closure.

## 13. Acceptance criteria

- Every finding F21–F28 has a production fix and a regression test that fails at baseline and passes on the repaired tree.
- No schema/migration/config/protocol/route/transport/runtime/capacity-claim change is introduced.
- Strict Clippy, no-default check/clippy, full serial Rust suite, Ruff, Pyright, full tooling pytest, release-doc validation, and `git diff --check` pass with actual results recorded in the closure record.
- No unresolved critical/high finding remains at closure.

## 14. Stop conditions

Stop and report rather than improvise when: a guard disarm point cannot be made ownership-safe without changing finalization semantics; the expired-split change conflicts with another settlement/reconciliation invariant; validator folding requires a schema or protocol change; a fix requires an architecture decision, new dependency, or migration; repository evidence contradicts a canonical invariant; scope expands into another subsystem.

## 15. Closure evidence required

The M029 closure record (`plans/closure/public-production/029-status.md`) must contain the twelve-section template, exact commands and actual results, per-finding evidence for F21–F28, invariant review, failure/cancellation/restart review, compatibility/security review, docs review, any unresolved findings with severity, and registry/roadmap updates applied in the same commit.

## 16. Handoff notes

- Serial Rust tests only; `--test-threads=1`.
- The public presentation revision is computed from normalized `rust/src/public_site.rs`, `rust/src/server/public_site.rs`, and `rust/src/server/member_surface.rs` after dropping lines containing `PUBLIC_PRESENTATION_REVISION`; update it whenever the renderer/server changes.
- The disposable PostgreSQL cluster is not required for this plan; do not invent live-PostgreSQL results.
- Do not change historical closures, M009 evidence JSON, `scripts/qualification_sbc.py`, or accepted ADRs.
