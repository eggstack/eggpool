# Public Production Milestone 031 — Closure Status

Status: closed

Source implementation plan:

- `plans/implementation/public-production/031-stream-usage-comparison-validator-conditional-etag-and-member-billing-role-corrective.md`

Source subsystem roadmap:

- `plans/subsystems/public-production-roadmap.md#milestone-31--stream-usage-comparison-validator-conditional-etag-and-member-billing-role-corrective-cycle-5`

Repository baseline reviewed: `dafc4c53` (branch `feat/auto-20261217-281a7a49`), schema head v90 SQLite and v91 PostgreSQL; no schema or migration changed.

Implementation commits or pull requests:

- Working-tree change set against `dafc4c53` — the cycle-5 corrective repairs F36–F39 with focused Rust and Python regressions, updates the M031 plan, roadmap, registry, and closure citation registration, and adds this closure record; no separate implementation commit or pull request precedes this record.

## 1. Executive finding

Milestone 031 is closed. The fifth and final post-M030 bug-hunt cycle found four evidence-backed defects across streaming usage folding, the comparison-page validator, the authenticated integration-profile conditional GET, and the member billing role boundary: terminal, midstream-error, and cancellation/drop streams did not share one complete usage-field mapping, so a cancelled stream could record only input/output tokens while claiming a reported cache-counter status; the comparison validator folded only the selected pair rather than every rendered published-model option, so a membership or order change could return a stale `304`; the integration-profile conditional GET accepted malformed validators, ignored later header lines, and never matched `*`; and the member billing panel and five member money POSTs did not consistently enforce the member role, so an administrator could trigger a degraded account page or write member-shaped consent/settings rows and self-scoped checkout links. All four are corrected with path-level regressions. One shared bounded `apply_usage_fields` helper is used by every streaming success, midstream-error, and cancellation/drop fold; `stamp_comparison` folds the complete published-model option vocabulary and `PUBLIC_PRESENTATION_REVISION` is recomputed; the integration profile uses the strict shared `if_none_match_matches` comparator; and the member billing panel and all six member money POSTs require a member session while an administrator keeps the console and `/admin/billing`. Focused and full repository gates pass. No live PostgreSQL cluster was required or run because no shared SQL, coordination SQL, schema, migration, or checksum changed. No schema, migration, configuration leaf, dependency, route, method, wire codec, runtime flavour, transport ceiling, provider architecture, settlement policy, capacity claim, historical closure, retained M009 evidence JSON, accepted ADR, or `scripts/qualification_sbc.py` changed.

## 2. Requirement-to-evidence matrix

