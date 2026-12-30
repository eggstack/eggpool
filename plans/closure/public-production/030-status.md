# Public Production Milestone 030 — Closure Status

Status: closed

Source implementation plan:

- `plans/implementation/public-production/030-streaming-handoff-public-surface-freshness-and-embedded-serve-corrective.md`

Source subsystem roadmap:

- `plans/subsystems/public-production-roadmap.md#milestone-30--streaming-handoff-public-surface-freshness-and-embedded-serve-corrective-cycle-4`

Repository baseline reviewed: `3de741d8` (branch `feat/auto-20261217-281a7a49`), schema head v90 SQLite and v91 PostgreSQL; no schema or migration changed.

Implementation commits or pull requests:

- Working-tree change set against `3de741d8` — the cycle-4 corrective repairs F29–F35 with focused Rust and Python regressions, updates the M030 plan, roadmap, registry, and closure citation registration, and adds this closure record; no separate implementation commit or pull request precedes this record.

## 1. Executive finding

Milestone 030 is closed. The fourth post-M029 bug-hunt cycle found seven evidence-backed defects across coordinator publication handoff, streaming terminal ownership, public page validators, web-auth transport authorization, catalog freshness, Markdown destination safety, and the embedded serve path: streaming dispatch dropped a publication interruption whose durable transaction had already committed while finite dispatch resumed it; a forwarded provider terminal returned by `next_chunk` could be overwritten as client cancellation when the downstream closed before terminal storage; public model and comparison validators omitted rendered provenance class and benchmark hidden-source state; an IPv4-mapped loopback peer was refused by the web-auth transport check; catalog freshness treated a future refresh timestamp as zero age; Markdown link and image destinations accepted backslash protocol-relative forms; and `serve_listener_with_inference` skipped deployment and capacity prerequisite validation. All seven are corrected with path-level regressions. Finite and streaming publication share one `PostCommitInterruption::resume` operation; `StreamingExecution::complete` captures a pending forwarded terminal before applying cancellation; model and comparison validators fold provenance class and benchmark hidden state and `PUBLIC_PRESENTATION_REVISION` is recomputed; the web-auth check canonicalizes the peer IP; catalog freshness requires `now >= last_successful_refresh_at`; one shared two-separator predicate refuses all slash/backslash protocol-relative Markdown destinations; and the embedded serve path validates deployment and capacity before database or task effects. All focused and full repository gates pass. No live PostgreSQL cluster was required or run because no shared SQL, coordination SQL, schema, migration, or checksum changed. No schema, migration, configuration leaf, dependency, route, method, wire codec, runtime flavour, transport ceiling, provider architecture, SQLite gate, capacity claim, historical closure, retained M009 evidence JSON, accepted ADR, or `scripts/qualification_sbc.py` changed.

## 2. Requirement-to-evidence matrix

