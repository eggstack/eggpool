# Public Deployment Milestone 014 — Closure Status

Status: closed

Source implementation plan:

- plans/implementation/public-deployment/014-funding-source-rate-tiers.md

Source subsystem roadmap:

- plans/subsystems/public-deployment-roadmap.md#milestone-14--funding-source-rate-tiers-and-member-directed-spend-order

Applicable decision: plans/adrs/ADR-0016-member-directed-spend-order-and-funding-source-rate-tiers.md (accepted; ADR-0015 decision 2 is superseded).

Repository baseline reviewed: 4d7c41dc184c4b28f7fc8a9679cab3683258dd72 on feat/routing-exposure-provider-family-correction. The source plan records its historical implementation baseline as 941b5403504701fa3b8b6fefe12fbd184d3d92cb.

Implementation commits or pull requests:

- abbc3966dd226a7e8cd0fa4e7fe44ae1825db0c4 — aggregate public-deployment M012 through M017 implementation. The inspected commit includes M014's plan, v78 migration, runtime, documentation, and tests; no separate M014-only commit was identified.
- e1f06dfbe73a6cd87ceba5ee5fe25889f9d62378 — the M014 corrective pass: the member-directed spend order, the rate source taken from the funding source the ledger split moved, and the administrator projection correction.

The source plan's historical statement that no commit exists conflicts with the current Git history. This record reports the observed aggregate commit and the later corrective commit, and does not attribute a standalone commit to M014. This closure pass created no commit of its own.

## 1. Executive finding

M014 is closed. The source-selection corrective is implemented and its focused publication and administrator-UI targets executed successfully. Publication now derives the ceiling set from the split that actually moved money; a zero-hold split selects the prepaid/member set and does not increment the funding-source disagreement counter. The admin roster reads the stored spend preference only for members and renders administrators as Not applicable.

The one accepted residual is ADR-0016 §6: the pre-body minute/second rate buckets use a predicted funding source and may mis-tier one request when prediction and the eventual split disagree; money and concurrency remain authoritative. The middleware still invokes that prediction before body collection for attributable members when accounting is enabled, including requests later found to have a zero hold. The free-request integration exercises publication with no prediction supplied, so it proves split-based tiering and a silent disagreement counter there, not that ingress skips its pre-body prediction. This bounded distinction is recorded in §10 rather than hidden.

## 2. Requirement-to-evidence matrix

| Requirement | Evidence | Result | Notes |
|---|---|---|---|
| Append-only schema, preference constraints, split order, checksum and manifest | Migration v78; database_compatibility (15 passed) | pass | Fresh and populated v74→v80 upgrade paths and malformed preference constraints are covered. |
| Plan-first compatibility and prepaid-first split/settlement | billing unit tests (49 passed); billing_ledger (9 passed) | pass | Tests cover prepaid-first debit, plan fallback, shortfall and settlement from the stored split. |
| Lazy expiry; admitted order survives expiry and database reopen | expiry_and_restart_keep_an_admitted_order_for_settlement_then_default_new_admissions | partial | The test closes/reopens SQLite and checks in-flight order; it is not a server process stop/start test. |
| Plan/prepaid ceiling selection, fallback designation, authorization unchanged, and one shared concurrency pool | on_prem_model_policy (11 passed); coordinator_publication (19 passed); mixed_source_admissions_share_one_pool_and_enforce_the_funding_source_tier | pass | The executed integration target verifies source-specific ceilings, shared active reservations, refusal without durable-row growth, and a zero-cost member at the prepaid ceiling of 8 with split totals (8, 0, 0). |
| Split is authoritative for publication tier; zero hold selects prepaid set and does not count a disagreement | publication.rs::rate_source_for_split and disagreement gate; coordinator_publication (19 passed) | pass | The executed zero-hold integration passes no predicted source into PublicationInput; it does not exercise middleware's pre-body prediction. |
| Pre-body rate prediction is avoided for free requests; prediction/split mismatch is exercised end to end | middleware.rs:685-690; coordinator_publication direct-publication test | partial | Middleware still predicts before body collection whenever accounting is enabled and the member is attributable. The direct publication test cannot establish an ingress skip or mismatch case; ADR-0016 §6 accepts the bounded rate-budget mismatch. |
| Added indexed-read cost is measured | parent-supplied five-repeat, 50,000-iteration SQLite measurement | pass | 0.687 µs/iteration baseline and 1.095 µs with prediction, about 0.41 µs marginal; this is not end-to-end request latency. |
| Member preference form, acknowledgement, CSRF, expiry display, isolation | billing_payments (8 passed) and billing unit render tests | pass | Member session, acknowledgement and CSRF paths are covered. |
| Read-only admin member preference, expiry and acknowledgement visibility | admin.rs:365-372; render/admin.rs:14, 93-140; on_prem_admin_ui (22 passed) | pass | Preference is queried only for role=member; administrator renders Not applicable. |
| Operator prepaid-tier designation and authorization guard | on_prem_model_policy (11 passed) | pass | Designation override/clear and unchanged model authorization are covered. |
| No new config surface and plan-status consistency | named config-surface guard (2 passed); plan-status guard (3 passed) | pass | Focused tooling files only. |
| Full serial workspace tests and full tooling suite | Not run in the original M014-focused command list; parent full-matrix results are recorded in §4. | pass | The original focused verification omitted these suites; the parent’s later full serial workspace and tooling run recorded in §4 passed. |
| Required admin UI target | on_prem_admin_ui (22 passed) | pass | Earlier environmental failure from a concurrent EggPool control-socket reload was isolated; current focused target is green. |
| Required documentation deltas | docs and architecture references in §9; no new public response reason | pass | Existing M014 docs and migration inventory remain in place; this corrective required no new public response vocabulary. |

