# Deployment Guide

Two deployment modes: **personal use** (quick, current user) and
**production** (separate user, hardened). Pick the one that fits.

EggPool's canonical public runtime is the native Rust executable delivered
through the PyPI wheel. Qualified targets are Linux x86_64, Linux aarch64, and
macOS arm64; Windows and other unqualified targets are unsupported. See
[Upgrade and rollback](upgrading.md) for exact cross-era transitions and the
standalone raw-binary authority.

## Deployment profile

`[deployment].profile` states what an installation serves, and each profile
owns its prerequisites. It defaults to `local`, which is the posture every
existing installation already runs:

```toml
[deployment]
profile = "local"
```

| Profile | Serves | Availability |
|---|---|---|
| `local` | The operator, over loopback or a trusted LAN | Available |
| `public-invited` | Invited users who sign in, behind the public prerequisites | Available with its prerequisites |
| `public-paid` | Paying customers, behind the public prerequisites plus a settlement record | Available with its prerequisites |

`local` stays the default and changes nothing: no public route is mounted and
`/v1` keeps its existing authentication. The two operator-public values are
opt-in, and each starts only when its own prerequisites hold. `public-invited`
requires at least one enabled upstream account, one member-intake arm
(`[registration].enabled` or `[registration].invitations_enabled`), the declared
public origin (`[registration].base_url`), and a configured `[email]` section
while verification is in effect or invitations are enabled. `public-paid`
requires an enabled upstream account, a usable `[billing]` endpoint with a
resolved secret, and the same declared public origin; it adds no intake
requirement of its own. A missing item is refused, naming the configuration key, instead of
starting a half-configured instance. A public profile can never widen exposure
by being mistyped: an unrecognised value is refused and lists the accepted ones.

**The declared public origin.** `[registration].base_url` is the one place an
operator writes down the public host: the canonical link, the social tags, the
sitemap, the robots document, the documentation examples, the verification and
recovery links, and the invitation link are all built from it. A link is never
built from the request's `Host` header, which the client controls. Every
operator-public profile needs it, and a value carrying whitespace or a control
character counts as undeclared rather than published.

**Ingress and TLS are yours.** EggPool speaks plain HTTP to its own listener. On
an operator-public instance that listener is reachable from outside the host,
so the inference credentials every `/v1` request carries cross the network in
clear text unless a proxy terminates TLS in front of it. Terminate TLS in your
reverse proxy, forward to the listener over loopback or a private network, and
declare that proxy's exact peer in `[security].trusted_proxies`. A non-loopback
operator-public listener with no declared proxy keeps running but logs one
secret-free warning per start, and `eggpool check-config` prints the bind scope
(loopback, wildcard, or a specific host) beside whether a trusted proxy is
declared. The warning names no peer and no credential. See `docs/firewall.md`.

The profile is checked twice - by `Config::validate` at load and again when a
runtime generation is built - so a caller that constructs a generation directly
cannot publish a profile that was never resolved. It is restart-required:
`eggpool rehash` classifies `deployment.profile` as a restart because the
profile decides which routes and prerequisites exist at startup.

`eggpool check-config` prints the resolved profile as its first detail line. It also
prints `Enabled accounts: {enabled} of {total}` so a `local` operator can see what would
qualify before switching profiles. The line is a count: no account name, key, or environment
value is echoed.

### Upstream accounts and operator responsibility

An operator-public profile requires at least one enabled upstream account under
`[[providers.<id>.accounts]]`. That is a factual resource check: the runtime does
not verify upstream terms, does not grant redistribution permission, and does not
read an attestation. Confirming and maintaining the right to use each upstream
account for the selected deployment is the operator's responsibility.

An operator-public profile starts once its own prerequisites hold, and then it
serves the public site and the member-intake arm it declared. A configuration
with no enabled upstream account is refused with a message that names the profile
and the configuration path:

```
deployment profile "public-invited" requires at least one enabled upstream account under `[[providers.<id>.accounts]]`
```

The refusal never names an account, a key, or an environment value: it is a
count-based statement about the configuration.

Enabled accounts are offered as routing candidates under their real fences:
credentials, personal binding and grants, model policy, budgets, health, and
quota. The account keeps its health, quota, and dashboard rows.

#### Retired key: `redistribution_approved`

The per-account `redistribution_approved` key is retired. During the 0.9.0
tolerance release it is still accepted as a well-typed boolean, ignored, and
never read; a malformed value is still a configuration error. Startup and
`eggpool check-config` print one bounded, secret-free notice naming the key and
the release in which it stops being accepted (0.9.1). In the following release
the usual unknown-key rejection applies. Remove the key from your configuration;
the example configuration no longer includes it.

### Capacity posture

`[deployment].capacity` states what capacity the instance is running for. It
is a second axis beside the deployment profile: the profile says *who* the
instance serves, and the posture says *what it is sized for*. It defaults to
`inherit`, which changes nothing.

```toml
[deployment]
capacity = "inherit"
```

| Value | Posture | Prerequisites | Effect on an existing instance |
|---|---|---|---|
| `inherit` (default) | from the deployment profile | none | none |
| `local` | local | none | none |
| `public` | public | checked, fail closed | only after you opt in |

`inherit` derives the posture from the deployment profile and never refuses to
start: an operator-public instance that never writes the leaf keeps running
exactly as it does today. `local` states that the instance fronts a local or
on-prem model and keeps the generous local defaults - long upstream timeouts,
a small upstream pool, a tolerant admission wait. `public` states that the
instance fronts datacenter providers and is sized for sustained volume.

A declared `public` posture is checked at load and refused unless the facts it
depends on are declared:

- a physical upstream fan-in of at least 64 live connections reachable
  through one enabled provider: its enabled accounts that resolve no proxy
  share one `providers.<id>.max_connections` pool, and each enabled account
  whose proxy resolves gets a separate pool of that size;
- an admission wait of at most 10 seconds on every enabled provider
  (`providers.<id>.pool_timeout_s`);
- at least one declared admission rate
  (`[admission_fairness].requests_per_minute_per_principal` or
  `[admission_fairness].global_requests_per_minute`).

A missing one is refused naming the configuration key rather than starting a
half-configured instance. The refusal never names an account, a credential,
or an upstream URL.

`eggpool check-config` prints the resolved posture and whether it was
declared:

```
Capacity posture: public (declared)
```

An operator-public instance whose posture is still inherited prints one
startup notice naming the key that declares it. The posture is restart-required:
`eggpool rehash` classifies `deployment.capacity` as a restart, because an
in-flight request must not observe two postures.

**A posture is intent, not an envelope.** Declaring `public` says the instance
is sized for public traffic. It is not a measured capacity claim and it is not
a service-level agreement; measuring what a posture actually carried is a
separate milestone that needs representative hardware.

#### Public-scale qualification boundary

The non-shipping `scripts/qualification_public_scale.py` tool owns three
separate qualification surfaces. `public-production` M009 executed its 51-cell
SQLite-single, PostgreSQL-single, and PostgreSQL-multi matrix for finite and
paced-stream workloads, including explicit failure scenarios, on the
representative Linux host with a real PostgreSQL 16.16 service and the final
corrected release binary; it is closed. Every cell passed disposition and every
applicable correctness audit passed, but the raw load cells record measured
PostgreSQL degradation and binding limits — including `500`/`503`/transport
outcomes and pool waits near the configured acquire boundary at higher
concurrency — so the matrix is not a zero-error capacity guarantee or a
service-level agreement. A generated matrix alone is not a load run, and
unmeasured cells remain `blocked` or `not_run` with metrics and correctness
audits unset. The final raw results, binding limits, exact commands, and
corrective references (M020 diagnostics/reproduction, M021 shared-SQL
portability, M022 crash-reconciliation split release, and M023 shared
coordination lock ordering) are in the
[public-production M009 artifact](../artifacts/qualification/public-production-m009/README.md)
and its closure record.

`public-production` M019 owns the locally closable functional-only
qualification and is closed. Its `--functional-only` mode renders every node's
fixture to private temporary paths with unique loopback ports, runs the shipped
config parser on each node, and for SQLite performs an HTTP health smoke. For a
PostgreSQL topology it stops after parser validation unless the parent
environment supplies a disposable local database through
`EGGPOOL_QUALIFICATION_DATABASE_URL`; with that URL it starts a single node or
two-node multi-mode deployment, waits for bounded HTTP health, and reaps every
child. The database URL is never written into a report or log; without it the
PostgreSQL smoke remains parser-only and blocked. Functional-only reports are
labelled `evidence_class: functional_only` with `qualification_evidence: false`
and keep all 51 matrix cells `not_run`. Functional-only mode is not capacity,
latency, throughput, failover, reconciliation, or serving-envelope evidence, and
neither mode changes the separate physical-SBC refusal. The retained M019
functional evidence and commands are in the
[public-production M019 artifact](../artifacts/qualification/public-production-m019/README.md).

`public-production` M038 adds an additive, non-shipping `--capacity-audit`
mode for current-HEAD cross-surface capacity qualification. It is mutually
exclusive with `--functional-only`, `--run-matrix`, and
`--m008-reproduction`, requires `--binary`, rejects `--cell`, `--fixture`,
and `--topology`, and defaults to
`artifacts/qualification/public-production-m038/capacity-audit.json` with
report schema `qualification-public-production-capacity.v1`. The existing
51-cell matrix contract, `qualification-public-scale.v1` reports, historical
M009/M020 artifacts, default output paths, and `scripts/qualification_sbc.py`
are unchanged.

The capacity audit records six cross-surface scenarios through the shipped
runtime and configuration path: admission fairness/raw-body/capacity-permit
contention with node-lease loss; settlement and top-up delivery drain with
leader failover inside the 60-second M034 lease bound; bounded operator and
billing summary reads; public site/directory/model/comparison/statistics
surfaces under load; login/registration/personal-token throttle bursts with
unknown-user hashing and Argon2 saturation; and financial same-account and
different-account concurrency, plan expiry/adjustment, payment replay, and
ledger/balance-cache reconciliation. Representative mode also executes the
existing 51-cell matrix against the supplied PostgreSQL endpoint for PostgreSQL
cells. Every scenario carries machine-readable correctness audits; a failed
audit marks the scenario `fail` and withholds its capacity fact. Every
functional-only, blocked, failed, or unmeasured surface is listed explicitly
in `unmeasured_surfaces`, and null or absent facts are never recorded as
zero.

Representative classification is derived automatically from observed facts,
not a caller flag: a Linux host with `virtualization = none` and not
containerized, a passing PostgreSQL service probe with a recorded version,
`EGGPOOL_QUALIFICATION_DATABASE_URL` present in the environment, a clean
40-hex repository commit, and a recorded binary SHA-256 and byte size. The
report validator recomputes that classification and rejects a report whose
declared class, evidence class, qualification flag, run status, or capacity fact
does not match. Only that complete representative environment can produce
`run_status: pass`, `evidence_class: qualification_evidence`, and
`qualification_evidence: true`. A developer/virtualized host, missing
PostgreSQL service, dirty working tree, or functional-only run is labelled
`functional_only` or `qualification_failed` with
`qualification_evidence: false`; functional runs use the local SQLite
topology and withhold every capacity fact.

Representative execution remains an operator step on required hardware with a
live PostgreSQL service and the locked release binary:

```bash
ulimit -n 65535
export EGGPOOL_QUALIFICATION_DATABASE_URL=...   # export privately; never echo or store the value
python3 scripts/qualification_public_scale.py --capacity-audit \
  --binary rust/target/release/eggpool \
  --output artifacts/qualification/public-production-m038/capacity-audit-linux.json
```

Only the variable name `EGGPOOL_QUALIFICATION_DATABASE_URL` is recorded; its
value is never written to a report or log. Child processes are supervised with
bounded teardown; a cleanup or validation failure aborts the run without
publishing a report, and a report cannot be written with a failed correctness
gate. At this baseline no representative M038 report is retained and the plan
remains blocked pending that operator execution. The audit adds no production
code, schema, migration, configuration leaf, runtime or transport-ceiling
change, provider fan-in, admission/rate default, cap/queue/refusal, or public
figure; any measured limit that suggests such a change is routed to a separate
accepted decision under the ADR-0039/ADR-0040 gate. Measured host/topology
limits, residual degradation, and unmeasured surfaces will be recorded here
only from the retained representative report.

#### The declared-public scenario diagnostic

A declared `public` posture prints one informational line in `eggpool
check-config` and in the serving process's startup output:

```
  Declared-public scenario (not a measurement): effective global admission rate = 180000 requests/minute; scenario duration assumption = 1 second (illustrative); scenario concurrency = 3000 requests.
```

The same text appears at startup, carrying the same two-space indent `check-config` prints.

The arithmetic is two steps:

```
requests per second   = ceil(effective global requests per minute / 60)
scenario concurrency  = requests per second x scenario duration
```

The scenario duration is a code-owned illustrative assumption of one second. It
is not an observed mean request duration and not a benchmark result. The line
is a scenario calculation: it is not observed concurrency, not available
capacity, not a throughput prediction, not a service-level agreement, and not a
guarantee. `local` and `inherit` print no such line, and the line never
changes an exit status, a validation outcome, or a refusal.

The effective rate is the one the admission limiter actually uses, so a rate
you configured wins and the code-owned public default fills the rate you left
unset. A per-principal rate is a separate bucket and never becomes the global
rate. The per-second conversion rounds up, so the projection never understates
the admitted rate.

**Three independent limits, and no combined bound.** The scenario is not one
of them, and they are not the same limit:

1. **The downstream transport ceilings.** EggServe accepts at most 1,024
   connections and at most 1,024 in-flight requests. These bound the
   instance's own HTTP front door.
2. **Each provider client's pool limit.** Every provider has its own
   `providers.<id>.max_connections`. An account that resolves a proxy gets
   its own client; an account without one shares the provider's single direct
   client. The number of accounts is therefore not the number of physical
   connection pools.
3. **The retained ingress-byte budget.** The process bounds the raw request
   bytes it holds at once; see "The retained raw-body budget" below. It is a
   byte reservation, not a count of open streams.

The `public` prerequisite - a physical upstream fan-in of at least 64 on one
enabled provider, computed as the provider's shared direct pool (when any
enabled account resolves no proxy) plus one pool per enabled account whose
proxy resolves, times its configured `max_connections` - is **validation
arithmetic**. It is the configuration check that a declared public posture
passes. It is not a count of reachable physical connections, not an available
pool, and not a throughput figure.

Increasing the prerequisite is done inside one provider: raise
`providers.<id>.max_connections` (within its validation range), give enabled
accounts their own proxied pools, or stop declaring `public`. An instance that
declared `public` while several unproxied accounts shared one pool and passed
the old `enabled accounts x max_connections` arithmetic now refuses at the next
restart with the same missing-prerequisite refusal until one of those changes
is made. There is no grandfathering or warning-only mode.

There is deliberately no combined formula here. An open-stream limit cannot
be derived from the facts above, so none is published.

#### The code-owned admission defaults

A declared `public` posture supplies the short-window admission rate you left
unset. Two code-owned defaults exist:

| Default | Value | Scope |
|---|---|---|
| `requests_per_minute_per_principal` | 120 | one caller's share of the instance |
| `global_requests_per_minute` | 180000 | the instance-wide backstop (3,000 requests a second) |

The precedence is fixed and never inverts:

1. your configured rate wins. It is never replaced, rounded, or lowered.
2. the member's own rate tier narrows the per-principal rate, and the default
   never raises it.
3. the code-owned default fills the rate you left unset, and only for a
   declared `public` posture.

A declared posture therefore fills exactly the half you did not configure,
which is what the prerequisite above asks for: one declared admission rate,
not two. `local` and `inherit` are unchanged - no rate, no ceiling, and no
refusal moves on an instance that did not declare a public posture.

The refusal is the instance's existing short-window admission refusal: the
same `429`, the same `X-EggPool-Admission-Scope` header, and the same
`Retry-After` value a configured rate produces. The default chooses which
rate applies; it never widens authentication, authorization, model policy,
budget enforcement, or exposure.

**Sizing a bucket for a target request rate.** Each rate is a 60-second token
bucket, so its capacity is the per-minute allowance and the sustained rate is
the capacity divided by 60. A caller you want to sustain at 10 requests a
second needs `requests_per_minute_per_principal = 600`. An instance you want
to sustain at 3,000 requests a second needs `global_requests_per_minute =
180000`. The bucket starts full, so a burst of that size is admitted
immediately and the sustained rate is what refills it. The per-principal rate
is bounded to 60,000 a minute and the global rate to 600,000, so both
code-owned defaults are themselves expressible by an operator.

The effective ceiling is never a number only the code knows: the console
states both effective values and their source on the profiles page
(`/profiles`), and a declared public posture prints one startup notice
naming them.

### The retained raw-body budget

Two different limits bound an inference request, and they are independent.

`server.max_request_body_bytes` is the **live per-request maximum**: the
largest body one caller may send. It is live-reloadable, and a request above
the limit its generation holds is refused with `413` before the body is
collected.

