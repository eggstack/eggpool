# Deep Dive: Model-Info Lifecycle and Provenance

Back to [Architecture](README.md)

See also the review index in [overview.md](overview.md) (§8).

## Ownership

Model-info materialization is bounded local work attached to existing lifecycle
points, not a standalone subsystem. Authority is
`rust/src/config.rs::ModelInfoConfig` (plus `ModelInfoSourcesConfig`,
`ModelInfoAliasConfig`, `ModelInfoOverrideConfig`),
`rust/src/operations/operator.rs` (the shared
`run_automatic_model_info_lifecycle` pass, merge/classification/TTL rules,
canonical/alias reads, and repairs), `rust/src/db/domains/operator.rs` (due and
missing row selection, the canonical write transaction, and alias seeding),
`rust/src/runtime.rs::modelinfo` (CLI adapter),
`rust/src/cli.rs::ModelInfoCommand`, `rust/src/task_supervisor.rs`
(`catalog_refresh` inventory and callback),
`rust/src/server/dashboard/render/models.rs` (console presentation),
`rust/src/operations/model_info_facts.rs` (operator fact/benchmark supply),
and the `model_info_canonical`, `model_info_aliases`, and
`model_info_overrides` tables. There is no separate model-info scheduler, timer, or
background task: automatic work runs only inside the startup catalog path and
the generation-leased `catalog_refresh` callback.

## Configuration

Active `ModelInfoConfig` fields are `enabled` (default `true`),
`startup_refresh` (default `true`), `known_ttl_s` (86400),
`partial_ttl_s` (43200), `sparse_new_initial_ttl_s` (3600),
`sparse_new_later_ttl_s` (21600), `sparse_new_accelerated_days` (7),
`conflict_ttl_s` (7200), `max_models_per_cycle` (50), `sources`,
`aliases`, and `overrides`. `ModelInfoSourcesConfig` declares
`provider_catalog` (enabled, `ttl_seconds` default 300, the floor for every
effective TTL), `openrouter`, `artificial_analysis`, and `huggingface` via
`ModelInfoSourceConfig`. The external source leaves remain parseable and
inert: this build has no external fetcher, so an enabled external source
publishes nothing and the existing secret-free `external_source_notice`
reports that fact.

`ModelInfoAliasConfig` maps (`provider_id`, `model_id`, `source`,
`source_model_id`, `confidence`, `notes`); `ModelInfoOverrideConfig`
carries operator display/status pins (`summary`, `family`, `display_name`,
`notes`, `hide_benchmark_sources`, `status_override`).

Three previously parsed keys have no runtime consumer and are retired:
`model_info.refresh_interval_s`, `model_info.include_in_models_endpoint`, and
`model_info.store_raw_observations`. The loader tolerates them for one release:
their values are ignored and never read, they are left out of serialization and
`config_reload_policy`, startup and `eggpool check-config` name each present
key once with the release it stops being accepted (`0.9.1`), and 0.9.0 is the
tolerance release. Recurring automatic cadence is owned by
`[models].refresh_interval_s` (`0` disables recurring ticks), not by a
model-info key. `model_info.enabled` remains the live model-info switch; other
model-info fields stay restart-required.

## Local materialization and provenance

The persisted provider catalog is the only model-info producer in this build.
After a successful startup catalog refresh, when `models.startup_refresh`,
`model_info.enabled`, and `model_info.startup_refresh` permit it, one bounded
automatic pass runs before readiness. After each successful
`catalog_refresh` callback `service.refresh()`, the same shared pass runs
under the leased generation's configuration and database. Provider
materialization additionally requires `sources.provider_catalog.enabled`;
alias seeding requires `model_info.enabled`. A failure in the model-info pass
is logged as a secret-free warning and isolated from startup, readiness, the
refreshed catalog result, routing, and requests. No external HTTP request is
ever made and no new task is created.

Each automatic pass selects at most `max_models_per_cycle` catalog models
(deterministically ordered: missing canonical rows first, then due rows by
earliest `next_refresh_at`, with `model_id` as the tie-break) and seeds
configured aliases in the same bounded pass. The merge reads the current
canonical row inside the persistence transaction, preserves operator fields,
provenance, conflict markers, and `first_seen_at`, and projects only facts the
provider catalog supplies: display name, protocol, capabilities, input
modalities, license, and listing time. It never invents a release date, author,
knowledge cutoff, or provider capability. Public fact projection reads the
resulting canonical/override facts and resolves a display name in one order:
the routing-policy metadata overlay, the stored
`model_info_overrides.display_name`, the configured
`[model_info.overrides].display_name`, then the catalog display name; blank
values are absent, the three operator tiers carry `OperatorDeclaration`, and
the catalog tier carries `UpstreamCatalog`. Only a model in the published
offering reflects an operator name. Effective limit provenance names the
supplier selected after catalog parsing, deterministic provider-minimum merge,
and operator overrides (parsed catalog values are not `unknown`, merged values
are not blanket `conservative`, and an operator override reads `operator`).
Every non-empty `Fact.source` renders visibly and escaped in the public fact
sheet; the nine published fact keys, five classes, offering boundary, and
script-free rendering stay owned by the public model pages.

## Status and TTL rules

Materialization uses only the existing status vocabulary:

- `sparse_new`: only identity and protocol are available; `sparse = 1`.
- `partial`: some provider facts are present but the row is not complete;
  `sparse = 0`.
- `fresh`: display name plus at least one substantive provider fact are
  present, every supplied parseable provider fact is materialized, and
  `sparse = 0`.
