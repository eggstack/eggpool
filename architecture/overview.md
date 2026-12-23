# EggPool Architecture Overview

EggPool is a native Rust, LAN-hosted proxy that aggregates multiple LLM
provider accounts behind OpenAI Chat Completions (`POST /v1/chat/completions`),
OpenAI Responses (`POST /v1/responses`), and Anthropic Messages
(`POST /v1/messages`) compatible paths. The shipped runtime lives under
`rust/`; the native wheel is defined by `packaging/pypi/pyproject.toml` and
contains the executable plus metadata/assets only. The repository-root
`pyproject.toml` is tooling-only (`project_role = "repository-tooling-only"`).
Historical Python source is recoverable from Git history; see
[migration history](../docs/migration-history.md).

This document is the birds-eye view and review index. Each section below gives
a discrete module overview and links to its deep dive. The subsystem index in
[README.md](README.md) remains the design authority; this file does not
duplicate deep-dive detail.

## How everything fits together

```text
CLI adapter (rust/src/runtime.rs)
  -> operations services (rust/src/operations/)
  -> config + reload policy (rust/src/config.rs, config_reload_policy.rs, reload.rs)
  -> runtime generations (rust/src/runtime_lifecycle/)
       -> Axum server (rust/src/server/) -> coordinator (rust/src/coordinator/)
            -> admission (rust/src/request/) -> canonical IR (rust/src/wire/ir.rs)
            -> model/account routing (routing/, quota/, health/, accounts/, catalog/, model_router.rs)
            -> wire codecs (rust/src/wire/) -> provider pool (rust/src/providers/)
            -> durable publication/finalization (coordinator/publication.rs, finalization.rs, rust/src/db/)
       -> supervised background tasks (rust/src/task_supervisor.rs)
```

Request lifecycle (finite and streaming share the same budget/ownership rules):

1. Axum admits and bounds the request (`server/middleware.rs`,
   `server/inference.rs`). Inference handlers make exactly one coordinator
   call per request; `server/*` holds no retry/finalization logic.
2. `request/admission.rs` produces a bounded `CanonicalRequest` plus, for
   Responses, a source-native preservation envelope. Stateless policy is
   enforced here: `store` omitted/false is accepted; `store: true`,
   `previous_response_id`, conversation references, and background execution
   are rejected.
3. Routing selects an eligible provider account using quota, health,
   quarantine, and fairness (`routing/`, `quota/`, `health/`, `accounts/`,
   `catalog/`). Semantic aliases resolve first via the neutral
   `eggpool-model-routing` policy crate plus the app-owned affinity cache in
   `model_router.rs`.
4. The coordinator persists request/attempt identity before upstream dispatch
   (`coordinator/publication.rs`), submits one attempt at a time
   (`coordinator/attempt.rs`), and classifies failures centrally
   (`coordinator/failure.rs`).
5. The canonical wire boundary (`wire/ir.rs`) encodes the selected upstream
   surface. Codecs never chain translated payloads; cross-surface Responses
   preparation rejects native-only semantics or emits bounded adaptation
   notices.
6. The provider pool sends the request and observes the response/stream
   (`providers/`). Streams require wire terminal evidence; transport EOF is
   never synthesized into success.
7. Finalization records usage, releases reservations/claims, and applies health
   effects (`coordinator/finalization.rs`, `coordinator/streaming/terminal.rs`).

Runtime lifecycle: `RuntimeManager` publishes immutable `RuntimeGeneration`
candidates atomically. Requests hold a `GenerationLease` on the generation
they acquired; in-flight work finishes on the retiring generation while the
new active generation serves new work. Retries and alternate-wire negotiation
consume one shared upstream-submission budget and are structurally unavailable
after the streaming handoff (`StreamingExecution` returned). All transitions
fail closed on validation, commit, or ownership ambiguity.

## Discrete modules

### 1. Entry, CLI adapter, errors

`rust/src/main.rs` is a minimal Tokio `current_thread` entry point mapping
`AppError` to `ExitCode` (`Command` code, `Interrupted` → 130, else 1).
`rust/src/lib.rs` declares the module tree (with `forbid(unsafe_code)`) and
re-exports the CLI/config/error boundary. `rust/src/cli.rs` owns the Clap
command tree (38 commands: `serve`, `connect`, `logout`, `check-config`, `edit`, `getkey`,
`newkey`, `configsetup`, `configremote`, `deploy`, `accounts`, `dashboard`, `db`, `models`,
`modelinfo`, `stats`, `settlements`, `audit`, `users`, `tariff`, `onboard`, `croncheck`, `ensure-running`, `migrate`,
`stop`, `restart`, `init-config`, `help`, `recover`, `uninstall`, `update`,
`install-provenance`, `set`, `rehash`, `runtime-status`, `status`, `backup`, `version`).
`rust/src/runtime.rs` adapts each command to `operations/*`, `config`, and
`db` without touching coordinator/server internals. The separate
`eggpool-connect` desktop binary (`rust/crates/eggpool-connect/`) owns the
receiving-machine `plan`/`install`/`verify`/`backups`/`restore`/`remove`
contract over the same portable crate and never touches coordinator/server
internals either. `rust/src/error.rs`
(`AppError`/`BootstrapError`) owns the typed error hierarchy and stable
exit-code mapping only; HTTP/status mappings for server surfaces live with
their adapters and retain context without secrets or raw bodies. `rust/src/version.rs`
exposes `PACKAGE_VERSION` from `CARGO_PKG_VERSION` (currently `0.8.3`).

Deep dive: [Core](deep-dive-core.md).

### 2. Configuration, reload policy, reload service

`rust/src/config.rs` is the typed TOML contract (`Config`, `ServerConfig`,
`UpstreamConfig`, `DatabaseConfig`, `RoutingConfig`, `ModelsConfig`,
`ProviderConfig`, `DashboardConfig`, `SecurityConfig`, `MetricsConfig`,
`BackupConfig`, `ModelRouterConfig`, `IntegrationsConfig` (`[integrations].advertise_base_url`), `ToolBackendConfig` (`[tools]` switches that fail closed when execution is enabled),
transcoder/model-info policies) with
`from_toml`/`validate` and proxy/model-router compilation. Resolution order is
explicit `--config` > `$EGGPOOL_CONFIG` > `$XDG_CONFIG_HOME`-aware
`~/.config/eggpool/config.toml` >
`./config.toml`; API keys come from the environment or the adjacent `.env`
(`$EGGPOOL_ENV` override supported), never committed. Canonical examples are
the `rust/config.example.toml` and `rust/config.sbc.example.toml`;
`rust/build.rs` (via `rust/build_support.rs`) embeds the default example for
`eggpool init-config` and embeds the `rust/assets/db/migrations/` chain with
checksums. The configuration-owned `server.api_key`, account `api_key`, and
provider static-header `value` use the public `config::SecretString` wrapper;
TOML remains plain-string-compatible. Its source-level Rust API change is
recorded in [ADR-0011](../plans/adrs/ADR-0011-configuration-secret-wrapper-rust-api.md).

