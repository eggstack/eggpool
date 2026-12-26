# Public Production Milestone 029 — Closure Status

Status: closed

Source implementation plan:

- `plans/implementation/public-production/029-coordinator-cancellation-billing-ledger-and-public-surface-corrective.md`

Source subsystem roadmap:

- `plans/subsystems/public-production-roadmap.md#milestone-29--coordinator-cancellation-billing-ledger-and-public-surface-corrective-cycle-3`

Repository baseline reviewed: `bfd61a78` (branch `feat/auto-20261217-281a7a49`), schema head v90 SQLite and v91 PostgreSQL; no schema or migration changed.

Implementation commits or pull requests:

- Working-tree change set against `bfd61a78` — the cycle-3 corrective repairs F21–F28 with focused Rust and Python regressions, updates the M029 plan, roadmap, registry, billing architecture and payment-boundary documentation, and closure citation registration, and adds this closure record; no separate implementation commit or pull request precedes this record.

## 1. Executive finding

Milestone 029 is closed. The third post-M028 bug-hunt cycle found eight evidence-backed defects across coordinator cancellation convergence, the billing ledger, public statistics and page validators, public asset digests, and ingress address handling: dropping a coordinator future after durable publication stranded the selection claim, active count, converted reservation, and non-terminal durable rows; settlement ignored an active reservation split once its admission TTL passed; rollup-backed public statistics computed successes as requests minus errors instead of counting only completed and success statuses; directory and shell page validators omitted rendered directory facts and operator asset digests while the asset digest itself hex-encoded the first four raw bytes instead of a SHA-256 prefix; in-period plan adjustments escaped expiry accounting; rail-reference plan-grant replay resolved current plan terms before reading the frozen posting; period bounds accepted malformed text; and IPv4-mapped IPv6 addresses missed geography and trusted-proxy handling. All eight are corrected with path-level regressions. A new `PublishedAttemptGuard` in the finite and streaming coordinators retains an interrupted request command from `Drop` unless an explicit terminal handoff or retry cleanup disarmed it; settlement keeps the active-state guard without an expiry predicate; rollup successes use a portable `CASE` aggregate; validators fold every rendered directory field and logo/favicon presence, digest, and media type, with the asset digest now derived from SHA-256 over the full content; plan adjustments tag the open unexpired period; plan-grant replay answers from the frozen posting before loading plan terms; period bounds require canonical calendar-valid UTC timestamps; and one `canonical_ip` helper maps IPv4-mapped IPv6 to IPv4 for geography and trusted-proxy resolution. All focused and full repository gates pass; focused live PostgreSQL read-compatibility and concurrency checks passed on a disposable local PostgreSQL 17.12 instance. No schema, migration, checksum, configuration leaf, dependency, route, method, wire codec, runtime flavour, transport ceiling, provider architecture, SQLite gate, capacity claim, historical closure, retained M009 evidence JSON, or `scripts/qualification_sbc.py` changed.

## 2. Requirement-to-evidence matrix

