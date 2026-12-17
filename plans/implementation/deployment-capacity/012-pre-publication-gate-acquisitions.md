# Deployment Capacity Milestone 012 — Pre-publication read consolidation and session-auth read separation

Status: implemented

Repository baseline: `4571f26b` (branch `feat/routing-exposure-provider-family-correction`), schema head v86. The only working-tree change at baseline is the pre-existing dirty submodule `artifacts/eggpool-eggfetch-030`, which this milestone neither stages nor touches.

Source roadmap:

- `plans/subsystems/deployment-capacity-roadmap.md#milestone-12--pre-publication-read-consolidation-and-session-auth-read-separation`

Long-term requirements:

- `plans/000-long-term-specification.md#2-end-state-invariants-normative` — authorization, admission, and budget decisions remain exact and fail closed.
- `plans/000-long-term-specification.md#5-performance-posture` — the single SQLite gate stays; this milestone reduces the acquisitions taken through it without caching a security decision.
- `plans/001-terminology-and-domain-model.md` — admission, principal, session, and fairness vocabulary.

Applicable ADRs:

- None required. No public status, response header, refusal scope, retry value, authentication rule, configuration leaf, or storage schema changes. If implementing the global-refusal certification would change any observable header or refusal ordering outside the documented partial-failure note, stop and re-evaluate the ADR threshold.

Primary class: infrastructure

## 1. Objective

A managed inference request reaches admission with one pre-publication SQLite gate acquisition instead of two: access-state resolution, optional personal-credential verification, and the admission facts for a verified principal share one acquisition. Browser-session authentication performs a read-only acquisition unless the session's `last_used_at` refresh is due, and a request that can be proved to be refused by the global admission bucket executes no admission-fact statement. Every authentication outcome, refusal status, scope header, retry value, policy decision, and budget outcome remains as it is today, with the one partial-failure qualification stated under section 8.

## 2. Why this milestone is ready

No hard dependency is open. The two-acquisition managed path, the session read-and-update transaction, and the in-memory fairness limiter all exist at baseline; the prior `deployment-capacity` M002 fused the three admission-fact reads into one acquisition and kept each owner's statement. No schema change, config leaf, or new decision record is required for the consolidation or the session split. The global-refusal certification is bounded to a provable subset of limiter states and falls back to today's path whenever the proof does not hold.

Stable interfaces and owners:

- Authentication middleware and inference admission middleware: `rust/src/server/middleware.rs` (`authenticate`, `admit_inference_body`, `fairness_limited_response`).
- Credential read owner: `rust/src/identity.rs::access_state_and_principal`.
- Admission-facts owner: `rust/src/request/admission_facts.rs`.
- Fairness limiter: `rust/src/request/admission_fairness.rs` (`resolve_effective_policy`, `admit_at`).
- Browser sessions: `rust/src/web_session.rs` (`authenticate`, `validates_current_session`).
- Gate and counters: `rust/src/db/connection.rs` (`call`, `call_with_read_kind`, `with_transaction`, `ReadKind`, `DatabaseReadCounts`).

## 3. Current implementation evidence

