# Request Admission and Wire Milestone 013 — Closure Status

Status: closed

Source implementation plan:

- `plans/implementation/request-admission-wire/013-principal-scoped-body-admission.md`

Source subsystem roadmap:

- `plans/subsystems/request-admission-wire-roadmap.md#milestone-013--principal-scoped-raw-body-admission`

Repository baseline reviewed: `5fd49b5b` on branch
feat/routing-exposure-provider-family-correction.

Implementation commits or pull requests:

- `b4ed312a` — the implementation commit for M013: the principal-scoped
  retained-byte budget in `rust/src/request/resource_budget.rs`, the
  code-owned public ceilings in `rust/src/deployment.rs`, the request-path
  wiring in `rust/src/server/middleware.rs`, the admission context in
  `rust/src/coordinator/endpoints.rs` and `rust/src/coordinator/semantic.rs`,
  the focused target in `rust/tests/server_transport.rs`, the operator
  documentation, and the implementation plan.
- The commit that carries this record also carries the roadmap row and the
  registry rows.

## 1. Executive finding

The milestone is implemented as specified. An explicitly declared public
capacity posture now bounds retained raw inference bytes twice: a 512 MiB
process-wide ceiling and a 64 MiB share per authenticated user. An internal
selector serialization is charged to the user whose request caused it, so one
caller can no longer take the whole instance's retained-byte budget.

The three ways the budget can be exhausted are distinguishable from each
other and from short-window rate limiting, through the existing
`x-eggpool-admission-scope` header: `body_global`, `body_principal`, and
`body_principal_state_capacity`. Every resource refusal keeps the existing
`429` and `Retry-After`.

Explicit local and inherited capacity keep the previous aggregate formula and
the absence of a per-user cap exactly. The configured per-request maximum
stays a maximum and is never an admission promise. No migration, no
configuration leaf, no stored state, and no public request shape changed.

## 2. Requirement-to-evidence matrix

| Requirement | Evidence | Result | Notes |
|---|---|---|---|
| A code-owned public aggregate ceiling and one-eighth per-user share, with no configuration leaf | `rust/src/deployment.rs:307`, `rust/src/deployment.rs:318` | pass | 512 MiB and 64 MiB, declared as design choices rather than measured values. |
| One immutable policy resolved from the leased generation before the body is read | `rust/src/request/resource_budget.rs:47`, `rust/src/server/middleware.rs:699` | pass | The policy carries the posture fact, the aggregate ceiling, the per-principal ceiling, the live request limit, and the active-key bound. |
| Explicit local and inherited capacity keep the existing formula and no per-user cap | `rust/src/request/resource_budget.rs:47` | pass | The non-public policy is `min(max(64 MiB, live_limit), 256 MiB)` with no per-principal ceiling. |
| The posture fact comes from the single capacity owner, without a second vocabulary | `rust/src/deployment.rs:84` | pass | The budget module consumes `is_declared_public()` and names no capacity type; the tooling guard that enforces one owner passes. |
| One bounded ledger commits aggregate bytes, per-user bytes, and key capacity together | `rust/src/request/resource_budget.rs:253` | pass | A short process-local mutex guards both totals; no partial charge is observable and no lock is held across an await. |
| Global checked before principal, principal before key capacity | `rust/src/request/resource_budget.rs:253` | pass | The refusal order is fixed in one place and is the same in the unit and HTTP evidence. |
| Exact release on every termination path, with the key removed at zero | `rust/src/request/resource_budget.rs:289` | pass | The RAII guard's final drop decrements both totals and removes the emptied key. |
| Active keys only, bounded by the existing tracked-principal setting, never evicted | `rust/src/request/resource_budget.rs:253` | pass | A zero-byte reservation occupies no key, and a full key set refuses the new key rather than evicting an active one. |
| The selector body is charged to the originating user under a declared public posture | `rust/src/coordinator/semantic.rs:885`, `rust/src/coordinator/endpoints.rs:756` | pass | The captured context rides in `AdmissionContext` and is re-keyed from `RequestAttribution.user_id`. |
| Local and inherited capacity keep the fixed selector ceiling and global-only accounting | `rust/src/coordinator/semantic.rs:885`, `rust/src/coordinator/semantic.rs:1034` | pass | The selector falls back to the existing 256 MiB global-only reservation. |
| Three body refusal scopes, distinguishable from rate limiting | `rust/src/server/middleware.rs:942`, `rust/tests/server_transport.rs:774` | pass | The rate refusal keeps its existing scope; the byte refusals carry the three new values. |
| One principal refused while another is admitted with global headroom | `rust/tests/server_transport.rs:823` | pass | 32 held requests fill one user's share; the next request from that user is refused with `body_principal` while another user reaches the provider. |
| A distinct principal-key-capacity refusal, recoverable after release | `rust/tests/server_transport.rs:938` | pass | A rate-admitted principal that is new to the body ledger receives `body_principal_state_capacity` and is admitted again after the other reservations release. |
| The reservation follows retained request bytes, not the response stream | `rust/tests/server_transport.rs:2480` | pass | 32 authenticated requests keep response streams open while a further same-user request reserves bytes successfully. |
| Old admissions keep their captured policy across a live body-limit change | `rust/tests/server_transport.rs:1629` | pass | An old leased upload stays accepted after the limit is lowered; a new request under the new generation gets `413`. |
| Aggregate refusal and counter integrity | `rust/src/request/resource_budget.rs:571` | partial | The aggregate refusal is proven at the ledger level with a reduced ceiling, not over HTTP. See section 10. |
| No migration, durable state, configuration leaf, or public request-shape change | Section 3 | pass | Only process-local state was added. |

