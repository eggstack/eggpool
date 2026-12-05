# Public Deployment Milestone 010 — Closure Status

Status: conditionally closed

Source implementation plan:

- `plans/implementation/public-deployment/010-operator-payment-boundary-and-auto-top-up.md`

Source subsystem roadmap:

- `plans/subsystems/public-deployment-roadmap.md#milestone-10--operator-payment-boundary-and-auto-top-up`

Repository baseline reviewed: `4d7c41dc184c4b28f7fc8a9679cab3683258dd72` on branch `feat/routing-exposure-provider-family-correction`.

Implementation commits or pull requests:

- `c7d67ba77837d0d841498e0cf48958e6ec68cc8d` — the M010 operator payment boundary and auto top-up implementation: checkout signing, the authenticated credit route, the ledger postings, consent, and asynchronous top-up delivery.
- `eaf27e94bd5d923f12d766d1df7bfc2c83a86a2f` — the plan-grant idempotency correction, its regression coverage, and the implementation-plan status change.

The reviewed baseline is HEAD `4d7c41dc184c4b28f7fc8a9679cab3683258dd72` on the branch recorded above. The implementation commit and the corrective commit are both on that branch and are recorded above. Pre-existing unrelated changes were left untouched.

## 1. Executive finding

The operator-payment boundary implementation is complete: checkout signing, the authenticated credit route, ledger postings, consent, and asynchronous top-up delivery are present. The corrective pass also repaired plan-grant replay idempotency: `apply_credit_grant` now compares a replay's rail amount with the persisted plan-period price, returning `GrantConflict` for a mismatch (the route maps this to HTTP 409). The regression test failed against the pre-fix implementation because the changed amount was answered as a successful replay, then passed after the fix; the same-amount replay remains a successful no-op and the mismatch leaves posting, period, audit, and balance state unchanged.

M010 is conditionally closed. The only remaining closure condition is external: a real operator-side run against a billing service this repository does not ship. That run must exercise checkout acceptance and expiry, authenticated credit confirmation plus replay/conflict, and a consented top-up request followed by confirmation; §10 and §11 specify the exact observations. Until then, the compatibility of the external service, its receiver-side idempotency, and the ask-to-confirm leg remain operationally unproven. The implementation plan status is `implemented`.

## 2. Requirement-to-evidence matrix

| Requirement | Evidence | Result | Notes |
|---|---|---|---|
| No payment instrument, cardholder datum, or processor credential enters EggPool | Config/route ownership in `rust/src/config.rs:652-701`, migration v76, and `docs/payment-boundary.md:13-20` | partial | Code/docs affirm the boundary; no independent live operator run or full dependency/security audit was performed in this closure. |
| Signed, short-lived checkout; tampering and expiry rejected | `rust/src/billing/payments.rs:160-246`; `billing_payments` target, 8 passed | pass (local) | Tests verify valid, tampered, foreign-account, and expired links; real operator acceptance remains unverified. |
| Top-up confirmation credits once; same reference/different amount conflicts | `rust/src/billing/payments.rs:321-367`; `rust/tests/billing_payments.rs:156-227` | pass (local) | The tested top-up grant is idempotent and rejects a conflicting amount. |
| Plan grant opens the rail period and credits the frozen quota | `rust/src/billing/payments.rs` plan-grant branch; `rust/tests/billing_payments.rs` plan-grant test | pass (local) | The test verifies the frozen quota, rail period, successful same-amount replay, and unchanged balance. |
| A plan confirmation with a reused reference and a different amount returns 409 | `rust/src/billing/payments.rs` replay branch; `rust/src/server/payments.rs:60-65`; `rust/tests/billing_payments.rs` plan-grant regression | pass (local) | The regression failed before the fix and passes afterward; it asserts `GrantConflict`, which `rust/src/server/payments.rs` maps to HTTP 409, with no additional posting, period, audit row, or balance movement. |
| Auto top-up requires current consent, queues once per crossing, is only an ask, and disables on terminal failure | `rust/src/billing/payments.rs:410-572,696-815`; `billing::write_path_tests`, 8 passed | pass (local) | Loopback receiver tests prove delivery and terminal-failure behavior without crediting a balance. |
| Payment config validation, restart classification, and reload census | `rust/src/config.rs:803-890`; `rust/src/config_reload_policy.rs:797-825`; `runtime_lifecycle_r005` guard tests, 2 passed | pass (local) | Payments leaves are restart-required and schema coverage matches the policy fixture. |
| v76 migration and immutable checksum | `rust/assets/db/migrations/0076_payment_boundary.sql`; `rust/assets/db/migrations/checksums.json:78`; migration inventory test, 1 passed | pass (local) | The migration adds consent, top-up request state, auto-top-up settings, and unique rail references. |
| Settlement contract remains unchanged | `billing_settlement` target, 8 passed | pass (local) | No settlement schema/contract change is claimed. |
| Missing/wrong bearer, oversized HTTP body, unknown fields, and rendered-secret negative tests | Handler and route fences at `rust/src/server/payments.rs:36-82` and `rust/src/server/mod.rs:1518-1527`; direct helper tests in `rust/tests/billing_payments.rs` | partial | No route-level HTTP test for the grant handler or body-limit response was found in the focused payment test target; required negative-security evidence is incomplete. |
| Actual checkout, grant/replay, and consented top-up with a real operator service | No such service or run is available in this environment | not run (external condition) | The sole remaining closure condition is the sanitized operator-side run specified in §10 and §11. |
| Required documentation and operator guidance | `docs/payment-boundary.md`, `docs/deployment.md`, `architecture/deep-dive-billing.md`, `rust/config.example.toml`, `CHANGELOG.md`; release-doc validator passed | pass (local) | Verbatim key contract excerpts are recorded in §9a. |

