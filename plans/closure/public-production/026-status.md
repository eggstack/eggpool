# Public Production Milestone 026 — Closure Status

Status: closed

Source implementation plan:

- `plans/implementation/public-production/026-overload-backend-busy-mapping-and-scaling-guidance.md`

Source subsystem roadmap:

- `plans/subsystems/public-production-roadmap.md#milestone-26--overload-backendbusy-mapping-and-operator-scaling-guidance`

Repository baseline reviewed: `d61f67aed6958c85000dbabf0c2b41be1279fa72` (branch `feat/auto-20261217-281a7a49`), schema head v90 SQLite and v91 PostgreSQL; no schema or migration changed.

Implementation commits or pull requests:

- Working-tree change set against `d61f67aed6958c85000dbabf0c2b41be1279fa72` — typed PostgreSQL `BackendBusy` overload mapping through publication and finalization, typed busy propagation through the finalization supervisor, centralized endpoint response construction with bounded `Retry-After`, endpoint and middleware test coverage, consolidated operator scaling guidance, architecture/agent documentation updates, and this closure record land together; no separate implementation commit or pull request precedes this record.

## 1. Executive finding

Milestone 026 is closed. Previously `map_publication_error` collapsed every `PublicationError::Database` failure and `map_finite_error`/`map_stream_error` collapsed every `FinalizationError` into HTTP 500, so PostgreSQL pool-acquire saturation was indistinguishable from a defect and carried no retry advice; the finalization supervisor also flattened every failure to a string before the pre-response completion path could see it. The improvement adds a typed `EndpointError::BackendBusy` variant (HTTP 503, `Retry-After: 5`, stable secret-free body code `service_busy`), maps only direct PostgreSQL `DatabaseError::BackendBusy` publication failures and `FinalizationError::BackendBusy` finite/stream failures onto it, keeps `PublicationError::Compensation` as `EndpointError::Claim`, preserves generic database/internal failures as their existing 500/finalization statuses and SQLite `DatabaseError::Busy` as non-overload with no retry hint, and carries a cloneable typed busy marker through the finalization supervisor's watch channel and bounded retry loop so the production pre-response path returns the overload response. One response helper attaches the decimal `Retry-After` header only when the endpoint error reports a retry hint, preserves existing request-id and 429 behavior, covers all enumerated endpoint error branches plus the middleware policy-snapshot endpoint-error path, and leaves post-header stream completion log-only. Operator guidance in `docs/deployment.md` consolidates the ADR-0039/ADR-0040-gated ceilings, PostgreSQL pool behavior and overload semantics, multi-instance topology, provider fan-in, finalization capacity 256, declared-public raw-body budgets, fairness/admission posture, SQLite scope, and the retained M009 measured limits without claiming a capacity SLA. All focused tests and full repository gates pass. No schema, migration, checksum, configuration leaf, dependency, route, method, wire codec, runtime flavour, transport ceiling, provider architecture, SQLite gate, finalization capacity, raw-body budget, or fairness default changed; historical closures, retained evidence JSON, and `scripts/qualification_sbc.py` remain unchanged.

## 2. Requirement-to-evidence matrix