## 3. Production implementation evidence

- `rust/src/request/resource_budget.rs:36` holds the policy, the request
  context, the typed refusal, and the ledger. One process-local mutex guards
  the aggregate total and the bounded principal map; acquire, grow, and release
  commit both totals inside that one critical section, and the key entry is
  removed when its final byte is released.
- `rust/src/server/middleware.rs:699` resolves the policy from the leased
  generation's declared-public fact, the generation's live body limit, and the
  generation's validated tracked-principal bound, then captures the
  authenticated user id. `rust/src/server/middleware.rs:942` maps each
  refusal to `429`, `Retry-After: 1`, a bounded detail naming only the
  exhausted scope, and the matching `x-eggpool-admission-scope` value.
- `rust/src/coordinator/endpoints.rs:756` carries the captured context in
  `AdmissionContext`, and `rust/src/coordinator/endpoints.rs:1095` re-keys
  the selector's child work from `RequestAttribution.user_id`, so the
  selector's principal key equals the outer request's key.
- `rust/src/coordinator/semantic.rs:885` charges a declared-public selector
  body against the captured per-user policy and the same global total; every
  other posture keeps the previous fixed selector ceiling and global-only
  accounting.
- No schema, migration, table, configuration leaf, stored value, log field, or
  public request shape was added. The public `FiniteRequest` and
  `CompactAdmittedRequest` shapes are untouched.

## 4. Verification executed

### Commands run

```bash
cargo fmt --manifest-path rust/Cargo.toml --all -- --check
cargo test --manifest-path rust/Cargo.toml --lib request::resource_budget -- --test-threads=1
cargo test --manifest-path rust/Cargo.toml --lib deployment -- --test-threads=1
cargo test --manifest-path rust/Cargo.toml --lib coordinator::semantic -- --test-threads=1
cargo test --manifest-path rust/Cargo.toml --test server_transport -- --test-threads=1
cargo clippy --manifest-path rust/Cargo.toml --lib -- -D warnings
uv run pytest tests/tooling/test_deployment_profile_vocabulary.py -q --tb=short
git diff --check
```

### Results

- `cargo fmt --all -- --check` — passed.
- `--lib request::resource_budget` — 9 passed, 0 failed.
- `--lib deployment` — 25 passed, 0 failed.
- `--lib coordinator::semantic` — 6 passed, 0 failed.
- `--test server_transport` — 19 passed, 0 failed. Two of these cases failed
  at first because the loopback fixture created members whose model policy
  denied every inference; the fixture members were narrowed to the test model
  and the two cases then passed.
- `cargo clippy --lib -- -D warnings` — passed. One construction-style
  warning in the middleware was resolved by using a direct
  `AdmissionContext` initializer.
- `uv run pytest tests/tooling/test_deployment_profile_vocabulary.py` — 13
  passed, 0 failed. This is the guard that fails when a second module names
  the capacity vocabulary; it caught that the first implementation did, and it
  passes now that the budget module consumes only the posture fact.
- `git diff --check` — passed.

