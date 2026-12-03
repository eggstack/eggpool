//! Public-site branding snapshot.
//!
//! The deployment profile decides whether a public site exists at all; this
//! module owns the *content* of that site and nothing else. It resolves
//! operator configuration plus at most two operator images into one immutable
//! snapshot that a published generation carries, so a request never reads
//! configuration and never touches the filesystem.
//!
//! Two rules decide what happens when an operator asset is unusable, and they
//! must not be blurred:
//!
//! * An inability to honour an operator *declaration* — an asset directory
//!   that is missing, is not a directory, or cannot be listed — fails the
//!   generation build. The operator asked for something the instance cannot
//!   provide.
//! * A malformed *optional value inside it* — a file that is too large, has a
//!   refused name or extension, or cannot be read — degrades that one slot to
//!   the embedded default and records one secret-free diagnostic.
//!
//! The second rule is not a "starts degraded" violation: a logo is not a
//! prerequisite, the fallback is a complete and correct rendering, and it can
//! neither grant access nor weaken a control.

use std::{path::Path, sync::Arc};

use sha2::{Digest, Sha256};

use crate::{config::Config, deployment::DeploymentProfile};

/// Longest operator-supplied file name echoed in a diagnostic.
const MAX_DIAGNOSTIC_VALUE_BYTES: usize = 64;

/// Largest operator asset accepted, in bytes.
const ASSET_MAX_BYTES: u64 = 512 * 1024;

/// The slots an operator may fill.
const ASSET_SLOTS: [&str; 2] = ["logo", "favicon"];

/// The allowlisted media types, keyed by file extension.
const ASSET_MEDIA_TYPES: [(&str, &str); 6] = [
    ("svg", "image/svg+xml"),
    ("png", "image/png"),
    ("webp", "image/webp"),
    ("jpg", "image/jpeg"),
    ("jpeg", "image/jpeg"),
    ("ico", "image/x-icon"),
];

/// Embedded default brand name.
const DEFAULT_BRAND_NAME: &str = "EggPool";
/// Embedded default tagline.
const DEFAULT_TAGLINE: &str = "One gateway, many upstreams.";
/// Embedded default landing paragraph.
const DEFAULT_INTRO: &str = "A single endpoint in front of several upstream providers, with per-account routing, \
     quota windows, and an audited usage history.";
/// Embedded default pricing body.
const DEFAULT_PRICING_COPY: &str = "This deployment does not publish plan prices. Ask the operator for the plans and terms \
     that apply to you.";
/// Embedded default primary color.
const DEFAULT_PRIMARY_COLOR: &str = "#16202c";
/// Embedded default accent color.
const DEFAULT_ACCENT_COLOR: &str = "#2f7d5c";