| Requirement | Evidence | Result | Notes |
|---|---|---|---|
| Add a typed overload endpoint error with HTTP 503, bounded retry hint, and stable secret-free body code | `rust/src/coordinator/endpoints.rs:155`, `rust/src/coordinator/endpoints.rs:225`, `rust/src/coordinator/endpoints.rs:242`, `rust/src/coordinator/endpoints.rs:332`, `rust/src/coordinator/endpoints.rs:2366` | pass | `EndpointError::BackendBusy` has a fixed secret-free display string, maps to HTTP 503, reports a 5-second retry hint through the single owner `retry_after_seconds()`, and emits the stable `service_busy` code/message with no database operation or detail. Unit coverage asserts status, display, retry hint, body code, and non-leakage. |
| Narrow publication and finalization mapping to direct PostgreSQL `DatabaseError::BackendBusy`, preserving non-overload classifications | `rust/src/coordinator/endpoints.rs:801`, `rust/src/coordinator/endpoints.rs:821`, `rust/src/coordinator/endpoints.rs:839`, `rust/src/coordinator/finalization.rs:157`, `rust/src/coordinator/endpoints.rs:2366` | pass | Only direct `PublicationError::Database(DatabaseError::BackendBusy { .. })` maps to `EndpointError::BackendBusy`; `PublicationError::Compensation` stays `EndpointError::Claim` and is explicitly pinned; generic database/query/commit/rollback errors, internal errors, and injected errors keep their existing internal/finalization mapping; SQLite `DatabaseError::Busy` stays non-overload with no retry hint. `FinalizationError::BackendBusy` maps through both finite and stream mappers while other finalization errors stay `EndpointError::Finalization`. |
| Preserve a typed busy outcome through the finalization supervisor on the production pre-response path | `rust/src/coordinator/finalization.rs:157`, `rust/src/coordinator/finalization.rs:210`, `rust/src/coordinator/finalization.rs:1051`, `rust/src/coordinator/finalization.rs:1070`, `rust/src/coordinator/finalization.rs:1821`, `rust/src/coordinator/finalization.rs:1868`, `rust/src/coordinator/finalization.rs:1878` | pass | The supervisor watch payload carries a typed job outcome with a `backend_busy` marker plus sanitized detail rather than flattening every failure to a string; `run_command` retains the last `FinalizationError` and converts an exhausted `DatabaseError::BackendBusy` retry loop to `FinalizationError::BackendBusy`; `wait()` returns `BackendBusy` for that marker and `RetryExhausted(detail)` otherwise. A supervisor test drives the real `register` + `wait` path through a cfg(test) forced busy failure and asserts both the typed error and its 503/retry-hint mapping; a non-busy forced failure stays `RetryExhausted`/finalization. |
| Centralize endpoint error response construction and attach `Retry-After` only when a retry hint exists across all enumerated branches | `rust/src/server/inference.rs:492`, `rust/src/server/inference.rs:502`, `rust/src/server/inference.rs:520`, `rust/src/server/inference.rs:907`, `rust/src/server/middleware.rs:1178`, `rust/src/server/middleware.rs:1709` | pass | One response helper builds status, JSON body, content type, request-id headers, and optional decimal `Retry-After`; all enumerated endpoint-error branches (chat completions endpoint error, compact endpoint error and pre-response finalization failure, inference endpoint error, finite pre-response finalization failure, content-encoding refusal) and the middleware policy-snapshot endpoint-error path use it. Busy returns 503 + `Retry-After: 5` + `service_busy`; generic/internal errors gain no header; existing 429 backpressure/fairness responses are unchanged; request-id headers are preserved; post-header stream completion remains log-only. |
| Consolidate truthful operator scaling and overload guidance from code constants and retained M009 facts | `docs/deployment.md:632`, `docs/deployment.md:430`, `docs/api-reference.md:91`, `architecture/deep-dive-database.md:295`, `architecture/deep-dive-request-lifecycle.md:98`, `architecture/deep-dive-runtime.md:105`, `AGENTS.md:197` | pass | The new deployment section covers the unchanged 1,024 connection/in-flight ceilings and Tokio `current_thread` runtime gated by ADR-0039/ADR-0040; multi-instance topology over PostgreSQL versus single-node/SQLite scope; pool default 8, allowed maximum 64, 5-second acquire timeout, coherent diagnostics, and PostgreSQL-only `BackendBusy` overload semantics with SQLite busy excluded; retained M009 raw degradation and aggregate waits with no zero-error guarantee; provider fan-in prerequisite and shared clients; finalization capacity 256 lossless wait with pre-response overload 503 versus post-header log-only; declared-public raw-body budgets and fairness/admission posture; and explicit operating-boundary language rather than a capacity SLA. Release-document validation passes. |
| Preserve no runtime, transport-ceiling, schema, configuration, dependency, route, provider, SQLite-gate, finalization-capacity, raw-body, or fairness change; keep historical records and the qualification SBC runner immutable | Section 4 diff checks; `git diff` against `d61f67aed6958c85000dbabf0c2b41be1279fa72` | pass | Changes are confined to the endpoint/finalization/types, server inference and middleware response path, focused tests, documentation, and planning; schema heads remain v90/v91; no configuration leaf, route, method, wire codec, dependency, runtime/transport ceiling, provider architecture, SQLite gate, finalization capacity, raw-body budget, or fairness default changed; historical closures, retained evidence JSON, and `scripts/qualification_sbc.py` are unchanged. |
| Verification gates pass | Section 4 below | pass | Format check, strict Clippy default and no-default, no-default check, full serial Rust workspace suite, focused endpoint/supervisor/server tests, Ruff, Pyright, full tooling suite, release-document validation, and diff checks are recorded with exact outcomes in Section 4. |
| Documentation, plan, closure, roadmap, registry, and guard agree | `docs/deployment.md`, `docs/api-reference.md`, `architecture/deep-dive-database.md`, `architecture/deep-dive-request-lifecycle.md`, `architecture/deep-dive-runtime.md`, `AGENTS.md`, `plans/implementation/public-production/026-overload-backend-busy-mapping-and-scaling-guidance.md`, `plans/subsystems/public-production-roadmap.md`, `plans/registry.md`, `tests/tooling/test_closure_record_citations.py` | pass | Operator and architecture docs state the overload boundary and scaling facts; the plan declares `implemented`; the roadmap and registry record public-production M026 closed and link this record; this record is registered in the closure citation guard. |

