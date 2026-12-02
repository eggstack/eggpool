# Public Deployment Milestone 007 — Billing Metering and Settlement Boundary

Status: implemented

Repository baseline: `faf4f6d7` (the commit that recorded the M006 plan and
ADR-0014), schema head v71, branch
`feat/routing-exposure-provider-family-correction`. The sibling plan
`plans/implementation/public-deployment/006-self-service-registration-with-verification.md`
is `ready` and claims migrations v72 and v73 for registration. This plan claims
no fixed migration number: it takes the next free number from the tree when it
starts (§9).

Accepted: `plans/adrs/ADR-0014-billing-settlement-record-and-endpoint-contract.md` was
accepted on 2026-12-01, and this plan implements it as written. A later change
to its fields, retry rules, or authentication model needs a new decision record
first: §14 stops the work rather than editing the settlement contract in place.

Source roadmap:

- `plans/subsystems/public-deployment-roadmap.md#milestone-7--billing-metering-and-settlement-boundary`
- `plans/subsystems/public-deployment-roadmap.md#5-target-architecture`
- `plans/subsystems/public-deployment-roadmap.md#6-dependency-graph`
- `plans/subsystems/public-deployment-roadmap.md#8-cross-cutting-requirements`
- `plans/subsystems/public-deployment-roadmap.md#9-verification-strategy`

Long-term requirements:

- `plans/000-long-term-specification.md#2-end-state-invariants-normative`
  (invariant 14: billable usage is settlement evidence, never an estimate)
- `plans/000-long-term-specification.md#6-non-goals` (no hosted service, no
  merchant-of-record duty, no payment instrument, no second HTTP or retry owner)
- `plans/001-terminology-and-domain-model.md#identity-and-lifecycle-terms`
- `plans/002-long-term-roadmap.md#phase-6--optional-operator-public-deployment-opt-in-profiles`

Applicable ADRs:

- `plans/adrs/ADR-0014-billing-settlement-record-and-endpoint-contract.md`,
  decisions 1–6: the settlement record and its fields, the push endpoint
  contract, idempotency on the settlement id, one-way reconciliation, the
  unreachable rules, and the ownership boundary.
- `plans/adrs/ADR-0013-deployment-profiles-and-authorized-upstream-redistribution.md`,
  decision 3 (attested accounts), decision 4 (the operator is the service and
  EggPool stores no instrument), decision 5 (a charge derives only from an
  immutable settlement record), and decision 7 (no performance relaxation
  follows from a profile).

Primary class: capability

## 1. Objective

Under `public-paid` only, every completed logical request produces at most one
immutable settlement record priced from the tariff revision captured when that
request was admitted, and the record is delivered asynchronously, under a
stable idempotency key, to one operator-configured HTTPS endpoint, with a
bounded retry and terminal-failure state that the operator can list, retry by
hand, and export. The milestone also retires
`DeploymentProfileError::Unimplemented` for `public-paid`, so the profile
starts when its declared prerequisites hold and keeps failing closed when they
do not. `local` and `public-invited` produce no settlement row and add no
query to their request path.

The milestone is deliberately one vertical slice: tariff authorship by the
operator, the admission snapshot, the durable charge, its delivery, and the
evidence an operator needs to reconcile it. A settlement record with no
delivery would be an unused table; a delivery with no record would be an
estimate.

Non-goals:

- invoicing, tax, refunds, credit notes, proration, dunning, or a merchant-of-
  record duty (ADR-0014 §6; specification §6);
- any payment instrument, card field, or cardholder datum, in storage, in the
  contract, or in a diagnostic;
- a named billing vendor, a vendor SDK, or a webhook schema (ADR-0014 option B);
- two-way reconciliation, a receiver query API, or a proof of what a receiver
  stored (ADR-0014 decision 4);
- any currency other than USD, or floating-point money anywhere;
- repricing a settled request, or deriving a charge from
  `cost_microdollars`, `user_budget_usage`, dashboard totals, or any other
  estimate;
- batching several records into one request, or one record into several
  requests;
- changing the existing budget "settlement" (hold release and usage folding),
  the plan price metadata, the sign-in identity, or the admin authority model.

## 2. Why this milestone is ready

The hard dependency is closed: M003 (durable commercial plans, v71) supplies
the plan assignment and its integer version that a settlement record
attributes, and its closure record is `plans/closure/public-deployment/003-status.md`.
M001 (profile selection and fail-closed prerequisites) and M004 (attested
accounts) are closed as well, so the profile gate this milestone retires is
reachable and tested.

The decision is accepted. ADR-0014 was accepted on 2026-12-01 and is the
contract this plan implements to the field, so no design question is open: the
record's fields, the delivery contract, the idempotency rule, the one-way
reconciliation shape, and the unreachable rules are fixed by the record itself.
§14 stops the work if implementation would need a different contract.

Two coordination facts belong to this section because they decide whether the
plan is executable as written:

- **M006 ordering.** If M006 lands first, `deployment.rs::check_prerequisites`
  already resolves `PublicInvited` and this milestone only changes the
  `PublicPaid` arm. If this milestone lands first, the `PublicInvited` arm
  keeps whatever refusal the tree holds at that moment; it is never weakened to
  make a shared match arm compile.
- **Migration numbering.** The tree's head is v71 today; M006 claims v72/v73.
  This plan takes the next free number at implementation time and records it in
  the closure. No file in this plan names a fixed version.

## 3. Current implementation evidence

### 3.1 Request completion and the durable transaction

- `DurableFinalizer::finalize_request` / `finalize_durable` open the one
  named transaction `TransactionKind::Finalization`
  (`rust/src/coordinator/finalization.rs:330`). Inside it, in order, the
  closure reads and validates the `requests` row, updates it when the attempt
  terminalizes it, reads and updates `request_attempts`, releases the legacy
  `reservations` row, and folds the user and instance budget facts
  (`finalization.rs:343-659`).
- `TransactionKind` has exactly `Publication`, `Finalization`, and
  `Other` (`rust/src/db/connection.rs:299-303`). The named transaction takes
  a closure, so an additional statement inside it is a call in that closure, not
  a second transaction.
- Statements prepared inside those two kinds come from the bounded cache
  (`rust/src/db/hot_statements.rs:1-22`): `HOT_STATEMENT_CACHE_CAPACITY = 54`,
  the `HOT_STATEMENTS` array, a debug assertion that every prepared statement
  is registered, and `hot_statement_census_fits_the_cache` at
  `hot_statements.rs:140-152`. New SQL in publication or finalization must be
  registered there.
