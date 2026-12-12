# Dashboard Milestone 015 — Closure Status

Status: closed

Source implementation plan:

- plans/implementation/dashboard/015-console-cache-read-share-unification.md

Source subsystem roadmap:

- plans/subsystems/dashboard-roadmap.md#7-milestones

Repository baseline reviewed: b407ea6c0fae08702f9cf68fe039ce4570d1e70a on branch feat/routing-exposure-provider-family-correction.

Implementation commits or pull requests:

- `725e3840008510f5179321e516a0432cd629f491` — one console cache-read share: the canonical share on every console surface, the share's own labels, and one pre-change-row boundary sentence. The baseline reviewed for this milestone is `b407ea6c0fae08702f9cf68fe039ce4570d1e70a`.
- `585ce42b535f1967047852e115b318061da5f69f` — the audit corrective pass: the always-null `provider_cache_hit_rate` key is gone from the cache-observability payload, both console cards that publish the share carry one boundary sentence, the cache page's label and that sentence are asserted from rendered HTML, this record's rendered-overview citation is corrected, and section 4 records the corrective-pass matrix and the two deliberate reverts. The baseline reviewed for this milestone is `b407ea6c0fae08702f9cf68fe039ce4570d1e70a`.

- `69a4f26022401472c1d62bc6dd15849fe0966739` — the parity-run record: the report's Rust identity renders repository-relative, section 4 states what the harness run established and what it could not measure, and the oracle capture is verified unchanged.

- `38a2494c5eeb75c42d95398b1a3db8678db5e476` — the console model page reads the session optionally, so a public or key-bearing dashboard request renders it instead of answering `500 Missing request extension`; `rust/tests/dashboard_public_model_page.rs` is the router regression, and section 4 records the parity run that found the defect.

## 1. Executive finding

The console publishes one cache-read share now, and it is no longer called a hit rate. The payload it reads carries no hit-rate-named key either: the always-null `provider_cache_hit_rate` field is gone.

Before this milestone the console carried a second, different share. The overview page derived its own ratio over a denominator that also counted the cache write, the per-account and the per-model tables derived theirs in SQL over the same denominator, and the cache page published a fourth figure under a row that read "not collected". The two derivations agreed only when no cache write was recorded in the window: a fully cached prompt with a cache write published 100.0% canonically and a smaller figure in the console. The overview card and the table columns also called the figure a hit rate, which the accepted convention forbids.

The console now reads one projection of the canonical rule on every surface that shows the figure. The canonical share is the cache read over the canonical prompt size, the uncached input plus the cache read (rust/crates/eggpool-wire/src/ir.rs:934-946; rust/src/public_stats.rs:793-798). The overview page's helper delegates to that public projection and the summary JSON reads the same helper (rust/src/server/dashboard/render/overview.rs:640-651, :675). The per-account and the per-model rows read the same helper over the summed counters, and the two inline SQL ratio expressions are gone: the two queries carry the summed input and cache-read counters and the ratio columns are computed by the shared helper (rust/src/db/repositories.rs:831-837, :1092, :1100, :1133, :1162, :1167, :1199). The cache page publishes the same figure from the same projection (rust/src/server/dashboard/render/cache.rs:100, :215-218).

The figure is named as a share everywhere it appears: the overview card, the cache page's metric row, and the tooltip beside each console figure state the rule the number follows (rust/src/server/dashboard/render/overview.rs:29-31, :464-468; rust/src/server/dashboard/render/runtime.rs:225-227; rust/src/server/dashboard/render/cache.rs:100; rust/src/server/dashboard/render/accounts.rs:35-41; rust/src/server/dashboard/render/models.rs:242), and the two cards that publish the share carry the pre-change boundary as one identical sentence.

A stored window with a fully cached prompt and a cache write now shows the same percentage on every surface: the canonical share is 100.0% and the overview projection, the summary JSON, the per-account column, the per-model column, and the cache projection all report 100.0% (rust/tests/dashboard_filters.rs:131-208). The rendered overview card and its summary JSON are pinned separately, over a 600/300/100 fixture, at 33.3% and 0.333 (rust/src/server/dashboard/tests.rs:319-394), so the HTML and the JSON are compared with each other as well as with the helper.

