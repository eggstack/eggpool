# Public Deployment Milestone 004 — Upstream Redistribution Attestation and Profile Eligibility

Status: implemented

Repository baseline: `3ac4f8b8` plus the uncommitted M001/M002 change set in
this worktree (schema head v70; see
`plans/closure/public-deployment/001-status.md` and `002-status.md`).

Source roadmap:

- `plans/subsystems/public-deployment-roadmap.md#milestone-4--upstream-redistribution-attestation-and-profile-eligibility`
- `plans/subsystems/public-deployment-roadmap.md#5-target-architecture`
- `plans/subsystems/public-deployment-roadmap.md#6-dependency-graph`

Long-term requirements:

- `plans/000-long-term-specification.md#2-end-state-invariants-normative`
  (invariant 13: profile separation and fail-closed exposure)
- `plans/001-terminology-and-domain-model.md#identity-and-lifecycle-terms`
  (upstream redistribution approval)
- `plans/002-long-term-roadmap.md#phase-6--optional-operator-public-deployment-opt-in-profiles`

Applicable ADRs:

- `plans/adrs/ADR-0013-deployment-profiles-and-authorized-upstream-redistribution.md`,
  decision 3 (upstream authorization is a prerequisite, not a configuration
  detail) and the third verification bullet (an account without a
  redistribution attestation cannot be selected by a public profile). The
  decision authorizes this milestone completely; no further ADR is needed.

Primary class: invariant

## 1. Objective

Make "this upstream may be redistributed" an explicit per-account operator
attestation that an operator-public deployment profile enforces at generation
build and in selection, refusing with a typed, secret-free diagnostic that
tells the operator exactly which configuration fact is missing.

## 2. Why this milestone is ready

M001 is closed (`plans/closure/public-deployment/001-status.md`), so
`DeploymentProfile`, `DeploymentProfile::is_operator_public`, `resolve`, the
per-profile prerequisite validator, the generation field, and the
`deployment.profile` restart classification all exist and are tested. M004
extends that validator and adds one account fact; it adds no storage, no
migration, and no route.

The interface dependencies are stable and already public inside the crate:
`AccountConfig` (`rust/src/config.rs`), `AccountIdentity` and
`AccountRegistry::from_config` (`rust/src/accounts/registry.rs`), and
`EligibilityPolicy` / `build_eligible_candidates`
(`rust/src/routing/eligibility.rs`). `rust/src/personal_upstream.rs` already
demonstrates the exact shape this milestone needs: an authorization predicate
that excludes a candidate with a stable `reason_code` instead of mutating the
account registry.

**Reachability, stated up front.** This release ships no operator-public
capability, so `check_prerequisites` still refuses every operator-public
profile with `Unimplemented`. This milestone therefore claims exactly two
observable outcomes, and no more:

1. An operator-public configuration whose accounts carry no attestation now
   fails with a *specific, actionable* error instead of the blanket
   not-implemented one (see §6 for the precedence rule that makes both arms
   reachable and testable).
2. The selection predicate is implemented and unit-tested as pure code, so the
   day a later milestone removes the not-implemented arm the enforcement is
   already correct and already covered.

Closing this milestone does **not** assert that a running public instance
refuses unattested traffic end to end; that claim belongs to the milestone
that first makes an operator-public profile startable, and the closure record
must say so in those words.

## 3. Current implementation evidence

- `rust/src/deployment.rs`: `DeploymentProfile { Local, PublicInvited,
  PublicPaid }`, `ALL`, `as_str`, `parse`, `accepted_values`,
  `is_operator_public`, a private `check_prerequisites(self)` that returns
  `DeploymentProfileError::Unimplemented` for both operator-public profiles,
  and `resolve(value)`. Seven unit tests, none of which involve an account.