- `FinalizationOutcome` is `Completed`, `ClientError`, `UpstreamError`,
  `MidstreamError`, `ClientCancelled`, `Timeout`, or `Interrupted`
  (`finalization.rs:40-63`). `FinalizationData` carries the five token
  counters `input_tokens`, `output_tokens`, `cache_read_tokens`,
  `cache_write_tokens`, and `reasoning_tokens` together with the
  provider-reported optionals and the cost provenance fields
  (`finalization.rs:66-104`); `FinalizationIdentity` carries
  `db_request_id`, `proxy_request_id`, `provider_id`, `model_id`,
  `user_id`, and `request_kind` (`rust/src/coordinator/publication.rs:22-43`).
- `AttributedRequestKind` is `Logical` or `InternalSelector`
  (`rust/src/identity.rs:431-444`). Internal selector requests are the
  router's own sub-calls, not a member's request.

### 3.2 Usage facts and why the existing cost cannot be billed

- The five counters come from normalized provider usage, and are zero when the
  provider reports nothing while the `*_reported` optionals stay `None`:
  finite completion at `rust/src/coordinator/finite.rs:2304-2335`,
  streaming completion at
  `rust/src/coordinator/streaming/coordinator.rs:1458-1491` and
  `rust/src/coordinator/streaming/terminal.rs:721-752`.
- Per-attempt usage is written to `user_budget_attempt_usage` with only
  `input_tokens` and `output_tokens` plus cost provenance
  (`rust/src/user_budget.rs:1583-1629`;
  `rust/assets/db/migrations/0059_user_budgets.sql:47-59`). `request_attempts`
  carries no token counters (`rust/assets/db/migrations/0003_request_attempts.sql:3-15`;
  observability additions at `0026_attempt_observability.sql:21-29`).
- `cost_microdollars` on the finalization data is the budget lineage: it may be
  provider-reported, locally estimated, or reservation-derived, and
  `user_budget_usage`/`instance_budget_usage` mix those qualities and carry
  `unknown_token_requests`/`unknown_cost_requests`. None of it is billable
  under invariant 14.

### 3.3 The request row

- The `requests` row is inserted by `PublicationService::publish_owned` at
  the `INSERT INTO requests` statement
  (`rust/src/coordinator/publication.rs:819-843`). It sets `account_id`,
  `model_id`, `provider_id`, `protocol`, `streamed`, `status`,
  `reserved_microdollars`, `proxy_request_id`, `first_attempt_at`,
  `user_id`, `credential_id`, `auth_epoch`, `principal_kind`,
  `request_kind`, and `parent_proxy_request_id`.
- There is no tariff column, no plan id, and no plan assignment version on the
  request row. `requests` began at v1 (`0001_initial.sql:32-45`), gained the
  attribution columns at v57 (`0057_request_attribution.sql:4-17`), and its
  token counters at v1; nothing today records what price applied.

### 3.4 Plans and the word "settlement"

- `user_plan_assignments(user_id PRIMARY KEY, plan_id, version, ...)` is v71
  (`rust/assets/db/migrations/0071_commercial_plans.sql:108-116`);
  `PlanAssignment` exposes `plan_id` and the integer `version`
  (`rust/src/commercial_plan.rs:147-155`), and
  `CommercialPlanService::assignment` resolves the current one by user
  (`commercial_plan.rs:378-389`).
- The plan price is display metadata and is never an amount owed:
  `0071_commercial_plans.sql:16-18` and `commercial_plan.rs:18-20`.
