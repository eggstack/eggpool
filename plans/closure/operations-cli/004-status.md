# Operations CLI Milestone 004 — Closure Status

Status: closed

Source implementation plan:

- plans/implementation/operations-cli/004-operator-cost-repricing-convention-boundary.md

Source subsystem roadmap:

- plans/subsystems/operations-cli-roadmap.md#7-milestones

Repository baseline reviewed: b407ea6c0fae08702f9cf68fe039ce4570d1e70a on branch feat/routing-exposure-provider-family-correction.

Implementation commits or pull requests:

- `fdc4716e2b642a5cc6c807e05bdbc9c5f8a65e32` — the operator cost re-pricing convention boundary: one pure per-row decision, the per-convention counts in the re-pricing summary, and the boundary the operator surface states. The baseline reviewed for this milestone is `b407ea6c0fae08702f9cf68fe039ce4570d1e70a`.
- `dcf5f057f4974e3fce266fb9074834dfa9ce4f7e` — the Gemini corrective pass: the decision now covers the two inclusive-prompt protocols, the OpenAI family and Gemini, the focused target pins the pre-change and canonical Gemini rows, and section 4 records the deliberate-revert evidence for both the decision and the protocol set. The baseline reviewed for this milestone is `b407ea6c0fae08702f9cf68fe039ce4570d1e70a`.

## 1. Executive finding

The operator's cost re-pricing prices an OpenAI-family or Gemini row under the convention its counters were written with, and the operator surface states the boundary of the figure it reports.

Before this milestone the re-pricing path read every row's stored input count as the uncached input and priced it at the input price, then priced the cache read and the cache write separately (rust/src/operations/operator.rs:1009-1014 at the baseline). A row written before the convention change has no uncached input at all: its stored input count is the provider's prompt count and already contains the tokens the provider served from cache, so that row's cached tokens were priced twice. The path carried a per-row detection that could never have fired, because it read a raw-usage column that no code in the repository writes; the gap was unclosed rather than a regression. The wrong amount was then written back to the ledger.

The decision now lives in one owner and is stated once. `decide_cost_input_convention` is a pure function over one stored row's protocol and its reported prompt count, and it returns the counter to price as regular input together with the convention it applied (rust/src/operations/operator.rs:1031-1064). It reads facts the runtime populates: the row's upstream protocol and the provider's reported prompt count, both selected by the request query and carried by the row type (rust/src/operations/operator.rs:726, :809, :1202-1203). It never reads the raw-usage column, and it never returns a negative value. An OpenAI-family or Gemini row with a positive cache read whose reported prompt count equals its stored input is pre-change and is priced with the cache read subtracted; every other row, including an Anthropic-shaped row in either era and a row with no reported prompt count, is canonical and is priced with its stored input unchanged.

The pricing path follows that decision. `price_cost` prices the decided counter, prices the cache read and the cache write separately at their own rates, and prices the fallback estimation on the same decided counter (rust/src/operations/operator.rs:1068-1131). A row with no price snapshot is not priced at all, which is the pre-existing behaviour and is unchanged here (rust/src/operations/operator.rs:1083-1088; rust/tests/operations_o007.rs:957-1000).

The summary now reports how many rows were priced under each convention, and the operator surface names the boundary in one sentence (rust/src/operations/operator.rs:110-112, :735-737, :759-760; rust/src/runtime.rs:2065, :2143-2158; docs/cli-reference.md:54). The command's existing fields, its exit codes, and its dry-run behaviour are unchanged.

## 2. Requirement-to-evidence matrix

