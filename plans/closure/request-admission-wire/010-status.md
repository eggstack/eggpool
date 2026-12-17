# Request Admission and Wire Milestone 10 — Closure Status

Status: closed

Source implementation plan:

- `plans/implementation/request-admission-wire/010-provider-family-identity-and-surface-vocabulary-disposition.md`

Source subsystem roadmap:

- `plans/subsystems/request-admission-wire-roadmap.md#12-milestone-status`

Repository baseline reviewed: `3ac4f8b8bc77f1907418eafa52209cce2abc3394`

Implementation commits or pull requests:

- No commit. The change set is uncommitted on branch `feat/routing-exposure-provider-family-correction`, created from `3ac4f8b8`.

## 1. Executive finding

Both provider-family facts are now recorded and guarded. `providers.<id>.kind`
stays parseable, is documented as reserved, and cannot gain a behavioral
reader without failing a guard. The Gemini surface question was refuted in
part at implementation time: the bundled `gemini-native` profile declares both
surfaces with real path templates, so the configuration vocabulary keeps
accepting them. A rejection attempt was reverted, the plan was revised, and a
named test pins the declarable vocabulary. The kernel is untouched.

## 2. Requirement-to-evidence matrix

| Requirement | Evidence | Result | Notes |
|---|---|---|---|
| `providers.<id>.kind` documented as reserved | `rust/config.example.toml`, `architecture/deep-dive-providers.md` | pass | No behavior change |
| No behavioral reader of `provider_kind` | `tests/tooling/test_config_surface_authority.py::test_provider_kind_has_no_behavioral_reader` | pass | Module allowlist plus a branch regex; wire runtime must keep its presence/length validation |
| Shipped surface vocabulary stays declarable | `rust/tests/operations_o004.rs::bundled_gemini_native_surfaces_stay_declarable` | pass | Declares both Gemini surfaces plus a `model_wire` preference and loads |
| Disposition documented | `architecture/deep-dive-providers.md`, `architecture/deep-dive-transcoder.md` | pass | Declarable advisory candidates, not protocols; request qualification unproven |
| Upstream interface dependency recorded | `architecture/deep-dive-providers.md` paragraph on `native-http1` + `tls-rustls` and the unexecuted custom `Dialer` path | pass | No upstream guarantee claimed |
| Kernel untouched | `wire_kernel_boundary`, `wire_extraction_contract` in the full matrix | pass | No `rust/crates/eggpool-wire/` change |

## 3. Production implementation evidence

- No production code change. The work package that expected one was refuted
  and reverted before verification; the surviving changes are documentation,
  two guards, and one pinning test.
- `provider.kind` is still copied into the wire context at the three
  coordinator call sites and bounded in `wire/runtime.rs`.

## 4. Verification executed

### Commands run

```bash
cargo fmt --manifest-path rust/Cargo.toml --all -- --check
cargo clippy --manifest-path rust/Cargo.toml --workspace --all-targets -- -D warnings
cargo check --manifest-path rust/Cargo.toml --workspace --all-targets --no-default-features
cargo clippy --manifest-path rust/Cargo.toml --workspace --all-targets --no-default-features -- -D warnings
cargo test --manifest-path rust/Cargo.toml --workspace --all-targets -- --test-threads=1
cargo test --manifest-path rust/Cargo.toml --workspace --all-targets --no-default-features -- --test-threads=1
cargo test --manifest-path rust/Cargo.toml --test operations_o004 -- --test-threads=1
uv run ruff format --check scripts/ tests/tooling/
uv run ruff check scripts/ tests/tooling/
uv run pytest tests/tooling/ -q --tb=short
uv run python scripts/validate_release_docs.py
```

### Results

All commands pass locally on macOS arm64; the full matrix recorded 194
`test result: ok` lines with no failures. `operations_o004` passes 25 tests
including the new pinning test. The tooling suite and release-docs validator
pass. No CI run exists yet for this change set.

## 5. Invariant review

- Canonical wire intent and the no-chaining rule are untouched; no codec,
  registry, or adapter changed.
- The kernel stays sans-I/O and EggPool-free; both boundary guards pass.
- A configuration error is still a typed validation failure. This milestone
  adds no new rejection.
- Existing provider configurations load unchanged, including the bundled
  `gemini-native` projection.

## 6. Failure and recovery review

No runtime path changed, so there is no new cancellation, restart, or
contention surface. The guards are test-time only.

## 7. Migration and compatibility review

No migration. No accepted configuration becomes invalid. `providers.<id>.kind`
remains accepted. Removing the field or adding a provider protocol still
requires an ADR.

## 8. Security review

Documentation and test-only changes. No credential, secret, or endpoint
behavior changed.

## 9. Documentation and operations

The providers and transcoder deep dives state the declarable vocabulary, the
`gemini-native` source, and the unproven request path. The config example marks
`kind` reserved. `CHANGELOG.md` carries no entry, because no operator-visible
behavior changed.

## 10. Unresolved findings

| Severity | Finding | Impact | Required action |
|---|---|---|---|
| medium | Whether a declared Gemini surface carries a request to completion is unproven in either direction. | An operator can configure `gemini-native` and no test states what happens next. | The next wire milestone must either qualify it end to end or remove the declarable surface with an ADR. |
| low | The upstream MSRV-on-1.89 claim was not reproduced locally. | The declared floor stays a promise no published job checks (per the upstream reply). | Verify on a 1.89 toolchain before relying on the floor. |
| low | Both guards are textual scans. | An indirect reader through a helper would pass. | Re-read the guards when either field gains a plan. |

## 11. Roadmap disposition

M010 is closed. Adding a provider protocol, or removing a configuration field,
still requires an ADR, and no such decision is registered. No successor is
registered in this subsystem.