| Requirement | Evidence | Result | Notes |
|---|---|---|---|
| F36 — Every streaming usage fold records the complete observed usage shape with the same bounded mapping | `rust/src/coordinator/streaming/terminal.rs:122`, `rust/src/coordinator/streaming/terminal.rs:712`, `rust/src/coordinator/streaming/terminal.rs:743`, `rust/src/coordinator/streaming/terminal.rs:769`, `rust/src/coordinator/streaming/execution.rs:710`, `rust/src/coordinator/streaming/coordinator.rs:1651`, `rust/tests/coordinator_c008.rs:1542` | pass | `apply_usage_fields` maps input/output, cache read/write with cache-creation fallback, reasoning, cache counter status, cached-input components, and input/output/total reported counters. It is used by `effects_midstream_data`, `local_midstream_data`, `success_terminal_data`, `fold_midstream_usage`, and `success_data`. Direct unit tests cover cache-write/cached-input/reported mapping, creation fallback, and saturation; the full-usage cancellation regression records every observed field in the durable request row. Existing cancellation and terminal-usage tests remain green and settlement still posts only for completed requests. |
| F37 — The comparison-page validator folds the complete published-model option vocabulary | `rust/src/server/public_site.rs:957`, `rust/src/server/public_site.rs:968`, `rust/src/server/public_site.rs:969`, `rust/src/public_site.rs:63`, `rust/tests/public_site_models.rs:1290`, `tests/tooling/test_public_page_validators.py:115`, `tests/tooling/test_public_page_validators.py:123` | pass | `stamp_comparison` now folds `comparison.option` and `comparison.option_value` for every entry of `published_model_ids` in operator order before folding the selected pair. Rendered HTML is unchanged. Adding a third published model while the default pair stays fixed changes the comparison ETag, renders the new option, and makes the previous ETag answer `200`. `PUBLIC_PRESENTATION_REVISION` is recomputed as `f56c6ef0814d51a2`; the tooling guard pins the folded markers and keeps the revision check green. |
| F38 — The authenticated integration profile uses strict shared conditional ETag semantics | `rust/src/server/health.rs:182`, `rust/src/server/health.rs:191`, `rust/src/server/public_site.rs:5232`, `rust/tests/status_command.rs:468`, `rust/tests/status_command.rs:649`, `rust/tests/status_command.rs:691` | pass | `integration_profile` reuses `super::public_site::if_none_match_matches` with a validated `HeaderValue` and preserves the `ETag`, `Cache-Control`, and `Content-Type` headers; a header-construction failure returns the existing secret-free `503`. The extended regression covers exact and weak quoted tags, `*`, comma-separated lists, double-quoted and unquoted malformed validators, and multiple `If-None-Match` header lines while retaining the authentication, determinism, and secret-free assertions. |
| F39 — The member billing panel and all six member money POSTs enforce the member role | `rust/src/server/dashboard/admin.rs:1126`, `rust/src/server/dashboard/billing.rs:512`, `rust/src/server/dashboard/billing.rs:612`, `rust/src/server/dashboard/billing.rs:647`, `rust/src/server/dashboard/billing.rs:694`, `rust/src/server/dashboard/billing.rs:728`, `rust/tests/billing_payments.rs:1212` | pass | `my_account_page` calls `member_billing_panel` only for a member session and returns the empty section otherwise, so an administrator no longer triggers the role-filtered spend-preference read. `set_member_overflow`, `member_topup_checkout`, `member_plan_checkout`, `member_consent_submit`, and `member_auto_topup` add the same `403 Member access required.` gate after CSRF validation that `set_member_spend_preference` already carried. The admin regression proves `GET /my-account` returns `200` with no `/account/billing/` form, all six POSTs return `403` with valid CSRF, and zero settings/consent/audit rows are written before or after; existing member money tests keep their redirects and persisted rows. |
| Member-role boundary documentation agrees with the implemented gate | `architecture/deep-dive-billing.md:397`, `docs/api-reference.md:552` | pass | Both documents state that the member billing panel and all six `/account/billing/*` writes require a member session, that an administrator keeps `/admin/billing` and sees no member panel on `/my-account`, and that a non-member write receives `403 Member access required.` after CSRF validation. |
| Plan, closure, roadmap, registry, and citation guard agree | `plans/implementation/public-production/031-stream-usage-comparison-validator-conditional-etag-and-member-billing-role-corrective.md:3`, `plans/subsystems/public-production-roadmap.md:1657`, `plans/subsystems/public-production-roadmap.md:1907`, `plans/subsystems/public-production-roadmap.md:1929`, `plans/registry.md:162`, `plans/registry.md:486`, `tests/tooling/test_closure_record_citations.py:50` | pass | The plan declares `implemented`; the roadmap and registry record public-production M031 closed with this closure link; this record is registered in the closure citation guard. |
| Verification gates pass | Section 4 below | pass | Format check, strict Clippy default and no-default, no-default check, focused Rust targets, full serial Rust workspace suite, Ruff, Pyright, full tooling suite, release-document validation, and diff checks are recorded with exact outcomes in Section 4. Live PostgreSQL checks were not required and not run. |
| No out-of-scope runtime, transport, schema, configuration, dependency, route, protocol, provider, settlement, capacity-claim, historical, or SBC change | Section 4 commands and diff checks against `dafc4c53` | pass | Changes are confined to the named streaming, public-site, health, billing-panel, member-handler, test, tooling-guard, documentation, and planning files; schema heads remain v90/v91; no configuration leaf, route, dependency, runtime flavour, transport ceiling, provider architecture, settlement policy, SQLite gate, capacity claim, accepted ADR, historical closure, retained M009 evidence JSON, or `scripts/qualification_sbc.py` changed. |

