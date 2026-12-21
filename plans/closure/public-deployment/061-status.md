# Public Deployment Milestone 061 — Closure Status

Status: closed

Source implementation plan:

- `plans/implementation/public-deployment/061-public-surface-presentation-corrective.md`

Source subsystem roadmap:

- `plans/subsystems/public-deployment-roadmap.md#milestone-61--public-surface-presentation-corrective`

Repository baseline reviewed: `6c385b86` (branch `feat-auto-20261217-281a7a49`; Public deployment M064 and Public deployment M065 closed at `40ae982d` and `508fcf98`)

Implementation commits or pull requests:

- `c6b9adfc` — implements the public-surface presentation corrections, the code-owned presentation revision, the narrow `group_digits` exposure, the shared form-field rules, the public palette digest pin, and the focused rendered and tooling guards.
- `922c5fd6` — registers Public deployment M064 and Dashboard M017 as correctives over the presentation work.
- `0ec511a4` — applies `published_model_label` to the statistics daily-chart labels and wraps the `/admin/registration` summary table in the shared scroll region.
- `7b351e4f` — registers Public deployment M065 as the corrective for the member shell's classic-scrollbar shortfall.
- `6c385b86` — adds `scrollbar-width:thin` to `.site-nav`, moves `PUBLIC_PRESENTATION_REVISION` to `fe5b2e8c1ea8e4d7`, and extends the member-surface tooling guard.
- `905321de` — closes Dashboard M017 through `plans/closure/dashboard/017-status.md`.
- `40ae982d` — closes Public deployment M064 through `plans/closure/public-deployment/064-status.md`.
- `508fcf98` — closes Public deployment M065 through `plans/closure/public-deployment/065-status.md`.

## 1. Executive finding

Milestone 061 is closed. The public surface presentation defects the browser
audit found are corrected and measured: the methodology renders no literal
`{}`, the footer `Troubleshooting` link sits in the Product column after
`Documentation`, the comparison form stacks at 390 and keeps one row at 1280,
the benchmark scalar reads the same value on the model, benchmark, and
comparison pages, the plan-limit phrase names its window once, the model page
orders its fact sheet before its daily traffic, display names resolve only for a
model in the published offering with the identifier as fallback, block links
measure at least 44px, the metric strip wraps in twos with an odd last span,
and wide tables keep their first column visible. The code-owned
`PUBLIC_PRESENTATION_REVISION` folds into the public `PageValidator`, so an
unchanged revision with unchanged inputs still answers `304` while a code-only
presentation change turns a matching request into a whole `200`.

Two presentation findings were raised during the closure review and closed
through their own corrective milestones: Public deployment M064 corrected the
statistics daily-chart labels that still printed raw identifiers, and Public
deployment M065 added the thin scrollbar gutter that keeps the member shell
inside the 220px first-screen bound on a classic-scrollbar host. Both
corrections are closed through their own closure records and are named in
section 10. No public figure, window, disclosure boundary, route, query
parameter, palette derivation, stylesheet byte, script-free policy, or read
bound changed.

## 2. Requirement-to-evidence matrix

