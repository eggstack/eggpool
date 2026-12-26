# Public Production Milestone 30 — Streaming handoff, public surface, freshness, and embedded serve corrective (cycle 4)

Status: implemented

Repository baseline: `3de741d8` (branch `feat/auto-20261217-281a7a49`), schema head v90 SQLite and v91 PostgreSQL.

Source roadmap:

- `plans/subsystems/public-production-roadmap.md#milestone-30--streaming-handoff-public-surface-freshness-and-embedded-serve-corrective-cycle-4`
- `plans/subsystems/public-production-roadmap.md#milestone-29--coordinator-cancellation-billing-ledger-and-public-surface-corrective-cycle-3`
- `plans/subsystems/public-production-roadmap.md#milestone-28--shared-fairness-postgresql-contention-and-lifecycle-corrective-cycle-2`
- `plans/subsystems/public-production-roadmap.md#milestone-27--persistence-qualification-and-guard-corrective-cycle-1`

Improvement references (corrective plan; original plans and closures):

- `plans/implementation/public-production/029-coordinator-cancellation-billing-ledger-and-public-surface-corrective.md` and `plans/closure/public-production/029-status.md`
- `plans/implementation/public-production/028-shared-fairness-postgresql-contention-and-lifecycle-corrective.md` and `plans/closure/public-production/028-status.md`
- `plans/implementation/public-production/027-persistence-qualification-and-guard-corrective.md` and `plans/closure/public-production/027-status.md`
- `plans/implementation/public-production/026-overload-backend-busy-mapping-and-scaling-guidance.md` and `plans/closure/public-production/026-status.md`
- `plans/implementation/public-production/015-financial-atomicity-replay-and-hold-expiry-corrective.md` and `plans/closure/public-production/015-status.md`
- `plans/implementation/public-production/009-public-scale-qualification-on-postgresql-and-multi-instance.md` and `plans/closure/public-production/009-status.md`

Long-term requirements:

- `plans/000-long-term-specification.md#2-end-state-invariants-normative` — invariants 4, 13, and 14 keep settlement evidence, fail-closed public gates, and truthful public facts intact.
- `plans/000-long-term-specification.md#5-performance-posture` — no capacity claim changes.
- `plans/001-terminology-and-domain-model.md` — keep coordinator, public-surface, and embedded-generation vocabulary.

Applicable ADRs:

- Accepted: `plans/adrs/ADR-0027-operators-may-publish-markdown-pages.md` — the code-owned Markdown subset and its link/image destination policy remain the authority.
- Accepted: `plans/adrs/ADR-0014-billing-settlement-record-and-endpoint-contract.md` — settlement remains tied to a completed logical request.
- Accepted: `plans/adrs/ADR-0042-shared-persistence-contract-with-interchangeable-backends.md` and `plans/adrs/ADR-0043-multi-instance-public-serving-over-shared-postgresql.md` — no persistence or coordination contract changes.
- Accepted: `plans/adrs/ADR-0039-public-serving-concurrency-is-a-capacity-fact.md` and `plans/adrs/ADR-0040-public-serving-concurrency-supports-no-change.md` — measured ceilings and runtime flavour remain unchanged.

Primary class: infrastructure

## 1. Objective

Correct the seven evidence-backed defects found in the fourth post-M029 bug-hunt cycle: resume a streaming publication interruption after the durable commit already landed, preserve a forwarded provider terminal when a downstream closes before terminal storage, fold provenance class and hidden benchmark state into public page validators, canonicalize an IPv4-mapped loopback peer for web-auth transport authorization, fail closed on catalog freshness when the clock moves backwards, reject backslash protocol-relative Markdown destinations, and validate deployment and capacity prerequisites in the explicit-inference serve path. Land regression coverage with no schema, migration, configuration leaf, protocol, route, runtime, transport-ceiling, provider, or capacity-claim change.

## 2. Why this milestone is ready

M009 and M015–M029 are implemented and closed. The coordinator publication/finalization, streaming terminal-ownership, public model page/comparison, web-auth ingress, catalog eligibility, Markdown, and runtime-generation surfaces are stable and bounded. Every finding in the cycle-4 audit was reproduced against `3de741d8`. Each repair is locally scoped and testable with existing deterministic providers, public-site fixtures, in-module auth/Markdown tests, routing-domain fixtures, and server startup tests. No schema migration, new configuration leaf, accepted-ADR change, external service, or live PostgreSQL cluster is required.