## 3. Production implementation evidence

- `rust/src/coordinator/endpoints.rs`: adds `EndpointError::BackendBusy` with HTTP 503 status, fixed secret-free display, `retry_after_seconds() -> Option<u64>` returning `Some(5)`, and stable `service_busy` body code/message; updates `map_publication_error` to map only direct `PublicationError::Database(DatabaseError::BackendBusy { .. })`, preserves `PublicationError::Compensation` as `EndpointError::Claim`, adds `FinalizationError::BackendBusy` handling in `map_finite_error` and `map_stream_error`, keeps generic/SQLite busy errors non-overload, makes the finite/stream mappers crate-visible for tests, and adds `backend_busy_mapping_tests`.
- `rust/src/coordinator/finalization.rs` and `rust/src/coordinator/mod.rs`: adds non-permanent `FinalizationError::BackendBusy` with class `backend_busy`; changes the supervisor watch payload to a typed job outcome carrying `JobFailure { backend_busy, detail }`; `run_command` retains the last `FinalizationError` and converts an exhausted `DatabaseError::BackendBusy` loop to `FinalizationError::BackendBusy`; `FinalizationHandle::wait()` returns that type for the marker and `RetryExhausted(detail)` otherwise; adds the cfg(test) forced-failure hook and `supervisor_busy_tests` driving the real register/wait path.
- `rust/src/server/inference.rs`: adds centralized endpoint-error response helpers that produce status, JSON body, content type, request-id headers, and optional decimal `Retry-After` from one path; converts every enumerated endpoint error branch (chat completions endpoint error, compact endpoint error, compact pre-response finalization failure, inference endpoint error, finite pre-response finalization failure, content-encoding refusal) to use it; adds `overload_response_tests` proving busy pre-response finalization returns 503 + `Retry-After: 5` + `service_busy` through the supervisor path, non-busy pre-response failures keep the fixed 503 without a retry hint, and post-header stream completion remains log-only.
- `rust/src/server/middleware.rs`: routes `policy_snapshot_error_response` through the shared helper so a busy endpoint error becomes 503 + `Retry-After: 5` + `service_busy`, while generic policy-snapshot errors keep their existing body/status and existing 429 behavior is unchanged; adds `overload_policy_snapshot_tests`.
- `rust/tests/coordinator_finalization.rs`: test-only synchronization hardening of the existing capacity-burst test — waits for both the waiting-registration and capacity-wait counters before asserting, and arms a drop guard that releases the fault-injection barrier on unwinding so a failed assertion cannot leave the runtime drop waiting on a parked worker; no production behavior changed.
- `docs/deployment.md`: adds the consolidated `Scaling and overload guidance` section and overload paragraph covering the named ceilings, topology, pool sizing/overload semantics, measured M009 limits, provider fan-in, finalization capacity, raw-body budgets, fairness/admission posture, and SQLite scope as operating boundaries without a capacity SLA.
- `docs/api-reference.md`, `architecture/deep-dive-database.md`, `architecture/deep-dive-request-lifecycle.md`, `architecture/deep-dive-runtime.md`, and `AGENTS.md`: record the overload boundary, error-mapping ownership, supervisor typed busy marker, unchanged runtime/ceiling facts, and concise repository convention; no database schema, pool sizing, retry engine, or scheduler changed.

