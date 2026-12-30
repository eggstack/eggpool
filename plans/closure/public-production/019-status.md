# Public Production Milestone 019 — Closure Status

Status: closed

Source implementation plan:

- `plans/implementation/public-production/019-functional-public-scale-qualification-on-local-postgresql.md`

Source subsystem roadmap:

- `plans/subsystems/public-production-roadmap.md#milestone-19--functional-public-scale-qualification-on-local-postgresql-and-sqlite`

Repository baseline reviewed: `d61f67aed6958c85000dbabf0c2b41be1279fa72` (branch `feat/auto-20261217-281a7a49`), schema head v90 SQLite and v91 PostgreSQL; no schema or migration changed.

Implementation commits or pull requests:

- Working-tree change set against `d61f67aed6958c85000dbabf0c2b41be1279fa72` — M019 runner and tooling tests, three functional-only reports and evidence index, documentation, planning split updates, and this closure record land together; no separate implementation commit or pull request precedes this record.

## 1. Executive finding

Milestone 019 is closed as the local functional-only qualification split from `public-production` M009. The non-shipping `scripts/qualification_public_scale.py --functional-only` path renders every node config with unique loopback ports, validates all configs through the shipped parser, runs the SQLite single health smoke, and runs PostgreSQL single or two-node multi startup health only when `EGGPOOL_QUALIFICATION_DATABASE_URL` supplies a disposable local PostgreSQL database; without that URL PostgreSQL stops after parser validation as blocked. Three retained reports (`sqlite-functional.json`, `postgres-single-functional.json`, `postgres-multi-functional.json`) record status `pass`, healthy nodes, `database_connection_tested: true`, `child_reaped: true`, `evidence_class: functional_only`, `qualification_evidence: false`, and 51 matrix cells `not_run` with `functional_only_is_not_qualification`. They make no capacity, latency, throughput, failover, reconciliation, or serving-envelope claim. No production runtime, schema, migration, configuration leaf, protocol, route, status, dependency, or ceiling change landed, and `scripts/qualification_sbc.py` is unchanged. `public-production` M009 is narrowed to the representative-hardware serving-envelope qualification and remains blocked on `public-production` M008 full closure, representative Linux hardware, and a real PostgreSQL service; M008 remains conditionally closed.

## 2. Requirement-to-evidence matrix

