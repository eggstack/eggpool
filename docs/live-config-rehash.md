# Live Configuration Rehash

## Overview

`eggpool rehash` applies supported configuration changes to a running
EggPool server without a restart. The command validates the config
locally, contacts the running server's control socket, and the server
atomically swaps the active configuration generation when safe.

## Quick start

```bash
# Edit config, then apply supported LIVE changes
$EDITOR ~/.config/eggpool/config.toml
eggpool rehash

# Disruptive changes (host, port, database path, middleware) require a restart
eggpool restart
```

## Supported LIVE fields (closure pass)

The closure pass enables the following families of fields as `LIVE`:

- **Provider definitions and accounts**: ``[providers.<id>]`` blocks
  (base URL, protocols, headers, models endpoint, static models,
  authentication, routing priority) and ``[[providers.<id>.accounts]]``
  blocks (name, API key, weight, enabled flag). Adding, removing,
  or editing a provider or account publishes a new generation
  without restarting the process.
- **Routing and scoring knobs**: the fields explicitly listed in the reload
  policy, including strategy, fairness, scoring penalties, retry limits,
  quota advisory mode, routing trace policy, and the bounded
  ``wire_negotiation`` limits. The process-owned resolver applies these
  settings to new requests while learned/rejected state remains safe to reuse
  only when the generation's structural candidate fingerprint is unchanged.
  The resolver is staged with the accepted reload transaction, so rejected or
  failed reloads leave its policy and compatible bounded state unchanged.
- **Model overrides and per-model capability overrides**:
  ``[model_overrides.<id>]`` and ``[model_capabilities.<id>]``.
- **Model-router definitions**: the complete ``[model_routers.<id>]`` mapping
  is one ``LIVE`` field. Each candidate generation compiles the aliases and
  route policies atomically; route keys are deliberately not expanded into
  independent diff fields. Invalid structural definitions or an over-large
  compiled policy reject the candidate while the active generation continues
  serving.

Sticky model-router affinity is process-owned and therefore survives a safe
generation swap. An unrelated live change preserves a decision when the
router's semantic fingerprint is unchanged. Changing the selector, default,
route descriptions/targets, sticky or affinity policy, input bounds, repair
policy, or selector protocol version changes that fingerprint; the next
request for the session selects again. Removing the alias makes old entries
unreachable. A process restart intentionally loses all affinity. No cache
rewrite, SQLite row, or background cleanup task is used.
An invalid candidate is rejected before publication, so the active generation
and its existing affinity behavior remain intact.

### Closure pass D1: request-policy expansion

The D1 milestone adds the request-path policy fields that the
candidate builder already constructs as generation-owned objects:

- **Transcoder policy** (``[transcoder]``): every field including
  ``loss_policy``, ``prefer_native``, ``features.*``, and
  ``provider_control_policy.*``. A change rebuilds the generation's
  ``TranscoderPolicy`` and rewires the new ``RequestCoordinator``.
- **Models subset** (``[models]``): ``expose_mode``,
  ``collapse_models``, ``refresh_interval_s``, ``stale_after_s``,
  ``allow_stale_catalog``. Startup-only fields
  (``startup_refresh``, ``ping_retain_days``,
  ``catalog_withdrawal_policy``) remain ``RESTART_REQUIRED``. The
  ``expose_mode`` key remains parseable and live-classified but has no
  runtime effect: discovery mode is operator routing policy stored in
  SQLite and applied through the per-request policy snapshot.
`security.persist_redacted_error_detail` remains parseable for configuration
compatibility but has no runtime effect. Its existing reload classification is
unchanged and does not imply an active persistence control.

### Closure pass D2: background and observability expansion

The D2 milestone adds background-task cadences and retention
durations as LIVE fields.  It introduces a dual-ownership model
via the runtime task supervisor (``rust/src/task_supervisor.rs``):

- **Process-owned** tasks (``checkpoint``, ``metrics_flush``,
  ``update_checker``, ``automatic_backup``) register on
  ``process.process_supervisor`` and survive generation swaps.
  Only one instance exists; reconfiguration mutates the schedule
  in place.