## 3. Production implementation evidence

- `rust/src/config.rs:656-890` owns the payments config, keeps key/token values in secret wrappers, validates integer whole-dollar bounds and URLs, and rejects invalid credential pairs.
- `rust/src/billing/payments.rs:160-246` constructs and verifies the versioned HMAC checkout link with a 15-minute maximum lifetime. `rust/src/server/dashboard/billing.rs` and its renderer own the member/admin surfaces.
- `rust/src/server/mod.rs:1518-1527` mounts `POST /payments/credit` only when grants are configured and limits its body. `rust/src/server/middleware.rs:22-31,471-487` gives the path a state-aware auth exemption only when mounted; it is not unconditionally public. `rust/src/server/payments.rs:36-82` checks the bearer credential, parses a deny-unknown-fields payload, applies the grant, and maps conflicts to 409.
- `rust/src/billing/payments.rs` implements top-up and plan credit handling. Top-up replay checks the stored posting amount; plan replay now compares the incoming rail amount to the persisted `billing_plan_periods.price_microdollars` for that reference and refuses mismatches with `BillingError::GrantConflict`. `rust/src/server/payments.rs` maps that error to HTTP 409. The regression covers same-amount no-op and changed-amount refusal without any second posting, period, audit row, or balance movement.
- Consent and top-up settings live in `rust/src/billing/payments.rs:410-522`. Threshold-crossing enqueue is transaction-local and keyed by `(account_id, posting_id)` at lines 524-572. Delivery signs a bounded request and includes a deterministic idempotency key at lines 696-735; result recording disables auto top-up on terminal failure at lines 737-815. The recurring delivery owner is the existing billing task in `rust/src/task_supervisor.rs:321-366,551-583`.
- Migration v76 is append-only; its checksum is present. The operator-facing contract and deployment requirements are present in the documentation listed above.

## 4. Verification executed

### Commands run

```bash
git rev-parse HEAD && git status --short
cargo fmt --manifest-path rust/Cargo.toml --all -- --check
cargo clippy --manifest-path rust/Cargo.toml --workspace --all-targets -- -D warnings
cargo clippy --manifest-path rust/Cargo.toml --workspace --all-targets --no-default-features -- -D warnings
cargo test --manifest-path rust/Cargo.toml --test billing_payments -- --test-threads=1
cargo test --manifest-path rust/Cargo.toml --test billing_ledger -- --test-threads=1
cargo test --manifest-path rust/Cargo.toml --test billing_settlement -- --test-threads=1
cargo test --manifest-path rust/Cargo.toml -p eggpool --lib billing::write_path_tests -- --test-threads=1
cargo test --manifest-path rust/Cargo.toml -p eggpool --lib canonical_inventory_is_complete_and_immutable -- --test-threads=1
cargo test --manifest-path rust/Cargo.toml --test runtime_lifecycle_r005 exact_r001_field_dispositions_are_ported -- --test-threads=1
cargo test --manifest-path rust/Cargo.toml --test runtime_lifecycle_r005 serialized_schema_projection_is_the_coverage_guard -- --test-threads=1
cargo test --manifest-path rust/Cargo.toml --test billing_payments --no-default-features -- --test-threads=1
uv run python scripts/validate_release_docs.py
```

