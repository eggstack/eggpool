//! Console-editable public site content.
//!
//! The public site has two sources of truth and one rule for choosing between
//! them: a stored value wins, an absent value inherits the configured
//! `[public_site]` leaf, and an empty configuration falls back to the
//! embedded default. This module owns the stored half.
//!
//! Two boundaries are deliberate and must not be blurred.
//!
//! * The fixed-page vocabulary is fixed. An operator edits the fields of a
//!   page that already exists; operator-authored Markdown pages live in their
//!   own table and do not change that vocabulary.
//! * Fixed-page fields are bounded plain text. Operator pages store bounded
//!   source Markdown separately; rendered HTML is never persisted.
//!
//! Every mutation writes an admin audit row in the same transaction as the
//! change, so a stored override can always be traced to the administrator who
//! set it.

use crate::{
    config::{
        PUBLIC_SITE_BRAND_NAME_MAX, PUBLIC_SITE_INTRO_MAX, PUBLIC_SITE_PRICING_COPY_MAX,
        PUBLIC_SITE_TAGLINE_MAX, is_absolute_http_url, is_hex_color,
    },
    db::{Database, DatabaseError},
    public_site::PublicSiteBranding,
};
use tokio_rusqlite::rusqlite::{self, OptionalExtension};

/// The fixed page vocabulary, in navigation order.
///
/// The order is the order the public navigation renders. A slug outside this
/// list is not a page: the store refuses it and the renderer never links it.
pub const PAGE_SLUGS: [&str; 8] = [
    "home",
    "stats",
    "pricing",
    "about",
    "faq",
    "terms",
    "privacy",
    "quickstart",
];

/// Longest page title, in characters.
pub const MAX_PAGE_TITLE_CHARS: usize = 120;
/// Longest page subtitle, in characters.
pub const MAX_PAGE_SUBTITLE_CHARS: usize = 300;
/// Longest page body, in characters.
pub const MAX_PAGE_BODY_CHARS: usize = 4_000;
/// Longest currency label, in characters.
pub const MAX_CURRENCY_LABEL_CHARS: usize = 8;
/// Longest terms or privacy URL, in characters.
pub const MAX_URL_CHARS: usize = 2_048;
/// Longest support contact destination, in UTF-8 bytes.
pub const MAX_SUPPORT_CONTACT_BYTES: usize = 2_048;
/// Longest stored theme name, in characters.
pub const MAX_THEME_NAME_CHARS: usize = 128;
/// Longest operator Markdown page slug, in characters.
pub const MARKDOWN_PAGE_SLUG_MAX: usize = 64;
/// Longest operator Markdown page title, in characters.
pub const MARKDOWN_PAGE_TITLE_MAX: usize = 120;
/// Longest operator Markdown page summary, in characters.
pub const MARKDOWN_PAGE_SUMMARY_MAX: usize = 300;
/// Longest operator Markdown page body, in characters.
pub const MARKDOWN_PAGE_BODY_MAX: usize = 20_000;
/// Maximum number of operator pages shown in public navigation.
pub const MARKDOWN_PAGE_NAV_LIMIT: usize = 8;
/// Maximum number of operator pages one instance keeps.
///
/// The page-row read is bounded so a large set cannot make every public page
/// render an unbounded list of links. The navigation renders at most eight of
/// them whatever the bound is.
pub const MARKDOWN_PAGE_LIMIT: usize = 64;

/// Why a public site content operation was refused.
#[derive(Debug, thiserror::Error)]
pub enum PublicSiteContentError {
    /// The slug is not one of the fixed pages.
    #[error("unknown public site page: {0}")]
    UnknownPage(String),
    /// A field exceeded its bound.
    #[error("{field} must be at most {max} characters")]
    TooLong {
        /// The refused field.
        field: &'static str,
        /// The bound it exceeded.
        max: usize,
    },
    /// A color is neither empty nor a `#rrggbb` value.
    #[error("{field} must be empty or a #rrggbb color")]
    InvalidColor {
        /// The refused field.
        field: &'static str,
    },
    /// A URL is neither empty nor an absolute http(s) URL.
    #[error("{field} must be empty or an absolute http(s) URL")]
    InvalidUrl {
        /// The refused field.
        field: &'static str,
    },
    /// A support contact is neither an email address nor an absolute http(s) URL.
    #[error("support_contact must be an email address or an absolute http(s) URL")]
    InvalidSupportContact,
    /// The theme name is not one of the bundled themes.
    #[error("unknown public site theme: {0}")]
    UnknownTheme(String),
    /// The plan does not exist.
    #[error("unknown plan: {0}")]
    UnknownPlan(String),
    /// The Markdown page slug does not match the required grammar.
    #[error("invalid markdown page slug: {0}")]
    InvalidMarkdownSlug(String),
    /// The Markdown page slug belongs to a route reserved by the application.
    #[error("reserved markdown page slug: {0}")]
    ReservedMarkdownSlug(String),
    /// No operator Markdown page has this slug.
    #[error("unknown markdown page: {0}")]
    UnknownMarkdownPage(String),
    /// The navigation position is outside the supported range.
    #[error("nav_position must be between 0 and 1000")]
    InvalidNavPosition(i64),
    /// The store could not be read or written.
    #[error("public site content is unavailable")]
    Database(#[from] DatabaseError),
}

/// The stored instance-level public site state.
///
/// Every override is `None` when the operator has not set one, which is what
/// makes the configured leaf the baseline rather than a dead setting.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PublicSiteState {
    /// The revision the row carries. Any content write bumps it.
    pub revision: i64,
    /// Whether the public stats page publishes figures.
    pub stats_enabled: bool,
    /// The unit a plan price is quoted in, when the operator named one.
    pub currency_label: Option<String>,
    /// Override for the configured brand name.
    pub brand_name: Option<String>,
    /// Override for the configured tagline.
    pub tagline: Option<String>,
    /// Override for the configured landing paragraph.
    pub intro: Option<String>,
    /// Override for the configured pricing body.
    pub pricing_copy: Option<String>,
    /// Override for the configured primary color.
    pub primary_color: Option<String>,
    /// Override for the configured accent color.
    pub accent_color: Option<String>,
    /// Override for the configured terms URL.
    pub terms_url: Option<String>,
    /// Override for the configured privacy URL.
    pub privacy_url: Option<String>,
    /// Operator-declared email address or absolute http(s) support destination.
    pub support_contact: Option<String>,
    /// The public site's theme, absent when it inherits the console's.
    pub theme: Option<String>,
    /// Override for the page canvas colour.
    pub page_color: Option<String>,
    /// Override for the card surface colour.
    pub surface_color: Option<String>,
    /// Override for the tinted surface colour.
    pub surface_alt_color: Option<String>,
    /// Override for the body text colour.
    pub text_color: Option<String>,
    /// Override for the secondary text colour.
    pub muted_color: Option<String>,
    /// Override for the hairline colour.
    pub border_color: Option<String>,
    /// When the row last changed.
    pub updated_at: String,
    /// Which administrator last changed it.
    pub updated_by: Option<String>,
}

/// One stored page.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PublicSitePage {
    /// The fixed slug.
    pub slug: String,
    /// The page title, empty when the operator has not written one.
    pub title: String,
    /// The page subtitle, empty when the operator has not written one.
    pub subtitle: String,
    /// The page body as plain text, empty when the operator has not written one.
    pub body: String,
    /// Whether the page is served and linked.
    pub enabled: bool,
    /// When the row last changed.
    pub updated_at: String,
    /// Which administrator last changed it.
    pub updated_by: Option<String>,
}