- "Settlement" already means budget reconciliation, not money:
  `user_budget.rs:1579-1581` ("record one transitioned attempt's usage facts
  idempotently"), `instance_budget.rs:751-754` ("settle its instance hold"),
  and the `settled` reservation status in
  `db/hot_statements.rs:63,71`. The new tables therefore carry a `billing_`
  prefix so no call site reads ambiguously.

### 3.5 Configuration, secrets, and the reload census

- `Config` is declared with `deny_unknown_fields` and defaults, and is
  converted, validated, and deployment-resolved in one place
  (`rust/src/config.rs:1654-1685`, `:1793-1830`).
- `ServerConfig` is the secret-bearing precedent:
  `api_key: Option<SecretString>` with `api_key_env`
  (`config.rs:61-101`); `SecretString` is `From<String>`,
  `expose_secret()`, zeroizing, and redacted in `Debug`
  (`rust/src/secret.rs:14-40`).
- Reload classification is one authority:
  `config_reload_policy.rs:15-30` and `:538-555`; an unmatched path defaults
  to restart-required. The census is pinned at
  `rust/tests/runtime_lifecycle_r005.rs:82-103`: **169 fields, 64 live, 105
  restart-required**, against
  `tests/fixtures/runtime/compatibility-observations.json`.

### 3.6 Deployment prerequisites

- `DeploymentProfile::check_prerequisites` returns `MissingPrerequisite` for
  an unattested instance and then `Unimplemented` for both operator-public
  profiles (`rust/src/deployment.rs:77-99`, `:117-129`); the prerequisite
  string names a configuration path and never an account.
- Startup resolves the profile from the typed config: `Config::validate`
  calls `deployment.resolve` before any other check and validates
  `public_site` after it (`rust/src/config.rs:1824-1830`), so the refusal
  is a start-up refusal, not a request-time one.

### 3.7 Outbound transport

- Provider transport owns the only Eggfetch client construction:
  `ProviderHttpConfig` is provider-neutral (base URL, timeouts, connection
  limits, body cap, extra roots; `rust/src/providers/transport.rs:146-170`),
  and `ProviderHttpClient::new` plus a generic
  `send(method, target, headers, body)` sit at `transport.rs:318-357` and
  `:404-436`. `eggfetch-core` is exact-pinned with
  `native-http1,tls-rustls` (`rust/Cargo.toml`); there is no `reqwest`
  entry, and `operations/update.rs` owns a separate Hyper/Rustls client for
  release metadata only.
- `getrandom = "0.3.4"` and `sha2 = "0.10"` are already direct dependencies
  (`rust/Cargo.toml:81,105`), so an id can be generated without a new crate.

### 3.8 Background work

- `RUNTIME_TASK_NAMES: [&str; 7]` is frozen at
  `catalog_refresh`, `retention_cleanup`, `checkpoint`,
  `metrics_flush`, `security_events`, `update_checker`, and
  `automatic_backup` (`rust/src/task_supervisor.rs:101-110`), with
  `TaskOwnership::{Process, ActiveGenerationLeased}` (`:112-120`) and the
  specs at `:216-301`. Two tests enumerate the inventory:
  `rust/tests/operations_o010.rs:56-76` and
  `rust/tests/runtime_lifecycle_r008.rs:96-100`.

### 3.9 Operator surfaces

- Admin route groups are registered in `rust/src/server/mod.rs:1394-1440`;
  mutations check admin authority and CSRF
  (`rust/src/server/dashboard/admin.rs:249-270`, `:486-510`); the bounded
  JSON audit export checks a browser session and clamps its limit
  (`dashboard/admin.rs:742-776`, `rust/src/identity.rs:258-265,291-296`).
- `user_admin_audit` is v60 with `actor_id`, `action`
  (`CHECK (length(action) BETWEEN 1 AND 64)`), `target_kind`,
  `target_id`, and `created_at`
  (`rust/assets/db/migrations/0060_user_admin_audit.sql:1-8`); audit rows are
  written inline by their owners (`rust/src/identity.rs:797-813`). A new action
  string needs no migration.
- Dashboard pages are pure render modules listed in
  `rust/src/server/dashboard/render/mod.rs:1-23` with navigation at
  `render/layout.rs:14-34`.
- The live-edit precedent is the v69 routing policy store: singleton state
  (`rust/assets/db/migrations/0069_routing_policy.sql:1-20,48-61`), a read at
  `rust/src/db/routing_policy.rs:66-83`, a transactional write with a revision
  bump and audit at `db/routing_policy.rs:132-145` and
  `rust/src/routing_policy.rs:172-216`, and request-time consumers at
  `coordinator/endpoints.rs:474-481,584-620,834-951`.
- The CLI declares subcommands in `rust/src/cli.rs:8-24`, dispatches in
  `rust/src/runtime.rs:99-100,113-132`, and prints bounded JSON Lines by
  streaming rows with a clamped limit (`rust/src/identity.rs:291-296`).

### 3.10 Persistence, build, and census guards

- Migrations are `NNNN_snake_case.sql` through
  `0071_commercial_plans.sql`; `rust/build.rs:32-58` checks unique numeric
  versions and checksum coverage, and `rust/build_support.rs:67-112` validates
  the `rust/assets/db/migrations/checksums.json` map (file name to SHA-256).
  `rust/src/db/migrations.rs:41-59` re-hashes at runtime.
- `rust/assets/runtime-manifest.json:54` records
  `schema_migration_count: 71`; `rust/tests/build_manifest.rs:31,58` and
  `rust/tests/database_compatibility.rs:1149-1158` pin it, as do
  `rust/src/db/migrations.rs:203-208`, `architecture/overview.md:368-370`,
  and `AGENTS.md:42`.
- `tests/tooling/test_architecture_census.py` compares the overview's CLI
  census (`:213-232`), the migration chain and documented head (`:261-289`),
  every top-level runtime module against the `AGENTS.md` layout (`:292-303`),
  and the route topology (`:305-338`).
- Pre-existing drift, disclosed and not fixed here:
  `architecture/deep-dive-database.md:21` still states v1–v68.

### 3.11 Known gaps this milestone closes

- No tariff exists in any form: no table, no admin input, no request snapshot.
- No settlement record exists; the word means budget reconciliation today.
- No outbound billing client exists, and no task delivers anything.
- `public-paid` cannot start: it refuses with `Unimplemented` after the
  attestation gate.
- No operator view answers "what is pending, what failed, and why was this
  request not billable".

## 4. Invariants that must not regress

- **Invariant 14.** A charge derives only from a settlement record; estimates,
  retained telemetry, dashboard totals, `cost_microdollars`, and the plan's
  price metadata are never the amount owed.
- **No network on the request path.** Neither admission nor finalization dials
  the endpoint; the settlement write is local and the delivery is a background
  pass. An unreachable endpoint never delays or fails a request.
- **One SQLite gate, one transaction per lifecycle step.** The settlement and
  its delivery row are written inside the existing
  `TransactionKind::Finalization` transaction; there is no second commit, no
  second connection, and no writer inside `server/*`.
- **Immutability.** A settlement's billable facts are never updated or deleted;
  delivery state lives in its own row. A retry re-sends the identical body under
  the identical `settlement_id`.
- **Secrets.** The bearer credential lives only in configuration through
  `SecretString`; it never reaches SQLite, an export, a log, a diagnostic, or
  a status line. The endpoint is treated as sensitive: userinfo and query are
  rejected at validation, so they cannot appear anywhere.
- **`local` is unchanged.** No extra query, no row, no delivery attempt, and
  no behavior change; the same holds for `public-invited`.
- **Fail closed.** `public-paid` refuses to start without its declarations; an
  unreadable tariff state inside publication fails the publication rather than
  producing a zero-amount record.
- **Bounded everything.** Batch size, attempts per cycle, a 30 s→24 h backoff, a
  7-day cycle, a pass deadline, an export limit, and a bounded admin list.
- **Admin authority is unchanged.** CSRF and role checks apply to every new
  mutation, and each mutation writes exactly one audit row.

## 5. Scope

### In scope

- A `[billing]` configuration section with an endpoint, a bearer secret or its
  environment indirection, a timeout, and a batch bound, all restart-required.
- One append-only migration: a tariff store with immutable revisions, a
  singleton revision pointer, an immutable settlement table, a separate
  delivery-state table, and three nullable request columns for the admission
  snapshot.
- An operator tariff surface (admin page plus mutation handler) that writes a
  new revision atomically, audits it, and never mutates an old one.
- The admission snapshot and the settlement write inside the existing
  finalization transaction, with the amount computed in integer microdollars.
- One generation-leased background task that delivers due records with the
  ADR's classification and retry rules.
- Operator surfaces: a settlement list with its delivery state, a bounded
  manual retry, a JSONL export command, a startup diagnostic line, and a status
  line.
- The `public-paid` prerequisite set that retires `Unimplemented`, plus
  docs, guards, and an end-to-end operator proof.

### Explicitly out of scope

- Everything listed in §1's non-goals.
- Changing `user_budget_usage`, `instance_budget_usage`,
  `user_budget_attempt_usage`, or the existing budget "settlement" semantics.
- Adding a `security_events` code or rebuilding that table: settlement
  delivery failures are operator-visible data and logs, and the admin audit
  table already carries authorship. This also keeps the milestone independent of
  M003/M006's security-event work.
- Any change to the plan price, the plan materialization transaction, the
  sign-in identity, session semantics, or `/site`.
- A second HTTP client owner, a new crate, Eggfetch's logical retry, or a retry
  owner inside the transport.
- Qualification on physical hardware; that is M008.

## 6. Required production changes

### 6.1 Configuration

Add a secret-bearing `[billing]` section, `deny_unknown_fields`, with a pure
validator in the `validate_public_site` style:

- `endpoint`: absolute URL; scheme `https`, or `http` only when the host is
  loopback; no userinfo, no query, no fragment; non-empty path allowed;
  bounded to 2048 bytes.
- `token` (`SecretString`) or `token_env`; exactly one is required when
  `endpoint` is set, mirroring `ServerConfig`'s `api_key`/`api_key_env`
  pair. A named environment variable that is unset is a validation error, not a
  silent fallback.
- `timeout_s`: integer 1–60, default 10.
- `batch_size`: integer 1–128, default 32.

Five leaves. The section is optional and inert when absent. Reload
classification is `RestartRequired` for all five, following the
`[public_site]` precedent: the client is built with the generation, so a
mid-generation swap is not available. That adds **five restart-required rows**
to `config_reload_policy::disposition_for` and to
`tests/fixtures/runtime/compatibility-observations.json`; the absolute census
is taken from the tree at implementation time and is **186/64/122** if M006 has
landed (181/64/117 + 5) or **174/64/110** if it has not (169/64/105 + 5).
`rust/config.example.toml` gains a commented block, and
`rust/assets/runtime-manifest.json` is re-locked.

The ADR's retry bounds are constants, not configuration: 30 s base, 24 h cap,
10 attempts, 7 days. An operator cannot widen them into an unbounded retry.

### 6.2 Storage and migration

One append-only migration, `NNNN_billing_settlement.sql` where `NNNN` is the
next free number; the closure records which. It adds:

- `billing_tariff_state(id INTEGER PRIMARY KEY CHECK (id = 1), revision INTEGER
  NOT NULL DEFAULT 0 CHECK (revision >= 0), updated_at TEXT NOT NULL, updated_by
  TEXT)`, a singleton row seeded at revision 0.
- `billing_tariff_revisions(revision INTEGER NOT NULL, provider_id TEXT NOT
  NULL, model_id TEXT NOT NULL, input_price INTEGER NOT NULL CHECK (>= 0),
  output_price INTEGER NOT NULL CHECK (>= 0), cache_read_price INTEGER NOT NULL
  CHECK (>= 0), cache_write_price INTEGER NOT NULL CHECK (>= 0), free INTEGER
  NOT NULL CHECK (free IN (0,1)), created_at TEXT NOT NULL, PRIMARY KEY
  (revision, provider_id, model_id))` with a `CHECK (free = 0 OR
  (input_price = 0 AND output_price = 0 AND cache_read_price = 0 AND
  cache_write_price = 0))` expressed over the money columns. Rows are written
  only by a revision edit and are never updated.
- `billing_settlements(settlement_id TEXT PRIMARY KEY CHECK (length(settlement_id)
  = 32), request_id TEXT NOT NULL UNIQUE, user_id TEXT NOT NULL, plan_id TEXT,
  plan_assignment_version INTEGER, tariff_revision INTEGER NOT NULL, five token
  columns INTEGER NOT NULL CHECK (>= 0), four price columns INTEGER NOT NULL,
  amount_microdollars INTEGER NOT NULL CHECK (>= 0), currency TEXT NOT NULL
  CHECK (currency = 'USD'), free INTEGER NOT NULL CHECK (free IN (0,1)),
  created_at TEXT NOT NULL)`. No foreign key to `users`, `commercial_plans`,
  or `requests`: a settlement outlives the rows it names, and a cascade would
  rewrite history. `UNIQUE(request_id)` is the durable "at most one record
  per request" rule.
- `billing_settlement_delivery(settlement_id TEXT PRIMARY KEY REFERENCES
  billing_settlements(settlement_id) ON DELETE RESTRICT, state TEXT NOT NULL
  DEFAULT 'pending' CHECK (state IN ('pending','delivered','failed')), attempts
  INTEGER NOT NULL DEFAULT 0, cycle_started_at TEXT NOT NULL, next_attempt_at
  TEXT, last_outcome TEXT, reference TEXT CHECK (reference IS NULL OR
  length(reference) BETWEEN 1 AND 128), delivered_at TEXT, manual_retries
  INTEGER NOT NULL DEFAULT 0)` with a due-index `(state, next_attempt_at,
  settlement_id)`.
- Three nullable columns on `requests`: `tariff_revision INTEGER`,
  `plan_id TEXT`, `plan_assignment_version INTEGER`. They are added by
  `ALTER TABLE ... ADD COLUMN`, so no table rebuild and no row rewrite.

Immutability is structural: the billable facts and the delivery state are
different tables with different owners, and no production path issues an
`UPDATE billing_settlements` or `DELETE` against either settlement table.
A guard test asserts that absence (§10).

`rust/assets/db/migrations/checksums.json` gains the file's SHA-256,
`rust/assets/runtime-manifest.json` advances `schema_migration_count`, and
the head assertions in `rust/src/db/migrations.rs:203-208`,
`rust/tests/build_manifest.rs:31,58`,
`rust/tests/database_compatibility.rs:1149-1158`,
`architecture/overview.md:368-370`, and `AGENTS.md:42` all move together.

### 6.3 Tariff store and admission snapshot

A new `rust/src/billing/` module owns the store; nothing else writes it.

**Revision model.** A revision is a complete snapshot: an edit inside one
transaction reads the current rows, applies the change, inserts a full row set
at `revision + 1`, and bumps the singleton pointer with a compare-and-swap on
the previous revision. Copy-forward is deliberate — it makes "price this request
at revision R" a single indexed lookup with no interval arithmetic, and it keeps
`billing_tariff_revisions` append-only. The configured path count is bounded
(2048) and validated, so the write stays bounded.

**Admission snapshot.** Inside the publication transaction, and only when the
generation's profile is `public-paid`, two reads snapshot the price and the
entitlement:

1. one join of `billing_tariff_state` with the revision row for
   `(provider_id, model_id)`, yielding the revision and whether a row exists;
2. `SELECT plan_id, version FROM user_plan_assignments WHERE user_id = ?` when
   the request is attributed to a user.

The three new request columns are set by the existing `INSERT INTO requests`
statement from those values, `NULL` when absent. Under `local` and
`public-invited` the profile flag is false, both reads are skipped, and the
columns stay `NULL`: the request path pays nothing for a feature it is not
using. A tariff lookup failure propagates as a publication failure; it never
degrades to a zero price.

### 6.4 The settlement write inside finalization

Inside the existing finalization closure, after the request row's terminal
transition — and only when this attempt performed it — and before the budget
folds, the settlement is written conditionally:

**Settle** only when all of these hold: `outcome == Completed`;
`request_kind == Logical`; `tariff_revision IS NOT NULL`; a tariff row
exists at that revision for the request's `(provider_id, model_id)`; and
**every component with a non-zero applied price has a reported count**. That
last rule is the one that matters: no priced component is ever priced from a
defaulted zero. Concretely, `input_tokens_reported` and
`output_tokens_reported` must both be present, and a non-zero cache-read or
cache-write price requires its own reported counter
(`cache_read_input_tokens`, `cache_write_input_tokens`), which the
finalization UPDATE already stores. A component whose applied price is zero
needs no report. Reasoning tokens are recorded but have no price in contract 1.
Everything else writes no record and keeps its existing counters, which is the
ADR's "unbillable" definition: no tariff, a count unknown for something we
would have charged, or a non-paid profile. A provider that reports input but
not output therefore produces no record at all rather than a record that
undercharges the output side.

**Amount.** Sum over the four components of `tokens * price / 1_000_000` with
integer division per component, in `i128` intermediates, saturating nothing:
if the sum cannot be represented as a non-negative `i64` the write is an
invariant failure that is logged without any amount and without a record. No
float, no rounding across components. `free = 1` yields `amount_microdollars
= 0` with `free = 1`, distinct from an absent record.

**Identity.** `settlement_id` is 16 CSPRNG bytes from `getrandom` rendered as
32 lowercase hex characters; `request_id` is the row's
`proxy_request_id`. The insert is
`INSERT ... ON CONFLICT(request_id) DO NOTHING`, so a repeated finalization is
a no-op, and the delivery row is inserted only when `changes() = 1`.

**Order and cost.** The two reads and the two inserts are registered hot
statements; the capacity constant is raised only by the measured number of new
entries (today 54, and the census test enforces the fit). If the closure cannot
absorb them without a second connection or a second commit, §14 stops the
milestone: the charged fact must share the request's terminal transaction.

### 6.5 Delivery: client, state machine, scheduler

**Client.** `rust/src/billing/delivery.rs` builds exactly one
`providers::transport::ProviderHttpClient` per generation from the configured
endpoint origin and timeout, using `ProviderHttpConfig` with production WebPKI
roots. It is not a new client owner and not a new crate: transport construction
stays in `providers/transport.rs`, while the billing module owns only the
request body, the headers, and the classification. The configured endpoint is
split at load into an origin and a path: the origin becomes
`ProviderHttpConfig::base_url` and the path becomes the `send` target,
because `join_provider_target` appends the target to the base path
(`rust/src/providers/transport.rs:809-850`), so an empty base path
reproduces the configured URL exactly. That target is passed to
`send(Method::POST, target, headers, body)` with
`Authorization: Bearer <secret>`, `Content-Type: application/json`,
`Idempotency-Key: <settlement_id>`, and `EggPool-Contract: 1`. The body is
the ADR's contract-1 JSON, serialized from the stored row, so a retry is
byte-identical. Response bodies are read with a bound (16 KiB) and never logged.

**Classification.** `2xx` with a non-empty `reference` of at most 128
characters is delivered; `2xx` without one is terminal `failed`; `409` is
delivered, storing a reference when the body carries one; `408`, `425`,
`429`, any `5xx`, a timeout, or a transport failure is retryable; any other
`4xx` is terminal `failed` with the status recorded. No classification
inspects a message string.

**Scheduler.** `billing_delivery` joins
`RUNTIME_TASK_NAMES` as the eighth name, `ActiveGenerationLeased`, on a 15 s
fixed delay like the other leased tasks. Each pass:

1. selects due rows (`state = 'pending' AND next_attempt_at <= now`) ordered
   by `next_attempt_at, settlement_id` with `LIMIT batch_size`, from the due
   index;
2. delivers them one at a time, each with the configured timeout, stopping the
   pass at a 60 s deadline and leaving the remainder for the next tick;
3. on success writes `delivered`, the reference, and `delivered_at`; on a
   retryable outcome increments `attempts` and schedules
   `now + min(30 s * 2^(attempts-1), 24 h)`, unless the cycle has reached 10
   attempts or 7 days, which makes it `failed`.

A pass runs outside every request path and outside any publication or
finalization transaction. With no `[billing]` section, or with no leased
generation, the task does nothing and no row is scanned.

### 6.6 Operator surfaces

- `GET /admin/billing`: the tariff table with its revision, the recent
  settlements bounded to 200 with state, attempts, and last outcome, and the
  counts of pending, delivered, failed, and unbillable-in-window. A new pure
  render module `server/dashboard/render/billing.rs` and one navigation entry.
- `POST /admin/billing/tariff`: sets the four prices and the explicit free
  marker for one `(provider_id, model_id)` path; writes one revision and one
  `user_admin_audit` row with action `billing_tariff_update`; requires admin
  and CSRF like every other dashboard mutation.
- `POST /admin/billing/settlements/{id}/retry`: reopens a `failed` record as
  `pending` with a fresh cycle (`cycle_started_at = now`,
  `next_attempt_at = now`, `manual_retries + 1`), keeps the original
  `settlement_id` and body, and writes one audit row with action
  `billing_settlement_retry`. It is idempotent in effect: two retries produce
  two audit rows and still one record.
- `eggpool settlements export --since --until --out <path|->`: streams JSONL,
  one line per settlement with the contract body plus a `delivery` object;
  bounded by a clamped `--limit` (default 500, maximum 2000) like the audit
  export. Stdout output is never mixed with diagnostics.
- `eggpool status` adds a secret-free billing line (configured or not, pending
  and failed counts), and `eggpool check-config` prints
  `Billing: configured (host only, TLS on|loopback http)` or
  `Billing: not configured` without the path or the credential.

### 6.7 Profile prerequisite and startup

`deployment.rs::check_prerequisites` splits its combined arm:

- `PublicInvited` keeps exactly the tree's current checks (M006 owns it; if
  M006 has landed, its registration and email prerequisites stay untouched).