- `rust/src/config.rs`: `Config::validate` calls `self.deployment.resolve()?`
  as its first rule; `Config::deployment_profile()` falls back to `local`;
  `AccountConfig` (around line 536) is `#[serde(deny_unknown_fields,
  default)]` with a hand-written `Debug` that redacts `api_key`;
  `Config::all_accounts()` (around line 1940) flattens
  `providers.*.accounts` only.
- `rust/src/config_reload_policy.rs`: `DYNAMIC_RULES` lists
  `accounts.<provider_id>/<account_name>` as `Live`, `FIELD_DISPOSITIONS`
  holds exact paths, and `disposition_for` (around line 990) consults the
  exact table and then a **prefix** table whose `accounts.` arm returns
  `Live`. `diff_accounts` / `diff_structured` emit
  `accounts.<provider_id>/<account_name>.<field>` for a changed leaf.
- `rust/src/accounts/registry.rs`: `AccountIdentity` (around line 43) carries
  `account_id`, `account_name`, `provider_id`, `enabled`,
  `has_usable_credentials`, `routing_priority`, `weight`,
  `supported_protocols`, `supported_request_surfaces`, `quota_offsets`, and a
  hand-written `Debug`. `AccountRegistry::from_config(config,
  durable_accounts, credentials)` builds every identity by iterating
  `config.providers`; `hydrate_from_db` and the durable-account preflight
  (`RuntimeGenerationFactory::prepare_with_durable_accounts`) both reach that
  one constructor.
- `rust/src/routing/eligibility.rs`: `EligibilityPolicy` (around line 147)
  holds `local_quota_mode`, `scorer`, `fairness_mode`, `fairness_epsilon`,
  `fairness_scope`, `capability_policy` and has no authorization concept.
  `build_eligible_candidates` (around line 244) loops `registry.all()` and
  the only authorization-shaped exclusion today is
  `personal_bindings.excludes(..)` pushing
  `reason_code: "personal_upstream"`.
- `rust/src/runtime_lifecycle/generation.rs`: the factory calls
  `config.deployment.resolve()?` before any candidate resource exists, and
  `RuntimeGeneration` carries the resolved `deployment_profile`.
