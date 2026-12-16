# Deployment Capacity Milestone 012 — Closure Status

Status: closed

Source implementation plan:

- `plans/implementation/deployment-capacity/012-pre-publication-gate-acquisitions.md`

Source subsystem roadmap:

- `plans/subsystems/deployment-capacity-roadmap.md#milestone-12--pre-publication-read-consolidation-and-session-auth-read-separation`

Repository baseline reviewed: `71fff4a3` on branch `feat/routing-exposure-provider-family-correction`.

Implementation commits or pull requests:

- None yet — the implementation and this record are uncommitted working-tree
  changes on top of `71fff4a3`. The commit that carries them also carries the
  roadmap and registry rows.

## 1. Executive finding

A managed inference request now reaches admission through one
`ReadKind::CredentialAdmission` gate acquisition instead of two: the
authentication middleware pins the active generation lease, resolves the access
state and optional personal credential, and — for a verified principal with the
required scope — reads the member-policy revision, routing-policy revision, and
predicted funding source inside the same connection closure. Each fact owner
keeps its own SQL. A request-local seed carries the lease and facts into
`admit_inference_body`; a generation mismatch or an unavailable lease falls
back to a fresh lease and a separate admission-facts read. Browser-session
authentication is one read-only `ReadKind::Session` acquisition, and
`last_used_at` is refreshed in a separate acquisition only when the 15-minute
window is due. A non-consuming `certify_global_refusal` check beside
`admit_at` lets the combined closure skip admission-fact statements when the
global bucket is provably exhausted for every principal shape, while still
deciding credential, scope, epoch, and budget refusals first. No schema,
configuration leaf, reload classification, wire shape, response header,
refusal scope, retry value, or runtime-flavor boundary changed.

## 2. Requirement-to-evidence matrix