Not implemented by this milestone: changing transport ceilings (1,024), Tokio `current_thread`, provider fan-in architecture, SQLite's single gate, finalization capacity 256, raw-body limits, fairness/admission defaults, pool sizing defaults/range, or adding a shared capacity queue, client retry loop, configurable retry delay, new header vocabulary, or new error envelope; no full matrix rerun and no capacity guarantee.

## 4. Verification executed

### Commands run

```bash
cargo fmt --manifest-path rust/Cargo.toml --all -- --check
cargo clippy --manifest-path rust/Cargo.toml --workspace --all-targets -- -D warnings
cargo check --manifest-path rust/Cargo.toml --workspace --all-targets --no-default-features
cargo clippy --manifest-path rust/Cargo.toml --workspace --all-targets --no-default-features -- -D warnings
cargo test --manifest-path rust/Cargo.toml --lib backend_busy_mapping_tests -- --test-threads=1
cargo test --manifest-path rust/Cargo.toml --lib supervisor_busy_tests -- --test-threads=1
cargo test --manifest-path rust/Cargo.toml --lib overload_response_tests -- --test-threads=1
cargo test --manifest-path rust/Cargo.toml --lib overload_policy_snapshot_tests -- --test-threads=1
cargo test --manifest-path rust/Cargo.toml --workspace --all-targets -- --test-threads=1
uv run ruff format --check scripts/ tests/tooling/
uv run ruff check scripts/ tests/tooling/
uv run pyright scripts/
uv run pytest tests/tooling/ -q --tb=short --maxfail=1
uv run python scripts/validate_release_docs.py
git diff --check
git diff --cached -- scripts/qualification_sbc.py
```

### Results

- `cargo fmt --all -- --check`: pass.
- Strict Clippy default and no-default, and no-default `cargo check`: pass.
- Focused endpoint/supervisor/server tests: pass — `backend_busy_mapping_tests` 5 passed, `supervisor_busy_tests` 2 passed, `overload_response_tests` 4 passed, and `overload_policy_snapshot_tests` 3 passed (14/14).
- Full serial Rust workspace suite: pass — 2,258 passed, 0 failed, 63 ignored across 139 test binaries.
- `uv run ruff format --check scripts/ tests/tooling/`, `uv run ruff check scripts/ tests/tooling/`, `uv run pyright scripts/`, full tooling pytest, `uv run python scripts/validate_release_docs.py`, and `git diff --check`: pass — 126 files already formatted, Ruff check clean, Pyright 0 errors, tooling pytest 698 passed and 1 skipped, release-doc validation passed, and `git diff --check` clean; `scripts/qualification_sbc.py` remains unchanged.
- Historical preservation: `git diff` shows no change to historical closure records, retained M009 evidence JSON, or `scripts/qualification_sbc.py`.

## 5. Invariant review

- **Only PostgreSQL pool saturation is overload:** only direct PostgreSQL `DatabaseError::BackendBusy` on publication and `FinalizationError::BackendBusy` on finite/stream finalization map to 503; SQLite `DatabaseError::Busy`, generic PostgreSQL database/query/commit/rollback errors, injected errors, and internal-state errors keep their previous mapping and gain no retry hint.
- **Compensation exclusion:** `PublicationError::Compensation` remains `EndpointError::Claim` even if its primary error is busy, and a regression test pins that exclusion.
- **Secret-free stable overload surface:** the body carries only the stable `service_busy` code/message and the existing endpoint envelope shape/content type; no DSN, database operation/detail, SQLSTATE, constraint name, SQL text, or internal error string reaches the client. `Retry-After` is a bounded fixed 5-second integer used only where an endpoint error reports a retry hint.
- **Supervisor typed outcome:** the busy marker survives `register` + `wait` and bounded retries; non-busy failures stay `RetryExhausted(detail)`, and `FinalizationDrainError`/existing non-busy failure behavior remains compatible.
- **Response path compatibility:** one helper owns status/body/content type/request-id/optional `Retry-After`; existing 429 backpressure/fairness headers and scopes are unchanged; post-header stream completion cannot change status and is logged only with its typed class.
- **No behavior broadening:** authentication, authorization, financial, routing, quota, capacity, and settlement status codes are unchanged except the named busy mapping; no failure becomes success or admission; no client retry loop or internal retry queue is added.
- **Scope and immutability:** transport ceilings (1,024), Tokio `current_thread`, provider fan-in, SQLite gate, finalization capacity 256, raw-body limits, fairness defaults, pool range, schema, migration, configuration, routes, methods, and wire codecs are unchanged; historical closures, retained evidence JSON, and `scripts/qualification_sbc.py` remain untouched.

