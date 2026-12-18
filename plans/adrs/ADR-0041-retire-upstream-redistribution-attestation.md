# ADR-0041: Retire upstream redistribution attestation as a code prerequisite

Status: accepted

Date: 2026-12-17

Decision owners: project maintainers

Related specification sections:

- `plans/000-long-term-specification.md#1-product-definition`
- `plans/000-long-term-specification.md#2-end-state-invariants-normative` (invariant 13)
- `plans/000-long-term-specification.md#5-performance-posture`
- `plans/000-long-term-specification.md#6-non-goals`
- `plans/001-terminology-and-domain-model.md#identity-and-lifecycle-terms`

Related decision records:

- `plans/adrs/ADR-0013-deployment-profiles-and-authorized-upstream-redistribution.md`
  (decision 3 and the public-profile prerequisite set)
- `plans/adrs/ADR-0038-the-storage-read-isolation-promise.md` (the
  one-release tolerant-retirement precedent)

Affected subsystem roadmaps:

- `plans/subsystems/public-production-roadmap.md`
- `plans/subsystems/public-deployment-roadmap.md`
- `plans/subsystems/routing-selection-roadmap.md`

## Context

Under the current implementation, every upstream account configuration carries a
boolean leaf, `redistribution_approved`, in `rust/src/config.rs`. It defaults to
`false` and is read in three places:

- `rust/src/deployment.rs` requires `attested_account_count(config) > 0` before
  either `public-invited` or `public-paid` starts. The count includes only
  enabled accounts whose boolean is true, and the refusal names
  `[[providers.<id>.accounts]].redistribution_approved = true`.
- `rust/src/routing/eligibility.rs` sets `require_redistribution_approval` from
  the deployment profile and excludes every unattested account from selection
  with the reason `redistribution_unattested`. The account registry carries the
  flag, the dashboard counts attested accounts, and
  `rust/src/config_reload_policy.rs` classifies the account suffix as
  restart-required.
- The milestone that introduced the field, `public-deployment` M004, pinned the
  behavior in `rust/tests/account_attestation.rs`,
  `tests/tooling/test_deployment_profile_vocabulary.py`, and the deployment
  documentation. Those records describe what was implemented; this proposal does
  not rewrite them.

The field is an operator self-attestation. The code cannot read an upstream
provider's terms of service, cannot verify whether an account's plan permits
resale or redistribution, cannot detect a changed agreement, and cannot enforce a
contract between the operator and the upstream provider. The only evidence the
code accepts is the boolean the operator wrote. That has three consequences:

1. It creates a false assurance that a runtime gate establishes redistribution
   authority. The operator remains responsible for compliance whether the field
   is true or absent; the software cannot take that responsibility.
2. It adds a fail-closed trap with no corresponding enforcement. An operator who
   has permission but forgets the flag cannot start the public profile, while an
   operator who sets it without permission receives no warning from software that
   cannot know.
3. It currently breaks a shipped account path. Member personal-upstream
   provisioning writes an account and its credential reference through
   `operations/config_mutation.rs::personal_account_text` and
   `install_personal_account_files` from `rust/src/personal_upstream.rs`, but
   that generated account text does not set `redistribution_approved`. Under a
   public profile the account is therefore excluded as `redistribution_unattested`.
   The flag does not protect redistribution rights there; it disables a configured
   account.

The public profile still needs concrete, observable prerequisites. A profile
must remain an explicit opt-in, its configuration must still validate, and the
instance must still have the concrete resources it needs to serve. At least one
enabled upstream account is a factual prerequisite that can be checked and
diagnosed without claiming a legal conclusion. All authorization, binding,
budget, health, quota, rate, and disclosure fences remain separate and unchanged.

## Decision drivers

- The software must not present an unverifiable legal attestation as an enforced
  safety or permission gate.
- Deployment prerequisites should be facts the instance can observe, fail closed
  when absent, and refuse with the name of the missing configuration key.
- The operator remains responsible for upstream terms and acceptable-use
  compliance; documentation should say so plainly rather than hiding it behind a
  boolean.