| Requirement | Evidence | Result | Notes |
|---|---|---|---|
| F21 — A coordinator future dropped after durable publication converges its claim, active count, reservation, and durable rows | `rust/src/coordinator/publication.rs:321`, `rust/src/coordinator/publication.rs:343`, `rust/src/coordinator/publication.rs:353`, `rust/src/coordinator/publication.rs:364`, `rust/src/coordinator/publication.rs:384`, `rust/src/coordinator/mod.rs:46`, `rust/src/coordinator/finite.rs:1157`, `rust/src/coordinator/finite.rs:2426`, `rust/src/coordinator/finite.rs:2436`, `rust/src/coordinator/streaming/coordinator.rs:488`, `rust/src/coordinator/streaming/coordinator.rs:1225`, `rust/src/coordinator/streaming/coordinator.rs:1539`, `rust/src/coordinator/streaming/coordinator.rs:1549`, `rust/tests/coordinator_c009.rs:188`, `rust/tests/coordinator_c009.rs:790`, `rust/tests/coordinator_c009.rs:1859`, `rust/tests/coordinator_c009.rs:1907` | pass | `PublishedAttemptGuard` owns the published attempt and retains a `FinalizationCommand::Request` with outcome Interrupted, `CoordinatorInterrupted` error class, `pending_response_dropped` release reason, and the claim when dropped while armed; explicit `disarm`, `into_claim`, `into_parts`, and `hand_off` points cover every terminal handoff, and `cleanup_failed_attempt` disarms before awaiting registration. Deterministic holding-provider tests abort finite and streaming request futures after the provider observed the request and assert active count 0, request status `error`, completed request and attempt, one completed attempt, `CoordinatorInterrupted` error class, one reservation released with `pending_response_dropped`, and one provider request. |
| F22 — Settlement converges an expired active split instead of dropping usage | `rust/src/db/domains/billing_ledger.rs:409`, `rust/src/db/domains/billing_write_path_tests.rs:980`, `architecture/deep-dive-billing.md:282`, `docs/payment-boundary.md:69` | pass | `settle_usage` keeps the guarded `state = 'active'` SELECT/UPDATE but drops the expiry predicate, while active holds still exclude expired splits. The regression settles an expired active split, confirms a released or missing split still returns none, and asserts `settled` state, two postings, and the resulting balance. |
| F23 — Rollup-backed public statistics count only completed and success statuses as successes | `rust/src/db/domains/usage.rs:636`, `rust/src/db/domains/usage.rs:638`, `rust/tests/public_site_stats_period.rs:673` | pass | `PUBLIC_PERIOD_ROLLUP_TOTALS_SQL` computes successes with `SUM(CASE WHEN status IN ('success', 'completed') THEN request_count ELSE 0 END)`. The status-variant fixture asserts exact day, week, and month requests, successes, and errors across completed, success, client_error, cancelled, and error rows. |
| F24 — Public page validators fold every rendered directory field and operator asset, with a genuine content digest | `rust/src/server/public_site.rs:926`, `rust/src/server/public_site.rs:1616`, `rust/src/public_site.rs:63`, `rust/src/public_site.rs:944`, `rust/src/public_site.rs:958`, `rust/src/public_site.rs:993`, `rust/src/public_site.rs:1020`, `tests/tooling/test_public_page_validators.py:82`, `tests/tooling/test_public_page_validators.py:98`, `rust/tests/public_site_models.rs:971`, `rust/tests/public_site.rs:2579` | pass | `stamp_directory` folds model_id, display_name, author, context, output, and price; `stamp_shell` folds logo/favicon presence, digest, and media type; `short_digest` now hashes the full content with SHA-256 and `snapshot_digest` reuses the digest prefix without double hashing; `PUBLIC_PRESENTATION_REVISION` is recomputed. Directory edits, asset replacement, and honest-absence fallback change the validator and old validators return the body instead of 304; unit tests cover shared-prefix assets and snapshot changes, and the tooling guard pins the folded markers and revision. |
| F25 — In-period plan adjustments are forfeited with the period grant while off-period adjustments remain | `rust/src/db/domains/billing_ledger.rs:1235`, `rust/src/db/domains/billing_write_path_tests.rs:1177`, `architecture/deep-dive-billing.md:325`, `architecture/deep-dive-billing.md:337` | pass | `apply_adjustment` tags a plan-allowance adjustment with the account's open unexpired period when one exists and leaves off-period adjustments untagged. The regression proves the in-period adjustment is tagged and forfeited at expiry while the off-period adjustment remains balance, with one expiry posting and a zero reconciliation delta. |
| F26 — Rail-reference plan-grant replay uses the frozen posting before current plan terms | `rust/src/db/domains/billing_ledger.rs:1074`, `rust/tests/billing_payments.rs:374`, `architecture/deep-dive-billing.md:320` | pass | `open_plan_period` looks up and row-locks the existing rail-reference grant posting before loading `commercial_plans` and returns its stored amount and period as a replay; the regression edits plan price and grant, replays the original reference successfully, still conflicts on a mismatched rail amount, and leaves one posting. |
| F27 — Plan-period bounds require canonical calendar-valid UTC timestamps | `rust/src/db/domains/billing_ledger.rs:1005`, `rust/src/db/domains/billing_ledger.rs:1014`, `rust/src/db/domains/billing_ledger.rs:1572`, `architecture/deep-dive-billing.md:316` | pass | `valid_period` delegates to `valid_timestamp`, which requires the exact `YYYY-MM-DD HH:MM:SS` shape, a year 1–9999, calendar month/day with leap-year handling, and valid clock fields, plus end strictly after start. Unit tests cover leap-day acceptance and date-only, `T`-separator, slash, month, day, hour, minute, second, trailing-space, and year-zero refusal. |
| F28 — IPv4-mapped IPv6 addresses resolve as IPv4 for geography and trusted proxies | `rust/src/public_geo.rs:136`, `rust/src/public_geo.rs:150`, `rust/src/public_geo.rs:224`, `rust/src/server/auth.rs:655`, `rust/src/server/auth.rs:692`, `rust/src/server/auth.rs:1583` | pass | One `canonical_ip` helper converts IPv4-mapped IPv6 to IPv4 and is applied in geography lookup, trusted-proxy peer and configured-proxy comparison, and forwarded-client resolution. Tests cover mapped address geography, mapped peer and client resolution, and a mapped configured proxy matching an IPv4 peer; existing unmapped tests remain green. |
| No out-of-scope runtime, transport, schema, configuration, dependency, route, protocol, provider, capacity-claim, historical, or SBC change | Section 4 commands and diff checks against `bfd61a78` | pass | Changes are confined to the named coordinator, billing ledger, usage SQL, public-surface, geo/auth, and test modules, the tooling validator guard, the two billing documents, and the planning records; schema heads remain v90/v91; no configuration leaf, route, dependency, runtime flavour, ceiling, provider architecture, SQLite gate, capacity claim, or qualification rerun changed; historical closures, retained M009 evidence JSON, and `scripts/qualification_sbc.py` are untouched. |
| Verification gates pass | Section 4 below | pass | Format check, strict Clippy default and no-default, no-default check, full serial Rust workspace suite, focused tests, live PostgreSQL focused checks, Ruff, Pyright, full tooling suite, release-document validation, and diff checks are recorded with exact outcomes in Section 4. |
| Plan, closure, roadmap, registry, and citation guard agree | `plans/implementation/public-production/029-coordinator-cancellation-billing-ledger-and-public-surface-corrective.md:3`, `plans/subsystems/public-production-roadmap.md:1554`, `plans/subsystems/public-production-roadmap.md:1811`, `plans/subsystems/public-production-roadmap.md:1829`, `plans/registry.md:162`, `plans/registry.md:484`, `tests/tooling/test_closure_record_citations.py:48` | pass | The plan declares `implemented`; the roadmap and registry record public-production M029 closed with this closure link; this record is registered in the closure citation guard. |