The full workspace matrix, the no-default-features parity checks, the tooling
suite, the release-doc validator, and the runtime-package-boundary validator
were then run over the combined deployment-capacity M008 and M013 change set.

### Full-matrix verification

```bash
cargo fmt --manifest-path rust/Cargo.toml --all -- --check
cargo clippy --manifest-path rust/Cargo.toml --workspace --all-targets -- -D warnings
cargo check --manifest-path rust/Cargo.toml --workspace --all-targets --no-default-features
cargo clippy --manifest-path rust/Cargo.toml --workspace --all-targets --no-default-features -- -D warnings
cargo test --manifest-path rust/Cargo.toml --workspace --all-targets --no-fail-fast -- --test-threads=1
uv run ruff format --check scripts/ tests/tooling/
uv run ruff check scripts/ tests/tooling/
uv run pyright scripts/
uv run pytest tests/tooling/ -q --tb=short --maxfail=1
uv run python scripts/validate_release_docs.py
uv run python scripts/validate_runtime_package_boundary.py
git diff --check
```

### Full-matrix results

- `cargo fmt --all -- --check` — passed.
- `cargo clippy --workspace --all-targets -- -D warnings` — passed; no warning.
- `cargo check --workspace --all-targets --no-default-features` — passed.
- `cargo clippy --workspace --all-targets --no-default-features -- -D warnings` —
  passed; no warning.
- `cargo test --workspace --all-targets --no-fail-fast -- --test-threads=1` —
  exit status 0; 2,010 passed, 0 failed, 2 ignored. Both ignored cases are
  the repository's pre-existing, explicitly ignored qualifications and not
  this milestone's: the manual file-backed dashboard time-to-first-token
  query-plan qualification, and the Ollama case that needs a local Ollama
  0.17.7 with `nomic-embed-text:latest`.
- `uv run ruff format --check scripts/ tests/tooling/` — passed; 116 files
  already formatted.
- `uv run ruff check scripts/ tests/tooling/` — passed; no diagnostic.
- `uv run pyright scripts/` — passed; 0 errors, 0 warnings, 0 informations.
- `uv run pytest tests/tooling/ -q --tb=short --maxfail=1` — 563 passed, 1
  skipped.
- `uv run python scripts/validate_release_docs.py` — passed; 7 documents
  checked, status `pass`.
- `uv run python scripts/validate_runtime_package_boundary.py` — passed;
  status `pass`.
- `git diff --check` — passed; no whitespace defect.

## 5. Invariant review

- Every inference route still acquires one generation lease before body
  collection and enforces that generation's `server.max_request_body_bytes`.
  Evidence: `rust/src/server/middleware.rs:699`.
- The request-body limit stays a maximum accepted body size, not a promise
  that a body of that size fits an independent budget. Evidence:
  `rust/tests/server_transport.rs:1629`.
- A hard process-wide retained-raw-byte ceiling remains, and only an
  explicitly declared public posture adds a per-user cap. Evidence:
  `rust/src/request/resource_budget.rs:47`.
- The per-user share includes the bytes an internal selector serialization
  retains. Evidence: `rust/src/coordinator/semantic.rs:885`,
  `rust/src/coordinator/semantic.rs:987`.
- The ledger key is the authenticated user id, or one stable unattributed
  key. No credential, session id, body, prompt, or principal identifier
  enters the ledger, a log, or a diagnostic. Evidence: the key type's own
  `Debug` implementation redacts the user id.
- The active-key count is bounded by the already validated tracked-principal
  setting for the captured generation, and no active key is evicted.
  Evidence: `rust/tests/server_transport.rs:938`.
- The global total and the per-principal total change as one accounting
  operation. Evidence: `rust/src/request/resource_budget.rs:253`.
- The reservation follows the retained bytes, not the downstream response
  stream. Evidence: `rust/tests/server_transport.rs:2480`.
- Release is exact once on the guard's final drop, covering early rejection,
  completion, cancellation, disconnect, and unwinding. Evidence:
  `rust/src/coordinator/semantic.rs:1088`.

## 6. Failure and recovery review

- A `Content-Length` above the leased generation's limit remains an early
  `413`, and a malformed length remains a `400`. Observed bytes stay
  bounded by the same limit.
- A raw-budget refusal during the initial reservation or during growth is a
  `429` with `Retry-After` and the precise scope.