- `PublicPaid` requires the existing attested-account check **and** a resolved
  `[billing]` endpoint with a resolved secret. A missing item returns the
  existing typed `MissingPrerequisite` naming the configuration path.

`DeploymentProfileError::Unimplemented` loses its `PublicPaid` reachability
and is removed once no arm returns it — after M006 lands it is removed from
`deployment.rs` entirely; if M006 has not landed, the `PublicInvited` arm
keeps the variant alive and the enum stays. A tariff entry is deliberately not a
startup prerequisite: a path with no tariff is unbillable and reported, which is
an operator-visible gap rather than a start-up refusal.

### 6.8 Module, census, and guard surfaces

- New modules `billing` (`mod.rs`, `tariff.rs`, `settlement.rs`,
  `delivery.rs`, `contract.rs`) declared in `rust/src/lib.rs` and named in
  the `AGENTS.md` layout, which the module census compares.
- `architecture/overview.md`: a billing subsection under the managed-access
  part, the transport-reuse note under providers, the new routes in the route
  topology, `settlements` in the CLI census, and the new schema head.
- New `architecture/deep-dive-billing.md` with the record contract, the
  admission snapshot, the finalization insert, the delivery state machine, and
  the secret rules; the review index gains its row.
- `tests/tooling`: a new guard that `billing_settlements` is never the
  target of an `UPDATE`/`DELETE` in source, that the bearer credential name
  appears in no SQL, export, or diagnostic format string, and that the three new
  admin routes are documented in the route topology.