The **retained raw-byte budget** is the resource bound on what the process
holds at once. It is not a configuration leaf, and it is not a promise that a
request inside the per-request maximum is admitted.

| Posture | Aggregate retained raw bytes | Per-user share |
|---|---|---|
| `local` and `inherit` | `min(max(64 MiB, server.max_request_body_bytes), 256 MiB)` | none |
| `public`, explicitly declared | 512 MiB | 64 MiB |

The `public` row applies only to an instance that explicitly declares
`[deployment].capacity = "public"`. An inherited public deployment profile
keeps the `local`/`inherit` row, exactly as it keeps every other local
default.

Under a declared public posture a user's retained bytes are charged to that
user, so one user cannot take the whole instance's budget. The aggregate
ceiling stays authoritative: when it is exhausted, every user is refused until
reservations are released. The per-user share bounds one user; it never
reserves capacity for another.

Selector re-serialization is charged to the authenticated user of the original
request - not to a shared selector identity and not to a separate budget - and
counts toward both that user's 64 MiB share and the process-wide 512 MiB
ceiling.

These two values are code-owned design choices for a declared public posture.
They are not derived from a representative-memory measurement, and they are
not an exact process-RSS bound.

A byte-budget refusal is the instance's existing backpressure refusal: the
same `429`, the same `Retry-After`, and a bounded detail that names only the
scope that was exhausted. The `X-EggPool-Admission-Scope` header tells the
scopes apart:

| Scope | Meaning |
|---|---|
| `body_global` | the process-wide retained-byte ceiling is exhausted |
| `body_principal` | this user's own share is exhausted |
| `body_principal_state_capacity` | the tracked-principal limit is reached, so a new user cannot be tracked |

The existing rate scopes are unchanged, so a rate refusal and a byte refusal
stay distinguishable without publishing any count or identity.

The reservation follows the retained request bytes, not the response. A
streamed answer may still be open after its request body has been released.

### Retention pacing

The retention tick runs on `[metrics].cleanup_interval_s` (default: once a
day) and retires history under two controls:

- `[metrics].cleanup_max_rows_per_pass` (default: 5,000) is the row target
  one tick retires. The tick deletes eligible rows until it reaches the
  target, until the eligible set is empty, or until the maintenance time
  budget elapses.
- `[maintenance].max_rows_per_batch` and `[maintenance].max_batches_per_tick`
  keep one batch small and one tick bounded; the target raises the batch
  count when the operator asks for more rows than one pass retires.

Size the target against the volume the instance writes, not against the
volume it stores:

```
rows retired per day = cleanup_max_rows_per_pass x (86400 / cleanup_interval_s)
rows written per day  = requests per day x rows each request writes
```

Each inference request writes a request row, an attempt row, a reservation
row, and a routing-decision row, so four rows per request is the figure to
multiply by. An instance that writes 2,000 requests a minute writes about
11.5 million rows a day; at the default target and a daily tick, that
instance needs a target of roughly 12 million rows and a shorter interval,
not a larger database.

A tick never selects a pending request, a request that still holds an active
reservation, or a consumed registration row: the consumed row is the durable
address-to-member link password recovery follows. The same tick also retires
model-info observations older than `[model_info].known_ttl_s` (seconds,
default 86,400) and browser sessions that can no longer authenticate: a
revoked session, an expired session, or a session unused for the shared
12-hour idle window. A session that still authenticates is never selected.
The console's runtime page states how many rows the last tick retired, how old
the oldest retained request is, and whether the tick stopped on a bound (its
row target or the time budget) rather than on an empty eligible set.

## PostgreSQL backend and multi-instance public serving

`[database].backend = "postgres"` uses the shared persistence contract. Without
`[cluster].mode = "multi"`, it serves one node and retains process-local
coordination. Multi-instance serving is explicit: set `[cluster].mode = "multi"`
on an operator-public deployment. Multi mode requires the PostgreSQL backend and
the compiled `postgres` feature; a `--no-default-features` build rejects the
setting with a typed error. Run equivalent EggPool processes behind an
operator-owned load balancer against one shared PostgreSQL database. PostgreSQL
never falls back to SQLite.

```toml
[database]
backend = "postgres"
url_env = "EGGPOOL_DATABASE_URL"
pool_max_connections = 16
```

`url_env` names the environment variable holding the connection URL; the URL
itself never belongs in `config.toml`, and `eggpool check-config` prints only
the variable name and pool size. Put the URL in the service environment or its
protected environment file. The pool is bounded to 1–64 connections (default
8); a saturated pool, unreachable server, or five-second session lock wait fails
closed with a typed error after at most five seconds. A PostgreSQL busy
refusal (`DatabaseError::BackendBusy` from pool saturation, lock timeout
`55P03`, query cancellation `57014`, or driver busy/serialization
classification) on direct publication or finalization answers
HTTP `503` with `Retry-After: 5` and the stable client code `service_busy`;
`/api/stats/runtime` reports one coherent `database_pool` snapshot with
`idle + in_use <= capacity`. SQLite busy and generic database errors are not
this overload path and keep their existing status with no retry hint.
PostgreSQL never falls back to SQLite and never creates a
SQLite file. Migrations run at startup or with `eggpool migrate` under a
PostgreSQL advisory lock. The frozen v87 baseline remains the PostgreSQL
foundation; PostgreSQL-only v88 coordination tables, paired v89 security-event
CHECK migration, paired PostgreSQL v90 payment-replay migration, and paired
PostgreSQL v91 capacity-policy migration apply over it. SQLite migration
`0090_capacity_policy.sql` advances the logical schema manifest to v90;
PostgreSQL `091` is numbered independently and does not create a SQLite or
logical schema v91. The migrator validates embedded
checksums and refuses unknown/newer applied versions or migration-name
mismatches, so a node does not serve against an unsupported schema. There is no
automatic SQLite import or dual write, so switching backends starts from an
empty PostgreSQL database and moves no data. The shared read SQL is portable
to both backends: boolean aggregates use `SUM(CASE WHEN ... THEN 1 ELSE 0 END)`
and nullable filter parameters carry `CAST(?N AS TEXT)`. The PostgreSQL CI job
runs `postgres_read_compatibility` alongside the persistence-contract and
concurrency suites, and `tests/tooling/test_postgres_sql_portability.py` guards
both expression classes; this is a compatibility boundary, not a capacity
claim.

Every serving path uses the shared database startup preparation. The CLI
`eggpool serve` opens and validates the configured database, applies and
validates migrations, then binds its listener; coordination, leases, and
background tasks start only after that prerequisite. Caller-owned listener
helpers receive an already-open database and a listener that their caller has
already bound; they run the same migration preparation before coordination,
task setup, or serving, but cannot order that earlier caller bind. A database,
schema, or migration failure aborts startup, with no SQLite fallback.

The PostgreSQL client uses pure-Rust TLS (rustls with ring and the bundled
WebPKI roots; no OpenSSL). A TCP server must present a certificate chaining to
that root set; a private CA is not trusted by this build. TCP URLs must set
`sslmode=require`: `sslmode=disable`, `sslmode=prefer`, and the driver's
unspecified/default mode are refused before connecting, so TCP cannot silently
fall back to plaintext. Only a local server reached over a Unix socket may use
`sslmode=disable`.
Create the database and its `public` schema ahead of time under a dedicated
role; the runtime never creates a database or role. Run `eggpool migrate` as
that owner before serving, or let the owner role apply the schema at first
start, and restrict the runtime role to connect, schema usage, table DML, and
the compatibility functions it calls. Certificate renewal, TLS termination,
role passwords, and the database firewall are your responsibility.

PostgreSQL backup, restore, and point-in-time recovery are operator-owned
(`pg_dump`, base backups with WAL archiving, or your provider's snapshot/PITR
tooling). Under PostgreSQL, `[backup]` and the SQLite maintenance settings
are inert with one bounded startup notice; `eggpool backup`, `eggpool
recover`, `eggpool vacuum`, `eggpool deploy backup-cron`, the checkpoint
task, and automatic backups refuse or disable without opening or creating a
SQLite file. The SQLite-only steps in this guide do not apply to a PostgreSQL
instance; see the [Backup and Restore guide](backup-restore.md).

### Multi-instance operations

Each process uses the same database, but EggPool does not copy TOML, provider
credentials, or `.env` values between nodes. Provision equivalent config and
secret references (including `[server].api_key` / `api_key_env` and
provider/account credentials) to every node with your deployment tooling. Put
all nodes behind an operator-owned load balancer. Drain a node there before
restart or rolling upgrade; active streams stay on the node that accepted them.

Multi mode moves selected controls to fleet-wide PostgreSQL coordination:

- `[admission_fairness]` admission buckets and requested-token rate buckets,
  per-principal raw-body reservations, and registration, login, and personal-
  token throttles are shared across nodes.
- With `routing.local_quota_mode = "hard_cap"`, account hard-quota requests
  reserve against shared durable usage and reservations using the existing
  `AccountQuota` policy. The default `score_only` mode remains advisory.
- The raw-body aggregate byte guard is process-local. Per-principal accounting
  is shared when the declared-public per-principal policy applies; it is not a
  fleet-wide aggregate memory cap.
- Health backoff/quarantine and quota projections use shared revisions, but
  each router keeps an in-memory scoring view. During admissions, revision
  checks occur no more often than once every five seconds, and a full durable
  refresh is forced when 30 seconds have elapsed; a failed refresh refuses the
  admission rather than routing on stale state.

In multi mode, with the operator-public profile, PostgreSQL backend, and the
compiled `postgres` feature, the production router uses `SharedCoordination`
to acquire a lease-backed shared permit set for a candidate. It does so after
the local `routing-policy-capacity` M003 lease and probe check, and before the
existing shared hard-quota reservation and upstream submission. Each applicable
provider, provider-model, and account key is acquired all-or-nothing in
canonical order; active shared usage counts only while the permit's node epoch
matches a live node lease. Permits use database-time expiry (30 seconds) and
are renewed every 10 seconds. A lost renewal fences new upstream attempts;
already-admitted streams may drain under the bounded-overlap behavior.
Release is best effort, with expiry and bounded cleanup as backstops, and a
shared-capacity store or lease failure fails closed rather than falling back to
local state. Single mode and SQLite retain their process-owned
`CapacityRegistry` and execute no shared capacity SQL. This adds no runtime or
transport-ceiling change. The coordination layer carries no strict monetary or
authorization state; those continue through their existing transactional
persistence paths.

Coordination transactions remain PostgreSQL `SERIALIZABLE` and serialize
through advisory locks. For each shared operation the connection normalizes its
lock keys (sorted and deduplicated with exclusive dominating shared) and
acquires them as session-level `pg_advisory_lock` or
`pg_advisory_lock_shared` calls before `BEGIN` (public-production M023), so the
serializable snapshot is taken after any lock wait instead of before it. Every
non-node key stays exclusive; the node key is shared for hot operations and
exclusive for renewal. Hot operations verify the node lease holder, epoch, and
expiry read-only and never write the lease row. `renew_node_lease` is the sole
writer of the node lease under the exclusive node lock: it extends the
30-second database-time TTL on the ten-second due cadence, and bumps the
fencing epoch with stale capacity/raw-body cleanup on restart. If renewal does
not run within the TTL, shared coordination fails closed with the lease-lost
classification rather than a request extending the lease; `consume_token_rate`
is the documented point-in-time exception inside the READ COMMITTED publication
transaction. In-transaction advisory locks remain reentrant defense for
non-node keys; hot operations take no exclusive in-transaction node lock.
Every pooled PostgreSQL session carries `lock_timeout = '5000ms'`, so advisory
and row lock waits fail closed within five seconds. A lock timeout (`55P03`) or
query cancellation (`57014`) classifies as the bounded PostgreSQL busy error;
the blocking closure returns, the transaction rolls back, and the pool slot is
released instead of staying parked on a stalled holder. The migration runner
temporarily sets `lock_timeout = 0` for its fixed migration advisory lock and
restores `'5000ms'` before returning the lease; a failed cleanup discards the
lease. Session locks are released in reverse order with matching
shared/exclusive unlock functions after commit or rollback and on drop;
cancellation while waiting returns without committing and its pool slot is
bounded by the same five-second wait, while a failed partial acquisition or
unlock discards the pooled connection rather than returning a lock-bearing
connection to another caller. Bounded serialization replay still applies to
ordinary write conflicts. Each PostgreSQL physical connection owns a bounded 256-entry
prepared-statement cache that is dropped with the connection, and identity
lookup is lazy until `last_insert_rowid()` is read. Active coordination reads
filter expired rows, and the 60-second bounded `prune_expired` pass (256-row
batches per table; capacity removal count preserved) replaces per-request lease
writes and broad expiry DELETEs. The shared coordination path is still a
serialized database bottleneck under load; measured latency, error, and
pool-wait limits are recorded in the qualification evidence and are not a
capacity guarantee.

Shared admission fairness and per-principal raw-body coordination use
namespace-scoped hashed advisory locks rather than one global lock per path
(M032). Independent principals and raw-body reservations therefore do not
serialize behind a single lock, while an exact configured global admission
limit still serializes its own global token bucket by contract. Creating a new
tracked fairness or raw-body principal takes a narrow namespace gate so
concurrent first-time principals cannot exceed `max_tracked_principals`;
existing-principal operations do not take that gate. Every key is still
pre-locked in sorted, deduplicated order before `BEGIN`, and lock names carry
namespaces and hashes rather than principal identifiers or addresses. Limits,
refusals, `Retry-After`, node-lease fencing, the five-second
`lock_timeout`, fail-closed errors, and residual-lock cleanup are unchanged;
no capacity claim is added.

Shared authentication throttles and password hashing have bounded per-process
and fleet-wide behavior:

- In multi mode, account/IP login, registration, personal-token, and clear
  operations use hashed, namespace-scoped advisory keys and the live node
  lease; exact account/IP/registration/token limits, the 15-minute window,
  bucket capacity, oldest-row eviction, typed verdicts, HTTP statuses,
  `Retry-After`, CSRF, and cookie behavior stay unchanged. New or expired keys
  take the narrow login-bucket or registration-bucket gate; existing active
  keys do not. A database or lease failure refuses authentication closed and
  never falls back to local throttle state. Single mode and SQLite keep the
  process-local throttle.
- Password hashing and verification share one code-owned semaphore sized from
  available CPU parallelism, clamped to 2–8 workers. Reserving roughly 19 MiB
  of Argon2 working memory per active worker bounds the hashing working set to
  about 152 MiB at the ceiling; the budget is not a configuration leaf and has
  no environment override. A request waits at most five seconds for a worker
  and then receives the existing typed refusal rather than queueing unbounded
  blocking work. The permit remains held by the blocking worker until Argon2
  exits even if the request is cancelled, and other requests remain
  serviceable while the budget is saturated.
- These are bounded-concurrency controls, not a measured capacity envelope or
  throughput guarantee; representative hardware and PostgreSQL qualification
  measures actual saturation.

PostgreSQL is a shared availability dependency. Use a highly available database
and operator-managed backups/PITR. Apply the binary's schema before routing
traffic to it (or allow its startup migration to do so under the advisory lock);
a node with an unknown/newer schema or migration mismatch refuses startup. The
startup coordination diagnostic logs only cluster mode, per-process node ID,
backend, and schema version. A process restart creates a new node ID; the old
node lease expires after 30 seconds of database time.

Global background tasks run under one fenced leader lease per task kind. The
production leader TTL is one code-owned 60-second value in the coordination
owner, and the renewal cadence is derived from it as TTL/3 (20 seconds); neither
is a configuration or environment leaf. While a callback runs, a separate
renewal task renews the lease on that derived cadence, starting with the first
renewal on the cadence rather than after an extra interval. Renewal failure
notifies the callback path, aborts the active callback, and reports
`leader_unavailable`; renewal tasks are aborted and awaited on every callback
exit. Expiry and takeover are decided by database time: a follower cannot
acquire before `expires_at <= now`, an expired holder cannot renew, release the
new holder, or commit a `with_leader_fence` write, and exactly one eligible node
acquires the next fencing epoch. Under a healthy database and running scheduler,
a lost leader is therefore eligible for takeover after at most the 60-second
lease window; failover is not bounded or promised during a database outage,
partition, or host stall. A mixed-version fleet may temporarily carry different
per-node TTLs during rollout because each caller supplies its own TTL, so upgrade
all serving nodes together to observe the 60-second bound. The lease row,
fencing fields, schema, task inventory, and strict money/auth transaction paths
are unchanged; a shorter TTL adds roughly one renewal write per active global
task every 20 seconds and makes no capacity claim.

The PostgreSQL coordination checks in the runtime test suite use
`EGGPOOL_TEST_POSTGRES_URL`; without it the fixture-backed cases return without
connecting.

### Concurrency caps and overflow

Operators can cap concurrent upstream work for one provider, one
provider-model pair, or one account on the routing policy page
(`/routing/policy`, backed by `/admin/routing/capacity`). Each cap row
carries `max_concurrent`, a bounded `queue_depth`, a `wait_budget_ms`, and
an `enabled` flag; the admin form shows the upstream fact beside the row
(provider in catalog, pair in catalog, account registered) and labels a
disabled row or a zero cap as disabled. Every applicable key of a candidate
intersects, an absent row inherits uncapped, and a more specific key never
widens a broader one.

