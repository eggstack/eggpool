# Deployment and Packaging M012 — Dependency advisory and upstream pin alignment corrective

Status: implemented

Repository baseline: `b2560b21` on `main`

Source roadmap: `plans/subsystems/deployment-packaging-roadmap.md#12-milestone-status`

Original plan and closure context: `plans/implementation/deployment-packaging/009-dependency-advisory-remediation.md`; `plans/closure/deployment-packaging/009-status.md`; `plans/implementation/deployment-packaging/008-ci-dependency-lock-discipline.md`; `plans/closure/deployment-packaging/008-status.md`.

Related planning: `plans/subsystems/provider-transport-roadmap.md`; `plans/implementation/provider-oauth/001-oauth-credential-lifecycle-and-dispatch.md` (the `eggpass-auth` candidate).

Long-term requirements: `plans/000-long-term-specification.md`; `plans/002-long-term-roadmap.md`; `plans/003-planning-process.md`.

Applicable ADRs: none required. Exact dependency selection stays Cargo-owned and no runtime boundary, auth semantic, or generation ownership changes.

Primary class: infrastructure.

## 1. Objective

Restore the RustSec dependency gate for a newly published advisory that has a fixed release, and align EggPool's exact `eggfetch-core` pin with the published release that the rest of the ecosystem resolves, using only a lockfile update plus the exact pin and its documentation. No runtime, wire, config, or database behavior changes.

## 2. Why this milestone is ready

The advisory is published, a fixed crate release exists, and the resolution is a single-crate lockfile edit. No ADR threshold is crossed: the dependency identity (`eggfetch-core`), its feature profile (`native-http1`, `tls-rustls`), and its integration surface are unchanged.

Evidence:

- `RUSTSEC-2026-0620` (Scalar Multiplication Arithmetic Bug in AVX-512 Backend) affects `curve25519-dalek 5.0.0`, reached through `ed25519-dalek 3.0.0` → `russh 0.62.7` → `eggress-transport-ssh 1.0.12`.
- `curve25519-dalek 5.1.0` was published 2026-11-29; `ed25519-dalek 3.0.0` requires `^5.0.0`, so the fix needs no Eggress or russh change.
- `cargo update --manifest-path rust/Cargo.toml -p curve25519-dalek --precise 5.1.0 --dry-run` reports exactly one change: `curve25519-dalek v5.0.0 -> v5.1.0`, with no other movement.
- `eggfetch-core 0.4.1` was published 2026-11-24. Its `src/` is byte-identical to 0.4.0; only `Cargo.toml`, `README.md`, `.cargo_vcs_info.json`, and the test files differ.
- `eggfetch-http-connect 0.2.2` in the lock comes from Eggress (`eggress-protocol-http 1.0.12`), not from Eggfetch; EggPool never enables Eggfetch's `proxy` feature, so the Eggfetch upgrade must not introduce a second copy of that crate.
- `eggpass-auth 0.1.1`, the EggPool OAuth candidate, requires `eggfetch-core ^0.4.0` with `native-http1` + `tls-rustls`; EggPass's committed lockfile resolves `0.4.0`.

Upstream coordination: https://github.com/eggstack/eggfetch/issues/35, opened against `eggstack/eggfetch`, which owns the crate. Planning mirror: https://github.com/eggstack/eggplan/issues/1 (that repository does not consume Eggfetch and implies no change there).

## 3. Current implementation evidence

Pins and graph at baseline:

- `rust/Cargo.toml` — `eggfetch-core =0.4.0` with `native-http1`, `tls-rustls`; `eggserve-server =0.4.0` with `tower`; `eggserve-primitives =0.2.2`; `eggress-*` exact `=1.0.12`.
- `rust/Cargo.lock` — exactly one `eggfetch-core` entry (0.4.0) and one `curve25519-dalek` entry (5.0.0); no `url`, `idna`, `icu_properties`, or `dashmap`.
- `rust/src/providers/transport.rs` — the transport uses `Client::execute_http_body`, maps typed `TransportFailureKind`, and supplies an Eggress-backed `Dialer`.

Audit state at baseline:

- Scheduled `Dependency audit` run `46451885345` (2026-11-30T15:34:31Z, `main`, `b2560b21`) failed on `RUSTSEC-2026-0620`.
- Local `cargo deny --manifest-path rust/Cargo.toml --config deny.toml check` reports `advisories FAILED, bans ok, licenses ok, sources ok` with the same advisory.
- `deny.toml` carries three time-boxed ignores (`RUSTSEC-2023-0071`, `RUSTSEC-2026-0492`, `RUSTSEC-2026-0495`), all reachable only through the pinned Eggress 1.0.12 SSH stack. `RUSTSEC-2026-0620` is not among them and must not be added: unlike those three, a fixed release is already available.

Documentation drift found at baseline (the pin text, not the release history):

| Path | Statement at baseline | Correction |
|---|---|---|
| `AGENTS.md:154` | provider transport exact-pinned to `eggfetch-core =0.4.0` | name `=0.4.1` |
| `architecture/deep-dive-providers.md:149` | exact-pinned `eggfetch-core =0.4.0` | name `=0.4.1` |
| `architecture/deep-dive-providers.md:329` | "Eggfetch 0.2.2's typed `TransportFailureKind`" | name the current pin; keep 0.2.2 only as history if a history sentence is kept |
| `architecture/deep-dive-providers.md:180-186` | `eggpass-auth` shares "the same Eggfetch 0.4.0 pair" | restate against the aligned version |
| `architecture/deep-dive-core.md:91-92` | Eggress `1.0.11` family; `eggfetch-core =0.4.0` | Eggress `1.0.12`; `eggfetch-core =0.4.1` |
| `architecture/overview.md:300,563` | `eggfetch-core` 0.4.0 | `0.4.1` |
| `.opencode/skills/architecture/SKILL.md:55` | exact-pinned `eggfetch-core =0.4.0` | `=0.4.1` |
| `.opencode/skills/development/SKILL.md:239` | "requires exact `eggfetch-core =0.2.2`" | `=0.4.1`; this line is two releases stale |

Historical statements about what the 0.4.0 release *contained* (the `proxy` narrowing, the URL-free builders) stay accurate and must not be rewritten; only statements about the current pin change.

Findings recorded but not answered by this milestone:

- `eggserve-server 0.5.0` is published (2026-10-22) with substantial internal churn and requires `eggserve-primitives 0.2.3`, while EggPool pins `=0.2.2`. Deferred: a server-transport upgrade is not a corrective, and the downstream HTTP/1 surface is stable.
- `AGENTS.md` and `plans/registry.md` (M008) state that no advisory exception is acceptable, while `deny.toml` carries three. This is a governance decision, not a code fix; this milestone records the conflict and does not edit a closed plan.
- EggPass's reverse-tunnel agent flow (`epagent1` ticket, `POST /v1/eggpool/enroll`, mTLS enrollment) has no EggPool implementation: no `eggress-protocol-reverse` dependency, no enrollment route, no ticket parser, no agent configuration. That is an unimplemented feature, not a corrective, and is out of scope here.

## 4. Invariants that must not regress

- Exact pins stay exact. Do not widen `=0.4.1` to a caret range.
- The provider transport keeps only `native-http1` + `tls-rustls`. Do not add the `http1` alias, `high-level-url`, `logical-retry`, `redirects`, `basic-auth`, or `proxy`.
- No advisory ignore is added for an advisory that has a fixed release. The RustSec gate stays authoritative.
- The declared MSRV stays 1.89; the upgrade must not raise it.
- No runtime, wire, routing, config, dashboard, or persistence behavior changes. This is a lockfile and documentation milestone.
- `--no-default-features` still compiles and still rejects SSH proxy configuration with `TransportError::ProxyConfiguration`.
- Planning docs stay secret-free.

## 5. Scope

### In scope

- `rust/Cargo.lock`: `curve25519-dalek` 5.0.0 → 5.1.0, with no other package movement.
- `rust/Cargo.toml` and `rust/Cargo.lock`: `eggfetch-core` `=0.4.0` → `=0.4.1`, single resolved version.
- Documentation corrections in the table above.
- Verification that EggPass resolves the same `eggfetch-core` version after its own lockfile update (cross-repo observation only; no EggPass commit is authored here).
- Registry and roadmap status updates for M012.

### Explicitly out of scope

- Adopting `eggpass-auth` or any OAuth account path (ADR-0012 remains unaccepted).
- `eggserve-server 0.5.0` and `eggserve-primitives 0.2.3`.
- The three existing Russh/RSA ignores and any change to the advisory policy prose.
- Implementing the EggPass reverse-tunnel server half.
- Any EggPass repository change, release, or publication.
- `cargo install`, binary replacement, or deployment.

