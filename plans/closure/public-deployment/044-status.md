# Public Deployment Milestone 044 — Closure Status

Status: closed

Source implementation plan:

- `plans/implementation/public-deployment/044-the-statistics-documentation-the-caller-chosen-period-left-stale.md`

Source subsystem roadmap:

- `plans/subsystems/public-deployment-roadmap.md#milestone-44--the-statistics-documentation-the-caller-chosen-period-left-stale`

Repository baseline reviewed: `ad251073` on branch
`feat/routing-exposure-provider-family-correction`.

Implementation commits or pull requests:

- The implementing commit is named in the follow-up commit that records it,
  because a commit cannot carry its own hash. The change set was created from
  `ad251073` on branch `feat/routing-exposure-provider-family-correction`. It
  carries the corrected deployment guide section, the corrected agent
  instruction bullet, the tooling guard, this closure record, the roadmap rows,
  and the registry rows. The untracked `artifacts/` tree and `mock.pid` are
  development artefacts and are not part of the change set.

## 1. Executive finding

Milestone 044 is closed. The two documents that describe the public statistics
page describe the page as it now is: the deployment guide names the eight
admitted periods, the caller-chosen window, the store and granularity each span
reads, the provider share, the geography, and the estimated thirty-day
percentile, and the agent instruction file no longer forbids the feature the
repository ships.

The correction is prose only. No published figure, threshold, store, read
budget, cache, route, query parameter, disclosure boundary, or rendering
changed, and a tooling guard now fails when either document drifts back.

## 2. Requirement-to-evidence matrix

| Requirement | Evidence | Result | Notes |
|---|---|---|---|
| The deployment guide names the eight admitted periods, says the period is chosen by the visitor, and names the provider share, the geography, and the estimated thirty-day percentile | docs/deployment.md:283-313; tests/tooling/test_public_stats_period_documentation.py:130-149 | pass | The section states the closed vocabulary, the `7d` default, the `400` refusal, and the one caller-controlled input. |
| The agent instruction file no longer forbids the caller-chosen period, names the closed vocabulary, and keeps the week-versus-day store rule and the cache-read-share rule | AGENTS.md:168-181; tests/tooling/test_public_stats_period_documentation.py:130-149 | pass | The bullet keeps one definition of the cache read share and never calls it a hit rate. |
| Neither document contradicts the API reference or the served page | docs/api-reference.md:231-257; rust/src/public_stats.rs:69 | pass | The guard derives the admitted vocabulary from the code and compares the two documents against it. |
| The new guard fails against a deliberate violation of each rule it carries | tests/tooling/test_public_stats_period_documentation.py:151-209 | pass | Nine known-bad samples are shown failing, covering a fixed-window claim, a claim that visitors cannot choose, a missing provider share, a missing geography, a missing estimated percentile, an unlisted token, an omitted token, and a contradictory vocabulary. |
| No published figure, route, query parameter, stored state, or configuration leaf changed | The change set carries no runtime file | pass | The change set is two documents and one tooling guard. |
| The full verification matrix passes | The commands in section 4 | pass | Formatting, strict Clippy in both feature sets, the no-default check, the serial workspace suite, and the tooling suite all pass. |

## 3. Production implementation evidence

The public-statistics section of `docs/deployment.md` now describes one
trailing period chosen by the visitor through a native `<select>` in a plain
GET form that submits `?period=<token>`. It names the eight admitted tokens,
the `7d` default, the `400` refusal of an empty, malformed, unknown, or
unlisted token, and states that the period is the only caller-controlled input.
It states which store each span reads and which granularity each span uses,
that the provider share follows an aggregate-backed period and that a
request-backed period publishes none, that the geography follows a
request-backed period and that a country below five requests joins one *Other
countries* row, and that the thirty-day view publishes estimated time-to-first-token
percentiles whose open-band figure is a lower bound the resolution does not
bound. The freshness line no longer says that visitors cannot change the
window, and the chart title names the request-backed and aggregate-backed
series separately.

The public-statistics bullet in `AGENTS.md` states the eight-token vocabulary
and that the period is the page's only caller-controlled input, keeps the rule
that a span of at most twenty-four hours reads `requests` while a longer span
reads `usage_rollups`, keeps the rule that the aggregate store's sum cannot
produce the request-backed day's exact percentiles, narrows the prohibition to
what remains true, and keeps the cache-read-share rule and its single
definition in `public_stats.rs::cache_read_share_pct`.

The guard `tests/tooling/test_public_stats_period_documentation.py` reads both
documents, derives the admitted vocabulary from `rust/src/public_stats.rs`
rather than from a second copy, and asserts that both passages name the same
eight periods, that neither describes a fixed three-window or two-window page,
that neither says the window may not be chosen, that both name the provider
share, the geography, and the estimated percentile, and that neither names a
token outside the closed vocabulary.

## 4. Verification executed

### Commands run