## 7. Ordered work packages

Each package leaves the tree buildable and the previous package's evidence
intact. A and B may land together; C depends on B; D depends on A and B; E
depends on B and D; F depends on C, D, and E; G depends on A; H closes the
milestone.

### Work package A — Configuration, secret, and reload census

Intent: make the delivery boundary configurable and inert without a record, and
keep the reload authority honest.

Required changes:

- `[billing]` in `rust/src/config.rs` with the five leaves of §6.1, a typed
  error for each violated rule, and a validator that rejects a non-loopback
  `http` endpoint, userinfo, a query, or a fragment.
- The secret resolves from `token` or `token_env` with the
  `api_key_env` semantics; the resolved value is held only as
  `SecretString` and exposed only when the header is built.
- Five `RestartRequired` rows in
  `config_reload_policy::disposition_for` and the matching fixture rows.
- A commented `[billing]` block in `rust/config.example.toml`; the manifest
  is re-locked after the last edit of any hashed asset.

Acceptance evidence: a config unit test that accepts the documented example,
rejects each invalid form with a typed error, and never prints the secret; the
census test reports the tree's new absolute numbers; `check-config` on an
unconfigured instance prints the not-configured line.

### Work package B — Migration, schema head, and immutability structure

Intent: add the durable shape with no rebuild and no reachable mutation of the
billable facts.

