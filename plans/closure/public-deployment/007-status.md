# Public Deployment Milestone 007 — Closure Status

Status: closed

Source implementation plan:

- `plans/implementation/public-deployment/007-billing-metering-and-settlement-boundary.md`

Source subsystem roadmap:

- `plans/subsystems/public-deployment-roadmap.md#milestone-7--billing-metering-and-settlement-boundary`

Decision record implemented as written:

- `plans/adrs/ADR-0014-billing-settlement-record-and-endpoint-contract.md`

Repository baseline reviewed: `94694088` plus the closure change set in this
worktree, which adds the request-level paid settlement test of §4 and the
operator-doc corrections of §9.

Implementation commits or pull requests:

- `5c652075` — the settlement boundary: the tariff store, the admission
  snapshot, the settlement and delivery tables, the delivery task, the operator
  surfaces, and M006's registration work.
- `94694088` — the registration follow-up in the same change set; it touches no
  billing code.
- No pull request. Verification is local (macOS arm64, Rust 1.89); no CI job
  ran for this change set.

## 1. Executive finding

Under `public-paid`, a completed logical request now produces exactly one
immutable settlement record priced from the tariff revision captured when that
request was admitted, and the record is delivered to one operator-configured
endpoint under a stable idempotency key. The record is written inside the
request's own finalization transaction, so there is no second commit and no
second writer, and delivery is a generation-leased background pass that never
touches a request. The evidence is request-level: a served `public-paid`
runtime receives one `POST /v1/chat/completions`, answers 200, and commits one
settlement of 15 microdollars — 3 for the input token and 12 for the output
token at prices of 3,000,000 and 12,000,000 microdollars per million — with one
token each side, no cached tokens, `free = 0`, the admission revision, the
authenticated owner, and one delivery row that is still undelivered because the
configured endpoint is a reserved-but-dropped loopback port. The unbillable
count is zero, which is this plan's own closure gate.

The milestone also retires `DeploymentProfileError::Unimplemented` for
`public-paid`, so the variant no longer exists in `rust/src`.
`public-paid` now starts when its attestation and billing declarations hold and
refuses with the name of the missing configuration key otherwise; `local` and
`public-invited` write no settlement row and add no snapshot query, because the
admission snapshot is gated on the profile and a NULL `tariff_revision` makes
the finalization write unreachable.

## 2. Requirement-to-evidence matrix

Every acceptance criterion of the plan's §13 and every work package of its §7
appears below.