- `rust/src/coordinator/endpoints.rs` (around line 1669) constructs the
  generation's router as `RoutingRouter::with_shared_catalog(..,
  EligibilityPolicy::from_config(config))`, so the policy already receives the
  generation's own configuration snapshot; the new flag joins that one call
  rather than adding a second configuration read.
- `rust/tests/deployment_profile.rs`: seven tests, three of them spawning
  `env!("CARGO_BIN_EXE_eggpool")`, asserting `Unimplemented` for both
  operator-public profiles.
- `rust/tests/runtime_lifecycle_r005.rs:82` asserts
  `field_dispositions()` has exactly 160 rows (64 live, 96 restart), and
  `:114` asserts `schema_paths()` equals the same oracle. `accounts` and
  `providers` are both in `SCHEMA_COLLAPSE`, so an `AccountConfig` leaf adds
  neither a schema path nor a disposition row.
- `rust/src/server/dashboard/render/accounts.rs` renders the account table;
  `rust/src/runtime.rs::check_config` prints the profile as its first detail
  line.
- Known gap: nothing in the tree reads a redistribution approval. An
  operator-public profile would today serve any enabled account.

## 4. Invariants that must not regress

- `local` startup, selection, and qualification output are unchanged, and an
  unattested account stays fully usable under `local` (ADR-0013 decision 3).
- An operator-public profile never produces a published generation whose
  eligible account set is empty; the refusal happens before a candidate
  resource exists.
- The refusal is typed, deterministic, and secret-free: no credential, key
  name, header value, or environment value appears in a diagnostic, and the
  operator-supplied portion is bounded.
- `rust/src/deployment.rs` stays the single profile authority. No module
  repeats a profile literal or decides exposure posture on its own (the
  existing vocabulary guard enforces the literal half of this).
- Reload classification stays one closed table plus the existing prefix
  rules. No second key list, no second `disposition_for`.
- Routing stays deterministic and load-based. The attestation is an
  authorization predicate applied before scoring; it is never a score term
  and never a health signal (roadmap §1: access denial must not be expressed
  as provider unhealthiness).
- The account registry keeps describing the *configured* provider topology.
  Health, quota, the dashboard, and `status` must not start seeing a smaller
  world because a profile is public.
- A personal-upstream binding keeps its current meaning, reason code, and
  coverage.
- No schema change, no migration, no protocol or DTO change, and no change to
  any public request shape.

## 5. Scope

### In scope

- `AccountConfig.redistribution_approved` with serde default `false`.
- Carrying the flag onto routing identity through the one registry
  constructor, covering both the live and the durable-account paths.
- A declared prerequisite in the profile validator, a distinct typed error,
  and a documented precedence against the existing not-implemented arm.
- A selection predicate and a stable exclusion reason code.
- A restart-required reload disposition for that leaf.
- Operator-visible attestation state on `/accounts` and in `check-config`.
- Focused tests, documentation, and a guard.

### Explicitly out of scope

- Making any operator-public profile startable. The not-implemented arm
  stays; M005 and M006 own the capabilities that would remove it.
- Any durable attestation record: no table, no audit row, no timestamp, no
  attestation history. Configuration is the authority, per ADR-0013.
- Provider terms tooling, per-provider attestation templates, or a dashboard
  control that writes the flag.
- Registration, the public site surface, billing, quota policy, and scale
  work.
- Enforcing attestation under `local`.
- Distinguishing redistribution *scope* (for example invited-only versus
  paid traffic). One boolean answers "may this be redistributed", which is
  what decision 3 requires.

## 6. Required production changes

**Configuration (`rust/src/config.rs`).** Add
`pub redistribution_approved: bool` to `AccountConfig`, default `false`,
documented as an operator attestation that the provider's terms permit
redistributing this account's traffic to people the operator did not create
offline. Add it to the hand-written `Debug`. Absence must mean *not
approved*: the struct already carries `#[serde(default)]`, and the plan
requires a test proving an absent key parses to `false` while
`deny_unknown_fields` still rejects a misspelling. The field belongs on the
account, not in `[deployment]`: approval is per upstream, not per instance.

**Profile authority (`rust/src/deployment.rs`).** The prerequisite check
needs configuration, so extend the single validator rather than adding a
second one:

- `pub fn resolve(value: &str, config: &Config) -> Result<DeploymentProfile,
  DeploymentProfileError>`.
- `fn check_prerequisites(self, config: &Config) -> Result<(),
  DeploymentProfileError>`; `Local` returns `Ok(())` without inspecting a
  single account.
- New variant
  `MissingPrerequisite { profile: &'static str, prerequisite: &'static str }`
  with a message that names the profile, the missing requirement, and the exact
  configuration path, for example: the profile requires at least one enabled
  upstream account carrying `redistribution_approved = true` under
  `[[providers.<id>.accounts]]`. The message is count-based and never names an
  account.
- `pub fn attested_account_count(config: &Config) -> usize`, counting
  `config.all_accounts()` entries where `enabled && redistribution_approved`.
  `all_accounts()` is the same set `AccountRegistry::from_config` turns into
  identities, so the gate and the selector cannot disagree about which
  accounts exist.

Precedence, and the reason for it:

1. The value is not a known profile → `Unknown`. The value cannot be
   classified, so nothing else can be said about it.
2. The profile is `local` → `Ok(())`. `local` has no public prerequisite.
3. An operator-public profile with zero enabled attested accounts →
   `MissingPrerequisite`.
4. An operator-public profile with at least one enabled attested account →
   `Unimplemented`, unchanged from M001.

