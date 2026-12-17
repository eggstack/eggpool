# Request Admission and Wire Milestone 10 — Provider family identity and surface vocabulary disposition

Status: implemented

Repository baseline: `3ac4f8b8bc77f1907418eafa52209cce2abc3394`

Raised by:

- the 2026-11-30 routing and exposure audit at baseline `3ac4f8b8`
- the upstream reply in [eggfetch#35](https://github.com/eggstack/eggfetch/issues/35#issuecomment-7294022117), which confirms the `native-http1` + `tls-rustls` profile is a supported embedding surface and names the custom `Dialer` path as the one contract that is compile-covered but not executed at that profile

Source roadmap:

- `plans/subsystems/request-admission-wire-roadmap.md#12-milestone-status` (Milestone 10)

Long-term requirements:

- `plans/000-long-term-specification.md` — canonical wire intent, no chained translation, fail closed on ambiguity
- `plans/001-terminology-and-domain-model.md` — provider, account, model, and surface identity
- `plans/002-long-term-roadmap.md` — sustaining work preserves current compatibility

Applicable ADRs:

- None for the bounded dispositions. Making Gemini a supported provider protocol, or removing a public configuration field, requires an ADR first and stops this plan.

Primary class: polish

## 1. Objective

Decide and record the disposition of two provider-family facts that the
runtime carries but cannot act on: the `providers.<id>.kind` configuration
field, and the two Gemini surfaces that exist in the closed wire vocabulary
while `protocols` admits only `openai` and `anthropic`.

## 2. Why this milestone is ready

No dependency on another subsystem. The wire kernel is extracted and frozen
(`eggpool-wire` owns the surface and codec vocabulary), the provider-profile
contract owns model-to-surface hints, and the configuration validator already
rejects unsupported protocol names. The remaining work is a disposition, a
bounded validation change, and guards.

### Implementation note (2026-11-30) — work package B premise refuted

The first implementation attempt rejected the two Gemini surface ids in
`validate_provider`. That failed four `shared_profile_parity` tests in
`rust/tests/operations_o004.rs` and exposed the refutation: the bundled
`gemini-native` profile in
`rust/crates/eggpool-provider-profile/assets/_provider_profiles.toml` declares
both `gemini_interactions` and `gemini_generate_content` with real path
templates, and `rust/src/provider_profile.rs` projects them into any generated
configuration. Rejecting the ids would break the shipped `init-config`
template and the profile-parity contract. This triggers the plan's own stop
condition ("a bundled template, provider profile, or shipped example emits a
Gemini surface key").

Evidence therefore overrides the work package: configuration keeps accepting
both Gemini surfaces. Work package B becomes document-and-pin instead of
reject, and the open question moves to whether a declared Gemini surface is
request-qualified, which no test proves in either direction. The rejection was
reverted before this plan's verification.

### Why earlier verification missed these

- `provider.kind` was introduced as a configurable family hint and tested only
  for bounded length. No test asserts what reads it, so "accepted and
  validated" was recorded as "supported".
- The Gemini codecs are kernel-owned and covered by codec and stream vectors
  that call them directly. Nothing exercised the path from provider
  configuration to a Gemini surface, so the vocabulary's five surfaces and the
  configuration's two protocols were never compared.
- The 2026-11-30 upstream reply independently confirms that the custom
  `Dialer` path is not executed at the exact `native-http1` + `tls-rustls`
  profile EggPool selects. That is upstream coverage, not an EggPool defect,
  and this plan only records it as an interface dependency.

## 3. Current implementation evidence

- **`provider.kind`.** `rust/src/config.rs:718` declares
  `kind: Option<String>` with default `None` (`rust/src/config.rs:759`). It is
  copied into the wire context at `rust/src/coordinator/attempt.rs:201,441`,
  `rust/src/coordinator/finite.rs:2151`, and
  `rust/src/coordinator/streaming/coordinator.rs:1270`. The context field at
  `rust/src/wire/runtime.rs:73` is only length-validated
  (`rust/src/wire/runtime.rs:1359-1367`), and no branch reads it: bundled
  provider profiles are selected by provider id in `rust/src/provider_profile.rs`,
  not by kind.
- **Five surfaces, two protocols.** `rust/crates/eggpool-wire/src/profile.rs:45-63`
  defines `openai_chat_completions`, `openai_responses`, `anthropic_messages`,
  `gemini_interactions`, and `gemini_generate_content`;
  `rust/crates/eggpool-wire/src/codec.rs:31-53` defines the matching codec ids,
  including four Gemini variants. `rust/src/config.rs:2207-2216` rejects any
  `protocols` entry other than `openai` or `anthropic`, and catalog hydration
  admits the same two.
- **Shipped declaration, unproven request path.** The bundled provider
  profile asset declares a `gemini-native` provider whose `wire_surfaces`
  table carries both `gemini_interactions` (`/interactions`) and
  `gemini_generate_content` (`/models/{model}:generateContent`).
  `rust/src/provider_profile.rs` projects those keys into generated
  configuration, so they are a shipped, operator-visible vocabulary.
  `rust/src/accounts/registry.rs:363-380` treats such a key as making the
  provider a `RequestSurface::Responses` candidate. No test proves that a
  declared Gemini surface carries a request to completion, and none proves it
  cannot; the reachability question is open, not settled.

## 4. Invariants that must not regress

- The canonical wire intent is captured before adaptation; no translated
  payload is ever chained.
- The kernel stays sans-I/O and EggPool-free; `wire_kernel_boundary` and
  `wire_extraction_contract` keep passing.
- A configuration error is a typed validation failure naming the key, never a
  silent fallback or a runtime 5xx.
- Existing provider configurations that use only `openai` and `anthropic`
  surfaces keep loading unchanged.
- No new protocol capability is advertised to clients or `/v1/models`.

## 5. Scope

### In scope

- The disposition of `providers.<id>.kind`.
- The configuration-facing wire-surface vocabulary and its relationship to
  `protocols`.
- Guards and documentation for both.

### Explicitly out of scope

- Adding any provider protocol, including Gemini, to `protocols`.
- Implementing or qualifying a Gemini provider profile.
- Changing the kernel surface vocabulary or removing kernel codecs; sibling
  consumers may rely on them.
- The upstream Eggfetch coverage gap. This plan records it; it does not
  attempt to close it from EggPool.

## 6. Required production changes

**Kind.** Keep the field parseable for configuration compatibility, document
it as reserved, and add a guard that fails if a behavioral branch starts
reading the value. Rejecting a non-empty value, or removing the field, is a
public configuration-contract change and stops the work package for an ADR.

**Surface vocabulary.** Keep the five-surface config-facing vocabulary exactly
as shipped, because the bundled `gemini-native` profile declares two of them
and the projection must stay loadable. Record in the providers deep dive that
the Gemini surfaces are declarable and shipped, that they are advisory
candidates in the wire resolver, and that a completed request through one is
not yet proven. Pin the vocabulary so a future narrowing is a deliberate
change rather than a silent one. The kernel codecs stay untouched.

## 7. Ordered work packages

### Work package A — Kind disposition (polish)

Intent: an operator cannot set a family hint that has no consumer and believe
it selects behavior.

Required changes: document `providers.<id>.kind` as reserved in
`rust/config.example.toml` and `architecture/deep-dive-providers.md`; add a
tooling guard that asserts no production module branches on the wire-context
`provider_kind` beyond its bounded validation; keep the parsed field so an
existing configuration still loads.

Acceptance evidence: the guard fails on an injected behavioral read and passes
on the committed tree; an existing configuration carrying `kind` still loads.

### Work package B — Surface vocabulary disposition (polish, revised)

Intent: the shipped surface vocabulary is described truthfully, and a future
change to it is deliberate.

Required changes: keep both Gemini surfaces accepted in
`providers.<id>.wire_surfaces` and `model_wire`; document the declarable
vocabulary, its shipped `gemini-native` source, and the unproven request path
in `architecture/deep-dive-providers.md` and
`architecture/deep-dive-transcoder.md`; add a regression test that pins the
bundled `gemini-native` projection loading as configuration and that a
`model_wire` hint naming a declared Gemini surface still validates. Do not
change `validate_provider`, `request_surfaces`, or the kernel.

Acceptance evidence: the bundled projection loads with both surfaces present;
the five-surface vocabulary is pinned by a named test; a revert to rejection
fails that test; the wire-kernel boundary and extraction-contract tests still
pass; `/v1/models` is unchanged.

### Work package C — Record the upstream interface dependency (polish)

Intent: the profile's coverage status is written where the next transport
change will look.

Required changes: add one bounded paragraph to
`architecture/deep-dive-providers.md` recording that upstream confirms
`native-http1` + `tls-rustls` as a supported embedding profile, that the custom
`Dialer` path is not yet executed at that profile upstream, and that EggPool's
own qualification remains the acceptance evidence it relies on.

Acceptance evidence: the deep dive states the dependency without claiming an
upstream guarantee that does not exist.

## 8. Failure, cancellation, restart, contention semantics

- Validation failures are startup failures with a stable message; reload
  classification is unchanged because both keys are already restart-required
  or live as they are today.
- No runtime path changes shape, so there is no new cancellation or contention
  surface.

## 9. Compatibility and migration

- No migration.
- Configurations using `openai` and `anthropic` only are unaffected.
- No configuration becomes invalid. The bundled `gemini-native` profile keeps
  loading, and an operator-declared Gemini surface keeps validating exactly as
  before. This work package changes no accepted input.
- `kind` remains accepted; no operator action is required.

## 10. Required tests

- `rust/tests/wire_profiles.rs` or a focused sibling for the rejected Gemini
  surface and for the three accepted surfaces.
- `rust/tests/wire_kernel_boundary.rs` and
  `rust/tests/wire_extraction_contract.rs` unchanged and passing.
- A `tests/tooling/` guard for the kind field.
- A configuration-validation test for the bounded error message.

## 11. Required verification commands

```bash
cargo fmt --manifest-path rust/Cargo.toml --all -- --check
cargo clippy --manifest-path rust/Cargo.toml --workspace --all-targets -- -D warnings
cargo check --manifest-path rust/Cargo.toml --workspace --all-targets --no-default-features
cargo test --manifest-path rust/Cargo.toml --workspace --all-targets -- --test-threads=1
cargo test --manifest-path rust/Cargo.toml --test wire_profiles -- --test-threads=1
cargo test --manifest-path rust/Cargo.toml --test wire_kernel_boundary -- --test-threads=1
cargo test --manifest-path rust/Cargo.toml --test wire_extraction_contract -- --test-threads=1
uv run pytest tests/tooling/ -q --tb=short
```

## 12. Documentation updates

- `rust/config.example.toml` — `kind` reserved note and the surface vocabulary.
- `architecture/deep-dive-providers.md` — kind, surfaces, upstream dependency.
- `architecture/deep-dive-transcoder.md` — the configuration-facing surface
  vocabulary versus the kernel vocabulary.
- `CHANGELOG.md` — the validation change and its operator-visible effect.

## 13. Acceptance criteria

- No configuration key is presented as selecting behavior while nothing reads
  it.
- The shipped surface vocabulary is documented as declarable, and its
  `gemini-native` source and unproven request path are stated where the next
  transport change will read them.
- The kernel vocabulary is unchanged and still boundary-guarded.
- `/v1/models`, inference surfaces, and existing provider configurations are
  unchanged.

## 14. Stop conditions

Stop and report rather than improvise when: the disposition for either item
removes a public configuration field or adds a provider protocol (ADR); a
bundled template, provider profile, or shipped example emits a Gemini surface
key; the validation change would reject an operator configuration that has no
documented replacement; or the work turns into qualifying a Gemini provider.

## 15. Closure evidence required

- The bundled `gemini-native` projection loading with both Gemini surfaces
  present, and the named pinning test.
- A statement that `validate_provider`, `request_surfaces`, and the kernel are
  unchanged from the baseline.
- The injected kind reader that fails the guard, and the passing committed run.
- Kernel boundary and extraction contract results.
- A statement that no migration and no protocol capability were added.

## 16. Handoff notes

- Kernel codecs stay; only the configuration-facing vocabulary narrows.
- Do not add `gemini` to `protocols` under this plan.
- Rust tests run serial; strict Clippy has no allowlist.
- The four untracked `artifacts/` directories in this worktree are unrelated.
