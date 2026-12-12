You are implementing the **public statistics surface** for public-deployment milestones M035, M036, M037, M038, M040, M041 and M043 in the EggPool Rust repository. The data layer and the M042 route family are landing in parallel; you own only the rendering.

## Repository

- Path: `/Users/davidbowman/projects/gorouter/.worktrees/feat-auto-20261114-af958a2f`
- Branch: `feat/routing-exposure-provider-family-correction` (do NOT change branches)
- Read `AGENTS.md` first — it is authoritative for conventions.

## Authority documents (read fully before writing code)

1. `plans/adrs/ADR-0031-a-caller-chosen-statistics-window.md` — the period record (binding).
2. `plans/adrs/ADR-0032-the-public-statistics-disclosure-family.md` — the disclosure family (binding; decisions 1-7).
3. `plans/adrs/ADR-0034-a-latency-distribution-for-the-thirty-day-window.md` — the distribution record (binding).
4. `plans/implementation/public-deployment/035-*.md`, `036-*.md`, `037-*.md`, `038-*.md`, `040-*.md`, `041-*.md`, `043-*.md` — the milestone plans (§6 required production changes, §10 required tests, §13 acceptance criteria).
5. `artifacts/m035-visual/surface-design.md` — the integrator's resolved reading of which window owns which figure. Follow it exactly.

## What already exists (read it; do not rewrite it)

`rust/src/public_stats.rs` already carries:

- `PUBLIC_PERIODS: [&str; 8] = ["1h","6h","12h","24h","2d","7d","14d","30d"]`
- `PublicPeriod` (OneHour … Month) with `token()`, `from_token()` (a total parser returning `PublicPeriodError::{Empty, Malformed, Unknown, OutOfRange}`), `span()`, `is_request_backed()`, `default_period()` (=`Week`)
- `PublicPeriodSource`, `PublicPeriodGranularity`, `PublicPeriodTotals`, `PublicPeriodModel`, `PublicPeriodSeriesPoint`, `PublicMemberCount`, `PublicWeeklyRetention`, `PublicProviderShare`, `PublicAuthorShare`, `PublicGeographyShare`, `PublicLatencyPercentiles`, `PublicPeriodStats`
- `pub async fn cached_for_period(database: &Database, period: PublicPeriod, model_authors: &BTreeMap<String, String>) -> Result<PublicPeriodStats, ...>` and the unchanged `pub async fn cached(database) -> Result<PublicStats, ...>`
- `pub fn latency_histogram_percentiles(buckets: &[i64; LATENCY_BUCKET_COUNT]) -> Option<PublicLatencyPercentiles>`
- `pub fn share_pct`, `pub fn cache_read_share_pct`, `pub fn change_pct`

A separate worker is adding, in the same module, exactly this contract (it may not be present yet — check before you use it, and if it is absent, report it rather than adding it):

```rust
pub struct PublicBenchmark { pub name: String, pub score: f64, pub source: String, pub observed_at: String, pub observed_age: String }
pub struct PublicModelBenchmarks { pub model_id: String, pub benchmarks: Vec<PublicBenchmark>, pub sources_hidden: bool }
pub async fn public_benchmarks(database: &Database, model_ids: &[String], hidden_sources: &BTreeSet<String>) -> Vec<PublicModelBenchmarks>
```

## Objective

Replace the statistics page's three-window radio group with the caller-chosen period, and publish the ADR-0032 disclosure family and the ADR-0034 distribution on the same page.

### 1. The period control (ADR-0031 decision 7)