`MissingPrerequisite` precedes `Unimplemented` because it is the operator's
first actionable fact, and because it must remain the live gate once a later
milestone removes the not-implemented arm. The order is deliberate and both
arms are reachable, so both get a test. Reporting the not-implemented arm
first would leave this milestone's refusal unreachable from any configuration
and would fail its own exit condition.

**Account identity (`rust/src/accounts/registry.rs`).** Add
`pub redistribution_approved: bool` to `AccountIdentity`, populate it from
`configured.redistribution_approved` in `from_config`, and add it to the
hand-written `Debug`. Both the live (`hydrate_from_db`) and the
durable-account (`prepare_with_durable_accounts`) paths reach the registry
through this constructor; the plan still requires an explicit durable-path
test, because the preflight hands the factory a projection rather than a
config read. The registry keeps every configured account. Filtering here
would hide an account from health, quota, and the dashboard, which describe
topology rather than public eligibility.

**Selection (`rust/src/routing/eligibility.rs`).** Add
`pub require_redistribution_approval: bool` to `EligibilityPolicy`, set in
`EligibilityPolicy::from_config` from
`config.deployment_profile().is_operator_public()`. In
`build_eligible_candidates`, before the personal-binding check and before
`candidate_for_account`, exclude an identity whose flag is false while the
policy requires it, with
`reason_code: "redistribution_unattested"`. Attestation is checked first
because it is an authorization fact about the operator's own configuration;
the personal binding stays second, with its existing reason code and
coverage. Both flags are immutable generation data, so no request reads
configuration to make this decision.

`EligibilityPolicy::from_config` already receives the generation's own
configuration snapshot at its single call site in
`rust/src/coordinator/endpoints.rs`, so the policy flag and
`RuntimeGeneration::deployment_profile()` are derived from one validated value
rather than two reads.

**Reload classification (`rust/src/config_reload_policy.rs`).** An exact
`FIELD_DISPOSITIONS` row can never match
`accounts.<provider_id>/<account_name>.redistribution_approved`, because the
path carries an account id; the `accounts.` prefix arm in `disposition_for`
would therefore classify it `Live` and let a running instance adopt a
different eligible set. Add a suffix rule inside `disposition_for`, ahead of
the prefix loop: a path under `accounts.` that ends with
`.redistribution_approved` is `RestartRequired`. Rationale: the attestation
is an authorization fact captured in the published generation, the same
reasoning that makes `deployment.profile` restart-required under M001.
Every other leaf under `accounts.` must stay `Live`, and a census test must
prove both directions. The rule lives in the existing authority; a new key
list is forbidden.

**Operator surface.** `rust/src/server/dashboard/render/accounts.rs` already
renders a per-account `enabled` cell as `yes`/`no`; add the attestation state
the same way (an `Attested` cell), so the two authorization-ish facts read
alike. `rust/src/runtime.rs::check_config` prints
`Attested accounts: {attested} of {enabled}` immediately after the existing
`Deployment profile:` line, unconditionally, so a `local` operator can see
what would qualify before switching profiles. Neither surface prints a key,
a header, or an environment value.

**Configuration example (`rust/config.example.toml`).** Add a commented
`redistribution_approved = true` with a comment stating it is required only
for an operator-public profile and is inert under `local`. The file is a
tracked runtime asset, so `rust/assets/runtime-manifest.json` must be
re-locked after the edit.

## 7. Ordered work packages

### Work package A — Account attestation field

Intent: the configuration fact exists and defaults closed.

Required changes: `AccountConfig.redistribution_approved` with default
`false`, the `Debug` field, the commented example entry, and the manifest
re-lock.

Acceptance evidence: parse tests for absent, `false`, `true`, and a
misspelled key; `cargo test --test build_manifest` green.

### Work package B — Prerequisite, distinct error, precedence

Intent: the profile validator refuses an unattested public configuration with
an actionable message, and still refuses an attested one for the existing
reason.