The console moved to the published number. The public site's published figure and its methodology sentence are unchanged; the console now agrees with them rather than the other way round.

## 2. Requirement-to-evidence matrix

| Requirement | Evidence | Result | Notes |
|---|---|---|---|
| The overview card, the summary JSON, the per-account column, the per-model column, and the cache page publish the same share for the same stored rows. | rust/tests/dashboard_filters.rs:131-208; rust/src/server/dashboard/tests.rs:319-394 | pass | A stored window with 0 uncached input, 50 cache-read tokens, and 10 cache-write tokens yields 100.0% on all five projections, and the account and the model ratios equal the overview share exactly. The rendered card is the separate pin: over a 600/300/100 fixture the HTML card reads 33.3% and the summary JSON reads 0.333, so the two surfaces are compared with each other as well as with the helper. |
| The share's denominator is the canonical prompt size, and it is read from the canonical helper rather than re-derived. | rust/src/server/dashboard/render/overview.rs:640-651; rust/src/db/repositories.rs:831-837, :1133, :1199; rust/src/public_stats.rs:793-798 | pass | The two inline SQL ratio expressions are replaced by NULL placeholders and the summed counters are selected instead (rust/src/db/repositories.rs:1092, :1100, :1162, :1167); the overview helper delegates to the public projection. |
| No console surface calls the share a hit rate. | rust/tests/dashboard_filters.rs:198-206, :211-229; rust/src/server/dashboard/tests.rs:725-799; rust/src/server/dashboard/render/overview.rs:464-468; rust/src/server/dashboard/render/cache.rs:100; rust/src/db/repositories.rs:1041 | pass | The card title, the cache page's metric row, and the table column tooltips name the share; the source regression asserts that none of the three renderers contains the phrase, the rendered regression asserts that the cache page does not either, and the payload regression asserts that no cache-observability key contains `hit_rate`, so the always-null `provider_cache_hit_rate` field is gone. |
| The tooltip beside every console figure states the rule that figure follows. | rust/src/server/dashboard/render/overview.rs:29-31; rust/src/server/dashboard/render/runtime.rs:225-227; rust/src/server/dashboard/render/accounts.rs:35-41; rust/src/server/dashboard/render/models.rs:242 | pass | The same rule sentence appears beside the overview card, the cache page's card, the per-account column, and the per-model column, and the cache page's subtext names the same denominator. |
| The stored-row boundary for pre-change rows is stated in one sentence on the two console surfaces that publish the share. | rust/src/server/dashboard/render/overview.rs:29-31; rust/src/server/dashboard/render/runtime.rs:225-227; rust/tests/dashboard_filters.rs:236-255; rust/src/server/dashboard/tests.rs:725-799 | pass | Both card tooltips carry the identical sentence, one regression asserts that each renderer source states it exactly once, and a rendered regression asserts that both pages emit it. The boundary appears on two cards because both publish the share; section 10 records that deviation from the plan's single-placement wording. |
| The console figure agrees with the published public figure. | rust/src/public_stats.rs:793-798; rust/tests/public_site_stats_period.rs | pass | The public projection and the published figure are unchanged; the console now reads that projection, so the console moved to the published number. |
| The existing console unit regression reads the canonical denominator. | rust/src/server/dashboard/tests.rs:319-394 | pass | The stale expectation of 30.0% over the three-counter denominator now reads 33.3% over the canonical prompt size, the summary JSON reads 0.333, and the assertions name the canonical rule. |
| The stale convention comment beside the public weekly model projection is corrected. | rust/src/db/repositories.rs:3156-3162 | pass | The comment now states that newly stored input is uncached while historical input retains its earlier convention. |
| The embedded frontend assets are byte-stable. | git status --short | pass | The change set contains no CSS, JavaScript, or Chart.js file; only server-rendered text and SQL changed. |
| The milestone's own change set altered no published field name, schema, configuration, dependency, status code, quota fold, settlement amount, tariff, or price. | rust/Cargo.toml and rust/Cargo.lock are unchanged; no migration was added | pass | The dashboard query shape, the tariff, and the settlement path are untouched. The audit corrective pass then removed one always-null console key, `provider_cache_hit_rate`, which section 7 records; no public-site field, stored row, schema, or configuration leaf changed. |
| The complete serial workspace suite is green at the reviewed tree. | cargo test --manifest-path rust/Cargo.toml --workspace --all-targets -- --test-threads=1 | pass | See section 4; the audit corrective pass re-ran it on the corrective tree. |
| No dashboard was rendered in a browser. | The focused regressions assert the server-rendered HTML and the projections read from a stored database. | not run | The evidence is the rendered HTML asserted by the unit regression and the stored-row projections. |

