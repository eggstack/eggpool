# Security Hardening Milestone 006 — Decision Brief

Status: blocked. No implementation is authorized.

Milestone: `security-hardening` M006 — release artifact signature authority.

Source plan: `plans/implementation/security-hardening/006-release-artifact-signature-authority.md`.

## Objective

Verify a release artifact independently of the HTTPS origin that served it without
weakening ADR-0001's dependency-light installer. A compromised release origin or
TLS chain alone must not be enough to install a different binary.

## Current facts

- `rust/src/operations/update.rs` verifies a SHA-256 digest resolved from the
  GitHub release API; `scripts/install.sh` verifies a checksum sidecar.
- Neither verifies an independent signature.
- No accepted ADR defines a signature mechanism, key custody, key rotation, or
  installer/update fallback behavior.
- No signing key is provisioned in the release environment.
- The implementation plan remains `blocked`; the security-hardening roadmap and
  `plans/registry.md` retain the blocker.

## Required decision

Accept an ADR that fixes all of the following before implementation:

1. The signature mechanism and what the artifact bytes cover.
2. Who holds signing keys, how they are provisioned, and how they rotate.
3. How the installer and `eggpool update` refuse a modified artifact.
4. Whether an unsigned fallback exists for new releases and, if so, the explicit
   transition defined by the ADR.

## Options

- **Accepted signature-authority ADR plus implementation.** Add signing to the
  release workflow, verification before staging in the updater, and verification
  in the installer, with failure-path tests. This is the only path that satisfies
  the milestone's exit conditions.
- **Temporary transition defined by the ADR.** The ADR may explicitly define a
  time-bounded unsigned transition; it must still name the mechanism, custody,
  rotation, and refusal behavior before the transition ends.

## Rejected shortcuts

- Treating a checksum sidecar as equivalent to a signature: both are fetched from
  or trusted through the same serving origin, so a compromised origin can replace
  both.
- Treating TLS or a successful download as independent verification.
- Adding an unsigned fallback for new releases without an accepted ADR transition.
- Provisioning signing keys or choosing key custody in an implementation change
  without the ADR.
- Recording M006 as closed or conditionally closed while this decision is absent.

## Operational prerequisites

- An accepted signature-authority ADR.
- Signing-key custody and rotation ownership.
- Signing-key provisioning in the release environment.
- Installer and updater refusal behavior for an altered artifact.
- Dependent verification: artifact modified after publication is refused by both
  the installer and `eggpool update`; a valid signature installs; key rotation
  is documented; no unsigned fallback exists unless the ADR defines the
  transition.

## Disposition

`security-hardening` M006 remains `blocked` and visible in the roadmap and
registry. This brief does not select a mechanism or authorize a change to
`operations/update.rs`, `scripts/install.sh`, or the release workflow.
