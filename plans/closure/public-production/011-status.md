# Public Production Milestone 11 — Closure Status

Status: closed

Source implementation plan:

- `plans/implementation/public-production/011-payment-boundary-qualification-evidence.md`

Source subsystem roadmap:

- `plans/subsystems/public-production-roadmap.md#milestone-11--payment-boundary-qualification-evidence`

Repository baseline reviewed: `32edcb9d` (implementation committed as `ae2f1561`), schema head v88.

Implementation commits or pull requests:

- `6c1758a7` — public-deployment M063 paired schema corrective: rebuild SQLite `security_events` at v88 and generate PostgreSQL v89 CHECK constraints so `payment_grant_rejected` and `operator_service` persist, making the route-level audit evidence possible.
- `ae2f1561` — add the six route-level HTTP tests in `rust/tests/server_payments.rs`, the sanitized operator qualification procedure and evidence template in `docs/payment-boundary.md`, and the procedure link in `docs/deployment.md`.

## 1. Executive finding

Milestone 011 is closed. The repository-side evidence gaps recorded by the conditionally closed `public-deployment` M010 are now covered. Six tests in `rust/tests/server_payments.rs` drive the shipped router, middleware, 4 KiB body limit, handler, and SQLite database through a loopback listener: absent configuration returns `404` with no state change; missing and wrong bearer credentials return `401`; oversized, unknown-field, and malformed payloads return `413` or `400` before any state change; valid confirmation, exact replay, and conflicting amount produce one posting and one audit row, a success no-op, and `409`; concurrent duplicate confirmations post once; and payment secrets do not appear in responses, audit rows, rendered pages, or `check-config` diagnostics. The two rejected credential events are persisted and read after the server flushes and the database is reopened, which depends on the paired schema corrective committed as `6c1758a7`.

The operator qualification procedure and sanitized evidence template are in `docs/payment-boundary.md:242` and `docs/payment-boundary.md:293`, and are linked from `docs/deployment.md:1165`. They cover checkout acceptance and expiry, authenticated credit confirmation with one posting and audit row, exact replay, conflicting `409`, consented top-up ask and later confirmation, reconciliation observations, before/after counts and balances, and sanitization. The procedure states that the live operator-side run is external and unperformed.

The external live operator-side billing run was not performed by repository tests or documentation and is not claimed here. It remains the closure condition of `public-deployment` M010, whose closure record `plans/closure/public-deployment/010-status.md` is unchanged and remains conditionally closed.

No payment route, request or response field, status code, payment contract, schema, migration, configuration leaf, dependency, or settlement, ledger, budget, pricing, consent, or top-up semantic changed. The implementation commit adds only tests and documentation.

## 2. Requirement-to-evidence matrix