## 6. Failure and recovery review

- **Pool saturation during publication or finalization:** whether the acquire timed out or a driver busy classification surfaced, the response is the same 503 overload response with `Retry-After: 5` and `service_busy`; underlying transaction and claim behavior remains fail-closed and unchanged.
- **No hidden retry:** the error mapper performs no internal retry; `Retry-After` is advisory only and does not promise the next retry succeeds. Existing idempotency, replay, and settlement behavior remains authoritative.
- **Generic database failure:** a non-busy database, query, commit, rollback, compensation, or internal error is never reclassified as overload; it remains a 500/internal or finalization error observable as a defect.
- **Pre-response versus post-header completion:** a busy finalization error delivered before response handoff returns 503 with the retry header through the shared helper; after headers are sent, stream completion is log-only with a typed class and cannot change status.
- **Middleware policy snapshot:** the policy-snapshot endpoint-error path uses the same helper; a busy error returns 503 + retry header + stable code, while a generic policy-snapshot error keeps its existing fixed `Member policy unavailable` body/status and existing 429 backpressure responses are unchanged.
- **Lease loss and database outages:** shared-coordination lease loss or database outage keep their existing coordination-unavailable 503 behavior; only PostgreSQL pool `BackendBusy` gains the new overload path. No restart, cancellation, or contention ownership changed.
- **Helper determinism:** response construction attaches headers deterministically and neither consumes nor mutates the underlying error; request-id propagation remains response-only and bounded.

## 7. Migration and compatibility review

No schema migration, baseline, checksum, manifest, configuration leaf, dependency, database change, route, or method changed; SQLite head v90 and PostgreSQL head v91 remain. The only HTTP behavior change is that a subset of previously 500 publication/finalization PostgreSQL pool-saturation responses becomes 503 with a stable `service_busy` body code and `Retry-After: 5`; general database/internal failures keep their existing status and body semantics. Existing clients that treat 5xx generically continue to work, and clients may distinguish `service_busy` and retry after the advertised delay. The endpoint body shape remains JSON with existing fields and content type; no wire codec or route change. Operator docs and architecture deep dives are updated; historical closure records and evidence JSON remain immutable. Rollback removes the additive error variant, supervisor marker, response helper, tests, and documentation changes with no persistent-data consequence.

## 8. Security review

- No authentication, authorization, CSRF, audit session, public route, or disclosure behavior changed except the named overload status/header/body marker.
- The overload body is secret-free and stable: no DSN, credential, database operation/detail string, SQLSTATE, constraint name, SQL text, or internal error reaches the client; unit tests assert the body code/message and absence of database detail.
- `Retry-After` is a fixed bounded integer owned by `retry_after_seconds()`, not client input or configuration, and is attached only for errors with a retry hint; request-id headers remain response-only and bounded as before.
- The supervisor busy marker carries only sanitized detail already used for non-busy failed completion; no database error internals are published.
- Focused tests need no database access; where PostgreSQL is exercised by the wider suite, URLs remain environment-only and disposable. No secret-handling or authorization path is relaxable by client input, and `scripts/qualification_sbc.py` remains untouched.

## 9. Documentation and operations