- A managed inference request takes two gate acquisitions before publication. `authenticate` calls `identity::access_state_and_principal` at `rust/src/server/middleware.rs:78`, which reads the access state and verifies a personal credential under `ReadKind::Credential` (`rust/src/identity.rs:1509-1536`). Later, `admit_inference_body` calls `request::admission_facts::read` at `rust/src/server/middleware.rs:724`, which reads the member-policy revision, the routing-policy revision, and the likely funding source in one acquisition under `ReadKind::Admission` (`rust/src/request/admission_facts.rs:49-110`). Nothing is cached across requests, and the revision probes stay.
- The layers run in order: `authenticate` is outermost, then `admit_inference_body`, on the router in `rust/src/server/mod.rs:1831-1833`. `admit_inference_body` acquires the active generation through `state.runtime.acquire()` (`rust/src/server/middleware.rs:677`), uses the generation's model-policy and routing-policy services for the admission read, and builds the policy snapshot, rebuilding from the store only when the cached snapshot does not carry the probed revision (`middleware.rs:715-770`).
- Browser-session authentication writes on every request. `web_session::authenticate` (`rust/src/web_session.rs:160-205`) opens `database.with_transaction` at `:170`, selects the session and user, verifies the digest in constant time, and unconditionally executes `UPDATE web_sessions SET last_used_at = CURRENT_TIMESTAMP WHERE selector = ?1 AND last_used_at < datetime('now', '-15 minutes')` (`:186-190`) inside the same transaction. Even when the `UPDATE` matches no row, every session-authenticated request pays a write transaction through the single gate.
- `Database::call` and `Database::call_with_read_kind` acquire the same gate permit as `with_transaction` but do not open a transaction (`rust/src/db/connection.rs:675-760`); the gate is a `Semaphore(1)` over one connection worker (`:467`). `ReadKind` has the two documented kinds `Admission` and `Credential`, counted in `DatabaseReadCounts` (`:163-177`).
- Fairness is an in-memory limiter consulted after the admission facts and profile-rate resolution (`middleware.rs:775-812`). `AdmissionFairnessLimiter::admit_at` (`rust/src/request/admission_fairness.rs:153-258`) first handles principal table capacity (evicting one stale bucket or refusing with scope `principal_state_capacity`), then the principal bucket (scope `principal`), then the global bucket (scope `global`). The global effective rate is resolved independently of the member's tier (`resolve_effective_policy`, `:48-68`; `effective_global_rate`, `:88-96`). The refusal response writes `x-eggpool-admission-scope` and `Retry-After` through `fairness_limited_response` (`middleware.rs:905`, `:963`, `:967-1005`).
- The admission-facts read also performs the funding-source prediction only when accounting is enabled; that statement must not run when a provable global refusal makes it irrelevant, while the credential outcome must still decide authentication first.

## 4. Invariants that must not regress

- No authentication or authorization decision is cached across requests; the access state and credential are read on every protected request exactly as today.
- Every refusal keeps its status, body shape, scope value, and retry value. An invalid or missing credential is refused as an authentication failure before any rate-limit refusal, even when a limiter bucket is exhausted.
- A request observes one generation: the lease used for the admission facts is the lease consumed by the handler, and a generation change falls back to re-reading facts under the request's own lease rather than serving stale policy.
- Fairness state is consumed only by `admit_at`. A pre-check used for certification is non-consuming and runs only when its outcome is identical to what `admit_at` would return for every principal and policy shape that could reach it; otherwise the request takes the existing path.
- `admit_at` remains the sole owner of the principal-table eviction, bucket refill, token charge, and refusal vocabulary; no second limiter state or copy is introduced.
- Session validity predicates, constant-time digest comparison, CSRF digest, auth epoch, and principal fields are unchanged. A valid session is never rejected because a housekeeping refresh was split out.
- One SQLite gate, one connection, one transaction per write; no second connection, no lock added around the gate.
- Read counters remain truthful observations: one acquisition is counted once under a single read kind; no acquisition is double-counted.

## 5. Scope

### In scope

- One acquisition on the managed inference path that resolves the access state, verifies an allowed personal credential, and (for a verified principal on an inference path with a generation lease) reads the admission facts.
- Passing the resulting request-local admission seed and lease through request extensions into `admit_inference_body`, with a same-generation check and fallback re-read.
- Splitting `web_session::authenticate` into one read acquisition and a separate awaited update acquisition only when `last_used_at` is older than the 15-minute refresh threshold.
- A certified non-consuming global-refusal fast path that runs no admission-fact statement when the provable global refusal would be identical for any principal, while still verifying the credential first.
- A read-kind counter shape that truthfully records a combined acquisition, tests for all of the above, and request-path architecture documentation.

### Explicitly out of scope

- Caching the access state, credential verification, policy snapshot, routing snapshot, funding facts, or any security decision across requests.
- A durable revocation revision, token verification cache, or session store redesign.
- Changing any fairness window, `max_tracked_principals`, refusal scope, header name, or retry arithmetic.
- Moving the fairness check before authentication, or changing the order in which authentication failures are decided.
- Changing body admission, raw-body budget, the SQLite gate, or the runtime flavor.
- Changing `validates_current_session` or the admin mutation fence path.

## 6. Required production changes