/// One plan the operator chose to publish.
///
/// The projection is a reviewed offer: what the plan is called, what it says
/// about itself, what it is quoted at, and the caps a buyer receives. It
/// deliberately carries no policy profile and no enforcement mode, because
/// those describe the operator's internal entitlement model rather than an
/// offer.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PublicPlan {
    /// The plan id.
    pub id: String,
    /// The display name.
    pub name: String,
    /// The plan's own description.
    pub description: String,
    /// The quoted price, in microdollars. Display metadata only.
    pub price_microdollars: i64,
    /// The billing interval the price is quoted on.
    pub interval: String,
    /// The caps the plan grants, one row per window and model scope.
    pub limits: Vec<PublicPlanLimit>,
}

/// One cap row of a published plan.
///
/// The spend cap is published because it is the fact a buyer compares, and it
/// is labelled as a cap rather than a charge. The enforcement mode and the
/// profile reference are not published.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PublicPlanLimit {
    /// The model the cap is scoped to, or `None` for every model.
    pub model_id: Option<String>,
    /// The window the cap applies over: day, five_hour, week, or month.
    pub window: String,
    /// The request cap, when the plan carries one.
    pub max_requests: Option<i64>,
    /// The token cap, when the plan carries one.
    pub max_tokens: Option<i64>,
    /// The spend cap in microdollars, when the plan carries one.
    pub max_microdollars: Option<i64>,
    /// The concurrency cap, when the plan carries one.
    pub max_concurrent: Option<i64>,
}

/// One model's metered rate from the active tariff revision.
///
/// The projection is provider-free by decision: when a model is served by
/// several providers at different rates, each component is the highest of
/// them and `upper_bound` is set, because load-based routing means a caller
/// cannot choose the cheaper provider.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PublicRate {
    /// The model identifier.
    pub model_id: String,
    /// Input price in microdollars per million tokens.
    pub input_price: i64,
    /// Output price in microdollars per million tokens.
    pub output_price: i64,
    /// Cache-read price in microdollars per million tokens.
    pub cache_read_price: i64,
    /// Cache-write price in microdollars per million tokens.
    pub cache_write_price: i64,
    /// Whether every provider path for this model is free.
    pub free: bool,
    /// Whether more than one distinct provider rate backs this row.
    pub upper_bound: bool,
}

/// A validated instance-state write.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StateUpdate {
    /// Whether the public stats page publishes figures.
    pub stats_enabled: bool,
    /// The currency label, or `None` to clear the override.
    pub currency_label: Option<String>,
    /// The brand name override, or `None` to clear it.
    pub brand_name: Option<String>,
    /// The tagline override, or `None` to clear it.
    pub tagline: Option<String>,
    /// The landing paragraph override, or `None` to clear it.
    pub intro: Option<String>,
    /// The pricing body override, or `None` to clear it.
    pub pricing_copy: Option<String>,
    /// The primary color override, or `None` to clear it.
    pub primary_color: Option<String>,
    /// The accent color override, or `None` to clear it.
    pub accent_color: Option<String>,
    /// The terms URL override, or `None` to clear it.
    pub terms_url: Option<String>,
    /// The privacy URL override, or `None` to clear it.
    pub privacy_url: Option<String>,
    /// The support contact override; an empty submission clears the value.
    pub support_contact: Option<String>,
    /// The public site's theme, or `None` to inherit the console's.
    pub theme: Option<String>,
    /// The page canvas colour override, or `None` to clear it.
    pub page_color: Option<String>,
    /// The card surface colour override, or `None` to clear it.
    pub surface_color: Option<String>,
    /// The tinted surface colour override, or `None` to clear it.
    pub surface_alt_color: Option<String>,
    /// The body text colour override, or `None` to clear it.
    pub text_color: Option<String>,
    /// The secondary text colour override, or `None` to clear it.
    pub muted_color: Option<String>,
    /// The hairline colour override, or `None` to clear it.
    pub border_color: Option<String>,
}

/// A validated page write.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PageUpdate {
    /// The fixed slug being written.
    pub slug: String,
    /// The page title.
    pub title: String,
    /// The page subtitle.
    pub subtitle: String,
    /// The page body as plain text.
    pub body: String,
    /// Whether the page is served and linked.
    pub enabled: bool,
}

/// One stored operator-authored Markdown page.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MarkdownPage {
    /// The lower-case kebab-case page slug.
    pub slug: String,
    /// The page title.
    pub title: String,
    /// The page summary.
    pub summary: String,
    /// The page body in source Markdown.
    pub body: String,
    /// Whether the page is publicly served.
    pub enabled: bool,
    /// Whether the page appears in public navigation.
    pub in_nav: bool,
    /// The page position in public navigation.
    pub nav_position: i64,
    /// When the row was last changed.
    pub updated_at: String,
    /// Which administrator last changed the row.
    pub updated_by: Option<String>,
}

/// One operator page's row, without its body.
///
/// The navigation, the footer, and the sitemap all need the same handful of
/// facts about a page rather than the page itself, so they read the row set
/// and the body is only read for the one page a visitor asked for.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MarkdownPageSummary {
    /// The lower-case kebab-case page slug.
    pub slug: String,
    /// The page title.
    pub title: String,
    /// The page summary.
    pub summary: String,
    /// Whether the page is publicly served.
    pub enabled: bool,
    /// Whether the page appears in public navigation.
    pub in_nav: bool,
    /// The page position in public navigation.
    pub nav_position: i64,
}

/// A validated write for an operator-authored Markdown page.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MarkdownPageUpdate {
    /// The lower-case kebab-case page slug.
    pub slug: String,
    /// The page title.
    pub title: String,
    /// The page summary.
    pub summary: String,
    /// The page body in source Markdown.
    pub body: String,
    /// Whether the page is publicly served.
    pub enabled: bool,
    /// Whether the page appears in public navigation.
    pub in_nav: bool,
    /// The page position in public navigation.
    pub nav_position: i64,
}

/// The branding a public page actually renders.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EffectiveBranding {
    /// The product name.
    pub brand_name: String,
    /// The one-line tagline.
    pub tagline: String,
    /// The landing paragraph.
    pub intro: String,
    /// The pricing body.
    pub pricing_copy: String,
    /// The primary color.
    pub primary_color: String,
    /// The accent color.
    pub accent_color: String,
    /// The terms URL, empty when none is configured.
    pub terms_url: String,
    /// The privacy URL, empty when none is configured.
    pub privacy_url: String,
}

/// The operator's stored appearance, as the palette's role overrides.
///
/// The two branding colours arrive through the effective branding because
/// their baseline is the configured leaf; the other roles have no configured
/// baseline, so an absent override is empty and the theme supplies them.
///
/// An empty role is not a colour: it is the instruction to inherit, which is
/// what lets an operator go back to the theme's palette.
pub fn appearance_overrides(
    state: Option<&PublicSiteState>,
    branding: &EffectiveBranding,
) -> crate::theme::PublicPaletteOverrides {
    let stored = |value: Option<&String>| value.cloned().unwrap_or_default();
    crate::theme::PublicPaletteOverrides {
        page: stored(state.and_then(|state| state.page_color.as_ref())),
        surface: stored(state.and_then(|state| state.surface_color.as_ref())),
        surface_alt: stored(state.and_then(|state| state.surface_alt_color.as_ref())),
        text: stored(state.and_then(|state| state.text_color.as_ref())),
        muted: stored(state.and_then(|state| state.muted_color.as_ref())),
        border: stored(state.and_then(|state| state.border_color.as_ref())),
        primary: branding.primary_color.clone(),
        accent: branding.accent_color.clone(),
    }
}

