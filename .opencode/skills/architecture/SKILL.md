---
name: architecture
description: Architecture principles and design decisions for the native Rust EggPool runtime.
---

# Architecture Skill

Read `architecture/README.md` and the relevant Rust deep dive before changing
runtime behavior. The repository-root `pyproject.toml`, `scripts/`, and
`tests/tooling/` are release/development tooling only.

## Core principles

- `rust/src/` owns current production behavior, `rust/crates/` owns explicitly
  reusable Rust boundaries, and `rust/assets/` owns embedded
  runtime data.
- Keep endpoint handling, coordinator, routing, persistence, provider
  transport, wire adaptation, and operations as explicit boundaries.
- Downstream HTTP/1 transport belongs to exact-pinned `eggserve-server =0.4.0`
  with `tower`, using its server-owned `TowerToEggserve`; the Axum router,
  auth, live body policy, and process lifecycle remain EggPool-owned.
- Build complete immutable runtime-generation candidates before publication.
- Keep credentials, raw bodies, prompts, cache keys, and provider bodies out of
  persistence and diagnostics.
- Use the shared SQLite transaction/recovery contract; fail closed on commit or
  ownership ambiguity.
- Preserve the canonical wire intent and never chain translated payloads.
- For Responses admission, keep source-native preservation separate from the
  canonical IR. Same-surface forwarding may rewrite only EggPool-owned fields
  such as `model`; cross-surface codecs must reject native-only semantics or
  emit explicit bounded adaptation notices.
- Keep the provider-neutral tool distinction narrow: ordinary function tools
  remain unchanged, while Responses `custom` tools use
  `CanonicalToolKind::Freeform` and client-executed `tool_search` uses
  `CanonicalToolKind::DeferredSearch`, each with a deterministic function
  wrapper only on function-style targets. The per-request declaration, not a
  tool name alone, must drive unwrapping and downstream
  `custom_tool_call`/`tool_search_call` reconstruction. Hosted/server search
  stays native-only; Eggpool never executes the search.
- For Responses streaming, select the explicit native-observed path only for
  Responses-to-Responses compatibility. Observe raw SSE incrementally and
  forward valid source bytes unchanged; use a separate bounded stateful encoder
  for cross-surface output, including completed output items, indexes, and
  distinct call/item identities. Deferred argument fragments accumulate
  silently by source index/call identity with an authoritative
  `tool_search_call` done item. Interleaved translated calls must remain keyed
  by source index/call identity, and later tool outputs must be paired by
  `call_id` rather than output-item order.
- Routing is deterministic and load-based, never cost-based. Selector (virtual
  model) decisions happen before provider/account routing and cannot pin an
  account, bypass health/quota, or reselect after submission.
- Treat `rust/Cargo.toml` and its locked resolved graph as the native dependency
  authority. Keep direct crates and non-default features tied to a live source,
  build, test, packaging, or documented compatibility owner.
- Provider transport uses exact-pinned `eggfetch-core =0.4.1` with
  `native-http1,tls-rustls` (that profile transitively supplies
  `advanced-routing` for the custom Eggress dialer — do not add it as a
  direct feature), and do not enable the `http1` compatibility alias, high-level URL,
  logical retry, redirects, Basic auth, built-in proxy, HTTP/2/3, or unrelated
  policy features. Map Eggfetch's typed transport failure fact after EggPool's
  more-specific timeout, request, proxy, and custom-dialer categories. The
  updater remains a separate Hyper/Rustls owner.
- Treat `configsetup` renderers as format-specific delivery boundaries: a
  target is secret-bearing only when its rendered artifact embeds the resolved
  key. Codex emits an HTTP/SSE Responses TOML block with
  `env_key = "EGGPOOL_API_KEY"` and OpenCode V1 uses `{env:EGGPOOL_API_KEY}`
  with the Responses-capable `@ai-sdk/openai` runtime (V2 uses
  `env: ["EGGPOOL_API_KEY"]` with
  `@opencode/ai/providers/openai-compatible/responses`), so all variants are
  printable by default. Codex picker discovery uses an EggPool-owned generated
  `model_catalog_json` built from the conservative provider-neutral
  projection (minimum limits, intersected capabilities, unknown stays
  unknown, no name inference, no WebSocket advertisement); `/v1/models`
  remains the standard OpenAI schema. OpenCode V1/V2 selection is
  shape-first and never mixes both key families; mutations preserve JSONC
  trivia and restore captured previous entries on remove.
