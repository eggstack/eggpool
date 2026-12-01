//! The public site surface.
//!
//! These pages exist only under an operator-public deployment profile. They
//! are rendered from the published generation's immutable branding snapshot,
//! never from live configuration and never from the filesystem, so a request
//! costs no SQLite read and no disk access.
//!
//! The surface is gated twice on purpose. The router mounts it only under an
//! operator-public profile, and `authenticate` returns early for a public
//! path before the access-state read. The second gate is state-aware on
//! purpose: the profile-blind public list cannot express "this path exists
//! only under a public profile".

use std::sync::Arc;

use axum::{
    extract::{Path, State},
    http::{StatusCode, header},
    response::{IntoResponse, Response},
};

use super::{
    AppState,
    dashboard::{html_escape, html_response},
};
use crate::public_site::{BrandAsset, PublicSiteBranding, SITE_CSS};

/// Which operator asset a request addresses.
#[derive(Clone, Copy)]
enum AssetSlot {
    Logo,
    Favicon,
}

/// The branding snapshot of the currently published generation.
async fn branding(state: &AppState) -> Option<Arc<PublicSiteBranding>> {
    let lease = state.runtime.acquire().await.ok()?;
    Some(lease.generation().public_site().clone())
}

/// The landing page.
pub(in crate::server) async fn site_landing(State(state): State<AppState>) -> Response {
    let Some(branding) = branding(&state).await else {
        return public_site_unavailable();
    };
    html_response(render_landing(
        &branding,
        state.server.registration().is_some(),
    ))
}

/// The pricing page.
pub(in crate::server) async fn site_pricing(State(state): State<AppState>) -> Response {
    let Some(branding) = branding(&state).await else {
        return public_site_unavailable();
    };
    html_response(render_pricing(&branding))
}

/// The operator logo, addressed by its digest.
pub(in crate::server) async fn site_logo(
    State(state): State<AppState>,
    Path(digest): Path<String>,
) -> Response {
    asset_response(&state, &digest, AssetSlot::Logo).await
}

/// The operator favicon, addressed by its digest.
pub(in crate::server) async fn site_favicon(
    State(state): State<AppState>,
    Path(digest): Path<String>,
) -> Response {
    asset_response(&state, &digest, AssetSlot::Favicon).await
}

/// Serve one operator asset.
///
/// A digest that is not the current one, or a slot with no asset, is a 404:
/// never another generation's bytes and never a fallback to a default image.
async fn asset_response(state: &AppState, digest: &str, slot: AssetSlot) -> Response {
    let Some(branding) = branding(state).await else {
        return public_site_unavailable();
    };
    let asset = match slot {
        AssetSlot::Logo => branding.logo.as_ref(),
        AssetSlot::Favicon => branding.favicon.as_ref(),
    };
    match asset {
        Some(asset) if asset.digest == digest => branded_asset_response(asset),
        _ => StatusCode::NOT_FOUND.into_response(),
    }
}

/// The asset response.
///
/// An operator asset is untrusted input: the media type comes from an
/// allowlist, the size is bounded, and the response forbids any execution
/// context so a hostile SVG cannot act as a document.
fn branded_asset_response(asset: &BrandAsset) -> Response {
    (
        [
            (header::CONTENT_TYPE, asset.media_type),
            (header::CACHE_CONTROL, "public, max-age=31536000, immutable"),
            (
                axum::http::HeaderName::from_static("x-content-type-options"),
                "nosniff",
            ),
            (
                axum::http::HeaderName::from_static("content-security-policy"),
                "default-src 'none'",
            ),
        ],
        asset.bytes.to_vec(),
    )
        .into_response()
}

/// The response when no generation can be acquired.
fn public_site_unavailable() -> Response {
    (
        StatusCode::SERVICE_UNAVAILABLE,
        [(header::CONTENT_TYPE, "text/html; charset=utf-8")],
        "<!DOCTYPE html><html lang=\"en\"><head><meta charset=\"utf-8\"><title>Unavailable</title></head><body><h1>Public site unavailable</h1></body></html>",
    )
        .into_response()
}