- A native `<select name="period">` inside a plain `<form method="get" action="/site/stats">` with a submit button. No script, no fragment, no stored setting, no configuration leaf.
- The eight options are the closed vocabulary, with the labels "Last hour", "Last 6 hours", "Last 12 hours", "Last 24 hours", "Last 2 days", "Last 7 days", "Last 14 days", "Last 30 days". The selected option carries `selected`.
- The handler reads exactly one query parameter named `period` (add a small `Deserialize` struct of your own in `rust/src/server/public_site.rs`; the console's `PeriodQuery` is a different, operator-facing type and must not be reused).
- No `period` parameter -> the default `7d`.
- A supplied but empty, malformed, unknown, or out-of-range token is **refused**: publish no figure and answer `400` with the page shell and a short note saying the period was not understood. Never coerce a refused token to the default.
- The period is the only caller-controlled input on the page. No other query parameter may change the window, the granularity, or the series bound.
- When the visitor supplied a period, the page names it and states that the visitor chose it.

### 2. The selected window's figures

- Read `cached_for_period(&state.database, period, &config.public_stats.model_authors)` where `config` is `lease.generation().config()` (the published generation's config — the existing handlers reach it through `state.runtime.acquire().await`).
- Render the selected window's totals, its busiest models (bound twenty-five), and its series: hourly for a period of at most 24 hours, daily for a longer one.
- The page shows **one** window at a time. The three periods the page publishes today (`24h`, `7d`, `30d`) stay in the vocabulary and keep their current figures exactly — the same store, the same numbers.
- The existing metric control (the native radio group over the four published metrics) and the server-rendered inline SVG chart stay; adapt them to the selected period's series and keep the cross-highlight behaviour.
- The read budget, the cache and the failed-read degradation are unchanged: a failed read degrades exactly as `site_stats` does today (figures omitted with the same kind of note), never a panic.

### 3. The disclosure family panels (ADR-0032)

Follow `artifacts/m035-visual/surface-design.md` exactly. Each panel states its own window and carries a one-sentence definition:

- **Unique members** — trailing 24 hours; `COUNT(DISTINCT user_id)`; NULL shared-key identities excluded and the exclusion stated; fewer than five -> withheld, with the reason, never shown as zero.
- **Weekly retention** — trailing 30 days, cohort = the first seven days anchored on each member's first request; the panel states the cohort size and the window; a cohort smaller than five -> withheld with the same reason.
- **Provider share** — the selected period, **only when the period is aggregate-backed** (2d, 7d, 14d, 30d); a percentage of that window's requests; a provider below one percent is aggregated into one "Other providers" row; exactly one percent may be named.
- **Author share** — the selected period, always; the operator-configured mapping applied in the projection; a model without a mapping contributes to one "Unmapped models" row and is never assigned an author by inference; the panel states that the mapping is operator-set.
- **Geography** — the selected period, **only when the period is request-backed** (1h, 6h, 12h, 24h); country granularity only; a country with fewer than five requests in the window is aggregated into one "Other countries" row.
- **Benchmark scores** — its own panel, never inside the traffic figures; every score names the party that produced it and states the age of the observation; the panel says it is a third party's evaluation and not a measurement of this instance's traffic; a model whose operator hid its benchmark sources publishes no score; a model with no metadata publishes the empty state, not a placeholder.

### 4. The latency distribution (ADR-0034)

- The estimated p50 and p99 appear **under the thirty-day window heading**, with the histogram's widest bucket stated as the resolution, and the page saying the figure is an estimate whose true value is at or below the published bound.
- The exact p50 and p99 of the request-backed day appear **under the twenty-four-hour window heading**, unchanged.
- The two are never blended and never shown under the same heading.
- A window whose histogram holds no observations publishes neither p50 nor p99 and names the absence of histogram observations as the reason, rather than publishing zero.

### 5. Cost per session

M039 is **refused** by ADR-0032 decision 5. Publish no cost figure, and state no session definition, currency, unit, or rounding rule. Do not add a cost panel.

### 6. The methodology block

The existing methodology block states one sentence per published figure. Extend it so that **every** published figure on the page has its own one-sentence definition, including each new panel and the distinction between an exact and an estimated percentile. Keep the existing sentences for the figures that keep their meaning.

## Files you own (exclusive)

- `rust/src/server/public_site.rs` — the handlers and the render functions.
- `rust/src/public_site.rs` — `SITE_CSS`, the public pixel design system; add the styles the new markup uses.
- `rust/tests/public_site_stats_period.rs` — NEW integration test target.

Rust test targets are auto-discovered — do **not** add a `[[test]]` entry to `rust/Cargo.toml`.

A parallel worker owns `rust/src/server/middleware.rs` and `rust/src/server/mod.rs` (the M042 route family) — do not edit them. Another worker owns `rust/src/public_stats.rs` and `rust/src/db/repositories.rs` (the M041 benchmark projection) — read them, do not edit them. Also do not edit: `rust/src/config.rs`, `rust/src/config_reload_policy.rs`, `rust/src/lib.rs`, `rust/src/public_latency.rs`, `rust/src/public_geo.rs`, `rust/src/operations/metrics.rs`, `rust/src/server/inference.rs`, `rust/src/server/auth.rs`, `rust/src/coordinator/publication.rs`, `rust/src/db/hot_statements.rs`, `rust/Cargo.toml`, `rust/Cargo.lock`, and everything under `plans/`, `docs/`, `architecture/`, `AGENTS.md`, `tests/tooling/`.

## Hard invariants (a violation fails the milestone)

- The public surface stays **server-rendered and script-free**: no client program, no third-party asset, no web font, no inline event handler, no `data:` URL asset. The public content security policy is unchanged.
- **No new colour outside the projected palette roles.** Use the existing palette-role CSS variables / `public_palette_css` mechanism; do not hard-code a hex colour. Any new class the markup uses must be styled (the repository's tooling guard checks that).
- Any animation rule stays inside `@media (prefers-reduced-motion: no-preference)`.
- The select and the submit control meet the accessible target floor (a 44px minimum height) and show a visible focus style.
- No account, credential, cost, byte count, error text, request identity, or member reaches the page.
- One origin supplies every absolute public URL: the declared origin only, never a reflected `Host` header.
- Do not log or persist credentials, prompts, raw bodies, cache keys, or member identities.
- Keep `server/*` thin: no coordinator retries, no finalization, no outbound probes.
- Strict Clippy (`-D warnings`) is an invariant — no baseline allowlist; narrow justified allows only. Rust tests must run serial (`--test-threads=1`).

## Required tests

In `rust/tests/public_site_stats_period.rs` (and/or unit tests beside the render functions) cover at minimum:
- the page carries a native select inside a plain GET form that submits `?period=<token>`, with no script;
- the eight vocabulary tokens are the only options;
- no parameter selects the default window (7d);
- a supplied period changes the published figures and the page names it and states the visitor chose it;
- an empty, malformed, unknown, and out-of-range period each publish no figure and answer 400;
- a period of at most 24 hours publishes an hourly series and a longer one a daily series;
- the distinct-member figure is withheld below five members, and the shared-key exclusion is stated;
- the retention figure is withheld below a five-member cohort;
- a provider below one percent is aggregated and exactly one percent may be named;
- an unmapped model contributes to one "Unmapped models" row;
- a country below five requests is aggregated into one "Other countries" row;
- the estimated percentile appears under the thirty-day heading with its resolution, the exact percentile under the twenty-four-hour heading, and never under the same heading;
- an empty histogram publishes no percentile and names the reason;
- no cost figure and no session definition appear anywhere on the page;
- the response keeps the script-forbidding content security policy;
- the read budget and the failed-read degradation behave as before.

## Verification you must run before reporting

Use your own target directory so you do not block other workers:

```
export CARGO_TARGET_DIR=/tmp/eggpool-w8
cargo fmt --manifest-path rust/Cargo.toml --all
cargo clippy --manifest-path rust/Cargo.toml --workspace --all-targets -- -D warnings
cargo clippy --manifest-path rust/Cargo.toml --workspace --all-targets --no-default-features -- -D warnings
cargo test --manifest-path rust/Cargo.toml --test public_site_stats_period -- --test-threads=1
cargo test --manifest-path rust/Cargo.toml --lib -- --test-threads=1
```

If a failure is caused by a concurrent edit in a file you do not own, report it as blocked-by-peer rather than editing that file.

## Rules

- **Do not run any mutating git command.** No `git add`, `git commit`, `git checkout`, `git stash`, `git reset`. The integrator commits.
- Do not create documentation or plan files.

## Final report (the deliverable contract)

Return a compact report with:
1. The exact files you changed and the markup structure you produced.
2. The exact public API you consumed from `rust/src/public_stats.rs` and `rust/src/config.rs`.
3. How the period is read, parsed, and refused, and what status a refused period answers.
4. Which window owns which published figure, and how each threshold is applied.
5. The exact commands you ran and their pass/fail results, including test counts.
6. Any API you needed that did not exist (report it; do not add it), and any invariant you could not hold, and why.
