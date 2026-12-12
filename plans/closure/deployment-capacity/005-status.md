# Deployment Capacity Milestone 005 — Closure Status

Status: closed

Source implementation plan:

- `plans/implementation/deployment-capacity/005-storage-read-isolation-promise-removal.md`

Source subsystem roadmap:

- `plans/subsystems/deployment-capacity-roadmap.md#milestone-5--storage-read-isolation-or-the-removal-of-its-promise`

Repository baseline reviewed: `49bb064d` on branch
`feat/routing-exposure-provider-family-correction`. The plan stated the
baseline `b485a854`, which was the accepted-ADR commit before a local history
rewrite and is no longer reachable; the implementation was written on top of
`49bb064d`, the commit that registers the plan and carries the accepted
ADR-0038 as `4d63b346`. The plan baseline line was corrected to `49bb064d`
in the same commit, and every baseline citation the plan makes still
resolves against that commit.

Implementation commits or pull requests:

- The commit that carries this record carries the implementation: the
  retired leaf and its one-release tolerance in `rust/src/config.rs`, the
  removed reload row in `rust/src/config_reload_policy.rs`, the bounded
  startup notice and the `check-config` line in `rust/src/runtime.rs`, the
  focused integration target `rust/tests/retired_configuration_keys.rs`,
  the tooling guard `tests/tooling/test_retired_configuration_keys.py`, the
  two operator templates, the four operator documents, the pinned
  runtime-asset manifest, the physical-SBC qualification surface, the
  compatibility oracle fixture, the changelog entry, the persistence
  outcome note, and the implementation plan status change, the roadmap row,
  and the registry rows.

## 1. Executive finding

Milestone 005 is closed. `database.worker_threads` is no longer a
configuration leaf: it is not a schema path, it has no default, it has no
reload row, and it appears in no operator template. The loader still accepts
the key for the 0.9.0 release, ignores its value entirely, and reports the
key once at startup and on `eggpool check-config` together with the 0.9.1
release in which the key stops being accepted. No operator document promises
a read-only stats connection the instance never had; the four documents that
described the leaf now point at the console runtime page, which already
reported the truth. The physical-SBC benchmark report publishes no retired
configuration scalar.

The storage topology did not move. Production keeps one connection, one
serialized SQLite gate, and one worker, and no request-path decision,
default, timeout, pool size, response status, retention window, or stored row
changed. The only behavior changes are negative ones: the inert leaf is
gone, and an operator who still carries it sees a bounded notice instead of
a knob that never did anything.

## 2. Requirement-to-evidence matrix

