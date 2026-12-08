# Public Deployment Milestone 040 — A geographic breakdown

Status: blocked

Repository baseline: `aeafcb06`

Source roadmap:

- `plans/subsystems/public-deployment-roadmap.md#milestone-40--a-geographic-breakdown`

Long-term requirements:

- `plans/000-long-term-specification.md#1-product-definition`
- `plans/000-long-term-specification.md#2-end-state-invariants-normative` (invariants 13-14)
- `plans/001-terminology-and-domain-model.md#identity-and-lifecycle-terms`

Applicable ADRs:

- `plans/adrs/ADR-0024-public-statistics-two-windows-rollup-week-and-request-day.md` (accepted; decision 2 forbids the geography-bearing dimensions in the public projection)
- `plans/adrs/ADR-0029-the-public-statistics-page-publishes-each-models-own-figures.md` (accepted; decision 7 keeps a geographic breakdown out until it has a store, a boundary, or an external supply)
- `plans/adrs/ADR-0017-console-editable-public-site-and-public-stats-disclosure.md` (accepted; decision 5 selects no geography and groups by model alone — this milestone qualifies it)
- A new ADR (the next global number) is a hard dependency. It must decide whether geography may be published at all, at what granularity (country, region, or city), where the geolocation source comes from and who licenses it, what the ingress change may record and under what trust rule, and the minimum traffic a region needs before it is published. Stop before implementation if the ADR is not accepted.
- The roadmap's deferred family may share one disclosure record: this plan states the decisions the disclosure family needs, and the first record accepted for that family is the one the sibling plans cite rather than opening a second one.

Primary class: capability

Reference guide (for visual inspection by later agents):

- `/Users/davidbowman/projects/references/eggui` — the captured screenshots of `https://opencode.ai/data`. `ref_4.png` is the cache-ratio tail with the geographic breakdown this milestone answers.
- `https://opencode.ai/data` — the live page the captures were taken from.

## 1. Objective

Publish where the traffic behind the published windows comes from: the share
of requests by country, at the granularity the ADR admits.

This is the one deferred fact whose store does not exist at all. The column
is there and nobody writes it.

## 2. Why this milestone is ready

Not ready at this baseline; the milestone is blocked on the disclosure ADR
named above. Geography is on the disclosure boundary that ADR-0017 set, and
the ADR must also settle where a geolocation source comes from — which is a
licensing and dependency decision, not an implementation detail.

The evidence below is why the plan is registered rather than handed off.

## 3. Current implementation evidence

- `rust/assets/db/migrations/0019_client_ip.sql` — adds `requests.client_ip`; `0022_dashboard_indexes.sql` indexes it as `(client_ip, started_at)` for the console's overview panel.
- `rust/src/db/repositories.rs` — the console's LAN panel query selects `COALESCE(NULLIF(client_ip, ''), 'unknown')` and groups by it, so the panel's own empty value is a query consequence rather than an observation; the row type carries `pub client_ip: String`.
- `rust/src/server/dashboard/render/overview.rs` — renders the panel's rows.
- The whole of `rust/src` treats `client_ip` as a read: the hot request insert in `rust/src/db/hot_statements.rs` does not bind the column, so no request has ever recorded an address.
- `rust/src/server/auth.rs` — the login throttle already reads a forwarded client address, and only from a trusted proxy; that trust rule is the existing precedent for what an ingress change may believe.
- `rust/src/public_stats.rs` — the public projection's forbidden-column guard; geography is not a column it names today, because no column carries it.

## 4. Invariants that must not regress

- No account, credential, cost, byte count, error text, request identity, or member reaches the page, whatever the ADR decides about geography.
- The raw address never reaches the page, and never reaches the aggregate store: only the derived region does.
- The ingress change records an address only under the ADR's trust rule, and an untrusted forwarded header is never believed.
- A region below the ADR's minimum traffic is not published.
- No figure is presented without the window it belongs to, and the page never sums across windows.
- The published model bound (25), the granularity (one day per bucket), the read budget, the cache, and the sixty-second cache lifetime are unchanged unless the ADR says otherwise.
- The surface stays unauthenticated, server-rendered and script-free, with its content security policy unchanged.
- The request log keeps no address longer than the ADR's retention, and the address is never written into the aggregate store.
- No stored state, no configuration leaf, and no migration unless the ADR requires the region to be recorded.

## 5. Scope

### In scope

- The ingress change that records a client address under the ADR's trust
  rule, and the trust rule itself.
- The geolocation source the ADR chooses, and how it is obtained and kept
  current.
- The region the instance derives from an address, and where the derivation
  happens.
- The geographic share for a published window, and the aggregation that
  makes it answerable over a window rather than per request.
