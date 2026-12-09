# Public Deployment Milestone 046 — Closure Status

Status: closed

Source implementation plan:

- `plans/implementation/public-deployment/046-the-author-map-and-the-period-cache-identity.md`

Source subsystem roadmap:

- `plans/subsystems/public-deployment-roadmap.md#milestone-46--the-author-map-and-the-period-cache-identity`

Repository baseline reviewed: `9d71cf63` on branch
`feat/routing-exposure-provider-family-correction`.

Implementation commits or pull requests:

- `9d71cf63` — the M046 implementation: the cache entry's mapping
  identity, the hit test that compares it, the focused Rust regressions, the
  tooling guard, the changelog entry, and the documentation bound. The change
  set was created from `75040d32` on branch
  `feat/routing-exposure-provider-family-correction`. This closure record, the
  roadmap rows, and the registry rows are applied in the commit that carries
  them. The untracked `artifacts/` tree and `mock.pid` are development
  artefacts and are not part of the change set.

## 1. Executive finding

Milestone 046 is closed. The operator's model-to-author mapping is now part of
the period projection's identity: a cache entry carries the exact mapping it
was computed against, and the hit test compares that mapping. A corrected
mapping is therefore a miss, and the next public statistics request publishes
the corrected attribution instead of the previous one.

The cache's shape is unchanged. The slot is still selected by the period alone,
the bounded slot count, the per-period single flight, the sixty-second
lifetime, and the per-peer read budget are exactly as ADR-0031 decision 5
records them, so ADR-0031 and ADR-0032 stand unamended and no newer decision
record is required.

A live rebuilt-instance measurement taken on 2026-12-09 published the
corrected author 0.027 seconds after a `rehash` republished the configuration.
The same measurement against the pre-milestone implementation, with the
mapping comparison removed, kept the stale attribution published until the
entry's sixty-second lifetime expired. The captures are not retained because
`artifacts/` is a development artefact; the retained regressions are
`rust/tests/public_site_stats_period.rs::changed_model_author_mapping_reaches_the_next_public_period_request`
and
`rust/tests/public_site_stats_period.rs::unchanged_model_author_mapping_reuses_the_cached_period_projection`.

## 2. Requirement-to-evidence matrix

| Requirement | Evidence | Result | Notes |
|---|---|---|---|
| A live-reloadable mapping change reaches the published author share on the next request | rust/src/public_stats.rs:959,1001-1007; rust/tests/public_site_stats_period.rs:831-883 | pass | The entry carries the mapping and the hit test compares it, so a changed mapping is a miss rather than an answer. |
| An unchanged mapping is still served from the cache | rust/src/public_stats.rs:1001-1007,1851-1908; rust/tests/public_site_stats_period.rs:809-830 | pass | The second read under one mapping performs no second refresh. |
| No projection computed under an older mapping is served after the change, including an in-flight refresh that lands afterwards | rust/src/public_stats.rs:997-1017,1910-1995,1997-2078 | pass | The slot lock spans the refresh, and the completed entry is rechecked under the reader's own mapping. |
| The cache's key, bounded slot count, single flight, lifetime, and read budget are unchanged | rust/src/public_stats.rs:66,945,968-972,984-1019 | pass | The selection is still the period's cache index over a fixed array of one mutex per period token. |
| The reload classification stays live and the cache agrees with it | rust/src/config_reload_policy.rs:912-914; tests/tooling/test_public_stats_cache_identity.py:84-92 | pass | The guard asserts the classification and the entry identity together. |
| The author share's rule, the unmapped bucket, and every other published figure are unchanged | rust/src/public_stats.rs:695; rust/tests/public_site_stats_period.rs:638-808 | pass | Only the cache identity changed; the projection and its thresholds are untouched. |
| The new guard fails against a deliberate violation and against a key-widening sample | tests/tooling/test_public_stats_cache_identity.py:93-140 | pass | Four known-bad samples are shown failing. |
| The full verification matrix passes with and without default features | The commands in section 4 | pass | Formatting, strict Clippy in both feature sets, the no-default check, the serial workspace suite, and the tooling suite all pass. |

## 3. Production implementation evidence

`PeriodCachedEntry` in `rust/src/public_stats.rs` gains one field,
`model_authors: Arc<BTreeMap<String, String>>`, holding the exact mapping the
entry's projection was computed against. The entry's hit test gains one
conjunct, `cached.model_authors.as_ref() == model_authors.as_ref()`, beside
the existing database-identity and lifetime comparisons. The comparison is by
value, so two different mappings can never be answered by one entry, and an
unchanged mapping is answered by the entry that already exists.