- Keep bind and advertisement separate: `[server].host`/`port` is the listen
  socket; `[integrations].advertise_base_url` is the only client-facing URL
  (live-reloadable profile output, never the socket). `eggpool configremote`
  is a read-only exporter (no key creation, no config/transcoder mutation, no
  catalog refresh); `GET /api/integrations/v1/profile` is the authenticated,
  versioned, bounded, deterministic, sanitized projection with revision/ETag
  and must never inherit a dashboard-public exemption.
- Keep the desktop helper transactional and narrow: `rust/crates/eggpool-connect/`
  links `eggpool-client-config` plus Clap/Serde/SerdeJson/Sha2/Thiserror/TOML and
  narrow Hyper/HyperUtil/HyperRustls/Http/HttpBodyUtil/WebpkiRoots/Tokio for profile verification
  (no Axum/SQLite/Eggress, no proxy/agent/daemon). It owns the explicit
  `Decoded -> … -> Committed` state machine, byte-exact backups before the
  first write, atomic same-directory replacement with symlink/special-file
  refusal, local + client-native validation without inference, automatic
  rollback with distinct rollback-failure evidence, reversible restore, and
  ownership-aware remove. Credentials come from `EGGPOOL_API_KEY`/TTY/
  `--api-key-stdin` (never argv) and never reach logs/manifests/configs.
  Desktops arrive via version-pinned reviewed bootstraps
  (`packaging/connect/eggpool-connect.sh` + `eggpool-connect.ps1`, SHA-256
  against the release SHA256SUMS, no mutation logic); `configremote`
  renders their invocations from `operations/integrations.rs`. Helper
  release identity (`connect_artifacts`, `connect-*` targets) stays distinct
  from the proxy `artifacts` triple; a Windows helper never implies Windows
  proxy support.

## Verification pointers

- CLI/config/errors: `rust/src/cli.rs`, `rust/src/runtime.rs`, `rust/src/config.rs`, `rust/src/error.rs`, `rust/src/lib.rs` (module map), `rust/src/version.rs`
- Request path: `rust/src/request/` (`admission.rs`, `body.rs`, `limits.rs`, `resource_budget.rs`), `rust/src/coordinator/` (`finite.rs`, `attempt.rs`, `publication.rs`, `finalization.rs`, `failure.rs`, `wire_resolver.rs`, `endpoints.rs`, `semantic.rs`, `reconciliation.rs`); streaming internals
  are decomposed under `rust/src/coordinator/streaming/` as `coordinator.rs` (pre-handoff),
  `execution.rs` (post-handoff), `terminal.rs` (terminal classification), `timeout.rs` (policy),
  `types.rs` (contracts), `diagnostics.rs` (bounded observation) behind the `mod.rs` facade.
- Routing/accounting: `rust/src/routing/` (`router.rs`, `eligibility.rs`, `fairness.rs`, `claim.rs`), `rust/src/accounts/registry.rs`, `rust/src/catalog/` (`cache.rs`, `refresh.rs`), `rust/src/quota/` (`state.rs`, `estimator.rs`, `scorer.rs`), `rust/src/health/` (`health_manager.rs`, `backoff.rs`, `circuit_breaker.rs`, `quarantine.rs`, `repository.rs`)
- Semantic model routing: `rust/crates/eggpool-model-routing/` (neutral policy
  and identity), `rust/src/model_router.rs` (EggPool async affinity)
- Portable client config: `rust/crates/eggpool-client-config/` (projection,
  profiles, `epc1` tokens, V1/V2 renderers, narrow TOML + trivia-preserving
  JSONC mutation (`jsonc.rs`), variant selection, ownership captures; no
  Config/catalog/DB/key/endpoint/CLI/file IO),
  `rust/src/operations/integrations.rs`
  (EggPool adapter), `rust/crates/eggpool-connect/` (transactional desktop
  helper: plan/install/verify/backups/restore/remove)
