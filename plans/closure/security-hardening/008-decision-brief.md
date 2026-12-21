# Security Hardening Milestone 008 — Decision Brief

Status: blocked. No implementation is authorized.

Milestone: `security-hardening` M008 — `russh` advisory resolution.

Source plan: `plans/implementation/security-hardening/008-russh-advisory-resolution.md`.

## Objective

Return `cargo deny check advisories` to green without adding or extending an
advisory exception, while preserving or explicitly retiring the shipped SSH proxy
behavior.

## Current facts

- `rust/Cargo.toml` exact-pins `eggress = "=1.0.12"` with the
  `eggress-outbound` / SSH support; `cargo tree -i russh` resolves
  `russh 0.62.7` through `eggress-transport-ssh 1.0.12`.
- `deny.toml` carries explicit, expiring exceptions for
  `RUSTSEC-2026-0492` (`russh 0.62.7`, fixed in 0.63.1),
  `RUSTSEC-2026-0495` (`russh 0.62.7`, fixed in 0.65.0), and the
  documented `RUSTSEC-2023-0071` `rsa` reachability through the same stack.
  The comments require re-review on any Eggress/`russh`/SSH-key change and no
  later than 2026-12-31.
- crates.io has an Eggress 1.0.13 release, but its SSH dependency has not been
  verified; its existence is not resolution evidence.
- No accepted ADR currently authorizes vendoring a patched `russh` line or
  removing the default `ssh` feature.

## Required paths

At least one of these paths must exist before M008 can close:

1. **Approved Eggress release.** An Eggress release permits `russh >=0.65`, the
   exact dependency is updated with its lockfile, and SSH proxy behavior is
   requalified and tested.
2. **Vendoring ADR.** An accepted ADR selects a patched `0.62.x` line, defines
   its maintenance and provenance, and the vendored dependency is requalified.
3. **No-SSH ADR.** An accepted ADR removes the default `ssh` feature, names the
   resulting release policy, and either documents SSH proxy behavior as
   explicitly unsupported or provides an accepted replacement.

## Rejected shortcuts

- Adding, extending, or renewing an advisory ignore or exception to reach a green
  gate.
- Treating Eggress 1.0.13's crates.io presence as resolution without verifying
  its SSH dependency and requalifying the locked graph.
- Updating the dependency without the accepted release path.
- Vendoring or removing default SSH without the required accepted ADR.
- Downgrading, suppressing, or misreporting the advisory gate.

## Operational prerequisites

- The upstream release fact or accepted ADR selected by the path above.
- Updated `Cargo.toml` and `Cargo.lock` with the locked release build and
  dependency-policy check for the accepted resolution.
- Requalification of SSH proxy behavior, or an explicit accepted statement that
  it is unsupported.
- Re-review and removal of the now-unneeded advisory exceptions, including the
  `rsa` reachability exception if the resolved graph changes.

## Disposition

`security-hardening` M008 remains `blocked` and visible in the roadmap and
registry. No advisory exception is added, extended, or bypassed; `deny.toml` and
the Eggress pin remain unchanged.
