//! The member surface: the signed-in member's own pages.
//!
//! A member of an operator-public instance is not an operator. The console is
//! the operator's tool — dense, monospaced, and shaped for an operator's
//! questions — so a member's own pages belong to the public product instead:
//! the operator's brand, the projected public palette, the public navigation,
//! the public design language, and a route back to the public site.
//!
//! Two gates hold this. The deployment profile decides whether a public
//! surface exists at all: a `local` instance mounts none, so its member
//! pages keep the console shell unchanged. The principal's role decides
//! whether a page is the member's: an administrator opening a member page
//! keeps the console, because the console is the operator's tool and the
//! operator must not lose it.
//!
//! The surface is server-rendered and script-free, so it may be served under
//! the public content security policy. Every form carries the session's CSRF
//! token, and no page states a fact the member does not own.

use super::{
    AppState,
    auth::public_session_html_response,
    dashboard::{format_microdollar_usd, html_escape, html_response},
    public_site::{
        FALLBACK_FAVICON_DIGEST, PublishedMemberModel, SiteContent, brand_sprite,
        public_navigation_row, render_footer, site_content,
    },
};
use crate::server::public_site::group_digits;
use crate::{
    identity::CredentialSummary,
    instance_budget::InstanceBudgetRule,
    operations::integrations::{self, IntegrationModel, Target},
    public_site::SITE_CSS,
    theme::{PublicPaletteOverrides, public_palette, public_palette_css},
    user_budget::{
        BudgetWindow, USAGE_ROW_CAP, UserBudgetAllowance, UserBudgetRule, UserBudgetUsage,
    },
};
use axum::{
    extract::{Extension, Path, Query, State},
    http::{HeaderMap, StatusCode},
    response::Response,
};
use serde_json::json;

/// The member's own destinations, in the order a member reads them.
///
/// The overview comes first because a sign-in lands there, and the password
/// page comes last because it is the least frequent. The paths are the
/// member routes the router already mounts; this list names them for the
/// member's navigation and nothing else.
pub(in crate::server) const MEMBER_DESTINATIONS: [(&str, &str, &str); 8] = [
    ("overview", "/account/landing", "Overview"),
    ("account", "/my-account", "Account"),
    ("models", "/my-account/models", "My models"),
    ("clients", "/my-account/clients", "Clients"),
    ("requests", "/my-account/requests", "Requests"),
    ("usage", "/usage", "Usage"),
    ("support", "/my-account/support", "Support"),
    ("password", "/account", "Password"),
];

/// Whether a principal's member page belongs to the public product.
///
/// The deployment profile decides whether a public surface exists at all: a
/// `local` instance mounts none, so its member pages keep the console shell
/// unchanged. The principal's role decides whose page this is: an
/// administrator keeps the console, because the console is the operator's
/// tool and the operator must not lose it.
pub(in crate::server) fn public_member_page(state: &AppState, role: &str) -> bool {
    state.server.deployment_profile.is_operator_public() && role != "admin"
}

/// What a signed-in member's page is, for the member shell.
pub(in crate::server) struct MemberPage<'a> {
    /// The page's own title.
    pub title: &'a str,
    /// One sentence about the page.
    pub description: &'a str,
    /// The page's rendered body.
    pub body: String,
    /// The member destination the page names.
    pub active: &'a str,
    /// The session's request token, for the sign-out action.
    pub csrf: &'a str,
    /// The signed-in member's name.
    pub username: &'a str,
}

/// The member's own page, rendered in the public product's design language.
///
/// The member surface is part of the public product, so it carries the public
/// stylesheet, the projected palette, the operator's brand, and the public
/// navigation, and it offers a route back to the public site. It is
/// server-rendered and script-free, so it may be served under the public
/// content security policy.
pub(in crate::server) async fn member_document(state: &AppState, page: &MemberPage<'_>) -> String {
    match site_content(state).await {
        Some(site) => render_member_shell(page, &site),
        // The generation's branding is unreadable. The page still renders in
        // the public design language, because the stylesheet and the
        // code-owned default palette are not the generation's to give.
        None => fallback_shell(
            state,
            page.title,
            &page.body,
            &render_member_actions(page),
            &render_member_navigation(page.active),
        ),
    }
}

/// The sign-in page, rendered in the public product's design language.
///
/// A visitor arrives at the sign-in page from the public site, so the page
/// carries the brand and the navigation they arrived from. The intake paths
/// the instance offers are named in the shell rather than in the body,
/// because only the instance knows which of them it serves.
pub(in crate::server) async fn sign_in_document(
    state: &AppState,
    title: &str,
    body: &str,
) -> String {
    let actions = signin_actions(
        state.server.registration_enabled(),
        state.server.invitations_enabled(),
    );
    match site_content(state).await {
        Some(site) => render_signin_shell(title, body, &site, &actions),
        None => fallback_shell(
            state,
            title,
            body,
            &actions,
            r#"<nav class="site-nav site-back" aria-label="Site navigation"><a href="/site">Back to site</a></nav>"#,
        ),
    }
}