- Providers/wire: `rust/src/providers/` (`transport.rs`, `client_pool.rs`), `rust/src/wire/` (`ir.rs`, `codec.rs`, `codecs.rs`, `additional_codecs.rs`, `registry.rs`, `runtime.rs`, `stream.rs`, `adaptation.rs`, `decode.rs`, `fidelity.rs`, `provenance.rs`, `conformance.rs`, `tool_calls.rs`, `adapters.rs` — EggPool-owned seam, explicitly not extractable kernel)
- Wire kernel: `rust/crates/eggpool-wire/` (neutral sans-I/O kernel: IR, decoder, adaptation, codecs, registry, streaming machines; no credentials/env/fs/net/clock/rng/async/DB/log side effects). `rust/src/wire/adapters.rs` maps EggPool catalog/request/routing/config facts into neutral kernel types so kernel modules never import runtime state; the `wire_extraction_contract` + `wire_kernel_boundary` test targets guard the seam
- Runtime/reload: `rust/src/runtime_lifecycle/` (process, generation, lease, manager, recovery, diagnostics), `rust/src/reload.rs`, `rust/src/config_reload_policy.rs`, `rust/src/operations/lifecycle.rs`, `rust/src/task_supervisor.rs`
- HTTP adapters: `rust/src/server/mod.rs`, `rust/src/server/middleware.rs`, `rust/src/server/health.rs`, `rust/src/server/inference.rs`, `rust/src/server/dashboard/` (`mod.rs`, `routes.rs`, `api.rs`, `assets.rs`, `theme.rs`, `response.rs`, `format.rs`, `tests.rs`, and the pure `render/` page-family modules)
- Operations: `rust/src/operations/` (`lifecycle.rs`, `process.rs`, `paths.rs`, `control.rs`, `config_mutation.rs`, `deploy.rs`, `backup.rs`, `update.rs`, `catalog.rs`, `provenance.rs`, `operator.rs`, `status.rs`, `metrics.rs`, `integrations.rs`, `terminal.rs`)
- Database/assets: `rust/src/db/` (`connection.rs`, `migrations.rs`, typed repository owners under `domains/`, shared DTOs in `types.rs`, `contract/`, `schema_manifest.rs`, `qualification.rs` — feature-gated diagnostics), `rust/assets/db/migrations/` (v1–v87, immutable), `rust/crates/eggpool-model-routing/src/` (`policy.rs`, `identity.rs`, `lib.rs`)

Start routing changes at `architecture/deep-dive-routing.md`, provider/transport
changes at `architecture/deep-dive-providers.md`, and reload changes at
`architecture/deep-dive-control.md` + `deep-dive-runtime.md`. The review index in
`architecture/overview.md` is the module-to-deep-dive map; do not duplicate it here.

For streaming changes, preserve the handoff boundary: retries belong only to
`streaming/coordinator.rs` before `StreamingExecution` is returned;
`streaming/execution.rs` owns the single downstream body and cancellation path;
`streaming/terminal.rs` consumes wire terminal summaries and must not duplicate
wire event parsing. Streams remain incremental, translated Responses state is
bounded, and SSE transport EOF is not success without terminal evidence.

For inference hot-path work, `coordinator/endpoints.rs` is the single
production admission/classification boundary. It parses and depth-checks the
bounded Axum `Bytes` once, mutates the parsed object for model resolution, and
constructs finite/streaming requests through `from_admitted`. Borrowed
`AttemptPreparation` values end before provider I/O; `PreparedUpstreamAttempt`
must be fully owned at that boundary. `ProviderClientPool` uses an immutable
nested topology with an atomic close swap. Keep SQLite, stream-bridge, Tokio
runtime, and routing-lock changes evidence-gated under Plans 230–234 (with
Plans 226–229 as historical authority).

Production compact execution is the exception to the public finite dual-view
compatibility shape: the endpoint may hand one `CompactAdmittedRequest` to a
private finite execution input, but public `FiniteRequest` constructors and
field types stay unchanged. Native Responses streaming uses the shared SSE
decoder with a bounded observation/fold sink and forwards the original bytes;
translated streams retain canonical event collection and stateful encoding.

Plan 239's `qualification-db-diagnostics` feature is qualification tooling,
not runtime policy: it is non-default and dependency-free, labels only the
foreground publication/finalization transactions, and reports bounded scalar
phase records through the existing authenticated runtime projection. It must
not add a second SQLite connection, change WAL/NORMAL defaults, or expose its
startup override through production configuration.
