# Public Deployment Milestone 001 — Deployment Profile Selection and Fail-Closed Prerequisites

Status: implemented

Repository baseline: `feat/routing-exposure-provider-family-correction` at
`3ac4f8b8` plus the uncommitted M005/M010 change set and the accepted ADR-0013
specification amendment.

Source roadmap:

- `plans/subsystems/public-deployment-roadmap.md#milestone-1--deployment-profile-selection-and-fail-closed-prerequisites`

Long-term requirements:

- `plans/000-long-term-specification.md#1-product-definition`
- `plans/000-long-term-specification.md#2-end-state-invariants-normative`
  (invariants 13–14)
- `plans/000-long-term-specification.md#5-performance-posture`
- `plans/000-long-term-specification.md#6-non-goals`
- `plans/001-terminology-and-domain-model.md#identity-and-lifecycle-terms`
  ("Deployment profile")

Applicable ADRs:

- `plans/adrs/ADR-0013-deployment-profiles-and-authorized-upstream-redistribution.md`

Primary class: infrastructure

## 1. Objective

Introduce a validated deployment-profile concept that is inert at the default
and cannot be half-configured. After this milestone an operator can select a
profile explicitly, an unknown or unimplemented profile fails closed with a
typed error, and `local` behaviour is byte-for-byte what it is today.

No public capability ships here. This milestone exists so every later profile
capability has exactly one authority to gate on.

## 2. Why this milestone is ready

No dependencies. The roadmap declares this milestone with no hard, interface,
or operational dependency, and ADR-0013 is accepted. The change is additive to
`Config` and to generation construction; it introduces no route, no schema, and
no migration.

## 3. Current implementation evidence

- `rust/src/config.rs` defines `Config` with `#[serde(deny_unknown_fields, default)]`
  and validated defaults for each section; `Config::validate`
  (`config.rs`, near line 1635) is the load-time validation entry point and
  returns `ConfigError`.
- `rust/src/config_reload_policy.rs` owns reloader classification.
  `DYNAMIC_RULES` (near line 538) is the single key list; anything not matched
  defaults to `RestartRequired` (`ReloadDisposition`).
- `rust/src/runtime_lifecycle/generation.rs` defines `RuntimeGeneration` —
  the immutable published candidate — and its construction path.
- `rust/src/error.rs` owns the process-level error and exit-code hierarchy
  (`BootstrapError`, `AppError`); HTTP mappings live with their adapters.
- There is no `[deployment]` section today. `[server].host` may be any
  address, and nothing distinguishes an intentionally public instance from a
  LAN one.

## 4. Invariants that must not regress

- Generation-owned execution; immutable candidates published atomically;
  fail-closed commit (`plans/000`, invariant 1).
- `config_reload_policy::classify_transition` stays the only reload-vs-restart
  authority. Do not add a second key list or a second classifier.
- `local` remains default and requires no new configuration to behave exactly
  as before.
- Secret-free diagnostics: a profile error message names the profile and the
  missing prerequisite, never a credential or path-derived secret.
- Strict Clippy with `-D warnings`, no new allowlist entries.
- Single SQLite gate, streaming bridge, and `current_thread` runtime unchanged.

## 5. Scope

### In scope

- A `[deployment]` configuration section with a `profile` value.
- A typed profile enum with explicit parsing.
- Load-time validation of the value and of each profile's declared prerequisite
  set.
- Resolution of the profile during generation construction, exposed on the
  generation for server adapters.
- Reload classification for the new keys.
- Documentation and example-config updates.

### Explicitly out of scope

- Any public route, public page, registration, plan, window, attestation, or
  billing behaviour. Those are M004–M007.
- Any change to authentication, authorization, or session handling.
- Any schema or migration change.
- Any performance or runtime-concurrency change.

## 6. Required production changes