- **Generation-leased** tasks (``catalog_refresh``,
  ``retention_cleanup``) acquire a generation lease on
  every tick and are retired when their generation is retired.

D2 LIVE families:

- **Retention durations**: ``dashboard.retain_request_stats_days``,
  ``dashboard.retain_event_days``, ``models.ping_retain_days``.
- **Metrics flush cadence**: ``metrics.flush_interval_s``.
- **Backup scheduling**: ``backup.enabled``, ``backup.interval_s``,
  ``backup.retain_count``, ``backup.startup_delay_s``.  Toggling
  ``enabled`` adds/removes the task.

Not live: ``upstream.read_timeout_s`` and provider-bound
``providers.<id>.stream_timeouts`` stay restart-required transport idle
bounds (see ``FIELD_DISPOSITIONS`` in ``rust/src/config_reload_policy.rs``).
They never define a maximum stream lifetime or drive stale cleanup.

The periodic task loop in ``rust/src/task_supervisor.rs``
re-reads the task ``RuntimeTaskSpec`` fields (``interval_s: f64`` and
``initial_delay_s: Option<f64>``) each
iteration so live interval changes take effect at the next tick
boundary: not from the last completion time.  For tasks changed via
``apply_spec_diff``, the old task is stopped and a new one is started
immediately with the new interval. Toggling ``backup.enabled`` adds/removes
the corresponding task; ``apply_spec_diff``
logs the transition (added/removed/changed) at INFO level.  Process-owned
task resources retain identity across reloads: no duplicated schedules,
no orphaned tasks.

Model-info materialization deliberately has no standalone reloadable
scheduler. Automatic local materialization rides the startup path (guarded by
`models.startup_refresh`, `model_info.enabled`, and
`model_info.startup_refresh`) and the existing generation-leased
`catalog_refresh` task cadence (`models.refresh_interval_s`; `0` disables
recurring ticks); each pass selects missing or due rows up to
`model_info.max_models_per_cycle` using per-row TTLs with the provider-catalog
floor. The retired keys `model_info.refresh_interval_s`,
`model_info.include_in_models_endpoint`, and
`model_info.store_raw_observations` are tolerated and ignored for 0.9.0,
omitted from serialization and reload classification, and stop being accepted
in 0.9.1.

The runtime lifecycle package in ``rust/src/runtime_lifecycle/`` carries
bounded task and generation transition diagnostics. They are exposed under
``/api/stats/runtime`` by the native Rust server.

Process-bound storage/deployment fields remain ``RESTART_REQUIRED``
(database path, backup destination paths that cross permission
boundaries, control socket).

The task-inventory, transition, and runtime-task unit suites cover these
ownership rules.

Reload failures are fail-closed and diagnostic output is metadata-only:
candidate construction, persistence reconciliation, publication, and
retirement failures leave the active generation intact or report a pending
retirement for operator action. Operational events and CLI messages redact
secret-shaped values. The focused reload integration, failure-injection,
security, and inventory suites cover these contracts; manual performance
measurements are not a reload acceptance gate.

Fields that stay ``RESTART_REQUIRED`` include server binding and runtime
construction, database path and topology, middleware, metrics storage
topology, security header construction, the ``[upstream]`` registry, and the
``[model_info]`` service. These resources are built by the supervisor or
startup lifespan and require a full restart.

When a `rehash` includes a mix of LIVE and RESTART_REQUIRED changes
the entire reload is rejected (no partial application), and the CLI
returns exit code `2` so scripts can detect the situation.

## Complete reload flow

The reload follows a strict transactional pipeline:

1. **Local validation**: The CLI parses and semantically validates the
   config file. The server bounds the candidate bytes before parsing. Invalid
   configs are rejected immediately (fail-closed); the running configuration
   is never touched. Operator mutation commands also classify their pre-edit
   to post-edit transition before atomically replacing the file.
2. **Control socket**: CLI connects to the Unix-domain socket and
   sends the validated `content_digest` (SHA-256 of the config bytes).
3. **Server-side re-validation**: The server independently re-validates
   the config to guard against TOCTOU drift.
