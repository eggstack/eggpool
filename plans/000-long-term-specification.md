# EggPool Long-Term Specification

Status: canonical long-term implementation directive

Companion documents:

- `plans/001-terminology-and-domain-model.md`
- `plans/002-long-term-roadmap.md`
- `plans/003-planning-process.md` (normative governance)

This document defines the intended end state for EggPool. It establishes
product scope, runtime boundaries, ownership, protocol expectations, storage
properties, and acceptance criteria. It is grounded in
`architecture/overview.md` plus the `architecture/deep-dive-*` series, which
remain the module-level design authority; this file does not duplicate
deep-dive detail.

The keywords MUST, MUST NOT, REQUIRED, SHOULD, SHOULD NOT, and MAY are
normative.

## 1. Product definition

EggPool is a native Rust, LAN-hosted LLM provider proxy. It aggregates
multiple provider accounts behind OpenAI Chat Completions
(`POST /v1/chat/completions`), OpenAI Responses (`POST /v1/responses`,
including `/v1/responses/compact`), and Anthropic Messages
(`POST /v1/messages`) compatible paths. The shipped runtime lives under
`rust/`; the native wheel (see `packaging/pypi/pyproject.toml`) contains the
executable plus metadata/assets only. Repo-root `pyproject.toml` is
tooling-only.

EggPool's canonical operating profile is a single on-prem instance
administered by a local owner. Single-user installations are especially suited
to SBCs (including ordinary microSD-backed devices), which remain a useful
lightweight performance/durability reference and should require no additional
service or remote IAM. Optional local-users mode serves small teams (target:
fewer than approximately 50 named users), typically on an ordinary on-prem
server with durable storage, sharing operator-controlled routing to authorized
provider APIs/subscriptions and self-hosted models. Named users are not
simultaneous generations; any team throughput/concurrency claim requires
representative ordinary-server hardware, workload and storage measurements.

EggPool ships one runtime with named deployment profiles selected explicitly
by operator configuration. The `local` profile described above is canonical,
is the default, and is the only profile with a qualified operating envelope. An
operator MAY additionally select an opt-in public-facing profile — serving
invited users, or paid access — that reaches downstream users beyond the local
administrative domain. A public profile MUST be explicitly configured with at least one enabled
upstream account; confirming and maintaining the right to use each upstream
account for the selected deployment is the operator's responsibility. EggPool
does not verify upstream terms or adjudicate redistribution rights
(ADR-0041 retires the per-account attestation). EggPool remains software an operator runs: the
project does not operate a hosted service, act as merchant of record, or store
payment instruments. Every profile is one administrative domain, so the product
is not a multi-organization IAM or tenancy layer. See accepted
`plans/adrs/ADR-0013-deployment-profiles-and-authorized-upstream-redistribution.md`.
Provider topology, upstream credentials, and routing configuration remain in
operator-owned TOML/environment files. A member whose personal-upstream grant
allows it may submit one bundled-provider secret through the server process;
the process writes that secret only to the operator environment file, and
SQLite stores the secret-free binding. Human identity, access profiles,
sessions, individual credentials, user quotas, and usage statistics belong in
SQLite. See accepted `plans/adrs/ADR-0002-on-prem-user-identity-and-policy-boundaries.md`
and accepted `plans/adrs/ADR-0010-personal-upstream-account-custody.md`.

## 2. End-state invariants (normative)

1. **Generation-owned execution.** All inference work runs under a
   generation lease (`GenerationLease`) on an immutable `RuntimeGeneration`
   published atomically by `RuntimeManager` (`rust/src/runtime_lifecycle/`).
   In-flight work finishes on the retiring generation; new work uses the
   active generation. All transitions fail closed on validation, commit, or
   ownership ambiguity.
2. **Single admission path.** Inference admission is owned by
   `rust/src/coordinator/endpoints.rs`: one endpoint execution call per
   request, shared finite/streaming selection, depth validation, and
   `from_admitted` construction. `is_inference_path()` covers all public
   inference routes (Plan 249).
3. **Thin server adapters.** `rust/src/server/` holds no coordinator
   retry/finalization logic. The exact-pinned EggServe direct H1 runtime
   drives the pre-bound downstream H1 listener and adapts into the existing
   Axum router; EggPool retains app policy and process lifecycle
   (Plans 246–248, 250).
4. **Single SQLite gate.** One connection/gate, WAL/NORMAL, existing
   publication/finalization ownership, and the pre-existing passive
   maintenance checkpoint stay as-is until a reviewed design with
   restart/reload/backup/restore/recovery bounds and loopback evidence lands
   (Plan 240; diagnostics in Plans 237–239 remain diagnostic-only).
5. **Canonical wire boundary.** `rust/src/wire/ir.rs` is the canonical
   intermediate representation. Codecs never chain translated payloads.
   Native Responses observation shares the canonical SSE decoder and folds
   bounded terminal/usage facts without buffering arbitrary native streams.