The process-owned M003 admission path acquires every applicable local permit
synchronously with the selection claim in canonical order (provider,
provider-model, account), all-or-nothing. A request that cannot acquire every
local key acquires no permit. A request that meets a full local cap holds no
claim and no selection lock while it waits; it waits outside both for at most
the smallest `wait_budget_ms` across its keys. A zero wait budget, zero queue
depth, or full local queue overflows immediately: the blocked account is
excluded for that attempt with `capacity_exhausted` or `capacity_queue_full`,
and the coordinator selects another eligible candidate. Priority is tried
highest first; a rank descends only after that rank has no capacity to admit
or queue. A wait-budget expiry excludes the waiting account and reselects; a
cancelled or disconnected waiter leaves no local permit and no queue entry.

In multi mode, after that local lease and the probe check, the router requests
one shared permit for each same applicable key before shared hard-quota
reservation and upstream submission. The typed operation in
`rust/src/db/domains/coordination.rs` locks keys in canonical order, checks the
complete set against active usage joined to the current unexpired v88 node
lease (`node_epoch = fencing_epoch`), and inserts all rows or none in one
transaction. A shared full-cap result writes no permit, releases the local
lease, records the existing `capacity_exhausted` exclusion, and reselects; a
store or lease error returns the existing coordination-unavailable error
without submission or a local fallback. No shared queue or new refusal is
introduced. Permit renewal is epoch-fenced every 10 seconds against a
30-second database-time TTL; release is idempotent best effort, and the
existing cleanup removes at most a fixed batch of expired or lease-dead rows
per prune pass. A lost node lease stops its old permits from counting, while
already-admitted streams may drain under the bounded-overlap behavior.

A locally queued request holds its generation lease while it waits, so the
wait adds at most `wait_budget_ms` to that generation's retirement; the local
capacity registry is process-owned and shared across generation swaps, so
waiters drain under the cap they admitted with.

`GET /api/status` and `eggpool runtime-status --json` report the process-local
M003 registry view per configured key: active permits, the observed maximum
against the cap, queued waiters, the wait distribution (≤10 ms, ≤100 ms,
≤1 s, and >1 s), and the overflow count. Shared permits add no metrics shape.

In single mode, caps remain process-owned and bound one serving process.
Multi-mode permits enforce the same configured cap set across nodes, subject
to the bounded overlap when a node lease is lost; an expired or mismatched
lease stops its permits from counting. The process-local registry metrics and
queue stay unchanged, and no adaptive cap learning exists in this release.

### Scaling and overload guidance

These are operating boundaries, not a capacity SLA and not a zero-error
guarantee.

- **Runtime and transport ceilings are unchanged.** One `eggpool serve`
  process runs on Tokio's `current_thread` runtime; EggServe admits at most
  1,024 downstream connections and 1,024 in-flight requests. Those are
  ADR-0039/ADR-0040-gated capacity facts: changing them requires comparable
  evidence and an accepted ADR. This release adds no shared capacity queue,
  client retry loop, or new scheduler.
- **Scale out with multi-instance topology, not one larger process.** Run
  equivalent nodes behind operator-owned ingress against one shared PostgreSQL
  database with HA and operator-managed backups/PITR. PostgreSQL is a shared
  availability dependency. Single-node PostgreSQL and SQLite serve one process;
  SQLite's single gate is local-scope only and is not a public multi-instance
  backend.
- **PostgreSQL pool and overload.** `[database].pool_max_connections` is 1–64
  (default 8) with a five-second acquire timeout; `/api/stats/runtime` reports
  one coherent `database_pool` snapshot (`idle + in_use <= capacity`,
  acquire/wait counters). A saturated pool, five-second session lock timeout
  (`55P03`), query cancellation (`57014`), or driver busy/serialization
  classification surfaces `DatabaseError::BackendBusy`; on direct publication
  or finite/stream finalization paths it answers HTTP `503` with
  `Retry-After: 5` and the stable client code `service_busy`, with no
  database operation, DSN, SQLSTATE, or raw error detail in the body. Generic
  database failures, injected faults, SQLite busy, and
  `PublicationError::Compensation` stay on their existing non-overload status
  with no retry hint. `Retry-After` is advisory; a retry is not guaranteed and
  the server performs no internal retry. The migration runner is the documented
  exception: it lifts the session lock wait for its fixed advisory lock and
  restores the five-second setting before returning the lease. Authentication,
  authorization, budget,
  quota, routing, and settlement boundaries are unchanged; a lost coordination
  lease or database outage keeps the existing coordination-unavailable `503`.
- **Provider fan-in is a prerequisite, not node multiplication.** A declared
  `public` posture requires at least 64 live physical upstream connections
  reachable through one enabled provider: enabled accounts without a proxy
  share that provider's direct client, and each proxied account gets its own
  pool of `providers.<id>.max_connections`. Adding nodes does not multiply a
  provider's physical upstream capacity; raise the provider pool size or give
  accounts proxied pools instead. This is configuration validation arithmetic,
  not an available-pool measurement or throughput figure.
- **Finalization supervisor.** The retained finalization supervisor admits 256
  jobs; above capacity, accepted completions wait losslessly for a released
  slot rather than being dropped or refused. A busy finalization that surfaces
  before response handoff (compact or finite completion) returns the same
  overload `503` with `Retry-After: 5`; a stream completion after response
  headers are sent is already fixed and only logs its typed failure, leaving
  the durable row for reconciliation.
- **Raw-body and admission posture.** A declared `public` posture bounds
  retained request bytes to 512 MiB aggregate and 64 MiB per principal
  (`local`/`inherit` keep `min(max(64 MiB, server.max_request_body_bytes),
  256 MiB)` aggregate with no per-user share). The raw-body aggregate guard is
  process-local; per-principal accounting is shared in multi mode. A declared
  `public` posture also requires at least one declared short-window admission
  rate and fills the unset half with code-owned defaults (120 requests/minute
  per principal, 180000 requests/minute global). These are code-owned design
  boundaries, not measured RSS or concurrency guarantees.
- **Measured M009 facts and this release's claim.** M009 executed all 51 cells
  and every applicable correctness audit passed, but the raw load cells record
  PostgreSQL single-instance `500` responses (460/450 in the 1,024-client
  cells) with pool waits up to 5,002 ms, and multi-instance residual
  `500`/`503` and transport outcomes with pool waits at lower concurrency.
  That is measured degradation, not a zero-error envelope. M025 removes
  avoidable per-request database work inside the same ADR-gated ceilings, and
  M026 makes PostgreSQL pool saturation distinguishable and retryable; neither
  changes the ceilings, pool range, timeout, or a capacity threshold.

## Public site

Under an operator-public deployment profile, EggPool serves eight fixed stored public pages: the
home page at `/site`, plus `/site/stats`, `/site/pricing`, `/site/about`, `/site/faq`,
`/site/terms`, `/site/privacy`, and `/site/quickstart`, along with the sign-in entry point. It also
serves code-owned documentation at `/site/docs`, `/site/docs/quickstart`, `/site/docs/api`,
`/site/docs/clients`, `/site/docs/models`, `/site/docs/limits`, and
`/site/docs/troubleshooting`. The index and six topics are compiled into the binary; they are not
operator-editable or stored with the public pages. They add no configuration leaf, migration, or
stored state: for these documentation routes, the deployment profile remains the only switch,
with no new restart/reload-sensitive setting. A `local` profile mounts none of these public pages
or documentation routes. The public pages are unauthenticated. Content pages set no cookie;
registration pages set the sessionless double-submit CSRF cookie. The stats page publishes figures
only when its console switch is enabled.

A visitor can explore the published figures without an account and without a program. The week
carries a metric control over requests, errors, input tokens, and output tokens, a per-bucket
tooltip on pointer hover or keyboard focus, a table beside the chart that carries every figure
as text, a share bar per model in the leaderboard, and a cross-highlight between the chart and
the table. All of it is server-rendered markup and stylesheet rules: the public surface still
loads no script and no third-party asset, and the control adds no query parameter, so an
operator's visitors can explore the figures without the instance storing anything about them.

The published week also says what each model carried. Every model carries its own tokens and
their share of the window, its cache-read and cache-write counters, its cache read share, and
its mean upstream latency, and each model carries the change in its token volume against the
same seven-day window one period earlier. The figures come from the aggregates the instance
already keeps, the comparison is a fixed window no visitor can move, and the page states what
each published figure means.

The public statistics page can also publish a country-granularity geographic breakdown of the
window's traffic. The country is resolved at the write path, never on the public read path: the
request's client address is mapped through a bundled, repository-owned address-to-country index
(`rust/assets/geo/ip_country.deflate`, whose source, licence, and byte format are recorded in
`rust/assets/geo/PROVENANCE.md`), and only the resulting two-letter country code is stored on
the request row. No raw address is stored, and the public page makes no network call. The
address is resolved under exactly the throttle's trust rule: a forwarded address is believed only
when the socket peer is one of the literal addresses listed in `[security].trusted_proxies`;
otherwise the socket address is used. A country with fewer than five requests in the window is
aggregated into a single *Other countries* row, so a small country never becomes a public fact
about a visitor. Country capture runs only under an operator-public deployment profile, so a
closed instance stores no country at all.

The mapping from model to author behind the public author share is operator knowledge, so it is
configured rather than inferred. The leaf is a map from an exact model id to an author name:

```toml
[public_stats]
model_authors = { "glm-5.3-flash" = "Zhipu AI", "kimi-k3" = "Moonshot AI" }
```

The map is applied in the projection and is never written into the model catalogue or another
store, so correcting a mapping reshapes the published figures without a migration. A model
without a mapping contributes to a single *Unmapped models* row; EggPool never assigns an author
by inference from a model id, a provider, or catalogue metadata. The leaf is live-reloadable: it
changes only the public projection and carries no authorization fact. A corrected mapping reaches
the published author share on the next public statistics request: the mapping is part of the
cached projection's identity, so a changed mapping is a cache miss rather than a stale answer,
while an unchanged mapping keeps its cached projection and its sixty-second lifetime.

Visitors reach the documentation through the landing-page hero buttons and its always-present
Documentation and topic cards, and through the Documentation and Troubleshooting footer links on
non-registration pages. The top navigation continues to list only enabled stored public pages.
The code-owned topic titles never repeat a stored page title, so the stored `quickstart` page
(*Quickstart*) and the code-owned quickstart topic (*Endpoint quickstart*) are two differently
named destinations rather than one name for two pages.

The front door is the instance root. Under an operator-public profile `GET /` answers with the
public home page for a visitor who is not a signed-in operator, and with the dashboard overview
for a signed-in operator session, so the console stays where an operator expects it and a public
instance can be inspected without a sign-in. A closed profile keeps the dashboard at `/` and
hands an anonymous browser to the sign-in page. The front door is profile-gated in the same two
places as the rest of the site and sets no cookie.

The configured `[public_site]` section supplies the branding baseline:

```toml
[public_site]
assets_dir = "/var/lib/eggpool/site"
brand_name = "Acme Gateway"
tagline = "One gateway, many upstreams."
intro = "A single endpoint in front of several upstream providers."
pricing_copy = "Ask the operator for the plans and terms that apply to you."
terms_url = "https://example.com/terms"
privacy_url = "https://example.com/privacy"
```

There is deliberately no on/off switch in this section: the deployment profile is the switch. Under
the default profile the section is inert, no public route is mounted, and no file in `assets_dir`
is read.

| Key | Bound |
|---|---|
| `assets_dir` | Optional directory of operator images. Never read under a closed profile. |
| `brand_name` | At most 120 characters. Empty uses the embedded name. |
| `tagline` | At most 200 characters. |
| `intro` | At most 2000 characters. |
| `pricing_copy` | At most 4000 characters. |
| `primary_color`, `accent_color` | Empty or exactly `#rrggbb`. Empty inherits the active public theme's colour. |
| `terms_url`, `privacy_url` | Empty or an absolute `http`/`https` URL. |

Operators set the public theme and per-role colors in `/admin/site` (“Public site content”).
The theme is one of three stored states: empty renders the code-owned public default, `console`
follows `[dashboard].theme`, and a bundled theme name renders that theme; any other stored name
normalises to the public default. `primary_color` and `accent_color` inherit their configured
`[public_site]` baselines when those are set and the active public theme when they are not,
which is what lets an instance with no configured brand colour render the designed palette;
other roles inherit from the active public theme. A theme-projected neutral is capped at 12%
saturation, and a stored colour is not.
A stored color is a seed for the same readability derivation as theme colors: readable values
are preserved and an unreadable value is adjusted rather than shipped. Appearance state is read
per request, so a saved change takes effect on the next request without a restart. The public
pages still use inline CSS, with no script or third-party asset.

The console editor at `/admin/site` manages the stored branding overrides and the fixed page
set. Stored values are bounded in characters and page bodies are plain text (not markup):

| Stored field | Bound |
|---|---|
| Brand name | At most 120 characters. |
| Tagline | At most 200 characters. |
| Intro | At most 2000 characters. |
| Pricing copy | At most 4000 characters. |
| Currency label | At most 8 characters. |
| Terms URL, privacy URL | At most 2048 characters each. |
| Support contact | At most 2048 bytes; an email address or an absolute URL. |
| Page title | At most 120 characters. |
| Page subtitle | At most 300 characters. |
| Page body | At most 4000 characters. |

A stored value wins over the corresponding configured `[public_site]` leaf. If both are set,
the console value is the one visitors see; when no stored override exists, the configured value
is used before the embedded default. Existing configuration leaves remain restart-required because their branding belongs to the
published runtime generation; the separate stored appearance overrides are read per request
and are live.

The stored support contact is the one destination the operator declares for
members. It is edited in the same console editor, and it is the contact the
member's support page names. An empty submission clears it, and the page
then says that the instance declares no contact destination. The page also
states the intake paths this instance actually serves and the instance's own
condition — whether it is ready, whether it is serving, and when that was
observed — and it publishes no provider, no upstream account, and no model
count. The support page is served only under an operator-public deployment
profile; a closed instance mounts no support route.

### Operator-authored public pages

An operator can publish their own pages on the public surface from the console at
`/admin/site/pages` (“Public pages”). The list shows every page the operator owns, whether it
is published or withdrawn, whether it is in the navigation, its position, and the path it is
served at. One form creates a page and one form edits it; they share the same fields, and the
editor offers a preview that opens the page as a visitor would see it, in a new tab, without any
script.

| Stored field | Bound |
|---|---|
| Slug | Lower-case kebab-case, at most 64 characters. It is the page's identity, so a rename is a different page. |
| Title | At most 120 characters. |
| Summary | At most 300 characters. |
| Body | At most 20 000 characters of Markdown. |
| Navigation position | 0 to 1000. A new page goes last, so it never displaces a page an operator already placed. |

The body is a closed Markdown subset: headings, paragraphs, fenced code blocks, lists, block
quotes, horizontal rules, and pipe tables, with bold, italic, inline code, links, and images.
Raw HTML is escaped rather than rendered. A link destination must be an absolute `http`,
`https`, or `mailto` address, a fragment, or a relative path, and a refused destination renders
as its own text with no anchor at all. An image keeps a same-origin path only, because the
public policy is `img-src 'self'`. The page title is the page's only first-level heading: a
body heading written at the first level is rendered one level down, and a deeper heading is
rendered as the author wrote it.

A slug is reserved when the fixed vocabulary already owns it (`home`, `stats`, `pricing`,
`about`, `faq`, `terms`, `privacy`, `quickstart`) or when the application route owns it
(`docs`, `pages`, `register`, `verify`, `recover`, `reset`, `invite`, `static`,
`robots.txt`, `sitemap.xml`), so an operator page never shadows a built-in page. The
instance keeps at most 64 pages, and the navigation shows at most 8 of them.

A published page is served at `/site/pages/{slug}` under the same deployment-profile gate as
the rest of the public surface, appears in the footer, and is listed in
`/site/sitemap.xml`. It never appears in the documentation index, which stays code-owned, and
it never joins the eight fixed pages. A write and a withdrawal are audited as
`public_site_markdown_page_update` and `public_site_markdown_page_delete`. The pages are
stored in their own table, so the eight fixed pages and the `CHECK` constraint over their
slugs are exactly as they were.

Public stats publish one trailing period, chosen by the visitor through a native `<select>` in a
plain GET form that submits `?period=<token>`, and use a short-lived process-local cache. Tokens
are a decimal count of one to three digits followed by lowercase `h` or `d`; only the exact
values `1h`, `6h`, `12h`, `24h`, `2d`, `7d`, `14d`, and `30d` are admitted. Without a `period`
parameter, `7d` is the default. An empty, malformed, unknown, or unlisted token is refused with
HTTP `400`, publishes no figure, and is never replaced by the default. The period is the only
caller-controlled input; no other query parameter changes a window, granularity, series bound,
threshold, or figure.

