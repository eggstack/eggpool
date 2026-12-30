# Public Production Milestone 19 — Functional public-scale qualification on local PostgreSQL and SQLite

Status: implemented

Repository baseline: `d61f67aed6958c85000dbabf0c2b41be1279fa72` (branch `feat/auto-20261217-281a7a49`), schema head v90 SQLite and v91 PostgreSQL. Implemented in the working tree against this baseline with no schema, migration, or production runtime change.

Source roadmap:

- `plans/subsystems/public-production-roadmap.md#milestone-19--functional-public-scale-qualification-on-local-postgresql-and-sqlite`
- `plans/subsystems/public-production-roadmap.md#5-target-architecture`

Long-term requirements:

- `plans/000-long-term-specification.md#2-end-state-invariants-normative` — invariants 4 (storage topology; PostgreSQL only when explicitly configured), 13 (operator-public exposure and fail-closed gates), and 14 (settlement evidence).
- `plans/000-long-term-specification.md#5-performance-posture` — capacity and latency claims remain evidence-gated; no unmeasured guarantee.
- `plans/000-long-term-specification.md#6-non-goals` — no hosted multi-tenant control plane, no second routing/coordinator stack, no automatic runtime change.

Applicable ADRs:

- Accepted: `plans/adrs/ADR-0042-shared-persistence-contract-with-interchangeable-backends.md` — implemented by `public-production` M006.
- Accepted: `plans/adrs/ADR-0043-multi-instance-public-serving-over-shared-postgresql.md` — implemented by `public-production` M007.
- Accepted: `plans/adrs/ADR-0039-public-serving-concurrency-is-a-capacity-fact.md` — capacity facts and the evidence gate.
- Accepted: `plans/adrs/ADR-0040-public-serving-concurrency-supports-no-change.md` — no runtime or ceiling change on the measured evidence.
- Accepted: `plans/adrs/ADR-0038-the-storage-read-isolation-promise.md` — SQLite local topology unchanged.

Primary class: infrastructure

## 1. Objective

Own the local, non-shipping functional qualification split from `public-production` M009. Extend `scripts/qualification_public_scale.py --functional-only` so it renders every node's configuration into private temporary paths with unique loopback ports, validates each node through the shipped config parser, runs a SQLite-single HTTP health smoke, and — only when `EGGPOOL_QUALIFICATION_DATABASE_URL` supplies a disposable local PostgreSQL database — starts the released binary for single-node PostgreSQL or a two-node multi-mode PostgreSQL deployment, observes its HTTP health boundary, records bounded functional facts, and reaps every child. Produce sanitized, explicitly labelled `functional_only` reports under `artifacts/qualification/public-production-m019/`.

This milestone makes no capacity, latency, throughput, failover, reconciliation, or serving-envelope claim and does not close the `public-production` M009 representative-hardware qualification or the `public-production` M008 condition. It changes no production runtime, schema, migration, configuration leaf, protocol, or transport ceiling.

## 2. Why this milestone is ready

`public-production` M006, M007, and M018 are closed, supplying the PostgreSQL backend, multi-instance cluster mode, and shared lease-backed capacity path the functional smoke starts against; no production feature is added here. The non-shipping runner, fixtures, matrix, sanitizer, and child supervisor already existed from the M009 harness split, so the remaining work is bounded to functional-only orchestration, tests, evidence, and documentation. Hard dependencies: none. Interface: consumes the shipped M006/M007 backend and cluster configuration and fixtures read-only. Operational: a disposable local PostgreSQL service for the PostgreSQL smoke (local PostgreSQL 17.12 was used for evidence). `public-production` M008 remains conditionally closed and `public-production` M009 remains blocked on representative Linux hardware and a real PostgreSQL service; those conditions are recorded and not claimed here.

## 3. Current implementation evidence

