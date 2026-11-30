# Routing Policy and Capacity Milestone 4 — Closure Status

Status: closed

Source implementation plan:

- `plans/implementation/routing-policy-capacity/004-policy-enforcement-and-projection-correction.md`

Corrective pass over:

- `plans/implementation/routing-policy-capacity/001-policy-store-and-exposure-modes.md`
- `plans/closure/routing-policy-capacity/001-status.md`

Source subsystem roadmap:

- `plans/subsystems/routing-policy-capacity-roadmap.md` (Milestone 4)

Repository baseline reviewed: `69247df781ca191e3d85e68bf1a832e2ac43b8b4`

Implementation commits or pull requests:

- None. The implementation is in the working tree on `main` at the baseline above; no commit was created.

## 1. Executive finding

M001's operator policy now holds on every request path and in both discovery
modes. The independent audit at `69247df7` found four defects and a set of
acceptance items that were claimed but never executed; this pass fixed all four
and made each missing item an executable guard.

The two high-severity defects were:

- the separate-mode discovery projection destructured the catalog pair as
  `(provider_id, model_id)` while the producer emits `(model_id, provider_id)`,
  so every real pair was dropped and separate mode returned only virtual
  aliases. The admin datalists were swapped the same way;
- the compact endpoint and the selector's internal dispatch built routing facts
  with no policy snapshot, so a configured disable did not apply to remote
  compaction and an unreadable store did not fail them closed.

Both are now corrected and guarded by tests that were shown failing on the
pre-correction code. The metadata page renders every stored field beside the
effective upstream value and its source tag, the deep-dive sentence that
overstated no-op audit behavior is corrected, and every acceptance item in the
source plan has a test or a recorded command.

## 2. Requirement-to-evidence matrix

| Requirement | Evidence | Result | Notes |
|---|---|---|---|
| A — separate mode lists `model/provider` per enabled pair | `rust/src/coordinator/endpoints.rs` `qualified_model_ids`; `separate_projection_formats_qualified_ids_and_drops_disabled_pairs`; e2e `separate ids: ['demo-model/demo']` | pass | Fixture is fed by `ModelCatalogCache::snapshot().provider_model_keys`, not hand-written |
| A — unknown provider and disabled pair dropped | same test plus `separate_projection_drops_pairs_whose_provider_is_unknown`; e2e `separate ids after disable: []` | pass | |
| A — admin datalists hold the right identifiers | `datalists_hold_provider_ids_and_model_ids_not_the_swapped_order` | pass | Renderer now destructures the producer order |
| A — regression fails on a deliberate swap | swapped destructure made both projection tests fail with `left: []`; restored to pass | pass | Recorded in section 4 |
| B — chat/streaming honour the disable | `chat_refuses_a_disabled_pair_before_submission`, `streaming_refuses_a_disabled_pair_before_submission` | pass | Upstream submission count unchanged |
| B — compact honours the disable | `compact_refuses_a_disabled_pair_before_submission`; e2e `chat status for a disabled pair: 503` | pass | Removing the capture made compact return 200 from the upstream |
| B — embeddings honour the disable | `a_disabled_embedding_pair_is_refused_before_provider_submission` | pass | HTTP surface, 503, no provider submission |
| B — selector refuses a disabled pin | `the_selector_refuses_a_disabled_pin_without_dispatching` | pass | Pre-correction behaviour returns `Selector` and dispatches |
| B — unreadable store fails every surface closed | `an_unreadable_store_fails_every_surface_closed`, embeddings HTTP case, `an_unmigrated_database_reports_unavailable_and_maps_to_503` | pass | 503 typed, no submission |
| B — one snapshot per request shared with the selector | tooling guard `test_admission_resolves_one_snapshot_per_inference_surface`; `with_routing_policy(Arc::clone(routing_policy))` | pass | Three resolutions, three facts assignments |
| C — stored input-token override renders | `metadata_row_renders_every_stored_field_with_its_upstream_source` | pass | Input column added |
| C — effective value and source tag per field | same test: `128000 (upstream_metadata)`, `16000 (static_config)` | pass | Reaches `get_effective_limits` through `RoutingRouter::effective_model_limits` |
| C — orphaned row says so | `orphaned_metadata_row_says_orphaned_instead_of_inventing_a_value` | pass | |
| C — display-only row still shows inherited limits | `display_only_row_still_shows_the_inherited_limits_and_sources` | pass | |
| D — audit documentation matches the code | `architecture/deep-dive-routing.md`; `uv run python scripts/validate_release_docs.py` | pass | Refused mutation or absent-row revert writes nothing; a repeated save is audited and advances the revision |
| E — triggers on insert/update/delete for both tables | `triggers_advance_the_revision_on_insert_update_and_delete` | pass | Includes an unchanged-value update bumping exactly once |
| E — failed audit rolls the mutation back | `a_failed_audit_rolls_back_the_policy_row_and_the_revision` | pass | Oversized action violates the audit CHECK |
| E — repeated snapshot returns the same `Arc` | `repeated_snapshot_without_a_mutation_returns_the_same_arc` | pass | A mutation publishes a new `Arc` |
| E — typed failure and 503 mapping | `an_unmigrated_database_reports_unavailable_and_maps_to_503` | pass | |
| E — secret-free `Debug` | `debug_names_the_cached_revision_and_no_policy_content` | pass | No display name, actor, model, or provider |
| E — concurrent readers see one complete snapshot | `concurrent_readers_observe_one_complete_snapshot` | pass | Two cold readers race a rebuild |
| E — selection-boundary guard | `tests/tooling/test_routing_selection_boundary.py` | pass | Shown failing on a deliberate `RoutingPolicyService` reference |
| E — candidate-level reason code | `an_operator_disable_excludes_the_pair_with_its_own_reason_code` | pass | `model_disabled_for_provider`; absence inherits |
| E — admin refusals for all five mutation classes | `routing_policy_mutations_refuse_a_bad_token_and_a_non_admin_principal` | pass | Forged, missing, and non-admin attempts all 403 with no write |
| F — discovery end to end, both modes | e2e run: `['demo-model']` then `['demo-model/demo']` | pass | Real binary, isolated HOME, audited admin mutations |
| F — restart | e2e: stop, start, `after restart separate ids: []`, chat 503 | pass | Stored policy re-read from SQLite |
| F — revision-read timing | warm singleton read 1.5 us over 2000 reads; `GET /v1/models` p50 0.4 ms / p95 0.5 ms over 200 loopback requests | pass | Method in section 4 |
| Documentation and changelog | `architecture/deep-dive-routing.md`, `CHANGELOG.md` | pass | Docs validator green |