| Requirement | Evidence | Result | Notes |
|---|---|---|---|
| One combined managed inference acquisition | `rust/src/server/middleware.rs:146-190`, `rust/src/identity.rs:1512`, `rust/src/request/admission_facts.rs:76`, `rust/tests/fused_admission_read.rs:300` | pass | One `CredentialAdmission` acquisition; steady-state fixture shows `credential_admission_reads` +1 while `credential_reads` and `admission_reads` stay unchanged. |
| Request-local seed, same-generation reuse, and bounded fallback | `rust/src/server/middleware.rs:5`, `rust/src/server/middleware.rs:24`, `rust/src/server/middleware.rs:33`, `rust/src/server/middleware.rs:41`, `rust/src/server/middleware.rs:810`, `rust/src/server/middleware.rs:824`, `rust/src/server/middleware.rs:896`, `rust/tests/fused_admission_read.rs:339`, `rust/tests/fused_admission_read.rs:398`, `rust/src/server/middleware.rs:1330` | pass | Seed carries the lease and facts in request extensions only; a reload discards stale facts and re-reads under the body path's lease; an unavailable lease falls back to credential-only authentication before the later 503. |
| Non-inference credential requests stay credential-only | `rust/src/server/middleware.rs:128`, `rust/src/server/middleware.rs:204-215`, `rust/tests/fused_admission_read.rs:438` | pass | A managed `/v1/models` request performs one legacy `ReadKind::Credential` read and zero combined/admission reads. |
| Read-kind accounting counts each acquisition once | `rust/src/db/connection.rs:186-197`, `rust/src/db/connection.rs:201-206`, `rust/src/db/connection.rs:760-766`, `rust/src/db/qualification.rs:67`, `rust/src/db/qualification.rs:69`, `rust/tests/fused_admission_read.rs:300`, `rust/src/web_session.rs:581` | pass | New `credential_admission_reads` and `session_reads` counters are structurally aligned across the database snapshot and qualification projection; legacy kinds are not double-counted. |
| Browser-session authentication reads without a write transaction | `rust/src/web_session.rs:191`, `rust/src/web_session.rs:203-204`, `rust/src/web_session.rs:581` | pass | Fresh session authentication is one read-only `ReadKind::Session` acquisition and leaves `transaction_count` unchanged. |
| Session refresh is conditional and throttled at 15 minutes | `rust/src/web_session.rs:24`, `rust/src/web_session.rs:253-265`, `rust/tests/on_prem_sessions.rs:94`, `rust/tests/on_prem_sessions.rs:142`, `rust/tests/on_prem_sessions.rs:186`, `rust/tests/on_prem_sessions.rs:218` | pass | Due refresh advances `last_used_at`; concurrent stale authentications produce one effective update; a failed due refresh fails authentication closed; a 13-hour-idle session is rejected after one session read. |
| Certified global refusal is non-consuming and conservative | `rust/src/request/admission_fairness.rs:270`, `rust/src/request/admission_fairness.rs:276`, `rust/src/request/admission_fairness.rs:284-294`, `rust/src/request/admission_fairness.rs:390`, `rust/src/request/admission_fairness.rs:446`, `rust/src/request/admission_fairness.rs:466`, `rust/src/request/admission_fairness.rs:490` | pass | Certification returns only when the global bucket is below one token after refill, every tracked principal bucket has at least one token, and a new-principal slot or stale eviction is available; zero capacity/zero principal rate and every uncertain state fall back. |
| Certified refusal skips admission facts but preserves refusal headers | `rust/src/server/middleware.rs:165-179`, `rust/src/server/middleware.rs:886-895`, `rust/src/server/middleware.rs:961-968`, `rust/tests/fused_admission_read.rs:470` | pass | 429 with `x-eggpool-admission-scope: global` and a retry value in 1..=60; combined read increments once and admission facts read zero. |
| Authentication, scope, credential, epoch, budget, and policy refusals precede fairness | `rust/tests/fused_admission_read.rs:470`, `rust/tests/fused_admission_read.rs:642`, `rust/tests/fused_admission_read.rs:756`, `rust/tests/fused_admission_read.rs:783`, `rust/tests/fused_admission_read.rs:818`, `rust/tests/fused_admission_read.rs:866`, `rust/tests/fused_admission_read.rs:924` | pass | Revoked, missing, scope-denied, epoch-changed, budget-exceeded, and missing-policy cases retain their baseline status and body. |
| Accepted partial-failure precedence is tested | `rust/tests/fused_admission_read.rs:566`, `rust/src/server/middleware.rs:163-199` | pass | With a warmed global bucket exhausted and `routing_policy_state` dropped, credential verification succeeds and the certified refusal returns 429 global with retry 1..=60; combined read +1, admission read +0. |
| Fairness and accounting branch behavior is unchanged | `rust/src/request/admission_fairness.rs:327`, `rust/src/request/admission_fairness.rs:337`, `rust/src/request/admission_fairness.rs:363`, `rust/src/request/admission_fairness.rs:510`, `rust/src/request/admission_fairness.rs:525`, `rust/src/request/admission_fairness.rs:550`, `rust/src/request/admission_facts.rs:149`, `rust/src/request/admission_facts.rs:174`, `rust/tests/server_transport.rs:774`, `rust/tests/server_transport.rs:823`, `rust/tests/server_transport.rs:938`, `rust/src/server/mod.rs:977` | pass | Disabled, allowed, principal-limited, global-limited, and principal-state-capacity cases keep their existing decisions; accounting reads a funding prediction only when enabled. |
| Documentation and full verification matrix | Section 4; Section 9 | pass | Architecture docs updated; all required commands green. |

## 3. Production implementation evidence

- `rust/src/server/middleware.rs:5` defines `InferenceAdmissionSeed`
  holding the generation lease, its generation id, and optional
  `AdmissionFacts`. `matches_active_generation` at
  `rust/src/server/middleware.rs:24` delegates to
  `generation_seed_matches` at `rust/src/server/middleware.rs:33`, which
  requires the seed generation, the lease's generation id, and the active
  generation id to agree. `attach_inference_admission_seed` at
  `rust/src/server/middleware.rs:41` inserts the seed only when a lease was
  acquired; it is called on the legacy shared-key handoff
  (`rust/src/server/middleware.rs:240`), the verified personal-credential
  handoff (`rust/src/server/middleware.rs:278`), and the browser-session
  handoff (`rust/src/server/middleware.rs:445`). The seed holds no secret and
  is dropped with the request.
