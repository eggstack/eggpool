## Summary

The crate already has a native, URL-free execution surface, but there is no way to *construct* a request through the builder API without enabling `high-level-url`. A consumer on the `native-http1` profile therefore cannot use `RequestBuilder` at all.

## Current state

`Client::get(&str)` and `Client::post(&str)` are both gated:

```rust
#[cfg(feature = "high-level-url")]
pub fn get(&self, url: &str) -> Result<RequestBuilder> { ... }
```

They are gated because they parse with `url::Url`, which applies IDNA normalization to the host.

## The closure this pulls in

```toml
high-level-url = ["dep:url", "dep:percent-encoding"]
```

`url` 2.5 pulls in `idna` -> `idna_adapter` -> the ICU crates (`icu_normalizer`, `icu_properties`, `icu_collections`, `icu_locale_core`, `icu_normalizer_data`, `icu_properties_data`, `icu_provider`, `tinystr`, `writeable`, `yoke`, `zerovec`, `litemap`, `potential_utf`, `utf8_iter`, `utf_types`, `zerotrie`, `zerofrom`). Measured on a scratch crate depending on `url = "2.5.8"` alone: 37 packages resolved, of which roughly 22 are the ICU/IDNA closure.

## What already exists

`Client::execute_http_body(http::Request<B>, NativeRequestOptions)` is the native surface. It takes an already-built `http::Request`, derives origin facts from the parsed `http::Uri` (no `url::Url`, no IDNA), and applies no implicit redirects, logical retries, cookies, authentication, decompression, or decoded-body limits. `NativeRequestOptions` carries a per-request `Timeout` and typed `TransportHints`.

So the crate can already execute a request without `url`. Only the builder entry point is missing.

## Proposed change

Add ungated builder entry points that accept an `http::Uri`, for example:

```rust
pub fn get_uri(&self, uri: &http::Uri) -> Result<RequestBuilder>
pub fn post_uri(&self, uri: &http::Uri) -> Result<RequestBuilder>
```

or an equivalent `RequestBuilder` constructor that takes an `http::Uri`. These should dispatch through the same native path and honor the same per-request `Timeout` and body-size cap that `execute_http_body` already supports.

## Why it matters

Server-side consumers that embed eggfetch generally do not want IDNA and the ICU tables in their binary: it is a large, security-sensitive dependency surface for a function most ASCII hostnames do not need, and it exists only because URL parsing was routed through `url::Url` rather than `http::Uri`.

Today, a consumer that wants the builder API and wants to stay off `high-level-url` has no option at all — it must either enable the feature or drop down to hand-building `http::Request` values.

## Acceptance

- With `--no-default-features --features native-http1,tls-rustls`, a `RequestBuilder` can be constructed from an `http::Uri` and dispatched.
- The existing `high-level-url` entry points keep their current behavior and signatures.
- No new mandatory dependency is introduced.