/// The embedded stylesheet.
///
/// It is a Rust constant rather than a file under the runtime asset tree so
/// the public surface introduces no second asset-manifest scheme.
pub const SITE_CSS: &str = r#":root{
--site-primary:#16202c;
--site-accent:#2f7d5c;
--site-page:#f6f8fb;
--site-surface:#ffffff;
--site-surface-2:#f1f5f9;
--site-text:#111c26;
--site-muted:#5a6875;
--site-border:#e0e7ee;
--site-border-strong:#c4d0db;
--site-radius:14px;
--site-radius-sm:10px;
--site-radius-xs:8px;
--site-max:68rem;
--site-shadow:0 1px 2px rgba(17,28,38,.05),0 10px 28px rgba(17,28,38,.06);
--site-font:system-ui,-apple-system,"Segoe UI",Roboto,"Helvetica Neue",Arial,sans-serif;
--site-mono:ui-monospace,SFMono-Regular,"SF Mono",Menlo,Consolas,"Liberation Mono",monospace;
--chart-1:#3b82f6;
--chart-2:#8b5cf6;
--chart-3:#10b981;
--chart-4:#f59e0b;
--chart-5:#ef4444;
--chart-6:#94a3b8;
}
*,*::before,*::after{box-sizing:border-box}
html{-webkit-text-size-adjust:100%;min-width:0}
body{margin:0;font-family:var(--site-font);font-size:16px;line-height:1.6;color:var(--site-text);
background:var(--site-page);overflow-wrap:anywhere;-webkit-font-smoothing:antialiased}
a{color:var(--site-accent)}
h1,h2,h3{line-height:1.25;letter-spacing:-.015em}
.site-shell{width:100%;max-width:var(--site-max);margin:0 auto;padding:clamp(1rem,4vw,2.25rem) clamp(1rem,4vw,1.5rem) 3rem}
.site-header{display:flex;flex-wrap:wrap;align-items:center;justify-content:space-between;gap:1rem;margin-bottom:1.25rem;min-width:0}
.site-identity{display:flex;align-items:center;gap:.7rem;min-width:0}
.site-logo{width:2.25rem;height:2.25rem;flex:0 0 auto;border-radius:var(--site-radius-xs);object-fit:contain}
.site-brand-text{display:flex;flex-direction:column;min-width:0}
.site-brand{font-size:1.15rem;font-weight:650;margin:0;color:var(--site-text);text-decoration:none;letter-spacing:-.01em}
.site-tagline{margin:.1rem 0 0;color:var(--site-muted);font-size:.88rem}
.site-main{display:block;min-width:0}
.site-nav{display:flex;flex-wrap:wrap;align-items:center;gap:.2rem;min-width:0;margin:0 0 1.75rem;padding:.35rem;
background:var(--site-surface);border:1px solid var(--site-border);border-radius:var(--site-radius);box-shadow:var(--site-shadow)}
.site-nav a{display:inline-block;padding:.42rem .75rem;border-radius:var(--site-radius-xs);color:var(--site-text);
font-weight:550;font-size:.94rem;text-decoration:none;overflow-wrap:anywhere}
.site-nav a:hover{background:var(--site-surface-2)}
.site-nav.site-back{margin-bottom:1rem}
.site-legal-link{color:var(--site-accent);font-weight:600}
.site-hero{margin:0 0 1.5rem;padding:clamp(1.35rem,4.5vw,2.5rem);background:var(--site-surface);
border:1px solid var(--site-border);border-radius:var(--site-radius);box-shadow:var(--site-shadow)}
.site-hero h1{margin:0 0 .4rem;font-size:clamp(1.8rem,5vw,2.55rem);letter-spacing:-.025em}
.site-hero-subtitle{margin:0 0 .9rem;font-size:clamp(1.02rem,2.5vw,1.2rem);color:var(--site-muted);font-weight:500}
.site-hero-copy{margin:0;max-width:46rem;font-size:1.05rem}
.site-hero-copy p{margin:0 0 .6rem}
.site-hero-copy p:last-child{margin-bottom:0}
.site-summary{margin:.2rem 0 0;max-width:46rem;font-size:1.04rem}
.site-freshness{margin:.55rem 0 1.25rem;color:var(--site-muted);font-size:.85rem}
.site-cards{display:grid;grid-template-columns:repeat(auto-fit,minmax(15rem,1fr));gap:.9rem;margin:0 0 1.75rem}
.site-card-link{display:block;padding:1.05rem 1.15rem;background:var(--site-surface);border:1px solid var(--site-border);
border-radius:var(--site-radius);box-shadow:var(--site-shadow);text-decoration:none;color:inherit;overflow-wrap:anywhere}
.site-card-link:hover{border-color:var(--site-border-strong)}
.site-card-link h3{margin:0 0 .3rem;font-size:1rem;color:var(--site-text)}
.site-card-link p{margin:0;color:var(--site-muted);font-size:.9rem}
.site-card{min-width:0;background:var(--site-surface);border:1px solid var(--site-border);border-radius:var(--site-radius);
padding:clamp(1.05rem,3vw,1.6rem);margin-bottom:1.25rem;box-shadow:var(--site-shadow);overflow-wrap:anywhere}
.site-card h1{margin:0 0 .4rem;font-size:clamp(1.55rem,4vw,2.05rem)}
.site-card h2{margin:0 0 .8rem;font-size:1.12rem}
.site-subtitle{margin:0 0 1rem;color:var(--site-muted);font-size:1.02rem}
.site-intro{font-size:1.08rem;font-weight:500}
.site-note{color:var(--site-muted)}
.site-prose p{margin:0 0 1rem}
.site-prose p:last-child{margin-bottom:0}
.site-actions{display:flex;flex-wrap:wrap;gap:.6rem;margin:1.15rem 0 0}
.site-header .site-actions{margin:0}
.site-button{display:inline-block;max-width:100%;padding:.6rem 1.05rem;border:1px solid transparent;border-radius:var(--site-radius-xs);
text-decoration:none;font:inherit;font-weight:600;font-size:.95rem;text-align:center;color:#fff;background:var(--site-primary);overflow-wrap:anywhere}
.site-button.alt{background:var(--site-accent)}
.site-metrics{display:grid;grid-template-columns:repeat(auto-fit,minmax(min(100%,10.5rem),1fr));gap:.75rem;margin:0 0 1.25rem}
.site-metric{min-width:0;padding:.8rem .9rem;background:var(--site-surface-2);border:1px solid var(--site-border);border-radius:var(--site-radius-sm)}
.site-metric dt{color:var(--site-muted);font-size:.82rem}
.site-metric dd{margin:.25rem 0 0;font-size:1.25rem;font-weight:650;font-variant-numeric:tabular-nums;letter-spacing:-.01em}
.site-table-wrap{width:100%;max-width:100%;min-width:0;overflow-x:auto;overscroll-behavior-x:contain;-webkit-overflow-scrolling:touch;
margin:.75rem 0 1rem;border:1px solid var(--site-border);border-radius:var(--site-radius-sm);background:var(--site-surface)}
.site-table-wrap table{width:100%;min-width:38rem;border-collapse:collapse;background:transparent;font-variant-numeric:tabular-nums}
.site-facts table{min-width:0}
.site-facts th{text-transform:none;font-size:.88rem;color:var(--site-text);font-weight:600}
.site-table-wrap th,.site-table-wrap td{padding:.6rem .75rem;border-bottom:1px solid var(--site-border);text-align:left;vertical-align:top;overflow-wrap:anywhere}
.site-table-wrap th{background:var(--site-surface-2);color:var(--site-muted);font-size:.8rem;font-weight:650;letter-spacing:.04em;text-transform:uppercase}
.site-table-wrap tbody tr:last-child td{border-bottom:0}
.site-card form p{margin:.9rem 0}
.site-card label{font-weight:550}
.site-card input{width:100%;max-width:30rem;padding:.6rem .7rem;border:1px solid var(--site-border);border-radius:var(--site-radius-xs);
background:var(--site-surface);color:var(--site-text);font:inherit}
.site-card button{padding:.6rem 1rem;border:0;border-radius:var(--site-radius-xs);background:var(--site-primary);color:#fff;font:inherit;font-weight:600;cursor:pointer}
.site-card .status{padding:.65rem .8rem;border-left:.25rem solid var(--site-accent);background:var(--site-surface-2);border-radius:var(--site-radius-xs)}
.site-links{display:flex;gap:1rem;flex-wrap:wrap;margin-top:1.5rem;font-size:.9rem}
.site-footer{margin-top:2.5rem;padding-top:1.15rem;border-top:1px solid var(--site-border);font-size:.85rem;color:var(--site-muted);
display:flex;flex-wrap:wrap;gap:.4rem 1.25rem;align-items:center}
.site-footer a{color:var(--site-muted)}
.site-footer-brand{font-weight:650;color:var(--site-text)}
.site-footer-links{display:flex;flex-wrap:wrap;gap:1rem}
.site-docs{display:grid;grid-template-columns:minmax(0,15rem) minmax(0,1fr);gap:1.5rem;align-items:start}
.site-docs-nav{padding:.9rem 1rem;background:var(--site-surface);border:1px solid var(--site-border);border-radius:var(--site-radius);box-shadow:var(--site-shadow)}
.site-docs-nav-title{margin:0 0 .55rem;color:var(--site-muted);font-size:.76rem;font-weight:650;letter-spacing:.06em;text-transform:uppercase}
.site-docs-nav ul{margin:0;padding:0;list-style:none;display:flex;flex-direction:column;gap:.1rem}
.site-docs-nav a{display:block;padding:.35rem .55rem;border-radius:var(--site-radius-xs);color:var(--site-text);font-size:.92rem;text-decoration:none}
.site-docs-nav a:hover{background:var(--site-surface-2)}
.site-docs-nav a[aria-current=page]{background:var(--site-surface-2);font-weight:650}
.site-docs-body{min-width:0}
.site-doc-section{margin:0 0 1.6rem}
.site-doc-section h2{margin:0 0 .55rem;font-size:1.12rem}
.site-doc-section p{margin:0 0 .8rem}
.site-list{margin:0 0 .8rem;padding-left:1.15rem}
.site-list li{margin:.2rem 0}
.site-code{margin:0 0 .9rem;padding:.85rem 1rem;background:var(--site-surface-2);border:1px solid var(--site-border);
border-radius:var(--site-radius-sm);overflow-x:auto;font-family:var(--site-mono);font-size:.84rem;line-height:1.55;white-space:pre}
.site-code code{font:inherit}
.site-chart{display:block;width:100%;height:auto;margin:0 0 .8rem;overflow:visible}
.site-chart-grid line{stroke:var(--site-border);stroke-width:1}
.site-chart-grid text,.site-chart-axis text{fill:var(--site-muted);font-family:var(--site-font);font-size:11px;font-variant-numeric:tabular-nums}
.site-chart-axis text{text-anchor:middle}
.site-chart-seg-0{fill:var(--chart-1)}
.site-chart-seg-1{fill:var(--chart-2)}
.site-chart-seg-2{fill:var(--chart-3)}
.site-chart-seg-3{fill:var(--chart-4)}
.site-chart-seg-4{fill:var(--chart-5)}
.site-chart-other{fill:var(--chart-6)}
.site-legend{display:flex;flex-wrap:wrap;gap:.3rem 1.1rem;margin:0;padding:0;list-style:none;font-size:.85rem;color:var(--site-muted)}
.site-legend li{display:flex;align-items:center;gap:.4rem;min-width:0;overflow-wrap:anywhere}
.site-swatch{width:.7rem;height:.7rem;border-radius:3px;flex:0 0 auto}
.site-swatch-0{background:var(--chart-1)}
.site-swatch-1{background:var(--chart-2)}
.site-swatch-2{background:var(--chart-3)}
.site-swatch-3{background:var(--chart-4)}
.site-swatch-4{background:var(--chart-5)}
.site-swatch-other{background:var(--chart-6)}
@media(max-width:52rem){
 .site-docs{grid-template-columns:1fr}
 .site-docs-nav ul{flex-direction:row;flex-wrap:wrap}
 .site-docs-nav a{padding:.3rem .5rem}
}
@media(max-width:26rem){
 .site-metrics{grid-template-columns:1fr}
 .site-actions{gap:.5rem}
 .site-card{padding:.9rem}
}
@media(prefers-color-scheme:dark){
 :root{color-scheme:dark;--site-page:#0b1117;--site-surface:#131c25;--site-surface-2:#1b2631;--site-text:#e7eef4;--site-muted:#9babb9;
 --site-border:#25333f;--site-border-strong:#35485a;--site-shadow:0 1px 2px rgba(0,0,0,.45),0 12px 30px rgba(0,0,0,.35);
 --chart-1:#60a5fa;--chart-2:#a78bfa;--chart-3:#34d399;--chart-4:#fbbf24;--chart-5:#f87171;--chart-6:#94a3b8}
 .site-brand{color:var(--site-text)}
 .site-nav a:hover,.site-docs-nav a:hover{background:var(--site-surface-2)}
 .site-card input{color:var(--site-text);background:var(--site-page);border-color:var(--site-border)}
}
"#;

/// One operator-supplied image.
#[derive(Clone)]
pub struct BrandAsset {
    pub bytes: Arc<[u8]>,
    pub media_type: &'static str,
    /// The first eight hexadecimal characters of the sha256 of the bytes.
    pub digest: String,
}

impl std::fmt::Debug for BrandAsset {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("BrandAsset")
            .field("media_type", &self.media_type)
            .field("digest", &self.digest)
            .field("bytes", &self.bytes.len())
            .finish()
    }
}

/// The immutable branding snapshot a published generation carries.
#[derive(Clone, Debug)]
pub struct PublicSiteBranding {
    pub brand_name: String,
    pub tagline: String,
    pub intro: String,
    pub pricing_copy: String,
    pub primary_color: String,
    pub accent_color: String,
    pub terms_url: String,
    pub privacy_url: String,
    pub logo: Option<BrandAsset>,
    pub favicon: Option<BrandAsset>,
    /// The digest over the whole resolved snapshot. A stale asset URL can
    /// never serve another generation's bytes.
    pub digest: String,
    /// Secret-free operator diagnostics, one per refused asset slot.
    pub diagnostics: Vec<String>,
}

/// Why an operator asset was refused.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AssetRefusal {
    /// The name carries a path separator.
    PathSeparator,
    /// The name carries a parent-directory sequence.
    PathTraversal,
    /// The name is hidden.
    HiddenName,
    /// The name is not the slot name.
    ForeignName,
    /// The extension is not on the allowlist.
    UnsupportedMediaType,
}

impl AssetRefusal {
    /// The secret-free reason a diagnostic reports.
    pub const fn reason(self) -> &'static str {
        match self {
            Self::PathSeparator => "the name contains a path separator",
            Self::PathTraversal => "the name contains a parent-directory sequence",
            Self::HiddenName => "the name is hidden",
            Self::ForeignName => "the name is not the asset slot name",
            Self::UnsupportedMediaType => "the media type is not allowed",
        }
    }
}