- The figure's label, its one-sentence definition, and the copy that states
  the granularity and the minimum traffic.
- The documentation that states the trust rule and the source's provenance.

### Explicitly out of scope

- The console's LAN panel, which is operator-facing and already groups by
  the address; it is unchanged.
- The access-log and audit surfaces, which are their own subsystem's.
- The remaining deferred facts: unique users and weekly retention, market
  share by provider or by model author, cost per session, benchmark scores,
  per-model pages, the thirty-day percentile, and the caller-chosen period.
- The published models, their windows, and their figures.

## 6. Required production changes

**The ingress change.** The hot request insert gains the address, taken
from the connection's peer address and, where the ADR admits it, from a
forwarded header that is only believed when the connection comes from a
trusted proxy. The precedent is the login throttle's trust rule in
`rust/src/server/auth.rs`; the ADR decides whether the public surface's
proxy trust matches the throttle's, because an instance behind a proxy that
the throttle trusts but the statistics path does not would publish every
request as one address.

**Retention.** The ADR decides how long the request log keeps an address.
Writing addresses into the log is a privacy change even on an operator's own
instance, so a retention rule that deletes or coarsens them is part of the
decision, not an afterthought.

**The geolocation source.** A source is a database the instance consults, and
every real one has a license, an update cadence, and a size. The ADR
decides between a bundled asset, an operator-provided file, and an operator-
configured service endpoint. A bundled asset is reviewable and secret-free
but goes stale; an operator file is current and operator-owned; a service
endpoint is current and adds a network dependency to a page that must stay
cheap.

**The derivation.** The address becomes a region at write time or at read
time. Write time keeps the request log free of raw addresses after the
retention window and makes the public read cheap; read time keeps the
derivation current but re-identifies the address on every read. The ADR
decides, and the answer drives whether a migration is needed.

**The aggregate.** A share by region over a window needs either a
region-keyed aggregate (an additive migration) or a bounded request scan
over the window. The scan is the cost ADR-0024's decision drivers refused
for the day window.

**The panel.** The figure is a panel beside the existing ones, with the
window's label, its own source statement, its own one-sentence definition,
and the copy that states the granularity and the minimum traffic. It is
markup and stylesheet rules; the surface stays script-free.

## 7. Ordered work packages

### Work package A — The disclosure ADR (hard dependency)

Intent: settle whether geography may be published, at what granularity, and
from what source.

Required changes: write and accept the ADR, qualifying ADR-0024 decision 2,
ADR-0017 decision 5, and ADR-0029 decision 7; record the rejected sources
and granularities; decide the trust rule, the retention, and the minimum
traffic.

Acceptance evidence: an accepted ADR referenced from this plan and from the
roadmap.

### Work package B — The ingress change

Intent: record an address under a stated trust rule.

Required changes: bind the address in the hot request insert; take the peer
address and, where the ADR admits it, a forwarded header behind the trusted-
proxy rule; keep every other writer untouched.

Acceptance evidence: a test proves a request behind a trusted proxy records
the forwarded address, one from an untrusted peer does not, and the
admission, publication, and settlement paths are unchanged.

### Work package C — The geolocation source and the derivation

Intent: turn an address into a region without keeping the address.

Required changes: the source the ADR chose, with its provenance and its
update path; the derivation; the retention or coarsening rule.

Acceptance evidence: a test proves a known address maps to its expected
region and that an unknown address maps to the unknown region rather than a
guess.

### Work package D — The aggregate or the bounded scan

Intent: answer the share over a window.

Required changes: the region-keyed aggregate as one additive migration with
a checksum entry, if the ADR chose it; otherwise the bounded scan the ADR
allowed, with its bound stated.

Acceptance evidence: a unit test proves the region's shares sum to the
window's total for a fixture, and that the read is bounded and indexed.

### Work package E — The panel and the definition

Intent: publish the share with its window, its granularity, and its
definition.

Required changes: the panel in the statistics renderer; the label; the
one-sentence definition in `render_stats_methodology`; the copy that states
the granularity and the minimum traffic.

Acceptance evidence: the served markup carries the share, its granularity,
and its definition, and no address reaches the page.

### Work package F — The guards and the documentation

Intent: keep the boundary and the trust rule visible.

Required changes: extend the forbidden-column guard with the address and the
region columns the public SQL must never select; state the trust rule, the
granularity, and the source's provenance in the API reference.

Acceptance evidence: each guard passes against the implementation and is
shown failing against a deliberate violation.

## 8. Failure, cancellation, restart, contention semantics