| Requirement | Evidence | Result | Notes |
|---|---|---|---|
| The retired key is not a configuration leaf: no schema path, no default, no reload row, no operator template | `rust/src/config.rs:154`, `rust/src/config_reload_policy.rs:619`, `rust/tests/retired_configuration_keys.rs:100`, `tests/tooling/test_retired_configuration_keys.py:98`, `tests/tooling/test_retired_configuration_keys.py:181` | pass | The tolerated field is excluded from the serialized shape, the reload table carries no row for it — the row that used to follow `database.wal` is gone — and the guard fails if the leaf reappears in a template, a document, the policy, or the qualification tooling |
| A configuration file that carries the retired key still loads | `rust/tests/retired_configuration_keys.rs:80` | pass | The loader accepts the key for the 0.9.0 release, so an existing operator file is not stranded |
| The retired value is never read | `rust/tests/retired_configuration_keys.rs:115`, `tests/tooling/test_retired_configuration_keys.py:136` | pass | A file carrying the key and a clean file serialize identically and produce no configuration change; the guard allows only a presence test and a write |
| The instance reports the key and the release | `rust/src/runtime.rs:3075`, `rust/src/runtime.rs:3693`, `rust/src/runtime.rs:3189`, `rust/tests/retired_configuration_keys.rs:139` | pass | One bounded startup notice on the foreground serve path and one `check-config` line; both name `database.worker_threads` and `0.9.1` |
| Neither rendering echoes the configured value | `rust/tests/retired_configuration_keys.rs:65`, `rust/src/runtime.rs:4964` | pass | The value never appears beside the key in either rendering |
| No operator document describes the leaf or promises a read-only stats connection | `tests/tooling/test_retired_configuration_keys.py:98` | pass | The guard scans every document under `docs/`, the two templates, the reload policy, the qualification script, and the qualification fixture |
| The operator documents point at the console storage card | `tests/tooling/test_retired_configuration_keys.py:113` | pass | The four documents name the console "Stats DB" card, which already reads "shared" with the subtext "single serialized SQLite owner" |
| The physical-SBC benchmark report publishes no retired configuration scalar | `scripts/qualification_sbc.py:1541` | pass | The `database_worker_threads` cadence fact is gone from the report builder, the fixture, and the tooling assertion |
| The reload table, the pinned row count, the compatibility oracle fixture, and the schema projection agree | `rust/tests/runtime_lifecycle_r005.rs:89`, `rust/tests/public_site.rs:660` | pass | The table holds 199 rows, the two pinned counts read 199, and the oracle fixture carries the same 199 disposition paths and 153 runtime-tracked default paths |
| One connection, one serialized gate, and one worker: no storage topology moved | `rust/src/db/connection.rs:87`, `architecture/deep-dive-database.md:13` | pass | The runtime conversion still hardcodes `read_only: false`; no second connection, fence, or worker was added |
| The tooling guard fails if the leaf or its documented promise returns | `tests/tooling/test_retired_configuration_keys.py:98` | pass | A deliberate revert that restored `worker_threads = 2` to `rust/config.example.toml` made the guard fail with exit code 1; the file was restored byte-for-byte afterwards |
| The release naming agrees across the ADR, the plan, and the crate constants | `tests/tooling/test_retired_configuration_keys.py:153`, `rust/src/config.rs:142` | pass | The ADR and the plan name exactly `0.9.0` and `0.9.1`, and the crate constant holds `0.9.1` |
| No request-path behavior changed | `rust/tests/retired_configuration_keys.rs:115` | pass | The leaf was never read by any request path, so removing it changes no decision; the full serial suite passes |

## 3. Production implementation evidence

- The typed configuration drops the leaf. `DatabaseConfig` carries
  `retired_worker_threads: Option<u8>` under
  `#[serde(skip_serializing, rename = "worker_threads")]`, so the key keeps
  its name on the wire into the parser, keeps the `u8` type it always had,
  and is absent from the serialized shape. The default is `None`
  (`rust/src/config.rs:154`, `rust/src/config.rs:165`).
- Two crate constants own the facts: `RETIRED_WORKER_THREADS_KEY` names the
  key and `RETIRED_WORKER_THREADS_LAST_ACCEPTED_RELEASE` names the release
  in which it stops being accepted (`rust/src/config.rs:136`,
  `rust/src/config.rs:142`).
- The reload policy loses exactly one row — the row that used to follow
  `database.wal` — so the key is no longer a classified configuration
  path (`rust/src/config_reload_policy.rs:619`,
  `rust/src/config_reload_policy.rs:1080`).
- The operator renderings are bounded and secret-free:
  `retired_configuration_notice` returns the key and the release and never
  the value (`rust/src/runtime.rs:3075`), the foreground serve path prints it
  next to the capacity posture notice (`rust/src/runtime.rs:3693`), and
  `check-config` gains one `Retired keys:` line that reports `none` for a
  clean file (`rust/src/runtime.rs:3189`).
- Both operator templates lose the leaf and gain a comment that states the
  topology the instance actually has (`rust/config.example.toml:207`,
  `rust/config.sbc.example.toml:31`), and the four operator documents are
  corrected the same way (`docs/providers.md:571`, `docs/deployment.md:1616`,
  `docs/raspberry-pi.md:117`, `docs/opencode-stream-stability.md:120`).