Required changes: `resolve`/`check_prerequisites` take `&Config`,
`MissingPrerequisite`, `attested_account_count`, and the documented ordering.
Re-point every M001 assertion that expected
`Unimplemented` for an unattested fixture; keep at least one assertion per
arm so the closed M001 behavior (an operator-public profile never starts) is
still evidenced.

Acceptance evidence: unit tests for each arm and the precedence, plus the
binary-level `check-config` cases in §10.

### Work package C — Identity and durable path

Intent: selection can see the attestation without a configuration read.

Required changes: `AccountIdentity.redistribution_approved`, the registry
assignment, the `Debug` field.

Acceptance evidence: a registry test for the live path and one for a
durable-account projection, both including an unattested account.

### Work package D — Selection predicate

Intent: an operator-public policy never offers an unattested candidate.

Required changes: `EligibilityPolicy.require_redistribution_approval`, the
`from_config` derivation, the exclusion, and the reason code.

Acceptance evidence: an eligibility test with a mixed registry proving the
exclusion, the reason code, the attested candidate's presence, and the
`local` parity case.

### Work package E — Reload classification

Intent: flipping the attestation cannot take effect under a running
generation.

Required changes: the suffix rule in `disposition_for` plus census tests.

Acceptance evidence: `disposition_for` assertions for the new leaf, for a
different account leaf, and for a provider leaf; the 160/64/96 counts
unchanged.

### Work package F — Operator visibility

Intent: an operator can see which accounts are attested and why a profile
refused.

Required changes: the `/accounts` cell and the `check-config` line.

Acceptance evidence: a render test and a binary-spawn `check-config` test.

### Work package G — Documentation and guard

Intent: the fact is documented where an operator and an agent look.

Required changes: `docs/deployment.md`, `architecture/deep-dive-routing.md`,
`AGENTS.md` (the reload suffix rule), `CHANGELOG.md`, and a tooling guard
that the attestation leaf has an explicit non-`Live` disposition.

Acceptance evidence: the guard fails when the suffix rule is removed.

## 8. Failure, cancellation, restart, contention semantics

- **Startup.** An operator-public configuration with no enabled attested
  account fails at load and again at generation build. Both go through
  `resolve`, so the message cannot differ between `check-config`, `serve`, and
  a direct Rust caller.
- **Restart.** Flipping the flag is `RestartRequired`. A running generation
  keeps the eligible set it was published with, and a flip that is never
  followed by a restart changes nothing. This mirrors provider-account
  removal today and introduces no partial state.
- **Contention.** None added. The predicate reads two immutable booleans; the
  routing selection lock, the SQLite gate, and the streaming bridge are
  untouched.
- **Cancellation and settlement.** Unchanged. An excluded account is excluded
  before an attempt is prepared, so no reservation, hold, or settlement row is
  created for it.
- **Durable-account reload.** A candidate built with
  `prepare_with_durable_accounts` re-derives the eligible set from the same
  configuration snapshot. Under a public profile, a projection that leaves
  zero attested accounts fails the prerequisite and the candidate is aborted
  like any other failed preparation.
- **Stale generation.** A retiring generation keeps serving its own eligible
  set until it drains; it never consults live configuration.

## 9. Compatibility and migration

- No migration. Schema head stays v70.
- Configuration stays backward compatible: an absent key means not approved,
  so every existing installation loads unchanged and resolves to `local`.
- No HTTP, DTO, or protocol change. `/v1/models` is untouched.
- `resolve` gains a parameter. The three production call sites (load-time
  validation, `check-config`, the generation factory) and the unit tests move
  together; nothing else calls it.
- Legacy top-level `Config.accounts` stays parseable and out of scope. The
  prerequisite counts `all_accounts()`, which reads `providers.*.accounts`,
  exactly as the registry does.
- Removal criteria for the not-implemented arm: a later milestone that ships
  an operator-public capability deletes arm 4 of the precedence list and
  keeps arms 1–3 unchanged.

