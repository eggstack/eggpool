# Public Production Milestone 26 — Overload BackendBusy mapping and operator scaling guidance

Status: implemented

Repository baseline: `d61f67aed6958c85000dbabf0c2b41be1279fa72` (branch `feat/auto-20261217-281a7a49`), schema head v90 SQLite and v91 PostgreSQL.

Source roadmap:

- `plans/subsystems/public-production-roadmap.md#milestone-26--overload-backendbusy-mapping-and-operator-scaling-guidance`
- `plans/subsystems/public-production-roadmap.md#milestone-9--public-scale-serving-envelope-qualification-on-postgresql-and-multi-instance`
- `plans/subsystems/public-production-roadmap.md#milestone-20--finalization-supervisor-and-postgresql-pool-diagnostics-corrective`

Improvement references:

- `plans/implementation/public-production/006-postgresql-backend-for-single-node-public-deployments.md` and `plans/closure/public-production/006-status.md`
- `plans/implementation/public-production/009-public-scale-qualification-on-postgresql-and-multi-instance.md` and `plans/closure/public-production/009-status.md`
- `plans/implementation/public-production/020-finalization-supervisor-and-postgresql-pool-diagnostics-corrective.md` and `plans/closure/public-production/020-status.md`
- `plans/implementation/public-production/024-postgresql-pool-coherence-and-qualification-evidence-corrective.md`

Long-term requirements:

- `plans/000-long-term-specification.md#2-end-state-invariants-normative` — invariants 4, 13, and 14 keep storage topology, fail-closed public gates, and settlement evidence intact.
- `plans/000-long-term-specification.md#5-performance-posture` — overload behavior and documented limits must reflect measured facts without claiming an unmeasured capacity guarantee.

Applicable ADRs:

- Accepted: `plans/adrs/ADR-0042-shared-persistence-contract-with-interchangeable-backends.md` — shared persistence and bounded PostgreSQL pool.
- Accepted: `plans/adrs/ADR-0043-multi-instance-public-serving-over-shared-postgresql.md` — multi-instance public serving over shared PostgreSQL.
- Accepted: `plans/adrs/ADR-0039-public-serving-concurrency-is-a-capacity-fact.md` and `plans/adrs/ADR-0040-public-serving-concurrency-supports-no-change.md` — transport ceilings/runtime flavour remain unchanged and measured degradation is documented honestly.

Primary class: infrastructure

## 1. Objective

Map PostgreSQL pool saturation (`DatabaseError::BackendBusy`) during publication and finalization to an explicit HTTP 503 overload response with a bounded `Retry-After` and a stable secret-free client code, preserving a typed busy outcome through the finalization supervisor so the mapping is reachable on the production path, and document the measured public-serving ceilings, pool sizing, overload semantics, and operator scaling boundaries without changing runtime flavour, transport ceilings, schema, or configuration.

## 2. Why this milestone is ready

M009 and M020 are closed with retained measured matrix facts, M024 makes pool diagnostics coherent, and M025 improves coordination hot-path efficiency. The current endpoint error mapping is known: `PublicationError::Database` and `FinalizationError::Database` collapse every database failure into a 500 internal/finalization error, including pool-acquire `BackendBusy`, so overload is indistinguishable from a defect and lacks `Retry-After`. The correction is internal and testable without schema or runtime changes, but it must carry the typed busy outcome through the finalization supervisor and the pre-response completion sites; endpoint-variant tests alone would pass while production still returned 500. M024 is a hard prerequisite for truthful pool diagnostics documentation; M025 is an interface dependency for the guidance wording and lease-loss/retry boundary, so implementation starts after M024 and once M025's observable coordination interface is final (closed or its behavior landed).

## 3. Current implementation evidence

