# Public Deployment Milestone 047 — Closure Status

Status: closed

Source implementation plan:

- `plans/implementation/public-deployment/047-the-declared-public-model-offering.md`

Source subsystem roadmap:

- `plans/subsystems/public-deployment-roadmap.md#milestone-47--the-declared-public-model-offering`

Repository baseline reviewed: `526bc67d` on branch
`feat/routing-exposure-provider-family-correction`.

Implementation commits or pull requests:

- `1e201b7b` — the implementation commit for the M047 to M053 line: it
  carried the declared offering, its bound, the routing owner's servable accessor, the console editor, and the read-only command, together with the other six milestones of the line, this
  closure record, the roadmap rows, the registry rows, and the
  documentation. The change set was created from `526bc67d` on branch
  `feat/routing-exposure-provider-family-correction`. The untracked
  `artifacts/` tree and `mock.pid` are development artefacts and are not
  part of the change set.

## 1. Executive finding

Milestone 047 is closed. The operator can now declare, durably and in one
place, which of the models this instance serves are published to visitors.
The declaration is stored, ordered, and bounded at one hundred models; the
published set is that declaration intersected with the routing owner's
servable projection; and the console and the command line read the same
store.

The milestone does not change what the instance serves. Publication is not
admission: a published model is described on the public site, an unpublished
model stays callable by the users already entitled to call it, and
`/v1/models`, discovery, admission, authorization, routing, and health are
untouched. The store never derives its content from the catalogue, from
discovery, or from traffic.

## 2. Requirement-to-evidence matrix

| Requirement | Evidence | Result | Notes |
|---|---|---|---|
| The declaration is stored, ordered, and bounded | rust/src/public_offering.rs:25,59,93,138,177 | pass | The bound is one hundred declared model ids, the order is the stored position, and every write refuses an over-limit declaration with a typed error. |
| The published set is the declaration intersected with the servable projection | rust/src/public_offering.rs:49,70; rust/src/coordinator/endpoints.rs:681 | pass | The intersection is computed by the offering module from the routing owner's projection, and a declared model the instance cannot serve is reported as a disagreement rather than dropped. |
| The servable set has exactly one definition | rust/src/coordinator/endpoints.rs:681,1975 | pass | The accessor and its pure pair form live beside the routing owner's other projections; discovery keeps its own projection and no second definition exists. |
| An empty declaration publishes nothing | rust/tests/public_offering.rs:1 | pass | The read of an empty declaration yields an empty published set, so the directory renders its empty state. |
| The operator can edit the declaration from the console | rust/src/server/dashboard/offering.rs:90,124; rust/src/server/dashboard/render/offering.rs:21 | pass | The editor adds, removes, reorders, and bootstraps; the write is administrator-fenced, CSRF-checked, and audited. |
| The operator can read the declaration from the command line | rust/src/cli.rs:658,661; rust/src/runtime.rs:1612,1631,1665 | pass | `eggpool models offering` is read-only and prints the declaration and the published set, in the human and the JSON shapes. |
| A write validates against the catalogue | rust/src/public_offering.rs:302 | pass | A write of an unknown model id is refused before it is stored. |
| Publication is not admission | rust/src/public_offering.rs:59,70 | pass | The store holds identifiers only; no admission, authorization, routing, or discovery path reads it. |
| The full verification matrix passes with and without default features | The commands in section 4 | pass | Formatting, strict Clippy in both feature sets, the no-default check, the serial workspace suite, and the tooling suite all pass. |

## 3. Production implementation evidence

`rust/assets/db/migrations/0085_public_model_offering.sql` adds one table.
It carries the declared model id and its position, it references
`models(model_id)` with a cascading delete, and it is additive: an existing
database gains the table and an empty declaration. The migration's checksum
is in `rust/assets/db/migrations/checksums.json`, and the runtime manifest's
migration count and asset digest follow it.

`rust/src/public_offering.rs` owns the declaration. `read_declared` returns
the stored order, `read_published` intersects it with the servable
projection and reports the disagreements, and `add_model`, `remove_model`,
`set_order`, and `add_all_served` are the four writes. Every write runs in a
transaction that also carries the audit row, and every write validates the
model id against the catalogue before it stores it.

`rust/src/coordinator/endpoints.rs:681` adds `servable_model_ids` beside the
routing owner's other projections, and `rust/src/coordinator/endpoints.rs:1975`
adds its pure pair form. The public surface and the console read that one
projection; neither derives a served set of its own.

The console editor lives at `/admin/site/offering`, with the handler in
`rust/src/server/dashboard/offering.rs:124` and the renderer in
`rust/src/server/dashboard/render/offering.rs:21`. The command-line reader
lives in `rust/src/runtime.rs:1612`.

## 4. Verification executed

### Commands run

```bash
cargo fmt --manifest-path rust/Cargo.toml --all -- --check
cargo clippy --manifest-path rust/Cargo.toml --workspace --all-targets -- -D warnings
cargo clippy --manifest-path rust/Cargo.toml --workspace --all-targets --no-default-features -- -D warnings
cargo check --manifest-path rust/Cargo.toml --workspace --all-targets --no-default-features
cargo test --manifest-path rust/Cargo.toml --workspace --all-targets -- --test-threads=1
cargo test --manifest-path rust/Cargo.toml --test public_offering -- --test-threads=1
uv run ruff format --check scripts/ tests/tooling/
uv run ruff check scripts/ tests/tooling/
uv run pyright scripts/
uv run pytest tests/tooling/ -q --tb=short --maxfail=1
```