- **At most 24 hours (`1h`, `6h`, `12h`, `24h`)** reads request rows from `requests` with an
  hourly series: request and error counts, average latency, and exact p50/p99 time-to-first-token.
  Geography follows the selected request-backed period only; countries with fewer than five
  requests are grouped into one *Other countries* row.
- **More than 24 hours (`2d`, `7d`, `14d`, `30d`)** reads `usage_rollups` and uses a daily
  series: request and error counts, input, output, cache-read, and cache-write tokens, cache-read
  share, output tokens per second, the distinct-model count, and at most 25 busiest-model rows,
  each carrying its share of the selected period. An instance whose rollups are empty publishes
  an empty aggregate-backed period; periodic flushes can leave recent minutes lagging. Provider
  share follows the selected aggregate-backed period only; request-backed periods publish none.
  Providers below one percent are grouped into one *Other providers* row.
- **Last 30 days (`30d`)** publishes estimated p50 and p99 time-to-first-token
  percentiles from its histogram. Its widest finite band is the stated resolution;
  a figure from the open-ended band is a lower bound, and the resolution does not bound it.

Neither traffic projection selects an account, cost column, cost per session, or request identity.
The cache read share is cache-read tokens divided by canonical prompt tokens (uncached input tokens
plus cache-read tokens); it is not called a hit rate. Rows written before the canonical convention
already include cache reads in their input count, so a mixed window understates the share for those
rows. The page adds a one-sentence summary, a freshness line naming when figures were
generated, and an inline SVG chart titled “Traffic by hour” for request-backed periods or
“Traffic by day” for aggregate-backed periods, stacked by model across the selected period's
buckets with traffic.

Public HTML uses its own content security policy: `default-src 'none'; style-src 'unsafe-inline';
img-src 'self'; base-uri 'none'; form-action 'self'; frame-ancestors 'none'`. Public pages run no
script and load no third-party asset; the console keeps its separate policy.

Plans appear on the public pricing page only when the operator enables the plan's
`listed_publicly` flag on the plans page; migration v79 defaults the flag to hidden. A plan is
authored at `/admin/plans`, as a new plan or as an edit of an existing one, and the console and
`eggpool users plan create|update` share one validation path and one audit record
(`plan.create`, `plan.update`). The optional currency label names the unit displayed beside a
plan price. If it is empty, EggPool shows no unit and invents no currency symbol. Plan prices
remain display metadata, not amounts owed.

A published plan shows its price and interval and, for each limit, the model scope, the window,
and the request, token, concurrency, and spend caps. The spend cap is worded as a usage cap so
that no visitor reads it as a charge, and the plan's policy profile and enforcement mode stay
private. The page also publishes the active tariff's per-model input, output, cache-read, and
cache-write prices from the highest `billing_tariff_revisions` revision. Provider names are
omitted because routing is load-based; where providers disagree on a component, the highest
value is published and the row is marked as an upper bound. Offers and prices are read per
request, so an edit is live on the next request without a restart.

Visitor-independent public HTML carries a fresh `ETag` and `Cache-Control: no-cache`: the
landing page, documentation, model directory, model pages, comparison page, fixed
informational pages, and operator pages. The validator is computed from the same fresh
reads that render the page, so a matching `If-None-Match` returns `304` with the same
security headers, and a site, appearance, offering, catalog, tariff, or generation change
alters it on the next request. The validator also folds a code-owned presentation
revision over the public stylesheet and the public and member renderers, so a code-only
presentation change invalidates a visitor's old validator and answers a whole `200` on
the next request. A proxy in front of the instance should pass these
responses through or revalidate them with the origin's `ETag`; it must not serve a stale
public page past an operator or tariff edit. The pricing page, statistics page,
registration and sign-in surfaces, member and console pages, assets, robots, and sitemap
carry no shared validator or shared cache header, and the public pricing projections are
still read fresh on every request.

**Operator assets.** `assets_dir` may contain a `logo` and a `favicon`, with an `svg`, `png`,
`jpg`, `jpeg`, `webp`, or `ico` extension. The file name must be a bare name: a name with a
path separator, a parent-directory sequence, or a leading dot is refused, as is a file larger than
512 KiB. A refused asset does not fail the instance: that one slot falls back to the embedded
default and the operator gets a diagnostic. An asset directory that is missing, is not a directory,
or cannot be listed *is* an error, because the instance cannot honour what the operator declared.

Assets are served from a digest-qualified URL, so a stale link never shows another generation's
branding. The response is immutable, `nosniff`, and carries a `default-src 'none'` content
security policy so a hostile SVG cannot act as a document.

**The apex is yours.** EggPool serves the public pages under `/site`. Presenting them at the apex
is an edge concern: terminate TLS and route the apex to `/site` in the proxy you already own.
EggPool adds no ingress, no ACME client, and no abuse filtering - those stay operator-owned at
the edge.

### The declared public model offering

Under an operator-public deployment profile, the operator declares which models this instance
offers to everyone. The declaration is stored state, ordered, and bounded at one hundred models.
It is edited in the console at `/admin/site/offering`, which adds, removes, and reorders declared
models and offers one action that publishes every model the instance can currently serve, and it
is read from the command line with `eggpool models offering`.

The published set is the declaration intersected with the models the instance can serve, and
nothing else. It is never derived from the catalogue, from discovery, or from traffic, so an
instance that serves a hundred models publishes only the ones the operator named. A declared
model the instance cannot currently serve is withheld from the public pages and named in a
disagreement list rather than dropped. An empty declaration publishes nothing: the directory
renders its empty state and the sitemap lists no model page. The declaration survives a restart,
and an upgraded instance publishes nothing until the operator declares a model.

Publication is not access. A published model is described on the public site; it is callable only
by the users already entitled to call it, and a model the operator does not publish stays callable
exactly as before. The declaration changes nothing about admission, authorization, routing,
discovery, or `/v1/models`.

### The published model directory and its pages

`/site/models` lists every published model in the operator's order, with a compact fact line, and
every listed model has a page of its own. A published model that carried no traffic still has a
page: the page says so rather than publishing zeroes, and each window states that the model
carried no traffic in it. An identifier the operator did not publish receives the same uniform
not-found response as any other unknown path and is never reflected into the page.

Every published fact states its class, so a reader can tell an operator declaration from an
upstream catalogue fact, from a third-party claim, and from a measurement this instance took
itself. A fact that is unknown stays unknown: it is never published as zero, and a missing fact is
absent rather than empty. The limits follow one fixed precedence, the price and benchmark joins
are fixed, and a model with no published price reads *Not priced* rather than a guessed figure.

A model's fact sheet and its benchmark panel are published from one set of rows, so the sheet
never denies a score the page shows. A model whose benchmark sources the operator hid publishes
no score, and the panel says that the sources are hidden rather than showing a zero.

### Comparing two published models

`/site/models/compare` compares two published models. The page carries two bounded selects over
the published vocabulary: the visitor chooses the pair, and the default pair is the first two
published models in the operator's order. A pair naming a model the instance does not publish,
or a repeated query key, falls back to the default and is never reflected into the page. The comparison's only
caller-controlled input is that bounded pair, and the canonical is the unfiltered path, so a
selected pair never becomes a separately indexed address. Each compared benchmark row names the
model it belongs to, because the two models may publish the same benchmark. The page runs no
program.

## Model information

EggPool keeps a per-model information record: the facts about a model, where each fact came from,
and the benchmark rows an operator has published for it. Its producers are the operator path and
bounded local materialization from the persisted provider catalog; this build has no external
model-info fetcher, so an enabled external source publishes nothing at all, and the configuration
and the startup check say so instead of promising a source that stays empty. Local materialization
runs after the startup catalog refresh when `[models].startup_refresh`,
`[model_info].startup_refresh`, and the enabled provider-catalog source permit it, and as a bounded
follow-up to each successful `catalog_refresh` task tick (cadence `[models].refresh_interval_s`;
`0` disables recurring ticks). Each pass selects missing or due rows up to
`[model_info].max_models_per_cycle`, computes truthful `fresh`/`partial`/`sparse_new`/`stale`/
`conflicting`/`manual_override` state and per-row TTLs with a floor at
`[model_info.sources.provider_catalog].ttl_seconds`, and seeds configured aliases; a failed pass
never blocks startup, catalog refresh, or requests. Setting `[model_info].enabled = false` disables
automatic materialization and alias seeding. The retired keys `model_info.refresh_interval_s`,
`model_info.include_in_models_endpoint`, and `model_info.store_raw_observations` are tolerated and
ignored in 0.9.0 and stop being accepted in 0.9.1.

An operator supplies facts in the console on the model's detail page, and from the command line:

```bash
eggpool modelinfo aliases <model_id>
eggpool modelinfo list --status fresh
eggpool modelinfo show <model_id>
eggpool modelinfo refresh
eggpool modelinfo refresh --provider-catalog-only
eggpool modelinfo repair --limit <limit>
eggpool modelinfo fact set <model_id> --family <family> --license <license> --display-name <display_name> --operator-note <operator_note>
eggpool modelinfo benchmark set <model_id> --name <name> --score <score> --source <source> --observed-at <observed_at>
eggpool modelinfo benchmark clear <model_id> --name <name> --source <source>
eggpool modelinfo benchmark clear <model_id>
eggpool modelinfo hide-benchmarks <model_id> --hidden true
eggpool modelinfo hide-benchmarks <model_id> --hidden false
```

Every write is audited and bounded: at most 32 benchmark rows per model, and a benchmark
row is written only through the same validation the public reader applies, so a written row is a
published row. `fact set` requires at least one field on an existing catalog model; omitted fields
leave existing values unchanged and a supplied blank value is refused. `benchmark set` requires
`--name`, `--score`, `--source`, and `--observed-at`. `benchmark clear` pairs `--name` with
`--source` to clear one row, or omits both to clear every row for the model; a lone flag is
refused with `InvalidBenchmarkSelector`. `hide-benchmarks` requires `--hidden <true|false>` and applies to every benchmark source
for one model: `--hidden true` hides them and `--hidden false` republishes them, and the stored
rows are kept either way. `refresh --provider-catalog-only` updates only the provider catalog and
reports zero canonical and alias counts.

A catalogue refresh updates the catalogue's own facts and merges rather than replaces, so an
operator's facts and their provenance survive it. The refresh publishes the provider row's input
modalities, licence, and listing time, and it never publishes a release date, an author, or a
knowledge cutoff that no source states.

Every fact that carries a source shows that source visibly beside its meaning, escaped as
untrusted text; a fact with no source shows none. Effective limit provenance names the supplier
chosen after catalog parsing, deterministic provider-minimum merge, and operator overrides, so a
parsed catalog value is never reported as unknown and a merged value is never blanket
conservative; an operator override reads operator.

A model's public label is the routing-policy metadata overlay when present, otherwise the stored
operator model-info display name, otherwise the configured `[model_info.overrides]` display name,
otherwise the catalog name. Blank values are ignored, operator-supplied names carry the
operator-declaration class, catalog names carry the upstream-catalog class, and only models in the
published offering reflect an operator name. The directory, model page, comparison, statistics,
and pricing use that resolved name; chart series and selector values keep the raw model identifier.

Hiding benchmarks covers every benchmark source for one model: the stored rows are retained,
the page states that the sources are hidden rather than showing a zero, and republishing restores
them. Publication grants no access: an unpublished model keeps its existing admission, routing,
discovery, and health behavior.

The console facts form is also reachable for a known catalog model with no canonical row; it
prefills only from the stored override and never synthesizes catalog values, and its copy states
what is public, that a blank field leaves its existing value unchanged, that hiding keeps rows
and is republishable, and that publication grants no access.

## Email, self-registration, and invitations

An operator-public instance has two member-intake arms, and it may offer either
one or both. **Self-registration** lets a visitor create their own account at
the public site. **Invitations** let an administrator issue a single-use link
that creates exactly one member. Both are off by default and both are inert
under the `local` profile: no route is mounted, no mail is attempted, and no
file in this section is read.

```toml
[registration]
enabled = true
verification_required = true
base_url = "https://pool.example.com"

[email]
enabled = true
host = "smtp.example.com"
port = 587
tls = "starttls"
username = "eggpool"
password_env = "EGGPOOL_SMTP_PASSWORD"
from_address = "no-reply@example.com"
from_name = "Acme Gateway"
timeout_s = 15
```

Registration is mounted only when the profile is operator-public **and**
`[registration].enabled` is true. Invitations are mounted only when the
profile is operator-public **and** `[registration].invitations_enabled` is
true. Enabling either arm under `local` changes nothing; selecting an
operator-public profile with neither arm is refused at start-up with a
diagnostic naming the missing key, because a public site whose only action is a
sign-in nobody can be issued is a half-configured instance.

`base_url` is required and must be an absolute `http`/`https` URL. It is where
verification and recovery links point; a link is never built from the request's
`Host` header, which the client controls.

The same leaf is the instance's one declared origin for the public surface, and setting it
is the whole opt-in. With it, a public page carries a canonical link and the social tags
that accompany it, `/site/sitemap.xml` is served, `/site/robots.txt` advertises it, and the
documentation examples name your origin instead of a stand-in. Without it, a page states its
meta description alone, the sitemap is absent rather than relative, and the examples keep a
visible `{origin}` token. There is no second leaf to keep in step: a canonical and a
verification link must name the same host, so `[registration].base_url` is the only place
that host is written down. It applies whether or not `[registration].enabled` is set, and a
value carrying whitespace or a control character is treated as undeclared rather than
published.

| Key | Bound |
|---|---|
| `registration.enabled` | Boolean. Off by default. One of the two member-intake arms. |
| `registration.verification_required` | Boolean. The configured baseline; the operator's stored choice on the admin page wins. Defaults to `true`. |
| `registration.base_url` | Required by every operator-public profile. Absolute `http`/`https` URL, no credentials, no query, no fragment, at most 2048 bytes. The instance's one declared public origin. |
| `email.enabled` | Boolean. Off by default. |
| `email.host` | Submission host or IP literal, at most 255 bytes. |
| `email.port` | 1-65535. |
| `email.tls` | `starttls`, `implicit`, or `none`. `none` is accepted only for a loopback host. |
| `email.username` | Set together with `password` or `password_env`. |
| `email.password`, `email.password_env` | The SMTP password. Prefer the environment variable: it keeps the secret out of the file. |
| `email.from_address` | Required when enabled. One address with exactly one at-sign. |
| `email.from_name` | Display name; empty falls back to the address. |
| `email.timeout_s` | 1-60 seconds. |

The section is plain SMTP submission. There is no provider integration and no
vendor SDK, so any SMTP relay you already run is the transport.

**Verification.** With `verification_required = true` a registration creates
nothing usable: it stores a pending record and sends a link that expires in 24
hours. Visiting the link creates the account. With verification off the account
is created immediately and no mail is sent, which is why the profile gate
refuses to start under `public-invited` with verification on and no usable mail
section: every registration would otherwise be stuck unfinished. "Usable" means
the section resolves to a mailer - a host, a sender, and a password when a
username is set - not merely that `enabled`, `host`, and `from_address` are
present. A service that cannot build a mailer refuses the registration outright
instead of accepting one and dropping the link.

The admin page at `/admin/registration` shows the effective and configured
values, the pending count, and a one-line mail summary (host, port, transport,
sender - never the credential). It can turn verification on or off and refuses
to turn it on while no mailer is configured. The stored choice applies to the
**next** registration: it is read from the instance settings on every request,
so no restart is needed. The configured baseline
(`[registration].verification_required`), the routes, and the mail settings are
restart-required, because those belong to the published runtime generation.

**Recovery.** `/site/recover` mails a 60-minute link that sets a new password,
revokes the account's web sessions and personal tokens, and bumps its credential
epoch. It is the member's own path back in; the admin reset still exists and is
unchanged. Recovery reaches the members who registered themselves, because their
address is held on the pending registration that created them: `users` has no
email column. A member an administrator created at the console never had an
address stored, so the console reset is their only way back in. Recovery needs
the mail section: without a mailer both the form and
the submission answer `503` instead of promising a link nothing can send. One
mail goes out per member per minute regardless of the per-address budget, so a
repeated submission cannot flood a member's inbox.

**Resend.** `/site/register/resend` serves the form and takes an address; the
pending page links to it, because a visitor whose link never arrived cannot use
password recovery. A consumed registration is kept after retention, since it is
the only durable address-to-member link recovery can follow; only an expired
registration nobody completed is reclaimed.

**Abuse handling.** Each route carries a sessionless double-submit CSRF cookie,
and each action is bounded per client address: 5 registrations, 10 verifies, 5
recoveries, and 10 resends per 15 minutes, then `429` with `Retry-After: 900`.
Registration, resend, and recovery answer identically for a known and an unknown
address, so the routes cannot be used to enumerate accounts. Throttles,
rejections, and CSRF failures are recorded as security events carrying a count
and a category - never an address, a username, or a token.