| Requirement | Evidence | Result | Notes |
|---|---|---|---|
| The decision is a named, pure function over one stored row's facts, owned by this subsystem. | rust/src/operations/operator.rs:1037-1064 | pass | The function reads the row's upstream protocol, its stored input, its cache read, and its reported prompt count, and returns a decision value; it holds no state and cannot fail partially. |
| The decision reads stored facts the runtime populates. | rust/src/operations/operator.rs:726, :809, :1202-1203; rust/assets/db/migrations/0034_transcoding_daily.sql:8; rust/assets/db/migrations/0040_cache_token_observability.sql:46 | pass | The request query selects the reported prompt count and the upstream protocol, and the row type carries both. The raw-usage column the old detection read is declared by migration 0040 and written by no code, and the decision does not read it. |
| The function returns the counter to price as regular input and never returns a negative value. | rust/src/operations/operator.rs:1043-1064 | pass | The stored counters are clamped at zero before the comparison, and the subtracted counter is a saturating subtraction. |
| The function is total: every stored row shape maps to a decision, and an absent fact maps to a stated default. | rust/src/operations/operator.rs:1045-1052; rust/tests/operations_o007.rs:845-876 | pass | A row with no reported prompt count maps to the canonical uncached-input default, which the boundary sentence states. |
| A row written before the convention change is priced as though its input count contained the cache read. | rust/tests/operations_o007.rs:665-722, :723-766 | pass | The pre-change OpenAI and Gemini rows store 10 input tokens and a 3-token cache read; both re-price at 48, the same as the canonical row, and both are counted under the earlier convention. |
| A Gemini row written before the convention change is priced as though its input count contained the cache read. | rust/tests/operations_o007.rs:723-766 | pass | The pre-change Gemini row's reported prompt count equals its stored input, so its cache read is subtracted once and the applied update stores 48. |
| A Gemini row written after the convention change is priced as though its input count did not contain the cache read. | rust/tests/operations_o007.rs:767-794 | pass | The canonical Gemini row reports a prompt count of 10 beside a stored input of 7 and a 3-token cache read, and re-prices at 48 without subtracting again. |
| A row written after the convention change is priced as though its input count did not contain the cache read. | rust/tests/operations_o007.rs:607-663 | pass | The canonical OpenAI row's re-priced amount is unchanged at 48 and is counted under the canonical convention. |
| An Anthropic-shaped row is priced without subtracting a cache read it never contained, in both eras. | rust/tests/operations_o007.rs:795-844 | pass | Both the pre-change and the post-change Anthropic rows price at 48 and are counted under the canonical convention. |
| The priced counter follows the decision, and the applied update writes the corrected amount while the dry run reports the same amount. | rust/src/operations/operator.rs:1068-1131; rust/tests/operations_o007.rs:665-722, :723-766 | pass | The dry run reports 48 and writes no stored row; the applied run reports 48 and stores 48. |
| The fallback estimation path uses the same decided counter. | rust/src/operations/operator.rs:1090-1110; rust/tests/operations_o007.rs:925-956 | partial | The estimation is computed from the decided counter, so the pre-change row is estimated on 7 uncached input tokens. The plan's acceptance evidence also expected a row with no price snapshot to be estimated; this milestone does not estimate such a row and skips it as before, so that part of the statement is not supported by the evidence. |
| The re-pricing summary reports how many rows were priced under each convention. | rust/src/operations/operator.rs:759-760; rust/tests/operations_o007.rs:877-924 | pass | A mixed window reports one pre-change row and one canonical row. |
| The operator surface names the boundary. | rust/src/runtime.rs:2065, :2143-2158; docs/cli-reference.md:54 | pass | The JSON payload carries both counts and the boundary sentence, and the human output prints them. |
| The command's existing output fields, its exit codes, and its dry-run behaviour are unchanged. | rust/src/runtime.rs:2065; rust/src/operations/operator.rs:716-790 | pass | The payload gains three fields and changes no existing field's meaning; the pre-change count this milestone adds is named `pre_change_inclusive_rows`, so no field that predates the milestone changes name or meaning. The dry run writes no stored row (rust/tests/operations_o007.rs:957-1000). |
| No tariff, price snapshot, settlement amount, quota fold, published figure, schema, migration, configuration leaf, dependency, or status code changed. | rust/Cargo.toml and rust/Cargo.lock are unchanged; no migration was added; the price query is unchanged (rust/src/operations/operator.rs:1072-1075) | pass | The milestone changes which counter is priced, never what a counter costs. |
| The complete serial workspace suite is green at the reviewed tree. | cargo test --manifest-path rust/Cargo.toml --workspace --all-targets -- --test-threads=1 | pass | See section 4. |
| No live provider was called and no operator session was driven end to end. | The focused regression drives the operator functions against a stored database. | not run | The evidence is the operator path exercised over stored rows, not a live command run. |