/// The copy a page actually renders, after the embedded default is applied.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EffectivePage {
    /// The stored slug, which is also the page's route key.
    ///
    /// A page that carries its own slug cannot be rendered at another
    /// page's canonical: the route is read from the copy, never guessed from
    /// a title.
    pub slug: String,
    /// The page title.
    pub title: String,
    /// The page subtitle.
    pub subtitle: String,
    /// The page body as plain text.
    pub body: String,
}

/// Whether a slug names one of the fixed pages.
pub fn is_known_slug(slug: &str) -> bool {
    PAGE_SLUGS.contains(&slug)
}

/// Whether a string matches the lower-case kebab-case Markdown page grammar.
pub fn is_valid_markdown_slug(slug: &str) -> bool {
    let bytes = slug.as_bytes();
    if bytes.is_empty() || bytes.len() > MARKDOWN_PAGE_SLUG_MAX {
        return false;
    }
    let mut previous_hyphen = false;
    for (index, byte) in bytes.iter().enumerate() {
        match byte {
            b'a'..=b'z' | b'0'..=b'9' => previous_hyphen = false,
            b'-' if index > 0 && !previous_hyphen => previous_hyphen = true,
            _ => return false,
        }
    }
    !previous_hyphen
}

/// Whether a slug is reserved for a fixed page or application route.
pub fn is_reserved_markdown_slug(slug: &str) -> bool {
    PAGE_SLUGS.contains(&slug)
        || matches!(
            slug,
            "docs"
                | "pages"
                | "register"
                | "verify"
                | "recover"
                | "reset"
                | "invite"
                | "static"
                | "robots.txt"
                | "sitemap.xml"
        )
}

/// The embedded default copy for one page, or `None` for an unknown slug.
///
/// A fresh instance renders a complete site from these before an operator
/// writes anything, so an empty stored row is a normal state rather than a
/// broken page.
pub fn default_page(slug: &str) -> Option<EffectivePage> {
    let (title, subtitle, body) = match slug {
        "home" => (
            "One endpoint for every model you use",
            "Route one API key to every model this instance serves.",
            "Point any OpenAI-compatible client at this instance and call the \
             models it serves. Per-account routing, quota windows, and an audited \
             usage history come from the gateway rather than from each client.",
        ),
        "stats" => (
            "Service statistics",
            "Totals and per-model latency for a period you choose.",
            "These figures describe the whole instance. They name the models in \
             use and how quickly they answer. They publish a share of requests \
             per upstream provider, and they never name an account, a credential, \
             or a member.",
        ),
        "pricing" => (
            "Plans and pricing",
            "What this instance offers and what it is quoted at.",
            "A price here is what the operator published. What a request is \
             charged is metered from the operator's own tariff, so a plan price \
             is never an invoice.",
        ),
        "about" => (
            "About this service",
            "What runs here and who runs it.",
            "This instance is an EggPool gateway. It accepts OpenAI-compatible \
             requests, selects an eligible upstream for the model you asked for, \
             and records usage for the operator's own accounting.",
        ),
        "faq" => (
            "Frequently asked questions",
            "",
            "How do I get a key? Sign in and create a personal token from your \
             account page.\n\nWhich models can I call? The models your plan or \
             profile authorizes. The models page lists them.\n\nWhat happens \
             when I reach a limit? The request is refused with a status you can \
             act on, and the response says which limit was reached.",
        ),
        "terms" => (
            "Terms of use",
            "",
            "The operator has not published terms on this page yet. Ask the \
             operator for the terms that apply to you.",
        ),
        "privacy" => (
            "Privacy",
            "",
            "The operator has not published a privacy notice on this page yet. \
             Ask the operator for the notice that applies to you.",
        ),
        "quickstart" => (
            "Quickstart",
            "Call this instance in two minutes.",
            "Send an OpenAI-compatible request to the base URL below with your \
             personal token in the Authorization header. The models endpoint \
             lists what you are allowed to call.",
        ),
        _ => return None,
    };
    Some(EffectivePage {
        slug: slug.to_owned(),
        title: title.to_owned(),
        subtitle: subtitle.to_owned(),
        body: body.to_owned(),
    })
}

/// The copy a page renders: the stored value when the operator wrote one, and
/// the embedded default when the stored field is blank.
pub fn effective_page(page: &PublicSitePage) -> EffectivePage {
    let fallback = default_page(&page.slug).unwrap_or(EffectivePage {
        slug: page.slug.clone(),
        title: String::new(),
        subtitle: String::new(),
        body: String::new(),
    });
    EffectivePage {
        slug: page.slug.clone(),
        title: pick(&page.title, &fallback.title),
        subtitle: pick(&page.subtitle, &fallback.subtitle),
        body: pick(&page.body, &fallback.body),
    }
}

/// Split a plain-text body into paragraphs on blank lines.
///
/// Consecutive non-blank lines stay together, so an operator can wrap a
/// paragraph without splitting it. The renderer escapes each paragraph, so
/// nothing here has to be trusted.
pub fn body_paragraphs(body: &str) -> Vec<String> {
    let mut paragraphs: Vec<String> = Vec::new();
    let mut current: Vec<&str> = Vec::new();
    for line in body.lines() {
        let line = line.trim();
        if line.is_empty() {
            if !current.is_empty() {
                paragraphs.push(current.join(" "));
                current.clear();
            }
        } else {
            current.push(line);
        }
    }
    if !current.is_empty() {
        paragraphs.push(current.join(" "));
    }
    paragraphs
}

/// The branding a public page renders: the published snapshot with the stored
/// override applied.
///
/// The snapshot is the baseline because it already resolved the configured leaf
/// and the embedded default, so an absent override needs no second lookup.
pub fn effective_branding(
    branding: &PublicSiteBranding,
    state: &PublicSiteState,
) -> EffectiveBranding {
    EffectiveBranding {
        brand_name: pick(
            state.brand_name.as_deref().unwrap_or_default(),
            &branding.brand_name,
        ),
        tagline: pick(
            state.tagline.as_deref().unwrap_or_default(),
            &branding.tagline,
        ),
        intro: pick(state.intro.as_deref().unwrap_or_default(), &branding.intro),
        pricing_copy: pick(
            state.pricing_copy.as_deref().unwrap_or_default(),
            &branding.pricing_copy,
        ),
        primary_color: pick(
            state.primary_color.as_deref().unwrap_or_default(),
            &branding.primary_color,
        ),
        accent_color: pick(
            state.accent_color.as_deref().unwrap_or_default(),
            &branding.accent_color,
        ),
        terms_url: pick(
            state.terms_url.as_deref().unwrap_or_default(),
            &branding.terms_url,
        ),
        privacy_url: pick(
            state.privacy_url.as_deref().unwrap_or_default(),
            &branding.privacy_url,
        ),
    }
}