## 3. Production implementation evidence

- rust/src/server/dashboard/render/overview.rs:640-651 — the overview share helper delegates to the canonical public projection, with the canonical prompt size as the denominator and the cache write excluded. The summary JSON reads the same helper (rust/src/server/dashboard/render/overview.rs:675), so the page and the JSON cannot drift apart.
- rust/src/server/dashboard/render/overview.rs:464-468 — the card is titled "Cache-read share" and its subtext reads "cache reads / (uncached input + cache reads)". The tooltip beside it states the rule and the pre-change row boundary (rust/src/server/dashboard/render/overview.rs:29-31).
- rust/src/server/dashboard/render/cache.rs:100 — the cache page's metric row is labelled "Cache-read share" and carries the figure the page's own projection already published, instead of the previous "not collected" literal under a hit-rate label. Its subtext names the same denominator (rust/src/server/dashboard/render/cache.rs:215-218).
- rust/src/db/repositories.rs:831-837 — one shared helper computes the console ratio over the canonical prompt size by calling the canonical public projection.
- rust/src/db/repositories.rs:1092, :1162 — the two inline SQL ratio expressions are replaced by NULL placeholders; rust/src/db/repositories.rs:1100, :1167 — the two queries select the summed input and cache-read counters; rust/src/db/repositories.rs:1133, :1199 — the two row projections read the shared helper over those counters.
- rust/src/server/dashboard/render/accounts.rs:35-41, :172 and rust/src/server/dashboard/render/models.rs:193, :242 — the two table columns carry the canonical ratio and a tooltip that states the rule.
- rust/src/server/dashboard/render/runtime.rs:225-227 — the cache page's card tooltip states the same share rule and the same pre-change boundary sentence as the overview card. The two tooltips live in two separate card renderers, so a regression pins the identical sentence and asserts that each renderer source states it exactly once.
- rust/src/db/repositories.rs:1041 — the cache-observability payload publishes no `provider_cache_hit_rate` key. The field was always null, no console code read it, and ADR-0037 decision 3 forbids naming the share a hit rate.
- rust/src/db/repositories.rs:3156-3162 — the comment beside the public weekly model projection now describes the accepted convention instead of the pre-change row shape.
- rust/src/server/dashboard/tests.rs:319-394 — the stale unit regression is updated to the canonical denominator and to the canonical wording.
- rust/src/server/dashboard/tests.rs:725-799 — a rendered regression reads the cache page's HTML and the overview page's HTML over one stored fixture: the share label and its 33.3% figure appear on the cache page, neither page contains a hit-rate label, and both pages carry the boundary sentence.
- rust/tests/dashboard_filters.rs:131-255 — three focused regressions: the cross-surface parity regression, which also asserts that no cache-observability key contains `hit_rate`; the label regression; and the regression that pins one boundary wording on the two surfaces that publish the share.

## 4. Verification executed

### Commands run

All commands were run locally on branch feat/routing-exposure-provider-family-correction at the reviewed tree.

    cargo fmt --manifest-path rust/Cargo.toml --all -- --check
    cargo clippy --manifest-path rust/Cargo.toml --workspace --all-targets -- -D warnings
    cargo check --manifest-path rust/Cargo.toml --workspace --all-targets --no-default-features
    cargo clippy --manifest-path rust/Cargo.toml --workspace --all-targets --no-default-features -- -D warnings
    cargo test --manifest-path rust/Cargo.toml --workspace --all-targets -- --test-threads=1
    cargo test --manifest-path rust/Cargo.toml --test dashboard_filters -- --test-threads=1
    uv run ruff format --check scripts/ tests/tooling/
    uv run ruff check scripts/ tests/tooling/
    uv run pytest tests/tooling/ -q --tb=short --maxfail=1