- The physical-SBC qualification surface stops publishing the retired
  scalar: the report builder, the qualification fixture, and the tooling
  assertion lose it (`scripts/qualification_sbc.py:1541`).
- The pinned runtime-asset manifest entries for the two templates are
  refreshed to the edited files
  (`rust/assets/runtime-manifest.json:29`).

## 4. Verification executed

### Commands run

```bash
cargo fmt --manifest-path rust/Cargo.toml --all -- --check
cargo clippy --manifest-path rust/Cargo.toml --workspace --all-targets -- -D warnings
cargo check --manifest-path rust/Cargo.toml --workspace --all-targets --no-default-features
cargo clippy --manifest-path rust/Cargo.toml --workspace --all-targets --no-default-features -- -D warnings
cargo test --manifest-path rust/Cargo.toml --test retired_configuration_keys -- --test-threads=1
cargo test --manifest-path rust/Cargo.toml --test runtime_lifecycle_r005 -- --test-threads=1
cargo test --manifest-path rust/Cargo.toml --test public_site -- --test-threads=1
cargo test --manifest-path rust/Cargo.toml --test build_manifest -- --test-threads=1
cargo test --manifest-path rust/Cargo.toml --lib -- --test-threads=1
cargo test --manifest-path rust/Cargo.toml --workspace --all-targets -- --test-threads=1
uv run ruff format --check scripts/ tests/tooling/
uv run ruff check scripts/ tests/tooling/
uv run pyright scripts/
uv run pytest tests/tooling/ -q --tb=short --maxfail=1
uv run python scripts/validate_release_docs.py
uv run python scripts/validate_runtime_package_boundary.py
git diff --check
```

### Results

- `cargo fmt --manifest-path rust/Cargo.toml --all -- --check`: exit 0, no
  formatting difference.
- `cargo clippy --manifest-path rust/Cargo.toml --workspace --all-targets -- -D warnings`:
  exit 0, no warning.
- `cargo check --manifest-path rust/Cargo.toml --workspace --all-targets --no-default-features`:
  exit 0.
- `cargo clippy --manifest-path rust/Cargo.toml --workspace --all-targets --no-default-features -- -D warnings`:
  exit 0, no warning.
- `cargo test --manifest-path rust/Cargo.toml --test retired_configuration_keys -- --test-threads=1`:
  7 passed, 0 failed.
- `cargo test --manifest-path rust/Cargo.toml --test runtime_lifecycle_r005 -- --test-threads=1`:
  14 passed, 0 failed.
- `cargo test --manifest-path rust/Cargo.toml --test public_site -- --test-threads=1`:
  64 passed, 0 failed.
- `cargo test --manifest-path rust/Cargo.toml --test build_manifest -- --test-threads=1`:
  4 passed, 0 failed.
- `cargo test --manifest-path rust/Cargo.toml --lib -- --test-threads=1`: 571 passed,
  0 failed, 0 ignored.
- `cargo test --manifest-path rust/Cargo.toml --workspace --all-targets -- --test-threads=1`:
  128 test binaries, 1,995 passed, 0 failed, 2 ignored. The two ignored
  tests are the pre-existing environment-gated ones: the manual file-backed
  dashboard time-to-first-token qualification and the loopback Ollama
  embedding test. Neither is related to this milestone.
- `uv run ruff format --check scripts/ tests/tooling/`: 114 files already
  formatted.
- `uv run ruff check scripts/ tests/tooling/`: all checks passed.
- `uv run pyright scripts/`: 0 errors.
- `uv run pytest tests/tooling/ -q --tb=short --maxfail=1`: 549 passed,
  1 skipped. The skip is the release-packaging build in
  `tests/tooling/test_release_packaging.py`, which is an operational step
  and not part of this milestone.
- `uv run python scripts/validate_release_docs.py`: `status: pass`, 7
  documents checked.
