# Operations CLI Milestone 004 — Operator cost re-pricing convention boundary

Status: implemented

Repository baseline: `b407ea6c0fae08702f9cf68fe039ce4570d1e70a`

Source roadmap:

- `plans/subsystems/operations-cli-roadmap.md#7-milestones`

Long-term requirements:

- `plans/000-long-term-specification.md` — §2 end-state invariants (one
  canonical derivation read by every consumer; a correction an operator runs
  produces the corrected figure)
- `plans/001-terminology-and-domain-model.md` — normative language for
  canonical usage, cache read, cache write, and settlement
- `plans/002-long-term-roadmap.md` — sustaining work must preserve public
  compatibility

Applicable ADRs:

- `plans/adrs/ADR-0037-the-canonical-usage-accounting-convention.md` (accepted
  2026-12-11). Decision 3 decides that the legacy operator pricing projection
  no longer decides for itself whether an input count already contains a read;
  decision 5 decides that no row is rewritten, that no per-row marker is
  added, and that every figure computed from stored rows states its boundary.
  This milestone gives the operator projection the boundary decision 5
  requires, without reopening either decision.

Primary class: invariant

## 1. Objective

One bounded outcome: the operator's cost re-pricing prices every stored row
under the convention that row was written with, so a cached token is billed
once, and the operator surface states the boundary of the figure it reports.

## 2. Why this milestone is ready

No hard dependency is open. ADR-0037 is accepted. The originating milestone
is `plans/implementation/request-admission-wire/011-canonical-usage-cache-accounting.md`
with its closure record `plans/closure/request-admission-wire/011-status.md`,
whose disposition moved to `corrective pass required` after the audit at
baseline `b407ea6c`. The operator pricing projection is owned by this
subsystem, so the correction lands here; the wire-kernel boundary cases
belong to the request-admission-wire corrective milestone and the console
share to the dashboard corrective milestone.

## 3. Current implementation evidence

**The re-pricing path assumes every row carries the canonical convention.**
`price_cost` reads the row's input count as the uncached input and prices it
at the input price
(`rust/src/operations/operator.rs:1009`: `let regular_input =
row.input_tokens.max(0);`), then prices the cache read and the cache write
separately (`rust/src/operations/operator.rs:1010`-`:1014`). The row
projection it reads carries no per-row convention fact: the request query
selects the counters and not the provider's reported prompt count
(`rust/src/operations/operator.rs:722`), and the row type has no field for
it (`rust/src/operations/operator.rs:1107`-`:1124`).

**A row written before the convention change carries the other convention.**
Under the accepted convention the stored input count is the uncached input
and the provider's own prompt count is stored beside it
(`rust/assets/db/migrations/0040_cache_token_observability.sql:46`), and the
completion write persists both
(`rust/src/db/hot_statements.rs:68`). A row written before the change has no
uncached input at all: its stored input count is the provider's prompt count,
which contains the tokens the provider served from cache. Re-pricing such a
row under the canonical assumption prices those cached tokens twice: once as
regular input and once as a cache read.

**The removed per-row detection could never have fired.** At the baseline the
path asked whether the row's raw usage carried an OpenAI-shaped cache-detail
object and subtracted the cache counters when it did. That test read the
`raw_usage_json` column
(`rust/assets/db/migrations/0040_cache_token_observability.sql:52`), and no
code in the repository writes that column: it is declared by the migration and
read by the pricing path only. The detection therefore never fired for a
stored row, so removing it changed no computed value. The gap is not a
regression; it is an unclosed one, and the path now carries no correction
attempt at all.

**The mispriced figure is written back to the ledger.** `recompute_costs`
applies the recomputed amount to the stored request
(`rust/src/operations/operator.rs:774`), so a wrong amount is not a
published number that an operator can read and judge; it becomes the stored
cost. `repair_costs` writes on the same path
(`rust/src/operations/operator.rs:898`).

**No operator surface states the boundary.** The re-pricing summary reports a
scanned count, an updated count, and the old and new totals
(`rust/src/operations/operator.rs:716`-`:790`), and no part of it says which
rows were priced under which convention. ADR-0037 decision 5 requires every
figure computed from stored rows to state its boundary.

**The existing regression covers only the canonical row.** The focused test
inserts a row whose stored input count is the uncached input and whose
reported prompt count is larger
(`rust/tests/operations_o007.rs:558`), and asserts the re-priced amount
(`rust/tests/operations_o007.rs:576`-`:580`). No fixture inserts a row
written under the earlier convention.