## 6. Required production changes

1. Lockfile: update `curve25519-dalek` to 5.1.0 only. If Cargo resolves a second copy of any affected crate or moves an unrelated package, stop and re-scope.
2. Manifest and lockfile: edit the `eggfetch-core` exact pin to `=0.4.1` first, then refresh the lock. A `cargo update --precise 0.4.1` against the old `=0.4.0` pin fails by design (`failed to select a version`), so the manifest edit must precede it. Confirm `cargo tree -i eggfetch-core` shows one version and that its enabled features are exactly `native-http1` and `tls-rustls` (plus their transitive slices).
3. Documentation: apply the corrections in §3. Keep 0.4.0 release-content statements intact as history.
4. Governance record: add the M012 row to the roadmap milestone table and register the plan in `plans/registry.md`. Do not edit `AGENTS.md`'s advisory sentence or closed M008 text.

## 7. Ordered work packages

### Work package A — Resolve RUSTSEC-2026-0620 without an ignore

Intent: return the audit to green using the published fixed release.

Changes: `cargo update --manifest-path rust/Cargo.toml -p curve25519-dalek --precise 5.1.0`; review the resulting diff and confirm no other package moved.

Acceptance evidence: `cargo deny --manifest-path rust/Cargo.toml --config deny.toml check` reports `advisories ok, bans ok, licenses ok, sources ok`; `deny.toml` is unchanged; `git diff rust/Cargo.lock` shows only the expected entries.

### Work package B — Align the Eggfetch pin with the shared release

Intent: move EggPool from 0.4.0 to 0.4.1 so both consumers can sit on one version, with no behavioral delta.

Changes: set `eggfetch-core = { version = "=0.4.1", default-features = false, features = ["native-http1", "tls-rustls"] }` in the manifest first, then refresh the lock with `cargo update -p eggfetch-core` (not `--precise` against the stale pin).

Acceptance evidence: `cargo tree --manifest-path rust/Cargo.toml -i eggfetch-core` lists one `v0.4.1`; `cargo tree -e features` shows no feature beyond the selected pair; the workspace compiles under default and no-default.

### Work package C — Correct the pin documentation

Intent: remove the stale `0.2.2` claim and make every pin statement name the resolved version.

Changes: the eight sites in §3, plus the adjacent Eggress `1.0.11` → `1.0.12` correction in `architecture/deep-dive-core.md`.

Acceptance evidence: `grep -rn 'eggfetch-core =0.2.2\|eggfetch-core =0.4.0\|eggfetch-core` 0.4.0'` over `AGENTS.md`, `architecture/`, and `.opencode/skills/` returns only deliberate historical statements; `uv run python scripts/validate_release_docs.py` still passes if any release-facing file changed.

### Work package D — Close the upstream coordination loop

Intent: make the shared-baseline request explicit to the crate owner and keep the cross-repo alignment visible.

Changes: the request is opened at https://github.com/eggstack/eggfetch/issues/35, with a planning mirror at https://github.com/eggstack/eggplan/issues/1. Record any upstream response in this plan's closure record. Separately confirm that EggPass's `eggpass-auth` dependency can resolve `0.4.1`, without editing the EggPass repository here. A dry run in the EggPass worktree (`cargo update -p eggfetch-core --precise 0.4.1 --dry-run`) moves `eggfetch-core 0.4.0 -> 0.4.1` and `eggfetch-http-connect 0.4.0 -> 0.4.1` with no other movement, so alignment there is a two-crate lockfile edit.

Acceptance evidence: both issue links are cited in the closure record; the cross-repo version observation is recorded as a statement with the command used.

### Work package E — Verification and record

Intent: prove no behavior moved.

Changes: run the full command set in §11; write the closure record.

Acceptance evidence: every command in §11 recorded with its actual result; the closure record names the two dependency versions and the audit outcome.

## 8. Failure, cancellation, restart, contention semantics

Not applicable at runtime: the milestone changes no running code path. Build-time failure handling is defined by the stop conditions: an unintended second resolution, a feature-profile change, or an MSRV bump stops the milestone rather than being worked around.

## 9. Compatibility and migration