## 3. Production implementation evidence

| Owner | Evidence |
|---|---|
| Durable preference and snapshots | Migration v78; billing ledger split, settlement and preference storage. Each reservation split records the spend order and settlement uses that snapshot. |
| Ceiling candidates and authorization | model_policy.rs owns plan/prepaid candidates and the resolver; prepaid designation falls back to the member's profile, while model authorization stays on the plan assignment. |
| Rate prediction and publication | middleware.rs performs the pre-body prediction; publication.rs::rate_source_for_split selects the actual split's source for the publication ceiling, and the disagreement counter is gated on money actually moving. A zero hold selects the prepaid set and is not counted as a funded disagreement. |
| Member surface | Billing handler/render paths own the preference form, acknowledgement, duration and expiry state. |
| Admin surface | admin.rs reads BillingService::spend_preference only for role=member; render/admin.rs presents the read-only facts. Administrators have no spend-preference lookup and render Not applicable. |
| Tests | billing_ledger.rs, billing_payments.rs, coordinator_publication.rs, on_prem_model_policy.rs, on_prem_admin_ui.rs, on_prem_budgets.rs, on_prem_plans.rs, and database_compatibility.rs. |

## 4. Verification executed

### Commands run

The following focused commands and results were executed by the implementation/corrective verification and supplied for this closure update. This record-only pass did not rerun them. Rust test commands were serial.

```bash
cargo test --manifest-path rust/Cargo.toml --test billing_ledger -- --test-threads=1
cargo test --manifest-path rust/Cargo.toml --test billing_payments -- --test-threads=1
cargo test --manifest-path rust/Cargo.toml --test coordinator_publication -- --test-threads=1
cargo test --manifest-path rust/Cargo.toml --test on_prem_budgets -- --test-threads=1
cargo test --manifest-path rust/Cargo.toml --test on_prem_plans -- --test-threads=1
cargo test --manifest-path rust/Cargo.toml --test on_prem_admin_ui -- --test-threads=1
cargo test --manifest-path rust/Cargo.toml --test on_prem_model_policy -- --test-threads=1
cargo test --manifest-path rust/Cargo.toml --test database_compatibility -- --test-threads=1
cargo test --manifest-path rust/Cargo.toml --lib billing:: -- --test-threads=1
uv run pytest tests/tooling/test_plan_status_consistency.py -q --tb=short --maxfail=1
uv run pytest tests/tooling/test_config_surface_authority.py -q --tb=short --maxfail=1
cargo fmt --manifest-path rust/Cargo.toml --all -- --check
cargo clippy --manifest-path rust/Cargo.toml --workspace --all-targets -- -D warnings
cargo clippy --manifest-path rust/Cargo.toml --workspace --all-targets --no-default-features -- -D warnings
cargo check --manifest-path rust/Cargo.toml --workspace --all-targets --no-default-features
```