## 3. Current implementation evidence and unclosed findings

This corrective plan closes the following findings recorded in the cycle-4 audit. Each finding names why earlier verification missed it:

- **F29 (medium) — Streaming coordinator drops a post-commit publication interruption.** `rust/src/coordinator/streaming/coordinator.rs` propagates `publish_attributed(...).await?`; only `PublicationOutcome::Published` and `AlreadyPublished` are matched. The finite coordinator in `rust/src/coordinator/finite.rs` explicitly handles `PublicationError::PostCommit` by calling `SelectionClaim::convert_claim_after_durable_publication`, rebuilding the receipt flags, and continuing. The streaming omission drops the interrupted claim and strands the active request count, active reservation, and non-terminal durable rows until reconciliation. Cycle 3 added the dropped-future retention guard and streaming cancellation tests, but did not inject a publication fault into the streaming dispatch; finite and streaming publication branches were not parity-checked.
- **F30 (high) — A delivered forwarded terminal can be finalized as client cancellation.** `rust/src/coordinator/streaming/execution.rs::next_chunk` can return a chunk containing the provider's forwarded terminal while `store_forwarded_terminal` has not yet set `terminal_stored`; that happens on the next poll. If the downstream closes immediately after receiving the terminal chunk, `rust/src/server/inference.rs` can take `sender.closed()` before polling again, and `StreamingExecution::complete(DownstreamResult::Cancelled)` then rewrites the outcome to `ClientCancelled` / `DownstreamWriteFailed`. Because `rust/src/db/domains/coordinator_finalization.rs` posts settlement only when `FinalizationOutcome::Completed`, observed completed usage can skip settlement. Earlier stream cancellation tests either dropped the execution before terminal evidence, drained to `None` before calling `complete`, or stopped with a non-terminal chunk; none exercised `complete(Cancelled)` in the forwarded-terminal-pending window.
- **F31 (medium) — Public model validators ignore provenance class and hidden benchmark state.** `rust/src/server/public_site.rs::render_model_facts` renders `fact.class.label()` in the Kind column, but `stamp_model` folds only key/label/value/known. A same-value operator metadata override changes `FactClass::UpstreamCatalog` to `FactClass::OperatorDeclaration` without changing the validator, so a client holding the old ETag receives a stale 304. Separately, `stamp_model` and `stamp_comparison` fold only benchmark rows and ignore `group.sources_hidden`; `rust/src/public_stats.rs::into_groups` can produce a hidden group with no rows, and both pages render a different hidden-source note than the empty-state note while the validator stays unchanged. Cycle 3 added directory and shell validator coverage for value edits and asset digests, but not provenance-only overrides or hidden-source toggles without rows.
- **F32 (medium) — IPv4-mapped loopback peers are refused by web-auth transport check.** `rust/src/server/auth.rs::web_auth_transport_allowed` checks the raw `address.ip().is_loopback()`; for `::ffff:127.0.0.1`, `Ipv6Addr::is_loopback()` is false. `rust/src/public_geo.rs::canonical_ip` already canonicalizes mapped addresses for trusted-proxy and throttle peer handling, but the web-auth transport check runs before it. Earlier loopback tests used only `127.0.0.1` and did not cover a dual-stack listener's mapped peer.
- **F33 (low) — Catalog freshness fails open when the clock moves backwards.** `rust/src/catalog/cache.rs::account_model_is_fresh` uses `now.saturating_sub(last_successful_refresh_at) <= ttl_seconds.max(0)` without requiring `now >= last_successful_refresh_at`. A future refresh timestamp (wall-clock regression or pre-epoch timestamp) yields a zero age and is accepted for every TTL, including zero. Earlier freshness tests compared positive ages after a known refresh time and did not exercise a regressed clock.
- **F34 (low) — Markdown destinations accept backslash protocol-relative URLs.** `rust/src/public_site_markdown.rs::safe_href` and `safe_src` reject a leading `//` but accept `\\elsewhere.test/x`, `/\elsewhere.test/x`, and `\/elsewhere.test/x`. Browsers normalize backslashes to slashes for special schemes, so these resolve off-origin despite the module contract that protocol-relative links are refused and image sources stay same-origin. Earlier Markdown tests covered the literal `//` prefix only.
- **F35 (medium) — Embedded serve path skips deployment and capacity validation.** `rust/src/server/mod.rs::serve_listener_with_inference` validates only `PublicPaid` delivery prerequisites. The primary `RuntimeGenerationFactory::prepare` in `rust/src/runtime_lifecycle/generation.rs` also calls `config.deployment.resolve(&config)` and `config.capacity()`; `RuntimeGeneration::from_inference` deliberately falls back to `CapacityPosture::Local` when `config.capacity()` fails. A caller can therefore serve an operator-public generation with unmet account/intake prerequisites or a declared public capacity posture with unmet fan-in, pool-timeout, or admission-rate prerequisites, and the generation reports `is_declared_public() == false`. Earlier startup tests verified migration, access-gate ordering, and factory startup, but the embedded path's only deployment check covered paid delivery and did not test deployment or capacity refusal.