No config, database, or wire migration. The lockfile change affects only build inputs. Existing binaries and stored state are untouched. The two dependency upgrades are patch releases on the selected lines; if either proves to require a source change beyond the pin, the milestone stops rather than absorbing a code change.

## 10. Required tests

- Full default workspace suite: `cargo test --manifest-path rust/Cargo.toml --workspace --all-targets -- --test-threads=1`.
- No-default serial suite: `cargo test --manifest-path rust/Cargo.toml --workspace --all-targets --no-default-features -- --test-threads=1`.
- Transport-focused coverage that exercises the Eggfetch seam, including `wire_extraction_contract` and `wire_kernel_boundary` only if `rust/src/wire/` was touched (it must not be).
- Dependency audit and duplicate/feature inspection (§11).

No new test is required for a pin change; the existing suites are the regression evidence. If a suite fails, treat it as a stop condition, not as a test to adjust.

## 11. Required verification commands

```bash
cargo update --manifest-path rust/Cargo.toml -p curve25519-dalek --precise 5.1.0
# Edit the eggfetch-core pin in rust/Cargo.toml to =0.4.1 before this step.
cargo update --manifest-path rust/Cargo.toml -p eggfetch-core
cargo tree --manifest-path rust/Cargo.toml -i eggfetch-core
cargo tree --manifest-path rust/Cargo.toml -i curve25519-dalek
cargo deny --manifest-path rust/Cargo.toml --config deny.toml check
cargo fmt --manifest-path rust/Cargo.toml --all -- --check
cargo clippy --manifest-path rust/Cargo.toml --workspace --all-targets -- -D warnings
cargo check --manifest-path rust/Cargo.toml --workspace --all-targets --no-default-features
cargo clippy --manifest-path rust/Cargo.toml --workspace --all-targets --no-default-features -- -D warnings
cargo test --manifest-path rust/Cargo.toml --workspace --all-targets -- --test-threads=1
cargo test --manifest-path rust/Cargo.toml --workspace --all-targets --no-default-features -- --test-threads=1
cargo build --manifest-path rust/Cargo.toml --locked --release
uv run python scripts/validate_release_docs.py
```

`--config deny.toml` is required: without it the audit silently uses the wrong configuration.

## 12. Documentation updates

The §3 table, plus this plan and its registry/roadmap rows. No operator-facing documentation changes: no config key, endpoint, or CLI surface moves.

## 13. Acceptance criteria

- `cargo deny` passes with `deny.toml` byte-identical to the baseline.
- Exactly one `eggfetch-core 0.4.1` and one `curve25519-dalek 5.1.0` in the graph.
- `eggfetch-core` features are still exactly `native-http1` + `tls-rustls`.
- Default and no-default serial suites, Clippy with `-D warnings`, and the locked release build pass.
- The stale pin statements are corrected without rewriting release history.
- Upstream issue #35 is cited, and the cross-repo version observation is recorded.
- No advisory ignore is added.

## 14. Stop conditions

Stop if:

- the `curve25519-dalek` update requires a Rust version above 1.89, or pulls a second copy of `curve25519-dalek`, `ed25519-dalek`, `russh`, or `ssh-key`;
- the `eggfetch-core` update resolves anything other than one version, or changes the enabled feature set;
- either upgrade requires a source change outside the pin and its documentation;
- any test suite regresses in a way that is not explained by the pin change;
- the fix would require adding an advisory ignore.

Do not proceed by adding an ignore, by disabling the `ssh` feature, by vendoring, or by widening the pin.

## 15. Closure evidence required

Record: the resolved versions and their diff; the exact `cargo deny` verdict; `cargo tree` output proving a single version and the feature set; the full command results, labeled local or CI truthfully; the documentation diff summary; the upstream issue link and any response; the cross-repo `eggpass-auth`/Eggfetch version observation with the command used; and a disposition for the deferred findings (`eggserve-server 0.5.0`, the M008 policy conflict, the EggPass tunnel gap).

## 16. Handoff notes

This milestone is deliberately narrow. Do not combine it with the `eggserve-server` upgrade, the `eggpass-auth` adoption, or the reverse-tunnel feature: each needs its own decision record. Do not edit closed plans or `AGENTS.md`'s advisory sentence; if the policy conflict is to be resolved, it is a separate governance change with maintainer sign-off. Rust tests run serial. Do not commit or push as part of planning work.