The ingress change is a write on the hot path: it binds one more column in
the existing insert, so it costs a bound, a comparison, and a write into a
column the table already has. It must not fail a request; an address that
cannot be trusted or resolved is recorded as the unknown region.

The region aggregation is written by the existing flush, on the existing
schedule, idempotently per bucket, so a restart re-flushes a bucket rather
than double-counting it. A read failure leaves the panel absent and the
failed-read degradation unchanged.

Nothing in the public read path writes, so there is no partial state to
reconcile.

## 9. Compatibility and migration

An instance upgrading gains the address column's value, which is a privacy
change with a stated retention, and publishes the share under the ADR's
rule. If the ADR chooses a region-keyed aggregate, that is one additive
migration with a checksum entry; no existing migration is edited. An instance
with no recorded addresses publishes an empty geographic panel, not a zero
that reads as no traffic anywhere.

The crate is not published as a library API and the only consumer is this
repository, so a change to the published statistics types is not a public
compatibility event.

## 10. Required tests

- Unit — the address to region derivation, including the unknown address; the
  shares summing to the window's total.
- Integration — `rust/tests/public_site_stats_leaderboard.rs` proves the
  share is published with its window, its granularity, and its definition.
- Negative — a request from an untrusted peer records no address; a region
  below the minimum traffic is not published; a request whose address cannot
  be resolved records the unknown region.
- Guard — the forbidden-column guard fails a projection that selects the
  address column.
- Compatibility — the existing fixed-window targets pass unchanged, and the
  admission and publication targets pass unchanged.

All Rust targets run serial (`--test-threads=1`).

## 11. Required verification commands

```bash
cargo fmt --manifest-path rust/Cargo.toml --all -- --check
cargo clippy --manifest-path rust/Cargo.toml --workspace --all-targets -- -D warnings
cargo clippy --manifest-path rust/Cargo.toml --workspace --all-targets --no-default-features -- -D warnings
cargo check --manifest-path rust/Cargo.toml --workspace --all-targets --no-default-features
cargo test --manifest-path rust/Cargo.toml --workspace --all-targets -- --test-threads=1
uv run ruff format --check scripts/ tests/tooling/
uv run ruff check scripts/ tests/tooling/
uv run pyright scripts/
uv run pytest tests/tooling/ -q --tb=short
uv run python scripts/validate_release_docs.py
```

Plus the narrowest focused target for the change:
`cargo test --manifest-path rust/Cargo.toml --test public_site_stats_leaderboard -- --test-threads=1`.

## 12. Documentation updates

- `docs/api-reference.md` — the statistics section states the geographic
  share, its granularity, and the minimum traffic.
- `docs/deployment.md` — the trust rule for a forwarded address and the
  source's provenance, if the ADR requires an operator step.
- `CHANGELOG.md` under Changed — the statistics page publishes a geographic
  breakdown, if the ADR admits one.
- The public-deployment roadmap's milestone 40 body and its status row.
- The registry's plan tables, its Public deployment row, and a paragraph
  recording the milestone's activation and closure.

## 13. Acceptance criteria

- The page publishes a geographic share for a published window, labelled with
  that window, its granularity, and its definition.
- The shares sum to the window's total, and a region below the ADR's
  minimum traffic is not published.
- No raw address reaches the page or the aggregate store.
- An untrusted forwarded address is never believed, and the trust rule is
  stated in the documentation.
- No account, credential, cost, byte count, error text, request identity, or
  member reaches the page.
- No stored state, no configuration leaf, and no migration unless the ADR
  required one.

## 14. Stop conditions

Stop and report rather than improvise when: the ADR is not accepted; the
geolocation source's license or size makes a bundled asset impossible and an
operator step unavailable; the address can only be derived from an untrusted
header; the share can only be produced by an unbounded scan of the request
log; or the work would retain addresses longer than the ADR's retention.

## 15. Closure evidence required

- The accepted ADR and the decisions it qualifies.
- The exact commands run, with their results, including the full serial
  workspace suite and the strict Clippy matrix with and without default
  features.
- The served markup evidence for the share, captured live against a rebuilt
  instance.
- The evidence that no address reaches the page and that the trusted-proxy
  rule is enforced.
- The evidence that the ingress change did not alter the admission,
  publication, or settlement paths.

## 16. Handoff notes

- The ADR is the gate, and it carries three decisions: whether geography is
  published, where the geolocation source comes from, and what the ingress
  may believe.
- This milestone writes to the request log for the first time. That is a
  privacy change with a retention, and the retention belongs in the ADR.
- Capturing the address is a work package of this milestone, not a
  milestone of its own: the address exists to serve this figure.
- The untracked `artifacts/` tree and `mock.pid` are development
  artefacts and are never part of a change set.
