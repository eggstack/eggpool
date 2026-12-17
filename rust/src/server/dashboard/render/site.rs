use super::*;

fn baseline_hint(value: &str) -> &str {
    if value.is_empty() {
        "No configured baseline (empty)."
    } else {
        value
    }
}

fn text_input(
    label: &str,
    name: &str,
    value: &str,
    max: usize,
    input_type: &str,
    baseline: &str,
) -> String {
    format!(
        r#"<div class="form-field"><label>{} (max {} characters) <input type="{}" name="{}" value="{}" maxlength="{}" placeholder="{}"></label><p class="field-help">Inherited baseline: {}</p></div>"#,
        html_escape(label),
        max,
        html_escape(input_type),
        html_escape(name),
        html_escape(value),
        max,
        html_escape(baseline_hint(baseline)),
        html_escape(baseline_hint(baseline)),
    )
}

fn text_area(label: &str, name: &str, value: &str, max: usize, baseline: &str) -> String {
    format!(
        r#"<div class="form-field"><label>{} (max {} characters) <textarea name="{}" maxlength="{}" rows="5">{}</textarea></label><p class="field-help">Inherited baseline: {}</p></div>"#,
        html_escape(label),
        max,
        html_escape(name),
        max,
        html_escape(value),
        html_escape(baseline_hint(baseline)),
    )
}

/// The public site's theme picker.
///
/// The catalogue is the same one the console's own theme picker offers, so an
/// operator picks a theme the product already ships. The inheritance entry is
/// explicit, and the effective theme is named so the operator can see which
/// theme is in force.
fn theme_select(stored: &str, effective_theme: &str) -> String {
    let stored = stored.trim();
    let mut options = String::new();
    let default_selected = if stored.is_empty() { " selected" } else { "" };
    options.push_str(&format!(
        r#"<option value=""{}>Public default</option>"#,
        default_selected
    ));
    let console_selected = if stored == crate::theme::PUBLIC_CONSOLE_THEME_ALIAS {
        " selected"
    } else {
        ""
    };
    options.push_str(&format!(
        r#"<option value="{}"{}>Match the console theme</option>"#,
        crate::theme::PUBLIC_CONSOLE_THEME_ALIAS,
        console_selected
    ));
    for name in crate::theme::THEME_NAMES {
        let selected = if *name == stored { " selected" } else { "" };
        options.push_str(&format!(
            r#"<option value="{}"{}>{}</option>"#,
            html_escape(name),
            selected,
            html_escape(name)
        ));
    }
    // A stored name that is not in the catalogue stays visible, so the
    // operator can see it and clear it rather than losing it silently.
    if !stored.is_empty()
        && stored != crate::theme::PUBLIC_CONSOLE_THEME_ALIAS
        && !crate::theme::THEME_NAMES.contains(&stored)
    {
        options.push_str(&format!(
            r#"<option value="{}" selected>{} (unavailable)</option>"#,
            html_escape(stored),
            html_escape(stored)
        ));
    }
    // The hint names the palette that actually renders, not the stored value,
    // because "Public default" is a name an operator cannot look up.
    let rendered = if effective_theme == crate::theme::PUBLIC_DEFAULT_PALETTE {
        "the code-owned public default"
    } else {
        effective_theme
    };
    format!(
        r#"<div class="form-field"><label>Public site theme <select name="theme">{}</select></label><p class="field-help">Rendered palette: {}.</p></div>"#,
        options,
        html_escape(rendered)
    )
}

fn switch_select(label: &str, name: &str, enabled: bool) -> String {
    let off_selected = if enabled { "" } else { " selected" };
    let on_selected = if enabled { " selected" } else { "" };
    format!(
        r#"<label>{} <select name="{}"><option value="0"{}>Off</option><option value="1"{}>On</option></select></label>"#,
        html_escape(label),
        html_escape(name),
        off_selected,
        on_selected,
    )
}