| Requirement | Evidence | Result | Notes |
|---|---|---|---|
| F29 — Streaming publication resumes a post-commit interruption instead of stranding the claim and active state | `rust/src/coordinator/publication.rs:297`, `rust/src/coordinator/finite.rs:1108`, `rust/src/coordinator/streaming/coordinator.rs:486`, `rust/tests/coordinator_c009.rs:1002` | pass | `PostCommitInterruption::resume` converts the interrupted claim, sets `pending_load_converted` and `quota_reservation_added`, and returns a boxed interruption with the appended conversion diagnostic on failure. Finite and streaming dispatch both call it; the streaming `AfterCommit` fault-injection regression observes one provider request, clean drain, completed request/attempt status, zero active reservations, zero active request count, and no compensating failure. |
| F30 — A forwarded provider terminal is preserved when the downstream closes before terminal storage | `rust/src/coordinator/streaming/execution.rs:128`, `rust/src/coordinator/streaming/execution.rs:498`, `rust/src/coordinator/streaming/execution.rs:515`, `rust/tests/coordinator_c008.rs:2314` | pass | `pending_forwarded_terminal` is shared by `next_chunk` and `StreamingExecution::complete`. Before applying a non-delivered downstream outcome, `complete` stores a pending terminal when one is eligible, so the terminal-evidence-then-cancel regression records `completed`, zero `OUTCOME_CLIENT_CANCELLED`, one `OUTCOME_COMPLETED_CANONICAL`, completed usage, and zero active reservation or count. Pre-terminal cancellation tests remain unchanged. |
| F31 — Public model and comparison validators fold provenance class and benchmark hidden state | `rust/src/server/public_site.rs:939`, `rust/src/server/public_site.rs:957`, `rust/src/server/public_site.rs:1030`, `rust/src/public_site.rs:63`, `rust/tests/public_site_models.rs:1138`, `rust/tests/public_site_models.rs:1191`, `tests/tooling/test_public_page_validators.py:102`, `tests/tooling/test_public_page_validators.py:111` | pass | `stamp_model` folds `fact.class.label()`, `stamp_comparison` folds `fact.label`, and `stamp_benchmarks` folds `benchmark.sources_hidden` for model and comparison pages including a row-less hidden group. A same-value metadata override and a hidden row-less benchmark group both change their ETags, render the provenance or hidden notes, and cause the previous validator to answer 200 instead of a stale 304. `PUBLIC_PRESENTATION_REVISION` is recomputed as `5dbc60a4ac0db090`; the tooling guard pins the folded markers and revision. |
| F32 — IPv4-mapped loopback peers are allowed by the web-auth transport check without widening remote trust | `rust/src/server/auth.rs:608`, `rust/src/server/auth.rs:1357`, `rust/src/server/auth.rs:1374` | pass | `web_auth_transport_allowed` canonicalizes the peer IP through `public_geo::canonical_ip` before `is_loopback()`. The auth regression allows `[::ffff:127.0.0.1]:3000` alongside `127.0.0.1`, while a remote plaintext peer without a trusted proxy remains refused. Missing-peer and forwarded-header behavior is unchanged. |
| F33 — Catalog freshness fails closed when the clock moves backwards | `rust/src/catalog/cache.rs:774`, `rust/tests/routing_domain.rs:331` | pass | `account_model_is_fresh` requires `now >= freshness.last_successful_refresh_at` before comparing elapsed time to `ttl_seconds.max(0)`. The routing-domain regression proves `now = last - 1` is not fresh even with `i64::MAX` TTL, while equality with TTL 0 and positive-age boundary behavior remain intact. |
| F34 — Markdown rejects backslash protocol-relative link and image destinations | `rust/src/public_site_markdown.rs:233`, `rust/src/public_site_markdown.rs:248`, `rust/src/public_site_markdown.rs:290`, `rust/src/public_site_markdown.rs:1192` | pass | One pure `is_protocol_relative` predicate rejects every two-leading-byte pair where each byte is `/` or `\`; both `safe_href` and `safe_src` use it. The unit and rendering regression covers `//`, `\\`, `/\`, and `\/` for href and src, asserts links render as text and images as alt text, and keeps single-leading-separator relative paths allowed. The tooling Markdown closure guard now pins the shared predicate and both separator forms. |
| F35 — Embedded serve validates deployment and capacity prerequisites before startup effects | `rust/src/server/mod.rs:1519`, `rust/src/server/mod.rs:2464` | pass | `serve_listener_with_inference` resolves `config.deployment.resolve(&config)` and `config.capacity()` before database startup and maps failures through `ServerError::Generation(GenerationBuildError::Config(_))`; the paid billing-delivery check remains. The startup regression refuses an unmet operator-public deployment prerequisite and an unmet declared-public capacity prerequisite and proves the caller's listener is left unserved. The production factory gate and `from_inference` fallback remain unchanged. |
| No out-of-scope runtime, transport, schema, configuration, dependency, route, protocol, provider, capacity-claim, historical, or SBC change | Section 4 commands and diff checks against `3de741d8` | pass | Changes are confined to the named coordinator, public-surface, web-auth, catalog, Markdown, and startup modules, focused Rust tests, two tooling guards, and the planning records; schema heads remain v90/v91; no configuration leaf, route, dependency, runtime flavour, transport ceiling, provider architecture, SQLite gate, capacity claim, accepted ADR, historical closure, retained M009 evidence JSON, or `scripts/qualification_sbc.py` changed. |
| Verification gates pass | Section 4 below | pass | Format check, strict Clippy default and no-default, no-default check, full serial Rust workspace suite, seven focused regressions, Ruff, Pyright, full tooling suite, release-document validation, and diff checks are recorded with exact outcomes in Section 4. Live PostgreSQL checks were not required and not run. |
| Plan, closure, roadmap, registry, and citation guard agree | `plans/implementation/public-production/030-streaming-handoff-public-surface-freshness-and-embedded-serve-corrective.md:3`, `plans/subsystems/public-production-roadmap.md:1606`, `plans/subsystems/public-production-roadmap.md:1863`, `plans/subsystems/public-production-roadmap.md:1883`, `plans/registry.md:162`, `plans/registry.md:485`, `tests/tooling/test_closure_record_citations.py:49` | pass | The plan declares `implemented`; the roadmap and registry record public-production M030 closed with this closure link; this record is registered in the closure citation guard. |