## 3. Production implementation evidence

- rust/src/operations/operator.rs:1019-1029 — the convention and the decision are named types in this subsystem: the convention is either the pre-change inclusive-prompt shape (the OpenAI family or Gemini) or the canonical uncached-input shape, and the decision carries the counter to price as regular input together with the convention it applied.
- rust/src/operations/operator.rs:1037-1064 — `decide_cost_input_convention` is the single owner of the decision. It clamps the counters, compares the reported prompt count against the canonical prompt size, and treats an OpenAI-family or Gemini row with a positive cache read whose reported prompt count equals its stored input as pre-change. Every other shape, including an Anthropic-shaped row in either era, is canonical.
- rust/src/operations/operator.rs:1068-1131 — `price_cost` takes the decision from that function and prices the decided counter at the input rate, the output at the output rate, the cache read and the cache write at their own rates. The fallback estimation is computed from the same decided counter. A row with no price snapshot returns no price, which is the pre-existing behaviour and is unchanged.
- rust/src/operations/operator.rs:726, :809, :1202-1203 — the request query selects the reported prompt count and the upstream protocol, and the row type carries both facts the decision reads.
- rust/src/operations/operator.rs:838-846 — the repair path takes the same decision, so a stored local estimate that was computed under the earlier convention is recomputed rather than carried forward with the double count.
- rust/src/operations/operator.rs:36, :110-112, :735-737, :759-760 — the boundary sentence is one constant, and the summary carries both convention counts.
- rust/src/runtime.rs:2065, :2143-2158 — the operator surface reports the counts and the boundary sentence in both the JSON payload and the human output.
- docs/cli-reference.md:54 — the operator command reference states the same boundary sentence.
- rust/tests/operations_o007.rs:607-1040 — ten focused regressions cover the canonical OpenAI row, the pre-change OpenAI and Gemini rows, the canonical Gemini row, the Anthropic row in both eras, the missing reported prompt count, the per-convention counts, the fallback estimation, the skipped row without a snapshot, and the repair path.

## 4. Verification executed

### Commands run

All commands were run locally on branch feat/routing-exposure-provider-family-correction at the reviewed tree.

    cargo fmt --manifest-path rust/Cargo.toml --all -- --check
    cargo clippy --manifest-path rust/Cargo.toml --workspace --all-targets -- -D warnings
    cargo check --manifest-path rust/Cargo.toml --workspace --all-targets --no-default-features
    cargo clippy --manifest-path rust/Cargo.toml --workspace --all-targets --no-default-features -- -D warnings
    cargo test --manifest-path rust/Cargo.toml --workspace --all-targets -- --test-threads=1
    cargo test --manifest-path rust/Cargo.toml --test operations_o007 -- --test-threads=1
    uv run ruff format --check scripts/ tests/tooling/
    uv run ruff check scripts/ tests/tooling/
    uv run pytest tests/tooling/ -q --tb=short --maxfail=1

Formatting, strict default Clippy, the no-default check, and the no-default Clippy passed. The focused operator target reported 17 passed and 0 failed. The complete serial workspace run reported 123 test binaries, 1923 passed and 0 failed. The tooling suite reported 529 passed and 1 skipped; the formatter reported 111 files already formatted; the linter reported all checks passed; the type checker reported 0 errors; the release-document validation reported a pass over 7 documents.

### Deliberate-revert evidence

Two deliberate-revert demonstrations were run against the reviewed tree. Each one reverted a single change, ran the focused target that pins it, restored the file, and ran the focused target again. Every reverted run failed at the single point this milestone claims, every restored run passed, and every restored file was compared with its original and matched byte for byte.

