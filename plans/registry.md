# EggPool Active Planning Registry

This file is the compact control surface for active interim planning.
Detailed requirements and completed history remain in source roadmaps,
implementation plans, `plans/closure/`, flat legacy plans, and Git history.
Links only — do not duplicate milestone requirements here.

Canonical direction:

- `plans/000-long-term-specification.md`
- `plans/001-terminology-and-domain-model.md`
- `plans/002-long-term-roadmap.md`
- `plans/003-planning-process.md`

New optional application-interoperability planning (2026-11-03): [ADR-0007](adrs/ADR-0007-optional-tool-authority-and-hosted-execution-boundary.md) and [ADR-0008](adrs/ADR-0008-embedding-inference-surface-boundary.md) are accepted. M001, M002, and corrective M005 are closed; M003 is conditionally closed after supported Eggsearch 0.4.3 initialize/list/call qualification; M004 is conditionally closed after a live Ollama/model/tool/model run with a local MCP fixture, while an Eggsearch-backed hosted trace and physical SBC evidence remain; E002 closes PrivateGPT base64 embedding admission; R001's execution handoff is superseded by retrieval R002 under ADR-0009; E001 remains conditionally closed after live Ollama qualification. Solo/SBC inference remains the default. Physical SBC evidence gates device-specific footprint claims, not unrelated correctness fixes. No unrelated milestone is reopened.

Downstream application boundary (2026-11-10): [ADR-0009](adrs/ADR-0009-downstream-application-boundary.md) is accepted and supersedes ADR-0007's gateway and hosted-execution decisions. Ordinary inference still returns tool calls to the client. Application-boundary M001–M003 are closed and M004 is conditionally closed with disposition `not measured`. The MCP gateway and hosted runner are withdrawn, the content-free audit export is in place, and the local metadata profile is opt-in. Retrieval R002 is closed and supersedes R001 as an execution handoff. Embeddings stay. Tool-integration M003 and M004 evidence conditions are vacated rather than collected. No successor is registered.

On-prem member access (2026-11-10, baseline `9da5e2d383c73035850c37f8125c145b8b7ff9ff`): a review of solo install and small-team use found a fresh onboard that writes a server key the same run retires, usage totals that add day and month buckets, member pages that link into administrator 403s, and no way for a member to add an upstream account that only they can spend. [On-prem member access](subsystems/on-prem-member-access-roadmap.md) is the successor and is closed. On-prem user access M001–M024 stay closed and are not reopened. [ADR-0010](adrs/ADR-0010-personal-upstream-account-custody.md) is accepted with its named canonical amendments. M001–M005 are closed: [001](closure/on-prem-member-access/001-status.md), [002](closure/on-prem-member-access/002-status.md), [003](closure/on-prem-member-access/003-status.md), [004](closure/on-prem-member-access/004-status.md), [005](closure/on-prem-member-access/005-status.md). No successor is registered.

Legacy archive (pre-251, immutable, top level): `plans/001-*` through
`plans/250-*` plus `python_hotpath_dispatch_compression_optimization.md`.
Most recently closed: Public deployment M011–M014 and M024–M033 (free-model admission with an explicit zero price and a typed unpriced refusal, member rate tiers, invitation provisioning, funding-source rate tiers, an empty statistics window, the public member default rate tier, phone-width legibility of the public surface, operator-public startup truth for ingress and origin, the precision public surface with operator-authored Markdown pages, an interactive public statistics page without script, a corrective pass on the statistics interaction that covers every weekly bucket and states the aligned table's model coverage, each model's own figures with a leaderboard and a methodology, the change against a fixed preceding period, and the trailing thirty-day window behind one native control, and a methodology that states each figure in one sentence; `plans/closure/public-deployment/`),
On-prem member access M001–M005 (solo sign-in, separate usage windows, member navigation, personal upstream custody, and the browser grant; `plans/closure/on-prem-member-access/`),
Request Admission and Wire M008 (remote compaction capability
contract; a compact request against an installation with no eligible provider surface
fails with a typed capability outcome and consumes no provider attempt;
`plans/closure/request-admission-wire/008-status.md`),
Operations CLI M003 (watchdog start-guard ownership
correction; a lock that names no owner is reclaimable while an undeterminable
owner is still held, the publisher confirms the path still names its own file,
and a vanished lock is free; `plans/closure/operations-cli/003-status.md`),
Routing Selection M007 (durable backoff scope and reason correction; the
model-scoped row carries the live reason and the model's own rung, and the
hydration restores a row by its scope; `plans/closure/routing-selection/007-status.md`),
Request Admission and Wire M009 (terminal detail redaction coverage
correction; the JSON spelling, the standalone scheme words, the URL userinfo
authority, and the case-insensitive vendor prefix are covered;
`plans/closure/request-admission-wire/009-status.md`),
and Deployment and Packaging M007 (release action-pin enforcement and guard
correction; the qualification workflows are SHA-pinned and held to the rule,
and the cited glob guard now reads the repository;
`plans/closure/deployment-packaging/007-status.md`).
Previously: Operations CLI M002 (local process lifecycle safety; an
undeterminable lock owner is a held lock whose file is left in place, nine
deadline sites go through one checked helper returning a typed error, and
non-finite seconds are rejected instead of coercing; `plans/closure/operations-cli/002-status.md`),
Routing Selection M006 (backoff policy adoption and health-reason
vocabulary unification; the live path now applies the existing bounded policy
and writes one typed reason vocabulary; `plans/closure/routing-selection/006-status.md`),
Deployment and Packaging M006 (release artifact version derivation and
repository artifact hygiene; the qualification workflows derive the version
and the tracked/ignored artifact conflict is reconciled; `plans/closure/deployment-packaging/006-status.md`),
Planning Governance M002 (review index, ownership, and census reconciliation;
the CLI, migration, route, and module censuses are corrected and guarded;
`plans/closure/planning-governance/002-status.md`),
and Persistence M011 (post-M010 roadmap and documentation reconciliation;
the remaining detailed milestone bodies now read closed; `plans/closure/persistence/011-status.md`).
Earlier: Dashboard M013 (observation projection derivation
reconciliation; five duplicated derivations single-sourced, no published
field name or shape changed; `plans/closure/dashboard/013-status.md`).
Previously: On-prem Concurrency Performance M001 (conditionally
closed after three paired physical Pi 5/MMC and tmpfs runs; durable
publication/SQLite/storage attribution; remaining controls in
`plans/closure/on-prem-concurrency-performance/001-status.md`).
Legacy archive latest: Plan 250
(EggServe 0.3.0 direct-Tower migration, `7879cbf9`). Plans 244–245, 215–220,
241 remain historical per their own closure passes; the `146-*` duplicate
pair is a known numbering accident.

Post-merge planning reconciliation (2026-10-15): PR #7 has merged to
`main` (`88f58bbf`). M016's closure accurately describes its historical
pre-merge hold, not the current branch. M017–M023 register independent
post-merge correctness, headless-administration and optional small-team
capability passes. Solo SBC/microSD remains the lightweight reference; ordinary
on-prem server hardware with durable storage is the expected team host.
No new runtime, schema or performance claim lands with these plans.

Security hardening (2026-11-17, baseline `dcbd820e9b978d47bd43d237eded1f488d3449ee`): a repository security review found two unpatched `russh` advisories in the default build, an inbound `Cookie` header forwarded to providers, five parsed-but-inert security/access-log settings, no durable authentication-event record, an unenforced credential scope field, tag-pinned CI actions in four workflows, checksum-only release verification, unit/header hardening gaps, and plain configuration secret strings. [Security hardening](subsystems/security-hardening-roadmap.md) registers M001–M009. [ADR-0011](adrs/ADR-0011-configuration-secret-wrapper-rust-api.md) records the user-approved public Rust field-type change for M009; it leaves TOML and runtime-facing contracts unchanged. M001–M005, M007, and M009 remain active; M006 is blocked on a signature-authority ADR and M008 on a compatible Eggress release or an approved vendoring/no-SSH ADR. No closed milestone is reopened and no accepted ADR is changed.

## Status vocabulary

- **proposed** — roadmap or plan exists but is not approved for execution.
- **ready** — dependencies and interfaces satisfied; may be handed off.
- **active** — implementation or closure work in progress.
- **blocked** — a named dependency or evidence requirement prevents progress.
- **closing** — implementation landed; closure evidence being gathered.
- **closed** — closure record accepted.
- **conditionally closed** — substantial work landed, named correctness or
  operational evidence remains (condition + risk + exact future evidence in
  the closure record).
- **superseded** — replaced by another document.
- **archived** — no longer active; retained for traceability.

## Active subsystem roadmaps

| Subsystem | Status | Roadmap | Current milestone | Dependencies or blockers |
|---|---|---|---|---|
| Application boundary | closed | [application boundary roadmap](subsystems/application-boundary-roadmap.md) | M001–M003 closed; M004 conditionally closed `not measured` | ADR-0009 accepted. No successor registered. M004 does not authorize a runtime change. |
| Optional tool integration | closing | [tool integration roadmap](subsystems/tool-integration-roadmap.md) | M001, M002 and corrective M005 closed; M003 and M004 conditionally closed | ADR-0009 vacates the remaining M003 and M004 evidence. Application-boundary M001 is closed and is the withdrawal. No further milestone in this subsystem. |
| Embedding routing | closing | [embedding routing roadmap](subsystems/embedding-routing-roadmap.md) | E001 conditionally closed; corrective E002 closed | E002 compatibility and full Rust/dependency verification are complete. Retrieval R002 is closed: embeddings stay and document retrieval is out of scope. SBC footprint evidence gates only device-specific deployment claims. |
| Retrieval interoperability | closed | [retrieval interoperability roadmap](subsystems/retrieval-interoperability-roadmap.md) | R002 closed; R001 superseded for execution | R001's blocked closure stays historical. R002 is documentation only. No successor registered. |
| Provider transport | closed | `plans/subsystems/provider-transport-roadmap.md` | M006 closed — Eggress 1.0.12 dependency refresh and requalification | M001–M006 closed; no successor registered. |
| Provider OAuth | proposed | [provider OAuth roadmap](subsystems/provider-oauth-roadmap.md) | M001–M003 blocked — OAuth credential lifecycle, headless device-code, and desktop loopback | Hard: proposed ADR-0012 must be accepted; OAuth stays excluded and consumer-subscription accounts are not pool-eligible without explicit policy approval. |
| Provider profile metadata corrective | closed | `plans/subsystems/provider-profile-metadata-corrective-roadmap.md` | M001 closed — provider template endpoint/source reconciliation | M001 terminal; no successor registered. |
| Provider profile metadata planning/documentation reconciliation | closed | `plans/subsystems/provider-profile-metadata-planning-reconciliation-corrective-roadmap.md` | C001 closed — closed-roadmap/source-truth reconciliation | No successor registered. |
| Security hardening | active | [security hardening roadmap](subsystems/security-hardening-roadmap.md) | M001–M005, M007, M009 active; M006, M008 blocked | Review baseline `dcbd820e9b`; M006 needs a signature-authority ADR and key custody; M008 needs an Eggress release permitting `russh >=0.65` or an approved vendoring/no-SSH ADR. |
| Shared provider profile contract | closed | `plans/subsystems/shared-provider-profile-contract-roadmap.md` | M002 closed — OpenCode Go wire hints for the current first-party endpoint table | M001 and M002 closed; the roadmap re-opened on evidence and closed again on the same evidence. The four placed-but-unhinted models now resolve on their reviewed surfaces — `beam-free`, `minimax-m3.1-flash-free` and `step-5-preview` on Chat Completions, `claude-haiku-5-5` on Anthropic Messages. `gemini-4-argon-contributor` and the five unplaced catalog ids stay unresolved. The six entries the current table no longer places keep their hints with a recorded disposition, and a drift guard compares the wire map, the reviewed record and a dated catalog snapshot, failing closed on an unexplained delta. CodeGG consumption of M001 remains unblocked at immutable revision `9ac6a131`; CodeGG consumption of M002 is pinned to the M002 closure revision. `longcat-2.5-preview-free` stays withdrawn upstream and is not M002's to restore. |
| Routing selection | active | `plans/subsystems/routing-selection-roadmap.md` | M009 closed — health effect ownership and terminal-withdrawal producer retirement | Reopened on evidence at baseline `e6822d8f78`: M001–M003 remain closed. M004, M005, and M006 are closed through M007. M008 is closed through `plans/closure/routing-selection/008-status.md`. M009 is closed through `plans/closure/routing-selection/009-status.md`. No further milestone is registered in this subsystem. |
| Routing policy and capacity | active | [routing policy and capacity roadmap](subsystems/routing-policy-capacity-roadmap.md) | M001 closed through M004; M005 closed; M003 ready with an implementation plan; M002 blocked pending an implementation plan | New subsystem: the routing-selection roadmap's non-goals exclude fairness, capacity, priority, and pinning changes, so this policy workstream is separate. M001 landed the additive v69 policy store, exposure modes, per-model enable/disable, and metadata overrides with revert. An independent audit at baseline `69247df7` then found that separate-mode discovery reads the catalog pair order backwards, the compact and selector dispatch paths never capture the policy snapshot, the metadata page omits a stored input limit, and several work-package acceptance items were never tested. The M001 closure moved to `corrective pass required` and Milestone 4 corrected the pair order, the compact and selector capture, the metadata page, and restored the missing acceptance evidence; it is now closed through `plans/closure/routing-policy-capacity/004-status.md`. M002 and M003 have no outstanding technical dependency but still need an implementation plan. M005 is the corrective registered from the 2026-11-30 audit: one exposure vocabulary, one agent-projection id shape, and an unambiguous qualified-id round trip; it is closed through `plans/closure/routing-policy-capacity/005-status.md`. M003 is now planned and promoted to ready: per-provider, per-provider-model, and per-account concurrency caps with a bounded queue and a time-based overflow, registered as `plans/implementation/routing-policy-capacity/003-capacity-caps-and-overflow.md`. M002 stays blocked on an implementation plan, not on code. |
| Runtime efficiency | closed | `plans/subsystems/runtime-efficiency-roadmap.md` | M004 closed — behavior-identical request-path cost removal; policy revision probe declined | M001–M004 closed. No successor is registered. `eggpool users` can commit a policy revision while `serve` is running, so the per-request revision read stays. Persistence M007 remains rejected; production storage is unchanged. |
| Persistence | active | `plans/subsystems/persistence-roadmap.md` | M011 closed — post-M010 roadmap/documentation reconciliation | M009/M010 closures accepted. Documentation/tooling-only corrective; production remains WAL/NORMAL. No technical persistence successor is registered. |
| Deployment and packaging | active | `plans/subsystems/deployment-packaging-roadmap.md` | M008–M009 and M012 closed; M010 proposed, M011 blocked | Draft Eggpack/Eggup integration stages release-manifest parity before consumer migration; M011 requires an accepted dependency/ownership ADR and a safe async-restart rollback composition. M012 is closed: RUSTSEC-2026-0620 is resolved by the published `curve25519-dalek 5.1.0`, the exact `eggfetch-core` pin is aligned to `0.4.1` with its profile unchanged, and the stale pin documentation is corrected without an advisory ignore; upstream coordination is [eggfetch#35](https://github.com/eggstack/eggfetch/issues/35) with planning mirror [eggplan#1](https://github.com/eggstack/eggplan/issues/1). |
| Dashboard | closed | `plans/subsystems/dashboard-roadmap.md` | M014 closed — operator surface presentation and accessibility corrective | Reopened on evidence at baseline `e6822d8f78`: M001–M013 remain closed. M014 is closed; the paired browser disposition needs the frozen oracle worktree and a browser, and the stale on-prem browser reference artifact has to be regenerated on hardware. |
| On-prem user access | closed | `plans/subsystems/on-prem-user-access-roadmap.md` | M024 closed — browser session CSRF delivery and member account surface corrective | Reopened on evidence at baseline `d04ad6831c6e030b7f5fc8a56501fdfecab982bd`: M001–M023 remain closed. `plans/adrs/ADR-0004-browser-session-csrf-delivery-and-account-scoped-sign-in-throttling.md` was accepted on 2026-10-23, and M024 implements that decision; it is closed. The 2026-11-10 solo and small-team gaps are a new roadmap, not a reopening. |
| On-prem member access | closed | [on-prem member access roadmap](subsystems/on-prem-member-access-roadmap.md) | M001–M005 closed | ADR-0010 is accepted. Closure records are [001](closure/on-prem-member-access/001-status.md) through [005](closure/on-prem-member-access/005-status.md). No successor is registered. |
| On-prem concurrency performance | active | `plans/subsystems/on-prem-concurrency-performance-roadmap.md` | M002 closed — ordinary-server synthetic baseline recorded | M001's Pi/microSD solo tail attribution stays conditionally closed; M002 authorizes no WAL/SQLite topology change. |
| Operations CLI | active | `plans/subsystems/operations-cli-roadmap.md` | M003 closed — watchdog start-guard ownership correction | New subsystem roadmap opened at baseline `e6822d8f78` for `rust/src/operations/` and `rust/src/runtime.rs`, which no other roadmap claims as a primary owner. M001 is closed and M002 is closed through M003; no successor is registered in this subsystem. |
| Request admission and wire | active | `plans/subsystems/request-admission-wire-roadmap.md` | M010 closed — provider family identity and surface vocabulary disposition | ADR-0003 accepted; M001–M007 and M009 remain closed; M008 is closed. M010 is closed through `plans/closure/request-admission-wire/010-status.md`; adding a protocol or removing a configuration field still requires an ADR. |
| Planning governance | active | `plans/subsystems/planning-governance-roadmap.md` | M002 closed — review index, ownership, and census reconciliation | M001 closed; M002 closed with five census guards. The subsystem's ongoing obligation — that the review index and the agent workflow index stay aligned with the shipped runtime — is now enforced by guards rather than by review alone. No successor is registered. |
| Public deployment | closing | [public deployment roadmap](subsystems/public-deployment-roadmap.md) | M001–M007, M009, and M011–M034 closed; M010 conditionally closed on one operator-side billing run; M008 blocked on representative hardware | ADR-0013 is accepted and amends specification §1/§5/§6 with invariants 13–14; `local` stays default and unchanged, and both operator-public profiles now start when their own prerequisites hold - each refusing with the name of the missing configuration key otherwise, and `DeploymentProfileError::Unimplemented` no longer existing in the runtime. M003, M004, and M005 are now implemented and closed: durable commercial plan bundles, the upstream redistribution attestation and its selection predicate, and the public site surface with an operator branding snapshot. M006 is closed through `plans/closure/public-deployment/006-status.md`: standard SMTP over operator configuration with no ADR and no hardcoded provider, verification as an optional admin setting whose stored override is read per request, resend and self-service recovery over a bounded pending store with digest-only single-use tokens, a sessionless double-submit token, and a per-peer budget that denies at capacity. ADR-0014 is accepted, and M007 is closed through `plans/closure/public-deployment/007-status.md`, which implements that record as written. The operator-set per-token upstream cost, explicit free model paths, metered charging at the admission revision, and delivery pushed to an operator-configured endpoint are decided, and ADR-0014 adds the settlement record, the idempotency key, one-way reconciliation, and the unreachable rules. Each closure record states what its milestone does not claim. ADR-0015 is accepted and M009 is implemented and closed through `plans/closure/public-deployment/009-status.md`: an append-only posting ledger with a trigger-maintained balance cache, a profile-independent `[billing].allowance_accounting` switch, an admission split that refuses an unfunded request with `402` before any request row exists, a settlement debit that records a cost above the split as a durable shortfall instead of a negative bucket, period expiry, and audited grant and adjustment surfaces. M010's implementation is in place and unqualified: it stays blocked until a real operator-side run verifies checkout, the credit confirmation, and a top-up delivery, and its plan says so. M011, M012, and M013 are registered ready after an operator direction review: free models usable with no plan and no balance at an explicit zero price, member rate tiers on the authorization profile a plan already references, and an email invitation mechanism that corrects the invited profile's prerequisite from open registration to an intake path. The review also confirmed that TLS, ACME, WAF, and CDN responsibilities stay with the operator, so no milestone in this roadmap takes them on. ADR-0018 is accepted and M016 is implemented and closed through `plans/closure/public-deployment/016-status.md`: under an operator-public profile the instance root answers with the public site for a visitor who is not a signed-in operator and with the console for one who is, the gate is profile-aware and separate from the profile-blind public list, the apex is mounted exactly once, a member is a visitor there and is refused everywhere else, and a closed instance answers its anonymous root with the sign-in handoff exactly as before. ADR-0019 is accepted and M017 is implemented and closed through `plans/closure/public-deployment/017-status.md`: the public site gains a code-owned documentation section over a fixed six-topic vocabulary, the statistics page gains an hourly series over the same fixed 24-hour window rendered as a server-generated inline SVG chart with a summary sentence and a freshness line, the public stylesheet becomes token-driven, and public HTML carries its own content security policy that forbids script by default. No configuration leaf, migration, or stored state was added, the stored page vocabulary stays at eight slugs, and `local` mounts none of it. ADR-0020 is accepted and M018 is implemented and closed through `plans/closure/public-deployment/018-status.md`: the console theme system becomes a shared crate-level module, the public palette is projected from the console tokens that already carry each role and is checked against the page, surface, and alternate-surface contrast floors, a colour moves only when it would ship unreadable, the theme replaces the operating-system colour preference as the palette source, the chart keeps its categorical series palette while its axis, grid, and legend take the theme colours, an explicit operator branding colour stays authoritative and is readability-checked the same way, the console form-control rule carries zero specificity so a bare control still gets the theme, and the registration surface shares the themed control rules. No configuration leaf, migration, or stored state was added, `dashboard.theme` is the only switch, and `local` mounts none of it. ADR-0021 is accepted and M019 is implemented and closed through `plans/closure/public-deployment/019-status.md`: the public appearance becomes operator-stored state on the existing public site singleton — one additive migration (v80) gives it a theme column and one nullable colour column per palette role — with no configuration leaf and no second store, so the appearance and the copy are one override set, one audit row, and one revision; the stored theme name resolves through the same bundled catalogue the console uses and inherits the console's theme when it is absent, an unknown name is refused on write and normalised on read; and every stored colour is projected through the same readability derivation the theme's own colours go through, so a colour that would ship unreadable is moved and one that already clears its floor is rendered exactly as chosen. The public surface is rebuilt as a code-owned pixel design system — square corners, two-pixel borders, hard offset shadows, a stepped canvas grid, and server-drawn sprite rectangles — whose landing page carries a hero, a terminal panel, a technical ticker, the request-path pipeline, a transparency statement, and the documentation grid, with CSS-only stepped motion declared inside a reduced-motion guard so the static rendering is the default. The landing page reads no statistics: the fixed 24-hour window, the disclosure-safe projection, and the per-peer read budget are unchanged, and the transparency section states the boundary and links to the live figures. The stored page vocabulary stays at eight slugs, the documentation vocabulary at six code-owned topics, the public route set and its three gates are unchanged, no public page carries a script or a third-party asset, and `local` mounts none of it. ADR-0022 is accepted and M020 is implemented and closed through `plans/closure/public-deployment/020-status.md`: the public surface stops inheriting a palette designed for a dense console, an instance whose operator never edited the appearance renders a code-owned default palette of a graphite canvas, one neutral ink, one rule, and one accent, the stored theme gains a third state so `console` is an explicit choice and an unknown name normalises to the public default rather than to the console's theme, a theme-projected neutral is capped at 12% saturation while a stored colour is never capped, and the stylesheet is rebuilt around a type system split by role, three elevation tiers with the raised tier capped at four elements, a band rhythm, a single scrolling navigation row, a visible focus ring, a skip link, and 44px targets. No migration, no configuration leaf, and no second store were added; the stored page vocabulary stays at eight slugs, the documentation vocabulary at six code-owned topics, the public route set and its three gates are unchanged, no public page carries a script or a third-party asset, and `local` mounts none of it. ADR-0023 is accepted and M021 is implemented and closed through `plans/closure/public-deployment/021-status.md`: a plan is authored and priced at `/admin/plans` through the existing `CommercialPlanService` under its browser session fence, its validation, and its `plan.create`/`plan.update` audit rows, with the console's limit editor accepting exactly the CLI's `parse_limit_spec` grammar; the public pricing page publishes each listed plan's price, interval, and per-limit model scope, window, and request, token, concurrency, and spend caps, words a spend cap as a usage cap, and never selects or renders `policy_profile_id` or `enforcement`; and the same page publishes the active tariff revision's per-model input, output, cache-read, and cache-write prices per million tokens with the provider omitted, because routing is load-based, and with the highest component marked as an upper bound when providers within that revision disagree. Offers and prices are read per request, so an edit is live on the next request; no migration, configuration leaf, or second store was added; the stored page vocabulary stays at eight slugs, the documentation vocabulary at six code-owned topics, the public route set and its three gates are unchanged, and a `local` instance is behaviourally identical. ADR-0024 is accepted and M022 is implemented and closed through `plans/closure/public-deployment/022-status.md`: `/site/stats` publishes a week aggregated from `usage_rollups` — traffic, tokens, a defined cache read share, per-model share, and a daily series — beside the unchanged 24-hour request-backed quality strip that keeps the p50/p99 percentiles, each under its own heading, with no caller-controlled window, no seven-day percentile, no migration, and no configuration leaf. ADR-0025 is accepted and M023 is implemented and closed through `plans/closure/public-deployment/023-status.md`: one declared origin (`[registration].base_url`, never a reflected `Host`) supplies the canonical link, the social tags, the sitemap, and the documentation examples; `/site/robots.txt` and `/site/sitemap.xml` join the existing operator-public gate as exact literals while `local` serves neither; the sitemap is generated from the mounted page vocabulary; and the fallback icon stays same-origin so `img-src 'self'` is unchanged. No migration and no new configuration leaf. A later public-service readiness audit registered four `ready` plans without changing a closed milestone: an idle statistics window (M024), the unmetered member on an operator-public profile (M025), phone-width legibility of the public surface (M026), and startup truth for ingress and origin (M027). All four are now implemented and closed at baseline `4d7c41dc`: M024 renders an empty day window as numeric zero beside the rollup-backed week, M025 states the code-owned public member default tier in the console and in a secret-free startup notice, M026 measures zero block-level targets under 44px and zero document overflow on all twelve public routes at 320, 360, and 390, and M027 states the ingress and origin truth at startup with the operator documentation applied. ADR-0026 and ADR-0027 are accepted and M028 is implemented and closed through `plans/closure/public-deployment/028-status.md`: the public surface is rebuilt as a quiet, token-driven precision system that retires the ornamental pixel register and keeps the brand mark as its one pixel accent, and the operator gains a Markdown page store in its own table behind one additive migration, a bounded `/site/pages/{slug}` namespace, and a console editor whose preview renders through the public renderer. The stored page vocabulary stays at eight slugs, the documentation vocabulary at six code-owned topics, the public route set and its three gates are unchanged, no public page carries a script or a third-party asset, and `local` mounts none of it. ADR-0028 is accepted and M029 is implemented and closed through `plans/closure/public-deployment/029-status.md`: the public statistics page is explorable without a program — a native metric radio group over the four metrics the projection already publishes, a per-bucket tooltip, a table aligned with the chart's own axis, a per-model share bar, and a cross-highlight between the chart and the table — and the two fixed windows, their labels, the read budget, the cache, and the disclosure boundary are unchanged. M030 is implemented and closed through `plans/closure/public-deployment/030-status.md`: the cross-highlight's rule set covers every daily bucket the week projection can produce, so the newest day's column emphasises its own row again, and the aligned table's caption states that its rows and Total column cover the published series rather than the whole window. The bucket bound is derived from the week window constant rather than written down, the stated model bound is pinned to the series query's own limit, and an eight-bucket week was captured live with the newest column's hover measured against a neighbouring row and against the baseline rule set on the same instance. No migration, configuration leaf, stored state, route, query parameter, projection, or window changed. ADR-0029 is accepted and M031 and M032 are implemented and closed through `plans/closure/public-deployment/031-status.md` and `plans/closure/public-deployment/032-status.md`: the public statistics page publishes each model's own figures — its tokens and their share of the window, its cache-read and cache-write counters, its cache read share and its mean upstream latency — in a ranked leaderboard above the complete rows and beside a code-owned methodology block that defines every figure the page publishes, and each model carries the change in its token volume against the same seven-day window one period earlier, read from the same aggregate store over a parameter-free window bounded by the same busiest-model set, with no change published where the earlier period holds nothing to compare against. The counters were already inside ADR-0024 decision 2's allowlist, so no store, no migration, and no configuration leaf were added; the two published windows, the metric control, the read budget, the cache, and the disclosure boundary are unchanged, and the surface stays script-free. ADR-0030 is accepted and M033 is implemented and closed through `plans/closure/public-deployment/033-status.md`: the public statistics page publishes the trailing thirty days as a third fixed window beside the trailing week and the trailing day, read from the same aggregate store over a parameter-free span and grouped by model alone; one native radio group chooses which of the three windows is on screen, the stylesheet shows exactly the checked panel, the page still runs nothing, and no request can move a window's span; the week keeps the metric control over its four figures and the month publishes its own totals, its own daily chart with the aligned table beside it, and its per-model rows; the read budget, the cache, and the disclosure boundary are unchanged. M034 is implemented and closed through `plans/closure/public-deployment/034-status.md`: the methodology block still defines every published figure, but each definition is now one sentence at most, a tooling guard pins that rule so the copy cannot grow back into an essay, and the figures, the windows, the disclosure boundary, the read budget, the cache, and the script-free surface are unchanged. The reference guide's remaining facts — unique users, weekly retention, market share by provider or by model author, cost per session, a geographic breakdown, benchmark scores, and per-model or comparison pages — stay out, each with the condition it needs recorded in the public-deployment roadmap's deferred work. |

Evidence-based reopening at baseline `e6822d8f78` (2026-10-22): a repository
investigation found selection-path defects that decide the permissive outcome
on unknown or malformed input, a durable health subsystem that is implemented,
documented, and inert in production, a terminal detail sanitizer that bounds
length without removing secret material, transport input parsing that accepts
malformed values as valid, duplicated dashboard and CLI derivations that
disagree, a release version pinned as a literal in two workflows, and an
architecture review index that undercounts the CLI command tree and the
migration chain and omits the managed-user subsystem entirely. The Routing
Selection, Request Admission and Wire, Dashboard, Deployment and Packaging,
and Planning Governance roadmaps are reopened on that evidence; their closed
milestone records remain immutable. The Operations CLI roadmap is new, opened
for `rust/src/operations/` and `rust/src/runtime.rs`, which no other roadmap
claims as a primary owner. The canonical long-term documents are not touched.

`plans/adrs/ADR-0003-remote-compaction-capability-contract.md` is accepted. It
records the capability contract for the public `POST /v1/responses/compact`
endpoint, which is fully implemented, tested, and documented while no provider
surface advertises the capability, so a real request cannot reach a capable
upstream. Request Admission and Wire M008 implements that decision and is
closed; a compact request that finds no eligible provider surface now fails
with a typed capability outcome instead of an ordinary selection failure. A
bundled provider opt-in is explicitly not authorized by it.

`plans/implementation/dashboard/014-operator-surface-presentation-and-accessibility-corrective.md`
is Dashboard M014 and is closed. The dashboard stylesheet declared no custom
properties of its own, so every page shell that did not link the theme
stylesheet resolved no variable at all, and the theme stylesheet was linked
from the shared layout only. The administrative tables were emitted without
the class the table rules target. The status pills were painted with fixed
hexadecimal colours that bypassed the theme's own semantic tokens: measured
against the surface the pill text sits on, all fifty bundled themes failed
4.5:1, with a worst case of 1.42:1, and in thirteen themes every one of the
five pills failed. The chart loading path depended on Chart.js arriving within
a fixed window, and the chart surface and the refresh indicator were not
announced to a screen reader. All of that is corrected: the theme is delivered
on every shell, the table chrome is enforced by a shared opening tag, the pill
foregrounds are derived from the theme's own tokens and now clear 4.5:1 in all
fifty themes with a worst case of 4.53:1, the chart surface terminates in a
chart or an explicit failure, the accessibility surface is in place, and the
retired frontend is gone behind a guard that fails on reintroduction. The
asset manifest matches the working-tree bytes and the oracle divergence record
carries one reason per divergence. The paired browser disposition needs the
frozen oracle worktree and a browser and could not be executed here, and the
stale on-prem browser reference artifact has to be regenerated on hardware;
both are recorded against the subsystem. No published dashboard field name or
shape changed.

`plans/implementation/on-prem-user-access/024-browser-session-csrf-delivery-and-member-account-surface-corrective.md`
is On-prem user access M024 and is closed. The CSRF cookie was delivered on a
strictly narrower set of requests than the session cookie, so an operator who
reached an administrative page by a cross-site top-level navigation was
authenticated but could not act: the page rendered and every mutation was
refused. The server could not repair this for an already-signed-in browser,
because only the CSRF digest is persisted. The sign-in throttle bounded an
account-and-address pair rather than an account, and a successful sign-in did
not clear the counter. The sign-in, account, and member surfaces carried no
stylesheet, a member had no landing page and no way to reach the member
surface without knowing a URL, and the sign-in responses were cacheable. The
milestone changed auth semantics, so it required an architecture decision:
`plans/adrs/ADR-0004-browser-session-csrf-delivery-and-account-scoped-sign-in-throttling.md`,
which the project maintainers accepted on 2026-10-23. Two passages in the ADR's
`proposed` draft were corrected before acceptance because they contradicted the
ADR's own Decision: no throttle limit is raised (the account limit stays at 10
and the per-peer limit stays at 30), and a successful sign-in clears the
account's failure bucket only, because clearing the per-peer bucket would let
any valid account reset an address's cross-account failure budget. M024
implements that decision: the CSRF cookie is `SameSite=Lax` on both its set and
clear paths, the account bucket is keyed on the normalized username alone, one
document builder renders every sign-in and member surface, every sign-in
response is `no-store`, and a member lands on `/account/landing` that links
the member surface. The server-side origin check, the double-submit token
requirement, the transport gate, and the disjointness of the member and
administrator surfaces are unchanged, and no schema, configuration,
dependency, or published API changed. The account lockout stays a hard
refusal, so a correct password does not break an active lockout; that is the
intended behavior of an account-scoped limiter and is recorded in ADR-0004.