## 3. Production implementation evidence

- `rust/src/coordinator/publication.rs`, `rust/src/coordinator/finite.rs`, and `rust/src/coordinator/streaming/coordinator.rs`: add shared `PostCommitInterruption::resume` and use it in both finite and streaming publication dispatch; preserve the conversion-error diagnostic in the returned boxed interruption.
- `rust/src/coordinator/streaming/execution.rs`: share the pending-forwarded-terminal predicate and store an eligible pending terminal in `StreamingExecution::complete` before applying a non-delivered downstream outcome.
- `rust/src/server/public_site.rs` and `rust/src/public_site.rs`: fold provenance class and benchmark hidden state into model and comparison validators, thread the optional benchmark group through `stamp_model` and `stamp_benchmarks`, and recompute `PUBLIC_PRESENTATION_REVISION`.
- `rust/src/server/auth.rs`: canonicalize the peer IP before checking loopback in `web_auth_transport_allowed` and add the mapped-loopback regression.
- `rust/src/catalog/cache.rs`: require a non-negative elapsed time before the freshness TTL comparison.
- `rust/src/public_site_markdown.rs`: add the shared two-separator predicate and apply it to both link and image destination policy, with unit and rendering coverage.
- `rust/src/server/mod.rs`: validate deployment and capacity prerequisites in `serve_listener_with_inference` before database startup, retaining the paid billing-delivery check and adding the startup-refusal regression.
- `rust/tests/coordinator_c008.rs`, `rust/tests/coordinator_c009.rs`, `rust/tests/public_site_models.rs`, and `rust/tests/routing_domain.rs`: add the path-level regressions for F29–F31 and F33; anchor the freshness assertions to the fixture's actual refresh timestamp.
- `tests/tooling/test_public_page_validators.py`: pin the folded provenance class and hidden-source markers alongside the presentation-revision check.
- `tests/tooling/test_public_site_markdown_pages.py`: update the renderer-closure guard to require the shared protocol-relative predicate and both slash/backslash separator forms.

Not implemented by this milestone: changing runtime or transport ceilings, adding schema or migrations, adding configuration leaves, routes, dependencies, or protocol surfaces, reopening closed historical closures or retained M009 evidence, changing accepted ADRs, or modifying `scripts/qualification_sbc.py`.

## 4. Verification executed

### Commands run