### Corrective pass commands

```bash
cargo test --manifest-path rust/Cargo.toml --test billing_payments a_plan_grant_opens_the_rail_period_and_posts_the_frozen_quota -- --test-threads=1  # pre-fix regression
cargo fmt --manifest-path rust/Cargo.toml --all
cargo test --manifest-path rust/Cargo.toml --test billing_payments -- --test-threads=1
cargo test --manifest-path rust/Cargo.toml --test billing_ledger -- --test-threads=1
cargo clippy --manifest-path rust/Cargo.toml --workspace --all-targets -- -D warnings
cargo clippy --manifest-path rust/Cargo.toml --workspace --all-targets --no-default-features -- -D warnings
```

### Full-matrix results (parent session)

The full matrix below was run by the parent session on the final worktree,
with no EggPool instance listening. It is a compile, lint and test gate over
the whole tree; it is not evidence about operator payment behaviour.

#### Commands run

```bash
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
```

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

### Results

- Formatting check: exit 0, no output.
- Strict Clippy, default features: exit 0.
- Strict Clippy, no default features: exit 0.
- `billing_payments`: 8 passed, 0 failed; `billing_ledger`: 9 passed, 0 failed; `billing_settlement`: 8 passed, 0 failed.
- `billing::write_path_tests`: 8 passed, 0 failed, including delivered top-up as an ask and terminal-failure disablement.
- Migration checksum inventory: 1 passed. Reload disposition and schema-coverage guards: 1 passed each.
- Focused `billing_payments` with `--no-default-features`: 8 passed, 0 failed. This repeats those 8 tests under the no-default build; total test executions across the listed Rust commands: 44, all passed.
- Release-doc validator: exit 0, status `pass` for 7 documents. It emitted a non-blocking warning that the workspace has no `requires-python` value.
- No shared-Cargo contention or retry was observed. The parent session ran the full-workspace Rust suite and the whole tooling suite, including the installer test, on the final worktree; the live payment request and real operator-service run were not performed. Results are recorded in the full-matrix subsection below.
- The status command showed unrelated concurrent work in the registry/roadmap, database repositories, public-site tests, artifacts, and later milestone plans; none was altered.
- Corrective pass: the pre-fix focused regression exited 101 with 0 passed/1 failed/7 filtered out at the changed-amount assertion (the old path returned a successful replay). After the fix, `billing_payments` passed 8/8, including the regression; `billing_ledger` passed 9/9. `cargo fmt --manifest-path rust/Cargo.toml --all` exited 0 with no output. Both required strict Clippy commands exited 0 (default features finished in 0.84s; no-default features in 12.03s). The parent session ran the full workspace Rust suite, the whole tooling suite (which includes the installer test) and the release-document validator on the final worktree; the results are recorded in the full-matrix subsection below. No operator-service run is claimed.

## 5. Invariant review

- **No payment instrument/cardholder/processor credential or SDK:** config and migration add no instrument field; the documented interface sends the browser to the operator, and the repository accepts a bounded confirmation. No independent external payment leg was exercised.
- **Only authenticated confirmation credits:** the redirect is not a credit; the machine route checks the configured bearer credential before parsing/applying a grant.
- **Idempotency by payment reference:** prepaid top-ups and plan grants both preserve same-amount no-op behavior and reject changed amounts. The plan regression proves the `GrantConflict` path (HTTP 409 mapping) and that the posting, period, audit count, and balance are unchanged; the test failed before the correction and passed afterward.
- **Integer microdollars and bounds:** validation rejects zero, over-ceiling, and non-whole-dollar grants; config amounts are validated as whole-dollar integers.
- **No secret in logs, DB, export, or rendered UI:** secrets use secret wrappers and the route returns category-only errors; no route-level secret-leak test was performed, so the negative-security proof is partial.
- **No operator I/O on the request path:** threshold-crossing enqueue occurs in finalization; outbound top-up delivery is deferred to the supervised task.
- **Settlement contract untouched:** the unchanged settlement target passed all 8 tests.
- **Absent payments config is inert:** route and task registration are config-gated; the full HTTP absent-config behavior was not exercised here.

## 6. Failure and recovery review