Formatting, strict default Clippy, the no-default check, and the no-default Clippy passed. The focused dashboard target reported 5 passed and 0 failed. The complete serial workspace run reported 123 test binaries, 1921 passed and 0 failed. The tooling suite reported 529 passed and 1 skipped; the formatter reported 111 files already formatted; the linter reported all checks passed; the type checker reported 0 errors; the release-document validation reported a pass over 7 documents.

### Deliberate-revert evidence

Three deliberate-revert demonstrations were run against the reviewed tree. Each one reverted a single byte-exact change, ran the focused target that pins it, restored the file, and ran the focused target again. Every reverted run failed at the single point this milestone claims, every restored run passed, and every restored file was compared with its original and matched byte for byte.

**M015-A — the overview page's own denominator.** `rust/src/server/dashboard/render/overview.rs` was reverted to the denominator that also counts the cache write.

    test dashboard_cache_share_matches_the_canonical_projection_everywhere ... FAILED
    thread 'dashboard_cache_share_matches_the_canonical_projection_everywhere' panicked at rust/tests/dashboard_filters.rs:196
    assertion failed: overview_source.contains("crate::public_stats::cache_read_share_pct")
    test result: FAILED. 0 passed; 1 failed; 0 ignored; 0 measured; 4 filtered out

That regression compares the per-account, the per-model, and the cache projections against the canonical helper, and those three read the shared helper independently of the overview page, so the reverted overview helper is caught by its source assertion. The numeric consequence of the same revert is M015-B.

**M015-B — the same denominator, read from the rendered page.** The same revert was run against the crate-internal regression that renders the overview page, so the failure is a number and not a source string.

    test server::dashboard::tests::overview_html_and_summary_json_report_the_same_cache_read_ratio ... FAILED
    thread 'server::dashboard::tests::overview_html_and_summary_json_report_the_same_cache_read_ratio' panicked at rust/src/server/dashboard/tests.rs:362
    test result: FAILED. 0 passed; 1 failed; 0 ignored; 0 measured; 537 filtered out

**M015-C — the card title and the card subtext.** `rust/src/server/dashboard/render/overview.rs` was reverted to the "Provider cache hit rate" title and the "cache reads / total input" subtext.

    test dashboard_cache_share_uses_share_labels_not_hit_rate_labels ... FAILED
    thread 'dashboard_cache_share_uses_share_labels_not_hit_rate_labels' panicked at rust/tests/dashboard_filters.rs:216
    assertion failed: !overview_source.contains("hit rate")
    test result: FAILED. 0 passed; 1 failed; 0 ignored; 0 measured; 4 filtered out

After each restoration the focused target reported `test result: ok. 1 passed; 0 failed`, and the restored file matched its original byte for byte.

### Audit corrective pass

The audit at baseline `3162f331` recorded four lows against this record and its implementation: a five-surface citation that named a projection test for a figure the rendered page publishes, a boundary sentence the two console cards carried in different words, an always-null `provider_cache_hit_rate` key in the cache-observability payload, and a cache-page label regression that asserted renderer sources rather than a rendered page. All four are corrected in this change set, and the matrix was re-run on the corrective tree.

    cargo test --manifest-path rust/Cargo.toml --test dashboard_filters -- --test-threads=1
    cargo test --manifest-path rust/Cargo.toml --lib server::dashboard::tests -- --test-threads=1
    uv run pytest tests/tooling/test_plan_status_consistency.py tests/tooling/test_closure_record_citations.py tests/tooling/test_milestone_identifiers.py tests/tooling/test_public_stats_windows.py -q