**Combined credential and admission read.** Extend the credential read owner or add a request-path composer that performs, inside one `call_with_read_kind` closure, the existing access-state query, the existing optional personal-credential verification, and — only when a verified managed principal results and the caller is the inference layer — the existing revision and funding-source statements from `admission_facts`. Each fact owner keeps its own SQL; the composer only sequences them on one connection. On non-inference paths, on paths where no personal credential applies, and on the legacy shared-key path, the composer performs the credential statements only. Do not add SQL to `identity.rs` or `admission_facts.rs` that belongs to another owner; call into each owner's connection-level read function.

To read admission facts the authentication middleware needs the generation's policy services. Acquire the active generation lease once for inference paths; if acquisition fails, perform the existing credential-only read so the authentication refusal still precedes the later generation error exactly as today. On success, pass a request-local extension carrying the lease and the admission facts (or absence) forward; `admit_inference_body` consumes that lease instead of acquiring a second one and reuses the facts only when the lease's generation identity matches its own. If no matching seed is available, it performs today's admission-facts read and rebuild only. Never place a secret, credential, or raw policy body in the extension; keep it in process memory solely for the request's lifetime.

**Read accounting.** Add one explicit read kind for the combined acquisition or choose the existing kind that names its primary purpose, but count one acquisition exactly once; add or adjust the bounded counter and tests rather than incrementing both `credential_reads` and `admission_reads` for one permit. Preserve the M002 test's ability to prove the no-duplicate-read guarantee for each compaction.

**Session read and throttled refresh.** In `web_session::authenticate`, perform the session and user select with `Database::call`, select `last_used_at` (or a computed freshness flag) alongside the existing fields, verify the digest in constant time, and return the same `Principal`. If the refresh is due (`last_used_at < datetime('now', '-15 minutes')`), issue a separate awaited update with the same conditional predicate; if updating fails, return the same error class as today (fail closed). Do not update within the read closure. The session's 12-hour sliding validity window still runs from `last_used_at`; a request that reads a valid session and refreshes it is indistinguishable from today's combined transaction to every caller. Concurrent requests may both observe the stale timestamp; the conditional update makes the second a no-op. A revocation racing between read and refresh removes access on the next request exactly as today, and the update never clears `revoked_at`.

**Certified global refusal.** Before the combined read executes, compute a non-consuming certification from the limiter and the effective global rate (which does not depend on member tier). The certification may report a global refusal only when `admit_at` would return `Limited { scope: "global" }` with the same `retry_after_seconds` for every principal identity and every policy the request could resolve to. A sufficient, non-exhaustive example: the response global bucket holds fewer than one token, every tracked principal bucket holds at least one token (refill cannot bring a positive-capacity bucket below one), and a new principal would either be inserted into a full bucket set with room or displace a stale entry under `admit_at`'s existing first step. If the certification is not proven, take the existing path and let `admit_at` decide. When certified, the combined closure still reads the access state and verifies the credential first; only after verification succeeds does it return the certified refusal and skip the admission-fact statements. Middleware returns `fairness_limited_response` with the certified scope and retry value so the headers are byte-identical. The certification never mutates the limiter; the housekeeping eviction `admit_at` would have done is simply deferred to the next non-certified call and cannot admit a request. The certification predicate lives beside `admit_at` and shares its bucket math and threshold constants rather than restating them.

## 7. Ordered work packages

### Work package A — One acquisition for credential and admission facts

Intent: remove one full gate acquisition from every managed inference request without caching a decision or changing authentication order.

Required changes:

- Add the combined read path for the inference layer, acquiring the generation lease at authentication and falling back to the existing two-step path when no lease can be acquired or the path is not an inference route.
- Pass the request-local seed (lease + facts) through extensions; reuse it only on a matching generation; keep the old admission-facts read as the fallback.
- Keep each owner's SQL in its owner; adjust read-kind counting to one count per acquisition.

Acceptance evidence: a focused counter test on a managed inference request shows one pre-publication read acquisition instead of two; a non-inference or lease-unavailable request still follows the old path; a reload race between middleware and handler re-reads facts rather than using a stale generation; no decision changes.

### Work package B — Session authentication reads without a write transaction

Intent: stop paying a write transaction on every browser-session request while preserving 15-minute refresh throttling.

Required changes:

- Split `web_session::authenticate` into a read call and a conditional update; include the freshness fact in the read.
- Preserve error mapping, principal fields, digest comparison, and validity predicates; leave `validates_current_session` and its admin transaction path untouched.