/// The editor's own fields for one operator page.
///
/// The body is a Markdown textarea, so an operator writes the page the way
/// they would write a document rather than the way they would fill in a
/// marketing field. Every field carries the bound the store enforces, so
/// the browser refuses an over-long value before the write does.
fn markdown_page_fields(
    title: &str,
    summary: &str,
    body: &str,
    enabled: bool,
    in_nav: bool,
    nav_position: i64,
) -> String {
    format!(
        r#"<div class="form-stack"><div class="form-field"><label>Title <input name="title" maxlength="120" value="{title}"></label></div><div class="form-field"><label>Summary <input name="summary" maxlength="300" value="{summary}"></label></div><div class="form-field"><label>Body (Markdown, at most 20000 characters) <textarea name="body" maxlength="20000" rows="14">{body}</textarea></label></div><div class="form-field"><label>Navigation position <input type="number" name="nav_position" min="0" max="1000" value="{nav_position}"></label></div><div class="form-field">{enabled}</div><div class="form-field">{in_nav}</div></div>"#,
        title = html_escape(title),
        summary = html_escape(summary),
        body = html_escape(body),
        nav_position = nav_position,
        enabled = switch_select("Published", "enabled", enabled),
        in_nav = switch_select("In the navigation", "in_nav", in_nav),
    )
}

/// The console's editor for the operator's own public pages.
///
/// The list carries each page's flags and the path it is served at, and the
/// create form is the same shape as the editor, so an operator learns one
/// form rather than two.
pub(in crate::server::dashboard) fn render_site_pages_admin(
    pages: &[crate::public_site_content::MarkdownPageSummary],
    csrf: &str,
) -> String {
    let mut rows = String::new();
    for page in pages {
        rows.push_str(&format!(
            r#"<tr><td><code>{slug}</code></td><td>{title}</td><td>{state}</td><td>{navigation}</td><td>{position}</td><td><code>/site/pages/{slug}</code></td><td><a href="/admin/site/pages/edit?slug={slug}">Edit</a><form method="post" action="/admin/site/pages/delete"><input type="hidden" name="csrf" value="{csrf}"><input type="hidden" name="slug" value="{slug}"><button type="submit">Delete</button></form></td></tr>"#,
            slug = html_escape(&page.slug),
            title = html_escape(&page.title),
            state = if page.enabled { "Published" } else { "Withdrawn" },
            navigation = if page.in_nav {
                "In the navigation"
            } else {
                "Not in the navigation"
            },
            position = page.nav_position,
            csrf = html_escape(csrf),
        ));
    }
    let list = if pages.is_empty() {
        "<p>No pages yet.</p>".to_owned()
    } else {
        format!(
            r#"<div class="table-scroll" tabindex="0" role="region" aria-label="Public pages">{DASHBOARD_TABLE_OPEN}<thead><tr><th>Slug</th><th>Title</th><th>State</th><th>Navigation</th><th>Position</th><th>Public path</th><th>Actions</th></tr></thead><tbody>{rows}</tbody></table></div>"#
        )
    };
    let create = format!(
        r#"<section class="panel"><h2>New page</h2><p>A page is served at <code>/site/pages/&lt;slug&gt;</code>. The body is Markdown: headings, paragraphs, fenced code blocks, lists, quotes, rules, and pipe tables, with bold, italic, code, links, and images. Raw HTML is escaped rather than rendered, and a link to another site must be an absolute <code>http</code>, <code>https</code>, or <code>mailto</code> address. The preview opens the page as a visitor would see it.</p><form method="post" action="/admin/site/pages/save"><input type="hidden" name="csrf" value="{csrf}"><label>Slug <input name="slug" maxlength="64" required placeholder="migration-guide"></label><label>Title <input name="title" maxlength="120"></label><label>Summary <input name="summary" maxlength="300"></label><label>Body (Markdown, at most 20000 characters) <textarea name="body" maxlength="20000" rows="14"></textarea></label><label>Navigation position <input type="number" name="nav_position" min="0" max="1000" value="1000"></label><p>{enabled}{in_nav}</p><p><button type="submit">Create page</button> <button type="submit" formaction="/admin/site/pages/preview" target="_blank" rel="noopener">Preview draft</button></p></form></section>"#,
        csrf = html_escape(csrf),
        enabled = switch_select("Published", "enabled", true),
        in_nav = switch_select("In the navigation", "in_nav", false),
    );
    format!(
        r#"<section class="panel"><h1>Public pages</h1><p>These pages are yours. They are served on the public surface under the same rules as the rest of it, and a published page appears in the footer and in the sitemap.</p></section><section class="panel"><h2>Pages</h2>{list}</section>{create}"#
    )
}