**Configuration.** Add `DeploymentConfig` with a `profile` field to `Config`.
The section must parse with no `[deployment]` block present and default to
`local`. Parsing accepts the full profile vocabulary so a later milestone can
implement a profile without changing the config contract, but validation
distinguishes "known but not implemented in this release" from "unknown".

**Profile vocabulary.** Introduce one enum — candidate location
`rust/src/deployment.rs` or inside `config.rs` — with at least `Local`
(default), and the operator-public values named by ADR-0013 (invited, paid).
Provide `parse`, `as_str`, and an explicit `is_operator_public`. Keep the
vocabulary in one place; do not repeat string literals in validation, logging,
or tests.

**Prerequisite validation.** One validator owns the per-profile prerequisite
set. In this milestone every operator-public profile's prerequisite set is
"not implemented in this release", so selecting one fails closed with a typed
error naming the profile. Do not ship a partially validated public profile.

**Generation resolution.** Resolve the profile once during generation
construction and carry it on `RuntimeGeneration`. Server adapters read the
generation, not a second config read, so request-time behaviour cannot diverge
from the published candidate. If the profile is invalid, generation
construction fails; the process does not start and the candidate is not
published.

**Reload classification.** Classify `deployment.profile` (and any future
`deployment.*` key) through the existing classifier. A profile change alters
exposure posture and MUST be `RestartRequired`; do not make it live. State the
rationale in a comment so a later reader does not "optimize" it to live.

**Operator surface.** `eggpool check-config` must report an invalid or
unimplemented profile as a failure with the typed message. Do not add a new
command in this milestone.

**Docs and example config.** Document the section, the default, and what
selecting a public profile does today (rejects with a typed error). Update
`rust/config.example.toml`. That file is manifest-tracked: re-lock its sha256
in `rust/assets/runtime-manifest.json` in the same change, because the manifest
is hand-maintained and `build_manifest` verifies it.

## 7. Ordered work packages

### Work package A — Configuration section and enum

Intent: one typed profile, one parse authority, default `local`.

Required changes: `DeploymentConfig` on `Config`; profile enum with `parse` /
`as_str` / `is_operator_public`; default; `FromStr`-consistent error text.

Acceptance evidence: an absent section yields `local`; a known public value
parses; an unknown value is a typed `ConfigError` naming the accepted values.

### Work package B — Fail-closed validation

Intent: a public profile cannot start half-configured.

Required changes: the single prerequisite validator; wiring into
`Config::validate` for load-time surfaces and into generation construction for
the published candidate; a typed error that survives to `check-config`.

Acceptance evidence: `check-config` fails for each public profile with a
message naming that profile; `local` passes with no `[deployment]` block and
with an explicit `profile = "local"`.

### Work package C — Generation exposure

Intent: request-time code reads the resolved profile, not raw config.

Required changes: field on `RuntimeGeneration`; accessor; construction wiring;
any test fixture that builds a generation by hand.

Acceptance evidence: a generation reports the profile it was built with; an
invalid profile prevents publication; existing generation tests compile and
pass with the fixture updated minimally.

### Work package D — Reload classification and guards

Intent: the profile cannot change under a live instance by accident.

Required changes: classifier entry as `RestartRequired`; a guard test asserting
the disposition; a guard asserting the profile vocabulary has one owner (no
duplicated literals outside the owning module).

Acceptance evidence: classification test passes; the vocabulary guard fails if
a second literal mapping is introduced.

### Work package E — Documentation and manifest

Intent: the operator can find and understand the knob.

Required changes: `rust/config.example.toml` section with an explanatory
comment; the relevant `docs/deployment.md` passage; manifest re-lock.

Acceptance evidence: `build_manifest` passes; the example config parses under
`check-config`.

## 8. Failure, cancellation, restart, contention semantics

- Invalid or unimplemented profile: generation construction fails; the process
  exits with the existing bootstrap error mapping. No partial publication.
- Reload requesting a profile change: classified `RestartRequired`, so
  `rehash` refuses and the operator restarts deliberately.
- No new concurrency, no new durable state, no cancellation path. This
  milestone adds no asynchronous work.