- `rust/src/server/middleware.rs:55` (`authenticate`) acquires one active
  generation lease for inference paths at `rust/src/server/middleware.rs:128`
  and falls back to credential-only reads when the lease is unavailable or the
  path is not an inference route. The managed path calls
  `Database::call_with_read_kind(ReadKind::CredentialAdmission, ...)` at
  `rust/src/server/middleware.rs:146`; the closure calls
  `identity::access_state_and_principal_with` at
  `rust/src/identity.rs:1512`, then `certify_global_refusal` at
  `rust/src/request/admission_fairness.rs:270` before any admission-fact
  statement. Only when the principal has a user id and the required scope and
  certification does not prove a global refusal does it call
  `admission_facts::read_with_connection` at
  `rust/src/request/admission_facts.rs:76`, which calls each owner's existing
  revision and funding-source reader on the same connection.
- `rust/src/request/admission_facts.rs:50` remains the standalone
  admission-facts read used by fallback paths; its connection-level owner
  `read_with_connection` at `rust/src/request/admission_facts.rs:76` reads
  the model-policy revision, optional routing-policy revision, and funding
  prediction when accounting is enabled. The email/other owners keep their own
  SQL: `identity.rs` owns access-state and credential statements,
  `admission_facts.rs` owns revision/funding statements, and the middleware
  only sequences the calls inside one closure.
- `rust/src/server/middleware.rs:810` (`admit_inference_body`) removes the
  seed at `rust/src/server/middleware.rs:821`, reuses it when
  `matches_active_generation` succeeds at
  `rust/src/server/middleware.rs:824`, and otherwise acquires the active
  generation at `rust/src/server/middleware.rs:827`. When no facts were
  carried, it certifies at `rust/src/server/middleware.rs:888` and falls back
  to the owner read at `rust/src/server/middleware.rs:896`; the no-principal
  branch certifies at `rust/src/server/middleware.rs:961`. The generation
  swap test at `rust/tests/fused_admission_read.rs:339` proves one combined
  read under the original lease and one fallback admission-facts read under the
  newly active generation; `rust/tests/fused_admission_read.rs:398` proves an
  unavailable lease stays credential-only and surfaces the later 503.
- `rust/src/server/middleware.rs:1330` pins the seed matching predicate:
  equal generation ids match only when the lease id matches the active id.
- `rust/src/db/connection.rs:186` adds `ReadKind::CredentialAdmission` and
  `ReadKind::Session` beside `Admission` and `Credential`;
  `DatabaseReadCounts` at `rust/src/db/connection.rs:201` carries
  `credential_admission_reads` and `session_reads`; the atomics
  (`rust/src/db/connection.rs:315-316`), read snapshot
  (`rust/src/db/connection.rs:564-568`), qualification snapshot
  (`rust/src/db/connection.rs:609-613`), and
  `call_with_read_kind` counting match at
  `rust/src/db/connection.rs:760-766` increment one kind per acquisition.
  The offline projection is structurally aligned at
  `rust/src/db/qualification.rs:67`, `rust/src/db/qualification.rs:69`,
  `rust/src/db/qualification.rs:266-267`.
- `rust/src/web_session.rs:180` (`web_session::authenticate`) performs the
  session and user select with `Database::call_with_read_kind(ReadKind::Session)`
  at `rust/src/web_session.rs:191`, computes the freshness flag against
  `SESSION_REFRESH_WINDOW` at `rust/src/web_session.rs:203-204`, and keeps
  the constant-time digest comparison at `rust/src/web_session.rs:235`. Only
  when `refresh_due` is true and a principal was returned does it run the
  separate awaited conditional update at `rust/src/web_session.rs:253-265`
  with the same 15-minute predicate; a database error maps to
  `WebSessionError::Database` and fails authentication closed. The single
  idle-window constant `SESSION_IDLE_WINDOW` remains at
  `rust/src/web_session.rs:23`. Focused tests:
  `rust/src/web_session.rs:581` (one `Session` read, no write
  transaction), `rust/tests/on_prem_sessions.rs:94` (stale refresh only after
  a valid read), `rust/tests/on_prem_sessions.rs:142` (concurrent refresh
  converges to one update), `rust/tests/on_prem_sessions.rs:186` (failed due
  refresh fails closed), `rust/tests/on_prem_sessions.rs:218` (13-hour-idle
  session rejected with one session read).