### Results

Executed in this session: formatting, default and no-default strict Clippy,
the no-default-features check, Ruff format and check, Pyright, and the
release-document validation all passed. The serial Rust workspace suite
reported 1833 passed and 0 failed across 121 test binaries, and the tooling
suite reported 478 passed and 1 skipped.

The focused target `public_offering` reported 8 passed and 0 failed,
including the empty declaration, the over-limit refusal, the duplicate and
order-mismatch refusals, the disagreement report, and the audited write.

## 5. Invariant review

| Invariant | Evidence it still holds |
|---|---|
| The public surface publishes only what the operator declared | rust/src/public_offering.rs:70; rust/src/server/public_site.rs:303 |
| The store is derived from nothing but the operator's declaration | rust/src/public_offering.rs:59 |
| Admission, authorization, routing, discovery, and `/v1/models` are unchanged | rust/src/public_offering.rs:59,70 |
| The declaration is bounded and refuses an over-limit write | rust/src/public_offering.rs:25,292 |
| Every write is audited inside its own transaction | rust/src/public_offering.rs:93,333 |
| The console write is administrator-fenced and CSRF-checked | rust/src/server/dashboard/offering.rs:124 |
| The command-line reader is read-only | rust/src/runtime.rs:1612 |
| An unreadable store fails closed rather than publishing everything | rust/src/public_offering.rs:29 |

## 6. Failure and recovery review

Every write is one transaction, so a refusal, a failed audit insert, and a
failed store write leave the declaration exactly as it was. The bootstrap
action replaces the whole declaration in one transaction, so a partially
applied bootstrap is not observable. A restart does not change the
declaration: it is stored state, not a process-local projection.

An unreadable declaration is an error, not an empty list. The public surface
renders its unavailable note rather than an empty directory that would read
as "nothing is offered", and the console editor reports the failure rather
than showing an empty table that looks like a deletion.

The bound is checked before the write, so a declaration can never exceed one
hundred models even transiently. Removing a model that is not declared is a
typed error rather than a silent success, so a failed removal is visible.

## 7. Migration and compatibility review

One additive migration adds the offering table and references the existing
`models` table with a cascading delete, so a catalogue row's removal also
removes its declaration. An existing database upgrades in place and holds an
empty declaration, which publishes nothing, so an upgraded instance is
unchanged until the operator declares a model.

There is no configuration leaf, no protocol change, and no change to the
request path. The runtime manifest's migration count and its checksum
digest follow the new file, and the migration-compatibility suite was
updated to the new chain end.

## 8. Security review

The declaration holds model identifiers only. It carries no credential, no
prompt, and no request content, and it is never written into a log or a
diagnostic. The console write is administrator-fenced, CSRF-checked, and
audited with the acting operator as the actor.

The public surface reads the declaration without a session, exactly as it
reads the other public stores, and the route stays behind the operator-public
profile gate and the public-path predicate. The command-line reader runs as
the local operator and writes nothing.

A model identifier supplied by a visitor is never a store key on this path:
the console and the command line are the only writers, and both validate the
identifier against the catalogue before storing it.

## 9. Documentation and operations

`docs/deployment.md` states the offering, the console editor, the bootstrap
action, the read-only command, the published-set rule, the empty case, and
the fact that publication is not access. `CHANGELOG.md` records the stored
declaration and its console surface. `AGENTS.md` records that the public
model offering chooses what the public site lists and nothing else.

The tooling guard `tests/tooling/test_public_model_pages.py` reads the
source and fails against a catalogue-derived eligibility, a missing bound, a
missing servable accessor, and a public surface that derives its published
set from the catalogue.

No operator recovery action is required: the declaration is ordinary stored
state, and removing it returns the instance to publishing nothing.

## 10. Unresolved findings

Nothing remains outstanding for M047.

| Severity | Finding | Impact | Required action |
|---|---|---|---|
| low | At the review baseline, publication was a side effect of the trailing-week leaderboard and catalogue membership, so an operator could neither keep an internally routed model out of the public site nor describe a newly offered model before its first request. | The public site advertised models the operator never chose to offer, and hid models the operator meant to offer. | Resolved by this milestone: the declaration is stored, ordered, and bounded, and the published set is the declaration intersected with the servable projection. |

## 11. Roadmap disposition

Milestone 047 closes. The operator's declaration is stored, ordered, and
bounded at one hundred models, the published set is that declaration
intersected with the routing owner's servable projection, and publication
remains not admission. Roadmap row 47 reads `closed`, and the implementation
plan status is `implemented`.

## 12. Registry updates

Applied in the same commit as this record:

- `plans/registry.md`: the milestone's row in the dependency-ready
  implementation plans table, with the status `implemented`; five rows in the
  recently closed table; the public deployment subsystem row's closed range,
  which now reads M011–M051; the most-recently-closed summary line, which
  now names this milestone; and a dated registration paragraph.
- `plans/subsystems/public-deployment-roadmap.md`: milestone 47's row in the
  milestone status table, which reads `closed`.
- `plans/implementation/public-deployment/047-the-declared-public-model-offering.md`:
  the plan, whose status is `implemented`.
