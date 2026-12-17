# Deployment Capacity Milestone 5 — The removal of the storage read-isolation promise

Status: implemented

Repository baseline: `96b28433` (branch
`feat/routing-exposure-provider-family-correction`), the commit that registers
this plan, schema head v86. The accepted decision it implements is
`plans/adrs/ADR-0038-the-storage-read-isolation-promise.md`, committed as
`b3709161`; the earlier `b485a854` baseline was that commit before the local
history rewrite and is no longer reachable.

Source roadmap:

- `plans/subsystems/deployment-capacity-roadmap.md#milestone-5--storage-read-isolation-or-the-removal-of-its-promise`

Source decision:

- `plans/adrs/ADR-0038-the-storage-read-isolation-promise.md` (accepted,
  Option A)

Long-term requirements:

- `plans/000-long-term-specification.md#2-end-state-invariants-normative`
- `plans/000-long-term-specification.md#5-performance-posture`

Applicable ADRs:

- `plans/adrs/ADR-0038-the-storage-read-isolation-promise.md` (accepted): the
  milestone implements decision items 1 to 4 as written and does not
  implement them partly.
- `plans/adrs/ADR-0013-deployment-profiles-and-authorized-upstream-redistribution.md`
  (accepted): decision 7 is preserved. One connection, one serialized gate,
  one worker; no storage topology moves.

Primary class: infrastructure

## 1. Objective

Retire `database.worker_threads` from the configuration surface. The leaf,
its default, its reload row, the operator templates' leaf and comment, and
every operator document that describes it leave the surface. The loader
keeps accepting the retired key for the 0.9.0 release, ignores its value,
and prints one bounded startup notice naming the key and the 0.9.1 release
in which the key stops being accepted. Production keeps one connection, one
serialized gate, and one worker.

## 2. Why this milestone is ready

ADR-0038 is accepted and selects Option A. The milestone's only hard
dependency is that decision, and it is discharged. Nothing else depends on
the leaf: M001 to M004 are closed, no runtime path reads the key, and the
storage topology does not move. The compatibility window is bounded and its
end is named, so the removal can be made without stranding an operator's
existing configuration file.

## 3. Current implementation evidence

`[database].worker_threads` is a declared configuration leaf with a default
of `1` (`rust/src/config.rs:137`, `rust/src/config.rs:147`) and a reload
classification (`rust/src/config_reload_policy.rs:621`). The conversion from
the operator's database configuration into the runtime database configuration
carries the path, the busy timeout, the WAL flag, the synchronous level, and
the journal-size limit, and hardcodes `read_only: false`
(`rust/src/db/connection.rs:87`). No runtime code reads the leaf, so the
leaf is inert: it is parsed, validated, classified, and documented, and it
does nothing.

The documentation describes the leaf as something it is not:

- `rust/config.example.toml:207` tells the operator that setting
  `worker_threads = 2` opts into a separate read-only stats/dashboard
  connection for file-backed SQLite.
- `rust/config.sbc.example.toml:31` sets it in the small-computer template.
- `docs/providers.md:564` tabulates it as "Read-only stats DB connections"
  whose effect is "Dashboard / metrics concurrency", and both of that
  document's worked examples set it to `2`.
- `docs/deployment.md:1543`, `docs/deployment.md:1566`, and
  `docs/deployment.md:1584` set it in worked examples,
  `docs/deployment.md:1623` answers a slow dashboard with "Set
  `database.worker_threads = 2` explicitly", and `docs/deployment.md:2087`
  advises raising it for WAL growth "only when the configured database mode
  supports the additional read capacity".
- `docs/raspberry-pi.md:95` says "use 2 for a separate stats connection", and
  `docs/raspberry-pi.md:114` sets it in a worked example.
- `docs/opencode-stream-stability.md:115` says "2 is sufficient for
  dashboards; raise to 4 if the dashboard itself lags".
- `scripts/qualification_sbc.py:1551` reads the key out of a rendered
  configuration and reports it as `database_worker_threads` in the physical
  benchmark's cadence facts, and
  `tests/tooling/fixtures/qualification/sbc-benchmark.toml:32` and
  `tests/tooling/test_qualification_sbc.py:415` pin it.

The runtime is one connection, one gate, one worker
(`architecture/deep-dive-database.md:13`). The console already tells the
operator the truth it was never given: the runtime page's "Stats DB" card
reads "shared" with the subtext "single serialized SQLite owner"
(`rust/src/server/dashboard/render/runtime.rs:124`).

The surfaces that must move with the leaf:

- The reload policy's table loses exactly one row, so the pinned row count
  (`rust/tests/public_site.rs:660`) and the compatibility oracle fixture
  (`tests/fixtures/runtime/compatibility-observations.json`, whose
  `config_policy.field_dispositions` and
  `config_policy.runtime_tracked_default_paths` both carry the path) change
  with it. `rust/tests/runtime_lifecycle_r005.rs` asserts that the schema
  projection equals the oracle's disposition paths, so the struct's
  serialized shape and the table must agree.
- The startup-notice owner is `rust/src/runtime.rs`:
  `inherited_capacity_notice` (`:3054`), its call site on the foreground
  serve path (`:3658`), and `check_config` (`:3085`) are the two places
  where the instance already states a configuration fact to the operator.
- The database block deserializes with `deny_unknown_fields`
  (`rust/src/config.rs:131`), so removing the field without a tolerance
  breaks every existing operator file that still carries the key.

## 4. Invariants that must not regress

- One connection, one serialized gate, one worker. ADR-0013 decision 7 is
  preserved without a measurement, and no second connection is opened.
- No request-path behavior changes: no default, timeout, pool size,
  admission decision, response status, retention window, or stored row
  moves.
- The console's "Stats DB" card keeps reading "shared" with the subtext
  "single serialized SQLite owner". The milestone documents the truth; it
  does not change the card.
- The retired key is never acted on. Its value is never read, never
  compared, never serialized into the configuration surface, and never
  echoed by a notice or a diagnostic.
- No secret reaches a notice, a `check-config` line, or a log line.
- The retired key parses under exactly the type it had before, so no file
  that loaded before this milestone fails to load after it.
- No second refusal vocabulary, no second limiter, and no new fence.

## 5. Scope

### In scope

- The configuration surface: the field, its default, and its reload row.
- The one-release loader tolerance, the bounded startup notice, and the
  matching `eggpool check-config` line.
- The operator templates (`rust/config.example.toml`,
  `rust/config.sbc.example.toml`) and every operator document that
  describes the leaf.
- The physical-SBC qualification tooling surface that reads or pins the
  leaf.
- The reload-policy pinned row count and the compatibility oracle fixture.
- One tooling guard that fails if the leaf or its documented promise
  returns.
- The pinned runtime-asset manifest entries for the two templates.
- The changelog entry, the `persistence` roadmap outcome note, and the
  registry and roadmap status rows.

### Explicitly out of scope

- A second read-only connection. ADR-0038 decision 5 keeps Option B open
  for a future accepted record that `public-deployment` M008's hardware
  would qualify.
- Any storage topology change: no connection count, no WAL or journal
  policy, no checkpoint strategy, no fence protocol.
- Removing the tolerance. The key stops being accepted in 0.9.1, which is
  a later milestone.
- `public-deployment` M008 and the `deployment-capacity` M006 qualification.
- Changing the console's "Stats DB" card or any other console surface.
- Any migration, schema change, or stored value.

## 6. Required production changes

### The configuration surface

`rust/src/config.rs` owns the typed configuration. The leaf leaves it:

- `DatabaseConfig` drops `worker_threads: u8` and its `1` default.
- The retired key is accepted for the 0.9.0 release by a field that is
  never read. It keeps the key's name on the wire into the parser, keeps
  the key's previous type so the parse contract does not loosen, and is
  excluded from the serialized shape so the key is not a schema path.
- Two crate constants name the retired key and the release in which it
  stops being accepted (`0.9.1`). One owner, so the notice, the
  `check-config` line, and the tooling guard cannot disagree.

`rust/src/config_reload_policy.rs` drops the
`("database.worker_threads", ReloadDisposition::RestartRequired)` row. The
key is no longer a classified path: it is not a configuration fact, so a
change to it cannot be classified.

### The bounded startup notice and the `check-config` line

`rust/src/runtime.rs` owns both operator renderings:

- A notice function returns a bounded string when the retired key is
  present and nothing when it is absent. It names the retired key and the
  release in which the key stops being accepted, and it never echoes the
  value.
- The notice is printed on the foreground serve path next to the capacity
  posture notice, so an operator who still carries the key sees it without
  turning on verbose output.
- `check-config` gains one line that names the retired key and the same
  release, and reports that no retired key is present when the file is
  clean.

### The operator templates and documents

The leaf leaves both operator templates, with the comment that promises the
connection. Every operator document that describes the leaf is corrected to
describe the storage topology the instance actually has: one connection,
one serialized gate, one worker, as the console's "Stats DB" card already
reports.

### The physical-SBC qualification surface