- `rust/src/coordinator/endpoints.rs::map_publication_error` maps every `PublicationError::Database(_)` to `EndpointError::Internal`; `map_finite_error` and `map_stream_error` map every `FinalizationError` to `EndpointError::Finalization`. `EndpointError::status` maps both to HTTP 500.
- `rust/src/server/inference.rs` builds endpoint error responses from `endpoint_error_body_for` and response headers, but has no `Retry-After` path for an endpoint error; middleware backpressure/fairness responses already use `Retry-After` for their own 429 paths.
- `DatabaseError::BackendBusy` is a typed refusal emitted when the PostgreSQL pool acquire timeout (5 s) expires or a driver busy/serialization classification reaches the caller. It is secret-free and already carries bounded operation/detail metadata, but that metadata must not be published to HTTP clients.
- M009's retained raw facts show that PostgreSQL single-instance 1,024-client cells returned 460/450 `500` responses with 5,002 ms maximum pool waits, and multi-instance cells returned residual `500`/`503` outcomes and pool waits at lower concurrency. The operator documentation does not yet consolidate the ADR-0039/ADR-0040-gated ceilings (1,024 connections/in-flight, Tokio `current_thread`), PostgreSQL pool range (default 8, max 64, 5 s acquire timeout), provider fan-in prerequisite, finalization-supervisor capacity 256 wait behavior, raw-body limits (512 MiB aggregate/64 MiB per principal for declared public posture), fairness default-off/public admission-rate posture, SQLite single-gate limit, or retry semantics into one scaling/overload section.
- Existing tests cover middleware backpressure/fairness retry headers and endpoint error bodies, but do not test busy-publication/finalization mapping, Retry-After attachment, stable busy client code, or absence of database details in the response.
- Why the gap matters: under pool saturation, clients receive opaque 500 responses and may retry aggressively, while operators cannot distinguish expected overload from a functional defect; documentation also leaves operators to infer ceilings and sizing from raw matrix files.

## 4. Invariants that must not regress

- Only `DatabaseError::BackendBusy` in publication/finalization paths maps to the overload response. Generic database/query/commit/rollback errors, injected errors, and internal state errors remain 500/internal or finalization errors; do not swallow defects as overload.
- Only PostgreSQL `DatabaseError::BackendBusy` maps to overload. SQLite `DatabaseError::Busy` keeps its existing non-overload mapping and never gains `Retry-After`; generic PostgreSQL database/query/commit/rollback errors, injected errors, and internal state errors remain 500/internal or finalization errors. `PublicationError::Compensation` stays a claim/internal failure even when its primary error is busy, because compensation failure means runtime claim cleanup did not converge; add an explicit test pinning that exclusion rather than unwrapping it.
- The overload response body is secret-free and stable: no database URL, DSN, operation detail, SQLSTATE, constraint name, SQL text, or internal error string reaches the client. The existing endpoint error surface shape and content type remain compatible; the added client code is a stable typed marker.
- `Retry-After` is a bounded fixed integer number of seconds attached only where the endpoint error reports a retry hint; existing 429 backpressure/fairness headers and their scopes remain unchanged.
- Authentication, authorization, financial, routing, quota, capacity, and settlement status codes remain unchanged except the named busy mapping; no failure is converted into success or admission.
- Transport ceilings (1,024), Tokio `current_thread`, provider fan-in, SQLite single gate, finalization capacity 256, raw-body budgets, and fairness defaults are not changed. Documentation states measured facts and limitations without promising a zero-error capacity envelope.
- No schema, migration, checksum, configuration leaf, dependency, route, method, or wire codec changes. Historical closures, retained evidence JSON, and `scripts/qualification_sbc.py` remain unchanged.

## 5. Scope

### In scope

- Typed `EndpointError::BackendBusy` mapping for `DatabaseError::BackendBusy` in publication and finite/stream finalization, HTTP 503, bounded `Retry-After`, and stable secret-free client body code.
- Response-helper and middleware path needed to attach `Retry-After` for endpoint errors that report a retry hint, including policy-snapshot error responses where an `EndpointError` is used.
- Endpoint and server tests for busy mapping, non-busy internal mapping, header attachment, body code, and secret-free output.
- Consolidated operator scaling/overload guidance in `docs/deployment.md`; architecture deep-dive updates where error mapping or scaling facts belong; concise `AGENTS.md` convention if needed.
- M026 closure record and roadmap/registry status.

### Explicitly out of scope

- Changing transport ceilings, runtime flavour, provider fan-in architecture, SQLite gate, finalization capacity, raw-body limits, fairness defaults, admission rates, or pool sizing defaults/range.
- Adding a shared capacity queue, new retry scheduler, idempotency protocol, or client-side behavior.
- Re-running the full 51-cell matrix or changing M009 evidence JSON; documentation cites retained measured facts.
- Rewriting historical closure records or accepted ADRs.

