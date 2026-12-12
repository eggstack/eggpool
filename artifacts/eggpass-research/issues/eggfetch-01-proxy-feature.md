## Summary

The `proxy` feature pulls the entire `http1` alias, so a consumer that only wants eggfetch's proxy support also compiles in the logical-retry policy, the redirect policy, and the Basic-auth policy — none of which the proxy transport uses.

## Current state

```toml
proxy = [
    "http1",              # -> native-http1, high-level-url, logical-retry, redirects, basic-auth
    "tls-rustls",
    "tokio/io-util",
    "high-level-url",
    "dep:eggfetch-http-connect",
    "dep:base64",
]

http1 = ["native-http1", "high-level-url", "logical-retry", "redirects", "basic-auth"]
```

## Evidence that the extra features are unnecessary

The modules gated on those features are disjoint from the proxy path.

Gated on `redirects`: `response.rs`, `request.rs`, `pipeline/prepare.rs`, `pipeline/hop.rs`, `pipeline/retry.rs`, `client.rs`, `lib.rs`, `client/config.rs`.

Gated on `logical-retry`: `request.rs`, `pipeline/redirect.rs`, `pipeline/prepare.rs`, `pipeline/hop.rs`, `client.rs`, `error.rs`, `lib.rs`, `client/config.rs`.

Gated on `basic-auth`: `request.rs`, `pipeline/redirect.rs`, `pipeline/retry.rs`, `lib.rs`, `auth.rs`.

The proxy implementation lives in `proxy.rs`, `transport/proxy.rs`, and `pipeline/proxy_dispatch.rs`. None of those three files reference `logical-retry`, `redirects`, or `basic-auth`; the only `cfg` hits inside `proxy.rs` are `#[cfg(feature = "proxy")]` markers.

## Verified

On `eggfetch-core` 0.3.0, replacing `"http1"` with `"native-http1"` in the `proxy` feature and building with:

```sh
cargo build --no-default-features --features native-http1,tls-rustls,proxy
```

compiles successfully. The only diagnostic is the pre-existing dead-code warning for `hyper_legacy_is_canceled` in `src/error.rs`, which is unrelated to this change.

## Proposed change

```toml
proxy = [
    "native-http1",
    "tls-rustls",
    "tokio/io-util",
    "high-level-url",
    "dep:eggfetch-http-connect",
    "dep:base64",
]
```

## Why it matters

Downstream consumers that want eggfetch's proxy support currently have no way to take it without also linking the high-level request-policy bundle. That forces projects that pin different eggfetch profiles to carry two copies of eggfetch-core in one binary, which is exactly what downstream server projects have been trying to avoid.

Note that `high-level-url` stays in this feature — the proxy feature already lists it explicitly — so this change removes the policy bundle but **not** the `url`/IDNA/ICU closure. That closure is tracked separately.

## Acceptance

- `cargo build --no-default-features --features native-http1,tls-rustls,proxy` succeeds.
- `cargo tree -e features` for that build reports no `logical-retry`, `redirects`, or `basic-auth` feature on `eggfetch-core`.
- The default feature set and the `http1`/`http2` aliases are unchanged.