`scripts/qualification_sbc.py` stops reading the retired key out of a
rendered configuration and stops reporting it as a cadence fact; the
qualification fixture and its tooling assertion stop carrying it. The
report must not publish a scalar that is no longer a configuration fact.
## 7. Ordered work packages

### Work package A — The retired key and its tolerance

Intent: the key stops being a configuration fact and becomes a tolerated
legacy key.

Required changes: in `rust/src/config.rs`, remove the field and its
default, add the tolerated field and the two constants, and keep the
tolerated field out of the serialized shape. In
`rust/src/config_reload_policy.rs`, remove the reload row.

Acceptance evidence: a file that carries the key loads and the value is
never read; a file without the key loads unchanged; the key is absent from
the schema projection; the reload table has no row for it.

### Work package B — The pinned counts and the compatibility oracle

Intent: the pinned numbers and the oracle agree with the new surface.

Required changes: update the pinned reload-row count and the compatibility
oracle fixture's `field_dispositions` and `runtime_tracked_default_paths`
entries.

Acceptance evidence: the schema projection equals the oracle's disposition
paths, and the pinned count equals the table's length.

### Work package C — The bounded startup notice and the `check-config` line

Intent: an operator who still carries the key is told, once, what to do.

Required changes: add the notice function and its call site in
`rust/src/runtime.rs`, and add the `check-config` line. Both name the
retired key and the release in which it stops being accepted, and neither
echoes the value.

Acceptance evidence: the notice is present for a file that carries the key
and absent for a clean file; `check-config` names the key and the release;
neither output contains the configured value.

### Work package D — The operator templates and documents

Intent: no operator document promises an isolation the instance does not
provide.

Required changes: remove the leaf and its comment from both operator
templates, correct every operator document that describes it, and point at
the console's "Stats DB" card as the place the storage topology is
described. Refresh the pinned runtime-asset manifest entries for the two
templates.

Acceptance evidence: the retired key appears in no template and no operator
document; the pinned asset hashes match the templates.

### Work package E — The physical-SBC qualification surface

Intent: the benchmark report publishes no retired configuration scalar.

Required changes: stop reading the retired key in
`scripts/qualification_sbc.py`, remove it from the qualification fixture,
and remove its tooling assertion.

Acceptance evidence: the benchmark report carries no retired scalar, and
the tooling suite passes.

### Work package F — The tooling guard

Intent: the retired key cannot come back silently.

Required changes: add `tests/tooling/test_retired_configuration_keys.py`.
It fails if the retired key appears in an operator template, an operator
document, the reload policy, the qualification script, or the
qualification fixture; it fails if the ADR, this plan, and the crate
constants disagree about the release in which the key stops being accepted;
and it fails if the runtime code reads the key as a value.

Acceptance evidence: the guard passes on the corrected tree and fails when
the leaf is restored.

### Work package G — Closure record and status reconciliation

Intent: the milestone is closed through its own record.

Required changes: write `plans/closure/deployment-capacity/005-status.md`;
move the roadmap milestone row and the registry rows; record the outcome in
the `persistence` roadmap; add the changelog entry.

Acceptance evidence: the closure record cites the new tests and the
corrected files; the registry and the roadmap move in the same commit as
the plan's status change; no open critical or high finding remains.

## 8. Failure, cancellation, restart, contention semantics

The milestone adds no runtime path, no task, no state, and no connection.
The loader tolerance is a parse-time fact and the notice is a bounded line
printed once on the foreground serve path; neither takes a lock, neither
fails, and neither can be retried into a duplicate. A restart recomputes
nothing new. The contention profile is unchanged, because the milestone
removes a false remedy rather than a real one: the dashboard still
competes with the request path for the single gate, exactly as it did
before.

The tolerance window is bounded by the release, not by a counter or a
date, so there is no state to expire. The 0.9.1 removal is a separate
milestone and this one does not perform it.

The tests run serially (`--test-threads=1`).

## 9. Compatibility and migration

The configuration surface changes. The database block deserializes with
`deny_unknown_fields`, so a file that still carries the retired key would
fail to load the moment the field is removed. The tolerance prevents that:
the loader accepts the key in 0.9.0, ignores its value, and reports it.
The key stops being accepted in 0.9.1, which a later milestone removes.

No migration, no schema change, and no stored value is involved. The change
is in the configuration parser, in the operator documents, and in the
physical-SBC qualification tooling.

The reload policy's table loses one row, so the pinned row count and the
compatibility oracle fixture change with it. The serialized configuration
loses the key, so the schema projection loses the path with it. These are
the same change seen from two sides and must not drift.