```bash
cargo fmt --manifest-path rust/Cargo.toml --all -- --check
cargo clippy --manifest-path rust/Cargo.toml --workspace --all-targets -- -D warnings
cargo clippy --manifest-path rust/Cargo.toml --workspace --all-targets --no-default-features -- -D warnings
cargo check --manifest-path rust/Cargo.toml --workspace --all-targets --no-default-features
cargo test --manifest-path rust/Cargo.toml --workspace --all-targets -- --test-threads=1
uv run ruff format --check scripts/ tests/tooling/
uv run ruff check scripts/ tests/tooling/
uv run pyright scripts/
uv run pytest tests/tooling/ -q --tb=short --maxfail=1
uv run python scripts/validate_release_docs.py
```

### Results

Executed in this session: formatting, default and no-default strict Clippy, the no-default-features check, Ruff format and check, Pyright, and the release-document validation all passed. The serial Rust workspace suite passed 1,785 tests with 0 failures and 2 ignored across 117 test binaries; the tooling suite reported 459 passed and 1 skipped.

The new guard passed against the corrected documents, and each of its
known-bad samples was shown failing: a fixed-window description, a claim that
visitors cannot choose the window, a missing provider share, a missing
geography, a missing estimated percentile, a token outside the closed
vocabulary, an omitted token, and a contradictory vocabulary.

### Before and after

Before the change, `docs/deployment.md` opened its public-statistics section
with "Public stats publish three fixed windows and use a short-lived
process-local cache" and stated that "no window is caller-controlled", that
"[n]either projection selects a provider, an account, a cost column, a request
identity, or a geography", and that the thirty-day view "carries no
percentile". `AGENTS.md` stated that "Neither window may become
caller-controlled: no query parameter changes a window, a granularity, or a
series bound." After the change, both documents describe the eight admitted
periods, the caller-chosen window, the provider share, the geography, and the
estimated thirty-day percentile, and neither forbids the feature.

## 5. Invariant review

| Invariant | Evidence it still holds |
|---|---|
| No canonical long-term document is edited | The change set touches `docs/deployment.md`, `AGENTS.md`, and one tooling guard; `plans/000-long-term-specification.md`, `plans/001-terminology-and-domain-model.md`, and `plans/002-long-term-roadmap.md` are untouched |
| No published figure, threshold, store, read budget, cache, route, query parameter, disclosure boundary, or rendering changes | The change set carries no runtime file |
| The documentation keeps the disclosure boundary, the one-percent provider rule, the five-request geography minimum, the five-member minimum, the refusal of cost per session, the single-origin rule, and the script-free surface | docs/deployment.md:283-313 |
| `AGENTS.md` keeps its role as an index of the conventions agents miss and does not grow deep-dive detail or a copy of the API reference | AGENTS.md:168-181 |
| The cache-read-share rule keeps its single definition and its existing wording in both documents | AGENTS.md:179-181; docs/deployment.md:305-307 |
| The two documents do not contradict each other or `docs/api-reference.md` | tests/tooling/test_public_stats_period_documentation.py:130-149; docs/api-reference.md:231-257 |

## 6. Failure and recovery review

Not applicable in the runtime sense. The milestone edits prose and adds a
tooling guard; it changes no concurrent state, no restart path, and no
recovery. The guard reads repository files at test time and is bounded by the
files' sizes.

## 7. Migration and compatibility review

No migration, no configuration leaf, no stored state, no protocol, and no
runtime behaviour. An operator who follows `docs/deployment.md` after this
milestone is told what the running instance does.

## 8. Security review

The two documents continue to name the disclosure boundary, and no credential,
secret, token, or internal host is added to either. The guard reads two
tracked documents and one source file; it holds no credential and makes no
network call.

## 9. Documentation and operations

The deployment guide's public-statistics section and the agent instruction
file's public-statistics bullet are corrected in place, and the tooling guard
keeps them from drifting back. The guard is shown failing against a
deliberate violation of each rule it carries. No operator command, no
configuration setting, and no restart procedure is added for period selection.

## 10. Unresolved findings

No findings remain outstanding for M044.

| Severity | Finding | Impact | Required action |
|---|---|---|---|
| low | The deployment guide and the agent instruction file described a page that no longer existed: three fixed windows, no caller-chosen window, no provider share, no geography, and no thirty-day percentile. | An operator following the guide, and an agent obeying the instruction file, were both told that the repository did not ship the feature it ships. | Resolved by this milestone: both documents describe the shipped page, and a tooling guard keeps them from drifting back. |

## 11. Roadmap disposition

Milestone 044 closes. The two documents that describe the public statistics
page describe the shipped page, and the guard that keeps them honest is in
place. No published figure, route, query parameter, stored state, or
configuration leaf changed. Roadmap row 44 reads `closed`, and the
implementation plan status is `implemented`.

## 12. Registry updates

Applied in the same commit as this record:

- `plans/registry.md`: the milestone's row in the dependency-ready
  implementation plans table, with the status `implemented`; its row in the
  recently closed table; the public deployment subsystem row's closed range,
  which now reads M011–M044; the most-recently-closed summary line, which now
  names this milestone; and a dated registration paragraph for this milestone.
- `plans/subsystems/public-deployment-roadmap.md`: milestone 44's row in the
  milestone status table, which reads `closed`.
- `plans/implementation/public-deployment/044-the-statistics-documentation-the-caller-chosen-period-left-stale.md`:
  the plan, whose status is `implemented`.