- `scripts/qualification_public_scale.py` keeps the existing 51-cell public-scale matrix and fixtures under `tests/tooling/fixtures/qualification/public-scale-*.toml`; every cell remains `blocked` on representative Linux hardware in matrix mode and `not_run` in `--functional-only` reports.
- `FUNCTIONAL_DATABASE_URL_ENV` is `EGGPOOL_QUALIFICATION_DATABASE_URL` (`scripts/qualification_public_scale.py:66`); the parent environment supplies it only to PostgreSQL functional smokes, the value is never serialized into a report, and the report records only `database_target_supplied`.
- `_functional_node_configs` (`scripts/qualification_public_scale.py:915`) renders each node's fixture with unique reserved loopback listener and provider ports and a private temporary database path for SQLite; `_functional_smoke_environment` (`scripts/qualification_public_scale.py:939`) provides the supplied database URL or synthetic parser-only placeholder for PostgreSQL and per-node `EGGPOOL_RUNTIME_DIR`/`EGGPOOL_PID_FILE` directories (`r0`, `r1`) kept short for macOS Unix-socket path limits.
- `run_functional_smoke` (`scripts/qualification_public_scale.py:964`) validates every node config through `_check_config`; when a PostgreSQL topology has no supplied database URL it stops after parser validation with `postgresql_runtime_not_attempted_for_database_safety` and `status: blocked`. With a supplied URL it starts the nodes sequentially, waits on each node's bounded health boundary, records `nodes_started`, `nodes_healthy`, `node_health_statuses`, `http_health_status`, `health_probe_count`, `database_connection_tested`, and `child_reaped`, stops every child, and sets `postgresql_functional_health_smoke_completed` on full health.
- `main` (`scripts/qualification_public_scale.py:1156`) reads `EGGPOOL_QUALIFICATION_DATABASE_URL`, treats an empty value as absent, and passes it only for PostgreSQL topologies.
- `tests/tooling/test_qualification_public_scale.py` has 23 tests, including the PostgreSQL-only supplied URL passthrough (`:251`), multi-node unique loopback config rendering (`:270`), parser-only stop without a database URL (`:291`), and a sanitizer-retention regression proving the boolean `database_target_supplied` field survives report sanitization.
- Three retained reports under `artifacts/qualification/public-production-m019/` record `evidence_class: functional_only`, `qualification_evidence: false`, `status: pass`, 51 matrix cells `not_run` with `functional_only_is_not_qualification`, and no DSN or credential: SQLite single (`nodes_started: 1`, `nodes_healthy: 1`, health 200), PostgreSQL single (`nodes_started: 1`, `nodes_healthy: 1`, health 200, `database_connection_tested: true`), and PostgreSQL multi (`nodes_started: 2`, `nodes_healthy: 2`, `node_health_statuses: [200, 200]`, `database_connection_tested: true`), each with `child_reaped: true`.
- The released binary at `rust/target/release/eggpool` is 64,938,320 bytes with SHA-256 `8cf4c7f248ac606288af961aff9ea14da9f7657b03f67b9643a928d0ffaf1b52`; reports record host Darwin 25.6.0 arm64, 14 CPUs, `representative_linux_hardware_available: false`, repository commit `d61f67ae`, and `working_tree_dirty: true`. Reports record `postgresql.service_version: not_measured`; the local disposable service used for the smoke was Homebrew PostgreSQL 17.12.

## 4. Invariants that must not regress

- No shipped runtime flavour, transport ceiling, provider fan-in, admission default, rate default, request-path behavior, schema, migration, configuration leaf, or protocol changes in this milestone.
- `scripts/qualification_sbc.py` remains the sole physical-SBC runner and is unchanged; it keeps its Linux/aarch64 and device-tree refusal. `scripts/qualification_public_scale.py` remains non-shipping and non-CI.
- Functional-only evidence is always labelled `evidence_class: functional_only` and `qualification_evidence: false`; it never claims capacity, latency, throughput, failover, reconciliation, or a serving envelope, and its matrix cells stay `not_run` with `functional_only_is_not_qualification`.
- A PostgreSQL functional smoke starts only when `EGGPOOL_QUALIFICATION_DATABASE_URL` supplies a disposable local database; absent or blank, it stops after parser validation as blocked. Never write the database URL, its credentials, or any secret into a report, document, or log.
- No external provider credentials, real upstream accounts, or remote hosts are used; fixtures stay loopback-only and credentials are synthetic named environment placeholders.
- The runner never falls back to SQLite for PostgreSQL or multi mode; `[cluster].mode = "multi"` remains refused without PostgreSQL, an operator-public profile, and the compiled feature.
- Every started child is stopped and reaped; per-node runtime paths stay short enough for macOS Unix-socket limits and every node uses unique listener/provider ports and a private temporary directory.
- Artifacts stay sanitized and bounded through the existing report sanitizer and validation before publication; no secret, DSN, prompt, body, raw endpoint, raw address, upstream account identifier, or provider payload is stored.
- Reports stay reproducible from the recorded commit, binary SHA-256, fixture SHA-256, host facts, and command; functional-only smoke timings are bounded waits, not capacity measurements.
- `public-production` M009 remains blocked on its representative-hardware serving-envelope condition; `public-production` M008 remains conditionally closed and is not closed by this milestone.
- Historical closure records and retained M009 evidence reports remain unchanged; the split is recorded by new M019 records and a split note.