- Concrete authorization fences must stay: explicit profile selection, enabled
  accounts, credential resolution, personal-account binding and grants, member
  and plan policy, budgets, rate limits, health, quota, and public disclosure.
- A configuration-key removal must not unexpectedly break existing files; the
  repository already has a one-release tolerant-retirement pattern in ADR-0038.
- Closed milestone records and accepted ADRs are historical evidence and are not
  rewritten.

## Considered options

### Option A - keep per-account attestation as shipped

Keep the prerequisite and selection filter, fix the member personal-account path
to write the flag, and continue requiring an explicit declaration.

Benefits: the current implementation and its tests stay intact; an operator's
assertion is at least visible in configuration. Costs: the assertion cannot be
verified, changed, or enforced by the code; it remains a compliance-looking gate
that depends entirely on operator honesty; and the member-account defect is only
one instance of a path that can omit a legal conclusion with no runtime
relationship to the account. The false assurance and configuration trap remain.
Rejected.

### Option B - rename the field or make it a startup acknowledgment

Replace the per-account boolean with a global acknowledgment prompt or a renamed
operator setting.

Benefits: less repetition across accounts. Costs: it is the same unverifiable
self-assertion with a different shape, still cannot enforce a provider contract,
and now calls for an operator interaction that implies the software checked
something. Rejected.

### Option C - maintain a vendor or terms allowlist in code

Encode which providers or account types are approved for redistribution.

Benefits: a central list can be reviewed. Costs: provider terms change without a
code release, resale permissions can vary by plan and account, and maintaining
the list would make the repository an authority for facts it cannot keep current
or audit. It would also create a new legal maintenance burden and still not bind
the operator to the actual upstream contract. Rejected.

### Option D - retire the attestation and keep concrete factual prerequisites

Remove `redistribution_approved` from deployment prerequisites and routing
eligibility. Replace the prerequisite with "at least one enabled upstream account"
and state in the operator documentation that upstream terms compliance is the
operator's responsibility. Retire the configuration key with one release of
tolerant parsing and a bounded notice, then reject it as an unknown key in the
next release.

Benefits: prerequisites stay concrete and fail closed; the code stops pretending
to adjudicate a contract; member-provisioned accounts become eligible on the same
terms as operator-configured accounts; configuration no longer carries an
unverifiable legal conclusion. Costs: the software no longer records even an
operator's declaration of permission; operators must review upstream terms
themselves and the project cannot point to a flag as evidence. That cost is
honest, because the flag never established permission in practice. Adopted.

## Decision

Adopt Option D.

1. **Retire the attestation from runtime decisions.** `redistribution_approved`
   is no longer a startup prerequisite or a routing-eligibility input. Remove
   `require_redistribution_approval`, the `redistribution_unattested` selection
   reason, the attestation filter and count in the console, and the
   restart-required classification for that leaf when the key is removed.
2. **Keep concrete public-profile prerequisites.** A public-invited or
   public-paid profile still fails closed unless its factual prerequisites hold,
   including at least one enabled upstream account. The refusal names the missing
   configuration condition rather than asking for an attestation. All existing
   credential, model-policy, plan, budget, personal-binding, health, quota, rate,
   and disclosure checks remain in force.
3. **Make the operator's responsibility explicit.** The deployment documentation
   and configuration examples state that confirming and maintaining the right to
   use an upstream account for the selected deployment is the operator's
   responsibility. EggPool does not verify upstream terms and does not grant
   redistribution permission.
4. **Retire the key without a cliff.** During the 0.9.0 tolerance release,
   the configuration parser still accepts `redistribution_approved` as a
   well-typed boolean, ignores its value, and emits one bounded startup and
   check-config notice naming the retired key and the release boundary at which
   it will become an unknown-key error. The key stops being accepted in 0.9.1:
   in that release the field is removed from the configuration model, so the
   normal deny-unknown-fields behavior rejects it. The notice carries no account
   secret and no legal claim.
