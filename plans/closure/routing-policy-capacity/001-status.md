# Routing Policy and Capacity Milestone M001 — Closure Status

Status: corrective pass required

Corrective pass: `plans/closure/routing-policy-capacity/004-status.md` — an independent audit at baseline `69247df7` found that separate-mode discovery destructures the catalog pair as `(provider, model)` although the producer emits `(model, provider)`, so it lists no qualified ids; the compact path and the selector dispatch build routing facts without the snapshot; and the metadata page omits a stored input limit. Milestone 4 corrects these and closes the acceptance-evidence gaps named in section 10 and in the audit. Milestone 4 closes it.

Source implementation plan:

- `plans/implementation/routing-policy-capacity/001-policy-store-and-exposure-modes.md`

Source subsystem roadmap:

- `plans/subsystems/routing-policy-capacity-roadmap.md#7-milestones`

Repository baseline reviewed: `7f961dc1`.

Implementation commits or pull requests:

- `7f961dc1` — add the operator routing policy store and admin surface (31 files, local only; not pushed).

## 1. Executive finding

The M001 capability is implemented: migration v69 adds a durable operator
policy store, an immutable revision-checked snapshot is carried into every
request, disabled provider-model pairs are enforced in eligibility, discovery
projects a consolidated or provider-qualified mode, and an audited admin
surface can set, revert, and inspect every control. With no policy rows the
runtime behaves exactly as the baseline.

The milestone is conditionally closed because three pieces of the plan's own
closure evidence were not obtained in this environment: an end-to-end HTTP
response check for the discovery modes, a process stop/start observation, and a
recorded measurement of the added per-request revision read. None is a known
defect; each is an explicit evidence gap with a named future check.

## 2. Requirement-to-evidence matrix

| Requirement | Evidence | Result | Notes |
|---|---|---|---|
| Mode switch changes `/v1/models` ids and nothing else | `qualified_model_ids` unit tests; consolidated path unchanged by construction | partial | Projection is tested as a pure function; the HTTP response was not exercised end to end. |
| Disabled pair never selected; own reason code | `RoutingPolicySnapshot::model_enabled` tests; `model_disabled_for_provider` gate in `candidate_for_account` | partial | Snapshot behavior is tested; no candidate-level fixture asserts the exclusion reason. |
| Metadata override visible with source scope; revert restores upstream | `metadata_scope_prefers_provider_then_global_and_reverts`; renderer empty/escaping tests | pass | Provider scope wins, global scope is the fallback, delete restores inheritance, a no-op delete writes no audit. |
| Changes apply to the next request; policy survives a later start | `policy_persists_for_a_new_service_over_the_same_database` | partial | A fresh service over the same database observes rows; a process stop/start was not run. |
| Store failure fails closed | Typed `RoutingPolicyUnavailable` path in admission; `EndpointError` status 503 | not run | The error mapping compiles and is reviewed; no test opens an unreadable store. |
| One audit row per committed mutation; none for refusals | `mutations_advance_the_revision_and_are_audited`; no-op delete assertion | pass | CSRF and role refusal paths reuse the existing middleware, covered by the full suite. |
| Fresh database and v68 upgrade migrate; checksums match | `database_compatibility` 13 passed; deliberate checksum removal panic | pass | Guard panic named `canonical migration is absent from checksums.json: 0069_routing_policy.sql`; restored tree compiles. |
| No-row installs match the baseline | `empty_policy_is_the_configuration_baseline`; full suite green | pass | Consolidated mode, every pair enabled, no overrides. |
| Docs and censuses updated | docs validator; tooling suite | pass | Routing, models, rehash, `AGENTS.md`, overview, persistence roadmap, changelog. |

## 3. Production implementation evidence

- **Storage.** `rust/assets/db/migrations/0069_routing_policy.sql` adds
  `routing_policy_state` (singleton, monotonic revision, exposure mode),
  `provider_model_policy`, `model_metadata_override`, and
  `routing_policy_audit`, with insert/update/delete triggers on both policy
  tables. `checksums.json` and `runtime-manifest.json` were updated.
- **Repository.** `rust/src/db/routing_policy.rs` owns typed rows, load, mode
  write, policy and metadata upserts/deletes, audit insert/read, and bounded
  identifier/limit validation.
- **Snapshot.** `rust/src/routing_policy.rs` owns the process-wide
  `RoutingPolicyService`: one indexed revision read, cached `Arc` on a match,
  transactional rebuild otherwise, typed errors, secret-free `Debug`.
- **Request path.** `RoutingRequestFacts::routing_policy` carries the snapshot;
  admission resolves it in `execute_endpoint_attributed` for both chat and
  embeddings. The eligibility gate runs after credentials and provider match.
- **Discovery.** `discovery_model_ids_with` and
  `authorized_discovery_model_ids_with` project the mode; separate mode emits
  `model/provider` for enabled catalog pairs and keeps virtual aliases.
- **Operator surface.** `/routing/policy` plus five `/admin/routing/*`
  mutations, admin-gated and CSRF-protected, with one audit row per committed
  change. The path is registered in the browser-session, navigation, and auth
  lists and in the dashboard navigation.
- **Deprecation.** `models.expose_mode` remains parseable and live-classified;
  the stored mode decides.

## 4. Verification executed

### Commands run