## 9. Compatibility and migration

Existing configurations load unchanged because the section defaults and
unknown fields are already rejected at the section level only. No database
change. No protocol change. The CLI surface is unchanged except that
`check-config` gains a failure mode. There is no legacy path to remove.

## 10. Required tests

- Unit: default when absent; explicit `local`; each known public value parses;
  unknown value rejected with the accepted vocabulary in the message.
- Unit: prerequisite validator returns a typed error per public profile and
  success for `local`.
- Unit: reload classification for `deployment.profile` is `RestartRequired`.
- Guard: the profile vocabulary is defined once (a text or module-scope guard in
  `tests/tooling/` if the repository's existing guard style is used, otherwise a
  Rust test asserting the parse round-trip for the whole vocabulary).
- Integration: `check-config` exit behaviour for valid and invalid profiles
  (an existing operations test target is the natural home).
- Regression: the existing full suite, unchanged, proves `local` is unaffected.

Run serial: `--test-threads=1`.

## 11. Required verification commands

```bash
cargo fmt --manifest-path rust/Cargo.toml --all -- --check
cargo clippy --manifest-path rust/Cargo.toml --workspace --all-targets -- -D warnings
cargo check --manifest-path rust/Cargo.toml --workspace --all-targets --no-default-features
cargo clippy --manifest-path rust/Cargo.toml --workspace --all-targets --no-default-features -- -D warnings
cargo test --manifest-path rust/Cargo.toml --workspace --all-targets -- --test-threads=1
cargo test --manifest-path rust/Cargo.toml --test build_manifest -- --test-threads=1
uv run pytest tests/tooling/ -q --tb=short
```

Do not claim a command in the closure record that was not actually run.

## 12. Documentation updates

- `rust/config.example.toml` — the `[deployment]` section and its default.
- `docs/deployment.md` — what a profile is, that `local` is default, and that
  public profiles are not yet available.
- `architecture/deep-dive-core.md` or the configuration section of
  `architecture/overview.md` — where profile resolution sits.
- `CHANGELOG.md` — one entry under Unreleased. Describe the knob, not a
  capability that does not exist.

## 13. Acceptance criteria

- With no `[deployment]` block, the instance behaves exactly as before and
  reports `local`.
- Selecting a known operator-public profile fails closed at startup and at
  `check-config` with a typed, secret-free message naming the profile.
- Selecting an unknown profile fails with a message listing the accepted
  values.
- The resolved profile is readable from the published generation.
- Changing `deployment.profile` requires a restart and is classified as such.
- No new route, table, column, migration, or HTTP response shape exists.

## 14. Stop conditions

Stop and report rather than improvise when:

- placing the profile on the generation would change an existing public shape or
  force a broader generation refactor than a field plus accessor;
- the classifier cannot express `RestartRequired` for the new key without
  restructuring `DYNAMIC_RULES`;
- implementing fail-closed validation would require a partially validated
  public profile to exist;
- a guard or census test enumerates configuration sections and rejects the
  addition without a corresponding guarded update;
- the change would alter any existing config default or documented behaviour.

## 15. Closure evidence required

- The requirement → evidence matrix for acceptance criteria above.
- The exact commands run and their results, including the serial suite.
- The manifest re-lock diff and the `build_manifest` result.
- An explicit statement that `local` behaviour is unchanged, naming the tests
  that support it.
- Confirmation that no schema, route, or protocol change was introduced.

## 16. Handoff notes

- The M005/M010 change set may still be uncommitted in the worktree. Do not
  revert, reformat, or bundle it; keep this milestone's diff separable.
- `rust/config.example.toml` is manifest-tracked. Editing it without re-locking
  `rust/assets/runtime-manifest.json` fails `build_manifest`.
- Rust tests must run serially. Clippy is strict with no allowlist.
- Prefer the smallest generation change that satisfies "read the resolved
  profile from the generation"; do not restructure lifecycle ownership for this.