## 10. Required tests

New target `rust/tests/account_attestation.rs` (serial):

- configuration: absent key is `false`; explicit `true` parses; a misspelled
  key is rejected by `deny_unknown_fields`.
- prerequisite: `local` with zero attested accounts resolves; an
  operator-public profile with zero attested accounts returns
  `MissingPrerequisite`; with one attested and enabled account returns
  `Unimplemented`; an attested-but-disabled account does not satisfy the
  prerequisite; the message names the profile and the configuration path and
  contains no account name.
- precedence: the four arms in order, asserted as one table so a reordering
  fails loudly.
- identity: the registry carries the flag on the live path and on a
  durable-account projection.
- selection: a mixed registry under an operator-public policy yields only
  attested candidates, records `redistribution_unattested` for the rest, and
  leaves the personal-binding exclusion unchanged; the same registry under a
  `local` policy yields exactly the bytes-for-bytes candidate set the
  attestation-free fixture yields, which is the parity evidence.
- secrecy: a fixture with a sentinel credential value in
  `api_key`/`api_key_env` produces diagnostics that never contain the
  sentinel.

Extended targets:

- `rust/tests/deployment_profile.rs`: the re-pointed M001 assertions, plus a
  binary-spawn `check-config` case for each arm.
- `rust/tests/runtime_lifecycle_r005.rs`: `disposition_for` assertions for
  `accounts.<provider>/<account>.redistribution_approved`
  (`RestartRequired`), `accounts.<provider>/<account>.enabled` (`Live`), and
  `providers.<provider>.routing_priority` (`Live`); the 160/64/96 counts must
  be unchanged.
- `rust/tests/on_prem_admin_ui.rs`: the `/accounts` attestation cell.
- `tests/tooling/`: extend `test_deployment_profile_vocabulary.py` so the
  attestation leaf must resolve to a non-`Live` disposition, and assert the
  suffix rule exists in `disposition_for` rather than in a second table.

Contention and cancellation tests are not required: the predicate adds no
shared state and no await point. If an implementation introduces either, that
is a scope violation under §14.

## 11. Required verification commands

```bash
cargo fmt --manifest-path rust/Cargo.toml --all -- --check
cargo clippy --manifest-path rust/Cargo.toml --workspace --all-targets -- -D warnings
cargo clippy --manifest-path rust/Cargo.toml --workspace --all-targets --no-default-features -- -D warnings
cargo check --manifest-path rust/Cargo.toml --workspace --all-targets --no-default-features
cargo test --manifest-path rust/Cargo.toml --test account_attestation --test deployment_profile --test runtime_lifecycle_r005 --test on_prem_admin_ui --test build_manifest -- --test-threads=1
cargo test --manifest-path rust/Cargo.toml --workspace --all-targets -- --test-threads=1
uv run ruff format --check scripts/ tests/tooling/
uv run ruff check scripts/ tests/tooling/
uv run pyright scripts/
uv run pytest tests/tooling/ -q --tb=short --maxfail=1
uv run python scripts/validate_release_docs.py
```

`--no-default-features` must stay green: nothing in this milestone is behind
a feature flag, so a failure there is a regression, not an expected gap.

## 12. Documentation updates

- `docs/deployment.md`, `## Deployment profile`: the attestation prerequisite,
  the exact key, what the refusal says, and that `local` ignores the key.
- `rust/config.example.toml`: the commented key with its one-line contract.
- `architecture/deep-dive-routing.md`: the
  `redistribution_unattested` reason code, the policy flag, and the rule that
  authorization exclusions precede scoring.
- `AGENTS.md`, `## Conventions agents miss`: one bullet recording that an
  `accounts.*` leaf carrying an authorization fact must pin a suffix rule in
  `disposition_for`, because the `accounts.` prefix arm is otherwise `Live`.