| Requirement | Evidence | Result | Notes |
|---|---|---|---|
| §13.1 One settlement per completed logical request under `public-paid`, none elsewhere | `rust/tests/billing_settlement.rs::a_paid_profile_settles_one_completed_request_while_delivery_is_unreachable` | pass | Real generation, real listener, one 200 response, then `COUNT(*) FROM billing_settlements` = 1 and exactly one logical request carrying that revision |
| §13.2 The record carries the full field set | same test | pass | Amount, both token counts, both cache counts, `free`, `tariff_revision`, owner, request id, and both applied prices are read back and asserted |
| §13.3 The amount is the per-component floor sum with no float; free is a stored zero | `rust/src/billing/settlement.rs::each_component_is_floored_before_the_sum`, `a_free_path_always_amounts_to_zero`; paid test | pass | 15 = floor(1 × 3) + floor(1 × 12) |
| §13.4 No priced component comes from a defaulted zero | `settlement.rs::nonzero_cache_prices_require_reported_cache_counts`, `zero_cache_prices_do_not_require_cache_counts`, `reasoning_tokens_are_never_priced_separately`; `billing_settlement.rs::unbillable_request_count_ignores_unpriced_and_settled_requests` | pass | A priced component without its reported count makes the request unbillable |
| §13.5 A retried delivery reuses the id, the header key, and a byte-identical body | `billing_settlement.rs::delivery_retry_reuses_contract_headers_and_identical_body` | pass | Loopback receiver observes `Authorization`, `Content-Type`, `Idempotency-Key`, `EggPool-Contract` |
| §13.6 The classification table: 2xx + reference delivers, 2xx without one fails, 409 delivers, retryable classes stay pending, other 4xx fail terminally, and the record is never deleted or replaced | `rust/src/billing/delivery.rs::classification_covers_receiver_contract_and_http_classes`; `billing_settlement.rs::delivery_run_pass_records_the_status_of_every_terminal_rejection`, `delivery_attempt_and_age_limits_terminalize_pending_rows`; `tests/tooling/test_billing_settlement_guard.py` | pass | The unit classifier covers 409 delivered, 400/401/422 terminal, and 408/425/429/500/503 retryable; the integration test then observes a 503 → 201 retry, a 400 terminal, a 409 delivered, and a 204 without a reference failed. The guard asserts no `UPDATE`/`DELETE` against either settlement table |
| §13.7 An unreachable endpoint changes no request's status or latency, and the backlog survives a restart | paid test (endpoint is a dropped loopback port; the request still answers 200) | pass | Durability is a row, so a restart resumes it; the restart transcript itself is the §10 low finding |
| §13.8 `local` and `public-invited` are behaviourally unchanged and write nothing | `rust/src/coordinator/publication.rs:823` gates the snapshot on `billing_enabled`; `rust/src/coordinator/finalization.rs:625` requires a non-NULL `tariff_revision` | pass (structural) | Two independent gates; no profile-conditional branch reaches the insert. Covered by the full suite rather than a dedicated paid-vs-local test |
| §13.9 `public-paid` starts only when its declarations hold and otherwise refuses with the named prerequisite | `rust/src/deployment.rs` `PublicPaid` arm; `check-config` on an isolated instance, two configurations | pass | Refusal names `[billing].endpoint`; resolution prints `Billing: configured (host=127.0.0.1, loopback http)` with no path and no token |
| §13.10 The bearer secret is in no row, export, log, diagnostic, or status line | `tests/tooling/test_billing_settlement_guard.py`; `check-config` output | pass | The credential is a `SecretString`; the endpoint is split at load so userinfo and query cannot exist |
| §13.11 Every new mutation is admin- and CSRF-fenced, writes one audit row, and settlement facts are never updated | `billing_settlement.rs::billing_admin_routes_render_and_fence_mutations_with_audit`, `tariff_revision_export_range_retry_and_audit_are_bounded` | pass | Both mutations audited; retry keeps the key and body |
| §7 A — configuration, secret, reload census | `rust/src/config.rs` `[billing]` (five leaves); `tests/runtime_lifecycle_r005.rs::exact_r001_field_dispositions_are_ported` | pass | Census 187 total / 64 live / 123 restart-required; M007 added the five restart-required billing rows |
| §7 B — migration, head, immutability structure | `rust/assets/db/migrations/0074_billing_settlement.sql`; `tests/build_manifest.rs`; `tests/database_compatibility.rs` | pass | Additive only: two table groups, three nullable columns, one due index, no rebuild |
| §7 C — tariff store and operator editing | `tariff_revision_export_range_retry_and_audit_are_bounded`; `rust/src/billing/tariff.rs` unit tests | pass | Copy-forward revision with a compare-and-swap bump |
| §7 D — admission snapshot and the settlement write | paid test; `settlement.rs` unit tests; `rust/src/db/hot_statements.rs` | pass | Every new statement is registered; cache capacity 54 → 61 |
| §7 E — delivery client, state machine, scheduler | `delivery_retry_reuses_contract_headers_and_identical_body`, `delivery_run_pass_records_the_status_of_every_terminal_rejection`, `delivery_attempt_and_age_limits_terminalize_pending_rows` | pass | `billing_delivery` is the eighth `RUNTIME_TASK_NAMES` entry, generation-leased |
| §7 F — operator surfaces | `billing_admin_routes_render_and_fence_mutations_with_audit`, `settlements_export_command_accepts_date_bounds_limit_and_output`, `unbillable_request_count_ignores_unpriced_and_settled_requests` | pass | Page, retry, export, status line, and `check-config` line |
| §7 G — profile prerequisite and startup | `check-config` both configurations; `rust/tests/deployment_profile.rs` | pass | `Unimplemented` removed from the enum once no arm returned it |
| §7 H — documentation, guards, operator proof | `tests/tooling/test_billing_settlement_guard.py`; `architecture/deep-dive-billing.md`; §9 | pass | The proof is §4; its remaining gap is the §10 low finding |