4. **Transition classification**: Server runs the canonical
   `classify_transition` policy against the active generation's config. The
   result contains a redacted `ConfigDiff`; expanded per-key paths
   (``providers.<id>``, ``accounts.<provider>/<name>``) inherit the
   LIVE disposition of their parent collection.
5. **Restart-required check**: Any field with `RESTART_REQUIRED`
   disposition causes the entire operation to be rejected. The server
   lists the offending fields in the response.
6. **Candidate generation**: A new `RuntimeGeneration` is built
   (router, DB connections, app state) without touching the active one.
7. **Acceptance staging**: The candidate generation, task diff, and shared
   process wire policy are prepared while request admission remains reversible;
   preparation does not publish resolver behavior.
8. **Persistence reconciliation**: Database state is reconciled in a
   transaction; failures trigger rollback.
9. **Durable publication boundary**: After the database commit succeeds, the
   shared wire policy is published and the matching generation/task state is
   accepted while admission remains closed. Pre-accept failures leave the old
   process policy and generation authoritative.
10. **Old generation retirement**: Active streams continue on their
   original generation. Old resources close only after all leases
   drain (timeout: 300s default).

## Control socket

| Property | Value |
|----------|-------|
| Path | `~/.local/state/eggpool/eggpool.sock` |
| Permissions | `0o600` (owner-only read/write) |
| Protocol | Newline-delimited JSON v1 |
| Max request size | 64 KB |
| Command timeout | 30s |

The socket is created on server startup and cleaned up on stop. Stale
socket files are automatically removed before binding.

### Wire format (protocol v1)

Request (one JSON object per line):

```json
{
  "protocol_version": 1,
  "request_id": "<uuid>",
  "command": "reload_config",
  "validated_digest": "<sha-256-hex>"
}
```

Response (one JSON object per line):

```json
{
  "protocol_version": 1,
  "request_id": "<uuid>",
  "ok": true,
  "stage": "commit",
  "exit_code": 0,
  "generation": 3,
  "changed_sections": ["routing", "accounts"],
  "warnings": [],
  "restart_required": [],
  "retirement_pending": false,
  "message": "rehash applied"
}
```

## `eggpool rehash` command behavior

The CLI performs these steps:

1. **Preflight validation**: Parses and semantically validates the bounded
   config bytes. On failure, prints a clear error and exits non-zero. The
   running configuration is never touched.
2. **Connect to control socket**: Sends the validated
   `content_digest` to the running server. If the server is not
   running, prints "Control socket unavailable. Is the server running?"
   and exits with code `3`.
3. **Render result**: On success, prints changed sections and the
   new generation number. On failure, lists restart-required fields.

### Exit codes

The `rehash` command returns stable exit codes that scripts and
deployment tooling can rely on:

| Exit code | Meaning |
|-----------|---------|
| `0` | Applied, no-op, or ignored-only success |
| `1` | Validation / configuration failure |
| `2` | Restart required (one or more fields need a full restart) |
| `3` | Control socket unavailable (server not running) |
| `4` | Reload conflict / busy (`reload_in_progress` stage: another reload in progress) |
| `5` | Candidate preparation or publication failure |
| `6` | Digest mismatch between CLI preflight and server read |

The constants are pinned in `rust/src/runtime.rs` (`EXIT_*`). Every
`--json` response always includes the `exit_code` key so programmatic
consumers do not need to map stages themselves.

### JSON output

For programmatic consumers (systemd hooks, configuration-management
tooling, future `connect`/`logout` automation) pass `--json`:

```bash
eggpool --config /etc/eggpool/config.toml rehash --json
```

Outputs the structured response as JSON on stdout, suitable for
`jq` pipelines. Secrets are redacted as `"<changed>"` in any
displayed fields.

Every outcome (success, failure, busy, no-op) always includes these
9 keys:

