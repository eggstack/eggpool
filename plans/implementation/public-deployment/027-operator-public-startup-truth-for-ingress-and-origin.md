# Public Deployment Milestone 027 — Operator-public startup truth for ingress and origin

Status: implemented

Repository baseline: `4d7c41dc` (branch `feat/routing-exposure-provider-family-correction`)

Source roadmap:

- `plans/subsystems/public-deployment-roadmap.md#milestone-27--operator-public-startup-truth-for-ingress-and-origin`

Long-term requirements:

- `plans/000-long-term-specification.md#2-end-state-invariants-normative`
- `plans/000-long-term-specification.md#3-ownership-boundaries-normative`
- `plans/002-long-term-roadmap.md#phase-6--optional-operator-public-deployment-opt-in-profiles`

Applicable ADRs:

- `plans/adrs/ADR-0013-deployment-profiles-and-authorized-upstream-redistribution.md`
- `plans/adrs/ADR-0025-discovery-artefacts-and-one-declared-origin.md`

No new ADR is required. The roadmap keeps TLS termination and ingress
operator-owned and this milestone adds no listener, no certificate handling, and
no proxy. It adds one startup diagnostic and extends the existing prerequisite
set that ADR-0013 already assigns to a profile.

Primary class: polish

## 1. Objective

An operator who runs an operator-public profile is told, at startup and in
`check-config`, the two things they must own and may have missed: inference
credentials on a non-loopback plaintext listener with no declared proxy, and a
public profile that declared no origin, which silently removes the canonical
link, the social tags, and the sitemap.

## 2. Why this milestone is ready

M001 (profile prerequisites), M005/M017/M023 (public surface, discovery
artefacts, and the one declared origin) are closed. The warning pattern, the
prerequisite pattern, and the origin projection all exist. No dependency is open.

## 3. Current implementation evidence

- `rust/src/server` contains no TLS acceptor: the runtime serves HTTP and leaves
  termination to the operator, as the roadmap's ownership boundary states.
- `rust/src/server/auth.rs` requires HTTPS or a trusted proxy peer for remote
  browser login only. `/v1` accepts `Authorization: Bearer` and `x-api-key` on
  any interface, so an inference credential on a wildcard plaintext listener
  crosses the network in clear text.
- `rust/src/runtime.rs` prints a transport descriptor for the billing endpoint
  and nothing about the listener's own posture; `check-config` prints the
  resolved profile and the attested-account count.
- `ServerState::public_origin` is a projection of `[registration].base_url`.
  `rust/src/deployment.rs::check_prerequisites` requires that leaf for
  `public-invited` only; `public-paid` checks the attestation, the billing
  endpoint, and the billing token, and nothing else.
- M023 made the canonical link, the Open Graph and Twitter tags, and
  `/site/sitemap.xml` depend on that origin: without it the page publishes its
  description alone and the sitemap answers `404`. A `public-paid` operator
  following the deployment guide never sets the leaf, so the most market-facing
  profile publishes the least discoverable site.

## 4. Invariants that must not regress

- No in-process TLS, ACME client, certificate store, or proxy is introduced;
  ingress stays operator-owned.
- The warning never blocks a start and never prints a credential, peer address,
  or header value.
- The origin remains one declared leaf; no second origin source and no reflected
  `Host` header.
- `local` behavior is unchanged and emits neither the warning nor the
  prerequisite.
- The existing double check (config validation and generation build) still
  refuses a profile whose prerequisites do not hold.
- No migration, no new configuration leaf, and no route change.

## 5. Scope

In scope: one startup diagnostic, one `check-config` line, the origin
prerequisite for `public-paid`, and the documentation and tests.

Out of scope: TLS termination, certificate management, a Host allowlist, CORS, an
access log, and any change to how `trusted_proxies` is interpreted.

## 6. Required production changes

1. **Listener posture warning.** On every serve path, warn once when the
   resolved deployment profile is operator-public, the configured bind host is
   not loopback (`127.0.0.0/8`, `::1`, or an IPv4-mapped loopback), and
   `[security].trusted_proxies` is empty. The text states that inference
   credentials traverse this listener in clear text, that TLS must terminate in
   front of the instance, and that the proxy peer belongs in
   `[security].trusted_proxies`. It names no peer and no credential.
2. **`check-config` listener line.** Print the bind scope (loopback, wildcard,
   or a specific host) and whether a trusted proxy is declared, beside the
   profile and attested-account lines. No secret and no peer address.
3. **Origin prerequisite for both operator-public profiles.** Extend
   `check_prerequisites` so `public-paid` requires the same
   `[registration].base_url` that `public-invited` already requires, with the
   existing named-key diagnostic. Keep one origin: the leaf's name is historical
   (it was introduced for verification links) and is documented as the
   instance's declared public origin. A new `[server].public_url` leaf was
   rejected because it creates a second origin that must agree with the first.