## 3. Production implementation evidence

- `rust/src/config.rs`: the `[billing]` section — `endpoint`, `token`,
  `token_env`, `timeout_s` (1–60), `batch_size` (1–128) — with a validator
  that refuses a non-loopback `http` endpoint, userinfo, a query, and a
  fragment; all five leaves are restart-required.
- `rust/assets/db/migrations/0074_billing_settlement.sql`:
  `billing_tariff_state`, `billing_tariff_revisions`,
  `billing_settlements` (`UNIQUE(request_id)`, no foreign keys, so a record
  outlives the rows it names), `billing_settlement_delivery` with its due
  index, and three nullable `requests` columns added by
  `ALTER TABLE ADD COLUMN`.
- `rust/src/billing/`: `mod.rs`, `tariff.rs` (copy-forward revisions and the
  compare-and-swap edit), `settlement.rs` (the billable predicate and the
  integer amount), `delivery.rs` (client, classifier, backoff, pass), and
  `contract.rs` (the contract-1 body).
- `rust/src/coordinator/publication.rs:823`: the profile-gated admission
  snapshot, which writes `tariff_revision`, `plan_id`, and
  `plan_assignment_version` through the existing `INSERT INTO requests`.
- `rust/src/coordinator/finalization.rs:617-690`: the settlement and delivery
  inserts inside `TransactionKind::Finalization`, gated on the terminal
  transition, `attempt_changed == 1`, `Completed`, a logical request, and a
  non-NULL tariff revision, with `ON CONFLICT(request_id) DO NOTHING`.
- `rust/src/task_supervisor.rs:101-110`: `RUNTIME_TASK_NAMES` is now eight
  entries with `billing_delivery` as an `ActiveGenerationLeased` task.
- `rust/src/server/mod.rs:1486-1493`: `GET /admin/billing`,
  `POST /admin/billing/tariff`, and
  `POST /admin/billing/settlements/{settlement_id}/retry`, beside
  `/admin/registration`.
- Operator surfaces: the `eggpool settlements export` command with a clamped
  limit, the `eggpool status` billing line, and the `eggpool check-config`
  billing line.

## 4. Verification executed

### Commands run

```bash
cargo fmt --manifest-path rust/Cargo.toml --all -- --check
cargo clippy --manifest-path rust/Cargo.toml --workspace --all-targets -- -D warnings
cargo clippy --manifest-path rust/Cargo.toml --workspace --all-targets --no-default-features -- -D warnings
cargo check --manifest-path rust/Cargo.toml --workspace --all-targets --no-default-features
cargo build --manifest-path rust/Cargo.toml
cargo build --manifest-path rust/Cargo.toml --locked --release
cargo deny --manifest-path rust/Cargo.toml check
cargo test --manifest-path rust/Cargo.toml --test billing_settlement -- --test-threads=1
cargo test --manifest-path rust/Cargo.toml --test build_manifest -- --test-threads=1
cargo test --manifest-path rust/Cargo.toml --workspace --all-targets --locked --no-fail-fast -- --test-threads=1
uv run pytest tests/tooling/ -q --tb=short --maxfail=1
uv run ruff format --check scripts/ tests/tooling/
uv run ruff check scripts/ tests/tooling/
uv run pyright scripts/
uv run python scripts/validate_release_docs.py
```

### Results

- `billing_settlement`: 8 passed, 0 failed.
- Unit tests: 7 in `rust/src/billing/settlement.rs`, 3 in `tariff.rs`,
  2 in `delivery.rs`, 2 in `contract.rs`.
- `build_manifest`: 4 passed after re-locking the example-config digest this
  change set edited.
- The full serial workspace suite reports 104 `test result:` lines and 1448
  passed tests with zero failures and `--no-fail-fast`.