- A duplicate top-up or plan confirmation with the same reference and amount returns a no-op; a differing amount conflicts. For plan replay, the persisted period price is the server-side comparison source. The corrective regression verifies the mismatch adds no posting, plan period, audit row, or balance movement.
- A plan grant and its posting/audit are transaction-owned; top-up enqueue is performed in the finalization transaction. The selected tests do not include concurrent duplicate HTTP grant requests.
- Pending top-up requests are durable rows consumed by the existing recurring task. Network I/O occurs outside SQLite transactions; retry uses the same idempotency key. If the operator accepted an ask but EggPool did not persist the response, exactly-once receiver behavior depends on the operator honoring that key and is not proven without the real service.
- Terminal delivery failure marks the request failed, disables the account preference, and writes an audit row. Re-enabling requires current consent.
- The handler refuses absent/wrong credentials before parsing and uses generic error text; request-size and unknown-field fences are present in code but lack route-level negative tests in this verification.

## 7. Migration and compatibility review

Migration v76 appends consent and top-up tables, settings columns, and a unique plan-period rail reference; its canonical checksum and migration inventory passed. Existing settlement tables are not reshaped. Payments leaves are restart-required and schema/reload census tests pass. The focused payment target also passes under no-default features; full no-default workspace tests were not run. No migration rollback is claimed; docs state that removing config disables the boundary while records remain readable.

## 8. Security review

The grant route is state-gated, absent from the unconditional-public path list, body-limited to `GRANT_PAYLOAD_MAX`, and uses a deny-unknown-fields payload. The handler compares the grant credential through the constant-time helper and records a security event on rejection. Config secrets are redacted by `PaymentsConfig::Debug`; API replies do not echo supplied fields. Checkout uses HMAC-SHA256 and does not trust a redirect as proof of payment. The limits and route guard are evidenced in source; separate direct HTTP tests for bad/missing credentials, oversized payloads, absent-config exposure, and secret leakage were not run/found. The corrected grant conflict is covered at the payment boundary and maps to 409 in the handler. The listed route-level test gaps remain non-blocking verification limitations, not implementation blockers.

## 9. Documentation and operations

Operator instructions cover config, secret ownership, checkout signature, the inbound grant schema/answers, consent, the top-up-as-ask distinction, retry bounds, failure behavior, and reverting. The billing architecture deep dive, config example, and changelog carry the matching boundary summary. Documentation validation passed. The live operator run and the operator's regulatory assessment remain outstanding.

### 9a. Documentation deltas

No additional documentation change is required for this corrective pass: `docs/payment-boundary.md:125-137` already states that the same reference and same amount is a successful no-op and a different amount returns 409. No `FILE — ANCHOR` delta remains.

The following excerpts are verbatim final text from the checked files; they record the operative contract rather than reproducing unrelated surrounding material.

`docs/payment-boundary.md:102-106`:

```text
`POST /payments/credit` is the only route in the tree whose caller is an
external service rather than a browser session, an agent credential, or the
shared inference key. The router mounts it only when a grant credential is
configured, and the handler authorizes the request itself, so the path is not
part of the unauthenticated public surface and stays unmounted otherwise.
```

`docs/payment-boundary.md:175-190`:

```text
A request is raised by a **threshold crossing**: when a settled request debits
the prepaid bucket and the remaining balance is at or below the account's
threshold, one row is written to `billing_topup_requests` keyed by the posting
that crossed it, so one crossing enqueues exactly once and a retry cannot
enqueue a second. The request is delivered to `topup_url` as a signed body over
the same single outbound transport owner the settlement delivery uses, with a
10 second timeout, at most 16 rows per pass, and a 60 second pass deadline. It
reuses the settlement delivery retry policy: capped backoff from 30 seconds to
24 hours, at most 10 attempts, then `failed`. A terminal failure, or an
exhausted retry budget, **disables auto top-up for that account** rather than
asking again, and `/admin/billing` shows the pending and failed rows with a
re-enable action.

A delivered request is still not a credit. It is a message that says "this
account is below its threshold"; the credit arrives only if the operator's
service answers by confirming a payment on the credit route.
```

`docs/deployment.md:461-467`:

```text
`[payments]` is the operator payment boundary, and it is inert when absent.
EggPool stores no payment instrument, no cardholder datum, and no processor
credential, runs no processor SDK, and serves no card form: the browser leaves
for your checkout URL, and money becomes balance only when your service
confirms the credit on `POST /payments/credit`. A redirect is never evidence of
payment. [The payment boundary](payment-boundary.md) is the contract your
service implements; the summary is here.
```