**What you own.** Deliverability: SPF, DKIM, and DMARC for `from_address` are
yours, and a relay that silently drops mail looks exactly like a person who did
not click. That is why the pending count on the admin page matters. The token
lifetime, the per-action limits, and the cooldown are fixed, not configurable.

**Reverting.** Set `[registration].enabled = false` and restart: the routes
unmount and existing accounts keep working. Nothing is deleted, and no
migration is reversed.

### Invitations

Invitations are the second member-intake arm. An administrator issues one
single-use link to one address; the recipient sets a password and becomes a
member. Nothing is created until the link is accepted, so an unaccepted
invitation costs nothing and grants nothing.

```toml
[registration]
enabled = false
invitations_enabled = true
base_url = "https://pool.example.com"

[email]
enabled = true
host = "smtp.example.com"
port = 587
tls = "starttls"
username = "eggpool"
password_env = "EGGPOOL_SMTP_PASSWORD"
from_address = "no-reply@example.com"
from_name = "Acme Gateway"
timeout_s = 15
```

Enabling invitations requires a usable `[email]` section and the public base
URL, exactly as registration does; the operator-public profile refuses to start
without them, naming the missing key. Invitations and registration are
independent: you may run both, and a visitor who registers never passes through
an invitation.

**The lifecycle.** An administrator issues an invitation on the **Invitations**
page, which mails one link. The link carries the credential in its query
string. It is accepted once, expires, or is revoked; a revoked or expired
invitation refuses immediately, without a restart. The page lists every
invitation as outstanding, accepted, expired, or revoked. There is no CLI
invitation command: the console is the only issuance surface.

**What acceptance does.** The invited address is bound to the invitation and is
shown read-only on the acceptance form. Acceptance creates exactly one
ordinary member — never an administrator — who holds the profile the
invitation selected, or the instance's default member profile when the
invitation named none. Acceptance is one transaction: the invitation is
consumed, the member row is created, the address link is retained, and the
audit rows are written together, or none of them are.

**The credential.** The invitation exists in storage only as a selector and a
digest of the credential. The raw token is never stored, never audited, and
never rendered on the operator page. A second acceptance of the same link
refuses with the same page as an unknown token and creates nothing.

**Ingress logs.** The invitation link carries the credential in its query
string. EggPool does not log request URIs today, so the application log holds
no credential — but your ingress must be equally careful: if a reverse proxy
records the full request URI, the invitation credential is in your proxy's
access log. Suppress or redact query strings at the ingress.

**Abuse handling.** Acceptance is bounded per client address: five invitations
per peer per 15 minutes, then `429` with `Retry-After: 900`. The budget is
process-local, so it resets on restart, consistent with the other per-address
limiters.

**Delivery is not atomic.** The invitation row and its audit row are written
before the mail is sent, because a link that was never stored could not be
revoked. A process that dies in that window leaves an outstanding invitation
whose link was never delivered; it expires inert, and the remedy is to revoke
it and issue another. A send that fails outright deletes the row, so a failed
delivery leaves no usable link behind.

## Billing settlement

`public-paid` is the only profile that produces a charge. It starts when its
declarations hold: an enabled upstream account and a resolved `[billing]`
endpoint with a resolved bearer credential. A missing item is refused at
start-up with a diagnostic naming the configuration path, never the secret.

```toml
[deployment]
profile = "public-paid"

[billing]
endpoint = "https://billing.example.com/ingest"
token_env = "EGGPOOL_BILLING_TOKEN"
timeout_s = 10
batch_size = 32
```

`local` and `public-invited` write no settlement row, add no query to their
request path, and build no client. That is not a switch you can forget: the
profile is the switch.

| Key | Bound |
|---|---|
| `endpoint` | Absolute URL. `https`, or `http` only for a loopback host. No userinfo, no query, no fragment. At most 2048 bytes. |
| `token`, `token_env` | Exactly one. The bearer credential, held as a configuration secret. |
| `timeout_s` | 1-60 seconds per attempt. |
| `batch_size` | 1-128 records per due settlement page; one tick drains multiple bounded pages. |

Every key is restart-required: the client is built with the published runtime
generation.

**The tariff.** An operator prices upstream model paths; a path with no price is
never treated as free. Under settlement recording it is unbillable and
reported rather than charged at zero, and under ledger accounting it is
refused before submission, as described below. `/admin/billing` shows the
current table and its revision. Each edit writes a complete new revision, and a
request settles at the revision captured when it was **admitted**, so an edit
during a request never changes what that request costs. An explicit free marker
is a different thing from a missing price: free is a stored zero, unbillable is
a gap with no record.

**Three tariff states.** The billing page and the machine-readable listing
distinguish three states per provider/model path: **priced** (a complete
non-zero row), **free** (a complete row whose four components are all zero),
and **unpriced** (no complete row). Unpriced is never presented as free.

**What free means for a member.** A free path is an explicit operator price of
zero, so a member with no plan allowance and no prepaid balance is admitted to
it: their balance is not consulted, and the request settles at zero without
writing a posting. Free is not free for the operator — the request still
counts toward the per-user and the instance budget, because the upstream is
still paid.

**What unpriced means for an operator.** With
`[billing].allowance_accounting = true`, a request for a path with no complete
tariff row is refused with `409` and the machine code `model_not_priced`,
before any upstream submission. This is a configuration fault on your side,
not a member problem: it carries no top-up hint, it does not enter account
backoff, and it does not mark a provider unhealthy. Price the path or stop
serving it. With accounting off the refusal does not fire: the request
proceeds, and under settlement recording an unpriced path still settles
nothing.

**What a record is.** One completed logical request produces at most one
immutable record: the opaque user id, the plan and its version when one applies,
the admission tariff revision, the five token counts, the four applied prices,
an integer USD microdollar amount, the free marker, and a UTC timestamp. No
prompt, response, credential, or address is in it, so the export can leave the
instance. A record is never amended, deleted, or replaced; contract 1 has no
correction, refund, or proration record, and those stay your ledger's business.

**What your receiver must do.** Accept a single-record `POST` with
`Authorization: Bearer <credential>`, `Content-Type: application/json`,
`Idempotency-Key: <settlement_id>`, and `EggPool-Contract: 1`, and answer with a
JSON body carrying a non-empty `reference` of at most 128 characters. Treat two
requests with the same key as one record: a retry re-sends a byte-identical body
under the same key, so an idempotent receiver cannot double-charge, and a
receiver that ignores the key will.

A `2xx` **without** a reference is a contract violation and is recorded as a
terminal failure - without the reference you cannot reconcile. A `409` is
accepted as a duplicate and the record is marked delivered. A `408`, `425`,
`429`, any `5xx`, a timeout, or an unreachable endpoint stays pending and is
retried with capped backoff from 30 seconds to 24 hours, for at most 10 attempts
or 7 days, after which it becomes failed. Any other `4xx` fails immediately,
because repeating a request the receiver rejected as malformed or unauthorized
only hides a misconfiguration. Those four numbers are fixed, not configuration.

**It never touches a request.** Delivery runs outside every request, publication,
and finalization transaction. Inside the single fenced `billing_delivery` tick,
settlement and top-up duties drain bounded due pages with code-owned limits:
settlement sends at most 8 rows concurrently and drains at most 8 pages per
duty, top-up sends at most 4 rows concurrently from 16-row pages and drains at
most 8 pages, and each duty has its own bounded share of the tick. A deadline
stops new sends and leaves ambiguous rows pending for idempotent retry; these
fixed bounds are not configuration and publish no throughput guarantee. An
unreachable endpoint never delays or fails a request; the durable local row is
the boundary of record and the network is a courier. The backlog survives a restart, and a failed record is visible on
`/admin/billing` with a manual retry that reuses the original id and body and
writes one audit row.

**Reconciling.** `eggpool settlements export` writes the records and their
delivery facts as JSON lines. `/admin/billing` shows the pending, delivered,
failed, and unbillable counts and the bounded reconciliation findings from a
derived diagnostic snapshot that the fenced background leader refreshes in
bounded pages; the page labels an unavailable, not-yet-computed, in-progress,
or stale summary explicitly and never shows an unknown count as zero. A
completed snapshot is fresh for five minutes; `/api/status` publishes
`billing.pending` and `billing.failed` only from a fresh complete snapshot with
no refresh active and otherwise reports `null`, keeping the object's keys
unchanged. The diagnostic snapshot never repairs a discrepancy or decides a
money outcome. `eggpool status` prints one secret-free billing line.
Reconciliation is one-way by design: EggPool can state what it sent and what
the receiver acknowledged, not what the receiver stored, and contract 1 offers
no query API that would pretend otherwise.

**What you own.** The endpoint, its credential, its storage, its idempotent
receiver, and every tax, invoice, refund, and proration duty. EggPool stores no
payment instrument and no cardholder datum, and neither the contract nor the
database has a field for one.

**Reverting.** Select a different profile and restart. Records already written
stay; nothing is deleted, no migration is reversed, and no request path changes.

## Allowance Accounting and the Payment Boundary

Ledger accounting is a different switch from settlement recording. Set
`[billing].allowance_accounting = true` and admission debits a plan allowance
and a prepaid balance instead of running free: a funded request proceeds, and a
request the two buckets cannot fund is refused with `402` and the code
`insufficient_balance` before any request row exists or any provider attempt is
consumed. Accounting is profile-independent - it is not tied to `public-paid` -
while the settlement record above stays `public-paid` only. Under a different
profile with accounting on, the ledger posts and no settlement row is written.

```toml
[billing]
allowance_accounting = true

[payments]
checkout_base_url = "https://billing.example.com/checkout"
signing_key_env = "EGGPOOL_PAYMENTS_SIGNING_KEY"
grant_token_env = "EGGPOOL_PAYMENTS_GRANT_TOKEN"
topup_url = "https://billing.example.com/topup"
default_amount_microdollars = 20000000
max_amount_microdollars = 50000000
auto_topup_threshold_microdollars = 5000000
```