The identity rides inside the entry and never the selection. The slot is still
`period.cache_index()` into a fixed array of one mutex per member of the
closed period vocabulary, `PERIOD_CACHE_SIZE` is still `PUBLIC_PERIODS.len()`,
and the bounded slot count ADR-0031 decision 5 records is unchanged. The shape
taken is the identity-in-the-entry one rather than an invalidation from the
reload path, because the entry's own comparison also closes the stale-refresh
race.

The stale-refresh race is closed by that identity rather than by invalidation.
The slot's lock is held across the refresh, so a reader that arrives while a
refresh is in flight waits for it and then re-examines the completed entry
under its own mapping. A refresh that began under the older mapping writes an
entry carrying the older mapping, so the waiting reader's comparison fails and
it refreshes again under its own mapping. A refresh that fails leaves the
previous entry in place, and that entry is served only while its mapping still
matches; after a change the failed refresh therefore serves the unavailable
state rather than the old attribution.

`rust/src/server/public_site.rs` reads the current generation's configuration
on every request and hands the fresh mapping to `cached_for_period`, so the
fresh mapping was already available and was simply not consulted when the
cache answered. `cached_for_period` clones it into an `Arc` and passes it
into the refresh closure, so the projection is computed from the same mapping
the entry records.

## 4. Verification executed

### Commands run

```bash
cargo fmt --manifest-path rust/Cargo.toml --all -- --check
cargo clippy --manifest-path rust/Cargo.toml --workspace --all-targets -- -D warnings
cargo clippy --manifest-path rust/Cargo.toml --workspace --all-targets --no-default-features -- -D warnings
cargo check --manifest-path rust/Cargo.toml --workspace --all-targets --no-default-features
cargo test --manifest-path rust/Cargo.toml --workspace --all-targets -- --test-threads=1
cargo test --manifest-path rust/Cargo.toml --test public_site_stats_period -- --test-threads=1
uv run ruff format --check scripts/ tests/tooling/
uv run ruff check scripts/ tests/tooling/
uv run pyright scripts/
uv run pytest tests/tooling/ -q --tb=short --maxfail=1
uv run python scripts/validate_release_docs.py
```

### Results

Executed in this session: formatting, default and no-default strict Clippy, the no-default-features check, Ruff format and check, Pyright, and the release-document validation all passed. The serial Rust workspace suite passed 1,785 tests with 0 failures and 2 ignored across 117 test binaries; the tooling suite reported 459 passed and 1 skipped.

The focused target `public_site_stats_period` reported 8 passed and 0
failed, including
`changed_model_author_mapping_reaches_the_next_public_period_request` and
`unchanged_model_author_mapping_reuses_the_cached_period_projection`.

### Live measurement