### Results

- billing_ledger: 9 passed; billing_payments: 8; coordinator_publication: 19; on_prem_budgets: 42; on_prem_plans: 15; on_prem_admin_ui: 22; on_prem_model_policy: 11; database_compatibility: 15; billing unit tests: 49.
- The two focused tooling guards passed: 3 plan-status tests and 2 config-surface tests.
- Formatting and default-feature workspace Clippy exited 0. Workspace no-default-features check and Clippy also exited 0 in the supplied M012 corrective verification on the same working tree.
- The earlier admin-UI failure (21 passed, 1 failed) was caused by another EggPool instance answering the process-global control-socket reload. The current focused admin target is green at 22 passed.
- The focused command list does not include a standalone `spend_source_tests` invocation; the parent subsequently ran the full workspace serial suite, recorded below.

### Parent-verified full matrix

#### Commands run

~~~bash
cargo fmt --manifest-path rust/Cargo.toml --all -- --check
cargo clippy --manifest-path rust/Cargo.toml --workspace --all-targets -- -D warnings
cargo clippy --manifest-path rust/Cargo.toml --workspace --all-targets --no-default-features -- -D warnings
cargo check --manifest-path rust/Cargo.toml --workspace --all-targets --no-default-features
cargo test --manifest-path rust/Cargo.toml --workspace --all-targets --no-fail-fast -- --test-threads=1
uv run pytest tests/tooling/ -q --tb=short
uv run ruff format --check scripts/ tests/tooling/
uv run ruff check scripts/ tests/tooling/
uv run pyright scripts/
uv run python scripts/validate_release_docs.py
~~~

#### Results

- `cargo fmt --all -- --check`: exit 0.
- Strict workspace Clippy, default features: exit 0.
- Strict workspace Clippy, `--no-default-features`: exit 0.
- Workspace `cargo check --no-default-features`: exit 0.
- Full serial workspace suite (`--no-fail-fast -- --test-threads=1`): exit 0; 109 test-result lines; 1661 passed, 0 failed, 2 ignored.
- Tooling suite (`uv run pytest tests/tooling/ -q --tb=short`): exit 0; 384 passed, 1 skipped.
- `uv run ruff format --check scripts/ tests/tooling/`: exit 0; 91 files already formatted.
- `uv run ruff check scripts/ tests/tooling/`: exit 0; All checks passed!
- `uv run pyright scripts/`: exit 0; 0 errors, 0 warnings, 0 informations.
- `uv run python scripts/validate_release_docs.py`: exit 0; `{"docs_checked": 7, "production_release": "published 0.8.3", "python_reference": "historical external artifacts", "status": "pass", "targets": ["linux-aarch64","linux-x86_64","macos-arm64"], "version": "0.8.3"}`.

## 5. Invariant review

- The ledger split remains the authority for money; settlement reads the snapshotted order. The focused ledger tests verify prepaid-first, plan fallback, shortfall and non-negative balances.
- Publication derives its ceiling from the actual split: a plan-funded request uses plan tier, a prepaid-funded request uses prepaid tier, and a zero hold uses prepaid tier. One active reservation pool is counted across both sources; the new integration target exercises source-specific limits and no-row refusals.
- Model authorization remains tied to the plan profile, not the selected funding tier. Member preference can choose only between operator-set ceilings.
- The member admin fact is read-only and role-gated. No preference secret or write affordance is introduced.
- Rate buckets run before body collection and use the predicted source by ADR-0016 §6; any disagreement is bounded to a request's minute/second budget. Money and concurrency remain split-authoritative.

## 6. Failure and recovery review

- The ledger tests cover settlement postings, fallback and shortfall. The executed mixed-source publication test checks that over-ceiling refusals add no request, attempt, reservation or routing rows; zero-hold admissions leave all split totals at zero.
- Preference writes and refusals retain the existing transaction, session, CSRF and acknowledgement behavior. Admin read failures retain the existing degraded response.
- Expiry evidence closes/reopens SQLite and proves an admitted split retains its order while later admission returns to auto. No operating-system process stop/start test is claimed.
- The pre-body rate-source prediction may disagree with the later split. Per ADR-0016 §6 this can affect only one request's minute/second budget; it cannot alter money or the shared concurrency ceiling. The disagreement counter is process-local and increments only for a funded split with a differing prediction.