- `cargo check --no-default-features --all-targets`: 0 errors; the
  matching no-default Clippy run reports 0 warnings.
- `cargo deny check`: advisories, bans, licenses, and sources each report `ok`.
- The locked release build (`--locked --release`) succeeds.
- Tooling suite: 306 passed, 1 skipped, 0 failed in 90.37 s, including
  `test_installer.py::test_quick_installer_harness_passes`.
- `check-config`, `public-paid` without `[billing]`: refused, naming
  `[billing].endpoint`.
- `check-config`, `public-paid` with a loopback endpoint and token: loads and
  prints `Billing: configured (host=127.0.0.1, loopback http)` — no path, no
  credential.

Request-level paid evidence, from
`a_paid_profile_settles_one_completed_request_while_delivery_is_unreachable`:

| Fact | Observed |
|---|---|
| Response | `HTTP/1.1 200` from `POST /v1/chat/completions` on a served `public-paid` runtime |
| Settlements | exactly 1 |
| Amount | 15 microdollars (3 input + 12 output) |
| Tokens | input 1, output 1, cache read 0, cache write 0 |
| Prices | 3,000,000 and 12,000,000 |
| Free marker | 0 |
| Tariff revision | the revision the operator's edit returned |
| Owner | the authenticated principal |
| Delivery rows | 1, none delivered (endpoint is a dropped loopback port) |
| Logical requests at that revision | 1 |
| `unbillable_request_count` | 0 |

No CI job ran. Every result above is local.

## 5. Invariant review

| Invariant (plan §4) | Evidence | Result |
|---|---|---|
| Invariant 14: a charge derives only from a settlement record | paid test reads the amount from `billing_settlements`; no path reads `cost_microdollars` | pass |
| No network on the request path | the paid test's endpoint is unreachable and the request still answers 200; delivery is a separate task | pass |
| One SQLite gate, one transaction per lifecycle step | the insert is inside `TransactionKind::Finalization`; no new transaction kind, no writer in `server/*` | pass |
| Immutability | separate delivery table; the guard test asserts no `UPDATE`/`DELETE` against the settlement tables | pass |
| Secrets | `SecretString`; guard test; `check-config` line omits path and credential | pass |
| `local` unchanged | profile-gated snapshot plus a NULL-revision gate at finalization | pass (structural) |
| Fail closed | `public-paid` refuses without its declarations; an unreadable tariff state fails the publication instead of producing a zero amount | pass |
| Bounded everything | batch size, attempts, 30 s→24 h backoff, 7-day cycle, pass deadline, export limit, admin list | pass |
| Admin authority unchanged | `billing_admin_routes_render_and_fence_mutations_with_audit` | pass |

## 6. Failure and recovery review

- **Duplicate finalization.** `ON CONFLICT(request_id) DO NOTHING` and the
  delivery row inserted only when a row was inserted, so a re-run writes
  nothing and never resets delivery state.
- **Duplicate delivery.** A crash between send and acknowledgement can send
  twice. The body and `Idempotency-Key` derive from the stored row, so they are
  byte-identical and an idempotent receiver converges. This is at-least-once,
  never exactly-once, and the record claims nothing more.
- **409 and missing reference.** A 409 is delivered, with a reference when the
  body carries one. A 2xx without a reference is terminal `failed`, because
  without it the operator cannot reconcile.
- **Crash between send and acknowledgement.** The row stays `pending`; the next
  pass retries the same key.
- **Restart.** Pending rows persist and resume on the next tick; a restart never
  deletes, rewrites, or re-prices a record.
- **Reload window.** The task is generation-leased: with no leased generation it
  scans nothing, and the backlog resumes after publication.
- **Cancellation and shutdown.** An in-flight POST is bounded by `timeout_s`;
  shutdown leaves the row pending and no detached send outlives the task.
- **Concurrent manual retry.** A retry that lands during a send produces a
  second send under the same key — at-least-once, audited, not a double charge.
- **Slow endpoint.** A pass stops at its deadline and the remainder waits for
  the next tick.
