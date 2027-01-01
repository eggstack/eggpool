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

Configured aliases do not add discovery extension fields: when a virtual alias
is exposed in `/v1/models`, it uses the standard OpenAI-compatible model object
with only `id`, `object`, `owned_by`, and `name`. It does not advertise
`virtual` or `model_router` metadata, context limits, capabilities, prices,
route descriptions, or selector state; rich metadata stays on the authenticated
`/api/integrations/v1/profile` and on the console and public model pages.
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

## Model information

`[model_info]` configures local, bounded materialization of model facts from
the persisted provider catalog and operator-supplied facts. No external
fetcher exists in this build: `sources.openrouter`,
`sources.artificial_analysis`, and `sources.huggingface` remain parseable and
inert, and an enabled external source publishes nothing from it.

| Path | Default | Meaning |
|---|---:|---|
| `[model_info].enabled` | `true` | Enable automatic local materialization and configured-alias seeding; live-reloadable. |
| `startup_refresh` | `true` | Run one bounded pass after the startup catalog refresh when `[models].startup_refresh` is also true. |
| `known_ttl_s` | `86400` | Refresh TTL for fresh rows and observation retention window. |
| `partial_ttl_s` | `43200` | Refresh TTL for partially-known rows. |
| `sparse_new_initial_ttl_s` | `3600` | First sparse-row retry TTL. |
| `sparse_new_later_ttl_s` | `21600` | Sparse-row retry TTL after the acceleration window. |
| `sparse_new_accelerated_days` | `7` | Days a new sparse row keeps the initial TTL. |
| `conflict_ttl_s` | `7200` | Retry TTL for conflicting rows. |
| `max_models_per_cycle` | `50` | Maximum missing or due catalog rows materialized per automatic pass. |
| `sources.provider_catalog.ttl_seconds` | `300` | Floor for every effective refresh TTL. |
| `aliases` | `[]` | Configured aliases seeded during an automatic pass. |
| `overrides` | `{}` | Operator display/status overrides; operator facts survive refresh merges. |

Automatic passes run only after a successful startup catalog refresh and as the
bounded follow-up to a successful `catalog_refresh` task tick. The recurring
cadence is `[models].refresh_interval_s` (`0` disables recurring ticks). A
failed model-info pass is isolated: it logs a warning and never blocks startup,
catalog refresh, routing, or requests. Each pass materializes missing or due
rows up to `max_models_per_cycle`, classifies `fresh`, `partial`,
`sparse_new`, `conflicting`, or `manual_override` from the facts the catalog
supplies, and never schedules a TTL below `provider_catalog.ttl_seconds`.
`stale` is derived at read time when a materialized row passes its
`next_refresh_at`. Setting `[model_info].enabled = false` disables automatic
work and alias seeding; `eggpool modelinfo refresh` remains an explicit manual
full sweep.

The retired keys `model_info.refresh_interval_s`,
`model_info.include_in_models_endpoint`, and
`model_info.store_raw_observations` are still accepted and ignored for 0.9.0,
are omitted from serialization and reload classification, and stop being
accepted in 0.9.1. `eggpool check-config` and startup name each present retired
key once without echoing its value.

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
