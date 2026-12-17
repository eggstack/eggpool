# Routing Policy and Capacity Milestone 5 — Closure Status

Status: closed

Source implementation plan:

- `plans/implementation/routing-policy-capacity/005-exposure-model-identity-and-projection-vocabulary-correction.md`

Source subsystem roadmap:

- `plans/subsystems/routing-policy-capacity-roadmap.md#12-milestone-status`

Repository baseline reviewed: `3ac4f8b8bc77f1907418eafa52209cce2abc3394`

Implementation commits or pull requests:

- No commit. The change set is uncommitted on branch `feat/routing-exposure-provider-family-correction`, created from `3ac4f8b8`.

## 1. Executive finding

The exposure vocabulary now has one live owner and one consumer path. The
agent-configuration projection takes its id shape from the effective exposure
mode instead of `models.collapse_models`, so `/v1/models`, the Codex catalog,
the OpenCode renderers, and the integration profile publish the same id set
for one deployment. A model id whose final segment names a configured
provider is no longer reinterpreted as a provider pin. The inert
`models.expose_mode` key is documented as inert and guarded against gaining a
reader. No migration, wire, or selection change landed.

## 2. Requirement-to-evidence matrix

| Requirement | Evidence | Result | Notes |
|---|---|---|---|
| `models.expose_mode` has no runtime reader | `tests/tooling/test_config_surface_authority.py::test_exposure_vocabulary_has_one_live_owner` | pass | Allows only `rust/src/config.rs` and `rust/src/config_reload_policy.rs` |
| One live exposure vocabulary | same guard, pinned to `ExposureMode::parse` arms | pass | Exactly `consolidated` and `separate`; the admin form now calls the parser instead of repeating literals |
| Projection id shape follows the effective mode | `rust/tests/operations_o005.rs::projection_ids_follow_the_exposure_mode` | pass | Consolidated → `static-model`; separate → `static-model/provider-a`; no snapshot → legacy `collapse_models` fallback |
| Exact catalog id wins over a qualifier | `rust/src/catalog/cache.rs::projection_tests::exact_model_id_wins_over_a_provider_qualifier` | pass | Cache-boundary rule; the endpoint delegates through `RoutingRouter::resolve_model_reference` |
| `/v1/models` shape and disabled-pair enforcement unchanged | `rust/tests/routing_policy.rs`, `routing_policy_enforcement.rs`, `operations_o004.rs` in the full matrix | pass | No discovery code changed |
| Configuration and documentation tell the truth | `rust/config.example.toml`, `architecture/deep-dive-routing.md`, `architecture/deep-dive-integrations.md`, `docs/agent-configuration.md`, `CHANGELOG.md`; `scripts/validate_release_docs.py` | pass | Runtime asset manifest hash re-locked after the config-example edit |
| No migration, no schema change | `rust/assets/db/migrations/` untouched; `build_manifest` schema count still 69 | pass | — |

## 3. Production implementation evidence

- `rust/src/operations/integrations.rs`: `read_catalog_models` and the three
  context builders take the effective exposure mode; `projection_is_separate`
  is the single shape decision, and `merge_static_models` receives the same
  flag. `load_catalog_models` resolves the snapshot from the same database and
  returns it alongside the models.
- `rust/src/server/health.rs`: the integration profile resolves the policy
  snapshot once and fails closed with 503 when the store is unreadable,
  matching `/v1/models`.
- `rust/src/catalog/cache.rs` + `rust/src/routing/router.rs`:
  `resolve_model_reference` and the read-only router delegate; the endpoint
  uses them in `resolve_concrete`.
- `rust/src/coordinator/endpoints.rs`: chat/streaming, compact, and embeddings
  facts take the resolver's model id and provider pin instead of re-parsing
  the concrete model string.
- `rust/src/server/dashboard/admin.rs`: the mode form uses
  `ExposureMode::parse`.

## 4. Verification executed

### Commands run

