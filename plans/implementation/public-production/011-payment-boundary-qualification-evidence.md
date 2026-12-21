# Public Production Milestone 11 — Payment-boundary qualification evidence

Status: implemented

Repository baseline: `6f0b158c` (branch `feat/auto-20261217-281a7a49`), schema head v87.

Source roadmap:

- `plans/subsystems/public-production-roadmap.md#milestone-11--payment-boundary-qualification-evidence`
- `plans/subsystems/public-production-roadmap.md#4-current-state`

Long-term requirements:

- `plans/000-long-term-specification.md#2-end-state-invariants-normative` — invariant 14 (billable usage and settlement evidence) and the boundary that EggPool holds no payment instrument or processor credential.
- `plans/000-long-term-specification.md#6-non-goals` — no payment processor, card form, hosted payment page, or external billing service implementation.

Applicable ADRs:

- Accepted: `plans/adrs/ADR-0014-billing-settlement-record-and-endpoint-contract.md` — settlement record, idempotency, and delivery contract; unchanged.
- Accepted: `plans/adrs/ADR-0015-prepaid-balance-plan-allowance-and-operator-payment-boundary.md` — decision 4's three interfaces, authenticated credit confirmation, recorded consent, and the rule that a top-up request is an ask rather than a credit; decisions 3 and 7 also remain.
- Accepted: `plans/adrs/ADR-0013-deployment-profiles-and-authorized-upstream-redistribution.md` — operator-owned ingress and profile separation; the credit route stays an operator-public product surface behind its credential and is never unconditionally public.

Primary class: invariant

## 1. Objective

Close the repository-side evidence gaps recorded by `public-deployment` M010 without changing the payment boundary. Add route-level HTTP negative tests through the real router, middleware, and body limit for the authenticated credit route: missing or wrong bearer credential, oversized body, unknown fields, malformed payload, absent-configuration route behavior, and secret non-leak; include the exact replay and conflicting-amount behavior and a concurrent duplicate confirmation. Add a reproducible, sanitized operator qualification procedure and evidence template for checkout acceptance and expiry, authenticated credit confirmation with replay/conflict, consented top-up ask and confirmation, and reconciliation.

The external live operator-side run remains external and remains the sole closure condition of `public-deployment` M010. This milestone does not claim that run occurred and does not alter the payment contract, add a payment instrument, route, field, or processor dependency.

## 2. Why this milestone is ready

No hard dependency blocks it. The authenticated grant route, its constant-time credential comparison, the bounded `GRANT_PAYLOAD_MAX` body limit, the payload's unknown-field denial, the idempotent ledger operation, the audit event, and the configuration gate all exist at this baseline. The existing payment tests cover signature vectors, idempotency, conflict, bounds, consent, and the once-per-crossing rule; the missing coverage is route-level HTTP security evidence and an operator runbook, both of which can be added and verified locally without an external billing service.

The real operator-side billing-service run is an external operational dependency, not a repository blocker for this plan. It remains the closure condition of `public-deployment` M010. This milestone can complete its repository-side acceptance criteria and close while `public-deployment` M010 stays conditionally closed and its live run remains unproven.

## 3. Current implementation evidence