- `docs/deployment.md` gains the consolidated `Scaling and overload guidance` section and overload paragraph: ADR-0039/ADR-0040-gated 1,024 connection/in-flight ceilings and Tokio `current_thread`, multi-instance topology and shared PostgreSQL, pool default 8/max 64/5-second acquire timeout, coherent diagnostics, PostgreSQL `BackendBusy` -> 503 + `Retry-After: 5` + `service_busy` with SQLite busy excluded, retained M009 raw degradation and aggregate pool waits, provider fan-in prerequisite, finalization capacity 256 and pre-response/post-header distinction, declared-public raw-body budgets, fairness/admission posture, SQLite single-gate scope, and operating-boundary language with no capacity SLA.
- `docs/api-reference.md` documents the overload response code/marker; `architecture/deep-dive-database.md`, `architecture/deep-dive-request-lifecycle.md`, and `architecture/deep-dive-runtime.md` record the overload classification, endpoint mapping/response ownership, supervisor typed marker, and unchanged runtime/ceiling facts; `AGENTS.md` adds the concise mapping and scaling-boundary convention.
- `plans/implementation/public-production/026-overload-backend-busy-mapping-and-scaling-guidance.md` declares `implemented`; `plans/subsystems/public-production-roadmap.md` marks public-production M026 closed and adds the closure note; `plans/registry.md` records public-production M026 implemented/closed and updates the Public production subsystem row; `tests/tooling/test_closure_record_citations.py` registers this record.
- Operator guidance states that the mapping is an overload signal, not a capacity guarantee or SLA; sizing must use the retained measured M009 facts and any new capacity claim requires separate accepted-ADR scope and evidence.

## 10. Unresolved findings

| Severity | Finding | Impact | Required action |
|---|---|---|---|
| medium | The overload mapping is an overload signal, not a capacity guarantee; no representative matrix rerun was performed, and residual PostgreSQL pool waits and 500/503 degradation at higher concurrency remain the retained M009 measured limits. | Operators must not treat `service_busy` or `Retry-After` as an SLA or assume transport/runtime ceilings increased; sizing remains bounded by the measured facts. | Size from the retained M009 evidence and deployment scaling guidance; any new capacity claim, ceiling change, runtime change, or post-change matrix result requires separate accepted-ADR scope and evidence. |
| low | A busy finalization that surfaces after response headers are sent cannot change the HTTP status; post-header stream completion logs the typed class only. | A client whose stream has already started may not see an overload status for a busy completion; that behavior preserves the existing response contract but is not an overload response. | Keep the pre-response busy path and post-header log-only distinction in operator guidance; a future protocol change to signal post-header overload would require a separate route/wire design. |
| low | Overload behavior is proven by in-process endpoint, supervisor, response-helper, and middleware tests with deterministic forced busy failures; no live-PostgreSQL end-to-end HTTP overload run was performed for public-production M026. | The typed mapping and response path are covered, while live backend-busy timing and external ingress behavior remain integration evidence outside this milestone. | Rely on the existing PostgreSQL gating and qualification process for end-to-end evidence; treat any live mismatch as a new corrective finding with its own evidence. |

No critical or high finding is open. The medium finding records the absence of a new capacity qualification and the retained measured-limit boundary, not an unresolved correctness defect, and no corrective plan is named or open.

## 11. Roadmap disposition

Milestone closed. `public-production` M026 is implemented and closed, making PostgreSQL pool saturation distinguishable from a defect on the production publication and finalization paths through one typed 503/`Retry-After: 5`/`service_busy` response path, and consolidating the measured public-serving ceilings, pool behavior, topology, provider, finalization, raw-body, fairness, and SQLite boundaries in operator guidance. Focused and full repository gates pass. No schema, migration, configuration, dependency, route, runtime, transport-ceiling, provider, SQLite-gate, finalization-capacity, raw-body, or fairness change landed; historical closures, retained evidence JSON, and `scripts/qualification_sbc.py` remain unchanged; the mapping is an overload signal, not a capacity guarantee.

## 12. Registry updates

Applied in the same change set as this record:

- `plans/implementation/public-production/026-overload-backend-busy-mapping-and-scaling-guidance.md` declares `implemented`.
- `plans/subsystems/public-production-roadmap.md` marks public-production M026 closed with this closure link and the closure note.
- `plans/registry.md` records public-production M026 as implemented with this closure link after public-production M025 and records the Public production subsystem row as closed.
- `tests/tooling/test_closure_record_citations.py` includes this record in `CLOSURE_RECORDS`.
- `docs/deployment.md`, `docs/api-reference.md`, `architecture/deep-dive-database.md`, `architecture/deep-dive-request-lifecycle.md`, `architecture/deep-dive-runtime.md`, and `AGENTS.md` carry the operator and architecture documentation updates.