`plans/implementation/routing-selection/008-durable-health-state-repair-and-authentication-failure-durability.md`
is registered as Routing Selection M008 at baseline
`1929abf5a725cc7faac0f866622afa7af017694a`. The durable backoff table's
unique key treats a NULL `model_id` as distinct, which SQLite's unique index
does, so the table does not deduplicate account-scoped rows; the repository has
already met that hazard once, in migration 0054, which added the same partial
unique index to the quarantine table. The durable writer has refused a
`model_unavailable` row without a model identity since D005, but the reader
treats such a row as fatal rather than skipping it, and the fatal error reaches
the startup path: the hydration fails, the generation build fails, and
`rust/src/server/mod.rs` returns an error, so EggPool does not start. The rows
are reachable from the system's own history — the Python-era reader met them in
practice and skipped them explicitly. Migration 0051 states that such rows are
hydrated as `migration_legacy` provenance, but that provenance is never
constructed anywhere and the promise is not implementable as written, because
the legacy row carries no model identity to attribute. Separately, the
`authentication_failed` durable row has a validator branch, a hydrator, a
credential-change rehash path, and a cleanup, but no writer: the reason's
policy has no timed backoff, so the live path disables the account in memory
only and the suppression is lost on a restart. The milestone changes what
durable state means across a restart and changes auth semantics, so it required
the acceptance of
`plans/adrs/ADR-0005-durable-health-state-repair-and-authentication-failure-durability.md`
and nothing else. The maintainers accepted that ADR on 2026-10-25, with two
passages in the proposed draft corrected before acceptance because they
contradicted the record's own Decision.

Routing Selection M008 is closed at implementation `b66373f2`. The hydration
now skips and counts a legacy `model_unavailable` row with no model identity
instead of failing the batch, so a database written by a predecessor release no
longer prevents EggPool from starting, and the skip is reported with a count
and the reason vocabulary only. The v64 migration collapses the duplicate rows
the NULL-distinct table constraint admitted and adds the partial unique index
over the NULL scope, the same pattern migration 0054 applied to the quarantine
table. The live failure path now writes the deadline-less
`authentication_failed` row, so a rejected credential stays suppressed across a
restart and is released by a credential rotation, while every other reason
keeps its early return. Its closure record is
`plans/closure/routing-selection/008-status.md`.

`plans/implementation/routing-selection/009-health-effect-ownership-and-terminal-withdrawal.md`
is registered as Routing Selection M009 at baseline
`1929abf5a725cc7faac0f866622afa7af017694a`. The health subsystem carries a
parallel `HealthEffectApplier` that has never had a production caller: the
repository history contains exactly one commit that mentions it, the one that
introduced it. It diverges from the live path in ways the test suite pins — it
disables jitter where the live path enables it, so its test asserts a backoff
duration of 500.0 seconds where the live policy produces 462.5, and it writes
the account's escalation rung into a model durable row, which is the defect
M007 corrected in the production path only. The authoritative terminal model
withdrawal has the mirror problem: its consumer half is complete and its
producer does not exist. `ProviderModelPresence::AbsentAuthoritative` is never
constructed anywhere, so the terminal effect is never selected, so the in-memory
terminal set is never populated and its three eligibility checks never fire;
the only implementation of the durable terminal writer is inside the dead
applier. The Python-era runtime had a producer for it and the Rust runtime does
not. The durable terminal state itself was a deliberate exclusion, recorded in
the closed M005 record because the synchronous success path could never lift a
durable terminal row. The milestone removes three types from the library
crate's public surface and changes a capability boundary, so it required the
acceptance of
`plans/adrs/ADR-0006-authoritative-terminal-model-withdrawal-ownership.md` and
on M008 closed, because both milestones edit `rust/src/health/` and
`rust/src/routing/router.rs`. The maintainers accepted that ADR on 2026-10-25,
with three passages in the proposed draft corrected before acceptance because
they contradicted the record's own Decision or understated its consequence:
the two Decision bullets that read as contradictory now name the removed set
and the retained enforcement as the two different mechanisms they are, the
Compatibility section now lists the complete published-surface change rather
than three names, and the Negative consequences now name the capability the
milestone retires. M009 is therefore blocked only on M008 closed.

Routing Selection M009 is ready. M008 closed at implementation `b66373f2`,
which discharges its only remaining blocker.

Routing Selection M009 is closed at implementation `2304d6ca`. The repository
now contains one effect-application path and it is the live one: the parallel
`HealthEffectApplier`, which had no production caller, disabled jitter where the
live path enables it, and wrote the account's escalation rung into a model
durable row, is deleted with its three public re-exports. The unreachable
authoritative-absence producer, the health manager's in-memory terminal set,
and the terminal-withdrawal branch they fed are removed. The durable terminal
vocabulary is retained, annotated as producer-less, and still parsed and still
enforced by the routing eligibility gate, so an existing `terminal_withdrawn`
row keeps gating its model exactly as before. Its closure record is
`plans/closure/routing-selection/009-status.md`. No further milestone is
registered in this subsystem.

`plans/implementation/deployment-packaging/008-ci-dependency-lock-discipline.md`
is registered as Deployment and Packaging M008 at baseline
`1929abf5a725cc7faac0f866622afa7af017694a`. The four CI gates that install
the Python environment use `uv sync --frozen`, which installs the versions the
lockfile records without checking that the lockfile still satisfies the
project metadata. Measured against uv 0.11.16 in an isolated project, a
deliberately drifted lockfile exits 0 under that flag, and the first `uv run`
that follows then re-resolves, rewrites `uv.lock` in the working tree, and
still exits 0 — so the job qualifies a resolution the repository never
committed, and no step reports the substitution. The same drifted tree exits 1
under `uv sync --locked` with a message naming the lockfile and the remedy.
The milestone changes the gate, not the lockfile, so it selects no dependency
and reaches no ADR threshold. The originally flagged line,
`tests/tooling/test_release_docs.py:29`, does not survive measurement as an
outlier: the repository has eighty `uv run` invocations across the workflows,
the scripts, and the tests, and none of them carries a lock flag, so the
flagged line follows the uniform convention. The milestone replaces that
subprocess with the interpreter the test suite already runs under, matching the
existing `tests/tooling/test_installer.py` precedent, and adds a guard that
keeps the workflows on the flag that detects drift. The committed `uv.lock`
and `pyproject.toml` are unchanged, and the release workflow's `--no-project`
isolation is unaffected.

Deployment and Packaging M008 is closed at implementation `901d5182`. The four
gates now use `uv sync --locked`, the release-docs guard test runs the
validator under the test suite's own interpreter, and a guard derived from the
workflows' own `run:` steps holds every project-environment install to
`--locked` while leaving the release workflow's `--no-project` isolation alone.
The guard was shown failing on a deliberate revert of one gate. Its closure
record is `plans/closure/deployment-packaging/008-status.md`.

## Dependency-ready implementation plans