## 5. Scope

### In scope

- Multi-node config rendering and per-node environment for `--functional-only`.
- Supplied local disposable PostgreSQL URL handling only for PostgreSQL topologies.
- Bounded sequential node startup, health observation, status fields, and child reaping for SQLite single, PostgreSQL single, and two-node PostgreSQL multi.
- Tooling tests for the new behaviour and sanitizer/report behaviour.
- Three functional-only evidence reports and evidence index under `artifacts/qualification/public-production-m019/`.
- Planning split: M019 plan/closure, narrowed M009 plan, roadmap, registry, deployment docs, and closure citation registration.

### Explicitly out of scope

- Load, capacity, latency, throughput, failover, lease, reconciliation, or settlement audits; those remain `public-production` M009 and require representative Linux hardware and a real PostgreSQL service.
- Closing `public-production` M008's Linux paced-stream condition.
- Production runtime, schema, migration, checksum, configuration, protocol, route, status, header, dependency, or ceiling changes.
- Changing `scripts/qualification_sbc.py`, qualification fixtures, the 51-cell matrix vocabulary, or the report schema version.
- Hosted CI execution or representative hardware claims.

## 6. Required production changes

No production code, schema, migration, manifest, checksum, configuration leaf, or protocol changes.

Tooling changes only:

- `scripts/qualification_public_scale.py`: add `FUNCTIONAL_DATABASE_URL_ENV`; add `_functional_node_configs`; extend `_functional_smoke_environment` with optional `database_url` and per-node `runtime_index`; extend `run_functional_smoke` with multi-node startup/health/reaping and PostgreSQL supplied-URL behaviour; read the environment variable in `main`; update `--functional-only` help. Keep `build_report`, `validate_report`, and `_sanitize_report` unchanged except that the additive functional fields (`database_target_supplied`, `nodes_healthy`, `node_health_statuses`) flow through the existing sanitizer/schema.
- `tests/tooling/test_qualification_public_scale.py`: three new tests for supplied URL scoping, multi-node unique loopback config rendering, and parser-only stop without URL.
- Artifacts: three functional-only reports plus `README.md` under `artifacts/qualification/public-production-m019/`.
- Docs/plans: `docs/deployment.md`, M009 and M019 plans, M019 closure, roadmap, registry, M009 artifact split note, citation guard, and the `.gitignore` negation that makes the M019 evidence directory trackable like the M009 directory.

## 7. Ordered work packages

### Work package A — Per-node functional config and environment

Intent: make `--functional-only` validate and prepare every node, not only node 0.

Required changes: `_functional_node_configs` renders one config per node with distinct loopback ports and private database path; `_functional_smoke_environment` supplies the supplied URL only for PostgreSQL and per-node short runtime dirs/pid file; `main` reads `EGGPOOL_QUALIFICATION_DATABASE_URL` and treats blank as absent.

Acceptance evidence: tests `test_functional_smoke_environment_uses_supplied_database_url_only_for_postgres`, `test_functional_multi_node_configs_render_unique_loopback_ports`, and `test_postgres_functional_smoke_without_database_url_stops_after_parser`; ruff and pyright clean.

### Work package B — Bounded startup, health, and reaping

Intent: run single/two-node functional startup when safe and report truthful bounded facts.

Required changes: sequential spawn per node, wait bounded health, record node counts/status list, set `database_connection_tested` only after all nodes are healthy, stop/reap all children on every path, and use status categories for health failure and an unreaped child.

Acceptance evidence: focused tests plus real SQLite single, PostgreSQL single, and PostgreSQL multi reports with `status: pass`, health statuses, and `child_reaped: true`; no orphan child.

### Work package C — Sanitized functional evidence

Intent: retain reproducible, explicitly non-qualification evidence.

Required changes: generate three reports with the released binary against fresh disposable local PostgreSQL databases; verify no DSN/credential/secret in artifacts; write the M019 evidence index including host, binary/fixture hashes, sanitized commands, results, boundary, and reproduction limits.

Acceptance evidence: three JSON reports plus the README; sanitizer and grep checks clean; reports record `qualification_evidence: false` and 51 `not_run` cells.