- `rust/src/request/admission_fairness.rs:270`
  (`certify_global_refusal`) sits beside `admit_at` at
  `rust/src/request/admission_fairness.rs:153` and reuses the limiter lock,
  bucket refill, and `retry_after` arithmetic. It returns `None` when the
  configured global capacity is absent or zero, a principal rate of zero is
  configured (`rust/src/request/admission_fairness.rs:276`), the refilled
  global bucket still has at least one token, any tracked principal bucket has
  fewer than one token, or the principal table is full with no stale bucket to
  evict (`rust/src/request/admission_fairness.rs:284-294`). It only reads
  limiter state (the global bucket is copied before refill), so a certified
  refusal consumes no token and evicts nothing; the housekeeping eviction is
  deferred to the next non-certified `admit_at` call. Tests at
  `rust/src/request/admission_fairness.rs:390`, `:446`, `:466`, `:490`
  cover exact agreement without consuming state, principal-bucket fallback,
  zero principal rate, and full-table fallback; `:327`, `:337`, `:363`,
  `:510`, `:525`, `:550` cover the unchanged disabled/allowed/principal/
  window-boundary/capacity/last-slot behavior.
- `rust/src/server/middleware.rs:165` certifies before the admission-fact
  statements in the combined closure; `rust/src/server/middleware.rs:886-895`
  and `rust/src/server/middleware.rs:961-968` certify on fallback paths before
  reading facts or admitting, and return the existing
  `fairness_limited_response` with the same scope and retry value.
  `rust/tests/fused_admission_read.rs:470` proves a warmed exhausted global
  bucket returns 429 scope `global` with retry 1..=60 while still performing
  the credential read and zero admission reads, and that scope-denied, revoked,
  and missing credentials keep their baseline 403/401 responses first.
  `rust/tests/fused_admission_read.rs:566` pins the accepted partial-failure
  precedence: dropping `routing_policy_state` breaks the admission-fact
  statement while credential verification still succeeds; a certified refusal
  returns 429 global (retry 1..=60), combined read +1, admission read +0.
- `rust/src/request/admission_facts.rs:149` and
  `rust/src/request/admission_facts.rs:174` pin accounting-on funding
  prediction and accounting-off no-funding read; `rust/src/server/mod.rs:977`
  initializes the accounting flag from `billing.allowance_accounting`.
  `rust/tests/fused_admission_read.rs:642`, `:672`, `:702`, `:724`,
  `:756`, `:783`, `:818`, `:866`, `:924` pin revoked-credential
  ordering, policy-revision observation across requests, legacy vs managed
  credential verification, and the retained body/status for revoked, scope,
  epoch, budget, and missing-profile refusals. The end-to-end fairness and
  body-budget tests at `rust/tests/server_transport.rs:774`, `:823`, `:938`
  remain green.

## 4. Verification executed

### Commands run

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

### Results

All required checks passed on the final working tree:

- `cargo fmt --manifest-path rust/Cargo.toml --all -- --check` — exit 0.
- `cargo clippy --manifest-path rust/Cargo.toml --workspace --all-targets -- -D warnings` — exit 0.
- `cargo check --manifest-path rust/Cargo.toml --workspace --all-targets --no-default-features` — exit 0.
- `cargo clippy --manifest-path rust/Cargo.toml --workspace --all-targets --no-default-features -- -D warnings` — exit 0.
- `cargo test --manifest-path rust/Cargo.toml --workspace --all-targets -- --test-threads=1` — exit 0; 128 test-binary result lines, 2,080 passed, 0 failed, 2 ignored (the pre-existing `dashboard_ttft_qualification` manual 10k/100k run and the Ollama-dependent `embeddings_api` test).
- `uv run ruff format --check scripts/ tests/tooling/` — exit 0; 118 files already formatted.
- `uv run ruff check scripts/ tests/tooling/` — exit 0; all checks passed.
- `uv run pyright scripts/` — exit 0; 0 errors, 0 warnings, 0 informations.
- `uv run pytest tests/tooling/ -q --tb=short --maxfail=1` — exit 0; 586 passed, 1 skipped.
- `uv run python scripts/validate_release_docs.py` — exit 0; `status: pass`, `docs_checked: 7`, version 0.8.3.
- `git diff --check` — exit 0; no whitespace errors.