/// The sign-in page's intake actions.
///
/// The page names the intake paths the instance actually serves. An instance
/// without self-service registration offers no registration link, because a
/// link to a page the instance does not serve is worse than no link.
fn signin_actions(registration: bool, invitations: bool) -> String {
    let mut links = String::new();
    if registration {
        links.push_str(r#"<a class="site-button alt" href="/site/register">Create an account</a>"#);
        links.push_str(r#"<a class="site-button" href="/site/recover">Reset your password</a>"#);
    }
    if invitations {
        links.push_str(r#"<a class="site-button" href="/site/invite">Use an invitation</a>"#);
    }
    if links.is_empty() {
        return String::new();
    }
    format!(r#"<div class="site-actions">{links}</div>"#)
}

/// The shell for a page that cannot read the generation's branding.
///
/// It carries the code-owned default palette, so the pages that render
/// without a branding snapshot are not the pages that keep the old colours.
fn fallback_shell(
    state: &AppState,
    title: &str,
    body: &str,
    actions: &str,
    navigation: &str,
) -> String {
    let palette = public_palette_css(&public_palette(
        &state.server.dashboard_theme,
        &PublicPaletteOverrides::default(),
    ));
    format!(
        "<!DOCTYPE html><html lang=\"en\"><head><meta charset=\"utf-8\"><meta name=\"viewport\" content=\"width=device-width, initial-scale=1\"><title>{title}</title><style>{css}{palette}</style></head><body><a class=\"site-skip\" href=\"#main\">Skip to content</a><div class=\"site-shell\"><header class=\"site-header\"><div class=\"site-identity\"><div class=\"site-brand-text\"><a class=\"site-brand\" href=\"/site\">EggPool</a></div></div>{actions}</header>{navigation}<main class=\"site-main\" id=\"main\">{body}</main><footer class=\"site-footer\"><div><span class=\"site-footer-brand\">EggPool</span></div></footer></div></body></html>",
        title = html_escape(title),
        css = SITE_CSS,
        palette = palette,
        actions = actions,
        navigation = navigation,
        body = body,
    )
}

/// The member's page, in the public shell.
///
/// The header carries the operator's brand and the member's own actions; the
/// navigation carries the public site and the member's destinations; the
/// footer is the public footer's, so a member reads the same instance the
/// visitor reads.
fn render_member_shell(page: &MemberPage<'_>, site: &SiteContent) -> String {
    let brand = html_escape(&site.branding.brand_name);
    let title = html_escape(page.title);
    let description = html_escape(page.description);
    let tagline_text = site.branding.tagline.clone();
    let tagline = if tagline_text.trim().is_empty() {
        String::new()
    } else {
        format!(
            r#"<p class="site-tagline">{}</p>"#,
            html_escape(&tagline_text)
        )
    };
    let logo = site
        .snapshot
        .logo
        .as_ref()
        .map(|asset| {
            format!(
                r#"<img class="site-logo" src="/site/static/logo/{}" alt="{}">"#,
                html_escape(&asset.digest),
                brand
            )
        })
        // An operator who supplies no logo still gets the brand mark, drawn
        // in pixels by the server rather than fetched as an image.
        .unwrap_or_else(brand_sprite);
    let favicon_digest = site
        .snapshot
        .favicon
        .as_ref()
        .map(|asset| asset.digest.clone())
        .unwrap_or_else(|| FALLBACK_FAVICON_DIGEST.to_owned());
    let favicon = format!(
        r#"<link rel="icon" href="/site/static/favicon/{}">"#,
        html_escape(&favicon_digest)
    );
    let actions = render_member_actions(page);
    let member_navigation = render_member_navigation(page.active);
    let public_navigation = public_navigation_row(site);
    let footer = render_footer(site, &brand, &tagline_text, false);
    let palette = public_palette_css(&site.palette);
    format!(
        r##"<!DOCTYPE html>
<html lang="en">
<head>
<meta charset="utf-8">
<meta name="viewport" content="width=device-width, initial-scale=1">
<title>{title}</title>
<meta name="description" content="{description}">
{favicon}
<style>
{css}
{palette}
</style>
</head>
<body>
<a class="site-skip" href="#main">Skip to content</a>
<div class="site-shell">
<header class="site-header">
<div class="site-identity">{logo}<div class="site-brand-text"><a class="site-brand" href="/site">{brand}</a>{tagline}</div></div>
{actions}
</header>
{public_navigation}
{member_navigation}
<main class="site-main" id="main">{body}</main>
{footer}
</div>
</body>
</html>
"##,
        body = page.body,
        css = SITE_CSS,
    )
}

// ---------------------------------------------------------------------------
// The member surface's bodies.
//
// Every body below speaks the public product's vocabulary: the page head, the
// flat sections, the metric strip, the scrollable tables, and the ordinary
// prose. The console's own vocabulary stays in the console.
// ---------------------------------------------------------------------------

/// A page head: the page's title and one sentence about it.
fn page_head(title: &str, subtitle: &str) -> String {
    format!(
        r#"<div class="site-page-head"><h1>{}</h1><p class="site-subtitle">{}</p></div>"#,
        html_escape(title),
        html_escape(subtitle)
    )
}

/// One flat section: a title, one sentence, and the section's content.
pub(in crate::server) fn section(title: &str, note: &str, body: &str) -> String {
    format!(
        r#"<section class="site-section"><div class="site-section-head"><h2>{title}</h2><p>{note}</p></div>{body}</section>"#,
        title = html_escape(title),
        note = html_escape(note),
        body = body,
    )
}

/// One scrollable table.
///
/// The wrapper scrolls, so a phone scrolls the table instead of crushing a
/// column, and the region is focusable so a keyboard can reach it too.
pub(in crate::server) fn table(label: &str, columns: &[&str], rows: &str) -> String {
    table_with_class(label, columns, rows, "")
}

/// One scrollable table, with an extra class on its wrapper.
///
/// The class is the table's own scope: it lets one table carry its own
/// reading rule without changing any other table on the surface.
fn table_with_class(label: &str, columns: &[&str], rows: &str, class: &str) -> String {
    let head = columns
        .iter()
        .map(|column| format!("<th>{}</th>", html_escape(column)))
        .collect::<String>();
    let class = if class.is_empty() {
        String::new()
    } else {
        format!(" {class}")
    };
    format!(
        r#"<div class="site-table-wrap{class}" tabindex="0" role="region" aria-label="{label}"><table><thead><tr>{head}</tr></thead><tbody>{rows}</tbody></table></div>"#,
        class = class,
        label = html_escape(label),
        head = head,
        rows = rows,
    )
}

/// A scrollable table, or the empty state when the member has no rows.
fn table_or_empty(label: &str, columns: &[&str], rows: &str, empty: &str) -> String {
    table_or_empty_with_class(label, columns, rows, empty, "")
}

/// A scrollable table with its own scope, or the empty state.
fn table_or_empty_with_class(
    label: &str,
    columns: &[&str],
    rows: &str,
    empty: &str,
    class: &str,
) -> String {
    if rows.is_empty() {
        return format!(r#"<p role="status">{}</p>"#, html_escape(empty));
    }
    table_with_class(label, columns, rows, class)
}

/// A count, or the dash that means the member has no such bound.
fn optional_count(value: Option<i64>) -> String {
    value.map_or_else(|| "\u{2014}".to_owned(), group_digits)
}

fn grouped_count(value: usize) -> String {
    group_digits(i64::try_from(value).expect("bounded member count fits in i64"))
}

/// A money bound, or the dash that means the member has no such bound.
fn optional_money(value: Option<i64>) -> String {
    value.map_or_else(|| "\u{2014}".to_owned(), format_microdollar_usd)
}

/// The sign-in page's body.
pub(in crate::server) fn sign_in_body(message: Option<&str>) -> String {
    let message = message.map_or(String::new(), |message| {
        format!(
            r#"<p class="status" role="alert">{}</p>"#,
            html_escape(message)
        )
    });
    format!(
        r#"{head}{message}<form class="site-form" method="post" action="/login">
<label>Username <input name="username" autocomplete="username" required></label>
<label>Password <input type="password" name="password" autocomplete="current-password" required></label>
<button type="submit">Sign in</button>
</form>"#,
        head = page_head(
            "Sign in",
            "Sign in to your account to manage your client credentials, your models, and your usage.",
        ),
        message = message,
    )
}

/// The refusal shown when the connection is neither local nor fronted by a
/// trusted HTTPS proxy.
///
/// It names the requirement rather than the operator's own tooling, because
/// a member of a public instance has no port forward to fall back on, and it
/// never asks for a credential.
pub(in crate::server) fn transport_refusal_body() -> String {
    format!(
        r#"<div class="site-page-head"><h1>Secure sign-in required</h1></div><p class="status" role="alert">{}</p><p>This connection is not local and is not protected by a trusted HTTPS proxy. No username or password was requested.</p><p>Open the HTTPS address your operator gave you, or reach the instance through an operator-managed reverse proxy or VPN.</p>"#,
        html_escape("Browser sign-in requires HTTPS or loopback.")
    )
}

/// The refusal a non-administrator receives for an administrative path.
///
/// It keeps the message and points at the member surface the principal does
/// have instead of leaving a bare text body.
pub(in crate::server) fn admin_refusal_body() -> String {
    format!(
        r#"<div class="site-page-head"><h1>Administrator access required</h1></div><p class="status" role="alert">{}</p><p>Your account does not have access to the administrator console.</p><p><a href="/account/landing">Continue to your account</a></p>"#,
        html_escape("Administrator access required.")
    )
}

/// The member's password page.
pub(in crate::server) fn password_body(csrf: &str, forced: bool) -> String {
    let notice = if forced {
        r#"<p class="status" role="alert">Change your password to continue.</p>"#
    } else {
        ""
    };
    format!(
        r#"{head}{notice}{section}"#,
        head = page_head(
            "Password",
            "Change the password you use to sign in to this instance.",
        ),
        notice = notice,
        section = section(
            "Change your password",
            "Changing your password signs you out. Sign in again with the new one.",
            &format!(
                r#"<form class="site-form" method="post" action="/account/password">
<div class="form-stack">
<div class="form-field"><label for="current-password">Current password</label><input id="current-password" type="password" name="current_password" autocomplete="current-password" required></div>
<div class="form-field"><label for="new-password">New password</label><input id="new-password" type="password" name="new_password" autocomplete="new-password" minlength="12" maxlength="1024" required aria-describedby="new-password-help"><p class="field-help" id="new-password-help">Use at least 12 characters.</p></div>
<input type="hidden" name="csrf" value="{csrf}">
<button type="submit">Change password</button>
</div>
</form>"#,
                csrf = html_escape(csrf)
            ),
        ),
    )
}

/// One authorized model on the member or console model list.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(in crate::server) struct ModelEntry {
    /// The identifier the member's profile authorizes.
    pub model_id: String,
    /// The published display name, when it is distinct from the identifier.
    pub display_name: Option<String>,
    /// The percent-encoded public model page path, when the model is published
    /// and the public model surface is mounted.
    pub path: Option<String>,
}

/// Build the shared model-list entries from authorized ids and the bounded
/// published projection.
///
/// A model absent from the projection stays identifier-only: no published
/// display name, no public path, and no public facts.
pub(in crate::server) fn model_entries(
    model_ids: &[String],
    published: Option<&std::collections::BTreeMap<String, PublishedMemberModel>>,
) -> Vec<ModelEntry> {
    model_ids
        .iter()
        .map(|model_id| {
            let projected = published.and_then(|models| models.get(model_id));
            let display_name = projected
                .map(|model| model.display_name.clone())
                .filter(|name| !name.is_empty() && name != model_id);
            ModelEntry {
                model_id: model_id.clone(),
                display_name,
                path: projected.map(|model| model.path.clone()),
            }
        })
        .collect()
}

/// Render one shared model-list entry, escaping the identifier and any
/// published display name once.
///
/// The identifier stays visible when a distinct display name is shown, and a
/// link is emitted only when the entry carries a published public path.
pub(in crate::server) fn model_entry_html(entry: &ModelEntry) -> String {
    let identifier = html_escape(&entry.model_id);
    match (&entry.display_name, &entry.path) {
        (Some(name), Some(path)) => format!(
            r#"<a href="{path}">{name}</a> <code>{identifier}</code>"#,
            path = html_escape(path),
            name = html_escape(name),
        ),
        (None, Some(path)) => format!(
            r#"<a href="{path}">{identifier}</a>"#,
            path = html_escape(path),
        ),
        (Some(name), None) => format!(
            r#"{name} <code>{identifier}</code>"#,
            name = html_escape(name),
        ),
        (None, None) => format!(r#"<code>{identifier}</code>"#),
    }
}

/// The member's models page.
pub(in crate::server) fn models_body(entries: &[ModelEntry], explanation: &str) -> String {
    let list = if entries.is_empty() {
        r#"<p role="status">No models are available to your account right now.</p>"#.to_owned()
    } else {
        let items = entries
            .iter()
            .map(|entry| format!("<li>{}</li>", model_entry_html(entry)))
            .collect::<String>();
        format!(r#"<ul class="site-list">{items}</ul>"#)
    };
    format!(
        r#"{head}{section}"#,
        head = page_head(
            "My models",
            "The models your profile permits on this instance.",
        ),
        section = section("Available models", explanation, &list),
    )
}

/// The member's overview.
///
/// It states the member's own models, credentials, usage, and remaining
/// allowance, and it states nothing about any other member.
pub(in crate::server) fn overview_body(
    username: &str,
    models: Option<usize>,
    credentials: usize,
    usage: &[UserBudgetUsage],
    allowance: &[UserBudgetAllowance],
) -> String {
    let (requests, tokens) = latest_day_totals(usage);
    let metrics = format!(
        r#"<dl class="site-metrics">
<div class="site-metric"><dt>Models</dt><dd>{models}</dd></div>
<div class="site-metric"><dt>Credentials</dt><dd>{credentials}</dd></div>
<div class="site-metric"><dt>Requests (last day)</dt><dd>{requests}</dd></div>
<div class="site-metric"><dt>Tokens (last day)</dt><dd>{tokens}</dd></div>
</dl>"#,
        models = models.map_or_else(|| "\u{2014}".to_owned(), grouped_count),
        credentials = grouped_count(credentials),
        requests = requests.map_or_else(|| "\u{2014}".to_owned(), group_digits),
        tokens = tokens.map_or_else(|| "\u{2014}".to_owned(), group_digits),
    );
    let rows = allowance
        .iter()
        .map(|row| {
            format!(
                r#"<tr><td>{}</td><td>{}</td><td>{}</td><td>{}</td><td>{}</td><td>{}</td></tr>"#,
                html_escape(row.model_id.as_deref().unwrap_or("All models")),
                html_escape(row.window.as_str()),
                optional_count(row.requests.remaining),
                optional_count(row.tokens.remaining),
                optional_money(row.microdollars.remaining),
                optional_count(row.concurrent.remaining),
            )
        })
        .collect::<String>();
    format!(
        r#"{head}{metrics}{section}"#,
        head = page_head(
            "Your account",
            &format!(
                "Your own models, credentials, usage, and remaining allowance. Signed in as {username}.",
                username = html_escape(username)
            ),
        ),
        metrics = metrics,
        section = section(
            "Remaining allowance",
            "What is left of your own limits. A dash means the limit is not set.",
            &table_or_empty(
                "Remaining allowance",
                &[
                    "Model",
                    "Window",
                    "Requests left",
                    "Tokens left",
                    "USD remaining",
                    "Concurrent left",
                ],
                &rows,
                "No remaining allowance is recorded for your account yet.",
            ),
        ),
    )
}

/// The requests and tokens of the most recent UTC day window.
///
/// The usage store holds one row per model and window, so adding across
/// windows would count the same request twice. The overview therefore
/// reports one window: the latest day window the store returned. A member
/// with no day window has no figure rather than a zero.
fn latest_day_totals(usage: &[UserBudgetUsage]) -> (Option<i64>, Option<i64>) {
    let Some(latest) = usage
        .iter()
        .filter(|row| row.window == BudgetWindow::Day)
        .map(|row| row.window_start.as_str())
        .max()
    else {
        return (None, None);
    };
    let mut requests = 0i64;
    let mut tokens = 0i64;
    for row in usage
        .iter()
        .filter(|row| row.window == BudgetWindow::Day && row.window_start == latest)
    {
        requests += row.request_count;
        tokens += row.token_count;
    }
    (Some(requests), Some(tokens))
}

/// The member's account page.
///
/// The credential note states the one-time rule as a standing statement, so
/// the page never implies that a credential was just shown.
pub(in crate::server) fn account_body(
    username: &str,
    credentials: &[CredentialSummary],
    csrf: &str,
    upstream: &str,
    billing: &str,
) -> String {
    let rows = credentials
        .iter()
        .map(|credential| {
            format!(
                r#"<tr><td>{}</td><td>{}</td><td>{}</td><td><form method="post" action="/account/tokens/revoke"><input type="hidden" name="csrf" value="{}"><input type="hidden" name="credential_id" value="{}"><button type="submit">Revoke</button></form></td></tr>"#,
                html_escape(&credential.label),
                html_escape(&credential.created_at),
                html_escape(credential.last_used_at.as_deref().unwrap_or("Never")),
                html_escape(csrf),
                html_escape(&credential.id),
            )
        })
        .collect::<String>();
    let credentials_section = section(
        "Personal client credentials",
        "A credential is an API key for your own account. It is shown once, when you create it, and never again. Store it in the environment that launches your client as EGGPOOL_API_KEY.",
        &format!(
            r#"<form class="site-form" method="post" action="/account/tokens">
<label>Credential label <input name="label" minlength="1" maxlength="80" required></label>
<input type="hidden" name="csrf" value="{csrf}">
<button type="submit">Create credential</button>
</form>{table}"#,
            csrf = html_escape(csrf),
            table = table_or_empty(
                "Personal client credentials",
                &["Label", "Created", "Last used", "Action"],
                &rows,
                "You have no client credentials yet.",
            ),
        ),
    );
    format!(
        r#"{head}{credentials_section}{upstream}{billing}"#,
        head = page_head(
            "My account",
            &format!(
                "Your own client credentials, your own upstream account, and your own balance. Signed in as {username}.",
                username = html_escape(username)
            ),
        ),
        credentials_section = credentials_section,
        upstream = upstream,
        billing = billing,
    )
}

/// The member's personal upstream section.
///
/// The grant is the instance's decision, so the section says so plainly and
/// the bound accounts stay the member's own.
pub(in crate::server) fn upstream_body(
    allowed: bool,
    rows: &[(String, String, String)],
    providers: &[String],
    csrf: &str,
) -> String {
    let listed = if rows.is_empty() {
        r#"<p role="status">You have no personal upstream accounts.</p>"#.to_owned()
    } else {
        let items = rows
            .iter()
            .map(|(provider, account, state)| {
                let remove = if allowed {
                    format!(
                        r#" <form class="site-form" method="post" action="/my-account/upstreams/remove"><input type="hidden" name="csrf" value="{csrf}"><input type="hidden" name="provider" value="{provider}"><input type="hidden" name="name" value="{account}"><button type="submit">Remove</button></form>"#,
                        csrf = html_escape(csrf),
                        provider = html_escape(provider),
                        account = html_escape(account),
                    )
                } else {
                    String::new()
                };
                format!(
                    "<li>{provider} &mdash; {account} ({state}){remove}</li>",
                    provider = html_escape(provider),
                    account = html_escape(account),
                    state = html_escape(state),
                    remove = remove,
                )
            })
            .collect::<String>();
        format!(r#"<ul class="site-list">{items}</ul>"#)
    };
    if !allowed {
        return section(
            "Personal upstream account",
            "Personal upstream self-service is not granted on this instance. The operator can add an account for you. Changing the grant does not remove an account that is already bound.",
            &listed,
        );
    }
    let options = providers
        .iter()
        .map(|provider| {
            format!(
                r#"<option value="{provider}">{provider}</option>"#,
                provider = html_escape(provider)
            )
        })
        .collect::<String>();
    section(
        "Personal upstream account",
        "The key is written to the operator's environment file and is not stored in the database. The account is selectable only by you.",
        &format!(
            r#"<form class="site-form" method="post" action="/my-account/upstreams">
<label>Provider <select name="provider" required>{options}</select></label>
<label>Account name <input name="name" minlength="1" maxlength="96" required autocomplete="off"></label>
<label>API key <input type="password" name="secret" maxlength="4096" required autocomplete="off"></label>
<input type="hidden" name="csrf" value="{csrf}">
<button type="submit">Add personal account</button>
</form>{listed}"#,
            options = options,
            csrf = html_escape(csrf),
            listed = listed,
        ),
    )
}

/// The member's usage page.
///
/// The member sees their own rows only. The instance's ceilings are shown
/// because they intersect every member's rules.
pub(in crate::server) fn usage_body(
    rules: &[UserBudgetRule],
    rows: &[UserBudgetUsage],
    allowance: &[UserBudgetAllowance],
    instance_rules: &[InstanceBudgetRule],
) -> String {
    let limit_rows = rules
        .iter()
        .map(|rule| {
            format!(
                r#"<tr><td>{}</td><td>{}</td><td>{}</td><td>{}</td><td>{}</td><td>{}</td><td>{}</td></tr>"#,
                html_escape(rule.model_id.as_deref().unwrap_or("All models")),
                html_escape(rule.window.as_str()),
                html_escape(rule.enforcement.as_str()),
                optional_count(rule.max_requests),
                optional_count(rule.max_tokens),
                optional_money(rule.max_microdollars),
                optional_count(rule.max_concurrent),
            )
        })
        .collect::<String>();
    let usage_rows = rows
        .iter()
        .map(|row| {
            format!(
                r#"<tr><td>{}</td><td>{}</td><td>{}</td><td>{}</td><td>{}</td><td>{}</td></tr>"#,
                html_escape(&row.model_id),
                html_escape(row.window.as_str()),
                html_escape(&row.window_start),
                group_digits(row.request_count),
                group_digits(row.token_count),
                format_microdollar_usd(row.cost_microdollars),
            )
        })
        .collect::<String>();
    let remaining_rows = allowance
        .iter()
        .map(|row| {
            format!(
                r#"<tr><td>{}</td><td>{}</td><td>{}</td><td>{}</td><td>{}</td><td>{}</td><td>{}</td><td>{}</td><td>{}</td><td>{}</td><td>{}</td></tr>"#,
                html_escape(row.model_id.as_deref().unwrap_or("All models")),
                html_escape(row.window.as_str()),
                html_escape(&row.window_start),
                optional_count(row.requests.ceiling),
                optional_count(row.requests.remaining),
                optional_count(row.tokens.ceiling),
                optional_count(row.tokens.remaining),
                optional_money(row.microdollars.ceiling),
                optional_money(row.microdollars.remaining),
                optional_count(row.concurrent.ceiling),
                optional_count(row.concurrent.remaining),
            )
        })
        .collect::<String>();
    let instance_rows = instance_rules
        .iter()
        .map(|rule| {
            format!(
                r#"<tr><td>{}</td><td>{}</td><td>{}</td><td>{}</td><td>{}</td><td>{}</td><td>{}</td></tr>"#,
                html_escape(rule.model_id.as_deref().unwrap_or("All models")),
                html_escape(rule.window.as_str()),
                html_escape(rule.enforcement.as_str()),
                optional_count(rule.max_requests),
                optional_count(rule.max_tokens),
                optional_money(rule.max_microdollars),
                optional_count(rule.max_concurrent),
            )
        })
        .collect::<String>();
    let truncation = if rows.len() < USAGE_ROW_CAP {
        String::new()
    } else {
        format!(
            r#"<p role="status">Showing the first {USAGE_ROW_CAP} rows returned by the usage query. The usage table is truncated.</p>"#
        )
    };
    format!(
        r#"{head}{truncation}{limits}{usage}{remaining}{instance}"#,
        head = page_head(
            "My usage",
            "Your own requests, tokens, and remaining allowance. Token and cost figures are usage estimates; estimated USD is not an invoice.",
        ),
        truncation = truncation,
        limits = section(
            "Your limits",
            "The bounds that apply to your account. A dash means the bound is not set.",
            &table_or_empty(
                "Configured usage limits",
                &[
                    "Model",
                    "Window",
                    "Mode",
                    "Max requests",
                    "Max tokens",
                    "Maximum (USD)",
                    "Max concurrent",
                ],
                &limit_rows,
                "No usage limit is configured for your account.",
            ),
        ),
        usage = section(
            "Settled usage",
            "What your own requests have used, per model and per window.",
            &table_or_empty(
                "Settled usage",
                &[
                    "Model",
                    "Window",
                    "Window start (UTC)",
                    "Requests",
                    "Tokens",
                    "Estimated cost (USD)",
                ],
                &usage_rows,
                "No usage has been settled on your account yet.",
            ),
        ),
        remaining = section(
            "Remaining allowance",
            "What is left of each bound.",
            &table_or_empty(
                "Remaining allowance",
                &[
                    "Model",
                    "Window",
                    "Window start (UTC)",
                    "Request ceiling",
                    "Requests remaining",
                    "Token ceiling",
                    "Tokens remaining",
                    "Cost ceiling (USD)",
                    "Cost remaining (USD)",
                    "Concurrent ceiling",
                    "Concurrent remaining",
                ],
                &remaining_rows,
                "No remaining allowance is recorded for your account yet.",
            ),
        ),
        instance = section(
            "Instance ceilings",
            "One instance-wide ceiling intersected with every per-user rule. Absent rules mean no additional cap.",
            &table_or_empty(
                "Instance budget rules",
                &[
                    "Model",
                    "Window",
                    "Mode",
                    "Max requests",
                    "Max tokens",
                    "Maximum (USD)",
                    "Max concurrent",
                ],
                &instance_rows,
                "The instance sets no ceiling of its own.",
            ),
        ),
    )
}

/// The member surface's error document.
///
/// A read that fails fails the page. The document never states a figure the
/// instance could not read.
pub(in crate::server) fn member_error_body(message: &str) -> String {
    format!(
        r#"<div class="site-page-head"><h1>Unavailable</h1><p class="site-subtitle">This page could not be read.</p></div><p class="status" role="alert">{}</p>"#,
        html_escape(message)
    )
}

/// The one-time credential page.
///
/// The credential is printed once. The page says so, and it never carries a
/// credential again.
pub(in crate::server) fn credential_body(token: &str, return_path: &str) -> String {
    format!(
        r#"{head}<section class="site-section"><div class="site-section-head"><h2>Save this credential now</h2><p>It will not be shown again.</p></div><p>Store it in the environment that launches your client as EGGPOOL_API_KEY. The return screen will never contain the credential.</p><pre class="site-code"><code>{token}</code></pre><p><a href="{return_path}">Return to your account</a></p></section>"#,
        head = page_head(
            "Save this credential now",
            "This is your personal credential.",
        ),
        token = html_escape(token),
        return_path = html_escape(return_path),
    )
}

/// The member's actions: who they are, and the way out.
///
/// The sign-out is a form that posts the session's request token, because
/// the member surface carries no client program and therefore no inline
/// handler.
fn render_member_actions(page: &MemberPage<'_>) -> String {
    format!(
        r#"<div class="site-actions"><span class="site-member-name">{name}</span><form class="site-member-form" method="post" action="/logout"><input type="hidden" name="csrf" value="{csrf}"><button class="site-button" type="submit">Sign out</button></form></div>"#,
        name = html_escape(page.username),
        csrf = html_escape(page.csrf),
    )
}

/// The member's own destinations.
///
/// The row is the public navigation's own row, so it scrolls rather than
/// wraps: a phone reaches every destination instead of losing them below
/// the fold. The console's navigation hides itself below 761 pixels, and the
/// member shell has no burger to reveal it, so a scrolling row is the only
/// arrangement that keeps the destinations reachable.
fn render_member_navigation(active: &str) -> String {
    let links = MEMBER_DESTINATIONS
        .iter()
        .map(|(key, href, label)| {
            let current = if *key == active {
                r#" aria-current="page""#
            } else {
                ""
            };
            format!(
                r#"<a href="{href}"{current}>{label}</a>"#,
                href = html_escape(href),
                current = current,
                label = html_escape(label),
            )
        })
        .collect::<String>();
    format!(r#"<nav class="site-nav site-member-nav" aria-label="Your account">{links}</nav>"#)
}

/// The sign-in page, in the public shell.
///
/// The page carries the brand, the public navigation, and the intake paths
/// the instance offers. Everything else the page says is its own body.
fn render_signin_shell(title: &str, body: &str, site: &SiteContent, actions: &str) -> String {
    let brand = html_escape(&site.branding.brand_name);
    let title = html_escape(title);
    let tagline_text = site.branding.tagline.clone();
    let tagline = if tagline_text.trim().is_empty() {
        String::new()
    } else {
        format!(
            r#"<p class="site-tagline">{}</p>"#,
            html_escape(&tagline_text)
        )
    };
    let logo = site
        .snapshot
        .logo
        .as_ref()
        .map(|asset| {
            format!(
                r#"<img class="site-logo" src="/site/static/logo/{}" alt="{}">"#,
                html_escape(&asset.digest),
                brand
            )
        })
        .unwrap_or_else(brand_sprite);
    let favicon_digest = site
        .snapshot
        .favicon
        .as_ref()
        .map(|asset| asset.digest.clone())
        .unwrap_or_else(|| FALLBACK_FAVICON_DIGEST.to_owned());
    let favicon = format!(
        r#"<link rel="icon" href="/site/static/favicon/{}">"#,
        html_escape(&favicon_digest)
    );
    let footer = render_footer(site, &brand, &tagline_text, false);
    let public_navigation = public_navigation_row(site);
    let palette = public_palette_css(&site.palette);
    format!(
        r##"<!DOCTYPE html>
<html lang="en">
<head>
<meta charset="utf-8">
<meta name="viewport" content="width=device-width, initial-scale=1">
<title>{title}</title>
{favicon}
<style>
{css}
{palette}
</style>
</head>
<body>
<a class="site-skip" href="#main">Skip to content</a>
<div class="site-shell">
<header class="site-header">
<div class="site-identity">{logo}<div class="site-brand-text"><a class="site-brand" href="/site">{brand}</a>{tagline}</div></div>
{actions}
</header>
{public_navigation}
<main class="site-main" id="main">{body}</main>
{footer}
</div>
</body>
</html>
"##,
        body = body,
        css = SITE_CSS,
    )
}

// ---------------------------------------------------------------------------
// The member's own client configuration.
//
// The server never resolves, stores, or writes a secret into the rendered
// text: the configuration names the environment variable the member's own
// key belongs in, and the page says where the key goes.
// ---------------------------------------------------------------------------

/// One target's rendered client configuration, ready for the member page.
pub(in crate::server) struct ClientConfiguration {
    /// The target this configuration is for.
    pub target: Target,
    /// The target's name, as the member reads it.
    pub label: &'static str,
    /// The client product this configuration configures.
    pub client: &'static str,
    /// The rendered configuration, absent when this target needs a model
    /// and no model is available to the member.
    pub snippet: Option<String>,
}

/// The note that says where a member's own key belongs.
///
/// The server holds no key, so the page points at the environment variable
/// instead of showing a credential that was never shown.
fn key_note(client: &str) -> String {
    format!(
        "This configures {client}. Put your own key in the environment variable {env} before you launch it. The configuration names that variable, never your key.",
        client = client,
        env = integrations::MEMBER_API_KEY_ENV,
    )
}

/// The index of every supported client configuration.
pub(in crate::server) fn client_configuration_body(
    models: &[String],
    configurations: &[ClientConfiguration],
) -> String {
    let models_note = if models.is_empty() {
        "No model is available to your account right now.".to_owned()
    } else {
        let list = models
            .iter()
            .map(html_escape)
            .collect::<Vec<_>>()
            .join(", ");
        format!("The configurations name the models your account may call: {list}.")
    };
    let index_items = configurations
        .iter()
        .map(|configuration| {
            let slug = html_escape(configuration.target.name());
            format!(
                r##"<li><a href="#client-config-{slug}">{label}</a></li>"##,
                label = html_escape(configuration.label),
            )
        })
        .collect::<String>();
    let sections = configurations
        .iter()
        .map(|configuration| {
            let slug = html_escape(configuration.target.name());
            let body = match configuration.snippet.as_deref() {
                Some(snippet) => format!(
                    r#"<pre class="site-code"><code>{snippet}</code></pre><p><a href="/my-account/clients/{slug}">Open this configuration on its own page</a></p>"#,
                    snippet = html_escape(snippet),
                    slug = slug,
                ),
                None => format!(
                    r#"<p role="status">This configuration names a model, and no model is available to your account yet.</p><p><a href="/my-account/clients/{slug}">Open this configuration on its own page</a></p>"#,
                    slug = slug,
                ),
            };
            format!(
                r#"<details class="site-card" id="client-config-{slug}"><summary>{label}</summary><p class="site-note">{note}</p>{body}</details>"#,
                slug = slug,
                label = html_escape(configuration.label),
                note = html_escape(key_note(configuration.client)),
                body = body,
            )
        })
        .collect::<String>();
    format!(
        r#"{head}<p class="site-note">{models}</p><nav aria-label="Client configurations"><ul class="site-list">{index}</ul></nav>{sections}"#,
        head = page_head(
            "Client setup",
            "A configuration you can copy for each supported coding client.",
        ),
        models = models_note,
        index = index_items,
        sections = sections,
    )
}

/// One target's client configuration, on its own page.
pub(in crate::server) fn client_target_body(
    configuration: &ClientConfiguration,
    models: &[String],
    chosen_model: Option<&str>,
) -> String {
    // The note is escaped by the section that carries it, so the model is
    // named here as it is and escaped exactly once.
    let model_note = match chosen_model {
        Some(model) => format!("This configuration names the model {model}."),
        None => "This configuration names no model, so your client selects one itself.".to_owned(),
    };
    let chooser = if models.is_empty() {
        String::new()
    } else {
        let links = models
            .iter()
            .map(|model| {
                format!(
                    r#"<li><a href="/my-account/clients/{target}?model={encoded}">{model}</a></li>"#,
                    target = html_escape(configuration.target.name()),
                    encoded = urlencode(model),
                    model = html_escape(model),
                )
            })
            .collect::<String>();
        format!(
            r#"<p class="site-note">Choose the model this configuration names.</p><ul class="site-list">{links}</ul>"#
        )
    };
    format!(
        r#"{head}{section}{chooser}"#,
        head = page_head(
            configuration.label,
            &format!(
                "The configuration for {client}.",
                client = configuration.client
            ),
        ),
        section = section(
            configuration.label,
            &format!(
                "{model} {key}",
                model = model_note,
                key = key_note(configuration.client)
            ),
            &format!(
                r#"<pre class="site-code"><code>{snippet}</code></pre>"#,
                snippet = html_escape(configuration.snippet.as_deref().unwrap_or_default())
            ),
        ),
        chooser = chooser,
    )
}

/// The per-target page's only caller-controlled input: the model the
/// configuration names.
#[derive(Debug, Default, serde::Deserialize)]
pub(in crate::server) struct ClientTargetQuery {
    /// The model the member chose.
    pub model: Option<String>,
}

/// The models this member may call, from the same snapshot the request path enforces.
///
/// A snapshot that cannot be read is a refusal, never an empty list: a
/// configuration that names a model the member may not call is worse than
/// no configuration at all.
async fn member_authorized_models(
    state: &AppState,
    session: &crate::web_session::Principal,
) -> Result<Vec<String>, String> {
    let unavailable = "The model list could not be read right now.".to_owned();
    let lease = state
        .runtime
        .acquire()
        .await
        .map_err(|_| unavailable.clone())?;
    let inference = lease.generation().inference();
    let Some(policy) = inference.model_policy_service() else {
        return Err(unavailable);
    };
    let snapshot = policy
        .snapshot(&session.user_id)
        .await
        .map_err(|_| unavailable.clone())?;
    let routing_policy = inference
        .routing_policy_snapshot()
        .await
        .map_err(|_| unavailable.clone())?;
    Ok(inference.authorized_discovery_model_ids_with(&routing_policy, &snapshot))
}

/// The member's own client-snippet context, or the reason it has none.
///
/// The base URL is the origin the instance declares for its public surface,
/// never a listen address and never the integration resolver's LAN
/// fallback, because a configuration a member copies has to work from
/// outside the operator's network.
async fn member_snippet_context(
    state: &AppState,
    session: &crate::web_session::Principal,
) -> Result<(Vec<String>, integrations::SnippetContext), String> {
    let Some(origin) = state.server.public_origin() else {
        return Err(
            "This instance declares no public address, so it cannot render a configuration for you."
                .to_owned(),
        );
    };
    let models = member_authorized_models(state, session).await?;
    let projections = models
        .iter()
        .map(|model_id| IntegrationModel {
            model_id: model_id.clone(),
            base_model_id: model_id.clone(),
            provider_id: None,
            display_name: model_id.clone(),
            capabilities: json!({}),
            source_metadata: json!({}),
            limits: Default::default(),
        })
        .collect::<Vec<_>>();
    let context = integrations::member_snippet_context(origin, projections).map_err(|_| {
        "This instance declares no public address, so it cannot render a configuration for you."
            .to_owned()
    })?;
    Ok((models, context))
}

/// The client configurations this member may copy.
struct PreparedClientConfigurations {
    /// The models this member may call.
    models: Vec<String>,
    /// One rendered configuration per supported target.
    configurations: Vec<ClientConfiguration>,
}

/// Every supported target, rendered for this member.
async fn prepare_client_configurations(
    state: &AppState,
    session: &crate::web_session::Principal,
) -> Result<PreparedClientConfigurations, String> {
    let (models, context) = member_snippet_context(state, session).await?;
    let default_model = models.first().map(String::as_str);
    let mut configurations = Vec::new();
    for target in Target::ALL {
        let model = if target.requires_model() {
            default_model
        } else {
            None
        };
        // A target that names a model cannot be rendered without one, so it
        // is listed with its note rather than dropped from the index.
        if target.requires_model() && model.is_none() {
            configurations.push(ClientConfiguration {
                target,
                label: target.display_name(),
                client: target.client_name(),
                snippet: None,
            });
            continue;
        }
        let snippet =
            integrations::render_member_target(target, &context, model).map_err(|_| {
                format!(
                    "The configuration for {} could not be rendered.",
                    target.display_name()
                )
            })?;
        configurations.push(ClientConfiguration {
            target,
            label: target.display_name(),
            client: target.client_name(),
            snippet: Some(snippet),
        });
    }
    Ok(PreparedClientConfigurations {
        models,
        configurations,
    })
}

/// The member's client-configuration index.
///
/// The page renders a configuration for each supported client from the
/// origin the instance declares for its public surface and the models this
/// member may call.
pub(in crate::server) async fn client_configuration_page(
    State(state): State<AppState>,
    Extension(session): Extension<crate::web_session::Principal>,
    headers: HeaderMap,
) -> Response {
    let csrf = crate::web_session::csrf_cookie_value(&headers)
        .filter(|token| crate::web_session::verify_csrf(&session, token))
        .unwrap_or_default();
    let public = public_member_page(&state, &session.role);
    let prepared = match prepare_client_configurations(&state, &session).await {
        Ok(prepared) => prepared,
        Err(reason) => {
            return client_configuration_refusal(&state, &session, &csrf, public, &reason).await;
        }
    };
    if public {
        let body = client_configuration_body(&prepared.models, &prepared.configurations);
        let page = MemberPage {
            title: "Client setup",
            description: "A configuration you can copy for each supported coding client.",
            body,
            active: "clients",
            csrf: &csrf,
            username: &session.username,
        };
        return public_session_html_response(StatusCode::OK, member_document(&state, &page).await);
    }
    html_response(console_client_configuration_body(
        &state,
        &session.role,
        &prepared,
    ))
}

/// One target's client configuration.
pub(in crate::server) async fn client_target_page(
    State(state): State<AppState>,
    Extension(session): Extension<crate::web_session::Principal>,
    Path(target): Path<String>,
    Query(query): Query<ClientTargetQuery>,
    headers: HeaderMap,
) -> Response {
    let Some(target) = Target::ALL
        .iter()
        .copied()
        .find(|candidate| candidate.name() == target)
    else {
        return member_not_found();
    };
    let csrf = crate::web_session::csrf_cookie_value(&headers)
        .filter(|token| crate::web_session::verify_csrf(&session, token))
        .unwrap_or_default();
    let public = public_member_page(&state, &session.role);
    let (models, context) = match member_snippet_context(&state, &session).await {
        Ok(prepared) => prepared,
        Err(reason) => {
            return client_configuration_refusal(&state, &session, &csrf, public, &reason).await;
        }
    };
    let chosen = query
        .model
        .as_deref()
        .filter(|model| models.iter().any(|allowed| allowed == model));
    let model = if target.requires_model() {
        chosen.or_else(|| models.first().map(String::as_str))
    } else {
        chosen
    };
    let snippet = match integrations::render_member_target(target, &context, model) {
        Ok(snippet) => snippet,
        Err(_) => {
            let reason = "No model is available to your account for this configuration.".to_owned();
            return client_configuration_refusal(&state, &session, &csrf, public, &reason).await;
        }
    };
    let configuration = ClientConfiguration {
        target,
        label: target.display_name(),
        client: target.client_name(),
        snippet: Some(snippet),
    };
    if public {
        let body = client_target_body(&configuration, &models, model);
        let page = MemberPage {
            title: configuration.label,
            description: "The configuration for this client.",
            body,
            active: "clients",
            csrf: &csrf,
            username: &session.username,
        };
        return public_session_html_response(StatusCode::OK, member_document(&state, &page).await);
    }
    html_response(console_client_target_body(
        &state,
        &session.role,
        &configuration,
        &models,
        model,
    ))
}

/// The refusal the client-configuration pages show.
///
/// A configuration that names the wrong origin or the wrong model is worse
/// than no configuration, so a page that cannot read either refuses.
async fn client_configuration_refusal(
    state: &AppState,
    session: &crate::web_session::Principal,
    csrf: &str,
    public: bool,
    reason: &str,
) -> Response {
    if public {
        let page = MemberPage {
            title: "Client setup",
            description: "A configuration you can copy for each supported coding client.",
            body: member_error_body(reason),
            active: "clients",
            csrf,
            username: &session.username,
        };
        return public_session_html_response(StatusCode::OK, member_document(state, &page).await);
    }
    html_response(console_page(
        state,
        &session.role,
        "Client setup",
        "my-account",
        reason,
    ))
}

/// The console's own view of the client configurations.
///
/// An administrator and a closed instance keep the console, so the same
/// configurations are rendered in the console's own vocabulary.
fn console_client_configuration_body(
    state: &AppState,
    role: &str,
    prepared: &PreparedClientConfigurations,
) -> String {
    let blocks = prepared
        .configurations
        .iter()
        .map(|configuration| {
            format!(
                r#"<h3>{label}</h3><p>{client}</p><pre><code>{snippet}</code></pre>"#,
                label = html_escape(configuration.label),
                client = html_escape(configuration.client),
                snippet = html_escape(configuration.snippet.as_deref().unwrap_or_default())
            )
        })
        .collect::<String>();
    console_page(
        state,
        role,
        "Client setup",
        "my-account",
        &format!(
            r#"<p>Configurations for the models this account may call.</p>{blocks}"#,
            blocks = blocks
        ),
    )
}

/// The console's own view of one client configuration.
fn console_client_target_body(
    state: &AppState,
    role: &str,
    configuration: &ClientConfiguration,
    models: &[String],
    model: Option<&str>,
) -> String {
    let models = models
        .iter()
        .map(html_escape)
        .collect::<Vec<_>>()
        .join(", ");
    console_page(
        state,
        role,
        configuration.label,
        "my-account",
        &format!(
            r#"<p>Client: {client}</p><p>Models: {models}</p><p>Model named: {model}</p><pre><code>{snippet}</code></pre>"#,
            client = html_escape(configuration.client),
            models = models,
            model = model.map_or_else(|| "—".to_owned(), html_escape),
            snippet = html_escape(configuration.snippet.as_deref().unwrap_or_default())
        ),
    )
}

/// A console page.
///
/// The console is the operator's tool, so an administrator and a closed
/// instance keep it rather than being handed the public member surface.
/// The role decides the shell: an administrator keeps the operator's
/// navigation, and a member of a closed instance keeps the console's own
/// member navigation.
fn console_page(state: &AppState, role: &str, title: &str, active: &str, body: &str) -> String {
    let body = format!(
        r#"<section class="panel"><h1>{title}</h1>{body}</section>"#,
        title = html_escape(title),
        body = body
    );
    crate::server::dashboard::account_page_for_role(
        role,
        title,
        active,
        &state.server.dashboard_theme,
        &body,
    )
}

/// The uniform not-found response.
///
/// An unknown target answers the way any other unknown path does: the
/// identifier is never reflected back.
fn member_not_found() -> Response {
    public_session_html_response(
        StatusCode::NOT_FOUND,
        r#"<!DOCTYPE html><html lang="en"><head><meta charset="utf-8"><title>Not found</title></head><body><main><h1>Not found</h1></main></body></html>"#
            .to_owned(),
    )
}

// ---------------------------------------------------------------------------
// The member's support and service-state surfaces.
//
// The page states the contact the operator declared, the intake paths the
// instance actually serves, and the instance's own condition. It names no
// provider, no upstream account, no model owner, and no request.
// ---------------------------------------------------------------------------

/// The operator's declared contact destination.
pub(in crate::server) enum ContactDestination {
    /// The operator declared one.
    Declared(String),
    /// The operator declared none.
    Absent,
    /// The stored value could not be read.
    Unreadable,
}

/// The instance's own condition, as the member page may state it.
///
/// This is an allowlisted projection. The aggregation's own struct also
/// carries account counts, a model count, a version, and an address, and
/// those are operator facts the page must not publish.
pub(in crate::server) struct ServiceState {
    /// The instance's status, in the aggregation's own vocabulary.
    pub status: String,
    /// Whether the instance is ready to serve.
    pub ready: bool,
    /// Whether the instance is serving.
    pub available: bool,
    /// Why the instance is not in its best state, when it says so.
    pub reason_code: Option<String>,
    /// When the condition was observed.
    pub observed_at: String,
}

impl ServiceState {
    /// The instance's condition, read from the existing aggregation.
    ///
    /// The read is an allowlist rather than the whole snapshot: the struct
    /// it reads also carries account counts, a model count, a version, and
    /// an address, and taking the struct whole is the easiest disclosure
    /// mistake this page can make.
    fn from_snapshot(snapshot: &crate::operations::status::ProxyStatusSnapshot) -> Self {
        Self {
            status: snapshot.proxy.status.as_str().to_owned(),
            ready: snapshot.proxy.ready,
            available: snapshot.proxy.available,
            reason_code: snapshot.proxy.reason_code.clone(),
            observed_at: snapshot.observed_at.clone(),
        }
    }
}

/// The member's support page.
pub(in crate::server) fn support_body(
    contact: &ContactDestination,
    intake: &[(String, String)],
    service: &ServiceState,
) -> String {
    let contact_body = match contact {
        ContactDestination::Declared(value) => contact_markup(value),
        ContactDestination::Absent => {
            r#"<p role="status">This instance declares no contact destination.</p>"#.to_owned()
        }
        ContactDestination::Unreadable => {
            r#"<p class="status" role="alert">The declared contact could not be read right now.</p>"#
                .to_owned()
        }
    };
    let intake_body = if intake.is_empty() {
        r#"<p role="status">This instance opens no intake path for you.</p>"#.to_owned()
    } else {
        let items = intake
            .iter()
            .map(|(label, href)| {
                format!(
                    r#"<li><a href="{href}">{label}</a></li>"#,
                    href = html_escape(href),
                    label = html_escape(label)
                )
            })
            .collect::<String>();
        format!(r#"<ul class="site-list">{items}</ul>"#)
    };
    let reason = service
        .reason_code
        .as_deref()
        .map_or_else(String::new, |reason| {
            format!(
                r#"<p class="site-note">Reason: {reason}.</p>"#,
                reason = html_escape(reason)
            )
        });
    format!(
        r#"{head}{contact}{intake}{service}"#,
        head = page_head(
            "Support",
            "How to reach the operator, and whether this instance is serving.",
        ),
        contact = section(
            "Reach the operator",
            "The contact destination this instance declares.",
            &contact_body,
        ),
        intake = section(
            "Get an account",
            "The intake paths this instance serves.",
            &intake_body,
        ),
        service = section(
            "Service state",
            "This instance's own condition, read when this page was rendered.",
            &format!(
                r#"<dl class="site-metrics">
<div class="site-metric"><dt>Status</dt><dd>{status}</dd></div>
<div class="site-metric"><dt>Ready</dt><dd>{ready}</dd></div>
<div class="site-metric"><dt>Serving</dt><dd>{available}</dd></div>
</dl><p class="site-note">Observed at {observed}.</p>{reason}"#,
                status = html_escape(&service.status),
                ready = if service.ready { "yes" } else { "no" },
                available = if service.available { "yes" } else { "no" },
                observed = html_escape(&service.observed_at),
                reason = reason
            ),
        ),
    )
}

/// The declared contact, rendered as the link it is.
fn contact_markup(value: &str) -> String {
    let trimmed = value.trim();
    if trimmed.starts_with("http://") || trimmed.starts_with("https://") {
        return format!(
            r#"<p><a href="{contact}">{contact}</a></p>"#,
            contact = html_escape(trimmed)
        );
    }
    format!(
        r#"<p><a href="mailto:{contact}">{contact}</a></p>"#,
        contact = html_escape(trimmed)
    )
}

/// The member's support page.
///
/// The route is behind the session gate and the existing transport
/// refusal. An administrator keeps the console.
pub(in crate::server) async fn member_support_page(
    State(state): State<AppState>,
    Extension(session): Extension<crate::web_session::Principal>,
    headers: HeaderMap,
) -> Response {
    let csrf = crate::web_session::csrf_cookie_value(&headers)
        .filter(|token| crate::web_session::verify_csrf(&session, token))
        .unwrap_or_default();
    let public = public_member_page(&state, &session.role);
    let contact = match crate::public_site_content::read_state(&state.database).await {
        Ok(stored) => match stored.support_contact {
            Some(value) if !value.trim().is_empty() => ContactDestination::Declared(value),
            _ => ContactDestination::Absent,
        },
        Err(_) => ContactDestination::Unreadable,
    };
    let mut intake = Vec::new();
    if state.server.registration_enabled() {
        intake.push(("Create an account".to_owned(), "/site/register".to_owned()));
        intake.push(("Reset your password".to_owned(), "/site/recover".to_owned()));
    }
    if state.server.invitations_enabled() {
        intake.push(("Use an invitation".to_owned(), "/site/invite".to_owned()));
    }
    let snapshot = crate::server::health::build_status_snapshot(&state).await;
    let service = ServiceState::from_snapshot(&snapshot);
    if public {
        let body = support_body(&contact, &intake, &service);
        let page = MemberPage {
            title: "Support",
            description: "How to reach the operator, and whether this instance is serving.",
            body,
            active: "support",
            csrf: &csrf,
            username: &session.username,
        };
        return public_session_html_response(StatusCode::OK, member_document(&state, &page).await);
    }
    html_response(console_support_body(
        &state,
        &session.role,
        &contact,
        &intake,
        &service,
    ))
}

/// The console's own view of the support surface.
fn console_support_body(
    state: &AppState,
    role: &str,
    contact: &ContactDestination,
    intake: &[(String, String)],
    service: &ServiceState,
) -> String {
    let contact_text = match contact {
        ContactDestination::Declared(value) => html_escape(value),
        ContactDestination::Absent => "No contact destination is declared.".to_owned(),
        ContactDestination::Unreadable => "The declared contact could not be read.".to_owned(),
    };
    let intake_text = if intake.is_empty() {
        "No intake path is served.".to_owned()
    } else {
        intake
            .iter()
            .map(|(label, href)| format!("{} ({href})", html_escape(label)))
            .collect::<Vec<_>>()
            .join(", ")
    };
    console_page(
        state,
        role,
        "Support",
        "my-account",
        &format!(
            r#"<p>Contact: {contact}</p><p>Intake paths: {intake}</p><p>Status: {status}</p><p>Ready: {ready}</p><p>Serving: {available}</p><p>Observed at {observed}.</p>"#,
            contact = contact_text,
            intake = intake_text,
            status = html_escape(&service.status),
            ready = if service.ready { "yes" } else { "no" },
            available = if service.available { "yes" } else { "no" },
            observed = html_escape(&service.observed_at)
        ),
    )
}

// ---------------------------------------------------------------------------
// The member's own request log.
//
// The rows are the member's own logical requests, newest first, in bounded
// pages. The rendered column set is fixed: no prompt, no completion, no
// client address, no provider, no upstream account, and no raw error text
// reaches the page.
// ---------------------------------------------------------------------------

/// How many rows one page of the request log carries.
pub(in crate::server) const REQUEST_LOG_PAGE_SIZE: usize = 25;

/// The request log's only caller-controlled input: the page cursor.
///
/// The cursor names the last row of the preceding page. The member's own
/// identity never comes from here; it comes from the session.
#[derive(Debug, Default, serde::Deserialize)]
pub(in crate::server) struct RequestLogQuery {
    /// The recorded time of the last row of the preceding page.
    pub after: Option<String>,
    /// The id of the last row of the preceding page.
    pub id: Option<i64>,
}

/// The member's own request log.
pub(in crate::server) fn request_log_body(
    rows: &[crate::identity::UserRequestSummary],
    next: Option<&str>,
) -> String {
    let body = rows
        .iter()
        .map(|row| {
            format!(
                r#"<tr><td>{started}</td><td>{model}</td><td>{credential}</td><td>{principal}</td><td>{status}</td><td>{code}</td><td>{error}</td><td>{input}</td><td>{output}</td><td>{cost}</td><td>{latency}</td><td>{first_byte}</td><td>{streamed}</td><td>{retries}</td><td>{request_id}</td></tr>"#,
                started = html_escape(&row.started_at),
                model = html_escape(&row.model_id),
                credential = optional_text(row.credential_label.as_deref()),
                principal = html_escape(&row.principal_kind),
                status = html_escape(&row.status),
                code = optional_count(row.status_code),
                error = optional_text(row.error_class.as_deref()),
                input = group_digits(row.input_tokens),
                output = group_digits(row.output_tokens),
                cost = format_microdollar_usd(row.cost_microdollars),
                latency = optional_decimal(row.upstream_latency_ms),
                first_byte = optional_count(row.first_byte_ms),
                streamed = if row.streamed { "yes" } else { "no" },
                retries = group_digits(row.retry_count),
                request_id = optional_text(row.proxy_request_id.as_deref()),
            )
        })
        .collect::<String>();
    let next_link = next.map_or_else(String::new, |next| {
        format!(
            r#"<p><a href="{next}">Older requests</a></p>"#,
            next = html_escape(next)
        )
    });
    let head = page_head("Request log", "Your own requests, newest first.");
    let note = format!(
        r#"<p class="site-note">This page shows at most {bound} of your own requests. A request that is still running is not here yet, and a request that was cancelled is shown as it was recorded.</p>"#,
        bound = REQUEST_LOG_PAGE_SIZE
    );
    let table = table_or_empty_with_class(
        "Your requests",
        &[
            "Started (UTC)",
            "Model",
            "Credential",
            "Principal",
            "Status",
            "Code",
            "Error class",
            "Input tokens",
            "Output tokens",
            "Cost",
            "Upstream latency (ms)",
            "Time to first byte (ms)",
            "Streamed",
            "Retries",
            "Request id",
        ],
        &body,
        "No request of yours has been recorded yet.",
        "site-request-log",
    );
    format!(
        r#"{head}{note}{next}{table}{next}"#,
        head = head,
        note = note,
        table = table,
        next = next_link,
    )
}

/// A value, or the dash that means the row does not carry one.
fn optional_text(value: Option<&str>) -> String {
    value.map_or_else(|| "\u{2014}".to_owned(), html_escape)
}

/// A decimal measurement, or the dash that means the row does not carry one.
fn optional_decimal(value: Option<f64>) -> String {
    value.map_or_else(|| "\u{2014}".to_owned(), |value| format!("{value:.0}"))
}

/// The link to the page of older requests.
fn request_log_next_link(started_at: &str, id: i64) -> String {
    format!(
        "/my-account/requests?after={}&id={}",
        urlencode(started_at),
        id
    )
}

/// Percent-encode one query-string value.
fn urlencode(value: &str) -> String {
    let mut encoded = String::with_capacity(value.len());
    for byte in value.as_bytes() {
        match byte {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                encoded.push(char::from(*byte));
            }
            b' ' => encoded.push('+'),
            _ => encoded.push_str(&format!("%{byte:02X}")),
        }
    }
    encoded
}

/// The member's own request log.
///
/// The identity comes from the session, never from the query string, and the
/// read keeps the logical-request predicate, so the gateway's own selector
/// children never appear.
pub(in crate::server) async fn member_request_log_page(
    State(state): State<AppState>,
    Extension(session): Extension<crate::web_session::Principal>,
    Query(query): Query<RequestLogQuery>,
    headers: HeaderMap,
) -> Response {
    let csrf = crate::web_session::csrf_cookie_value(&headers)
        .filter(|token| crate::web_session::verify_csrf(&session, token))
        .unwrap_or_default();
    let public = public_member_page(&state, &session.role);
    let cursor = match (query.after.as_deref(), query.id) {
        (Some(after), Some(id)) => Some((after.to_owned(), id)),
        _ => None,
    };
    let mut rows = match crate::identity::recent_user_requests(
        &state.database,
        &session.user_id,
        REQUEST_LOG_PAGE_SIZE + 1,
        cursor,
    )
    .await
    {
        Ok(rows) => rows,
        Err(_) => {
            let reason = "Your request log could not be read right now.".to_owned();
            if public {
                let page = MemberPage {
                    title: "Request log",
                    description: "Your own requests, newest first.",
                    body: member_error_body(&reason),
                    active: "requests",
                    csrf: &csrf,
                    username: &session.username,
                };
                return public_session_html_response(
                    StatusCode::OK,
                    member_document(&state, &page).await,
                );
            }
            return html_response(console_page(
                &state,
                &session.role,
                "Request log",
                "my-account",
                &reason,
            ));
        }
    };
    let more = rows.len() > REQUEST_LOG_PAGE_SIZE;
    rows.truncate(REQUEST_LOG_PAGE_SIZE);
    let next = more
        .then(|| rows.last())
        .flatten()
        .map(|row| request_log_next_link(&row.started_at, row.id));
    if public {
        let body = request_log_body(&rows, next.as_deref());
        let page = MemberPage {
            title: "Request log",
            description: "Your own requests, newest first.",
            body,
            active: "requests",
            csrf: &csrf,
            username: &session.username,
        };
        return public_session_html_response(StatusCode::OK, member_document(&state, &page).await);
    }
    html_response(console_request_log_body(
        &state,
        &session.role,
        &rows,
        next.as_deref(),
    ))
}

/// The console's own view of the request log.
fn console_request_log_body(
    state: &AppState,
    role: &str,
    rows: &[crate::identity::UserRequestSummary],
    next: Option<&str>,
) -> String {
    let body = rows
        .iter()
        .map(|row| {
            format!(
                r#"<tr><td>{started}</td><td>{model}</td><td>{credential}</td><td>{status}</td><td>{code}</td><td>{error}</td><td>{cost}</td><td>{request_id}</td></tr>"#,
                started = html_escape(&row.started_at),
                model = html_escape(&row.model_id),
                credential = optional_text(row.credential_label.as_deref()),
                status = html_escape(&row.status),
                code = optional_count(row.status_code),
                error = optional_text(row.error_class.as_deref()),
                cost = format_microdollar_usd(row.cost_microdollars),
                request_id = optional_text(row.proxy_request_id.as_deref()),
            )
        })
        .collect::<String>();
    let next_link = next.map_or_else(String::new, |next| {
        format!(
            r#"<p><a href="{next}">Older requests</a></p>"#,
            next = html_escape(next)
        )
    });
    console_page(
        state,
        role,
        "Request log",
        "my-account",
        &format!(
            r#"{next_link}<div class="table-scroll" tabindex="0" role="region" aria-label="Your requests"><table class="data"><thead><tr><th>Started (UTC)</th><th>Model</th><th>Credential</th><th>Status</th><th>Code</th><th>Error class</th><th>Cost</th><th>Request id</th></tr></thead><tbody>{body}</tbody></table></div>{next_link}"#,
            next_link = next_link,
            body = body
        ),
    )
}

#[cfg(test)]
mod tests {
    use super::{
        ClientConfiguration, ClientTargetQuery, client_target_body, group_digits, optional_count,
        optional_money, overview_body, password_body, urlencode, usage_body,
    };
    use crate::{
        operations::integrations::Target,
        user_budget::{BudgetWindow, UserBudgetUsage},
    };
    use axum::{extract::Query, http::Uri};

    /// One target's configuration, for the chooser to hang its links on.
    fn configuration() -> ClientConfiguration {
        ClientConfiguration {
            target: Target::Codex,
            label: "Codex",
            client: "Codex",
            snippet: Some("base_url = \"https://gateway.example/v1\"\n".to_owned()),
        }
    }

    /// The identifiers the chooser must carry, and the query value each one
    /// encodes to.
    const RESERVED_IDENTIFIERS: [(&str, &str); 6] = [
        ("model&other", "model%26other"),
        ("model+plus", "model%2Bplus"),
        ("model#hash", "model%23hash"),
        ("model%percent", "model%25percent"),
        ("model with space", "model+with+space"),
        ("modèle-ünicode", "mod%C3%A8le-%C3%BCnicode"),
    ];

    #[test]
    fn the_model_chooser_encodes_its_query_value() {
        for (model, encoded) in RESERVED_IDENTIFIERS {
            let body = client_target_body(&configuration(), &[model.to_owned()], None);
            assert!(
                body.contains(&format!(
                    r#"href="/my-account/clients/codex?model={encoded}""#
                )),
                "the chooser carries the encoded model: {body}"
            );
            assert!(
                !body.contains(&format!("?model={model}")),
                "the chooser carries no raw model in its query: {body}"
            );
        }
    }

    #[test]
    fn the_server_decodes_the_choosers_query_value_back_to_the_model() {
        for (model, _) in RESERVED_IDENTIFIERS {
            let encoded = urlencode(model);
            let uri: Uri =
                format!("http://member.invalid/my-account/clients/codex?model={encoded}")
                    .parse()
                    .expect("the chooser's own link parses");
            let query = Query::<ClientTargetQuery>::try_from_uri(&uri)
                .expect("the server's own extractor reads the chooser's link");
            assert_eq!(
                query.0.model.as_deref(),
                Some(model),
                "the value the server decodes is the model the member chose"
            );
        }
    }

    #[test]
    fn member_counts_money_and_password_fields_keep_their_display_contract() {
        let overview = overview_body("maya", Some(1_234_567), 1_600_000, &[], &[]);
        assert!(overview.contains("<dd>1,234,567</dd>"), "{overview}");
        assert!(overview.contains("<dd>1,600,000</dd>"), "{overview}");
        assert_eq!(group_digits(1_234_567), "1,234,567");
        assert_eq!(optional_count(Some(1_234_567)), "1,234,567");
        assert_eq!(optional_count(None), "—");
        let money = optional_money(Some(1_234_567));
        assert_eq!(money, "1.234567 USD");
        assert!(!money.to_lowercase().contains("microdollar"), "{money}");

        let usage = usage_body(
            &[],
            &[UserBudgetUsage {
                model_id: "model-a".to_owned(),
                window: BudgetWindow::Day,
                window_start: "2026-11-14".to_owned(),
                request_count: 1,
                token_count: 1_234_567,
                cost_microdollars: 1_234_567,
                provider_reported_microdollars: 0,
                local_estimated_microdollars: 1_234_567,
                reservation_fallback_microdollars: 0,
                unknown_token_requests: 0,
                unknown_cost_requests: 0,
            }],
            &[],
            &[],
        );
        assert!(usage.contains("Estimated cost (USD)"), "{usage}");
        assert!(usage.contains("1.234567 USD"), "{usage}");
        assert!(!usage.to_lowercase().contains("microdollar"), "{usage}");

        let password = password_body("csrf-token", false);
        assert!(
            password.contains("Use at least 12 characters."),
            "{password}"
        );
        assert!(password.contains("aria-describedby=\"new-password-help\""));
        assert!(password.contains("class=\"form-field\""));
        assert!(!password.contains("confirm_password"));
    }
}