`architecture/deep-dive-billing.md:310-320`:

```text
Automatic top-up is a member preference gated on recorded consent.
`billing_payment_consent` stores one row per `(account, terms version)` naming
the on-behalf-of charges, the unscheduled top-ups, and the cancellation route the
member actually saw; raising a request, and re-enabling auto top-up after a
failure, both require consent for the current version. One threshold crossing on
a prepaid debit writes one `billing_topup_requests` row keyed by the posting that
crossed it (`UNIQUE(account_id, posting_id)`), so a retry cannot enqueue a second
ask. Delivery reuses the single leased `billing_delivery` loop, its one outbound
transport owner, and its fixed retry policy with a 10 second timeout, 16 rows per
pass, and a 60 second deadline; a terminal failure or an exhausted retry budget
disables the preference rather than asking again. A delivery is not a credit.
```

`rust/config.example.toml:112-148` contains the exact operator-facing section and comments: no instrument or processor, config absence is inert, every leaf is restart-required, signing/grant secrets are redacted, grant auth is constant-time, top-up delivery is not credit, and whole-dollar amount bounds fail closed.

`CHANGELOG.md:130-147` contains the exact M010 release-note paragraph: migration v76 objects, authenticated 4 KiB grant route, plan quota vs. prepaid top-up, 15-minute checkout signature, consented threshold crossing, shared retry policy, disable-on-failure, and member/operator surfaces.

## 10. Unresolved findings

Resolved high finding — the plan-grant replay path previously dropped the confirmation's rail amount before idempotency comparison. `rust/src/billing/payments.rs` now compares the retry amount with the persisted plan-period price for that rail reference and returns `GrantConflict` on mismatch; the existing handler maps that to HTTP 409. The regression in `rust/tests/billing_payments.rs` verifies that a same-amount replay succeeds, while a different amount is refused without another posting, plan period, audit row, or balance movement. Before the fix the test exited 101 (0 passed, 1 failed, 7 filtered) because the changed amount was accepted as replay; after the fix the full payment target passed (8 passed, 0 failed). The corrective fix is committed as `eaf27e94bd5d923f12d766d1df7bfc2c83a86a2f`.

| Severity | Finding | Impact | Required action |
|---|---|---|---|
| medium (non-blocking verification limit) | No direct grant-route HTTP security test was found/run for wrong/missing bearer, 4 KiB body limit, unknown fields, absent-config route behavior, and secret-leak negative checks. | Source fences are present, but those route-level negative cases were not separately exercised in this correction. | Retain this as a coverage limitation; it is not an implementation defect or a condition on the external operator run. |
| medium (sole closure condition) | No real operator-side service run is available; this repository does not ship the billing service. | Checkout signature/expiry interoperability, receiver-side idempotency, and the ask-to-confirm leg remain operationally unproven. | Capture one sanitized operator-side run proving: (1) a valid signed checkout is accepted and an expired checkout is rejected; (2) an authenticated credit confirmation yields one posting/period and an audit row, an exact same-reference/same-amount retry returns 200 with no state change, and a changed amount returns 409 with no posting/period/audit/balance change; (3) with current consent, one threshold crossing delivers one top-up ask that does not credit, then a later authenticated confirmation creates exactly one credit. Include status/response evidence and before/after posting and balance snapshots; redact credentials and omit live endpoints. |
| low | ADR-0015 decision 7's regulatory/tax assessment is an operator duty and was not evaluated by this software verification. | The software cannot establish the operator's legal/compliance posture. | Operator documents its own assessment; do not treat it as a runtime guarantee. |

## 11. Roadmap disposition

Conditionally closed: the production implementation is complete and the plan-grant idempotency defect is fixed and regression-tested. Final closure depends only on the external operator-side run in §10: prove checkout acceptance/expiry; one authenticated credit, an unchanged exact replay, and a 409/no-state-change conflicting replay; and a consented top-up ask that does not credit until a later confirmation posts once. Until this is observed against the external billing service, its integration and receiver-side idempotency remain at risk; no code-only test can establish them.

## 12. Registry updates

No registry or subsystem-roadmap edits were made because those files are outside this task's ownership and contain concurrent work. M010's implementation plan status is now `implemented`; the closure disposition is `conditionally closed` pending the external run in §10. The parent session should reconcile registry/roadmap rows during final aggregation after its workspace-suite result. Existing concurrent edits were preserved.
