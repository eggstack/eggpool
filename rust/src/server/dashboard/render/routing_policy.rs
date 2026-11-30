use super::*;

use std::collections::BTreeSet;

use crate::db::routing_policy::{ExposureMode, MetadataOverride, RoutingPolicyAuditRow};

/// Operator routing policy page.
///
/// The page states the precedence rule once, then shows every stored override
/// beside its revert action. Upstream facts stay on the model and account
/// pages; this surface owns only what the operator explicitly changed.
pub(in crate::server::dashboard) fn render_routing_policy(
    mode: ExposureMode,
    model_policy: &[(String, String, bool)],
    metadata: &[(String, Option<String>, MetadataOverride)],
    catalog_pairs: &[(String, String)],
    audit: &[RoutingPolicyAuditRow],
    csrf: &str,
) -> String {
    let csrf = html_escape(csrf);
    let selected = |value: ExposureMode| {
        if value == mode { " selected" } else { "" }
    };
    let mut providers = BTreeSet::new();
    let mut models = BTreeSet::new();
    for (provider_id, model_id) in catalog_pairs {
        providers.insert(provider_id.as_str());
        models.insert(model_id.as_str());
    }
    let provider_options = providers
        .iter()
        .map(|provider| format!("<option value=\"{}\"></option>", html_escape(provider)))
        .collect::<String>();
    let model_options = models
        .iter()
        .map(|model| format!("<option value=\"{}\"></option>", html_escape(model)))
        .collect::<String>();

    let policy_rows = if model_policy.is_empty() {
        "<tr><td colspan=\"4\">No provider-model overrides. Every pair inherits the catalog.</td></tr>"
            .to_owned()
    } else {
        model_policy
            .iter()
            .map(|(provider_id, model_id, enabled)| {
                let state = if *enabled { "Enabled" } else { "Disabled" };
                format!(
                    "<tr><th scope=\"row\">{}</th><td>{}</td><td>{state}</td><td>\
                     <form method=\"post\" action=\"/admin/routing/model-policy/remove\">\
                     <input type=\"hidden\" name=\"csrf\" value=\"{csrf}\">\
                     <input type=\"hidden\" name=\"provider\" value=\"{}\">\
                     <input type=\"hidden\" name=\"model\" value=\"{}\">\
                     <button type=\"submit\">Revert to catalog</button></form></td></tr>",
                    html_escape(provider_id),
                    html_escape(model_id),
                    html_escape(provider_id),
                    html_escape(model_id),
                )
            })
            .collect::<String>()
    };

    let metadata_rows = if metadata.is_empty() {
        "<tr><td colspan=\"6\">No metadata overrides. Every model inherits its upstream facts.</td></tr>"
            .to_owned()
    } else {
        metadata
            .iter()
            .map(|(model_id, provider_id, overlay)| {
                let scope = provider_id
                    .as_deref()
                    .map(html_escape)
                    .unwrap_or_else(|| "Global".to_owned());
                let provider_value = provider_id.clone().unwrap_or_default();
                let display = overlay
                    .display_name
                    .as_deref()
                    .map(html_escape)
                    .unwrap_or_else(|| "—".to_owned());
                let limit = |value: Option<u64>| {
                    value.map_or_else(|| "—".to_owned(), |value| value.to_string())
                };
                format!(
                    "<tr><th scope=\"row\">{}</th><td>{scope}</td><td>{display}</td>\
                     <td>{}</td><td>{}</td><td>\
                     <form method=\"post\" action=\"/admin/routing/metadata/remove\">\
                     <input type=\"hidden\" name=\"csrf\" value=\"{csrf}\">\
                     <input type=\"hidden\" name=\"model\" value=\"{}\">\
                     <input type=\"hidden\" name=\"provider\" value=\"{}\">\
                     <button type=\"submit\">Revert to upstream</button></form></td></tr>",
                    html_escape(model_id),
                    limit(overlay.context_tokens),
                    limit(overlay.output_tokens),
                    html_escape(model_id),
                    html_escape(&provider_value),
                )
            })
            .collect::<String>()
    };

    let audit_rows = if audit.is_empty() {
        "<tr><td colspan=\"5\">No policy changes recorded.</td></tr>".to_owned()
    } else {
        audit
            .iter()
            .map(|row| {
                format!(
                    "<tr><td>{}</td><td>{}</td><td>{}</td><td>{}</td><td>{}</td></tr>",
                    html_escape(&row.created_at),
                    html_escape(&row.actor_id),
                    html_escape(&row.action),
                    html_escape(&row.target_id),
                    row.detail.as_deref().map(html_escape).unwrap_or_default(),
                )
            })
            .collect::<String>()
    };

    format!(
        "<section class=\"panel\"><h1>Routing policy</h1>\
         <p>Configuration remains the baseline and upstream facts remain the default. \
         A saved row is an explicit override; reverting deletes the row and restores what \
         it inherited. Policy changes apply to the next request and never rewrite history.</p>\
         <form method=\"post\" action=\"/admin/routing/mode\">\
         <input type=\"hidden\" name=\"csrf\" value=\"{csrf}\">\
         <label>Exposure mode \
         <select name=\"mode\">\
         <option value=\"consolidated\"{c1}>Consolidated — canonical model names</option>\
         <option value=\"separate\"{c2}>Separate — provider-qualified model names</option>\
         </select></label>\
         <button type=\"submit\">Save mode</button></form></section>\
         <section class=\"panel\"><h2>Provider model policy</h2>\
         <p>A disabled pair is never selected for that model, whatever the catalog says.</p>\
         <form method=\"post\" action=\"/admin/routing/model-policy\">\
         <input type=\"hidden\" name=\"csrf\" value=\"{csrf}\">\
         <label>Provider <input name=\"provider\" list=\"policy-providers\" required></label>\
         <label>Model <input name=\"model\" list=\"policy-models\" required></label>\
         <label><input type=\"checkbox\" name=\"enabled\" value=\"1\" checked> Enabled</label>\
         <button type=\"submit\">Save decision</button></form>\
         <datalist id=\"policy-providers\">{provider_options}</datalist>\
         <datalist id=\"policy-models\">{model_options}</datalist>\
         <div class=\"table-scroll\" tabindex=\"0\" role=\"region\" aria-label=\"Provider model policy\">\
         {DASHBOARD_TABLE_OPEN}<thead><tr><th>Provider</th><th>Model</th><th>Decision</th><th>Action</th></tr></thead>\
         <tbody>{policy_rows}</tbody></table></div></section>\
         <section class=\"panel\"><h2>Model metadata</h2>\
         <p>Leave a field empty to inherit it. The provider scope wins over the global scope.</p>\
         <form method=\"post\" action=\"/admin/routing/metadata\">\
         <input type=\"hidden\" name=\"csrf\" value=\"{csrf}\">\
         <label>Model <input name=\"model\" list=\"policy-models\" required></label>\
         <label>Provider (optional) <input name=\"provider\" list=\"policy-providers\"></label>\
         <label>Display name <input name=\"display_name\"></label>\
         <label>Context tokens <input name=\"context_tokens\" inputmode=\"numeric\"></label>\
         <label>Input tokens <input name=\"input_tokens\" inputmode=\"numeric\"></label>\
         <label>Output tokens <input name=\"output_tokens\" inputmode=\"numeric\"></label>\
         <button type=\"submit\">Save metadata</button></form>\
         <div class=\"table-scroll\" tabindex=\"0\" role=\"region\" aria-label=\"Model metadata overrides\">\
         {DASHBOARD_TABLE_OPEN}<thead><tr><th>Model</th><th>Scope</th><th>Display name</th>\
         <th>Context</th><th>Output</th><th>Action</th></tr></thead>\
         <tbody>{metadata_rows}</tbody></table></div></section>\
         <section class=\"panel\"><h2>Recent policy changes</h2>\
         <div class=\"table-scroll\" tabindex=\"0\" role=\"region\" aria-label=\"Routing policy audit\">\
         {DASHBOARD_TABLE_OPEN}<thead><tr><th>UTC time</th><th>Actor</th><th>Action</th>\
         <th>Target</th><th>Scope</th></tr></thead><tbody>{audit_rows}</tbody></table></div></section>",
        c1 = selected(ExposureMode::Consolidated),
        c2 = selected(ExposureMode::Separate),
    )
}
#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn policy_page_escapes_identifiers_and_offers_revert() {
        let body = render_routing_policy(
            ExposureMode::Separate,
            &[("provider<script>".into(), "model<&>".into(), false)],
            &[],
            &[("provider<script>".into(), "model<&>".into())],
            &[],
            "csrf-token",
        );
        assert!(body.contains("provider&lt;script&gt;"));
        assert!(!body.contains("provider<script>"));
        assert!(body.contains("model&lt;&amp;&gt;"));
        assert!(body.contains("action=\"/admin/routing/model-policy/remove\""));
        assert!(body.contains("Separate — provider-qualified model names"));
        assert!(body.contains("selected"));
    }

    #[test]
    fn policy_page_reports_empty_state_without_rows() {
        let body =
            render_routing_policy(ExposureMode::Consolidated, &[], &[], &[], &[], "csrf-token");
        assert!(body.contains("No provider-model overrides"));
        assert!(body.contains("No metadata overrides"));
        assert!(body.contains("No policy changes recorded"));
    }
}