```bash
cargo fmt --manifest-path rust/Cargo.toml --all
cargo fmt --manifest-path rust/Cargo.toml --all -- --check
cargo clippy --manifest-path rust/Cargo.toml --workspace --all-targets -- -D warnings
cargo check --manifest-path rust/Cargo.toml --workspace --all-targets --no-default-features
cargo clippy --manifest-path rust/Cargo.toml --workspace --all-targets --no-default-features -- -D warnings
cargo test --manifest-path rust/Cargo.toml --test coordinator_c009 -- --test-threads=1 stream_publication_after_commit_interruption_resumes_without_stranding_claim
cargo test --manifest-path rust/Cargo.toml --test coordinator_c008 -- --test-threads=1 stream_cancellation_after_forwarded_terminal_preserves_completed_outcome
cargo test --manifest-path rust/Cargo.toml --test public_site_models -- --test-threads=1
cargo test --manifest-path rust/Cargo.toml --test routing_domain -- --test-threads=1 schema54_seed_hydrates_catalog_and_durable_freshness
cargo test --manifest-path rust/Cargo.toml --lib -- --test-threads=1 login_get_shows_credentials_only_on_loopback_or_trusted_https_proxy
cargo test --manifest-path rust/Cargo.toml --lib -- --test-threads=1 backslash_protocol_relative_destinations_are_refused
cargo test --manifest-path rust/Cargo.toml --lib -- --test-threads=1 embedded_serve_refuses_deployment_and_capacity_prerequisites_before_starting
cargo test --manifest-path rust/Cargo.toml --workspace --all-targets -- --test-threads=1
uv run ruff format --check scripts/ tests/tooling/
uv run ruff check scripts/ tests/tooling/
uv run pyright scripts/
uv run pytest tests/tooling/ -q --tb=short --maxfail=1
uv run python scripts/validate_release_docs.py
git diff --check
```

### Results

- `cargo fmt --manifest-path rust/Cargo.toml --all -- --check`: pass.
- Strict Clippy default and no-default, and no-default `cargo check`: pass.
- Focused regressions: pass — `coordinator_c009` 1 passed (16 filtered); `coordinator_c008` 1 passed (34 filtered); `public_site_models` 29 passed; `routing_domain` freshness regression 1 passed (15 filtered); library auth regression 1 passed (762 filtered); library Markdown regression 1 passed (762 filtered); library embedded-serve regression 1 passed (762 filtered).
- Full serial Rust workspace suite: pass — 2,292 passed, 0 failed, 64 ignored across 139 test binaries.
- `uv run ruff format --check scripts/ tests/tooling/`: pass — 126 files already formatted.
- `uv run ruff check scripts/ tests/tooling/`: pass — All checks passed.
- `uv run pyright scripts/`: pass — 0 errors, 0 warnings, 0 informations.
- `uv run pytest tests/tooling/ -q --tb=short --maxfail=1`: pass — 728 passed, 1 skipped.
- `uv run python scripts/validate_release_docs.py`: pass — 7 docs checked, version 0.8.3, targets linux-aarch64, linux-x86_64, and macos-arm64.
- `git diff --check`: pass.
- Historical preservation: `git diff` shows no change to historical closure records, retained M009 evidence JSON, accepted ADRs, or `scripts/qualification_sbc.py`.
- Live PostgreSQL checks: not run — no shared SQL, coordination SQL, schema, migration, or checksum changed in this corrective.

## 5. Invariant review