- `CHANGELOG.md`: one `Added` entry for the attestation and one `Fixed`
  entry for the reload classification, if the suffix rule is described as a
  defect rather than a new fact.
- No `architecture/overview.md` schema-census change: no module is added.

## 13. Acceptance criteria

- An operator-public configuration with no enabled attested account fails
  with `MissingPrerequisite`, naming the profile and
  `[[providers.<id>.accounts]].redistribution_approved`, and the same message
  appears from `check-config` and from startup.
- An operator-public configuration with at least one enabled attested account
  fails with the unchanged `Unimplemented` message.
- `local` resolves, starts, and selects exactly as it does at baseline,
  including with the key present, absent, and `false`.
- An unattested account is never offered as a candidate under an
  operator-public policy, and `redistribution_unattested` names it in the
  plan's exclusions.
- The registry, health, quota, and `/accounts` still list unattested
  accounts.
- `disposition_for` classifies the attestation leaf `RestartRequired` and
  every other account leaf unchanged, with the 160/64/96 census intact.
- No diagnostic contains a credential, a key name, or an environment value.

## 14. Stop conditions

Stop and report rather than improvise when:

- a reviewer reads "filtered at generation build" as requiring the account
  registry to *drop* unattested accounts. That hides accounts from health,
  quota, and the dashboard and is a different decision; it needs its own
  plan.
- making `MissingPrerequisite` reachable appears to require relaxing or
  removing the `Unimplemented` arm. It does not, and weakening the M001 gate
  is not this milestone's authority.
- a canonical document treats the attestation as a durable, auditable fact
  (a timestamp, an actor, a history). That is a migration decision, not a
  configuration field.
- the reload rule cannot be expressed inside `disposition_for` without a
  second key list.
- the work expands into registration, the public site, billing, or making a
  public profile startable. Those are M005–M007.
- an implementation finds itself needing a migration, a route, or a protocol
  change.

## 15. Closure evidence required

The closure record `plans/closure/public-deployment/004-status.md` must
contain:

- the focused and full-suite command transcripts, including the serial-suite
  target count;
- the four precedence arms as observed output, not as a code excerpt;
- the `check-config` transcripts for an unattested and an attested
  operator-public configuration, with a sentinel secret in the fixture shown
  absent from the output;
- the `disposition_for` assertions and the unchanged 160/64/96 census;
- the `local` parity evidence, naming the fixture and the assertion that
  compares candidate sets;
- an explicit paragraph stating which M001 assertions were re-pointed and why
  the closed behavior is preserved, in the same spirit as the plan correction
  recorded in `plans/closure/public-deployment/002-status.md`;
- the exact sentence required by §2: what this milestone does **not** claim
  about a running public instance.

## 16. Handoff notes

- Baseline and change sets: `3ac4f8b8` plus the uncommitted M001/M002 work in
  this worktree. A separate uncommitted routing-policy and request-admission
  change set also lives here; it is not yours. Touch nothing outside the
  files this plan names, and do not commit or push.
- Rust tests run serial: `--test-threads=1`. Strict Clippy `-D warnings` has
  no allowlist; a justified narrow `allow` is the only option.
- `rust/config.example.toml` is tracked in
  `rust/assets/runtime-manifest.json`; re-lock the manifest after editing it
  or `build_manifest` fails.
- `resolve` and `check_prerequisites` gain a `&Config` parameter. Compile
  errors are the intended guide to the three call sites.
- The hand-written `Debug` impls on `AccountConfig` and `AccountIdentity` are
  secret-redaction surfaces. A new field must be added there explicitly, and
  a boolean must not be formatted through a helper that could print a value.
- Profile literals may appear only in `rust/src/deployment.rs`;
  `tests/tooling/test_deployment_profile_vocabulary.py` enforces it, even in
  comments. Use `is_operator_public()` rather than comparing to a literal.
- The vocabulary guard also rejects the retired rolling-window labels; keep
  the new reason code and documentation free of them.