`[payments]` is the operator payment boundary, and it is inert when absent.
EggPool stores no payment instrument, no cardholder datum, and no processor
credential, runs no processor SDK, and serves no card form: the browser leaves
for your checkout URL, and money becomes balance only when your service
confirms the credit on `POST /payments/credit`. A redirect is never evidence of
payment. [The payment boundary](payment-boundary.md) is the contract your
service implements; the summary is here. The [operator qualification
procedure](payment-boundary.md#operator-qualification-procedure) records the
sanitized evidence a live run collects.

| Key | Bound |
|---|---|
| `checkout_base_url` | Absolute URL. `https`, or `http` only for a loopback host. No query, no fragment, no userinfo. At most 2048 bytes. Requires a signing key. |
| `signing_key`, `signing_key_env` | Exactly one. The HMAC key for the signed checkout link and the top-up body, held as a configuration secret. |
| `grant_token`, `grant_token_env` | Exactly one. The bearer credential your service presents on the credit route, compared in constant time. Absent means the route is not mounted at all. |
| `topup_url` | Where an automatic top-up request is delivered. Same URL rules. Requires a signing key. |
| `default_amount_microdollars` | Integer microdollars, whole dollars only. The default a member is offered. |
| `max_amount_microdollars` | At least the default. Bounds a typed amount and rejects an inbound credit confirmation above it. |
| `auto_topup_threshold_microdollars` | Between zero and the ceiling. The prepaid level at or below which an account with consent on file raises one top-up request. |

Every leaf is restart-required, and a malformed value fails the configuration
rather than being clamped: a non-whole-dollar amount, a ceiling below the
default, a threshold above the ceiling, two secrets in one pair, or an `http`
URL to a non-loopback host is refused with a diagnostic naming the leaf and
never the value. `eggpool check-config` adds one `Accounting:` line and one
`Payments:` line that report which interfaces resolved - checkout, grants,
top-ups - and nothing else: no URL, no amount, no credential.

**Member surface.** The billing panel on `/my-account` shows both balances and
the period end, the overflow toggle, a plan purchase, a top-up, the auto top-up
setting, the consent state for on-behalf-of charges, and the last 20 postings.
The account is always the session's, never a form field, so a member cannot
address another account's ledger. The forms post to `/account/billing/*` and
are unmounted when accounting is off.

**Operator surface.** `/admin/billing` adds both balances per account, a
reconciliation view that reports drift and repairs nothing, the grant form, the
adjustment form, the payment-boundary summary, and the pending and failed
top-up rows. The page reads its summary, findings (capped at 16 with an
explicit truncation note), settlements (200), and balances (200) through
bounded reads instead of full-history scans, and labels unknown, in-progress,
or stale diagnostic state explicitly. `POST /admin/billing/grant` opens a plan period, bounded to
100,000 dollars of frozen quota; `POST /admin/billing/adjustment` posts one
audited credit or debit bounded to 10,000 dollars and refuses a debit that
would take a bucket below zero; `POST /admin/billing/topup/reenable` clears a
top-up failure and requires current consent.

**Automatic top-up.** A member with consent may ask for a top-up when the
prepaid bucket falls to the threshold. One threshold crossing raises one
request, delivered to `topup_url` under the same fixed retry policy as
settlement delivery and the same bounded concurrent multi-page drain (16-row
pages, at most 4 sends in flight, at most 8 pages within its duty share): capped
backoff from 30 seconds to 24 hours, at most 10 attempts, then failed. A terminal
failure or an exhausted retry budget disables auto top-up once for that account
instead of asking again. Delivery is not a credit: the credit arrives only when
your service confirms the payment.

**Reverting.** Set `allowance_accounting = false`, remove `[payments]`, and
restart. No balance is consulted, no `402` is reachable, the credit route
unmounts, and the billing panels render nothing new. Postings, plan periods,
consent rows, and top-up requests stay readable and are never deleted or
rewritten.

## Member rate tiers

Migration v77 adds three nullable ceilings to `policy_profiles`: `max_concurrent`
(1..=1000), `max_requests_per_minute` (1..=100000), and
`max_tokens_per_second` (1..=10000000). `NULL` means inherit; a stored zero is
invalid. No configuration key was added or removed.

The tier belongs to a member's authorization profile. A plan assignment inherits
the referenced profile's tier. If a member has no profile assignment,
`policy_state.default_member_profile_id` supplies the tier only; model
authorization is unchanged.

Effective concurrency is the smallest of the profile ceiling, any matching
`user_budget_rules.max_concurrent`, and the instance ceiling. Its active
reservation count is per member across models and windows. The requests-per-minute
profile ceiling caps the per-principal capacity of the existing process-local
`[admission_fairness]` bucket: when both it and
`requests_per_minute_per_principal` are configured, the smaller wins; a profile
ceiling can enable that bucket when the configuration value is absent, but never
widen a configured value. A configured global RPM limit is independent.
Requested tokens per second uses an additional process-local, per-member bucket
refilled per second and charged with the conservative worst-case token proof
already used by budget holds; a declared ceiling without that proof is refused.

All three ceiling refusals return HTTP 429. The minute and second buckets reset
on process restart; concurrency uses durable reservations. These are admission
decisions, not provider-capacity tiers: refusals do not mark a provider
unhealthy. There is no per-model downstream tier; upstream provider capacity is a
separate, process-owned concurrency layer (see "Concurrency caps and
overflow") and is not a rate ceiling.

### Operator-public member default rate tier

On `public-invited` and `public-paid`, a non-administrator member whose selected
source-specific rate tier is wholly empty receives code-owned ceilings of
`max_concurrent = 2`, `max_requests_per_minute = 30`, and
`max_tokens_per_second = 20000`. The default fills only a wholly empty tier.
If any ceiling is configured in the selected tier, that tier is used exactly as
configured; for example, a concurrency-only tier leaves request-rate and
token-rate ceilings unset. `local` instances and administrators are unchanged.

To replace the default, assign the member a profile with the intended rate
tier; set the designated default member profile to use it for future members. A
partial profile intentionally leaves its other dimensions unset. The default
creates no profile assignment, budget rule, or spend cap. The Profiles page
shows whether a designated default member profile and an instance budget rule
exist; these are readiness indicators, not startup prerequisites. User and
instance spend budgets remain separately configured on Users and visible on
Usage.

### Funding-source rate tiers and member spend order

On the dashboard's **Profiles** page, designate an existing profile as the
**Prepaid rate tier**. This designation selects ceilings only; it does not
change model authorization. If no prepaid tier is designated, the fallback is
the member's own profile, then the default member profile. With allowance
accounting enabled, plan-funded requests use the plan tier; prepaid-funded and
zero-hold/free requests use the prepaid tier. Without allowance accounting, the
existing assignment-based tier applies. No configuration leaf is added.

The selected tier is an additional ceiling: it never widens a matching
per-member rule or an instance ceiling; the tighter applicable limit still
refuses the request. A member can choose `plan_only` on the billing page. If the
plan allowance is exhausted, a request then returns `402 insufficient_balance`
even while the prepaid balance is positive. That is the selected spend order,
not a balance or provider failure.

A pre-body rate-bucket source prediction can disagree with the funding split
made at admission. A disagreement can mis-tier only that request's rate budget;
it does not change the funding split or concurrency decision. The Reliability
page shows a secret-free, process-local disagreement count (since process
start).

## Personal Use (Recommended for LAN/Raspberry Pi)

Runs under your current user with your existing config. Not intended
for public-facing deployments.

### 1. One-shot install

```bash
bash -o pipefail -c 'curl -fsSL https://raw.githubusercontent.com/eggstack/eggpool/main/scripts/install.sh | bash' && export PATH="$HOME/.local/bin:$PATH"
eggpool onboard
sudo env "PATH=$PATH" "HOME=$HOME" "$(command -v eggpool)" deploy systemd --install
```

`PATH` and `HOME` are passed explicitly because `sudo` resets both to root's
environment on distributions that set `always_set_home` in `sudoers` (Debian
and Ubuntu do by default). The personal unit runs as the invoking user, so it
must resolve that user's configuration, data directory, and home. Without
`HOME`, the unit is written with `User=` the invoking user but `HOME=` root's
home, and the service cannot read the configuration it was installed against.

The installer is binary-first for fresh native installations. It downloads
the executable for the detected target from GitHub raw, verifies its SHA-256,
runs a staged self-check, and installs it as `standalone-rust`. It does not
require Python, uv, pipx, pip, Cargo, or a source checkout. Direct installs with
`uv tool install eggpool`, `pipx install eggpool`, and `cargo install eggpool`
remain supported alternatives.

When the installer finds an existing EggPool on PATH, it preserves the
installation owner: native installs use `eggpool update`, legacy Python-era
installs use their owning manager, and source-checkout or ambiguous ownership
fails closed. Use `--force` only to repair a verified EggPool installation
with the same owner; unrelated files are not overwritten. A fresh install
seeds the default config from the example template only when no config exists,
then prints the resolved config path.

After install, `eggpool onboard` walks the operator through provider
connections, validates the configuration, prompts for an administrator
password on a new database, creates the initial local administrator, and starts
the server. It prints the administrator's personal API token once. That token is the inference
credential. The same run does not write a new `[server].api_key`. If the server
is already running, onboarding reports that without restarting it.
Browser sign-in is `/login` on the listen address. For unattended
bootstrap, pass `--password-stdin` and provide the password on stdin; the
password is never accepted in argv. Secret output is suppressed when stdout
is not a terminal unless `--show-secret` is explicitly passed. Existing databases keep their legacy
authentication behavior until an operator explicitly initializes local user
access.

Manage local identities from the machine that owns the data directory with
`eggpool users add USER --password-stdin`, `eggpool users show USER`,
`eggpool users disable USER`, `eggpool users enable USER`,
`eggpool users token USER`, `eggpool users revoke USER`, and
`eggpool users reset-password USER`. Member passwords are read from a hidden TTY prompt or stdin; passwords
are never accepted in argv. Add `--profile-id PROFILE` to assign the initial
model policy in the same transaction. `eggpool users defaults show|set PROFILE|clear`
manages the instance default used only when future members are created without
an explicit profile; `users add USER --no-profile` explicitly keeps a new
member unassigned. Existing assignments are never changed by setting or
clearing the default. No budget template is copied: user and instance budget
rules remain independently configured. Personal tokens are for inference,
model discovery, and the integration profile; they do not authorize dashboard
or admin pages, and they cannot add or remove a personal upstream account.
On a small team, an administrator grants personal-upstream self-service from
the users page. A granted member submits one bundled-provider key on My
account. The key is written to the operator environment file and is not stored
in the database. Denying the grant does not remove an account that is already
bound. Adding an account for someone else stays `eggpool users upstream add`. The configured server API key remains a legacy shared
inference credential only while the database is `legacy_unmigrated`. Do not
share it with new users; issue an individual token instead.

With `[dashboard].enabled = true`, an administrator can manage users, profiles,
budgets, tokens, and audit history in the embedded dashboard. New members
receive a temporary password and must change it at first login. Members can
manage their personal tokens and view only their own usage and accessible
models. The users page can use the instance default, select a specific profile,
or explicitly leave a member without a profile. A browser-issued token is shown
once in a no-store response; set it as
`EGGPOOL_API_KEY` in the environment that launches the desktop client.

The administrator-only `/admin/audit` page includes a **Security events** table
of recent authentication and authorization outcomes, aggregated by minute.
The local writer is bounded and non-blocking: if its queue is full, it drops an
event rather than delaying authentication. Rows are capped at 30 days and
10,000 records. The table may show an existing user's name resolved from its
internal ID, but stored event rows do not contain usernames, credentials,
tokens, raw IP addresses, prompts, headers, or request bodies. This is not a
complete access log, alerting system, or addition to `eggpool audit export`.

Remote browser login must use the operator's TLS proxy and trusted-proxy setup
below: LAN reachability alone does not encrypt passwords or cookies.

Budget rules are `estimated` by default. Promoting a rule to `hard` requires
proof the proxy can actually bound: hard token rules need clients to send an
explicit output cap, and hard USD rules need a conservative operator tariff on
every provider those users can reach, configured as
`[providers.<id>.budget] max_microdollars_per_million_tokens` (microdollars
per million tokens, covering the most expensive model on that provider;
omit for unknown price, `0` for verified free). Without a bound, hard-mode
requests are denied before upstream dispatch: hard mode is unavailable rather
than approximate. See [model limits](model-limits.md#local-user-budgets).

An optional instance-wide ceiling (`eggpool users global-budget set` or the
dashboard instance section) caps total consumption across all users and is
intersected with every per-user rule. It covers unattributed legacy-key
requests as well, survives user disable/delete, and needs no second database
or writer. See [model limits](model-limits.md#instance-budget-ceilings).

### Updating EggPool

```bash
eggpool update          # install the newest published release when newer
eggpool update 0.8.3    # exact current Rust release
eggpool update 0.7.4    # exact supported Python-era rollback
eggpool update v0.7.4   # equivalent spelling
eggpool update 0.8.3 --check
```

Exact updates are pinned and can intentionally downgrade. The command uses the
current installation owner, verifies the catalogued target and installed
version, then restarts a running service only after the self-check passes.
Ambiguous provenance and unsupported targets fail closed. Source checkouts use
the explicit developer workflow documented in [upgrading.md](upgrading.md);
they are not silently converted by the public updater.

The systemd step then takes over: `eggpool deploy systemd --install`
generates a unit tailored to your system (correct binary path,
absolute config path, `User=`/`Group=` set to the invoking user) and
writes it to `/etc/systemd/system/eggpool.service`.

### 2. Direct package-manager install (alternative)

```bash
uv tool install eggpool
# or
pipx install eggpool
eggpool onboard
```

Both commands install the platform Rust wheel and keep the package manager as
the update authority. For source/reference work, follow the separate
developer instructions in [upgrading.md](upgrading.md).

### 3. Raspberry Pi / microSD deployment

EggPool is designed to run on small single-board computers including
Raspberry Pi. The following guidance helps optimize for microSD storage
longevity.

#### Storage recommendations

- Use a **high-endurance microSD card** (64GB+ rated for continuous writes)
- Prefer a **USB SSD** for sustained multi-session workloads
- Avoid cheap microSD cards for production use: they wear out quickly
  under continuous write patterns

#### Low-wear metrics configuration

The default `low_wear` mode buffers lossy analytics and flushes every
120 seconds. Correctness-critical request, reservation, and attempt writes
remain immediate and durable:

```toml
[metrics]
write_mode = "low_wear"
flush_interval_s = 120
max_buffered_events = 250
timeseries_bucket_s = 300
trace_sample_rate = 0.05
aggregate_only = true
```

This configuration flushes analytics every 2 minutes, uses 5-minute time
buckets, aggregates lossy metrics, and leaves detailed spans disabled until
explicitly sampled.

**Trade-off**: Dashboard data will be less fresh and detailed traces
will be incomplete, but database write frequency is significantly
reduced.

#### Log management

Keep logs under logrotate to prevent unbounded growth:

```bash
eggpool deploy logrotate --install
```

#### Avoid frequent vacuuming

Do not run `eggpool db vacuum` frequently on flash media. SQLite's WAL
mode handles concurrent access well without manual vacuuming. Only
vacuum when you need to reclaim space after large data deletions.

#### Backups

Automatic backups are disabled by default. See the
[Backup and Restore guide](backup-restore.md) for setup and recovery. After
sudden power loss, buffered analytics may lose up to one `flush_interval_s`
window; correctness-critical request state is persisted immediately.

### 4. Cron fallback (no systemd)

For systems without systemd, install a personal crontab watchdog
instead of the systemd unit:

```bash
eggpool deploy cron --install
```

This writes a `@reboot` + `*/5 * * * *` block to the invoking user's
crontab (or `SUDO_USER`'s crontab under sudo). Each line calls
`eggpool ensure-running`, the stdlib-only fast-path CLI:

```
# BEGIN EggPool watchdog (managed by eggpool deploy cron)
@reboot /home/user/.local/bin/eggpool --config /home/user/.config/eggpool/config.toml ensure-running >> /home/user/.local/state/eggpool/cron.log 2>&1
*/5 * * * * /home/user/.local/bin/eggpool --config /home/user/.config/eggpool/config.toml ensure-running >> /home/user/.local/state/eggpool/cron.log 2>&1
# END EggPool watchdog
```

Absolute paths only: the watchdog does not depend on cron PATH or on
the operator's interactive shell environment. `ensure-running`
atomically checks-and-starts without ever spawning a duplicate
instance, and uses the stdlib-only fast-path CLI so the cron tick is
cheap enough to run every five minutes on Raspberry Pi-class hardware.

### 5. Manual run (debug foreground)

For development or quick trials:

```bash
eggpool serve                 # daemon mode (default); logs to ~/.local/state/eggpool/eggpool.log
eggpool serve --verbose       # foreground (native Rust logs to terminal)
```

`eggpool serve` runs in daemon mode by default. It validates the
config, refuses to start a second instance, then spawns a detached
child and returns promptly. See
[Daemon Mode](#daemon-mode) below for the full contract.

### 6. Verify

```bash
eggpool accounts status
eggpool croncheck
curl http://localhost:11300/v1/healthz
```

### 7. Other deploy commands

```bash
sudo env "PATH=$PATH" "$(command -v eggpool)" deploy logrotate --install

sudo env "PATH=$PATH" "HOME=$HOME" "$(command -v eggpool)" deploy all --install
```

`deploy logrotate --install` writes `/etc/logrotate.d/eggpool` and
runs `logrotate -d` to validate the syntax (it no longer tries to
restart a possibly-missing `logrotate.service`). `deploy all --install`
covers systemd + logrotate + the watchdog cron; backup-cron is
intentionally separate.

Without `--install`, each command prints the snippet and manual
instructions for you to copy-paste.

### 8. Configuration changes

```bash
# Live reload for supported changes (no restart needed)
$EDITOR ~/.config/eggpool/config.toml
eggpool rehash

# Disruptive changes (host, port, database path) require a restart
eggpool restart
```

`eggpool rehash` applies supported configuration changes without a
restart. The command validates the config locally, contacts the running
server's control socket, and the server atomically swaps the active
configuration generation when safe.

The closure pass enables provider/account/routing/model-override/model-router
families as `LIVE`, so editing ``[providers.<id>]``,
``[[providers.<id>.accounts]]``, ``[routing]``, ``[model_overrides.<id>]``,
``[model_capabilities.<id>]``, or ``[model_routers.<id>]`` applies without a
restart. Other
fields (server bind host/port, runtime construction, database path,
middleware, security headers and trusted-proxy attribution, metrics topology, backup paths,
transcoder storage topology) remain `RESTART_REQUIRED`. Use
`eggpool restart` for those. A mixed live + restart-required
change is rejected entirely (exit code `2`); no partial application.
The CLI is fail-closed and never implicitly restarts the service.

The optional `[admission_fairness]` short-window rates and principal-state
bound are live-reloadable. They take effect for requests using the newly
published generation; in-memory buckets are shared across generations and
clamped to the active policy, and the same bound sizes the generation's policy
snapshot cache and requested-token buckets. Restart clears the ephemeral
limiter state.
See [model limits](model-limits.md#short-window-admission-fairness) for the
rate bounds and client response contract.

Sticky model-router affinity remains process-local across these live swaps only
when the router's semantic fingerprint is unchanged. Policy edits naturally
make prior decisions unreachable; no persisted cache state or restart step is
required.

**Control socket**: The running server listens on a Unix-domain socket
at `~/.local/state/eggpool/eggpool.sock` with `0o600` permissions
(owner read/write only). The CLI connects to this socket to issue
reload commands.

```bash
sudo systemctl restart eggpool
```

### 9. Logs

```bash
sudo journalctl -u eggpool -f
```

---

## Configuration path resolution

Every CLI command resolves `--config` in this order:

1. `--config PATH`
2. `$EGGPOOL_CONFIG`
3. `$XDG_CONFIG_HOME/eggpool/config.toml`, or `~/.config/eggpool/config.toml` when `XDG_CONFIG_HOME` is unset, if that file exists
4. `./config.toml` as the checkout fallback

For the environment file:

1. `$EGGPOOL_ENV`
2. `<config-dir>/.env` next to the resolved config
3. `$XDG_CONFIG_HOME/eggpool/.env`, or `~/.config/eggpool/.env` when `XDG_CONFIG_HOME` is unset

After install, drop the `--config` flag by exporting
`$EGGPOOL_CONFIG` in your shell rc. The install script prints the
exact line to add.

---

## Filesystem layout (personal)

```
~/.config/eggpool/
├── config.toml          # Main configuration file
└── .env                 # Environment variables (API keys)

~/.local/share/eggpool/
├── usage.sqlite3        # SQLite database
├── usage.sqlite3-wal    # WAL journal
└── usage.sqlite3-shm    # Shared memory file

~/.local/state/eggpool/
├── eggpool.pid          # Supervisor PID file
├── eggpool.log          # Daemon log (serve default)
└── cron.log             # Watchdog cron output
```

The XDG defaults honor `$XDG_CONFIG_HOME`, `$XDG_DATA_HOME`, and
`$XDG_STATE_HOME`. The resolvers (`default_config_dir()`,
`default_data_dir()`, `default_state_dir()`, `default_config_path()`,
`default_env_path()`) are implemented in the Rust operations path under
`rust/src/operations/paths.rs` and `rust/src/operations/deploy.rs`.

---

## Filesystem layout (production)

```
/etc/eggpool/
├── config.toml          # Configuration
└── env                  # API keys

/var/lib/eggpool/
├── usage.sqlite3        # Database
├── usage.sqlite3-wal    # WAL journal
└── usage.sqlite3-shm    # Shared memory file

/opt/eggpool/
└── eggpool              # Optional standalone deployment asset
```

`eggpool deploy systemd --install --production` automates the full
production layout (dedicated system user, directory permissions,
hardened unit) and runs migrations as the `eggpool` user. Manual
production installation is documented below.

---

## Performance Profiles

EggPool ships with a lean SBC default and a fuller standard default. The
standard install uses one SQLite worker, low-wear analytics, a LAN bind
(`server.host = "0.0.0.0"`), a public read-only dashboard
(`dashboard.public = true`), and bounded local model-info materialization
(`[model_info].enabled = true`) enabled by default; no external model-info
fetcher runs. The SBC
profile disables optional model-info/diagnostics work to bound resource use on
Raspberry Pi class hardware, and deliberately stays on a loopback bind
(see `rust/config.sbc.example.toml`). All profiles use the supported
single-event-loop default (`threads = 1`).

`eggpool onboard` keeps any explicit operator bind address and never rewrites
it to loopback; newly initialized configs carry the canonical `0.0.0.0` LAN
bind. Before local identity initialization, the configured server API key
retains legacy behavior and the public read-only dashboard setting applies.
After the first local administrator is created, the shared key is no longer
accepted; personal tokens authenticate agent surfaces, while dashboard and
admin routes require a browser session regardless of `dashboard.public`.

The first successful `eggpool users add USER` moves an initialized instance
from `admin_initialized` to `managed` atomically with member creation, profile
assignment, and audit. `eggpool users enable-managed` records that transition
explicitly and requires an active local administrator. Both paths apply the
same database transition rules. After identity initialization, EggPool
rejects the configured legacy shared key and ignores `dashboard.public` for
privileged routes. Remove `[server].api_key`/`api_key_env` and set
`dashboard.public = false` as configuration hygiene; stale values do not
restore legacy access or block the identity cutover. Non-loopback listeners
can run without a shared key because protected routes require a personal token
or browser session.

Browser password login is allowed over loopback HTTP. For remote browser use,
terminate TLS at an operator-managed proxy and add the proxy's literal peer IP
to `[security].trusted_proxies`; EggPool accepts only a single
`X-Forwarded-Proto: https` from that peer. Browser sign-in and failed personal-
token throttling use one literal client IP in `X-Forwarded-For` from the
trusted peer; the proxy must replace this header, and missing, duplicate, or
chained values use the proxy peer as the throttle identity. The proxy must preserve the public
Host header and the firewall must prevent direct access around the proxy. The
optional `[security].allow_insecure_web_auth = true` switch is for isolated
development only and emits a startup warning.

The `GET /login` handler applies the same transport decision before rendering
the form. Remote direct HTTP receives a static help page with no username or
password controls and performs no database access. Solo headless operators can
forward the browser locally with `ssh -L 11300:127.0.0.1:11300 operator@host`
and open `http://127.0.0.1:11300/login`; remote teams should use the trusted
HTTPS proxy path above.

Optional background features that remain explicit: set `[backup].enabled = true`
for in-process archives or `[update_checker].enabled = true` for the periodic
PyPI status probe. Set `[model_info].enabled = false` to disable automatic
local model-info materialization and alias seeding (the SBC profile does
this by default; the provider catalog still follows `[models]`). Host DNS
behavior is provided by the operating system; EggPool does not add a
process-local resolver cache.

For a short deployment comparison, use the same host, config shape,
database state, and stabilization interval for each build. Capture
`eggpool runtime-status --json`, the startup `Operational profile` line, and
host process/socket counts. Compare at least three runs. Treat these as
descriptive observations rather than universal RSS or latency gates, and keep
EggPool-local `local_pre_upstream`/`dispatch_overhead` separate from upstream
connect, header, TTFT, and total response latency.

### Ordinary-server team sizing evidence

The M002 synthetic reference was measured on one ordinary Linux host with
durable SSD/NVMe storage, WAL/NORMAL, and one database worker. It records CPU,
RAM, filesystem, device class/model, virtualization/container status, process
RSS, request throughput and percentiles, I/O pressure, and durable reservation
settlement. Named account rows (1/5/10/25/49) are measured separately from
simultaneous inference requests (1/2/4/8/16); neither count is a service
guarantee. The synthetic upstream cycles a fixed 0/10/50 ms service-time
distribution to show how provider latency affects observed response time.

On the measured Intel i9-9900K host (16 logical CPUs, 15.5 GiB RAM, Samsung
980 NVMe), the median of three 1,000-request runs ranged from 36 to 43
requests/s at concurrency 1, about 194 requests/s at concurrency 4, and
335–341 requests/s at concurrency 8–16. At concurrency 16, median p95/p99
were 88/106 ms; maximum observed latency across the three runs was 1.119 s.
Peak process RSS across cells was 25–46 MiB. These values describe this
loopback synthetic workload; upstream latency, request shape, system load,
provider limits, and team policy change the result. No universal throughput,
concurrency, or latency SLA follows from one host and synthetic workload.

The driver writes the manifest, raw runs, and generated summary under
`artifacts/qualification/on-prem-concurrency-performance/ordinary-server/`.
Use the result only for relative sizing; qualify the actual provider mix,
model payloads, login rate, and policy/budget profile before deployment. The
Pi microSD envelope remains a separate solo-device reference in
[`raspberry-pi.md`](raspberry-pi.md). See the
[M002 closure record](../plans/closure/on-prem-concurrency-performance/002-status.md)
for its evidence, scope and interpretation limits.

To repeat the frozen corpus from a release binary, run
`uv run python scripts/qualification_ordinary_server.py --binary <release-binary>`.
The driver writes its manifest before collection, creates a fresh qualification
root for each run, requires three repetitions per condition, validates p99
sample counts and settlement, derives `summary.json` from the raw Q008
reports, and runs deterministic Q009 provider-fault, hard-budget, user-disable,
and abrupt-restart phases against the same binary. The summary requires the
matching `lifecycle.json` artifact. It refuses non-Linux hosts and
non-durable or rotational qualification storage, and stops before load when
initial full I/O pressure exceeds 25% over
the 10-second window. Qualification does not send requests to a real provider
or charge a provider account.

### Lean (default)

Recommended for Raspberry Pi and low-power devices. Optimized for
dashboard responsiveness under request load.

```toml
[server]
threads = 1

[database]
wal = true
synchronous = "NORMAL"

[metrics]
write_mode = "low_wear"
flush_interval_s = 120

[routing.trace]
mode = "off"
sample_rate = 0.0
include_score_components = false
```

### Minimum-footprint

For extremely constrained devices or in-memory test databases.

```toml
[server]
threads = 1

[routing.trace]
mode = "off"
sample_rate = 0.0
include_score_components = false
```

### Full-diagnostics

For development or high-power hosts where detailed routing traces are useful.
EggPool does not implement an HTTP access log; use an external log pipeline if
request access logging is required.

```toml
[server]

[routing.trace]
mode = "all"
include_score_components = true
```

### Low-power routing trace defaults

The `[routing.trace]` section controls per-request routing decision
persistence. Full traces write a `routing_decisions` row for every
attempt, which increases SQLite write volume on low-power hardware.

The lean default disables routing-decision persistence:

```toml
[routing.trace]
mode = "off"
sample_rate = 0.0
include_score_components = false
```

| Mode | Behavior |
|------|----------|
| `"off"` | No routing decision rows are written. Lowest write pressure. |
| `"sampled"` | Rows are written for a fraction of requests (controlled by `sample_rate`). A `sample_rate` of 0.05 writes roughly 1 in 20 traces. |
| `"all"` | Rows are written for every request. Use for diagnostics or debugging only. |

`include_score_components` adds per-account score breakdown JSON to
each trace row. Keep it `false` on low-power installs to reduce row
size.

To temporarily enable traces for diagnostics, set `mode = "sampled"` or
`"all"` and restart. Revert to `"off"` when done.

### Symptoms and Knobs

| Symptom | Likely cause | Knob to adjust |
|---|---|---|
| Dashboard loads slowly under request load | DB lock contention on the single SQLite owner | Reduce request-path write pressure; the console's "Stats DB" card reports the single owner |
| Dashboard still slow | Insufficient concurrency | Check dashboard telemetry; ensure connection pool and maintenance budgets are adequate for your workload |
| High write volume / microSD wear | Routing trace writes | Set `routing.trace.mode = "off"` |
| Background tasks cluster at minute boundaries | Task scheduling | Default is staggered (internal `TaskSpec::initial_delay_s` classes, not an operator config key) |
| Stale dashboard data | Cache TTL | Wait 30s or check dashboard cache settings |

---

## Production Deployment

For public-facing or multi-user deployments. Uses a dedicated
`eggpool` system user with proper file permissions and a hardened
systemd unit.

**Not recommended for personal LAN use**: the personal-use path
above is simpler and sufficient for single-user setups.

### Automated production install

```bash
sudo env "PATH=$PATH" "$(command -v eggpool)" deploy systemd --install --production
```

This runs the full manual sequence below (system user, directory
permissions, config seeding, migrations, hardened unit) in one
command. Use `--install --production` together; `--production` alone
just prints the snippets.

### Manual production install

For operators who prefer to wire each step by hand:

```bash
# 1. Create system user
sudo useradd -r -s /usr/sbin/nologin -d /var/lib/eggpool eggpool
sudo mkdir -p /var/lib/eggpool /var/log/eggpool /etc/eggpool
sudo chown eggpool:eggpool /var/lib/eggpool /var/log/eggpool
sudo chown root:eggpool /etc/eggpool
sudo chmod 750 /var/lib/eggpool /var/log/eggpool
sudo chmod 755 /etc/eggpool

# 2. Install the native wheel through the system-owned pipx authority
# (pin the version you qualified; see docs/rust-release-deployment.md)
sudo env PIPX_HOME=/var/lib/eggpool/pipx PIPX_BIN_DIR=/usr/local/bin \
  pipx install --force 'eggpool==0.8.3'

# 3. Configure
sudo /usr/local/bin/eggpool init-config /etc/eggpool/config.toml
sudo touch /etc/eggpool/env
sudo chown root:eggpool /etc/eggpool/config.toml /etc/eggpool/env
sudo chmod 640 /etc/eggpool/config.toml /etc/eggpool/env

sudo nano /etc/eggpool/config.toml
sudo nano /etc/eggpool/env

# Minimal config:
#
# [server]
# host = "0.0.0.0"         # canonical LAN bind (set "127.0.0.1" for loopback-only)
# port = 11300             # legacy installs need a key; managed installs use per-user credentials
#
# [database]
# path = "/var/lib/eggpool/usage.sqlite3"

# 4. Validate and start
sudo -u eggpool env PIPX_HOME=/var/lib/eggpool/pipx \
  PIPX_BIN_DIR=/usr/local/bin /usr/local/bin/eggpool \
  --config /etc/eggpool/config.toml check-config
sudo -u eggpool env PIPX_HOME=/var/lib/eggpool/pipx \
  PIPX_BIN_DIR=/usr/local/bin /usr/local/bin/eggpool \
  --config /etc/eggpool/config.toml migrate

# 5. Install the hardened systemd unit
sudo env PIPX_HOME=/var/lib/eggpool/pipx PIPX_BIN_DIR=/usr/local/bin \
  /usr/local/bin/eggpool --config /etc/eggpool/config.toml \
  deploy systemd --install --production
sudo systemctl status eggpool

# 6. Logrotate (no longer requires systemctl restart logrotate)
sudo env "PATH=$PATH" "$(command -v eggpool)" deploy logrotate --install

# 7. Automated backup (production /etc/cron.d/eggpool-backup)
sudo env "PATH=$PATH" "$(command -v eggpool)" deploy backup-cron --install --production
```

### Systemd unit features

The production unit runs with an empty capability/ambient-capability set,
`UMask=0077`, `NoNewPrivileges`, `ProtectSystem=strict`, `ProtectHome`,
`PrivateTmp`, `PrivateDevices`, `ProtectClock`, `ProtectHostname`,
`ProtectProc=invisible`, `ProcSubset=pid`, `ProtectKernelLogs`,
kernel-tunable/module/control-group protection, `RemoveIPC`, and restrictions
on namespaces, realtime scheduling, SUID/SGID, and personality. The syscall
policy uses systemd's `@system-service` allowlist and returns `EPERM` for
blocked calls. `SystemCallFilter` has one mode (allow-list or deny-list); do
not append `~@...` deny-list groups to an allow-list. The empty capability set
and `NoNewPrivileges=yes` remain the privilege boundary. `ReadWritePaths` is
limited to EggPool data, backup, and log directories.

The deployed unit and `render_production_systemd` are checked by the
`operations_o009` directive-drift test. The renderer intentionally includes
`/var/backups/eggpool` for its production backup-cron layout; the checked-in
service unit retains its narrower writable-path set. Their `ExecStart` lines
also intentionally differ by the renderer's `--verbose` flag. A disposable
supported Linux/systemd host is still required to qualify service startup after
sandbox changes; this repository's macOS development checks cannot establish
that operational evidence.

- `User=eggpool`, `Group=eggpool`: never runs as root
- No `ExecReload`: config changes require `systemctl restart` (run `eggpool check-config` or `eggpool rehash` first for fast validation)
- `Restart=on-failure` with `RestartSec=5` and a 300s burst cap

---

## Container deployment (OCI images)

EggPool publishes a minimal OCI image for the same native executable on Linux
x86_64 (`linux/amd64`) and Linux aarch64 (`linux/arm64`). The release workflow
packages the exact qualified raw release executables after verifying their
SHA-256 digests against the aggregate manifest; the image contains no Python
runtime and no container job compiles or rebuilds the proxy. Images are
published only under the exact version tag
`ghcr.io/eggstack/eggpool:<version>` (one multi-architecture index, with
`<version>-linux-amd64` and `<version>-linux-arm64` architecture tags). No
moving `latest`, minor, or major tag is published.

The image is built on a digest-pinned distroless Debian 12 base, runs as the
fixed non-root user `65532:65532`, and contains no shell, package manager,
configuration, database, credential, or secret. Its entrypoint is
`/usr/local/bin/eggpool` and its default command is `serve --verbose`, so the
server runs in the foreground as PID 1. Runtime paths are fixed under
`/var/lib/eggpool`: `/var/lib/eggpool` is the working directory and writable
data volume, and `EGGPOOL_CONFIG` defaults to `/etc/eggpool/config.toml`.

### Container configuration and data

Provide the configuration file read-only at `/etc/eggpool/config.toml` and a
persistent writable data volume at `/var/lib/eggpool`. Write the configuration
on the host (for example with `eggpool init-config /etc/eggpool/config.toml`
from an unpacked release or a temporary writable mount) before first start.
Keep credentials in the mounted environment/`.env` mechanism or an
operator-managed secret mount; never bake them into the image or repository.
Validate the mounted configuration, then create the first administrator with
the same exact image:

```bash
EGGPOOL_IMAGE=ghcr.io/eggstack/eggpool:<version> docker compose run --rm \
  eggpool --config /etc/eggpool/config.toml check-config
EGGPOOL_IMAGE=ghcr.io/eggstack/eggpool:<version> docker compose run --rm \
  eggpool --config /etc/eggpool/config.toml users bootstrap admin --password-stdin
```

The foreground server still reads that same configuration path. Missing or
unreadable configuration and an unwritable data directory fail closed at
startup. Because the configuration mount is read-only, in-container
configuration mutation and `rehash`-style writes are unavailable: edit the
mounted file on the host and recreate or restart the container, matching the
existing restart-required reload rules. There is no signal-based reload shim.

The reference Compose file at `deploy/compose.yaml` runs one service with a
read-only root filesystem, `cap_drop: ALL`, `no-new-privileges`, an empty
`/tmp` tmpfs, the read-only `/etc/eggpool` bind, the named `eggpool-data`
volume at `/var/lib/eggpool`, and `127.0.0.1:11300` published to the host.
Set `EGGPOOL_IMAGE` to the exact version tag or immutable digest. The file has
no healthcheck because the image carries no shell or HTTP client, and it does
not bundle a database, TLS terminator, or reverse proxy.

### Container probes, shutdown, and operator boundaries

Probe the published listener externally:

- `GET /v1/healthz` for liveness;
- `GET /v1/readyz` for readiness.

SIGTERM starts the existing graceful shutdown path. SIGKILL or an unclean stop
may lose in-flight work but does not add a second persistence or recovery
contract; restart the container with the same `eggpool-data` volume to keep the
existing SQLite WAL/startup-recovery behavior.

TLS termination, reverse proxy configuration, PostgreSQL or another external
database, multi-instance coordination, backups, and secret replication remain
operator-owned. Publish the proxy port on loopback and terminate TLS in the
operator's reverse proxy, or attach the container to a private network, as with
a systemd deployment. Configure PostgreSQL or multi-instance coordination
through the same mounted configuration and environment described in the
PostgreSQL section; the container adds no SQLite-to-PostgreSQL migration, no
database service, and no capacity envelope.

Use an exact version tag or digest for upgrades and rollbacks; see
[Upgrading](upgrading.md#container-images). The image digest is a byte-integrity
reference, not a signature or trusted-provenance claim; `security-hardening`
M006 remains the separate signing authority.

---

## Daemon Mode

`eggpool serve` runs in daemon mode by default. It is a one-shot detach
helper for personal / SBC deployments. It validates the configuration,
refuses to start a second instance, spawns a detached child running the
normal foreground `serve` command, and returns promptly with a short
success message pointing at the log file.

The parent only validates the config and refuses to start a second
instance. The detached child runs the native Rust foreground process. No
daemon flag is forwarded to the child; detachment is purely a parent-side
concern. The child owns its own PID file lifecycle through the process
primitives in `rust/src/operations/process.rs`, with path resolution owned by
`rust/src/operations/paths.rs`.

### Detach mechanics

- The native lifecycle service starts a new process group so the child survives shell exit and signals to the parent CLI do not propagate
- stdin is detached from the calling terminal
- `stdout`/`stderr` redirected to a log file (or `/dev/null` when `--quiet` is set without `--log-file`)
- Default log file: `~/.local/state/eggpool/eggpool.log` (resolved by the native runtime); override with `--log-file PATH` or `$EGGPOOL_LOG_FILE`. A log file beats `/dev/null` by default because a silent background failure is hard to diagnose
- The detached child handle is intentionally not awaited by the CLI parent; the parent returns as soon as the child has been spawned

### PID file resolution

PID file path resolution lives in `rust/src/operations/paths.rs` and is the single source of truth shared by the CLI, systemd, and the cron watchdog. Precedence:

1. `$EGGPOOL_PID_FILE` (if set)
2. `$XDG_RUNTIME_DIR/eggpool.pid` (if `XDG_RUNTIME_DIR` is set)
3. `~/.local/state/eggpool/eggpool.pid` (state dir auto-created)
4. `/tmp/eggpool-<UID>.pid` (UID-scoped fallback)

The native runtime owns the PID-file path; there is no retired application
module or compatibility constant to import.

### Root-user guard

`eggpool serve` refuses to run when the effective UID is 0 unless
`--as-root` is passed. This prevents accidentally starting a
personal deployment as root; the explicit flag exists for
intentional system-wide installs. systemd production deployments
should run foreground `serve --verbose` under the systemd unit (with `User=`
set) and must not use daemon mode.

### Process model

`eggpool serve` runs as the native Rust process. It has one process identity
under the canonical name `eggpool`; there is no Python worker or framework
runtime hidden behind the package command.

The native process owns the PID file through the process primitives in
`rust/src/operations/process.rs`. `eggpool serve`
refuses to start a second instance: it checks the PID file and, if
no live PID is recorded, probes `GET /v1/healthz` over `127.0.0.1`
(the bind address `0.0.0.0` / `::` is rewritten to a loopback
address for the probe). Either a live PID or a 200 from the probe
causes the new `serve` to exit non-zero so a stale PID file is
never silently overwritten.

`[server].threads` is retained for configuration compatibility and runtime
diagnostics. EggPool uses Tokio's `current_thread` runtime, so this value does
not select an I/O worker pool; keep the compatibility default on constrained
systems:

```toml
[server]
threads = 1
```

`eggpool restart` delegates to the lifecycle service in
`rust/src/operations/lifecycle.rs`, which proves the recorded process identity,
signals it through `rust/src/operations/process.rs`, waits for a safe stop, and
starts the native executable. The CLI adapter retains only command parsing,
presentation, and exit-code mapping.

---

## Watchdog cron

```bash
eggpool deploy cron --install                # default 5-minute interval
eggpool deploy cron --install --interval 10  # 10-minute poll cadence
eggpool deploy cron --uninstall              # strip the BEGIN/END-marked block
```

The generated block uses absolute binary, config, and log paths:

```
# BEGIN EggPool watchdog (managed by eggpool deploy cron)
@reboot <binary> --config <config> ensure-running >> <log> 2>&1
*/N * * * * <binary> --config <config> ensure-running >> <log> 2>&1
# END EggPool watchdog
```

`ensure-running` is the stdlib-only fast-path CLI: it does not
import the heavy application graph on every cron tick, so a
5-minute cadence is cheap on Raspberry Pi-class hardware. The block
is bracketed by `# BEGIN EggPool watchdog` / `# END EggPool watchdog`
markers so uninstall only strips the eggpool-owned lines and leaves
unrelated cron entries untouched.

---

## Runtime diagnostics

```bash
eggpool status                         # concise proxy/provider health (one row per provider)
eggpool status --json                  # versioned structured snapshot (schema_version 1)
eggpool runtime-status                 # detailed process/runtime diagnostics
eggpool runtime-status --json          # machine-readable JSON
```

`eggpool status` reads the sanitized snapshot over the same-user private local
control socket and
prints a compact operator summary: one header line for proxy health, exactly
one row per configured provider (`ready`/`degraded`/`unavailable`/`disabled`/`unknown`
with a bounded reason code), and one runtime footer line. It aggregates
active-generation account identity, live routing health, and cached catalog
probe evidence without making outbound provider requests or consuming quota.
Exit codes are `0` when the proxy is reachable and ready (including degraded
with a viable route), `1` when reachable but unready, and `3` when the server
is unreachable, locally configured providers are still listed as
`unknown`/`disabled` from static config. `eggpool status --json` prints the
typed server snapshot (deterministic provider ordering, numeric durations in
named units, no credentials or raw upstream error text).

`eggpool runtime-status` reads the detailed projection over that local control
socket and
prints a one-page overview of the running process. It is intended for operators debugging
systemd, cron, or daemon deployments.

The control runtime directory is private and its Unix socket is mode `0600`.
This grants readback only to the operating-system account that owns the daemon
and socket; it does not change HTTP authorization. `/api/status` and
`/api/stats/runtime` remain browser-session protected after identity bootstrap,
and personal API tokens cannot access them. Missing or stale sockets are
reported as unavailable; malformed or oversized responses fail closed.

When the server is not running the command exits non-zero with a clear
message.  It does not start the server.

The output covers:

- **Server**: PID, uptime, configured server threads, Rust version.
- **Processes**: observed EggPool process count vs expected; a warning
  is printed when the observed count exceeds expected by more than one.
- **Memory**: RSS, VMS, open FD count, thread count.
- **Background tasks**: per-task running/done/cancelled state,
  iteration count, restart count, last error class and timestamp.
  Cadence diagnostics include `configured_interval_s`,
  `observed_last_interval_s`, `last_tick_drift_s`, and
  `initial_delay_consumed` so operators can spot scheduler drift or
  stuck tasks directly from the snapshot.
- **Database**: path, WAL mode, file/WAL/SHM sizes, contention
  counters (cumulative lock wait, max lock wait, write/read ops).
- **Routing**: active requests, pending count, active reservations,
  reserved microdollars, health states, active backoff rows.
- **Terminal finalization**: the bounded `finalization_supervisor` snapshot
  reports active and retry-pending jobs, bounded failures/history, saturation
  counters, and configured capacity/retry-age limits. `null` means the server
  has no active production generation supervisor (for example during partial
  startup).
- **PostgreSQL pool**: the bounded `database_pool` snapshot reports capacity,
  in-use and idle connections, acquire count, and wait count/total/maximum
  milliseconds. `null` means the backend is SQLite or the build has no
  `postgres` feature; the counters are process-local observations and never
  influence pool acquisition or admission.
- **Generation retirement ownership**: `runtime_manager.finalization_ownership`
  reports the active generation, retiring-generation count, total terminal
  references, oldest retiring age, and bounded blocked/failure facts. A live
  retiring generation is never closed while terminal references remain; an
  unresolved deadline invokes the worker fatal handler so startup repair can
  establish the next authoritative boundary. Process shutdown may abandon
  references because startup crash repair follows process death.

For a focused view of active upstream-derived suppression, use
`eggpool accounts status` (per-account routing eligibility) or the
`health`/`backoff` sections of `runtime-status --json`. There is no
`/api/backoffs` HTTP endpoint. Only upstream-observed failures such as
429, 402, auth failures, model unavailability, and bounded transient
errors create suppression rows; local quota estimates never appear there.

All probes are best-effort; failed probes return `null` rather than
causing the command to fail. Probe diagnostics are exposed in the JSON
payload as `probe_errors`, capped at 16 entries with each message
truncated, so repeated host or permissions failures cannot produce an
unbounded response.

At startup, the native server logs a warning when `server.threads` differs
from `1`; the value is retained for compatibility and does not change Tokio's
single-thread runtime. Use `runtime-status --json` and the health/status
endpoints to inspect the effective runtime and background-task state.

### Checking from cron

The watchdog cron uses `eggpool ensure-running`, which is a separate
fast-path command. Do not use `eggpool runtime-status` in cron
entries: it opens an authenticated local TCP connection and parses a
full runtime snapshot per invocation, so it is not designed for
high-frequency polling.

Use backup cron separately from the watchdog cron.

---

## Cleanup

```bash
eggpool uninstall --yes                       # binary, config, data, PATH
eggpool uninstall --yes --deploy-artifacts    # also systemd, logrotate, cron
```

`eggpool uninstall` stops the server, removes the resolved executable and
selected configuration, data, and state paths, and scrubs EggPool entries from
the user's shell rc files. It does not call `uv` or `pipx`, and it does not
elevate privileges. For a package-manager-owned install, remove the package
with its owning manager as well. Run the command with permission to remove each
selected path.

Pass `--deploy-artifacts` to remove the known systemd, logrotate, and cron
artifacts created by `eggpool deploy`. The command does not invoke `sudo`; run
it with the required permissions. Without this flag, deployment artifacts are
left in place.

The personal backup directory `~/backups/eggpool/` is outside the default data
path and is left in place. Production backups under `/var/lib/eggpool/backups`
are removed with the data directory unless `--keep-data` is set.

---

## Troubleshooting

### Service fails to start

```bash
sudo journalctl -u eggpool --since "5 minutes ago"
# or for personal use:
sudo journalctl -u eggpool -n 50 --no-pager
```

### Database locked errors

1. Ensure only one instance: `pgrep -f eggpool`
2. Confirm WAL mode in config
3. Increase `busy_timeout_ms` (try `10000` on Pi)

### Cannot connect from LAN

1. Verify that the explicit config selected `server.host = "0.0.0.0"` (or
   another non-loopback address). Legacy installs need `[server].api_key` or
   `[server].api_key_env`; managed installs authenticate with personal tokens
   and browser sessions.
2. Check firewall: `ss -tlnp | grep 11300`
3. See `docs/firewall.md`

The copyable SBC profile stays on loopback by default. A non-loopback legacy
install requires the shared server key. After identity initialization, a
keyless listener is allowed, but protected routes still require personal
credentials or a browser session; unauthenticated loopback behavior is limited
to the explicit legacy state.

### Headless server + desktop workgroup

For one EggPool host (SBC or server) serving Codex/OpenCode desktops,
advertise a single desktop-reachable URL once, then export profiles:

```toml
[integrations]
advertise_base_url = "http://<lan-ip>:11300/v1"
```

```bash
eggpool configremote codex
eggpool configremote opencode --shell powershell
```

Paste each desktop's bootstrap block on that desktop: it verifies SHA-256
before executing anything and needs no checkout or toolchain there. The
Windows helper covers Windows desktops only and does not change the
supported proxy targets. See
[Desktop Bootstrap](agent-configuration.md#desktop-bootstrap) and
[Raspberry Pi](raspberry-pi.md#headless-pi--desktop-clients).

### Leaked request detection

If the proxy starts returning 503s after running successfully for
several minutes, check for leaked pending requests:

```bash
sqlite3 ~/.local/share/eggpool/usage.sqlite3 "SELECT COUNT(*) FROM requests WHERE status = 'pending';"
sqlite3 ~/.local/share/eggpool/usage.sqlite3 "SELECT COUNT(*) FROM reservations WHERE status = 'active';"
```

Non-zero counts that grow over time indicate finalization failures.
Normal runtime does not reclaim requests by age. The retained terminal owner
must converge the request, reservation, usage, and health obligations. If
these counts grow, inspect finalization diagnostics and logs. Startup crash
reconciliation repairs durable work left by a process that exited.

You can also use `eggpool runtime-status` to see the pending count and
oldest pending request age without querying SQLite directly.

### Unexpected process count

`eggpool runtime-status` reports `eggpool_process_count` and
`expected_worker_process_count`.  On a standard deployment the expected
count is 1.

If the observed count exceeds expected:

1. Check for leftover processes from a previous crash:
   `pgrep -af eggpool`
2. Kill orphaned processes manually if confirmed stale.
3. Ensure only one `eggpool serve` or systemd unit is active.

### High RSS memory

Memory usage is visible in `eggpool runtime-status` under the Memory
section.  On Linux the snapshot reads current RSS from
`/proc/self/stat`; on macOS it falls back to `ru_maxrss` (a
high-water mark).

The following in-memory growth axes are bounded by design:

- `QuotaEstimator` EWMA maps are LRU-capped at `EWMA_HARD_CAP = 4096`
  and `GLOBAL_EWMA_HARD_CAP = 1024` entries respectively (hardcoded, not
  configurable).
- `ModelCatalogCache` keys `models`, `provider_models`, and account-support
  maps by provider/model identity; all are bounded by the advertised
  provider set, not by request volume.
- `HealthManager.AccountHealth.disabled_models` entries are pruned during
  account synchronization and successful catalog-refresh reconciliation
  against the currently advertised model set.

If RSS still grows continuously after the above:

1. Check for leaked pending requests (see above).
2. Verify WAL checkpointing is working: `PRAGMA wal_checkpoint(PASSIVE)`.
3. Consider restarting the process to reclaim memory: the database
   file itself does not grow from in-memory leaks.

### WAL file growth

The WAL (`-wal`) and SHM (`-shm`) file sizes are reported by
`eggpool runtime-status` under the Database section.

A WAL file that grows without bound indicates checkpoints are not
keeping up:

1. Ensure `PRAGMA journal_mode = WAL` is active (shown in runtime
   status under `wal_mode_live`).
2. Check that `busy_timeout_ms` is sufficient (default 5000ms; raise
   to 10000ms on Raspberry Pi).
3. Run `PRAGMA wal_checkpoint(TRUNCATE)` manually to reclaim space.
4. If WAL growth is persistent, confirm WAL mode is still active
   (`wal_mode_live` in `eggpool runtime-status`); `server.threads` does not
   control SQLite contention, and the runtime keeps one read/write connection
   behind one serialized gate.

### Upstream read timeout

`upstream.read_timeout_s` is an HTTP client idle/operation bound. It is not a
maximum stream lifetime and is never used by an active-process stale sweep.
Long healthy streams retain their request and runtime ownership until their
explicit terminal owner completes.

### Startup crash recovery

A process restart is a definitive boundary: any request that was still
`pending` in the previous process is repaired by startup crash reconciliation,
and its active reservations, active user/instance budget holds, and active
billing reservation splits are released, regardless of how recently it was
created. Split release posts no ledger entry and moves no cached balance, and a
leftover active split on an already-interrupted request is released on a later
bounded pass. Check the startup log for the crash-recovery summary after a
crash or forced restart; the runtime diagnostics `startup_recovery` object
reports the scalar `billing_splits_released` count.

The shipped systemd unit uses `Restart=on-failure`, so a worker that exits
after an indeterminate SQLite state is restarted automatically. The restart
boundary is intentional: the new worker must pass migrations, integrity
checks, and crash reconciliation before it accepts traffic. When
`[readiness_probe].enabled = true`, it must also complete a fresh writable
probe before readiness is reopened.

---

## Deploy commands reference

| Command | Description |
|---------|-------------|
| `eggpool deploy systemd` | Print the personal + production systemd units |
| `eggpool deploy systemd --install` | Install the personal unit (runs as the invoking user); refuses direct-root without `--as-root` |
| `eggpool deploy systemd --install --production` | Install the hardened production layout (dedicated user, `/etc/eggpool`, `/var/lib/eggpool`) |
| `eggpool deploy logrotate` | Print the logrotate config |
| `eggpool deploy logrotate --install` | Install `/etc/logrotate.d/eggpool` and validate via `logrotate -d` |
| `eggpool deploy cron` | Print the **watchdog** cron fragment (not the backup) |
| `eggpool deploy cron --install` | Install `@reboot` + `*/N * * * *` `ensure-running` block into the invoking user's crontab. `--interval N` (1-59, default 5) |
| `eggpool deploy cron --uninstall` | Strip the `# BEGIN EggPool watchdog` block from the invoking user's crontab |
| `eggpool deploy backup-cron` | Print the daily backup cron entry + script |
| `eggpool deploy backup-cron --install` | Install personal backup (user cron + `~/backups/eggpool/`) |
| `eggpool deploy backup-cron --install --production` | Install production backup (`/etc/cron.d/eggpool-backup` + `/var/backups/eggpool`) |
| `eggpool deploy all` | Print systemd + logrotate + watchdog cron snippets |
| `eggpool deploy all --install` | Install systemd + logrotate + watchdog cron (backup-cron is separate) |
| `eggpool status` | Concise proxy/provider health, one row per provider (exit 0 ready/degraded, 1 unready, 3 unreachable) |
| `eggpool status --json` | Versioned structured status snapshot for scripting/monitoring |
| `eggpool runtime-status` | Detailed process/runtime diagnostics from the running server |
| `eggpool runtime-status --json` | Print machine-readable JSON for scripting/monitoring |
| `eggpool backup` | Create a timestamped `.zip` backup archive (default `~/backups/eggpool/`) |
| `eggpool recover [path]` | Restore from a backup archive (interactive menu if no path) |
| `eggpool uninstall` | Remove the resolved executable, selected config/data, and shell-rc entries; requires permission for each path |
| `eggpool uninstall --deploy-artifacts` | Also remove systemd unit, logrotate config, watchdog + backup cron blocks, backup script |
| `eggpool croncheck` | Check if server is running (exit 0/1): fast-path, no heavy imports |
| `eggpool ensure-running` | Atomically check-and-start the server; no-op when already alive: fast-path, no heavy imports |
# Local gateway profile

For a gateway in front of local models, copy
`rust/config.local.example.toml` and run `eggpool check-config --local`.
The check fails while an external model-info source, pricing catalog, or
the update checker is enabled, and it names the key. It does not block a
provider you configured and it does not rewrite the file. Restart if a
restart-required key changed.

# Tool execution

EggPool does not execute tools and does not connect to Eggsearch. Leave
`[tools]` omitted or all-false. A true `enabled`, `gateway_enabled`, or
`hosted_execution_enabled` switch fails startup. Clients execute tool
calls themselves. See [Tool execution](tool-gateway.md).

An administrator can export content-free gateway facts with
`eggpool audit export` or `GET /api/admin/audit/export`. The export is
identifiers, actions, model ids, protocol, status, token counts,
latency, a stored reason code, and timestamps. It is not a transcript.
# Embedding deployment

Embeddings are disabled by default. To enable them, configure a reachable
OpenAI-compatible text embedding endpoint on a provider using a fixed
`embeddings_path` and exact `embedding_models` allowlist. The model must also
be present in the ordinary model catalog. The operator owns model installation,
availability, and qualification; EggPool does not download weights or store
input text/vectors. Missing or ineligible embedding providers do not affect
normal inference. See [provider configuration](providers.md) and the
[API reference](api-reference.md) for the finite contract and limits.
EggPool does not store documents or vectors. A downstream application that
wants embeddings calls `POST /v1/embeddings` and keeps ingest, indexes, and
access checks itself. See [Retrieval](retrieval-interoperability.md).