- `uv run python scripts/validate_runtime_package_boundary.py`:
  `status: pass`.
- `git diff --check`: clean.

The deliberate-revert demonstration was run separately: restoring
`worker_threads = 2` to `rust/config.example.toml` made the tooling guard
fail with exit code 1 and the message "the retired configuration leaf must
not survive anywhere"; the file was restored byte-for-byte afterwards, and
the guard passed again.

The tooling suite was re-run after the final documentation edits, and the
result reported above is the one from that final run.

### What was not verified

- The 0.9.1 removal of the tolerance is not implemented here and was not
  exercised. The milestone names the release; a later milestone removes the
  tolerance, and that milestone carries its own evidence.
- No physical hardware run was performed. The milestone moves no
  connection, worker, or gate, so it makes no throughput or latency claim
  that a hardware run could confirm or refute.
- The detached serve path was not started in this verification. The notice
  is printed on the foreground path that the detached instance is launched
  from, and `check-config` was exercised against a real binary.

## 5. Invariant review

- One connection, one serialized gate, one worker. The conversion from the
  operator database configuration into the runtime database configuration
  still hardcodes `read_only: false` (`rust/src/db/connection.rs:87`), and
  the storage design note is unchanged
  (`architecture/deep-dive-database.md:13`).
- No request-path behavior changed. The leaf was parsed, classified, and
  documented, and no runtime code read it, so removing it moves no
  decision, default, timeout, pool size, admission outcome, or response
  status.
- The console storage card keeps reading "shared" with the subtext "single
  serialized SQLite owner" (`rust/src/server/dashboard/render/runtime.rs:124`).
  The milestone corrected the documents to match the card; it did not
  change the card.
- The retired key is never acted on. Its value is never read, never
  compared, never serialized into the configuration surface, and never
  echoed by a notice or a diagnostic.
- No secret reaches a notice, a `check-config` line, or a log line. Both
  renderings name the key and the release and carry no operator value of
  any kind.
- The retired key parses under exactly the type it had before, so no file
  that loaded before this milestone fails to load after it. The tolerated
  field keeps the `u8` type, and a file that carries the key loads
  (`rust/tests/retired_configuration_keys.rs:80`).
- No second refusal vocabulary, no second limiter, and no new fence. The
  milestone adds a notice and a line; it adds no refusal.

## 6. Failure and recovery review

- The milestone adds no runtime path, no task, no state, and no connection.
  The loader tolerance is a parse-time fact and the notice is a bounded
  line printed once, so neither can fail, neither takes a lock, and neither
  can be retried into a duplicate.
- A restart recomputes nothing new. The tolerance window is bounded by the
  release rather than by a counter or a date, so there is no state to
  expire and no expiry path to fail.
- The contention profile is unchanged, because the milestone removes a
  false remedy rather than a real one: the dashboard still competes with
  the request path for the single gate, exactly as it did before.
- A malformed or unauthorized input is unaffected: the change is in the
  configuration parser and in two operator renderings, and neither is on an
  admission path.
- A file that carries the retired key with an out-of-range value is
  rejected by the parser as it always was, because the tolerated field
  keeps the `u8` type rather than widening it.

## 7. Migration and compatibility review

- No migration, no schema change, and no stored value is involved. The
  change is in the configuration parser, in the operator documents, and in
  the physical-SBC qualification tooling.
- The database block deserializes with `deny_unknown_fields`, so removing
  the field without a tolerance would break every existing operator file
  that still carries the key. The tolerance prevents that: the loader
  accepts the key in 0.9.0, ignores its value, and reports it.
- The reload policy lost one row, so the pinned row count and the
  compatibility oracle fixture moved with it. The serialized configuration
  lost the key, so the schema projection lost the path with it. These are
  the same change seen from two sides, and the oracle test asserts they
  agree (`rust/tests/runtime_lifecycle_r005.rs:89`).