| Requirement | Evidence | Result | Notes |
|---|---|---|---|
| Every named public-surface defect is corrected: no literal `{}`, the footer `Troubleshooting` link sits in the Product column after `Documentation`, the comparison form stacks at 390 and stays one row at 1280, the benchmark scalar agrees across pages, the plan-limit phrase states its window once, the model page orders facts before daily traffic, and display names resolve only for published models with identifier fallback | rust/src/server/public_site.rs:980, rust/src/server/public_site.rs:987, rust/src/server/public_site.rs:2637, rust/src/server/public_site.rs:2871, rust/src/server/public_site.rs:2900-2901, rust/src/server/public_site.rs:3736, rust/src/server/public_site.rs:5495, rust/src/server/public_site.rs:5650, rust/src/server/public_site.rs:5657, rust/src/server/public_site.rs:5673, rust/tests/public_site_models.rs:375, rust/tests/public_site_models.rs:505 | pass | The unit assertions cover the scalar format, the plan window, the methodology placeholder, the display-name fallback, and the section order; the rendered comparison fixture covers the default pair. |
| A code-owned presentation revision folds into the public `PageValidator`; an unchanged revision with unchanged inputs still answers `304`, and a code-only presentation change turns a matching request into a whole `200` | rust/src/public_site.rs:63, rust/src/server/public_site.rs:1502-1510, rust/src/server/public_site.rs:5683-5689, rust/tests/public_site.rs:2492, rust/tests/public_site.rs:2526, rust/tests/public_site.rs:2707, rust/tests/public_site.rs:2739, tests/tooling/test_public_page_validators.py:82 | pass | The constant is `fe5b2e8c1ea8e4d7`; the public-site tests pin a fresh validator and `304`, weak/list/wildcard matching, malformed rejection, and the eligible/ineligible route matrix. |
| Display names resolve only for an identifier in the current published offering; an unpublished identifier keeps its identifier and never exposes a hidden display name | rust/src/server/public_site.rs:909, rust/src/server/public_site.rs:980, rust/src/server/public_site.rs:3422, rust/src/server/public_site.rs:4388, rust/src/server/public_site.rs:4434, rust/tests/public_site_models.rs:1069, rust/tests/public_site_models.rs:1100 | pass | `published_model_label` returns the display name only when the published offering holds the identifier; the fixtures assert a published named model, a published unnamed model, and an unpublished identifier with `Hidden Label` absent. Raw identifiers remain matching keys only. |
| Block links and navigation destinations measure at least 44px; the metric strips, comparison form, and wide tables hold at 390, 1280, 1600, and 1920; and wide tables keep their first column visible | rust/src/public_site.rs:109-110, rust/src/public_site.rs:120-126, rust/src/public_site.rs:169-172, rust/src/public_site.rs:252-259, rust/src/public_site.rs:269-270, rust/src/public_site.rs:289-291, rust/src/public_site.rs:326-330, rust/src/public_site.rs:416-423, rust/src/public_site.rs:578-599, rust/src/public_site.rs:601-611 | pass | Browser measurement of eight public routes at all four viewports records 32 records with zero page overflow; compare stacks at 390 and stays one row at 1280; strips wrap in twos with an odd last span; the statistics aligned headers read the display names in four tables. |
| The public palette digest and the 52-variable vocabulary are unchanged; the public stylesheet bytes and asset manifest are unchanged; the public surface stays script-free under its own content security policy | rust/src/theme.rs:2115, rust/src/theme.rs:2128, rust/src/server/dashboard/tests.rs:1200, rust/tests/public_site.rs:2707 | pass | Every bundled theme's public palette digest is pinned; the console theme still matches 52 variables; the public stylesheet and manifest are untouched; no script, client program, third-party asset, or font was added. |
| `group_digits` is exposed narrowly to `crate::server` and shared by the public and member surfaces; the shared `.form-field`, `.form-stack`, and `.field-help` rules live once in the public stylesheet | rust/src/server/public_site.rs:2674, rust/src/server/member_surface.rs:29, rust/src/public_site.rs:326-330, tests/tooling/test_public_site_member_surface.py:102, tests/tooling/test_public_site_member_surface.py:110-113 | pass | The tooling group asserts the narrow import and the member renderers' `group_digits` calls; member pre-handlers consume the shared styles without adding a stylesheet. |
| The public/member presentation tooling guards, the focused public targets, the full serial workspace suite, and the release-document validation pass | tests/tooling/test_public_site_member_surface.py:167, tests/tooling/test_public_page_validators.py:82, tests/tooling/test_public_site_reference_layout.py:1, tests/tooling/test_public_site_design_language.py:1, rust/tests/public_site.rs:2492 | pass | The public/member tooling group passed 101 tests; the full tooling suite passed 626 tests with 1 skipped; `validate_release_docs.py` passed over 7 documents; the focused and full serial Rust targets passed. |
| The full default and no-default formatting, strict Clippy, and serial workspace matrix pass | rust/tests/public_site.rs:2492 | pass | The isolated serial workspace run reported 137 test binaries and 2,199 passed tests with 0 failed; the no-default check and Clippy exit 0 in both profiles. |