Required changes:

- The single migration of §6.2 with the two settlement tables, the tariff
  tables, the three `requests` columns, and the due index.
- `checksums.json` entry, manifest re-lock, and every head assertion of §6.2
  moved together.
- `rust/src/db/repositories.rs` (or a `db/billing.rs` beside the routing
  policy precedent) holds the SQL; no SQL text in the new module's business
  logic.

Acceptance evidence: `database_compatibility` upgrades a pre-migration
database and reports the new head; `build_manifest` validates the checksum
and count; a fresh database has empty settlement tables and `local` behavior
is unchanged.

### Work package C — Tariff store and operator editing

Intent: let an operator price a path, and only ever as a new revision.

Required changes:

- `billing::tariff` with read, list, and `set_path`: validate prices
  (non-negative integers, the free rule, the 2048-path bound), apply one
  transaction with a compare-and-swap revision bump, and insert the full row set
  at the new revision.
- `POST /admin/billing/tariff` behind the existing admin/CSRF checks, plus one
  `billing_tariff_update` audit row naming the revision in `target_id`.
- The read path used by admission (§6.3) exposed as one function returning
  `Option<(revision, prices, free)>`.

Acceptance evidence: an edit that fails its CAS writes nothing; two concurrent
edits produce two sequential revisions, never a partial set; an old revision
still prices a request admitted before it; the audit row count equals the edit
count.

### Work package D — Admission snapshot and the settlement write

Intent: make the charge durable inside the request's own terminal transaction,
priced at admission.

Required changes:

- The two snapshot reads of §6.3 inside the publication transaction, gated by
  the profile, and the three new columns set by the existing insert.
- The conditional settlement and delivery inserts of §6.4 inside
  `finalize_durable`, with the billable predicate and the integer amount
  arithmetic in `billing::settlement`.
- Hot-statement registration for every new statement, and the capacity constant
  raised only by the measured count.

Acceptance evidence: under `public-paid` a completed request writes exactly
one settlement and one `pending` delivery row; a repeated finalization writes
none; `local` and `public-invited` write none and add no query (asserted by
a statement-count fixture or the existing debug census); a free path writes
`free = 1` and amount 0; a no-tariff path and an unreported-usage path write
nothing.

### Work package E — Delivery client, state machine, and scheduler

Intent: deliver every record at least once, under one key, without ever
touching a request.

Required changes:

- `billing::delivery` building the reused `ProviderHttpClient` per
  generation, the contract-1 body from the stored row, the headers of §6.5, and
  a bounded response read.
- The pure classifier and the pure backoff function, both total over their
  inputs and unit-tested without I/O.
- `billing_delivery` as the eighth `RUNTIME_TASK_NAMES` entry,
  generation-leased, with the pass loop of §6.5 and the 60 s deadline.
- The registry/process registration the other leased tasks already use, and the
  two inventory tests updated.

Acceptance evidence: a loopback receiver observes the exact headers and a
byte-identical body on a retry; a 500 then a 200 produces one record with
`attempts = 1` and one reference; a 400 makes it failed immediately; a 409 is
delivered; a 2xx without a reference is failed; an unreachable endpoint leaves
it pending and a request admitted during that time completes normally; the task
exits cleanly on shutdown with the row still pending.

### Work package F — Operator surfaces

Intent: answer what was charged, what is pending, what failed, and why a request
was not billable.

Required changes:

- `GET /admin/billing` with the render module and navigation entry, the
  bounded list, and the four counts; the unbillable count is computed from the
  request row's own snapshot columns over a fixed window, with no new table.
- `POST /admin/billing/settlements/{id}/retry` with its audit action and the
  fresh-cycle rule.
- `eggpool settlements export` with the clamped limit and streamed JSONL, the
  `status` line, and the `check-config` line.
- Route-topology and CLI-census documentation updated in the same package that
  adds the route and the command.

Acceptance evidence: the export of a fixed database is byte-stable across two
runs; the export contains no secret and no prompt or response content; the retry
reopens exactly one record and re-sends the identical body; the page requires
admin and the mutation requires CSRF.

### Work package G — Profile prerequisite and startup

Intent: start `public-paid` when it is genuinely configured, and keep the
refusal when it is not.

Required changes:

- The `check_prerequisites` split of §6.7 and the removal of the
  `Unimplemented` reachability, coordinated with M006's arm as described in §2.
- The startup diagnostics of §6.7, secret-free.

Acceptance evidence: `public-paid` resolves with an attested account and a
resolved billing endpoint, and refuses with the named prerequisite when either
is missing; `local` is unaffected; the precedence tests keep both refusal arms
reachable until both milestones have landed.

### Work package H — Documentation, guards, and the operator proof

Intent: leave a reader able to run this without reading the code, and a guard
that notices the next drift.

Required changes: §12's documents, the new tooling guard, and the end-to-end
proof of §11 exercised on an isolated instance.

