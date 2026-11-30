# Deployment and Packaging Milestone M012 — Closure Status

Status: closed

Source implementation plan:

- `plans/implementation/deployment-packaging/012-dependency-advisory-and-upstream-alignment-corrective.md`

Source subsystem roadmap:

- `plans/subsystems/deployment-packaging-roadmap.md#12-milestone-status`

Repository baseline reviewed: `b2560b21`.

Implementation commits or pull requests:

- `2bc79940` — restore the dependency audit and align the eggfetch pin; pushed to `main`.

## 1. Executive finding

`RUSTSEC-2026-0620` is resolved by the published fixed release `curve25519-dalek 5.1.0`, and EggPool's exact `eggfetch-core` pin is aligned to `0.4.1` with its resolved feature profile unchanged. No advisory ignore was added, `deny.toml` is unchanged, and no runtime, wire, routing, config, or persistence behavior moved. The milestone is a two-entry lockfile move plus the exact pin and its documentation.

## 2. Requirement-to-evidence matrix

| Requirement | Evidence | Result | Notes |
|---|---|---|---|
| Resolve `RUSTSEC-2026-0620` without an ignore | `cargo deny --manifest-path rust/Cargo.toml --config deny.toml check` → `advisories ok, bans ok, licenses ok, sources ok` | pass | `deny.toml` has no diff and is absent from `git status`. |
| Exactly one `curve25519-dalek` | `cargo update -p curve25519-dalek --precise 5.1.0`; `git diff rust/Cargo.lock`; `cargo tree -i curve25519-dalek` | pass | 5.0.0 → 5.1.0, checksum `b5eed333…` → `94c1aa5a…`; one resolved version. |
| Exactly one `eggfetch-core` at the shared release | `cargo tree -i eggfetch-core` | pass | One `eggfetch-core v0.4.1`, a direct `eggpool v0.8.3` dependency. |
| Unchanged Eggfetch feature profile | `cargo tree -e features -i eggfetch-core` | pass | Resolves `native-http1` (→ `transport-http1`, `standard-route`, `advanced-routing`) and `tls-rustls` (→ `hyper-rustls`); no other family. |
| No second `eggfetch-http-connect` | `cargo tree -i eggfetch-http-connect` | pass | Still one `0.2.2` reached only through `eggress-protocol-http 1.0.12`. |
| MSRV stays 1.89 | Published crate metadata | pass | `curve25519-dalek 5.1.0` declares `rust-version = 1.85.0`; `eggfetch-core 0.4.1` declares `1.89`, matching `rust/Cargo.toml`. |
| Stale pin documentation corrected | Repo-wide grep for `eggfetch-core =0.2.2`, `=0.4.0`, and ``eggfetch-core` 0.4.0` | pass | Only deliberate release history and the true `^0.4.0` requirement remain. |
| Full verification matrix | §4 | pass | Every stage exited 0. |

## 3. Production implementation evidence

`rust/Cargo.lock` moved exactly two entries and nothing else (8 changed lines):

- `curve25519-dalek` 5.0.0 → 5.1.0 (checksum `b5eed333089e2e1c1ac8c6c0398e5e2497b4c9926ca6d0365ed1e099afa5bc23` → `94c1aa5a9b7626ed65ac0cf5ea9d4f1547af89017fbac20bd4de40022fff516f`).
- `eggfetch-core` 0.4.0 → 0.4.1 (checksum `db5ee3c2312c08942874fbc4b44d91c4ef674f19fb5e9d6edd1281c94225f65e` → `0ce3da6bdaaeb29fc3f3f951f910429c5d83b5a9396b39da4f56292ec370dbe7`).

`rust/Cargo.toml` still pins exactly: `eggfetch-core = { version = "=0.4.1", default-features = false, features = ["native-http1", "tls-rustls"] }`. The manifest edit preceded the lock refresh because `cargo update --precise 0.4.1` cannot select against a stale `=0.4.0` requirement.

No source behavior changed. The only `rust/src/` edit is the module doc comment in `rust/src/providers/transport.rs`, which named `0.4.0`; it now names `0.4.1`.

## 4. Verification executed

### Commands run