Formatting, strict default Clippy, the no-default check, and the no-default Clippy passed. The complete serial workspace run reported 123 test binaries, 1925 passed and 0 failed. The focused dashboard target reported 6 passed and 0 failed, the crate's dashboard tests reported 44 passed and 0 failed, and the guard set reported 37 passed. The tooling suite reported 529 passed and 1 skipped; the formatter reported 111 files already formatted; the linter reported all checks passed; the type checker reported 0 errors; the release-document validation reported a pass over 7 documents.

Two further deliberate-revert demonstrations cover the corrective changes. Each reverted one change, ran the regression that pins it, restored the file, and compared the restored file with its original.

**M015-D — the removed payload key.** `rust/src/db/repositories.rs` was reverted to publish `"provider_cache_hit_rate":Value::Null` again.

    test dashboard_cache_share_matches_the_canonical_projection_everywhere ... FAILED
    thread 'dashboard_cache_share_matches_the_canonical_projection_everywhere' panicked at rust/tests/dashboard_filters.rs:199
    assertion failed: the console cache projection publishes a hit-rate-named key
    test result: FAILED. 0 passed; 1 failed; 0 ignored; 0 measured; 5 filtered out

**M015-E — the shared boundary wording.** `rust/src/server/dashboard/render/runtime.rs` was reverted to its earlier sentence.

    assertion `left == right` failed: cache page card must state the boundary once, in the shared wording
      left: 0
     right: 1
    test result: FAILED. 0 passed; 1 failed; 0 ignored; 0 measured; 5 filtered out

    thread 'server::dashboard::tests::cache_page_renders_the_share_label_and_the_shared_boundary_sentence' panicked at rust/src/server/dashboard/tests.rs:773
    assertion failed: the cache page's card does not carry the pre-change boundary sentence
    test result: FAILED. 0 passed; 1 failed; 0 ignored; 0 measured; 538 filtered out

Both restored files matched their originals byte for byte (SHA-256 `23ca369faffbbf2a87b861a77fa571e5f9f4c42363c8c542dee770aa4c1f0f14` and `be1ab089363318d1e9d16d716f1a388522927dec61a7520afcfb59bfa9866b2c`).

### Results not verified

- The suite total comes from one complete serial run of the reviewed tree. It was not repeated to obtain a second independent total.
- No dashboard was rendered in a browser, and no client-facing page was observed. The evidence is the server-rendered HTML asserted by the focused unit regression and the projections read from a stored database.
- The Python-oracle parity harness was run twice from this tree against the pinned oracle worktree, first with candidate `d3d26e0f` and again after the fix below with candidate `746a479e`, and it cannot measure the payload that carried the removed key. A database migrated from scratch stops at `fresh_uninitialized`, so the empty state answers every console page and every `/api/*` route with `401`, the share's own endpoint among them; the populated fixture keeps `legacy_unmigrated`, where both sides render. The first run recorded 55 cells, two of them model-detail `500`s; after the fix below the same run records 56 across 105 comparisons: 22 of those refusals, 30 `skip-link` cells over 15 rendered page instances, and 4 populated API cells. Two of the four API cells are the dispositions the M005 record already owns; the other two are new, and both are attributable. `/api/stats/summary` differs in one number: a reproduction of the same pair reads `cache_read_ratio` `0.093` here against the oracle's `0.08978675645342311`, which is this milestone's canonical denominator on the fixture, because the cache write is no longer in it. `/api/timeseries/grouped` differs in its `source` value, in its first-byte weighting, and in account names the oracle leaves empty, which the dashboard M013 record owns. The tracked gap report therefore stays at candidate `3cf7671`: replacing it with this run would record a sign-in gate as parity gaps and would still not read the endpoint under review. The dashboard M013 record carries the harness's non-passing status as its own residual item.
- One difference the run reached is not this milestone's: the console renders a `skip-link` anchor inside `body` that the pre-identity oracle does not (`rust/src/server/dashboard/render/layout.rs:325`), which is a deliberate accessibility affordance and stays. The model-detail `500` the first run recorded is fixed in this change set. The handler extracted the browser-session principal mandatorily, which the public-deployment surface introduced at `1e201b7b`, while a public dashboard request inserts none; it now reads the session optionally and offers the operator's facts form only to an administrator (`rust/src/server/dashboard/routes.rs:106-112`, :138-144). `rust/tests/dashboard_public_model_page.rs` pins the public request, the anonymous private request, and the key-bearing private request through the router, and reverting the extractor makes both tests fail with the original `500 Missing request extension`.
- The oracle capture needs no refresh and none was made. The pinned Python source produces it and this milestone changed no Python, so every capture is unchanged by construction; all 45 files still verify against `tests/fixtures/dashboard-python-oracle/captures/capture-manifest.json`, and the single file that carries `provider_cache_hit_rate` is the empty-state cache-observability body the frozen app published. The regeneration recipe in the fixture README cannot run today: it needs a checkout carrying `rust/assets/db/migrations`, and the pinned commit keeps its schema under `src/eggpool/db/schema`.
- Rows written before the canonical convention keep their earlier input convention. This milestone changes no stored row and adds no marker, so a mixed window keeps the boundary ADR-0037 decides.