/// Validate an instance-state write.
///
/// An empty override field means "clear the override", never "store an empty
/// string": that is what lets an operator go back to the configured baseline.
pub fn validate_state(update: &StateUpdate) -> Result<(), PublicSiteContentError> {
    for (field, value, max) in [
        (
            "brand_name",
            update.brand_name.as_deref(),
            PUBLIC_SITE_BRAND_NAME_MAX,
        ),
        (
            "tagline",
            update.tagline.as_deref(),
            PUBLIC_SITE_TAGLINE_MAX,
        ),
        ("intro", update.intro.as_deref(), PUBLIC_SITE_INTRO_MAX),
        (
            "pricing_copy",
            update.pricing_copy.as_deref(),
            PUBLIC_SITE_PRICING_COPY_MAX,
        ),
        (
            "currency_label",
            update.currency_label.as_deref(),
            MAX_CURRENCY_LABEL_CHARS,
        ),
    ] {
        if let Some(value) = value {
            bound(field, value, max, BoundUnit::Characters)?;
        }
    }
    for (field, value) in [
        ("primary_color", update.primary_color.as_deref()),
        ("accent_color", update.accent_color.as_deref()),
        ("page_color", update.page_color.as_deref()),
        ("surface_color", update.surface_color.as_deref()),
        ("surface_alt_color", update.surface_alt_color.as_deref()),
        ("text_color", update.text_color.as_deref()),
        ("muted_color", update.muted_color.as_deref()),
        ("border_color", update.border_color.as_deref()),
    ] {
        if let Some(value) = value
            && !is_hex_color(value)
        {
            return Err(PublicSiteContentError::InvalidColor { field });
        }
    }
    // The theme name has to name a bundled theme, because a name that names
    // nothing would resolve to the default and the operator would not know
    // their choice was ignored.
    if let Some(theme) = update.theme.as_deref() {
        let trimmed = theme.trim();
        if trimmed.chars().count() > MAX_THEME_NAME_CHARS {
            return Err(PublicSiteContentError::TooLong {
                field: "theme",
                max: MAX_THEME_NAME_CHARS,
            });
        }
        // Three accepted states: empty (the code-owned public default), the
        // console alias, and a bundled theme name. Anything else is refused
        // here rather than normalised silently, so a typo is reported to the
        // operator who made it.
        if !trimmed.is_empty()
            && trimmed != crate::theme::PUBLIC_CONSOLE_THEME_ALIAS
            && !crate::theme::THEME_NAMES.contains(&trimmed)
        {
            return Err(PublicSiteContentError::UnknownTheme(trimmed.to_owned()));
        }
    }
    for (field, value) in [
        ("terms_url", update.terms_url.as_deref()),
        ("privacy_url", update.privacy_url.as_deref()),
    ] {
        if let Some(value) = value {
            bound(field, value, MAX_URL_CHARS, BoundUnit::Characters)?;
            if !is_absolute_http_url(value) {
                return Err(PublicSiteContentError::InvalidUrl { field });
            }
        }
    }
    if let Some(value) = update.support_contact.as_deref() {
        bound(
            "support_contact",
            value,
            MAX_SUPPORT_CONTACT_BYTES,
            BoundUnit::Bytes,
        )?;
        if !is_valid_support_contact(value) {
            return Err(PublicSiteContentError::InvalidSupportContact);
        }
    }
    Ok(())
}

/// Validate a page write.
pub fn validate_page(update: &PageUpdate) -> Result<(), PublicSiteContentError> {
    if !is_known_slug(&update.slug) {
        return Err(PublicSiteContentError::UnknownPage(update.slug.clone()));
    }
    bound(
        "title",
        &update.title,
        MAX_PAGE_TITLE_CHARS,
        BoundUnit::Characters,
    )?;
    bound(
        "subtitle",
        &update.subtitle,
        MAX_PAGE_SUBTITLE_CHARS,
        BoundUnit::Characters,
    )?;
    bound(
        "body",
        &update.body,
        MAX_PAGE_BODY_CHARS,
        BoundUnit::Characters,
    )?;
    Ok(())
}

/// Validate an operator Markdown page write without normalising its fields.
pub fn validate_markdown_page(update: &MarkdownPageUpdate) -> Result<(), PublicSiteContentError> {
    if !is_valid_markdown_slug(&update.slug) {
        return Err(PublicSiteContentError::InvalidMarkdownSlug(
            update.slug.clone(),
        ));
    }
    if is_reserved_markdown_slug(&update.slug) {
        return Err(PublicSiteContentError::ReservedMarkdownSlug(
            update.slug.clone(),
        ));
    }
    bound(
        "title",
        &update.title,
        MARKDOWN_PAGE_TITLE_MAX,
        BoundUnit::Characters,
    )?;
    bound(
        "summary",
        &update.summary,
        MARKDOWN_PAGE_SUMMARY_MAX,
        BoundUnit::Characters,
    )?;
    bound(
        "body",
        &update.body,
        MARKDOWN_PAGE_BODY_MAX,
        BoundUnit::Characters,
    )?;
    if !(0..=1000).contains(&update.nav_position) {
        return Err(PublicSiteContentError::InvalidNavPosition(
            update.nav_position,
        ));
    }
    Ok(())
}

/// Read the stored instance state on one gate connection.
///
/// The owner keeps its own statement. A composed page read needs the row
/// inside the acquisition it already holds, and the async entry point below
/// is this same read with the acquisition around it.
pub(crate) fn read_state_on_connection(
    connection: &rusqlite::Connection,
) -> rusqlite::Result<PublicSiteState> {
    connection.query_row(
        "SELECT revision, stats_enabled, currency_label, brand_name, tagline, intro, \
                 pricing_copy, primary_color, accent_color, terms_url, privacy_url, \
                 theme, page_color, surface_color, surface_alt_color, text_color, \
                 muted_color, border_color, support_contact, updated_at, updated_by \
                 FROM public_site_state WHERE singleton = 1",
        [],
        |row| {
            Ok(PublicSiteState {
                revision: row.get(0)?,
                stats_enabled: row.get::<_, i64>(1)? != 0,
                currency_label: row.get(2)?,
                brand_name: row.get(3)?,
                tagline: row.get(4)?,
                intro: row.get(5)?,
                pricing_copy: row.get(6)?,
                primary_color: row.get(7)?,
                accent_color: row.get(8)?,
                terms_url: row.get(9)?,
                privacy_url: row.get(10)?,
                theme: row.get(11)?,
                page_color: row.get(12)?,
                surface_color: row.get(13)?,
                surface_alt_color: row.get(14)?,
                text_color: row.get(15)?,
                muted_color: row.get(16)?,
                border_color: row.get(17)?,
                support_contact: row.get(18)?,
                updated_at: row.get(19)?,
                updated_by: row.get(20)?,
            })
        },
    )
}

/// Read the stored instance state.
pub async fn read_state(database: &Database) -> Result<PublicSiteState, PublicSiteContentError> {
    let state = database
        .call(|connection| read_state_on_connection(connection))
        .await?;
    Ok(state)
}

/// Read every stored page on one gate connection, in vocabulary order.
///
/// The owner keeps its own statement, so a composed read gets the same rows
/// inside the acquisition it already holds.
pub(crate) fn read_pages_on_connection(
    connection: &rusqlite::Connection,
) -> rusqlite::Result<Vec<PublicSitePage>> {
    let mut statement = connection.prepare(
        "SELECT slug, title, subtitle, body, enabled, updated_at, updated_by \
                 FROM public_site_pages",
    )?;
    let rows = statement
        .query_map([], |row| {
            Ok(PublicSitePage {
                slug: row.get(0)?,
                title: row.get(1)?,
                subtitle: row.get(2)?,
                body: row.get(3)?,
                enabled: row.get::<_, i64>(4)? != 0,
                updated_at: row.get(5)?,
                updated_by: row.get(6)?,
            })
        })?
        .collect::<Result<Vec<_>, _>>()?;
    let mut pages = rows;
    pages.sort_by_key(|page| {
        PAGE_SLUGS
            .iter()
            .position(|slug| *slug == page.slug)
            .unwrap_or(usize::MAX)
    });
    Ok(pages)
}

/// Read every stored page, in vocabulary order.
pub async fn read_pages(
    database: &Database,
) -> Result<Vec<PublicSitePage>, PublicSiteContentError> {
    let pages = database
        .call(|connection| read_pages_on_connection(connection))
        .await?;
    Ok(pages)
}