## 6. Required production changes

- `rust/src/coordinator/endpoints.rs`: add a typed `EndpointError::BackendBusy` variant with a fixed secret-free display string (for example, service temporarily busy). Map `EndpointError::status` to `503 Service Unavailable`; expose a retry hint of 5 seconds through one owner (for example, `retry_after_seconds() -> Option<u64>`). Update `map_publication_error` so only direct `PublicationError::Database(DatabaseError::BackendBusy { .. })` maps to `BackendBusy`; all other publication database/internal variants keep their current mapping, and `PublicationError::Compensation { .. }` stays `EndpointError::Claim` (with a regression test pinning that busy-primary exclusion). Add a typed `FinalizationError::BackendBusy` variant with fixed display and extend `map_finite_error`/`map_stream_error` so `FinalizationError::BackendBusy` maps to `EndpointError::BackendBusy` while other finalization errors keep `EndpointError::Finalization`. Keep `ClaimError` mapping unchanged unless a busy database variant is actually present and proven; do not broaden mapping speculatively.
- `rust/src/coordinator/finalization.rs`: stop flattening every supervisor failure to a string before `FinalizationHandle::wait`. Preserve a cloneable typed busy marker through the watch channel (for example, a job-failure payload with a `backend_busy` flag plus sanitized detail), have `run_command` retain the last `FinalizationError` and return `FinalizationError::BackendBusy` when its bounded retries end on `DatabaseError::BackendBusy`, and have `FinalizationHandle::wait()` return `FinalizationError::BackendBusy` for that marker and `RetryExhausted(detail)` for other failures. Keep `FinalizationDrainError` and existing non-busy failure text compatible.
- `rust/src/coordinator/endpoints.rs::endpoint_error_body_for`: emit a stable secret-free client code and message for `BackendBusy` (for example, code `service_busy`) without including database operation/detail strings; preserve existing codes and body shape for all other errors.
- `rust/src/server/inference.rs` and `rust/src/server/middleware.rs`: centralize endpoint error response construction so the status, body, content type, request-id headers, and optional `Retry-After` header are produced from one helper. Attach `Retry-After` only when `retry_after_seconds()` returns a value; use the decimal integer string. Preserve existing request-id header behavior and all non-busy responses. Enumerate every endpoint error site in `server/inference.rs` (chat `/v1/chat/completions`, compact endpoint error and pre-response finalization failure, inference endpoint error, finite pre-response finalization failure, content-encoding refusal) and the middleware policy-snapshot endpoint-error path; pre-response finalization failures use the busy mapping when their typed error is `FinalizationError::BackendBusy` and keep the existing fixed 503 body otherwise. Stream completion after headers are already sent cannot change status; keep its log-only behavior with a typed class and do not claim an HTTP busy response there. Middleware's own 429/503 responses stay unchanged.
- `docs/deployment.md`: add or consolidate a scaling and overload section that states: (a) the current ADR-0039/ADR-0040-gated ceilings of 1,024 downstream connections and 1,024 in-flight requests with a Tokio `current_thread` runtime, and that changes require new evidence and an accepted ADR; (b) multi-instance topology behind operator ingress is the supported way to scale beyond one process, with shared PostgreSQL as a dependency and single-node PostgreSQL/SQLite limits; (c) PostgreSQL pool sizing default 8, allowed maximum 64, 5 s acquire timeout, coherent `/api/stats/runtime` pool diagnostics, and **PostgreSQL** `BackendBusy` -> HTTP 503 with `Retry-After: 5` overload semantics and retry guidance, while SQLite busy/local failures are not this overload path and keep their existing mapping; (d) M009 measured raw degradation: PostgreSQL single-instance 500s/pool waits at high concurrency, multi-instance 500/503/transport outcomes and aggregate pool waits, no zero-error guarantee; (e) provider fan-in prerequisite measures enabled-account product and direct accounts share provider clients, so node count does not multiply physical upstream capacity; (f) finalization supervisor capacity 256 waits losslessly above capacity, and a busy finalization surfacing before response handoff returns the same overload 503 while a post-header stream completion is already fixed; (g) declared-public raw-body budgets and fairness defaults/public posture admission-rate requirement; (h) SQLite's single-gate/local scope versus public PostgreSQL deployment. State clearly that these are operating boundaries, not a capacity SLA.
- `architecture/deep-dive-database.md`, `architecture/deep-dive-request-lifecycle.md`, and `architecture/deep-dive-runtime.md`: update the overload mapping and scaling facts that belong to each document; keep ownership boundaries intact (no new retry engine or scheduler).
- `AGENTS.md`: add one concise convention if the new mapping and scaling boundaries need a durable repository guard, linking to the deep dive rather than duplicating the full guidance.