**Why the original verification did not find this.** The re-pricing
regression inserts a row written under the current convention
(`rust/tests/operations_o007.rs:558`), so the path's assumption is never
contradicted by the only fixture that exercises it. The per-row detection the
path used to carry read a column that nothing writes, so it never fired and
no test could observe it either way. The milestone's deliberate-revert
demonstration reverted the shared derivation, which does not change the
counter the pricing path prices for a canonical row.

## 4. Invariants that must not regress

- A cached token is priced exactly once, whichever convention its row was
  written with.
- An uncached token is never under-priced. A row whose input count never
  contained the cache read must not have that read subtracted from it.
- The tariff, the price snapshots, and the price arithmetic are unchanged.
  This milestone corrects which counter is priced, never what a counter
  costs.
- No stored row is rewritten outside the operator's own explicit apply
  action, and no backfill, per-row marker, or schema change is introduced.
- The operator command's existing output shape, exit codes, and dry-run
  behavior are unchanged.
- No secret, credential, prompt, raw body, or cache key enters a stored row,
  a command output, a log line, or closure evidence.
- The path stays inside this subsystem: no change to the wire kernel, the
  settlement arithmetic, the quota fold, or the tariff.

## 5. Scope

### In scope

- The per-row convention decision the re-pricing path makes, and where that
  decision lives.
- The counter that is priced as regular input.
- The operator surface's statement of the boundary of the figure it reports.

### Explicitly out of scope

- The Anthropic streaming validation and the total-token rule: corrected by
  `plans/implementation/request-admission-wire/012-canonical-usage-boundary-cases.md`.
- The console cache-read share: corrected by the dashboard corrective
  milestone.
- The milestone-identifier and closure-claim governance defects: corrected by
  the planning-governance corrective milestone.
- Any change to the settlement path, the quota fold, the tariff, a price
  snapshot, or the stored counters.
- Any backfill, any stored marker, and any migration. ADR-0037 decision 5
  forbids them here.
- Any change to the public site's published figures.

## 6. Required production changes

- `rust/src/operations/operator.rs`: the re-pricing path must price a row
  under the convention its counters were written with, and the decision must
  be stated once in one owner rather than spread across the pricing code.
  The decision must distinguish, at minimum, an OpenAI-family row written
  before the convention change, an OpenAI-family row written after it, and an
  Anthropic-shaped row in either era, whose stored input count never
  contained the cache read.
- `rust/src/operations/operator.rs`: the decision must read stored facts the
  runtime populates. The provider's reported prompt count and the row's
  upstream protocol are available on the stored row; the raw usage column is
  not, because no code writes it.
- `rust/src/operations/operator.rs`: the request query must select the
  stored facts the decision reads, and the row type must carry them.
- `rust/src/operations/operator.rs`: the re-pricing summary must report how
  many rows were priced under each convention, so an operator can see the
  boundary of the figure instead of inferring it.

## 7. Ordered work packages

### Work package A — One per-row convention decision

Intent: the path states, once, how it decides which convention a stored row
carries.

Required changes:

- Introduce the decision as a named, pure function over the stored facts of
  one row, owned by this subsystem, with the protocol shape and the reported
  prompt count as its inputs.
- The function must return the counter to price as regular input, and must
  never return a negative value.
- The function must be total: every stored row shape maps to a decision, and
  an absent fact maps to a stated default rather than to a guess.

Acceptance evidence:

- A fixture row written before the convention change is priced as though its
  input count contained the cache read.
- A fixture row written after it is priced as though its input count did
  not.
- An Anthropic-shaped fixture row is priced without subtracting a cache read
  it never contained, in both eras.
- A row with no reported prompt count maps to a stated default.

### Work package B — The priced counter follows the decision

Intent: the pricing arithmetic uses the decided counter, and the applied
amount is the corrected amount.

Required changes:

- `price_cost` prices the counter the decision returns, and the cache read
  and the cache write continue to be priced separately at their own rates.
- The applied update writes the corrected amount, and the dry run reports the
  same amount it would apply.
- The fallback estimation path uses the same decided counter, so a row without
  a price snapshot is estimated on the same basis it would be priced.

Acceptance evidence:

- A pre-change row with a cache read is re-priced once, not twice.
- A canonical row's re-priced amount is unchanged from the amount the
  existing regression asserts.
- The dry run and the applied run agree.

### Work package C — The boundary is stated

Intent: the operator can see what the reported figure covers.

Required changes:

- The re-pricing summary reports the number of rows priced under each
  convention, in addition to the counts it already reports.
- The command's help or output names the boundary: rows written before the
  convention change are priced under the convention they were written with.
- The documentation that describes the operator's cost commands states the
  same boundary in one sentence.

Acceptance evidence:

- A dry run over a mixed window reports both convention counts.
- The boundary sentence names the earlier convention and the rows it covers.

## 8. Failure, cancellation, restart, contention semantics