5. **Keep personal accounts governed by their real fences.** Accounts installed
   through the personal-upstream path are ordinary enabled accounts. On a public
   profile they remain subject to the account's grants, member binding, model
   policy, budgets, limits, and health. In the multi-instance cluster mode of
   ADR-0043, member self-service installation is refused because it writes
   node-local files; operator-provisioned accounts remain the only supported
   cluster path.
6. **Amend the canonical wording on acceptance.** Acceptance amends the
   specification's owner-side responsibility wording (invariants 13 and related
   sections), terminology, and roadmap wording that says redistribution requires
   an operator-approved account flag. Existing accepted records stay immutable;
   this ADR supersedes ADR-0013 decision 3 only, and ADR-0013's profile
   separation, fail-closed prerequisites, operator-owned ingress, payment
   boundary, and evidence gate remain in force.

## Consequences

### Positive

- Public profiles require a factual account resource rather than an unverifiable
  legal declaration.
- Member personal accounts and operator-configured accounts follow the same
  eligibility rules; the current silent exclusion disappears.
- Configuration is smaller and its failure messages name something the operator
  can actually verify and fix.
- The software no longer implies a compliance check it cannot perform.

### Negative

- EggPool does not record an operator's assertion about upstream permission, and
  no diagnostic can show one. Operators must document their own compliance
  outside the instance.
- Existing configuration files carrying the key will load during the tolerant
  release and then fail as unknown-key input in the following release unless the
  operator removes the leaf. The two-step retirement is intentional.

### Neutral or deferred

- No schema migration and no public protocol change are involved.
- Whether a future product should offer an operator-authored policy record or
  audit note is out of scope. It would not be a runtime permission check.
- The historical plan, tests, closure record, and accepted ADR that introduced
  the field remain as written.

## Compatibility and migration

- **Existing public configurations:** if they already have an enabled account,
  they start without any additional attestation. Their existing
  `redistribution_approved` values are ignored during the tolerant release and
  produce a bounded notice.
- **Public profiles with only disabled or no accounts:** still fail closed; the
  refusal names the enabled-account prerequisite.
- **Removal release:** once the field is removed, the normal unknown-field
  rejection applies. This must be stated in the tolerance notice so the break is
  not silent.
- **Member personal accounts:** installing one on a public profile no longer
  produces an ineligible account. Its grant and binding rules are unchanged.
- **Local and inherit profiles:** behavior is unchanged apart from no longer
  reading the inert key; no public profile gate is added to local mode.
- **Schema:** none. No migration is added or modified.

## Security and reliability implications

This removes a gate that did not enforce security or upstream authorization. It
does not remove any concrete authorization fence. The profile opt-in remains
fail closed, enabled accounts are still required, credentials still resolve and
fail closed, and every account-specific binding and model-policy check remains.
The removal makes the trust boundary truthful: upstream terms compliance is an
operator duty, not a runtime security control. Diagnostics stay secret-free; the
retirement notice reports the key name and release boundary only, never account
credentials or account secrets.

## Verification

- A public-invited and a public-paid configuration with one enabled, unattested
  account starts; a configuration with no enabled account still fails closed and
  names the enabled-account prerequisite.
- Eligibility under a public profile no longer produces
  `redistribution_unattested`; disabled-account, credential, personal-binding,
  grant, model-policy, budget, health, quota, and rate checks still exclude or
  admit exactly as before.
- A personal account installed through the member path is selectable under a
  public profile when its other gates pass.
- A configuration carrying `redistribution_approved` loads in the tolerant
  release, emits exactly one bounded notice at startup and on check-config, and
  has the value ignored. A non-boolean value is still a configuration error.
- The tolerance guard and deployment-vocabulary guard are updated to assert the
  retired behavior; the full default and `--no-default-features` Rust suites and
  the tooling suite pass.
- Documentation states that the operator, not the code, is responsible for
  upstream terms and no shipped text claims a runtime permission check.

## Supersession

This record supersedes ADR-0013 decision 3 only. ADR-0013 decisions 1, 2, and
4-7 remain in force. On acceptance, the canonical specification, terminology,
and roadmap wording that requires per-account attestation are amended to match
this decision; historical ADRs, implementation plans, and closure records are not
rewritten.