/// Read one stored page, or `None` when the slug names no page.
pub async fn read_page(
    database: &Database,
    slug: &str,
) -> Result<Option<PublicSitePage>, PublicSiteContentError> {
    if !is_known_slug(slug) {
        return Ok(None);
    }
    let slug = slug.to_owned();
    let page = database
        .call(move |connection| {
            connection
                .query_row(
                    "SELECT slug, title, subtitle, body, enabled, updated_at, updated_by \
                     FROM public_site_pages WHERE slug = ?1",
                    [&slug],
                    |row| {
                        Ok(PublicSitePage {
                            slug: row.get(0)?,
                            title: row.get(1)?,
                            subtitle: row.get(2)?,
                            body: row.get(3)?,
                            enabled: row.get::<_, i64>(4)? != 0,
                            updated_at: row.get(5)?,
                            updated_by: row.get(6)?,
                        })
                    },
                )
                .optional()
        })
        .await?;
    Ok(page)
}

fn markdown_page_from_row(row: &rusqlite::Row<'_>) -> rusqlite::Result<MarkdownPage> {
    Ok(MarkdownPage {
        slug: row.get(0)?,
        title: row.get(1)?,
        summary: row.get(2)?,
        body: row.get(3)?,
        enabled: row.get::<_, i64>(4)? != 0,
        in_nav: row.get::<_, i64>(5)? != 0,
        nav_position: row.get(6)?,
        updated_at: row.get(7)?,
        updated_by: row.get(8)?,
    })
}

/// Read one operator Markdown page, or None when the slug names no page.
pub async fn read_markdown_page(
    database: &Database,
    slug: &str,
) -> Result<Option<MarkdownPage>, PublicSiteContentError> {
    let slug = slug.to_owned();
    let page = database
        .call(move |connection| {
            connection
                .query_row(
                    "SELECT slug, title, summary, body, enabled, in_nav, nav_position, \
                     updated_at, updated_by FROM public_site_markdown_pages WHERE slug = ?1",
                    [&slug],
                    markdown_page_from_row,
                )
                .optional()
        })
        .await?;
    Ok(page)
}

/// Read every operator Markdown page's row, without its body.
///
/// The read is bounded so a large set cannot make the public surface render
/// an unbounded list of links, and it omits the body so the navigation, the
/// footer, and the sitemap never carry a page's whole prose. The rows come
/// back in navigation order, which is the order the three of them render in.
/// The owner keeps its own statement, so a composed read gets the same rows
/// inside the acquisition it already holds.
pub(crate) fn read_markdown_page_summaries_on_connection(
    connection: &rusqlite::Connection,
) -> rusqlite::Result<Vec<MarkdownPageSummary>> {
    let limit = MARKDOWN_PAGE_LIMIT as i64;
    let mut statement = connection.prepare(
        "SELECT slug, title, summary, enabled, in_nav, nav_position \
                 FROM public_site_markdown_pages ORDER BY nav_position, slug LIMIT ?1",
    )?;
    statement
        .query_map([limit], |row| {
            Ok(MarkdownPageSummary {
                slug: row.get(0)?,
                title: row.get(1)?,
                summary: row.get(2)?,
                enabled: row.get::<_, i64>(3)? != 0,
                in_nav: row.get::<_, i64>(4)? != 0,
                nav_position: row.get(5)?,
            })
        })?
        .collect::<Result<Vec<_>, _>>()
}

/// Read every operator Markdown page's row, without its body.
pub async fn read_markdown_page_summaries(
    database: &Database,
) -> Result<Vec<MarkdownPageSummary>, PublicSiteContentError> {
    let pages = database
        .call(|connection| read_markdown_page_summaries_on_connection(connection))
        .await?;
    Ok(pages)
}

/// Write the instance state and audit the change.
pub async fn write_state(
    database: &Database,
    actor_id: &str,
    update: &StateUpdate,
) -> Result<(), PublicSiteContentError> {
    validate_state(update)?;
    let actor_id = actor_id.to_owned();
    let update = update.clone();
    database
        .with_transaction(move |connection| {
            connection.execute(
                "UPDATE public_site_state SET stats_enabled = ?1, currency_label = ?2, \
                 brand_name = ?3, tagline = ?4, intro = ?5, pricing_copy = ?6, \
                 primary_color = ?7, accent_color = ?8, terms_url = ?9, privacy_url = ?10, \
                 theme = ?11, page_color = ?12, surface_color = ?13, \
                 surface_alt_color = ?14, text_color = ?15, muted_color = ?16, \
                 border_color = ?17, support_contact = ?18, updated_at = CURRENT_TIMESTAMP, \
                 updated_by = ?19 WHERE singleton = 1",
                rusqlite::params![
                    i64::from(update.stats_enabled),
                    update.currency_label,
                    update.brand_name,
                    update.tagline,
                    update.intro,
                    update.pricing_copy,
                    update.primary_color,
                    update.accent_color,
                    update.terms_url,
                    update.privacy_url,
                    update.theme,
                    update.page_color,
                    update.surface_color,
                    update.surface_alt_color,
                    update.text_color,
                    update.muted_color,
                    update.border_color,
                    update.support_contact,
                    actor_id,
                ],
            )?;
            connection.execute(
                "INSERT INTO user_admin_audit(actor_id, action, target_kind, target_id) \
                 VALUES (?1, 'public_site_state_update', 'instance', 'singleton')",
                [&actor_id],
            )?;
            Ok(())
        })
        .await?;
    Ok(())
}

/// Write one page and audit the change.
pub async fn write_page(
    database: &Database,
    actor_id: &str,
    update: &PageUpdate,
) -> Result<(), PublicSiteContentError> {
    validate_page(update)?;
    let actor_id = actor_id.to_owned();
    let update = update.clone();
    database
        .with_transaction(move |connection| {
            let changed = connection.execute(
                "UPDATE public_site_pages SET title = ?2, subtitle = ?3, body = ?4, \
                 enabled = ?5, updated_at = CURRENT_TIMESTAMP, updated_by = ?6 \
                 WHERE slug = ?1",
                rusqlite::params![
                    update.slug,
                    update.title,
                    update.subtitle,
                    update.body,
                    i64::from(update.enabled),
                    actor_id,
                ],
            )?;
            if changed != 1 {
                // The vocabulary is fixed and the migration seeds every slug, so
                // a missing row is a broken store rather than an unknown page.
                return Err(rusqlite::Error::QueryReturnedNoRows);
            }
            connection.execute(
                "INSERT INTO user_admin_audit(actor_id, action, target_kind, target_id) \
                 VALUES (?1, 'public_site_page_update', 'public_site_page', ?2)",
                rusqlite::params![actor_id, update.slug],
            )?;
            Ok(())
        })
        .await?;
    Ok(())
}

/// Upsert one operator Markdown page and audit the change.
pub async fn write_markdown_page(
    database: &Database,
    actor_id: &str,
    update: &MarkdownPageUpdate,
) -> Result<(), PublicSiteContentError> {
    validate_markdown_page(update)?;
    let actor_id = actor_id.to_owned();
    let update = update.clone();
    database
        .with_transaction(move |connection| {
            connection.execute(
                "INSERT INTO public_site_markdown_pages \
                 (slug, title, summary, body, enabled, in_nav, nav_position, updated_at, updated_by) \
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, CURRENT_TIMESTAMP, ?8) \
                 ON CONFLICT(slug) DO UPDATE SET title = excluded.title, \
                 summary = excluded.summary, body = excluded.body, enabled = excluded.enabled, \
                 in_nav = excluded.in_nav, nav_position = excluded.nav_position, \
                 updated_at = CURRENT_TIMESTAMP, updated_by = excluded.updated_by",
                rusqlite::params![
                    update.slug,
                    update.title,
                    update.summary,
                    update.body,
                    i64::from(update.enabled),
                    i64::from(update.in_nav),
                    update.nav_position,
                    actor_id,
                ],
            )?;
            connection.execute(
                "INSERT INTO user_admin_audit(actor_id, action, target_kind, target_id) \
                 VALUES (?1, 'public_site_markdown_page_update', 'public_site_markdown_page', ?2)",
                rusqlite::params![actor_id, update.slug],
            )?;
            Ok(())
        })
        .await?;
    Ok(())
}

