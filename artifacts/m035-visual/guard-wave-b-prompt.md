You are revising the repository's **tooling guards** for the **public statistics surface** of the public-deployment milestones M035-M043 in the EggPool repository.

## Repository

- Path: `/Users/davidbowman/projects/gorouter/.worktrees/feat-auto-20261114-af958a2f`
- Branch `feat/routing-exposure-provider-family-correction` — do NOT change branches.
- Read `AGENTS.md` first — it is authoritative.

## Context

Four decision records were accepted and the implementation has landed (uncommitted):

- `plans/adrs/ADR-0031-a-caller-chosen-statistics-window.md` — the caller-chosen period.
- `plans/adrs/ADR-0032-the-public-statistics-disclosure-family.md` — the disclosure family.
- `plans/adrs/ADR-0033-the-public-model-and-comparison-pages.md` — the bounded public model route family.
- `plans/adrs/ADR-0034-a-latency-distribution-for-the-thirty-day-window.md` — the latency distribution.

Read all four. They are the authority for every invariant below.

The surface implementation lives in `rust/src/server/public_site.rs` (the handlers and the render functions) and `rust/src/public_site.rs` (`SITE_CSS`). Read the landed markup and the landed stylesheet before writing a guard — **your guards must describe what the implementation actually does**, and where the implementation is wrong against a decision record, report it rather than encoding the wrong behaviour.

## Your scope — tooling layer only

**You own these files and no others:**
- `tests/tooling/test_public_stats_windows.py` (revise)
- `tests/tooling/test_public_stats_interaction.py` (revise)
- `tests/tooling/test_public_site_surface.py` (revise)
- `tests/tooling/test_registration_surface.py` (revise — the route census it
  asserts is stale: the two new model routes make the mounted public path
  count eight, not six)
- New guard file(s) of your choosing under `tests/tooling/` (name them descriptively)

**Do NOT touch:** any Rust source, `plans/`, `docs/`, `architecture/`, `AGENTS.md`, `scripts/`, or any other `tests/tooling/` file. Another worker owns the data-layer guards.

## Rules

- **Revise the affected guards; never delete one to make the suite green.** A guard that encoded a superseded invariant is rewritten to encode the invariant that replaced it, and the replacement is named in the guard's docstring so the change is visible.
- Do not weaken a guard into a tautology. Every guard must fail when its invariant is broken. Where a guard has a "known-bad sample" self-check, keep that pattern and extend it.
- Do not run any mutating git command: no `git add`, `git commit`, `git checkout`, `git stash`, `git reset`, no branch switch.
- The tooling suite is `uv run pytest tests/tooling/ -q --tb=short --maxfail=1`. It must pass after your work.
- `uv run ruff format --check scripts/ tests/tooling/`, `uv run ruff check scripts/ tests/tooling/` and `uv run pyright scripts/` must pass.
- The quick-installer case has a 180 s subprocess timeout and is timing-sensitive under host load: **never run pytest while a cargo build is running**. Check `ps -Ao command | grep '[c]argo'` first and defer if cargo is running.

## The invariants your guards must encode

### ADR-0031 — the caller-chosen period

- The period vocabulary is **closed and code-owned**: exactly `1h 6h 12h 24h 2d 7d 14d 30d` in `rust/src/public_stats.rs`; no token outside the set is ever accepted.
- The page carries a **native select inside a plain GET form** that submits `?period=<token>`; there is no client program, no fragment, and no stored setting.
- The period is the **only** caller-controlled input on the page: no other query parameter changes the window, the granularity, or the series bound.
- A missing `period` parameter selects the default (7d). A present but empty, malformed, unknown, or out-of-range token is **refused** and publishes no figure; it is never coerced to the default. The refusal answers `400`.
- The store is chosen by the span alone: a period of at most twenty-four hours is answered from `requests`, a longer one from `usage_rollups`; the store is never caller-chosen.
- The granularity follows the span: hourly for a period of at most twenty-four hours, daily for a longer one.
- The cache is keyed by the period: one entry per period token, so a refresh for one period never answers another.
- The read budget is unchanged (sixty admissions per peer IP address per sixty seconds).
- No configuration leaf selects a window: the windows are code-owned constants.