```bash
cargo update --manifest-path rust/Cargo.toml -p curve25519-dalek --precise 5.1.0
# rust/Cargo.toml edited to =0.4.1 before the next command
cargo update --manifest-path rust/Cargo.toml -p eggfetch-core
cargo tree --manifest-path rust/Cargo.toml -i eggfetch-core
cargo tree --manifest-path rust/Cargo.toml -i curve25519-dalek
cargo tree --manifest-path rust/Cargo.toml -i eggfetch-http-connect
cargo tree --manifest-path rust/Cargo.toml -e features -i eggfetch-core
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

### Results

- `cargo deny`: `advisories ok, bans ok, licenses ok, sources ok` (the existing duplicate-version warnings remain warnings).
- `cargo fmt --check`: exit 0.
- Default Clippy with `-D warnings`: exit 0. No-default check: exit 0. No-default Clippy: exit 0.
- Default serial workspace suite: exit 0. No-default serial workspace suite: exit 0. The retained log contains no `test result: FAILED` line and no failed test line. The observed test-binary summaries report 2,553 passed, 0 failed, 4 ignored; because the log is read in pages, that summary count is a lower bound (page boundaries can clip a line), and the exit codes remain the gate. The suites were run once, before the final documentation-only edits below; neither edit touches a compiled input.
- `cargo build --locked --release`: exit 0 (`release` profile finished in 1m 10s), which is also the lockfile-consistency check.
- `scripts/validate_release_docs.py`: `status: pass`, `docs_checked: 7`, `production_release: 0.8.3`.
- Hosted `Dependency audit` run [`46473144556`](https://github.com/eggstack/eggpool/actions/runs/46473144556) on `2bc79940` completed successfully in 31s, so the scheduled gate that failed at baseline is green on `main`. The local matrix above was executed before the commit against the same working-tree content.
- Cross-repo observation (EggPass worktree, no repository change): `cargo update -p eggfetch-core --precise 0.4.1 --dry-run` moves `eggfetch-core 0.4.0 → 0.4.1` and `eggfetch-http-connect 0.4.0 → 0.4.1` and writes no lockfile. EggPass alignment is therefore a two-crate lockfile edit on its side.

## 5. Invariant review

- Exact pins stay exact: `=0.4.1` is an exact requirement, not a caret range.
- Feature profile unchanged: only `native-http1` and `tls-rustls` are selected, with their transitive slices; no `http1` alias, high-level URL, retry, redirect, Basic-auth, proxy, HTTP/2/3, compression, native-roots, JSON, cookie, or multipart feature.
- No advisory ignore: `deny.toml` is byte-identical; `RUSTSEC-2026-0620` is fixed rather than suppressed. The three time-boxed Russh/RSA ignores are untouched.
- Declared MSRV stays 1.89 and is not raised by either release.
- No runtime, wire, routing, config, dashboard, or persistence behavior change; the only `rust/src/` diff is a doc comment.
- `--no-default-features` compiles, lints, and tests; the SSH rejection path is unaffected because neither upgrade touches `eggress-outbound` or the `ssh` capability.
- Planning docs stay secret-free.

## 6. Failure and recovery review

Not applicable at runtime: the milestone changes no running code path. The build-time stop conditions were honored — no second resolution of any affected crate appeared, no feature-family change occurred, and no source change was needed. A failed verification stage would have been a stop condition rather than a test adjustment; none failed.

## 7. Migration and compatibility review

No schema, database, config, backup-format, or wire migration. Existing binaries and stored state are untouched. Both releases are patch updates on their selected lines. Downstream clients are unaffected because no route, status code, or body shape moved.

## 8. Security review

The audit failure was an AVX-512 scalar-multiplication bug in `curve25519-dalek 5.0.0` reached through `ed25519-dalek 3.0.0` → `russh 0.62.7` → `eggress-transport-ssh 1.0.12`; it is resolved by the published fix rather than by widening an exception. No credential, key, ticket, account identifier, prompt, or raw body appears in the lockfile diff, the documentation diff, or this record. The SSH capability and its trust behavior are unchanged.

## 9. Documentation and operations

Fourteen pin-text corrections across nine files, with release-content history preserved verbatim:

- `AGENTS.md`, `.opencode/skills/architecture/SKILL.md`, `.opencode/skills/development/SKILL.md`: `eggfetch-core` pin text to `=0.4.1`.
- `architecture/deep-dive-core.md`: Eggress family to `1.0.12` and `eggfetch-core` to `=0.4.1`.
- `architecture/overview.md`: two current-pin `eggfetch-core` mentions and one stale `Eggress 1.0.11` token.
- `architecture/deep-dive-providers.md`: the current pin, the `eggpass-auth` paragraph restated against the real `^0.4.0` requirement, and the stale typed-failure claim. The 0.4.0 `proxy`-narrowing and URL-free-builder sentences stay as release history.
- `rust/DEVELOPMENT.md` and `rust/src/providers/transport.rs`: the two stale `0.2.2`/`0.4.0` tokens found outside the plan's §3 table.
- `.opencode/skills/documentation/SKILL.md`: the second stale `Eggress 1.0.11` token, found by the independent audit.

The three files outside the plan's §3 table are disclosed here as additional same-class corrections, not as plan scope. No operator-facing documentation changed: no config key, endpoint, or CLI surface moved.

## 10. Unresolved findings

| Severity | Finding | Impact | Required action |
|---|---|---|---|
| low | `eggserve-server 0.5.0` / `eggserve-primitives 0.2.3` deferred | None for this corrective; downstream HTTP/1 surface is stable | Separate server-transport upgrade decision. |
| low | `AGENTS.md`/`M008` "no advisory exception" conflicts with `deny.toml`'s three time-boxed ignores | Governance ambiguity, unchanged by this milestone | Separate governance change with maintainer sign-off. |
| low | EggPass reverse-tunnel agent flow has no EggPool implementation | A feature gap, not a regression | Own plan and ADR; out of scope here. |
| low | EggPass's committed lockfile still resolves `eggfetch-core 0.4.0` | Cross-repo version skew until EggPass updates | Two-crate lockfile edit on the EggPass side, observed by dry run only. |
| low | Two stale `Eggress 1.0.11` tokens and two stale `eggfetch` tokens existed outside the plan's table | Documentation drift only | Corrected here and disclosed; no further action. |

## 11. Roadmap disposition

Milestone closed. The dependency gate is green, the two exact pins are aligned with the ecosystem release, and the documentation names the resolved versions. No next milestone in this subsystem depends on M012: M010 stays proposed and M011 stays blocked on an accepted dependency/ownership ADR plus a safe async-restart rollback composition. No successor is registered.

## 12. Registry updates

`plans/registry.md` moves M012 from the dependency-ready table to recently closed and updates the subsystem summary; `plans/subsystems/deployment-packaging-roadmap.md` records M012 as closed with this record; the implementation plan status moves to `implemented`. Applied in the same change set.