| Key | Type | Description |
|-----|------|-------------|
| `ok` | `bool` | Whether the reload succeeded |
| `stage` | `str` | Server stage at outcome (e.g. `commit`, `validation`, `reload_in_progress`) |
| `exit_code` | `int` | Stable exit code (0–6); mirrors the process exit code |
| `generation` | `int \| None` | New generation number on success, `None` on failure |
| `changed_sections` | `list[str]` | Config sections that changed (e.g. `["routing", "accounts"]`) |
| `warnings` | `list[str]` | Non-fatal warnings emitted during the reload |
| `restart_required` | `list[str]` | Fields that need a restart (empty on success) |
| `retirement_pending` | `bool` | `True` when the old generation is still draining |
| `message` | `str` | Human-readable summary |

The rehash JSON formatter in `rust/src/runtime.rs` is the single source of truth;
the Rust operation suites pin the contract.

### Error messages

| Message | Exit code | Meaning |
|---------|-----------|---------|
| "Live configuration is unchanged. Refusing to apply an invalid config…" | `1` | Local validation failed; config was not sent to the server |
| "Control socket unavailable. Is the server running?" | `3` | Server is not running; use `eggpool restart` |
| "Control socket request timed out." | `3` | Server did not respond within 30s |
| "A reload transaction is already in progress" | `4` | Concurrent `rehash` rejected; only one reload at a time |
| "Restart-required changes: …" | `2` | One or more fields require a restart; use `eggpool restart` |
| "Configuration refresh rejected; active configuration is unchanged." | varies | Validation/preparation failure; old config is untouched |

## Digests and fingerprints

The validation result carries two distinct hashes:

| Hash | Purpose |
|------|---------|
| `content_digest` | SHA-256 of the exact config file bytes. Guards against time-of-check / time-of-use drift. The CLI sends this to the server so it re-validates the same bytes. |
| `runtime_fingerprint` | Deterministic, secret-safe canonical hash. Secret fields (API keys, tokens) are redacted to `"<redacted>"` before hashing. Used for no-op detection ("is the running config identical to the new one?") and diagnostics. |

## Reload policy

Every configuration field is classified in `rust/src/config_reload_policy.rs`:

| Disposition | Meaning |
|-------------|---------|
| `LIVE` | Can be hot-swapped without a restart |
| `RESTART_REQUIRED` | Changing the field requires a service restart |
| `IGNORED` | Field is ignored for reload purposes |

The closure pass enables provider/account/routing/model-override
families as `LIVE`. The D1 expansion extends the inventory to
request-policy fields: the entire `[transcoder]` block,
and the runtime-tunable subset
of `[models]` (`expose_mode`, `collapse_models`, `refresh_interval_s`,
`stale_after_s`, `allow_stale_catalog`), The legacy `security.persist_redacted_error_detail` key remains parseable but
has no runtime consumer; its reload classification is retained for compatibility.
The D2 expansion adds
background-task cadences and retention durations:
`dashboard.retain_request_stats_days`, `dashboard.retain_event_days`,
`models.ping_retain_days`,
`metrics.flush_interval_s`, `backup.interval_s`, `backup.retain_count`,
and `backup.startup_delay_s`. Model-info construction and its
per-source/row policy remain restart-required, except for the existing
generation-owned `model_info.enabled` switch; the retired model-info keys
carry no reload row. Every other field remains
`RESTART_REQUIRED` because it is owned by the supervisor process
(runtime construction, DB connection, middleware, JSON backend,
deployment paths, `[upstream]` registry, `[model_info]` construction). When reviewing a future change, move the
corresponding entry to `LIVE` in the same diff that introduces the
live replacement path.

The default for any field not listed is `RESTART_REQUIRED` so a new
field can never silently slip through unclassified.

### Inspecting the live/restart table

The policy map is the single reviewable inventory in
`rust/src/config_reload_policy.rs`. Review `FIELD_DISPOSITIONS` and the
dynamic collection rules there when changing reload behavior; this document
is explanatory guidance, not a generated copy of the table.

## Transaction safety

- **Serialized**: One reload at a time. Concurrent `rehash` commands
  are rejected with `reload_in_progress`.
- **Content digest**: Prevents TOCTOU races: the server re-validates
  the exact bytes the CLI validated.
- **Fail-closed**: All failures before publication are rolled back.
  The old generation remains active.
- **No secrets in logs**: Secret fields render as `<changed>` in
  diagnostic output.