```bash
cargo fmt --manifest-path rust/Cargo.toml --all -- --check
cargo clippy --manifest-path rust/Cargo.toml --workspace --all-targets -- -D warnings
cargo check --manifest-path rust/Cargo.toml --workspace --all-targets --no-default-features
cargo clippy --manifest-path rust/Cargo.toml --workspace --all-targets --no-default-features -- -D warnings
cargo test --manifest-path rust/Cargo.toml --workspace --all-targets -- --test-threads=1
cargo test --manifest-path rust/Cargo.toml --workspace --all-targets --no-default-features -- --test-threads=1
cargo test --manifest-path rust/Cargo.toml --test operations_o004 -- --test-threads=1
cargo test --manifest-path rust/Cargo.toml --test operations_o005 -- --test-threads=1
uv run ruff format --check scripts/ tests/tooling/
uv run ruff check scripts/ tests/tooling/
uv run pytest tests/tooling/ -q --tb=short
uv run python scripts/validate_release_docs.py
```

### Results

All commands pass locally on macOS arm64: the full matrix recorded 194
`test result: ok` lines with zero failures across the default and
no-default-features serial runs; the tooling suite passes; the release-docs
validator reports `status: pass` for 0.8.3. No CI run exists for this change
set yet, because nothing is committed.

## 5. Invariant review

- `/v1/models` response shape unchanged: no code on that path changed, and the
  discovery tests pass.
- A disabled pair stays unselectable and undiscoverable: unchanged, and the
  enforcement target passes on all five surfaces.
- One policy snapshot per request, shared with the selector: unchanged.
- An unreadable store fails inference and both listing surfaces closed.
- Selection stays I/O-free and load-based; no routing-order change.
- Public `FiniteRequest` and `CompactAdmittedRequest` shapes unchanged.
- No credential, prompt, body, or cache key enters a projection.

## 6. Failure and recovery review

- The CLI paths treat an unavailable policy snapshot as "no snapshot" and fall
  back to legacy `collapse_models`; the HTTP profile returns 503 instead. The
  asymmetry is deliberate: a read-only export must work without a migrated
  database, while a served profile must not invent a vocabulary.
- A mid-request mode change cannot affect an admitted request; the projection
  reads the mode once per call.
- Cancellation during projection construction leaves no partial file; the
  atomic-write and ownership-manifest rules are untouched.

## 7. Migration and compatibility review

- No migration and no row-shape change.
- Both id forms resolve, so an existing Codex or OpenCode file keeps working;
  the visible change is that the projection may advertise a different shape.
  The integration-profile revision follows the content hash, and `--sync`
  converges once.
- `models.collapse_models` remains parseable and is the documented pre-policy
  fallback; removing it or re-authorizing `models.expose_mode` still requires
  an ADR.

## 8. Security review

No new endpoint, credential, or persistence. The projection stays secret-free
and bounded; the profile revision remains a sanitized content hash.

## 9. Documentation and operations

`rust/config.example.toml` annotates the inert key; the routing, integrations,
and transcoder deep dives and `docs/agent-configuration.md` state the single
authority; `CHANGELOG.md` records the id-shape consequence. The runtime asset
manifest is re-hashed for the changed example.

## 10. Unresolved findings

| Severity | Finding | Impact | Required action |
|---|---|---|---|
| low | No HTTP-level fixture exercises the exact-id collision end to end. The rule is pinned at the cache boundary and the endpoint assigns the resolver's model and pin. | A future endpoint-side re-parse could regress silently. | Add an upstream-body-capturing fixture when the harness is next extended. |
| low | The plan asked to record the interpretation in bounded routing metadata; no trace field was added. | The interpretation is observable as the resolved model id plus a `None` provider pin, not as a named fact. | Add it with a routing-trace schema change, not incidentally. |
| low | The provider-kind and exposure guards are textual. | An indirect read through a helper would not be caught. | Keep the guards narrow and re-read them when either field gains a plan. |

## 11. Roadmap disposition

M005 is closed. M002 and M003 stay blocked on their own implementation plans,
exactly as before; this pass adds no rank, window, or capacity column and does
not unblock them. No successor is registered in this subsystem.