## 7. Migration and compatibility review

Migration 78 is append-only and has a checksum entry in rust/assets/db/migrations/checksums.json. The runtime migration inventory is v1-v81. database_compatibility passed 15 tests, including fresh migration, malformed spend-preference constraints, and upgrade of a populated v74 database. No configuration leaf was introduced; the focused config-surface authority test passed. The old overflow endpoint remains and its auto/plan_only equivalence is covered by billing_payments. No downgrade or rollback path was tested.

## 8. Security review

Member HTTP fixtures verify account-scoped session use, CSRF refusal, acknowledgement enforcement, and isolation between two members' billing pages. The preference stores only its enum, expiry, and acknowledgement time. The admin roster now displays only those preference facts, read-only, and leaves administrator rows not applicable; the focused tests also assert that a different member's row does not receive the preference. The current supplied admin UI target runs successfully (22 passed); earlier compile-blocked attempts were superseded by that result. No new secret-bearing preference fields or write affordance are introduced. The prepaid designation is an operator action and policy tests cover its resolution. No separate browser, penetration, or timing audit was performed.

## 9. Documentation and operations

The planned documentation changes remain present in docs/payment-boundary.md, docs/deployment.md, architecture/deep-dive-billing.md, architecture/deep-dive-on-prem-user-access.md, docs/api-reference.md, AGENTS.md, and CHANGELOG.md as described in the prior record. The corrective added a read-only administrator roster projection; no public API reason vocabulary or new config surface was introduced.

The parent-supplied SQLite measurement for the additional prediction read is 0.687 µs/iteration baseline versus 1.095 µs with prediction across five 50,000-iteration runs (about 0.41 µs marginal); it is a query microbenchmark, not end-to-end request latency. The accepted prediction/split boundary remains process-local and secret-free.

### 9a. Corrective documentation note

No documentation file was changed in this corrective pass. ADR-0016 remains accepted and immutable; its section 6 already states the predicted-source limit and the bounded rate-budget consequence. The source plan's zero-hold no-prediction statement is not established end-to-end by the direct publication test: middleware still predicts before body collection. This distinction is recorded in §2 and §10; reconciling the plan wording with the accepted ADR is a plan/ADR-owner action, not a documentation edit made here.

## 10. Unresolved findings

| Severity | Finding | Impact | Required action |
|---|---|---|---|
| medium | Accepted, recorded residual of ADR-0016 §6: the pre-body funding-source prediction selects only the minute/second rate bucket and may disagree with the eventual split. Middleware still predicts for attributable, accounting-enabled requests before it can know whether the request will have a zero hold. | A prediction/split disagreement may mis-tier one request’s minute or second budget; money and the shared concurrency pool remain authoritative. The disagreement counter does not count a zero-hold request because the split has no funding source. | Retain the secret-free counter for funded disagreements. If changing prediction timing or skipping free requests, reconcile the implementation-plan wording with ADR-0016 §6 and add an ingress-level test for prediction, mismatch, and free-request behavior; no money/concurrency change is required by this accepted residual. |
| low | No process-level stop/start test was run; current expiry evidence closes and reopens SQLite in one process. | The durable timestamp behavior is covered, but the plan's exact process restart scenario is not directly exercised. | Run a process-level expiry-across-restart check in a later authorized verification pass. |

No critical or high-severity finding remains; the medium rate-budget behavior is explicitly accepted by ADR-0016 §6.

## 11. Roadmap disposition

M014 is closed with the accepted ADR-0016 §6 residual recorded above. The corrective admin projection and split-based publication tier are implemented, focused corrective targets pass, and the parent-verified full workspace and tooling matrices in §4 are green. The accepted residual cannot mis-charge money or bypass the shared concurrency ceiling. The process-level restart scenario remains an explicit evidence follow-up.

## 12. Registry updates

The parent session reconciled plans/registry.md and the roadmap section-12 cell in the same change set. This worker edited neither shared file.