- `conflicting`: the stored row already carries a conflict; the marker is
  preserved until a resolution rule clears it.
- `manual_override`: a row holding operator facts with no provider
  materialization keeps its manual state; it moves to the provider-derived
  classification once provider facts arrive.
- `stale`: derived at read time for materialized `fresh`, `partial`, or
  `sparse_new` rows whose `next_refresh_at` is at or before now. The same
  derivation drives `list --status` filtering and `show`. Conflict and
  `manual_override` rows keep their stored meaning until evidence resolves
  them.

`next_refresh_at` is computed from the leased generation's configured TTLs:
`known_ttl_s` for fresh, `partial_ttl_s` for partial,
`sparse_new_initial_ttl_s` while `first_seen_at` is inside
`sparse_new_accelerated_days` of materialization and
`sparse_new_later_ttl_s` after that window, and `conflict_ttl_s` for
conflicting rows. Every effective TTL is floored at
`sources.provider_catalog.ttl_seconds`. No hardcoded day-long TTL remains.

## Operator paths

The console facts form on a model detail page (administrator-session and
CSRF-fenced) and the CLI `eggpool modelinfo` commands are both operator
paths; neither is the sole mutation path. `operations/operator.rs` and
`operations/model_info_facts.rs` own the shared service behind them.

- `eggpool modelinfo aliases <MODEL_ID> [--source <SOURCE>]` — bounded
  read-only alias list.
- `eggpool modelinfo list [--status <STATUS>]` — bounded read-only canonical
  list; valid statuses are `fresh`, `partial`, `sparse_new`, `stale`,
  `conflicting`, and `unmatched`, and effective `stale` is applied.
- `eggpool modelinfo show <MODEL_ID>` — bounded read-only canonical detail.
- `eggpool modelinfo refresh [--provider-catalog-only]` — manual local
  refresh. With `--provider-catalog-only` it runs only the provider catalog
  refresh and reports zero canonical/alias counts; without the flag it runs the
  explicit full sweep over bounded catalog rows and configured aliases
  independent of automatic gates, TTLs, and `max_models_per_cycle`.
- `eggpool modelinfo repair [--limit <N>]` — bounded limit backfill over a
  capped scan.
- `eggpool modelinfo fact set <MODEL_ID> [--family <FAMILY>] [--license
  <LICENSE>] [--display-name <NAME>] [--operator-note <NOTE>] [--json]` — set
  operator facts for an existing catalog model; at least one field is required,
  omitted fields leave existing values unchanged, a supplied blank value is
  refused, and every write is audited.
- `eggpool modelinfo benchmark set <MODEL_ID> --name <NAME> --score <SCORE>
  --source <SOURCE> --observed-at <OBSERVED_AT> [--json]` — set one attributed
  benchmark row (requires all four flags, at most 32 rows per model),
  validated by the public reader's own rules and audited.
- `eggpool modelinfo benchmark clear <MODEL_ID> [--name <NAME> --source
  <SOURCE>] [--json]` — pair `--name` with `--source` to clear one row;
  omit both to clear all rows; a lone flag is refused with
  `InvalidBenchmarkSelector` and the write is audited.
- `eggpool modelinfo hide-benchmarks <MODEL_ID> --hidden <true|false> [--json]`
  — require `--hidden`, hide every benchmark source for one model with
  `--hidden true` or republish them with `--hidden false`, keep the stored
  rows, and audit the write.

The console form is reachable for an existing catalog model that has no
canonical row: a bounded `catalog_model_exists` check gates it, and the draft
reads only the stored override columns (`family`, `display_name`, `notes`),
never synthesizing catalog values. Its copy states that only the display name
is public while the model is in the published offering (with routing-policy
overlay precedence), that family/license/note are console and CLI metadata,
that a blank field leaves its value unchanged, that hiding benchmarks covers
all sources while rows are retained and republishable, and that publication
grants no access. The form keeps the CSRF-first administrator fence, refuses
an unknown model without writing, and records the existing audited actions; a
public or read-only dashboard renders no form.

The console renders truthful empty, disabled, not-yet-materialized, read-error,
effective-status, and Next-refresh states from the same persisted rows and
generation configuration; it never claims an external refresh source exists.
No credentials, prompts, raw bodies, or cache keys enter these rows or
diagnostics.

## Invariants

- No standalone scheduler and no external fetcher; automatic work rides startup
  and the generation-leased `catalog_refresh` callback under the leased
  generation's configuration and database.
- Automatic work is bounded by `max_models_per_cycle`; a zero cap performs no
  automatic provider row work, and a failed model-info pass never blocks
  startup, catalog refresh, routing, or a request.
- Provider-catalog facts stay authoritative; operator facts, provenance,
  conflict/marker state, and hidden-benchmark overrides survive every
  automatic and manual merge.
- Status, sparse, and next-refresh values are computed from supplied facts and
  configured TTLs with the provider-catalog floor; read-time `stale` agrees
  with the list filter without a data migration.
- Operator reads are bounded and secret-free; unknown capability stays distinct
  from unsupported; `/v1/models` gains no model-info field.

## Verification

```bash
cargo test --manifest-path rust/Cargo.toml --test model_info_lifecycle --test modelinfo_cli_docs -- --test-threads=1
cargo test --manifest-path rust/Cargo.toml --test operations_o007 --test model_info_facts --test catalog_refresh --test retired_configuration_keys -- --test-threads=1
cargo test --manifest-path rust/Cargo.toml --lib server::dashboard::tests::model_ -- --test-threads=1
```
