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
    dashboard::{format_microdollar_usd, html_escape},
    public_site::{
        FALLBACK_FAVICON_DIGEST, SiteContent, brand_sprite, public_navigation_row, render_footer,
        site_content,
    },
};
use crate::{
    identity::CredentialSummary,
    instance_budget::InstanceBudgetRule,
    public_site::SITE_CSS,
    theme::{PublicPaletteOverrides, public_palette, public_palette_css},
    user_budget::{
        BudgetWindow, USAGE_ROW_CAP, UserBudgetAllowance, UserBudgetRule, UserBudgetUsage,
    },
};

/// The member's own destinations, in the order a member reads them.
///
/// The overview comes first because a sign-in lands there, and the password
/// page comes last because it is the least frequent. The paths are the
/// member routes the router already mounts; this list names them for the
/// member's navigation and nothing else.
pub(in crate::server) const MEMBER_DESTINATIONS: [(&str, &str, &str); 5] = [
    ("overview", "/account/landing", "Overview"),
    ("account", "/my-account", "Account"),
    ("models", "/my-account/models", "My models"),
    ("usage", "/usage", "Usage"),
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
    let head = columns
        .iter()
        .map(|column| format!("<th>{}</th>", html_escape(column)))
        .collect::<String>();
    format!(
        r#"<div class="site-table-wrap" tabindex="0" role="region" aria-label="{label}"><table><thead><tr>{head}</tr></thead><tbody>{rows}</tbody></table></div>"#,
        label = html_escape(label),
        head = head,
        rows = rows,
    )
}

/// A scrollable table, or the empty state when the member has no rows.
fn table_or_empty(label: &str, columns: &[&str], rows: &str, empty: &str) -> String {
    if rows.is_empty() {
        return format!(r#"<p role="status">{}</p>"#, html_escape(empty));
    }
    table(label, columns, rows)
}

/// A count, or the dash that means the member has no such bound.
fn optional_count(value: Option<i64>) -> String {
    value.map_or_else(|| "\u{2014}".to_owned(), |value| value.to_string())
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
<label>Current password <input type="password" name="current_password" autocomplete="current-password" required></label>
<label>New password <input type="password" name="new_password" autocomplete="new-password" minlength="12" maxlength="1024" required></label>
<input type="hidden" name="csrf" value="{csrf}">
<button type="submit">Change password</button>
</form>"#,
                csrf = html_escape(csrf)
            ),
        ),
    )
}

/// The member's models page.
pub(in crate::server) fn models_body(models: &[String], explanation: &str) -> String {
    let list = if models.is_empty() {
        r#"<p role="status">No models are available to your account right now.</p>"#.to_owned()
    } else {
        let items = models
            .iter()
            .map(|model| format!("<li>{}</li>", html_escape(model)))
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
        models = models.map_or_else(|| "\u{2014}".to_owned(), |value| value.to_string()),
        credentials = credentials,
        requests = requests.map_or_else(|| "\u{2014}".to_owned(), |value| value.to_string()),
        tokens = tokens.map_or_else(|| "\u{2014}".to_owned(), |value| value.to_string()),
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
                    "Microdollars left",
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
                row.request_count,
                row.token_count,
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
            "Your own requests, tokens, and remaining allowance. Token and microdollar figures are usage estimates; estimated USD is not an invoice.",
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
                    "Max microdollars",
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
                    "Estimated microdollars",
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
                    "Microdollar ceiling",
                    "Microdollars remaining",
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
                    "Max microdollars",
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