- An operator who set the key loses a knob that did nothing. The release
  notice is the only trace it leaves, and the notice is bounded.
- The key stops being accepted in 0.9.1. That removal is a separate
  milestone and is not performed here.

## 8. Security review

- Authentication and authorization are untouched. The milestone adds no
  route, no principal, and no credential.
- Secret handling is unchanged. The notice and the `check-config` line
  carry the key name and the release name, and the assertion that the value
  never reaches either rendering is part of the focused target.
- The tolerance widens the accepted configuration grammar by exactly one
  key, for exactly one release, and the key can only carry a `u8`. It
  grants no capability: the value is discarded at parse time.
- Denial of service is unaffected. The milestone removes work from the
  configuration surface and adds one bounded line to two operator
  renderings.
- Audit behavior is unchanged. No audit event was added or removed.

## 9. Documentation and operations

- The two operator templates no longer set the leaf and now state the
  storage topology the instance has (`rust/config.example.toml:207`,
  `rust/config.sbc.example.toml:31`).
- The four operator documents are corrected: the settings table no longer
  lists the leaf, the worked examples no longer set it, the troubleshooting
  row no longer offers it as a remedy, the WAL paragraph no longer advises
  raising it, and each document points at the console "Stats DB" card.
- `CHANGELOG.md` carries one entry under the unreleased `Changed` section.
- `plans/subsystems/persistence-roadmap.md` records the outcome of the
  accepted ADR-0038 Option A and states that production remains one
  connection, one serialized gate, one worker.
- `plans/subsystems/deployment-capacity-roadmap.md` moves row 5 from `ready`
  to `closed` and fills in the closure-record path.
- `plans/registry.md` moves the M005 plan row from `ready` to `implemented`,
  updates the deployment-capacity subsystem row, and adds a closed-milestone
  row pointing at the closure record.
- Guards: `tests/tooling/test_retired_configuration_keys.py` keeps the leaf
  out of every operator surface, keeps the retired value unread, and keeps
  the release naming in agreement across the ADR, the plan, and the crate
  constants.

## 10. Unresolved findings

| Severity | Finding | Impact | Required action |
|---|---|---|---|
| low | The 0.9.1 removal of the tolerance is not implemented by this milestone | A file that carries the retired key keeps loading until that release | None required for this milestone; the notice and the `check-config` line name the release, and the removal is a separate milestone |
| low | The startup notice is printed on the foreground serve path | An operator who only ever sees the detached instance learns of the key from `eggpool check-config` instead | None required; both renderings name the same key and the same release |
| low | The operator documents describe the storage topology in prose rather than from a generated source | A future topology change must update the documents and the console card together | None required; the tooling guard fails if the leaf or its documented promise returns |

No critical, high, or medium finding is open.

## 11. Roadmap disposition

Milestone 005 is closed, and the next dependency may proceed. The
milestone exit conditions are met: the accepted decision is implemented as
written, the `persistence` roadmap records the outcome, and every claim the
plan makes is carried by a cited test, a cited code path, or a cited
document.

Milestone 006 stays blocked on `public-deployment` M008, which is itself
blocked on representative hardware. The accepted ADR-0038 keeps Option B
open for a future record that such hardware would qualify, and this
milestone did not reach into it.

## 12. Registry updates

The registry and the source roadmap are updated in the same commit as this
record: `plans/registry.md` moves the M005 plan row from `ready` to
`implemented`, updates the deployment-capacity subsystem row to name M005 as
closed, and adds a closed-milestone row pointing at
`plans/closure/deployment-capacity/005-status.md`;
`plans/subsystems/deployment-capacity-roadmap.md` moves row 5 from `ready`
to `closed` and fills in the closure-record path; and
`plans/implementation/deployment-capacity/005-storage-read-isolation-promise-removal.md`
moves its status from `ready` to `implemented` and its stated baseline from
the unreachable `b485a854` to `49bb064d`.