A rebuilt instance was started from an isolated home against a seeded
database. The operator's mapping was changed from `Zhipu AI` to `Zhipu AI
Corrected`, `eggpool rehash` reported the reload applied with the changed
section `public_stats` and generation 2, and the very next
`/site/stats?period=7d` request published the corrected author 0.027 seconds
later. The baseline was measured the same way with the mapping conjunct removed
from the hit test: the reload left the previous attribution published, and it
changed only after the entry's sixty-second lifetime expired. The captures are
not retained because `artifacts/` is a development artefact.

## 5. Invariant review

| Invariant | Evidence it still holds |
|---|---|
| One cache slot per period token, one single flight per slot, the sixty-second lifetime, and the per-peer read budget | rust/src/public_stats.rs:66,945,968-972,984-1019 |
| The slot is selected by the period alone and the mapping's identity is an attribute of an entry, never a component of the selection | rust/src/public_stats.rs:945,969,997; tests/tooling/test_public_stats_cache_identity.py:84-92 |
| An unchanged mapping is still served from the cache and the cache does not become a per-request re-read | rust/src/public_stats.rs:1851-1908; rust/tests/public_site_stats_period.rs:809-830 |
| A projection computed against an older mapping is never served after the change, including when an in-flight refresh completes afterwards | rust/src/public_stats.rs:997-1017,1910-1995,1997-2078 |
| The mapping stays operator-configured, exact, and never inferred from a model id, a provider, or catalogue metadata | rust/src/config.rs:255,261-263; rust/src/public_stats.rs:695 |
| The author share's rule, the unmapped bucket, the provider share's one-percent rule, the geography's five-request minimum, and the member count's five-member minimum are unchanged | rust/src/public_stats.rs:695; rust/tests/public_site_stats_period.rs:638-808 |
| The public surface stays unauthenticated, server-rendered, script-free, and under its own content security policy | rust/tests/public_site_stats_interaction.rs:283-378; rust/src/server/public_site.rs:232-237 |
| No migration, no new configuration leaf, no stored state, and no route | The change set carries none of them |

## 6. Failure and recovery review

The cache is process-local and shared by concurrent readers. A reader that
arrives while a refresh is in flight joins the single flight and receives the
refreshed projection; that behaviour is unchanged. The new behaviour is that a
refresh begun under an older mapping is not the answer for a later reader under
a newer mapping, and the entry's identity check is what guarantees it.

A restart discards the process-local cache, so a restarted instance publishes
the current mapping immediately; that is already true and is unchanged. A
failed refresh leaves the entry retryable and leaves the previous projection in
place while it is within its lifetime. Under this milestone the previous
projection is served only while its mapping identity still matches, so a
failed refresh after a mapping change serves the unavailable state rather than
the old attribution.

## 7. Migration and compatibility review

No migration, no configuration leaf, no stored state, and no protocol change.
An instance whose operator changes the mapping sees the new attribution on the
next request instead of at the next cache expiry, and an instance whose
operator changes nothing behaves exactly as before. The legacy,
non-period statistics cache does not read the mapping, so it needed no identity
change and is unchanged.

## 8. Security review

The mapping is operator-set configuration and is read exactly as configured; no
author is inferred from a model id, a provider, or catalogue metadata, and an
absent entry stays unmapped and joins the *Unmapped models* row. The mapping
is not an authorization fact and carries no credential; the reload
classification remains `Live` on that ground, and the guard asserts the
classification and the cache identity together so the two cannot drift apart.
The public surface stays unauthenticated, and the mapping is never published
through any path other than the author-share panel the disclosure rules bound.

## 9. Documentation and operations

`docs/deployment.md` now states the bound a reader can expect: the mapping is
part of the cached projection's identity, so a corrected mapping is a cache
miss rather than a stale answer, while an unchanged mapping keeps its cached
projection and its sixty-second lifetime. `CHANGELOG.md` records the same
bound under *Fixed*. The tooling guard keeps the classification and the cache
in agreement and fails against a deliberate violation, an entry that loses the
mapping identity, a hit test that stops comparing it, a non-live
classification, and a slot array widened beyond the period. No operator
recovery action is required.

The reference guide is deliberately left as it stands. Its cache sentence reads
that the cache is keyed by period, that its sixty-second lifetime and
single-flight refresh are unchanged, and that the read budget is unchanged,
and every clause of it remains literally true, because this milestone changed
the entry's identity and not the cache's key. The plan scopes this
milestone's documentation to the deployment guide and the changelog.

The closure-record citation guard now covers this record as well, so it is
held to the same citation, path, shape, and vocabulary rules as the nine
records milestone 45 corrected.

## 10. Unresolved findings

Nothing remains outstanding for M046. The cache-staleness finding that
milestone 38 recorded against itself is closed by this milestone, and the
finding milestone 45 added to that record names this milestone as its owner.

| Severity | Finding | Impact | Required action |
|---|---|---|---|
| low | At the M038 review baseline, `[public_stats].model_authors` was classified `Live`, while `PeriodCachedEntry` carried only the period and database identity, so a live correction kept publishing the previous attribution for up to sixty seconds. | The operator's corrected attribution reached the page only at the next cache expiry, and no record said it would. | Resolved by this milestone: the entry carries the mapping it was computed against, the hit test compares it, and the regressions cover the changed-mapping, unchanged-mapping, and in-flight-refresh cases. |

## 11. Roadmap disposition

Milestone 046 closes. The period projection's identity now includes the
operator's model-to-author mapping, so a live correction reaches the published
share on the next request. The cache's key, its bounded slot count, the
per-period single flight, the sixty-second lifetime, and the read budget are
unchanged, and ADR-0031 and ADR-0032 stand unamended. Roadmap row 46 reads
`closed`, and the implementation plan status is `implemented`.

## 12. Registry updates

Applied in the same commit as this record:

- `plans/registry.md`: the milestone's row in the dependency-ready
  implementation plans table, with the status `implemented`; its row in the
  recently closed table; the public deployment subsystem row's closed range,
  which now reads M011–M046; the most-recently-closed summary line, which now
  names this milestone; and a dated registration paragraph for this milestone.
- `plans/subsystems/public-deployment-roadmap.md`: milestone 46's row in the
  milestone status table, which reads `closed`.
- `plans/implementation/public-deployment/046-the-author-map-and-the-period-cache-identity.md`:
  the plan, whose status is `implemented`.