- `rust/src/server/payments.rs` owns the single route path `GRANT_PATH = "/payments/credit"` and the `credit_grant` handler. The handler reads the presented credential via `super::middleware::provided_api_key`, compares it with `crate::billing::payments::credential_matches` (constant-time), records `PaymentGrantRejected` through `state.record_security_event` on failure, and returns only a category-level detail. It refuses a missing or wrong credential with `401`, maps `GrantConflict` to `409`, and maps other billing refusals to `400`. The handler's own unit test only pins the literal registered path and constant together.
- `rust/src/billing/payments.rs` defines `GRANT_PAYLOAD_MAX = 4 * 1024` and `CreditGrantPayload` with `#[serde(deny_unknown_fields)]`. `apply_credit_grant` owns the idempotent posting/plan-period/audit transaction and the `GrantConflict` result when an existing reference is replayed with a different amount.
- `rust/src/server/mod.rs` mounts `/payments/credit` only when `state.server.grants_mounted()` is true, using a literal route registration and `DefaultBodyLimit::max(GRANT_PAYLOAD_MAX)`; the route is deliberately outside every profile-conditional block and is never added to an unconditionally public path list. `rust/src/server/middleware.rs` exempts `GRANT_PATH` only while `server.grants_mounted()` is true, and otherwise returns the route as needing authentication so an unconfigured instance fails closed with the router's `404`. `PaymentsConfig::grants_configured()` in `rust/src/config.rs` requires a non-blank resolved `grant_token` or a non-empty `grant_token_env`; an absent `[payments]` section leaves the route unmounted.
- `rust/tests/billing_payments.rs` exercises the billing boundary directly: checkout signature vectors, `apply_credit_grant` idempotency and conflict, bounds, consent, and top-up delivery behavior through loopback fixtures. It does not exercise `/payments/credit` through the real router, middleware, and body limit. The route handler's unit test is not an HTTP security test.
- `plans/closure/public-deployment/010-status.md` records `public-deployment` M010 as conditionally closed. Its unresolved-findings table lists a medium non-blocking coverage limitation: no direct grant-route HTTP security test was found or run for wrong or missing bearer, the 4 KiB body limit, unknown fields, absent-configuration route behavior, and secret-leak negative checks. Its sole closure condition is the external operator-side run for checkout acceptance/expiry, one authenticated credit with exact replay and conflicting 409, and a consented top-up ask followed by one confirmation. The record's implementation commits include `c7d67ba77837d0d841498e0cf48958e6ec68cc8d` and the plan-grant idempotency correction `eaf27e94bd5d923f12d766d1df7bfc2c83a86a2f`.
- `docs/payment-boundary.md` describes what EggPool never holds, how money becomes balance, the credit route's contract, configuration bounds, failure modes, operator ownership, and reconciliation. It does not yet contain a reproducible operator qualification procedure or an evidence template for the external run.

## 4. Invariants that must not regress

- EggPool holds no payment instrument, cardholder datum, or processor credential. No dependency may add a processor SDK, card form, hosted payment page, or webhook parser. No new route, field, status code, request/response shape, processor endpoint, or contract may be added by this milestone.
- `/payments/credit` is mounted only when the operator credential is configured. An absent `[payments]` section, a missing or blank resolved grant credential, or a missing credential environment value leaves the route unmounted and the path answers `404`. The route is never added to an unconditionally public path list; the middleware exemption remains state-aware and tied to the same mount decision.
- Authorization uses the configured operator credential compared in constant time. A missing or wrong bearer credential returns `401` with a category-only response and records the existing `PaymentGrantRejected` audit event; it never credits, posts, opens a period, or echoes the presented credential or the configured credential.
- The route's body limit is applied before payload parsing or any handler side effect. A body above `GRANT_PAYLOAD_MAX` (4 KiB) is refused by the limit with no posting, period, audit, or balance change. Unknown JSON fields are denied; malformed JSON and unknown fields return a category-only `400` and never echo field names or values.
- Only an authenticated operator confirmation credits anything. A browser redirect, callback, or client claim is never evidence of payment. A top-up delivery is an ask and not a credit. No request-path behavior waits on the operator's service.
- Idempotency is defined on the operator's payment reference. A valid confirmation applies its posting/period/audit once and returns success; an exact same-reference/same-amount replay returns success as a no-op with no state change; a same-reference/different-amount confirmation returns `409` with no posting, period, audit, or balance movement. A concurrent duplicate confirmation posts once.
- A failed or refused grant leaves no partial transaction. A database or internal failure returns a category-only refusal without raw error text, SQL, or a secret; posting, period, and audit state are either all committed or all absent.
- No secret appears in a response body, error detail, log, security-event row, audit row, rendered page, configuration diagnostic, test output, closure record, or operator evidence template. The route's refusal messages and the operator evidence procedure are category-only; live credentials and endpoints are redacted or omitted.
- Repository tests do not claim the external live operator run occurred. The operator-side billing-service compatibility, receiver-side idempotency, and ask-to-confirm leg remain operationally unproven until a real sanitized run is recorded; that run remains the closure condition of `public-deployment` M010, not this milestone.
- Route-level tests use the real router, middleware, and body limit with the real `ServerState` configuration gate; they do not call the private handler directly, construct a parallel router, or bypass the middleware. Correctness tests synchronize on observable database/barrier state with bounded timeouts; no fixed sleeps decide a result.
- No change to settlement, ledger, billing, pricing, budget, plan, consent, or top-up semantics; no schema migration or configuration leaf. The documented boundary and accepted ADR-0014/ADR-0015 behavior remain exact.