### ADR-0032 — the disclosure family

- `provider_id` is selected by **exactly one** public query, the provider-share query, and by no other.
- `user_id` is selected by **exactly two** public queries, the distinct-member count and the retention cohort, and by no other.
- `client_country` is selected by **exactly one** public query, the geography query, and by no other; no raw address column reaches a public query.
- The distinct-member count excludes NULL user identities (shared-key traffic) and the page states that exclusion.
- Fewer than five distinct members is withheld, not shown as zero or as a smaller number. A cohort smaller than five members is withheld.
- A provider below one percent of the window's requests is aggregated into one *Other providers* row; exactly one percent may be named.
- A model without an operator mapping contributes to exactly one *Unmapped models* row, and no public query infers an author from a model id, a provider, or catalogue metadata.
- A country with fewer than five requests in the window is aggregated into one *Other countries* row.
- The provider share exists only for an aggregate-backed period; the geography exists only for a request-backed period; the author share follows the period's own store.
- The operator mapping is the **only** authority for an author: the leaf `[public_stats].model_authors` exists, is applied in the projection, and is never written into the model catalogue or another store.
- **No cost figure and no session definition** reach the page: no cost column, no currency, no unit, no rounding rule, and the words "per session" appear nowhere in the public surface.
- A benchmark score names its source and the age of its observation; a model whose operator hid its benchmark sources publishes no score; a benchmark never appears inside a traffic figure.

### ADR-0033 — the bounded public model route family

- Exactly one bounded rule names the model family in `rust/src/server/middleware.rs::is_public_site_path`: the `/site/models/` prefix followed by exactly one further segment with no slash in it, plus the fixed `/site/models/compare` literal.
- The profile-blind `is_unconditionally_public` list is **unchanged**: no model path is in it.
- The stored page vocabulary `PAGE_SLUGS` stays at exactly eight slugs; a per-model page is not a stored page.
- The sitemap's model URLs come only from the published trailing-week leaderboard and never exceed twenty-five.
- The comparison pair comes from the two busiest published models and is not caller-selected.

### ADR-0034 — the latency distribution

- The histogram bucket set is fixed in code: eleven buckets with the last one open-ended, in `rust/src/public_latency.rs`; the boundaries are not configurable.
- The aggregate writer stores the eleven counters, and the flush writes them **in the same transaction** as the rest of the bucket.
- The published month percentile is the bucket's **upper bound** and the page states the histogram's widest bucket as the resolution; the page says the figure is an estimate.
- The request-backed day's p50 and p99 stay **exact**, and the exact and the estimated figures are never shown under one heading.
- The month percentile is never computed by scanning the request log.
- An empty histogram publishes neither p50 nor p99 and names the absence as the reason.

### The surface itself

- The public surface stays **server-rendered and script-free**: no client program, no third-party asset, no web font, no inline event handler, no `data:` URL asset. The public content security policy is unchanged.
- **No new colour outside the projected palette roles**: the stylesheet carries no literal colour in the rules the new markup uses.
- The select and the submit control meet the accessible target floor (44px) and show a visible focus style.
- The metric control remains a native radio group over the four published metrics; the stylesheet shows exactly the checked panel; the cross-highlight covers every bucket the series can produce.
- Every class the statistics markup uses is styled.
- The methodology block defines **every** published figure, one sentence each.

## Deliverable

Report:
1. Every guard you **revised**: file, test name, what it asserted before, what it asserts now, and the decision record that justifies the change.
2. Every guard you **added**: file, test name, the invariant it encodes, and the failure it detects.
3. The exact commands you ran and their results, including the full tooling-suite counts and the ruff and pyright results.
4. Any invariant you believe is not yet covered by a guard, and why.
5. Any place where the landed implementation appears to contradict a decision record — report it, do not encode it.