- **Tariff edited during a request.** The request keeps its admission revision
  and finalization reads that revision, so a later edit cannot reprice it.
- **Database busy or full.** A delivery state write that fails leaves the row
  pending; a settlement write failure surfaces through the finalization retry
  path rather than becoming an estimate or a silent omission.

## 7. Migration and compatibility review

- One append-only migration, `0074`, as the plan anticipated for a tree where
  M006 landed first: M006 took v72 and v73, so the next free number was 74.
- Additive only: two table groups, three nullable `requests` columns, and one
  index. No column changes type, no row is rewritten, and no table is rebuilt.
- The checksum entry, the manifest count, and every head assertion moved in the
  same commit; the chain head is 74 and the documented range is v1–74 with a
  74-entry checksum map.
- An existing database opens, gains empty billing tables, and behaves as before
  until `public-paid` is selected.
- Rollback is configuration and profile: deselecting `public-paid` stops new
  records and deliveries while existing records stay readable and exportable.
- Contract versioning is the ADR's: `EggPool-Contract: 1` plus
  `contract: 1`. A breaking change, a second currency, or a different
  authentication model needs contract 2 and a new decision record.
- The existing budget "settlement" rows, the plan price metadata, and the
  `security_events` vocabulary keep their shape and meaning.

## 8. Security review

- Every new mutation is admin- and CSRF-fenced and writes exactly one
  `user_admin_audit` row (`billing_tariff_update`,
  `billing_settlement_retry`).
- The bearer credential is a `SecretString` and exists only in configuration.
  It appears in no SQL text, export format, status line, or diagnostic; the
  guard test searches for a credential-shaped name in those places.
- The endpoint is treated as sensitive: userinfo and query are rejected at
  validation, so a credential embedded in a URL cannot be stored or logged. The
  `check-config` line prints the host and the transport mode only.
- Response bodies from the receiver are read with a 16 KiB bound and never
  logged.
- No payment instrument, cardholder datum, or vendor SDK exists anywhere in the
  tree, and none is reachable from the contract.
- Classification is by status code and transport failure only; no path inspects
  a message string.

## 9. Documentation and operations

- `docs/deployment.md`: a "Billing settlement" section covering the profile,
  the tariff and the free marker, the endpoint and secret reference, what the
  receiver must implement, retry and terminal behaviour, the export, the retry
  action, and how to revert. Its "Deployment profile" table and paragraph still
  said both operator-public profiles were unimplemented; that is corrected in
  this change set.
- `docs/cli-reference.md`: `settlements export` with its flags and bounds.
- `docs/api-reference.md`: the three admin routes and their audit actions.
- `architecture/deep-dive-billing.md`: the record, the snapshot, the insert,
  and the delivery ownership, referenced from the review index.
- `architecture/deep-dive-database.md`: migration 74's sentence added, and the
  range corrected to v1–74 with a 74-entry checksum map.
- `architecture/overview.md`: the billing subsection, the transport-reuse note,
  the three routes, the `settlements` CLI census entry, and the schema head.
- `AGENTS.md`: the `billing` module in the layout.
- `CHANGELOG.md`; `rust/config.example.toml` with its commented block and the
  re-locked manifest digest.
- `tests/tooling/test_billing_settlement_guard.py`: the immutability, secret,
  topology, and CLI-census guard.

## 10. Unresolved findings

| Severity | Finding | Impact | Required action |
|---|---|---|---|
| low | The plan's §11 operator proof asked for a restarted instance, a stopped receiver, a restore, and an export in one transcript. This record substitutes the target tests: every classified outcome against a real loopback receiver, the byte-identical retry, the attempt and age boundaries, the admin fencing, the export command, and a request-level settlement whose endpoint is unreachable. The restart-resume step itself has no separate transcript. | Restart-resume of a pending row rests on the row being the only delivery state plus the pass tests, not on an observed process restart. | None for closure. Capture the transcript when an operator instance with a live receiver is next available. |
| low | `local` and `public-invited` writing no settlement is proven structurally (two independent gates) rather than by a dedicated paid-versus-local request test. | The strongest available evidence is a gate that cannot be crossed without a non-NULL revision. | None for closure. A dedicated test belongs to the next milestone that touches admission. |
| low | A delivery timeout — a receiver that accepts and never answers — has no dedicated test; the classifier's retryable class is unit-tested and a refused connection is exercised by the paid test, whose endpoint is a dropped port. | The timeout branch of the error mapping rests on the transport owner's own tests rather than one written here. | None for closure. Add the case when the delivery client is next touched. |