| Subsystem | Milestone | Status | Implementation plan | Dependencies / handoff note |
|---|---|---|---|---|
| Public deployment | M003 — plans as durable commercial policy bundles | implemented | [M003](implementation/public-deployment/003-plans-as-durable-policy-bundles.md) | Closed through `plans/closure/public-deployment/003-status.md`: one additive migration (v71) and a materialization transaction; no charging. |
| Public deployment | M004 — upstream redistribution attestation and profile eligibility | implemented | [M004](implementation/public-deployment/004-upstream-redistribution-attestation-and-profile-eligibility.md) | Closed through `plans/closure/public-deployment/004-status.md`: config-only, no migration; the selection predicate is tested as pure code because operator-public profiles still fail closed. |
| Public deployment | M005 — public site surface and operator customization | implemented | [M005](implementation/public-deployment/005-public-site-surface-and-operator-customization.md) | Closed through `plans/closure/public-deployment/005-status.md`: the new `[public_site]` section, a `/site` route group gated at mount time, and nine restart-required reload rows. |
| Public deployment | M006 — self-service registration with verification | implemented | [M006](implementation/public-deployment/006-self-service-registration-with-verification.md) | Closed through `plans/closure/public-deployment/006-status.md`: `[email]` and `[registration]` sections with 13 restart-required rows, migrations v72–v73, digest-only single-use tokens, resend and self-service recovery, the sessionless double-submit token, and the `public-invited` prerequisite set. |
| Public deployment | M007 — billing metering and settlement boundary | implemented | [M007](implementation/public-deployment/007-billing-metering-and-settlement-boundary.md) | Closed through `plans/closure/public-deployment/007-status.md`: five restart-required `[billing]` rows, migration v74, the admission tariff snapshot, the settlement and delivery writes inside the finalization transaction, the generation-leased delivery task, and the tariff/retry/export surfaces. |
| Public deployment | M009 — prepaid allowance ledger and admission debit | implemented | [M009](implementation/public-deployment/009-prepaid-allowance-ledger-and-admission-debit.md) | Closed through `plans/closure/public-deployment/009-status.md`: one append-only migration (v75), one restart-required `[billing]` accounting leaf, the admission split with a `402` refusal proven at the publication transaction, finalization postings with a durable shortfall, period expiry, reconciliation that never repairs, and the grant/adjustment surfaces. No payment processor is involved. |
| Security hardening | M001 — provider request credential-header exclusion | ready | [M001](implementation/security-hardening/001-provider-request-credential-header-exclusion.md) | No dependencies; two header filters plus an observed-upstream test. |
| Security hardening | M002 — security configuration truthfulness | ready | [M002](implementation/security-hardening/002-security-configuration-truthfulness.md) | No dependencies; keeps serde compatibility and reload classification unchanged. |
| Security hardening | M003 — authentication event audit | ready | [M003](implementation/security-hardening/003-authentication-event-audit.md) | No hard dependencies; soft on M004 for the denial vocabulary; one additive migration. |
| Security hardening | M004 — personal credential scope enforcement | ready | [M004](implementation/security-hardening/004-personal-credential-scope-enforcement.md) | Interface on the persisted scope vocabulary; soft on M003; stop for an ADR if review treats it as auth semantics. |
| Security hardening | M005 — CI workflow pinning and least privilege | ready | [M005](implementation/security-hardening/005-ci-workflow-pinning-and-least-privilege.md) | No dependencies; four uncovered workflows plus a text-based guard. |
| Security hardening | M007 — service-unit and HTTP response hardening | ready | [M007](implementation/security-hardening/007-service-unit-and-http-response-hardening.md) | No dependencies; needs a disposable systemd host for closure evidence. |
| Security hardening | M009 — credential memory hygiene | ready | [M009](implementation/security-hardening/009-credential-memory-hygiene.md) | Interface on the already-resolved `zeroize`; deliberately partial scope. |
| Public deployment | M011 — free-model admission and explicit zero pricing | implemented | [M011](implementation/public-deployment/011-free-model-admission.md) | Closed through `plans/closure/public-deployment/011-status.md`: zero member-ledger hold when the admitted price is explicitly zero, a typed `409 model_not_priced` refusal under accounting, three distinct tariff states in the admin surface and in the `eggpool tariff export` listing; no migration and no new price field. |
| Public deployment | M012 — member rate tiers | implemented | [M012](implementation/public-deployment/012-member-rate-tiers.md) | Closed through `plans/closure/public-deployment/012-status.md`: migration v77 adds three nullable bounded profile ceilings; one immutable policy snapshot serves early admission and publication and fails closed when it cannot be read; profile concurrency, requests-per-minute, and requested-tokens-per-second ceilings are enforced at publication and refuse before provider submission. |
| Public deployment | M013 — invitation provisioning | implemented | [M013](implementation/public-deployment/013-invitation-provisioning.md) | Closed through `plans/closure/public-deployment/013-status.md`: one additive migration (v81); one new `/site` path behind the existing CSRF cookie and per-peer throttle; the reserved audit actor stays owned by one module; no CLI command. |
| Public deployment | M014 — funding-source rate tiers and member spend order | implemented | [M014](implementation/public-deployment/014-funding-source-rate-tiers.md) | Closed through `plans/closure/public-deployment/014-status.md`: the funding-source rate tier follows the money the admission split actually moved, so a mixed-source admission shares one concurrency pool and enforces the tier of the bucket that funded it; the member-directed spend order selects the bucket; the accepted ADR-0016 §6 pre-body prediction residual is recorded. |
| Public deployment | M015 — console-editable public site and public stats | implemented | [M015](implementation/public-deployment/015-console-editable-public-site-and-public-stats.md) | Closed through `closure/public-deployment/015-status.md`. ADR-0017 is accepted and implemented as written: one additive migration (v79), the fixed eight-page vocabulary stored as overrides with no new configuration leaf, a separate cached public stats projection that is off by default, an additive default-hidden plan listing flag, the signup pages on the public shell, and a CSRF-checked, administrator-fenced, audited console editor. |
| Public deployment | M016 — the public front door of an operator-public instance | implemented | [M016](implementation/public-deployment/016-public-front-door-for-operator-public-instances.md) | Closed through `closure/public-deployment/016-status.md`. ADR-0018 is accepted and implemented as written: a profile-aware front-door gate in the authentication middleware, a front-door handler that serves the public landing page to a visitor and the dashboard overview to a signed-in operator session, an apex mounted exactly once on mutually exclusive branches, a member treated as a visitor at the apex, a rejected session served the public page, and no configuration leaf, migration, or second public URL. |
| Public deployment | M017 — the public information experience | implemented | [M017](implementation/public-deployment/017-public-information-experience.md) | Closed through `closure/public-deployment/017-status.md`. ADR-0019 is accepted and implemented as written: a code-owned documentation section over a fixed six-topic vocabulary, seven exact public paths, an hourly series over the same fixed 24-hour window rendered as a server-generated inline SVG chart with a summary and a freshness line, a token-driven public stylesheet, a public content security policy that forbids script by default, and no configuration leaf, migration, stored state, or caller-selected period. |
| Public deployment | M018 — the public surface adopts the console theme | implemented | [M018](implementation/public-deployment/018-public-surface-adopts-the-console-theme.md) | Closed through `closure/public-deployment/018-status.md`. ADR-0020 is accepted and implemented as written: the console theme system as a shared crate-level module, a contrast-checked public palette projected from the console tokens, the theme replacing the operating-system colour preference, a themed registration surface, and no configuration leaf, migration, or stored state. |
| Public deployment | M019 — the operator-settable public appearance and the developer-grade public site | implemented | [M019](implementation/public-deployment/019-operator-settable-public-appearance-and-developer-grade-public-site.md) | Closed through `closure/public-deployment/019-status.md`. ADR-0021 is accepted and implemented as written: the public appearance as operator-stored state on the existing public site singleton through one additive migration (v80), a stored theme name resolved through the console's own catalogue, every stored colour projected through the same readability derivation the theme's colours go through, a code-owned pixel design system with CSS-only stepped motion inside a reduced-motion guard, a landing page rebuilt as a hero, terminal, ticker, request-path pipeline, transparency section, and documentation grid, and no configuration leaf, no second store, and no widened disclosure. |
| Public deployment | M020 — the code-owned public palette, type system, and reading rhythm | implemented | [M020](implementation/public-deployment/020-public-surface-default-palette-type-system-and-reading-rhythm.md) | Closed through `closure/public-deployment/020-status.md`. ADR-0022 is accepted and implemented as written: a code-owned public default palette with three stored theme states (empty, `console`, and a bundled name, with an unknown name normalising to the default), a 12% saturation cap on theme-projected neutrals that never touches a stored colour, a type system split by role, three elevation tiers with the raised tier capped at four elements, a band rhythm, a one-row scrolling navigation, a visible focus ring, a skip link, and 44px targets; no migration, no configuration leaf, no second store, no public route, and no widened disclosure. |
| Public deployment | M021 — console plan authoring and a pricing page built from real prices | implemented | [M021](implementation/public-deployment/021-console-plan-authoring-and-public-pricing.md) | Hard dependencies M003, M005, and M015 are closed and ADR-0023 is accepted; M007 and M009 are soft. One console authoring surface over the existing service, a provider-free offer projection, a provider-free rate projection from the highest tariff revision with an upper-bound marker, and no migration, configuration leaf, or second store. |
| Public deployment | M022 — a rollup-backed week and a request-backed day on the public statistics page | implemented | [M022](implementation/public-deployment/022-rollup-week-and-request-day-on-the-public-statistics-page.md) | Closed through `closure/public-deployment/022-status.md`. ADR-0024 is accepted and implemented as written: two labelled windows from two stores — the week aggregated from `usage_rollups` over every key dimension except the model, the day unchanged on `requests` so the median and 99th-percentile time to first token survive — with a per-model share, a defined cache read share, a daily chart from the one generalized renderer, no caller-controlled parameter, and no migration, configuration leaf, or new route. |
| Public deployment | M023 — discovery metadata, discovery artefacts, and an instance-aware public surface | implemented | [M023](implementation/public-deployment/023-discovery-metadata-and-instance-aware-surface.md) | Closed through `closure/public-deployment/023-status.md`. ADR-0025 is accepted and implemented as written: every public page states a meta description, a canonical link and the Open Graph and Twitter tags appear only when the operator declared an origin, `/site/robots.txt` and `/site/sitemap.xml` join the operator-public gate as exact literals, the sitemap is generated from the mounted vocabulary and served only with an origin, documentation examples substitute the declared origin for a `{origin}` token, and the fallback icon is same-origin under the unchanged `img-src 'self'`; no migration and no new configuration leaf. |
| Public deployment | M024 — public statistics when the window is empty | implemented | [M024](implementation/public-deployment/024-public-statistics-when-the-window-is-empty.md) | Closed through `plans/closure/public-deployment/024-status.md`: the day-totals `CROSS JOIN` now coalesces the two empty-window TTFT percentiles to numeric zero, so `/site/stats` no longer reports itself unavailable on an idle or freshly installed instance while a genuine read failure still renders the unavailable note; the regression tests pin both, and a live capture on an instance with an empty day window and a populated seven-day rollup rendered p50 and p99 as 0 with no unavailable note and no read-failed warning. No migration, route, parameter, cache, or read-budget change. | ADR-0017 and ADR-0024 are accepted and unchanged. Fixes the day-totals `CROSS JOIN`, which returns NULL percentiles when the trailing 24-hour window is empty, so `/site/stats` reported itself unavailable on any idle or freshly installed instance; the query answers with numbers on an empty window while a genuine read failure still renders the unavailable note, and the regression tests pin both. No migration, route, parameter, cache, or read-budget change. |
| Public deployment | M025 — metering a member on an operator-public instance | implemented | [M025](implementation/public-deployment/025-metering-a-member-on-an-operator-public-instance.md) | Closed through `plans/closure/public-deployment/025-status.md`: one code-owned default tier - two concurrent requests, thirty requests per minute, twenty thousand tokens per second - applies only when the whole resolved tier is empty, for non-administrators on an operator-public profile, resolved once for all three limiters and stated in the console and in a secret-free startup notice whose three numeric fields were captured live. An explicit operator tier is enforced exactly as configured; `local` and administrators are unchanged; no migration, column, configuration leaf, or durable state. | ADR-0016 is accepted and its ceiling sets and funding-source spend order are unchanged. Closes the unmetered member on an operator-public profile: registration creates a member with no profile and no budget rule, an empty tier inherits no ceiling, and a hard budget needs an explicit `enforcement = hard`, so request, token, and concurrency ceilings were all absent. One code-owned default tier - two concurrent requests, thirty requests per minute, twenty thousand tokens per second - applies only when the whole resolved tier is empty, for non-administrators, resolved once for all three limiters and stated in the console and at startup. An explicit operator tier is enforced exactly as configured; `local` and administrators are unchanged; no migration, column, configuration leaf, or durable state. |
| Public deployment | M026 — mobile legibility of the public surface | implemented | [M026](implementation/public-deployment/026-mobile-legibility-of-the-public-surface.md) | Closed through `plans/closure/public-deployment/026-status.md`: a documentation facts-table variant so an API path is not broken mid-token, chart labels of at least 9px at every width, a continuation cue on the one-row navigation, and 44px block-level targets at phone widths, with one corrected cookie sentence in `docs/deployment.md`. The re-measurement reported zero block-level targets under 44px and zero document overflow on all twelve routes at 320, 360, and 390, and the desktop composition is unchanged. No script, third-party asset, content security policy, route, or vocabulary change. | ADR-0019, ADR-0021, and ADR-0022 are accepted and unchanged. Keeps M020's one-row scrolling navigation, skip link, and 44px rule and makes them true at 320-430px: a documentation facts-table variant so an API path is not broken mid-token, chart labels at least 9px at every width, a continuation cue on the one-row navigation, 44px block-level targets, and one corrected cookie sentence in `docs/deployment.md`. No script, third-party asset, content security policy, route, or vocabulary change; desktop composition is unchanged. |
| Public deployment | M027 — operator-public startup truth for ingress and origin | implemented | [M027](implementation/public-deployment/027-operator-public-startup-truth-for-ingress-and-origin.md) | Closed through `plans/closure/public-deployment/027-status.md`: a secret-free startup warning and the matching `check-config` line for a non-loopback operator-public listener with no declared proxy, and the origin prerequisite `public-paid` lacked, so a paid profile without `[registration].base_url` refuses with the key named instead of silently publishing no canonical link, no social tags, and no sitemap. The deployment, firewall, upgrading, and changelog deltas are applied. No listener, certificate, proxy, route, or configuration leaf; the inert access-log leaves stay Security Hardening M002's scope. | ADR-0013 keeps TLS termination and ingress operator-owned and ADR-0025 keeps one declared origin. Adds a secret-free startup warning and the matching `check-config` line for a non-loopback operator-public listener with no declared proxy, and the origin prerequisite `public-paid` lacked, so a paid profile without `[registration].base_url` refuses with the key named instead of silently publishing no canonical link, no social tags, and no sitemap. No listener, certificate, proxy, route, or configuration leaf; the inert access-log leaves stay Security Hardening M002's scope. |
| Public deployment | M028 — the precision public surface and operator-authored Markdown pages | implemented | [M028](implementation/public-deployment/028-precision-public-surface-and-operator-markdown-pages.md) | Closed through `plans/closure/public-deployment/028-status.md`: the precision design system replaces the ornamental pixel register with a token-driven system that keeps the brand mark as its one pixel accent; the operator Markdown pages live in their own `public_site_markdown_pages` table behind one additive migration (v82), a closed code-owned Markdown subset, a bounded `/site/pages/{slug}` namespace, and a console editor whose preview renders through the public renderer. The tooling guards that encoded the superseded register were revised against ADR-0026 rather than ignored; the fixed page vocabulary, the code-owned documentation section, the three public gates, and the one declared origin are unchanged; no configuration leaf is added. | ADR-0026 and ADR-0027 are accepted and implemented as written. ADR-0026 supersedes ADR-0021 decision 4 and ADR-0022 decisions 5 and 6; ADR-0027 supersedes ADR-0017 decision 2 and refines ADR-0019 decision 8 for the one operator namespace. |
| Public deployment | M029 — an interactive public statistics page without script | implemented | [M029](implementation/public-deployment/029-interactive-public-statistics-without-script.md) | Closed through `plans/closure/public-deployment/029-status.md`: the public statistics page is explorable without a program — a native radio group over the four metrics the projection already publishes switches the metric view, every bucket of the chart reveals its own figures on a pointer or a keyboard focus, a table aligned with the chart's own axis carries every published figure as text, the week's leaderboard carries a share bar per model, and a cross-highlight links the chart and the table. The two fixed windows, their labels, their sources, the read budget, the cache, and the disclosure boundary are unchanged, and no migration, configuration leaf, stored state, route, or query parameter was added. | ADR-0028 is accepted and implemented as written. It refines ADR-0024 decisions 4 and 8 — a control that changes which published metric is on screen is not a caller-controlled window, a granularity, or a bound — and refines ADR-0026 decision 7, which keeps the surface script-free while it becomes interactive. |
| Public deployment | M030 — corrective pass on the public statistics interaction | implemented | [M030](implementation/public-deployment/030-corrective-public-statistics-interaction.md) | Closed through `plans/closure/public-deployment/030-status.md`: the chart-to-table cross-highlight covers every daily bucket the week projection can produce, so the newest day's column emphasises its own row again; the aligned table's caption states that its rows and Total column cover the published series' busiest twenty-five models rather than the whole window; the bucket bound is derived from the week window constant, the stated model bound is pinned to the series query's own limit, and an eight-bucket week was captured live with the newest column's hover measured against a neighbouring row and against the baseline rule set on the same instance. The two fixed windows, their labels, the read budget, the cache, and the disclosure boundary are unchanged. | ADR-0028 stands unamended; the corrective pass closes two of M029's exit conditions under its decisions 4 and 7 rather than deciding anything new. |
| Public deployment | M031 — each model's own figures, a leaderboard, and a methodology | implemented | [M031](implementation/public-deployment/031-per-model-figures-a-leaderboard-and-a-methodology.md) | Closed through `plans/closure/public-deployment/031-status.md`: each published model carries its tokens, its share of the window's tokens, its cache-read and cache-write counters, its cache read share and its mean upstream latency; a ranked leaderboard repeats those figures above the complete rows; and a code-owned methodology block defines every figure the page publishes. The counters were already inside ADR-0024 decision 2's allowlist, so no store, no migration, and no window changed. |
| Public deployment | M032 — a fixed preceding period and the change against it | implemented | [M032](implementation/public-deployment/032-a-fixed-preceding-period-and-the-change-against-it.md) | Closed through `plans/closure/public-deployment/032-status.md`: each published model carries the change in its token volume against the same seven-day window one period earlier, read from the same aggregate store over a parameter-free window bounded by the same model set, with no change published where the earlier period holds nothing to compare against. The two published windows stay in force. |
| Public deployment | M033 — the trailing thirty-day window | implemented | [M033](implementation/public-deployment/033-the-trailing-thirty-day-window.md) | Closed through `plans/closure/public-deployment/033-status.md`: the trailing thirty days is published as a third fixed window, read from the same aggregate store over a parameter-free span and grouped by model alone; one native radio group chooses which of the three windows is on screen and the stylesheet shows exactly the checked panel; the week keeps the metric control over its four figures and the month publishes its own totals, its own daily chart with the aligned table beside it, and its per-model rows; the three windows stay fixed, and no request can move a window's span. |
| Public deployment | M034 — the methodology in one sentence each | implemented | [M034](implementation/public-deployment/034-the-methodology-in-one-sentence-each.md) | Closed through `plans/closure/public-deployment/034-status.md`: the methodology block still defines every published figure, but each definition is one sentence at most; a tooling guard reads the definitions out of the source and fails against a two-sentence definition, so the copy cannot grow back into an essay; the figures, the windows, the disclosure boundary, the read budget, the cache, and the script-free surface are unchanged. |
| Routing policy and capacity | M003 — concurrency caps, bounded queue, and time-based overflow | ready | [003](implementation/routing-policy-capacity/003-capacity-caps-and-overflow.md) | Hard dependency M001 is closed through M004; soft on M002; one additive migration; operational closure dependency on loopback hot-path evidence. |

Public deployment M001 and M002 closure audit: searched the public-deployment
roadmap, its implementation plans, and the ready, active, and blocked registry
tables. M002's closure satisfies M003's only hard dependency and M001's closure
satisfies the hard dependency of M004, M005, and M008. At audit time nothing
was promoted, because M003, M004, and M005 had no implementation plan
registered. They are now planned and promoted: implementation plans 003, 004,
and 005 are registered in the ready table above, the roadmap's milestone table
records rows 3, 4, and 5 as `ready` with their plan links, and plans 004 and
005 each state what they do **not** claim while `public-invited` and
`public-paid` still fail closed with `Unimplemented`. M006 keeps a hard dependency on
M005 plus its email-delivery ADR, M007 keeps a hard dependency on M003 plus its
billing-provider ADR, and M008 keeps its operational hardware dependency. (Both
ADR expectations were resolved later: M006 needs no ADR because delivery is
standard SMTP over operator configuration, and M007's boundary is ADR-0014;
the current-state rows above carry those decisions.) The
blocked table loses M003, M004, and M005, whose only registered blockers were M002
and M001 and which are therefore no longer blocked. M006 and M008 keep their
operational blockers and drop their satisfied hard dependency on M001.
Public deployment intake and tier correction (2026-11-14, baseline `941b5403504701fa3b8b6fefe12fbd184d3d92cb`): an operator direction review confirmed that free models must be usable with no plan and no prepaid balance under the member's own rate limit, that member rate ceilings must be settable per member class while upstream capacity is capped per provider and optionally per provider and model, that an email invitation mechanism is required, and that TLS, ACME, WAF, and CDN responsibilities stay with the operator. The review resolved nothing that needs a new ADR, and no runtime, schema, or configuration behavior changed in this pass. Searched the public-deployment and routing-policy-capacity roadmaps, their implementation plans, and the ready, active, and blocked tables. Three public-deployment plans are registered ready: M011 free-model admission with an explicit zero price, M012 member rate tiers on the authorization profile a plan already references, and M013 invitation provisioning with the invited-profile prerequisite corrected from open registration to an intake path. Routing policy and capacity M003 is promoted from blocked because its only hard dependency M001 is closed through M004; it keeps an operational closure dependency on loopback hot-path evidence. The blocked table loses M003 and gains nothing. Routing policy and capacity M002 stays blocked on an implementation plan, not on code. The public-deployment roadmap's milestone table gains rows 11 to 13, its dependency graph gains the edges those plans consume, and two stale operator facts were corrected there because a current-state section that contradicts a closed milestone misleads an implementing agent.

Deployment and packaging M012 closure audit (2026-11-30, baseline `b2560b21` plus the uncommitted change set): searched the deployment-packaging roadmap, its implementation plans, and the ready, active, and blocked registry tables. M012 has no registered successor, and M011 stays blocked on M010 and an accepted dependency/ownership ADR rather than on M012. Nothing is promoted.

Application boundary and retrieval closure audit (2026-11-10, baseline `e049025274a397d7799c3ae21ed106947c2a1572`, uncommitted): searched the application-boundary and retrieval roadmaps, their implementation plans, and the ready, active, and blocked registry tables. M001, M002, M003, and R002 are closed. M004 is conditionally closed with disposition `not measured` and authorizes no optimization. No registered successor exists in either subsystem. Nothing else was blocked on these milestones, so nothing is promoted. Tool-integration M003 and M004 stay conditionally closed as historical records; their open evidence conditions stay vacated. The blocked table stays empty of R001.

Runtime efficiency M004 closure audit: searched the runtime-efficiency roadmap,
`plans/implementation/runtime-efficiency/`, and the ready, active, and blocked
registry tables. M004 has no registered successor and no other plan was blocked
on it. Nothing is promoted. The persistence checkpoint tail stays owned by the
persistence roadmap.

Routing, exposure, and provider-family audit (2026-11-30, baseline `3ac4f8b8`): an audit of how requests reach upstream providers and how those routes are exposed to users found a configuration exposure key that is validated and reload-classified but read by nothing, an agent-configuration projection that chooses its id shape from `collapse_models` while `/v1/models` chooses it from the v69 exposure singleton, a final-slash qualifier that can reinterpret a model whose last segment matches a provider id, a `providers.<id>.kind` field that no branch reads, and two Gemini surfaces in the closed wire vocabulary that the `protocols` vocabulary cannot reach. Routing Policy and Capacity M005 and Request Admission and Wire M010 were registered ready for the first three and the last two respectively, and both are now closed through `plans/closure/routing-policy-capacity/005-status.md` and `plans/closure/request-admission-wire/010-status.md`. M010's Gemini rejection work package was refuted at implementation time: the bundled `gemini-native` profile declares both surfaces, so configuration keeps accepting them and the plan records the revised document-and-pin disposition.