- Global, principal, and key-capacity checks run in that fixed order inside
  one critical section, so the reported scope is deterministic when several
  bounds would fail, and no partial charge remains after a failure.
- The ledger is process-wide across generations. A live decrease in the body
  limit does not revoke an old request's captured reservation policy; old
  reservations stay counted until released, so a new request can receive a
  global refusal until usage drains. No active key is evicted to make room.
- `deployment.capacity` is restart-required, so an in-process reload cannot
  switch between the local and declared-public body policies.
  `server.max_request_body_bytes` stays live and affects only newly admitted
  requests. Evidence: `rust/tests/server_transport.rs:1629`.
- A principal at its share is refused without queueing, and a global-full
  refusal may deny every principal until reservations release. No test and no
  wording promises otherwise.
- Restart clears all in-memory counters; no recovery or durable accounting
  exists or is needed.

## 7. Migration and compatibility review

No schema and no migration. `server.max_request_body_bytes` keeps its name,
validation range, default, and live reload classification.
`deployment.capacity` keeps its vocabulary and its restart-required
classification. EggServe's 1 GiB transport ceiling is unchanged.

For explicit local and inherited capacity, including an inherited public
deployment profile, the effective aggregate formula, the absence of per-user
byte accounting, the refusal status, the retry delay, and the request
behaviour are unchanged. Evidence: `rust/src/coordinator/semantic.rs:1034`.

Explicit public capacity changes the aggregate ceiling to 512 MiB and adds a
64 MiB per-user cap. The configured per-request maximum remains a separate
maximum and can be higher than either resource budget, so a request inside
that limit can receive a byte-budget `429`. This is documented plainly in
`docs/deployment.md`.

## 8. Security review

The ledger key is the authenticated user id, so one user's credentials share
one budget. Requests without a user id share one stable unattributed key and
cannot bypass per-user accounting by omitting identity. No credential, request
body, prompt, or principal identifier enters persistence, a log, or a
diagnostic; the key type's own `Debug` implementation prints
`User([redacted])`, and the refusal detail names only the exhausted scope
without publishing a count, a byte total, or an identity. The scope header
carries one of three fixed literal values. The lock is a short synchronous
critical section and is never held while a body is read or a coordinator is
awaited. No DoS bound was widened: the aggregate ceiling and the tracked-key
bound both remain, and a new principal is refused when the key bound is full
rather than displacing an active one.

## 9. Documentation and operations

- `docs/deployment.md` distinguishes the live per-request maximum from the
  process raw-byte budget, states the 512 MiB aggregate and 64 MiB per-user
  caps for a declared public posture, states that local and inherited
  capacity retain current behavior, states that a configured request maximum
  is not an admission guarantee, and lists the three refusal scopes.
- `CHANGELOG.md` carries one entry describing the per-user raw-body
  backpressure and the distinct refusal scope.
- No operator runbook change: the milestone adds no command, no configuration
  leaf, and no recovery step.

## 10. Unresolved findings

| Severity | Finding | Impact | Required action |
|---|---|---|---|
| medium | The aggregate 512 MiB refusal is not exercised over a real socket | The end-to-end path for the global-byte scope is proven only at the ledger level | Accepted for this milestone: with the roughly 2 MiB inference body limit, reaching 512 MiB would need about 256 concurrent uploads and about 1 GiB of process memory, which is not an acceptable routine test cost. The refusal scope, the check order, and the counter integrity are proven deterministically at `rust/src/request/resource_budget.rs:571`. Qualify the end-to-end global refusal on a memory-budgeted hardware target. |
| low | The per-user share and the aggregate ceiling are code-owned design choices, not values justified by a representative-memory measurement | An operator cannot read either number as a measured memory bound | Accepted by design and stated as such in the source plan, the code comment, and `docs/deployment.md`. No change required. |
| low | The ledger accounts retained request bytes, not the process's actual resident set | Actual memory use can differ from the accounted total | Accepted by design; the source plan forbids an exact-RSS claim and the documentation makes no such claim. No change required. |

## 11. Roadmap disposition

Milestone closed. The request-admission-wire roadmap records M013 as closed
with this record. No closed milestone is reopened, no accepted ADR is changed,
and no corrective plan is opened by this record.

## 12. Registry updates

`plans/registry.md` records request-admission-wire M013 as implemented and
closed through this record, and the request-admission-wire roadmap's
milestone status table records M013 as closed. The source plan's status moves
to `implemented`.