/// Delete one operator Markdown page and audit it only when a row was removed.
pub async fn delete_markdown_page(
    database: &Database,
    actor_id: &str,
    slug: &str,
) -> Result<bool, PublicSiteContentError> {
    let actor_id = actor_id.to_owned();
    let slug = slug.to_owned();
    let deleted = database
        .with_transaction(move |connection| {
            let changed = connection.execute(
                "DELETE FROM public_site_markdown_pages WHERE slug = ?1",
                [slug.as_str()],
            )?;
            if changed > 0 {
                connection.execute(
                    "INSERT INTO user_admin_audit(actor_id, action, target_kind, target_id) \
                     VALUES (?1, 'public_site_markdown_page_delete', 'public_site_markdown_page', ?2)",
                    rusqlite::params![actor_id, slug],
                )?;
            }
            Ok(changed > 0)
        })
        .await?;
    Ok(deleted)
}

/// Publish or unpublish one plan, and audit the change.
///
/// Returns whether a plan row changed. A plan that does not exist is refused
/// rather than silently ignored.
pub async fn set_plan_listed(
    database: &Database,
    actor_id: &str,
    plan_id: &str,
    listed: bool,
) -> Result<bool, PublicSiteContentError> {
    let actor_id = actor_id.to_owned();
    let plan_id = plan_id.to_owned();
    let plan_key = plan_id.clone();
    let changed = database
        .with_transaction(move |connection| {
            let changed = connection.execute(
                "UPDATE commercial_plans SET listed_publicly = ?2, updated_by = ?3, \
                 updated_at = CURRENT_TIMESTAMP WHERE id = ?1",
                rusqlite::params![plan_key.as_str(), i64::from(listed), actor_id.as_str()],
            )?;
            if changed == 1 {
                connection.execute(
                    "INSERT INTO user_admin_audit(actor_id, action, target_kind, target_id) \
                     VALUES (?1, 'plan_public_listing', 'commercial_plan', ?2)",
                    rusqlite::params![actor_id.as_str(), plan_key.as_str()],
                )?;
            }
            Ok(changed)
        })
        .await?;
    if changed == 0 {
        return Err(PublicSiteContentError::UnknownPlan(plan_id));
    }
    Ok(true)
}

/// Every plan the operator chose to publish, ordered by id.
///
/// One query returns a listed plan joined with each of its caps, so a plan
/// with no caps still appears exactly once. The join selects only the offer
/// columns: no profile reference and no enforcement mode reach this struct.
pub async fn listed_plans(database: &Database) -> Result<Vec<PublicPlan>, PublicSiteContentError> {
    let plans = database
        .call(|connection| {
            let mut statement = connection.prepare(
                "SELECT p.id, p.name, p.description, p.price_microdollars, p.interval, \
                        l.model_id, l.window, l.max_requests, l.max_tokens, \
                        l.max_microdollars, l.max_concurrent \
                 FROM commercial_plans AS p \
                 LEFT JOIN commercial_plan_limits AS l ON l.plan_id = p.id \
                 WHERE p.listed_publicly = 1 \
                 ORDER BY p.id, ifnull(l.model_id, ''), l.window",
            )?;
            let rows = statement
                .query_map([], |row| {
                    Ok((
                        row.get::<_, String>(0)?,
                        row.get::<_, String>(1)?,
                        row.get::<_, String>(2)?,
                        row.get::<_, i64>(3)?,
                        row.get::<_, String>(4)?,
                        row.get::<_, Option<String>>(5)?,
                        row.get::<_, Option<String>>(6)?,
                        row.get::<_, Option<i64>>(7)?,
                        row.get::<_, Option<i64>>(8)?,
                        row.get::<_, Option<i64>>(9)?,
                        row.get::<_, Option<i64>>(10)?,
                    ))
                })?
                .collect::<Result<Vec<_>, _>>()?;
            let mut plans: Vec<PublicPlan> = Vec::new();
            for (
                id,
                name,
                description,
                price,
                interval,
                model_id,
                window,
                requests,
                tokens,
                microdollars,
                concurrent,
            ) in rows
            {
                let index = match plans.iter().position(|plan| plan.id == id) {
                    Some(index) => index,
                    None => {
                        plans.push(PublicPlan {
                            id: id.clone(),
                            name,
                            description,
                            price_microdollars: price,
                            interval,
                            limits: Vec::new(),
                        });
                        plans.len() - 1
                    }
                };
                if let Some(window) = window {
                    plans[index].limits.push(PublicPlanLimit {
                        model_id,
                        window,
                        max_requests: requests,
                        max_tokens: tokens,
                        max_microdollars: microdollars,
                        max_concurrent: concurrent,
                    });
                }
            }
            Ok(plans)
        })
        .await?;
    Ok(plans)
}

/// One active-revision row before per-model aggregation.
#[derive(Debug)]
struct PublicRateRow {
    model_id: String,
    input_price: i64,
    output_price: i64,
    cache_read_price: i64,
    cache_write_price: i64,
    free: bool,
}

/// The metered rates of the active tariff revision, one row per model.
///
/// The active revision is the highest one stored. Rows are aggregated by model
/// alone so provider identity never enters the projection: when a model is
/// served by several providers at different component rates, each component is
/// the highest of them and the row is marked an upper bound. A model is free
/// only when every provider path for it is free.
/// The owner keeps its own statement, so a composed read gets the same rows
/// inside the acquisition it already holds.
pub(crate) fn read_public_rates_on_connection(
    connection: &rusqlite::Connection,
) -> rusqlite::Result<Vec<PublicRate>> {
    let revision: Option<i64> = connection.query_row(
        "SELECT MAX(revision) FROM billing_tariff_revisions",
        [],
        |row| row.get(0),
    )?;
    let Some(revision) = revision else {
        return Ok(Vec::new());
    };
    let mut statement = connection.prepare(
        "SELECT model_id, input_price, output_price, cache_read_price, \
                        cache_write_price, free \
                 FROM billing_tariff_revisions WHERE revision = ?1 \
                 ORDER BY model_id LIMIT 5000",
    )?;
    let rows = statement
        .query_map([revision], |row| {
            Ok(PublicRateRow {
                model_id: row.get(0)?,
                input_price: row.get(1)?,
                output_price: row.get(2)?,
                cache_read_price: row.get(3)?,
                cache_write_price: row.get(4)?,
                free: row.get::<_, i64>(5)? != 0,
            })
        })?
        .collect::<Result<Vec<_>, _>>()?;

    let mut rates: Vec<PublicRate> = Vec::new();
    for row in rows {
        match rates.iter_mut().find(|rate| rate.model_id == row.model_id) {
            Some(rate) => {
                let differs = rate.input_price != row.input_price
                    || rate.output_price != row.output_price
                    || rate.cache_read_price != row.cache_read_price
                    || rate.cache_write_price != row.cache_write_price;
                rate.upper_bound |= differs;
                rate.input_price = rate.input_price.max(row.input_price);
                rate.output_price = rate.output_price.max(row.output_price);
                rate.cache_read_price = rate.cache_read_price.max(row.cache_read_price);
                rate.cache_write_price = rate.cache_write_price.max(row.cache_write_price);
                rate.free &= row.free;
            }
            None => rates.push(PublicRate {
                model_id: row.model_id,
                input_price: row.input_price,
                output_price: row.output_price,
                cache_read_price: row.cache_read_price,
                cache_write_price: row.cache_write_price,
                free: row.free,
                upper_bound: false,
            }),
        }
    }
    Ok(rates)
}