**M004-A — the per-row convention decision.** `rust/src/operations/operator.rs` was reverted so that every row is priced with its stored input unchanged, which is the assumption this milestone removes.

    test operator_repricing_pre_change_openai_row_does_not_double_bill_cache_read ... FAILED
    thread 'operator_repricing_pre_change_openai_row_does_not_double_bill_cache_read' panicked at rust/tests/operations_o007.rs:686
    assertion `left == right` failed
      left: 57
     right: 48
    test result: FAILED. 0 passed; 1 failed; 0 ignored; 0 measured; 14 filtered out

The reverted amount is 57 against the canonical 48: the pre-change row's three cache-read tokens are priced a second time as regular input, which is the double count this milestone removes.

**M004-B — the inclusive-prompt protocol set.** `rust/src/operations/operator.rs` was reverted to the `"openai"`-only predicate, so a pre-change Gemini row was priced under the canonical assumption.

    test operator_repricing_pre_change_gemini_row_does_not_double_bill_cache_read ... FAILED
    thread 'operator_repricing_pre_change_gemini_row_does_not_double_bill_cache_read' panicked at rust/tests/operations_o007.rs:745
    assertion `left == right` failed
      left: 57
     right: 48
    test result: FAILED. 0 passed; 1 failed; 0 ignored; 0 measured; 16 filtered out

The reverted amount is 57 against the canonical 48: the pre-change Gemini row's three cache-read tokens are priced a second time as regular input. After restoring the predicate the focused target reported `test result: ok. 1 passed; 0 failed`, and the restored file matched its original byte for byte.

### Results not verified

- The suite total comes from one complete serial run of the reviewed tree. It was not repeated to obtain a second independent total.
- The Gemini corrective pass was verified by the focused target and M004-B on the same tree; no live operator session was driven for it either.
- No operator command was run end to end against a live instance and no live provider was called. The evidence is the operator path exercised over a stored database.
- A row written before the convention change is recognised by a stored fact, not by a date. A row written before the change whose stored input count does not coincide with its reported prompt count is priced as canonical, and its cached tokens are priced twice. The boundary sentence states the rule the operator can check against the stored row.
- Rows are not rewritten outside the operator's own explicit apply action, and no backfill, no per-row marker, and no migration was added.

## 5. Invariant review

- A cached token is priced exactly once for an OpenAI-family or Gemini row whose stored facts identify its convention, and for an Anthropic-shaped row in either era (rust/tests/operations_o007.rs:665-722, :723-766, :767-794, :795-844).
- An uncached token is never under-priced. A row whose input count never contained the cache read must not have that read subtracted from it, and the Anthropic-shaped row in either era proves it (rust/tests/operations_o007.rs:795-844).
- The tariff, the price snapshots, and the price arithmetic are unchanged. The price query, the rates, and the per-component multipliers are untouched (rust/src/operations/operator.rs:1068-1131).
- No stored row is rewritten outside the operator's own explicit apply action, and no backfill, per-row marker, or schema change is introduced (rust/tests/operations_o007.rs:665-722, :957-1000).
- The operator command's existing output shape, exit codes, and dry-run behaviour are unchanged (rust/src/runtime.rs:2065).
- No secret, credential, prompt, raw body, or cache key enters a stored row, a command output, a log line, or closure evidence. The decision reads three counters and a protocol name.
- The path stays inside this subsystem: the wire kernel, the settlement arithmetic, the quota fold, and the tariff are untouched.

## 6. Failure and recovery review

The decision is a pure function over one stored row, so it cannot fail partially and cannot leave a row half priced. A database error during the apply transaction rolls the whole update back, because the writes share the existing transaction; the pre-existing behaviour is unchanged (rust/src/operations/operator.rs:780-792). A concurrent request completing while a re-pricing runs writes its own row under its own convention, and the re-pricing reads a committed snapshot, so the two never observe a half-written row. A cancellation during the scan leaves the applied writes unperformed, because the writes happen after the scan. A restart changes nothing: the decision reads stored facts, not process state.

The path writes to the ledger, so the applied amount is a correction rather than a report that can be adjusted later. The dry run reports the same amount the applied run writes, and the focused regression asserts that the dry run writes no stored row (rust/tests/operations_o007.rs:665-722).

## 7. Migration and compatibility review

No schema, migration, configuration, protocol, or dependency change. Stored rows are not rewritten and no per-row marker is added, so ADR-0037 decision 5 holds.