/// The console's editor for one operator page.
///
/// The slug is fixed here: a page's path is its identity, and renaming a
/// page would be a different page rather than a renamed one.
pub(in crate::server::dashboard) fn render_site_page_editor(
    page: &crate::public_site_content::MarkdownPage,
    csrf: &str,
) -> String {
    let fields = markdown_page_fields(
        &page.title,
        &page.summary,
        &page.body,
        page.enabled,
        page.in_nav,
        page.nav_position,
    );
    format!(
        r#"<section class="panel"><h1>Edit page</h1><p>Slug: <code>{slug}</code>. Public path: <code>/site/pages/{slug}</code>.</p><form method="post" action="/admin/site/pages/save"><input type="hidden" name="csrf" value="{csrf}"><input type="hidden" name="slug" value="{slug}">{fields}<p><button type="submit">Save page</button> <button type="submit" formaction="/admin/site/pages/preview" target="_blank" rel="noopener">Preview draft</button></p></form><form method="post" action="/admin/site/pages/delete"><input type="hidden" name="csrf" value="{csrf}"><input type="hidden" name="slug" value="{slug}"><button type="submit">Delete page</button></form><p><a href="/admin/site/pages">Back to public pages</a></p></section>"#,
        slug = html_escape(&page.slug),
        csrf = html_escape(csrf),
        fields = fields,
    )
}