/// Failures raised while resolving the branding snapshot.
///
/// The message names the operator's own directory, bounded, and never a file
/// content, a credential, or an environment value.
#[derive(Debug, thiserror::Error)]
pub enum PublicSiteError {
    #[error("public site asset directory is unavailable: {detail}")]
    AssetDirectory { detail: String },
}

/// The resolved branding without any operator asset.
pub fn default_for(config: &Config) -> PublicSiteBranding {
    let site = &config.public_site;
    let mut branding = PublicSiteBranding {
        brand_name: or_default(&site.brand_name, DEFAULT_BRAND_NAME),
        tagline: or_default(&site.tagline, DEFAULT_TAGLINE),
        intro: or_default(&site.intro, DEFAULT_INTRO),
        pricing_copy: or_default(&site.pricing_copy, DEFAULT_PRICING_COPY),
        primary_color: or_default(&site.primary_color, DEFAULT_PRIMARY_COLOR),
        accent_color: or_default(&site.accent_color, DEFAULT_ACCENT_COLOR),
        terms_url: site.terms_url.trim().to_owned(),
        privacy_url: site.privacy_url.trim().to_owned(),
        logo: None,
        favicon: None,
        digest: String::new(),
        diagnostics: Vec::new(),
    };
    branding.digest = snapshot_digest(&branding);
    branding
}

