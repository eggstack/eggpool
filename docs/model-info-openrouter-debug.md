# Model-Info OpenRouter Diagnostics

Model-info materialization is owned by the native Rust lifecycle and uses only
the persisted provider catalog in this build. There is no external fetcher:
enabling `[model_info.sources.openrouter]` (or the Artificial Analysis or
Hugging Face source) changes nothing except the existing inert-source notice
that says an enabled external source publishes nothing.

When `[model_info].enabled = true`, startup may run one bounded local pass
after a successful startup catalog refresh (when `[models].startup_refresh`
and `[model_info].startup_refresh` are also true), and later passes ride the
existing generation-leased `catalog_refresh` task after a successful catalog
refresh. Each pass selects only missing or due rows up to
`[model_info].max_models_per_cycle`, computes truthful status and per-row TTLs
with the `provider_catalog.ttl_seconds` floor, and seeds configured aliases.
The recurring cadence is `[models].refresh_interval_s`; `0` disables
recurring ticks.

## Safe diagnostics

Use the native CLI against a disposable configuration when investigating
model-info state:

```bash
eggpool --config config.toml check-config
eggpool --config config.toml modelinfo refresh
eggpool --config config.toml modelinfo list
eggpool --config config.toml runtime-status --json
```

The manual refresh is an explicit full local sweep of catalog rows and
configured aliases, not a requirement for ordinary catalog discovery;
`modelinfo refresh --provider-catalog-only` updates only the provider catalog
and reports zero canonical and alias counts. A model-info failure is isolated
from provider model availability, catalog refresh, startup, and routing. Keep
API keys in the environment or an adjacent `.env` and do not paste raw
provider responses into issue records.