/// The metered rates of the active tariff revision, one row per model.
pub async fn public_rates(database: &Database) -> Result<Vec<PublicRate>, PublicSiteContentError> {
    let rates = database
        .call(|connection| read_public_rates_on_connection(connection))
        .await?;
    Ok(rates)
}

/// Whether every plan is publicly listed, keyed by plan id.
///
/// The console needs the current state of every plan, not only the published
/// ones, so that the listing control can show what is listed and what is not.
/// A plan with no entry here is not listed.
pub async fn plan_listing_flags(
    database: &Database,
) -> Result<std::collections::BTreeMap<String, bool>, PublicSiteContentError> {
    let flags = database
        .call(|connection| {
            let mut statement = connection
                .prepare("SELECT id, listed_publicly FROM commercial_plans ORDER BY id")?;
            let rows = statement.query_map([], |row| {
                Ok((row.get::<_, String>(0)?, row.get::<_, i64>(1)? != 0))
            })?;
            let mut flags = std::collections::BTreeMap::new();
            for row in rows {
                let (id, listed) = row?;
                flags.insert(id, listed);
            }
            Ok(flags)
        })
        .await?;
    Ok(flags)
}

/// The stored value when the operator wrote one, and the baseline otherwise.
fn pick(stored: &str, baseline: &str) -> String {
    let stored = stored.trim();
    if stored.is_empty() {
        baseline.to_owned()
    } else {
        stored.to_owned()
    }
}

/// Whether a contact is an email address or absolute HTTP(S) URL.
fn is_valid_support_contact(value: &str) -> bool {
    if value
        .chars()
        .any(|character| character.is_whitespace() || character.is_control())
    {
        return false;
    }
    if is_absolute_http_url(value) {
        return true;
    }
    let Some((local, domain)) = value.split_once('@') else {
        return false;
    };
    !local.is_empty() && !domain.is_empty() && domain.contains('.') && !domain.contains('@')
}

#[derive(Clone, Copy)]
enum BoundUnit {
    Characters,
    Bytes,
}