| Requirement | Evidence | Result | Notes |
|---|---|---|---|
| `--functional-only` renders per-node configs with unique loopback ports and per-node environments and validates every node through the shipped parser | `scripts/qualification_public_scale.py:915`, `scripts/qualification_public_scale.py:939`, `tests/tooling/test_qualification_public_scale.py:270` | pass | Multi-node test asserts two distinct listener ports and matching loopback base URLs; SQLite single, PostgreSQL single, and PostgreSQL multi reports all record `fixture_parser_status: pass`. |
| PostgreSQL functional smoke uses `EGGPOOL_QUALIFICATION_DATABASE_URL` only for PostgreSQL topologies and never records the DSN | `scripts/qualification_public_scale.py:66`, `scripts/qualification_public_scale.py:981`, `scripts/qualification_public_scale.py:1159`, `scripts/qualification_public_scale.py:1177`, `tests/tooling/test_qualification_public_scale.py:251` | pass | The environment test shows SQLite omits the variable while PostgreSQL receives the supplied URL; reports retain only the boolean `database_target_supplied`, and the sanitization scan found no DSN scheme, password, API key, token, or credential value. |
| Without a supplied database URL, PostgreSQL functional-only stops after parser validation and remains blocked | `scripts/qualification_public_scale.py:1033`, `tests/tooling/test_qualification_public_scale.py:291` | pass | The test asserts `database_target_supplied: false`, `runtime_started: false`, `nodes_started: 0`, status `blocked`, and category `postgresql_runtime_not_attempted_for_database_safety`. |
| With a supplied disposable local PostgreSQL database, single-node and two-node startup health pass with bounded probes and every child reaped | `scripts/qualification_public_scale.py:964`, `scripts/qualification_public_scale.py:1068`, `plans/implementation/public-production/019-functional-public-scale-qualification-on-local-postgresql.md` | pass | PostgreSQL single: 1/1 healthy, `node_health_statuses: [200]`, 6,914 probes; PostgreSQL multi: 2/2 healthy, `[200, 200]`, 3,444 probes; both `database_connection_tested: true` and `child_reaped: true`, using local disposable PostgreSQL 17.12. |
| Reports are labelled `functional_only`, set `qualification_evidence: false`, leave all 51 matrix cells `not_run`, and claim no capacity, latency, throughput, failover, reconciliation, or serving envelope | `scripts/qualification_public_scale.py:981`, `plans/implementation/public-production/019-functional-public-scale-qualification-on-local-postgresql.md` | pass | All three reports carry `evidence_class: functional_only`, `qualification_evidence: false`, and 51 cells with disposition `not_run` and category `functional_only_is_not_qualification`; metrics are unset and correctness audits are `not_run`. |
| No production runtime, schema, migration, configuration leaf, protocol, route, status, dependency, or ceiling change; `scripts/qualification_sbc.py` unchanged | `plans/implementation/public-production/019-functional-public-scale-qualification-on-local-postgresql.md:3`, `plans/registry.md`, `plans/subsystems/public-production-roadmap.md` | pass | The working-tree diff changes only qualification tooling, tooling tests, functional reports/evidence index, docs, plans, and the `.gitignore` evidence-path negation; no Rust file, migration, manifest, configuration leaf, or `scripts/qualification_sbc.py` changed. |
| Planning split and documentation agree: M019 plan implemented, M019 closed in roadmap/registry, M009 narrowed and still blocked, deployment boundary updated, closure record guarded | `plans/implementation/public-production/019-functional-public-scale-qualification-on-local-postgresql.md:3`, `plans/subsystems/public-production-roadmap.md`, `tests/tooling/test_closure_record_citations.py:37`, `docs/deployment.md` | pass | M019 plan carries `Status: implemented`; the narrowed M009 plan linked from the roadmap declares itself blocked; roadmap status table has M019 closed and M009 blocked with narrowed blockers; registry active, implemented, and blocked rows updated; deployment doc describes the split; the citation guard includes the M019 record. |
| Focused tests, full tooling suite, ruff, pyright, release-doc validation, and `git diff --check` pass | Section 4 below; `tests/tooling/test_qualification_public_scale.py:251`, `:270`, `:291` | pass | Section 4 records the executed commands and results, including 23 focused tests; no Rust test rerun is claimed because no Rust file changed and M018's closure records the full Rust gates at `d61f67ae`. |
| `public-production` M008 remains conditionally closed and its Linux paced-stream condition is not claimed closed; `public-production` M009 remains blocked on M008 full closure, representative Linux hardware, and a real PostgreSQL service | `plans/subsystems/public-production-roadmap.md`, `plans/registry.md` | pass | M019 records the M008 condition without claiming closure; its functional startup/health evidence is not convergence or capacity evidence and makes no serving-envelope claim. |

## 3. Production implementation evidence

No production code, schema, migration, checksum, manifest, configuration leaf, protocol, route, or dependency changed. The milestone added non-shipping qualification tooling only:

- `scripts/qualification_public_scale.py` adds `FUNCTIONAL_DATABASE_URL_ENV = "EGGPOOL_QUALIFICATION_DATABASE_URL"`, `_functional_node_configs` for per-node rendered configs with unique loopback ports, and per-node runtime-directory environment handling in `_functional_smoke_environment`. `run_functional_smoke` validates every node config, stops PostgreSQL after parser validation when no database URL is supplied, and otherwise starts SQLite or PostgreSQL nodes sequentially, waits on each bounded health boundary, records node counts/statuses and database-connection observation, stops every child, and reports pass only when all nodes are healthy. `main` reads the parent environment variable and passes it only for PostgreSQL topologies.
- `tests/tooling/test_qualification_public_scale.py` adds four tests covering PostgreSQL-only supplied URL passthrough, unique multi-node loopback config rendering, parser-only blocked behavior without a database URL, and retention of the boolean `database_target_supplied` flag through report sanitization; the focused file now has 23 passing tests.
- Three retained functional-only reports and an evidence index under the public-production-m019 qualification directory record the SQLite single, PostgreSQL single, and PostgreSQL two-node multi health smokes against the release binary at `d61f67ae` with report fields `status: pass`, `evidence_class: functional_only`, `qualification_evidence: false`, and 51 `not_run` matrix cells.
- Documentation and planning records: M019 plan, narrowed M009 plan, roadmap dependency/risk/status/closure updates, registry active/implemented/blocked updates, deployment-guide boundary, M009 artifact split note, and citation-guard registration.

