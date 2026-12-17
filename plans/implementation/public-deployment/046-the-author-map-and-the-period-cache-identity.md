# Public deployment Milestone 046 — The author map and the period cache identity

Status: implemented

Repository baseline: `274193fd`

Corrective pass over:

- `plans/implementation/public-deployment/038-market-share-by-model-author.md`
- `plans/closure/public-deployment/038-status.md`

Source roadmap:

- `plans/subsystems/public-deployment-roadmap.md#milestone-46--the-author-map-and-the-period-cache-identity`

Long-term requirements:

- `plans/000-long-term-specification.md#1-product-definition`
- `plans/000-long-term-specification.md#2-end-state-invariants-normative` (invariants 13-14)
- `plans/001-terminology-and-domain-model.md#identity-and-lifecycle-terms`

Applicable ADRs:

- `plans/adrs/ADR-0032-the-public-statistics-disclosure-family.md` (accepted; decision 4 makes the mapping operator-configured and applied in the projection, so correcting a mapping reshapes published figures without a migration. This milestone conforms to it: it changes when a correction reaches the page, not what the mapping is)
- `plans/adrs/ADR-0031-a-caller-chosen-statistics-window.md` (accepted; decision 5 keys the period cache by the period and leaves the lifetime, the single flight, and the degradation unchanged. This milestone keeps that structure and the bounded slot count, and carries the mapping's identity inside the entry, so decision 5 stands unamended)

Primary class: infrastructure

## 1. Objective

Make a live-reloadable change to the operator's model-to-author mapping reach
the published author share on the next request.

The mapping is classified live, so an operator corrects an author name, the
configuration is republished, and the public page keeps the previous attribution
for up to sixty seconds. The page then changes without any reload, without any
restart, and without anything in the record saying that it would. This
milestone makes the mapping part of the period projection's identity, so a
changed mapping is a different projection and a projection computed against an
older mapping is never served.

No published figure changes, no disclosure rule changes, and no threshold
changes.

## 2. Why this milestone is ready

Milestone 38 is closed and its mapping is shipped. The reload classification is
already `Live` and its test already asserts it. The gap is that the cached
projection's identity does not include the mapping, so the classification is
true of the configuration and false of the page.

Nothing is outstanding, and no newer decision record is required. The
determination is written here so that it is auditable rather than assumed.
ADR-0031 decision 5 keeps its structure, because the slot is still selected by
the period alone and the mapping's identity rides inside the entry as one more
hit-test comparison. ADR-0032 decision 4 already states that correcting a
mapping reshapes published figures, so this milestone conforms to that decision
rather than qualifying it. The observable requirement follows from the
classification the repository already made, and the one implementation shape
that could reach it by changing the selection rather than the entry is a stop
condition in section 14 rather than a workaround.

## 3. Current implementation evidence

- `rust/src/config_reload_policy.rs:914` — the leaf's classification:
  `("public_stats.model_authors", ReloadDisposition::Live)`, with the comment
  that author attribution changes only the public projection and carries no
  authorization fact. The classification's own test at `:1180-1192` asserts
  the disposition.
- `rust/src/public_stats.rs:66` — `CACHE_TTL` is sixty seconds.
- `rust/src/public_stats.rs:947-956` — `PeriodCachedEntry` carries
  `fetched_at`, the `database` identity, and the `stats`. The mapping is
  not part of the entry's identity.
- `rust/src/public_stats.rs:945` and `:963-964` — the period cache is a fixed
  array of one slot per member of the closed vocabulary,
  `entries: [Mutex<Option<PeriodCachedEntry>>; PERIOD_CACHE_SIZE]`. The slot
  is selected by the period alone, so no mapping can grow the slot count.
- `rust/src/public_stats.rs:991` and `:994-995` — the lookup selects the slot
  by `period.cache_index()`, and its hit test is a conjunction: the entry's
  database matches and the entry is within its lifetime. A mapping identity
  joins that conjunction as one more comparison.
- `rust/src/public_stats.rs:1303-1320` — `cached_for_period` selects the slot
  by the period, passes the database identity, and passes the mapping into the
  refresh closure. A cached entry computed against an earlier mapping is
  served unchanged.
- `rust/src/server/public_site.rs:232-237` — the request path reads the
  current generation's configuration on every request and hands the fresh
  mapping to `cached_for_period`, so the fresh mapping is available and is
  simply not consulted when the cache answers.
- `rust/src/reload.rs` — the live rehash path; it carries no reference to the
  statistics caches, so publishing a new configuration does not disturb a
  cached projection.
- `rust/src/config.rs` — the mapping's validation and
  `PublicStatsConfig::author_for_model`. An absent entry is unmapped by
  design and is never inferred.

## 4. Invariants that must not regress

- The period cache keeps one slot per member of the closed period vocabulary,
  keeps its per-period single flight, and keeps the read budget that bounds
  repeated reads. The sixty-second lifetime continues to bound how often the
  aggregate and request stores are read.
- The period cache keeps its slot structure. The slot is selected by the
  period alone, the database identity stays a hit-test conjunct beside the
  lifetime, and the mapping's identity is an attribute of an entry, never a
  component of the selection. The bounded slot count ADR-0031 decision 5
  records does not grow.
- A request whose mapping is unchanged is still served from the cache. The
  single flight and the read budget keep their meaning, and the cache does not
  become a per-request re-read.
- A projection computed against an older mapping is never served after the
  mapping changes, including when an in-flight refresh completes after the
  change. The entry carries the identity it was computed with, and a stale
  entry is a miss rather than an answer.
- The mapping stays operator-configured, stays exact, and is never inferred
  from a model id, a provider, or catalogue metadata. An absent entry stays
  unmapped and joins the *Unmapped models* row.
- The author share's share rule, the unmapped bucket, the provider share's
  one-percent rule, the geography's five-request minimum, and the member
  count's five-member minimum are unchanged.
- The public surface stays unauthenticated, server-rendered, script-free, and
  under its own content security policy.
- No migration, no new configuration leaf, no stored state, and no route.

## 5. Scope

### In scope

- The identity of the period cache's entry, and the reload path's relationship
  to it.
- The regression evidence that a changed mapping reaches the published share.
- The documentation that states the leaf is live-reloadable.

### Explicitly out of scope

- The legacy, non-period statistics cache. It does not read the mapping, so it
  needs no identity change.
- The author projection itself, the mapping's validation, and its
  configuration leaf.
- The period vocabulary, the store each span reads, the read budget's limit,
  and the cache's lifetime.
- The other seven periods' behaviour, and every published figure other than
  the author share.
- The other two corrective milestones: the statistics documentation, and the
  closure records' evidence.

## 6. Required production changes

**The identity.** The period cache's entry must carry the identity of the
mapping it was computed against, and a lookup whose mapping identity differs
from the entry's is a miss. The identity may be the mapping itself or a stable
digest of it; the requirement is that two different mappings can never be
answered by the same entry, and that an unchanged mapping is answered by the
existing entry.

The identity is carried by the entry and never by the slot selection. The
slot is still chosen by the period alone, so the cache keeps one slot per
period token, and a refresh for one period still never answers another.

**The stale-refresh race.** A refresh that started before the mapping changed
must not repopulate the cache with a projection built from the old mapping. The
entry's identity check is what makes the race harmless: the stale entry does
not match the current mapping and is therefore never served, whether it is
written before or after the change. An implementation that instead invalidates
the cache from the reload path must show the same property, because an
in-flight refresh can land after the invalidation.

**The reload path.** The plan does not prescribe which shape is taken. A
mapping digest in the entry and an invalidation from the reload path are both
acceptable; a shape that leaves the stale-refresh race open is not. The
implementer records which shape was taken and why.

**The regression evidence.** A focused test caches a projection under one
mapping, changes the mapping, and shows that the next read publishes the new
attribution; and it shows that a read under an unchanged mapping is served
from the cache without a second refresh. The test must synchronise on an
observable boundary rather than on a sleep.

**The guard.** A tooling guard asserts that the period cache's entry carries an
identity for the mapping, or that the reload path invalidates the period cache,
and that the reload classification and the cache agree. It also asserts that
the slot count cannot grow with the mapping: the guard reads
`rust/src/public_stats.rs`, finds the period cache's slot array, the entry
type, and the hit test, and fails when the slot array is replaced by a map
keyed by more than the period, when the entry loses the mapping identity it
must carry, or when the hit test stops comparing that identity. The guard is
shown failing against a deliberate violation, and a key-widening sample is
one of the known-bad samples it must fail against.

**The documentation.** `docs/deployment.md` already states that the leaf is
live-reloadable. This milestone keeps that statement true rather than softening
it, and states the bound the reader can expect.

## 7. Ordered work packages

### Work package A — The identity

Intent: make a changed mapping a different projection.

Required changes: the entry's identity and the lookup's comparison; the
chosen shape recorded in the code and in this milestone's closure.

Acceptance evidence: a focused test shows that a changed mapping is a miss
and that an unchanged mapping is a hit.

### Work package B — The stale-refresh race

Intent: make the change visible even when a refresh is in flight.

Required changes: whichever of the two shapes the implementer chose must be
shown to leave no window in which a projection computed against the old
mapping is served.

Acceptance evidence: the test drives a refresh across the change and shows
that the answer after the change carries the new attribution.

### Work package C — The regression test

Intent: pin the observable behaviour.

Required changes: a focused Rust test in the statistics target that covers the
changed-mapping case and the unchanged-mapping case.

Acceptance evidence: the test passes, and it fails against the baseline
behaviour this milestone repairs.

### Work package D — The guard and the documentation

Intent: keep the classification and the cache in agreement.

Required changes: the tooling guard; the documentation statement.

Acceptance evidence: the guard passes and is shown failing against a
deliberate violation; the documentation's claim matches the behaviour.

### Work package E — The registration

Intent: keep the roadmap and the registry truthful.

Required changes: this plan's registration is already recorded. The closure
record's section 12 names the registry rows this milestone's completion
updates.

Acceptance evidence: the roadmap row and the registry row move from `ready` to
`closed` in the same commit as the closure record, and milestone 38's section
10 entry for this finding is marked closed by naming this milestone.

## 8. Failure, cancellation, restart, contention semantics

The cache is process-local and shared by concurrent readers. A reader that
arrives while a refresh is in flight joins the single flight and receives the
refreshed projection; that behaviour is unchanged. The new behaviour is that a
refresh begun under an older mapping is not the answer for a later reader under
a newer mapping, and the entry's identity check is what guarantees it.

A restart discards the process-local cache, so a restarted instance publishes
the current mapping immediately; that is already true and is unchanged.

A failed refresh leaves the entry retryable and leaves the previous projection
in place while it is within its lifetime. Under this milestone the previous
projection is served only when its mapping identity still matches, so a failed
refresh after a mapping change serves the unavailable state rather than the
old attribution.

## 9. Compatibility and migration

No migration, no configuration leaf, no stored state, and no protocol change.
An instance whose operator changes the mapping sees the new attribution on the
next request instead of on the next cache expiry, and an instance whose
operator changes nothing behaves exactly as before.

## 10. Required tests

- Unit or integration, focused — a projection cached under one mapping, the
  mapping changed, and the next read publishing the new attribution; a read
  under an unchanged mapping served from the cache without a second refresh.
- Concurrency — a refresh in flight across the change, showing that no
  projection computed against the old mapping is served afterwards.
- Guard — the new tooling guard, shown failing against a deliberate violation
  and against a sample that replaces the fixed per-period slot array with a
  map keyed by more than the period.
- Regression — the existing statistics targets unchanged and passing:
  `rust/tests/public_site_stats_period.rs`,
  `rust/tests/public_site_stats_leaderboard.rs`, and the reload-policy tests.

All Rust targets run serial (`--test-threads=1`).

## 11. Required verification commands

```bash
cargo fmt --manifest-path rust/Cargo.toml --all -- --check
cargo clippy --manifest-path rust/Cargo.toml --workspace --all-targets -- -D warnings
cargo clippy --manifest-path rust/Cargo.toml --workspace --all-targets --no-default-features -- -D warnings
cargo check --manifest-path rust/Cargo.toml --workspace --all-targets --no-default-features
cargo test --manifest-path rust/Cargo.toml --workspace --all-targets -- --test-threads=1
uv run ruff format --check scripts/ tests/tooling/
uv run ruff check scripts/ tests/tooling/
uv run pyright scripts/
uv run pytest tests/tooling/ -q --tb=short
uv run python scripts/validate_release_docs.py
```

Plus the narrowest focused target for the change:
`cargo test --manifest-path rust/Cargo.toml --test public_site_stats_period -- --test-threads=1`.

## 12. Documentation updates

- `docs/deployment.md` — the statement that the mapping leaf is live-reloadable,
  and the bound a reader can expect.
- `CHANGELOG.md` under Fixed — the live-reload bound, if the release notes
  carry one.
- The public-deployment roadmap's milestone 46 body and its section 12 row.
- The registry's plan tables and a dated registration and closure paragraph.

## 13. Acceptance criteria

- After a live reload that changes `[public_stats].model_authors`, the next
  public statistics request publishes the new attribution.
- A request under an unchanged mapping is served from the cache, and the
  per-period single flight and the read budget are unchanged.
- No projection computed against an older mapping is served after the mapping
  changes, including when a refresh completes after the change.
- The author share's rule, the unmapped bucket, every other published figure,
  and the disclosure boundary are unchanged.
- The new guard fails against a deliberate violation, and the full verification
  matrix passes with and without default features.

## 14. Stop conditions

Stop and report rather than improvise when: the fix can only be made by
removing the live classification from the reload policy, which would trade a
stale figure for an operator restart and is a different decision than this
milestone makes; the identity can only be carried by widening the cache into a
per-mapping structure or by replacing the fixed per-period slot array with a
map keyed by more than the period, either of which defeats the bounded slot
count and would qualify ADR-0031 decision 5, in which case a newer decision
record is drafted before the work continues; the
read budget or the cache lifetime would have to change to deliver the
behaviour; or the work would extend into the author projection, the mapping's
validation, or the legacy statistics cache.

## 15. Closure evidence required

- The exact commands run and their results, including the full serial workspace
  suite, the strict Clippy matrix with and without default features, and the
  tooling suite.
- The focused test's output for the changed-mapping case, the unchanged-mapping
  case, and the in-flight-refresh case.
- The guard's output, and the known-bad sample it is shown failing against.
- The shape the implementer chose, and the reasoning that closes the
  stale-refresh race.
- The conformance statement: that the cache's key is unchanged, that ADR-0031
  and ADR-0032 stand unamended, and that the bounded slot count, the
  sixty-second lifetime, the single flight, and the read budget are unchanged.
- The statement that no published figure, threshold, disclosure rule, route,
  stored state, or configuration leaf changed.

## 16. Handoff notes

- This milestone changes cache identity, not cache behaviour. The read budget,
  the single flight, and the sixty-second lifetime stay exactly as they are.
- The decision-record question is settled and recorded in section 2: no newer
  record is required, because the cache keeps its slot structure and the
  mapping's identity rides inside the entry. An implementation that cannot
  honour that stops rather than widening the selection, and a newer record is
  drafted first.
- The load-bearing requirement is the stale-refresh race. A fix that only
  invalidates from the reload path is incomplete unless it shows that an
  in-flight refresh cannot land afterwards and be served.
- Keep the mapping operator-set and exact. Nothing here may infer an author
  from a model id, a provider, or catalogue metadata.
- The untracked `artifacts/` tree and `mock.pid` are development artefacts and
  are never part of a change set.