## 7. Ordered work packages

### Work package A — EndpointError overload variant, typed finalization channel, and mapping

Intent: distinguish PostgreSQL pool saturation from internal defects on the actual production publication and finalization paths.

Required changes: add `BackendBusy` to `EndpointError` and add `FinalizationError::BackendBusy`; preserve a typed busy marker through the finalization supervisor watch channel and bounded retry loop; narrow publication/finalization mapping to direct `DatabaseError::BackendBusy`; keep generic database errors internal and `PublicationError::Compensation` as `Claim`.

Acceptance evidence: unit tests cover busy publication, busy finite/stream finalization, supervisor-level busy through `register` + `wait`, generic database/internal mapping, `Compensation` exclusion, display text, retry hint, and body code with no database detail; an end-to-end pre-response completion test shows the busy reachable without constructing an internal variant directly.

### Work package B — Response helper and Retry-After

Intent: produce overload responses through one header/body path.

Required changes: add or extend a server response helper that attaches `Retry-After` when the endpoint error reports a hint; use it at all enumerated endpoint error branches (including pre-response compact/finite finalization failures) and the middleware policy-snapshot endpoint-error path; preserve request-id headers and existing responses; keep post-header stream completion log-only.

Acceptance evidence: endpoint/middleware tests assert 503 + `Retry-After: 5` + stable body code for busy errors, no header for generic errors, unchanged existing 429 responses, and request-id headers intact; busy pre-response finalization paths return the header, while post-header stream completion cannot change status.

### Work package C — Operator scaling and overload guidance

Intent: make measured ceilings, pool behavior, and overload semantics discoverable and truthful.

Required changes: write the consolidated `docs/deployment.md` section using retained M009 facts and current constants; update architecture deep dives; add concise AGENTS convention if warranted.

Acceptance evidence: release-doc validator passes; every named fact matches code/evidence; docs explicitly distinguish measured limits from guarantees and state no transport/runtime change.

### Work package D — Tests, closure, registration

Intent: close with complete evidence and no scope creep.

Required changes: run focused endpoint/server tests, full serial workspace gates, no-default check/Clippy, tooling checks, release-doc validation, and `git diff --check`; write M026 closure record; update roadmap/registry and citation registration.

Acceptance evidence: all gates pass or exact failures reported; closure records actual evidence, includes no capacity claim, and historical files remain untouched.

## 8. Failure, cancellation, restart, contention semantics

- Pool saturation during publication or finalization returns the same 503 overload response whether the acquire timed out or a driver busy classification surfaced; the underlying transaction/claim behavior remains fail-closed and unchanged.
- No retry is performed internally by the error mapper; `Retry-After` is advisory to the client and does not promise that a retry will succeed. Existing idempotency/replay and settlement behavior remains authoritative.
- Generic database failures are never reclassified as overload; a poisoned/error state remains a 500/internal error and is observable as a defect.
- The response helper attaches headers deterministically and does not consume or mutate the underlying error; request-id propagation remains response-only and bounded as before.
- Documentation reflects that shared-coordination lease loss or database outage maps to existing coordination-unavailable 503 behavior, while pool saturation maps to the new overload 503; no new internal retry queue is created.
- No restart, cancellation, or contention behavior in coordinator/finalization/queue ownership changes.

## 9. Compatibility and migration

No schema, migration, checksum, configuration, dependency, or database changes. The only HTTP behavior change is that a subset of previously 500 publication/finalization database-pool saturation responses becomes 503 with a stable body code and `Retry-After`; general errors keep their status and body semantics. Existing clients that treat 5xx generically continue to work; clients can distinguish `service_busy` and retry after the advertised delay. Endpoint body shape remains JSON with existing fields and content type; no route or method changes. Operator docs and architecture deep dives are updated; historical closure records and evidence JSON stay immutable.

## 10. Required tests