### Work package D — Planning split and docs

Intent: separate the M009 envelope from the M019 functional-only closure without rewriting history.

Required changes: create the M019 plan and closure, narrow the M009 plan, update roadmap/registry, the deployment doc boundary, the M009 artifact split note, and the citation guard entry.

Acceptance evidence: planning guards pass; M009 remains blocked; M019 closed; closure record has 12 sections, one `Status:` line, and clean result/severity vocabularies.

### Work package E — Verification

Intent: verify changed tooling and docs without production changes.

Required changes: run ruff format/check, pyright, focused tests, the full tooling suite, release-doc validation, and `git diff --check`; record actual results.

Acceptance evidence: the commands in Section 11 pass; no claim of an unrun Rust suite.

## 8. Failure, cancellation, restart, contention semantics

- **Parser refusal:** if any node config fails the shipped parser, the smoke returns `fixture_parser_status: fail` with `shipped_config_parser_rejected_fixture` and starts nothing.
- **Missing database URL:** PostgreSQL functional-only stays parser-only, records `database_target_supplied: false`, `status: blocked` with `postgresql_runtime_not_attempted_for_database_safety`; no connection is attempted.
- **Startup or health failure:** the runner stops and reaps every started child, records `nodes_started`/`nodes_healthy`/statuses observed, sets a bounded failure category, and never reports pass. A partially started set is not reported as healthy.
- **Child interruption/timeout:** `ChildSupervisor` stops and escalates to reap each child; an unreaped child sets `status: fail`, `child_reaped: false`, category `child_process_not_reaped`.
- **Shared database safety:** PostgreSQL evidence uses a fresh disposable database per run supplied only by environment; the runner writes no DSN and does not reuse an operator database. If the URL is missing or blank, it refuses runtime.
- **Contention/concurrency:** functional smoke runs nodes sequentially with bounded waits and is not a load test; it makes no capacity or contention measurement and does not retry indefinitely.
- **Sanitization failure:** report validation/sanitization refusal prevents publication; the run stops without writing an unsanitized artifact.
- **Restart/rerun:** each run uses a fresh private temporary directory and random loopback ports; reruns do not depend on prior state and the disposable database is dropped after evidence collection.

## 9. Compatibility and migration

- No production schema migration, baseline, checksum, manifest, configuration leaf, protocol, status code, route, dependency, or default changes.
- Fixtures and the `qualification-public-scale.v1` report schema keep their existing fields; the functional `functional_only` object adds `database_target_supplied`, `nodes_healthy`, and `node_health_statuses`, and the runner still validates/sanitizes before writing.
- Existing M009 retained reports remain unchanged; a split note points to the M019 evidence index and current runner boundary. `public-production` M009 stays blocked and its matrix rules remain unchanged.
- Rollback removes the M019 tooling/tests/artifacts/docs/planning changes and leaves production untouched. The runner stays non-shipping/non-CI and not a runtime dependency.

## 10. Required tests

- `tests/tooling/test_qualification_public_scale.py`: all 23 tests pass, including supplied URL scoping, unique multi-node loopback configs, parser-only stop without a URL, report retention through the sanitizer, report schema, sanitizer bounds, invalid-report refusal, child reaping, and help.
- Full tooling suite `uv run pytest tests/tooling/ -q --tb=short --maxfail=1`, including planning guards: plan status consistency, milestone identifiers, and closure-record citations with M019 added.
- `uv run ruff format --check scripts/ tests/tooling/`, `uv run ruff check scripts/ tests/tooling/`, and `uv run pyright scripts/`.
- `uv run python scripts/validate_release_docs.py`; `git diff --check`.
- Functional evidence: three real runs of `--functional-only` against the release binary (SQLite single; PostgreSQL single and PostgreSQL multi with fresh disposable local PostgreSQL databases) and a sanitization grep.
- No Rust test rerun is required by this change set because no Rust file changes; the M018 baseline at `d61f67ae` had the full Rust gates passing. Do not claim a fresh Rust run that was not executed.

## 11. Required verification commands

```bash
cargo build --manifest-path rust/Cargo.toml --locked --release
uv run ruff format --check scripts/ tests/tooling/
uv run ruff check scripts/ tests/tooling/
uv run pyright scripts/
uv run pytest tests/tooling/test_qualification_public_scale.py -q --tb=short --maxfail=1
uv run pytest tests/tooling/ -q --tb=short --maxfail=1
uv run python scripts/validate_release_docs.py
git diff --check
```

