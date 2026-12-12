## Summary

`without_retry()` and `redirect_policy()` are *disable* switches, but they are gated behind the very features they disable. A client that cannot compile the call has no way to assert "this request does not retry" or "this request does not follow redirects".

## Current state

```rust
// request.rs
#[cfg(feature = "logical-retry")]
#[must_use]
pub fn without_retry(mut self) -> Self {
    self.retry = Some(RetryPolicy::default());
    self
}

// request.rs / client.rs
#[cfg(feature = "redirects")]
#[must_use]
pub fn redirect_policy(mut self, policy: RedirectPolicy) -> Self {
    self.redirect = Some(policy);
    self
}
```

`RedirectPolicy` itself lives in `pub mod redirect`, which is `#[cfg(feature = "redirects")]`. `RetryPolicy` lives in `pub mod retry`, which is `#[cfg(feature = "logical-retry")]` and owns the optional `getrandom` and `httpdate` dependencies.

When the feature is off, the capability is already absent, so the setter is semantically a no-op. The problem is purely that the API is not reachable.

## The real blocker is the backing state

The setters cannot simply be ungated, because their backing fields are gated too:

- `Request.redirect: Option<RedirectPolicy>` and `RequestBuilder.redirect` — gated on `redirects`
- `Request.retry: Option<RetryPolicy>` and `RequestBuilder.retry` — gated on `logical-retry`
- `ClientBuilder.redirect` and `ClientConfig.redirect` — gated on `redirects`

## Measured scope on 0.3.0

`redirects`-gated sites: 31 across 8 files — `request.rs` (11), `client.rs` (7), `pipeline/retry.rs` (7), `response.rs` (2), `pipeline/prepare.rs` (1), `pipeline/hop.rs` (1), `lib.rs` (1), `client/config.rs` (1).

`logical-retry`-gated sites: 37 across 7 files — `request.rs` (17), `client.rs` (8), `client/config.rs` (4), `error.rs` (3), `lib.rs` (2), `pipeline/redirect.rs` (1), `pipeline/prepare.rs` (1), `pipeline/hop.rs` (1).

`RedirectPolicy` is referenced in 8 files outside `redirect.rs`.

## Two viable shapes

**(a) Ungate the policy types and fields.** `redirect.rs` has no optional dependencies of its own — the `redirects` feature is empty — and its URL-specific helpers are already individually gated on `high-level-url`, so the module looks close to being ungatable as-is. `RetryPolicy` is harder, because `logical-retry` owns the `getrandom`/`httpdate` optional dependencies; the ungated `without_retry()` should therefore set an always-present boolean (for example `retry_disabled`) that the gated retry loop consults, rather than storing an `Option<RetryPolicy>`.

**(b) Introduce one ungated request-policy struct** that carries the disable flags, leaving the feature-gated policy types exactly as they are.

Shape (a) is the smaller change and keeps the existing `Option<RetryPolicy>`/`Option<RedirectPolicy>` semantics intact for clients that do enable those features.

## Why it matters

One-shot protocol clients — OAuth token exchanges, device-code polling, webhook delivery — need exactly this guarantee: one attempt, no redirects. Today the only way to express it in eggfetch is to compile the whole high-level policy bundle and then switch the behavior off per request, which defeats the purpose of the minimal feature profile.

This is currently blocking [eggstack/eggpass](https://github.com/eggstack/eggpass) from depending on eggfetch with a minimal profile.

## Acceptance

- With `--no-default-features --features native-http1,tls-rustls`, both `without_retry()` and `redirect_policy()` are callable on the builder.
- When `logical-retry`/`redirects` are enabled, the values are honored exactly as they are today.
- The existing feature graph and defaults are otherwise unchanged.