## 3. Production implementation evidence

- `rust/src/coordinator/publication.rs` and `rust/src/coordinator/mod.rs`: add `PublishedAttemptGuard`, its explicit handoff/disarm API, its `Drop` retention of an interrupted `FinalizationCommand::Request`, and the crate-internal re-export.
- `rust/src/coordinator/finite.rs` and `rust/src/coordinator/streaming/coordinator.rs`: wrap each published attempt immediately after publication, consume or disarm the guard at every terminal and retry handoff, and make `cleanup_failed_attempt` own its command copy and disarm before awaiting registration.
- `rust/tests/coordinator_c009.rs`: add the deterministic `HoldingProvider` fixture, bounded convergence polling over request/attempt/reservation rows, and finite and streaming abort-after-provider-dispatch regression tests.
- `rust/src/db/domains/billing_ledger.rs`: remove the expiry predicate from settlement while retaining the active-state guard; tag in-period plan-allowance adjustments; read the rail-reference grant posting before resolving plan terms; replace loose period validation with canonical calendar timestamp validation.
- `rust/src/db/domains/billing_write_path_tests.rs` and `rust/tests/billing_payments.rs`: update and add expired-split settlement, adjustment-expiry, replay-after-plan-edit, and rail-amount-conflict regressions.
- `rust/src/db/domains/usage.rs` and `rust/tests/public_site_stats_period.rs`: compute rollup successes from completed and success rows only and add the status-variant period fixture.
- `rust/src/server/public_site.rs` and `rust/src/public_site.rs`: fold all directory fact fields and shell asset facts, replace the first-four-bytes digest with a SHA-256-derived content digest, add digest unit tests, and recompute `PUBLIC_PRESENTATION_REVISION`.
- `tests/tooling/test_public_page_validators.py`, `rust/tests/public_site_models.rs`, and `rust/tests/public_site.rs`: pin the folded validator markers and revision and add directory-edit and asset-change validator regressions.
- `rust/src/public_geo.rs` and `rust/src/server/auth.rs`: add shared IPv4-mapped canonicalization and apply it in geography, trusted-proxy comparison, and forwarded-client resolution, with unit tests.
- `architecture/deep-dive-billing.md` and `docs/payment-boundary.md`: state expired-split settlement, adjustment period tagging and forfeiture, frozen grant replay, and canonical period bounds.