/// Refuse a field above its bound.
fn bound(
    field: &'static str,
    value: &str,
    max: usize,
    unit: BoundUnit,
) -> Result<(), PublicSiteContentError> {
    let length = match unit {
        BoundUnit::Characters => value.chars().count(),
        BoundUnit::Bytes => value.len(),
    };
    if length > max {
        return Err(PublicSiteContentError::TooLong { field, max });
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn empty_update() -> StateUpdate {
        StateUpdate {
            stats_enabled: false,
            currency_label: None,
            brand_name: None,
            tagline: None,
            intro: None,
            pricing_copy: None,
            primary_color: None,
            accent_color: None,
            terms_url: None,
            privacy_url: None,
            support_contact: None,
            theme: None,
            page_color: None,
            surface_color: None,
            surface_alt_color: None,
            text_color: None,
            muted_color: None,
            border_color: None,
        }
    }

    fn page_update(slug: &str) -> PageUpdate {
        PageUpdate {
            slug: slug.to_owned(),
            title: String::new(),
            subtitle: String::new(),
            body: String::new(),
            enabled: true,
        }
    }

    #[test]
    fn every_fixed_slug_has_an_embedded_default() {
        for slug in PAGE_SLUGS {
            let default = default_page(slug).expect("every fixed slug has a default");
            assert!(!default.title.is_empty(), "{slug} has no default title");
        }
        assert!(default_page("not-a-page").is_none());
    }

    #[test]
    fn an_unknown_slug_is_refused_before_any_write() {
        let error = validate_page(&page_update("blog")).expect_err("an unknown page is refused");
        assert!(matches!(error, PublicSiteContentError::UnknownPage(_)));
        assert!(read_page_is_refused_for_unknown_slug());
    }

    /// The read path answers `None` for a slug outside the vocabulary without
    /// touching the database, so a hostile slug cannot reach SQL.
    fn read_page_is_refused_for_unknown_slug() -> bool {
        !is_known_slug("blog")
    }

    #[test]
    fn a_page_field_above_its_bound_is_refused() {
        let mut update = page_update("about");
        update.title = "x".repeat(MAX_PAGE_TITLE_CHARS + 1);
        let error = validate_page(&update).expect_err("an over-long title is refused");
        assert!(matches!(
            error,
            PublicSiteContentError::TooLong { field: "title", .. }
        ));

        let mut update = page_update("about");
        update.body = "x".repeat(MAX_PAGE_BODY_CHARS + 1);
        assert!(validate_page(&update).is_err());
    }

    #[test]
    fn a_state_override_above_its_bound_is_refused() {
        let mut update = empty_update();
        update.brand_name = Some("x".repeat(PUBLIC_SITE_BRAND_NAME_MAX + 1));
        assert!(matches!(
            validate_state(&update).expect_err("an over-long brand name is refused"),
            PublicSiteContentError::TooLong {
                field: "brand_name",
                ..
            }
        ));

        let mut update = empty_update();
        update.currency_label = Some("x".repeat(MAX_CURRENCY_LABEL_CHARS + 1));
        assert!(validate_state(&update).is_err());
    }

    #[test]
    fn an_unknown_theme_name_is_refused_and_a_bundled_one_is_accepted() {
        let mut update = empty_update();
        update.theme = Some("not-a-bundled-theme".to_owned());
        let error = validate_state(&update).expect_err("an unknown theme is refused");
        assert!(matches!(
            error,
            PublicSiteContentError::UnknownTheme(ref name) if name == "not-a-bundled-theme"
        ));

        let mut update = empty_update();
        update.theme = Some("Nord".to_owned());
        assert!(validate_state(&update).is_ok());

        // An empty theme is the instruction to inherit, not a bad name.
        let mut update = empty_update();
        update.theme = Some(String::new());
        assert!(validate_state(&update).is_ok());
    }

    #[test]
    fn a_malformed_appearance_colour_is_refused() {
        for field in [
            "page_color",
            "surface_color",
            "surface_alt_color",
            "text_color",
            "muted_color",
            "border_color",
        ] {
            let mut update = empty_update();
            match field {
                "page_color" => update.page_color = Some("blue".to_owned()),
                "surface_color" => update.surface_color = Some("#12345".to_owned()),
                "surface_alt_color" => update.surface_alt_color = Some("rgb(0,0,0)".to_owned()),
                "text_color" => update.text_color = Some("#GGGGGG".to_owned()),
                "muted_color" => update.muted_color = Some("red".to_owned()),
                _ => update.border_color = Some("#fff".to_owned()),
            }
            let error = validate_state(&update).expect_err("a malformed colour is refused");
            assert!(
                matches!(error, PublicSiteContentError::InvalidColor { .. }),
                "{field} must be refused as a colour"
            );
        }
    }

    /// A state row an operator never edited: every optional column is absent.
    fn plain_state() -> PublicSiteState {
        PublicSiteState {
            revision: 1,
            stats_enabled: false,
            currency_label: None,
            brand_name: None,
            tagline: None,
            intro: None,
            pricing_copy: None,
            primary_color: None,
            accent_color: None,
            terms_url: None,
            privacy_url: None,
            support_contact: None,
            theme: None,
            page_color: None,
            surface_color: None,
            surface_alt_color: None,
            text_color: None,
            muted_color: None,
            border_color: None,
            updated_at: String::new(),
            updated_by: None,
        }
    }

    #[test]
    fn an_absent_appearance_override_inherits_and_a_set_one_is_carried() {
        let branding = crate::public_site::default_for(&crate::config::Config::default());
        let state = plain_state();
        let effective = effective_branding(&branding, &state);
        let inherited = appearance_overrides(Some(&state), &effective);
        assert!(
            inherited.page.is_empty()
                && inherited.surface.is_empty()
                && inherited.surface_alt.is_empty()
                && inherited.text.is_empty()
                && inherited.muted.is_empty()
                && inherited.border.is_empty()
                && inherited.primary.is_empty()
                && inherited.accent.is_empty(),
            "an absent override must stay empty so the theme supplies it"
        );

        let mut chosen = state.clone();
        chosen.page_color = Some("#101820".to_owned());
        chosen.text_color = Some("#f2f2f2".to_owned());
        let effective = effective_branding(&branding, &chosen);
        let overrides = appearance_overrides(Some(&chosen), &effective);
        assert_eq!(overrides.page, "#101820");
        assert_eq!(overrides.text, "#f2f2f2");
    }

    #[test]
    fn a_configured_brand_colour_seeds_the_palette_and_an_absent_one_does_not() {
        // The two branding colours are the only palette roles whose baseline
        // is a configuration leaf rather than the theme. An instance that
        // never set one must stay empty here, because that empty value is
        // what lets the code-owned default render: if a leaf carried a
        // default colour, the designed accent would be inert on every
        // instance and the public face would be brand-seeded after all.
        let mut config = crate::config::Config::default();
        let unset = crate::public_site::default_for(&config);
        let overrides = appearance_overrides(None, &effective_branding(&unset, &plain_state()));
        assert!(
            overrides.accent.is_empty() && overrides.primary.is_empty(),
            "an unconfigured instance must inherit the theme's accent and filled action"
        );
        let inherited =
            crate::theme::public_palette(crate::theme::PUBLIC_DEFAULT_PALETTE, &overrides);
        assert_eq!(
            inherited.accent,
            crate::theme::default_public_palette().accent,
            "an unconfigured instance renders the designed accent"
        );

        config.public_site.accent_color = "#2f7d5c".to_owned();
        config.public_site.primary_color = "#16202c".to_owned();
        let configured = crate::public_site::default_for(&config);
        let overrides =
            appearance_overrides(None, &effective_branding(&configured, &plain_state()));
        assert_eq!(
            overrides.accent, "#2f7d5c",
            "the configured accent is the seed"
        );
        assert_eq!(
            overrides.primary, "#16202c",
            "the configured filled action is the seed"
        );
        let seeded = crate::theme::public_palette(crate::theme::PUBLIC_DEFAULT_PALETTE, &overrides);
        assert_ne!(
            seeded.accent,
            crate::theme::default_public_palette().accent,
            "a configured brand colour wins over the designed accent"
        );
    }

    #[test]
    fn a_malformed_color_and_url_are_refused_and_a_valid_pair_is_accepted() {
        let mut update = empty_update();
        update.primary_color = Some("red".to_owned());
        assert!(matches!(
            validate_state(&update).expect_err("a named color is refused"),
            PublicSiteContentError::InvalidColor {
                field: "primary_color"
            }
        ));

        let mut update = empty_update();
        update.terms_url = Some("javascript:alert(1)".to_owned());
        assert!(matches!(
            validate_state(&update).expect_err("a script URL is refused"),
            PublicSiteContentError::InvalidUrl { field: "terms_url" }
        ));

        let mut update = empty_update();
        update.primary_color = Some("#16202c".to_owned());
        update.terms_url = Some("https://example.com/terms".to_owned());
        assert!(validate_state(&update).is_ok());
    }

    #[test]
    fn an_absent_support_contact_is_allowed() {
        assert!(validate_state(&empty_update()).is_ok());
    }

    #[test]
    fn an_email_support_contact_is_allowed() {
        let mut update = empty_update();
        update.support_contact = Some("help@example.com".to_owned());
        assert!(validate_state(&update).is_ok());
    }

    #[test]
    fn absolute_http_and_https_support_contacts_are_allowed() {
        for value in ["http://example.com/support", "https://example.com/support"] {
            let mut update = empty_update();
            update.support_contact = Some(value.to_owned());
            assert!(
                validate_state(&update).is_ok(),
                "{value} should be accepted"
            );
        }
    }

    #[test]
    fn an_invalid_support_contact_is_refused() {
        let mut update = empty_update();
        update.support_contact = Some("support@localhost".to_owned());
        assert!(matches!(
            validate_state(&update).expect_err("a malformed contact is refused"),
            PublicSiteContentError::InvalidSupportContact
        ));
    }

    #[test]
    fn an_overlong_support_contact_is_refused_by_byte_bound() {
        let suffix = "@example.com";
        let ascii = format!(
            "{}{suffix}",
            "a".repeat(MAX_SUPPORT_CONTACT_BYTES + 1 - suffix.len())
        );
        let utf8 = format!("{}@x.y", "é".repeat(MAX_SUPPORT_CONTACT_BYTES / 2));
        for value in [ascii, utf8] {
            let mut update = empty_update();
            update.support_contact = Some(value);
            assert!(matches!(
                validate_state(&update).expect_err("an overlong contact is refused"),
                PublicSiteContentError::TooLong {
                    field: "support_contact",
                    max: MAX_SUPPORT_CONTACT_BYTES,
                }
            ));
        }
    }

    #[test]
    fn a_whitespace_bearing_support_contact_is_refused() {
        for value in ["support team@example.com", "support@example.com\n"] {
            let mut update = empty_update();
            update.support_contact = Some(value.to_owned());
            assert!(matches!(
                validate_state(&update).expect_err("whitespace in a contact is refused"),
                PublicSiteContentError::InvalidSupportContact
            ));
        }
    }

    #[test]
    fn an_empty_override_clears_rather_than_stores_an_empty_string() {
        let branding = crate::public_site::default_for(&crate::config::Config::default());
        let state = PublicSiteState {
            revision: 1,
            stats_enabled: false,
            currency_label: None,
            brand_name: Some("   ".to_owned()),
            tagline: Some("Stored tagline".to_owned()),
            intro: None,
            pricing_copy: None,
            primary_color: None,
            accent_color: None,
            terms_url: None,
            privacy_url: None,
            support_contact: None,
            theme: None,
            page_color: None,
            surface_color: None,
            surface_alt_color: None,
            text_color: None,
            muted_color: None,
            border_color: None,
            updated_at: String::new(),
            updated_by: None,
        };
        let effective = effective_branding(&branding, &state);
        assert_eq!(effective.brand_name, branding.brand_name);
        assert_eq!(effective.tagline, "Stored tagline");
    }

    #[test]
    fn a_blank_stored_page_field_falls_back_to_the_embedded_default() {
        let page = PublicSitePage {
            slug: "about".to_owned(),
            title: "Our service".to_owned(),
            subtitle: String::new(),
            body: String::new(),
            enabled: true,
            updated_at: String::new(),
            updated_by: None,
        };
        let effective = effective_page(&page);
        let default = default_page("about").expect("about has a default");
        assert_eq!(effective.title, "Our service");
        assert_eq!(effective.subtitle, default.subtitle);
        assert_eq!(effective.body, default.body);
    }

    #[test]
    fn a_body_splits_into_paragraphs_on_blank_lines_and_keeps_wrapped_lines_together() {
        let paragraphs = body_paragraphs(
            "first line
still first

second


third",
        );
        assert_eq!(
            paragraphs,
            vec!["first line still first", "second", "third"]
        );
        assert!(
            body_paragraphs(
                "\x20\x20\x20\n\n  "
            )
            .is_empty()
        );
    }
}