6. **Reload vs restart authority.** `rust/src/config_reload_policy.rs::classify_transition`
   is the only reload-vs-restart authority. Mixed changes are wholly
   restart-required. `[integrations].advertise_base_url` is live-reloadable
   profile output only and never changes the listen socket.
7. **Error mapping authority.** `rust/src/error.rs` owns HTTP/status
   mappings. New variants keep context explicit and retain causes.
8. **Secret-free diagnostics.** Credentials, prompts, raw bodies, and cache
   keys stay out of persistence, logs, and diagnostics.
9. **No Python runtime fallback.** Repo-root `scripts/` and
   `tests/tooling/` are tooling only, never a runtime fallback.
10. **No-default build parity.** `--no-default-features` MUST compile and
    test; it keeps direct/non-SSH proxy paths and rejects SSH proxy config
    as `TransportError::ProxyConfiguration` before dialing.

11. **Single-instance local authority.** One installation has one administrative
    domain. A first-run local admin bootstrap must not expose a shared default
    password or allow remote creation of the first administrator; existing
    installations require an explicit compatibility/migration path.
12. **Identity-bound policy and accounting.** Inference authorization attaches a
    trustworthy user principal at ingress and preserves it through model
    aliases, concrete selection, retries, streaming, publication, and finalization.
    User budget enforcement is separate from provider-account quota scoring;
    access denial is never expressed as upstream provider unhealthiness.
13. **Profile separation and fail-closed exposure.** The `local` deployment
    profile is canonical and default. Selecting an optional public profile MUST
    NOT change `local` behavior, defaults, or qualification claims. A public
    profile fails closed — it refuses to start — when its declared prerequisites
    (ingress trust, abuse controls, at least one enabled upstream account)
    are absent; it never starts degraded.
14. **Billable usage is settlement evidence.** Charges under a paid profile
    derive from an immutable settlement record owned by the billing boundary.
    Advisory cost estimates, retained request telemetry, and dashboard totals
    MUST NOT be a basis for charging, and payment instruments MUST NOT enter
    EggPool storage.

## 3. Ownership boundaries (normative)

- `runtime.rs` adapts CLI to operations; reusable lifecycle lives in
  `operations/lifecycle.rs`; health aggregation in `operations/status.rs`
  (shared readiness with `readyz`, no outbound probes, secret-free).
- Attempt preparation may borrow generation/request data only synchronously;
  `PreparedUpstreamAttempt` is fully owned before `submit_once` is awaited.
- `ProviderClientPool` publishes an immutable nested provider/account
  topology and closes it atomically; per-request topology mutexes and
  allocated tuple lookup keys MUST NOT be reintroduced.
- Public `FiniteRequest` and `CompactAdmittedRequest` shapes are
  compatibility surfaces; compact execution may use a private single-owner
  admission representation internally.

- Upstream `accounts` and account quotas describe provider credentials/capacity,
  never downstream people. A separate personal-upstream binding may restrict
  which principal can select an account. Durable human identities, policy
  versions, browser sessions, client credentials, and user usage are separate
  database-owned facts. Ordinary users still cannot write provider TOML or
  the environment file directly.

## 4. Protocol and compatibility

EggPool serves OpenAI-compatible Chat Completions, Responses (finite,
streaming, compact), and Anthropic Messages surfaces. Cross-surface
Responses preparation rejects native-only semantics or emits bounded
adaptation notices. Streams require wire terminal evidence; transport EOF is
never synthesized into success.

## 5. Performance posture

The Plans 230–234 residual campaign is evidence-gated: keep the single
SQLite gate, streaming mpsc bridge, Tokio `current_thread` runtime, and
routing selection lock unless comparable loopback measurements justify a
narrowly scoped change.

Deployment-profile selection does not relax this gate. An optional public
profile MUST NOT by itself introduce a second SQLite writer, a multi-thread
runtime, or a different streaming bridge; any such change requires measurements
taken under the profile that motivates it and a separate accepted decision. The
`local` profile's measured envelope stays the reference claim until a
profile-specific envelope is measured.

## 6. Non-goals

The `local` profile MUST NOT require public exposure, hosted tenancy, public
self-registration, remote IAM/SSO, or a billing service. Off-LAN access under
`local` remains an operator-owned TLS reverse-proxy/VPN concern, and no VPN is
built in. Public exposure, registration, and paid access exist only as
explicit, opt-in, operator-selected profiles (ADR-0013); they are never a
default, never an implicit consequence of binding a non-loopback host, and
never a requirement on `local`.

Under any profile EggPool does not operate a hosted service, act as merchant of
record, store payment instruments, verify upstream terms compliance, or treat
estimated cost as a billable fact. No
multi-organization IAM or tenancy layer. No second HTTP abstraction or retry
owner; no new restart/reload key lists; no buffering of arbitrary native
streams; no EggPool SSH executor fallback
(the exact-pinned Eggress outbound crate owns proxy transport); no Windows proxy support
implied by the `eggpool-connect` helper.