Not implemented by this milestone: changing runtime or transport ceilings, adding schema or migrations, adding configuration leaves, routes, dependencies, or protocol surfaces, reopening closed M009 qualification evidence or historical closure records, changing selector timeout semantics, or modifying accepted ADRs or `scripts/qualification_sbc.py`.

## 4. Verification executed

### Commands run

```bash
cargo fmt --manifest-path rust/Cargo.toml --all -- --check
cargo clippy --manifest-path rust/Cargo.toml --workspace --all-targets -- -D warnings
cargo check --manifest-path rust/Cargo.toml --workspace --all-targets --no-default-features
cargo clippy --manifest-path rust/Cargo.toml --workspace --all-targets --no-default-features -- -D warnings
cargo test --manifest-path rust/Cargo.toml --lib -- --test-threads=1 billing_ledger
cargo test --manifest-path rust/Cargo.toml --lib -- --test-threads=1 billing_write_path
cargo test --manifest-path rust/Cargo.toml --lib -- --test-threads=1 public_geo
cargo test --manifest-path rust/Cargo.toml --lib -- --test-threads=1 ipv4_mapped_peers_and_clients_resolve_as_ipv4
cargo test --manifest-path rust/Cargo.toml --lib public_site::tests
cargo test --manifest-path rust/Cargo.toml --test billing_ledger -- --test-threads=1
cargo test --manifest-path rust/Cargo.toml --test billing_payments -- --test-threads=1
cargo test --manifest-path rust/Cargo.toml --test public_site_stats_period -- --test-threads=1
cargo test --manifest-path rust/Cargo.toml --test public_site_models -- --test-threads=1
cargo test --manifest-path rust/Cargo.toml --test public_site -- --test-threads=1
cargo test --manifest-path rust/Cargo.toml --test coordinator_c009 -- --test-threads=1
cargo test --manifest-path rust/Cargo.toml --test coordinator_finalization -- --test-threads=1
cargo test --manifest-path rust/Cargo.toml --test coordinator_publication -- --test-threads=1
cargo test --manifest-path rust/Cargo.toml --test postgres_read_compatibility -- --ignored --exact --test-threads=1 postgres_read_paths_match_sqlite_semantics
cargo test --manifest-path rust/Cargo.toml --test postgres_concurrency -- --ignored --test-threads=1 --skip postgres_concurrency_case_worker
cargo test --manifest-path rust/Cargo.toml --workspace --all-targets -- --test-threads=1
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
- Focused unit tests: pass — billing_ledger 16 passed; billing_write_path 10 passed; public_geo 6 passed; the mapped peer/client test 1 passed; public-site digest unit tests 2 passed plus the existing public-site unit tests (8 passed total in the filtered run).
- Focused integration suites: pass — billing_ledger 11 passed; billing_payments 9 passed; public_site_stats_period 10 passed; public_site_models 27 passed; public_site 75 passed; coordinator_c009 16 passed; coordinator_finalization 19 passed; coordinator_publication 19 passed.
- Live PostgreSQL focused verification on the disposable local PostgreSQL 17.12 cluster with environment-only connection variables: `postgres_read_paths_match_sqlite_semantics` passed (1 passed); `postgres_concurrency` parent cases passed (13 passed) when the direct-only `postgres_concurrency_case_worker` helper is skipped; selecting that worker directly fails only because it requires the parent-supplied case-environment variable, the pre-existing harness design recorded in the M028 closure.
- Full serial Rust workspace suite: pass — 2,286 passed, 0 failed, 64 ignored across 139 test binaries.
- `uv run ruff format --check scripts/ tests/tooling/`: pass — 126 files already formatted.
- `uv run ruff check scripts/ tests/tooling/`: pass — All checks passed.
- `uv run pyright scripts/`: pass — 0 errors, 0 warnings, 0 informations.
- `uv run pytest tests/tooling/ -q --tb=short --maxfail=1`: pass — 727 passed, 1 skipped in 168.86s.
- `uv run python scripts/validate_release_docs.py`: pass — 7 docs checked, version 0.8.3, targets linux-aarch64, linux-x86_64, and macos-arm64.
- `git diff --check`: pass.
- Historical preservation: `git diff` shows no change to historical closure records, retained M009 evidence JSON, or `scripts/qualification_sbc.py`.

## 5. Invariant review

- **Coordinator publication and finalization:** the finalization supervisor dedupe key remains `(db_request_id, attempt_id)`; a retained command is re-driven on the captured runtime; refusal releases its claim; explicit guard handoffs transfer ownership exactly once; retry cleanup disarms only after its command owns a claim copy; and R004 failed-generation residency is unchanged. A publication worker cancellation still compensates its claim and durable rows, and a returned pending execution drop still retains its terminal command.
- **Billing ledger:** the balance cache equals the posting sum; settlement posts at most one usage per source, keeps the `state = 'active'` transition, and never drives a bucket negative; release never posts; active admission holds still exclude expired rows; in-period plan adjustments are forfeited with the period while off-period adjustments remain bucket credit; a rail-reference replay remains idempotent by account and purpose; and canonical period bounds keep lexicographic SQL time comparison truthful.
- **Public statistics and validators:** the period vocabulary, disclosure bounds, and request-backed day / rollup-backed week-month split remain unchanged; only success status classification changed. Validators stay request-independent, every published figure remains text, and the script-free public surface rules are unchanged; the presentation revision matches the normalized renderer sources.
- **Ingress addresses:** trusted-proxy matching stays exact against configured literal proxies after canonicalizing IPv4-mapped IPv6 to IPv4; forwarded addresses still fall back to the peer when ambiguous or invalid; unmapped IPv4 and IPv6 handling is unchanged.
- **Scope and immutability:** no schema, migration, checksum, configuration leaf, route, method, wire codec, dependency, runtime flavour, transport ceiling, provider architecture, SQLite gate, capacity claim, historical closure, retained evidence JSON, or `scripts/qualification_sbc.py` change.

## 6. Failure and recovery review

- **Coordinator future drop:** dropping the finite or streaming future after publication runs the guard's `Drop` synchronously, which retains an interrupted request command; the supervisor re-drives it and the regression observes the durable request as `error`, the attempt completed with `CoordinatorInterrupted`, the reservation released with `pending_response_dropped`, the active count at zero, and no replay dispatch. A guard refused by an incompatible existing command releases its claim and leaves the durable rows for reconciliation; an explicit handoff or retry cleanup leaves no second command.
- **Settlement and period expiry:** an expired active split settles inside the existing single transaction with the active-state guard, so a conflicting concurrent transition still rolls back every posting; in-period adjustments count in expiry accounting and are written off by the expiry posting while off-period adjustments stay spendable; replay after a plan edit reads the frozen posting and still conflicts when the rail amount disagrees.
- **Public inputs:** canonical timestamp validation rejects malformed or date-only bounds before SQL sees them; validators change whenever a rendered directory fact or operator asset changes, and honest asset absence changes the validator to the fallback; the content digest covers the entire asset rather than a shared signature prefix.
- **Ingress addresses:** IPv4-mapped peers and forwarded clients resolve through the same IPv4 table and trusted-proxy comparison as native IPv4; absence of a match still falls back to the peer.

## 7. Migration and compatibility review

No schema, migration, baseline, checksum, manifest, configuration leaf, dependency, route, method, codec, or public API changed; SQLite head v90 and PostgreSQL head v91 remain. Behavioral corrections are additive or stricter at documented boundaries: expired active splits now settle instead of being ignored, which is the corrected money convergence; plan-period opening accepts only canonical `YYYY-MM-DD HH:MM:SS` bounds; directory and shell validators change values (not response shapes) and clients revalidate normally; asset URLs now carry a full-content digest, so replaced assets receive a new URL and stale cached bytes cannot be served; and IPv4-mapped addresses now match IPv4 geography and trusted-proxy configuration. Rollback removes the guard, SQL changes, validator folding, digest fix, canonicalization, tests, documentation, and planning records with no persistent-data consequence.

## 8. Security review

- No authentication, authorization, CSRF, audit-session, public-route, or disclosure behavior changed.
- The IPv4-mapped canonicalization narrows ambiguity in trusted-proxy and geography matching without widening any trust boundary; forwarded addresses still fall back to the peer when invalid.
- Guard refusal and retention paths log only the secret-free error class; no request body, credential, or provider detail enters diagnostics.
- PostgreSQL connections remain environment-only; focused live checks used a disposable local instance with no DSN or credential in argv, output, reports, or documentation.
- Public validators remain request-independent and the public surface remains script-free; the asset digest derivation adds no client-side behavior.

## 9. Documentation and operations

- `architecture/deep-dive-billing.md` states expired-split settlement, in-period adjustment tagging and forfeiture, frozen rail-reference replay, and canonical UTC period bounds.
- `docs/payment-boundary.md` replaces the expired-split non-settlement statement with the converged settlement rule.
- `plans/implementation/public-production/029-coordinator-cancellation-billing-ledger-and-public-surface-corrective.md` declares `implemented` and records the asset-digest correction found during implementation.
- `plans/subsystems/public-production-roadmap.md` marks public-production M029 closed with this closure link, adds the M029 body and closure note, and keeps the roadmap closed.
- `plans/registry.md` records public-production M029 implemented/closed with this closure link and updates the Public production summary row to M001–M029 closed except M008's recorded condition.
- `tests/tooling/test_closure_record_citations.py` registers this record in `CLOSURE_RECORDS`.
- No operator-facing configuration leaf or operational procedure changed.

## 10. Unresolved findings

| Severity | Finding | Impact | Required action |
|---|---|---|---|
| low | The URL-gated PostgreSQL suites remain environment-dependent; this cycle ran the read-compatibility parent and the concurrency parent cases on a disposable local PostgreSQL 17.12 cluster, while the plain full suite skips the remaining gated tests. | Live PostgreSQL coverage outside the focused run depends on a supplied disposable service; the plain suite records the ignored tests as skipped. | Run the gated PostgreSQL suites where a disposable service is available and treat any mismatch as a new finding with its own evidence. |
| low | Selecting `postgres_concurrency_case_worker` directly without the parent-supplied case environment fails with `NotPresent`; the 13 parent cases pass when the worker helper is excluded. | The direct worker entry is a subprocess helper rather than a standalone test, matching the pre-existing M028 harness design; it is not a regression from this milestone. | Keep selecting the parent cases; treat the helper only as subprocess plumbing. |
| low | Fresh qualification output was not produced; this cycle made no capacity claim and reran no qualification matrix. | Retained qualification evidence remains historical and unchanged. | Run a qualification cycle when fresh measured evidence is required; keep existing capacity claims unchanged until then. |

No critical or high finding is open. No corrective plan is named or open.

## 11. Roadmap disposition

Milestone closed. `public-production` M029 is implemented and closed: a published attempt's claim, active count, reservation, and durable rows converge when the coordinator future is dropped after durable publication; expired active reservation splits settle their usage; rollup-backed public statistics count only completed and success statuses as successes; directory and shell validators fold every rendered directory fact and operator asset fact with a SHA-256-derived content digest; in-period plan adjustments expire with their period; frozen plan-grant replay answers before current plan terms; period bounds require canonical calendar-valid UTC timestamps; and IPv4-mapped IPv6 canonicalizes to IPv4 for geography and trusted proxies. Focused and full repository gates pass; live PostgreSQL read-compatibility and concurrency parent cases passed on a disposable local PostgreSQL 17.12 instance. No schema, migration, configuration, dependency, route, runtime, transport-ceiling, provider, capacity-claim, historical-closure/evidence, or `scripts/qualification_sbc.py` change landed; the roadmap remains closed.

## 12. Registry updates

Applied in the same change set as this record:

- `plans/implementation/public-production/029-coordinator-cancellation-billing-ledger-and-public-surface-corrective.md` declares `implemented`.
- `plans/subsystems/public-production-roadmap.md` marks public-production M029 closed with this closure link, the M029 body, the closure note, and the closed roadmap status.
- `plans/registry.md` records public-production M029 as implemented with this closure link and updates the Public production summary row.
- `tests/tooling/test_closure_record_citations.py` includes this record in `CLOSURE_RECORDS`.