Not implemented by this milestone (out of scope): load-cell execution, representative-hardware serving-envelope measurement, capacity/latency/throughput/failover/reconciliation/settlement audits, closure of the `public-production` M008 Linux paced-stream condition, hosted CI execution, and any production runtime/schema/configuration/protocol/ceiling change.

## 4. Verification executed

### Commands run

```bash
cargo build --manifest-path rust/Cargo.toml --locked --release
uv run ruff format scripts/qualification_public_scale.py tests/tooling/test_qualification_public_scale.py
uv run ruff check scripts/qualification_public_scale.py tests/tooling/test_qualification_public_scale.py
uv run pyright scripts/qualification_public_scale.py
uv run pytest tests/tooling/test_qualification_public_scale.py -q --tb=short --maxfail=1
uv run ruff format --check scripts/ tests/tooling/
uv run ruff check scripts/ tests/tooling/
uv run pyright scripts/
uv run pytest tests/tooling/ -q --tb=short --maxfail=1
uv run python scripts/validate_release_docs.py
git diff --check
```

Functional smoke commands (sanitized; each PostgreSQL run used a fresh disposable local database created with `createdb -h /tmp <disposable-db>` and dropped with `dropdb -h /tmp <disposable-db>`, and the real database URL was supplied only through the parent environment):

```bash
python3 scripts/qualification_public_scale.py --functional-only --binary rust/target/release/eggpool --topology sqlite_single --output <sqlite-report-path>
EGGPOOL_QUALIFICATION_DATABASE_URL=<ephemeral-disposable-local-postgresql-url> python3 scripts/qualification_public_scale.py --functional-only --binary rust/target/release/eggpool --topology postgres_single --output <postgres-single-report-path>
EGGPOOL_QUALIFICATION_DATABASE_URL=<ephemeral-disposable-local-postgresql-url> python3 scripts/qualification_public_scale.py --functional-only --binary rust/target/release/eggpool --topology postgres_multi --output <postgres-multi-report-path>
```

### Results

- Locked release build: pass. Binary `rust/target/release/eggpool`, 64,938,320 bytes, SHA-256 `8cf4c7f248ac606288af961aff9ea14da9f7657b03f67b9643a928d0ffaf1b52`; Rust source unchanged from `d61f67ae`.
- Focused tooling tests (`tests/tooling/test_qualification_public_scale.py`): 23 passed.
- Full tooling suite (`uv run pytest tests/tooling/ -q --tb=short --maxfail=1`): 642 passed, 1 skipped.
- `uv run ruff format --check scripts/ tests/tooling/`, `uv run ruff check scripts/ tests/tooling/`, and `uv run pyright scripts/`: pass.
- `uv run python scripts/validate_release_docs.py`: pass.
- `git diff --check`: pass.
- Functional smoke runs: all three exited 0 with status `pass`; SQLite single 1/1 healthy (health 200, 908 probes), PostgreSQL single 1/1 healthy (health 200, 6,914 probes, database connection tested), PostgreSQL multi 2/2 healthy (`[200, 200]`, 3,444 probes, database connection tested), each with `child_reaped: true`. PostgreSQL service observed locally as Homebrew PostgreSQL 17.12; the retained reports record `postgresql.service_version: not_measured` because the runner does not query the service version.
- Rust workspace, clippy, and no-default suites: not run in M019 because no Rust file changed; the M018 closure records them passing at baseline `d61f67ae`. Hosted CI was not run.

## 5. Invariant review