| Requirement | Evidence | Result | Notes |
|---|---|---|---|
| Absent `[payments]` configuration and an unconfigured grant credential leave the route unmounted and answer `404` with no posting, period, audit, or balance change | `rust/tests/server_payments.rs:289` | pass | The fixture builds the real runtime with `configured = false`, so no grant token is present; the test asserts `404`, no state change, and no credential echo. |
| Missing and wrong bearer credentials return `401`, record `PaymentGrantRejected` events, leave state unchanged, and echo no secret | `rust/tests/server_payments.rs:306`, `rust/tests/server_payments.rs:343`; `rust/src/server/payments.rs:42`, `rust/src/server/payments.rs:44` | pass | Each attempt returns `401`; after shutdown and database reopen, the rejected-event count is two; no posting, period, or balance exists; responses, audit text, and the rendered `/login` and `/site` pages contain no test credential or signing key. |
| A body above `GRANT_PAYLOAD_MAX` (4 KiB) is refused with `413`; unknown fields and malformed JSON are refused with category-only `400` before handler side effects | `rust/tests/server_payments.rs:361`, `rust/tests/server_payments.rs:374`; `rust/src/billing/payments.rs:29`, `rust/src/billing/payments.rs:239` | pass | The real `DefaultBodyLimit` mount is `rust/src/server/mod.rs:1627`; no posting, period, audit, or balance change exists after any refusal, and no field name or value is echoed. |
| A valid confirmation applies one posting and one audit row; an exact replay is a success no-op; a same-reference different-amount confirmation returns `409` with no state change | `rust/tests/server_payments.rs:408`, `rust/tests/server_payments.rs:429` | pass | The top-up purpose opens no plan period; the existing plan-grant period test `rust/tests/billing_payments.rs:231` remains green and covers the plan-purpose period. Posting count stays one, audit count stays one, and balance stays 10,000,000 microdollars across replay and conflict. |
| Concurrent duplicate confirmations post exactly once, with one audit row and one balance movement | `rust/tests/server_payments.rs:447` | pass | Both requests start on a barrier and complete under a 10-second timeout; both return `200` with one `applied` and one `replayed` status; posting count and audit count are one. |
| Route tests exercise the real router, middleware, body limit, and configuration gate rather than the private handler | `rust/tests/server_payments.rs:147`; `rust/src/server/mod.rs:1626`, `rust/src/server/mod.rs:1627`; `rust/src/server/middleware.rs:80` | pass | The test sends raw HTTP over a loopback listener and constructs the shipped runtime; the grant route is mounted only when `state.server.grants_mounted()` and its middleware exemption is state-aware. |
| Payment grant token, signing key, wrong credential, and synthetic endpoint do not leak in responses, audit rows, rendered member or public pages, or configuration diagnostics | `rust/tests/server_payments.rs:306`, `rust/tests/server_payments.rs:361`, `rust/tests/server_payments.rs:408`, `rust/tests/server_payments.rs:494` | pass | The diagnostic test runs the shipped binary's `check-config`, confirms the payments surfaces are reported as configured, and asserts no token, wrong token, signing key, or `billing.example.test` host appears. |
| Existing billing payment, ledger, settlement, and write-path tests remain green | `rust/tests/billing_payments.rs`, `rust/tests/billing_ledger.rs`, `rust/tests/billing_settlement.rs`, `rust/src/db/domains/billing_write_path_tests.rs` | pass | Focused runs: `billing_payments` 8 passed, `billing_ledger` 11 passed, `billing_settlement` 8 passed, and `billing_write_path_tests` 8 passed. |
| Operator qualification procedure and evidence template cover checkout acceptance and expiry, authenticated credit confirmation with replay and conflict, consented top-up ask and confirmation, reconciliation, before/after snapshots, and sanitization | `docs/payment-boundary.md:242`, `docs/payment-boundary.md:293` | pass | The procedure explicitly says the live run is external and unperformed, requires removing credentials, keys, tokens, live URLs, and customer-identifying values, and records only status, category, timestamp, counts, and synthetic labels. |
| The operator procedure is linked from the deployment guide without changing deployment behavior | `docs/deployment.md:1165` | pass | The link targets `payment-boundary.md#operator-qualification-procedure` and adds no configuration or runtime instruction. |
| Full formatting, strict Clippy, default and no-default checks, serial workspace suite, tooling suite, release-doc validation, and whitespace check pass | Section 4 | pass | `cargo fmt --check`, strict Clippy, no-default check and Clippy, the serial workspace suite, `pytest tests/tooling/`, `validate_release_docs.py`, and `git diff --check` all exited 0 on the verified tree. |
| The external live operator-side run is performed and recorded | none | not run | This is an operator external action, not repository work; it remains the closure condition of `public-deployment` M010. |

## 3. Production implementation evidence

- `rust/tests/server_payments.rs`: six route-level tests with a loopback fixture that builds the shipped `ProcessRuntime`, `RuntimeGenerationFactory`, `RuntimeManager`, and `ServerRuntime`, binds a loopback listener, and sends raw HTTP requests to `POST /payments/credit`. The fixture uses synthetic test credentials and one migrated temporary SQLite database; it does not call `credit_grant` directly or construct a parallel router. The tests cover absent configuration, missing and wrong bearer with persisted rejected events after database reopen, oversized/unknown/malformed payloads, valid/replay/conflict postings, concurrent duplicates, and `check-config` redaction.
- `docs/payment-boundary.md`: the operator qualification procedure at line 242 and sanitized evidence template at line 293, covering checkout acceptance and expiry, credit confirmation, replay, conflict, consented top-up ask and confirmation, reconciliation, and sanitization. It does not contain a live endpoint, credential, signing key, or customer datum and does not claim the external run occurred.
- `docs/deployment.md`: the link at line 1165 to the operator qualification procedure.
- `rust/src/server/mod.rs:1626` and `rust/src/server/mod.rs:1627`: the existing mounted route and 4 KiB body limit, unchanged.
- `rust/src/server/payments.rs:42` and `rust/src/server/payments.rs:44`: the existing constant-time credential check and `PaymentGrantRejected` event recording, unchanged.
- `rust/src/billing/payments.rs:29` and `rust/src/billing/payments.rs:239`: the existing 4 KiB payload maximum and unknown-field denial, unchanged.
- The paired schema corrective committed as `6c1758a7` added `payment_grant_rejected` and `operator_service` to the persisted security-event vocabularies; no payment route or payment behavior changed.