- `rust/src/coordinator/endpoints.rs` unit tests for busy publication, busy finite finalization, busy stream finalization, generic database publication/finalization, `PublicationError::Compensation` exclusion, internal errors, display text, retry hint, and stable body code without database operation/detail leakage.
- `rust/src/coordinator/finalization.rs` supervisor-level test proving a fake `DatabaseError::BackendBusy` finalization failure survives `register` + `wait` as `FinalizationError::BackendBusy` and maps to `EndpointError::BackendBusy`; non-busy failures stay `RetryExhausted`.
- `rust/src/server/inference.rs` and `rust/src/server/middleware.rs` tests proving 503 + `Retry-After` header for busy endpoint errors and pre-response finalization failures, no `Retry-After` for generic/internal errors, stable `service_busy` body code, unchanged existing 429 backpressure/fairness responses, and preserved request-id headers.
- Existing endpoint/middleware/public surface tests remain green; no test expects a database detail string in an HTTP body.
- Full serial Rust workspace suite, strict Clippy default/no-default, `cargo check --no-default-features`, Ruff, Pyright, tooling pytest, release-doc validation, and `git diff --check`.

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

The Rust changes require no database access for endpoint/server unit tests; if an integration test uses PostgreSQL, use a disposable database URL only from an environment variable. Confirm `scripts/qualification_sbc.py` and historical closures/evidence JSON are unchanged.

## 12. Documentation updates

- `docs/deployment.md`: consolidated scaling, pool saturation, overload retry, multi-instance topology, provider fan-in, finalization capacity, raw-body, fairness/admission, SQLite scope, and measured M009 limits guidance.
- `architecture/deep-dive-database.md`: pool `BackendBusy` classification and its HTTP 503 overload boundary; do not change pool sizing.
- `architecture/deep-dive-request-lifecycle.md`: endpoint error mapping and retry header ownership without changing transaction/finalization ownership.
- `architecture/deep-dive-runtime.md`: state the unchanged runtime/transport ceilings and the measured overload boundary with links to deployment guidance.
- `AGENTS.md`: concise overload-mapping and scaling-boundary convention if needed.
- M026 closure record, roadmap/registry entries, and closure citation registration.

## 13. Acceptance criteria

- Direct publication/finalization PostgreSQL `DatabaseError::BackendBusy` maps to HTTP 503 with `Retry-After: 5` and a stable secret-free client code, and the typed busy outcome survives the finalization supervisor on the production path; SQLite busy and generic database/internal failures remain non-overload and never gain a retry hint.
- Response construction is centralized and preserves request-id and existing 429/503 behavior; post-header stream completion remains log-only.
- Operator documentation truthfully records measured ceilings, pool behavior, overload semantics, topology, provider, finalization, raw-body, fairness, and SQLite boundaries without claiming a capacity SLA.
- All gates pass; no schema/config/runtime/transport/provider/SQLite-gate/historical-closure/`scripts/qualification_sbc.py` change lands; M026 closes with registered evidence.

## 14. Stop conditions

Stop and report rather than improvise when: the busy mapping would require changing coordinator/publication/finalization types beyond an additive error variant or leaking database detail; a generic database error cannot be distinguished from `BackendBusy` without broad swallowing; the response helper would alter existing request-id or 429 semantics; documentation facts cannot be matched to code or retained M009 evidence; or any requested clarity would require changing transport ceilings, runtime flavour, pool range, provider architecture, or adding configuration/schema.

## 15. Closure evidence required

The M026 closure record must state the exact endpoint error mapping, response header behavior, test evidence for busy and non-busy paths, documentation updates, every gate outcome, confirmation that no runtime/ceiling/schema/config/provider change landed, and confirmation that historical closure records, evidence JSON, and `scripts/qualification_sbc.py` remain unchanged. It must explicitly say the mapping is an overload signal, not a capacity guarantee.

## 16. Handoff notes

M024 is a hard prerequisite; M025's coordination semantics should be final before documenting lease-loss behavior. Implement the mapping narrowly from `DatabaseError::BackendBusy`, keeping all other database errors internal. Do not add a client retry loop, shared queue, new header vocabulary, or configurable retry delay. Use retained M009 matrix facts and current constants; do not rerun the full matrix for this milestone. Keep tests serial and release-doc validation green.