/// Resolve the branding snapshot for a deployment profile.
///
/// A closed profile resolves to the embedded default without touching the
/// filesystem at all: no file is opened and no directory is listed.
pub fn resolve(
    config: &Config,
    profile: DeploymentProfile,
) -> Result<PublicSiteBranding, PublicSiteError> {
    if !profile.is_operator_public() {
        return Ok(default_for(config));
    }
    let mut branding = default_for(config);
    let Some(directory) = config.public_site.assets_dir.as_deref() else {
        return Ok(branding);
    };
    let names = list_asset_names(directory)?;
    let mut diagnostics = Vec::new();
    for slot in ASSET_SLOTS {
        match resolve_slot(Path::new(directory), slot, &names) {
            Ok(Some(asset)) => match slot {
                "logo" => branding.logo = Some(asset),
                _ => branding.favicon = Some(asset),
            },
            Ok(None) => {}
            Err(refusal) => {
                diagnostics.push(asset_diagnostic(slot, refusal));
            }
        }
    }
    branding.diagnostics = diagnostics;
    branding.digest = snapshot_digest(&branding);
    Ok(branding)
}

/// List the candidate file names of the operator asset directory.
fn list_asset_names(directory: &str) -> Result<Vec<String>, PublicSiteError> {
    let path = Path::new(directory);
    let metadata = std::fs::metadata(path).map_err(|_| PublicSiteError::AssetDirectory {
        detail: format!(
            "the configured directory {} cannot be read",
            bounded_value(directory)
        ),
    })?;
    if !metadata.is_dir() {
        return Err(PublicSiteError::AssetDirectory {
            detail: format!(
                "the configured path {} is not a directory",
                bounded_value(directory)
            ),
        });
    }
    let entries = std::fs::read_dir(path).map_err(|_| PublicSiteError::AssetDirectory {
        detail: format!(
            "the configured directory {} cannot be listed",
            bounded_value(directory)
        ),
    })?;
    let mut names = Vec::new();
    for entry in entries {
        let entry = entry.map_err(|_| PublicSiteError::AssetDirectory {
            detail: format!(
                "the configured directory {} cannot be listed",
                bounded_value(directory)
            ),
        })?;
        names.push(entry.file_name().to_string_lossy().into_owned());
    }
    names.sort();
    Ok(names)
}

