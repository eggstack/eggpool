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
            &baseline.primary_color,
        ),
        text_input(
            "Accent color (#rrggbb)",
            "accent_color",
            state.accent_color.as_deref().unwrap_or(""),
            7,
            "text",
            &baseline.accent_color,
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
        r#"<section class="panel"><h1>Public site content</h1><p>Overrides are pre-filled from stored values. Empty an override to return to its inherited configured baseline. Content is plain text; the public site escapes it when rendered.</p><form method="post" action="/admin/site/state"><input type="hidden" name="csrf" value="{}"><p>{}</p><p>{fields}</p><button type="submit">Save site settings</button></form></section>"#,
        html_escape(csrf),
        switch_select(
            "Publish public statistics",
            "stats_enabled",
            state.stats_enabled
        ),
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
