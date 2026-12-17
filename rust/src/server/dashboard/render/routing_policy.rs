use super::*;

use std::collections::{BTreeMap, BTreeSet};

use crate::catalog::EffectiveModelLimits;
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
    effective_limits: &BTreeMap<(String, Option<String>), EffectiveModelLimits>,
    audit: &[RoutingPolicyAuditRow],
    csrf: &str,
) -> String {
    let csrf = html_escape(csrf);
    let selected = |value: ExposureMode| {
        if value == mode { " selected" } else { "" }
    };
    let mut providers = BTreeSet::new();
    let mut models = BTreeSet::new();
    // `catalog_pairs` follows the catalog producer's `(model_id, provider_id)`
    // order; swapping it fills each datalist with the other identifier.
    for (model_id, provider_id) in catalog_pairs {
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
        "<tr><td colspan=\"7\">No metadata overrides. Every model inherits its upstream facts.</td></tr>"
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
                let effective = effective_limits.get(&(model_id.clone(), provider_id.clone()));
                // Each stored field renders beside the value it departs from.
                // A row whose provider-model pair is not in the catalog says
                // "orphaned" instead of inventing a fact.
                let cell = |stored: Option<u64>, value: Option<u64>, source: &str| {
                    let stored = stored.map_or_else(|| "—".to_owned(), |value| value.to_string());
                    let inherited = match effective {
                        None => "orphaned".to_owned(),
                        Some(_) => match value {
                            Some(value) => format!("{value} ({})", html_escape(source)),
                            None => "no upstream value".to_owned(),
                        },
                    };
                    format!("<strong>{stored}</strong><br><small>{inherited}</small>")
                };
                let source = |field: fn(&EffectiveModelLimits) -> &String| {
                    effective.map_or("", |limits| field(limits).as_str())
                };
                format!(
                    "<tr><th scope=\"row\">{}</th><td>{scope}</td><td>{display}</td>\
                     <td>{}</td><td>{}</td><td>{}</td><td>\
                     <form method=\"post\" action=\"/admin/routing/metadata/remove\">\
                     <input type=\"hidden\" name=\"csrf\" value=\"{csrf}\">\
                     <input type=\"hidden\" name=\"model\" value=\"{}\">\
                     <input type=\"hidden\" name=\"provider\" value=\"{}\">\
                     <button type=\"submit\">Revert to upstream</button></form></td></tr>",
                    html_escape(model_id),
                    cell(
                        overlay.context_tokens,
                        effective.and_then(|limits| limits.context_tokens),
                        source(|limits| &limits.context_source),
                    ),
                    cell(
                        overlay.input_tokens,
                        effective.and_then(|limits| limits.input_tokens),
                        source(|limits| &limits.input_source),
                    ),
                    cell(
                        overlay.output_tokens,
                        effective.and_then(|limits| limits.output_tokens),
                        source(|limits| &limits.output_source),
                    ),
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
         <div class=\"form-field\"><label>Exposure mode</label>\
         <select name=\"mode\">\
         <option value=\"consolidated\"{c1}>Consolidated — canonical model names</option>\
         <option value=\"separate\"{c2}>Separate — provider-qualified model names</option>\
         </select></div>\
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
         <p>Leave a field empty to inherit it. The provider scope wins over the global scope. \
         The small line under each value is the effective upstream limit and where it came from.</p>\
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
         <th>Context</th><th>Input</th><th>Output</th><th>Action</th></tr></thead>\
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
            &[("model<&>".into(), "provider<script>".into())],
            &BTreeMap::new(),
            &[],
            "csrf-token",
        );
        assert!(body.contains("provider&lt;script&gt;"));
        assert!(!body.contains("provider<script>"));
        assert!(body.contains("model&lt;&amp;&gt;"));
        assert!(body.contains("action=\"/admin/routing/model-policy/remove\""));
        assert!(body.contains("<div class=\"form-field\"><label>Exposure mode</label>"));
        assert!(body.contains("</select></div>"));
        assert!(body.contains("Separate — provider-qualified model names"));
        assert!(body.contains("selected"));
    }

    #[test]
    fn policy_page_reports_empty_state_without_rows() {
        let body = render_routing_policy(
            ExposureMode::Consolidated,
            &[],
            &[],
            &[],
            &BTreeMap::new(),
            &[],
            "csrf-token",
        );
        assert!(body.contains("No provider-model overrides"));
        assert!(body.contains("No metadata overrides"));
        assert!(body.contains("No policy changes recorded"));
    }

    fn limits_fixture() -> EffectiveModelLimits {
        EffectiveModelLimits {
            context_tokens: Some(128_000),
            input_tokens: Some(120_000),
            output_tokens: Some(16_000),
            context_source: "upstream_metadata".into(),
            input_source: "upstream_metadata".into(),
            output_source: "static_config".into(),
            ..EffectiveModelLimits::default()
        }
    }

    #[test]
    fn metadata_row_renders_every_stored_field_with_its_upstream_source() {
        let overlay = MetadataOverride {
            display_name: Some("Friendly <name>".into()),
            context_tokens: Some(200_000),
            input_tokens: Some(180_000),
            output_tokens: Some(64_000),
        };
        let mut effective = BTreeMap::new();
        effective.insert(
            ("model<&>".to_owned(), Some("provider<script>".to_owned())),
            limits_fixture(),
        );
        let body = render_routing_policy(
            ExposureMode::Consolidated,
            &[],
            &[(
                "model<&>".to_owned(),
                Some("provider<script>".to_owned()),
                overlay,
            )],
            &[],
            &effective,
            &[],
            "csrf-token",
        );
        for expected in [
            "200000",
            "180000",
            "64000",
            "128000 (upstream_metadata)",
            "120000 (upstream_metadata)",
            "16000 (static_config)",
        ] {
            assert!(body.contains(expected), "missing {expected} in {body}");
        }
        assert!(body.contains("<th>Input</th>"), "the input column exists");
        assert!(body.contains("Friendly &lt;name&gt;"));
        assert!(!body.contains("model<&>"), "the model id is escaped");
        assert!(
            !body.contains("provider<script>"),
            "the provider scope is escaped"
        );
    }

    #[test]
    fn orphaned_metadata_row_says_orphaned_instead_of_inventing_a_value() {
        let overlay = MetadataOverride {
            context_tokens: Some(4096),
            ..MetadataOverride::default()
        };
        let body = render_routing_policy(
            ExposureMode::Consolidated,
            &[],
            &[(
                "gone-model".to_owned(),
                Some("gone-provider".to_owned()),
                overlay,
            )],
            &[],
            &BTreeMap::new(),
            &[],
            "csrf-token",
        );
        assert!(body.contains("orphaned"), "{body}");
        assert!(!body.contains("no upstream value"));
        assert!(body.contains("4096"), "the stored value still renders");
    }

    #[test]
    fn display_only_row_still_shows_the_inherited_limits_and_sources() {
        let overlay = MetadataOverride {
            display_name: Some("Renamed".into()),
            ..MetadataOverride::default()
        };
        let mut effective = BTreeMap::new();
        effective.insert(
            ("model-a".to_owned(), None),
            EffectiveModelLimits {
                context_tokens: Some(8_192),
                input_tokens: None,
                output_tokens: Some(1_024),
                context_source: "conservative".into(),
                output_source: "conservative".into(),
                ..EffectiveModelLimits::default()
            },
        );
        let body = render_routing_policy(
            ExposureMode::Consolidated,
            &[],
            &[("model-a".to_owned(), None, overlay)],
            &[],
            &effective,
            &[],
            "csrf-token",
        );
        assert!(body.contains("8192 (conservative)"), "{body}");
        assert!(body.contains("1024 (conservative)"));
        assert!(
            body.contains("no upstream value"),
            "a field with no upstream fact says so instead of claiming one"
        );
    }

    #[test]
    fn datalists_hold_provider_ids_and_model_ids_not_the_swapped_order() {
        let body = render_routing_policy(
            ExposureMode::Separate,
            &[],
            &[],
            &[("model-a".to_owned(), "provider-a".to_owned())],
            &BTreeMap::new(),
            &[],
            "csrf-token",
        );
        assert!(
            body.contains(
                "<datalist id=\"policy-providers\"><option value=\"provider-a\"></option></datalist>"
            ),
            "{body}"
        );
        assert!(
            body.contains(
                "<datalist id=\"policy-models\"><option value=\"model-a\"></option></datalist>"
            ),
            "{body}"
        );
    }
}
