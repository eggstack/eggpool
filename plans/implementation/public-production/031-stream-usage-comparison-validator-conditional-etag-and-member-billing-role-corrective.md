# Public Production Milestone 31 — Stream usage, comparison validator, conditional ETag, and member billing role corrective (cycle 5)

Status: implemented

Repository baseline: `dafc4c536c156bea69d9517d706e65209c6abc62` (branch `feat/auto-20261217-281a7a49`), schema head v90 SQLite and v91 PostgreSQL.

Source roadmap:

- `plans/subsystems/public-production-roadmap.md#milestone-31--stream-usage-comparison-validator-conditional-etag-and-member-billing-role-corrective-cycle-5`
- `plans/subsystems/public-production-roadmap.md#milestone-30--streaming-handoff-public-surface-freshness-and-embedded-serve-corrective-cycle-4`

Improvement references (corrective plan; original plans and closures):

- `plans/implementation/public-production/030-streaming-handoff-public-surface-freshness-and-embedded-serve-corrective.md` and `plans/closure/public-production/030-status.md`
- `plans/implementation/public-production/029-coordinator-cancellation-billing-ledger-and-public-surface-corrective.md` and `plans/closure/public-production/029-status.md`
- `plans/implementation/public-production/015-financial-atomicity-replay-and-hold-expiry-corrective.md` and `plans/closure/public-production/015-status.md`

Long-term requirements:

- `plans/000-long-term-specification.md#2-end-state-invariants-normative` — invariants 4, 13, and 14 keep settlement evidence, fail-closed public gates, and truthful public facts intact.
- `plans/000-long-term-specification.md#5-performance-posture` — no capacity claim changes.
- `plans/001-terminology-and-domain-model.md` — keep coordinator, public-surface, billing, and member-surface vocabulary.

Applicable ADRs:

- Accepted: `plans/adrs/ADR-0016-member-directed-spend-order-and-funding-source-rate-tiers.md` — the member spend preference is a member self-service write.
- Accepted: `plans/adrs/ADR-0014-billing-settlement-record-and-endpoint-contract.md` — settlement remains tied to a completed logical request; no settlement policy changes.
- Accepted: `plans/adrs/ADR-0042-shared-persistence-contract-with-interchangeable-backends.md` and `plans/adrs/ADR-0043-multi-instance-public-serving-over-shared-postgresql.md` — no persistence or coordination contract changes.
- Accepted: `plans/adrs/ADR-0039-public-serving-concurrency-is-a-capacity-fact.md` and `plans/adrs/ADR-0040-public-serving-concurrency-supports-no-change.md` — measured ceilings and runtime flavour remain unchanged.

Primary class: infrastructure

## 1. Objective

Correct the four evidence-backed defects found in the fifth post-M030 bug-hunt cycle: apply the full observed usage shape when a cancelled, interrupted, or midstream-failed stream folds midstream usage; fold the complete published-model vocabulary into the comparison-page validator; use the strict shared conditional-validator semantics for the authenticated integration-profile ETag; and enforce the member role boundary consistently for the member billing panel and all six member money POST handlers. Land path-level regression coverage with no schema, migration, configuration leaf, protocol, route, runtime, transport-ceiling, provider, settlement-policy, or capacity-claim change.

## 2. Why this milestone is ready

M009 and M015–M030 are implemented and closed. The streaming finalization/usage paths, public comparison page and validator family, integration-profile endpoint, and member billing surfaces are stable and bounded. Every finding F36–F39 in `bugs.md` was reproduced against `dafc4c53`. Each repair is locally scoped and testable with existing deterministic streaming providers, public-site fixtures, authenticated router tests, and the existing member HTTP billing fixture. No schema migration, new configuration leaf, accepted-ADR change, external service, or live PostgreSQL cluster is required. The fifth cycle is the last cycle in the requested bug-hunt loop; completion is this corrective pass.

## 3. Current implementation evidence and unclosed findings

This corrective plan closes the following findings recorded in `bugs.md`. Each finding names why earlier verification missed it:

- **F36 (low) — Cancelled/interrupted streams fold only part of the observed usage.** `rust/src/coordinator/streaming/execution.rs::fold_midstream_usage` copies only `input_tokens`, `output_tokens`, and `cache_counter_status`. Terminal streaming paths (`streaming/terminal.rs::success_terminal_data` and `effects_midstream_data`) and the finite path (`finite.rs::success_data`) copy the full usage shape: cache read/write, reasoning, cached-input components, and the three reported counters. A stream that has decoded a provider usage frame and then loses its downstream before terminal storage records zero cache/reasoning and missing reported fields, while `cache_counter_status` can claim `reported`; the rare local-midstream fallback records no observed usage at all. `stream_client_cancellation_after_usage_still_bills_observed_tokens` (`rust/tests/coordinator_c008.rs`) uses `usage_without_terminal()`, which carries only prompt/completion/total, and asserts only input/output tokens. Settlement prices only `Completed` outcomes, so no billing amount changes, but durable request rows and derived usage projections are incomplete.
- **F37 (medium) — Comparison page validator omits the rendered published-model vocabulary.** `rust/src/server/public_site.rs::comparison_options` renders one `<option>` for every entry of `PublishedModels::published_model_ids` in operator order, while `stamp_comparison` folds only the selected `first` and `second` ids, facts, and benchmarks. Adding, removing, or reordering another published model changes the comparison HTML without changing its validator, so a client holding the previous ETag receives a stale `304`. The existing comparison-validator test changes only the selected pair, and the offering-change validator test covers `/site/models` rather than `/site/models/compare`.
- **F38 (low) — Integration-profile conditional GET accepts malformed validators.** `rust/src/server/health.rs::integration_profile` reads only the first `If-None-Match` header and strips any number of `W/` prefixes and quotes with `trim_start_matches`/`trim_matches`. Malformed forms such as `""<revision>""` or unquoted `<revision>` match and return `304`; `*` never matches; later header lines are ignored. The strict public-page comparator (`rust/src/server/public_site.rs::if_none_match_matches`) requires one quoted tag, accepts an optional single `W/`, handles `*`, and reads every header value. The integration-profile test checks only a well-formed exact ETag.
- **F39 (medium) — Member billing panel and money writes do not consistently enforce the member role.** `rust/src/server/dashboard/admin.rs::my_account_page` always calls `member_billing_panel`, which calls `BillingService::spend_preference`; the ledger read filters `users.role = 'member'` (`rust/src/db/domains/billing_ledger.rs`). An administrator opening `/my-account` with `allowance_accounting = true` therefore receives `degraded("balance unavailable")` (`503`). Separately, `set_member_overflow`, `member_topup_checkout`, `member_plan_checkout`, `member_consent_submit`, and `member_auto_topup` lack the `session.role != "member"` gate already present in `set_member_spend_preference`: admin sessions with valid CSRF can write consent/settings rows or generate self-scoped checkout links, and the overflow write fails indirectly through the role-filtered ledger query. The member HTTP fixture enables accounting but signs in only members; admin-account tests run without accounting.

The reload-classifier completeness candidate was reviewed and ruled out: `rust/src/config_reload_policy.rs::schema_paths()` serializes `Config::default()` and `rust/tests/runtime_lifecycle_r005.rs::serialized_schema_projection_is_the_coverage_guard` asserts exact equality with `FIELD_DISPOSITIONS`; `rust/src/config.rs` has no `skip_serializing_if` and skips only retired fields.

## 4. Invariants that must not regress

- A stored stream terminal remains authoritative over cancellation; cancellation before terminal evidence still records `ClientCancelled`/`Interrupted`, and settlement still posts only for `Completed` logical requests with the existing required-count guard.
- Usage folding applies the same bounded values and field semantics as the terminal paths; `None` usage keeps existing `not_reported`/`unknown_format` behavior per constructor, and no token value is fabricated or unbounded.
- Public pages remain visitor-independent, server-rendered, and conditional; validators fold every rendered stored-state input and no session/per-request state, and `PUBLIC_PRESENTATION_REVISION` tracks renderer/server changes.
- Conditional response semantics stay strict and shared: only one quoted tag (optional `W/`) or `*` matches, each comma-separated item and every header line is examined, and malformed input is ignored rather than producing a stale `304`.
- Member money surfaces remain self-scoped from the session and CSRF-protected; all six member money POSTs require an active member session, the member panel renders only for members, and member behavior is unchanged.
- No schema, migration, checksum, configuration leaf, route, protocol, dependency, runtime flavour, transport ceiling, provider architecture, settlement policy, capacity claim, historical closure/evidence, accepted ADR, or `scripts/qualification_sbc.py` change lands.

## 5. Scope

### In scope