4. **Documentation.** State the inference-credential TLS requirement in
   `docs/deployment.md` and `docs/firewall.md`, the paid profile's new
   prerequisite in `docs/deployment.md`, and the restart consequence for an
   existing paid instance in `docs/upgrading.md`.

## 7. Ordered work packages

### Work package A — The warning predicate and text

Intent: the missing edge is visible without reading the guide.

Required changes: a predicate over (profile, bind host, trusted-proxy list) and
the warning call on the serve path, following the existing warning helpers.

Acceptance evidence: a unit matrix over loopback, wildcard, specific host,
empty and non-empty proxy lists, and `local`/`public-invited`/`public-paid`;
the exact emitted line in the closure.

### Work package B — `check-config` line

Intent: the same fact is visible before the process starts.

Required changes: the listener line in the diagnostics detail.

Acceptance evidence: the command's output for a loopback and a wildcard
configuration, with the profile lines unchanged.

### Work package C — Paid-profile origin prerequisite

Intent: a paid instance never publishes a site without canonical metadata.

Required changes: the prerequisite extension and its message reuse.

Acceptance evidence: `resolve("public-paid", config)` refuses without the leaf
and accepts with it; the diagnostic names the key; the existing invited
diagnostic is unchanged.

### Work package D — Documentation and guards

Intent: the operator is told before the restart.

Required changes: the three documents; a guard that the paid prerequisite and
the warning predicate exist and that no TLS dependency entered the runtime.

Acceptance evidence: the doc sections and the guard.

## 8. Failure, cancellation, restart, contention semantics

The warning is emitted once per construction and holds no state; it cannot fail
a request or a start. The prerequisite is evaluated at config load and again at
generation build, exactly as the existing ones are, so a reload that would
publish an origin-less paid profile is refused rather than warned about. No
task, lock, or cache is added.

## 9. Compatibility and migration

No migration and no schema change. An existing `public-paid` instance that
never set the leaf refuses to start after upgrade until the leaf is set; that is
a deliberate fail-closed change and is documented as an upgrade step. A
`public-invited` instance already has the leaf. A `local` instance is
unaffected, and a wildcard public listener without a declared proxy keeps
running with a warning rather than being refused.

## 10. Required tests

- Unit: the prerequisite matrix for `local`, `public-invited`, and
  `public-paid` with and without the origin.
- Unit: the warning predicate matrix, including IPv4-mapped loopback and the
  wildcard forms `0.0.0.0` and `[::]`.
- Integration: the serve path emits the warning exactly once for a wildcard
  public configuration and not at all for a loopback or proxied one.
- Command: `check-config` prints the listener line without a secret or peer
  address.
- Serial Rust execution per the repository rule.

## 11. Required verification commands

```bash
cargo fmt --manifest-path rust/Cargo.toml --all -- --check
cargo clippy --manifest-path rust/Cargo.toml --workspace --all-targets -- -D warnings
cargo test --manifest-path rust/Cargo.toml --workspace --all-targets -- --test-threads=1
cargo check --manifest-path rust/Cargo.toml --workspace --all-targets --no-default-features
cargo clippy --manifest-path rust/Cargo.toml --workspace --all-targets --no-default-features -- -D warnings
uv run python scripts/validate_release_docs.py
uv run pytest tests/tooling/ -q --tb=short
```

Plus a live run: a paid-profile configuration without the leaf refuses to
start; with it, `/site/sitemap.xml` and the page's canonical link are present.

## 12. Documentation updates

- `docs/deployment.md` — profile prerequisites and the inference-credential TLS
  statement.
- `docs/firewall.md` — the proxy and TLS requirement for `/v1`.
- `docs/upgrading.md` — the paid-profile upgrade step.
- `CHANGELOG.md` — the new prerequisite and the diagnostic.
- `architecture/deep-dive-deployment.md` — only if it enumerates the
  prerequisites.

## 13. Acceptance criteria

- A `public-paid` configuration with no declared origin refuses with the
  configuration key named; with the leaf set, the sitemap and the canonical link
  are present.
- A non-loopback operator-public listener with no declared proxy logs one
  secret-free warning per start and prints the listener line in `check-config`.
- A loopback listener, a declared proxy, and a `local` profile emit neither.
- No TLS, ACME, proxy, route, or configuration leaf is added.

## 14. Stop conditions

Stop and report if the origin requirement cannot reuse the one declared leaf
without a second source, if the warning needs request-time peer data, or if the
work starts to implement TLS or an access log (the latter belongs to Security
Hardening M002).

## 15. Closure evidence required

The prerequisite matrix results, the exact warning text, the `check-config`
output for both bind scopes, a live paid-profile sitemap and canonical proof,
and a statement that ingress ownership is unchanged.

## 16. Handoff notes

The warning must not fire for a proxy on the same host that connects over
loopback: that deployment binds loopback and is already covered. Do not add a
TLS dependency; the roadmap and ADR-0013 keep termination operator-owned. The
paid-profile prerequisite is a startup refusal, so record it in the upgrade
guide rather than only in the deployment guide.