Commands not run: `cargo test --no-default-features` (repository CI policy runs
`check`/`clippy` for the no-default profile, not tests). No live long-running
reload stress or throughput/latency measurement was run; generation reuse and
fallback are proven by the deterministic generation-swap test. No same-harness
execution of the pre-change two-acquisition baseline was run; its acquisition
count is established by the baseline source evidence in plan section 3 and the
unchanged legacy read-kind counters.

## 5. Invariant review

- No authentication, authorization, policy, routing, or budget decision is
  cached across requests: every protected request reads the access state and
  credential and every admission path probes the current policy revisions; the
  request-local seed is dropped with the request.
- One SQLite connection, one gate, one worker, and one transaction per write
  remain. The combined acquisition is one `call_with_read_kind` closure, not
  a second connection or a long-lived transaction; session authentication's
  refresh is a separate awaited `Database::call`, not a write hidden in the
  read closure.
- `admit_at` remains the sole consuming owner of limiter eviction, refill,
  token charge, and refusal vocabulary. `certify_global_refusal` is
  conservative, reads limiter state without mutation, and is recomputed at the
  response boundary; every uncertain state falls back to `admit_at`.
- One generation governs a request: the seed's lease is consumed by the body
  path only when its generation and the active generation match; a mismatch or
  missing seed re-acquires on the body path and re-reads facts, so a retired
  policy snapshot is never reused.
- Session validity predicates, constant-time digest comparison, CSRF digest,
  auth epoch, and principal fields are unchanged. The read query still requires
  `revoked_at IS NULL`, an unexpired `expires_at`, `last_used_at` inside the
  12-hour window, and an active user; the refresh only advances
  `last_used_at` and cannot clear revocation.
- The single `SESSION_IDLE_WINDOW` constant continues to serve
  authentication, the session fence, and retention. `validates_current_session`
  and the admin mutation fence path were not changed.
- Read counters are observations only: one acquisition increments exactly one
  kind, with the combined kind counted once and the legacy kinds unchanged for
  that request.

## 6. Failure and recovery review

- If the combined credential/admission acquisition fails at credential
  resolution, the middleware returns `auth_unavailable` at
  `rust/src/server/middleware.rs:202`, matching the prior credential-read
  failure class. If credential resolution succeeds and the admission-fact
  statement inside the closure fails, `admission_read_failed` is reported as
  a policy snapshot error at `rust/src/server/middleware.rs:194-199`; no
  partial admission facts are applied.
- The accepted partial-failure exception is limited to a store fault between
  the credential statement and the skipped admission-fact statements: when the
  non-consuming certification proves a global refusal, the request returns the
  same 429/global/retry response a healthy store would return. It is pinned by
  `rust/tests/fused_admission_read.rs:566`.
- If the active generation lease cannot be acquired during authentication, the
  middleware performs the prior credential-only read
  (`rust/src/server/middleware.rs:205-214`) so an authentication refusal
  still precedes the later generation-unavailable response; the test at
  `rust/tests/fused_admission_read.rs:398` pins the 401/503 ordering and
  counts.
- A session refresh write failure maps to `WebSessionError::Database` and the
  middleware returns `auth_unavailable` at
  `rust/src/server/middleware.rs:347`; the session is never accepted after a
  failed due refresh. Concurrent stale requests serialize on the single gate
  and the conditional `UPDATE` makes at most one effective refresh.
- Restart clears the in-memory limiter as before; certification holds no
  durable state. A generation reload during a request either keeps the
  request's lease when generations match or causes a bounded re-read under the
  new active lease.

## 7. Migration and compatibility review

No schema migration, configuration leaf, reload classification, wire change,
response header, status code, cookie attribute, CSRF rule, or operator surface
changed. `ReadKind` gains two internal observation variants and
`DatabaseReadCounts`/`QualificationDbSnapshot` gain two bounded counters in
structural alignment (`rust/src/db/qualification.rs:67`,
`rust/src/db/qualification.rs:69`, `rust/src/db/qualification.rs:266-267`).
The session split changes transaction shape only; the 7-day expiry, 12-hour
idle window, 15-minute refresh threshold, cookie attributes, and logout path
are unchanged. The middleware now acquires the active generation lease earlier
for inference paths, but the request still runs under one generation for its
lifetime and a lease-acquisition failure falls back without changing refusal
ordering. Browser-session inference still takes three acquisitions (a combined
access-state-only credential acquisition, a read-only session acquisition, and
the admission-facts read) with a refresh write only when due; the
one-acquisition bound is met by the managed personal-credential inference
path.

