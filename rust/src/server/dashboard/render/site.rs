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
        r#"<label>{} (max {} characters) <input type="{}" name="{}" value="{}" maxlength="{}" placeholder="{}"></label><small>Inherited baseline: {}</small>"#,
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
        r#"<label>{} (max {} characters) <textarea name="{}" maxlength="{}" rows="5">{}</textarea></label><small>Inherited baseline: {}</small>"#,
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
        r#"<label>Public site theme <select name="theme">{}</select></label><small>Rendered palette: {}.</small>"#,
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
            "Privacy URL (absolute http(s) URL)",
            "privacy_url",
            state.privacy_url.as_deref().unwrap_or(""),
            2_048,
            "url",
            &baseline.privacy_url,
        ),
    ]
    .join("<p>");
    let instance = format!(
        r#"<section class="panel"><h1>Public site content</h1><p>Overrides are pre-filled from stored values. Empty an override to return to its inherited configured baseline. Content is plain text; the public site escapes it when rendered.</p><form method="post" action="/admin/site/state"><input type="hidden" name="csrf" value="{}"><p>{}</p><p>{}</p><p>{fields}</p><button type="submit">Save site settings</button></form></section>"#,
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
        page_editors.push_str(&format!(
            r#"<section class="panel"><h3>{}</h3><form method="post" action="/admin/site/page"><input type="hidden" name="csrf" value="{}"><input type="hidden" name="slug" value="{}"><p>{fields}</p><p>{}</p><button type="submit">Save page</button></form></section>"#,
            html_escape(slug),
            html_escape(csrf),
            html_escape(slug),
            switch_select("Enabled", "enabled", enabled),
        ));
    }
    format!("{instance}<section><h2>Pages</h2>{page_editors}</section>")
}