## 3. Production implementation evidence

- `rust/src/coordinator/streaming/terminal.rs`: add the shared `apply_usage_fields` helper and use it from the effects-midstream, local-midstream, and success-terminal constructors; add direct unit tests for the complete mapping, cache-creation fallback, and bounded saturation.
- `rust/src/coordinator/streaming/execution.rs`, `rust/src/coordinator/streaming/coordinator.rs`, and `rust/src/coordinator/streaming/mod.rs`: route cancellation/drop usage folding and the streaming success-data builder through the same helper and re-export it internally; remove now-unused helper re-exports.
- `rust/src/server/public_site.rs` and `rust/src/public_site.rs`: fold every published model identifier and percent-encoded option value into the comparison validator and recompute `PUBLIC_PRESENTATION_REVISION`.
- `rust/src/server/health.rs`: replace the ad-hoc integration-profile validator parsing with the shared strict comparator, preserving the profile headers and adding a secret-free `503` header-construction fallback.
- `rust/src/server/dashboard/admin.rs` and `rust/src/server/dashboard/billing.rs`: render the member billing panel only for members and enforce the member role after CSRF in all six member money POSTs.
- `rust/tests/coordinator_c008.rs`: add the full-usage no-terminal fixture, durable-row projection helper, and cancellation regression asserting cache, reasoning, reported, and cache-status fields.
- `rust/tests/public_site_models.rs`: add the comparison offering-membership change regression with an unchanged selected pair.
- `rust/tests/status_command.rs`: extend the integration-profile conditional test with malformed, weak, wildcard, list, and multiple-header cases.
- `rust/tests/billing_payments.rs`: add the accounting-enabled administrator account-page and member-write role regression.
- `tests/tooling/test_public_page_validators.py`: pin the comparison option-vocabulary markers alongside the presentation-revision and validator guards.
- `architecture/deep-dive-billing.md` and `docs/api-reference.md`: document the member-only panel and `403` write boundary.

Not implemented by this milestone: changing runtime or transport ceilings, adding schema or migrations, adding configuration leaves, routes, dependencies, or protocol surfaces, changing settlement policy or ledger math, reopening closed historical closures or retained M009 evidence, changing accepted ADRs, or modifying `scripts/qualification_sbc.py`.

## 4. Verification executed

### Commands run