## 4. Verification executed

### Commands run

```bash
cargo fmt --manifest-path rust/Cargo.toml --all -- --check
cargo clippy --manifest-path rust/Cargo.toml --workspace --all-targets -- -D warnings
cargo check --manifest-path rust/Cargo.toml --workspace --all-targets --no-default-features
cargo clippy --manifest-path rust/Cargo.toml --workspace --all-targets --no-default-features -- -D warnings
cargo test --manifest-path rust/Cargo.toml --test server_payments -- --test-threads=1
cargo test --manifest-path rust/Cargo.toml --test billing_payments -- --test-threads=1
cargo test --manifest-path rust/Cargo.toml --test billing_ledger -- --test-threads=1
cargo test --manifest-path rust/Cargo.toml --test billing_settlement -- --test-threads=1
cargo test --manifest-path rust/Cargo.toml --lib db::domains::billing_write_path_tests -- --test-threads=1
cargo test --manifest-path rust/Cargo.toml --workspace --all-targets -- --test-threads=1
uv run pytest tests/tooling/ -q --tb=short --maxfail=1
uv run python scripts/validate_release_docs.py
git diff --check
```

### Results

All commands exited 0 on the verified tree:

- Formatting and strict default-feature Clippy are clean.
- The no-default check and no-default strict Clippy are clean.
- `server_payments` passed 6 tests, including `configuration_diagnostics_redact_payment_secrets`.
- `billing_payments` passed 8 tests, `billing_ledger` passed 11 tests, `billing_settlement` passed 8 tests, and `billing_write_path_tests` passed 8 tests.
- The full serial workspace suite passed with every test binary reporting `test result: ok`.
- The tooling suite passed with 1 skipped.
- Release-doc validation reported 7 docs checked and status `pass`.
- `git diff --check` exited 0.

## 5. Invariant review

- EggPool holds no payment instrument, cardholder datum, or processor credential; no test or document adds a processor SDK, card form, hosted page, webhook parser, or live credential. The route tests use only synthetic test values.
- The route is mounted only when the grant credential is configured; the absent-configuration test proves `404` and the middleware exemption remains tied to `state.server.grants_mounted()` at `rust/src/server/middleware.rs:80`.
- Authorization uses the configured operator credential compared in constant time; the missing and wrong bearer tests both return `401` and persist `PaymentGrantRejected` events, with no credit and no credential echo.
- The 4 KiB body limit is applied by the route mount before the handler; the oversized test returns `413` with no posting, period, audit, or balance change. Unknown fields and malformed JSON return category-only `400` with no state change and no field echo.
- Only authenticated operator confirmation credits anything; replay and conflict behavior match the existing contract, and concurrent duplicate confirmation posts once.
- No secret appears in a response body, audit row, rendered page, configuration diagnostic, test output, closure record, or operator evidence template; the new `check-config` test asserts redaction of the test token, wrong token, signing key, and synthetic host.
- Route-level tests use the real router, middleware, body limit, and database; they synchronize on barriers and database state with bounded timeouts and no fixed sleeps.
- No settlement, ledger, billing, pricing, budget, plan, consent, top-up, or routing semantic changed; no schema, migration, configuration leaf, route, field, status code, or dependency was added by this milestone.
- Repository tests and the operator procedure do not claim the external live operator run occurred; that run remains the closure condition of `public-deployment` M010.

## 6. Failure and recovery review

- **Absent configuration or unconfigured credential:** the router returns `404`; the middleware never exempts the path; no handler, audit row, posting, period, or balance change occurs.
- **Missing or wrong bearer:** the handler returns category-only `401`, records one denied `PaymentGrantRejected` event per request, and leaves all money state unchanged. The events survive the server's bounded buffer flush and database reopen; the reopened database is asserted to contain two rejected events.
- **Oversized, unknown-field, or malformed payload:** the body limit or JSON decoder refuses before handler side effects; `413` or category-only `400` leaves no posting, period, audit, or balance change.
- **Valid confirmation, replay, and conflict:** one transaction posts and audits; an exact replay returns success without a second posting; a conflicting amount returns `409` without state change.
- **Concurrent duplicate:** two requests start on a barrier, both complete under a bounded timeout, one observes `applied` and one `replayed`, and exactly one posting, audit row, and balance movement exists.
- **Restart:** the persisted security-event rows and idempotent ledger state survive the fixture's shutdown and reopen; no in-memory grant queue exists.
- **External service unreachable:** the request path never calls the operator's billing service; an unreachable service does not affect local route tests, but the live operator qualification remains unperformed.

