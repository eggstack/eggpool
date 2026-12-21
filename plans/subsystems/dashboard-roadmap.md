# Dashboard Parity Roadmap

Status: active

Long-term references:

- plans/000-long-term-specification.md — preserve a coherent, operable EggPool runtime while keeping application adapters thin and bounded.
- plans/001-terminology-and-domain-model.md — capability/invariant classification and operator-visible behavior.
- plans/002-long-term-roadmap.md — cross-phase execution rules and on-demand subsystem planning.
- plans/003-planning-process.md — typed dependencies, closure evidence, and corrective-pass rules.

Related ADRs:

- None required. This roadmap restores an already-shipped dashboard compatibility surface from immutable repository history; it does not select a new frontend framework, protocol, authentication model, or runtime owner.

## 1. Purpose and ownership boundary

This subsystem owns EggPool's observational web dashboard compatibility surface: server-rendered HTML, dashboard-only JSON read endpoints, the DOM/JavaScript contract consumed by the embedded static assets, theme/static delivery, bounded dashboard view models, and parity qualification.

Production ownership remains split as follows:

- rust/src/server/dashboard/ owns dashboard HTTP adaptation and rendering.
- rust/src/server/mod.rs owns route assembly and the existing dashboard-public authentication exemption boundary.
- rust/src/db/ owns durable dashboard queries.
- rust/src/operations/metrics.rs, rust/src/operations/status.rs, rust/src/runtime_lifecycle/diagnostics.rs, health state, and other existing runtime owners remain authoritative for live observations; dashboard code may project those facts but must not duplicate their state machines.
- rust/assets/dashboard/ owns the embedded CSS, JavaScript, Chart.js, favicon, and themes.
- rust/tests/ and tests/tooling/ own contract qualification.

The final Python dashboard immediately before retirement, commit c23a70961f4b7858fdb0264cfb27b7ea26a8a334, is the compatibility oracle for frontend structure and behavior. Current Rust remains the authority for runtime semantics. Historical Python is evidence only and must never return as a runtime fallback.

## 2. Work classification

### Invariants

