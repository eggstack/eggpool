# Model-router configuration reference

> Field reference only. For selector/affinity fallback behavior, stickiness,
> and troubleshooting, see [Model routing](model-routing.md).

Model routers are disabled unless at least one `[model_routers.<id>]` table is
configured. The mapping is validated structurally and compiled into each
runtime generation; it does not add a database migration, background task, or
provider client.

## Fields

`<id>` is the exact client-visible virtual model alias. It must be non-empty,
at most 128 UTF-8 bytes, free of control characters, and contain no `/`.

| Path | Type | Default | Validation |
|---|---|---:|---|
| `selector_model` | string | N/A | Required concrete reference, max 128 UTF-8 bytes |
| `default_model` | string | N/A | Required concrete reference and must match a route model |
| `routes.<label>.model` | string | N/A | Required concrete reference, max 128 UTF-8 bytes |
| `routes.<label>.description` | string | N/A | Required, max 512 UTF-8 bytes |
| `sticky` | boolean | `true` | Controls process-local affinity |
| `affinity_ttl_s` | float | `43200` | Inclusive range 1–604800 seconds |
| `selector_timeout_s` | float | `2.0` | Inclusive range 0.05–30 seconds |
| `max_input_bytes` | integer | `2048` | Inclusive range 128–16384 bytes |
| `repair_attempts` | integer | `1` | Only `0` or `1` |

At least one route is required. Route labels are non-empty, max 128 UTF-8
bytes, and must not contain control characters. Descriptions are normalized
for repeated ASCII whitespace during compilation. The compiled policy is
limited to 64 KiB. A selector or route target may use the normal
`model/provider` reference syntax; do not add a separate provider key.

Nested virtual aliases are rejected. Configuration validation deliberately does
not query the current catalog, so a provider/account change can be staged and
then checked through the ordinary request-time availability path.

## Reload and exposure

`model_routers` is one `LIVE` reload field. Rehash builds and validates the
complete registry before publication. The semantic fingerprint includes the
selector/default, routes, descriptions, and policy controls. Unchanged
fingerprints retain process-local affinity; changed fingerprints reclassify
the next request; removed aliases are no longer reachable. A process restart
clears affinity intentionally.

Configured aliases are appended to `/v1/models` as compact objects owned by
`eggpool`. They advertise only `virtual` and `model_router` metadata, not
context limits, capabilities, prices, route descriptions, or selector state.
If a virtual alias collides with an unsuffixed concrete catalog ID, the virtual
alias wins that exact exposure and the provider-qualified concrete entries
remain available.

See [Semantic Model Routing](model-routing.md) for examples and operator
guidance.

## Advertised integration endpoint

Remote `configremote` profiles use `[integrations].advertise_base_url`, not
`[server].host`. See [Agent Configuration](agent-configuration.md#remote-setup-configremote)
for the bind-vs-advertised contract, validation (`http(s)://.../v1`, no
credentials/fragment/query), live-reload behavior, and LAN-fallback rules.

## Local metadata profile

`rust/config.local.example.toml` turns off external model-info sources,
pricing catalogs, and the update checker for a gateway in front of local
models. `eggpool check-config --local` loads the same config as
`check-config` and fails if any of those sources is enabled, naming the
key. It does not rewrite the file, does not open a socket, and does not
treat an operator-configured provider as an EggPool metadata source.
Plain `check-config` keeps the current defaults, including OpenRouter
model-info. Copy the example and restart if a restart-required key
changed.

## Retired tools execution switches

Omit `[tools]`, or leave `enabled`, `gateway_enabled`, and
`hosted_execution_enabled` false. Any true switch fails `check-config`
and startup. EggPool does not execute tools. See
[Tool execution](tool-gateway.md).

## Database backend

`[database].backend` selects `"sqlite"` (default; local and on-prem) or
`"postgres"` (single-node public deployment). `"postgres"` requires the
compiled `postgres` feature; a `--no-default-features` build rejects it with
a typed error. Every `[database]` leaf is restart-required, and reload never
switches backends. There is no automatic fallback: a PostgreSQL instance whose
feature, environment variable, or connection is unavailable fails closed and
never creates or opens a SQLite database.

`[database].pool_max_connections` bounds the PostgreSQL pool (1–64, default 8).
The connection URL is supplied only through the environment variable named by
`[database].url_env`; that leaf is the variable name, never the URL. The URL,
its credentials, and driver internals are never written to logs, and
`eggpool check-config` reports only the variable name and pool size. The
PostgreSQL client uses pure-Rust TLS with the bundled WebPKI roots and no
OpenSSL. Under `"postgres"`, the SQLite-only leaves (`path`,
`busy_timeout_ms`, `wal`, `synchronous`, and `journal_size_limit`) are
inert and startup prints one bounded notice; they are not rejected so an
existing file can switch backends.

Schema migrations apply at startup or through `eggpool migrate` from the
generated PostgreSQL baseline under an advisory lock with checksum validation.
PostgreSQL backup and point-in-time recovery are operator-owned; the SQLite
backup, restore, vacuum, cron, and qualification paths are SQLite-only and
return a typed refusal under PostgreSQL. See the
[Backup and Restore guide](backup-restore.md) and
[Deployment Guide](deployment.md).

## Cluster mode

`[cluster].mode` selects the coordination scope for a process. The default
`"single"` preserves existing SQLite and single-node PostgreSQL behavior.
`"multi"` enables PostgreSQL-backed shared coordination and is
restart-required; a live reload cannot switch between local and shared
limiters.

| Path | Type | Default | Validation |
|---|---|---|---|
| `cluster.mode` | string | `single` | `single` or `multi`; `multi` requires an operator-public profile, `[database].backend = "postgres"`, and the compiled `postgres` feature |

```toml
[cluster]
mode = "multi"
```

Multi mode has no SQLite fallback and does not distribute configuration or
secrets. Each node needs equivalent provider/account configuration and
credentials, plus matching `[server].api_key` or `api_key_env` settings.
Configuration leaves continue to express the policy: `[admission_fairness]`
rates use shared buckets in multi mode;
`routing.local_quota_mode = "hard_cap"` enables shared durable account-quota
reservations (the default `score_only` is advisory); and
`[registration].enabled` / `invitations_enabled` still control which public
intake routes are mounted. Registration, login, and personal-token throttles
are fleet-wide in multi mode. See the [Deployment Guide](deployment.md) for
node, database, and upgrade operations.