## 7. Migration and compatibility review

- No new schema migration, configuration leaf, route, field, status code, dependency, or request/response contract was added by M011. The existing `/payments/credit` contract, mount condition, middleware exemption, 4 KiB body limit, credential comparison, payload shape, audit event, idempotency, and conflict behavior are unchanged.
- The paired schema corrective `6c1758a7` (public-deployment M063) is the only schema change that supports this evidence: SQLite v88 rebuilds `security_events` and generated PostgreSQL v89 replaces two CHECK constraints to admit `payment_grant_rejected` and `operator_service`; the frozen v87 baseline and 087/088 PostgreSQL migrations stay byte-identical, and the current logical manifest is v88.
- Existing `billing_payments`, `billing_ledger`, `billing_settlement`, and `billing_write_path_tests` remain green, so the payment, ledger, and settlement contracts are compatible.
- The documentation changes add a procedure and a link only; they do not alter deployment behavior, defaults, or the live-run requirement.

## 8. Security review

- The operator credential is compared by `crate::billing::payments::credential_matches` at `rust/src/server/payments.rs:42`; no timing or credential value is exposed.
- Refusals use category-only detail strings; unknown fields and malformed JSON are denied through `#[serde(deny_unknown_fields)]` at `rust/src/billing/payments.rs:239`; the body is bounded at `GRANT_PAYLOAD_MAX` = 4 KiB at `rust/src/billing/payments.rs:29`.
- Test material is synthetic and distinctly named; reproduction checks assert that `TEST_GRANT_TOKEN`, `TEST_WRONG_TOKEN`, `TEST_SIGNING_KEY`, and the synthetic `billing.example.test` host do not appear in response bodies, audit rows, rendered `/login` and `/site` pages, or `check-config` output.
- The operator procedure requires the operator to remove credentials, signing keys, grant tokens, live URLs, endpoints, and customer-identifying values before publishing evidence; no live secret or endpoint is present in the repository documents.
- No new privileged surface, route, or authorization path was added; the route remains behind the operator credential and absent configuration leaves it unmounted.

## 9. Documentation and operations

- `docs/payment-boundary.md:242` now contains the operator qualification procedure, and `docs/payment-boundary.md:293` the evidence template. The procedure covers checkout acceptance and expiry, authenticated credit confirmation, exact replay and `409` conflict, consented top-up ask and later confirmation, reconciliation observations, before/after counts and balance snapshots, and sanitization.
- `docs/deployment.md:1165` links to `payment-boundary.md#operator-qualification-procedure` without changing deployment behavior.
- `plans/implementation/public-production/011-payment-boundary-qualification-evidence.md` is marked `implemented`; `plans/closure/public-production/011-status.md` is this record.
- The existing operator documentation remains accurate: the live run is external, the repository cannot perform it, and the operator must use the shipped binary, a disposable instance with `[billing].allowance_accounting = true`, a configured `[payments]` section, and synthetic account and plan state.

## 10. Unresolved findings

| Severity | Finding | Impact | Required action |
|---|---|---|---|
| low | The external live operator-side billing run has not been performed in this repository session. | Checkout acceptance and expiry, the real receiver's idempotency and conflict behavior, the ask-to-confirmation top-up leg, and reconciliation remain unproven against the operator's service. | The operator runs the procedure at `docs/payment-boundary.md:242` against a disposable real instance, records the sanitized evidence, and attaches it to the external condition of `public-deployment` M010. |

## 11. Roadmap disposition

Milestone closed; no unresolved critical or high finding and no open corrective plan. `public-production` M010's security-hardening verification dependency is satisfied by the closed `security-hardening` milestones and their decision briefs, and the presentation-closure milestone may proceed once its implementation commits are present. `public-deployment` M010 remains conditionally closed with its external operator-side billing run unproven and unchanged; this milestone neither edits that closure record nor claims the live run.

## 12. Registry updates

Applied in the same commit as this record:

- `plans/implementation/public-production/011-payment-boundary-qualification-evidence.md`: `Status: implemented`.
- `plans/subsystems/public-production-roadmap.md`: §4 records the closed public-production M011 repository evidence and the remaining external live run; §12 row 11 is `closed` with this record linked.
- `plans/registry.md`: the public-production summary records public-production M011 closed; the public-production M011 row is `implemented` with its closure evidence; a `Recently closed` row records this closure record.
