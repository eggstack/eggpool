# ADR-0038: The storage read-isolation promise

Status: accepted

Date: 2026-12-12

Decision owners: project maintainers

Related specification sections:

- `plans/000-long-term-specification.md#2-end-state-invariants-normative`
- `plans/000-long-term-specification.md#5-performance-posture`

Affected subsystem roadmaps:

- `plans/subsystems/deployment-capacity-roadmap.md`
- `plans/subsystems/persistence-roadmap.md`

Related decision records:

- `plans/adrs/ADR-0013-deployment-profiles-and-authorized-upstream-redistribution.md`
  (**the single SQLite gate stays; decision 7's precondition - comparable
  measurements taken under the profile that motivates a change, plus a
  separate accepted decision - governs any change to it**)

## Context

`[database].worker_threads` is a declared configuration leaf with a default
of `1` (`rust/src/config.rs:137`, `rust/src/config.rs:147`) and a reload
classification (`rust/src/config_reload_policy.rs:621`). No runtime code
reads it. The conversion from the operator's database configuration into the
runtime database configuration carries the path, the busy timeout, the WAL
flag, the synchronous level, and the journal-size limit, and hardcodes
`read_only: false` (`rust/src/db/connection.rs:87`).

The documentation describes the leaf as something it is not:

- `rust/config.example.toml:207` tells the operator that setting
  `worker_threads = 2` opts into a separate read-only stats/dashboard
  connection for file-backed SQLite.
- `docs/providers.md:564` tabulates it as "Read-only stats DB connections"
  whose effect is "Dashboard / metrics concurrency", and both of that
  document's worked examples set it to `2`.
- `docs/deployment.md:1623` answers a slow dashboard with "Set
  `database.worker_threads = 2` explicitly".
- `docs/deployment.md:2087` advises raising it for WAL growth "only when the
  configured database mode supports the additional read capacity".
- `docs/raspberry-pi.md:95` says "use 2 for a separate stats connection".
- `docs/opencode-stream-stability.md:115` says "2 is sufficient for
  dashboards; raise to 4 if the dashboard itself lags".
- `rust/config.sbc.example.toml:31` sets it in the small-computer
  template, and `docs/deployment.md:1543`, `docs/deployment.md:1566`,
  `docs/deployment.md:1584`, and `docs/raspberry-pi.md:114` set it in
  worked examples.
- `scripts/qualification_sbc.py:1551` reads the key out of a rendered
  configuration and reports it as `database_worker_threads` in the
  physical benchmark’s cadence facts, and
  `tests/tooling/fixtures/qualification/sbc-benchmark.toml:32` and
  `tests/tooling/test_qualification_sbc.py:415` pin it.

The runtime is one connection, one gate, one worker
(`architecture/deep-dive-database.md:13`). The console already tells the
operator the truth it was never given: the runtime page's "Stats DB" card
reads "shared" with the subtext "single serialized SQLite owner"
(`rust/src/server/dashboard/render/runtime.rs:124`).

So an operator who follows the documentation buys no isolation at all, and
the dashboard keeps competing with the request path for the same
serialized gate.

The isolation is not a free win on the hardware this project targets. The
persistence roadmap's own qualification rejected two alternatives to the
production storage posture on Pi 5 / ext4 / MMC evidence - persistence
M007's dedicated checkpointer and M008's PERSIST/EXTRA qualification - and
production remains one connection, one gate, one worker on WAL/NORMAL
(`architecture/deep-dive-database.md:160`).

The deployment-capacity roadmap's fifth milestone exists for exactly this
contradiction: "either a second read-only connection with its own ownership,
fence, and qualification, or the removal of `worker_threads` and the
sentence that promises it"
(`plans/subsystems/deployment-capacity-roadmap.md#milestone-5--storage-read-isolation-or-the-removal-of-its-promise`).

## Decision drivers

- A configuration leaf must act. A leaf that is parsed, validated,
  classified and documented but never read is a defect under any name.
- The single SQLite gate, the streaming bridge, the `current_thread`
  runtime, and the routing selection lock are invariants. ADR-0013
  decision 7 moves them only against comparable measurements taken under
  the profile that motivates the change, plus a separate accepted
  decision.
- A public capacity posture needs a storage path that keeps up. Retention
  pacing (M003) and admission fairness (M004) are the levers that decide
  that; a second connection is a topology change, not a pacing knob.
- The configuration loaders use `deny_unknown_fields`, so removing a leaf
  breaks an operator's existing file unless the loader keeps accepting
  it.
- No measured evidence exists on this repository for a second read
  connection on a public deployment's hardware class. That hardware is
  itself blocked behind `public-deployment` M008.

## Considered options

### Option A — Remove the leaf and the promise

Delete `database.worker_threads` from the configuration surface, its reload
row, the operator template, and every operator document that describes it;
keep one connection, one gate, one worker.

Benefits: the configuration surface stops promising isolation it does not
provide; no inert leaf remains; nothing about the storage topology moves.

Costs: an operator who set `worker_threads = 2` loses a knob that did
nothing; the loader must keep accepting the retired key for one release so
an existing file still loads, which is a small compatibility shim; and a
future isolation feature has to be introduced as a new leaf under a new
accepted decision rather than by reviving this one.

Failure modes: an operator reads the removal as a regression and wants the
isolated dashboard back. The correct response is a new record and a new
milestone, not a silent resurrection of an inert leaf.

### Option B — Implement a second read-only connection

Open a second connection in `mode=ro`, give it its own ownership, its own
fence, its own qualification, and route the dashboard and metrics reads
through it.

Benefits: the documented promise becomes true; a public deployment's
dashboard stops competing with request publication for the gate.

