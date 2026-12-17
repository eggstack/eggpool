# Public Deployment Milestone 010 — Operator Payment Boundary and Auto Top-Up

Status: implemented

Blocker: the operator's billing service (interface). Milestone 9 is closed, so
the ledger this boundary credits exists and the implementation of these three
interfaces is in place. What remains is external: no closure can be claimed
until a real operator-side service verifies that a signed checkout is accepted
and expires, that one authenticated credit confirmation posts once and replays
once, and that a top-up delivery is an ask rather than a credit. The plan stays
blocked on that run, not on any repository work.

Repository baseline: `bd84aec1` on `feat/routing-exposure-provider-family-correction`

Source roadmap:

- `plans/subsystems/public-deployment-roadmap.md#milestone-10--operator-payment-boundary-and-auto-top-up`

Long-term requirements:

- `plans/000-long-term-specification.md#2-end-state-invariants-normative`
  (invariant 14; the §6 non-goal that EggPool holds no payment instrument)
- `plans/001-terminology-and-domain-model.md#identity-and-lifecycle-terms`

Applicable ADRs:

- `plans/adrs/ADR-0015-prepaid-balance-plan-allowance-and-operator-payment-boundary.md`
  decision 4 (the three interfaces, recorded consent, and the rule that a
  top-up credits only on the operator's confirmation), plus decisions 3 and 7
- `plans/adrs/ADR-0014-billing-settlement-record-and-endpoint-contract.md`
  (the outbound delivery pattern this reuses; unchanged)
- `plans/adrs/ADR-0013-deployment-profiles-and-authorized-upstream-redistribution.md`

No further ADR is required: ADR-0015 already fixes the protocol, the
authentication model, and the credential owner, which are the three reasons
this work would otherwise need one.

Primary class: capability

## 1. Objective

One bounded outcome: an account holder can raise their own balance or open a
plan period through the operator's billing service, in round dollar amounts,
without EggPool ever holding, transmitting, or storing a payment instrument.

## 2. Why this milestone is not ready

The hard dependency is milestone 9 (the posting ledger, the plan period, and
the admission split). Nothing here can post a `topup` or open a period until
those exist, and an inbound credit endpoint that cannot be observed to change a
balance cannot be accepted.

An interface dependency is also unresolved in the physical sense: the operator's
billing service is software this repository does not ship. The contract is
fixed by ADR-0015 decision 4, so implementation may proceed against a loopback
test double, but closure needs one real operator-side run or an explicitly
recorded substitute.

## 3. Current implementation evidence

**The outbound delivery pattern exists and is closed.** M007 shipped one
leased task that claims due rows from `billing_settlement_delivery`, posts them
under `Idempotency-Key: <settlement_id>`, classifies the answer, and bounds
retries. `rust/src/billing/delivery.rs` owns it; `rust/src/billing/contract.rs`
owns the record shape. The retry bounds and the backoff cap are fixed, not
configurable, per the `[billing]` comment in `rust/config.example.toml`.

**There is no inbound authenticated machine surface today.** Every existing
route is either browser-session authenticated, member-token authenticated, or
the sessionless public registration surface. An operator service calling
EggPool is a new caller class, so it needs its own authenticated route rather
than a new permission on an existing one.

**No secret is ever displayed.** `/admin/billing` edits tariffs and retries
settlements but never shows or edits the endpoint or its token:
`render_billing_admin(revision, tariffs, settlements, counts, unbillable, csrf)`
takes no endpoint argument. The `[billing]` credential is
`token`/`token_env` exactly-one-of, held as a secret, never stored, exported, or
logged. The new secrets follow that rule without exception.

**Consent has no home.** There is no table, surface, or audit action for a
terms acceptance, and the processor's own guidance requires the recorded
agreement to name unscheduled top-ups.

**Round-dollar amounts are unrepresentable at the request level.** A settlement
is integer microdollars; the paid evidence records 15 for one token. This
milestone is where that observation becomes the reason the amounts are dollars:
a top-up is a whole-dollar amount chosen from a small set or typed by the user
within an admin ceiling, and a plan is a round price in the $10-$50 range.

## 4. Invariants that must not regress

- EggPool holds no payment instrument, no cardholder datum, and no processor
  credential. No new dependency may add a processor SDK.
- A credit is applied only from an authenticated operator confirmation. A
  redirect return, a browser callback, or a client claim is never evidence of
  payment, and no route may treat one as such.
- Every credit is idempotent on the operator's payment reference; a replay
  changes no balance, and a replay with a different amount is a conflict, never
  a second grant.
- Amounts are integer microdollars and inside the configured bounds before a
  link is signed and again when a grant arrives.
- No secret reaches a log, a diagnostic, a database row, an export, or a
  rendered page.
- The request path never waits on the operator's service. A top-up that cannot
  be requested never fails a request; it leaves the balance unchanged.
- The settlement contract, its delivery, and its export are untouched.
- `local` runs none of this: the section is never read when unconfigured.

## 5. Scope

### In scope

- A `[payments]` configuration section with secrets held like `[billing]`.
- A signed, short-lived checkout redirect from the member surface.
- One authenticated inbound credit-grant endpoint, idempotent on the operator's
  payment reference, bounded, and audited.
- An auto top-up request enqueued on a threshold crossing, delivered by the
  existing leased loop and retry policy, with failure disabling the feature.
- Recorded consent with a terms version, and the member surface that captures
  it.
- Operator surfaces: bounds, ceiling, per-account state, and failure visibility.

### Explicitly out of scope

- Any processor SDK, webhook receiver, card form, or hosted payment page served
  by EggPool.
- Tax calculation, invoicing, credit notes, and rail refunds.
- Prorating a plan for a mid-cycle change; ADR-0015 defers it.
- Payout, transfer between accounts, or a cash-value representation.
- Dunning beyond the single failure rule.

## 6. Required production changes

### 6.1 Configuration

A `[payments]` section, restart-required, every leaf classified in
`rust/src/config_reload_policy.rs` and counted in the reload census:

- `checkout_base_url` — the operator service the browser is redirected to;
  `https` required except on a loopback host, matching the `[billing]` rule.
- `signing_key` / `signing_key_env` — exactly one, the HMAC key for the
  redirect, held as a secret.
- `grant_token` / `grant_token_env` — exactly one, the bearer credential the
  operator service presents to EggPool.
- `topup_url` — where an auto top-up request is delivered.
- `default_amount_microdollars`, `max_amount_microdollars` — the default and the
  admin ceiling, whole dollars expressed as integer microdollars.
- `auto_topup_threshold_microdollars` — the default threshold a member may
  raise or lower within bounds.

Validation is fail-closed: a missing signing key, a plain-http non-loopback
URL, a ceiling below the default, or a threshold above the ceiling fails config
load with a typed, secret-free error. The whole section is inert when absent.

### 6.2 Checkout redirect

A member-authenticated, CSRF-protected request builds a redirect to the
operator service carrying: account id, purpose (`plan` or `topup`), the plan id
or the amount, an issue timestamp, and an expiry (short, minutes). The
parameters are canonicalized and signed with `signing_key`; the signature and
the parameters travel in the query. Nothing is stored server-side, because a
replayed link can only re-open a checkout page — the money moves solely through
6.3, which is idempotent.

### 6.3 Inbound credit grant

One route, mounted only when `[payments]` grants are configured. `POST` with the
bearer credential compared in constant time, a bounded small body, and a
payload naming: the operator's payment reference, the account, the amount, the
purpose, and — for a plan — the period start and end the rail reports.

- `topup` posts a `topup` credit to the prepaid bucket.
- `plan` opens a `billing_plan_periods` row and posts a `grant` to the plan
  bucket, with the period authoritative from the payload, never from a local
  calendar.
- Same reference and same amount is a no-op answered successfully; same
  reference and a different amount is `409` and posts nothing.
- An amount outside `[1, max_amount_microdollars]`, an unknown plan, an unknown
  account, or a malformed period is refused before any post.
- Every accepted grant writes an audit row naming the actor
  (`operator-billing`) and the reference, and no secret.

### 6.4 Auto top-up

When a posting leaves the prepaid bucket below the account's threshold, and the
account has auto top-up enabled with consent recorded, enqueue one
`billing_topup_requests` row keyed by the crossing (`(account_id, posting_id)`),
carrying the account's configured amount and a deterministic idempotency key.

Delivery reuses the existing leased loop and its fixed retry policy through a
second table rather than a second scheduler; the settlement delivery table is
not reshaped, so the closed M007 evidence stays valid. A successful
delivery is not a credit: the operator confirms separately through 6.3. A
terminal failure disables auto top-up for that account, writes an audit row, and
notifies the member; it never retries in a loop and never re-enables itself.

### 6.5 Consent

`billing_payment_consent` — `account_id`, `terms_version`, `accepted_at`,
`actor`, and a bounded note. Enabling auto top-up requires a consent row whose
`terms_version` matches the version the rendered terms display; a version bump
requires fresh consent before the next charge. The terms text names on-behalf-of
charges, unscheduled top-ups, how the amount is determined, and how to cancel.

### 6.6 Member and operator surfaces

- `/account`: both balances, a top-up action with the default amount and a
  custom amount bounded by the ceiling, a plan action for a priced plan, the
  auto top-up settings, the consent control, and a read-only posting history.
- `/admin/billing`: the configured bounds and URLs read-only, the ceiling
  editable, per-account auto top-up state, failed and pending top-up rows, and a
  manual re-enable. Secrets are redacted exactly as the `[billing]` token is.

### 6.7 Guards

Statement-level coverage for every new statement joins
`rust/src/billing/mod.rs::write_path_tests`; the reload census learns the new
`[payments]` rows; the migration (`v76`) gains its checksums entry.

## 7. Ordered work packages

### Work package A — Configuration, secrets, and route mounting

Intent: the boundary is inert and safe when unconfigured.

Required changes: `[payments]` parsing and fail-closed validation, secret
handling, reload classification, and a route group mounted only when configured.

Acceptance evidence: an absent section mounts nothing and reads no secret; a
plain-http non-loopback URL is refused; a secret never appears in `check-config`
output or a diagnostic.

### Work package B — Checkout redirect and member surfaces

Intent: a member can start a round-dollar purchase without EggPool seeing an
instrument.

Required changes: the signing helper, the redirect route, and the member
surfaces in 6.6.

Acceptance evidence: signature vectors for a valid, a tampered, and an expired
link; a custom amount above the ceiling is refused before signing; the browser
leaves EggPool and no request-path code runs.

### Work package C — Inbound credit grant

Intent: money becomes balance only on the operator's authenticated word.

Required changes: the route, constant-time auth, idempotency on the reference,
bounds, period opening, and audit.

Acceptance evidence: a valid grant moves exactly the amount; a replay is a
no-op; a different amount on the same reference is `409`; an out-of-bounds
amount, an unknown account, and a missing credential are all refused; a
concurrent duplicate posts once.

### Work package D — Auto top-up and failure handling

Intent: the balance refills itself once, safely, or says so and stops.

Required changes: the enqueue on a threshold crossing, the second delivery
table on the existing loop, and the disable-on-failure rule.

Acceptance evidence: exactly one request per crossing; a repeated posting does
not enqueue twice; a loopback receiver that always fails disables the feature
and never re-enables it; a delivered request credits nothing until 6.3 runs.

### Work package E — Consent, documentation, and guards

Intent: the charge is one the member agreed to, and an operator can implement
the other side.

Required changes: consent storage and capture, `docs/payment-boundary.md`
describing all three interfaces for an implementing operator, the config
example and manifest re-lock, and the guard updates.

Acceptance evidence: auto top-up cannot be enabled without matching consent; a
version bump blocks the next charge until re-consent; the documentation is
sufficient to implement a conforming service; guards pass.

## 8. Failure, cancellation, restart, contention semantics

- **Operator unreachable at checkout.** The member sees a redirect failure; no
  balance changes.
- **Grant arrives twice.** The unique key refuses the second post; the answer is
  a success no-op.
- **Grant arrives with a conflicting amount.** `409`, nothing posted, audited.
- **Crash between grant receipt and post.** One transaction; either the post
  and its audit row exist or neither does.
- **Auto top-up requested, operator never confirms.** The balance is unchanged;
  the request goes terminal after the fixed attempt ceiling and the feature is
  disabled.
- **Concurrent threshold crossings.** Each crossing has its own posting id, and
  the account-level enable flag is re-read inside the enqueue transaction.
- **Restart.** Pending top-up rows are due rows, not in-memory state; the leased
  loop resumes them.

## 9. Compatibility and migration

- Append-only migration `v76` for the consent, top-up request, and audit-shape
  additions; `checksums.json` gains the entry.
- No change to `billing_settlements`, its delivery table, or its export.
- `[payments]` is new, so no existing configuration changes meaning; an absent
  section preserves today's behavior exactly.
- The new route is unreachable unless configured, and is never added to any
  unconditionally-public list.
- `--no-default-features` parity is required.

## 10. Required tests

- `rust/tests/billing_payments.rs` (new): signature validity, tamper, expiry,
  grant idempotency and conflict, bounds, consent gating, the once-per-crossing
  rule, and disable-on-failure.
- A loopback conforming payment service double for the end-to-end path.
- `rust/tests/billing_ledger.rs` additions: a `topup` posting and a
  plan-period grant through the boundary rather than an operator action.
- `rust/src/billing/mod.rs::write_path_tests`: the new statement census.
- Negative security: a missing or wrong bearer, an oversized body, a replayed
  reference, a foreign account, and a secret in a rendered page.
- Reload census and migration tests.

## 11. Required verification commands

```bash
cargo fmt --manifest-path rust/Cargo.toml --all -- --check
cargo clippy --manifest-path rust/Cargo.toml --workspace --all-targets -- -D warnings
cargo clippy --manifest-path rust/Cargo.toml --workspace --all-targets --no-default-features -- -D warnings
cargo test --manifest-path rust/Cargo.toml --test billing_payments -- --test-threads=1
cargo test --manifest-path rust/Cargo.toml --test billing_ledger -- --test-threads=1
cargo test --manifest-path rust/Cargo.toml --test billing_settlement -- --test-threads=1
cargo test --manifest-path rust/Cargo.toml --workspace --all-targets -- --test-threads=1
uv run pytest tests/tooling/ -q --tb=short
uv run python scripts/validate_release_docs.py
```

## 12. Documentation updates

- `docs/payment-boundary.md` (new): the three interfaces, the signing canonical
  form, the grant payload and its idempotency rule, the top-up request, the
  consent requirement, and what the operator owns.
- `docs/deployment.md`: enabling payments, the required secrets, and the fact
  that EggPool stores no instrument.
- `architecture/deep-dive-billing.md`: the boundary and its failure modes.
- `rust/config.example.toml` plus the manifest re-lock.
- `CHANGELOG.md`; roadmap and registry rows.

## 13. Acceptance criteria

- A member can add a round-dollar top-up through the operator's service and see
  the balance rise, with no instrument touching EggPool.
- A plan purchase opens a period whose grant equals the plan's frozen dollar
  quota, with the period taken from the rail.
- A replayed confirmation changes nothing; a conflicting one is refused.
- Auto top-up fires once per threshold crossing, never on its own after a
  failure, and only with recorded consent.
- No secret is displayed, logged, stored, or exported, and `check-config`
  reports the section as configured without its values.
- With `[payments]` absent, nothing mounts and no behavior changes.

## 14. Stop conditions

Stop and report rather than improvise when:

- the operator contract needs a field that would carry card data into EggPool;
- a processor SDK would be required, or a credential would have to live in
  EggPool;
- a grant cannot be made idempotent from the operator's reference alone;
- consent cannot be recorded with a version the member actually saw;
- auto top-up cannot be bounded to one attempt per crossing without a second
  scheduler.

## 15. Closure evidence required

- A real or recorded-substitute operator-side run: checkout, confirmation, and
  one auto top-up, with the resulting postings shown.
- Per-criterion evidence for section 13, labelled local or CI truthfully.
- The negative-security results, including a granted-secret leak check.
- The unchanged `billing_settlement` suite, as proof the closed contract did not
  move.
- Migration, reload-census, and full-suite results.
- Residual findings, severity-tagged, including the operator's regulatory
  question in ADR-0015 decision 7 as an operator duty rather than a software
  one.

## 16. Handoff notes

- Rust tests are serial: `--test-threads=1`.
- The redirect is the browser's journey, not an EggPool HTTP client; no client
  dependency is added for it.
- Reuse the delivery loop's fixed retry policy; do not configure a second one.
- Treat every inbound field as untrusted: bound the body, validate the amount
  against configuration, and never echo a secret.
- A successful top-up delivery is not a credit. Only the authenticated grant
  moves money.