## 5. Invariant review

- The dashboard remains observational: it projects runtime facts and never becomes a second accounting authority. The console reads the canonical projection and computes no share of its own (rust/src/server/dashboard/render/overview.rs:640-651; rust/src/db/repositories.rs:831-837).
- One derivation: the console share is read from the canonical helper and is never re-derived in Rust or in SQL (rust/src/db/repositories.rs:1092, :1162).
- The cache write is not part of the prompt size. The denominator is the uncached input plus the cache read, and the cache write is excluded from it (rust/src/server/dashboard/render/overview.rs:640-651; rust/src/db/repositories.rs:1100, :1167).
- The published figure is not called a hit rate anywhere in the console (rust/tests/dashboard_filters.rs:202-225).
- The tooltip beside every console number that shows the share describes the rule that number follows, and it names the same rule the other surfaces use (rust/src/server/dashboard/render/overview.rs:29-31; rust/src/server/dashboard/render/accounts.rs:35-41; rust/src/server/dashboard/render/models.rs:242).
- No credential, prompt, raw body, cache key, or other secret-bearing content enters a dashboard query, a rendered page, a JSON endpoint, or closure evidence. The change set adds no query parameter and reads token counters only.
- Dynamic HTML stays escaped and the dashboard JSON stays safe against markup or script termination. The added tooltip text is a compile-time constant and carries no caller-controlled value (rust/src/server/dashboard/render/accounts.rs:35-41; rust/src/server/dashboard/render/models.rs:242).
- The embedded frontend assets stay byte-stable: the change set contains no CSS, JavaScript, or Chart.js file.
- No new dependency, configuration leaf, schema migration, or public status code was added by this milestone.

## 6. Failure and recovery review

The console is read-only and this milestone derives nothing that a failure can corrupt. A query error renders the existing empty or error state, and no state is persisted by this milestone. The canonical projection is a pure function over non-negative counters and keeps its saturated arithmetic, so a malformed stored counter cannot produce a negative or unbounded percentage (rust/src/public_stats.rs:793-798). A restart changes nothing, because the console reads stored rows and applies the same derivation on every request. Concurrent dashboard reads are the existing single-gate reads and are unchanged. A cancellation during a read leaves the response unwritten, exactly as before this milestone.

## 7. Migration and compatibility review

No schema, storage, configuration, protocol, or dependency change. Stored rows are not rewritten and no per-row marker is added, so the pre-change row boundary ADR-0037 decision 5 states applies to the console figures exactly as it applies to the published ones: a window containing pre-change rows understates the share for that portion, and the console says so in one sentence (rust/src/server/dashboard/render/overview.rs:29-31).

The cache-observability payload no longer carries `provider_cache_hit_rate`. The key was always null, no console code read it, and it named the share after a hit rate, which ADR-0037 decision 3 forbids. No public-site field, stored row, schema, migration, or configuration leaf changed. The console figure changes only where it was publishing a different number from the canonical share. The cache page's metric row is the one place where the published value itself changes: it carried the literal "not collected" before this milestone and now carries the figure the page's own projection already published, under a label that names the share (rust/src/server/dashboard/render/cache.rs:100). No published field name changes; the column labels keep their meaning, and the metric labels are renamed only where they named a hit rate.