## 4. Invariants that must not regress

- A durable publication that committed must not be compensated as a failure merely because local claim conversion was interrupted; the converted claim and receipt flags must remain exactly one owner, and `PostCommit` must still surface when conversion cannot safely resume.
- Stored stream terminal ownership remains authoritative over downstream cancellation; a cancellation before any terminal evidence still records `ClientCancelled`/`WriteFailed` and does not settle, while a completed stream settles exactly once.
- Public pages remain visitor-independent, server-rendered, and conditional; validators fold every rendered stored-state input and no session/per-request state, and `PUBLIC_PRESENTATION_REVISION` tracks renderer/server changes.
- Web-auth transport authorization stays fail-closed for missing or remote peers; canonicalization changes address identity only and never widens trust for forwarded headers.
- Catalog freshness stays fail-closed at the boundary; TTL equality and positive ages behave unchanged, and only a future timestamp is rejected.
- The Markdown subset remains raw-HTML-free with fixed tags, allowed scheme/fragment/relative links, and same-origin images; no new protocol, parser feature, or asset class is introduced.
- The primary generation factory remains the production gate; the embedded serve path enforces the same deployment and capacity authorities before database or task effects, while the infallible test/embedding constructor keeps its documented fallback.
- No schema, migration, checksum, configuration leaf, route, protocol, runtime flavour, transport ceiling, provider, capacity-claim, or accepted-ADR change lands.

## 5. Scope

### In scope

- Shared post-commit resume for finite and streaming publication, and a streaming fault-injection regression.
- Deferred forwarded-terminal storage before cancellation in `StreamingExecution::complete`, with a terminal-evidence-then-cancel regression.
- Provenance class and benchmark hidden-state folding in the public model and comparison validators, plus revision recomputation and validator tests.
- IPv4-mapped loopback canonicalization in `web_auth_transport_allowed` and its unit test.
- Safe clock-regression rejection in catalog freshness and its routing-domain test.
- Backslash protocol-relative destination rejection in Markdown link/image policy and its unit/rendering tests.
- Deployment and capacity prerequisite validation in `serve_listener_with_inference`, with startup refusal tests.
- Registration updates for M030, its closure record, and closure citation tooling.

### Explicitly out of scope

- No new ADR, schema, migration, configuration leaf, CLI option, route, protocol, or public API shape.
- No change to the accepted R004 failed-generation residency posture or M027's recorded failed-finalization risk.
- No change to malformed provider usage tolerance or wire codec semantics.
- No billing-ledger, settlement-amount, public-statistics-period, capacity-posture, or multi-instance coordination change.
- No public pixel/CSS/palette change and no operator-facing documentation rewrite beyond existing contract enforcement.

## 6. Required production changes