- One shared streaming usage-field application helper for terminal constructors and cancellation/midstream folds, with a full-usage cancellation regression.
- Published-model vocabulary folding in `stamp_comparison`, recomputed presentation revision, and a comparison offering-membership validator regression plus tooling guard.
- Reuse of the strict conditional validator in `integration_profile`, with malformed/weak/star/list regression coverage.
- Member-only rendering of the member billing panel and a consistent member role gate on all six member money POSTs, with an admin-session regression.
- Small documentation clarifications for the member-only billing boundary.
- Registration updates for M031, its closure record, and closure citation tooling.

### Explicitly out of scope

- No new ADR, schema, migration, configuration leaf, CLI option, route, protocol, or public API shape.
- No change to accepted R004 failed-generation residency, malformed-usage tolerance, wire codec semantics, settlement policy, tariff/ledger math, or public-statistics periods.
- No change to the public pixel/CSS/palette and no new member form field or account selection.
- No new caching layer, validator state, route allowlist change, or capacity claim.

## 6. Required production changes

- **Streaming usage field consistency (F36):** in `rust/src/coordinator/streaming/terminal.rs`, add one internal helper that applies a `CanonicalUsage` to a `FinalizationData` with the exact bounded mapping already used by `success_terminal_data`/`effects_midstream_data` (input/output, cache read/write with creation fallback, reasoning, cache counter status, cached-input components, and input/output/total reported counters). Use it from `success_terminal_data`, from `effects_midstream_data` when usage exists, from `local_midstream_data` when usage exists (preserving its existing defaults when no usage exists), from `execution.rs::fold_midstream_usage`, and from the streaming coordinator's successful-data builder where it duplicates the same assignments. Do not change `FinalizationOutcome`, settlement gating, or terminal-storage ownership.
- **Comparison validator vocabulary (F37):** in `rust/src/server/public_site.rs::stamp_comparison`, fold every entry of `self.published_model_ids` in order, including its identifier and percent-encoded option value (and the selected marker dependency on `first`/`second`, which is already folded). Keep rendered HTML unchanged. Recompute `PUBLIC_PRESENTATION_REVISION` from the normalized presentation sources after editing `rust/src/server/public_site.rs`.
- **Strict conditional validator reuse (F38):** expose the strict `if_none_match_matches`/tag comparator in `rust/src/server/public_site.rs` to the server module (or add a narrow sibling helper in the same owner) and use it in `rust/src/server/health.rs::integration_profile`. Preserve the profile body, `ETAG`, `CACHE_CONTROL`, and `CONTENT_TYPE` headers; keep the public-page behavior identical and the tooling `IF_NONE_MATCH` markers present.
- **Member billing role boundary (F39):** in `rust/src/server/dashboard/admin.rs::my_account_page`, render `member_billing_panel` only when `session.role == "member"` (empty section otherwise, matching accounting-off behavior). In `rust/src/server/dashboard/billing.rs`, add the same `session.role != "member"` `403` (`Member access required.`) check after CSRF validation in `set_member_overflow`, `member_topup_checkout`, `member_plan_checkout`, `member_consent_submit`, and `member_auto_topup`, matching `set_member_spend_preference`; keep the session-derived account and existing form validation for members.

## 7. Ordered work packages

### Work package A — Complete streaming usage folding (F36)

Intent: a cancelled, interrupted, or locally failed stream records every usage fact the provider already reported, exactly as a terminal stream does.

Required changes: one shared usage-application helper in `streaming/terminal.rs`; use it in all streaming terminal/midstream constructors and both cancellation/drop folds.

Acceptance evidence: a new cancellation fixture with cache-read and reasoning details records the durable row's cache/reasoning/reported counters and consistent cache status; existing cancellation and terminal usage tests remain green; settlement behavior is unchanged.

### Work package B — Comparison validator covers the published vocabulary (F37)

Intent: changing the published model set or order invalidates the comparison page's conditional validator even when the selected pair is unchanged.

Required changes: loop over `published_model_ids` in `stamp_comparison` and fold each option's rendered id/value; recompute the presentation revision; extend the validator tooling guard.

Acceptance evidence: adding a third published model while the default pair stays fixed changes the comparison ETag, renders the new option, and makes the old ETag answer `200`; existing pair/benchmark validator tests remain green.

### Work package C — Shared strict integration-profile ETag handling (F38)

Intent: the authenticated profile endpoint follows the same conditional request semantics as public conditional pages.