The decision is a pure function over one stored row, so it cannot fail
partially and cannot leave a row half priced. A database error during the
apply transaction rolls the whole update back, because the writes share the
existing transaction; the pre-existing behavior is unchanged. A concurrent
request completing while a re-pricing runs writes its own row under its own
convention, and the re-pricing reads a committed snapshot, so the two never
observe a half-written row. Cancellation during the scan leaves the applied
writes unperformed, because the writes happen after the scan. A restart
changes nothing: the decision reads stored facts, not process state.

## 9. Compatibility and migration

No schema, migration, configuration, protocol, or dependency change. Stored
rows are not rewritten and no per-row marker is added, so ADR-0037 decision 5
holds. The re-priced amount of a row written before the change changes,
because it was wrong before; the amount of a row written after it does not
change. The operator command's output gains a count and a sentence and
changes no existing field's meaning.

## 10. Required tests

- `rust/tests/operations_o007.rs`: the existing canonical-row regression
  still asserts the same amount
  (`rust/tests/operations_o007.rs:576`-`:580`), and a new fixture inserts a
  row written under the earlier convention and asserts that its cached
  tokens are priced once.
- A focused regression for the Anthropic-shaped row in both eras, asserting
  that the cache read is not subtracted from an input count that never
  contained it.
- A focused regression for a row with no reported prompt count, asserting the
  stated default.
- A focused regression asserting that the summary reports the per-convention
  counts.
- A deliberate-revert demonstration: reverting the decision to the current
  unconditional assumption makes the pre-change-row regression fail with the
  doubled amount.
- Rust tests run serial (`--test-threads=1`).

## 11. Required verification commands

```bash
cargo fmt --manifest-path rust/Cargo.toml --all -- --check
cargo clippy --manifest-path rust/Cargo.toml --workspace --all-targets -- -D warnings
cargo test --manifest-path rust/Cargo.toml --test operations_o007 -- --test-threads=1
cargo test --manifest-path rust/Cargo.toml --workspace --all-targets -- --test-threads=1
uv run ruff format --check scripts/ tests/tooling/
uv run ruff check scripts/ tests/tooling/
uv run pytest tests/tooling/ -q --tb=short --maxfail=1
```

The whole workspace suite exceeds a single command window, so run it as one
background command and read the target totals before claiming a pass. Do not
claim commands not actually run in the closure record.

## 12. Documentation updates

- `docs/deployment.md` or the operator-command documentation that describes
  cost recomputation and repair: the boundary sentence.
- `CHANGELOG.md`: the operator re-pricing correction.
- `plans/subsystems/operations-cli-roadmap.md` and `plans/registry.md`:
  the M004 rows, applied in the same commit as the implementation.

## 13. Acceptance criteria

- A row written before the convention change is re-priced with its cached
  tokens counted once.
- A row written after it is re-priced exactly as before this milestone.
- An Anthropic-shaped row is never under-priced in either era.
- The re-pricing summary reports how many rows were priced under each
  convention, and the operator surface states the boundary in one sentence.
- No tariff, price snapshot, settlement amount, quota fold, published figure,
  schema, migration, configuration leaf, dependency, or status code changed.
- The operator command's existing output fields and exit codes are unchanged.

## 14. Stop conditions

Stop and report rather than improvise when: the per-row convention cannot be
decided from facts the runtime actually stores; deciding it would require a
schema migration, a stored marker, or a backfill, which ADR-0037 decision 5
forbids; the correction would change the settlement arithmetic, the quota
fold, the tariff, or a price; the wire kernel would need a new public surface
for the decision; or the work expands into the console, the public site's
figures, or the governance identifiers.

## 15. Closure evidence required

The closure record must carry: the exact implementation commit; the
requirement-to-evidence matrix mapping work packages A, B, and C to the tests
that pin them; the commands above with their results, labelled local or CI;
the deliberate-revert demonstration for the per-row decision, shown failing at
the single point work package A claims; the invariant, security, migration,
and failure reviews; the documentation evidence; the severity-tagged
unresolved findings; the disposition; and the registry and roadmap updates
applied in the same commit.

## 16. Handoff notes

- The decision must read stored facts the runtime populates. The raw usage
  column is declared by migration 0040 and written by nothing; do not build
  the decision on it.
- The Anthropic-shaped case is the one that catches an over-eager
  subtraction: its stored input count never contained the cache read, in
  either era. A rule that subtracts whenever two counters are equal will
  under-price it.
- This path writes to the ledger. Treat the applied amount as a correction
  that must be right, not as a report that can be adjusted later.
- Do not touch the wire kernel, the settlement path, the console, or the
  governance identifiers here; each belongs to its own corrective milestone.
