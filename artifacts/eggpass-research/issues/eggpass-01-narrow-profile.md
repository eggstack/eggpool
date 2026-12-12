## Summary

`eggpass-auth` depends on a wider set of crates than the OAuth mechanism itself needs. That width is invisible to anyone using the `eggpass` CLI, but it is charged in full to every server-side project that embeds `eggpass-auth` as a library.

## Current state

```toml
[dependencies]
base64 = "0.23.1"
eggfetch-core = { version = "0.3.0", default-features = false, features = [
    "http1",              # -> native-http1, high-level-url, logical-retry, redirects, basic-auth
    "logical-retry",
    "redirects",
    "tls-rustls",
    "tls-native-roots",
] }
rand = "0.10.3"
serde = { version = "1.0.229", features = ["derive"] }
serde_json = "1.0.154"
sha2 = "0.11.1"
tokio = { version = "1.54.1", features = ["macros", "rt", "sync", "time"] }
tokio-util = { version = "0.7", features = ["rt"] }
url = "2.5.8"
```

Two independent costs follow from this.

### 1. The `url` dependency pulls the whole ICU/IDNA closure

This is `eggpass-auth`'s **own** direct dependency, not something inherited from eggfetch's feature set, so it cannot be avoided by narrowing the eggfetch profile alone.

Measured on a scratch crate depending on `url = "2.5.8"` and nothing else: 37 packages resolved, of which roughly 22 are the IDNA/ICU closure — `idna`, `idna_adapter`, `icu_normalizer`, `icu_properties`, `icu_collections`, `icu_locale_core`, `icu_normalizer_data`, `icu_properties_data`, `icu_provider`, `tinystr`, `writeable`, `yoke`, `zerovec`, `zerotrie`, `zerofrom`, `litemap`, `potential_utf`, `utf8_iter`, `utf_types`.

`eggpass-auth` uses `url` for endpoint validation, building the authorization URL's query, parsing the callback URL's query, and form encoding. The important detail: **`form_urlencoded` on its own does not pull `idna` — only `url` does.** The form-encoding need is therefore separable from the URL-parsing need.

### 2. The `http1` alias and `tls-native-roots` pull capabilities the crate does not use

`http1` expands to `native-http1 + high-level-url + logical-retry + redirects + basic-auth`.

Of those, `logical-retry` and `redirects` are requested by `eggpass-auth` only so that each request can **turn them off** (`.without_retry()`, `.redirect_policy(RedirectPolicy::new(false, 0))`). The crate's own documented contract is "redirects and automatic retries are disabled for each request" — but expressing that currently requires compiling the whole policy bundle in.

`basic-auth` is not needed at all: `.without_auth()` is available ungated, and the crate sets its bearer headers explicitly.

`tls-native-roots` is a separate concern. `eggpass-auth` accepts a **caller-owned** `eggfetch_core::Client` and never creates one, so the host application already owns the TLS trust decision. Forcing the `tls-native-roots` feature at the library level adds the OS certificate store to every host's binary — a second TLS trust plane beside whatever the host has already chosen — even when the host configured WebPKI-only.

## Proposed change

- Depend on `eggfetch-core` with `default-features = false, features = ["native-http1", "tls-rustls"]`.
- Drop the `url` dependency; use `http::Uri` for endpoint validation and callback parsing, `form_urlencoded` for form bodies, and a small query-pair helper for the authorization URL and callback query.
- Keep `sha2`, `rand`, `base64`, `serde`, `serde_json`, and `tokio-util` as they are.

## Blocked on

- [eggstack/eggfetch#32](https://github.com/eggstack/eggfetch/issues/32) — a builder entry point that accepts an `http::Uri`, so a `native-http1` client can construct requests without `high-level-url`.
- [eggstack/eggfetch#33](https://github.com/eggstack/eggfetch/issues/33) — `without_retry()` and `redirect_policy()` callable without the `redirects`/`logical-retry` features.

Both are additive changes to eggfetch's public API and neither alters existing behavior.

## Why it matters

`eggpass-auth` is a library, and its consumers are typically LAN-facing proxies that keep a deliberately narrow dependency and trust profile. Today, embedding it adds the ICU/IDNA closure plus the high-level request-policy bundle, and forces an OS-root trust plane onto hosts that did not ask for one. The OAuth protocol itself needs none of that: it is a handful of form POSTs and one callback query parse.

## Acceptance

- `cargo tree -e features` for a consumer of `eggpass-auth` reports `eggfetch-core` with only `native-http1` and `tls-rustls`.
- No `url`, `idna`, or `icu_*` package appears in the consumer's resolved graph.
- The public API of `eggpass-auth` is unchanged; PKCE, state, nonce, device-code polling, refresh-token rotation, and the redacted `Debug` output all behave exactly as they do today.