An operator who set the key loses a knob that did nothing. The release
notice is the only trace it leaves.

## 10. Required tests

- `rust/tests/retired_configuration_keys.rs`: a file that carries the
  retired key loads and the value is never read; a file without the key
  loads unchanged; the key is absent from the schema projection and from
  the reload table; `check-config` names the key and the release for a
  file that carries it and reports no retired key for a clean file;
  neither rendering echoes the configured value.
- `rust/src/runtime.rs` unit tests: the startup notice names the key and
  the release when the key is present, and no notice is produced when it
  is absent.
- `tests/tooling/test_retired_configuration_keys.py`: the retired key is
  absent from the templates, the operator documents, the reload policy,
  the qualification script, and the qualification fixture, and the release
  naming agrees across the ADR, the plan, and the crate constants.

Serial execution (`--test-threads=1`).

## 11. Required verification commands

```bash
cargo fmt --manifest-path rust/Cargo.toml --all -- --check
cargo clippy --manifest-path rust/Cargo.toml --workspace --all-targets -- -D warnings
cargo test --manifest-path rust/Cargo.toml --test retired_configuration_keys -- --test-threads=1
cargo test --manifest-path rust/Cargo.toml --test runtime_lifecycle_r005 -- --test-threads=1
cargo test --manifest-path rust/Cargo.toml --test public_site -- --test-threads=1
cargo test --manifest-path rust/Cargo.toml --workspace --all-targets --no-fail-fast -- --test-threads=1
cargo check --manifest-path rust/Cargo.toml --workspace --all-targets --no-default-features
cargo clippy --manifest-path rust/Cargo.toml --workspace --all-targets --no-default-features -- -D warnings
uv run ruff format --check scripts/ tests/tooling/
uv run ruff check scripts/ tests/tooling/
uv run pyright scripts/
uv run pytest tests/tooling/ -q --tb=short --maxfail=1
uv run python scripts/validate_release_docs.py
uv run python scripts/validate_runtime_package_boundary.py
git diff --check
```

## 12. Documentation updates

- `rust/config.example.toml` and `rust/config.sbc.example.toml`: the leaf
  and the comment that promises the connection.
- `docs/providers.md`, `docs/deployment.md`, `docs/raspberry-pi.md`, and
  `docs/opencode-stream-stability.md`: every passage that describes the
  leaf, and a pointer at the console's "Stats DB" card as the place the
  storage topology is described.
- `CHANGELOG.md`: one entry under the unreleased `Changed` section.
- `plans/subsystems/persistence-roadmap.md`: the outcome ADR-0038 and this
  milestone record.
- `plans/subsystems/deployment-capacity-roadmap.md` and
  `plans/registry.md`: the milestone's status rows.

## 13. Acceptance criteria

- `database.worker_threads` is not a configuration leaf: it is not a
  schema path, it has no default, it has no reload row, and it appears in
  no operator template.
- A configuration file that carries the retired key loads in 0.9.0, the
  value is never read, and the instance reports the key and the 0.9.1
  release once at startup and on `eggpool check-config`.
- No operator document describes the leaf or promises a read-only stats
  connection, and the operator documents point at the console's "Stats DB"
  card instead.
- The physical-SBC benchmark report publishes no retired configuration
  scalar.
- The reload table, the pinned row count, the compatibility oracle fixture,
  and the schema projection agree.
- One connection, one serialized gate, and one worker: no storage topology
  moved, and no throughput figure is claimed.
- The tooling guard fails if the leaf or its documented promise returns.

## 14. Stop conditions

Stop and report rather than improvise when: the tolerance cannot be
expressed without loosening the retired key's parse type; removing the
leaf would change a request-path decision, a default, a timeout, a pool
size, or a response status; the schema projection and the compatibility
oracle cannot be made to agree without changing the oracle's contract; the
console's "Stats DB" card would have to change; or the work would grow
into a second connection, which belongs to a future accepted record.

## 15. Closure evidence required

The closure record must contain: the retired key's before and after state
in every surface, the loader-tolerance test, the notice and `check-config`
renderings, the reload-table and oracle agreement, the tooling guard and a
deliberate-revert demonstration, the commands run with their results, and
the statement that the storage topology did not move.

## 16. Handoff notes

- Rust tests are serial; do not parallelize the suite.
- The milestone changes no request-path behavior. Do not widen it.
- The 0.9.1 removal of the tolerance is a separate milestone and is not
  part of this one.
- The `artifacts/eggpool-eggfetch-030` submodule is expected to show as
  modified; never stage it.
- The registry and the roadmap move in the same commit as the plan's status
  change.