## 8. Security review

- Authentication, authorization, and budget outcomes remain exact and
  fail-closed: credential, scope, auth epoch, budget, and member-policy
  refusals are decided before any fairness refusal (`rust/tests/fused_admission_read.rs:470`,
  `:642`, `:756`, `:783`, `:818`, `:866`, `:924`).
- No access state, credential verification, policy snapshot, routing snapshot,
  or funding fact is cached across requests. The request-local seed contains
  only a generation lease and in-memory facts (policy snapshots and a funding
  prediction), carries no secret, and is dropped when the request ends.
- Limiter certification never mutates state and never consumes a token; it
  returns `None` for every uncertain shape (`rust/src/request/admission_fairness.rs:276`,
  `:284-294`), leaving the conservative fallback to `admit_at`. A certified
  refusal is still preceded by credential verification.
- Session lookup remains selector + SHA-256 digest with constant-time
  comparison; the read-only acquisition returns no session for revoked,
  expired, or idle-past-12-hour rows, and the conditional refresh cannot
  resurrect a revoked row or clear `revoked_at`.
- No raw credential, token, digest, policy body, funding detail, or cookie
  value enters logs, diagnostics, the seed, or the new counters.

## 9. Documentation and operations

- `architecture/deep-dive-request-lifecycle.md:116-137` documents the
  one-acquisition managed path, the request-local seed and generation fallback,
  the session read split, and the conservative non-consuming global-refusal
  certification.
- `architecture/deep-dive-database.md:15-34` documents the gate acquisition,
  the read kinds and counters, the session read/refresh split, and that no fact
  is cached across requests.
- `architecture/deep-dive-on-prem-user-access.md:128-133` documents the
  read-only `ReadKind::Session` acquisition, the due-only refresh, fail-closed
  refresh failure, and the shared idle-window constant.
- No operator guide or `rust/config.example.toml` leaf changed because no
  configuration or visible refusal behavior changed.
- `plans/subsystems/deployment-capacity-roadmap.md` and `plans/registry.md`
  record closure and point at this record.

## 10. Unresolved findings

| Severity | Finding | Impact | Required action |
|---|---|---|---|
| low | The managed acquisition test proves the new steady-state count directly but does not execute the pre-change two-acquisition path in the same harness. | The before count rests on the baseline source evidence in plan section 3 plus the unchanged legacy counters, not on an in-test old-code comparison. | None for this milestone; add an old-path comparison only if a future counter change needs that regression proof. |
| low | The plan's single table-driven equivalence regression is represented by focused unit and integration tests across the fair limiter, admission facts, browser-session, and server-transport test files, with the accepted partial-failure precedence pinned at `rust/tests/fused_admission_read.rs:566`. | Every listed branch is covered, but there is not one table-driven test function enumerating all cases. | None for this milestone; consolidate only if a future refactor makes a shared matrix clearer. |
| low | Browser-session inference still takes three gate acquisitions (combined credential-only access-state read, read-only session read, admission-facts read; refresh write only when due), and no sustained high-cardinality concurrent load or live long-running reload throughput measurement was run. | The one-acquisition bound is met for managed personal-credential inference, while browser-session inference removed only its per-request write transaction; concurrency and generation behavior are proven deterministically rather than measured under load. | None for this milestone; profile or compose further only if a later plan changes the session admission path or needs load figures. |

## 11. Roadmap disposition

Milestone closed; no next dependency is blocked by it. Managed inference
requests now take one pre-publication gate acquisition, browser-session
authentication is read-only unless the 15-minute refresh is due, and a certified
global refusal skips admission-fact statements without consuming limiter state
or changing refusal precedence and headers.

## 12. Registry updates

`plans/registry.md` Deployment capacity rows and the
`plans/subsystems/deployment-capacity-roadmap.md` milestone table mark M012
closed and point at this record. No closed milestone disposition or accepted
ADR was changed.