Upstream verification the same day: [eggfetch#35 comment 7294022117](https://github.com/eggstack/eggfetch/issues/35#issuecomment-7294022117) reports that `eggfetch-core` 0.4.1 is source-identical to 0.4.0, which an independent unpack-and-diff of both published crates confirmed for `src/` and `examples/` with a version-only `Cargo.toml` delta and two fixture-only test changes. `eggpass-auth` 0.1.2, published the same day, requires `eggfetch-core ^0.4.1` with the unchanged `native-http1` + `tls-rustls` profile and reports no source or API change, so it unifies with EggPool's exact `=0.4.1` pin. No dependency change is registered: EggPool has no `eggpass` dependency, Provider OAuth M001–M003 stay blocked on ADR-0012, and the `eggpass-auth 0.1.1` citations in those plans are stale facts to correct when that work resumes. `eggpass` 0.1.4 adds an `eggpass eggpool` reverse tunnel and an `epagent1` ticket; EggPool has no ticket parser and nothing under `rust/src` references it, so this is recorded as a cross-product question rather than an EggPool defect.

Deployment profiles and authorized upstream resale (2026-12-01): the product
direction is to grow an optional, production-ready public-facing deployment
from this codebase while keeping local/on-prem canonical and default. That
direction contradicted the specification non-goals, which several other
planning records restate, so it could not be expressed as implementation plans.
[ADR-0013](adrs/ADR-0013-deployment-profiles-and-authorized-upstream-redistribution.md)
is accepted and amends `plans/000-long-term-specification.md` §1, §5, and §6 and
adds invariants 13–14 (profile separation and fail-closed exposure; billable
usage is settlement evidence). It also aligns
`plans/001-terminology-and-domain-model.md` (instance, deployment profile,
upstream redistribution approval, plan, billable usage record) and
`plans/002-long-term-roadmap.md` (Phase 5 non-goals plus a new Phase 6). The
amendment records that public access requires upstream accounts whose terms
explicitly permit redistribution with operator approval; that `local` must not
require exposure, tenancy, registration, IAM/SSO, or billing; that EggPool never
acts as merchant of record, stores payment instruments, or bills from advisory
estimates; and that profile selection does not relax the §5 evidence gate. The
CLI self-description was reworded from a named subscription product to
provider-neutral authorized account aggregation; the bundled `opencode-go`
provider identity, its profile asset, and its contract tests are unchanged. No
subsystem roadmap, implementation plan, schema change, or migration is
registered against Phase 6 yet, and no closed milestone or accepted ADR is
reopened or changed.

Prepaid balance and plan allowance (2026-12-02): the product direction is that
an account may hold a prepaid balance and a plan allowance, that usage debits
the plan first and the prepaid balance second unless the account disables
overflow, and that payments happen only in round dollar amounts - a recurring
plan and an occasional top-up - rather than per request.
[ADR-0015](adrs/ADR-0015-prepaid-balance-plan-allowance-and-operator-payment-boundary.md)
is accepted and records that the balance is EggPool's own double-entry ledger
(integer microdollars, a plan-allowance bucket and a prepaid bucket, postings
idempotent by source), that the plan/prepaid split is snapshotted at admission
so the overflow toggle cannot race a request, that a plan grant is the
admin-set dollar quota (expressible as a multiple of the plan price) and is
treated as a discount rather than as money, and that the payment processor's
credential stays with the operator's billing service. Four remaining defaults -
no rollover, a mid-cycle change deferred to the next period, a non-negative
prepaid floor, and no retry after a failed off-session charge - are recorded as
assumptions that a later ADR may revise. EggPool holds no instrument, no cardholder datum,
and no processor credential; the boundary is a signed checkout redirect, an
authenticated idempotent credit-grant endpoint, and a bounded outbound top-up
request. ADR-0014 is not superseded: the settlement record and its delivery
contract are unchanged and remain `public-paid` only. Two implementation plans are now registered: M009 (the ledger, the admission
split, and the debit) is ready, and M010 (the payment boundary) is blocked on
it. Its decision 2's fixed spend order is superseded by ADR-0016, accepted on
2026-12-03; every other decision of that record stands and ADR-0015 remains
accepted. No closed milestone is reopened.

Member-directed spend order (2026-12-02): the operator direction is that prepaid
balance carries its own, usually higher, rate ceiling, and that a member may
invert the default plan-first order to buy that ceiling for a short burst, after
a warning and with an optional duration.
[ADR-0016](adrs/ADR-0016-member-directed-spend-order-and-funding-source-rate-tiers.md)
is accepted: the spend order becomes a member preference with three states
snapshotted at admission, prepaid-first carries an absolute expiry evaluated
lazily, the rate ceilings follow the funding source while model authorization
does not, the member must acknowledge the price consequence, and the existing
overflow boolean becomes the legacy expression of the two older states. It
supersedes exactly ADR-0015 decision 2's fixed order and leaves the rest of that
record in force, so ADR-0015 stays accepted and is not marked superseded.
Implementation plan M014 is registered blocked on M012, the only remaining hard
dependency, and M012 points at it for the funding-source selection. No closed
milestone is reopened.

Console-editable public site and public stats (2026-12-03): the operator direction is that an operator running a public instance edits the site from the console rather than from a configuration file, that anonymous visitors may see aggregate totals plus per-model names and latency but never a provider or an account name, and that the editable surface stays a fixed page set with bounded fields rather than a CMS.
[ADR-0017](adrs/ADR-0017-console-editable-public-site-and-public-stats-disclosure.md)
is accepted: public site content becomes a stored override that wins over the
configured baseline with no new configuration leaf, the page vocabulary is fixed
and every field bounded plain text, public stats are a separate purpose-built
projection that selects no provider, account, cost, byte, error-text, or
request-identity column and is cached, rate-limited, and off by default, a plan
is publicly listed only through an additive default-hidden flag with an
operator-supplied currency label, the signup pages adopt the public shell with
every registration gate unchanged, and every console write is CSRF-checked,
administrator-fenced, audited, and redirecting. It supersedes nothing: M005's
nine restart-required leaves and its profile gate stay in force, and the
roadmap's CMS non-goal is held rather than lifted. Implementation plan M015 is
registered ready on M003, M005, and M006. No closed milestone is reopened.

Public deployment planning (2026-12-01, baseline `3ac4f8b8` plus the
uncommitted M005/M010 change set): a research pass over the profile, window,
plan, exposure, and scale surfaces registered the
[public deployment roadmap](subsystems/public-deployment-roadmap.md) with eight
milestones. Two are dependency-ready and planned: M001 introduces the
`[deployment]` profile selector with fail-closed prerequisites and ships no
public capability, and M002 extends durable downstream budget rules to a
session-anchored five-hour period and a stable weekly reset. M003–M008 stay
blocked on those closes, and M006/M007 additionally need accepted ADRs for
email delivery and the billing settlement boundary. Recorded current-state
findings that shape the plans: `[limits].{five_hour,weekly,monthly}_microdollars`
is validated and read by nothing; `QuotaPolicy.capacity_*` is never assigned
from configuration; `policy_profiles.quota_policy_id` is unread; the
`user_budget_rules`/`user_budget_usage` window vocabulary is CHECK-constrained
to `day|month` across six tables; `[dashboard].themes_dir` is deprecated and all
dashboard assets are compiled in; and the only measured envelope covers at most
16 concurrent streams. Nothing was implemented and no runtime, schema, or
configuration behavior changed.

## Active implementation plans

| Subsystem | Milestone | Status | Implementation plan | Handoff note |
|---|---|---|---|---|

None.

Public deployment M028 activation and closure (2026-12-06, baseline `6198e55c`): an operator direction review asked for the public face of the instance to be substantially improved in style, usability and appearance, to feel premium and targeted at developers, to be optimised for mobile viewing, and to gain the ability for the administrator to add arbitrary pages in Markdown with a simple editor. The direction named the pixel register as the obstacle and chose a precision-modern direction that keeps the brand mark as its one pixel accent, which ADR-0026 records and which supersedes ADR-0021 decision 4 and ADR-0022 decisions 5 and 6. ADR-0027 records the operator-page capability: a separate store, a closed code-owned Markdown subset, a bounded `/site/pages/{slug}` namespace, and a console editor with a server-rendered preview. It supersedes ADR-0017 decision 2 and refines ADR-0019 decision 8 for the one operator namespace. Both records are accepted, so M028 is registered active with no dependency and no outstanding decision. The tooling guards that encoded the superseded pixel geometry are revised against ADR-0026 rather than ignored, and the guards that encode the fixed page vocabulary and the code-owned documentation section are revised against ADR-0027. The public-deployment roadmap's milestone table gains row 28. No other registered plan declares M028 as a dependency, so no other milestone changed status, and no closed milestone is reopened. The milestone has since closed: the precision design system, the operator Markdown page store, the bounded `/site/pages/{slug}` namespace, and the console editor with its server-rendered preview are implemented and verified against the acceptance criteria, and the closure record is `plans/closure/public-deployment/028-status.md` with the disposition `closed`. The plan status is `implemented`, the roadmap row 28 reads `closed`, and the active implementation-plan table is empty again. The implementation-plan amendment recorded in that closure's section 9a changed no acceptance criterion and no invariant.

Public deployment M029 activation (2026-12-06, baseline `9c59ca5e`): an operator direction review asked for the way statistics are displayed on the public-facing site to become interactive, naming `https://opencode.ai/data` as a guide. That reference surface is a client-side application, and the public surface cannot be one: its content security policy is `default-src 'none'` and ADR-0026 keeps it script-free. ADR-0028 records the interaction model that answers the direction without a program: a native radio group over the four metrics the existing projection already publishes, per-bucket chart tooltips, a table aligned with the chart's own axis, per-model share bars, and a cross-highlight between the chart and the table, all of it markup and a stylesheet. It refines ADR-0024 decisions 4 and 8 - a control that changes which published metric is on screen is not a caller-controlled window, a granularity, or a bound - and it refines ADR-0026 decision 7, which keeps the surface script-free while it becomes interactive. The record is accepted, so M029 is registered active with no dependency and no outstanding decision. The public-deployment roadmap's milestone table gains row 29. No other registered plan declares M029 as a dependency, so no other milestone changed status, and no closed milestone is reopened. The guards that encode the two fixed windows, the disclosure boundary, and the script vector are kept, and a new guard encodes the script-free interaction. The milestone has since closed: the metric control, the per-bucket tooltip, the chart-aligned table, the per-model share bars, and the cross-highlight are implemented and verified against the acceptance criteria, and the closure record is `plans/closure/public-deployment/029-status.md` with the disposition `closed`. The evidence pass found and fixed one real defect in the interaction before the closure was written: the cross-highlight's selector named a class no element carried, so the table-column and legend directions matched nothing while the guards still passed; the segment markup now carries the shared class and the regression is pinned twice. The plan status is `implemented`, the roadmap row 29 reads `closed`, and the active implementation-plan table is empty again.

Public deployment M030 corrective registration (2026-12-07, baseline `0bd84932`): an independent review of the closed M029 milestone found two defects in the interaction that milestone certified, and both survived every test, guard, and capture it ran. The chart-to-table cross-highlight's rule set stops at bucket index 6, while the week projection groups `bucket_start` by UTC date over a 168-hour window and therefore yields up to eight daily buckets, so the newest day's column highlights no row: the markup emits `site-chart-col-7` and `site-aligned-row-7`, and only the stylesheet is short. The chart-aligned table's Total column sums the published series, whose `top_models` CTE is `LIMIT 25`, while the week's own figures sum every rollup, so above twenty-five models the two cannot reconcile. The M029 fixture seeded a single aggregate row and its capture data spanned seven dates, so the seven-row rule set matched exactly; the guard compares class names rather than index coverage, and nothing compared the Total column with the window totals. M030 is registered ready as the corrective pass over M029 with no dependency and no outstanding decision: ADR-0028 stands unamended, and completing the rule set and stating the table's coverage close two of M029's exit conditions under its decisions 4 and 7. The public-deployment roadmap's milestone table gains row 30. No other registered plan declares M030 as a dependency, so no other milestone changed status, no closed milestone is reopened, and M029's closure keeps the disposition it was written with. The milestone has since closed: the cross-highlight's rule set covers every daily bucket the week projection can produce, the aligned table's caption states the model coverage its rows and Total column carry, and an eight-bucket week was captured live with the newest column's hover measured against a neighbouring row and against the baseline rule set on the same instance. The closure record is `plans/closure/public-deployment/030-status.md` with the disposition `closed`. The plan status is `implemented`, the roadmap row 30 reads `closed`, and the milestone table holds M030 with the status `implemented`.

Public deployment M031 and M032 registration (2026-12-07, baseline `545de6c1`): an operator direction review asked for the public statistics page to grow toward the reference guide at `https://opencode.ai/data`, and a review of that guide's five captured sections produced a gap map — the facts EggPool's stores already hold are publishable now, and the facts they do not hold are not. ADR-0029 records the decision that follows: each model's own figures and a fixed preceding period are published, the trailing thirty-day window is deferred to a later milestone, and unique users, weekly retention, market share by provider or by model author, cost per session, a geographic breakdown, benchmark scores, and per-model or comparison pages stay out, each because it needs a store the instance does not keep, a boundary the record may not move, or an external supply. M031 is registered as the published figures, the leaderboard, and the methodology block, and M032 as the fixed preceding period and the change against it; neither has a dependency beyond the closed public-site and statistics milestones, and both land in one change set. The public-deployment roadmap's milestone table gains rows 31, 32, and 33, and the reference captures live at `/Users/davidbowman/projects/references/eggui` for the next agent's visual inspection. No other registered plan declares M031, M032, or M033 as a dependency, so no other milestone changed status, and no closed milestone is reopened. Both milestones have since closed: each model's own figures, the ranked leaderboard, the methodology block, and the change against the fixed preceding period are implemented and verified against the acceptance criteria. The closure records are `plans/closure/public-deployment/031-status.md` and `plans/closure/public-deployment/032-status.md` with the disposition `closed`. The plan statuses are `implemented`, the roadmap rows 31 and 32 read `closed`, and the milestone table holds M031 and M032 with the status `implemented` and M033 with the status `ready`.

Public deployment M033 implementation and closure (2026-12-07, baseline `6dcbbb86`): ADR-0030 is accepted, takes the trailing thirty-day window ADR-0029 decision 6 deferred, and qualifies ADR-0024 decisions 1, 4 and 8 and ADR-0028 decisions 2, 3 and 7 so that one native radio group may choose between three fixed windows. The milestone is implemented and closed: the third window, the control over the windows, and the cross-highlight's derived bucket bound landed, the served markup was captured live against an instance seeded with a five-bucket month, a two-bucket week, and an empty day, and the reference captures live at `/Users/davidbowman/projects/references/eggui` for the next agent's visual inspection. The closure record is `plans/closure/public-deployment/033-status.md` with the disposition `closed`. The plan status is `implemented`, the roadmap row 33 reads `closed`, and the milestone table holds M033 with the status `implemented`.

Public deployment M034 implementation and closure (2026-12-08, baseline `4399fcd3`): the public statistics page's methodology block defined every published figure, but three of its ten definitions ran to two or three sentences, and the caveat each of them carried repeated what the freshness line and the Updates row already said. M034 is registered as the polish milestone that shortens every definition to one sentence at most and adds the tooling guard that keeps it that way; ADR-0029 decision 4 is the contract it keeps, so no new decision is outstanding and no figure, window, disclosure boundary, read budget, or cache moves. The public-deployment roadmap's milestone table gains row 34. No other registered plan declares M034 as a dependency, so no other milestone changed status, and no closed milestone is reopened. The milestone has since closed: the definitions are one sentence each, the guard fails against a two-sentence definition, and the served markup was captured live against a rebuilt instance. The closure record is `plans/closure/public-deployment/034-status.md` with the disposition `closed`. The plan status is `implemented`, the roadmap row 34 reads `closed`, and the milestone table holds M034 with the status `implemented`.

Public deployment deferred-condition research (2026-12-08, baseline `4399fcd3`): the reference guide's remaining facts, which the public-deployment roadmap's milestone 32 records as deferred work with the condition each needs, were researched against the repository's own stores and migrations, and the condition each one carries was corrected where the research showed the stated reason to be wrong. The request log does carry a member dimension - the request insert binds `requests.user_id` for member-attributed traffic - while the aggregate store does not, so unique users and weekly retention are a disclosure and aggregate question rather than a missing member key; `usage_rollups` still keys on `provider_id`, so market share by provider is a disclosure decision rather than a new store; `models` holds a provider and advisory source metadata but no author, so market share by model author needs a curated or catalogued mapping; the budget stores already keep cost per member and window, so cost per session needs a session definition and a decision to publish cost; the `requests.client_ip` column has no writer, so a geographic breakdown needs an ingress change, a geolocation source, and a disclosure decision; the model-info sources carry benchmark scores with `openrouter` on by default and `artificial_analysis` and `huggingface` off; and a per-model page is a routing question the exact-literal public path list decides. No milestone changed status, no accepted decision moved, and no closed milestone was reopened; the correction amends the roadmap's deferred-work text and nothing else.

Unblock audit (on-prem member access, 2026-11-10): M001–M005 are closed by their own records. ADR-0010 stays accepted. Searched the member-access roadmap, its implementation plans, and the ready, active, and blocked tables. No successor is registered. Nothing else was waiting on this roadmap, so nothing is promoted. On-prem user access M001–M024 stay closed.

## Blocked work

| Subsystem | Milestone | Blocker |
|---|---|---|
| Public deployment | M008 — public-profile scale qualification | Operational: representative hardware. The current measured envelope covers at most 16 concurrent streams at 341 req/s on a 16-vCPU host. Packages A, B, C, and E are implemented, and the closure record at `plans/closure/public-deployment/008-status.md` is `blocked`: package D was not run because its runner is Linux-only and this host is macOS. The plan stays planned and blocked through `plans/implementation/public-deployment/008-public-profile-scale-qualification.md`. |
| Security hardening | M006 — release artifact signature authority | Hard: an accepted ADR for the signature mechanism, key custody, rotation, and installer behavior. Operational: signing-key provisioning in the release environment. |
| Security hardening | M008 — russh advisory resolution | Hard: an Eggress release permitting `russh >=0.65`, or an accepted ADR for vendoring a patched `0.62.x` or for removing the default `ssh` feature. No advisory exception is an acceptable path. |
| Deployment and packaging | M011 — Eggup staged standalone update | Hard: M010's manifest mapping, an accepted ADR selecting the exact Eggup API/dependencies and ownership boundary, and proof that rollback evidence can span EggPool's async restart without blocking the current-thread runtime. |
| Provider OAuth | M001 — OAuth credential lifecycle and dispatch integration | Hard: accepted ADR-0012 must specify account/owner eligibility, provider scope, secret custody/backup, refresh coordination, and post-401 behavior; until then OAuth remains excluded. |
| Provider OAuth | M002 — Headless device-code login | Hard: M001 closed and the exact provider/device-code profile explicitly approved by ADR-0012. |
| Provider OAuth | M003 — Desktop loopback browser login | Hard: M001 closed and the exact provider/authorization-code profile explicitly approved by ADR-0012. |
| Routing policy and capacity | M002 — per-model ranks and active windows | Hard: no outstanding dependency — M001 is closed through Milestone 4, so the store, snapshot, and admin surface it consumes are correct. Blocked on an implementation plan, not on code. |

Unblock audit (application boundary, 2026-11-10, baseline `e049025274a397d7799c3ae21ed106947c2a1572`): ADR-0009 supersedes ADR-0007's gateway and hosted-execution decisions. Retrieval R001 is no longer a blocked handoff; R002 is the successor and is documentation only. Tool-integration M003 and M004 stay conditionally closed as historical records, and their open evidence conditions are vacated rather than promoted into new tool-integration work. Nothing else on the blocked table was waiting on R001. M004's missing shared host is an allowed `not measured` closure, not a registry block. The same-day closure audit above records M001–M003 and R002 closed and M004 conditionally closed. Nothing further is promoted.

Unblock audit (on-prem user access reopening after M012 closure, baseline
`3c7def1e`): M001–M013 closure records remain immutable; no
historical milestone was reopened. M014 is closed after Rustls
0.23.46 passed exact-SHA hosted cargo-deny, CI, and installer jobs.
M015 is closed on `d8fd9c2a`; its independent review findings were
fixed, re-reviewed, and covered by local default/no-default suites and
exact-SHA hosted CI, installer and dependency-audit jobs. Registry audit
found M016 is the only registered successor blocked on M015, so M016 is
promoted to ready. M016 still needs final merge-readiness reconciliation.
Independent
on-prem concurrency performance M001 is ready as nonblocking
diagnostic research: the Pi 5/MMC G3 tail-latency failure is
documented, not waived or treated as a release-blocking
throughput commitment. No unrelated ready/active milestone
is promoted or blocked by this registration.

Explicit user direction opens Shared Provider Profile Contract M001 at baseline `b73eea6bc4ecdb6ce6b8974769b7821cf5e7e036`. The milestone extracts the existing secret-free provider endpoint/wire/auth/discovery/verification metadata into a sibling-consumable sans-I/O crate, keeps all account/credential/routing/runtime ownership in EggPool, and adds reviewed non-fixed OpenCode Go model-wire hints. CodeGG is an operational downstream only and must consume an immutable closure revision; no sibling repository is treated as first-party provider authority.

Shared Provider Profile Contract M002 closure audit: searched the registered Shared Provider Profile Contract plans, the subsystem dependency graph, and the ready/active/blocked registry tables. M002 was the only registered successor in this subsystem and is now closed, so no plan in this subsystem is promoted and the blocked-work table has no entry for it. Nothing else in the registry depends on M002: the Persistence M011 plan, the only other ready plan, is unrelated. The Shared Provider Profile Contract roadmap reaches its stated completion definition and is marked closed. CodeGG consumption of M001 remains unblocked at immutable revision `9ac6a131`; CodeGG consumption of M002 is pinned to the M002 closure revision. `longcat-2.5-preview-free` remains withdrawn upstream and is not EggPool's to restore, so no corrective plan is registered for it.

Persistence M008 closure audit: searched the registered Persistence plans and dependency tables; no future plan depends on M008 and the blocked-work table has no Persistence entry. Nothing was unblocked or promoted. A production storage split or further journal experiment requires a separately approved bounded plan.

Persistence M010 closure audit: searched `plans/implementation/persistence/`, the persistence roadmap dependency graph, and the ready/active/blocked registry tables. No M011 or other registered Persistence successor exists, no plan depends on M010, and the blocked-work table remains empty. Nothing is promoted; no other Persistence plan is eligible. A future split investigation requires an explicit finite history-retention and prolonged analytics-outage admission contract before new work is registered.


Historical M007 blocker assessment at baseline `7e241ad` (`plans/closure/persistence/007-status.md`) predates the scope revision that allowed implementation and local qualification. The implementation disposition is in `plans/closure/persistence/007-implementation-status.md`; current Pi 5/MMC physical closure is `plans/closure/persistence/007-pi5-qualification.md` (rejected; production unchanged).

## Recently closed

| Subsystem / plan | Disposition | Evidence |
|---|---|---|
| Public deployment M011 — free-model admission and explicit zero pricing | closed — an explicit complete free tariff stays distinct from an absent tariff through admission, settlement, the admin surface, and a machine-readable `eggpool tariff export` listing; an unpriced path returns a typed `409 model_not_priced` instead of becoming free; no migration and no new price field | `plans/closure/public-deployment/011-status.md`; committed as `e1f06dfb` |
| Public deployment M012 — member rate tiers | closed — migration v77 adds three nullable bounded profile ceilings; one immutable policy snapshot serves early admission and publication and fails closed when it cannot be read; the ceilings are enforced at publication and refuse before provider submission; a corrective pass replaced a fail-open limiter context with a typed refusal | `plans/closure/public-deployment/012-status.md`; committed as `abbc3966` and `e1f06dfb` |
| Public deployment M013 — invitation provisioning | closed — one additive migration (v81) and one new `/site` path behind the existing CSRF cookie and per-peer throttle; an invitation stores a selector and a digest, never a raw token; the reserved audit actor stays owned by one module; no CLI command | `plans/closure/public-deployment/013-status.md`; committed as `e1f06dfb` |
| Public deployment M014 — funding-source rate tiers and member spend order | closed — the funding-source rate tier follows the money the admission split actually moved, so a mixed-source admission shares one concurrency pool and enforces the tier of the bucket that funded it; the member-directed spend order selects the bucket; the accepted ADR-0016 section 6 pre-body prediction residual is recorded | `plans/closure/public-deployment/014-status.md`; committed as `abbc3966` and `e1f06dfb` |
| Public deployment M024 — public statistics when the window is empty | closed — the day-totals query coalesces the two empty-window TTFT percentiles to numeric zero so `/site/stats` no longer reports itself unavailable on an idle instance, while a genuine read failure still renders the unavailable note; a live capture on an empty day window with a populated seven-day rollup rendered p50 and p99 as 0 with no read-failed warning | `plans/closure/public-deployment/024-status.md`; committed as `e1f06dfb` |
| Public deployment M025 — metering a member on an operator-public instance | closed — one code-owned default tier of two concurrent requests, thirty requests per minute, and twenty thousand tokens per second applies only when the whole resolved tier is empty, for non-administrators on an operator-public profile, resolved once for all three limiters and stated in the console and in a secret-free startup notice whose three numeric fields were captured live; an explicit operator tier is enforced exactly as configured | `plans/closure/public-deployment/025-status.md`; committed as `e1f06dfb` |
| Public deployment M026 — mobile legibility of the public surface | closed — a documentation facts-table variant so an API path is not broken mid-token, chart labels of at least 9px at every width, a continuation cue on the one-row navigation, and 44px block-level targets at phone widths; the re-measurement reported zero block-level targets under 44px and zero document overflow on all twelve routes at 320, 360, and 390, with the desktop composition unchanged | `plans/closure/public-deployment/026-status.md`; committed as `e1f06dfb` |
| Public deployment M027 — operator-public startup truth for ingress and origin | closed — a secret-free startup warning and the matching `check-config` line for a non-loopback operator-public listener with no declared proxy, and the origin prerequisite `public-paid` lacked, so a paid profile without `[registration].base_url` refuses with the key named; the deployment, firewall, upgrading, and changelog deltas are applied | `plans/closure/public-deployment/027-status.md`; committed as `e1f06dfb` |
| Public deployment M028 — the precision public surface and operator-authored Markdown pages | closed — a token-driven precision design system replaces the ornamental pixel register while the brand mark survives as the one pixel accent; the operator gains a Markdown page store in its own table behind one additive migration (v82), a closed code-owned Markdown subset, a bounded `/site/pages/{slug}` namespace, and a console editor whose preview renders through the same parser and renderer as the public page; the guards that encoded the superseded register were revised against ADR-0026 rather than ignored, and the fixed page vocabulary, the code-owned documentation section, the three public gates, and the one declared origin are unchanged | `plans/closure/public-deployment/028-status.md`; committed as `983b327a` |
| Public deployment M029 — an interactive public statistics page without script | closed — the public statistics page is explorable without a program: a native radio group switches the metric over the four figures the projection already publishes, every bucket of the chart reveals its own figures on a pointer or a keyboard focus, a table aligned with the chart's own axis carries every published figure as text, the leaderboard carries a share bar per model, and a cross-highlight links the chart and the table; the two fixed windows, the read budget, the cache, and the disclosure boundary are unchanged, and the evidence pass found and fixed the cross-highlight's inert selector before the closure was written | `plans/closure/public-deployment/029-status.md`; committed as `1976f5b4` |
| Public deployment M030 — corrective pass on the public statistics interaction | closed — the chart-to-table cross-highlight covers every daily bucket the week projection can produce, so the newest day's column emphasises its own row again, and the aligned table's caption states that its rows and Total column cover the published series' busiest twenty-five models rather than the whole window; the bucket bound is derived from the week window constant, the stated model bound is pinned to the series query's own limit, and an eight-bucket week was captured live with the newest column's hover measured against a neighbouring row and against the baseline rule set on the same instance; the two fixed windows, their labels, the read budget, the cache, and the disclosure boundary are unchanged | `plans/closure/public-deployment/030-status.md`; uncommitted change set at baseline `0bd84932` |
| Public deployment M031 — each model's own figures, a leaderboard, and a methodology | closed — each published model carries its own token total and share, its cache-read and cache-write counters, its cache read share and its mean upstream latency, taken from counters the aggregate store already held and ADR-0024 already allowed; a ranked leaderboard repeats those figures above the complete rows and a code-owned methodology block defines every figure the page publishes; the cache read share keeps its definition and is never called a hit rate; the two fixed windows, the metric control, the read budget, the cache and the disclosure boundary are unchanged | `plans/closure/public-deployment/031-status.md`; committed as `496f6488` |
| Public deployment M032 — a fixed preceding period and the change against it | closed — each published model carries the change in its token volume against the same seven-day window one period earlier, read from the same aggregate store over a parameter-free window bounded by the same busiest-model set, with the sign carrying the direction and no change published where the earlier period holds nothing to compare against; the two published windows stay in force and no third window is published | `plans/closure/public-deployment/032-status.md`; committed as `496f6488` |
| Public deployment M033 — the trailing thirty-day window | closed — the trailing thirty days is published as a third fixed window, read from the same aggregate store over a parameter-free span and grouped by model alone; one native radio group chooses which of the three windows is on screen, the stylesheet shows exactly the checked panel, and the page still runs nothing; the week keeps the metric control over its four figures, the month publishes its own totals, its own daily chart with the aligned table beside it, and its per-model rows, and the cross-highlight covers every bucket the month can produce; the three windows stay fixed, the read budget and the cache are unchanged, and the disclosure boundary is unchanged | `plans/closure/public-deployment/033-status.md`; committed as `526ab959` |
| Public deployment M034 — the methodology in one sentence each | closed — every definition in the public statistics page's methodology block is one sentence at most; the block still defines the same ten published figures and still publishes no figure of its own; a tooling guard reads the definitions out of the source and fails against a two-sentence definition, so the copy cannot grow back into an essay; the figures, the windows, the disclosure boundary, the read budget, the cache, and the script-free surface are unchanged | `plans/closure/public-deployment/034-status.md`; the implementing commit is named in the follow-up commit that records it |
| Public deployment M010 — operator payment boundary and auto top-up | conditionally closed — the signed checkout, the authenticated credit confirmation, the consent record, the auto top-up preference, and the top-up delivery all exist and the delivery path runs against a loopback double in the suite; the closure found and fixed a real defect in which the plan-grant handling dropped the confirmation's rail amount before the idempotency lookup; a real operator-side run must still verify checkout acceptance and expiry, the credit confirmation with its replay and conflict legs, and a consented top-up delivery | `plans/closure/public-deployment/010-status.md`; committed as `c7d67ba7` and `eaf27e94` |
| Public deployment M003 — plans as durable commercial policy bundles | closed — durable `commercial_plans`, `commercial_plan_limits`, and `user_plan_assignments`, a plan-sourced rule that intersects with an ad-hoc rule so a plan can only tighten, one transactional materialization with an audited version, and a displaced profile restored on clear; no charge is produced from a plan | `plans/closure/public-deployment/003-status.md`; uncommitted change set at baseline `3ac4f8b8` |
| Public deployment M004 — upstream redistribution attestation and profile eligibility | closed — a per-account `redistribution_approved` attestation that defaults closed and is inert under `local`, an operator-public profile that refuses an unattested configuration with an actionable message, and a selection predicate that excludes an unattested account with `redistribution_unattested` without hiding it from health, quota, or the dashboard | `plans/closure/public-deployment/004-status.md`; uncommitted change set at baseline `3ac4f8b8` |
| Public deployment M005 — public site surface and operator customization | closed — a `[public_site]` section with nine restart-required leaves, a branding snapshot carried by the published generation, a `/site` route group gated at mount time and again before the access-state read, and operator assets bounded by a bare-name rule, an allowlisted media type, a 512 KiB cap, and `nosniff` plus `default-src 'none'` | `plans/closure/public-deployment/005-status.md`; uncommitted change set at baseline `3ac4f8b8` |
| Public deployment M006 — self-service registration with verification and abuse control | closed — `[email]` and `[registration]` sections with 13 restart-required rows, migrations v72–v73, a bounded pending store with selector-plus-digest single-use tokens, resend and self-service recovery that reproduces the administrator reset's revocation effects, a sessionless double-submit token, and a per-peer budget that denies at capacity; `local` mounts none of it | `plans/closure/public-deployment/006-status.md`; implementation `5c652075` and `94694088` |
| Public deployment M007 — billing metering and settlement boundary | closed — five restart-required `[billing]` rows, migration v74, an operator-set copy-forward tariff with explicit free paths, the admission snapshot and the settlement write inside the request's own finalization transaction, a generation-leased delivery task under a stable idempotency key with bounded retry, and the tariff/retry/export operator surfaces; a charge derives only from an immutable record | `plans/closure/public-deployment/007-status.md`; implementation `5c652075` |
| Public deployment M002 — downstream limit windows (session, week, month) | closed — `day`/`five_hour`/`week`/`month` on both scopes through migration v70, a stored per-user session start and a phase-preserving weekly reset, periods created only by an admitted request, retry reuse, a fail-closed NULL projection, and all four values on the CLI and both admin forms | `plans/closure/public-deployment/002-status.md`; uncommitted change set at baseline `3ac4f8b8` |
| Public deployment M001 — deployment profile selection and fail-closed prerequisites | closed — additive `[deployment].profile` with `local` as the unchanged default, `public-invited` and `public-paid` recognised but refused as unimplemented at load and at generation publication, restart-required classification, and `check-config` reporting the resolved profile; no public capability ships | `plans/closure/public-deployment/001-status.md`; uncommitted change set at baseline `3ac4f8b8` |
| Routing policy and capacity M005 — exposure, model identity, and projection vocabulary correction | closed — one live exposure vocabulary with the admin form routed through `ExposureMode::parse`, the agent projection taking its id shape from the effective exposure mode, an exact catalog id winning over a `model/provider` qualifier, and both documented as guarded facts | `plans/closure/routing-policy-capacity/005-status.md`; uncommitted change set at baseline `3ac4f8b8` |
| Request admission and wire M010 — provider family identity and surface vocabulary disposition | closed — `providers.<id>.kind` documented reserved and guarded against a behavioral reader, the Gemini surfaces kept declarable because the bundled `gemini-native` profile ships them, and the rejection work package refuted and reverted with the plan revised | `plans/closure/request-admission-wire/010-status.md`; uncommitted change set at baseline `3ac4f8b8` |
| Routing policy and capacity M004 — M001 policy enforcement and discovery projection correction | closed — separate mode lists one `model/provider` id per enabled pair, a disabled pair is refused on chat, streaming, compact, embeddings, and the selector dispatch, an unreadable store fails all of them closed with a typed 503, and the metadata page shows every stored field beside its effective upstream value and source | `plans/closure/routing-policy-capacity/004-status.md`; corrective change set at baseline `69247df7` |
| Routing policy and capacity M001 — policy store, exposure modes, and per-model controls | closed through M004 — v69 store, revision snapshot, enablement gate, discovery modes, and audited admin surface; the audit findings at `69247df7` were corrected in Milestone 4 | `plans/closure/routing-policy-capacity/001-status.md`; `plans/closure/routing-policy-capacity/004-status.md`; implementation `7f961dc1` |
| On-prem member access M001 — solo sign-in and onboarding credential | closed — a fresh onboard writes no server key; a managed browser GET redirects to `/login`; `/v1` and `/api` stay JSON 401; a legacy database still receives a missing server key | `plans/closure/on-prem-member-access/001-status.md`; implementation `0767576c` |
| On-prem member access M002 — usage windows and member limits | closed — current day and current month stay separate totals; remaining is ceiling minus settled minus holds in that window; members receive instance ceilings and not instance usage | `plans/closure/on-prem-member-access/002-status.md`; implementation `0767576c` |
| On-prem member access M003 — member navigation and admin roster | closed — member shells link only member destinations; the users roster shows assignment, overrides, USD, and credential labels without secrets; administrative routes stay off the member allow list | `plans/closure/on-prem-member-access/003-status.md`; implementation `0767576c` |
| On-prem member access M004 — personal upstream custody and routing | closed — v66 bindings store no secret; the secret is in the config-adjacent `.env`; routing admits a bound account only for its owner; a failed publish restores the files and deletes the binding; ADR-0010 accepted | `plans/closure/on-prem-member-access/004-status.md`; implementation `0767576c` |
| On-prem member access M005 — personal upstream browser grant | closed — default deny hides the secret field; a granted member adds an OpenCode Go account in the browser; deny leaves the binding; a personal API token is refused | `plans/closure/on-prem-member-access/005-status.md`; implementation `0767576c` |
| Application boundary M001 — withdraw MCP gateway and hosted execution | closed — routes unmounted, true execution switches fail closed, tool scopes and tool CLI commands removed, v65 tables kept, default and no-default serial suites pass | `plans/closure/application-boundary/001-status.md` |
| Application boundary M002 — content-free gateway audit export | closed — administrator JSON-lines export, member and agent-token denial, per-section cap, no migration, prompt columns not selected | `plans/closure/application-boundary/002-status.md` |
| Application boundary M003 — local metadata profile and doctor | closed — `rust/config.local.example.toml` and opt-in `check-config --local`; defaults unchanged; provider catalog is not an EggPool metadata source | `plans/closure/application-boundary/003-status.md` |
| Application boundary M004 — shared-process workload record | conditionally closed — disposition `not measured` on a developer workstation; no percentiles; no optimization authorized | `plans/closure/application-boundary/004-status.md` |
| Retrieval interoperability R002 — withdraw external retrieval scope | closed — retrieval page matches ADR-0009; R001 stays historical; embeddings code unchanged by this milestone; release-doc validator passed | `plans/closure/retrieval-interoperability/002-status.md` |
| Runtime Efficiency M004 — behavior-identical request-path cost removal | closed — borrowed provider-model lookup, bounded statement cache on the existing worker, and off-thread admission parse; the policy revision probe is declined because `eggpool users` can commit a revision while `serve` is running; default and no-default serial suites, strict Clippy, and the locked release build pass; no latency claim | `plans/closure/runtime-efficiency/004-status.md`, implementation `6464060e` |
| Tool Integration M004 — Finite hosted tool orchestration | conditionally closed — deterministic flow, authorization, cancellation, result bounds, and default/no-default suites pass; live Ollama with local MCP fixture completed two model turns and one tool call in 40.95s and 65.54s; Eggsearch-backed hosted trace and physical SBC footprint evidence remain | `plans/closure/tool-integration/004-status.md`, implementation `5451be62` |
| Embedding Routing E001 — OpenAI-compatible embeddings | conditionally closed — explicit configured embedding eligibility, shared coordinator admission/accounting, deterministic and live Ollama compatibility, and default/no-default suites pass; physical SBC footprint evidence remains | `plans/closure/embedding-routing/001-status.md`, implementation `088a1379` |
| Embedding Routing E002 — PrivateGPT base64 client compatibility | closed — sanitized captured request is supported; unsupported encodings fail before upstream submission; full serial suites, dependency audit, strict CI and locked release build pass | `plans/closure/embedding-routing/002-status.md`, implementation `73eac4c6` |
| Tool Integration M005 — Canonical tool identity correction | closed — the grant authority and explicit readiness doctor share the exact ten-name Eggsearch 0.4.3 catalog; live initialize/list/call and rebuilt doctor pass; default/no-default strict lint and serial workspace suites pass; M003 promoted to ready | `plans/closure/tool-integration/005-status.md`, implementation `c115fdbc` |
| Tool Integration M003 — Authenticated MCP gateway | conditionally closed — disabled-by-default authenticated route; per-user grants/scopes/revocation, protocol subset, live Eggsearch 0.4.3 call, bounded/cancelled backend calls and failure isolation pass; physical SBC footprint/contention evidence remains | `plans/closure/tool-integration/003-status.md`, implementation `c61a31a`, hardening `5a24eeb` |
| Tool Integration M002 — Effective tool grants and credential scopes | closed — additive v65 default-deny policy, explicit discovery/invocation credential scopes, live revocation checks, content-free audit and backup/restore qualification; no invocation route | `plans/closure/tool-integration/002-status.md`, implementation `df2f6bb0`, restore test `cff31bde`, admin denial test `da0450b9` |
| Routing Selection M009 — health effect ownership and terminal-withdrawal producer retirement | closed — the repository now contains one effect-application path and it is the live one: the parallel `HealthEffectApplier` that had no production caller, disabled jitter where the live path enables it, and wrote the account's escalation rung into a model durable row is deleted with its three public re-exports; the unreachable authoritative-absence producer, the health manager's in-memory terminal set, and the terminal-withdrawal branch they fed are removed; the durable terminal vocabulary is retained, annotated as producer-less, and still parsed and still enforced by the routing eligibility gate, so an existing `terminal_withdrawn` row keeps gating its model exactly as before; the backoff policy table, the reason vocabulary, the scope rules, the escalation rungs, the quarantine state machine, and the routing behaviour of a healthy system are unchanged; three new durable-effects tests, each guard shown failing on a deliberate perturbation | `plans/closure/routing-selection/009-status.md`; implementation `2304d6ca` |
| Routing Selection M008 — durable health state repair and authentication-failure durability | closed — a legacy `model_unavailable` row with no model identity is skipped and counted at hydration instead of failing the batch, so a database written by a predecessor release no longer prevents EggPool from starting, and the skip is reported with a count and the reason vocabulary only; a skipped row grants neither an account-wide nor a model-wide suppression, because it carries no model identity to scope it by; the durable account-scoped scope is unique under the v64 partial unique index over `(account_id, reason)` where `model_id IS NULL`, with the duplicate rows the NULL-distinct table constraint admitted collapsed first; the live failure path now writes the deadline-less `authentication_failed` row on the `(account_id, NULL, 'authentication_failed')` key, so a rejected credential stays suppressed across a restart and is released by a credential rotation, while every other reason keeps its early return; the backoff policy table, the reason vocabulary, the scope rules, the escalation rungs, the quarantine state machine, and the routing behaviour of a healthy system are unchanged; six new durable-effects tests and one new migration test, each guard shown failing on a deliberate revert | `plans/closure/routing-selection/008-status.md`; implementation `b66373f2` |
| Deployment and packaging M008 — CI dependency-lock discipline | closed — the four CI gates that install the Python environment now use `uv sync --locked`, so a `pyproject.toml` that has drifted from the committed lockfile fails the job at the environment-install step with a message naming the lockfile and the remedy, instead of the first `uv run` silently re-resolving and rewriting the lockfile; the release-docs guard test now runs the validator under the test suite's own interpreter and spawns no `uv` process; a guard derived from the workflows' own `run:` steps holds every project-environment install to `--locked` while leaving the release workflow's `--no-project --with maturin==1.14.1` isolation alone, and was shown failing on a deliberate revert; the committed `uv.lock` and `pyproject.toml` are byte-identical before and after; the release artifact, the publication gate, the action pins, the release version derivation, and the release documentation contract are unchanged | `plans/closure/deployment-packaging/008-status.md`; implementation `901d5182` |
| Deployment and packaging M009 — dependency advisory remediation | closed — RustSec advisories resolved without ignores; ZIP restore member names decode fallibly and remain bounded; full serial suites and locked release build pass | `plans/closure/deployment-packaging/009-status.md`, implementation `32f5c66a` |
| Deployment and packaging M012 — dependency advisory and upstream pin alignment corrective | closed — RUSTSEC-2026-0620 resolved by the published `curve25519-dalek 5.1.0`; exact `eggfetch-core` pin aligned to `0.4.1` with the unchanged `native-http1`/`tls-rustls` profile; 14 stale pin tokens corrected across nine files without rewriting release history; `deny.toml` unchanged; both serial suites pass with no failing test binary, strict Clippy and the locked release build pass | `plans/closure/deployment-packaging/012-status.md`, implementation `2bc79940` |
| On-prem user access M024 — browser session CSRF delivery and member account surface corrective | closed — the CSRF cookie is delivered on exactly the requests the session cookie is delivered on, so a deep-linked operator's page is actionable; the double-submit token requirement, the server-side origin check, and the transport gate are unchanged; the sign-in throttle bounds an account rather than an (account, source address) pair, and a successful sign-in clears the account bucket only, never the per-peer bucket; one document builder renders every sign-in and member surface, every sign-in response is `no-store`, and a member lands on `/account/landing` that links the member surface; no schema, configuration, dependency, or published API change; ADR-0004 accepted 2026-10-23 with two self-contradicting passages corrected before acceptance | `plans/closure/on-prem-user-access/024-status.md`; implementation `c2ca0a6e`; ADR acceptance `7aa5d2d9` |
| Dashboard M014 — operator surface presentation and accessibility corrective | closed — every reachable shell links the theme stylesheet and a guard proves every variable the stylesheet reads is published by every bundled theme; the status pills are derived from the theme's own semantic tokens and clear 4.5:1 in all fifty bundled themes where all fifty previously failed, worst case 1.42:1 before and 4.53:1 after, and the guard rejects a deliberate regression; the chart surface terminates in a rendered chart or an explicit failure without re-fetching the payload; every chart canvas has an accessible name, the chart shell and the refresh indicator are live regions, and the skip link is the first focusable element; the retired frontend surface is removed behind a guard that fails on reintroduction; the asset manifest matches the working-tree bytes and the oracle divergence record carries one reason per divergence; the paired browser disposition remains outstanding because it needs the frozen oracle worktree and a browser | `plans/closure/dashboard/014-status.md`; implementation `2db8265a` |
| Request admission and wire M008 — remote compaction capability contract | closed — a compact request against an installation with no eligible provider surface fails with a typed capability outcome and consumes no provider attempt; the ordinary selection failure stays distinguishable; the bundled profile advertises no capability; nine new tests, each guard shown failing on a deliberate revert | `plans/closure/request-admission-wire/008-status.md` |
|---|---|---|
| Operations CLI M003 — watchdog start-guard ownership correction | closed — a lock that names no owner is reclaimable, so a publication that never completed no longer wedges the watchdog forever, while a lock whose owner cannot be determined is still held and left in place; the reclaim re-reads the moved file and restores a lock that gained an owner, and the publisher confirms the path still names its own file before it claims ownership; a lock that vanishes during the removal decision is free rather than reported as held; the file identity outside unix now distinguishes two files of the same length; 9 tests in the lock target, each guard shown failing on a deliberate revert; the lock file format, the PID file behaviour, and the CLI contract are unchanged | `plans/closure/operations-cli/003-status.md` |
| Routing Selection M007 — durable backoff scope and reason correction | closed — the model-scoped durable backoff row records the reason the live path classified instead of a fixed `model_unavailable`, so two unrelated failure classes no longer collapse onto one persisted reason, and it carries the model's own escalation rung instead of the account's, so a run of account-scoped 408 or 5xx failures no longer inflates the model-absence ladder a restart restores; the hydration restores a durable row by its scope rather than by its reason value; the model's counter gained a read-only accessor and the newly-live hydration diagnostic now honours the tracing subscriber; the backoff policy table is unchanged; three new durable-effects tests, each guard shown failing on a deliberate revert | `plans/closure/routing-selection/007-status.md` |
| Request admission and wire M009 — terminal detail redaction coverage correction | closed — the persisted terminal detail's redaction projection now covers the classes M007's closure record claimed: a labeled credential in the JSON spelling as well as the unquoted spelling, a standalone `bearer`/`basic`/`token`/`digest` scheme word, a URL authority carrying userinfo credentials consistently with the repository's other redactor, and a case-insensitive vendor token prefix; ordinary URLs, `mailto:` fragments, bare `word@word`, and compound identifiers still survive byte-identically; seven new redaction tests assert the exact redacted output and the absence of the removed secret; the durable schema, the wire contract, and the transport-robustness work are unchanged | `plans/closure/request-admission-wire/009-status.md` |
| Deployment and packaging M007 — release action-pin enforcement and guard correction | closed — every `uses:` in the release-artifact qualification workflow is pinned to the repository's canonical immutable SHA, and the release-workflow validator now enforces the pin rule on the qualification contract as well as on the release contract, so a mutable tag cannot be introduced without ordinary CI failing; the version-glob guard reads the covered workflows, the release catalog, and the Cargo version instead of comparing hardcoded strings, and the artifact-hygiene guard derives the retained evidence set from the ignore rule; the tracked artifact corpus is unchanged at 153 paths and the tracked-and-ignored overlap stays zero | `plans/closure/deployment-packaging/007-status.md` |
| Operations CLI M002 — local process lifecycle safety | closed through M003 — the record's own lock rule was reopened by review and is superseded by the corrective closure; an undeterminable lock owner is now a held lock whose file is left in place, and the stale decision is re-verified against the file's device/inode identity immediately before removal, so two concurrent starts can no longer both conclude the lock is stale; the genuine stale case still recovers; nine `Instant::now() + duration` sites now go through one checked helper returning a typed `ProcessError::Deadline`, and each caller converts it into its own existing failure category (the only new public error variant in the milestone); non-finite and out-of-range seconds are rejected through the caller's existing error path instead of a `NaN` reading as a zero delay or an infinity saturating to `u64::MAX`; the start path adds no blocking wait, no new dependency, and no new concurrency primitive; the PID file format, the `LockHeld` contract, and the server's shutdown/drain/quiesce sequence are unchanged; 14 new tests across 4 targets, each work package's guard shown failing on a deliberate revert | `plans/closure/operations-cli/002-status.md` |
| Routing selection M006 — backoff policy adoption and health-reason vocabulary unification | closed through M007 — the record's escalation statements are superseded by the corrective closure, which also closes the durable scope and reason defect; the live failure path now takes its backoff duration from the bounded policy that already existed in `rust/src/health/backoff.rs`, and the reason vocabulary is written from one total typed mapping instead of nine hand-written string literals; escalation reuses the `HealthManager` per-account and per-model counters that already existed, so no new state was introduced and no await entered the selection lock; the persisted reason strings are byte-identical to the pre-change set, so a row written before this change stays readable; two live behavior changes follow from adopting the policy as written (a quota exhaustion and a rate limit without a usable hint now produce a timed backoff) and the frozen C001 compatibility fixture still matches byte-for-byte; the durable deadline clamp now derives its ceiling from the policy cap; 18 new tests across 4 targets, each guard shown failing on a deliberate revert; no config/API/schema/dependency/map/lock change | `plans/closure/routing-selection/006-status.md` |
| Persistence M011 — post-M010 roadmap and documentation reconciliation | closed — the M008 detailed body now carries one status declaration instead of two, the M009 and M010 detailed bodies read closed rather than active and closing, and the roadmap's cross-cutting requirement and the M010 investigation record no longer pin a superseded schema version; the targeted guard grew from 3 tests to 13 and seven deliberate perturbations each failed the guard that owns them; zero production Rust/Cargo/schema/migration/API/config/artifact change; no accepted closure record or physical artifact changed; no ADR-0002 exists or is implied; the Persistence roadmap stays top-level active with no successor registered | `plans/closure/persistence/011-status.md` |
| Deployment and packaging M006 — release artifact version derivation and repository artifact hygiene | closed through M007 — the record's action-pin statements and cited glob evidence are superseded by the corrective closure; the two qualification workflows derive the release version from the repository's own version authority instead of the `0.8.0` literal (7 sites in one workflow, 2 in the other), the release-workflow validator now runs in ordinary CI and covers all three release workflows, and the qualification artifact path chose RETENTION: the 148 tracked files stay tracked, the inert ignore rule was narrowed, and the tracked∩ignored overlap went from 148 paths to 0; at least six closure records and two committed tests depend on a retained artifact, so the plan's untracking stop condition was not triggered; the parity defaults now resolve in a clean clone with the harness assertions and recorded baselines unchanged; 25 new tests across 3 files, each guard shown failing on a deliberate perturbation; zero production Rust/Cargo/manifest-schema change | `plans/closure/deployment-packaging/006-status.md` |
| Planning governance M002 — review index, ownership, and census reconciliation | closed — the CLI census was corrected from 34 to 35 (the undocumented `users` variant), the migration chain from v1–v54 to v1–v63, the route topology from 28 to all 69 registered routes, the workflow index from 21 to all 30 top-level runtime modules, and the wire ownership paragraph no longer credits the twelve root facades with kernel semantics; the managed-user subsystem gained a deep dive, a review-index entry, an ownership row, and a workflow-index entry; five read-only census guards were written first, confirmed to fail against the pre-correction tree, and each shown failing on its own deliberate perturbation; zero production Rust/scripts/docs/plans change | `plans/closure/planning-governance/002-status.md` |
| Routing selection M004 — quota, recovery-interval, and health-absence fail-closed corrections | closed — the hard-cap quota gate excludes an account with no quota record instead of admitting it unchecked; an absent `HealthManager` is no longer read as a healthy account; the missing-account recovery interval rejects a non-finite or non-positive value and both its readers now read one floored value; a non-finite quota observation timestamp is rejected before any counter moves; no exclusion reason code, scorer API, config, schema, or migration change; four of the six new guards fail against the pre-correction code and two are non-regression guards; strict workspace clippy clean and the affected targets green; the full serial suite and the `--no-default-features` parity remain outstanding | `plans/closure/routing-selection/004-status.md` |
| Routing selection M005 — durable health effect application and quarantine gating | closed through M007 — the record's model-scoped durable row is superseded by the corrective closure; the generation build path constructs the backoff and quarantine repositories, hydrates the health manager and quarantine before publication, and attaches the quarantine so the eligibility gate is live; the routing path's failure effects are mirrored into the same tables outside the selection critical section, recording the live decision rather than a recomputed one; expired rows are retired on the existing bounded maintenance schedule; a stale row naming an unknown account is skipped and does not fail the generation; a terminal withdrawal is mirrored as a bounded observation rather than a terminal row, recorded as an open finding; M006 is unblocked | `plans/closure/routing-selection/005-status.md` |
| Request admission and wire M007 — terminal detail scrubbing and transport robustness corrections | closed through M009 — the record's redaction-coverage claims are superseded by the corrective closure; the persisted terminal detail is redacted before the write on both the insert and the update path with a deterministic label-, scheme-, vendor-prefix-, and entropy-bounded rule that replaces removed material with a marker containing no part of it; an out-of-range HTTP-date clock field is no longer accepted as a retry hint and the fixed policy backoff stays in charge; the authorization scheme token is matched case-insensitively with the constant-time credential comparison and the loopback exemption unchanged; no client-visible status, route, or body change; strict workspace clippy clean and the affected targets green; the full serial suite and the `--no-default-features` parity remain outstanding | `plans/closure/request-admission-wire/007-status.md` |
| Operations CLI M001 — operator status projection fidelity | closed — the CLI's offline status fallback is built from the same typed snapshot structs the server publishes, so the two projections cannot drift; both the online and the offline status paths route through a real redaction projection instead of a passthrough; provider ordering, the provider bound, the provider-id length bound, and the unavailable semantics are preserved; the published status schema, the CLI command tree, and the human-readable output wording are unchanged; three production reverts were demonstrated to fail the new guards; strict workspace clippy clean and the affected targets green; the full serial suite and the `--no-default-features` parity remain outstanding | `plans/closure/operations-cli/001-status.md` |
| Dashboard | M013 — observation projection derivation reconciliation | closed — the transcoding summary, the cache read ratio, the time-to-first-token population and storage layer, the routing-policy facts, and the month-label lookup each have one owner consumed by both the dashboard and the CLI; no published field name or shape changed and no configuration key, table, column, index, migration, or dependency was added; two published field values change where the prior derivations disagreed; seven pre-change scenarios were each demonstrated to fail the new guards; strict workspace clippy clean, the `--no-default-features` check passes, and the affected targets green; the full serial workspace suite and the external Python-oracle parity qualification remain outstanding | `plans/closure/dashboard/013-status.md` |
| Shared provider profile contract M002 — OpenCode Go wire hints for the current endpoint table | closed — four placed-but-unhinted models resolve on their reviewed surfaces with `fixed = false` hints; `gemini-4-argon-contributor` and the five unplaced catalog ids asserted unresolved; the six no-longer-placed entries keep their hints with a recorded disposition and reason; dated catalog snapshot plus a drift guard that passes on the committed artifacts and is demonstrated failing on an injected delta; manual, atomic, CI-free snapshot refresh; crate dependency list and sans-I/O property unchanged; no credential, prompt, raw body or cache key in any artifact | `plans/closure/shared-provider-profile-contract/002-status.md`, implementation `ffac612` |
| On-prem user access M023 — short-window team fairness | closed — opt-in bounded token buckets, pre-body 429/Retry-After, modified-binary ordinary-Linux/NVMe no-rule matrix, and three active-throttle runs; no registered successor or capacity SLA | `plans/closure/on-prem-user-access/023-performance-qualification.md`; implementation `84482e9`, qualification tooling `83c0779` |
| On-prem concurrency performance M002 — ordinary-server team baseline | closed — 27 passing Q008 runs across nine cells; Q009 hard-budget, provider-fault, user-disable and restart evidence; bounded competing-I/O and SQLite gate diagnostics; measured host-specific sizing guidance; M023 promoted to ready | `plans/closure/on-prem-concurrency-performance/002-status.md`, artifacts under `artifacts/qualification/on-prem-concurrency-performance/ordinary-server/` |
| On-prem user access M022 — hard-budget agent interoperability | closed — Codex CLI 0.162.1 omitted a Responses output cap; OpenCode 1.18.35 sent configured `max_output_tokens`; stable proof-failure and exhausted-budget codes added; default/no-default verification passes; M023 is now ready after M002 operational evidence | `plans/closure/on-prem-user-access/022-status.md`, implementation `dee65ae` |
| On-prem user access M021 — default member policy and provisioning | closed — transactional future-only default profile selection, CLI/browser creation, explicit no-profile override, additive schema 63 migration, policy visibility and budget-separation behavior pass; M022 subsequently closed; M023 remains blocked on ordinary-server evidence | `plans/closure/on-prem-user-access/021-status.md`, implementation `b76d359`, CLI journey `ee563be`, race test `3f1ca54` |
| On-prem user access M020 — managed transition and headless administration | closed — first member transition, profile assignment and audit are atomic; headless add/show/disable/enable workflow and stale-config auth rejection pass; M021 promoted to ready | `plans/closure/on-prem-user-access/020-status.md`, implementation `8a875a1` |
| On-prem user access M019 — login transport and solo LAN operability corrective | closed — remote plaintext login GET returns no credential form; loopback and configured HTTPS-proxy paths pass; solo SSH tunnel and team proxy guidance documented; M020 promoted to ready | `plans/closure/on-prem-user-access/019-status.md`, implementation `b18a561` |
| On-prem user access M018 — local operator status corrective | closed — status and runtime status use bounded private control-socket readback without a server API key; managed HTTP authorization is unchanged; no successor unblocked | `plans/closure/on-prem-user-access/018-status.md`, implementation `8e2b66a`, CLI fixture `3be5d83` |
| On-prem user access M017 — managed client credential reconciliation | closed — managed local config uses an explicitly supplied active personal token; keyless remote profiles remain read-only; client/helper suites and default/no-default serial workspace suites pass; M022 promoted to ready | `plans/closure/on-prem-user-access/017-status.md`, implementation `d726bce`, `218df45` |
| On-prem user access M016 — final PR #7 integration and merge-readiness reconciliation | closed — local Rust/tooling, Q007, release-doc, browser and installed release-binary evidence pass; exact PR head `3d68c715` hosted CI, Linux/macOS installer and cargo-deny pass; merge held because no maintainer PR review has been submitted; no future plan depends on M016 | `plans/closure/on-prem-user-access/016-status.md`, PR #7, base `9a0a903c`, head `3d68c715`, CI `38721601336`, installer `38721601305`, audit `38721601318` |
| On-prem user access M015 — independent authentication/authorization threat review | closed — independent review findings on hard-cost proof bounds and browser-session access corrected and re-reviewed; default 1,024 / no-default 1,025 tests pass (one ignored each); exact-SHA CI, installer and dependency audit pass on `d8fd9c2a`; no M015 security findings remain; M016 promoted to ready | `plans/closure/on-prem-user-access/015-status.md`, implementation `a526980c`, `deb1622f`, `d8fd9c2a`, security scan `52bd79cc`, CI `38720507683`, installer `38720509034`, audit `38720507720` |
| On-prem user access M014 — Rustls dependency security-advisory corrective | closed — lockfile-only Rustls 0.23.46 patch, unchanged transport feature graph; local default/no-default and 1,009/1,010-test workspace suites, provider TLS (trusted root, wrong-root and hostname rejection), budget/coordinator suites, release build and tooling pass; hosted cargo-deny, CI and both installers pass on `7462263ec482c5fda4bd1a70a9a55b0efc313cd3`; main remains pending PR merge | `plans/closure/on-prem-user-access/014-status.md`, implementation `7462263e`, audit `38671345587`, CI `38671345679`, installers `38671345597` |
| On-prem concurrency performance M001 — Pi 5/microSD concurrent tail attribution | conditionally closed — three paired physical microSD/tmpfs runs identify durable publication/SQLite/storage as the dominant tested four-way tail contributor; no production change or capacity claim; SSD/NVMe is not required | `plans/closure/on-prem-concurrency-performance/001-status.md`, six Q008 reports + manifest under `artifacts/qualification/on-prem-concurrency-performance/`, artifact guard `tests/tooling/test_on_prem_mmc_tail_attribution.py` |
| On-prem user access M012 — physical SBC small-team qualification and final disposition | closed — Pi 5 managed envelope measured (functional 25 cells + 3×30 benchmark batches all pass, 145/145 each, 0 pending/active; Argon2id 51 ms 1-way / 71–73 ms 2-way; 49 named users at 51 ms p50 with spot logins passing; concurrency 1/2/4/8 completes with 8-way saturating at p50 4.1 s); runner managed-auth corrective + 2 contract tests; solo practical, 49 users inexpensive metadata, no 50-concurrent claim; one medium (MMC tails exceed Sep-21 gates, envelope restricted) + six low findings, no high | `plans/closure/on-prem-user-access/012-status.md`, artifacts `artifacts/qualification/on-prem-m012-pi5-functional.json` + `on-prem-m012-pi5-benchmark-run-{1,2,3}.json`, docs `docs/raspberry-pi.md` envelope |
| On-prem user access M011 — admin/member dashboard browser qualification | closed — frozen Python oracle rebuilt and run against head with 54 parity gaps, identical to the pre-M011 baseline (0 new, 0 resolved); on-prem admin/member pages qualified against a Rust-owned approved reference (70 observations, 22 captures) covering both roles, the negative matrix, no-JS sign-in, HiDPI/mobile/themed viewports, and a DOM credential-leak guard; browser sign-in, top-nav overflow at 1280px, unstyled usage pages, missing viewport declarations, unbounded tables, and budget labelling all corrected; 967 serial Rust tests and 175 tooling tests pass at the M011 baseline (re-verified post-integration — see integration note) | `plans/closure/on-prem-user-access/011-status.md` |
| On-prem user access M010 — budget crash recovery and schema-54 restore | closed
| On-prem user access M007 — small-team qualification, migration, and release hardening | conditionally closed — local 964 serial Rust tests + 166 tooling tests; hosted CI `38497388228`, installer qualification `38497388225`, and dependency audit `38497388244` pass; seven synthetic loopback requests complete with no reservations left; physical Pi/Le Potato capacity and schema-54 restore remain unmeasured, so no 49-user or concurrency claim | `plans/closure/on-prem-user-access/007-status.md`, local artifact `artifacts/qualification/on-prem-user-access-m007-local.json` |
| On-prem user access M006 — web administration and personal client integration | conditionally closed — migration 60, session/role/CSRF-fenced admin and member screens, one-time/revocable personal credentials, bounded audit/list reads, 964 serial Rust tests + 166 tooling tests; browser parity captures and M005 estimate/physical evidence carried into M007 | `plans/closure/on-prem-user-access/006-status.md`, implementation `a3f2d00a` |
| On-prem user access M004 — profile-based model authorization | closed — migration 58, exact profile and user policy, concrete-dispatch checks, filtered model discovery and policy ETag; default/no-default compile gates and 957 all-target tests passed; M005 promoted to ready | `plans/closure/on-prem-user-access/004-status.md`, implementation `f537df4`, concurrency fixture `c53bf4d` |
| On-prem user access M005 — durable user/model budgets | conditionally closed — migration 59, transactional holds, retry/terminal settlement, bounded authenticated usage and 962 serial workspace tests; exact output/USD caps, global scope, crash/restore tests and overhead measurement remain explicit conditions; M006 promoted to ready | `plans/closure/on-prem-user-access/005-status.md`, implementation `49dc6ce` |
| On-prem user access M003 — principal propagation and attribution | conditionally closed — typed principal and durable logical request ownership across finite, stream, compact, retries, and selector child; 953 integration tests passed, 1 ignored; two unrelated update unit-test failures and physical measurement carried as explicit conditions; M004 promoted to ready | `plans/closure/on-prem-user-access/003-status.md`, implementation `9af8787a` |
| On-prem user access M002 — browser sessions and route authorization | closed — opaque sessions, CSRF, role-separated managed routes, trusted-proxy transport checks; 947 Rust tests passed, 1 ignored; M003 promoted to ready; SBC hash qualification remains with M007 | `plans/closure/on-prem-user-access/002-status.md`, implementation `087953a3` |
| On-prem user access M001 — admin bootstrap and client credentials | conditionally closed — migration 55, local admin and personal-token lifecycle, legacy-key cutover, 939 workspace tests passed; physical SBC Argon2 qualification carried to M007; M002 promoted to ready | `plans/closure/on-prem-user-access/001-status.md`, implementation `ecdc313` |
| Deployment and packaging M005 — active PATH integration detection corrective | closed — 78-case installer harness (73 baseline + 5 new Gregg/array regressions), Linux Bash and macOS arm64 zsh hosted qualification, full CI; no dependent plan was unblocked | `plans/closure/deployment-packaging/005-status.md`, implementation `576b462d`, CI `38030165909`, shell run `38030165862` |
| Deployment and packaging M004 — shell command discovery and activation corrective | closed — 73-case installer harness, Linux Bash and macOS arm64 zsh hosted qualification, full CI; no dependent plan was unblocked | `plans/closure/deployment-packaging/004-status.md`, implementation `57af5bc` + test hardening `45149d2`, CI `38026958264`, shell run `38026958268` |
| Provider transport M006 — Eggress 1.0.12 dependency refresh and requalification | closed — all 16 registry-resolved Eggress crates at 1.0.12; provider/coordinator/wire and default/no-default workspace gates passed; release binary +520 bytes (+0.0017%); hosted CI and dependency audit green; no plan unblocked | `plans/closure/provider-transport/006-status.md`, implementation `d8be1599` |
| Shared provider profile contract M001 — neutral provider-profile contract and OpenCode Go surface hints | closed — secret-free sans-I/O `eggpool-provider-profile` crate owns the contract and the single canonical bundled asset; EggPool projects all 23 providers onto an identical `ProviderConfig`; 30 reviewed non-fixed OpenCode Go hints; discovery is never credential proof; 930 workspace tests green; no in-repo plan unblocked, CodeGG unblocked at `9ac6a131` | `plans/closure/shared-provider-profile-contract/001-status.md`, implementation `9ac6a131` |
| Persistence M010 — control/projection storage boundary architecture investigation | closed — schema-54 ownership/index inventory and test-only replay prototype complete; 12-to-2 modeled explicit secondary indexes, but 700-to-800 foreground row mutations and no lossless finite outage policy; no ADR or production split | `plans/closure/persistence/010-status.md`, implementation `dfa2a2ab` |
| Persistence M009 — M008 documentation reconciliation corrective pass | closed — current lifecycle docs agree; focused guard 3 passed and full tooling suite 164 passed, 3 skipped; zero production/source/schema diff; M010 subsequently activated | `plans/closure/persistence/009-status.md`, implementation `4bff728c` |
| Persistence M008 — rollback-journal PERSIST qualification and write-amplification attribution | closed — PERSIST/EXTRA failed request-p95 gates on Pi 5/MMC; worker-I/O proxy was about 2.04× control; production remains WAL/NORMAL; no registered successor unblocked | `plans/closure/persistence/008-status.md`, implementation `fac930b9`, physical corpus `artifacts/qualification/m008-pi5-2026-10-03/` |
| Routing selection M003 — bounded exact affinity LRU | closed — slot-indexed exact LRU preserves behavior; 4,096-entry Pi 5 p95 improved about 90×; full default/no-default, strict Clippy, and fmt pass | `plans/closure/routing-selection/003-status.md`, implementation `dc6ea713`
| Routing selection M002 — semantic-affinity exact-LRU cost qualification | closed — Pi 5 evidence showed O(n) hit cost reaches 92.056 μs p95 at 4,096 entries; M003 follow-up qualified and closed | `plans/closure/routing-selection/002-affinity-lru-qualification.md`
| Persistence M007 — dedicated checkpointer qualification experiment | closed — rejected on Pi 5/MMC WAL progress and convergence gates; production topology unchanged | `plans/closure/persistence/007-pi5-qualification.md`, binary `6f0cfd53`, runner corrections `a7ee7a4a`/`6c068681`/`ed3a01a7`/`79f678f5` |
| Provider profile metadata planning/documentation reconciliation C001 — closed-roadmap and source-truth reconciliation | closed — predecessor roadmap terminal; Together canonical `.ai` and legacy `.xyz` source truth prominent; no production/template changes | `plans/closure/provider-profile-metadata-planning-reconciliation/001-status.md`, status transition `a30ddf3d` |
| Runtime Efficiency M003 — dashboard TTFT percentile query qualification | closed — adaptive grouped-frequency/window query for histories >=50k eligible TTFT rows; exact legacy parity; 10k p50 near baseline and 100k summary/writer p50 improved about 37%; default/no-default and release/tooling gates passed | `plans/closure/runtime-efficiency/003-status.md`, implementation `6401ad84`, closure transition `2cad7eba` |
| Runtime Efficiency M002 — catalog refresh projection and lock-tenure cleanup | closed — direct narrow diff/persistence projections, schema-54 parity, forced persistence failure/retry retention, large 600-model fixture, default/no-default full suites and locked release pass; M003 remains ready | `plans/closure/runtime-efficiency/002-status.md`, implementation `93f0a157`, closure transition `5adf6d3f` |
| Runtime Efficiency M001 — provider/wire-resolver hot-path ownership and cache cleanup | closed — borrowed synchronous preparation, equivalent fingerprinting, bounded indexed LRU; default/no-default suites, strict Clippy/fmt, locked release build pass; M002/M003 remain ready | `plans/closure/runtime-efficiency/001-status.md`, implementation `77664694`, correction `c5c33b69` |
| Dashboard M012 — lifecycle closure and documentation polish | closed — terminal planning/docs reconciliation; M001–M012 closed, no registered successor; three stale dashboard ownership paths corrected; zero Rust/Cargo/asset/oracle diff; merge-head CI and dependency audit green | `plans/closure/dashboard/012-status.md`, documentation `bdd22aef`, hosted CI `37090882257`, dependency audit `37090882237` |
| Provider Transport M002 — Eggfetch 0.2.2 transport failure classification adoption | closed — typed upstream classifications adopted without changing EggPool policy; default/test-support/no-default provider fixtures and hosted gates pass | `plans/closure/provider-transport/002-status.md`, implementation `67d6ceb3`, hosted CI `37070421301`, dependency audit `37070423689` |
| Provider profile metadata corrective M001 — provider template endpoint/source reconciliation | closed — all 23 bundled templates dispositioned against first-party docs; Together retained on canonical `.ai` (plan's `.xyz` correction refuted), OpenCode Go retained on `/zen/go/v1`; 5 template regression tests + authority docs; zero template diff; 815 workspace tests green | `plans/closure/provider-profile-metadata/001-status.md`, implementation `805d6f70` |
| Request admission and wire M006 — external semantic-producer consumer contract | closed — source-neutral canonical requests, surface encoding/options, bounded tool-call accumulation, isolated consumer compile, and EggPool regression gates pass; downstream pin available | `plans/closure/request-admission-wire/006-status.md`, implementation `f05b18b7358d9a4125d1e20c491151eec265e403` |
| Deployment and packaging M003 — config publication ownership corrective | closed — transaction-owned staging + no-clobber publish, concurrent config preserved, final never deleted, 60-case qualification green, zero Rust diff | `plans/closure/deployment-packaging/003-status.md`, implementation `292a1e3f` |
| Dashboard M006 — Full parity qualification and closure | closed — strict report retains nine explicitly accepted source-backed differences; 144 matched captures, eight interaction runs, lifecycle shutdown/restart, and full local Rust/tooling gates passed | `plans/closure/dashboard/006-status.md`, browser manifest `plans/closure/dashboard/006-browser-manifest.json`; implementation `6bfa1781`, `5bb3aba1` |
| Dashboard corrective pass 007 — deterministic recovery-summary qualification | closed | `plans/closure/dashboard/007-status.md`; two consecutive strict empty/populated Reliability runs pass with the startup event inside the summary window. |
| Dashboard M011 — hosted oracle history qualification | closed — checkout now includes the pinned oracle source commit; all hosted CI gates pass | `plans/closure/dashboard/011-status.md`, run `37049147155`, implementation `30b8282a` |
| Dashboard M008 — post-merge strict-CI and planning reconciliation | closed — strict Clippy, no-default, serial Rust, tooling, strict oracle baseline, and hosted CI all pass; M009 ready | `plans/closure/dashboard/008-status.md`, run `37049147155`, implementation `3c40e34f` |
| Dashboard M009 — production module decomposition and ownership cleanup | closed — strict parity, full local/hosted gates pass; M010 is ready | `plans/closure/dashboard/009-status.md`, implementation `caa0b042`, hosted run `37053752173` |
| Dashboard M010 — parity qualification harness decomposition | closed — stable command facade, unchanged oracle/report semantics, browser/lifecycle and full local/hosted gates pass; no successor unblocked | `plans/closure/dashboard/010-status.md`, implementation `06c950f`, hosted run `37057371175` |
| Dashboard M004 — telemetry, routing, reliability, and trace parity | closed | `plans/closure/dashboard/004-status.md` plus additive resolution `plans/closure/dashboard/004-follow-up-007.md`; all M004 routes pass strict qualification. |
| Dashboard M005 — Runtime and Cache Observability Parity | closed | `plans/closure/dashboard/005-status.md` plus additive resolution `plans/closure/dashboard/005-follow-up-006.md`; M006 accepted the four source-truth dispositions, 815 serial Rust tests, 152 tooling tests (one skipped), and 144 matched browser captures. |
| Dashboard M003 — Overview, Accounts, Models, and Model Detail parity | closed — restored bounded current-owner projections; exact populated Model Detail oracle comparison; 32 paired captures; four accepted source-truth differences | `plans/closure/dashboard/003-status.md`, implementation/qualification `03b4988`, `8261e5a` |
| Dashboard M002 — shared shell, interaction, and dashboard API restoration | closed — exact shared-shell projection passed all 28 route/state cells; timeseries APIs matched empty/populated/private cases; eight paired desktop/mobile interaction runs and clean browser checks; 804 serial Rust tests passed | `plans/closure/dashboard/002-status.md`, implementation `da8183d`, paired viewport gate `00c69f5` |
| Dashboard M001 — Python oracle freeze and strict parity substrate | closed — fixed 14-page/8-API oracle, 50 static/theme hashes, reproducible sanitized captures, strict negative tests, 50-cell current-gap report; no production diff | `plans/closure/dashboard/001-status.md`, implementation `3f3d5de`, theme inventory `286b70a` |
| Deployment and packaging M002 — installer transaction and collision corrective | closed — fresh `--force` refuses unowned files, config-seed failure rolls back executable, 46-case qualification green, zero Rust diff | `plans/closure/deployment-packaging/002-status.md`, implementation `02ee2873` |
| Deployment and packaging M001 — binary-first quick installer and ownership cleanup | closed — verified raw-binary fresh path, owner delegation, 42-case deterministic qualification, docs/validators green, zero Rust diff | `plans/closure/deployment-packaging/001-status.md`, implementation `05600504` |
| Provider transport M005 — Eggfetch 0.2.1 / Eggress 1.0.11 refresh | closed — provider, consumer, workspace, dependency, tooling, hosted CI, and audit qualification passed | `plans/closure/provider-transport/005-status.md`, implementation `e08c0e25`, test portability correction `7715a448` |
| Persistence M006 — SQLite NOOP and WAL-reset safety baseline | closed — bundled SQLite 3.53.2; NOOP regression and full default/no-default qualification passed | `plans/closure/persistence/006-status.md`, implementation `c3a72720` |
| Persistence M003 — event-driven checkpoint coordination | closed — rejected by paired Pi/MMC gates; candidate moved multi-second tails into finalization gate wait and was reverted | `plans/closure/persistence/003-status.md`, attempted implementation `b5d145fb`, revert `29bcbb4e` |
| Persistence M005 — M004 evidence and planning reconciliation corrective pass | closed — M004 evidence interpretation and M003 lifecycle corrected | `plans/closure/persistence/005-status.md`, guard `tests/tooling/test_persistence_m004_evidence.py` (17 tests; 14 accepted M004 artifacts machine-checked; zero production Rust diff) |
| Persistence M004 — physical checkpoint qualification and final disposition (periodic strategy rejected on target) | closed — M003's evidence dependency satisfied; narration corrected by M005 | `plans/closure/persistence/004-status.md`, implementation `8113d264` (zero production Rust diff; 14 accepted Pi 5 / ext4 / MMC physical artifacts at `artifacts/qualification/m004/`) |
| Routing selection M001 — ordered quota-scoring and candidate-allocation cleanup | closed | `plans/closure/routing-selection/001-status.md`, implementation `4db8000d` |
| Persistence M001 — bounded passive checkpoint scheduling and target qualification | conditionally closed (periodic claim now disproven by M004; mechanism retained as additive-safe) | `plans/closure/persistence/001-status.md`, implementation `6eae94db` |
| Persistence M002 — single-gate tenure and metrics-flush allocation cleanup | closed | `plans/closure/persistence/002-status.md`, implementation `52494140` |
| Request admission and wire M001 — inference body resource admission hardening | closed | `plans/closure/request-admission-wire/001-status.md`, implementation `a87790ad` |
| Provider transport M004 — typed transport diagnostic evidence | closed | `plans/closure/provider-transport/004-status.md`, implementation `a87790ad` |
| Provider transport M003 — Eggress 1.0.10 adoption and requalification | closed | `plans/closure/provider-transport/003-status.md`, implementation `a87790ad` |
| Provider transport M001 — Eggfetch adapter contract hardening | closed | `plans/closure/provider-transport/001-status.md`, implementation `a87790ad` |
| Plan 250 — EggServe 0.3.0 direct-Tower migration (legacy flat) | closed | `plans/250-eggserve-0.3.0-direct-tower-migration-and-requalification.md`, `7879cbf9` |
| Planning governance M001 | closing → closed on acceptance of `plans/closure/planning-governance/001-status.md` | Plan 251 authorizes; bootstrap files + verification in closure record |
| Server transport M001 — EggServe 0.4.0 adoption and requalification | closed | `plans/closure/server-transport/001-status.md`, implementation `409491ea` |
| Request admission and wire M002 — wire-kernel extraction seam and contract freeze | closed | `plans/closure/request-admission-wire/002-status.md`, implementation `ca3d16b3` |
| Request admission and wire M003 — sans-I/O wire-kernel extraction and EggPool cutover | closed | `plans/closure/request-admission-wire/003-status.md`, implementation `5f373c98` |
| Request admission and wire M004 — fidelity, provenance, and conformance hardening | closed | `plans/closure/request-admission-wire/004-status.md`, implementation `72d6d442` |
| Request admission and wire M005 — planning reconciliation and minor wire cleanup | closed | `plans/closure/request-admission-wire/005-status.md`, implementation `4a1315a1` |

## Unblock audit

Provider-transport M002 is unblocked by the coordinated Eggfetch 0.2.2
release published on 2026-10-02. Upstream now exposes the general native
`TransportFailureKind` / `Error::transport_failure_kind()` seam required by
the roadmap, while admission/timeouts/custom-dialer facts remain on their
existing typed APIs. M002 is registered `ready` at baseline `8db2d16c73cb7bb832c23a2e037d5fe0823021f7`;
Eggress stays 1.0.11 and no separate upstream work remains before downstream
implementation.

Provider-transport M002 is now closed. Hosted CI `37070421301` and hosted
dependency audit `37070423689` passed at implementation head
`6f0cfd532e753a43c454b370453850c55679aab5`. Its completion unblocks no
registered plan; the ready provider-profile metadata C001 plan is independent.
The Provider Transport roadmap was closed after M001–M005; explicit
upstream Eggress 1.0.12 patch adoption reopens it for dependency-ready M006.
M002's Eggfetch 0.2.2 classification closure remains unchanged.

Historical unblock-audit snapshot: Dashboard M008 was registered `ready` at
baseline `299a0b3657667af509742a184e658c14df22d406` after hosted run
`37040025250` reported two strict-Clippy findings. This snapshot is superseded
by M008's closure record and the current tables above. M008 and M011 are now
closed, M009 is closed and M010 is ready, Deployment/Packaging M003 remains closed,
Provider-transport M002 is ready, and Routing-selection M002 remains
evidence-gated.

Post-closure review of deployment-packaging M001 found two concrete invariant
gaps not exercised by its 42-case qualification: fresh `--force` can replace
an unowned regular destination that was never classified as an EggPool owner,
and first-time `init-config` failure after executable commit can return
failure while leaving that executable installed. M001 remains immutable and
closed as historical evidence; corrective M002 is registered `ready` at
baseline `6639d4e6028e7aeebfc46b0c6743b67dc19774c7` to add the missing
regressions, tighten repair attribution, make fresh config seeding rollback
transactional, and reconcile stale roadmap current-state prose. No new ADR or
external dependency is required. Provider-transport M002 remains independently
blocked and is unaffected.


Explicit user direction opens deployment-packaging M001 at baseline `5dc8aeccf06c0f012d6fae81410a805586c9d9d3`. `plans/adrs/ADR-0001-binary-first-quick-install-authority.md` establishes the fresh native curl-install ownership contract; the existing qualified raw release assets/checksum sidecar and standalone provenance/update path satisfy M001's interface dependencies, so `plans/implementation/deployment-packaging/001-binary-first-quick-installer.md` is `ready`. Provider-transport M002 remains independently blocked and is unaffected.

Provider-transport M001, M003, and M004 are closed. M004 did not depend on
M002 and did not change its upstream API blocker.
Provider-transport M002 remains blocked on an upstream Eggfetch typed
classification interface and is not promoted to an implementation plan.
Request-admission-wire M001 is closed after consuming the stable
server-transport interface. Explicit user direction reopened that subsystem for
the wire-kernel extraction sequence: M002 is closed (`ca3d16b3` seam +
`wire_extraction_contract`/`wire_kernel_boundary` corpus); M003 is closed
(`5f373c98` crate + cutover); M004 is closed (`72d6d442` fidelity/provenance/
conformance, additive only). Explicit user direction opens M005 as a bounded
corrective/polish pass for planning reconciliation plus the two low-severity
cleanup findings recorded by M004. M005 is closed (`4a1315a1` shared classifier
+ `Approximated` reservation + planning reconciliation, 781 default / 782
no-default tests green, no medium-or-higher finding); the
request-admission-wire subsystem is closed with no ready successor. No
provider-transport blocked work is promoted; Provider
M002 remains blocked on upstream Eggfetch API work.

Provider transport M005 is closed (`e08c0e25`, test-only error-source
assertion correction `7715a448`; `plans/closure/provider-transport/005-status.md`).
Eggfetch 0.2.1 preserves its API and does not supply the typed classification
interface M002 requires. M002 remains blocked and no future plan became
dependency-ready in this closure pass.


Explicit user direction opens the persistence performance workstream at the current Rust baseline. Persistence M001 is dependency-ready against the completed Plan 239 diagnostic and Plan 240 design constraints; its physical SBC requirement is operational closure evidence, not a reason to invent a different storage architecture. Provider-transport M002 remains blocked and is unaffected.

Persistence M001 is conditionally closed (`6eae94db` implementation, `plans/closure/persistence/001-status.md`): the bounded passive-checkpoint mechanism, tuning hooks, report plumbing, and host verification are landed. The M004 closure now resolves the physical-evidence condition with a rejection verdict; the M001 mechanism is retained as additive-safe and its performance claim is unfulfilled.

Persistence M002 is closed (`52494140` implementation, `plans/closure/persistence/002-status.md`): gate-tenure and metrics-flush ownership cleanup with row/rebuffer equivalence.

Routing-selection M001 is closed (`4db8000d` implementation, `plans/closure/routing-selection/001-status.md`): ordered quota-scoring and candidate-allocation cleanup with seam parity and twin-router determinism.

Persistence M004 (`8113d264` zero-Rust-diff closure, `plans/closure/persistence/004-status.md`) collected 14 accepted Pi 5 / ext4 / MMC physical artifacts at `artifacts/qualification/m004/` (11 phase-diagnostic runs plus 3 ordinary benchmark runs) against the production M001 mechanism. The 60s/256 candidate maxima were 1709 / 561 / 10 943 ms; bounded matrix candidates (60s/128, 60s/64, 30s/64) and the minimum-cadence 1s/64 stress run all left the foreground tail. Three ordinary `--benchmark-samples 10` runs converged (`pending_requests=0`, `active_reservations=0`, peak RSS ≈ 18.2 MB) with backup / recovery / restart / shutdown / rehash / bounded-maintenance / graceful-shutdown all green. Periodic strategy is rejected on the target class; landed 60s/256 constants untouched per plan §6.2.

Unblock audit (M004 closed): the M004 evidence satisfies M003's hard evidence dependency ("M001 closure evidence must explicitly show the periodic strategy is insufficient"). M005 corrects the M004 record's reading of that evidence: measured-window checkpoint activity is zero in every 30 s/60 s phase run, and the 1s/64 stress run deferred all three in-window checkpoint ticks on the busy foreground gate, so M003 inherits concrete gate-contention evidence rather than in-batch PASSIVE checkpoint evidence. At M005 closure this returned M003 to `proposed`; the current M006/M003 planning state is recorded below.

Unblock audit (M005 closed, historical disposition): persistence M003 moved
from `ready` back to `proposed` because its architecture review and dedicated
`003` implementation plan did not yet exist. That M005 condition has now been
addressed by the registered M003 plan, but new M006 research exposed a prior
hard dependency: the locked SQLite 3.50.2 baseline predates true
`wal_checkpoint(NOOP)` and the WAL-reset fix. M003 is therefore currently
`blocked` on M006 rather than `proposed` or `ready`. Routing-selection M002
stays evidence-gated and Provider-transport M002 remains blocked on the
upstream Eggfetch typed classification interface.


Persistence M005 is **closed** (`plans/closure/persistence/005-status.md`,
guard `tests/tooling/test_persistence_m004_evidence.py`, 17 tests green). It
preserved the immutable M004 closure, machine-checked the committed artifact
deltas — 14 accepted artifacts, zero in-batch checkpoint ticks in every 30 s and
60 s phase run, three in-window ticks all `gate_busy` in the 1s/64 stress run —
corrected the current roadmap/architecture statements that had carried
cumulative counters into the measured window, and reserved local
implementation-plan number 003 for the future event-driven checkpoint
milestone. The M004 closure's own accepted-artifact count and
cumulative-vs-delta narration remain historical text; M005's closure record is
the authoritative correction. Zero production Rust change in the pass.


Persistence M006 is registered as the dependency-ready engine-safety prerequisite
for M003. Repository and upstream research found that the current
tokio-rusqlite 0.7 / rusqlite 0.37 / libsqlite3-sys 0.35 graph bundles SQLite
3.50.2, which predates the 3.51.0 NOOP checkpoint mode and the 3.51.3 WAL-reset
fix. M006 changes no checkpoint scheduling policy; it must establish a
true-observational NOOP and fixed bundled engine before event-driven checkpoint
coordination is handed off.


Persistence M003 was unblocked after M006 closed and received paired physical
qualification on a Raspberry Pi 5 / ext4 / MMC target. The event-assisted
candidate reduced foreground publication COMMIT maxima to 349–376 µs but
introduced 1.88–3.30 s finalization gate waits in all three runs; this fails
M003's explicit no-tail-transfer gate. Its runtime implementation was reverted
(`29bcbb4e`), and M003 is closed with a rejected outcome in
`plans/closure/persistence/003-status.md`. No successor is eligible from this
closure. Any future checkpoint redesign must be separately planned and must
address storage stalls without transferring them to foreground gate wait.

Explicit user direction opens Provider transport M005 as a dependency-ready
patch refresh at baseline `869964c236cfd985a771beeb0ee815df3e1cf601`. It upgrades
`eggfetch-core 0.2.0 -> 0.2.1`, resolves `eggfetch-http-connect` to 0.2.1,
and upgrades the live Eggress family `1.0.10 -> 1.0.11` under the existing
listener-free outbound/typed-error/default-no-default contracts. Upstream
Eggfetch 0.2.1 is documented as runtime/API-equivalent to 0.2.0; Eggress
1.0.11 contains substantive parser/timeout/redaction/SSH/protocol fixes and
therefore requires full provider-transport requalification. EggServe needs no
parallel plan: `eggserve-server 0.4.0` is already the latest published line.
Provider M002 remains blocked and is not promoted by M005.

Unblock audit (deployment-packaging M001 closed, implementation `05600504`,
`plans/closure/deployment-packaging/001-status.md`): M001 had no hard
dependencies and consumed only already-stable raw/checksum and provenance/update
interfaces. Closure promotes no blocked work. Provider-transport M002 remains
independently blocked on the upstream Eggfetch typed classification interface.
Routing-selection M002 stays evidence-gated. No deployment-packaging successor
is registered; future hardening (attestations, system/root distribution,
additional targets) requires new bounded plans.

Unblock audit (deployment-packaging M002 closed, implementation `02ee2873`,
`plans/closure/deployment-packaging/002-status.md`): M002 is a corrective to
closed M001 with no hard dependencies; it consumed only the stable ADR-0001
ownership/failure invariants and the M001 binary-first baseline. Closure
promotes no blocked work and unblocks no future plan. Provider-transport M002
remains independently blocked on the upstream Eggfetch typed classification
interface. Routing-selection M002 stays evidence-gated (no affinity workload
measured). Persistence has no eligible successor. No deployment-packaging
successor is registered; future hardening requires new bounded plans.

Unblock audit (deployment-packaging M003 closed, implementation `292a1e3f`,
`plans/closure/deployment-packaging/003-status.md`): M003 is a corrective to
closed M002 with no hard dependencies; it consumed only the stable ADR-0001
ownership/failure invariants and the M002 binary-first + guarded-rollback
baseline. Closure promotes no blocked work and unblocks no future plan.
Provider-transport M002 remains independently blocked on the upstream Eggfetch
typed classification interface. Routing-selection M002 stays evidence-gated (no
affinity workload measured). Persistence has no eligible successor.
Dashboard M001-M006 are now closed with no successor registered.
No deployment-packaging successor is registered; future hardening
(attestations, system/root distribution, additional targets) requires new
bounded plans.


Explicit user direction reopened request-admission-wire after M005 closure for M006 at baseline `8067ad3d1eef5a40ae6e300923d8be3b75437d26`; M006 is now closed at `f05b18b7358d9a4125d1e20c491151eec265e403`. The work remains bounded to the extracted `eggpool-wire` API and does not reopen provider transport, routing, accounts, persistence, or public HTTP behavior. `eggpool-wire 0.1.0` is already on crates.io; this milestone neither released a new version nor changed versioning policy. The downstream CodeGG adoption dependency is satisfied and may proceed using the immutable pin. No future in-repository plan was registered as blocked on M006, so no other blocked row was promoted; provider transport retains its independent upstream blocker and dashboard is closed.


Explicit user direction opened the provider-profile metadata corrective at baseline `c17a55218b2810791fcf6f3136b8805becfa27c1`. Its planning-time Together drift premise (`api.together.ai` versus `.xyz`) was refuted at M001 closure: `.ai` is canonical and `.xyz` is a legacy alias. OpenCode Go `/zen/go/v1` was retained. This historical premise is superseded; the immutable closure is authoritative. M001 is closed and did not reopen provider transport, routing, request-admission/wire, persistence, or publication work.

Unblock audit (provider-profile-metadata M001 closed, implementation
`805d6f70`, `plans/closure/provider-profile-metadata/001-status.md`):
execution-time review of canonical `docs.together.ai` refuted the Together
drift premise — the bundled `api.together.ai/v1` is the current first-party
value and the `.xyz` host is a legacy alias — so no template correction was
applied and the regression surface locks the confirmed compositions
instead. The roadmap's completion definition is met with no unresolved
medium-or-higher finding and no registered successor. No blocked work in any
subsystem depended on M001 (provider-transport M002 stays upstream-blocked,
 dashboard is closed with no successor, routing-selection M002 stays
evidence-gated), so this closure promotes nothing and unblocks no future
plan; the two low deferred discovery-probing items (Fireworks/Alibaba
models paths) require new bounded plans with live verification if pursued.
oracle is commit `c23a70961f4b7858fdb0264cfb27b7ea26a8a334`. M001-M006 and
corrective pass 007 are closed; the complete sanitized oracle, strict
comparator, matched browser evidence, and closure/unblock audit are recorded in
the dashboard closure records. M006 retains nine explicitly accepted
source-backed differences and the strict report remains `gaps`, with zero M004
differences. The 144-capture matched browser manifest, eight interaction runs,
bounded shutdown/restart, and full local Rust/tooling verification are recorded
in `plans/closure/dashboard/006-status.md`. No dashboard work is blocked on
M006, no successor remains registered, and no plan is newly eligible from this
closure. Provider Transport M002 and Routing Selection M002 retain their
unrelated independent blockers/evidence gates.


Explicit user direction opens a documentation-only provider-profile metadata reconciliation at baseline `43c987ea458bd563d5108fd8051ad31185704bb0`. The accepted technical outcome remains M001 closure `805d6f70`: canonical Together `api.together.ai/v1` retained, OpenCode Go `/zen/go/v1` retained, zero template diff, two low discovery uncertainties deferred. C001 exists only to reconcile the predecessor roadmap's stale top-level `active` state, the registry's active/no-successor contradiction, and planning-time Together `.xyz` wording that was superseded by execution-time first-party evidence. No provider/template/runtime work is reopened.

Unblock audit (dashboard M012 closed, documentation `bdd22aef`, `plans/closure/dashboard/012-status.md`): At that audit point M012 was a terminal planning/documentation pass with no hard dependency beyond the already-closed M001–M011. It promoted nothing and unblocks nothing. Dashboard M001–M012 are closed, the dashboard roadmap is closed, and no dashboard plan remains in the dependency-ready, active, or blocked tables. Persistence M007 stays blocked for the same independent reason: paired physical aarch64 Pi-class MMC control/candidate evidence is an operational requirement no planning change can satisfy. Routing-selection M002 was subsequently measured on the current Pi 5, promoting M003; M003 is now closed after exact-LRU implementation and Pi 5 qualification. Provider Transport M002 stays closed and its upstream blocker is historical. The only remaining ready row is the independent provider-profile-metadata planning/documentation reconciliation C001, which M012 does not affect. M012's closure record carries three out-of-scope documentation findings, none of them a dashboard defect: one medium (`docs/thinking.md` still describes Python-era thinking counters, `GET /api/stats/thinking`, and coordinator/health Python members that have no Rust owner) and two low (`docs/rust-dashboard-qualification.md` does not mention the frozen Python oracle runner; `tests/tooling/test_release_docs.py` invokes `uv run` without `--frozen` and so rewrites the committed `uv.lock` `requires-python`). Each requires a new bounded plan outside this subsystem.


Unblock audit (routing-selection M003 closed, implementation `dc6ea713`,
`plans/closure/routing-selection/003-status.md`): M003 had no downstream
blocked implementation dependency. The active implementation-plan inventory is
empty; dependency-ready and blocked-work tables are empty. Persistence remains an
active roadmap because its checkpoint tail is unresolved, with M007 rejected on
Pi 5 WAL progress/convergence evidence and no successor registered. Deployment
and packaging has no ready successor. Provider profile metadata C001 and Runtime
Efficiency M001–M003 are closed. No additional existing plan became eligible.


Explicit user direction opens Persistence M008 at baseline `849dfd5fd26afc027fc1f00316dea70d62973a52`. M007's Pi 5/MMC rejection is the hard evidence dependency: the dedicated PASSIVE candidate removed foreground latency but failed WAL progress/convergence. M008 therefore tests a different journaling architecture rather than another checkpoint schedule. The ready plan keeps one connection/gate/worker, compares WAL/NORMAL control with isolated PERSIST/EXTRA candidate databases, and gathers separate Linux worker-write attribution evidence without contaminating the latency corpus. Production remains WAL/NORMAL; positive evidence requires a later ADR/adoption plan, while rejection may justify separately bounded control/outbox/analytics persistence research.


Explicit user direction opens Persistence M010 at baseline `3efd650e63eef4999e450bdef738af9e54971d4b`. M008's rejected PERSIST/EXTRA result and worker-write attribution are the hard evidence basis. M010 is bounded to ownership inventory, durable-outbox/projector/backup/failure design, and an isolated test-only transaction-shape prototype. It does not add a production database, projector, schema migration, API/config surface, or accepted ADR. If a viable boundary survives, ADR-0002 may be created only as proposed; production implementation requires later explicit acceptance and separate milestones.


Explicit user direction opens Persistence M011 at baseline `9c1d86bc17a2a91b2ed8441bf23bd3e80b6603ed`. The accepted M009/M010 technical outcomes are unchanged: M009 closed the first lifecycle-doc drift; M010 rejected the control/outbox/analytics split under the current history/outage contract and proposed no ADR. M011 is restricted to current-authority roadmap/docs status reconciliation plus a targeted guard. It does not reopen storage architecture, retention policy, SQLite tuning, or production behavior.

Shared provider profile contract M001 unblock audit (closed, implementation
`9ac6a131`, `plans/closure/shared-provider-profile-contract/001-status.md`):
searched `plans/implementation/`, `plans/subsystems/`, and the dependency-ready,
active, and blocked registry tables. No registered plan declared shared provider
profile contract M001 as a hard, interface, or operational dependency, and the
blocked-work table has no entry for this subsystem, so nothing was promoted. The
roadmap's only milestone is closed, which closes the roadmap terminal with no
successor. The one gated consumer, CodeGG, lives in a downstream repository and
was recorded as operational: it is unblocked by immutable revision
`9ac6a1318e8db3c034b5ab54987317752d5ffea6`, which it should pin (the crate is
unpublished and carries no semver promise). Per the source plan, CodeGG's product
catalog — like any sibling repository — is not first-party provider authority;
bundled profile facts remain reviewed transcriptions of current provider
documentation.

Shared provider profile contract M002 registration (baseline `e48f021e`,
`plans/implementation/shared-provider-profile-contract/002-opencode-go-current-endpoint-wire-hints.md`):
M002 re-opens the terminal roadmap on evidence, not preference. The M001
reviewed table is a hand transcription of a first-party page that changes; by
2026-10-22 the current first-party endpoint table placed four models the
canonical wire map did not hint, and the live public catalog confirmed that two
of them — `beam-free` and `minimax-m3.1-flash-free` — are served. A downstream
consumer selecting either free route therefore fails closed at
`wire_unresolved`. That is a finding about this repository's shared profile,
not a consumer defect, and it is recorded on the CodeGG side, at that
repository's `CodeGG:plans/closure/harness-lab/evidence/route-audit-20261022.json`
rather than in this one.

M002's own unblock audit: searched `plans/implementation/`,
`plans/subsystems/`, and the dependency-ready, active, and blocked registry
tables. No registered plan declares shared provider profile contract M002 as a
hard, interface, or operational dependency, and the blocked-work table has no
entry for this subsystem, so **M002's registration promotes nothing**. The
consumer that M002 unblocks is CodeGG, which lives in a downstream repository
and consumes an immutable revision; it is unblocked by the M002 **closure**
revision, not by the plan's existence. The M001 audit's statement that the
roadmap closed terminal with no successor was true at that audit point and is
recorded as historical, not rewritten.

M002's scope excludes adding a wire surface: `gemini-4-argon-contributor` is
placed by the first-party table on a Google Generative AI surface that
`eggpool-provider-profile` does not model, so it stays unresolved rather than
being mapped onto an existing surface, and the catalog ids with no first-party
placement stay unresolved for the same reason.
`longcat-2.5-preview-free` is withdrawn upstream and answers HTTP 402; a hint
for an unavailable model is harmless, and restoring its availability is not
this repository's to do.

Unblock audit (deployment-packaging M005 closed, implementation `576b462d`,
`plans/closure/deployment-packaging/005-status.md`): M005 is a polish
corrective to closed M004 with no hard dependencies beyond M004's closed
installer/ownership baseline and no interface/operational dependency on any
sibling repository. Searched `plans/implementation/deployment-packaging/`, the
deployment-packaging roadmap dependency graph, and the ready/active/blocked
registry tables. No registered plan declares M005 as a hard, interface, soft,
or operational dependency, and the blocked-work table has no deployment-packaging
entry. Closure promotes no blocked work and unblocks no future plan. Persistence
M011 remains independently ready and is unaffected. Provider transport, routing
selection, runtime efficiency, shared provider profile contract, and dashboard
remain closed with no successor. No deployment-packaging successor is registered;
future hardening (attestations, system/root distribution, additional targets)
requires new bounded plans.

Unblock audit (on-prem user access M001 conditionally closed, implementation
`ecdc313`, `plans/closure/on-prem-user-access/001-status.md`): searched
`plans/implementation/on-prem-user-access/`, the subsystem dependency graph,
and the ready/active/blocked registry tables. M002's hard M001 credential and
schema dependency is satisfied by the accepted closure and was promoted to
ready. M003 remains blocked on M002 and its stable principal/scope contract;
M004 remains blocked on M003 attribution; M005 on M004 policy gates; M006 on
M005 durable budgets; M007 on M006 and physical qualification. No other
registered plan depends on M001. The M001 Argon2 SBC measurement condition is
carried into M007, so promotion of M002 does not assert physical sizing.


Unblock audit (on-prem user access M006 conditionally closed, implementation
`a3f2d00a`, `plans/closure/on-prem-user-access/006-status.md`): searched
`plans/implementation/on-prem-user-access/`, the roadmap dependency graph, and
the dependency-ready, active, and blocked registry tables. M007's hard M006
dependency is satisfied and it is promoted to ready. Its physical SBC and
ordinary-host measurements remain operational evidence required for M007
closure; they do not block preparatory compatibility and recovery work. No
other registered plan declares M006 as a dependency, so no other plan was
promoted. M005 estimate/global-scope/recovery findings and M001 Argon2 hardware
measurement remain carried conditions.


Unblock audit (on-prem user access M007 conditionally closed, implementation
`a3f2d00a`, `plans/closure/on-prem-user-access/007-status.md`): searched
`plans/implementation/on-prem-user-access/`, the roadmap dependency graph, and
the dependency-ready, active, and blocked registry tables. M001–M007 are
terminal and no successor or downstream plan declares this workstream as a
dependency. No plan was promoted. The physical SBC, exact schema-54 restore,
dashboard parity, M005 budget, and hosted-CI conditions remain visible in the
closure; no named-user capacity claim is supported by the local synthetic run.


Unblock audit (on-prem user access M011 closed,
`plans/closure/on-prem-user-access/011-status.md`): searched
`plans/implementation/on-prem-user-access/`, the roadmap dependency graph, and
the dependency-ready, active, and blocked registry tables. M011 left the
dependency-ready table. At M011's own baseline its hard-dependency note held
(M008 still ready, M009/M010 blocked on it); on integration into this branch,
M008/M009/M010/M013 are all accepted closures, so M012's hard dependency
(M008–M011 accepted closures) is now fully satisfied and M012 stays blocked
solely on its operational requirement (provisioned physical SBC and reference
ordinary Linux target). No plan was promoted: nothing else declares these
milestones as a dependency. M006's recorded browser-parity condition is
satisfied additively here; the immutable M006 record is not retroactively
altered.

Integration note (M011 cherry-picked as `d495d483` from
`feat/auto-20261014-e526194d` onto this branch): the pick's registry and
roadmap edits were reconciled to current truth (M008/M009/M010/M013 already
closed here); the `render/admin.rs` budget-form conflict resolved in favour of
the mode-aware M008 form (the M011 labels predated enforcement modes) while
keeping M011's `on_prem_page`/`scroll_table` structural fixes; the M011 plan
file moved `ready` → `implemented` (activation was skipped in the separate
session — recorded here, not rewritten).

Unblock audit (on-prem user access M012 blocked closure,
`plans/closure/on-prem-user-access/012-status.md`): searched
`plans/implementation/on-prem-user-access/`, the roadmap dependency graph, and
the dependency-ready, active, and blocked registry tables. M012's hard
dependency (accepted M008–M011 closures) is satisfied; the operational
requirement (provisioned physical SBC and reference ordinary Linux target)
is not, so M012 stays blocked and the roadmap stays `active`. The closure
pass lands only the tooling boundary-contract suite
(`tests/tooling/test_on_prem_sbc_qualification.py`, 9 tests) with zero
production diff; no plan is promoted and nothing else declares these
milestones as a dependency. No capacity, latency, Argon2, RSS, WAL, or
named-user claim is accepted. When hardware is provisioned, resume at plan
work packages 2–4 with predeclared gates.

Unblock audit (on-prem user access M012 closed,
`plans/closure/on-prem-user-access/012-status.md`): searched
`plans/implementation/on-prem-user-access/`, the roadmap dependency graph, and
the dependency-ready, active, and blocked registry tables at this commit.
M012's hard dependency (accepted M008–M011 closures) was already satisfied;
the operational requirement is now met with Pi 5 managed evidence
(functional + 3× benchmark + Argon2 + 49 named users + 1/2/4/8 concurrency),
so M012 moves `blocked` → `implemented`/`closed` and the on-prem roadmap
moves `active` → `closed`. This pass lands the runner managed-auth corrective,
two contract tests (11 total), four Pi 5 artifacts, and the `raspberry-pi.md`
envelope with zero production diff. No plan is promoted: nothing else
declares M012 as a dependency, M013 is already closed, and the only ready row
(Persistence M011) is independent and unaffected. The blocked-work table is
now empty. Future hardware-class or higher-concurrency claims require new
bounded plans; this closure record is not to be rewritten.

Unblock audit (on-prem concurrency performance M001 conditionally closed,
`plans/closure/on-prem-concurrency-performance/001-status.md`): searched
`plans/implementation/`, the subsystem dependency graph, and the dependency-
ready, active, and blocked registry tables. No registered plan declares M001
as a hard, interface, soft, or operational dependency. No plan is promoted or
unblocked. On-prem user-access M016 is ready after M014/M015 closure and still
requires final-SHA gates; this optional diagnostic workstream has no edge
to that sequence. The concurrency-performance roadmap remains active for any
future separately scoped controlled-I/O/media/budget work; none is registered.

Unblock audit (on-prem user access M017 closed, `plans/closure/on-prem-user-access/017-status.md`): searched `plans/implementation/on-prem-user-access/`, the roadmap dependency graph, and the dependency-ready, active, and blocked registry tables. M022's sole hard dependency, M017, is closed and its shared client/wire and hard-budget proof interfaces were already stable, so M022 moves `blocked` → `ready`. M020 remains blocked on M019; M021 remains blocked on M020; M023 remains blocked on M022 and its ordinary-server operational evidence. No other registered plan became eligible. M018 and M019 were already independent ready plans. No 49-user, team-capacity, or generated-output cap claim is introduced by this audit.

Unblock audit (on-prem user access M018 closed, `plans/closure/on-prem-user-access/018-status.md`): searched the on-prem implementation plans, roadmap dependency graph, and dependency-ready, active, and blocked registry tables. No registered plan has a hard M018 dependency, so no blocked row is promoted. M019 and M022 remain ready; M020 remains blocked on M019, M021 on M020, and M023 on M022 plus ordinary-server operational evidence. No capacity or generated-output cap claim is introduced.

Unblock audit (on-prem user access M019 closed, `plans/closure/on-prem-user-access/019-status.md`): searched the on-prem implementation plans, roadmap dependency graph, and dependency-ready, active, and blocked registry tables. M020's hard dependencies M017 and M019 are both closed, so M020 moves `blocked` → `ready`. M021 remains blocked on M020. M023 remains blocked on M022 and ordinary-server operational evidence. M022 remains ready; no other plan is promoted and no capacity claim is introduced.

Unblock audit (on-prem user access M020 closed, `plans/closure/on-prem-user-access/020-status.md`): searched the on-prem implementation plans, roadmap dependency graph, and dependency-ready, active, and blocked registry tables. M021's sole hard dependency, M020, is closed, so M021 moves `blocked` → `ready`. M023 remains blocked on M022 and ordinary-server operational evidence; M022 remains ready. No other plan is promoted and no team-capacity claim is introduced.

Unblock audit (on-prem user access M021 closed, `plans/closure/on-prem-user-access/021-status.md`): searched the on-prem implementation plans, roadmap dependency graph, and dependency-ready, active, and blocked registry tables. M022 was already ready after M017 closed and remains ready; M021 was not a prerequisite. M023 remains blocked on hard M022 closure and the operational ordinary-server M002 evidence; M002's tooling readiness does not satisfy that evidence gate. No newly-ready plan is promoted and no team-capacity claim is introduced.

Unblock audit (on-prem user access M022 closed, `plans/closure/on-prem-user-access/022-status.md`): searched the on-prem implementation plans, roadmap dependency graph, and dependency-ready, active, and blocked registry tables. M023's hard M022 dependency is satisfied, but its source-plan stop condition still requires measured ordinary-server Linux with durable SSD/NVMe storage. The M002 tooling/setup slice is conditionally closed; the attested Ubuntu host exceeded the predeclared I/O-pressure gate before qualification collection, so no capacity measurement exists. The available runner is a Darwin MacBook Pro and cannot supply the missing evidence. M023 therefore remains blocked pending an isolated ordinary-server result. No other registered on-prem user-access plan after M023 is eligible; no capacity claim is introduced.

Unblock audit (on-prem concurrency performance M002 conditionally closed,
`plans/closure/on-prem-concurrency-performance/002-status.md`): searched
`plans/implementation/`, the on-prem concurrency and user-access roadmap
dependency sections, and the dependency-ready, active, and blocked registry
tables. No future plan declares M002 as a hard, interface, or soft dependency.
On-prem user-access M023 names ordinary-server evidence as an operational
requirement, but the evidence remains unmeasured and M023 remains blocked on
its hard M022 dependency. No plan was promoted or unblocked. A future isolated
server run remains required before M023 can use M002 as its operational
capacity evidence.

Unblock audit (on-prem concurrency performance M002 closed,
`plans/closure/on-prem-concurrency-performance/002-status.md`): searched
`plans/implementation/`, the on-prem concurrency and user-access roadmap
dependency sections, and the dependency-ready, active, and blocked registry
tables. M023's hard M022 dependency is closed and its named operational M002
requirement is satisfied by the durable-NVMe host matrix and Q009 lifecycle
evidence, so M023 moves `blocked` → `ready`. No other registered future plan
declares M002 as a hard, interface, or soft dependency. M001 remains
conditionally closed; no production storage optimization is authorized by
this evidence.


Unblock audit (on-prem user access M023 conditionally closed,
`plans/closure/on-prem-user-access/023-status.md`): searched
`plans/implementation/`, the on-prem user-access roadmap dependency graph,
and the dependency-ready, active, and blocked registry tables. M023 has no
registered successor or downstream plan, so no future work is newly
unblocked and no status promotion is required. Its ordinary-Linux
post-change performance comparison remains a closure condition, not a
dependency for any registered plan. No capacity claim is introduced.

M023 performance closure audit (`plans/closure/on-prem-user-access/023-performance-qualification.md`, baseline `83c0779a`): the modified release binary passed its 27-run no-rule ordinary-server matrix and three active-throttle runs on the attested Ubuntu/NVMe host. Reviewed the on-prem implementation plans, subsystem dependency graph, and dependency-ready, active, and blocked registry tables. M023 has no registered successor or downstream plan; no future work is newly unblocked, no blocked row is promoted, and no other plan status changes. The on-prem user-access roadmap is closed with its historical closure records retained. No capacity SLA is introduced.

Unblock audit (Tool Integration M002 closed, implementation `df2f6bb0`,
`plans/closure/tool-integration/002-status.md`): reviewed the tool-integration,
embedding-routing and retrieval-interoperability implementation plans, their
roadmap dependency graphs, and the dependency-ready, active and blocked
registry tables. M003's M002 dependency is satisfied, but its supported
Eggsearch session/transport and live `tools/call` qualification remains
unsatisfied, so M003 stays blocked. M004 remains blocked on M003 closure and
coordinator/IR qualification. E001 remains blocked on a qualified live local
embedding provider; R001 remains blocked on M003 and backend-enforced document
ACL/delegation evidence. No plan is promoted by this audit.

Embedding Routing E001 readiness audit (baseline `c61a31a`): ADR-0008 is
accepted, and the local Ollama 0.17.7 `nomic-embed-text:latest` endpoint
completed a two-input OpenAI-compatible embeddings request with two ordered,
finite 768-dimensional vectors and usage. This supplies the plan's live
provider/model contract gate, not EggPool implementation evidence. E001 moves
from blocked to ready; its roadmap moves from proposed to active. The tool
integration and retrieval plans have no hard dependency on E001.

Embedding Routing E001 activation audit: E001 is the only registered plan in
its subsystem and its hard ADR-0008 and live-provider gates are satisfied.
It moves from ready to active to implement the public endpoint; no dependency
of the tool-integration or retrieval workstreams is changed.

Tool Integration M004 readiness audit (baseline `a3563c1`): M003's software
capability is conditionally closed; its only remaining condition is physical
SBC footprint/contention evidence. ADR-0007 is accepted. The repository
provides the bounded completed-call IR (`CanonicalToolCallAccumulator` and
`CompletedToolCall`), a generation-owned `GenerationLease`, the shared
`execute_endpoint_attributed` coordinator path, and request principal
attribution. The M004 first work package will expose a crate-private M003
tool-invocation service for reuse without routing through HTTP. The local
Eggsearch fixture/live service and Ollama models are available; deterministic
model behavior will be supplied by M004's test fixture. M004 moves from
blocked to ready. The SBC operational condition does not change the M003
software interface used by M004.

Historical Tool Integration M004 activation audit: M004 was the remaining
active milestone after its M003 software dependency and ADR-0007 decision were
satisfied. It is now conditionally closed; see
`plans/closure/tool-integration/004-status.md` for implementation and live
qualification evidence.

M012 and M014 implementation audit (2026-12-03, baseline `941b5403504701fa3b8b6fefe12fbd184d3d92cb` plus the uncommitted change set): searched the public-deployment roadmap, both implementation plans, and the ready, active, and blocked tables. M012 and M014 are implemented on this working tree and leave the ready and blocked tables respectively; neither is closed, because closure needs a commit and a closure record. M014's only hard dependency, M012, is satisfied. The blocked-work audit promotes nothing new: public-deployment M008 keeps its operational hardware dependency, M010 keeps its operator-billing-service evidence dependency, and the already-ready M011 and M013 are unaffected. The implementation also corrected a pre-existing member-authorization gap that the milestone's own member surface exposed: the middleware member account-surface predicate omitted `/account/billing/`, so every member money write was refused with `403` before its handler ran; the arm is restored and both directions are guarded in `rust/tests/billing_payments.rs`.

M015 implementation and closure audit (2026-12-03, baseline `941b5403504701fa3b8b6fefe12fbd184d3d92cb` plus the uncommitted change set): searched the public-deployment roadmap, the M015 implementation plan, and the ready, active, and blocked tables. M015 is implemented and closed through `plans/closure/public-deployment/015-status.md`; ADR-0017 is accepted and implemented as written, with one additive migration (v79), the fixed eight-page vocabulary stored as overrides with no new configuration leaf, a cached public stats projection that is off by default and selects no provider, account, cost, byte, error-text, or identity column, an additive default-hidden plan listing flag, the signup pages moved onto the public shell with every registration gate unchanged, and a CSRF-checked, administrator-fenced, audited console editor. The closure also found and fixed a medium defect before publication: the per-model projection published the catalog's shared `__deprecated__` bucket as a model, so the projection now excludes that bucket from the per-model rows and from the distinct-model count while its traffic still counts in the published totals, with a Rust regression and a tooling guard over the SQL constants. The blocked-work audit promotes nothing new: public-deployment M008 keeps its operational hardware dependency and M010 keeps its operator-billing-service evidence dependency, and the already-ready M011 and M013 are unaffected. The public-deployment roadmap moves `active` to `closing`. No plan outside this subsystem declares M015 as a dependency, so no other milestone changed status.

M016 implementation and closure audit (2026-12-03, baseline `941b5403504701fa3b8b6fefe12fbd184d3d92cb` plus the uncommitted change set): searched the public-deployment roadmap, the M016 implementation plan, and the ready, active, and blocked tables. M016 is implemented and closed through `plans/closure/public-deployment/016-status.md`; ADR-0018 is accepted and implemented as written, with a profile-aware front-door gate in `rust/src/server/middleware.rs`, a front-door handler in `rust/src/server/public_site.rs` that serves the public landing page to a visitor and the dashboard overview to a signed-in operator session, an apex mounted exactly once on mutually exclusive branches, a member treated as a visitor at the apex, and a rejected session served the public page. No configuration leaf, migration, or stored state was added: the deployment profile remains the only switch. The console keeps its address, its navigation, and its query semantics, and a `local` instance is behaviourally identical, including the 303 to `/login` for an anonymous browser at the root. The blocked-work audit promotes nothing new: public-deployment M008 keeps its operational hardware dependency and M010 keeps its operator-billing-service evidence dependency, and the already-ready M011 and M013 are unaffected. The public-deployment roadmap stays `closing`. No plan outside this subsystem declares M016 as a dependency, so no other milestone changed status.

M017 implementation and closure audit (2026-12-03, baseline `941b5403504701fa3b8b6fefe12fbd184d3d92cb` plus the uncommitted change set): searched the public-deployment roadmap, the M017 implementation plan, and the ready, active, and blocked tables. M017 is implemented and closed through `plans/closure/public-deployment/017-status.md`; ADR-0019 is accepted and implemented as written, with a code-owned documentation module compiled into the binary over a fixed six-topic vocabulary, seven exact public paths in the profile-aware predicate, an hourly series over the same fixed 24-hour window rendered as a server-generated inline SVG chart with a summary sentence and a freshness line, a token-driven public stylesheet, and a public content security policy that forbids script by default. No configuration leaf, migration, or stored state was added, the stored page vocabulary stays at eight slugs, and `local` mounts none of it. The closure found and fixed two defects before publication: the landing page showed "Quickstart" twice with different destinations, so the code-owned topic is now titled "Endpoint quickstart" with a permanent guard comparing every topic title against every stored page title; and the measured gap between the statistics freshness line and the chart heading was 0 pixels, which the freshness rule now opens to 20. The unknown-topic status difference is inherited gate behaviour under the no-prefix-rule decision and is recorded in the closure rather than papered over. The blocked-work audit promotes nothing new: public-deployment M008 keeps its operational hardware dependency and M010 keeps its operator-billing-service evidence dependency, and the already-ready M011 and M013 are unaffected. The public-deployment roadmap stays `closing`. No plan outside this subsystem declares M017 as a dependency, so no other milestone changed status.

M018 implementation and closure audit (2026-12-04, baseline `abbc3966` plus the uncommitted change set): searched the public-deployment roadmap, the M018 implementation plan, and the ready, active, and blocked tables. M018 is implemented and closed through `plans/closure/public-deployment/018-status.md`; ADR-0020 is accepted and implemented as written, with the console theme system moved to a shared crate-level module at `rust/src/theme.rs`, a public palette projected from the console tokens that already carry each role, contrast floors checked against the page, the surface, and the alternate surface, a colour moved only when it would ship unreadable, the theme replacing the operating-system colour preference as the palette source, the chart's categorical series palette deliberately left unthemed while its axis, grid, and legend take the theme colours, an explicit operator branding colour kept authoritative and readability-checked the same way, and the console form-control rule carrying zero specificity so that a bare control still receives the theme. The closure found and fixed five defects before publication: the dark-mode accent failed contrast, the chart axis text was eleven pixels, the console form controls were unstyled, the editor's inherited-baseline hint named a colour the page did not render, and the registration surface rendered outside the themed control scope, which the stylesheet now scopes to `.site-main`. No configuration leaf, migration, or stored state was added: `dashboard.theme` is the only switch, and a `local` instance is behaviourally identical, including the sign-in handoff at the root. The blocked-work audit promotes nothing new: public-deployment M008 keeps its operational hardware dependency and M010 keeps its operator-billing-service evidence dependency, and the already-ready M011 and M013 are unaffected. The public-deployment roadmap stays `closing`. No plan outside this subsystem declares M018 as a dependency, so no other milestone changed status.

M019 implementation and closure audit (2026-12-04, baseline `abbc3966` plus the uncommitted change set): searched the public-deployment roadmap, the M019 implementation plan, and the ready, active, and blocked tables. M019 is implemented and closed through `plans/closure/public-deployment/019-status.md`; ADR-0021 is accepted and implemented as written, and it supersedes ADR-0020 decision 12 only — its no-migration and no-stored-state rule for the public surface — leaving ADR-0020 decisions 1 through 11 in force, so the M018 theme guard is revised where that one decision was recorded rather than the record itself. The public appearance becomes operator-stored state on the existing public site singleton through one additive migration (v80) that gives it a theme column and one nullable colour column per palette role, with no configuration leaf and no second store, so the appearance and the copy are one override set, one audit row, and one revision; the stored theme name resolves through the same bundled catalogue the console uses and inherits the console's theme when it is absent, an unknown name is refused on write and normalised on read, and every stored colour is projected through the same readability derivation the theme's own colours go through, so a colour that would ship unreadable is moved and one that already clears its floor is rendered exactly as chosen. The public surface is rebuilt as a code-owned pixel design system whose geometry carries the aesthetic rather than a fixed palette, so it reads correctly in all fifty bundled themes, light ones included, and whose landing page carries a hero, a terminal panel, a technical ticker, the request-path pipeline, a transparency statement, and the documentation grid, with CSS-only stepped motion declared inside a reduced-motion guard so the static rendering is the default. The closure found and fixed four defects before publication: the documentation card grid lost its section wrapper and rendered as one column; the `--site-raise` custom property was declared outside the `:root` block, so every panel's box-shadow resolved to `none`; the entrance stagger left the hero copy invisible at first paint, so the motion was reduced to the marquee, the caret, and the pipeline flow; and the hero actions stacked. The landing page reads no statistics, so the fixed 24-hour window, the disclosure-safe projection, and the per-peer read budget are unchanged, and the transparency statement is code-owned because it describes the disclosure boundary itself. No configuration leaf, no public route, and no widened disclosure were added: the stored page vocabulary stays at eight slugs, the documentation vocabulary at six code-owned topics, the public route set and its three gates are unchanged, no public page carries a script or a third-party asset, and a `local` instance is behaviourally identical. The blocked-work audit promotes nothing new: public-deployment M008 keeps its operational hardware dependency and M010 keeps its operator-billing-service evidence dependency, and the already-ready M011 and M013 are unaffected. The public-deployment roadmap stays `closing`. No plan outside this subsystem declares M019 as a dependency, so no other milestone changed status.

M020 implementation and closure audit (2026-12-04, baseline `abbc3966` plus the uncommitted change set): searched the public-deployment roadmap, the M020 implementation plan, the M020 closure record, and the ready, active, and blocked tables. M020 is implemented and closed through `plans/closure/public-deployment/020-status.md`; ADR-0022 is accepted and implemented as written, and it supersedes ADR-0021 decision 2 only — leaving ADR-0021 decision 3, the rule that a colour clearing its floor is emitted unchanged, in force, which is why the new 12% saturation cap is scoped to theme-projected neutrals and never to a stored colour. The public surface stops inheriting a palette designed for a dense console: `rust/src/theme.rs` owns a code-owned default palette, the stored theme gains a third state so `console` becomes an explicit choice and an unknown name normalises to the public default rather than to the console's theme, and one derivation still serves both the default table and every bundled theme. The stylesheet is rebuilt around a type system split by role, three elevation tiers with the raised tier capped at four elements, a band rhythm, a single scrolling navigation row, a visible focus ring, a skip link, and 44px targets, and the landing page is rebuilt around a raised hero and a labelled request/response example, a specification strip, the request-path pipeline, the transparency section, and a four-column footer. The closure found and fixed four defects before publication: the designed card surface measured 1.148:1 against its own canvas, a hundredth under the 1.15 hairline floor, so the derivation silently substituted the lighter chip step and the designed surface never rendered — the surface is now moved to `#212427` and a test asserts the served palette equals the designed table rather than merely clearing its floors; the derivation discarded the designed control boundary, which the seed destructure swallowed, and rebuilt it by lifting the hairline, so the page served `#5e6265` where the table said `#5e6973`, now seeded from its own role with theme output unchanged because a console theme carries one border token for both roles; the stylesheet's inert `:root` fallback disagreed with the derivation output, and the fallback guard now compares every designed role rather than the canvas alone; and the technical ticker was cropped mid-word at both edges, which now fades in the surface colour so the crop reads as a continuation. The closure also records three things it does not claim: a live public model catalogue stays deferred because listing model identifiers before authentication is a disclosure decision rather than a presentation one, the band grounds are contained rather than full-bleed because a `100vw` bleed needs either `overflow-x:hidden`, which would mask the horizontal-overflow check, or `clip-path`, which clips focus rings and table scrolling, and the narrow-viewport behaviour is evidenced structurally rather than by a rendered 390px capture because this Browser provider has no viewport control and the site refuses to frame itself. ADR-0022's Option C rejection is recorded there with a correction rather than repeated: the two branding colour leaves do not carry a configured default, so the designed accent does render on an unconfigured instance, and the rejection rests on its other ground. No migration, no configuration leaf, and no second store were added, the stored page vocabulary stays at eight slugs, the documentation vocabulary at six code-owned topics, the public route set and its three gates are unchanged, no public page carries a script or a third-party asset, and a `local` instance is behaviourally identical. The blocked-work audit promotes nothing new: public-deployment M008 keeps its operational hardware dependency and M010 keeps its operator-billing-service evidence dependency, and the already-ready M011 and M013 are unaffected. The public-deployment roadmap stays `closing`. No plan outside this subsystem declares M020 as a dependency, so no other milestone changed status.

M021 implementation and closure audit (2026-12-04, baseline `d2559775` plus the uncommitted change set): searched the public-deployment roadmap, the M021 implementation plan, the M021 closure record, and the ready, active, and blocked tables. M021 is implemented and closed through `plans/closure/public-deployment/021-status.md`; ADR-0023 is accepted and implemented as written, and it extends ADR-0017 decision 7 instead of superseding that record, because a listed plan now publishes an offer its author chose to publish. Plan authoring moves into the console without moving the authority: `/admin/plans` gains a create form and a per-plan edit form, both posting to handlers that pass the CSRF check and the administrator fence and then call `CommercialPlanService` under `with_browser_admin_session`, so validation, the `plan.create`/`plan.update` audit rows, and the version bump stay single-sourced with `eggpool users plan create|update`, and the console's limit textarea accepts exactly the CLI's `parse_limit_spec` grammar and round-trips a stored plan through it. The public projection is narrower than the tables it reads: `listed_plans` selects neither `policy_profile_id` nor `enforcement`, a spend cap is worded as a usage cap so no visitor reads it as a charge, and `public_rates` aggregates the highest `billing_tariff_revisions` revision per `model_id` alone and never selects `provider_id` — the highest component is published with an upper-bound marker when providers disagree, because routing is load-based and a visitor cannot choose a cheaper provider. Both reads run per public request, so an edit is live on the next request, and neither is cached, so the 60-second statistics cache and the per-peer read budget are untouched. No migration, no configuration leaf, and no second store were added, the stored page vocabulary stays at eight slugs, the documentation vocabulary at six code-owned topics, the public route set and its three gates are unchanged, no public page carries a script or a third-party asset, and a `local` instance is behaviourally identical. The blocked-work audit promotes nothing new: public-deployment M008 keeps its operational hardware dependency and M010 keeps its operator-billing-service evidence dependency, and the already-ready M011 and M013 are unaffected. The public-deployment roadmap stays `closing`. No plan outside this subsystem declares M021 as a dependency, so no other milestone changed status.

M022 implementation and closure audit (2026-12-04, baseline `d2559775` plus the uncommitted M021 and M022 change sets): searched the public-deployment roadmap, the M022 implementation plan, the M022 closure record, and the ready, active, and blocked tables. M022 is implemented and closed through `plans/closure/public-deployment/022-status.md`; ADR-0024 is accepted and implemented as written, and it extends ADR-0017's statistics decision and ADR-0019's page description with a second window and a second source without superseding either record. `/site/stats` publishes two labelled windows and never blends them: the week is aggregated from `usage_rollups` over every key dimension except the model, and the day keeps the request-backed queries unchanged, because the aggregate store carries sums and counts rather than a distribution and therefore cannot produce the median or the 99th-percentile time to first token the page already published. The design constraint was that no published fact be removed, which is what forbade both simpler options — everything on the rollups loses the percentiles, everything on `requests` turns a public page into a seven-day raw scan of the table the aggregate store exists to avoid. Three ratio-style facts are defined rather than implied: cache read share as cache-read tokens over input plus cache-read, never called a hit rate because providers disagree about whether an input count already includes a cache read; a model's share as its requests over the week's requests; and output tokens per second over summed upstream latency. The page gained no parameter: there is no period, granularity, or share toggle, so ADR-0017's fixed-window rule becomes two fixed windows, and a guard fails a handler that reads a query value. The chart renderer was decoupled from one struct so the day and the week share one geometry implementation, and the closure found that the day's hourly chart had been orphaned by the rewiring and restored it as a published view rather than deleting it. No migration, no configuration leaf, no stored state, no new route, and no CSS change were required: the week reuses the existing metric, table, and chart vocabulary. The blocked-work audit promotes nothing new: public-deployment M008 keeps its operational hardware dependency and M010 keeps its operator-billing-service evidence dependency, and the already-ready M011 and M013 are unaffected. The public-deployment roadmap stays `closing`. No plan outside this subsystem declares M022 as a dependency, so no other milestone changed status.

M023 implementation and closure audit (2026-12-04, baseline `d2559775` plus the uncommitted M021, M022, and M023 change sets): searched the public-deployment roadmap, the M023 implementation plan, the M023 closure record, and the ready, active, and blocked tables. M023 is implemented and closed through `plans/closure/public-deployment/023-status.md`; ADR-0025 is accepted and implemented as written, and it extends ADR-0019's page description with the metadata a page needs to be describable without moving any disclosure boundary. Every public page now states a meta description built from its own stored subtitle, the branding intro, or its title, and a canonical link plus the Open Graph and Twitter tags appear only inside `render_shell`'s `page.path.zip(site.origin.as_deref())` match, so a page without an origin publishes its description alone rather than a guessed URL. The origin is `ServerState::public_origin`, a projection of `[registration].base_url` with the trailing slash removed and any whitespace or control character treated as undeclared — the leaf already existed because a verification link must not be built from the caller-controlled `Host` header, and a canonical has the same reason. `/site/robots.txt` and `/site/sitemap.xml` joined the operator-public gate as exact literals in `is_public_site_path`, never in `is_unconditionally_public`, and a `local` instance mounts neither; robots allows `/site` and disallows the root so the console, the API, and the asset routes are excluded by the root rather than named, the sitemap is generated from `PAGE_SLUGS` plus `topic_path` so it cannot drift from the mounted routes, and it answers `404` without an origin because a sitemap of relative URLs is invalid. Documentation and landing-page examples now carry a `{origin}` token that the renderer substitutes, so the placeholder domain is gone from the source and an instance that declared no origin shows a visible stand-in; `EffectivePage` gained the slug it was already keyed by, so a canonical is read from the copy rather than guessed from a title. The favicon fallback is a code-owned digest on the existing `/site/static/favicon/{digest}` route because `img-src 'self'` would refuse an embedded `data:` icon, so the content security policy is unchanged. No migration, no configuration leaf, no stored state, and no widened disclosure were added: the stored page vocabulary stays at eight slugs, the documentation vocabulary at six code-owned topics, and no request header, query value, or visitor-supplied path reaches a published URL. The blocked-work audit promotes nothing new: public-deployment M008 keeps its operational hardware dependency and M010 keeps its operator-billing-service evidence dependency, and the already-ready M011 and M013 are unaffected. The public-deployment roadmap stays `closing`. No plan outside this subsystem declares M023 as a dependency, so no other milestone changed status.