Plus the three functional-only invocations with fresh disposable local PostgreSQL databases supplied only through `EGGPOOL_QUALIFICATION_DATABASE_URL`; exact commands and results are recorded in the M019 evidence index. Do not paste the DSN value into the index or closure record.

## 12. Documentation updates

- `plans/implementation/public-production/019-functional-public-scale-qualification-on-local-postgresql.md` — this plan.
- `plans/implementation/public-production/009-public-scale-qualification-on-postgresql-and-multi-instance.md` — narrowed to representative-hardware serving-envelope qualification, remains blocked, records the split.
- `plans/closure/public-production/019-status.md` — closure record.
- `plans/subsystems/public-production-roadmap.md` — M009 narrowed, M019 body/dependency/risk/status row/closure note.
- `plans/registry.md` — active, implemented, and blocked rows.
- `docs/deployment.md` — public-scale qualification boundary split and evidence links.
- `artifacts/qualification/public-production-m019/README.md` — evidence index.
- `artifacts/qualification/public-production-m009/README.md` — append split note without rewriting reports.
- `tests/tooling/test_closure_record_citations.py` — add the M019 closure record.

## 13. Acceptance criteria

- `--functional-only` validates every rendered node config; SQLite single health smoke and, with a supplied disposable local PostgreSQL URL, PostgreSQL single and two-node multi health smokes pass with bounded observations and every child reaped.
- Without `EGGPOOL_QUALIFICATION_DATABASE_URL`, PostgreSQL functional-only remains parser-only and blocked; the DSN is never written to any artifact, report, doc, or log.
- All retained M019 reports carry `evidence_class: functional_only`, `qualification_evidence: false`, `status: pass`, and 51 matrix cells `not_run`/`functional_only_is_not_qualification`; no capacity, latency, throughput, failover, reconciliation, or serving-envelope claim is made.
- No production runtime/schema/migration/config/protocol/ceiling change and `scripts/qualification_sbc.py` unchanged; all tooling/documentation/planning gates pass; M009 stays blocked and M008 remains conditionally closed.
- M019 plan `implemented`, closure `closed`, roadmap M019 row `closed`, registry updated, and the closure record passes the citation guard.

## 14. Stop conditions

Stop and report rather than improvise when:

- a functional smoke would require load, capacity, convergence, or settlement correctness assertions;
- the local PostgreSQL URL is absent, non-disposable, or would require credentials or a remote host;
- a smoke requires a production runtime, schema, migration, configuration, protocol, or ceiling change;
- artifacts would contain a DSN, credential, secret, prompt, body, raw endpoint, or raw address;
- a child cannot be reaped or the runner would leave orphan processes or databases;
- the split would rewrite historical closure records or M009 retained reports;
- a result would be described as capacity/qualification evidence or would close M008/M009.

## 15. Closure evidence required

- Three sanitized functional-only reports and the evidence index with host, binary/fixture hashes, exact sanitized commands/results, PostgreSQL version note, and boundary.
- Focused and full tooling test results, ruff/pyright/release-doc/git diff results, release binary build/hash, and sanitization grep.
- Closure record with 12 sections, requirement matrix, invariant/security/migration/failure review, unresolved findings (none critical/high/medium), roadmap disposition, and registry updates.
- Planning guard results and updated citation guard; narrowed M009 plan still blocked; M008 condition recorded.

## 16. Handoff notes

- This milestone is the locally closable functional split only. Do not turn a `functional_only` report into a capacity or serving-envelope claim.
- `public-production` M009 remains blocked on `public-production` M008 full closure, representative Linux hardware, and a real PostgreSQL service; its envelope runs must still be done on representative hardware.
- Supply `EGGPOOL_QUALIFICATION_DATABASE_URL` only in the parent environment for a disposable local database; never write its value into artifacts, plans, docs, or logs. Create and drop the disposable database with local tooling per run.
- Keep short per-node runtime directories (`r0`, `r1`); longer paths trigger macOS control-socket length failures. Use fresh private temporary directories and random loopback ports.
- Do not modify `scripts/qualification_sbc.py` or the physical-SBC refusal, and do not add a qualification-only server path or SQLite fallback.
- Historical closure records and M009 reports stay immutable; M018's recorded roadmap line citations may shift when the M019 section is inserted, but those records are not rewritten.