Required changes: call the strict comparator with every `If-None-Match` value; preserve well-formed exact/weak matches and add `*` support.

Acceptance evidence: exact and weak quoted tags and `*` return `304`; comma-separated lists with a matching tag return `304`; double-quoted and unquoted malformed forms return `200`; existing profile determinism and secret-free checks remain green.

### Work package D — Member billing role boundary (F39)

Intent: the member billing panel and the six member money writes are member-only, so an administrator's account page works under accounting and no member-shaped write is accepted from a non-member session.

Required changes: conditionally render the panel for member sessions; enforce the member role after CSRF in all six handlers.

Acceptance evidence: an admin session gets `200` at `/my-account` with accounting enabled and no billing forms; each member money POST returns `403` with valid CSRF and writes no consent/settings row; existing member money tests still return their original redirects and persist their rows.

### Work package E — Documentation, planning records, and closure (F36–F39)

Intent: the corrected member boundary is documented, and the milestone closes with reproducible evidence.

Required changes: clarify the member-only panel and `403` write boundary in `architecture/deep-dive-billing.md` (and align the matching member-surface sentence in `docs/api-reference.md` if needed); register M031 in the public-production roadmap and registry; register `plans/closure/public-production/031-status.md` in `tests/tooling/test_closure_record_citations.py`.

Acceptance evidence: release-doc validation passes, the closure record has the twelve required sections with exact results, and no critical/high finding or open corrective plan remains.

## 8. Failure, cancellation, restart, contention semantics

- **Streaming fold:** cancellation and drop still hand one retained finalization command to the supervisor; the fold now writes every observed usage field before handoff. A stored terminal still bypasses the midstream fold, and settlement still requires `Completed`, so no duplicate settlement or charge change occurs.
- **Comparison validator:** folding remains request-local and deterministic; no new cache, lock, or read acquisition. A changed offering membership/order produces a different validator and revalidation rather than a stale `304`.
- **Conditional GET:** malformed or non-matching `If-None-Match` serves the full profile with the stable current ETag; a matching weak/strong tag or `*` returns bodiless `304` with the same cache headers. No authentication or body generation change.
- **Member role checks:** CSRF is validated before the role gate, matching the existing spend-order order; a refused non-member request performs no ledger, consent, or settings write. The admin account page skips the member-only spend-preference query entirely, avoiding the previous `503` under accounting; member panel reads and writes keep the existing session-scoped behavior and concurrency/transactions.
- **Restart/contention:** no durable schema or process state changes; existing WAL, SQLite/PostgreSQL, and restart behavior are unaffected.

## 9. Compatibility and migration

No schema, migration, checksum, configuration leaf, route, protocol, dependency, runtime, or API shape change. Comparison-page ETags change because the validator now folds the published vocabulary and the presentation revision changes; clients revalidate normally. Well-formed integration-profile conditional requests keep the same statuses and headers; malformed validators now receive the full `200` response, and `*` now follows HTTP conditional semantics. Member behavior is unchanged; administrator sessions lose the member billing panel and receive `403` from member money writes instead of creating member-shaped rows or degraded responses. Rollback removes the four repairs, their tests, and the planning records with no persistent-data consequence.

## 10. Required tests

- `rust/tests/coordinator_c008.rs`: add a dedicated full-usage no-terminal fixture (cache-read and reasoning details plus reported prompt/total) and assert the durable cancelled request row keeps cache, reasoning, reported, and cache-status fields; do not change the shared simple fixture used by unrelated tests. Add a direct helper mapping test covering cache-write and cached-input components that one wire fixture may not carry together. Keep existing cancellation and terminal usage tests intact.
- `rust/tests/coordinator_c009.rs`: keep the existing cross-surface stream usage and midstream-error coverage green against the shared helper; extend it only if the direct helper mapping does not cover an observed midstream path.
- `rust/tests/public_site_models.rs`: add an offering-membership change test for `/site/models/compare` (add a third published model while the default pair is fixed): validator changes, new option renders, old validator answers `200`; existing pair and hidden-benchmark validator tests stay green.
- `rust/tests/status_command.rs`: extend the integration-profile conditional test with malformed double-quoted/unquoted validators (`200`), weak `W/` tag and `*` (`304`), and a comma-separated header list containing the tag (`304`).
- `rust/tests/billing_payments.rs`: add an admin-session accounting-enabled test proving `GET /my-account` is `200` with no member billing form, and each of the six `/account/billing/*` POSTs returns `403` with valid CSRF and writes no consent or settings row; existing member POST tests remain green.
- `tests/tooling/test_public_page_validators.py`: pin that `stamp_comparison` folds the published option vocabulary and keep the presentation-revision check passing.
- All Rust tests run with `--test-threads=1`. No fixed millisecond sleeps or yield-count loops are used for correctness or cancellation synchronization; existing bounded polling helpers are acceptable.