- **No production change:** the diff contains no Rust source, migration, schema manifest, configuration leaf, protocol, route, status, dependency, or ceiling change; `scripts/qualification_sbc.py` is untouched and remains the sole physical-SBC runner.
- **Functional-only labelling:** all retained reports carry `evidence_class: functional_only`, `qualification_evidence: false`, 51 `not_run` matrix cells with `functional_only_is_not_qualification`, unset metrics, and `not_run` correctness audits; no capacity, latency, throughput, failover, reconciliation, or serving-envelope claim appears in the reports or docs.
- **Database URL handling:** `EGGPOOL_QUALIFICATION_DATABASE_URL` is read from the parent environment in `main` and passed only to PostgreSQL topologies; reports retain only `database_target_supplied`; no secret, DSN, user, password, prompt, body, raw endpoint, or raw address is stored.
- **No external provider or host:** fixtures remain loopback-only with synthetic environment-variable credential placeholders; PostgreSQL evidence used a disposable local database only.
- **No fallback or alternate server path:** the smoke drives the shipped release binary and its existing configuration parser; multi mode still requires PostgreSQL and an operator-public profile with the compiled feature; no SQLite fallback or qualification-only server path exists.
- **Bounded orchestration and cleanup:** per-node configs use unique reserved loopback ports and private temporary directories; short per-node runtime directories (`r0`, `r1`) stay within macOS Unix-socket limits; every started child is stopped and reaped, and reports record `child_reaped: true`.
- **Artifact sanitization:** the existing sanitizer and report validation run before publication; the retained reports were scanned and contain no DSN or credential values.
- **Reproducibility:** reports record commit `d61f67ae`, binary SHA-256 and byte size, fixture SHA-256 values, host OS/kernel/architecture/CPU facts, and `working_tree_dirty: true` because the reports were generated from the uncommitted M019 change set.
- **Scope boundary:** `public-production` M009 remains blocked on `public-production` M008 full closure, representative Linux hardware, and a real PostgreSQL service; M008 remains conditionally closed; historical closure records and the retained M009 reports are unchanged apart from the M009 evidence index's split note pointing to M019.

## 6. Failure and recovery review

- **Parser refusal:** if any rendered node config fails the shipped parser, `run_functional_smoke` returns `fixture_parser_status: fail` with category `shipped_config_parser_rejected_fixture` and starts no node.
- **Missing database URL:** PostgreSQL functional-only stops after parser validation with status `blocked` and category `postgresql_runtime_not_attempted_for_database_safety`; no database connection is attempted.
- **Startup or health failure:** the runner stops and reaps every started child, reports the node counts and statuses actually observed, and sets a non-pass health category; a partially started set is not reported as healthy.
- **Child interruption or timeout:** `ChildSupervisor` stops and escalates to reap each child; an unreaped child sets status `fail` and category `child_process_not_reaped`.
- **Database safety and reruns:** each PostgreSQL smoke uses a fresh disposable local database supplied only through the environment; the database is dropped after the run. Each run uses a new private temporary directory and random loopback ports, so reruns do not depend on previous state and leave no notifications or external effects.
- **Sanitization failure:** report validation and sanitization refusal prevent publication; an unsanitized artifact is not written.
- **No load, lease, or settlement path exercised:** this milestone performs startup/health checks only. It does not exercise failover, cancellation under load, lease expiry, permit renewal, pending-request convergence, or settlement recovery; those remain under `public-production` M009 and the closed M007/M008/M018 evidence.

## 7. Migration and compatibility review

No schema migration, baseline, checksum, manifest version, configuration leaf, protocol, route, status code, or dependency changed. SQLite head v90 and PostgreSQL head v91 remain unchanged. The `qualification-public-scale.v1` report schema retains its existing fields, with additive functional fields (`database_target_supplied`, `nodes_healthy`, `node_health_statuses`) flowing through the existing sanitizer. Fixtures, the 51-cell matrix vocabulary, and both M009 and M019 retained reports are unchanged; only the M009 evidence index gained a split note and the M019 evidence index is new. Rollback removes the M019 tooling/tests/artifacts/docs/planning changes and leaves production untouched; the runner remains non-shipping and non-CI.

## 8. Security review

- No authentication path, public route, privilege, audit behavior, stored secret, token, prompt, raw body, or response field changed.
- `EGGPOOL_QUALIFICATION_DATABASE_URL` is read only from the parent environment and never echoed; reports record only the boolean `database_target_supplied`. No DSN, username, password, API key, token, prompt, body, raw endpoint, raw address, or provider payload appears in reports, docs, or this record.
- The database URL is passed only to PostgreSQL functional smokes; SQLite smokes receive no database URL variable. PostgreSQL runs used only a disposable local database; no remote host or external provider credential was used.
- Reports pass through the existing bounded sanitizer and validation before writing, and fixtures use only loopback placeholders and environment-variable credential names.
- The physical-SBC runner `scripts/qualification_sbc.py` and its refusal behavior are untouched; no qualification-only server path or SQLite fallback was added.
- The milestone adds no secret-handling or authorization behavior that could be exercised by untrusted clients; the runner is operator-run and non-shipping.