- The dashboard remains observational and never becomes a second routing, quota, health, reload, generation, or persistence authority.
- Credentials, raw prompts, request/provider bodies, cache keys, and other secret-bearing content never enter dashboard persistence, rendered HTML, JSON APIs, logs, fixtures, screenshots, or closure evidence.
- Dashboard public/private authentication behavior remains explicit: ordinary dashboard pages/data may use the configured dashboard-public exemption; /v1/*, /api/integrations/*, /api/status, runtime/update control surfaces, and other non-dashboard operational APIs do not inherit it.
- Dynamic HTML remains escaped and chart/bootstrap JSON remains safe against markup/script termination.
- Embedded frontend assets remain byte-stable relative to the final Python assets until an intentional separately reviewed frontend change is planned.
- Frontend parity is measured against the complete DOM/JS/API contract, not a selected semantic subset that permits missing panels or controls.

### Capabilities

- The same 14 dashboard page routes render the same page structure, controls, panels, charts, tables, empty/error states, navigation, and themes as the final Python dashboard, modulo current runtime data values.
- Legacy dashboard JavaScript runs without missing endpoints, wrong element types, missing data hooks, or console exceptions.
- Account/model/detail, telemetry, reliability/routing/traces, runtime, and cache views retain the operator-visible information density of the Python implementation.
- Desktop and mobile rendering remain visually near-identical to the oracle at matched viewport/theme/state combinations.

### Infrastructure

- A durable, sanitized Python-era oracle fixture/manifest lives in the current repository so parity does not depend on mutable external screenshots or a permanently executable Python application.
- Dashboard rendering is decomposed enough to keep route handlers thin and page renderers reviewable as parity is restored.
- Focused Rust and tooling tests guard DOM, endpoint, asset, escaping, and browser contracts.

### Polish

- Eliminate invalid/repaired browser DOM, dead frontend hooks, stale architecture claims, and duplicated rendering paths.
- Keep dense tables and existing intentional overflow behavior usable on narrow/mobile layouts.

## 3. Non-goals

- No SPA conversion, React/Vue/Svelte adoption, CSS redesign, theme redesign, or frontend bundler.
- No replacement of the existing dashboard.css/dashboard.js/Chart.js assets merely to make the reduced Rust markup work.
- No Python runtime fallback or dual production implementation.
- No changes to inference routing, coordinator retry/finalization, provider transport, model selection, quota policy, or persistence schema solely for dashboard parity.
- No new secret/request-content storage.
- No speculative dashboard features beyond the final Python surface; new UI features require separate follow-up planning after parity closure.

## 4. Current state

Research baseline: 17e298f64fa21589f558c43592a24fa91b952ff7.

The migration retained the old static frontend but narrowed its server-side contract:

- rust/assets/dashboard/static/dashboard.css, dashboard.js, chart.umd.min.js, and favicon.svg are byte-identical to their counterparts at c23a70961f4b7858fdb0264cfb27b7ea26a8a334. The Git blob identities match for all four files.
- The initial Rust F005 migration explicitly scoped one representative SSR page and placed complete dashboard parity out of scope.
- The later Q012 corrective filled all page routes but its comparator intentionally selected only chosen cards/tables and allowed the Python page to remain richer. Its visual evidence compared different Python/Rust viewport/theme combinations, so it did not establish like-for-like visual equivalence.
- Current rust/src/server/dashboard.rs combines handlers, shared layout, data selection, and page renderers in one large module. The overview still builds a separate full document instead of consistently using the shared layout path.
- Current Rust markup exposes only a subset of the classes/data hooks used by the unchanged frontend assets. Historical components such as system-health, model metadata/benchmark pills, grouped/static chart hooks, heatmaps, account filters, update indicators, warnings, and detailed runtime/cache panels are absent or reduced.
- dashboard.js still requests GET /api/timeseries and GET /api/timeseries/grouped, but the current Rust router does not register those routes.
- The Rust timeseries renderer currently assigns id="timeseries-chart" to a section while dashboard.js passes that ID to Chart.js as a canvas.
- The current overview account rendering can interpolate a complete table or paragraph markup inside another table tbody, relying on browser DOM repair rather than preserving the Python structure.
- Runtime/cache renderers contain hard-coded zero/healthy/unavailable presentation for observations that the Python dashboard derived from authoritative runtime/cache telemetry.
- architecture/deep-dive-dashboard.md describes a stronger shared-layout/read-plane contract than several current renderer paths actually satisfy.

The regression is therefore not an asset-copy problem. It is a server-rendered DOM, dashboard JSON, and view-model parity problem.

M001-M007 subsequently restored and qualified the dashboard parity surface, and
M006 closed the parity roadmap with the accepted source-truth differences
recorded in its closure evidence. After the dashboard restoration branch was
merged to `main` at `299a0b3657667af509742a184e658c14df22d406`, hosted CI
run `37040025250` exposed two strict-Clippy `collapsible_if` findings in
the Linux load-average projection in `rust/src/server/dashboard.rs`. The
failure skipped all later CI gates. M008 is the bounded post-merge corrective
for that current-head CI regression plus compact registry reconciliation; it
does not reopen dashboard parity semantics.


The roadmap reopened on repository evidence gathered at baseline `e6822d8f78`.
Several observations the dashboard presents are derived more than once, and
the copies disagree: the CLI statistics command and the dashboard transcoding
endpoint compute the native and transcoded counts differently and the HTTP
variant reports an empty per-direction breakdown; the overview page and the
overview JSON use different denominators for the cache read ratio; the
ungrouped and grouped timeseries endpoints measure time to first token over
different populations and different storage layers; and the routing-policy
facts the cache page and the shaping projection report are fixed literals with
no source. The historical M001–M012 records remain closed and immutable.

## 5. Target architecture

The target keeps the current native runtime and historical frontend contract:

    authoritative Rust runtime/database/metrics
                    |
                    v
        bounded dashboard view models
                    |
                    v
    rust/src/server/dashboard/
      mod.rs          route facade
      routes.rs       thin handlers/query validation
      assets.rs       static/theme responses
      view_model.rs   dashboard-only projections
      render/
        mod.rs
        layout.rs
        overview.rs
        accounts.rs
        models.rs
        telemetry.rs
        reliability.rs
        runtime.rs
        cache.rs
                    |
                    v
        historical DOM/JS/API contract
                    |
                    v
    unchanged embedded CSS/JS/Chart.js/themes

The exact module split may be adjusted if current Rust mechanics suggest a cleaner equivalent, but the ownership constraints are fixed: renderer modules consume bounded projections and never acquire runtime authority.

Qualification target:

    immutable Python oracle commit c23a709...
          + deterministic sanitized state
                    |
                    v
      checked-in oracle manifest/projections
                    |
                    +---- compare ---- current Rust responses
                    |
                    +---- optional matched browser captures

Raw HTML byte equality is not required. Canonical DOM equality must preserve tag hierarchy, element type, IDs, class tokens, data attributes, forms/controls, internal/static URLs, meaningful ordered text/data, and script/bootstrap payload semantics. Differences in insignificant whitespace or attribute order may be normalized.

## 6. Dependency graph

    M001 oracle + strict qualification substrate
        |
        v
    M002 shared shell / JS hooks / dashboard JSON restoration
        |
        +-------------------------+
        v                         v
    M003 core operator pages   M004 telemetry/diagnostic pages
        |                         |
        +------------+------------+
                     v
              M005 runtime/cache rich parity
                     |
                     v
              M006 full matched qualification

M003 and M004 both require the shared M002 shell contract. They may proceed in parallel after M002 closes if their renderer/view-model files remain disjoint. M005 may begin after M002 only if its view-model interfaces are stable, but it cannot close before M003/M004 because the final dashboard stats/read-plane contract must be reviewed as a whole. M006 is hard-blocked on M003-M005.

M013 has no hard dependency on any dashboard milestone: it reconciles the
duplicated dashboard and CLI derivations against each other and is now
closed.

M014 has no hard dependency on any dashboard milestone. It corrected the
operator-facing presentation of the dashboard's own pages and assets, and it
was the intentional, separately reviewed frontend change that the asset
stability invariant above requires before an embedded asset may move. No
dashboard milestone depended on M014, and M014 is now closed.

No external product dependency is currently known. Browser tooling is qualification-only and must not enter the Rust production graph.

## 7. Milestones

### Milestone 001 — Python oracle freeze and strict parity substrate

Class: infrastructure

Objective: convert immutable Git history into a durable, sanitized, machine-readable frontend contract and a comparator that detects the classes of drift the previous Q012 comparator allowed.

Dependencies: none.

Deliverable boundary: oracle manifest/state corpus, full DOM/API/asset projection, negative comparator tests, current-gap report, and regeneration procedure that never makes historical Python a runtime dependency.

User or operator value: infrastructure only; no parity claim until a later capability milestone consumes it.

Exit conditions: all 14 pages, historical dashboard JSON endpoints, asset hashes, JS-required hooks, representative empty/populated/escaping/error/private states, and complete DOM structural facts are captured; deliberate removal/type/class/data/API regressions fail the comparator.

### Milestone 002 — Shared shell, interaction, and dashboard JSON contract restoration

Class: capability

Objective: make the unchanged CSS/JS execute against a structurally compatible common Rust shell and restore the dashboard JSON routes required by frontend behavior.

Dependencies: M001 hard.

Deliverable boundary: shared layout/nav/theme/period/refresh/update semantics, valid DOM, timeseries/grouped JSON APIs, correct canvas/data hooks, no missing JS fetches, and focused browser/DOM evidence.

Exit conditions: shared shell pages pass their oracle contract; no browser console/resource/fetch error occurs on the shell/timeseries interaction fixture; production assets remain byte-identical.

### Milestone 003 — Overview, account, model, and model-detail parity

Class: capability

Objective: restore information density and DOM structure for the primary operator/catalog views without fabricating data.

Dependencies: M002 hard.

Deliverable boundary: overview, accounts, models, model detail; associated filters, status/availability presentation, metadata/pricing/benchmark/warning sections, health/glance panels, and bounded Rust view models.

Exit conditions: those routes pass populated/empty/escaping/error oracle comparisons and matched desktop/mobile browser review.

### Milestone 004 — Telemetry, reliability, routing, and trace parity

Class: capability

Objective: restore latency, events, timeseries, bandwidth, pings, reliability, routing, and traces including old chart/table/filter hooks and diagnostic panels.

Dependencies: M002 hard; M003 soft.

Deliverable boundary: eight telemetry/diagnostic pages, grouped/static chart bootstrap, heatmaps/filters/steppers where historically present, and the required authoritative read projections.

Exit conditions: all routes pass oracle DOM/API/browser checks with no dead JS hooks or synthetic success values.

### Milestone 005 — Runtime and cache observability parity

Class: capability

Objective: replace current abbreviated/hard-coded runtime/cache presentation with bounded projections of authoritative current Rust runtime/cache/request-shaping facts while restoring the historical DOM and dashboard stats API surface.

Dependencies: M002 hard; M003/M004 interface for final cross-page DTO/API consistency and hard before closure.

Deliverable boundary: runtime/cache pages plus historical dashboard stats endpoints needed by those pages; no new runtime authority and no secret-bearing telemetry.

Exit conditions: runtime/cache populated and degraded states are data-backed, old panels/controls/hooks are present, all restored JSON schemas are bounded and authenticated consistently, and no hard-coded "healthy"/zero value stands in for unknown/unavailable authoritative state.

### Milestone 006 — Full dashboard parity qualification and closure

Class: polish

Objective: prove the restored Rust dashboard is near-identical to the Python oracle across the complete supported state/route/theme/viewport matrix and reconcile current architecture/operator documentation.

Dependencies: M003, M004, M005 hard.

Deliverable boundary: strict full-suite parity gate, matched browser captures, console/network assertions, stale-code removal, documentation reconciliation, and closure evidence.

Exit conditions: all mandatory route/API/asset/DOM gates pass; matched browser pairs have no unexplained material layout difference; all frontend fetches succeed; no medium+ parity/security finding remains.

## 8. Cross-cutting requirements

Storage/migration: use the existing canonical schema. Dashboard restoration must not add request-content persistence. A schema change requires separate evidence and is expected to be unnecessary.

Protocol/compatibility: historical dashboard page and dashboard-only JSON contracts are compatibility surfaces for this roadmap. /v1/models and other inference/integration APIs remain owned by their existing subsystems.

Security/auth: preserve dashboard public/private behavior, standard escaping, JSON/script escaping, bounded results, and secret redaction. Oracle fixtures/screenshots must contain synthetic values only.

Concurrency/cancellation/recovery: dashboard reads remain bounded observational requests. DB/read failures degrade locally and must not affect inference. Browser auto-refresh must not stack intervals, duplicate charts, or keep detached DOM work alive.

Observability: do not manufacture telemetry. Unknown/unavailable must remain explicit when current authoritative runtime state cannot supply a historical field.

Performance/resources: retain lazy Chart.js loading and bounded queries. Restoring richer pages must not introduce per-request unbounded scans or a second SQLite connection/pool. If a historical panel would require an unbounded query, stop and design a bounded projection.

Docs/ops: architecture/deep-dive-dashboard.md, operator API/docs, asset manifests, and focused test instructions must match shipped behavior at each closure.

## 9. Verification strategy

Use three layers:

1. Pure contract tests: oracle manifest integrity, asset hashes, HTML/JSON escaping, deterministic DOM projection, negative comparator cases.
2. Rust integration tests over loopback: all page/API routes, public/private auth, deterministic populated state, malformed query/error behavior, static/theme delivery.
3. Qualification-only browser tests: same route, same state, same theme, same viewport for oracle/candidate; assert no console exceptions, failed same-origin fetches, missing resources, duplicate IDs, or Chart.js initialization failures before visual review.

The final Python commit is not executed in production or normal Rust tests. If a historical worktree is used to regenerate oracle evidence, regeneration is explicit and reviewable; checked-in oracle manifests are the default test authority.

Rust tests run serial with --test-threads=1. Browser dependencies stay out of Cargo and release artifacts.

## 10. Risks and decision points

- Historical UI fields may depend on runtime concepts whose current Rust owner differs from the Python implementation. Preserve the panel/contract but source it from the current authority; never recreate obsolete state machines inside dashboard code.
- Some historical values may no longer be meaningfully observable. Represent genuine unavailability rather than hard-coded zero/success, and stop for review if preserving the old UI would misrepresent current semantics.
- Asset bytes are currently preserved. Editing CSS/JS to hide server-side parity gaps is a stop condition unless a concrete browser incompatibility proves an asset change is unavoidable.
- Full HTML byte equality is too brittle; an overly permissive semantic comparator recreates Q012's failure mode. The canonical projection must retain full tree/type/class/data/form/link/content semantics.
- Browser screenshots are evidence, not the primary contract. Visual similarity must not mask missing API/DOM semantics.

## 11. Completion definition

This roadmap closes only when the native Rust dashboard preserves the final Python dashboard's operator-visible structure and behavior across all 14 page routes and dashboard-only JSON APIs, the unchanged frontend assets execute without contract errors, runtime/cache/model information is data-backed from authoritative Rust owners, public/private and escaping invariants pass, matched browser evidence shows no unexplained material regression, current docs describe the shipped implementation rather than the reduced migration intermediate, and every duplicated observation derives from a single source so the CLI, the JSON endpoints, and the HTML cannot disagree about the same named fact.

### Milestone 008 — Post-merge strict-CI and planning reconciliation corrective

Class: invariant

Objective: restore strict current-head CI after the dashboard-parity merge by
fixing the two behavior-neutral Clippy findings, execute every gate skipped by
that failure, and reconcile stale compact registry state.

Dependencies: M001-M007 hard and closed; no external dependency.

Deliverable boundary: the smallest semantics-preserving
`rust/src/server/dashboard.rs` conditional cleanup required by current stable
Clippy, full default/no-default/tooling qualification, and roadmap/registry
status reconciliation. No dashboard DOM/API/theme/runtime capability change.

Exit conditions: default and no-default strict Clippy pass; full serial Rust
and tooling gates pass; hosted CI completes with no skipped gate from an
earlier failure; dashboard behavior is unchanged; registry/roadmap agree on
the final closed/no-successor state.


### Milestone 009 — Production module decomposition and ownership cleanup

Class: polish

Objective: decompose the approximately 5.8k-line production dashboard module
into explicit route/API/assets/shared-render/page-render boundaries while
preserving the frozen oracle, the accepted M006 source differences, static
assets, auth, and all current runtime/data ownership.

Dependencies: M008 hard and closed before implementation.

Deliverable boundary: internal `rust/src/server/dashboard/` module
decomposition, localized tests, stable facade to `server/mod.rs`, strict
pre/post oracle/API difference equivalence, unchanged asset hashes, and
architecture/development documentation reconciliation.

User or operator value: no intended UI change; lowers review/merge risk and
makes future dashboard maintenance bounded without weakening parity evidence.

Exit conditions: no new DOM/API/theme/auth mismatch; the pre/post accepted
difference set is identical; render modules do not acquire runtime/database
authority; focused/full default/no-default/tooling/hosted-CI gates pass.

### Milestone 010 — Parity qualification harness decomposition

Class: polish

Objective: after M009 closes, decompose the approximately 2.9k-line dashboard
qualification script into a thin stable CLI plus projection, oracle/fixture,
process, browser, and reporting modules without changing comparator
strictness, report schema, oracle data, CLI behavior, or production code.

Dependencies: M009 hard and closed before implementation.

Deliverable boundary: tooling-only module split, stable
`scripts/qualification_dashboard_parity.py` command surface, focused
negative/golden tests, real strict/browser/lifecycle qualification, and
tooling documentation reconciliation.

User or operator value: no intended runtime/UI change; reduces the risk that
future browser/oracle maintenance accidentally changes the definition of
parity.

Exit conditions: CLI/report/oracle/comparator semantics are unchanged;
accepted difference groups are identical; strict/browser/shutdown-restart,
Ruff/Pyright/tooling, full Rust default/no-default, and hosted-CI gates pass.

### Milestone 011 — Hosted oracle history qualification

Class: invariant

Objective: make the pinned Python-oracle Git commit available to hosted CI so
the frozen-manifest blob identity test can run without weakening its contract.

Dependencies: M008 implementation committed; M008 closure awaits this hosted
qualification corrective.

Deliverable boundary: CI checkout history includes the pinned oracle commit;
the focused manifest test and all hosted CI gates pass unchanged.

Exit conditions: the pinned source asset blobs are available in hosted CI;
the tooling manifest test passes; no oracle, production, or dashboard
behavior changes occur.


### Milestone 012 — Lifecycle closure and documentation polish

Class: polish

Objective: reconcile the final Dashboard planning lifecycle after M008-M011,
confirm current-facing docs describe the decomposed production/tooling layout,
and record the merged green mainline as the terminal baseline without changing
runtime, assets, oracle, or accepted parity semantics.

Dependencies: M001-M011 hard and closed; no external dependency.

Deliverable boundary: roadmap/registry lifecycle reconciliation, current-doc
ownership-path audit, M012 closure evidence, and optional narrow generic
planning-consistency guard only if an existing tooling seam supports it
cleanly.

User or operator value: no UI/runtime change; removes stale active/no-successor
planning state and leaves the completed Dashboard workstream unambiguous for
future maintenance.

Exit conditions: Dashboard roadmap and registry are closed with no successor;
M001-M012 have closure links; current ownership docs are accurate; no
production/oracle files change; merge-head CI/dependency-audit evidence is
recorded.

### Milestone 013 — Observation projection derivation reconciliation

Class: invariant

Objective: make every duplicated observation derive its numbers from one
source, so the same named fact cannot mean two different things depending on
whether it is read from the CLI, the dashboard JSON, or the dashboard HTML.

Dependencies: none. Each divergence is between two existing derivations.

Deliverable boundary: one derivation for the transcoding counts and the
per-direction breakdown; one denominator for the cache read ratio; one
population and storage layer for time to first token across both timeseries
endpoints; a named source for the reported routing-policy facts with a drift
guard; a bounds check on the telemetry month-name lookup. No published field
name or shape changes.

Exit conditions: the CLI and HTTP transcoding surfaces agree; the HTML and
JSON cache ratios agree; the two timeseries endpoints report the same average
first-byte value; every reported routing-policy fact is derived and guarded;
the telemetry renderer cannot index out of bounds.

Deferred work: the parity harness's recorded baselines remain the reference;
no new dashboard route or field is in scope.

### Milestone 014 — Operator surface presentation and accessibility corrective

Class: capability

Objective: make the operator-facing surfaces render the way the product
intends, and remove the parts of the frontend that can never work. The theme,
table chrome, chart loading, and status reporting are part of what the
product presents; the on-prem pages an administrator and a member actually
use currently resolve no theme variable at all, the administrative tables
carry no table chrome, the status pills are painted with fixed colours that
fail contrast in the light themes, the chart surface can strand itself on a
slow asset load, and a cluster of retired frontend code is still carried in
the stylesheet and the script.

Dependencies: none. It is the intentional, separately reviewed frontend
change that the asset-stability invariant requires before an embedded asset
may move; the oracle divergence record stays accurate with a reason per
divergence.

Deliverable boundary: theme delivery on every dashboard-owned page shell, the
navigation chrome on the shells that the navigation can reach, the table
chrome on the administrative tables, theme-derived status pill colours with a
cross-theme contrast guard, a chart loading path that terminates, an
accessible name for every chart canvas with live regions for the chart state
and the refresh indicator, a skip link, removal of the retired frontend
surface, focus visibility and print styles, a theme picker that preserves the
page's query, usage row-cap disclosure, and the asset manifest and oracle
divergence bookkeeping. No published dashboard field name or shape changes.

Exit conditions: every reachable page resolves a complete theme variable set;
every emitted table carries the table chrome; every status pill reaches 4.5:1
against its theme's card background in every bundled theme and the guard fails
on a deliberate regression; the chart surface terminates in a chart or an
explicit failure; every chart canvas has an accessible name and the refresh
indicator is a live region; no retired selector or unused export remains and
a guard fails on reintroduction; the asset manifest matches the working-tree
bytes and an unrecorded divergence still fails the qualification; the parity
qualification passes with reviewed browser dispositions; no published field,
schema, configuration, or dependency change.

Outcome: every exit condition is met except the paired browser disposition,
which needs the frozen Python oracle worktree and a browser and could not be
executed in this environment. Every reachable page resolves a complete theme
variable set, and a guard proves every variable the stylesheet reads is
published by every bundled theme. Every emitted table carries the table
chrome through a shared opening tag that a source-level guard enforces. The
status pills are derived from the theme's own semantic tokens: before, all
fifty bundled themes failed 4.5:1 against the surface the pill text sits on,
with a worst case of 1.42:1, and in thirteen themes every one of the five
pills failed; now all fifty pass with a worst case of 4.53:1, and the guard
reads the served stylesheet and rejects a deliberate regression. The chart
surface terminates in a rendered chart or an explicit failure without
re-fetching the payload. Every chart canvas has an accessible name, the chart
shell and the refresh indicator are live regions, the skip link is the first
focusable element, and the retired frontend surface is gone with a guard that
fails on reintroduction. The asset manifest matches the working-tree bytes and
the oracle divergence record carries one reason per divergence. Closure:
`plans/closure/dashboard/014-status.md`; implementation `2db8265a`.

The paired browser disposition and the stale on-prem browser reference
artifact are recorded against the subsystem rather than carried by a new
milestone: both need hardware, and the recorded evidence must come from a real
run. Neither reopens the subsystem.

### Milestone 015 — One console cache-read share

Class: invariant

Objective:

One cache-read share in the console. The overview card, the per-account
table, the per-model table, and the cache page publish the canonical share,
read from the canonical derivation, and the console stops calling a share a
hit rate.

Dependencies:

- Hard: none. ADR-0037 is accepted and decides the convention and the
  denominator. The audit at baseline `b407ea6c` is the evidence this
  milestone is written against.
- Soft: the request-admission-wire corrective milestone, which owns the
  wire-kernel boundary cases. Neither is a precondition for this one.

Deliverable boundary:

- Every console surface reads the canonical share over the canonical prompt
  size and derives no second ratio.
- The card title, the card subtext, the tooltip, and the cache page's metric
  label name the share rather than a hit rate.
- The stale convention comment beside the public weekly model projection is
  corrected.
- No published field name, schema, configuration, dependency, or frontend
  asset changes.

User or operator value:

An operator reads the same cache share on every console page, and it means
the same thing there as it does on the published surface.

Exit conditions:

- The overview card, the per-account column, the per-model column, and the
  cache page show the same share for the same stored rows.
- The share's denominator is the canonical prompt size, read from the
  canonical helper rather than re-derived.
- No console string calls the share a hit rate, and each console figure's
  tooltip states the rule that figure follows.
- The stored-row boundary for pre-change rows is stated once on the console
  surface.
- The full workspace and tooling suites pass.

Deferred work:

- The published share and the public methodology are unchanged; the console
  is brought into line with them, not the other way round.

### Milestone 016 — Operator surface presentation and accessibility corrective

Class: polish

Objective: correct the operator console's presentation and accessibility
defects the browser audit found — every ordinary console button rendering as
a native 21px control, the default Cyber Red theme failing text contrast on
several console roles, the scanline overlay and watermark adding noise, the
overview's twenty tiles collapsing to one column on a phone, `/admin/site`
rendering eight page editors open, `/admin/timeseries` running to 5,483px on
a phone, `/admin/billing` rendering headers-only empty tables, four routes
overflowing at 390px, the twenty-four-item top navigation wrapping to two
rows at 1280px, and wide tables losing row context — without changing any
published field, stored value, schema, configuration leaf, dependency, route,
query, or a public surface byte.

The milestone keeps `theme_variables` as the raw seed/pill table and adds one
console-only text projection served by `/static/theme.css` so all console text
roles reach 4.5:1 in every bundled theme while every bundled theme's public
palette output remains byte-identical. It exposes `dashboard_standalone_page`
narrowly to `crate::server` and publishes the shared `.form-field`,
`.form-stack`, and `.field-help` console styles and generic themed button
so on-prem-user-access M025 can style the operator `/account` page without
a second console stylesheet.

Dependencies: none hard. Dashboard M001–M015 are closed, the console theme
system, standalone page builders, table constants, asset manifest, parity
oracle corrections, and markup guards all exist, and the audit at
`/tmp/eggpool-visual-audit/REPORT.md` supplies the evidence and affected
routes. ADR-0020, ADR-0022, and ADR-0037 are accepted and unchanged. On-prem-user-access M025 is blocked on this milestone's closure.

Deliverable boundary: generic themed buttons and focus ring, console-only
text projection served by `/static/theme.css`, removal of `body::before`
and `.egg-background`, two-column mobile cards with odd-last spanning,
native disclosures for `/admin/site` and `/admin/timeseries`, textual empty
states for all four `/admin/billing` tables, `.table-scroll` wrappers
for plans and invitations and any other raw table, one-row scrollable top
navigation, sticky first column using existing tokens, guard coverage for the
five omitted render modules, the manifest hash update, and one distinct
oracle-divergence reason per new divergence; narrow
`dashboard_standalone_page` exposure and shared form-field styles. No
public-site stylesheet, renderer, palette, member-surface change, new script,
font, third-party asset, or published field change.

Identifier: `plans/implementation/dashboard/016-operator-surface-presentation-and-accessibility-corrective.md`.

User or operator value: an operator can read every console page in any
bundled theme, sees buttons and form controls as themed controls at the touch
floor, reaches each page's content without scrolling past open editors, sees
a stated empty table rather than a bare header, and keeps their row context
in a wide table; a phone user has zero page-level overflow.

Exit conditions: every ordinary console button carries the themed control at
44px minimum; every console text role reaches 4.5:1 in every bundled theme
and the guard fails on a deliberate regression; the public palette digest and
the 52-variable count are unchanged; no scanline or watermark remains; the
overview has two columns on a phone with odd-last spanning; `/admin/site` and
`/admin/timeseries` use native disclosures; all four `/admin/billing`
tables render a textual empty row; the four named routes have zero page-level
overflow at 390; the top navigation is one scrollable row at 1280 with 44px
targets; wide tables expose a sticky first column; every emitted table uses
the shared opening constant and `.table-scroll` wrapper and the extended
guard covers all 16 render modules; the manifest matches the working-tree CSS
bytes and each new oracle divergence has its reason; on-prem-user-access M025
can import the narrow standalone page; full matrix passes.

Deferred work: public-site and member-surface presentation (public-deployment M061/M062), operator `/account` rendering (on-prem-user-access M025),
new chart behaviour or JavaScript features, and any console change outside the
measured routes and bundled themes.

### Milestone 17 — Operator registration table scroll-region corrective

Class: polish

Objective: wrap the `/admin/registration` summary table in the shared
`.table-scroll` region and `DASHBOARD_TABLE_OPEN` constant, and strengthen the
16-source markup guard so every raw `<table` opening is checked for wrapper
coverage as well as the shared-opening markers — without changing any row,
value, field name, form action, CSRF input, status code, route, stored state,
stylesheet, palette, asset, configuration leaf, or dependency.

Dependencies: none hard. Dashboard M016 is implemented and supplied the
shared table opening constants, the `.table-scroll` wrapper contract, the
16-source markup guard, and the 54-entry manifest; its closure waits on this
corrective, so M016 stays implemented until this milestone closes. Dashboard
M001–M015 are closed, and ADR-0020, ADR-0022, and ADR-0037 are accepted and
unchanged.

Deliverable boundary: the `/admin/registration` table opening uses
`DASHBOARD_TABLE_OPEN` inside `<div class="table-scroll" tabindex="0"
role="region" aria-label="Self-service registration">`; the extended guard
scans every `<table` opening literal across the 16 dashboard markup sources
and exempts only the shared constant declarations; a focused rendered test
pins the wrapper, four rows, form, action, and CSRF field; a deliberate raw
table fails the guard. No other route, console stylesheet, manifest hash,
palette colour, theme variable, public-surface byte, or schema changes.

Identifier: `plans/implementation/dashboard/017-operator-registration-table-scroll-region-corrective.md`.

User or operator value: an operator can read and reach every `/admin/registration`
summary row at a phone width without the table overflowing its page, and a
future raw table cannot silently escape the console's scroll-region guard.

Exit conditions: `/admin/registration` renders one `.table-scroll` region with
the shared table class, `tabindex="0"`, the region role, a descriptive label,
and its four unchanged rows, values, form, action, CSRF field, and Save
button; the 16-source guard scans every `<table` opening and fails on a
deliberate raw table or missing wrapper; the focused dashboard and parity
tests, strict Clippy in both profiles, and the no-default check pass; browser
measurement at 390x844 and 1280x800 records one table, zero unwrapped
tables, zero document overflow, and the four rows; the manifest, palette,
stylesheets, other routes, and architecture documentation stay unchanged.

Deferred work: any other console page outside the 16-source markup guard,
any stylesheet, palette, font, script, or third-party asset change, and any
public-surface or member-surface presentation work.

## 12. Milestone status

| Milestone | Status | Implementation plan | Closure record | Blockers |
|---|---|---|---|---|
| 001 | closed | plans/implementation/dashboard/001-python-oracle-and-parity-substrate.md | plans/closure/dashboard/001-status.md | none |
| 002 | closed | plans/implementation/dashboard/002-shared-shell-and-dashboard-api-restoration.md | plans/closure/dashboard/002-status.md | none |
| 003 | closed | plans/implementation/dashboard/003-overview-account-model-parity.md | plans/closure/dashboard/003-status.md | Four source-truth differences received final disposition in M006. |
| 004 | closed | plans/implementation/dashboard/004-telemetry-routing-trace-parity.md | plans/closure/dashboard/004-status.md; additive resolution in plans/closure/dashboard/004-follow-up-007.md | none |
| 005 | closed | plans/implementation/dashboard/005-runtime-cache-observability-parity.md | plans/closure/dashboard/005-status.md; additive resolution in plans/closure/dashboard/005-follow-up-006.md | Four source-truth dispositions accepted by M006; no further Runtime/Cache work |
| 006 | closed | plans/implementation/dashboard/006-full-parity-qualification-and-closure.md | plans/closure/dashboard/006-status.md | Nine source-backed compatibility differences accepted; parity capability remains closed. |
| 007 | closed | plans/implementation/dashboard/007-empty-recovery-summary-correction.md | plans/closure/dashboard/007-status.md | none |
| 008 | closed | plans/implementation/dashboard/008-post-merge-strict-ci-and-planning-reconciliation.md | plans/closure/dashboard/008-status.md | Strict CI and all hosted gates green in run 37049147155; M009 promoted. |
| 009 | closed | plans/implementation/dashboard/009-production-module-decomposition.md | plans/closure/dashboard/009-status.md | Strict oracle, full Rust/tooling gates, and hosted CI passed. |
| 010 | closed | plans/implementation/dashboard/010-parity-harness-decomposition.md | plans/closure/dashboard/010-status.md | Strict oracle/report semantics, browser/lifecycle, local gates, and hosted CI pass. |
| 011 | closed | plans/implementation/dashboard/011-hosted-oracle-history-qualification.md | plans/closure/dashboard/011-status.md | Hosted CI run 37049147155 passed all gates, including frozen manifest blob identity. |
| 012 | closed | plans/implementation/dashboard/012-lifecycle-closure-and-documentation-polish.md | plans/closure/dashboard/012-status.md | M001-M011 closed; terminal planning/docs cleanup only; no production or oracle change. |
| 013 | closed | plans/implementation/dashboard/013-observation-projection-derivation-reconciliation.md | plans/closure/dashboard/013-status.md | none |
| 014 | closed | plans/implementation/dashboard/014-operator-surface-presentation-and-accessibility-corrective.md | plans/closure/dashboard/014-status.md | None. The intentional frontend change the asset-stability invariant requires; the oracle divergence record stays accurate with a reason per divergence. |
| 015 | closed | plans/implementation/dashboard/015-console-cache-read-share-unification.md | plans/closure/dashboard/015-status.md | None. ADR-0037 is accepted and decides the convention and the denominator; the audit at baseline `b407ea6c` is the evidence the milestone is written against. Implemented and closed at baseline `3e8fea4a`. |
| 016 | implemented | plans/implementation/dashboard/016-operator-surface-presentation-and-accessibility-corrective.md | — | Implemented on the working tree at baseline `595db2e4`; not closed (closure needs a commit and a closure record). None. No hard dependency; Dashboard M001–M015 are closed, ADR-0020, ADR-0022, and ADR-0037 are accepted, and the browser audit supplies the evidence. A polish milestone: themed buttons, one console-only text-contrast projection with every bundled public palette digest and the 52-variable count unchanged, removal of the scanline and watermark, two-column mobile cards, disclosures, textual empty states for all four `/admin/billing` tables, the four 390px overflow fixes, one-row scrollable top navigation, sticky first column, guard coverage for the five omitted render modules, the manifest hash with one distinct oracle-divergence reason per new difference, and narrow `dashboard_standalone_page` exposure for on-prem-user-access M025. |
| 017 | implemented | plans/implementation/dashboard/017-operator-registration-table-scroll-region-corrective.md | — | Implemented at baseline `922c5fd6`; not closed (closure record pending). None. Corrective over Dashboard M016, which is implemented and waits on this closure; M012 is closure-only and registers this corrective instead of patching the renderer or guard during its sweep. Wraps the `/admin/registration` summary table in the shared `.table-scroll` region and extends the 16-source markup guard to every raw `<table` opening; no stylesheet, manifest, palette, schema, route, field, or asset change. |

M001-M013 are closed. M008 corrected the post-merge strict-CI failure without
reopening accepted dashboard parity dispositions.
M009 decomposed production modules while preserving the qualification harness
and exact accepted parity differences. M010 closed after strict oracle/report
semantics, browser/lifecycle, local gates, and hosted CI passed. M011 closed
the hosted checkout history prerequisite for the frozen oracle blob test.
M012 reconciled the terminal planning lifecycle and the current-document
ownership paths without changing runtime, assets, oracle, or accepted parity
semantics. M013 reconciled the duplicated dashboard and CLI derivations
without changing a published field. Severity-tagged out-of-scope documentation
findings are recorded in M012's closure record.

M014 reopens the subsystem on repository evidence gathered at baseline
`d04ad6831c6e030b7f5fc8a56501fdfecab982bd`. The dashboard stylesheet declares
no custom properties of its own, so every page shell that does not link the
theme stylesheet resolves no variable at all — and the theme stylesheet is
linked from the shared layout only, leaving the administrator usage page, the
member usage page, the administrative audit page, the my-account page, the
my-models page, and the one-time token page unstyled. The administrative
tables are emitted as bare tables without the class the stylesheet's table
rules target. The status pills are painted with fixed hexadecimal colours
that bypass the theme's own semantic tokens and fail contrast in the light
themes. The chart loading path depends on Chart.js arriving within a fixed
ten-second window and can strand itself on an indefinite preparing message
afterwards. The chart surface, the refresh indicator, and the navigation
preamble are not announced to a screen reader. A cluster of retired frontend
code — the update-indicator feature and several stale selectors — is still
carried with no producer in the current renderers. The milestone is the
intentional, separately reviewed frontend change that the asset-stability
invariant requires, and it keeps the oracle divergence record accurate with
a reason per divergence.

M014 is closed on that evidence. Every exit condition is met except the
paired browser disposition, which needs the frozen Python oracle worktree and
a browser. The theme is delivered on every shell, the table chrome is
enforced by a shared opening tag, the status pills are theme-derived and
clear 4.5:1 in all fifty bundled themes where all fifty previously failed,
the chart surface terminates, the accessibility surface is in place, and the
retired frontend is gone with a guard that fails on reintroduction. The
subsystem closed there. The paired browser disposition and the stale on-prem
browser reference artifact are recorded against the subsystem: both need
hardware, and the recorded evidence must come from a real run.

M015 reopens the subsystem on the audit evidence gathered at baseline
`b407ea6c`. The console publishes a cache-read share that is not the
canonical one: the cache page reads the shared projection, the per-account
and per-model tables compute their own ratio in SQL with the cache write
inside the denominator, and the overview card derives a third ratio in Rust
and labels it a hit rate. The milestone is one share, one derivation, and no
hit-rate label, and it leaves the published figure, the shipped assets, and
the oracle divergence record unchanged.

M016 reopens the subsystem on the browser audit at
`/tmp/eggpool-visual-audit/REPORT.md`. The operator console's ordinary
buttons render as native controls, the default theme fails text contrast on
several console roles while every bundled theme's public palette output must
stay byte-identical, the scanline and watermark add noise, the overview's
twenty tiles collapse to one column on a phone, `/admin/site` opens eight
page editors, `/admin/timeseries` runs long on a phone, all four
`/admin/billing` tables render headers with no row message, four routes
overflow at 390, the top navigation wraps to two rows at 1280, and wide
tables lose row context. The milestone also extends the dashboard markup
guards to the five render modules they omit, updates the manifest hash and
oracle divergence reasons, and exposes `dashboard_standalone_page` narrowly
to `crate::server` for on-prem-user-access M025, which is blocked on this
closure. No published field, stored value, schema, configuration leaf,
dependency, route, query, or public-surface byte changes.