`rust/src/config_reload_policy.rs::classify_transition` is the only
reload-vs-restart authority. It returns one redacted typed result for
unchanged, live-reloadable, and restart-required candidates; mixed changes are
wholly restart-required. `rust/src/reload.rs` (`ReloadService`) revalidates and
reclassifies on the server before building a complete candidate generation,
staging task/wire deltas, and committing the DB transaction plus atomic
pointer swap. `eggpool rehash` serializes reloads over the Unix control socket.

Deep dives: [Core](deep-dive-core.md), [Control plane and rehash](deep-dive-control.md),
[Runtime](deep-dive-runtime.md).

### 3. HTTP server adapters

`rust/src/server/mod.rs` builds the Axum router and passes its pre-bound listener
to EggServe 0.4.0 (`eggserve-server` with `tower`) for downstream HTTP/1
transport via the server-owned `TowerToEggserve` (`with_policy` +
`RequestBodyPolicy::Stream`, 1 GiB ceiling above the live generation-owned
request limit, parser ceilings, 5 s drain inside the 10 s foreground
deadline).
EggServe owns HTTP parsing, connection transport, and connection drain;
EggPool continues to own `AppState` (API key,
`Database`, `RuntimeManager`, body-task tracker), and owns foreground
lifespan, signal handling, and quiesce/drain/close shutdown. Siblings stay
thin: `middleware.rs` (constant-time Bearer/`x-api-key` auth, generation-lease
admission, `max_request_body_bytes` bounding, loopback exemption; `/api/integrations/*`
is always authenticated and never inherits a dashboard-public exemption),
`health.rs` (`GET /v1/healthz`, `GET /v1/readyz`, `GET /v1/models`,
`GET /api/integrations/v1/profile`, `GET /api/stats/runtime`, `GET /api/stats/update`, `GET /api/status`), `inference.rs`
(`chat_completions`, `messages`, `responses`, `responses_compact`; finite vs. stream dispatch on the
`stream` flag; exactly one `coordinator::endpoints::execute_endpoint` call
per request (`execute_finite`/`execute_stream` are thin wrappers over it),
compact via finite-only `execute_compact_finite`), `dashboard/`
(thin route facade plus bounded read projections, static/theme delivery,
shared formatting, and page-family renderers).
Route topology (every route registered by `rust/src/server/mod.rs`):
inference at `/v1/chat/completions`, `/v1/embeddings`, `/v1/messages`,
`/v1/responses`, `/v1/responses/compact` (bounded distinct compaction
operation, not a Responses alias); discovery and health at `/v1/models`,
`/v1/healthz`, `/v1/readyz`; observability at `/api/status`,
`/api/stats/runtime`, `/api/stats/update`, `/api/integrations/v1/profile`,
`/api/stats/summary` plus the dashboard-gated compat/observability JSON
(`/api/stats/transcoding`, `/api/stats/cache-observability`,
`/api/stats/canonical-request-segmentation`, `/api/stats/cache-stability`,
`/api/stats/request-shaping`, `/api/timeseries`, `/api/timeseries/grouped`);
managed-user at `/login`, `/logout`, `/account`, `/account/landing`,
`/account/password`, `/my-account`, `/my-account/models`,
`/my-account/clients`, `/my-account/clients/{target}`,
`/my-account/requests`, `/my-account/support` (mounted only under an
operator-public profile), `/my-account/upstreams`,
`/my-account/upstreams/remove`, `/account/tokens`,
`/account/tokens/revoke`, `/usage`, `/api/user-budget`, and the member
accounting actions `/account/billing/overflow`, `/account/billing/spend-order`,
`/account/billing/topup`,
`/account/billing/plan`, `/account/billing/consent`,
`/account/billing/auto-topup` (mounted only when ledger accounting is enabled);
the operator payment boundary at `/payments/credit` (a machine route mounted
only when `[payments]` carries a grant credential); operator-public surface at
`/site`, `/site/stats`, `/site/pricing`, `/site/about`, `/site/faq`,
`/site/terms`, `/site/privacy`, `/site/quickstart`, the bounded public model
family at `/site/models` (the directory of the models this instance
publishes), `/site/models/{model_id}` (exactly one segment, only for a model
the operator's offering declares and this instance can serve) and
`/site/models/compare` (two published models, visitor-chosen), the operator's own
Markdown pages at `/site/pages/{slug}` (exactly one slug-shaped segment),
the code-owned documentation section at `/site/docs`, `/site/docs/quickstart`,
`/site/docs/api`,
`/site/docs/clients`, `/site/docs/models`, `/site/docs/limits`,
`/site/docs/troubleshooting`, `/site/robots.txt`, `/site/sitemap.xml`,
`/site/static/logo/{digest}`, `/site/static/favicon/{digest}`, and the self-service
registration routes
`/site/register`, `/site/register/resend`, `/site/verify`, `/site/recover`,
`/site/reset` (mounted only under an operator-public deployment profile with
`[registration].enabled`), and `/site/invite` (mounted only when
`[registration].invitations_enabled` is true); dashboard pages at
`/` (the front door: under an operator-public profile it answers with the public
site for a visitor who is not a signed-in operator and with the console for one
who is; a closed profile keeps the console there), `/accounts`,
`/models`, `/models/{*model_id}`, `/latency`, `/events`,
`/timeseries`, `/bandwidth`, `/pings`, `/reliability`, `/routing`,
`/routing/policy`, `/traces`, `/runtime`, `/cache`, `/users`, `/profiles`,
`/admin/plans`, `/admin/audit`, `/admin/registration`, `/admin/invitations`,
`/admin/billing`, `/admin/site`, `/admin/site/pages`,
`/admin/site/pages/edit`, `/admin/site/offering`, `/api/admin/audit/export`;
admin actions at `/admin/users/create`, `/admin/users/state`,
`/admin/users/password`, `/admin/users/token`, `/admin/users/revoke-tokens`,
`/admin/users/profile`, `/admin/users/override`, `/admin/users/plan`,
`/admin/users/plan/remove`,
`/admin/users/override/remove`, `/admin/users/budget`,
`/admin/models/facts`, `/admin/site/state`, `/admin/site/page`,
`/admin/site/pages/save`,
`/admin/site/pages/delete`, `/admin/site/pages/preview`,
`/admin/invitations/create`,
`/admin/invitations/revoke`, `/admin/plans/listing`,
`/admin/plans/create`, `/admin/plans/update`,
`/admin/users/upstream/default`, `/admin/users/upstream/grant`,
`/admin/users/upstream/add`, `/admin/users/upstream/remove`,
`/admin/budget/instance`, `/admin/budget/instance/remove`,
`/admin/profiles/create`, `/admin/profiles/default`, `/admin/profiles/prepaid`,
`/admin/profiles/update`, `/admin/profiles/delete`, `/admin/profiles/rule`,
`/admin/profiles/rule/remove`, `/admin/profiles/prefer`,
`/admin/billing/tariff`, `/admin/billing/settlements/{settlement_id}/retry`,
`/admin/billing/grant`, `/admin/billing/adjustment`,
`/admin/billing/topup/reenable`,
`/admin/routing/mode`, `/admin/routing/model-policy`,
`/admin/routing/model-policy/remove`, `/admin/routing/metadata`,
`/admin/routing/metadata/remove`, `/admin/routing/capacity`,
`/admin/routing/capacity/remove`; statics at
`/static/dashboard.css`, `/static/dashboard.js`, `/static/chart.js`,
`/static/favicon.svg`, `/static/theme.css`. The per-surface behavior of each
family is owned by its deep dive, not by this index.

Deep dives: [Request lifecycle](deep-dive-request-lifecycle.md),
[Dashboard](deep-dive-dashboard.md), [Runtime](deep-dive-runtime.md).

### 4. Request admission

`rust/src/request/` stops before routing or provider submission. `admission.rs`
bounds JSON parsing (depth/collection caps) and emits `AdmittedRequest`
(canonical `CanonicalRequest` + native Responses preservation envelope +
token estimates + routing facts). `body.rs` owns deterministic compact JSON
encoding; `limits.rs` owns overflow-safe media/token/reservation estimators
and surface-aware output-token resolution; `resource_budget.rs` owns the
effective body ceiling (`max(64 MiB, live limit)`, capped at 256 MiB).
The finite `/v1/embeddings` operation uses `request/embeddings.rs` for a
separate text/vector contract and never enters the dialogue IR. Its endpoint
reuses principal/model-policy admission, while provider selection requires an
exact operator-qualified model and fixed embeddings path. Text/vector content
is not logged or persisted; missing upstream usage remains unknown.

Deep dives: [Request lifecycle](deep-dive-request-lifecycle.md),
[Transcoding](deep-dive-transcoder.md).

### 5. Coordinator (request lifecycle)

`rust/src/coordinator/` owns endpoint detection, bounded preparation,
model/account routing, durable request/attempt state, provider dispatch,
response adaptation, retry classification, and terminal finalization.
`finite.rs` loops non-streaming attempts; `streaming/coordinator.rs` owns the
pre-handoff streaming loop (header wait, status decode, first-byte prefetch,
retry/alternate-wire decisions); `streaming/execution.rs` owns the single
post-handoff body/cancellation owner (`StreamingExecution`,
`PendingStreamFinalization`); `streaming/terminal.rs` classifies EOF/terminal
outcomes without reparsing wire events; `streaming/timeout.rs`, `types.rs`,
`diagnostics.rs` hold timeout policy, contracts, and secret-free counters.
Supporting services: `publication.rs` (durable request/attempt/reservation
publication), `finalization.rs` (`FinalizationSupervisor`, durable terminal
convergence), `attempt.rs` (single prepared/submitted attempt; borrowed
`AttemptPreparation` ends before provider I/O, `PreparedUpstreamAttempt` fully
owned), `failure.rs`
(`FailureDecisionEngine` over `FailureSource`/`FailureCategory`/`RetryScope`/
`NextAction` with a single-application `EffectLedger`; `RetryPolicy`
`max_attempts` default 3 gates both account retry and wire retry), `wire_resolver.rs` (bounded
process-owned wire candidate ordering), `endpoints.rs`/`semantic.rs`/
`reconciliation.rs` (surface detection, semantic helpers, crash repair hooks).
Retry is structurally unavailable after the streaming handoff
(`!response_started && !downstream_started`).
The production compact endpoint uses a private single-owner execution input so
the preserved JSON tree is not duplicated, while public finite constructors
remain unchanged.

Deep dives: [Request lifecycle](deep-dive-request-lifecycle.md),
[Retry](deep-dive-retry.md).

### 6. Wire codecs and transcoding

`rust/src/wire/` is the closed, provider-independent codec boundary.
The neutral sans-I/O kernel is the single source of truth in
`rust/crates/eggpool-wire/` (IR, decoder, adaptation, codecs, registry as
`profile.rs`, streaming machines, fidelity/provenance/conformance; no
credentials/env/fs/net/clock/rng/async/DB/log side effects). Root
`rust/src/wire/` modules are narrow facades (`pub use eggpool_wire::...`)
preserving the canonical `wire::ir` path; `wire::adapters.rs` is the
EggPool-owned extraction seam (maps catalog/request/routing/config facts
into neutral kernel types — explicitly not kernel) and `wire::runtime.rs`
is the EggPool-owned selection-time join (`WireRuntime`,
`WireStream`, `PreparedRequest`, `FiniteResponse`). Guarded by
`wire_extraction_contract` + `wire_kernel_boundary`.
The canonical semantics live in the neutral kernel crate, not in the root
files: `eggpool_wire::ir` carries the canonical
request/reasoning/usage/tool/response/stream-event model before adaptation,
`eggpool_wire::codec` carries the closed codec contract, and
`eggpool_wire::codecs` with `eggpool_wire::additional_codecs` carry the
per-surface codecs (OpenAI Chat, Anthropic Messages, OpenAI Responses,
Gemini variants), `eggpool_wire::profile` (the registry) admits only
compiled codec IDs, `eggpool_wire::stream` carries the bounded SSE framing
and the canonical stream join (`SseDecoder` framing,
`StreamEventDecoder::observe_native_push`, stateful `ClientStreamEncoder`)
and the terminal summaries, `eggpool_wire::adaptation` carries the
reasoning/tool/capability and loss policy, `eggpool_wire::decode` carries
the pure structural decoder with `DecodeLimits`, `eggpool_wire::fidelity`,
`eggpool_wire::provenance`, and `eggpool_wire::conformance` carry the
source-native residue and conformance facts, and `eggpool_wire::tool_calls`
carries the neutral tool-call accumulator. The root files `ir.rs`,
`codec.rs`, `codecs.rs`, `additional_codecs.rs`, `stream.rs`,
`adaptation.rs`, `decode.rs`, `fidelity.rs`, `provenance.rs`,
`conformance.rs`, `registry.rs`, and `tool_calls.rs` are compatibility
facades that re-export exactly those kernel modules under the canonical
`wire::` path; they carry no implementation of their own. EggPool's own wire
code is `wire::runtime.rs` (the selection-time join: `WireRuntime`,
`WireStream`, `PreparedRequest`, `FiniteResponse`) and `wire::adapters.rs`
(the extraction seam, explicitly not kernel).
Two bounded Responses paths:
canonical semantic adaptation and source-native same-surface preservation
(ordered items, encrypted reasoning, native tools preserved; alias targets
rewrite only EggPool-owned `model`). `custom` tools map to
`CanonicalToolKind::Freeform` and client-executed `tool_search` maps to
`CanonicalToolKind::DeferredSearch`, both with per-request-declaration
unwrapping; hosted/server search stays native-only. Streaming has native
observe-and-forward (unknown valid events preserved) and bounded
cross-surface synthesis (indexed completed items, stable response ID,
`call_id`-paired tool outputs, `response.completed` required).

Deep dive: [Transcoding](deep-dive-transcoder.md).

### 7. Providers and outbound transport

`rust/src/providers/` stops at neutral HTTP transport: `transport.rs`
(`ProviderHttpClient`, `ProviderBody`, `ProviderResponse`, `TransportError`),
`client_pool.rs` (generation-owned per-account pool over an immutable nested
topology with atomic close). No auth/wire/retry here;
credentials render only at dispatch-header construction. Proxy construction
crosses the listener-free `eggress-outbound` boundary
(`OutboundConnector::from_pproxy_uri` for single-hop and `__`-separated
multi-hop; explicit `direct://` validated through Eggress but using the
direct Eggfetch client). The root `ssh` capability forwards to
`eggress-outbound/ssh` plus the compatibility crate's SSH translation support
(pproxy-style SSH needs both);
`--no-default-features` keeps direct/non-SSH proxy paths and rejects SSH proxy
config as `TransportError::ProxyConfiguration` before dialing. Provider
underlying HTTP is Eggfetch (`eggfetch-core` 0.4.1 with
`native-http1` + `tls-rustls`: HTTP/1.1, `ring`, TLS 1.2,
WebPKI roots, bounded pooling, standard and advanced routing; direct
Hyper/Hyper-util/Hyper-Rustls dependencies remain only for the separate
`operations/update.rs` owner and the `test-support` TLS-peer seam); proxied routes
add only a thin Eggress `Dialer` supplying the raw route stream, with origin
TLS still owned by Eggfetch. There is no `eggress-embed` facade in the graph.
Route failures arrive as typed
`OutboundConnectError` kind/stage facts mapped into the stable proxy
`TransportError` categories without message-string inspection. The native
profile deliberately excludes
Eggfetch's `http1` high-level alias, URL/retry/redirect/Basic-auth policy,
built-in proxy support, HTTP/2/3, compression, native roots, JSON, cookies,
and multipart, plus `Timeout.total`. `rust/Cargo.toml` plus `cargo tree -e features` is the
dependency authority; `deny.toml` + `cargo deny check` gates
licenses/advisories/sources/duplicates. `unsafe_code = "forbid"` is a repo
invariant.

Deep dive: [Providers](deep-dive-providers.md).

### 8. Routing, quota, health, accounts, catalog, semantic model routing

`rust/src/routing/` (`router.rs`, `eligibility.rs`, `fairness.rs`, `claim.rs`)
does deterministic, load-based (never cost-based) selection and claim
transactions over `AccountRegistry`, `ModelCatalogCache`, `QuotaEstimator`,
`HealthManager`, quarantine, and fairness rotor. `rust/src/quota/`
(`state.rs`, `estimator.rs`, `scorer.rs`) owns windowed quota state and
fair-share scoring. `rust/src/health/` (`health_manager.rs`, `backoff.rs`,
`circuit_breaker.rs`, `quarantine.rs`, `repository.rs`) applies
the narrowest safe effect (pair quarantine vs. account breaker) and persists
only restart-safety state. The generation build path constructs the health
repositories, hydrates the generation's health manager and quarantine from the
persisted backoff and quarantine rows before publication, attaches the
quarantine to the router so the eligibility gate is live, and mirrors the
routing path's failure effects back into the same tables outside the selection
lock; expired rows are retired on the bounded database maintenance schedule.
`rust/src/accounts/` (`registry.rs`) owns static
identity/credential boundaries. `rust/src/catalog/` (`cache.rs` in-memory read
authority, `refresh.rs` fetch/normalize/persist) owns provider-scoped
discovery, capability/pricing/limits/withdrawal, and bounded model-info
enrichment attached to the generation-leased refresh (no separate scheduler).
`rust/crates/eggpool-model-routing/` (neutral, Rust 1.81-compatible:
validation/compilation, route IDs, fingerprints, hashed session identities) vs.
`rust/src/model_router.rs` (app-owned Tokio TTL/LRU/single-flight affinity
cache, TOML adaptation). Selectors choose a model before provider routing and
cannot pin accounts, bypass health/quota, or reselect after submission.

Deep dives: [Routing and quota](deep-dive-routing.md),
[Health](deep-dive-health.md), [Catalog](deep-dive-catalog.md),
[Model info](deep-dive-model-info.md), [Data models](deep-dive-models.md).

### 9. Persistence (SQLite)

`rust/src/db/` (`connection.rs` serialized `tokio-rusqlite` gate with
`bundled`/`backup` features and explicit caller-owned transactions;
`migrations.rs` checksum-validated runner; `domains/` production persistence
owners for identity, sessions, registration, policy, accounts, lifecycle,
billing, coordinator, catalog, models, ping, dashboard, usage, health, metrics,
public statistics, read models, and retention; `types.rs` shared DTOs;
`contract/` typed operation catalog/port, declaration checks, and SQLite
contract adapter; `mod.rs` facade; feature-gated `qualification.rs`
tooling-only collector) owns the persistence boundary. Production domain SQL
runs through `db/sql.rs::Connection` closures under `db/domains/`; M013's
checked entry points enforce `OperationSpec` declarations for calls routed
through them, not every SQL closure. `db/` owns only the `backup_to` snapshot
primitive; backup orchestration lives in `operations/backup.rs` and crash
repair in `runtime_lifecycle/recovery.rs` plus coordinator reconciliation.
Migrations (`rust/assets/db/migrations/`, currently v1–v90 with
`checksums.json`) are embedded and immutable; commit or ownership ambiguity
fails closed; startup reconciliation repairs only covered states.
Repositories accept no unbounded diagnostic content and never store
credentials, prompts, raw bodies, or cache keys.

Deep dive: [Database](deep-dive-database.md).

### 10. Runtime generations, background work, shutdown

`rust/src/runtime_lifecycle/` splits by ownership: `process.rs`
(`ProcessRuntime`: DB, affinity, wire resolver, task supervisor, metrics
coalescer, update-checker state), `generation.rs` (`RuntimeGeneration`
immutable snapshot + `RuntimeGenerationFactory::prepare` single construction
path), `lease.rs` (slots, `GenerationLease`, finalization guards), `manager.rs`
(`RuntimeManager` `ArcSwap` active pointer, two-phase staged swap,
max 4 retiring generations), `recovery.rs` (bounded one-shot crash
reconciliation, max 1024 passes), `diagnostics.rs` (secret-free projections),
`mod.rs` (facade/re-exports only). `rust/src/task_supervisor.rs` supervises
fixed-delay `RuntimeTaskSpec` tasks with `TaskOwnership::{Process,
ActiveGenerationLeased}`: process-owned (WAL checkpoint, metrics flush, update check,
auto backup) vs. generation-leased (catalog refresh, retention/cleanup);
`operations/metrics.rs` coalescing and `operations/update.rs` freshness probes
plug in here. Shutdown closes admission, retires the active generation, joins
supervised/finalization work, then disconnects the DB (quiesce → EggServe
control + completion wait → control close → tasks → metrics flush → body
drain → generation manager → DB close, with `ShutdownPhase`/`ShutdownReport`
evidence; max 4 retiring generations; bounded one-shot crash reconciliation,
max 1024 passes).

Deep dives: [Runtime](deep-dive-runtime.md), [Background tasks](deep-dive-background.md).

### 11. Operations and local lifecycle

`rust/src/operations/` holds small process-local services (no second
runtime/reload authority): `lifecycle.rs` (start/stop/restart/ensure-running/
watchdog composition), `process.rs` (PID files, health/control probes,
identity proof), `paths.rs` (canonical config/data/state/log/PID/socket
resolution; production `/etc/eggpool`, `/var/lib/eggpool`, `/var/log/eggpool`
vs. XDG personal layout; `$EGGPOOL_CONFIG`, `$EGGPOOL_ENV`,
`$EGGPOOL_RUNTIME_DIR` aware), `control.rs` (Unix-domain JSON control protocol: only `command = "reload_config"`;
`rehash` sends over the socket while `runtime-status` is served over HTTP
`GET /api/stats/runtime`), `config_mutation.rs` (comment-preserving
atomic TOML edits + `classify_transition`-carrying apply), `terminal.rs`
(TTY-only `j/k`/arrow interactive selector with a deterministic line-oriented
fallback for non-TTY use; `Ctrl-C` stays `MutationError::Interrupted` to
`BootstrapError::Interrupted` exit 130 behind one termios guard, qualified by
safe `openpty` PTY tests), `deploy.rs`(systemd/logrotate/cron rendering, install/uninstall), `backup.rs` (staged
atomic ZIP `BACKUP_FORMAT_VERSION=1` with `META` + config + optional `.env` + consistent SQLite
snapshot via `backup_to`; restore requires stopped service), `update.rs` (GitHub release
discovery, SHA-256 verification, atomic transition; background probes are
conservative, exact-version resolution is explicit), `catalog.rs` (embedded
installable-releases catalog), `provenance.rs` (install-provenance detection),
`operator.rs` (account/explain/stats/catalog/transcoding/cost/model-info
operator services), `status.rs` (compact proxy/provider health aggregation:
typed snapshot, shared readiness evaluation, bounded reason codes; no outbound
probes, no secret/raw-error output), `metrics.rs` (bounded scalar-only coalescer),
`integrations.rs` (EggPool adapter over the portable
`eggpool-client-config` crate for `eggpool configsetup` and read-only
`eggpool configremote`; Codex emits
HTTP/SSE Responses TOML with `env_key = "EGGPOOL_API_KEY"`, printable by
default, no embedded secret; OpenCode V1 uses `{env:EGGPOOL_API_KEY}` with the
Responses-capable `@ai-sdk/openai` runtime while V2 uses
`env: ["EGGPOOL_API_KEY"]` with
`@opencode/ai/providers/openai-compatible/responses`; Codex/OpenCode share one
conservative provider-neutral projection plus managed
`--apply`/`--sync`/`--check`/`--remove`/`--dry-run` lifecycle with ownership
manifests, previous-entry captures, and owned-field (not whole-file) drift
refusal; `configremote` exports secret-free `epc1` tokens
and `eggpool.configremote/v1` JSON (with a version-pinned verified-bootstrap
section) from the advertised `[integrations].advertise_base_url`
without key creation or config mutation; `--shell posix|powershell|all`
selects the rendered desktop bootstrap invocation; the authenticated
`GET /api/integrations/v1/profile` serves the same projection with
deterministic revision/ETag; `Config`/catalog/DB/key/endpoint/CLI/file IO
stays here, portable projection/profiles/tokens/V1/V2 renderers/JSONC
mutation stay in the crate;
`rust/crates/eggpool-connect/` is the transactional desktop counterpart with
an explicit state machine, byte-exact backups, atomic writes, and automatic
rollback).

Deep dives: [Control plane](deep-dive-control.md),
[Deployment](deep-dive-deployment.md), [Backup/restore](deep-dive-lifecycle.md),
[Integrations](deep-dive-integrations.md), [Metrics](deep-dive-metrics.md).

### 12. Observability and security

Observability is bounded, deterministic, and metadata-only: request/usage/
latency/failure/reasoning/routing facts via `operations/metrics.rs` (scalar-only
coalescer, `low_wear` default) and
coordinator instrumentation; routing traces record decisions, not prompts;
`eggpool status` / `GET /api/status` project the compact proxy/provider health
snapshot from `operations/status.rs` (shared readiness evaluation with
`readyz`, no outbound probes) while `runtime-status --json` and `/api/stats/runtime` keep the deep
process/runtime diagnostics, all without secrets. Security is request limits, API-key auth
(constant-time `Bearer`/`x-api-key`, loopback exemption),
header filtering, credential redaction, owner-only socket/state permissions
(`0o700` runtime dir, `0o600` socket and secret files), and safe filesystem handling. Raw
bodies, prompts, cache keys, token values, and provider bodies stay out of
persistence/logs/diagnostics.

Deep dives: [Observability](deep-dive-observability.md),
[Metrics](deep-dive-metrics.md), [Dashboard](deep-dive-dashboard.md),
[Security](deep-dive-security.md).

### 13. On-prem user access

`rust/src/identity.rs` owns local downstream identities: the `users`,
`user_credentials`, and `user_access_state` records, Argon2id password
verification (fixed parameters, bounded hashing concurrency before the SQLite
gate), high-entropy `epk1_` personal credentials stored as digests only, the
administrative audit trail, and the request-attribution types. Agent-token
scopes are enforced by `server/middleware.rs` using the fixed path map in
`identity.rs`; browser sessions and legacy shared keys remain outside that gate.
`rust/src/security_events.rs` owns a bounded, drop-tolerant, process-supervised
writer for minute-aggregated authentication and authorization outcomes. The
administrator audit page reads its capped, durable, content-free projection;
records exclude credentials, usernames, raw IP addresses, prompts, headers, and
request bodies. The
`legacy_unmigrated` → `admin_initialized` → `managed` access-state singleton
is the explicit switch from the shared server key to managed access; a
partial unique index keeps at most one active administrator.
`rust/src/web_session.rs` owns opaque `eps1_` browser sessions (digest-only,
7-day expiry, 12-hour idle window, asymmetric `HttpOnly` session/CSRF
cookies) and the bounded local login throttling. `rust/src/server/auth.rs`
owns the browser login surface, the same-origin/CSRF checks, and the
forwarded-HTTPS validation that refuses a password prompt over an unsafe
transport. `rust/src/model_policy.rs` owns versioned per-user model
authorization: profile rules, exact per-user overrides, and instance denials
resolved in that order over a role-safe default, with a revision-guarded
bounded cache and an immutable snapshot per admitted request. Profiles also
carry optional member ceilings for concurrency, requests per minute, and
requested tokens per second; plan assignments inherit the referenced profile's
tier. See [Routing and quota](deep-dive-routing.md) for enforcement.
These ceilings constrain admission, not route ranking: concurrency is intersected with existing member rules and the instance ceiling at publication; requests-per-minute and requested-tokens-per-second use bounded process-local buckets that reset on restart. Rate refusals happen before provider submission and do not alter candidate scores, provider health, or backoff.
`rust/src/user_budget.rs` and `rust/src/instance_budget.rs` own the per-user
and instance-global budget
scopes: daily and monthly rules with explicit `estimated`/`hard` enforcement,
worst-case holds for `hard`, checks and holds in the same publication
transaction as the request reservation, and settlement of one daily and one
monthly bucket at terminalization. `rust/src/server/dashboard/admin.rs` owns
the admin and member HTML surfaces as thin CSRF-validated adapters.
`rust/src/personal_upstream.rs` owns personal upstream grants and bindings.
The plaintext secret stays in the config-adjacent environment file, and
routing eligibility excludes a bound account from every principal except its
owner. The subsystem owns no router, no upstream dispatch, and no second database
writer; `server/middleware.rs` keeps the route-role gate, `coordinator/`
keeps publication and settlement, and `routing/`, `quota/`, and `health/`
keep owning upstream accounts, provider quota, and provider health.

Deep dive: [On-prem user access](deep-dive-on-prem-user-access.md).

### 14. Capabilities at a glance

- Inference surfaces: `POST /v1/chat/completions`, `POST /v1/messages`,
  `POST /v1/responses` (finite + SSE streaming; Responses stateless contract
  as above), `POST /v1/responses/compact` (finite-only bounded distinct
  compaction operation; native compact-capable upstreams only).
- Discovery/health: `GET /v1/models`, `GET /v1/healthz`, `GET /v1/readyz`,
  `GET /api/status` (authenticated compact snapshot), `GET /api/stats/runtime`,
  `GET /api/stats/update`, `GET /api/integrations/v1/profile` (authenticated
  versioned sanitized projection with deterministic revision/ETag; `/v1/models`
  unchanged).
- Dashboard: pages plus `/api/stats/summary` and the dashboard-gated
observability JSON (`/api/stats/transcoding`, `/api/stats/cache-observability`,
`/api/stats/canonical-request-segmentation`, `/api/stats/cache-stability`,
`/api/stats/request-shaping`, `/api/timeseries`, `/api/timeseries/grouped`);
observational only.
- On-prem user access: local downstream identities with Argon2id passwords and
revocable per-user agent tokens (`eggpool users …`), browser login behind a
session/CSRF boundary, versioned per-user model policy, and per-user and
instance-global daily/monthly budgets. Tool calls on the inference APIs are
returned to the client. `GET /api/admin/audit/export` and `eggpool audit export`
project content-free administration and inference facts for an administrator, and
`eggpool settlements export` streams the immutable settlement records with
their delivery facts as JSONL.
The admin and member surfaces are the
`/admin/*`, `/users`, `/profiles`, `/account*`, `/my-account*`, and `/usage`
routes; see [On-prem user access](deep-dive-on-prem-user-access.md).
- CLI: full command tree in §1 (`status` is the concise provider health
  summary, `runtime-status` the detailed diagnostics; `configremote codex|opencode`
  is the read-only remote exporter); `runtime.rs` keeps
  prompts/presentation/exit codes, `operations/lifecycle.rs` keeps reusable
  workflows, `operations/status.rs` keeps health aggregation,
  `server/*` stays thin. Desktop: `eggpool-connect plan|install|verify|
  backups|restore|remove` (secret-free `epc1` input, credential via
  `EGGPOOL_API_KEY`/TTY/`--api-key-stdin`, byte-exact backups, atomic writes,
  automatic rollback, stable exit codes) reached via version-pinned reviewed
  bootstraps (`packaging/connect/`, SHA-256 against the release SHA256SUMS);
  helper release assets (`connect_artifacts`, Windows x86_64 included) are
  typed separately from the proxy triple and never imply Windows proxy support.
- Config profiles: full `rust/config.example.toml` (LAN bind, public read-only
  dashboard) plus low-wear
  `rust/config.sbc.example.toml` (WAL cap, trace off, `low_wear` metrics,
  model-info/backup disabled, deliberate loopback-only bind;
  request/accounting durability preserved).
- Codex contract: `[model_providers.eggpool]` Responses shape with
  `wire_api = "responses"`, `supports_websockets = false`, generated
  `model_catalog_json` picker discovery, optional explicit model/alias,
  server `base_url`, and `EGGPOOL_API_KEY` env contract (pre-existing
  tables restored exactly on remove); OpenCode V1 uses the
  Responses-capable `@ai-sdk/openai` runtime with `{env:EGGPOOL_API_KEY}`
  and V2 uses `@opencode/ai/providers/openai-compatible/responses` with
  `env: ["EGGPOOL_API_KEY"]`, both with JSONC-preserving mutation;
  see [Integrations](deep-dive-integrations.md).

### 15. Native dependencies and feature gates

`rust/Cargo.toml` authority: Tokio, Hyper/Hyper-util/Hyper-Rustls/Rustls,
Eggfetch (`eggfetch-core` 0.4.1 `native-http1` + `tls-rustls`, provider
transport),
Axum/Tower, Clap, Serde/TOML/JSON, SHA-2, `tokio-rusqlite` (bundled/backup),
Nix, Zip, Tracing, Eggress 1.0.12 (optional SSH capability), plus the path
crates `eggpool-model-routing`, `eggpool-client-config` (which owns Base64
for portable `epc1` tokens), `eggpool-provider-profile` (secret-free sans-I/O
provider metadata plus the canonical bundled profile asset), and the
`eggpool-connect` desktop binary (narrow
Hyper/Rustls HTTPS fetch only; no Axum, SQLite, or Eggress). Default `ssh`
supports SSH upstreams through the listener-free outbound connector;
`--no-default-features` still
compiles/tests, keeps direct/non-SSH proxy, and rejects SSH proxy config
pre-dial. Test-only `test-support` adds deterministic local TLS peers through
the private non-SSH test-root adapter; protocol fixture crates stay dev-only.

Deep dives: [Providers](deep-dive-providers.md), [Core](deep-dive-core.md).

### 16. Tooling and tests (not a runtime fallback)

Release/validation tooling only: `scripts/` validators/builders/qualifiers
(`validate_release_docs.py`, `validate_runtime_package_boundary.py`,
`validate_release_artifacts.py`, `validate_release_workflow.py`,
`build_release_artifacts.py`, qualification harnesses), `tests/tooling/`
pytest suite, `packaging/` release manifests. No Python runtime fallback; never
 import the retired application. Native tests live in `rust/tests/` (serial
 `--test-threads=1`): `cli_contract`, `coordinator_c007`–`c011`, `c013`–`c014`
 (there is no `c012`) +
  `coordinator_boundaries`/`finalization`/`publication`, `wire_*`
(`codecs`, `stream`, `runtime`, `qualification`, `adaptation`, `profiles`,
`multimodal`, plus the kernel-seam guards `wire_extraction_contract` and
`wire_kernel_boundary`), `operations_o002`–`o010`, `runtime_lifecycle_r002`–`r013`,
`routing_*` (including `routing_claims`, `routing_domain`,
`routing_domain_d008`, `routing_selection_efficiency`), `quota`, `health`, `catalog_refresh`, `model_router`,
`database_compatibility`, `provider_transport`, `server_transport`,
`status_command`, `canonical_request`, `build_manifest`, `codex_responses_compat`,
`codex_compaction_compat`.

Deep dives: [Core](deep-dive-core.md), [Deployment](deep-dive-deployment.md).

## Review index

| Module / concern | Authority paths | Deep dive |
|---|---|---|
| Entry, CLI, errors | `rust/src/main.rs`, `rust/src/lib.rs`, `rust/src/cli.rs`, `rust/src/runtime.rs`, `rust/src/error.rs`, `rust/src/version.rs` | [Core](deep-dive-core.md) |
| Operations CLI surface | `rust/src/runtime.rs`, `rust/src/cli.rs`, `rust/src/operations/` (local operator commands; `runtime.rs` dispatches and renders, `operations/` owns the local services) | [Core](deep-dive-core.md), [Control](deep-dive-control.md), [Metrics](deep-dive-metrics.md) |
| Config, reload policy, reload | `rust/src/config.rs`, `rust/src/config_reload_policy.rs`, `rust/src/reload.rs`, `rust/build.rs`, `rust/build_support.rs` | [Core](deep-dive-core.md), [Control](deep-dive-control.md), [Runtime](deep-dive-runtime.md) |
| HTTP adapters | `rust/src/server/` | [Request lifecycle](deep-dive-request-lifecycle.md), [Dashboard](deep-dive-dashboard.md), [Runtime](deep-dive-runtime.md) |
| On-prem user access | `rust/src/identity.rs`, `rust/src/web_session.rs`, `rust/src/model_policy.rs`, `rust/src/user_budget.rs`, `rust/src/instance_budget.rs`, `rust/src/personal_upstream.rs`, `rust/src/server/auth.rs`, `rust/src/server/dashboard/admin.rs` | [On-prem user access](deep-dive-on-prem-user-access.md) |
| Public deployment surface | `rust/src/deployment.rs` (profile vocabulary and prerequisites), `rust/src/public_site.rs` (branding snapshot and embedded `SITE_CSS` pixel design system, including the script-free statistics interaction rules), `rust/src/public_site_content.rs` (operator-stored content and appearance on `public_site_state`, migration v80, plus the provider-free plan-offer and tariff-rate projections), `rust/src/theme.rs` (shared console theme, the code-owned public default palette, and the derived public palette), `rust/src/server/public_site.rs` (the `/site` route group, including the two code-owned discovery documents, the fallback icon, the page head the model pages, the directory, the comparison, and the statistics page lead with, the fact tables' label and value roles, the connected metric strip, the dated freshness stamp, the reading measure a note keeps, the flat sections and the section heads the statistics, model, directory, and comparison pages render through, the statistics chart's dense traffic columns with their labels across the top and chip legend, the model page's own daily area chart over its raw strip and the aligned table of the same figures, and the interactive statistics renderer: the window radio group over the three published windows, the metric radio group, the panels they switch, the chart-aligned table, the share bars, the model leaderboard, and the methodology block), `rust/src/server/member_surface.rs` (the signed-in member's own pages: the public sign-in document, the member document shell, the public-vocabulary bodies, the member navigation, and the one profile-and-role gate that decides whether a page is the public product or the console), `rust/src/public_site_docs.rs` (the six code-owned documentation topics and the origin token their examples carry), `rust/src/public_offering.rs` (the operator's stored, ordered, bounded offering and its published projection), `rust/src/public_model_facts.rs` (the pure fact sheet, its classes, and its limits precedence), `rust/src/operations/model_info_facts.rs` (the operator's audited per-model fact supply), `rust/src/server/dashboard/offering.rs` and `rust/src/server/dashboard/model_facts.rs` (the two console editors), `rust/src/email.rs` (the SMTP mail boundary), `rust/src/registration.rs` (pending registrations, invitations via migration v81, tokens, throttles), `rust/src/server/registration.rs` (registration and invitation routes), `rust/src/server/dashboard/invitations.rs` (operator invitation actions) | [Routing](deep-dive-routing.md), [Dashboard](deep-dive-dashboard.md), [On-prem user access](deep-dive-on-prem-user-access.md) |
| Billing settlement and prepaid ledger | `rust/src/billing/` (tariff, settlement, delivery, contract, ledger, payments), `rust/src/coordinator/publication.rs` (the admission snapshot and the admission split), `rust/src/coordinator/finalization.rs` (the durable settlement insert and the ledger debit), `rust/src/server/payments.rs` (the operator credit route) | [Billing settlement](deep-dive-billing.md), [the payment boundary](../docs/payment-boundary.md) |
| Admission | `rust/src/request/` | [Request lifecycle](deep-dive-request-lifecycle.md), [Transcoder](deep-dive-transcoder.md) |
| Coordinator finite/streaming | `rust/src/coordinator/`, `rust/src/coordinator/streaming/` | [Request lifecycle](deep-dive-request-lifecycle.md), [Retry](deep-dive-retry.md) |
| Publication/finalization/failure | `rust/src/coordinator/publication.rs`, `rust/src/coordinator/finalization.rs`, `rust/src/coordinator/failure.rs`, `rust/src/coordinator/attempt.rs`, `rust/src/coordinator/wire_resolver.rs` | [Request lifecycle](deep-dive-request-lifecycle.md), [Retry](deep-dive-retry.md) |
| Wire/transcoding | `rust/src/wire/` (facades + `adapters.rs` seam + `runtime.rs` join), `rust/crates/eggpool-wire/` (neutral kernel) | [Transcoder](deep-dive-transcoder.md) |
| Providers/transport | `rust/src/providers/`, `rust/src/provider_profile.rs` + `rust/crates/eggpool-provider-profile/` (shared profile contract) | [Providers](deep-dive-providers.md) |
| Routing/quota/health/accounts | `rust/src/routing/`, `rust/src/quota/`, `rust/src/health/`, `rust/src/accounts/` | [Routing](deep-dive-routing.md), [Health](deep-dive-health.md) |
| Catalog/model-info | `rust/src/catalog/` | [Catalog](deep-dive-catalog.md), [Model info](deep-dive-model-info.md) |
| Semantic model routing | `rust/crates/eggpool-model-routing/`, `rust/src/model_router.rs` | [Routing](deep-dive-routing.md), [Models](deep-dive-models.md) |
| Portable client config | `rust/crates/eggpool-client-config/`, `rust/src/operations/integrations.rs`, `rust/crates/eggpool-connect/` | [Integrations](deep-dive-integrations.md) |
| Persistence | `rust/src/db/`, `rust/assets/db/migrations/` | [Database](deep-dive-database.md) |
| Generations/lifecycle | `rust/src/runtime_lifecycle/`, `rust/src/task_supervisor.rs` | [Runtime](deep-dive-runtime.md), [Background](deep-dive-background.md) |
| Operations control/lifecycle | `rust/src/operations/control.rs`, `rust/src/operations/lifecycle.rs`, `rust/src/operations/process.rs`, `rust/src/operations/paths.rs`, `rust/src/operations/config_mutation.rs`, `rust/src/operations/terminal.rs` | [Control](deep-dive-control.md), [Deployment](deep-dive-deployment.md) |
| Deploy/backup/update | `rust/src/operations/deploy.rs`, `rust/src/operations/backup.rs`, `rust/src/operations/update.rs`, `rust/src/operations/catalog.rs`, `rust/src/operations/provenance.rs` | [Deployment](deep-dive-deployment.md), [Lifecycle](deep-dive-lifecycle.md) |
| Operator/status/metrics/integrations | `rust/src/operations/operator.rs`, `rust/src/operations/status.rs`, `rust/src/operations/metrics.rs`, `rust/src/operations/integrations.rs` (+ portable `eggpool-client-config`) | [Metrics](deep-dive-metrics.md), [Integrations](deep-dive-integrations.md) |
| Observability/security | `rust/src/operations/metrics.rs`, `rust/src/operations/status.rs`, `rust/src/server/dashboard/`, `rust/src/server/health.rs`, `rust/src/runtime_lifecycle/diagnostics.rs` | [Observability](deep-dive-observability.md), [Metrics](deep-dive-metrics.md), [Dashboard](deep-dive-dashboard.md), [Security](deep-dive-security.md) |
| Tooling/tests | `scripts/`, `tests/tooling/`, `rust/tests/`, `packaging/` | [Core](deep-dive-core.md), [Deployment](deep-dive-deployment.md) |

## Source-development flow

Run from the repository root with an explicit manifest:

```bash
cargo fmt --manifest-path rust/Cargo.toml --all -- --check
cargo clippy --manifest-path rust/Cargo.toml --workspace --all-targets -- -D warnings
cargo test --manifest-path rust/Cargo.toml --workspace --all-targets -- --test-threads=1
cargo build --manifest-path rust/Cargo.toml --locked
rust/target/debug/eggpool --help
```

Reduced surface (the root `ssh` capability off) must still compile/test and
must keep direct/non-SSH proxy while rejecting SSH proxy config pre-dial:

```bash
cargo check --manifest-path rust/Cargo.toml --workspace --all-targets --no-default-features
cargo clippy --manifest-path rust/Cargo.toml --workspace --all-targets --no-default-features -- -D warnings
cargo test --manifest-path rust/Cargo.toml --workspace --all-targets --no-default-features -- --test-threads=1
```

(CI runs no-default only for `check`/`clippy`, never `test`.)

Dependency/feature changes add:

```bash
cargo deny --manifest-path rust/Cargo.toml check
cargo tree --manifest-path rust/Cargo.toml -e features
cargo tree --manifest-path rust/Cargo.toml --duplicates
cargo build --manifest-path rust/Cargo.toml --locked --release
```

Tooling (from repo root, `uv sync --locked` for CI parity):

```bash
uv run ruff format --check scripts/ tests/tooling/
uv run ruff check scripts/ tests/tooling/
uv run pyright scripts/
uv run pytest tests/tooling/ -q --tb=short --maxfail=1
```

`Requires-Python >=3.11` in the packaging manifests is package-manager
compatibility for explicit historical targets, not a production interpreter
dependency. Build output stays under `rust/target/`.

See also [README.md](README.md) for the design index and
[migration history](../docs/migration-history.md) for the archival pointer.