No critical, high, or medium finding is open, and
`unbillable_request_count` reads 0 on the paid request-level test, which is
this plan's stated closure gate: an unexplained unbillable count would have
made this record `blocked`. No credential, token, endpoint path, prompt, or
response body appears in this record.

## 11. Roadmap disposition

Milestone closed. M007 was the last registered dependency of the deployment
profile gate: with M006 and M007 both closed, both operator-public profiles
start when their prerequisites hold. No successor in this subsystem depends on
M007. M008 remains blocked on operational representative hardware, which this
milestone does not supply and does not claim.

## 12. Registry updates

Applied in the same commit:

- `plans/registry.md`: the milestone row moves from `ready` to `implemented`;
  the public-deployment current-state row states M001–M007 closed with M008
  blocked and drops the claim that both operator-public profiles fail closed
  with `Unimplemented`; the closure table gains this record.
- `plans/subsystems/public-deployment-roadmap.md#12-milestone-status`: row 7
  becomes `closed` with this record's path.
- Plan header: `plans/implementation/public-deployment/007-…` moves from
  `ready` to `implemented`.

## 13. Plan corrections and deviations

- **Migration number landed as v74.** The plan deliberately named no fixed
  number. M006 landed first and took v72 and v73, so v74 was the next free one.
- **The reload census landed at 187/64/123.** The plan offered two predicted
  absolutes, 186/64/122 or 174/64/110. Neither holds: the tree's baseline at
  implementation was 169 fields, M006 added 13 restart-required rows rather
  than 12, and M007 added its five, which is 187. The delta, which is what the
  plan actually specified, was exact.
- **Hot-statement capacity moved 54 → 61, not by the four statements §6.4
  named.** The admission snapshot, the replaced request insert, the
  finalization read, the settlement price read, and the settlement insert are
  five registrations; two pre-existing entries were replaced in place. The
  measured capacity is 61 and the census test enforces the fit.
- **The request-level test uses the bootstrap agent credential.** The
  settlement guard is role-independent, and authorizing a member would
  additionally depend on a model-policy profile — a different milestone's
  subject. A 403 "Model is not authorized" was the first attempt's failure, and
  the fixture records why.
- **`Unimplemented` was removed from the enum, not left unreachable.** The
  plan allowed either. With M006 having retired the `PublicInvited` arm, no arm
  returned the variant, so it is gone from `rust/src` entirely.
- **The paid profile does not require a plan assignment to settle.**
  `plan_id` and `plan_assignment_version` are nullable and the contract says
  "when present", so an unattributed request still settles and the record names
  no plan. The plan's field list did not decide this case; the ADR's wording
  did.
- **A tariff row is not a startup prerequisite.** As the plan required, an
  unpriced model is reported as unbillable rather than refusing startup, so the
  operator sees the gap instead of a refusal that hides it.

## 14. What this milestone does not claim

This milestone does not claim invoicing, tax, refunds, credit notes,
proration, dunning, or a merchant-of-record duty. It does not claim a payment
instrument, a card field, a named billing vendor, a vendor SDK, or a webhook
schema, and it does not claim a second currency or floating-point money
anywhere. It does not claim two-way reconciliation, a receiver query API, or
knowledge of what a receiver stored: proof of convergence belongs to the
receiver honouring the idempotency key. It does not claim exactly-once
delivery, only at-least-once with a stable key. It does not claim any change to
the budget "settlement" semantics, the plan price metadata, the sign-in
identity, or the admin authority model, and it does not claim qualification on
physical hardware — that is M008, which remains blocked on representative
hardware.