## 3. Production implementation evidence

- `rust/src/public_site.rs:63` carries
  `PUBLIC_PRESENTATION_REVISION = "fe5b2e8c1ea8e4d7"`. The stylesheet at
  `rust/src/public_site.rs:109-110` owns the shell and header, `:120-126` the
  one-row scrolling navigation with 44px links, `:169-172` the 44px breadcrumb
  links, `:252-259` the wrapping metric strip and the scrollable table
  wrapper, `:269-270` the 44px directory row and block links, `:289-291` the
  sticky first column, `:326-330` the shared `.form-stack`, `.form-field`,
  and `.field-help` rules, `:416-423` the period control, `:578-599` the
  two-column phone grid with the odd-last span, and `:601-611` the compact
  phone shell.
- `rust/src/server/public_site.rs:1502-1510` folds the code-owned revision
  into the `PageValidator` through `with_presentation_revision`.
  `conditional_public_html_response` at `rust/src/server/public_site.rs:5162`
  keeps the `ETag`/`If-None-Match`/`304` path and the security headers.
- `benchmark_scalar` at `rust/src/server/public_site.rs:987` is called by the
  model page at `:3015` and `:3043` and by `render_period_benchmarks` at
  `:4495`. `plan_limit_phrase` at `rust/src/server/public_site.rs:2637`
  states the window once. `render_model_page` at
  `rust/src/server/public_site.rs:2871` renders the fact sheet at `:2900`
  before the daily traffic at `:2901`. `render_comparison_control` at
  `rust/src/server/public_site.rs:3736` stacks the label above the select at
  390 and keeps one row at 1280. The footer at
  `rust/src/server/public_site.rs:5495` places `Troubleshooting` after
  `Documentation` in the Product column. The sign-in block link at
  `rust/src/server/registration.rs:261` carries `.site-block-link`.
- `PublishedModels::display_name` at `rust/src/server/public_site.rs:909`
  and `published_model_label` at `:980` resolve a display name only for a
  published identifier. The directory reads it at `:3422`, the leaderboard at
  `:4388`, per-model rows at `:4434`, pricing rates at `:2708` and `:2711`,
  and the statistics chart labels at `:4667`, `:4826`, and `:4993`.
- `group_digits` at `rust/src/server/public_site.rs:2674` is
  `pub(in crate::server)` and is imported at
  `rust/src/server/member_surface.rs:29`. The unit tests
  `public_presentation_scalars_keep_their_readable_format` at
  `rust/src/server/public_site.rs:5650`, `a_plan_window_scopes_every_published_cap`
  at `:5657`, `methodology_markup_contains_no_literal_format_placeholder`
  at `:5673`, and `changing_the_public_presentation_revision_changes_the_validator`
  at `:5683-5689` pin the rules.
- Public Deployment M064's corrective at `0ec511a4` passes the published
  offering into the statistics render path so the aligned-table headers, legend
  names, tooltip lines, and bucket aria-label descriptions use
  `published_model_label`; its focused fixture is
  `rust/tests/public_site_models.rs:1100`. Public Deployment M065's corrective
  at `6c385b86` adds `scrollbar-width:thin` to `.site-nav`, moves the
  presentation revision, and extends the member-surface guard at
  `tests/tooling/test_public_site_member_surface.py:167`.
- `rust/tests/public_site.rs:2492` pins the fresh validator and `304`;
  `rust/tests/public_site.rs:2526` pins weak/list/wildcard and malformed
  matching; `rust/tests/public_site.rs:2707` and `:2739` pin the surfaces that
  carry no validator. `rust/tests/public_site_models.rs:1069` pins the
  directory and comparison display title, and `:1100` pins the statistics
  chart labels.
- No migration, schema change, configuration leaf, route, query parameter,
  stored value, palette colour, font, script, third-party asset, or dependency
  changed. The stored page vocabulary stays at eight slugs, the documentation
  vocabulary at six code-owned topics, and the public palette digest and
  52-variable count are unchanged at `rust/src/theme.rs:2128` and
  `rust/src/server/dashboard/tests.rs:1200`.

## 4. Verification executed