## 3. Production implementation evidence

- **Discovery projection.** `qualified_model_ids` destructures `(model_id,
  provider_id)` in the producer's order and keeps the known-provider and
  enablement filters. `render_routing_policy` reads the same order, so the
  provider datalist holds provider ids and the model datalist holds model ids.
- **One snapshot per request.** `execute_endpoint_attributed`,
  `execute_compact_finite_attributed`, and `execute_embeddings_attributed` each
  resolve the snapshot once, before virtual resolution, and attach that `Arc`
  to their routing facts. `resolve_concrete` and `resolve_virtual` take it as a
  parameter, and `SemanticSelector::with_routing_policy` carries it into the
  internal dispatch, which also sets the same snapshot on its own routing
  facts and refuses a provider pin the snapshot disables.
- **Metadata page.** `RoutingRouter::effective_model_limits` is a read-only
  accessor over the existing `ModelCatalogCache::get_effective_limits`
  projection; the page renders the stored value beside the effective value and
  its `context_source`/`input_source`/`output_source` tag, and reports a row
  the catalog does not know as `orphaned`.
- **Documentation.** The deep dive states the two-guard enforcement, the
  one-snapshot rule, and the corrected audit rule.
- No migration, configuration key, wire codec, or CLI command changed.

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
cargo test --manifest-path rust/Cargo.toml --test routing_domain -- --test-threads=1
cargo test --manifest-path rust/Cargo.toml --test routing_fail_closed -- --test-threads=1
cargo test --manifest-path rust/Cargo.toml --test catalog_refresh -- --test-threads=1
cargo test --manifest-path rust/Cargo.toml --test on_prem_admin_ui -- --test-threads=1
cargo test --manifest-path rust/Cargo.toml --test gateway_audit -- --test-threads=1
cargo test --manifest-path rust/Cargo.toml --test routing_policy_enforcement -- --test-threads=1
cargo test --manifest-path rust/Cargo.toml --test embeddings_api -- --test-threads=1
cargo build --manifest-path rust/Cargo.toml --locked --release
uv run python scripts/validate_release_docs.py
uv run pytest tests/tooling/ -q --tb=short
```

### Results

All commands above passed locally on macOS arm64 (darwin 25.6.0). The full
workspace suite produced 194 `test result:` lines with zero failures in the
default and the `--no-default-features` pass; the chained run ended with
`MATRIX_OK`. Focused targets: `routing_policy` 12, `routing_domain` 16,
`routing_fail_closed` 6, `catalog_refresh` 7, `on_prem_admin_ui` 15,
`gateway_audit` 2, `routing_policy_enforcement` 5, `embeddings_api` 4 passed with
1 ignored (the live-Ollama qualification test). Tooling: 270 passed, 1 skipped.
Release docs validator: pass.

### Deliberate perturbations

| Guard | Perturbation | Observed | Restored |
|---|---|---|---|
| Pair-order projection | destructure swapped to `(provider_id, model_id)` | both projection tests failed, `left: []` against `right: ["model-a/provider-a", "model-a/provider-b"]` | pass |
| Compact capture | `routing_facts.routing_policy` assignment removed from the compact path | compact returned 200 and the upstream body, so the test failed | pass |
| Selector snapshot | pin refusal and internal facts snapshot both reverted | `left: Selector, right: Default`; the selector dispatched to the disabled pin | pass |
| Selection boundary | `RoutingPolicyService` inserted into `rust/src/routing/eligibility.rs` | guard failed naming the file and the reference | 3 passed |

### End-to-end discovery and restart

Real release binary, isolated `HOME` and config, one cataloged pair, audited
admin mutations over the browser session:

```text
consolidated ids: ['demo-model']
mode=separate status: 303
separate ids: ['demo-model/demo']
disable pair status: 303
separate ids after disable: []
chat status for a disabled pair: 503
after restart separate ids: []
after restart chat status: 503
re-enable status: 303
separate ids after re-enable: ['demo-model/demo']
mode=consolidated status: 303
consolidated ids after restore: ['demo-model']
```

### Timing

Method: `python3 sqlite3` loop against the server's own database for the
singleton revision read, then 200 sequential loopback `GET /v1/models` through
`curl` with p50/p95 from the sorted samples. Local, not CI.

```text
warm revision read: 1.5 us over 2000 reads (sqlite3, local)
GET /v1/models loopback: p50=0.4 ms p95=0.5 ms over 200 requests (local)
```

The revision read is the whole per-request snapshot cost when the revision is
unchanged. Chat, streaming, and embeddings already resolved one snapshot per
request before this pass, so the correction adds a read only to compact, which
previously resolved none. No ranking, wire, or selection-lock work was added.

## 5. Invariant review

- **Deterministic, load-based selection.** No scoring, ordering, or fairness
  input changed; the disable is an exclusion, not a rank.
- **Selector cannot pin an account.** The selector still emits a concrete model
  only; the policy refusal narrows what it may dispatch, never widens it.
- **Selection lock has no I/O.** Unchanged: the snapshot is resolved during
  admission and the guard pins the boundary.
- **One immutable snapshot per request.** Enforced by the shared `Arc` and
  guarded structurally; a mutation during a request changes the next request.
- **Absence versus failure.** Absent rows inherit; an unreadable store returns
  `RoutingPolicyUnavailable` on every surface.
- **Bounded, secret-free reason codes.** `model_disabled_for_provider` is
  unchanged and asserted at the candidate level.
- **Migrations append-only.** No migration or checksum changed; v69 remains the
  latest.
- **Configuration stays parseable.** `models.expose_mode` remains inert and
  `routing.strategy` remains `quota_fair`-only.
- **`/v1/models` shape unchanged.** Only the id set differs by mode, confirmed
  by the e2e run.

## 6. Failure and recovery review

- A store failure is mapped before selection on chat, streaming, compact, and
  embeddings; no surface routes with an empty policy.
- A refused selector pin follows the existing bounded fallback; the parent
  request still receives a typed decision.
- Mutations are one transaction: the rollback test proves a failed audit leaves
  no policy row and no revision bump.
- Restart re-reads rows from SQLite and rebuilds on the first request; the e2e
  run shows a disable surviving stop/start.
- Cancellation, generation retirement, and queue semantics are untouched by
  this pass.

## 7. Migration and compatibility review

No schema change; v69 SQL, checksum, and manifest entries are untouched.
`RoutingRequestFacts`, `FiniteRequest`, and `CompactAdmittedRequest` keep their
shapes; the snapshot capture is internal. The admin routes, CSRF contract, and
admin gate are unchanged, and the page only gained columns. Rollback is a
revert of the corrective change set.

## 8. Security review

- Every mutation class rejects a forged token, a missing token, and a non-admin
  principal before any write, with no audit row produced.
- `RoutingPolicyService::Debug` names only the cached revision.
- Failure bodies are the existing typed envelopes and disclose no provider,
  account, or credential facts.
- The metadata page escapes every identifier it renders, including the source
  tags and the stored display name.

## 9. Documentation and operations

`architecture/deep-dive-routing.md` now states the two-guard enforcement, the
one-snapshot-per-request rule, the metadata page's effective-value rendering,
and the actual audit rule. `CHANGELOG.md` carries the operator-facing
correction. `tests/tooling/test_routing_selection_boundary.py` is the durable
guard against selection regaining a policy or database handle.

## 10. Unresolved findings

| Severity | Finding | Impact | Required action |
|---|---|---|---|
| low | The selector pin refusal and the facts-level policy are deliberately redundant, so removing only the pin check is not observable from a test | none; both refuse before a provider call, and the combined revert fails the guard | none |
| low | CI has not run this change set; all evidence is local | none for correctness; the repository pipeline is the remaining external check | run CI on the commit |
| low | The live-Ollama embeddings qualification test remains `#[ignore]`d as before this pass | none; it is an optional live qualification | unchanged |

## 11. Roadmap disposition

Milestone 4 is closed. M001 is closed through this milestone, and the M002 and
M003 dependencies on it are satisfied; both still need an implementation plan
before they can be dependency-ready.

## 12. Registry updates

Applied in the same change set: the subsystem row, the recently-closed table,
and the blocked rows in `plans/registry.md`, plus the roadmap status table and
the pointer in `plans/closure/routing-policy-capacity/001-status.md`.