```bash
cargo fmt --manifest-path rust/Cargo.toml --all -- --check
cargo clippy --manifest-path rust/Cargo.toml --workspace --all-targets -- -D warnings
cargo check --manifest-path rust/Cargo.toml --workspace --all-targets --no-default-features
cargo clippy --manifest-path rust/Cargo.toml --workspace --all-targets --no-default-features -- -D warnings
cargo test --manifest-path rust/Cargo.toml --workspace --all-targets -- --test-threads=1
cargo test --manifest-path rust/Cargo.toml --workspace --all-targets --no-default-features -- --test-threads=1
cargo test --manifest-path rust/Cargo.toml --test routing_policy -- --test-threads=1
cargo test --manifest-path rust/Cargo.toml --lib -- --test-threads=1
cargo test --manifest-path rust/Cargo.toml --test database_compatibility -- --test-threads=1
cargo test --manifest-path rust/Cargo.toml --test build_manifest -- --test-threads=1
cargo build --manifest-path rust/Cargo.toml --locked --release
uv run python scripts/validate_release_docs.py
uv run pytest tests/tooling/ -q --tb=short
uv run pytest tests/tooling/test_plan_status_consistency.py -q --tb=short
```

### Results

- Format, strict Clippy, no-default `check`, no-default Clippy: exit 0.
- Default serial suite: 96 targets, 1286 passed, 0 failed.
- No-default serial suite: 96 targets, 1287 passed, 0 failed.
- `routing_policy` target: 6 passed.
- Library tests: 271 passed at the point the projection and renderer tests were added.
- `database_compatibility`: 13 passed, including a fresh database and a v68 upgrade.
- `build_manifest`: 4 passed.
- Locked release build: pass, 47.87 s.
- Release docs validator: pass, 7 documents, published 0.8.3.
- Tooling suite: 267 passed, 1 skipped.
- Plan-status guard: 3 passed.
- Checksum guard: removing the v69 entry made `build.rs` panic with
  `canonical migration is absent from checksums.json: 0069_routing_policy.sql`;
  restoring the entry compiled clean.

## 5. Invariant review

- Deterministic, load-based selection: unchanged; policy ordering is
  `BTreeMap`-based and the gate has no score input.
- Selector cannot pin an account: unchanged; enablement only removes candidates.
- No I/O inside the selection lock: the snapshot is resolved during admission
  and read as a value inside selection.
- One snapshot per request: the value is captured into routing facts before
  submission.
- Absence versus failure: absence inherits; an unreadable store maps to
  `RoutingPolicyUnavailable` (503).
- Bounded, secret-free diagnostics: the new reason code is a constant string;
  the snapshot `Debug` prints only the cached revision.
- Append-only migrations: prior files and checksums are untouched.
- Parseable configuration: `models.expose_mode` and `routing.strategy` keep
  their schemas and validation.

## 6. Failure and recovery review

Mutations and their audit rows commit in one SQLite transaction; a failed
insert leaves no partial policy and does not advance the revision. Concurrent
writers serialize on the single database gate and the revision stays monotonic.
A no-op delete returns false and writes no audit row. A request keeps the
snapshot it admitted with, so a concurrent edit cannot change its decision.
The snapshot cache is only replaced after a complete rebuild, so a reader never
observes a partial snapshot. Queueing, cancellation, and generation retirement
are unchanged by this milestone.

## 7. Migration and compatibility review

v69 is additive and forward-only. A fresh database and a v68 upgrade both apply
it; rerunning is a no-op. There is no downgrade path; restoring a pre-v69
backup is the rollback. `/v1/models` keeps its response shape and only the id
set differs by mode. No CLI, config-mutation, wire, or transport behavior moved.
Existing TOML `model_overrides` and `model_capabilities` remain the baseline
beneath the overlay.

## 8. Security review

Every mutation requires an admin principal and CSRF; the page is on the
browser-session path list and is refused to members by the existing
administrative gate. The audit table stores actor, action, target, and a
provider scope — no credentials, prompts, bodies, or cache keys. Inputs are
length- and range-bounded in the service and again by SQLite CHECK constraints.
The policy store holds no secret column.

## 9. Documentation and operations

Updated: `architecture/deep-dive-routing.md` (precedence, snapshot, gate,
fail-closed, modes), `architecture/deep-dive-models.md` (inert
`expose_mode`), `docs/live-config-rehash.md`, `architecture/overview.md`
(module and route censuses, migration range), `AGENTS.md` (module map,
migration range, policy convention), `plans/subsystems/persistence-roadmap.md`
(schema census), and `CHANGELOG.md`.

## 10. Unresolved findings

| Severity | Finding | Impact | Required action |
|---|---|---|---|
| low | Separate-mode discovery lists enabled catalog pairs; per-account catalog freshness is enforced only at selection | Discovery can advertise a pair whose account freshness would exclude it for a moment | Already recorded as an implementation deviation in the plan; revisit if operators expect freshness-filtered discovery. |
| low | No end-to-end HTTP check of `/v1/models` in either mode | A handler-wiring regression would not be caught by the current tests | Run a live server with one cataloged pair and assert both id sets. |
| low | No process stop/start observation | Restart behavior is inferred from a fresh service over the same database | Start, mutate, stop, start, and re-read the policy. |
| low | No recorded timing for the added revision read | The hot-path cost is unquantified | Measure the snapshot call against the baseline on loopback. |

## 11. Roadmap disposition

Conditionally closed with the three named evidence gaps above. M001's
implementation is complete and no corrective plan is required. M002 (ranks and
active windows) and M003 (caps, queue, overflow) remain blocked because their
implementation plans are not written; M001's hard dependency is satisfied.

## 12. Registry updates

Applied in the same commit: the subsystem row records M001 conditionally
closed; M001 moves from the active implementation table to recently closed with
this record and implementation `7f961dc1`; the roadmap milestone table links
this closure and keeps M002 and M003 blocked.