```bash
cargo fmt --manifest-path rust/Cargo.toml --all -- --check
cargo clippy --manifest-path rust/Cargo.toml --workspace --all-targets -- -D warnings
cargo check --manifest-path rust/Cargo.toml --workspace --all-targets --no-default-features
cargo clippy --manifest-path rust/Cargo.toml --workspace --all-targets --no-default-features -- -D warnings
cargo test --manifest-path rust/Cargo.toml --test coordinator_c008 -- --test-threads=1
cargo test --manifest-path rust/Cargo.toml --test coordinator_c009 -- --test-threads=1
cargo test --manifest-path rust/Cargo.toml --test public_site_models -- --test-threads=1
cargo test --manifest-path rust/Cargo.toml --test status_command -- --test-threads=1
cargo test --manifest-path rust/Cargo.toml --test billing_payments -- --test-threads=1
cargo test --manifest-path rust/Cargo.toml --test runtime_lifecycle_r005 -- --test-threads=1
cargo test --manifest-path rust/Cargo.toml --lib -- --test-threads=1 apply_usage_fields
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
- Focused regressions: pass — `coordinator_c008` 36 passed; `coordinator_c009` 17 passed; `public_site_models` 30 passed; `status_command` 16 passed; `billing_payments` 10 passed; `runtime_lifecycle_r005` 14 passed; library `apply_usage_fields` unit tests 2 passed.
- Full serial Rust workspace suite: pass — 2,297 passed, 0 failed, 64 ignored across 139 test binaries; exit code 0.
- `uv run ruff format --check scripts/ tests/tooling/`: pass — 126 files already formatted.
- `uv run ruff check scripts/ tests/tooling/`: pass — all checks passed.
- `uv run pyright scripts/`: pass — 0 errors, 0 warnings, 0 informations.
- `uv run pytest tests/tooling/ -q --tb=short --maxfail=1`: pass — 729 passed, 1 skipped.
- `uv run python scripts/validate_release_docs.py`: pass — 7 docs checked, version 0.8.3, targets linux-aarch64, linux-x86_64, and macos-arm64.
- `git diff --check`: pass.
- Historical preservation: `git diff` shows no change to historical closure records, retained M009 evidence JSON, accepted ADRs, or `scripts/qualification_sbc.py`.
- Live PostgreSQL checks: not run — no shared SQL, coordination SQL, schema, migration, or checksum changed in this corrective.

## 5. Invariant review

- **Streaming terminal ownership and settlement:** a stored provider terminal remains authoritative over cancellation; cancellation before terminal evidence still records `ClientCancelled`/`Interrupted`; settlement still posts only for `Completed` logical requests with the existing required-count guard. The shared helper changes durable usage facts only, not outcome selection or settlement gating.
- **Usage folding semantics:** `apply_usage_fields` applies the same bounded values and field semantics previously used by terminal success; `None` usage keeps the existing `not_reported`/`unknown_format` behavior of each constructor; no token value is fabricated or unbounded. Cache write falls back to cache creation, and every field is saturated through `bounded_i64`.
- **Public page independence and validators:** public pages stay visitor-independent and server-rendered; the comparison validator folds every rendered option identifier and percent-encoded value in addition to the selected pair, facts, and benchmarks, with no session or per-request state. Rendered HTML and response shapes are unchanged, and `PUBLIC_PRESENTATION_REVISION` matches the normalized presentation sources.
- **Strict conditional semantics:** only one quoted tag with an optional single `W/`, or `*`, matches; every comma-separated item and every `If-None-Match` header line is examined; malformed input is ignored rather than producing a stale `304`. Integration-profile and public-page behavior share this one comparator.
- **Member money surfaces:** the member billing panel is member-only; all six member money POSTs validate CSRF first, then require `session.role == "member"`; the account identity stays session-derived and no form field selects an account. Member reads and writes retain their existing behavior and transactions; administrators keep `/admin/billing`.
- **Scope and immutability:** no schema, migration, checksum, configuration leaf, route, method, wire codec, dependency, runtime flavour, transport ceiling, provider architecture, settlement policy, capacity claim, accepted ADR, historical closure, retained M009 evidence JSON, or `scripts/qualification_sbc.py` change.

## 6. Failure and recovery review

- **Streaming usage fold:** cancellation and drop still hand one retained finalization command to the supervisor; the fold now writes every observed usage field before handoff. A stored terminal still bypasses the midstream fold, so completion and settlement behavior remain exactly as before, and a cancellation without usage keeps its existing defaults.
- **Comparison validator:** folding remains request-local and deterministic; no cache, lock, or read acquisition changed. A changed offering membership or order yields a different validator and revalidation rather than a stale `304`; an unchanged offering keeps its validator.
- **Integration-profile conditional GET:** malformed or non-matching validators serve the full `200` profile with the stable current ETag and cache headers; a matching weak/strong tag or `*` returns a bodiless `304` with the same headers. No authentication, body generation, or secret-free response shape changed.
- **Member role checks:** CSRF is validated before the role gate, so an invalid or missing token still receives `403 Invalid request token.`; a valid non-member request receives `403 Member access required.` before any ledger, consent, or settings write. The administrator account page skips the role-filtered spend-preference query that caused the accounting-enabled `503`. Member requests keep the existing session-scoped transaction behavior.
- **Restart and contention:** no durable schema or process state changed; existing WAL, SQLite/PostgreSQL, and restart behavior are unaffected.

## 7. Migration and compatibility review

No schema, migration, baseline, checksum, manifest, configuration leaf, dependency, route, method, codec, runtime flavour, or transport ceiling changed; SQLite head v90 and PostgreSQL head v91 remain. Behavioral corrections are strictly at documented boundaries: a cancelled, interrupted, or midstream-failed stream now records every observed usage fact the terminal path already recorded; comparison-page ETags change because the validator folds the complete published option vocabulary and the presentation revision changed, and clients revalidate normally; malformed integration-profile validators now receive the full `200` response while `*` follows HTTP conditional semantics; and administrator sessions lose the member billing panel and receive `403` from member money writes instead of creating member-shaped rows or degraded responses. Member behavior is unchanged. Rollback removes the four repairs, their tests, and the planning records with no persistent-data consequence.

## 8. Security review

- No authentication, session issuance, authorization scope, or public-route behavior changed. The member role gate narrows non-member write access to the member money surface, runs after CSRF validation, and leaves administrators with `/admin/billing`; member sessions remain self-scoped from the session identity.
- The comparison validator remains request-independent and folds only rendered stored-state inputs; no session or per-request state enters an ETag, and no template, response shape, script, asset, or content security policy changed.
- The integration profile remains authenticated and deterministic with the same secret-free body; the strict shared comparator refuses malformed validators rather than returning a stale `304`, and the header-construction failure falls back to the existing secret-free `503`.
- No credential, prompt, request body, or secret enters persistence, logs, diagnostics, or documentation. No PostgreSQL connection or DSN was used in this cycle.

## 9. Documentation and operations

- `plans/implementation/public-production/031-stream-usage-comparison-validator-conditional-etag-and-member-billing-role-corrective.md` declares `implemented`.
- `plans/subsystems/public-production-roadmap.md` adds the M031 body, marks public-production M031 closed with this closure link, adds the closure note, and keeps the roadmap closed.
- `plans/registry.md` records public-production M031 implemented/closed with this closure link and updates the Public production summary row to M001–M031 closed except M008's recorded condition.
- `tests/tooling/test_closure_record_citations.py` registers this record in `CLOSURE_RECORDS`.
- `architecture/deep-dive-billing.md` and `docs/api-reference.md` document the member-only panel and `403` member-write boundary.
- `tests/tooling/test_public_page_validators.py` pins the comparison option-vocabulary markers and keeps the presentation-revision check green.
- No operator-facing configuration leaf or operational procedure changed.

## 10. Unresolved findings

| Severity | Finding | Impact | Required action |
|---|---|---|---|
| low | No live PostgreSQL cluster was run in this cycle; the URL-gated PostgreSQL suites remain environment-dependent and appear as ignored in the plain full Rust suite. | The cycle changed no shared SQL, coordination SQL, schema, migration, or checksum, so live-backend verification was not required for correctness here; live coverage outside this cycle still depends on a supplied disposable service. | Run the URL-gated PostgreSQL suites where a disposable service is available and treat any mismatch as a new finding with its own evidence. |
| low | Fresh qualification output was not produced; this cycle made no capacity claim and reran no qualification matrix. | Retained qualification evidence remains historical and unchanged. | Run a qualification cycle when fresh measured evidence is required; keep existing capacity claims unchanged until then. |

No critical or high finding is open. No corrective plan is named or open.

## 11. Roadmap disposition

Milestone closed. `public-production` M031 is implemented and closed: terminal, midstream-error, and cancellation/drop streaming folds share one bounded usage-field helper so a cancelled stream records every observed cache, reasoning, and reported counter; the comparison validator folds the complete published-model option vocabulary and the presentation revision is recomputed; the authenticated integration profile uses the strict shared conditional ETag matcher with weak-tag, list, multi-line, wildcard, and malformed-validator coverage; and the member billing panel and all six member money POSTs require a member session while an administrator keeps the console and `/admin/billing`. Focused and full repository gates pass. No schema, migration, configuration, dependency, route, runtime, transport-ceiling, provider, settlement-policy, capacity-claim, historical-closure/evidence, accepted-ADR, or `scripts/qualification_sbc.py` change landed; the roadmap remains closed.

## 12. Registry updates

Applied in the same change set as this record:

- `plans/implementation/public-production/031-stream-usage-comparison-validator-conditional-etag-and-member-billing-role-corrective.md` declares `implemented`.
- `plans/subsystems/public-production-roadmap.md` marks public-production M031 closed with this closure link, the M031 body, the closure note, and the closed roadmap status.
- `plans/registry.md` records public-production M031 as implemented with this closure link and updates the Public production summary row.
- `tests/tooling/test_closure_record_citations.py` includes this record in `CLOSURE_RECORDS`.
