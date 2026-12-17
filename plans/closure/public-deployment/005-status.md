# Public Deployment Milestone 005 — Closure Status

Status: closed

Source implementation plan:

- `plans/implementation/public-deployment/005-public-site-surface-and-operator-customization.md`

Source subsystem roadmap:

- `plans/subsystems/public-deployment-roadmap.md#12-milestone-status`

Repository baseline reviewed: `3ac4f8b8bc77f1907418eafa52209cce2abc3394`

Implementation commits or pull requests:

- No commit. The change set is uncommitted on branch
  `feat/routing-exposure-provider-family-correction`, created from `3ac4f8b8`.
  It shares a worktree with the Routing Policy M005 and Request Admission M010
  change sets, which are separate and untouched by this record.

## 1. Executive finding

An operator-public deployment profile now serves a bounded public page set: a
landing page, a pricing page, and a sign-in entry point under `/site`. The
pages are rendered from an immutable branding snapshot carried by the published
runtime generation, so a request reads neither configuration nor the
filesystem, and they carry no admin data, no model list, and no usage figure.
The profile is the switch: there is no on/off key in the configuration, and a
closed profile mounts no public route and reads no operator file. Operator
assets are untrusted input, bounded by a bare-name rule, an allowlisted media
type, a 512 KiB cap, and an immutable `nosniff` response with a
`default-src 'none'` policy.

## 2. Requirement-to-evidence matrix

| Requirement | Evidence | Result | Notes |
|---|---|---|---|
| A closed profile serves no public path | `rust/tests/public_site.rs::a_closed_profile_serves_no_public_path` | pass | 404 for `/site`, `/site/pricing`, and both asset routes with the section fully populated |
| An operator-public profile serves the pages | `rust/tests/public_site.rs::an_operator_public_profile_serves_the_landing_and_pricing_pages` | pass | 200 with the configured brand, the sign-in link, and the HTML content type |
| The public page is unauthenticated | `rust/tests/public_site.rs::the_public_page_is_unauthenticated_but_the_early_return_is_path_scoped` | pass | 200 in managed mode with no cookie, while `/` is still refused |
| The payload carries no admin data | `rust/tests/public_site.rs::the_public_page_carries_no_admin_data` | pass | No admin route, no API path, no sentinel secret |
| Operator markup is escaped | `rust/tests/public_site.rs::operator_supplied_markup_is_escaped` | pass | Script tags, quotes, and tags are escaped |
| An operator asset is served boundedly | `rust/tests/public_site.rs::an_operator_asset_is_served_with_a_bounded_immutable_response` | pass | The allowlisted media type, an immutable cache header, `nosniff`, and `default-src 'none'` |
| A stale digest never serves bytes | same test | pass | A stale digest and an empty slot are both 404 |
| A closed profile reads no file | `rust/tests/public_site.rs::a_closed_profile_resolves_without_touching_the_filesystem` | pass | An unreadable asset directory resolves successfully |
| An unusable asset directory fails the build | `rust/tests/public_site.rs::an_unusable_asset_directory_fails_the_resolution` | pass | A typed, bounded, secret-free error |
| A malformed asset degrades one slot | `rust/tests/public_site.rs::a_malformed_asset_falls_back_to_the_embedded_default_with_one_diagnostic`, `an_oversized_asset_falls_back_with_one_diagnostic` | pass | One diagnostic per refused slot |
| A traversal name is refused | `rust/tests/public_site.rs::an_asset_name_with_a_traversal_sequence_is_refused` | pass | The name rules are a pure, directly tested function |
| The configuration is validated purely | `rust/tests/public_site.rs::the_public_site_configuration_is_validated_purely` | pass | The color grammar, the URL grammar, and every text bound |
| Every leaf is restart-required | `rust/tests/public_site.rs::every_public_site_leaf_is_restart_required`; `rust/tests/runtime_lifecycle_r005.rs::exact_r001_field_dispositions_are_ported` | pass | Nine rows; the census is 169 total, 64 live, 105 restart-required |
| The surface cannot silently widen | `tests/tooling/test_public_site_surface.py` (six guards) | pass | The two gates, the rows, and the profile vocabulary |

## 3. Production implementation evidence

- `rust/src/config.rs`: `PublicSiteConfig` with nine scalar leaves, the
  second `Config` field, and the pure `validate_public_site` rule set.