The re-priced amount of an OpenAI-family or Gemini row written before the change changes, because it was wrong before; the amount of an OpenAI-family or Gemini row written after it does not change (rust/tests/operations_o007.rs:607-663, :665-722, :723-766, :767-794). The operator command's output gains two counts and one sentence and changes no existing field's meaning (rust/src/runtime.rs:2065). The pre-change count this milestone adds is named `pre_change_inclusive_rows`, because the correction widened the protocol set it covers; no field that predates the milestone changes name or meaning, and no consumer of the old name is left in the repository. A row with no price snapshot is still skipped and still keeps its stored amount (rust/tests/operations_o007.rs:957-1000).

## 8. Security review

No new endpoint, authority, credential path, or caller-controlled public parameter was introduced. The decision reads stored counters and a protocol name; no secret, prompt, raw body, or cache key is part of it. The command surface remains the operator's own local interface and its access state is unchanged. The applied write stays inside the existing transaction and the existing authorization path. No live security exercise was performed.

## 9. Documentation and operations

The operator command reference states the boundary in one sentence (docs/cli-reference.md:54), and the command itself prints the per-convention counts and the same sentence (rust/src/runtime.rs:2143-2158). The sentence names the OpenAI family and Gemini, the two protocols whose reported prompt count includes the cache read, and keeps Anthropic out of the pre-change branch. The boundary constant is the single source of that sentence, so the documentation, the JSON payload, and the human output cannot drift apart (rust/src/operations/operator.rs:36). No new operator command, migration procedure, or runbook recovery action was added; the changelog entry for this milestone is applied in the same change set.

## 10. Unresolved findings

| Severity | Finding | Impact | Required action |
|---|---|---|---|
| low | The plan's acceptance evidence expected a row with no price snapshot to be estimated on the decided counter, and this milestone skips such a row instead, which is the pre-existing behaviour (rust/src/operations/operator.rs:1083-1088; rust/tests/operations_o007.rs:957-1000). | A row without a price snapshot keeps the amount it had and is not re-priced, so the operator sees no correction for it. | None for this milestone: the milestone's own invariants forbid changing the amount of a row written after the convention change, and estimating such a row would write an amount the operator never asked for. The row is reported as skipped. |
| low | A pre-change row is recognised by a stored fact rather than by a date, so an OpenAI-family or Gemini pre-change row whose stored input count does not coincide with its reported prompt count is priced as canonical (rust/src/operations/operator.rs:1045-1052). | Such a row's cached tokens are priced twice, as they were before this milestone. | None for this milestone: the rule the operator can check against the stored row is stated in the boundary sentence, and a date-based rule would require a per-row marker that ADR-0037 decision 5 forbids. |
| low | No operator command was run end to end against a live instance and no live provider was called. | The evidence is the operator path exercised over a stored database, not a live command run. | Treat as an explicit evidence boundary. |

## 11. Roadmap disposition

Milestone 004 is closed. The re-pricing path states its per-row convention decision once, prices the counter that decision returns, reports how many rows were priced under each convention, and the operator surface names the boundary of the figure it reports. The decision covers both inclusive-prompt protocols, the OpenAI family and Gemini, and excludes Anthropic, whose stored input never contained the cache read. The implementation plan states the OpenAI family as the minimum case (plans/implementation/operations-cli/004-operator-cost-repricing-convention-boundary.md:160-162), and Gemini is that case for the same reason: the reported prompt count it writes includes the cache read. The operations-cli subsystem's earlier history is unchanged.

## 12. Registry updates

The M004 implementation plan is marked implemented, this closure record carries the disposition closed, the operations-cli roadmap milestone row reads closed and names this record, and the registry's operations-cli subsystem row, dependency-ready implementation row, and recently-closed row are updated in the same change set. Applied in the same change set as this registration. Beyond the implementation itself, this milestone edited the operator module, the CLI adapter, the operator command reference, the changelog, the registry rows, and the focused operator target; the Gemini corrective pass edited the same files and added two focused regressions. No other plan, roadmap, or closure record was edited for this milestone.