## 5. Scope

### In scope

- Route-level HTTP negative tests through the real router for the authenticated credit route: absent `[payments]` section, missing or blank grant credential, missing bearer header, wrong bearer credential, oversized body above 4 KiB, unknown fields, malformed JSON, and absent-configuration route behavior (`404`).
- Route-level positive and idempotency tests over HTTP: a valid confirmation applies one posting/period/audit and returns success; an exact replay returns success with no state change; a same-reference/different-amount replay returns `409` with no state change; a concurrent duplicate confirmation posts once.
- Secret non-leak checks over HTTP responses, security-event/audit rows, configuration diagnostics, and rendered pages, using obvious test secrets; assert no credential/secret/test value is echoed and no raw error text is returned.
- A reproducible operator qualification procedure and evidence template in `docs/payment-boundary.md`, linked from `docs/deployment.md`, covering checkout acceptance and expiry, authenticated credit confirmation with one posting/period/audit, exact replay and conflicting `409`, consented top-up ask without credit and later confirmation with one credit, and before/after balance/posting snapshots; all evidence sanitized.
- Documentation of what is repository-proven versus operator-only; closure record for `public-production` M011 and roadmap/registry updates.

### Explicitly out of scope

- Any processor integration, payment-instrument handling, card form, hosted payment page, webhook parser, or processor credential in EggPool.
- Any new route, field, form action, status code, response shape, request/response contract, or change to ADR-0014/ADR-0015's settlement or payment boundary.
- Any change to ledger postings, plan periods, prepaid balance, pricing, budget, consent, top-up delivery, retry policy, or billing semantics; any schema migration or configuration leaf.
- Provisioning, operating, or simulating an external payment processor as a shipped feature; a loopback test double is test-only and is not a production dependency.
- Claiming the external live operator-side run occurred, closing `public-deployment` M010, or editing its closure record. The live operator run remains external and the closure condition of `public-deployment` M010.
- Changing the payment route's mount decision, middleware exemption, auth semantics, body limit, or error categories to make a negative test pass; if a test exposes a defect in an existing guard, repair only the defect within the authorized boundary or stop and register a corrective plan.

## 6. Required production changes

No shipped runtime behavior change is required by this milestone as scoped. The required changes are route-level test coverage, operator documentation, and closure evidence; if a route-level test exposes a defect in an existing guard, repair only that defect within the authorized boundary with a regression test and record it.

- **Route-level HTTP test harness and negative cases.** Add tests that build and drive the real router and middleware against a migrated temporary SQLite database. The tests must exercise the route through HTTP, not call `credit_grant` directly. Cover: no `[payments]` section and no configured grant credential -> route absent (`404`); configured route with missing bearer -> `401` + `PaymentGrantRejected` audit, no credit; configured route with wrong bearer -> `401` + audit, no credit; body above `GRANT_PAYLOAD_MAX` -> `413` with no posting/period/audit/balance change; unknown field -> `400` category-only, no field/value echo, no state change; malformed JSON -> `400` category-only, no state change; valid confirmation -> success + one posting/period/audit; exact replay -> success no-op with no state change; conflicting amount -> `409` with no state change; concurrent duplicate confirmation -> one posting/period/audit. Assert responses and audit rows contain no test credential, signing key, or raw database error.
- **Secret non-leak checks.** Use distinctly named test secrets/credentials/endpoints and assert they do not appear in the route response bodies, error details, security-event or audit rows, configuration load/check diagnostics, or rendered member/admin pages touched by the test. Verify the existing redaction/constant-time boundary rather than adding a new one; do not put a real secret in a test or doc.
- **Operator qualification procedure and evidence template.** Add a section to `docs/payment-boundary.md` that an operator can run against their real billing service and that produces a sanitized evidence record. The procedure must cover: (1) checkout acceptance and expiry — a valid signed checkout is accepted and an expired one is rejected, with no instrument/card data in EggPool; (2) authenticated credit confirmation — one valid confirmation creates exactly one posting/plan period and one audit row, the same reference and amount replayed returns success with no state change, and the same reference with a different amount returns `409` with no posting/period/audit/balance change; include the observed status and before/after posting/balance snapshots; (3) consented top-up ask and confirmation — with current consent, one threshold crossing delivers one top-up ask that does not credit, and a later authenticated confirmation creates exactly one credit; record consent state and whether the ask credited anything; (4) reconciliation observations from the admin view or API, with balances/postings and pending/failed top-up state; and (5) sanitization: omit/replace credentials, signing keys, grant tokens, live URLs/endpoints, and any customer-identifying data; record only status, category, timestamp, count, and sanitized reference labels. State explicitly that the live run is external to the repository and that repository tests do not establish it.
- **Docs linkage and closure.** Link the operator procedure from `docs/deployment.md` (payments section) without changing deployment behavior. Write the `public-production` M011 closure record with executed local test results, the documentation update, and the external-run boundary; update the roadmap and registry. Do not modify `plans/closure/public-deployment/010-status.md` or its disposition.
- **Corrective boundary.** If a route-level test finds a defect in an existing guard (for example a body limit, middleware exemption, status mapping, unknown-field denial, or secret echo), fix only the defect within the authorized boundary, add a regression test that fails before and passes after, and record it. If the required fix would change the route contract, status categories, configuration, schema, or payment semantics, stop and register a corrective plan or ADR instead of changing the contract inside this milestone.