### Commands run

```bash
cargo fmt --manifest-path rust/Cargo.toml --all -- --check
cargo clippy --manifest-path rust/Cargo.toml --workspace --all-targets -- -D warnings
cargo check --manifest-path rust/Cargo.toml --workspace --all-targets --no-default-features
cargo clippy --manifest-path rust/Cargo.toml --workspace --all-targets --no-default-features -- -D warnings
TMPH=$(mktemp -d /tmp/eggpool-test-state.XXXX) && XDG_STATE_HOME=$TMPH/state EGGPOOL_RUNTIME_DIR=$TMPH/runtime cargo test --manifest-path rust/Cargo.toml --workspace --all-targets -- --test-threads=1
cargo test --manifest-path rust/Cargo.toml --test public_site -- --test-threads=1
cargo test --manifest-path rust/Cargo.toml --test public_site_models -- --test-threads=1
cargo test --manifest-path rust/Cargo.toml --test public_site_model_pages -- --test-threads=1
cargo test --manifest-path rust/Cargo.toml --test public_site_stats_leaderboard -- --test-threads=1
cargo test --manifest-path rust/Cargo.toml --test public_site_stats_window -- --test-threads=1
cargo test --manifest-path rust/Cargo.toml --test public_site_stats_period -- --test-threads=1
cargo test --manifest-path rust/Cargo.toml --test public_site_stats_interaction -- --test-threads=1
cargo test --manifest-path rust/Cargo.toml --test public_site_benchmarks -- --test-threads=1
cargo test --manifest-path rust/Cargo.toml --test public_site_content -- --test-threads=1
cargo test --manifest-path rust/Cargo.toml --test public_site_markdown_pages -- --test-threads=1
cargo test --manifest-path rust/Cargo.toml --test public_member_surface -- --test-threads=1
cargo test --manifest-path rust/Cargo.toml --test public_registration -- --test-threads=1
uv run pytest tests/tooling/test_public_site_design_language.py tests/tooling/test_public_site_reference_layout.py tests/tooling/test_public_site_member_surface.py tests/tooling/test_public_site_theme.py tests/tooling/test_public_site_appearance.py tests/tooling/test_public_site_surface.py tests/tooling/test_public_mobile_legibility.py tests/tooling/test_public_model_pages.py tests/tooling/test_public_page_validators.py tests/tooling/test_public_pricing.py tests/tooling/test_member_request_log.py tests/tooling/test_member_client_configuration.py -q --tb=short --maxfail=1
uv run ruff format --check scripts/ tests/tooling/
uv run ruff check scripts/ tests/tooling/
uv run pyright scripts/
uv run pytest tests/tooling/ -q --tb=short --maxfail=1
uv run python scripts/validate_release_docs.py
git diff --check
```

### Results

- Formatting, strict Clippy in both profiles, and the no-default check: exit 0.
- Full isolated serial workspace suite: 137 test binaries reported `test result: ok`; 2,199 passed, 0 failed.
- Focused public targets: `public_site` 74 passed; `public_site_models` 26 passed; `public_site_model_pages` 1; `public_site_stats_leaderboard` 5; `public_site_stats_window` 5; `public_site_stats_period` 9; `public_site_stats_interaction` 9; `public_site_benchmarks` 3; `public_site_content` 17; `public_site_markdown_pages` 12; `public_member_surface` 19; `public_registration` 17 — all with 0 failed.
- Public/member presentation tooling group (12 files): 101 passed, 0 failed.
- `ruff format --check` reported 123 files formatted; `ruff check` reported all checks passed; `pyright scripts/` reported 0 errors.
- Full tooling suite: 626 passed, 1 skipped in 134.24s.
- `validate_release_docs.py`: status pass over 7 documents; `git diff --check`: exit 0.
- Browser measurement on the local fixture at 390x844, 1280x800, 1600x900, and 1920x1080 over eight public routes records 32 records with zero page overflow: the header plus navigation measures 140.71 at 390 on the model, comparison, pricing, and statistics routes and 111.95 on registration, and 151.72/129.28 at 1280 and above; the comparison form stacks at 390 (label above select, 8px gap, 44px select, 50.39px button) and shares one row at 1280 (8px gap); the strips wrap 7 items as [2,2,2,1], 5 items as [2,2,1], and 11-12 items as [2,2,2,2,2,1], with [5,2] and [4,4,3] rows at 1280; the footer columns are Product, Service, and Legal with `Documentation`, `Troubleshooting`, `Quickstart`, and `Models and routing` under Product; the plan-limit phrases read `per day: 500 requests · 2,000,000 tokens · 4 concurrent requests` and `per day: 5,000 requests · 20,000,000 tokens · 20 concurrent requests`; the statistics aligned headers read `Day | Northstar Opus | Northstar Haiku | Northstar Sonnet | Total` in four tables with display names 122/123 times and one raw identifier each; the model page reads `Northstar Sonnet` twice and the raw identifier once; and the benchmark scalar reads `79.2`.
- Public Deployment M065's deliberate-removal demonstration: removing `scrollbar-width:thin` failed `tests/tooling/test_public_site_member_surface.py:167`; the rule was restored and the tree was clean.
- Measurement limits: the browser pass covers the four named viewports on the local fixture only; no 768/1024, real-device, non-default theme contrast, or performance claim is made.