/// Resolve one slot's asset from the candidate names.
///
/// A refusal is reported for the first candidate that fails a rule; a later
/// acceptable candidate still wins, because a refused extra file is an
/// operator nuisance, not a reason to hide a working logo.
fn resolve_slot(
    directory: &Path,
    slot: &str,
    names: &[String],
) -> Result<Option<BrandAsset>, AssetRefusal> {
    let mut refusal: Option<AssetRefusal> = None;
    for name in names {
        if !is_slot_candidate(slot, name) {
            continue;
        }
        let media_type = match classify_asset_name(slot, name) {
            Ok(classified) => classified,
            Err(refused) => {
                refusal.get_or_insert(refused);
                continue;
            }
        };
        let path = directory.join(name);
        let Ok(metadata) = std::fs::metadata(&path) else {
            refusal.get_or_insert(AssetRefusal::ForeignName);
            continue;
        };
        if !metadata.is_file() {
            refusal.get_or_insert(AssetRefusal::ForeignName);
            continue;
        }
        if metadata.len() > ASSET_MAX_BYTES {
            refusal.get_or_insert(AssetRefusal::UnsupportedMediaType);
            continue;
        }
        let Ok(bytes) = std::fs::read(&path) else {
            refusal.get_or_insert(AssetRefusal::ForeignName);
            continue;
        };
        let digest = short_digest(&bytes);
        return Ok(Some(BrandAsset {
            bytes: Arc::from(bytes.into_boxed_slice()),
            media_type,
            digest,
        }));
    }
    match refusal {
        Some(refused) => Err(refused),
        None => Ok(None),
    }
}