## 8. Security review

No new endpoint, authority, credential path, or caller-controlled public parameter was introduced. The tooltip and subtext strings are compile-time constants; the added attributes carry no request-derived value. The ratio is derived from stored token counters only, and no secret, prompt, raw body, or cache key is part of the query. The public surfaces that are unconditionally public are unchanged, and the console remains behind the operator's own access state. No live security exercise was performed.

## 9. Documentation and operations

The dashboard deep dive's cache-read paragraph now states the shared projection, the excluded cache write, and the pre-change row boundary (architecture/deep-dive-dashboard.md:341-346), and its runtime/cache paragraph no longer says a provider cache-hit rate remains null: it states that the payload publishes no hit-rate figure at all (architecture/deep-dive-dashboard.md:86-88). The operator-facing wording lives in the tooltips and the card subtext, which are the console's own documentation of the rule each figure follows. The console exposes no new command, so no runbook or recovery instruction changed. The changelog entry for this milestone is applied in the same change set.

## 10. Unresolved findings

| Severity | Finding | Impact | Required action |
|---|---|---|---|
| low | The per-account and the per-model column tooltips are asserted from the renderer source rather than from a rendered page (rust/tests/dashboard_filters.rs:211-229). | A rename in those two renderers that escaped the source-level assertion would not be caught by that regression; the rendered overview card, the rendered cache page, and the boundary sentence are asserted from HTML (rust/src/server/dashboard/tests.rs:725-799). | None for this milestone: the two table tooltips are compile-time constants and are asserted at source level. |
| low | The pre-change boundary is rendered on two console cards rather than in one place (rust/src/server/dashboard/render/overview.rs:29-31; rust/src/server/dashboard/render/runtime.rs:225-227). | The plan asked for the boundary to be stated once, and a reader meets it on the overview card and on the cache page's card. | None: both cards publish the share, so both must state the caveat, and removing it from either would leave a published figure without it. One regression pins the identical sentence and asserts each surface states it exactly once (rust/tests/dashboard_filters.rs:236-255). |
| low | The cache page's metric row published the literal "not collected" before this milestone and now publishes the canonical figure (rust/src/server/dashboard/render/cache.rs:100). | An operator reading the cache page sees a number where the page previously stated that the figure was not collected. | None for this milestone: the figure is the canonical share the cache page's own projection already carried, and the row is labelled as the share. |
| low | A window that mixes rows written before the canonical convention understates the share for those rows (rust/src/server/dashboard/render/overview.rs:29-31). | The console figure for a mixed window is not the canonical share of every row in it. | None for this milestone: ADR-0037 decision 5 decides the boundary, and this milestone adds no backfill and no marker. |

## 11. Roadmap disposition

Milestone 015 is closed. The overview card, the summary JSON, the per-account column, the per-model column, and the cache page publish the same canonical share; the denominator is the canonical prompt size and it is read from the canonical helper; no console surface calls the share a hit rate; and the tooltip beside each console figure states the rule that figure follows. The audit corrective pass closes the four lows it recorded: the payload carries no hit-rate-named key, the cache page's label and the boundary sentence are asserted from rendered HTML, and every figure in this record cites the test that pins it. The boundary stays on the two cards that publish the share, which section 10 records. The dashboard roadmap milestone row reads closed and names this record. The dashboard subsystem's earlier history is unchanged.

## 12. Registry updates

The M015 implementation plan is marked implemented, this closure record carries the disposition closed, the dashboard roadmap milestone row reads closed and names this record, and the registry's dashboard subsystem row, dependency-ready implementation row, and recently-closed row are updated in the same change set. Applied in the same change set as this registration. Beyond the implementation itself, this milestone edited the dashboard renderers, the dashboard query module, the dashboard unit regression, the focused dashboard target, and the dashboard deep dive; the audit corrective pass edited the cache projection, the two card renderers, the crate's dashboard regressions, the focused dashboard target, the dashboard deep dive, the changelog, and this record. No other plan, roadmap, registry, or closure record was edited for this milestone.
