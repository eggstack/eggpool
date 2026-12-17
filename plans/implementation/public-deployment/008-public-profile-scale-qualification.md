# Public Deployment Milestone 008 — Public-Profile Scale Qualification

Status: blocked

Repository baseline: `94694088` (HEAD) plus the uncommitted M006/M007 evidence
change set described in §16; schema head v74. This plan claims no migration: it
adds no storage.

Source roadmap:

- `plans/subsystems/public-deployment-roadmap.md#milestone-8--public-profile-scale-qualification`
- `plans/subsystems/public-deployment-roadmap.md#4-current-state` ("Measured
  envelope")
- `plans/subsystems/public-deployment-roadmap.md#5-target-architecture` ("Scale")
- `plans/subsystems/public-deployment-roadmap.md#6-dependency-graph`
- `plans/subsystems/public-deployment-roadmap.md#8-cross-cutting-requirements`
- `plans/subsystems/public-deployment-roadmap.md#9-verification-strategy`
- `plans/subsystems/public-deployment-roadmap.md#10-risks-and-decision-points` ("Scale")

Long-term requirements:

- `plans/000-long-term-specification.md#5-performance-posture` (the evidence
  gate: keep the single SQLite gate, the streaming bridge, the
  `current_thread` runtime, and the routing selection lock unless comparable
  loopback measurements justify a narrowly scoped change)
- `plans/000-long-term-specification.md#2-end-state-invariants-normative`
  (invariant 8: diagnostics stay secret-free; invariants 13–14, added by
  ADR-0013, govern profiles and billable evidence)
- `plans/000-long-term-specification.md#6-non-goals` (no hosted service, no
  multi-node clustering, no second HTTP or retry owner)

Applicable ADRs:

- `plans/adrs/ADR-0013-deployment-profiles-and-authorized-upstream-redistribution.md`,
  decision 7: profile selection does not by itself justify relaxing the single
  SQLite gate, the streaming bridge, or the `current_thread` runtime; any such
  change requires measurements taken **under the profile that motivates it**
  and a separate accepted decision.
- `plans/adrs/ADR-0013-deployment-profiles-and-authorized-upstream-redistribution.md`,
  decision 6: public exposure stays operator-owned at the edge, so the profile
  adds no in-process public ingress. This is why the ceiling this milestone
  characterises is a transport fact, not a new admission layer.

Primary class: polish

## 1. Objective

Measure and bound long-lived open-stream concurrency per deployment profile.

At the end of this milestone an operator can read a per-profile envelope —
how many concurrently open inference streams a profile carried on named
hardware, with what latency and error shape, and what the runtime does at and
beyond its transport ceiling — and the qualification harness can produce that
evidence on demand at the roadmap's 64, 256, and 1,024 stream points with
realistic provider latency.

**The central interpretation this plan fixes.** The roadmap's deliverable
boundary names three things: extended Q008 coverage above 16 open streams, a
documented per-profile envelope, and the "publishing-admission/concurrency-limit
response at the new scale". It is tempting to read the third as "add a
concurrency limiter". This plan does not. Two documents already own that space:

- `plans/subsystems/public-deployment-roadmap.md#5-target-architecture` says
  measurement comes first and then "let evidence choose interventions", listing
  an ordered, cheapest-first menu; its own exit condition says "any runtime
  change is separately decided and re-qualified".
- `plans/registry.md` records "Routing policy and capacity M003 —
  concurrency caps, bounded queue, and time-based overflow" as blocked on an
  implementation plan, not on code. Concurrency caps belong to that subsystem.

So this milestone **measures, records, and documents**; it does not build a
limiter, a queue, an overflow policy, or change the transport ceiling. The
"concurrency-limit response" it must deliver is the *observed* answer: what a
request receives when the profile is at its transport ceiling. If the evidence
shows the envelope is unacceptable for an intended profile, choosing an
intervention is a new decision under ADR-0013 decision 7 (§14).

Non-goals:

- Adding a concurrency cap, a bounded queue, admission backpressure, or a
  time-based overflow response. That is routing-policy-capacity M003.
- Changing `max_connections`/`max_in_flight_requests`, the streaming mpsc
  bridge, the single SQLite gate, the routing selection lock, or the runtime
  flavour.
- Proving a profile's *capacity guarantee*. A measured envelope is not a
  guarantee, and this plan never restates one as the other.
- Multi-node, clustering, load balancing, or a hosted reference deployment.
- Changing any `local`-profile default, including the measured envelope
  `local` already has.

## 2. Why this milestone is ready

Hard dependency met: M001 (deployment profile selection) is closed through
`plans/closure/public-deployment/001-status.md`, so a measurement can name the
profile it was taken under — the precondition ADR-0013 decision 7 sets.

Interface dependencies are stable and named:

- The Q008 report contract: `runtime-q008.v1` and `runtime-q008.v2`
  (`scripts/qualification_sbc.py:75-76`), selected at
  `scripts/qualification_sbc.py:3415` and `:5325`. The ordinary-server
  matrix asserts `runtime-q008.v2` exactly
  (`scripts/qualification_ordinary_server.py:288,544`), so the finite report a
  consumer already reads must not change meaning.
- The measured-envelope record format established by
  `plans/closure/on-prem-concurrency-performance/002-status.md`.

The operational dependency is **not** met, which is why the status is `blocked`
rather than `ready`. The registry's blocked table states it:
`plans/registry.md:424` — "Operational: representative hardware. The current
measured envelope covers at most 16 concurrent streams at 341 req/s on a
16-vCPU host." The roadmap's dependency graph says the same
(`plans/subsystems/public-deployment-roadmap.md:271-272`).

What that split means in practice, and why the plan is still worth having now:

- Work packages A, B, C, and E are implementable and reviewable **without**
  that hardware. They make the harness capable of producing the measurement
  and fix the report and documentation shape.
- Work package D (the measured matrix) and therefore §13's envelope criteria
  and the closure record cannot be completed without it. A run on a developer
  workstation is not evidence for any profile: the reference matrix was taken
  on i9-9900K / 16 logical CPUs / NVMe, and comparing a laptop against it would
  be a fabricated claim.
- `docs/deployment.md:818-824` notes the ordinary-server driver refuses
  non-Linux hosts. This workstation is macOS, so even the harness work is
  validated here through the tooling suite, not through a live run (§10, §11).

## 3. Current implementation evidence

**The harness is the sole physical-SBC runner and is loopback-only.** Per
`AGENTS.md`, `scripts/qualification_sbc.py` is the only such runner and is
"loopback-only, aggregate-only, non-CI"; it never dials a real provider and
never writes a prompt, body, header, or credential into a report.

**The client-worker ceiling is hardcoded at 16 in three places.**

- `CONCURRENCY_WORKERS_MAX = 16` (`scripts/qualification_sbc.py:90`).
- Guarded in the batch itself: "concurrent benchmark workers must be between 1
  and 16" (`:2631-2632`).
- Guarded again during argument validation: "concurrency workers must be
  between 1 and 16" (`:3247-3248`).

Adjacent bounds: `CONCURRENCY_WORKERS = 4` (`:89`),
`CONCURRENCY_BATCH_SIZE = 32` (`:88`),
`CONCURRENCY_REQUESTS_MAX = 4000` (`:91`),
`P99_MIN_SAMPLES = 1000` (`:92`). The CLI exposes
`--concurrency-workers` (`:5091`) and `--concurrency-requests`
(`:5107`) with those defaults. The runner therefore *refuses* the scale this
milestone must measure, before any hardware question is reached.

**The concurrent batch is finite-only.** `_concurrent_finite_benchmark`
(`:2617`) issues each request through
`_benchmark_request(port, MODELS["responses"], False, ...)`
(`:2698-2703`) — the third argument is the stream flag and it is the
literal `False`. The run is recorded under the key
`concurrent_native_responses_finite`, which the ordinary-server matrix reads
(`scripts/qualification_ordinary_server.py:318,540`). Streaming cases exist
only in the sequential path: `BenchmarkCase.streaming`
(`scripts/qualification_sbc.py:135-148`), the three cases
(`:151-174`), consumed by `_sequential_benchmark` (`:2502`). There
is no concurrent streaming measurement above *any* count, so the roadmap's
"open-stream concurrency" has no instrument today.

**The loopback fixture cannot hold a stream open.** `LoopbackProvider`
accepts only `instant` and `mixed-0-10-50ms` latency profiles
(`:759-760`), and `record()` returns a pre-response delay
(`:778-788`) that `do_POST` applies with `time.sleep` before writing
anything (`:658-660`). `_respond` then writes the entire body with a
`content-length` header and `connection: close`
(`:744-752`). So a "stream" is one complete chunk written after a
fixed delay: there is no time to first byte separated from delta pacing, and no
stream that stays open while others are active. "Realistic provider latency"
for an open-stream measurement does not exist yet.

**The fixture's concurrency model is thread-per-connection.**
`ThreadingHTTPServer` (`:774`) with one serving thread (`:776`).
At 1,024 simultaneously open streams that is 1,024 Python threads on the
measurement host. This is not automatically a defect, but it makes "the fixture
is not the bottleneck" a claim the harness must *prove* per run rather than
assume.

**Observable fixture boundaries already exist** and are the pattern to reuse
instead of sleeps: `start_diagnostic`/`diagnostic_begin`/`diagnostic_end`
and `wait_for_diagnostic_count`, "wait for an observable fixture boundary,
bounded by timeout" (`:798-846`), with bounded retention
(`DIAGNOSTIC_MAX_SAMPLES`) and integer-only facts. `_direct_provider_control`
(`:2337`) already measures the provider directly as a control.

**The transport ceiling is 1,024 and it is production.**
`eggserve_runtime_config()` (`rust/src/server/mod.rs:585-599`) sets
`.max_connections(1024)` and `.max_in_flight_requests(1024)`, beside
body, buffer, header, and request-target ceilings. It is the shared
construction path, not a test double: the real server builds with
`Server::builder().runtime(runtime_config).from_listener(listener)`
(`:505-511`), so the `bind` at `:592` is a placeholder the real listener
replaces, and the only other caller is a `#[cfg(test)]` assertion at `:1598`. So the roadmap's top scale point (1,024) coincides
with the transport ceiling: at that point the measurement is partly measuring
what the 1,025th stream receives, which is exactly the "concurrency-limit
response" §1 interprets.

**The recorded envelope and its origin.** `plans/registry.md:424` and
`plans/subsystems/public-deployment-roadmap.md:187-192` record the only
measured matrix: i9-9900K, 16 logical CPUs, NVMe, 1,000 requests per cell,
throughput plateau at 341 req/s at concurrency 16 (+1.8% over concurrency 8),
~42 req/s flat at concurrency 1 across 1/5/10/25/49 principals, and at most 16
concurrent streams measured. The source is
`plans/closure/on-prem-concurrency-performance/002-status.md`.

**The ordinary-server matrix bakes 16 in too.**
`CONCURRENCY_CELLS = (1, 2, 4, 8, 16)`
(`scripts/qualification_ordinary_server.py:45`) with
`PROVIDER_LATENCY_PROFILE = "mixed-0-10-50ms"` (`:46`), driving each cell
through `--concurrency-workers` (`:569`). Its manifest schema
`on-prem-ordinary-server-matrix.v1` is asserted exactly (`:170`).

**Roadmap and registry state.** Milestone block
`plans/subsystems/public-deployment-roadmap.md:449-466` (class polish, exit
conditions "evidence recorded per profile; no claim beyond measurement; any
runtime change is separately decided and re-qualified", deferred work
multi-node); milestone table row 8 is "not started" (`:566`); the registry
row is `plans/registry.md:120`.

**A naming collision to state once, so nobody re-derives it.** The Q008 report
schema (`runtime-q008.v1`/`v2`) and the runner's default output
`artifacts/qualification/008-run.json` (`scripts/qualification_sbc.py:74`)
are the *qualification contract's* numbering, not this milestone's. M008 extends
Q008 coverage; it does not rename the contract, and "runtime-q008.v3" would not
mean "milestone 008 version 3".

**Existing test coverage for the harness**:
`tests/tooling/test_qualification_sbc.py`,
`test_qualification_ordinary_server.py`, `test_qualification_stability.py`,
`test_qualification_portability.py`, `test_qualification_rootful_linux.py`,
`test_qualification_live_provider.py` (+`_extended`),
`test_on_prem_sbc_qualification.py`, `test_on_prem_mmc_tail_attribution.py`.
The current tooling suite result at baseline is 306 passed, 1 skipped. The
installer harness alone takes about 131 s of its own 180 s budget, so it times
out when the suite runs beside a build; that timeout is contention, not a
regression.

## 4. Invariants that must not regress

- **No profile-derived relaxation.** A profile selects who may call and under
  what policy; it never relaxes the single SQLite gate, the streaming mpsc
  bridge, the `current_thread` runtime, or the routing selection lock
  (ADR-0013 decision 7, specification §5).
- **`local` is unchanged.** Same bind address, auth mode, dashboard
  exposure, request path, and measured envelope; this milestone adds no query,
  no write, and no branch to the request path.
- **One writer, one gate, one HTTP owner.** No second SQLite connection, no
  new transaction kind, no new client owner, no second retry layer.
- **Measurement never becomes a claim.** A cell that was not measured is
  reported as not-measured with a reason; nothing is extrapolated, averaged
  across hardware, or restated as a guarantee.
- **Aggregate-only, secret-free reports.** No prompt, body, header, token,
  endpoint, or credential in a report, manifest, summary, log, or closure
  record (invariant 8). Counts, durations, statuses, and host metadata only.
- **Loopback only.** The runner never dials a real provider and never needs
  outbound network access.
- **Synchronisation on observable boundaries, never on sleeps.** New waits use
  the fixture's existing counted-boundary pattern; a fixed sleep is not a
  synchronisation primitive (repository rule).
- **Tooling only.** `scripts/` and `tests/tooling/` are never a runtime
  fallback, and a repository tool adding no runtime dependency stays that way.
- **Consumers are not dragged along.** The finite Q008 report an existing
  consumer reads keeps its schema and its fields' meaning; new facts are
  additive.
- **`artifacts/` stay untracked.** Measurement output is evidence, not a
  commit.

## 5. Scope

### In scope

- Parameterising the client-worker ceiling so a run can reach 64, 256, and
  1,024, with a bounded maximum and a deterministic refusal above it.
- A concurrently-held open-stream batch in the Q008 harness, with terminal
  evidence per stream.
- Stream pacing in the loopback fixture: a distinct time to first byte and
  paced deltas over a bounded duration, without changing the finite path.
- A fixture-headroom control, so every cell can show the fixture was not the
  bottleneck.
- Recording the observed response at and beyond the transport ceiling.
- A per-profile envelope in operator documentation, with hardware, software
  revision, and the exact matrix.
- Harness tests and the doc/census updates those changes require.

### Explicitly out of scope

- A concurrency cap, bounded queue, overflow policy, or admission backpressure
  (routing-policy-capacity M003).
- Changing `max_connections`/`max_in_flight_requests` or any transport
  ceiling.
- Any change to the single SQLite gate, the streaming bridge, the runtime
  flavour, or the routing selection lock.
- Multi-node, clustering, and multi-tenant scale.
- Sizing guidance for hardware nobody measured, and any per-profile guarantee.
- M006/M007 closure work, registry promotion of any milestone, and the
  registration/billing surfaces (they are separate milestones).

## 6. Required production changes

**No `rust/src/` change is expected.** This milestone's product is evidence
and documentation. If a measured envelope can only be recorded because the
runtime exposes a new fact, that is a runtime change and therefore a §14 stop
condition — not an implementation detail to improvise.

The changes are confined to the tooling boundary:

- **`scripts/qualification_sbc.py`** — the worker-ceiling constant and its two
  guards, the paced-stream mode of the loopback fixture, the concurrent
  streaming batch, the headroom control, and the additive report facts. Keep
  the runner's existing shape: one module, aggregate-only, no new dependency,
  bounded retention.
- **`scripts/qualification_ordinary_server.py`** — only if the scale matrix
  needs cells above 16 to compose with the existing three-repetition driver.
  Its manifest schema and its `runtime-q008.v2` assertion for finite cells
  must keep working (§9).
- **`tests/tooling/`** — refusal bounds, completion counts, terminal
  evidence, aggregate-only output, paced-stream timing facts, and the
  compatibility assertions of §10.
- **Documentation** — the per-profile envelope and the ceiling response (§12).

Operator surface, storage, schema, protocol, configuration keys, and the
request path are untouched. There is no migration, so
`rust/assets/db/migrations/checksums.json` is not touched.

## 7. Ordered work packages

### Work package A — Parameterise the client-worker ceiling

Intent: make the scale the milestone must measure reachable, with a hard
bound so a typo cannot open an unbounded number of sockets.

Required changes:

- Replace the single literal at `:90` with a named maximum and a
  representable range; both guards (`:2631`, `:3247`) must report the
  actual bound in their message instead of a hardcoded "16".
- Keep `CONCURRENCY_WORKERS = 4` and `CONCURRENCY_BATCH_SIZE = 32` as
  defaults so every existing invocation behaves identically.
- Keep the coupling that requests may not be fewer than workers**, and check
  `CONCURRENCY_REQUESTS_MAX` still bounds a 1,024-worker run sensibly; if it
  does not, justify and record the new bound rather than silently raising a
  suite-wide limit.
- Update `--concurrency-workers` help text to state the real range.

Acceptance evidence: a tooling test asserting the bound in both guards from
the constant (not a literal), that `1..=`default is unchanged, that the
refusal message names the bound, and that a value above it is refused before
any request is issued.

### Work package B — Pace a stream in the loopback fixture

Intent: give the harness a provider that behaves like a streaming upstream, so
an open-stream measurement measures the runtime rather than a completed body.

Required changes:

- A new latency profile whose semantics are: a time to first byte, then
  deltas spaced across a bounded target duration, then the terminal event —
  chosen so a stream is genuinely open while other streams start.
- A write path for that mode that does not pre-declare a final
  `content-length`; the existing `instant` and
  `mixed-0-10-50ms` responses must stay byte-identical for finite and
  sequential consumers.
- Per-request facts limited to integers: sequence, receive time, first-byte
  time, terminal time. No body, header, or path retention beyond the existing
  bounded buckets.
- Retention stays bounded by the existing capacity constants; the mode is
  opt-in and default-off.

Acceptance evidence: a tooling test proving a paced stream stays observable
across multiple deltas, that the finite path's bytes are unchanged, that the
retained facts are integers only, and that the bounded retention evicts.

### Work package C — Concurrent open-stream batch

Intent: measure N simultaneously open streams, which no current code path can
do.

Required changes:

- A concurrent batch that issues streaming requests (not the
  `False` at `:2698-2703`), keeps them open concurrently, and proves a
  client-side terminal marker per stream (the existing
  `terminal_marker`/`response.completed` evidence, `:159-174`).
- A new run key beside `concurrent_native_responses_finite`. Do not change
  that key's meaning or shape: an existing consumer predicated on it
  (`scripts/qualification_ordinary_server.py:318`) must be unaffected.
- Reported facts per cell: configured concurrency, started/completed/timed-out
  counts, the observed peak of simultaneously open streams, time-to-first-byte
  and total-duration summaries, the transport-ceiling status counts, and the
  fixture's own request counters.
- Completion must be decided by observable counts (the fixture's counted
  boundary plus client terminal markers), never by waiting a fixed interval.
- The run key, scale points, and outcomes travel in the report; the human
  envelope lives in documentation (§12).

Acceptance evidence: a tooling test against the local fixture path asserting a
cell reports the configured concurrency, that a deliberately unreachable scale
is recorded not-measured with a reason, that a missing terminal marker makes
the cell fail rather than pass, and that the finite run key is untouched.

### Work package D — Measure the scale matrix per profile (hardware-gated)

Intent: produce the evidence.

Required changes:

- Run the matrix at 64, 256, and 1,024 open streams (roadmap §5's points),
  plus the existing 1/2/4/8/16 anchors so the new points are comparable to the
  recorded envelope, with the paced provider and the same request volume per
  cell as the reference matrix.
- Repeat each condition the same way the reference matrix did (three
  repetitions per condition, fresh root per run) so a single bad run cannot
  become an envelope.
- Per profile: run under `local`, `public-invited`, and `public-paid`
  where the profile is reachable at that revision. A profile that still fails
  closed is recorded as not-measured with that reason, never as "same as
  local".
- Record the fixture-headroom control for every cell and refuse to report a
  cell whose control shows the fixture saturated.
- Record the response a stream receives beyond the transport ceiling.

Acceptance evidence: raw reports plus the control, the host and revision
metadata, and a summary whose every cell is either measured or explicitly
not-measured.

### Work package E — Document the per-profile envelope and the ceiling response

Intent: an operator can answer "what does this profile carry?" from the docs.

Required changes:

- An envelope section in operator documentation naming: the profile, the
  hardware, the runtime revision, the matrix, the observed plateau, the
  open-stream limit that was actually held, the latency shape, and the error
  shape at the ceiling.
- The ceiling response stated exactly as observed (status code and what the
  client sees), attributed to the transport limit at
  `rust/src/server/mod.rs:593-594`.
- An explicit statement that the envelope is a measurement on named hardware,
  not a guarantee, and that the recorded 16-stream envelope remains `local`'s
  current answer until this evidence supersedes it.

Acceptance evidence: the section exists, every number in it traces to a raw
report, and no number is a guarantee.

### Work package F — Closure and status

Intent: turn evidence into a closed milestone.

Required changes: the closure record at
`plans/closure/public-deployment/008-status.md`, the roadmap milestone row,
the registry row and blocked entry, each on explicit maintainer direction and
in one commit with the status change (plan skill, registry control surface).

Acceptance evidence: the closure record with the §15 contents.

## 8. Failure, cancellation, restart, contention semantics

- **Unreachable scale.** A host that cannot open the requested streams (ulimit,
  ephemeral ports, memory, thread limits) records the cell as not-measured with
  the specific reason. It never reports a partial cell as a result, and never
  interpolates toward the requested count.
- **Streams that never terminate.** Every cell carries an explicit deadline. A
  stream that outlives it is counted as timed out, keeps its client-side
  evidence, and the cell is reported with its timeout count rather than
  discarded. A cell whose timeout count is nonzero is not a pass.
- **Fixture saturation.** A cell whose headroom control shows the fixture
  serving at its own limit is reported as invalid evidence, not as a runtime
  envelope. This is the failure mode the thread-per-connection fixture makes
  plausible at 1,024 streams.
- **Ceiling reached.** Streams beyond `max_connections`/`max_in_flight_requests`
  are expected to be refused. The refusal is a measurement result: it is
  counted by status, and it is never retried into a success by the harness.
- **Server crash or restart mid-cell.** The cell is invalid; the runner stops
  rather than reporting the prefix. A restarted server inside one cell would
  mix two generations' behaviour.
- **Cancellation.** A client that abandons a stream must not leave the fixture
  thread or the connection open; the runner closes and joins before the next
  cell, and leftover threads/ports are a harness failure.
- **Contention.** Concurrent cells are not run in parallel: two cells sharing
  one host, one disk, or one fixture would contaminate both. Same-filesystem
  I/O load stays an explicit opt-in flag with its existing bounds.
- **Restart of the runner.** Re-running a cell replaces its artifact; it never
  appends to a previous cell's numbers.
- **Measurement vs. the diagnostic collector.** The
  `qualification-db-diagnostics` instrumentation is non-default and never
  shipped; using it does not make an instrumented run comparable to an
  uninstrumented one, so a cell states which mode produced it.

## 9. Compatibility and migration

- No migration, no schema change, no configuration key, no reload
  classification change.
- **Report compatibility.** `runtime-q008.v1` keeps its meaning for
  non-benchmark reports. `runtime-q008.v2` keeps its meaning for benchmark
  reports, and the finite run key keeps its name and fields because
  `scripts/qualification_ordinary_server.py:288,544` asserts
  `runtime-q008.v2` and `:318,540` reads
  `concurrent_native_responses_finite`. New streaming-scale facts are
  additive. A schema bump is justified only if an existing field's *meaning*
  must change, and then the ordinary-server consumer must be updated in the
  same change with its own test — the precedent from plan 236 finding C is
  that consumers of the ordinary report are not forced onto a new schema for
  new facts.
- **CLI compatibility.** Every existing invocation keeps working with the same
  defaults and the same output; the ceiling only becomes higher. An invocation
  that relied on the old refusal message is a test, not an operator contract,
  and that test is updated with its bound.
- **Matrix compatibility.** `on-prem-ordinary-server-matrix.v1`'s cells
  (`1,2,4,8,16`) stay valid. Extending
  `scripts/qualification_ordinary_server.py` to larger cells is a new
  condition set, not a redefinition of the existing one; an existing summary
  must remain reproducible from its raw reports.
- **Legacy-path removal criteria.** None: nothing is removed. The 16-stream
  envelope remains recorded history even after a larger one exists, because a
  reader comparing hardware needs both.

## 10. Required tests

- `tests/tooling/test_qualification_sbc.py` — the worker-ceiling bound and its
  refusal message from the constant; defaults unchanged; a paced stream's
  multi-delta observability; the finite path's bytes unchanged; retained facts
  integer-only and bounded; the concurrent streaming cell's configured
  concurrency, completion and timeout counts; a missing terminal marker failing
  the cell; an unreachable scale recorded not-measured with a reason; the
  finite run key's shape unchanged.
- `tests/tooling/test_qualification_ordinary_server.py` — the finite
  `runtime-q008.v2` predicate and the
  `concurrent_native_responses_finite` read still hold after the change; an
  extended cell set composes or is explicitly refused.
- `tests/tooling/test_qualification_stability.py` and
  `test_qualification_portability.py` — the runner still imports and stays
  portability-clean with no new dependency.
- `tests/tooling/test_artifact_hygiene.py` — run output stays out of tracked
  paths.
- Repository Rust tests: expected to need no new target, since no
  `rust/src` behavior changes. If a Rust test does change, that signals a
  runtime change slipped in (§14).
- All Rust suites stay serial (`--test-threads=1`); all Python tooling runs
  through `uv run`.

Hardware-gated evidence (not a unit test, and not runnable in CI): the §7-D
matrix on representative hardware, Linux, with the release binary.

## 11. Required verification commands

```bash
cargo fmt --manifest-path rust/Cargo.toml --all -- --check
cargo clippy --manifest-path rust/Cargo.toml --workspace --all-targets -- -D warnings
cargo check --manifest-path rust/Cargo.toml --workspace --all-targets --no-default-features
cargo clippy --manifest-path rust/Cargo.toml --workspace --all-targets --no-default-features -- -D warnings
cargo test --manifest-path rust/Cargo.toml --workspace --all-targets -- --test-threads=1
cargo deny --manifest-path rust/Cargo.toml check
cargo build --manifest-path rust/Cargo.toml --locked --release
uv sync --locked
uv run ruff format --check scripts/ tests/tooling/
uv run ruff check scripts/ tests/tooling/
uv run pyright scripts/
uv run pytest tests/tooling/ -q --tb=short --maxfail=1
uv run python scripts/validate_release_docs.py
```

The Rust commands are included because the shared gates must stay green, not
because this milestone changes `rust/src`. If a dependency or manifest
change is proposed, the locked release build and `cargo deny` above are
mandatory and the change belongs in its own justification.

Hardware-gated, on the measurement host only (never in CI, never on a
workstation presented as evidence):

```bash
uv run python scripts/qualification_sbc.py \
    --binary rust/target/release/eggpool \
    --config-fixture tests/tooling/fixtures/qualification/sbc-benchmark.toml \
    --benchmark-samples <n> --concurrency-workers <64|256|1024> \
    --concurrency-requests <n> --benchmark-principals <n> \
    --output artifacts/qualification/public-deployment/008-<profile>-c<workers>-run-<r>.json
```

The exact flag set is re-derived from `--help` at implementation time; the
points, repetitions, and per-cell request volume come from §7-D, not from this
snippet.

## 12. Documentation updates

- `docs/deployment.md` — the per-profile envelope beside the existing sizing
  section (`:809-824`), what was measured and on what, the ceiling response,
  and the explicit "measurement, not guarantee" statement.
- `docs/raspberry-pi.md` — only if a Pi-class run is part of the evidence;
  do not copy workstation numbers into the Pi envelope.
- `plans/subsystems/public-deployment-roadmap.md` — the milestone-8 row and,
  in the closure commit only, the status table.
- `plans/registry.md` — the public-deployment row, the ready table entry, and
  the blocked-work entry, in the closure commit and on direction (§7-F).
- `plans/closure/public-deployment/008-status.md` — the closure record.
- `CHANGELOG.md` — only if anything operator-visible changes. A harness and
  documentation milestone usually changes nothing an operator runs.
- `architecture/` — no change is expected, because no runtime ownership
  changes. If a runtime fact does change, the owning deep dive changes with it
  and that is a §14 stop condition first.

## 13. Acceptance criteria

- The harness can run a concurrent **streaming** cell at a configured worker
  count of 64, 256, or 1,024, and refuses a count above its stated bound with
  a message naming that bound.
- A cell reports: configured concurrency, started/completed/timed-out counts,
  observed peak simultaneously open streams, time-to-first-byte and
  total-duration summaries, transport-ceiling status counts, and the
  fixture-headroom control.
- A stream that lacks its client terminal evidence fails the cell; it is never
  counted as completed.
- A scale the host cannot reach is reported not-measured with a specific
  reason, and no cell is interpolated, averaged across hardware, or presented
  as a guarantee.
- Every finite Q008 report an existing consumer reads keeps its schema, its
  run key, and its field meanings; the ordinary-server matrix still validates.
- Each reachable profile — `local`, `public-invited`, `public-paid` — has a documented
  envelope naming hardware, runtime revision, matrix, held open-stream count,
  latency shape, and ceiling behaviour, or is recorded not-measured with the
  reason it was unreachable.
- The response at and beyond the transport ceiling is documented as observed,
  and no limiter, queue, or overflow policy is introduced.
- No request-path behaviour changes: same queries, same writes, same branches
  for `local`, and no new outbound call.
- No report, manifest, summary, log, or closure record contains a prompt, body,
  header, token, endpoint, or credential.
- `artifacts/` remain untracked, and the full gate set of §11 is green.

## 14. Stop conditions

Stop and report rather than improvise when:

- Representative hardware is unavailable when §7-D starts. Work packages A–C
  and E may land; §13's envelope criteria cannot, and the milestone stays
  `blocked`.
- A bound the roadmap wants can only be met by changing the single SQLite gate,
  the streaming mpsc bridge, the `current_thread` runtime, the routing
  selection lock, or `max_connections`/`max_in_flight_requests`. Each is
  a separate decision under ADR-0013 decision 7, taken with the measurements in
  hand and re-qualified afterwards.
- The evidence suggests a concurrency cap, a queue, or an overflow policy.
  That is routing-policy-capacity M003; hand the evidence over instead of
  building it here.
- A new report fact cannot be added without changing an existing field's
  meaning or breaking the ordinary-server consumer. Coordinate the consumer
  change in the same commit; do not silently bump the schema under it.
- A runtime-side observable is needed to record the envelope. That is a
  runtime change and needs its own scope.
- The fixture cannot be shown not to be the bottleneck at a scale point. The
  cell is not evidence until it can.
- The measurement host differs from the one the reference envelope was taken
  on and no comparable control exists. Do not publish an envelope that cannot
  be compared to the recorded one.
- A tooling change would need a new dependency, a service, or network access.
- Any measurement contradicts a canonical invariant, or the observed behaviour
  at the ceiling includes a silent success that was not measured.
- Scope expands into M006/M007 closure, registration, billing, or any other
  subsystem.

## 15. Closure evidence required

- The implementation commit(s), and confirmation that no migration and no
  `rust/src` behavior change were part of them.
- A requirement-to-evidence matrix for §13, each row naming a test, a command
  output, or a raw report.
- The full §11 gate output, labelled local or CI, with the note that the Rust
  gates are shared gates rather than change-specific ones.
- The hardware record: CPU model and logical count, memory, storage class and
  filesystem, OS and kernel, runtime revision and binary digest, and the exact
  fixture and flags per cell.
- The raw reports, the manifest, and the summary; three repetitions per
  condition; every cell either measured or not-measured with a reason.
- The fixture-headroom control per cell and the statement that each reported
  cell was not fixture-bound.
- The ceiling evidence: the observed status and client-visible behaviour at
  `max_connections`/`max_in_flight_requests`, recorded as a
  measurement result.
- The per-profile envelope table, and an explicit "not claimed" list: no
  guarantee, no multi-node figure, no extrapolation, and no profile measured
  by proxy from another.
- Security evidence: a search showing no prompt, body, header, token, or
  endpoint in any artifact, and confirmation that `artifacts/` are
  untracked.
- Docs evidence: every §12 document updated, with
  `validate_release_docs.py` and the census guards green.

## 16. Handoff notes

- **The numbers in this plan are the roadmap's, not measurements.** 64/256/1024
  is the roadmap's target set (`public-deployment-roadmap.md:243-248`);
  16 streams / 341 req/s is the previously recorded envelope
  (`:187-192`). Re-derive the fixtures, flags, and per-cell volume from
  the tree at implementation time; do not force a figure from this document.
- **Why this is `blocked` and not `ready`.** The hard dependency is met and
  the plan is complete, but the operational dependency is the milestone's own
  subject matter. Registering it `ready` would contradict
  `plans/registry.md:424`, and the plan skill requires a plan's status to
  match the registry it is registered in. The work packages that do not need
  hardware are explicitly listed in §2 so the split is not mistaken for
  inactivity.
- **This workstation is macOS.** `docs/deployment.md:818-824` records that the
  ordinary-server driver refuses non-Linux hosts. Do not "just try it here" and
  present the output; validate harness changes through
  `pytest tests/tooling/` and defer the matrix.
- **`ruff` covers `scripts/` and `tests/tooling/`; `pyright` strict covers
  `scripts/`.** The runner is type-checked strictly, so new dynamic JSON access
  needs narrowing rather than `cast` sprinkled at the call site.
- **Serial Rust tests.** `--test-threads=1`, always. New waits synchronise on
  an observable fixture boundary with a bounded timeout, never on a sleep.
- **The fixture is thread-per-connection.** At 1,024 open streams that is 1,024
  threads. Treat "the fixture is not the bottleneck" as a claim requiring the
  control from §7-D, and prefer a serving strategy that degrades gracefully if
  the control cannot clear the cell.
- **Q008 is the qualification contract, not this milestone.** Do not rename the
  report schema to align with M008, and do not read `runtime-q008.v3` as
  "milestone 8".
- **Billing and registration are already implemented on this branch.** A
  `public-paid` measurement needs a tariff path and an attested account, and a
  `public-invited`/`public-paid` run needs the profile to start; re-read
  `plans/implementation/public-deployment/006-*` and `007-*` rather than
  assuming a profile still fails closed. The M006/M007 closure records are
  still pending at this baseline, so the profile-by-profile reachability of
  §7-D is confirmed at implementation time.
- **Landed at this baseline.** The M006 and M007 closure records, their status
  promotions, and the registry corrections (including the stale sentence that
  both operator-public profiles still fail closed with `Unimplemented`) landed
  in the same commit that registers this plan. §7-D's reachability check
  therefore starts from a tree where both operator-public profiles resolve
  when their own prerequisites hold.
- **The M006 and M007 evidence in the baseline.** That commit carries the
  `architecture/deep-dive-database.md` migration-chain correction (v1–v74 with
  migrations 69–74 described) and `rust/tests/smtp_delivery.rs`, the loopback
  SMTP conversation test. Both are M006/M007 evidence, not M008 work.
- **`artifacts/` stay untracked.** Four research directories are present in
  this worktree; measurement output lands under `artifacts/qualification/` and
  is committed nowhere.
- **Run the tooling suite alone.** `tests/tooling/test_installer.py` spends about
  131 s of its 180 s budget, so it fails with a timeout when a `cargo` build runs
  beside it. Re-run it in isolation before treating that timeout as a
  regression.
