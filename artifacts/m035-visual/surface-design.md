# M035-M043 public surface design (resolved by the integrator)

Authority: ADR-0031 (period), ADR-0032 (disclosure family), ADR-0033 (route
family), ADR-0034 (latency distribution).

## The period control

* Closed vocabulary, code-owned: `1h 6h 12h 24h 2d 7d 14d 30d`.
* A native `<select name="period">` inside a plain `<form method="get"
  action="/site/stats">` with a submit button. No script, no fragment.
* No `period` parameter -> the default `7d`. A supplied but empty,
  malformed, unknown, or out-of-range token is refused: publish no figure
  and answer `400`. Never coerce a refused token to the default.
* The period is the only caller-controlled input on the page.
* The page replaces the three-window radio group. One window is on screen.

## Which window owns which figure

The selected period owns the traffic window (totals, models, series).

| Figure | Window | Store | Condition |
|---|---|---|---|
| Traffic totals / models / series | the selected period | requests if <=24h, else usage_rollups | always |
| Exact p50/p99 time to first token | the selected 24h window | requests | only when the period is 24h |
| Estimated p50/p99 + resolution | the selected 30d window | usage_rollups histogram | only when the period is 30d |
| Unique members | trailing 24 hours | requests | always; withheld when fewer than five |
| Weekly retention | trailing 30 days, cohort = first seven days | requests | always; withheld when cohort < five |
| Provider share | the selected period | usage_rollups | only when the period is aggregate-backed (2d, 7d, 14d, 30d) |
| Author share | the selected period | requests if <=24h, else usage_rollups | always |
| Geography | the selected period | requests | only when the period is request-backed (1h, 6h, 12h, 24h) |
| Benchmark scores | observation age stated | model_info_canonical cache | always; own panel |

Rationale: ADR-0031 decision 4 says no provider, member, or geography reaches
the page *because of a period*; each figure therefore carries the window its
authorised store can answer, and the panel states that window. ADR-0032
decision 3 names the aggregate store as the provider share's source and
restricts `provider_id` to that one query, so the provider share exists only
for an aggregate-backed window. Decision 4 restricts nothing beyond the
window, so the author share follows the selected period's own store.
ADR-0032 decision 6 ties geography to the request store, which is the
request-backed window.

## Thresholds

* Fewer than five distinct members -> withheld with the reason.
* A cohort smaller than five members -> withheld with the same reason.
* A provider below one percent of the window's requests -> one
  "Other providers" row; exactly one percent may be named.
* A country with fewer than five requests in the window -> one
  "Other countries" row.
* A model without an operator mapping -> one "Unmapped models" row; never
  inferred.

## Not published

M039 cost per session is refused by ADR-0032 decision 5: no cost figure, no
session unit, no currency, no rounding rule. The page publishes no cost
figure and states no session definition.