Acceptance evidence: a fresh session request performs one read acquisition and zero write transactions; a request with a stale `last_used_at` performs the read plus one conditional update and sets the timestamp; two simultaneous stale requests converge to one effective update; a write failure fails authentication as before; expired/revoked/12-hour-idle sessions are still refused.

### Work package C — Certified non-consuming global refusal

Intent: skip admission-fact statements when a global refusal is certain and identical for any principal, without changing refusals or consuming state.

Required changes:

- Add the shared non-consuming certification next to `admit_at` using its own constants and arithmetic for global refill and retry-after.
- Integrate it ahead of the admission-fact portion of the combined closure, after credential verification; reuse `fairness_limited_response` and the existing scope vocabulary.

Acceptance evidence: for every limiter state where certification fires, a parallel `admit_at` call on an identical limiter snapshot returns the same decision, scope, and retry value; an invalid credential still receives its authentication refusal when the global bucket is exhausted; the limiter state after a certified refusal has consumed no token and no bucket was removed; a state where certification is not provable falls through unchanged.

### Work package D — Equivalence matrix, guards, and documentation

Intent: prove the whole pre-publication path is decision-preserving.

Required changes:

- Add a table-driven regression covering: access states (legacy shared key, managed active member), credential outcomes (missing, invalid, scope-denied, valid), generation availability, non-inference route, fairness disabled/allowed/limited by principal/limited by global/limited by principal-state-capacity, accounting on/off, and matching/reloading generations. Assert status, body shape, scope header, retry value, budget/policy outcome, and acquisition counts.
- Update the architecture document that explains the request-path gate acquisitions and session authentication so it names the one-acquisition managed path, the session split, and the certification's limits. Do not edit closed milestones' plans or ADRs.
- Keep existing M002 regression tests passing and update expected counters only where the new combined kind requires it.

Acceptance evidence: the matrix passes; counters are asserted per case; the tooling suite and full Rust matrix pass.

## 8. Failure, cancellation, restart, contention semantics

A failed combined read fails closed through the same authentication-unavailable path as today's credential read; admission facts are never partially applied, and a later handler rebuild path reports a policy error as before. If the DB read fails at credential acquisition, both old and new paths fail at authentication. One partial-failure precedence is accepted and must be tested: if credential verification succeeds and the admission-fact statements would have failed, a certified global refusal returns the fairness refusal that a healthy store would return instead of an internal error; this is the only case where the refusal differs from today and it is limited to a store fault between two statements. If the certified refusal computes but the credential is invalid, authentication still refuses; no rate-limit response is emitted to an unauthenticated caller.

Cancellation drops the request after the read; no limiter token was consumed by a certified refusal, and a normal path consumes at most what `admit_at` would. Process restart clears the in-memory limiter as today; the certification carries no durable state. Concurrent requests serialize on the gate for the one acquisition; the limiter lock remains held only for its existing short critical section. A generation reload during a request either keeps the request on its acquired lease or, if the seed's generation does not match, causes a bounded re-read of admission facts; a removal cannot make a request use a retired policy snapshot. Session refresh racing revocation is documented above; no session is resurrected.

## 9. Compatibility and migration

No schema migration, configuration leaf, reload classification, wire change, response header, status code, or operator surface change. The authentication middleware acquires a generation lease earlier for inference paths; requests still run under one generation for their lifetime, and a lease-acquisition failure falls back so authentication refusal ordering stays unchanged. The session split changes database transaction shape only; the sliding 12-hour window, cookie attributes, and logout behavior are identical. The global-refusal certification is an internal short-circuit beneath the same `fairness_limited_response`; every header and retry value matches `admit_at`. Read-kind diagnostics gain one bounded counter or reuse one kind; if a field is added to a test-only read-count projection, keep it structurally aligned across server and offline projections as the repository requires.

## 10. Required tests