## Connect and logout fallback policy

`eggpool connect` and `eggpool logout` use the bounded mutation service in
`rust/src/operations/config_mutation.rs`, which shares the typed transition
classifier with `eggpool rehash`. Its safe-fallback decision tree is:

1. **Validate locally**: invalid config → return immediately, no
   restart attempted.
2. **Probe the control socket**: if the server accepts the reload,
   apply live.
3. **Server healthy but socket missing**: return
   `(False, "control unavailable (server healthy)")` **without
   restarting**. The operator must intervene explicitly (check file
   permissions, restart the service, or investigate why the control
   socket disappeared).
4. **Server not running**: return `ServerNotRunning` without starting a
   stopped service. Start or restart the service explicitly to apply the
   already-written configuration.

## Operator-safe fallback cases

| Scenario | Behavior | Operator action |
|----------|----------|-----------------|
| Stale PID file, server dead | `ServerNotRunning` | Start or restart the service explicitly |
| Server healthy, control socket missing | No restart; `(False, "control unavailable (server healthy)")` | Check socket permissions, restart the service |
| Server healthy, control socket reachable | Live rehash applied | None: automatic |
| Server dead, socket missing | `ServerNotRunning` | Start or restart the service explicitly |
| Permission denied on socket | Control client error; exit 3 | Run as the same user as the server |

## Old generation retirement

After publication, active streams continue on their original
generation. New requests immediately use the new generation. The old
generation is retired after all leases drain (default timeout: 300s).
During retirement, `retirement_pending: true` appears in the response. If a
generation close fails, the runtime manager retains it as `failed_close` and
keeps the pending status visible for operator diagnosis rather than reporting
an unqualified successful retirement.

## Troubleshooting

### Server is not running

```
Control socket unavailable. Is the server running?
Use `eggpool restart` for a disruptive configuration reload.
```

The server must be running for `eggpool rehash` to work. Start it
with `eggpool serve` (daemon mode) or via systemd.

### Concurrent reload in progress

```
A reload transaction is already in progress
```

Only one reload can execute at a time. Wait for the current reload to
complete, then retry.

Reload diagnostic ownership follows the retained reload transaction. A
cancelled caller cannot strand `reload_in_progress`, and a concurrent busy
caller cannot clear the active operation's diagnostic state.

### Restart-required changes

```
Restart-required changes:
  - server.host
  - server.port
```

These fields cannot be changed without a process restart. Use
`eggpool restart` (or `systemctl restart eggpool`).

### Socket permissions error

The socket is created with `0o600` (owner-only). If you see permission
errors, ensure you are running `eggpool rehash` as the same user that
owns the running server process.

### Stale socket file

Stale socket files are automatically cleaned up on server start. If
you see connection errors after a crash, try `eggpool restart` to
ensure a clean socket state.

### Server is healthy but socket missing

```
Control socket unavailable. Is the server running?
```

If `eggpool rehash` (or `connect`/`logout`) reports this but the
server is actually running (e.g. `systemctl status eggpool` shows it
active), the control socket file may have been removed or its
permissions changed. The safe-fallback policy does **not** auto-restart
a healthy server: the operator must intervene:

1. Check that `~/.local/state/eggpool/eggpool.sock` exists and is
   owned by the same user as the server process.
2. If the socket was accidentally removed, restart the server:
   `eggpool restart` (or `systemctl restart eggpool`).
3. Verify permissions: `ls -la ~/.local/state/eggpool/eggpool.sock`
   should show `srw-------` (socket, owner read/write only).

## See also

- `architecture/deep-dive-control.md` (reload policy and service): validation
  contract, diff shape, wire types, and runtime generations
- `rust/src/config.rs`: reusable validation contract
- `rust/src/config_reload_policy.rs`: typed diff and reload policy
- `rust/src/runtime.rs`: CLI adapter, rehash JSON shaping, and `EXIT_*` constants (`cli.rs` owns argument parsing only)
- `rust/src/operations/control.rs`: control socket server/client
- `rust/src/reload.rs`: transactional reload manager
- `rust/src/operations/config_mutation.rs`: safe connect/logout fallback policy