- **Coordinator publication / streaming (F29):** add one `PostCommitInterruption::resume` operation in `rust/src/coordinator/publication.rs` that converts the interrupted claim and rebuilds `PublishedAttempt` with `pending_load_converted = true` and `quota_reservation_added = true`, preserving the finite error text on conversion failure (appending the conversion error or `claim was not pending at conversion`). Use it in `rust/src/coordinator/finite.rs` and in `rust/src/coordinator/streaming/coordinator.rs`; handle `Published`, `AlreadyPublished`, `PostCommit`, and other publication errors in the streaming match.
- **Streaming terminal ownership (F30):** in `rust/src/coordinator/streaming/execution.rs`, share the pending-forwarded-terminal predicate between `next_chunk` and a new internal helper that stores a pending forwarded terminal (same malformed-chunk eligibility rule). Call that helper from `StreamingExecution::complete` before `PendingStreamFinalization::complete` applies a non-delivered outcome, so `terminal_stored` preserves the provider outcome. Do not change `next_chunk`'s returned chunks, `Drop` behavior for unterminated streams, or the server select branches beyond what the shared contract requires.
- **Public validators (F31):** in `rust/src/server/public_site.rs`, fold `fact.class.label()` in `stamp_model` and `fact.label` in `stamp_comparison`; fold each benchmark group's `sources_hidden` state in both model and comparison validators (including a row-less group). Adjust `stamp_model`/`stamp_benchmarks` call sites to receive or derive the group state without changing rendered HTML. Recompute `PUBLIC_PRESENTATION_REVISION` from the normalized presentation sources after editing.
- **Web-auth peer canonicalization (F32):** in `rust/src/server/auth.rs::web_auth_transport_allowed`, canonicalize the peer IP through `public_geo::canonical_ip` before `is_loopback()`.
- **Catalog freshness clock guard (F33):** in `rust/src/catalog/cache.rs::account_model_is_fresh`, require `now >= freshness.last_successful_refresh_at` (or use checked subtraction that rejects a negative age) before comparing the age to `ttl_seconds.max(0)`.
- **Markdown protocol-relative detection (F34):** in `rust/src/public_site_markdown.rs`, replace the `starts_with("//")` checks in both `safe_href` and `safe_src` with one predicate that rejects a first two-character separator pair where each byte is `/` or `\\`. Keep single-leading-separator relative paths allowed.
- **Embedded serve validation (F35):** in `rust/src/server/mod.rs::serve_listener_with_inference`, before database startup, resolve `config.deployment.resolve(&config)` and `config.capacity()`, mapping `ConfigError` through `GenerationBuildError::Config` and `ServerError::Generation`; keep the `PublicPaid` billing delivery client check. Do not weaken the factory gate or remove `from_inference`'s documented test/embedding fallback.

## 7. Ordered work packages

### Work package A — Publication parity for streaming (F29)

Intent: a committed streaming publication survives a post-commit interruption exactly as the finite path does.

Required changes: add `PostCommitInterruption::resume`; route finite and streaming `PostCommit` handling through it; keep claim ownership and existing error diagnostics.

Acceptance evidence: streaming execute with `PublicationFaultInjector::fail_once_at(PublicationStage::AfterCommit)` dispatches the provider once, drains cleanly, completes as `completed`, leaves `active_request_count == 0`, and leaves zero active reservations; finite publication tests remain green.

### Work package B — Forwarded-terminal capture on completion (F30)

Intent: a downstream close after a forwarded terminal cannot rewrite a completed stream as client-cancelled.

Required changes: shared pending-forwarded-terminal helper; store eligible pending terminal in `StreamingExecution::complete` before cancellation handling; preserve malformed-stream and pre-terminal cancellation behavior.

Acceptance evidence: pulling a stream to terminal evidence and calling `complete(DownstreamResult::Cancelled)` finalizes as completed with no client-cancelled diagnostic, a `completed` durable request, and no active reservation; existing pre-terminal cancellation tests still record cancelled and settle only when appropriate.

### Work package C — Public validator completeness (F31)

Intent: public model and comparison validators change whenever any rendered provenance or benchmark-visibility state changes.

Required changes: fold provenance class and benchmark hidden state; recompute the public presentation revision; keep response shape/HTML unchanged.

Acceptance evidence: same-value operator metadata override changes the model page ETag and renders the operator-declaration class; hiding sources on a row-less model changes both model and comparison ETags and renders the hidden note; old validators answer 200; presentation-revision and validator tooling guards pass.

### Work package D — Mapped-loopback web-auth (F32)

Intent: loopback HTTP browser auth works for IPv4 clients on a dual-stack listener without trusting remote peers.

Required changes: canonicalize the peer IP before `is_loopback()`.