## 5. Invariant review

- A display name resolves only for an identifier in the current published
  offering; an absent or non-published identifier renders its identifier
  (`rust/src/server/public_site.rs:980`), and the published offering set is
  unchanged.
- Every published figure remains text in the aligned table through
  `group_digits(value)` (`rust/src/server/public_site.rs:4826`); matching
  still uses model ids, and series order and segment classes are unchanged.
- The presentation revision is code-owned: a fresh validator is emitted for an
  eligible public response, an unchanged revision with unchanged inputs still
  answers `304`, and a code-only presentation change invalidates the validator
  (`rust/src/server/public_site.rs:5683-5689`). Public Deployment M060's
  stored-input freshness, acquisition bounds, excluded-handler matrix, and
  security headers stay unchanged.
- Every block link and navigation destination that the plan names measures at
  least 44px (`rust/src/public_site.rs:120-126`, `:169-172`, `:269-270`);
  the metric strips, the comparison form, and the wide tables hold at all four
  measured viewports with the sticky first column intact.
- The public palette digest, the 52-variable vocabulary, every stylesheet byte,
  the asset manifest, every route, every query, and every stored value are
  unchanged; the public surface remains script-free under its own content
  security policy.
- `group_digits` keeps its narrow `pub(in crate::server)` exposure
  (`rust/src/server/public_site.rs:2674`) and no second helper exists; the
  shared `.form-field`, `.form-stack`, and `.field-help` rules live once in
  the public stylesheet (`rust/src/public_site.rs:326-330`), and the member
  surface adds no stylesheet of its own.

## 6. Failure and recovery review

- Rendering stays pure: no request state, cache, migration, or persistence is
  added, so restart loses nothing and cancellation drops the rendered string with
  no cleanup.
- A failed published-offering read keeps the identifier fallback that
  `published_model_label` returns when the offering is absent
  (`rust/src/server/public_site.rs:980`).
- A malformed `If-None-Match` is rejected rather than matched
  (`rust/tests/public_site.rs:2526`); weak, list, and wildcard validators keep
  their documented matching behavior, and the route matrix that carries no
  validator stays unchanged (`rust/tests/public_site.rs:2707`,
  `rust/tests/public_site.rs:2739`).
- No lock is held across rendering; each public page takes its existing single
  read acquisitions, and the presentation revision is a compile-time constant
  with no stale generation or lease.
- A classic-scrollbar host keeps the navigation horizontally scrollable with the
  thin gutter measured inside the 220px first-screen bound; no script, storage,
  or layout fallback is involved.
- Contention stays the existing single SQLite gate per page read; the changes
  add no shared mutable state.

## 7. Migration and compatibility review