- `rust/src/public_site.rs`: `BrandAsset`, `PublicSiteBranding`,
  `resolve`, `default_for`, `parse_limit_spec`-style asset classification,
  the snapshot digest, and the embedded stylesheet.
- `rust/src/runtime_lifecycle/generation.rs`: the generation carries the
  snapshot, and the factory resolves it once, before any candidate resource.
- `rust/src/server/mod.rs`: `ServerState.deployment_profile`, the
  profile-gated mount, and the branding handed to the generation.
- `rust/src/server/middleware.rs`: `is_public_site_path` and the
  state-aware early return placed before the access-state read.
- `rust/src/server/public_site.rs`: the four handlers, the page renderers, and
  the asset response.
- `rust/src/server/dashboard/format.rs` and `dashboard/response.rs`: the
  escaping and HTML-response helpers widened to `pub(in crate::server)` so the
  public renderer reuses one implementation instead of owning a second.

## 4. Verification executed

```bash
cargo fmt --manifest-path rust/Cargo.toml --all -- --check
cargo clippy --manifest-path rust/Cargo.toml --workspace --all-targets -- -D warnings
cargo clippy --manifest-path rust/Cargo.toml --workspace --all-targets --no-default-features -- -D warnings
cargo check --manifest-path rust/Cargo.toml --workspace --all-targets --no-default-features
cargo test --manifest-path rust/Cargo.toml --test public_site --test runtime_lifecycle_r005 --test build_manifest --test on_prem_admin_ui -- --test-threads=1
cargo test --manifest-path rust/Cargo.toml --workspace --all-targets -- --test-threads=1
uv run ruff format --check scripts/ tests/tooling/
uv run ruff check scripts/ tests/tooling/
uv run pyright scripts/
uv run pytest tests/tooling/ -q --tb=short --maxfail=1
uv run python scripts/validate_release_docs.py
```

Results on macOS arm64, all local (no CI run):

- `public_site`: 15 passed. `runtime_lifecycle_r005`: 14 passed.
  `build_manifest`: 4 passed. `on_prem_admin_ui`: 16 passed.
- The full serial workspace suite reports 101 `test result: ok` lines and 1387
  passed tests with zero failures, and the tooling suite reports 297 passed and
  1 skipped.

## 5. Plan corrections and deviations

- **Reload row position.** The plan placed the nine rows "between the
  `providers.*` rows and the `readiness_probe.*` rows". The table holds a
  collapsed `providers` row and a `proxies` row, so the rows sit between
  `proxies` and `readiness_probe.enabled`, which is the same lexicographic
  position the plan intended.
- **Schema head.** The plan said the schema head stays v70. M003 ships v71 in
  the same change set, so the head is v71; M005 itself adds no migration.
- **Renderer location.** The plan listed `render_shell` under
  `rust/src/public_site.rs`. It lives in `rust/src/server/public_site.rs`
  instead, because the one escaping helper the plan forbids duplicating is
  reachable only from inside `crate::server`. The plan's stop condition
  ("a second escaping helper appears to be needed") takes precedence over the
  file list, and the plan already places the page renderers in the server
  module.
- **Assignment controls.** M003 places its assignment controls on the plans
  administration page rather than on the users page. This is a file-level
  choice, recorded here so the next milestone does not look for it in the
  wrong place.

## 6. What this milestone does not claim

This milestone does **not** claim an end-to-end run under a started
operator-public profile. That path is gated by the not-implemented arm of the
deployment-profile precedence until a later milestone removes it. The evidence
here is router-level: the pages are exercised against an `AppState` built from
an operator-public configuration, and the resolver, the configuration grammar,
the asset rules, and the reload classification are exercised directly.

## 7. Documentation and operator evidence

- `docs/deployment.md`: a new "Public site" section covering every key, the
  asset-directory contract and its allowlist, the fallback rule, and the fact
  that the operator owns the apex and TLS at the edge.
- `rust/config.example.toml`: the commented `[public_site]` block; the
  runtime manifest is re-locked.
- `AGENTS.md`: the Layout entry and the rule that the public surface is gated
  twice and that operator assets are untrusted input.
- `architecture/overview.md`: the review-index entry and the route topology.
- `CHANGELOG.md`: one `Added` entry.
- `tests/tooling/test_public_site_surface.py`: six guards.