Acceptance evidence: `[::ffff:127.0.0.1]:port` is allowed; `127.0.0.1` remains allowed; remote and missing peers remain refused.

### Work package E — Freshness clock regression (F33)

Intent: a future refresh timestamp is not fresh catalog evidence.

Required changes: require non-negative elapsed time before the TTL comparison.

Acceptance evidence: `now = last - 1` is not fresh even with a very large TTL; `now == last` with TTL 0 and positive-age boundary behavior remain unchanged.

### Work package F — Markdown backslash protocol-relative rejection (F34)

Intent: relative Markdown destinations that browsers normalize to `//` are refused for links and images.

Required changes: shared two-character separator predicate in `safe_href` and `safe_src`.

Acceptance evidence: all four two-character forms (`//`, `\\`, `/\`, `\/`) are refused for href and src; single-leading-separator relative paths remain allowed; rendering emits text/alt instead of an anchor/image for backslash forms.

### Work package G — Embedded serve fail-closed validation (F35)

Intent: the explicit-inference serve path refuses the same deployment and capacity configurations the factory refuses.

Required changes: validate deployment profile and capacity posture before database startup; keep paid delivery validation; leave the infallible constructor fallback intact.

Acceptance evidence: `serve_listener_with_inference` returns `ServerError::Generation(GenerationBuildError::Config(_))` for a `public-invited` config with no enabled upstream account and for a `capacity = "public"` config with unmet capacity prerequisites, with the caller's listener unserved.

## 8. Failure, cancellation, restart, contention semantics

- **Post-commit resume:** the durable request/attempt/reservation transaction is already committed; `resume` only performs the idempotent local claim conversion. On conversion failure, the `PostCommitInterruption` (including the claim and receipt) is returned with the appended diagnostic, preserving the existing finite contract; streaming does not compensate a committed publication. Provider dispatch, retries, and terminal release proceed only after a successful resume.
- **Terminal capture:** `StreamingExecution::complete` stores a pending forwarded terminal only when the stream still has the terminal evidence and no malformed chunks. A stream cancelled before any forwarded terminal remains `ClientCancelled`/`Interrupted`; a stored or newly captured provider terminal remains authoritative. `Drop` behavior for unterminated execution and the supervisor handoff are unchanged, and finalization still runs once with one claim.
- **Validators:** folding remains request-local and deterministic; no new cache, state, lock, or read acquisition. A changed stored provenance/hidden state yields a new ETag and revalidation, never a stale 304.
- **Web auth:** missing or malformed peer information stays fail-closed; canonicalization is pure address normalization and does not alter trusted-proxy matching or forwarded-header precedence.
- **Freshness:** the guard is pure; no lock/contention change. Future timestamp means not fresh; actual positive-age and equality semantics are unchanged.
- **Markdown:** predicate is pure and only refuses off-origin separator forms; no parser state or resource bound changes.
- **Embedded serve:** validation runs before `prepare_startup_database`, coordination, task installation, or serving; a refusal has no migration, lease, task, or listener-serving side effect. The caller still owns the bound listener.

## 9. Compatibility and migration

No schema, migration, checksum, config leaf, route, protocol, or API shape change. Existing configurations accepted by the factory remain accepted. The embedded serve path becomes stricter for deployment/capacity-invalid configurations and reports the factory-matching `GenerationBuildError::Config` diagnostic instead of serving with a local fallback. Public ETags change because validators now fold provenance class and hidden state and because the presentation revision changes; clients revalidate normally. A client that closes after receiving a forwarded terminal now records the completed outcome and settlement that the provider already delivered, rather than a client cancellation. Backslash protocol-relative Markdown destinations now follow the documented policy and render as text/alt instead of an off-origin destination.

## 10. Required tests

- `rust/tests/coordinator_c009.rs`: streaming execute with an `AfterCommit` publication fault injector (provider count 1, clean drain, completed status, active count/reservation zero) using the existing deterministic local provider and fixture helpers.
- `rust/tests/coordinator_c008.rs`: pull a streaming execution to terminal evidence and call `complete(DownstreamResult::Cancelled)` without another `next_chunk`; assert completed outcome, zero `OUTCOME_CLIENT_CANCELLED`, durable `completed`, and zero active reservation. Keep existing pre-terminal cancellation tests intact.
- `rust/tests/public_site_models.rs`: same-value operator metadata override changes the model-page ETag and renders `The operator&#x27;s declaration`; hiding benchmark sources on a row-less model changes model-page and comparison ETags, renders the hidden notes, and old validators answer 200.
- `rust/src/server/auth.rs` unit tests: `[::ffff:127.0.0.1]:port` is loopback-allowed for HTTP web auth alongside existing loopback/remote cases.
- `rust/tests/routing_domain.rs`: catalog freshness returns false for `now = last - 1` even with `i64::MAX` TTL; equality and positive-age checks remain intact.
- `rust/src/public_site_markdown.rs` unit tests: `safe_href` and `safe_src` cover `//`, `\\`, `/\`, `\/`; rendering tests cover a backslash protocol-relative link and image.
- `rust/src/server/mod.rs` startup unit tests: `serve_listener_with_inference` refuses an unmet `public-invited` deployment prerequisite and an unmet `capacity = "public"` prerequisite with `GenerationBuildError::Config` and leaves the listener unserved.
- `tests/tooling/test_public_page_validators.py`: pin that the model validator folds `fact.class.label()` and that `stamp_benchmarks` folds `sources_hidden`, alongside the presentation-revision check.
- All Rust tests run with `--test-threads=1`. No fixed millisecond sleeps or yield-count loops are used for correctness or cancellation synchronization; existing bounded polling helpers are acceptable.

## 11. Required verification commands

```bash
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

Plus focused targets: `coordinator_c008`, `coordinator_c009`, `coordinator_publication`, `coordinator_finalization`, `public_site_models`, `public_site`, `routing_domain`, and library `public_site_markdown` / `server::auth` / `server::mod` unit filters where applicable. No shared SQL or coordination SQL changes, so live PostgreSQL checks are not required; record any live PostgreSQL commands actually run.

## 12. Documentation updates

- Register M030 and its closure in `plans/subsystems/public-production-roadmap.md`, `plans/registry.md`, and `tests/tooling/test_closure_record_citations.py`.
- Add `plans/closure/public-production/030-status.md` with the twelve-section closure template and actual gate results.
- No operator-facing documentation change is required: the coordinator, public-surface, web-auth, catalog-freshness, Markdown, and deployment contracts already state these invariants; this corrective enforces them.

## 13. Acceptance criteria

- Every finding F29–F35 has a production fix and a regression test that fails at baseline and passes on the repaired tree.
- All existing coordinator, public-site, auth, routing, markdown, and startup tests pass; no source or behavior regresses outside the listed fixes.
- Strict Clippy, no-default check/clippy, full serial Rust suite, Ruff, Pyright, full tooling pytest, release-doc validation, and `git diff --check` pass with actual results recorded in the closure record.
- No unresolved critical/high finding remains at closure, and no open corrective plan is named by `030-status.md`.

## 14. Stop conditions

Stop and report rather than improvise when: sharing post-commit resume changes finite coordinator error semantics or claim ownership; capturing a forwarded terminal in `complete` changes pre-terminal cancellation/settlement or double-finalizes; validator folding requires schema or response-shape changes; embedded serve validation conflicts with startup migration/access ordering or the documented test-constructor fallback; repository evidence contradicts a canonical invariant; scope expands into another subsystem or requires an ADR.

## 15. Closure evidence required

The M030 closure record (`plans/closure/public-production/030-status.md`) must contain the twelve-section template, exact commands and actual results, per-finding evidence for F29–F35, invariant review, failure/cancellation/restart review, compatibility/security review, docs review, any unresolved findings with severity, and registry/roadmap updates applied in the same commit.

## 16. Handoff notes

- Serial Rust tests only; `--test-threads=1`.
- Recompute `PUBLIC_PRESENTATION_REVISION` from normalized `rust/src/public_site.rs`, `rust/src/server/public_site.rs`, and `rust/src/server/member_surface.rs` after the F31 edit; do not leave the previous digest.
- Do not reopen the accepted M027 R004 failed-generation residency risk or the malformed-usage tolerance unless new evidence requires a separate plan/ADR.
- Do not change historical closures, M009 evidence JSON, `scripts/qualification_sbc.py`, or accepted ADRs.
- The disposable PostgreSQL cluster is not required for this plan; do not invent live-PostgreSQL results.