No database migration, schema change, configuration leaf, route change, query
parameter change, stored value change, dependency change, or API response change.
`PUBLIC_PRESENTATION_REVISION` moved from `9b9083c834348b15` to
`fe5b2e8c1ea8e4d7`, so an eligible public HTML validator changes on the next
request while an unchanged revision with unchanged inputs still answers `304`;
Public Deployment M060's stored-input freshness, acquisition bounds, excluded-handler
matrix, and security headers are unchanged. Weak, list, and wildcard validators
keep their matching behavior, and a malformed validator is refused. Rollback is a
code revert of the presentation revision and the renderer only; no stored state,
migration, or operator action is required.

## 8. Security review

- No new endpoint, authority, credential path, or caller-controlled public
  parameter was introduced. The display-name resolver reads only the already
  published offering and stored display names, and every rendered label is
  HTML-escaped.
- A non-published identifier's catalog display name is never rendered; the
  focused fixtures assert `Hidden Label` is absent from the statistics chart
  labels and that a non-published identifier keeps its identifier.
- The public surface remains script-free under its own content security policy;
  no client program, third-party asset, font, or CSP relaxation was added. No
  public validator is emitted for an ineligible or console surface
  (`rust/tests/public_site.rs:2707`, `:2739`).
- The sign-in block link keeps its existing `/login` destination
  (`rust/src/server/registration.rs:261`); no authentication, registration
  gate, or route predicate changed.
- No secret, credential, member data, prompt, raw body, or provider account
  entered the tests, the rendered HTML, or this record.

## 9. Documentation and operations

- `architecture/deep-dive-dashboard.md:238-271` states the code-owned
  presentation revision, the public presentation rules, and the compact member
  navigation gutter; `docs/deployment.md:723-733` states the public
  `ETag`/`If-None-Match`/`304` and presentation-revision contract.
- The source implementation plan, the public-deployment roadmap section 12 row,
  and `plans/registry.md` are updated in the same commit as this record.
- No operator command, configuration leaf, or runbook changed; the visible
  effect is that every measured public page reads without the named defects and
  revalidating browsers still download no body for unchanged HTML.

## 10. Unresolved findings

| Severity | Finding | Impact | Required action |
|---|---|---|---|
| low | Public deployment M064 found the statistics daily-chart aligned-table headers, legend names, tooltip lines, and bucket aria-label descriptions still printed raw identifiers while the leaderboard printed display names. | The same page named one model two ways. | Resolved by Public deployment M064 (`plans/closure/public-deployment/064-status.md`, closed): the chart labels call `published_model_label`, while non-published identifiers keep their identifier. |
| low | Public deployment M065 found that on a classic-scrollbar host the horizontally scrolling `.site-nav` gutter raised the member shell above the 220px first-screen bound at 390x844. | The measured shell missed the compact-shell bound by about 10px even though navigation remained reachable. | Resolved by Public deployment M065 (`plans/closure/public-deployment/065-status.md`, closed): `.site-nav` carries `scrollbar-width:thin`, the shell measures 217.03px at 390x844, both rows stay scrollable, and every destination stays 44px high. |
| low | The browser measurement covers 390x844, 1280x800, 1600x900, and 1920x1080 on the local fixture at the reviewed tree only. | No claim is made for 768/1024, real devices, non-default theme contrast, or performance. | None for this milestone; the plan's measurement set is the one recorded in section 4. |

No critical, high, or medium finding is open.

## 11. Roadmap disposition

Milestone 061 is closed through the closed correctives Public deployment M064
and Public deployment M065. The public surface presentation defects, the
code-owned presentation revision, and the shared form-field rules are verified,
and the public-deployment roadmap's M061 row reads closed. Public deployment
M062 may now proceed; its closure record follows and names this milestone's
closure baseline. The public-deployment roadmap remains active for Public
deployment M008 and Public deployment M010.

## 12. Registry updates

`plans/registry.md`, the public-deployment roadmap, this record, and the
implementation plan are updated in the same commit: the public-deployment
roadmap section 12 row reads `closed` with this record and a dash blocker; the
roadmap body states the closure; the dependency-ready Public deployment M061 row
stays `implemented` with a closed-through note; the registry's active
public-deployment roadmap row records the M061 closure and its closed range; the
recently-closed table gains the Public deployment M061 row. No historical
closure record is rewritten.