## 7. Ordered work packages

### Work package A — Route-level HTTP harness and mount/authorization tests

Intent: exercise the real router/middleware/body-limit path for the grant route rather than the private handler.

Required changes:

- Build a test fixture that migrates a temporary SQLite database, seeds the needed account/plan state, constructs the real server state/router with configured and unconfigured `[payments]` settings, and drives `POST /payments/credit` over HTTP. Include a configured route with a real non-blank test grant credential and a route with no credential and with no `[payments]` section. Do not call `credit_grant` directly or duplicate the middleware logic.
- Add the `404` absent-config/unconfigured-route tests, the missing-bearer and wrong-bearer `401` tests, and the `PaymentGrantRejected` audit assertion with no posting/period/balance change.
- Assert the response detail is category-only and contains no presented or configured credential, signing key, or raw internal error. Check the admin/member rendered surfaces and configuration diagnostic used by the fixture for secret leakage.

Acceptance evidence: the tests fail if the middleware exemption/mount condition is widened or removed, if the bearer check is bypassed, or if the route is mounted without a configured credential; they pass against the current router. Exact test target and results are recorded in the closure record.

### Work package B — Payload, idempotency, and concurrency tests

Intent: prove the bounded body, unknown-field, replay/conflict, and concurrent-duplicate behavior over HTTP.

Required changes:

- Add a body above `GRANT_PAYLOAD_MAX` (4 KiB) and assert the real route returns `413` (or the route's actual limit response) with no posting, period, audit, or balance change; verify the limit is applied before handler side effects.
- Add unknown-field and malformed-JSON cases and assert category-only `400`, no echo of field names/values, and no state change. Add a valid confirmation, an exact same-reference/same-amount replay, and a same-reference/different-amount conflict; assert one posting/period/audit for the valid confirmation, no state change on replay, and `409` with no state change on conflict.
- Add a concurrent duplicate-confirmation test using a barrier/controlled start and the real route/database; assert exactly one posting/period/audit and no duplicate balance movement. Synchronize on observable database/barrier boundaries with bounded timeouts; no fixed sleeps.

Acceptance evidence: all route-level payload/idempotency/concurrency tests pass; a deliberate defect in the body limit, unknown-field denial, or idempotency comparison is shown to fail the relevant test; no secret appears in responses or audit rows.

### Work package C — Operator qualification procedure and evidence template

Intent: give an operator an exact, reproducible, sanitized way to collect the external evidence without turning it into a repository dependency.

Required changes:

- Add the qualification section to `docs/payment-boundary.md` covering checkout acceptance/expiry, authenticated credit confirmation plus exact replay/conflict `409`, consented top-up ask/confirm, reconciliation observations, before/after posting/balance snapshots, status/category observations, and redaction requirements.
- Include a concrete evidence template with fields for operator/service version (if disclosed), date/time, scenario, observed status/response category, expected result, actual result, posting/period/audit counts, before/after balance snapshots, and sanitized note. Require credentials, signing keys, grant tokens, live URLs/endpoints, and customer-identifying data to be omitted or replaced.
- Link the procedure from `docs/deployment.md` and state clearly that the live run remains external and is the closure condition of `public-deployment` M010, not of this milestone. Do not add a processor SDK, a shipped receiver, or a new route.

Acceptance evidence: docs render cleanly and accurately; the template asks for the exact observations in `plans/closure/public-deployment/010-status.md` §10; no secret/endpoint is present in the doc; the procedure does not claim the run occurred. Release-doc validation remains green where applicable.

### Work package D — Verification, documentation, and closure

Intent: run the full gates, record the evidence boundary honestly, and close this milestone without closing `public-deployment` M010.

Required changes:

- Run the focused `billing_payments` target (and any focused target added for route-level tests), existing `billing_ledger`, `billing_settlement`, and `billing::write_path_tests`, plus the full default/no-default check, strict Clippy, full serial workspace suite, tooling suite, and release-doc validation. Record exact commands/results.
- Write `plans/closure/public-production/011-status.md` with the requirement-to-evidence matrix for route-level tests and the runbook, exact commands/results, the unchanged-contract/compatibility review, and the explicit statement that the external live operator run is not performed here and remains the closure condition of `public-deployment` M010.
- Update `plans/implementation/public-production/011-payment-boundary-qualification-evidence.md` to its terminal status in the same commit; update `plans/subsystems/public-production-roadmap.md` §12 and `plans/registry.md`. Do not edit `plans/closure/public-deployment/010-status.md`.

Acceptance evidence: full gates pass or are truthfully reported; closure record, plan status, roadmap, and registry agree; `public-deployment` M010 remains conditionally closed and unchanged.

## 8. Failure, cancellation, restart, contention semantics

- **Absent configuration/unconfigured credential.** The route is not mounted; the path answers `404` through the router; no handler function, audit row, posting, period, or balance change occurs. The middleware never exempts the path on an unconfigured instance.
- **Missing or wrong bearer credential.** The handler compares in constant time, records `PaymentGrantRejected` with the denied outcome, returns `401` with a category-only detail, and makes no credit. No credential or secret is echoed, logged, or stored.
- **Oversized body.** `DefaultBodyLimit` refuses the request before the handler receives a parsed payload; the response is the limit refusal (`413`) with no posting/period/audit/balance change. A body at or below the limit is still subject to the handler's JSON and content rules.
- **Malformed JSON or unknown field.** The payload deserialization refuses with a category-only `400`; no field name, value, or raw parser message is echoed; no posting/period/audit/balance change. A missing required field is refused the same category-only way.
- **Valid confirmation, replay, and conflict.** A valid confirmation and its audit/posting/period commit atomically. An exact same-reference/same-amount replay returns success without a second posting, period, or audit row. A same-reference/different-amount confirmation returns `409` and leaves all state unchanged. A DB/transaction failure returns a category-only `400` and leaves no partial post.
- **Concurrent duplicate.** Two simultaneous identical confirmations serialize on the database/unique key; one commits and the other observes the replay/no-op outcome or the same idempotent result. Exactly one posting/period/audit and one balance movement exist.
- **Restart.** A committed grant remains and its idempotency key prevents a double post after restart. An uncommitted request has no partial row. There is no in-memory grant queue; the route reads configuration state at startup and fails unmounted if unconfigured.
- **External service unreachable.** The request path does not call the operator service; top-up asks remain pending/retried under the existing policy and do not credit until an authenticated confirmation. A failed or unperformed external live run does not invalidate local route tests but means `public-deployment` M010 stays conditionally closed.
- **Test synchronization.** Route-level and concurrency tests synchronize on database state, explicit barriers, or controlled channels with bounded timeouts; no fixed millisecond sleep or yield-count loop establishes an outcome. If a test cannot be made deterministic, record the limitation rather than weakening the assertion.

## 9. Compatibility and migration

- No schema migration, configuration leaf, route change, request/response field, status code, or settlement/payment-contract change. No dependency addition; the route-level tests use the existing router and dependencies.
- `/payments/credit`, its mount condition, middleware exemption, body limit, credential comparison, payload shape, audit event, idempotency, and conflict behavior remain as shipped. Existing `billing_payments`, `billing_ledger`, `billing_settlement`, and write-path tests remain valid.
- `docs/payment-boundary.md` gains a procedure/template section and `docs/deployment.md` gains a link; no runtime behavior or contract is changed by the documentation. The external live operator run remains external and is not claimed.
- Rollback of the tests/docs is safe and requires no migration reversal or runtime rollback. No production data is migrated.
- `plans/closure/public-deployment/010-status.md` remains immutable and conditionally closed; `public-production` M011's closure record names that boundary rather than superseding it.

## 10. Required tests

- Route-level HTTP tests through the real router/middleware/body limit for `/payments/credit`: no `[payments]` section -> `404`; configured route with missing credential -> route unmounted; missing bearer -> `401`; wrong bearer -> `401`; oversized body above 4 KiB -> `413`; unknown field -> `400`; malformed JSON -> `400`; absent-configuration route behavior -> `404`; all with no credit/state change on refusal.
- Route-level positive/idempotency/concurrency tests: valid confirmation -> one posting/period/audit and success; exact replay -> success with no state change; conflicting amount -> `409` with no state change; concurrent duplicate -> exactly one posting/period/audit and balance movement; assert category-only errors and no raw error text.
- Secret non-leak assertions: test credential/signing key/grant token/endpoint does not appear in response bodies, audit rows, configuration diagnostics, or rendered admin/member pages; use distinctly named test material.
- Existing `billing_payments` integration tests, `billing_ledger`, `billing_settlement`, and `billing::write_path_tests` remain green.
- Documentation check: release-doc validation (where applicable), no live endpoint/credential in docs, procedure matches `public-deployment` M010's required observations and claims no live run.
- Tooling guards and full default/no-default check, strict Clippy, full serial workspace suite, and tooling suite.

## 11. Required verification commands

~~~bash
cargo fmt --manifest-path rust/Cargo.toml --all -- --check
cargo clippy --manifest-path rust/Cargo.toml --workspace --all-targets -- -D warnings
cargo check --manifest-path rust/Cargo.toml --workspace --all-targets --no-default-features
cargo clippy --manifest-path rust/Cargo.toml --workspace --all-targets --no-default-features -- -D warnings
cargo test --manifest-path rust/Cargo.toml --test billing_payments -- --test-threads=1
cargo test --manifest-path rust/Cargo.toml --test billing_ledger -- --test-threads=1
cargo test --manifest-path rust/Cargo.toml --test billing_settlement -- --test-threads=1
cargo test --manifest-path rust/Cargo.toml --test server_payments -- --test-threads=1
cargo test --manifest-path rust/Cargo.toml --workspace --all-targets -- --test-threads=1
uv run pytest tests/tooling/ -q --tb=short --maxfail=1
uv run python scripts/validate_release_docs.py
git diff --check
~~~

Run the focused route-level target actually added by work package A/B and record its exact name; if route-level tests remain in `billing_payments`, omit a nonexistent `server_payments` target and record `billing_payments` as the executed target. Do not claim a command or target that was not run.

## 12. Documentation updates

- `docs/payment-boundary.md` — add the operator qualification procedure and sanitized evidence template; preserve the existing contract and failure-mode sections.
- `docs/deployment.md` — link the qualification procedure from the payments/deployment guidance without changing runtime behavior.
- `plans/closure/public-production/011-status.md` on closure; update the `public-production` roadmap §12 and `plans/registry.md`; set the implementation plan header to its terminal status in the same commit.
- Do not edit `plans/closure/public-deployment/010-status.md`; its conditionally closed disposition and external run condition remain intact.

## 13. Acceptance criteria

- Route-level HTTP tests through the real router exercise all listed negative cases: absent `[payments]`, unconfigured credential, missing/wrong bearer, oversized body over 4 KiB, unknown fields, malformed JSON, absent-configuration route behavior, and secret non-leak; each refusal leaves no posting/period/audit/balance change, and errors are category-only with no secret echo.
- A valid confirmation applies one posting/period/audit; an exact replay is a success no-op with no state change; a same-reference/different-amount confirmation is `409` with no state change; a concurrent duplicate posts once.
- The operator procedure/evidence template covers checkout acceptance/expiry, authenticated credit confirmation with replay/conflict, consented top-up ask/confirm, and reconciliation, with exact status/category and before/after snapshots and sanitization rules; it claims no live run.
- Existing payment/ledger/settlement tests remain green; no payment instrument, processor SDK, route, field, contract, status, schema, configuration leaf, or dependency is added; no settlement/billing/payment semantics change.
- Full default/no-default check, strict Clippy, serial workspace suite, tooling suite, and release-doc validation pass; closure record, plan status, roadmap, and registry agree.
- `public-deployment` M010 remains conditionally closed with its external operator run condition unproven; this milestone does not claim that run or close it.

## 14. Stop conditions

Stop and report rather than improvise when:

- a route-level test exposes a defect whose fix would change the route contract, response shape, status categories, configuration, schema, or settlement/payment semantics; register a corrective plan or ADR instead;
- the test harness would call the private handler directly, bypass the real middleware/body limit, or add a qualification-only route;
- a route is mounted without a configured credential, is added to an unconditionally public path list, or the middleware exemption becomes profile-blind/state-independent;
- an error response, audit row, rendered page, diagnostic, or evidence artifact would echo a credential, token, signing key, prompt, request body, live endpoint, or customer data;
- the operator procedure would require committing a real secret or live endpoint, or would claim the external live operator run occurred;
- the work would add a processor SDK, card form, webhook parser, or external service implementation, or change ADR-0014/ADR-0015's contract;
- the required external live operator run is being treated as satisfied by loopback tests or by documentation alone;
- a test needs fixed sleeps to be reliable or a guard must be weakened/suppressed.

## 15. Closure evidence required

- Route-level HTTP test results and exact commands/target, covering mount/absent-config, missing/wrong bearer, oversized body, unknown fields, malformed JSON, valid confirmation, exact replay, conflicting `409`, concurrent duplicate, secret non-leak, and audit assertions; deliberate-revert evidence for the guards where applicable.
- Existing `billing_payments`, `billing_ledger`, `billing_settlement`, and write-path test results; full default/no-default check, strict Clippy, serial workspace suite, tooling suite, release-doc validation, and `git diff --check` results.
- Operator procedure/evidence template in `docs/payment-boundary.md` and its `docs/deployment.md` link, with sanitization review and a statement that the live external run remains unperformed; no live secret/endpoint in the repository.
- `plans/closure/public-production/011-status.md`, updated plan status, `public-production` roadmap §12, and `plans/registry.md`; confirmation `public-deployment` M010's conditionally closed record and external condition remain unchanged.
- Confirmation that no schema/migration/config/dependency/route/contract change or payment/ledger/settlement behavior change was made.

## 16. Handoff notes

- Start by reading `plans/closure/public-deployment/010-status.md` §10 and the route/middleware/config files named above. The route is already fenced; this milestone adds the missing HTTP-level evidence and the operator procedure, not a new payment feature.
- Do not test only `credit_grant` or a hand-built router. The negative cases must pass through the real mount condition, middleware exemption, body limit, and handler, and must assert no credit/state change on refusal.
- Use obvious test secrets and fixtures; never copy a real credential, token, signing key, live URL, or customer data into a test, doc, closure record, or output. A leak is a stop condition.
- Preserve `GRANT_PATH = "/payments/credit"`, `GRANT_PAYLOAD_MAX = 4 * 1024`, `#[serde(deny_unknown_fields)]`, constant-time credential comparison, `PaymentGrantRejected`, `GrantConflict` -> `409`, and category-only refusals. Do not add a route/field/status/config leaf or change settlement semantics.
- Handle concurrent duplicates on observable database/barrier boundaries, not fixed sleeps; run Rust tests serially (`--test-threads=1`).
- The operator runbook must ask the operator for exactly the sanitized observations `public-deployment` M010's closure condition needs, but the repository cannot perform or claim that live run. Do not edit `public-deployment` M010's closure record; leave it conditionally closed.
- Use the actual focused target you add in work package A/B and record its exact name; do not list a target that does not exist. Run release-doc validation if release docs change, and full default/no-default/serial/tooling gates before closure.