Acceptance evidence: the full command matrix of §11 passes; the proof transcript
is quoted in the closure record; the guard fails when the immutability or
secret rule is violated on a deliberate perturbation.

## 8. Failure, cancellation, restart, contention semantics

- **Duplicate finalization.** The settlement insert is
  `ON CONFLICT(request_id) DO NOTHING` and the delivery row follows only when
  a row was inserted, so a re-run writes nothing and never resets delivery
  state.
- **Duplicate delivery.** The scheduler can send twice after a crash between
  send and acknowledgement. The body and the `Idempotency-Key` are byte-
  identical because they are derived from the stored row, so an idempotent
  receiver converges; EggPool cannot prove it did, and does not claim to.
- **409 and missing reference.** A 409 is delivered, with a reference when the
  body carries one. A 2xx without a reference is terminal `failed`: without
  the reference the operator cannot reconcile, so it must not be reported as
  success.
- **Crash between send and acknowledgement.** The row stays `pending` because
  the state write did not commit; the next pass retries the same key.
- **Restart.** Pending rows persist and resume on the next tick; a restart never
  deletes, rewrites, or re-prices a record.
- **Reload window.** The task is generation-leased: with no leased generation it
  scans nothing and delivers nothing, and the backlog resumes after publication.
- **Cancellation and shutdown.** An in-flight POST is bounded by
  `timeout_s`; shutdown cancels the pass and leaves the row pending. No
  detached send outlives the task.
- **Concurrent manual retry.** A retry that lands while a send is in flight
  produces a second send under the same key. That is at-least-once, not a
  double charge, and the retry is audited.
- **Slow or hanging endpoint.** A pass stops at its deadline and the remainder
  waits for the next tick; the request path is never involved.
- **Database busy or full.** A delivery state write that fails leaves the row
  pending and the pass ends; the finalization write is owned by its existing
  retry and reconciliation path, and a settlement write failure surfaces there
  rather than becoming an estimate or a silent omission.
- **Tariff edited during a request.** The request keeps its admission revision;
  finalization reads that revision, so a later edit cannot reprice it. A request
  admitted before a path existed is unbillable even if the path is priced while
  it runs.
- **Contention with M006.** The two milestones touch different config sections
  and different migrations; the only shared file is `deployment.rs`'s match
  arm, handled in §6.7.

## 9. Compatibility and migration

- Additive only: two new table groups, three nullable columns, and indexes. No
  existing column changes type, no row is rewritten, and no table is rebuilt.
- An existing database opens, gains empty billing tables, and behaves exactly as
  before until `public-paid` is selected.
- Migration numbering follows the tree, not this document: the next free number
  after M006's v72/v73 if M006 lands first, else v72. Whichever order, the
  checksums entry, the manifest count, and every head assertion move in the same
  commit.
- Rollback is configuration and profile: deselecting `public-paid` stops new
  records and new deliveries, while existing records remain readable and
  exportable. No destructive migration is required, and nothing is deleted.
- Contract versioning is the ADR's: `EggPool-Contract: 1` in the header and
  `contract: 1` in the body; a receiver ignores unknown fields, so an additive
  field is compatible, while a breaking change, a second currency, or a new
  authentication model needs contract 2 and a new decision record.
- The existing budget "settlement" rows, the plan price metadata, the
  `security_events` vocabulary, and every `local` table keep their shape and
  meaning.

## 10. Required tests

New target `rust/tests/billing_settlement.rs` (serial), driving a loopback
receiver fixture in the style of `rust/tests/on_prem_admin_ui.rs`:

- a completed `public-paid` request writes exactly one settlement and one
  pending delivery row, and a repeated finalization writes none;
- the request row carries the admission tariff revision and the plan id and
  version, and a tariff edit during the request does not change them;
- a free path records `free = 1` and amount 0; a path with no tariff, a
  request with no reported usage, a request that reports input but not output,
  a request whose cache price is non-zero with no cache counter, an
  `internal_selector` request, and a failed request record nothing;
- the amount equals the per-component floor sum for a mixed cache-heavy
  breakdown, and a component that would overflow the sum is refused without a
  record;
- the receiver observes `Authorization`, `Content-Type`,
  `Idempotency-Key`, and `EggPool-Contract` exactly, and the retry body is
  byte-identical;
- `2xx` + reference delivers; `2xx` without reference fails; `409`
  delivers; `400`, `401`, and `422` fail terminally; `408`, `425`,
  `429`, `500`, `503`, a timeout, and a refused connection stay pending;
- ten attempts or seven days mark the record failed, and a manual retry opens a
  fresh cycle while keeping the key and the body;
- an unreachable endpoint never delays or fails an admitted request;
- `local` and `public-invited` write no row and issue no snapshot query;
- the bearer value never appears in a log line, a status line, an export, or a
  diagnostic;
- restarting the process mid-backlog resumes delivery without changing a record;
- `public-paid` starts when configured and refuses with the named prerequisite
  when the endpoint or the attestation is missing.

Unit tests in `rust/src/billing/tariff.rs` (validation, copy-forward, CAS
failure, bound), `billing/settlement.rs` (billable predicate, amount
arithmetic, id shape, no-float property), `billing/delivery.rs` (classification
table, backoff sequence, cycle bounds), `billing/contract.rs` (serialization
shape, reference bounds, unknown-field tolerance), and `rust/src/deployment.rs`
(paid resolves, invited unchanged).

Updated existing targets: `tests/deployment_profile.rs`,
`tests/runtime_lifecycle_r005.rs` (census), `tests/build_manifest.rs` and
`tests/database_compatibility.rs` (head), `tests/on_prem_admin_ui.rs` (page
and navigation), `tests/operations_o010.rs` and
`tests/runtime_lifecycle_r008.rs` (task inventory).

New tooling guard `tests/tooling/test_billing_settlement_guard.py`: no
`UPDATE`/`DELETE` against `billing_settlements` or
`billing_tariff_revisions` in source; no credential-shaped name in a SQL,
export, or format string; the new routes appear in the overview topology; the
`settlements` command appears in the CLI census.

## 11. Required verification commands

```
cargo fmt --manifest-path rust/Cargo.toml --all -- --check
cargo clippy --manifest-path rust/Cargo.toml --workspace --all-targets -- -D warnings
cargo check --manifest-path rust/Cargo.toml --workspace --all-targets --no-default-features
cargo clippy --manifest-path rust/Cargo.toml --workspace --all-targets --no-default-features -- -D warnings
cargo test --manifest-path rust/Cargo.toml --test billing_settlement --test deployment_profile -- --test-threads=1
cargo test --manifest-path rust/Cargo.toml --workspace --all-targets -- --test-threads=1
cargo deny --manifest-path rust/Cargo.toml check
cargo build --manifest-path rust/Cargo.toml --locked --release
uv run pytest tests/tooling/ -q --tb=short --maxfail=1
uv run ruff format --check scripts/ tests/tooling/
uv run pyright scripts/
uv run python scripts/validate_release_docs.py
```