- **Coordinator publication handoff:** a durable commit is never compensated merely because local claim conversion was interrupted. `PostCommitInterruption::resume` is the single shared resume operation, keeps claim ownership with the returned `PublishedAttempt`, rebuilds the receipt flags, and returns the boxed interruption with the extended diagnostic when conversion cannot safely resume. Streaming and finite dispatch now match `Published`, `AlreadyPublished`, `PostCommit`, and other errors alike.
- **Streaming terminal ownership:** a stored provider terminal remains authoritative over downstream cancellation. `complete` captures a pending forwarded terminal only when the downstream outcome is not `Delivered`, the terminal is not yet stored, and no malformed chunks are present; a cancellation before any terminal evidence still records `ClientCancelled`/`WriteFailed` and does not settle, while a completed stream settles exactly once. `next_chunk` return chunks, `Drop` behavior for unterminated streams, and supervisor handoff are unchanged.
- **Public validators:** validators remain request-independent and fold every rendered stored-state input they name, including provenance class and hidden-source state. Folding stays request-local with no new cache, state, or lock, and response shapes and HTML remain unchanged. `PUBLIC_PRESENTATION_REVISION` matches the normalized presentation sources.
- **Web-auth transport authorization:** canonicalization changes address identity only for IPv4-mapped IPv6; missing and remote plaintext peers stay refused, loopback HTTP remains allowed, and trusted-proxy/forwarded-header precedence is not widened.
- **Catalog freshness:** the guard is pure and rejects only a future refresh timestamp; equality at TTL zero and positive-age boundaries behave as before.
- **Markdown destination policy:** the predicate is pure and only refuses off-origin separator forms; single-leading-separator paths remain allowed, raw HTML stays escaped, the closed tag list is unchanged, and the public surface stays script-free.
- **Embedded serve validation:** validation runs before `prepare_startup_database`, coordination, task installation, or serving; a refusal leaves the caller-owned listener unserved and has no migration, lease, task, or serving side effect. The production factory remains the primary gate and `from_inference`'s documented fallback remains intact.
- **Scope and immutability:** no schema, migration, checksum, configuration leaf, route, method, wire codec, dependency, runtime flavour, transport ceiling, provider architecture, SQLite gate, capacity claim, accepted ADR, historical closure, retained M009 evidence JSON, or `scripts/qualification_sbc.py` change.

## 6. Failure and recovery review

- **Post-commit resume:** if local claim conversion fails after the durable transaction committed, the interruption is returned with `; {convert_error}` or `; claim was not pending at conversion` appended rather than compensating the committed rows. On success, exactly one converted attempt owns the claim and the caller proceeds to provider dispatch and terminal release.
- **Forwarded terminal and cancellation:** when the downstream closes after the provider terminal was returned but before the next poll, `complete` stores the terminal before finalization applies the non-delivered outcome. If no terminal evidence exists, cancellation still records the cancelled outcome. If storage or finalization fails, the existing error path surfaces it without a second claim owner.
- **Public inputs:** a same-value provenance-class override or hidden-source toggle changes the validator and forces revalidation; an old ETag returns 200 with the updated page rather than a stale 304. Request-independent rendering and conditional responses remain intact.
- **Clock regression:** a refresh timestamp later than `now` is not fresh even with an unbounded TTL, so catalog eligibility fails closed until the clock catches up or a later refresh advances the timestamp.
- **Markdown destinations:** all four two-leading-separator forms render as plain text or alt text instead of an off-origin anchor or image, and single-leading-separator paths continue to render normally.
- **Embedded serve refusal:** an invalid operator-public deployment or declared-public capacity configuration returns `ServerError::Generation(GenerationBuildError::Config(_))` before any database preparation or task installation, and the caller still owns the bound listener.

## 7. Migration and compatibility review

No schema, migration, baseline, checksum, manifest, configuration leaf, dependency, route, method, codec, runtime flavour, or transport ceiling changed; SQLite head v90 and PostgreSQL head v91 remain. Behavioral corrections are strictly at documented boundaries: a client that closes after receiving a forwarded provider terminal now records the completed outcome and settlement the provider already delivered rather than a client cancellation; public ETags change because validators fold provenance class and hidden state and the presentation revision changed, and clients revalidate normally; backslash protocol-relative Markdown destinations now follow the documented policy and render as text or alt text; and the embedded serve path becomes stricter for deployment or capacity-invalid configurations, reporting the factory-matching configuration error instead of serving with a local fallback. Rollback removes the coordinator, validator, web-auth, freshness, Markdown, and embedded-serve repairs with their tests and planning records, with no persistent-data consequence.