pub(in crate::server::dashboard) fn render_site_admin(
    state: &crate::public_site_content::PublicSiteState,
    pages: &[crate::public_site_content::PublicSitePage],
    baseline: &crate::public_site::PublicSiteBranding,
    baselines: &crate::theme::PublicPalette,
    effective_theme: &str,
    csrf: &str,
) -> String {
    let fields = [
        text_input(
            "Currency label",
            "currency_label",
            state.currency_label.as_deref().unwrap_or(""),
            8,
            "text",
            "No configured currency label.",
        ),
        text_input(
            "Brand name",
            "brand_name",
            state.brand_name.as_deref().unwrap_or(""),
            120,
            "text",
            &baseline.brand_name,
        ),
        text_input(
            "Tagline",
            "tagline",
            state.tagline.as_deref().unwrap_or(""),
            200,
            "text",
            &baseline.tagline,
        ),
        text_area(
            "Intro",
            "intro",
            state.intro.as_deref().unwrap_or(""),
            2_000,
            &baseline.intro,
        ),
        text_area(
            "Pricing copy",
            "pricing_copy",
            state.pricing_copy.as_deref().unwrap_or(""),
            4_000,
            &baseline.pricing_copy,
        ),
        text_input(
            "Primary color (#rrggbb)",
            "primary_color",
            state.primary_color.as_deref().unwrap_or(""),
            7,
            "text",
            &baselines.primary,
        ),
        text_input(
            "Accent color (#rrggbb)",
            "accent_color",
            state.accent_color.as_deref().unwrap_or(""),
            7,
            "text",
            &baselines.accent,
        ),
        text_input(
            "Page color (#rrggbb)",
            "page_color",
            state.page_color.as_deref().unwrap_or(""),
            7,
            "text",
            &baselines.page,
        ),
        text_input(
            "Surface color (#rrggbb)",
            "surface_color",
            state.surface_color.as_deref().unwrap_or(""),
            7,
            "text",
            &baselines.surface,
        ),
        text_input(
            "Tinted surface color (#rrggbb)",
            "surface_alt_color",
            state.surface_alt_color.as_deref().unwrap_or(""),
            7,
            "text",
            &baselines.surface_alt,
        ),
        text_input(
            "Text color (#rrggbb)",
            "text_color",
            state.text_color.as_deref().unwrap_or(""),
            7,
            "text",
            &baselines.text,
        ),
        text_input(
            "Muted text color (#rrggbb)",
            "muted_color",
            state.muted_color.as_deref().unwrap_or(""),
            7,
            "text",
            &baselines.muted,
        ),
        text_input(
            "Border color (#rrggbb)",
            "border_color",
            state.border_color.as_deref().unwrap_or(""),
            7,
            "text",
            &baselines.border,
        ),
        text_input(
            "Terms URL (absolute http(s) URL)",
            "terms_url",
            state.terms_url.as_deref().unwrap_or(""),
            2_048,
            "url",
            &baseline.terms_url,
        ),
        text_input(
            "Support contact (email address or absolute http(s) URL)",
            "support_contact",
            state.support_contact.as_deref().unwrap_or(""),
            2_048,
            "text",
            "",
        ),
        text_input(
            "Privacy URL (absolute http(s) URL)",
            "privacy_url",
            state.privacy_url.as_deref().unwrap_or(""),
            2_048,
            "url",
            &baseline.privacy_url,
        ),
    ]
    .join("");
    let instance = format!(
        r#"<section class="panel"><h1>Public site content</h1><p>Overrides are pre-filled from stored values. Empty an override to return to its inherited configured baseline. Content is plain text; the public site escapes it when rendered.</p><form method="post" action="/admin/site/state"><input type="hidden" name="csrf" value="{}"><div class="form-stack"><div class="form-field">{}</div>{}{fields}</div><button type="submit">Save site settings</button></form></section>"#,
        html_escape(csrf),
        switch_select(
            "Publish public statistics",
            "stats_enabled",
            state.stats_enabled
        ),
        theme_select(state.theme.as_deref().unwrap_or_default(), effective_theme),
    );
    let mut page_editors = String::new();
    for slug in crate::public_site_content::PAGE_SLUGS {
        let page = pages.iter().find(|page| page.slug == slug);
        let title = page.map(|page| page.title.as_str()).unwrap_or("");
        let subtitle = page.map(|page| page.subtitle.as_str()).unwrap_or("");
        let body = page.map(|page| page.body.as_str()).unwrap_or("");
        let enabled = page.is_some_and(|page| page.enabled);
        let defaults = crate::public_site_content::default_page(slug);
        let title_baseline = defaults
            .as_ref()
            .map(|page| page.title.as_str())
            .unwrap_or("");
        let subtitle_baseline = defaults
            .as_ref()
            .map(|page| page.subtitle.as_str())
            .unwrap_or("");
        let body_baseline = defaults
            .as_ref()
            .map(|page| page.body.as_str())
            .unwrap_or("");
        let fields = [
            text_input("Page title", "title", title, 120, "text", title_baseline),
            text_input(
                "Subtitle",
                "subtitle",
                subtitle,
                300,
                "text",
                subtitle_baseline,
            ),
            text_area("Body", "body", body, 4_000, body_baseline),
        ]
        .join("<p>");
        let label = if title.is_empty() {
            html_escape(slug)
        } else {
            format!("{} — {}", html_escape(slug), html_escape(title))
        };
        let state = if enabled { "published" } else { "unpublished" };
        page_editors.push_str(&format!(
            r#"<details class="advanced-details"><summary>{label} ({state})</summary><div class="advanced-body"><form method="post" action="/admin/site/page"><input type="hidden" name="csrf" value="{}"><input type="hidden" name="slug" value="{}">{fields}<div class="form-field">{}</div><p><button type="submit">Save page</button></p></form></div></details>"#,
            html_escape(csrf),
            html_escape(slug),
            switch_select("Enabled", "enabled", enabled),
        ));
    }
    format!("{instance}<section><h2>Pages</h2>{page_editors}</section>")
}
