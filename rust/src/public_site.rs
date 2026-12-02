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
pub const SITE_CSS: &str = r#":root{--site-primary:#16202c;--site-accent:#2f7d5c}
*{box-sizing:border-box}
body{margin:0;font-family:system-ui,-apple-system,"Segoe UI",Roboto,sans-serif;line-height:1.55;
color:#16202c;background:#f6f8fa}
.site-shell{max-width:56rem;margin:0 auto;padding:2.5rem 1.25rem}
.site-header{display:flex;align-items:center;gap:.75rem;margin-bottom:2rem}
.site-logo{width:2.5rem;height:2.5rem;border-radius:.5rem;object-fit:contain}
.site-brand{font-size:1.35rem;font-weight:650;margin:0}
.site-tagline{margin:.15rem 0 0;color:#5b6772}
.site-card{background:#fff;border:1px solid #e2e7ec;border-radius:.75rem;padding:1.5rem;
margin-bottom:1.25rem}
.site-actions{display:flex;flex-wrap:wrap;gap:.75rem;margin:1.5rem 0}
.site-button{display:inline-block;padding:.65rem 1.1rem;border-radius:.5rem;text-decoration:none;
font-weight:600;color:#fff;background:var(--site-primary)}
.site-button.alt{background:var(--site-accent)}
.site-links{display:flex;gap:1rem;flex-wrap:wrap;margin-top:2rem;font-size:.9rem}
.site-footer{margin-top:3rem;font-size:.8rem;color:#6b7680}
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