## 9. Documentation and operations

- `plans/implementation/public-production/019-functional-public-scale-qualification-on-local-postgresql.md` records the M019 scope, work packages, failure semantics, verification, and closure evidence.
- The narrowed M009 implementation plan linked from the roadmap is scoped to the representative-hardware serving-envelope qualification and remains blocked; it records the M019 split and the unchanged `public-production` M008 condition.
- `plans/subsystems/public-production-roadmap.md` updates M009's body/status row/blockers, adds the M019 body, dependency entries, risk boundary, completion wording, status-table row, and closure note. `plans/registry.md` updates the Public production active row, adds the M019 implemented row, and narrows the blocked M009 row.
- `docs/deployment.md` separates the blocked M009 serving-envelope matrix from the closed M019 functional-only local startup/health smoke and links both retained evidence indexes. The retained public-production-m009 evidence index adds a split note without rewriting its reports; the new public-production-m019 evidence index records sanitized commands, results, host, binary/fixture hashes, and reproduction limits.
- `tests/tooling/test_closure_record_citations.py` registers this record so the shape, citation, vocabulary, unresolved-finding, and open-corrective-plan guards cover it. `.gitignore` negates the qualification root for the M019 evidence directory so its reports and index are trackable like the M009 evidence. No operator command, configuration leaf, or production behavior changed.

## 10. Unresolved findings

| Severity | Finding | Impact | Required action |
|---|---|---|---|
| low | Functional-only startup/health evidence is local to this macOS arm64 host and disposable PostgreSQL 17.12; it does not measure load, capacity, latency, throughput, failover, reconciliation, settlement convergence, or a serving envelope. | `public-production` M009 remains blocked and cannot be closed from this evidence. | Run the representative Linux hardware and real PostgreSQL service serving-envelope matrix under `public-production` M009 once `public-production` M008 fully closes. |
| low | Reports record `postgresql.service_version: not_measured` and `working_tree_dirty: true` because the runner does not query the service version and the retained reports were generated from the uncommitted M019 change set. | A reader must use the evidence index's separately noted local PostgreSQL 17.12 observation and the recorded commit baseline when reproducing. | Regenerate from a committed baseline or extend the runner to record a service version only under a separate scope change; this record states the actual fields. |
| low | Hosted CI and a fresh Rust test run were not executed in M019; the change set touches no Rust source. | Hosted-runner-only or Rust behavior changes would not be observed here. | Use the M018 closure's full gate results at `d61f67ae` and run hosted CI for the eventual commit when required; no production Rust change is in this milestone. |

No critical, high, or medium finding is open, and no corrective plan is named or open. `public-production` M008 remains conditionally closed with its Linux paced-stream condition recorded, and `public-production` M009 remains blocked.

## 11. Roadmap disposition

Milestone closed. `public-production` M019 is implemented and closed as the local functional-only SQLite/PostgreSQL qualification split; its three sanitized reports are retained and no capacity or serving-envelope claim is made. `public-production` M009 remains blocked on `public-production` M008 full closure, representative Linux hardware, and a real PostgreSQL service; no blocked work is promoted and no runtime/ceiling change is authorized.

## 12. Registry updates

Applied in the same change set as this record:

- `plans/implementation/public-production/019-functional-public-scale-qualification-on-local-postgresql.md` is registered with status `implemented`.
- The narrowed M009 implementation plan stays `blocked` with serving-envelope scope and records the M019 split.
- `plans/subsystems/public-production-roadmap.md` milestone table row `public-production M019` is `closed` with this record linked; the M009 row remains `blocked` with updated blockers; body, dependency, risk, completion, and closure-note updates are applied.
- `plans/registry.md` Public production active row, implemented-row table, and blocked-work row record M019 implemented and closed through `plans/closure/public-production/019-status.md` and M009 narrowed and still blocked.
- `tests/tooling/test_closure_record_citations.py` includes this record in `CLOSURE_RECORDS`.