Plus the operator proof on an isolated `HOME` with a pre-created data
directory: a loopback HTTPS receiver (or the documented loopback `http`
exception), one attested account, one plan assigned, one priced path, and
`public-paid` selected; `check-config` then `serve`, one completing
request, observe the settlement and the receiver's reference, stop the
receiver and confirm a second request still completes while its record stays
pending, restart, restore the receiver, observe delivery, run
`eggpool settlements export`, then `stop`.

## 12. Documentation updates

- `docs/deployment.md`: a "Billing settlement" section — selecting
  `public-paid`, the tariff and free marker, the endpoint and secret
  reference, what the receiver must implement (idempotency and the reference),
  retry and terminal behaviour, the export, the retry action, and how to revert.
- `docs/cli-reference.md`: `settlements export` with its flags and bounds.
- `docs/api-reference.md`: the three admin routes and the audit actions.
- `architecture/overview.md`: billing subsection, transport-reuse note, route
  topology, CLI census, schema head.
- `architecture/deep-dive-billing.md`: the new record, snapshot, insert, and
  delivery ownership; referenced from the review index.
- `AGENTS.md`: the `billing` module in the layout and the migration chain
  wording.
- `CHANGELOG.md` and `rust/config.example.toml`.

## 13. Acceptance criteria

- Under `public-paid`, every completed logical request with a tariff and
  reported usage has exactly one settlement record, and no other profile has
  any.
- Each record carries the settlement id, request id, opaque user id, plan id and
  version when present, the admission tariff revision, the five token counts,
  the four applied prices, an integer USD microdollar amount, the free marker,
  and a UTC timestamp.
- The amount equals the per-component floor sum; no float participates; free is
  a stored zero distinct from an absent record.
- No priced component is ever derived from a defaulted zero: a count missing for
  a component whose applied price is non-zero makes the whole request
  unbillable.
- A retried delivery reuses the id, the header key, and a byte-identical body,
  and a receiver that honours the key cannot double-charge.
- `2xx` + reference delivers; `2xx` without reference fails; `409`
  delivers; retryable classes stay pending under the capped backoff; other 4xx
  fail terminally; the record is never deleted or replaced.
- An unreachable endpoint changes no request's status or latency beyond the
  local write, and the backlog survives a restart.
- `local` and `public-invited` are behaviorally unchanged and write nothing.
- `public-paid` starts only when its attestation and billing declarations
  hold, and otherwise refuses with the named prerequisite.
- The bearer secret appears in no database row, export, log, diagnostic, or
  status line.
- Every new mutation is admin- and CSRF-fenced, writes one audit row, and the
  settlement facts are never updated.

## 14. Stop conditions

Stop and report rather than improvise when:

- The accepted ADR would need different fields, a different retry
  classification, a different reference rule, or a different authentication
  model; a change requires a new decision record before the code follows it.
- The settlement insert cannot stay inside
  `TransactionKind::Finalization` without a second commit, a second
  connection, or a new transaction kind.
- The new statements cannot fit the hot-statement cache without exceeding its
  capacity or displacing an existing entry's meaning.
- Reusing `ProviderHttpClient` would require a new client owner, a new
  Eggfetch feature, a new crate, or bypassing its error mapping.
- M006 has landed with a different migration count, a different
  `deployment.rs` arm, or a config census that this plan's numbers contradict;
  re-derive from the tree instead of forcing the numbers in this document.
- Any need to add a `security_events` code, rebuild that table, or touch
  `user_budget_usage`/`instance_budget_usage` semantics.
- A settlement requires per-request pricing that no revision-snapshot model can
  express, or a charge that cannot be represented in integer microdollars.
- Anything requires storing a payment instrument or a cardholder datum.

## 15. Closure evidence required

- The implementation commit(s) and the exact migration number used.
- A requirement-to-evidence matrix for §13, each row naming a test or a command
  output.
- The focused target output, the full serial suite, the no-default
  check/clippy, fmt, clippy, deny, the locked release build, and the tooling
  suite, each labelled local or CI.
- Migration evidence: checksum entry, manifest count, head assertions, an
  upgrade from a pre-migration database, and an interrupt-and-rerun pass.
- Delivery evidence: the loopback receiver transcript for each classified
  outcome, the byte-identical retry, the 409 case, the 2xx-without-reference
  case, the 10-attempt and 7-day boundaries, and the manual retry audit row.
- Security evidence: a search showing the credential is absent from the
  database, logs, diagnostics, export, and error strings; the CSRF and role
  fences on every new route.
- Docs evidence: every §12 document updated, with the census guards green.
- Unresolved findings with severity, and the disposition. An unexplained
  unbillable count under `public-paid` at closure time is `blocked`, not
  `closed`: every unbilled request needs a stated reason.

## 16. Handoff notes

- **The decision is accepted.** ADR-0014 was accepted on 2026-12-01 and this
  plan implements it as written. The contract is not edited in place: a change
  needs a new decision record and a plan update.
- **This plan's numbers are relative.** The migration number, the schema head,
  and the reload census are stated as deltas because M006 may land first. Read
  the tree, not this document, for the absolute values.
- **Interpretations this plan fixes**, each to be confirmed by the closure:
  only `Completed` logical requests settle; `internal_selector` requests are
  the router's own calls and never settle; a priced component with no reported
  count makes the request unbillable instead of defaulting to zero; a delivery
  row is separate from the
  billable facts so immutability is structural; the tariff is a copy-forward
  snapshot per revision; the endpoint and secret are restart-required while the
  tariff is live; the transport is reused, not re-owned; the retry bounds are
  constants.
- **Serial tests.** Every Rust suite runs `--test-threads=1`. Cancellation and
  timing tests synchronize on an observable fixture boundary, never on sleeps.
- **No secrets anywhere.** No credential, endpoint path, prompt, or response
  body in the plan, a test fixture, a log, a diagnostic, an export, or a commit.
- **Checksums.** Add the new migration's SHA-256 to
  `rust/assets/db/migrations/checksums.json` with a platform tool
  (`shasum -a 256`), then re-lock the manifest; do not hand-edit a digest.
- **Pre-existing drift to disclose, not fix here:**
  `architecture/deep-dive-database.md:21` still states v1–v68. The closure
  record names it as an out-of-scope finding.
- **Untracked `artifacts/` stay untracked.** Four research directories are
  present in this worktree; they are not part of any milestone commit.