- Managed inference acquisition count: one read acquisition before publication; prove the baseline was two in the same test harness.
- Every branch of the equivalence matrix in work package D; compare certified path against uncertified path with identical state.
- Auth precedence: missing, invalid, and scope-denied credentials fail the same regardless of limiter state; legacy shared key path unchanged.
- Fairness: certified refusal does not consume tokens, does not evict, and returns the same scope and retry-after as `admit_at`; a later request after bucket refill behaves identically; principal-state-capacity, principal-limited, allowed, and disabled cases unchanged.
- Generation: same-generation reuse, mismatched-generation fallback re-read, lease-unavailable fallback; no retired snapshot used.
- Session: read-only acquisition count, 15-minute refresh only, concurrent refresh, write failure, all validity predicates, admin fence tests unchanged.
- Existing `deployment-capacity` M002 tests and request-path serial suite remain green; all Rust tests run serially with `--test-threads=1`.

Focused targets (choose matching existing binaries; do not invent names):

```bash
cargo test --manifest-path rust/Cargo.toml --workspace --all-targets admission -- --test-threads=1
cargo test --manifest-path rust/Cargo.toml --workspace --all-targets web_session -- --test-threads=1
```

## 11. Required verification commands

```bash
cargo fmt --manifest-path rust/Cargo.toml --all -- --check
cargo clippy --manifest-path rust/Cargo.toml --workspace --all-targets -- -D warnings
cargo check --manifest-path rust/Cargo.toml --workspace --all-targets --no-default-features
cargo clippy --manifest-path rust/Cargo.toml --workspace --all-targets --no-default-features -- -D warnings
cargo test --manifest-path rust/Cargo.toml --workspace --all-targets -- --test-threads=1
uv run pytest tests/tooling/ -q --tb=short --maxfail=1
```

## 12. Documentation updates

- Update the architecture document that states the request-path acquisition sequence and the session authentication path (the relevant database/runtime deep-dive and the review index wording if it enumerates acquisitions).
- No operator guide or configuration template changes are expected because no leaf or visible behavior changes; if a doc currently states the exact acquisition count, update it to the new count.
- Roadmap `deployment-capacity` M012 body links this plan; closure record updates the status table. Do not alter closed milestones' records.

## 13. Acceptance criteria

- A managed inference request performs one SQLite gate read acquisition before publication instead of two, measured by the repository's read counters, with no security decision cached across requests.
- The decision matrix produces the same status, body, scope header, retry value, policy result, and budget result as baseline for every case, except the explicitly tested partial-failure precedence noted in section 8.
- A browser-session request that does not need a refresh performs one read acquisition and no write transaction; a stale session refreshes with the same 15-minute condition and never disappears from the session's validity window.
- A certified global refusal skips admission-fact statements, leaves limiter state unconsumed, preserves the invalid-credential refusal, and matches `admit_at` decisions and headers exactly.
- One acquisition is counted once; counters and existing M002 tests remain consistent.
- Both feature profiles compile and Clippy cleanly, the serial Rust suite and tooling suite pass, and the closure record states what was not verified.

## 14. Stop conditions

Stop and report rather than improvise if: fusing the reads would require caching an access state, credential, or policy revision; the combined closure cannot preserve each owner's statement ownership; the generation lease cannot be carried consistently with the handler's request lifecycle; the global certification cannot be proven identical to `admit_at` across all policy shapes without locking or mutating state; a refusal scope, header, or retry arithmetic changes; or the session split changes any validity or revocation outcome. Do not widen into credential caching, limiter redesign, or storage connections.

## 15. Closure evidence required

- Diff summary naming the combined acquisition, extension seed, read-kind accounting, session split, and certification owner.
- Acquisition counts before and after for the focused fixture (managed inference and browser session).
- Equivalence matrix results listing each case and observed status/scope/retry/policy outcome.
- Session concurrency/refresh tests and the full serial Rust suite result with real exit code; both Clippy profiles and fmt.
- Tooling suite result and documentation diff list.
- Explicit list of commands not run or cases not verified.

## 16. Handoff notes

- Keep the authentication refusals in their current order; the easiest regression is emitting a fairness response before deciding an invalid credential.
- The fairness certification is opt-in by proof: if a condition is uncertain for a single bucket or policy shape, return no certification and use the normal path.
- Two different generation leases in one request would be a correctness bug; test the mismatch fallback explicitly.
- Session refresh failure mapping must remain distinguishable in middleware; do not swallow the error into an unauthenticated response unless baseline does.
- Run Rust tests with `--test-threads=1`; never stage or touch the dirty submodule `artifacts/eggpool-eggfetch-030`.