/// The landing page body.
///
/// The registration action appears only when the registration surface is
/// mounted, so a public site without self-service never advertises a route
/// that answers 404.
fn render_landing(branding: &PublicSiteBranding, registration_available: bool) -> String {
    let brand = html_escape(&branding.brand_name);
    let register = if registration_available {
        "<a class=\"site-button alt\" href=\"/site/register\">Create an account</a>         "
    } else {
        ""
    };
    let logo = branding
        .logo
        .as_ref()
        .map(|asset| {
            format!(
                "<img class=\"site-logo\" src=\"/site/static/logo/{}\" alt=\"{brand}\">",
                html_escape(&asset.digest)
            )
        })
        .unwrap_or_default();
    let body = format!(
        "<header class=\"site-header\">{logo}<div><h1 class=\"site-brand\">{brand}</h1>         <p class=\"site-tagline\">{tagline}</p></div></header>         <section class=\"site-card\"><p>{intro}</p></section>         <div class=\"site-actions\">{register}<a class=\"site-button\" href=\"/login\">Sign in</a>         <a class=\"site-button alt\" href=\"/site/pricing\">Pricing</a></div>{legal}",
        logo = logo,
        brand = brand,
        tagline = html_escape(&branding.tagline),
        intro = html_escape(&branding.intro),
        register = register,
        legal = legal_links(branding),
    );
    render_shell(&brand, &body, branding)
}

/// The pricing page body.
fn render_pricing(branding: &PublicSiteBranding) -> String {
    let brand = html_escape(&branding.brand_name);
    let body = format!(
        "<header class=\"site-header\"><div><h1 class=\"site-brand\">{brand}</h1>         <p class=\"site-tagline\">Pricing</p></div></header>         <section class=\"site-card\"><p>{copy}</p></section>         <div class=\"site-actions\"><a class=\"site-button alt\" href=\"/site\">Back</a>         <a class=\"site-button\" href=\"/login\">Sign in</a></div>{legal}",
        brand = brand,
        copy = html_escape(&branding.pricing_copy),
        legal = legal_links(branding),
    );
    render_shell(&brand, &body, branding)
}

/// The legal links, when the operator configured any.
fn legal_links(branding: &PublicSiteBranding) -> String {
    let mut links = String::new();
    if !branding.terms_url.is_empty() {
        links.push_str(&format!(
            "<a href=\"{}\">Terms</a>",
            html_escape(&branding.terms_url)
        ));
    }
    if !branding.privacy_url.is_empty() {
        links.push_str(&format!(
            "<a href=\"{}\">Privacy</a>",
            html_escape(&branding.privacy_url)
        ));
    }
    if links.is_empty() {
        return String::new();
    }
    format!("<nav class=\"site-links\">{links}</nav>")
}

/// The page shell.
///
/// This is deliberately not the admin layout: the admin shell hardcodes the
/// admin brand and the admin navigation, and an admin link on a public page
/// would leak the dashboard's existence.
fn render_shell(brand: &str, body: &str, branding: &PublicSiteBranding) -> String {
    let favicon = branding
        .favicon
        .as_ref()
        .map(|asset| {
            format!(
                "<link rel=\"icon\" href=\"/site/static/favicon/{}\">",
                html_escape(&asset.digest)
            )
        })
        .unwrap_or_default();
    format!(
        "<!DOCTYPE html>\n<html lang=\"en\">\n<head>\n<meta charset=\"utf-8\">\n         <meta name=\"viewport\" content=\"width=device-width, initial-scale=1\">\n         <title>{brand}</title>\n{favicon}\n<style>\n         :root{{--site-primary:{primary};--site-accent:{accent}}}\n{css}\n</style>\n         </head>\n<body>\n<div class=\"site-shell\">\n{body}\n         <footer class=\"site-footer\">{brand}</footer>\n</div>\n</body>\n</html>\n",
        brand = brand,
        favicon = favicon,
        primary = html_escape(&branding.primary_color),
        accent = html_escape(&branding.accent_color),
        css = SITE_CSS,
        body = body,
    )
}