Costs: this is a storage-topology change to an invariant. It needs its own
accepted record, its own qualification on representative hardware, and a new
fence protocol for a connection that outlives a generation. The repository
has no representative public-deployment hardware; `public-deployment` M008
is blocked on it. The persistence roadmap has already rejected two
alternatives to the production storage posture on the closest hardware it
has.

Failure modes: two connections on the same WAL file reintroduce the
lock-contention behaviour the single gate was built to remove; the second
connection's lifecycle must be fenced across reload, restart, backup, and
restore; and the read path's consistency story changes, because a dashboard
read on a second connection no longer observes the same point in time as
the publication it reports on.

### Option C — Keep the leaf and bind it to something real

Keep `worker_threads` and make it govern a real, bounded, non-topological
setting - for example the number of dashboard cache workers or the metrics
write mode.

Benefits: no operator file breaks; the leaf stops being inert.

Costs: the name and every sentence about it still promise a connection.
Renaming is required to make it honest, which is Option A under another
name. It also spends the one leaf name operators already associate with
isolation on a different meaning, which is worse than a removal.

Failure modes: the documentation must be rewritten anyway, and the rewrite
is larger, because the leaf's meaning moves under the operator who reads
it.

### Option D — Reject the record

Leave the leaf inert and the documentation as it is.

Benefits: nothing changes.

Costs: the contradiction stays, and the instance keeps telling operators to
raise a number that does nothing.

Failure modes: the instance's own operational advice is wrong, and it is
wrong in the direction that makes an operator believe a slow dashboard is
isolated when it is contending with the request path for the same gate.

## Decision

**Option A** is selected, with the compatibility rule stated below. M005
implements this decision as written; it does not implement it partly.

1. `database.worker_threads` leaves the configuration surface: the field,
   its default, its reload row, the operator template's leaf and comment,
   and every operator document that describes it.
2. Production keeps one connection, one serialized gate, and one worker on
   WAL with `synchronous = "NORMAL"`. The runtime's storage topology does
   not move.
3. The loader keeps accepting `database.worker_threads` for one release
   after the removal. The removal lands in 0.9.0, so the key is tolerated
   in 0.9.0 and stops being accepted in 0.9.1. A file that still carries it
   loads, the leaf is ignored, and the instance prints one bounded startup
   notice naming the retired key and the release in which it stops being
   accepted. The tolerated key is removed in 0.9.1 by a separate milestone;
   the notice is the only trace it leaves.
4. The console's "Stats DB" card keeps reporting the truth it already
   reports - "shared", "single serialized SQLite owner" - and the operator
   documents point at it as the place the storage topology is described.
5. A second read-only connection is not forbidden by this record. It is a
   new capacity-posture decision for a declared public posture, it needs
   its own accepted record, and it needs qualification on the hardware
   `public-deployment` M008 exists to provide. Option B stays open for that
   record.

## Consequences

### Positive

- The configuration surface tells the truth: every declared leaf acts.
- The operator documents stop recommending a knob that does nothing, and an
  operator's slow dashboard is no longer explained by an isolation that
  never existed.
- No storage topology, no gate, no worker, and no connection count changes,
  so ADR-0013 decision 7 is preserved without a measurement.
- The retired key's one-release tolerance keeps every existing operator
  configuration loadable.

### Negative

- The leaf is gone. An operator who set it must remove it from the file
  after the one-release tolerance ends.
- The dashboard keeps competing with the request path for the single gate.
  That contention is real and is not solved by this record; it is measured
  by M006's posture-labelled qualification and bounded by M003's retention
  pacing and M004's admission defaults.
- The isolation capability an operator may want is deferred to a record
  that needs hardware this repository does not yet have.

### Neutral or deferred

- The database layer's ability to open a `mode=ro` connection
  (`rust/src/db/connection.rs:450`) stays; it is used by the backup
  primitive, not by the request path.
- M005's implementation is bounded to the configuration surface, the
  operator documents, the console card, and the one-release loader
  tolerance. It claims no throughput figure and no isolation.
- The `persistence` roadmap records the outcome when M005 closes.

## Compatibility and migration

The configuration surface changes. The database block deserializes with
`deny_unknown_fields` (`rust/src/config.rs:131`), so a file that still
carries `database.worker_threads` fails to load the moment the field is
removed. Decision 3 is what prevents that: the loader tolerates the
retired key in 0.9.0, ignores its value, and prints one bounded startup
notice naming the key and the 0.9.1 release in which the key stops being
accepted. No migration, no schema change, and no stored value is
involved; the change is in the configuration parser and in the operator
documents.

The reload policy's table loses one row (`database.worker_threads`), so the
pinned row count and the compatibility oracle fixture change with it.

## Security and reliability implications

- Authentication, authorization, and the secret surface are untouched. No
  credential, token, or key is involved.
- Contention: the single gate is unchanged, so the contention profile the
  instance has today is unchanged. This record removes a false remedy, not a
  real one.
- Cancellation and restart: no new task, no new connection, and no new
  fence. The one new behaviour is a bounded startup notice.
- Denial of service: unchanged. Nothing is added to a request path.
- Recovery: unchanged. A restart recomputes nothing new, because no new
  state is kept.

## Verification

- The configuration loader accepts a file that carries the retired key,
  ignores the value, and prints the one bounded notice; a file without the
  key loads unchanged.
- `eggpool check-config` names the retired key and the release in which it
  stops being accepted.
- No runtime source reads `database.worker_threads` after the change, and a
  tooling guard fails if the leaf or its documented promise returns.
- The reload-policy table loses exactly one row, and the pinned counts and
  the compatibility oracle fixture agree with it.
- The full Rust matrix, the tooling suite, the release-document validator,
  and the operator documents pass.
- No throughput figure is claimed. The record changes what the configuration
  promises, not what the instance does.

## Supersession

None.