/// Whether a directory entry could name the slot's asset.
fn is_slot_candidate(slot: &str, name: &str) -> bool {
    let stem = match name.rsplit_once('.') {
        Some((stem, _)) => stem,
        None => name,
    };
    stem == slot || stem == format!(".{slot}")
}

/// Decide whether a candidate file name may serve a slot.
///
/// The rules are pure so they can be exercised directly: the name must be a
/// bare file name, must not traverse, must not be hidden, must be exactly the
/// slot name, and must carry an allowlisted extension.
pub fn classify_asset_name(slot: &str, candidate: &str) -> Result<&'static str, AssetRefusal> {
    if candidate.contains("..") {
        return Err(AssetRefusal::PathTraversal);
    }
    if candidate.contains('/') || candidate.contains('\\') {
        return Err(AssetRefusal::PathSeparator);
    }
    if candidate.starts_with('.') {
        return Err(AssetRefusal::HiddenName);
    }
    let Some((stem, extension)) = candidate.rsplit_once('.') else {
        return Err(AssetRefusal::UnsupportedMediaType);
    };
    if stem != slot {
        return Err(AssetRefusal::ForeignName);
    }
    ASSET_MEDIA_TYPES
        .iter()
        .find(|(allowed, _)| *allowed == extension)
        .map(|(_, media_type)| *media_type)
        .ok_or(AssetRefusal::UnsupportedMediaType)
}

/// The secret-free diagnostic one refused slot produces.
fn asset_diagnostic(slot: &str, refusal: AssetRefusal) -> String {
    format!(
        "public site {slot} asset was not applied: {}",
        refusal.reason()
    )
}

/// The operator value, or the embedded default when it is blank.
fn or_default(value: &str, fallback: &str) -> String {
    let trimmed = value.trim();
    if trimmed.is_empty() {
        fallback.to_owned()
    } else {
        trimmed.to_owned()
    }
}

/// Bound an operator-supplied value echoed in a diagnostic.
fn bounded_value(value: &str) -> String {
    if value.len() <= MAX_DIAGNOSTIC_VALUE_BYTES {
        return value.to_owned();
    }
    let mut end = MAX_DIAGNOSTIC_VALUE_BYTES;
    while !value.is_char_boundary(end) {
        end -= 1;
    }
    format!("{}...", &value[..end])
}

/// The first eight hexadecimal characters of the sha256 of the bytes.
fn short_digest(bytes: &[u8]) -> String {
    let mut encoded = String::with_capacity(8);
    for byte in bytes.iter().take(4) {
        encoded.push_str(&format!("{byte:02x}"));
    }
    encoded
}

/// The digest over the whole resolved snapshot.
fn snapshot_digest(branding: &PublicSiteBranding) -> String {
    let mut hasher = Sha256::new();
    for part in [
        branding.brand_name.as_str(),
        branding.tagline.as_str(),
        branding.intro.as_str(),
        branding.pricing_copy.as_str(),
        branding.primary_color.as_str(),
        branding.accent_color.as_str(),
        branding.terms_url.as_str(),
        branding.privacy_url.as_str(),
    ] {
        hasher.update(part.as_bytes());
        hasher.update([0u8]);
    }
    for asset in [branding.logo.as_ref(), branding.favicon.as_ref()] {
        match asset {
            Some(asset) => {
                hasher.update(asset.digest.as_bytes());
                hasher.update(asset.media_type.as_bytes());
            }
            None => {
                hasher.update(b"-");
            }
        }
        hasher.update([0u8]);
    }
    short_digest(&hasher.finalize())
}