## 11. Required verification commands

```bash
cargo fmt --manifest-path rust/Cargo.toml --all
cargo fmt --manifest-path rust/Cargo.toml --all -- --check
cargo clippy --manifest-path rust/Cargo.toml --workspace --all-targets -- -D warnings
cargo check --manifest-path rust/Cargo.toml --workspace --all-targets --no-default-features
cargo clippy --manifest-path rust/Cargo.toml --workspace --all-targets --no-default-features -- -D warnings
cargo test --manifest-path rust/Cargo.toml --workspace --all-targets -- --test-threads=1
uv run ruff format --check scripts/ tests/tooling/
uv run ruff check scripts/ tests/tooling/
uv run pyright scripts/
uv run pytest tests/tooling/ -q --tb=short --maxfail=1
uv run python scripts/validate_release_docs.py
git diff --check
```

Plus focused targets: `coordinator_c008`, `coordinator_c009`, `public_site_models`, `status_command`, `billing_payments`, `runtime_lifecycle_r005`, and `tests/tooling/test_public_page_validators.py`. No shared SQL or coordination SQL changes, so live PostgreSQL checks are not required; record any live PostgreSQL commands actually run.

## 12. Documentation updates

- Clarify in `architecture/deep-dive-billing.md` that the member billing panel and all six `/account/billing/*` writes require a member session, while an administrator keeps `/admin/billing` and sees no member panel on `/my-account`.
- Align the matching member-surface sentence in `docs/api-reference.md` if needed; run `uv run python scripts/validate_release_docs.py`.
- Register M031 and its closure in `plans/subsystems/public-production-roadmap.md`, `plans/registry.md`, and `tests/tooling/test_closure_record_citations.py`.
- Add `plans/closure/public-production/031-status.md` with the twelve-section closure template and actual gate results.

## 13. Acceptance criteria

- Every finding F36–F39 has a production fix and a regression test that fails at baseline and passes on the repaired tree.
- All existing streaming, public-site, status, billing, planning, and member-surface tests pass; no behavior regresses outside the listed fixes.
- Strict Clippy, no-default check/clippy, full serial Rust suite, Ruff, Pyright, full tooling pytest, release-doc validation, and `git diff --check` pass with actual results recorded in the closure record.
- No unresolved critical/high finding remains at closure, and no open corrective plan is named by `031-status.md`.

## 14. Stop conditions

Stop and report rather than improvise when: sharing the usage helper changes terminal outcome or settlement semantics; the comparison validator fold changes rendered HTML or requires a schema/response-shape change; reusing the strict ETag parser changes well-formed public-page behavior or header markers; member-role gating changes member behavior or conflicts with documented self-service semantics; repository evidence contradicts a canonical invariant; scope expands into another subsystem or requires an ADR.

## 15. Closure evidence required

The M031 closure record (`plans/closure/public-production/031-status.md`) must contain the twelve-section template, exact commands and actual results, per-finding evidence for F36–F39, invariant review, failure/cancellation/restart review, compatibility/security review, docs review, any unresolved findings with severity, and registry/roadmap updates applied in the same commit.

## 16. Handoff notes

- Serial Rust tests only; `--test-threads=1`.
- Recompute `PUBLIC_PRESENTATION_REVISION` from normalized `rust/src/public_site.rs`, `rust/src/server/public_site.rs`, and `rust/src/server/member_surface.rs` after the F37 edit; do not leave the previous digest.
- Preserve the shared `usage_without_terminal()` fixture for unrelated tests; add a dedicated full-usage fixture for F36.
- Keep the member billing panel's empty state for accounting-off unchanged; only non-member sessions must skip it.
- Do not reopen the accepted M027 R004 failed-generation residency risk or malformed-usage tolerance unless new evidence requires a separate plan/ADR.
- Do not change historical closures, M009 evidence JSON, `scripts/qualification_sbc.py`, or accepted ADRs.
- The disposable PostgreSQL cluster is not required for this plan; do not invent live-PostgreSQL results.