## 8. Security review

- No authentication, authorization, CSRF, audit-session, public-route, or disclosure behavior changed. The IPv4-mapped loopback canonicalization only normalizes the peer address before the existing loopback check and does not widen trust for forwarded headers or remote peers.
- The Markdown destination correction narrows off-origin link and image acceptance and introduces no script, parser feature, asset class, or client program; the public surface remains script-free with its existing content security policy.
- Public validators stay request-independent and no session or per-request state enters an ETag; no template or response shape changed.
- No credential, prompt, body, or secret enters persistence, logs, diagnostics, or documentation. No PostgreSQL connection or DSN was used in this cycle.

## 9. Documentation and operations

- `plans/implementation/public-production/030-streaming-handoff-public-surface-freshness-and-embedded-serve-corrective.md` declares `implemented`.
- `plans/subsystems/public-production-roadmap.md` adds the M030 body, marks public-production M030 closed with this closure link, adds the closure note, and keeps the roadmap closed.
- `plans/registry.md` records public-production M030 implemented/closed with this closure link and updates the Public production summary row to M001–M030 closed except M008's recorded condition.
- `tests/tooling/test_closure_record_citations.py` registers this record in `CLOSURE_RECORDS`.
- `tests/tooling/test_public_site_markdown_pages.py` updates the renderer-closure guard from the old literal `starts_with("//")` shape to the shared protocol-relative predicate and pins both separator forms.
- No operator-facing configuration leaf or operational procedure changed.

## 10. Unresolved findings

| Severity | Finding | Impact | Required action |
|---|---|---|---|
| low | No live PostgreSQL cluster was run in this cycle; the URL-gated PostgreSQL suites remain environment-dependent and appear as ignored in the plain full Rust suite. | The cycle changed no shared SQL, coordination SQL, schema, migration, or checksum, so live-backend verification was not required for correctness here; live coverage outside this cycle still depends on a supplied disposable service. | Run the URL-gated PostgreSQL suites where a disposable service is available and treat any mismatch as a new finding with its own evidence. |
| low | Fresh qualification output was not produced; this cycle made no capacity claim and reran no qualification matrix. | Retained qualification evidence remains historical and unchanged. | Run a qualification cycle when fresh measured evidence is required; keep existing capacity claims unchanged until then. |

No critical or high finding is open. No corrective plan is named or open.

## 11. Roadmap disposition

Milestone closed. `public-production` M030 is implemented and closed: finite and streaming publication share one post-commit resume that converts the interrupted claim without compensating a committed publication; a pending forwarded provider terminal is stored before cancellation finalization so completion and settlement survive a downstream close; model and comparison validators fold provenance class and benchmark hidden state with a recomputed presentation revision; IPv4-mapped loopback peers canonicalize for web-auth transport; catalog freshness rejects a future refresh timestamp; Markdown refuses backslash protocol-relative destinations; and embedded serve validates deployment and capacity prerequisites before startup effects. Focused and full repository gates pass. No schema, migration, configuration, dependency, route, runtime, transport-ceiling, provider, capacity-claim, historical-closure/evidence, accepted-ADR, or `scripts/qualification_sbc.py` change landed; the roadmap remains closed.

## 12. Registry updates

Applied in the same change set as this record:

- `plans/implementation/public-production/030-streaming-handoff-public-surface-freshness-and-embedded-serve-corrective.md` declares `implemented`.
- `plans/subsystems/public-production-roadmap.md` marks public-production M030 closed with this closure link, the M030 body, the closure note, and the closed roadmap status.
- `plans/registry.md` records public-production M030 as implemented with this closure link and updates the Public production summary row.
- `tests/tooling/test_closure_record_citations.py` includes this record in `CLOSURE_RECORDS`.
