# Model Context Limits

EggPool supports configurable effective context limits for individual models on individual providers. This lets operators advertise a smaller context window than the provider physically supports.

## Why Effective Limits Exist

Some models support very large context windows (e.g., 1M tokens), but the cost and latency at that scale can be prohibitive. An operator may want to cap the advertised context window so that OpenCode's compaction machinery triggers earlier, keeping requests in a more efficient regime.

## Configuration

### Global Model Limits

Apply to all providers unless overridden per-provider:

```toml
[model_overrides."model-id"]
max_context_tokens = 200000
max_input_tokens = 180000
max_output_tokens = 16384
enforce_context_limit = true
```

### Provider-Specific Model Limits

Override global limits for a specific provider:

```toml
[providers.opencode-go.model_overrides."MiniMax-M3"]
max_context_tokens = 220000
max_output_tokens = 16384
enforce_context_limit = true
```

### Precedence

Each field is resolved independently:

1. Provider-specific override
2. Global override
3. Upstream-reported metadata
4. Unknown (None)

### Cross-Field Validation

- `max_input_tokens` must not exceed `max_context_tokens`
- `max_output_tokens` must not exceed `max_context_tokens`

## Model ID Matching

Override keys match the **base model ID**, not the provider-suffixed exposed ID:

```toml
# Correct: base model ID
[providers.opencode-go.model_overrides."MiniMax-M3"]

# Wrong: provider-suffixed ID
[providers.opencode-go.model_overrides."MiniMax-M3/opencode-go"]
```

## Unsuffixed vs Provider-Suffixed Models

When the same model is served by multiple providers:

- **Unsuffixed** (`MiniMax-M3`): Uses the conservative minimum across all providers
- **Provider-suffixed** (`MiniMax-M3/opencode-go`): Uses that provider's exact limit

## OpenCode Integration

Generate an OpenCode configuration with model limits:

```bash
eggpool configsetup opencode > opencode-config.json
```

This produces a JSON file with explicit `limit.context`, `limit.input`, and `limit.output` values for each model. OpenCode uses these to trigger compaction before exceeding the configured window.

## Server-Side Enforcement

When `enforce_context_limit = true` (the default), EggPool rejects requests that exceed the configured context limit. This is a defensive guardrail, not the primary compaction mechanism. The primary mechanism is OpenCode's native compaction driven by the advertised limits.

Enforcement returns HTTP 400 with protocol-appropriate error envelopes for OpenAI and Anthropic endpoints.

For translated requests, tool-schema allowance is included in the context
estimate mathematically. It is not appended to the encoded provider body, so
the upstream payload remains unchanged.

## Reload behavior

`model_capabilities` and `model_overrides` are live-reloadable: edit the
config and run `eggpool rehash` to apply new limits without a restart
(see `docs/live-config-rehash.md`). A restart is only needed when the same
edit also touches restart-required fields.

## Dashboard and Public Visibility

`/v1/models` keeps the standard OpenAI-compatible model-list contract: each
entry carries only `id`, `object`, `owned_by`, and `name`, with no extension
object for limits. Effective limits are shown on the console model-info detail
page and on the public model page for a published model; the authenticated
`/api/integrations/v1/profile` carries the conservative integration projection.

The dashboard Models table links each model ID to its model-info detail page.
That detail page renders the effective and externally observed context/output
limits when model-info enrichment has populated them. The table itself remains
focused on routing availability, usage, cost, and pricing exactness so the
default Models view stays scannable. Pricing exactness follows the same
request-cost labels used elsewhere in EggPool: `provider_reported`,
`exact`, `derived`, `partial`, `estimated`, and `unknown`.

## Local User Budgets

Per-user request, token, microdollar, and concurrent request budgets are
separate from these model context/output limits. Operators manage rules with
`eggpool users budget set` (`--enforcement hard|estimated`, default
`estimated`); a rule applies to one `day`, `five_hour`, `week`, or `month`
period (see [Budget windows](#budget-windows)). A hold is
reserved atomically before provider dispatch, and retries extend the same
logical request hold. User usage distinguishes provider-reported cost, local
estimates, and conservative reservation fallback.

Each rule is explicitly `hard` or `estimated`, visible in the dashboard,
`GET /api/user-budget`, and the stored audit history. Pre-existing rules are
`estimated` and stay that way until an administrator explicitly promotes them;
nothing is silently upgraded to a guarantee.

- `estimated` (default): token holds use a bounded request-size estimate and
  microdollar holds use EggPool's estimated pricing projection, including
  fallback rates when no model price is known. These are operational
  approximations, not an exact charge or invoice for flat-rate providers, and
  not a hard ceiling.
- `hard`: token rules admit only requests carrying an explicit caller output
  cap compatible with the request surface, and reserve a conservative
  worst-case bound (admission input bound plus that cap, covering the concrete
  attempt plus selector overhead; retries extend per attempt after
  re-checking). USD rules additionally require an operator-configured
  conservative tariff (`[providers.<id>.budget]
  max_microdollars_per_million_tokens`); unpriced providers fail closed, an
  explicit zero tariff means verified free, and estimator fallbacks are never
  a hard price. Requests with unbounded output, an unknown tariff, or arithmetic
  overflow are denied with HTTP 429 and machine code
  `hard_budget_not_enforceable` before upstream submission. The response
  advises callers to include a positive output cap supported by the API and
  operators to configure a tariff when hard USD rules apply. `budget_exceeded`
  identifies an exhausted rule. Observed provider usage above a hard hold is
  settled visibly, never clamped.

### Short-window admission fairness

Operators can optionally cap bursty inference traffic before EggPool reads the
request body or enters durable budget reservation. The rule is process-local,
uses a monotonic 60-second token bucket, and defaults to disabled:

```toml
[admission_fairness]
requests_per_minute_per_principal = 120
global_requests_per_minute = 1200
max_tracked_principals = 4096
```

Each principal's bucket is keyed by its authenticated user ID, so multiple
agent credentials for one user share the same allowance. The global bucket,
when configured, intersects the per-user rule. The per-principal rate is
bounded to 1–60,000 requests per minute and the instance-wide rate to
1–600,000; tracked principal state is bounded to 1–65,536 entries. The same
`max_tracked_principals` value bounds the short-window fairness table, the
raw-body active-key table, the per-member policy snapshot cache
(least-recently-used eviction), and the requested-tokens-per-second buckets
(stale-first, then least-recently-seen eviction). A live reload applies the
new bound to subsequent requests on the newly published generation.
If the state table is full of recently active principals, a new principal is
rejected with 429 until stale state can be reclaimed; EggPool does not evict a
live bucket to grant extra traffic. Limiter state resets on restart, while
daily/monthly budgets remain durable and authoritative.

Throttles return HTTP 429, `Retry-After`, machine code
`short_window_rate_limited`, and `X-EggPool-Admission-Scope` (`principal`,
`global`, or `principal_state_capacity`). Admitted responses expose remaining
short-window allowance in `X-EggPool-Admission-Remaining`, plus the scope and
60-second window. Malformed or oversized requests consume an admission token
because the decision is made before body collection. No-rule installations
take the existing admission path without allocating principal state.

A declared public capacity posture supplies the rate you leave unset: 120
requests per minute for one principal, and 180,000 a minute across the
instance. A configured rate always wins, and a member's own rate tier
narrows the per-principal rate. See
[Capacity posture](deployment.md#the-code-owned-admission-defaults) for the
precedence and for the arithmetic that sizes a bucket for a target request
rate.

### Coding-agent compatibility

The supported request fields used as output bounds are:

| API surface | Explicit output bound fields |
|-------------|-------------------------------|
| Chat Completions | `max_completion_tokens`, `max_tokens` |
| Responses | `max_output_tokens`, `max_completion_tokens`, `max_tokens` |
| Compact Responses | `max_output_tokens`, `max_completion_tokens`, `max_tokens` |
| Anthropic Messages | `max_tokens` |

Synthetic loopback captures of Codex CLI 0.162.1 and OpenCode 1.18.35
confirmed that behavior depends on client model configuration: Codex CLI sent
a streaming Responses request without an output cap, while OpenCode sent
`max_output_tokens: 1024` from its configured `limit.output`. The sanitized
capture record is in
[`rust/tests/fixtures/on_prem_budget_agent_compatibility.json`](../rust/tests/fixtures/on_prem_budget_agent_compatibility.json).
An unbounded request continues to fail before dispatch under hard token rules.
For OpenCode, configure a model output limit so its Responses request carries
the bound. EggPool does not inject or infer a cap for any client.

See the [API reference](api-reference.md#authentication) for the
authenticated `/api/user-budget` view.

### Budget windows

`--window` accepts four values. Two are calendar windows read from SQLite's UTC
clock; two are anchored periods whose start is stored durably:

| Window | Period | Start |
|---|---|---|
| `day` | UTC calendar day | `date('now')` |
| `month` | UTC calendar month | `strftime('%Y-%m-01', 'now')` |
| `five_hour` | Five hours | The admission that opens a new session |
| `week` | Seven days | A stable per-user instant, advanced in whole weeks |

A five-hour period begins at the first admitted request inside it. Requests
continue in that period until it ends, and the next admission after the end
opens a new one, so the window models a provider session rather than a rolling
average. A weekly period keeps its phase: a reset lands on the first start plus
whole multiples of seven days, so it never drifts with the clock and always
falls at the same time of day. Both starts are stored durably, so editing a
user row cannot move a period.

Only an admitted request creates a period. A denied request leaves none behind,
and a retry reuses the periods of the request it retries instead of claiming new
ones. A request keeps counting against the period it was admitted in even after
that period has ended. `/api/user-budget` and the admin views show the period
start for an anchored rule, and a rule with no current period — one that never
admitted a request, or whose stored period has ended and has not yet been
reopened by an admission — reports `(not started)` with zero usage rather than
a fabricated date or the expired period's totals. A read never creates, advances,
or rewrites a period.

Period rows are keyed per user and window, and per window at the instance
scope, deliberately not per rule scope. Usage rows are keyed by `(user_id,
model_id, window, window_start)` and a global rule aggregates across models by
filtering on `window_start`, so a model-scoped and a global rule on the same
window must share one period or the global cap would under-count.

## Instance Budget Ceilings

One optional instance-wide ceiling is intersected with every per-user rule:
an admitted call must satisfy all applicable instance-global, instance-model,
user-global, and user-model limits. Manage ceilings with
`eggpool users global-budget set` (same windows, modes, and `--model-id`
scoping; a blank model covers all models) or the admin dashboard's instance
section. Absent ceilings mean no additional cap, and single-admin behavior is
otherwise unchanged.

The shared ceiling is enforced atomically: concurrent requests from different
users cannot both take the final global slot. Retries, alternate models,
identity switches, and legacy-key requests cannot bypass it. Unattributed
requests count against the ceiling too. Each logical request counts once across
failover and retries; hard/estimated semantics and the operator-tariff trust
boundary match the per-user contract above. Global counters never depend on a user row, so
disabling or deleting a user preserves history and remaining headroom. Members
see their own rules, their own settled windows, and the remaining allowance
on those rules. They also see the configured instance ceilings. Instance
usage totals and other users' rows stay on the administrator response.

Default member profiles do not create or copy budget rules. Configure user and
instance ceilings separately; changing the default model profile leaves all
existing budget rules and usage unchanged.
# Embedding request limits

The `/v1/embeddings` route has independent hard caps: 64 KiB request body,
32 text inputs, 16 KiB per text, 64 KiB aggregate UTF-8 text, 8192 requested
or returned dimensions, and 8 MiB provider response body. Inputs must be
non-empty strings. Only finite float vectors are accepted; the vector count
must equal the input count, indices must be unique and contiguous, and all
vectors must have equal length. If `dimensions` was requested, each vector
must have exactly that length. Base64 vectors and token-ID inputs are not
supported.

These limits do not alter the normal chat context/input/output limits. Hard
token budgets use UTF-8 input bytes as a conservative pre-dispatch upper bound;
embeddings generate no completion tokens. Hard USD budgets still require an
operator tariff, following the ordinary hard-budget rule. Missing provider
usage remains unreported rather than being estimated from returned vectors.

## Commercial Plans

A plan is a named bundle of model authorization and per-window limits. It lets
an operator describe "the starter plan" once and assign it to many users
instead of writing the same rule per user and window.

A plan is created with `eggpool users plan create` or at `/admin/plans` in the administrator
console, and carries:

- an optional model-policy profile it grants,
- one limit per model scope and window, drawn from the same four windows as
  every other budget rule (`day`, `five_hour`, `week`, `month`),
- display metadata: a price and a billing interval,
- the plan allowance a period opens with: an absolute grant in microdollars,
  or a basis-point multiplier over the price used when no absolute grant is
  set. The resolved grant is frozen into the period when it opens; a plan with
  neither cannot open a period.

Assigning a plan to a user materializes ordinary budget rules and a
policy-profile assignment in one transaction. There is no second evaluator:
admission keeps reading the same `user_budget_rules` table it always read,
and a plan-sourced rule is simply a rule that carries a `source` of `plan`.

**A plan can only tighten.** A plan-sourced cap and the operator's own
ad-hoc cap for the same model and window both apply, and the tighter one
decides, exactly as an instance ceiling intersects a user rule today. A plan
therefore never loosens an operator's own rule. Clearing a plan removes only
the rows the plan created and restores the profile assignment the plan
overwrote.

**The price is display metadata.** A plan's price and interval are what an
operator would show a customer. Nothing in admission, settlement, or
diagnostics treats them as money owed, and EggPool produces no invoice or
charge from a plan. A plan's `listed_publicly` flag publishes it on
`/site/pricing`, where the page shows the price, the interval, and one line per
limit naming the window, the model scope, and the request, token, concurrency,
and spend caps. The spend cap is worded as a usage cap, and the plan's policy
profile and enforcement mode are never published.

**Audit.** Creating, updating, assigning, and clearing a plan appends a row to
the administrative audit trail. Re-assignment adds history and never edits it,
and an assignment carries a version so a stale operator action fails closed
instead of overwriting a newer assignment.

**Operator surfaces.** The dashboard's Plans page (`/admin/plans`) authors and
prices plans, sets the plan allowance, and runs the assignment controls, and
`eggpool users plan create|update|list|show|assign|unassign` remains the CLI
surface. Both authoring paths go through one service, so validation, the
`plan.create`/`plan.update` audit rows, and the limit grammar are the same
whichever surface wrote the plan. The dashboard shows every plan with its
resolved allowance, windows, and limits, the current assignments, and the
assignment controls.
