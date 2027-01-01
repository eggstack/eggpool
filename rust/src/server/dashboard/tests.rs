use std::{fs, path::PathBuf};

use super::html_escape;
use crate::server::middleware::{is_loopback_host, valid_key_shape, verify_api_key};
use axum::http::{HeaderMap, HeaderValue};
use serde::Deserialize;
use sha2::{Digest, Sha256};

const RENDER_MODULE_SOURCES: [&str; 9] = [
    include_str!("render/mod.rs"),
    include_str!("render/layout.rs"),
    include_str!("render/overview.rs"),
    include_str!("render/accounts.rs"),
    include_str!("render/models.rs"),
    include_str!("render/telemetry.rs"),
    include_str!("render/diagnostics.rs"),
    include_str!("render/runtime.rs"),
    include_str!("render/cache.rs"),
];

#[test]
fn page_renderers_do_not_acquire_runtime_or_database_authority() {
    for source in RENDER_MODULE_SOURCES {
        assert!(!source.contains("DashboardRepository"));
        assert!(!source.contains("UsageRollupRepository"));
        assert!(!source.contains("AppState"));
        assert!(!source.contains(".await"));
    }
}

#[derive(Debug, Deserialize)]
struct AssetRecord {
    path: String,
    sha256: String,
}

#[test]
fn escape_covers_markup_and_quotes() {
    assert_eq!(
        html_escape("</script> & \" '"),
        "&lt;/script&gt; &amp; &quot; &#x27;"
    );
}

#[test]
fn runtime_age_uses_bounded_human_units() {
    assert_eq!(super::format_runtime_age(std::time::Duration::ZERO), "<1s");
    assert_eq!(
        super::format_runtime_age(std::time::Duration::from_secs(3_661)),
        "1h1m"
    );
}

#[test]
fn runtime_host_platform_label_is_stable_and_nonempty() {
    let label = super::host_platform_label();
    assert!(label.contains('-'));
    assert!(!label.contains(std::path::MAIN_SEPARATOR));
}

#[test]
fn load_average_summary_is_bounded_and_never_spawns_a_process() {
    let summary = super::load_average_summary();
    assert!(!summary.is_empty());
    #[cfg(not(target_os = "linux"))]
    assert_eq!(summary, "load average unavailable");
    #[cfg(target_os = "linux")]
    assert!(summary == "load average unavailable" || summary.ends_with(" CPUs"));
}

#[test]
fn theme_variables_match_dashboard_translation_contract() {
    let css = super::theme_variables("Catppuccin Latte");
    for declaration in [
        "--page-bg: #DCE0E8;",
        "--topbar-border: #9CA0B0;",
        "--nav-text: #6C6F85;",
        "--button-border: #cacdd6;",
        "--link-color-hover: #0951df;",
        "--tag-success-bg: #c4d6cb;",
        "--heatmap-3: #2c6f1e;",
    ] {
        assert!(css.contains(declaration), "missing {declaration}");
    }
    assert_eq!(css.matches("--").count(), 52);
}

#[test]
fn every_selectable_theme_resolves_to_a_full_variable_set() {
    // `default` is the first entry in the theme picker but has no TOML of its
    // own. It used to serve an empty stylesheet, and because dashboard.css
    // declares no custom properties of its own that left the whole page
    // unstyled (and the SVG watermark on its initial fill).
    for name in super::THEME_NAMES {
        let css = super::theme_variables(name);
        assert!(
            css.starts_with(":root {"),
            "theme {name:?} produced no :root block"
        );
        assert!(
            css.contains("--page-bg:")
                && css.contains("--card-bg:")
                && css.contains("--page-text:"),
            "theme {name:?} is missing a core variable"
        );
    }
    assert_eq!(
        super::theme_variables("default"),
        super::theme_variables(super::DEFAULT_THEME),
        "the `default` alias must match the configured default theme"
    );
    // A theme name outside the allowlist must still resolve rather than
    // degrade to an unstyled page.
    assert_eq!(super::selected_theme("not-a-theme"), super::DEFAULT_THEME);
}

#[test]
fn shell_navigation_only_ever_links_real_periods() {
    // The shell used to substitute sentinel values ("runtime", "recent") for
    // the period, which every page rejected with 400 — so on /runtime and
    // /traces all 13 nav links, the logo, and the theme selector were dead.
    for active_nav in ["runtime", "traces", "overview", "accounts"] {
        let html = super::render::render_dashboard_layout(
            "Page",
            active_nav,
            "24h",
            "Nord",
            15,
            "<p>body</p>".to_owned(),
            false,
            "",
        );
        // No non-canonical period token may appear in any generated link.
        for bad in ["period=runtime", "period=recent"] {
            assert!(
                !html.contains(bad),
                "{active_nav} shell emitted a rejected period token: {bad}"
            );
        }
        assert!(html.contains("period=24h"));
    }
}

#[test]
fn traces_form_submits_a_canonical_period() {
    // The traces page passed "recent" as the period argument, which landed in
    // the limit form's hidden input and the period selector, so Apply always
    // returned 400.
    let html = super::render_traces_page(&crate::db::DashboardData::default(), "24h", "Nord", 50);
    assert!(html.contains("name=\"period\" value=\"24h\""));
    assert!(!html.contains("value=\"recent\""));
    assert!(html.contains("<option value=\"24h\" selected=\"selected\">"));
}

#[test]
fn timeseries_chart_contract_uses_a_canvas_even_without_rows() {
    let empty = serde_json::json!({
        "bucket": "hour",
        "group_by": "provider_model",
        "metric": "requests",
        "limit": 12,
        "source": "empty",
        "degraded_reason": "rollup_empty",
        "buckets": [],
        "series": [],
        "points": [],
        "bucket_totals": [],
    });
    let html = super::render_timeseries_page(
        &crate::db::DashboardData::default(),
        "24h",
        "default",
        &empty,
        None,
        None,
    );
    assert!(html.contains("class=\"chart-container\""));
    assert!(html.contains("data-timeseries-controls"));
    assert!(html.contains("class=\"grouped-timeseries-chart\""));
    assert!(html.contains("class=\"grouped-timeseries-data\""));
    assert!(html.contains("Aggregate per bucket"));
    assert!(!html.contains("<section class=\"panel\" id=\"timeseries-chart\""));
}

#[test]
fn timeseries_filters_reflect_the_submitted_account_and_model() {
    let empty = serde_json::json!({
        "bucket": "hour",
        "group_by": "provider_model",
        "metric": "requests",
        "limit": 12,
        "source": "empty",
        "degraded_reason": "rollup_empty",
        "buckets": [],
        "series": [],
        "points": [],
        "bucket_totals": [],
    });
    let html = super::render_timeseries_page(
        &crate::db::DashboardData::default(),
        "24h",
        "Nord",
        &empty,
        Some("account-b"),
        Some("vendor/model"),
    );
    assert!(
        html.contains("data-account=\"account-b\" data-model=\"vendor/model\""),
        "{html}"
    );
    assert!(
        html.contains("<option value=\"account-b\" selected=\"selected\">account-b</option>"),
        "{html}"
    );
    assert!(
        html.contains("<option value=\"vendor/model\" selected=\"selected\">vendor/model</option>"),
        "{html}"
    );
    assert!(
        html.contains("<input type=\"hidden\" name=\"account\" value=\"account-b\">"),
        "{html}"
    );
    assert!(
        html.contains("<input type=\"hidden\" name=\"model\" value=\"vendor/model\">"),
        "{html}"
    );
    assert!(
        !html.contains("<option value=\"\" selected>(any account)</option>"),
        "{html}"
    );
    assert!(
        !html.contains("<option value=\"\" selected>(any model)</option>"),
        "{html}"
    );

    let default_html = super::render_timeseries_page(
        &crate::db::DashboardData::default(),
        "24h",
        "Nord",
        &empty,
        None,
        None,
    );
    assert!(
        default_html.contains("<option value=\"\" selected>(any account)</option>"),
        "{default_html}"
    );
    assert!(
        default_html.contains("<option value=\"\" selected>(any model)</option>"),
        "{default_html}"
    );
    assert!(
        default_html.contains("data-account=\"\" data-model=\"\""),
        "{default_html}"
    );
}

#[test]
fn reliability_chart_labels_attempt_outcomes_truthfully() {
    let html =
        super::render_reliability_page(&crate::db::DashboardData::default(), "24h", "default");
    assert!(html.contains("<h3>Attempts by outcome</h3>"), "{html}");
    assert!(
        html.contains(
            "aria-label=\"Success, retry, and failed attempt counts over the selected period\""
        ),
        "{html}"
    );
    assert!(!html.contains("Attempts by provider"), "{html}");
}

#[test]
fn model_catalog_status_does_not_use_usage_as_availability() {
    let mut data = crate::db::DashboardData::default();
    data.models.push(crate::db::DashboardModelRow {
        model_id: "vendor/model".into(),
        provider_id: "provider".into(),
        resolution_status: "unresolved".into(),
        requests: 18,
        errors: 0,
        cost_microdollars: 0,
        input_tokens: 0,
        output_tokens: 0,
        avg_latency_ms: 0.0,
        ttft_requests: 0,
        avg_ttft_ms: 0.0,
        exact_count: 0,
        derived_count: 0,
        partial_count: 0,
        estimated_count: 0,
        unknown_count: 0,
        provider_reported_count: 0,
        estimated_cost_fraction: 0.0,
        cache_read_ratio: None,
        cache_write_ratio: None,
        reasoning_output_ratio: None,
        avg_cost_per_request: None,
        avg_cost_per_1k_tokens: None,
    });
    let provider_priorities = std::collections::BTreeMap::from([("provider".to_owned(), 17)]);
    let html = super::render_models_page(
        &data,
        "24h",
        "Nord",
        &[],
        super::ModelInfoLifecycleView::default(),
        &super::ModelFilters::default(),
        &provider_priorities,
    );
    assert!(html.contains("pill-configured\">configured"));
    assert!(html.contains("href=\"/models/vendor%2Fmodel?theme=Nord\""));
    assert!(html.contains("No model info available"));
    assert!(html.contains("<td data-priority=\"3\">17</td>"));
    let html = super::render_models_page(
        &data,
        "24h",
        "Nord",
        &[],
        super::ModelInfoLifecycleView::default(),
        &super::ModelFilters {
            availability: Some("available".into()),
            ..super::ModelFilters::default()
        },
        &std::collections::BTreeMap::new(),
    );
    assert!(html.contains("No models match the selected filters."));
}

#[test]
fn model_detail_uses_canonical_info_and_escapes_values() {
    let info = serde_json::json!({
        "status": "fresh",
        "summary": "<script>bad()</script>",
        "sparse": true,
        "last_seen_at": "2026-09-01T00:00:00Z",
        "last_refreshed_at": "2026-09-01T00:00:00Z",
        "next_refresh_at": "2026-10-03T00:00:00Z",
        "provenance": {"sources": {"<catalog>": {"source": "<catalog>"}}, "reconciled_at": "2026-09-01T00:00:00Z"},
        "conflicts": {"family": {"sources": {"source<&": "value<&"}, "selected": "<selected>", "reason": "<reason>"}},
        "detail": {
            "display_name": "<display>",
            "providers": ["provider<&"],
            "limits": {"effective_context": 32000, "external_output": 4096},
            "modalities": ["text", "image"],
            "supports_tools": true,
            "family": "<family>",
            "license": "MIT",
            "release_date": "2026-01-01",
            "external_ids": {"source<&": "id<&"},
            "benchmarks": [{"name": "Artificial Analysis Intelligence", "score": 42.5, "source": "artificial_analysis", "observed_at": "2026-09-01T00:00:00Z"}],
            "huggingface_metadata": {"downloads": 10, "tags": ["safe", "<tag>"]}
        }
    });
    let html = super::render_model_detail(
        "model",
        Some(&info),
        &[],
        None,
        false,
        super::ModelInfoLifecycleView::default(),
    );
    assert!(html.contains("&lt;script&gt;bad()&lt;/script&gt;"));
    assert!(!html.contains("<script>bad()</script>"));
    assert!(html.contains("32,000"));
    for section in [
        "Summary",
        "Provider / Callability",
        "Metadata",
        "Benchmarks",
        "Hugging Face",
        "Conflicts",
        "Provenance",
    ] {
        assert!(
            html.contains(section),
            "missing model-info section {section}"
        );
    }
    assert!(html.contains("&lt;display&gt;"));
    assert!(html.contains("&lt;catalog&gt;"));
    assert!(!html.contains("<display>"));
    // A sparse model with a non-sparse status takes the sparse pill; the label
    // still carries the underlying status, so both must be present.
    assert!(html.contains("pill-sparse"));
    assert!(html.contains("fresh (sparse)"));
    assert!(!html.contains("pill-fresh"));
    assert!(html.contains("Last seen"));
}

#[test]
fn model_detail_observations_render_only_compact_metadata() {
    let observations = vec![serde_json::json!({
        "source": "<catalog>",
        "source_model_id": "model",
        "provider_id": "provider",
        "observed_at": "2026-01-01",
        "confidence": 0.8,
        "raw_json": "DO_NOT_RENDER_SENTINEL",
        "raw_hash": "DO_NOT_RENDER_HASH"
    })];
    let info = serde_json::json!({"status": "partial", "summary": "summary", "detail": {}});
    let html = super::render_model_detail(
        "model",
        Some(&info),
        &observations,
        None,
        false,
        super::ModelInfoLifecycleView::default(),
    );
    assert!(html.contains("&lt;catalog&gt;"));
    assert!(!html.contains("DO_NOT_RENDER"));
    assert!(html.contains("Observations"));
}

#[test]
fn model_list_empty_store_distinguishes_disabled_not_materialized_and_read_error() {
    let data = crate::db::DashboardData::default();
    let filters = super::ModelFilters::default();
    let priorities = std::collections::BTreeMap::new();

    let disabled = super::ModelInfoLifecycleView {
        read_error: false,
        enabled: false,
        provider_catalog_enabled: true,
        max_models_per_cycle_positive: true,
        automatic_work_possible: false,
        automatic_cadence: false,
    };
    let html =
        super::render_models_page(&data, "24h", "Nord", &[], disabled, &filters, &priorities);
    assert!(html.contains("Model info is disabled in configuration"));
    assert!(!html.contains("server logs"));
    assert!(!html.contains("catalog refresh failures"));

    let enabled = super::ModelInfoLifecycleView::default();
    let source_disabled = super::ModelInfoLifecycleView {
        provider_catalog_enabled: false,
        ..enabled
    };
    let html = super::render_models_page(
        &data,
        "24h",
        "Nord",
        &[],
        source_disabled,
        &filters,
        &priorities,
    );
    assert!(html.contains("provider catalog source is disabled"));
    assert!(!html.contains("server logs"));

    let zero_cap = super::ModelInfoLifecycleView {
        max_models_per_cycle_positive: false,
        ..enabled
    };
    let html =
        super::render_models_page(&data, "24h", "Nord", &[], zero_cap, &filters, &priorities);
    assert!(html.contains("max_models_per_cycle is zero"));
    assert!(!html.contains("server logs"));

    let html = super::render_models_page(&data, "24h", "Nord", &[], enabled, &filters, &priorities);
    assert!(html.contains("Model info has not been materialized yet"));
    assert!(!html.contains("server logs"));
    assert!(!html.contains("catalog refresh failures"));

    let read_error = super::ModelInfoLifecycleView {
        read_error: true,
        ..enabled
    };
    let html =
        super::render_models_page(&data, "24h", "Nord", &[], read_error, &filters, &priorities);
    assert!(html.contains("Model info could not be read"));
    assert!(html.contains("server logs"));
}

#[test]
fn model_list_pills_use_effective_status_presentation() {
    let mut data = crate::db::DashboardData::default();
    data.models.push(crate::db::DashboardModelRow {
        model_id: "vendor/model".into(),
        provider_id: "provider".into(),
        resolution_status: "available".into(),
        requests: 0,
        errors: 0,
        cost_microdollars: 0,
        input_tokens: 0,
        output_tokens: 0,
        avg_latency_ms: 0.0,
        ttft_requests: 0,
        avg_ttft_ms: 0.0,
        exact_count: 0,
        derived_count: 0,
        partial_count: 0,
        estimated_count: 0,
        unknown_count: 0,
        provider_reported_count: 0,
        estimated_cost_fraction: 0.0,
        cache_read_ratio: None,
        cache_write_ratio: None,
        reasoning_output_ratio: None,
        avg_cost_per_request: None,
        avg_cost_per_1k_tokens: None,
    });
    let info = vec![serde_json::json!({
        "model_id": "vendor/model",
        "status": "manual_override",
        "sparse": false,
        "summary": "operator supplied"
    })];
    let html = super::render_models_page(
        &data,
        "24h",
        "Nord",
        &info,
        super::ModelInfoLifecycleView::default(),
        &super::ModelFilters::default(),
        &std::collections::BTreeMap::new(),
    );
    assert!(html.contains("pill-partial"));
    assert!(html.contains(">manual</span>"));
    assert!(!html.contains("manual_override"));

    let sparse_info = vec![serde_json::json!({
        "model_id": "vendor/model",
        "status": "fresh",
        "sparse": true,
        "summary": "sparse model"
    })];
    let html = super::render_models_page(
        &data,
        "24h",
        "Nord",
        &sparse_info,
        super::ModelInfoLifecycleView::default(),
        &super::ModelFilters::default(),
        &std::collections::BTreeMap::new(),
    );
    assert!(html.contains("pill-sparse"));
    assert!(html.contains("fresh (sparse)"));
    assert!(!html.contains("pill-fresh"));
}

#[test]
fn model_detail_known_catalog_model_without_canonical_row_shows_note_and_observations() {
    let observations = vec![serde_json::json!({
        "source": "<catalog>",
        "source_model_id": "known/model",
        "provider_id": "provider",
        "observed_at": "2026-01-01T00:00:00Z",
        "confidence": 0.8
    })];
    let lifecycle = super::ModelInfoLifecycleView::default();
    let html =
        super::render_model_detail("known/model", None, &observations, None, true, lifecycle);
    assert!(html.contains("has not been materialized for this model yet"));
    assert!(html.contains("&lt;catalog&gt;"));
    assert!(html.contains("Observations"));
    assert!(!html.contains("Model info not available."));

    let html = super::render_model_detail("unknown/model", None, &[], None, false, lifecycle);
    assert!(html.contains("Model info not available."));
    assert!(!html.contains("Operator facts"));
}

#[test]
fn model_facts_draft_reads_canonical_detail_and_ignores_non_text_values() {
    let canonical = serde_json::json!({
        "detail": {
            "family": "Family A",
            "license": "MIT",
            "display_name": "Name A",
            "operator_note": "Note A"
        }
    });
    assert_eq!(
        super::render::ModelFactsDraft::from_canonical(&canonical),
        super::render::ModelFactsDraft {
            family: "Family A".to_owned(),
            license: "MIT".to_owned(),
            display_name: "Name A".to_owned(),
            operator_note: "Note A".to_owned(),
        }
    );
    let sparse = serde_json::json!({
        "detail": {"family": 7, "license": null, "display_name": ["x"]}
    });
    assert_eq!(
        super::render::ModelFactsDraft::from_canonical(&sparse),
        super::render::ModelFactsDraft::default()
    );
    assert_eq!(
        super::render::ModelFactsDraft::from_canonical(&serde_json::json!({})),
        super::render::ModelFactsDraft::default()
    );
}

#[test]
fn model_facts_form_copy_states_what_is_public_and_what_blank_and_hiding_mean() {
    let html = super::render::render_model_facts_form(
        "model-a",
        &super::render::ModelFactsDraft::default(),
        "csrf-token",
    );
    for sentence in [
        "The display name is published on the model's public page only while the model is in the published offering; a routing-policy metadata overlay takes precedence over a stored or configured name.",
        "Family, license, and operator note are console and CLI metadata, not public fact-sheet keys.",
        "A blank field leaves its existing value unchanged.",
        "Benchmark visibility hides every benchmark source for this model while its rows stay stored; choose Published or pass --hidden false on the command line to publish them again.",
        "A fact this instance does not hold reads as unknown, which is not the same as a zero.",
        "Publication grants no access.",
    ] {
        assert!(html.contains(sentence), "missing copy: {sentence}\n{html}");
    }
    assert!(
        !html.contains("These facts are published on the model's public page"),
        "{html}"
    );
    assert!(
        html.contains(r#"<option value="0">Published</option>"#),
        "{html}"
    );
    assert!(
        html.contains(r#"<option value="1">Hidden</option>"#),
        "{html}"
    );
}

#[test]
fn model_facts_form_escapes_draft_values_and_identifiers() {
    let draft = super::render::ModelFactsDraft {
        family: "Fam <script>".to_owned(),
        license: "L & L".to_owned(),
        display_name: "Name \"quoted\"".to_owned(),
        operator_note: "Note <b>bold</b>".to_owned(),
    };
    let html = super::render::render_model_facts_form("model<&>", &draft, "csrf\"<&");
    for value in [
        r#"value="Fam &lt;script&gt;""#,
        r#"value="L &amp; L""#,
        r#"value="Name &quot;quoted&quot;""#,
        r#"value="Note &lt;b&gt;bold&lt;/b&gt;""#,
        r#"name="model_id" value="model&lt;&amp;&gt;""#,
        r#"name="csrf" value="csrf&quot;&lt;&amp;""#,
    ] {
        assert!(
            html.contains(value),
            "missing escaped value {value}: {html}"
        );
    }
    assert!(!html.contains("<script>"), "{html}");
    assert!(!html.contains("<b>bold</b>"), "{html}");
}

#[test]
fn model_detail_known_catalog_model_without_canonical_row_offers_prefilled_form() {
    let observations = vec![serde_json::json!({
        "source": "<catalog>",
        "source_model_id": "known/model",
        "provider_id": "provider",
        "observed_at": "2026-01-01T00:00:00Z",
        "confidence": 0.8
    })];
    let draft = super::render::ModelFactsDraft {
        family: "Stored family".to_owned(),
        license: String::new(),
        display_name: "Stored display".to_owned(),
        operator_note: "Stored note".to_owned(),
    };
    let html = super::render::render_model_detail(
        "known/model",
        None,
        &observations,
        Some(("csrf-token", &draft)),
        true,
        super::ModelInfoLifecycleView::default(),
    );
    assert!(
        html.contains("has not been materialized for this model yet"),
        "{html}"
    );
    assert!(html.contains("Observations"), "{html}");
    assert!(html.contains("Operator facts"), "{html}");
    assert!(
        html.contains(r#"name="family" maxlength="128" value="Stored family""#),
        "{html}"
    );
    assert!(
        html.contains(r#"name="display_name" maxlength="128" value="Stored display""#),
        "{html}"
    );
    assert!(
        html.contains(r#"name="operator_note" maxlength="256" value="Stored note""#),
        "{html}"
    );
    assert!(
        html.contains(r#"name="license" maxlength="128" value="""#),
        "{html}"
    );
}

#[test]
fn model_detail_read_error_and_disabled_states_are_truthful() {
    let read_error = super::ModelInfoLifecycleView {
        read_error: true,
        ..Default::default()
    };
    let html = super::render_model_detail("known/model", None, &[], None, true, read_error);
    assert!(html.contains("Model info could not be read"));
    assert!(html.contains("server logs"));
    assert!(!html.contains("Model info not available."));

    let disabled = super::ModelInfoLifecycleView {
        enabled: false,
        ..Default::default()
    };
    let html = super::render_model_detail("known/model", None, &[], None, true, disabled);
    assert!(html.contains("Automatic model info is disabled in configuration"));
}

#[test]
fn model_detail_next_refresh_card_reports_cadence_truthfully() {
    let info = serde_json::json!({
        "status": "fresh",
        "summary": "ok",
        "detail": {},
        "last_seen_at": "2026-09-01T00:00:00Z",
        "last_refreshed_at": "2026-09-01T00:00:00Z",
        "next_refresh_at": "2030-01-01T00:00:00Z"
    });
    let scheduled = super::ModelInfoLifecycleView {
        read_error: false,
        enabled: true,
        provider_catalog_enabled: true,
        max_models_per_cycle_positive: true,
        automatic_work_possible: true,
        automatic_cadence: true,
    };
    let html = super::render_model_detail("model", Some(&info), &[], None, false, scheduled);
    assert!(html.contains("<p class=\"sub\">Scheduled</p>"));

    let disabled = super::ModelInfoLifecycleView {
        enabled: false,
        ..scheduled
    };
    let html = super::render_model_detail("model", Some(&info), &[], None, false, disabled);
    assert!(html.contains(">Not scheduled</p>"));
    assert!(html.contains("<p class=\"sub\">Model info disabled</p>"));
    assert!(!html.contains("<p class=\"sub\">Scheduled</p>"));

    let policy_only = super::ModelInfoLifecycleView {
        automatic_cadence: false,
        ..scheduled
    };
    let html = super::render_model_detail("model", Some(&info), &[], None, false, policy_only);
    assert!(html.contains(">Not scheduled</p>"));
    assert!(html.contains("Due 2030-01-01T00:00:00Z (TTL policy)"));
    assert!(!html.contains("<p class=\"sub\">Scheduled</p>"));

    let no_due_info = serde_json::json!({
        "status": "fresh",
        "summary": "ok",
        "detail": {}
    });
    let html = super::render_model_detail("model", Some(&no_due_info), &[], None, false, scheduled);
    assert!(html.contains(">Not scheduled</p>"));
    assert!(html.contains("<p class=\"sub\">No due time</p>"));
}

#[test]
fn model_detail_status_presentations_are_truthful_for_stale_manual_and_sparse() {
    let base = |status: &str, sparse: bool| {
        serde_json::json!({
            "status": status,
            "summary": "summary",
            "sparse": sparse,
            "detail": {}
        })
    };
    let lifecycle = super::ModelInfoLifecycleView::default();

    let html = super::render_model_detail(
        "model",
        Some(&base("stale", false)),
        &[],
        None,
        false,
        lifecycle,
    );
    assert!(html.contains("pill-stale"));
    assert!(html.contains(">stale</span>"));

    let html = super::render_model_detail(
        "model",
        Some(&base("manual_override", false)),
        &[],
        None,
        false,
        lifecycle,
    );
    assert!(html.contains("pill-partial"));
    assert!(html.contains(">manual</span>"));
    assert!(!html.contains("manual_override"));

    let html = super::render_model_detail(
        "model",
        Some(&base("fresh", true)),
        &[],
        None,
        false,
        lifecycle,
    );
    assert!(html.contains("pill-sparse"));
    assert!(html.contains("fresh (sparse)"));
    assert!(!html.contains("pill-fresh"));

    let html = super::render_model_detail(
        "model",
        Some(&base("sparse_new", true)),
        &[],
        None,
        false,
        lifecycle,
    );
    assert!(html.contains("pill-sparse"));
    assert!(html.contains(">sparse</span>"));
}

/// The overview page and the summary JSON reported the cache read ratio over
/// two different denominators: the page used `cache_read / (cache_read +
/// input)` while the JSON used `cache_read / (input + cache_read +
/// cache_write)`. The same installation therefore showed two cache read
/// ratios for the same data. Both now read the canonical share over the
/// canonical prompt size, the uncached input plus the cache read; the cache
/// write is not part of that denominator.
#[tokio::test]
async fn overview_html_and_summary_json_report_the_same_cache_read_ratio() {
    let directory = tempfile::tempdir().expect("temporary dashboard database");
    let database = crate::db::Database::open(crate::db::DatabaseConfig {
        path: directory
            .path()
            .join("dashboard.sqlite3")
            .to_string_lossy()
            .into_owned(),
        ..crate::db::DatabaseConfig::default()
    })
    .await
    .expect("database opens");
    crate::db::MigrationRunner::new(&database)
        .run()
        .await
        .expect("migrations run");
    crate::db::domains::dashboard::test_support::seed_cache_usage_fixture(&database)
        .await
        .expect("fixture rows insert");

    let summary = crate::db::domains::usage::UsageRollupRepository::new(&database)
        .dashboard_summary_basic("24h")
        .await
        .expect("summary reads");
    let json = super::render::summary_json(&summary, "24h");
    let ratio = json["cache_read_ratio"]
        .as_f64()
        .expect("the summary reports a cache read ratio");
    // The canonical prompt size is the uncached input plus the cache read:
    // 600 + 300. The cache write is not part of the prompt size.
    assert!(
        (ratio - 0.333).abs() < 1e-9,
        "unexpected cache read ratio {ratio}"
    );

    let html = super::render_overview(
        &summary,
        super::OverviewPage {
            accounts: &[],
            page_data: &crate::db::DashboardData::default(),
            period: "24h",
            theme: "Nord",
            refresh_interval_s: 60,
            show_disabled: false,
            health_snapshots: &[],
        },
    );
    // The page reports the same share the JSON reports.
    assert!(
        html.contains("<p class=\"metric\">33.3%</p>"),
        "the page and the JSON report different cache read ratios: {html}"
    );
    // The card names the canonical share and the canonical denominator, and
    // the tooltip states the same rule the other console surfaces use.
    assert!(html.contains("cache reads / (uncached input + cache reads)"));
    assert!(html.contains(
        "Cache-read share is cache-read tokens divided by uncached input tokens plus cache-read tokens."
    ));
    assert!(html.contains(
        "Input plus output tokens recorded for the selected period, excluding cache-read and cache-write counters."
    ));
    database.close().await.expect("database closes");
}

/// The grouped timeseries weighted its first-byte average by the request
/// count, so a group that mixed streamed and non-streamed requests reported
/// an average the ungrouped timeseries never produced.
#[tokio::test]
async fn the_grouped_timeseries_reports_the_ungrouped_first_byte_average() {
    let directory = tempfile::tempdir().expect("temporary dashboard database");
    let database = crate::db::Database::open(crate::db::DatabaseConfig {
        path: directory
            .path()
            .join("dashboard.sqlite3")
            .to_string_lossy()
            .into_owned(),
        ..crate::db::DatabaseConfig::default()
    })
    .await
    .expect("database opens");
    crate::db::MigrationRunner::new(&database)
        .run()
        .await
        .expect("migrations run");
    crate::db::domains::dashboard::test_support::seed_grouped_timeseries_fixture(&database)
        .await
        .expect("fixture rows insert");

    let repository = crate::db::domains::dashboard::DashboardRepository::new(&database);
    let plain = repository
        .timeseries_json("24h".into(), "hour".into(), None, None)
        .await
        .expect("plain timeseries");
    let (grouped, from_rollups) = repository
        .grouped_timeseries_json(
            "24h".into(),
            "hour".into(),
            "provider_model".into(),
            None,
            None,
        )
        .await
        .expect("grouped timeseries");
    let projection =
        super::grouped_timeseries_projection(&grouped, "hour", "provider_model", 12, from_rollups);
    let totals = projection["bucket_totals"]
        .as_array()
        .expect("bucket totals array");
    assert!(
        !totals.is_empty(),
        "the grouped projection reported no totals"
    );
    for total in totals {
        let bucket = total["bucket"].as_str().unwrap_or_default();
        let plain_average = plain
            .iter()
            .find(|row| row["bucket"].as_str() == Some(bucket))
            .and_then(|row| row["avg_ttft_ms"].as_f64())
            .unwrap_or_else(|| panic!("the ungrouped timeseries reported no row for {bucket}"));
        let grouped_average = total["avg_ttft_ms"].as_f64().unwrap_or(0.0);
        assert!(
            (grouped_average - plain_average).abs() < 1e-9,
            "the timeseries endpoints report different first-byte averages for {bucket}: \
             grouped {grouped_average} vs ungrouped {plain_average}"
        );
        // (100 + 200 + 600) / 3 streamed rows with a first-byte observation.
        assert!(
            (plain_average - 300.0).abs() < 1e-9,
            "unexpected first-byte average {plain_average}"
        );
    }
    database.close().await.expect("database closes");
}

/// The routing-policy facts the dashboard reports are derived from the
/// routing module's own reported capability surface, and a guard fails when
/// the reported fact diverges from that source.
#[tokio::test]
async fn reported_routing_policy_facts_are_derived_and_guarded() {
    let directory = tempfile::tempdir().expect("temporary dashboard database");
    let database = crate::db::Database::open(crate::db::DatabaseConfig {
        path: directory
            .path()
            .join("dashboard.sqlite3")
            .to_string_lossy()
            .into_owned(),
        ..crate::db::DatabaseConfig::default()
    })
    .await
    .expect("database opens");
    crate::db::MigrationRunner::new(&database)
        .run()
        .await
        .expect("migrations run");

    let facts = crate::db::domains::dashboard::routing_policy_facts();
    assert!(
        facts.routing_isolated(),
        "the routing module reports no cache or compression signal: {facts:?}"
    );
    assert_eq!(facts.mode, "reporting_only");

    let stats = crate::db::domains::dashboard::DashboardRepository::new(&database)
        .observability_stats("24h")
        .await
        .expect("observability stats project");
    assert_eq!(
        crate::db::domains::dashboard::routing_policy_guard(&stats["request_shaping"], &facts),
        None,
        "the reported routing-policy facts diverge from the routing module"
    );

    // Enabling the capability in the routing module changes the derived
    // facts, and the guard then fails against a projection that still
    // reports the old value.
    let enabled = crate::db::domains::dashboard::routing_policy_facts_for(
        &crate::db::domains::dashboard::RoutingCapabilitySurface::from_components([
            "quota_score".to_owned(),
            "cache_read_tokens".to_owned(),
        ]),
    );
    assert!(enabled.uses_cache_metrics);
    assert!(!enabled.routing_isolated());
    assert_eq!(enabled.mode, "routing_aware");
    let divergence = crate::db::domains::dashboard::routing_policy_guard(
        &stats["request_shaping"],
        &enabled,
    )
    .expect("the guard must fail when the capability is enabled without the projection changing");
    assert!(
        divergence.contains("routing_uses_cache_metrics"),
        "unexpected divergence: {divergence}"
    );
    database.close().await.expect("database closes");
}

/// The telemetry renderer indexed a twelve-element month-name array with a
/// month value converted to `usize`, so an out-of-range month indexed out of
/// bounds.
#[test]
fn out_of_range_month_values_render_without_panicking() {
    for month in [0_i64, 13, -1, i64::MIN, i64::MAX] {
        let label = super::format::month_name(month);
        assert!(!label.is_empty(), "month {month} produced an empty label");
    }
    assert_eq!(super::format::month_name(1), "Jan");
    assert_eq!(super::format::month_name(12), "Dec");

    // The renderer routes every month label through the total lookup.
    let source = include_str!("render/telemetry.rs");
    assert!(
        !source.contains("months[("),
        "the telemetry renderer indexes a month array directly"
    );

    // The heatmap still renders its month labels.
    let rows = [crate::db::DashboardTokenActivityRow {
        day: "2026-10-01".to_owned(),
        total_tokens: 1234,
        requests: 2,
        bytes_received: 2048,
        bytes_emitted: 4096,
    }];
    let html = super::render_token_heatmap(&rows, "Cyber Red");
    assert!(html.contains("heatmap-label"));
}

#[tokio::test]
async fn overview_uses_the_shared_layout_and_keeps_valid_empty_account_markup() {
    let directory = tempfile::tempdir().expect("temporary dashboard database");
    let database = crate::db::Database::open(crate::db::DatabaseConfig {
        path: directory
            .path()
            .join("dashboard.sqlite3")
            .to_string_lossy()
            .into_owned(),
        ..crate::db::DatabaseConfig::default()
    })
    .await
    .expect("database opens");
    crate::db::MigrationRunner::new(&database)
        .run()
        .await
        .expect("migrations run");
    let summary = crate::db::domains::usage::UsageRollupRepository::new(&database)
        .dashboard_summary_basic("24h")
        .await
        .expect("empty summary reads");
    let html = super::render_overview(
        &summary,
        super::OverviewPage {
            accounts: &[],
            page_data: &crate::db::DashboardData::default(),
            period: "24h",
            theme: "Nord",
            refresh_interval_s: 60,
            show_disabled: false,
            health_snapshots: &[],
        },
    );
    assert_eq!(html.matches("<!DOCTYPE html>").count(), 1);
    assert!(html.contains("class=\"topnav-menu\" id=\"topnav-menu\""));
    assert!(html.contains("/static/theme.css?theme=Nord"));
    assert!(html.contains("name=\"theme\" value=\"Nord\""));
    assert!(html.contains("<p class=\"empty\">No accounts configured.</p>"));
    assert!(html.contains("<canvas id=\"timeseries-chart\""));
    assert!(html.contains("data-chart-endpoint=\"/api/timeseries?period=24h&amp;bucket=hour\""));
    assert!(html.contains("Pending requests"));
    assert!(html.contains("First-attempt success"));
    assert!(html.contains("Top models"));
    assert!(html.contains("Token activity (last 180 days)"));
    assert!(html.contains("No activity data available."));
    assert_eq!(html.matches("id=\"dashboard-content\"").count(), 1);
    database.close().await.expect("database closes");
}

#[tokio::test]
async fn dashboard_repository_loads_empty_telemetry_views() {
    let directory = tempfile::tempdir().expect("temporary dashboard database");
    let database = crate::db::Database::open(crate::db::DatabaseConfig {
        path: directory
            .path()
            .join("dashboard.sqlite3")
            .to_string_lossy()
            .into_owned(),
        ..crate::db::DatabaseConfig::default()
    })
    .await
    .expect("database opens");
    crate::db::MigrationRunner::new(&database)
        .run()
        .await
        .expect("migrations run");
    let data = crate::db::domains::dashboard::DashboardRepository::new(&database)
        .load("24h")
        .await
        .expect("dashboard view-model queries succeed");
    assert!(data.latency_percentiles.is_empty());
    assert!(data.routing_selection.is_empty());
    let stats = crate::db::domains::dashboard::DashboardRepository::new(&database)
        .observability_stats("24h")
        .await
        .expect("empty cache and runtime stats project");
    assert_eq!(
        stats["transcoding"],
        serde_json::json!({
            "native_count": 0, "per_direction": {}, "top_loss_warnings": [],
            "total": 0, "transcoded_count": 0
        })
    );
    assert_eq!(stats["cache_stability"]["transcoded_request_count"], 0);
    assert_eq!(
        stats["cache_observability"]["cache_counter_coverage_rate"],
        serde_json::Value::Null
    );
    assert!(
        stats["cache_observability"]
            .get("provider_cache_hit_rate")
            .is_none(),
        "the cache projection publishes no hit-rate-named key"
    );
    assert_eq!(
        stats["cache_observability"],
        serde_json::json!({
            "by_status":{"not_reported":0,"reported":0,"unknown_format":0},
            "cache_benefited_request_rate":null,"cache_benefited_requests":0,
            "cache_counter_coverage_rate":null,"cache_counter_not_reported_requests":0,
            "cache_counter_reported_requests":0,"cache_counter_unknown_requests":0,
            "cache_eligible_input_tokens":0,"cache_eligible_requests":0,
            "cache_read_share_pct":null,"cache_read_tokens_canonical":0,
            "cache_write_rate":null,"cache_write_tokens_canonical":0,
            "inconsistent_cache_counter_rows":0,"input_tokens_total":0,"output_tokens_total":0,
            "per_account_status":{},"per_model_status":{},"per_protocol_status":{},
            "requests_total":0,
            "total_cache_creation_input_tokens":0,"total_cache_read_input_tokens":0,
            "total_cache_write_input_tokens":0,"total_cached_input_tokens":0,
            "total_requests":0,"transcoded_requests":0
        })
    );
    assert_eq!(
        stats["canonical_request_segmentation"]["by_status"],
        serde_json::json!({
            "segmented": 0, "not_collected": 0, "parse_failure": 0, "empty_request": 0
        })
    );
    assert_eq!(stats["request_shaping"]["period"], "24h");
    assert_eq!(
        stats["request_shaping"],
        serde_json::json!({
            "cache":{"cache_counter_known_rows":0,"cache_counter_reported_rate":null,
                "cache_counter_reported_rows":0,"cache_read_tokens":0,"cache_write_tokens":0,
                "cached_input_tokens":0,"native_cache_observed_requests":0},
            "guardrails":{"routing_uses_cache_metrics":false,"routing_uses_stable_prefix_hash":false},
            "mode":{"routing":"reporting_only"},"period":"24h",
            "segmentation":{"compressible_candidate_requests":0,"protected_requests":0,
                "requests_empty_request":0,"requests_not_collected":0,"requests_parse_failure":0,
                "requests_segmented":0}
        })
    );
    database.close().await.expect("database closes");
}

/// The cache page's metric row names the canonical share, and the two console
/// surfaces that publish the share carry one pre-change-row boundary
/// sentence. The label regression asserted the renderer sources only, so a
/// rendered page could still have shipped the old label; these assertions
/// read the rendered HTML.
#[tokio::test]
async fn cache_page_renders_the_share_label_and_the_shared_boundary_sentence() {
    const BOUNDARY: &str = "Rows written before the canonical input-token convention retain their earlier convention, so mixed windows can understate the share.";
    let directory = tempfile::tempdir().expect("temporary dashboard database");
    let database = crate::db::Database::open(crate::db::DatabaseConfig {
        path: directory
            .path()
            .join("dashboard-labels.sqlite3")
            .to_string_lossy()
            .into_owned(),
        ..crate::db::DatabaseConfig::default()
    })
    .await
    .expect("database opens");
    crate::db::MigrationRunner::new(&database)
        .run()
        .await
        .expect("migrations run");
    crate::db::domains::dashboard::test_support::seed_cache_usage_fixture(&database)
        .await
        .expect("fixture rows insert");

    let data = crate::db::domains::dashboard::DashboardRepository::new(&database)
        .load("24h")
        .await
        .expect("dashboard view-model loads");
    let stats = crate::db::domains::dashboard::DashboardRepository::new(&database)
        .observability_stats("24h")
        .await
        .expect("cache projection reads");
    let cache_html = super::render::render_cache_page(&data, &stats, "24h", "Nord");
    assert!(cache_html.contains("Cache-read share"));
    // 300 cache-read tokens over the canonical prompt size of 900.
    assert!(cache_html.contains("33.3%"));
    assert!(!cache_html.contains("hit rate"));
    assert!(!cache_html.contains("hit_rate"));
    assert!(
        cache_html.contains(BOUNDARY),
        "the cache page's card does not carry the pre-change boundary sentence"
    );

    let summary = crate::db::domains::usage::UsageRollupRepository::new(&database)
        .dashboard_summary_basic("24h")
        .await
        .expect("summary reads");
    let overview_html = super::render_overview(
        &summary,
        super::OverviewPage {
            accounts: &[],
            page_data: &crate::db::DashboardData::default(),
            period: "24h",
            theme: "Nord",
            refresh_interval_s: 60,
            show_disabled: false,
            health_snapshots: &[],
        },
    );
    assert!(
        overview_html.contains(BOUNDARY),
        "the overview card does not carry the pre-change boundary sentence"
    );
    database.close().await.expect("database closes");
}

#[test]
fn trace_renderer_does_not_emit_prohibited_error_content() {
    let mut data = crate::db::DashboardData::default();
    data.requests.push(crate::db::DashboardRequestRow {
        started_at: "2026-10-02 00:00:00".into(),
        account_name: "fixture-account".into(),
        provider_id: "fixture-provider".into(),
        model_id: "fixture-model".into(),
        status: "error".into(),
        status_code: Some(500),
        latency_ms: Some(1.0),
        input_tokens: 0,
        output_tokens: 0,
        error_class: Some("upstream_error".into()),
        error_message: Some(
            "PROMPT_SENTINEL BODY_SENTINEL TOOL_ARGS_SENTINEL CACHE_KEY_SENTINEL AUTH_SENTINEL"
                .into(),
        ),
        protocol: "openai".into(),
        proxy_request_id: Some("safe-request-id".into()),
        reasoning_tokens: 0,
        thinking_characters: 0,
    });
    let html = super::render_traces_page(&data, "recent", "Nord", 50);
    for sentinel in [
        "PROMPT_SENTINEL",
        "BODY_SENTINEL",
        "TOOL_ARGS_SENTINEL",
        "CACHE_KEY_SENTINEL",
        "AUTH_SENTINEL",
    ] {
        assert!(!html.contains(sentinel), "trace page exposed {sentinel}");
    }
    assert!(html.contains("upstream_error"));
    assert!(html.contains("safe-req"));
}

#[test]
fn token_heatmap_emits_bounded_theme_aware_calendar_markup() {
    let rows = [crate::db::DashboardTokenActivityRow {
        day: "2026-10-01".to_owned(),
        total_tokens: 1234,
        requests: 2,
        bytes_received: 2048,
        bytes_emitted: 4096,
    }];
    let html = super::render_token_heatmap(&rows, "Cyber Red");
    // The container is a horizontal scroller, so it carries the region role
    // and a focusable target — without them a keyboard user cannot reach the
    // weeks scrolled off the inline end. See the `.heatmap` rules in
    // `static/dashboard.css`.
    assert!(html.starts_with(
        "<div class=\"heatmap\" tabindex=\"0\" role=\"region\" aria-label=\"Token activity heatmap, scroll horizontally for older weeks\"><svg"
    ));
    assert!(html.contains("class=\"heatmap-cell\""));
    assert!(html.contains("fill=\"#16090c\""));
    assert!(html.contains("data-tooltip=\""));
    let hitboxes = html.matches("class=\"heatmap-hitbox\"").count();
    assert!(matches!(hitboxes, 182 | 189));
    assert!(html.contains("class=\"heatmap-legend\""), "{html}");
    assert_eq!(
        html.matches("class=\"heatmap-legend-swatch\"").count(),
        5,
        "the level legend shows every heatmap shade"
    );
    // Month labels are clipped to the SVG rather than running past its edge.
    let svg_width: i64 = html
        .split("<svg width=\"")
        .nth(1)
        .and_then(|rest| rest.split('"').next())
        .and_then(|value| value.parse().ok())
        .expect("the heatmap carries its SVG width");
    let mut rest = html.as_str();
    let mut month_labels = 0;
    while let Some(index) = rest.find("y=\"10\" class=\"heatmap-label\"") {
        let before = &rest[..index];
        let x_start = before
            .rfind("<text x=\"")
            .expect("a month label carries an x coordinate");
        let x_text = &before[x_start + "<text x=\"".len()..];
        let x: i64 = x_text
            .split('"')
            .next()
            .and_then(|value| value.parse().ok())
            .expect("the month label x coordinate parses");
        let after = &rest[index..];
        let label_start = after.find('>').expect("the month label opens") + 1;
        let label_end = after.find("</text>").expect("the month label closes");
        let label = &after[label_start..label_end];
        assert!(
            x + label.chars().count() as i64 * 7 <= svg_width,
            "month label {label} at {x} clips past {svg_width}"
        );
        month_labels += 1;
        rest = &after[label_end..];
    }
    assert!(month_labels > 0, "the heatmap still labels its months");
}

#[test]
fn bandwidth_heatmap_uses_byte_totals_and_byte_tooltips() {
    let rows = [crate::db::DashboardTokenActivityRow {
        day: "2026-10-01".to_owned(),
        total_tokens: 1234,
        requests: 2,
        bytes_received: 2048,
        bytes_emitted: 4096,
    }];
    let html = super::render_bandwidth_heatmap(&rows, "Cyber Red");
    assert!(html.contains("aria-label=\"Bandwidth activity (last 180 days)\""));
    assert!(html.contains("2.0 KB in · 4.1 KB out · 2 requests"));
    assert!(!html.contains("1234 tokens"));
    assert!(html.contains("class=\"heatmap-legend\""), "{html}");
    assert_eq!(html.matches("class=\"heatmap-legend-swatch\"").count(), 5);
}

#[test]
fn bandwidth_page_scopes_its_totals_to_the_submitted_account() {
    let account = |name: &str, received: i64, emitted: i64| crate::db::DashboardAccountRow {
        name: name.to_owned(),
        provider_id: "provider".into(),
        enabled: true,
        requests: 1,
        errors: 0,
        cost_microdollars: 0,
        input_tokens: 0,
        output_tokens: 0,
        exact_count: 0,
        derived_count: 0,
        partial_count: 0,
        estimated_count: 0,
        unknown_count: 0,
        provider_reported_count: 0,
        avg_latency_ms: 0.0,
        reserved_microdollars: 0,
        active_reservations: 0,
        bytes_received: received,
        bytes_emitted: emitted,
        estimated_cost_fraction: 0.0,
        cache_read_ratio: None,
        cache_write_ratio: None,
        reasoning_output_ratio: None,
        avg_cost_per_request: None,
        avg_cost_per_1k_tokens: None,
        utilization_5h: 0,
        utilization_7d: 0,
        utilization_30d: 0,
    };
    let data = crate::db::DashboardData {
        accounts: vec![
            account("account-a", 2048, 4096),
            account("account-b", 8192, 16384),
        ],
        cache: crate::db::DashboardCacheSummary {
            total_bytes_received: 10240,
            total_bytes_emitted: 20480,
            ..crate::db::DashboardCacheSummary::default()
        },
        ..crate::db::DashboardData::default()
    };

    // The account select used to be rendered and read by nothing, so a
    // submitted account produced a byte-identical unfiltered page.
    let filtered = super::render_bandwidth_page(&data, "24h", "default", Some("account-b"));
    assert!(filtered.contains(">8.2 KB<"), "{filtered}");
    assert!(filtered.contains(">16.4 KB<"), "{filtered}");
    assert!(
        filtered.contains("<option value=\"account-b\" selected>"),
        "{filtered}"
    );
    assert!(!filtered.contains(">10.2 KB<"), "{filtered}");
    // The 180-day heatmap has no account dimension; say so instead of letting
    // a filtered page imply it is scoped.
    assert!(
        filtered.contains("last 180 days, all accounts"),
        "{filtered}"
    );

    // The `(all accounts)` option submits an empty value, which means no
    // filter rather than an account named "".
    for unfiltered in [
        super::render_bandwidth_page(&data, "24h", "default", None),
        super::render_bandwidth_page(&data, "24h", "default", Some("")),
    ] {
        assert!(unfiltered.contains(">10.2 KB<"), "{unfiltered}");
        assert!(unfiltered.contains(">20.5 KB<"), "{unfiltered}");
        assert!(
            unfiltered.contains("<option value=\"\" selected>"),
            "{unfiltered}"
        );
        assert!(!unfiltered.contains("selected>account"), "{unfiltered}");
        assert!(
            !unfiltered.contains("180 days, all accounts"),
            "{unfiltered}"
        );
    }
}

#[test]
fn authentication_accepts_bearer_and_x_api_key() {
    let mut headers = HeaderMap::new();
    headers.insert("authorization", HeaderValue::from_static("Bearer test-key"));
    assert!(verify_api_key(&headers, "test-key"));
    headers.clear();
    headers.insert("x-api-key", HeaderValue::from_static("test-key"));
    assert!(verify_api_key(&headers, "test-key"));
}

#[test]
fn startup_key_shape_and_loopback_rules_are_bounded() {
    assert!(valid_key_shape("test-key"));
    assert!(!valid_key_shape("short"));
    assert!(is_loopback_host("127.0.0.1"));
    assert!(is_loopback_host("[::1]"));
    assert!(!is_loopback_host("0.0.0.0"));
}

#[test]
fn dashboard_asset_manifest_is_complete_and_stable() {
    let manifest: Vec<AssetRecord> =
        serde_json::from_str(include_str!("../../../assets/dashboard/manifest.json"))
            .expect("asset manifest is valid JSON");
    assert_eq!(manifest.len(), 54);
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    for asset in manifest {
        let copied = root.join("assets/dashboard").join(&asset.path);
        let copied_bytes = fs::read(&copied).expect("copied asset exists");
        let digest = Sha256::digest(&copied_bytes);
        let actual = digest
            .iter()
            .map(|byte| format!("{byte:02x}"))
            .collect::<String>();
        assert_eq!(actual, asset.sha256, "manifest drift: {}", asset.path);
    }
}

/// The dashboard stylesheet, read as text. The guards below are about the
/// stylesheet and the script as shipped, so they read the same bytes the
/// server serves.
const DASHBOARD_CSS: &str = include_str!("../../../assets/dashboard/static/dashboard.css");
const DASHBOARD_JS: &str = include_str!("../../../assets/dashboard/static/dashboard.js");

/// The sources that emit dashboard markup. `admin.rs` is here but not in
/// `RENDER_MODULE_SOURCES`: it is the page module, so it legitimately holds
/// the database handles the render modules must not touch.
const DASHBOARD_MARKUP_SOURCES: [&str; 16] = [
    include_str!("admin.rs"),
    include_str!("render/mod.rs"),
    include_str!("render/layout.rs"),
    include_str!("render/overview.rs"),
    include_str!("render/accounts.rs"),
    include_str!("render/models.rs"),
    include_str!("render/telemetry.rs"),
    include_str!("render/diagnostics.rs"),
    include_str!("render/runtime.rs"),
    include_str!("render/cache.rs"),
    include_str!("render/admin.rs"),
    include_str!("render/site.rs"),
    include_str!("render/billing.rs"),
    include_str!("render/invitations.rs"),
    include_str!("render/offering.rs"),
    include_str!("render/routing_policy.rs"),
];

/// The sign-in page is rendered by the server's auth module, outside the
/// dashboard render modules, so its class names are producers as well.
const SIGNIN_MARKUP_SOURCE: &str = include_str!("../auth.rs");

/// Selectors that were retired because nothing in the renderers or the script
/// produces them any more. Reintroducing one is a regression: it is a rule the
/// browser applies to markup that never arrives.
const RETIRED_CSS_SELECTORS: [&str; 11] = [
    "footer .footer-update-indicator",
    "footer .update-indicator",
    ".update-versions",
    ".update-command",
    ".update-copied",
    ".panel-header form.account-breakdown-filter",
    "td.yes",
    "td.no",
    ".chart-container-compact",
    "body::before",
    ".egg-background",
];

/// Script exports that were retired because no caller used them.
const RETIRED_SCRIPT_EXPORTS: [&str; 6] = [
    "fetchStats",
    "formatAgeSeconds",
    "formatPercent",
    "formatBytes",
    "formatMicrodollars",
    "initUpdateCommandCopy",
];

/// The class names the stylesheet uses that no literal producer can name:
/// either the renderers build them from data, or the class is a reserved
/// variant. Every other class in the stylesheet must have a producer.
const DYNAMIC_CSS_CLASSES: [&str; 21] = [
    "active",
    "warning",
    "pill-fresh",
    "pill-partial",
    "pill-sparse",
    "pill-stale",
    "pill-conflict",
    "pill-unmatched",
    "pill-source-unavailable",
    "pill-unknown",
    "auth_failed",
    "cooldown_active",
    "model_appeared",
    "model_discovered",
    "circuit_open",
    "circuit_close",
    "circuit_closed",
    "reservation_recovered",
    "catalog_refresh_failed",
    "pill-configured",
    "panel",
];

/// The stylesheet with its comments removed. A comment may name a retired
/// selector to explain why it went; only a rule brings one back.
fn dashboard_css_rules() -> String {
    let mut rules = String::new();
    let mut in_comment = false;
    for line in DASHBOARD_CSS.lines() {
        let mut remainder = line;
        let mut kept = String::new();
        loop {
            if in_comment {
                match remainder.find("*/") {
                    Some(end) => {
                        in_comment = false;
                        remainder = &remainder[end + 2..];
                    }
                    None => break,
                }
            } else {
                match remainder.find("/*") {
                    Some(start) => {
                        kept.push_str(&remainder[..start]);
                        in_comment = true;
                        remainder = &remainder[start + 2..];
                    }
                    None => {
                        kept.push_str(remainder);
                        break;
                    }
                }
            }
        }
        rules.push_str(&kept);
        rules.push('\n');
    }
    rules
}

#[test]
fn retired_stylesheet_selectors_stay_retired() {
    let rules = dashboard_css_rules();
    for selector in RETIRED_CSS_SELECTORS {
        assert!(
            !rules.contains(selector),
            "retired selector {selector} is back in the stylesheet"
        );
        // The script must not keep querying a retired class either: a query
        // for markup no renderer produces is a dead branch that reads like a
        // live one.
        assert!(
            !DASHBOARD_JS.contains(selector),
            "retired selector {selector} is still queried by the script"
        );
    }
}

#[test]
fn retired_script_exports_stay_retired() {
    for export in RETIRED_SCRIPT_EXPORTS {
        assert!(
            !DASHBOARD_JS.contains(&format!("namespace.{export} =")),
            "retired export {export} is back in the script"
        );
    }
}

#[test]
fn every_script_export_has_a_caller() {
    // An export nobody calls is dead weight that looks like an API. The
    // internal state holders are namespaced with a double underscore and are
    // not exports.
    for line in DASHBOARD_JS.lines() {
        let trimmed = line.trim();
        if !trimmed.starts_with("namespace.") || !trimmed.contains('=') {
            continue;
        }
        let rest = &trimmed["namespace.".len()..];
        let Some(equals) = rest.find('=') else {
            continue;
        };
        let name = rest[..equals].trim();
        if name.is_empty()
            || name.starts_with("__")
            || !name
                .chars()
                .all(|character| character.is_ascii_alphanumeric() || character == '_')
        {
            continue;
        }
        let uses = DASHBOARD_JS.matches(name).count()
            + DASHBOARD_MARKUP_SOURCES
                .iter()
                .map(|source| source.matches(name).count())
                .sum::<usize>();
        assert!(uses >= 2, "script export {name} has no caller");
    }
}

#[test]
fn every_stylesheet_class_has_a_producer() {
    let markup = DASHBOARD_MARKUP_SOURCES.join("\n") + "\n" + SIGNIN_MARKUP_SOURCE;
    let rules = dashboard_css_rules();
    let mut classes: Vec<String> = Vec::new();
    for (index, character) in rules.char_indices() {
        if character != '.' {
            continue;
        }
        // A class name starts a selector, so the dot cannot follow a digit or
        // a word character: `0.025` is a length, not a class.
        if index > 0 {
            let previous = rules[..index].chars().next_back().unwrap_or(' ');
            if previous.is_ascii_alphanumeric() || previous == '-' || previous == '_' {
                continue;
            }
        }
        let name: String = rules[index + 1..]
            .chars()
            .take_while(|character| {
                character.is_ascii_alphanumeric() || *character == '-' || *character == '_'
            })
            .collect();
        if name.is_empty() || classes.contains(&name) {
            continue;
        }
        classes.push(name);
    }
    for class in classes {
        if DYNAMIC_CSS_CLASSES.contains(&class.as_str()) {
            continue;
        }
        assert!(
            markup.contains(&class) || DASHBOARD_JS.contains(&class),
            "stylesheet class .{class} has no producer"
        );
    }
}

#[test]
fn every_emitted_table_carries_the_table_class() {
    // The stylesheet scopes its table chrome to `table.data`, so a table
    // without the class renders unstyled. The renderers open their tables
    // through the shared constant, so the next table cannot forget it.
    for source in DASHBOARD_MARKUP_SOURCES {
        let mut rest = source;
        while let Some(index) = rest.find("<table") {
            rest = &rest[index..];
            let end = rest.find('>').map(|end| end + 1).unwrap_or(rest.len());
            let tag = &rest[..end];
            // The two shared constants spell the opening tag out; they are the
            // source of the tag every renderer uses, not a table of their own.
            let unescaped = tag.replace("\\\"", "\"");
            assert!(
                [
                    super::DASHBOARD_TABLE_OPEN,
                    super::DASHBOARD_TABLE_OPEN_COMPACT
                ]
                .contains(&unescaped.as_str()),
                "a table is opened without the shared class: {tag}"
            );
            rest = &rest[end..];
        }
    }
}

#[test]
fn the_theme_variable_count_is_pinned() {
    // The pill colours add six derived variables to the set the server
    // publishes. The count is asserted so a variable cannot be added or
    // dropped without the guard noticing.
    let css = super::theme_variables("Catppuccin Latte");
    assert_eq!(css.matches("--").count(), 52);
    for variable in [
        "--pill-neutral",
        "--pill-success",
        "--pill-info",
        "--pill-warning",
        "--pill-sparse",
        "--pill-error",
    ] {
        assert!(css.contains(&format!("{variable}: ")), "missing {variable}");
    }
}

#[test]
fn the_standalone_shells_resolve_the_theme() {
    // The on-prem shells used to link only the dashboard stylesheet, so every
    // `var()` they relied on was invalid and the page rendered unstyled.
    let usage = super::render_usage_admin(&empty_usage_snapshot(), "", "Nord");
    assert!(usage.contains("/static/dashboard.css"));
    assert!(usage.contains("/static/theme.css?theme=Nord"));
    let my_usage = super::render_my_usage("operator", &[], &[], &[], &[], "Catppuccin Latte");
    assert!(my_usage.contains("/static/theme.css?theme=Catppuccin%20Latte"));
    let standalone = super::dashboard_standalone_page("Audit", "usage", "Nord", "<p>body</p>");
    assert!(standalone.contains("/static/theme.css?theme=Nord"));
    // An unknown theme falls back to the default and still resolves a
    // complete variable set.
    let fallback = super::dashboard_standalone_page("Audit", "usage", "not-a-theme", "<p>b</p>");
    assert!(fallback.contains("/static/theme.css?theme=Cyber%20Red"));
    assert!(!super::theme_variables(super::selected_theme("not-a-theme")).is_empty());
}

#[test]
fn the_standalone_shells_carry_the_navigation_chrome() {
    for html in [
        super::render_usage_admin(&empty_usage_snapshot(), "", "Nord"),
        super::dashboard_standalone_page("Audit", "usage", "Nord", "<p>body</p>"),
    ] {
        assert!(
            html.contains("class=\"topnav-menu\""),
            "the shell has no navigation chrome"
        );
        assert!(
            html.contains("href=\"/?period=24h&amp;theme=Nord\">Overview</a>"),
            "the shell has no route back to the overview"
        );
        assert!(html.contains("href=\"/users?"));
        assert!(html.contains("href=\"/accounts?"));
        assert!(html.contains("id=\"dashboard-content\""));
    }
    let member = super::render_my_usage("operator", &[], &[], &[], &[], "Nord");
    assert!(member.contains("class=\"topnav-menu\""));
    assert!(member.contains("href=\"/my-account?"));
    assert!(member.contains("href=\"/usage?"));
    assert!(member.contains("href=\"/account?"));
    for forbidden in [
        "href=\"/users",
        "href=\"/accounts",
        "href=\"/profiles",
        "href=\"/runtime",
        "href=\"/?period=",
    ] {
        assert!(
            !member.contains(forbidden),
            "member navigation contains {forbidden}"
        );
    }
}

#[test]
fn the_users_roster_shows_the_current_assignment_without_stored_secrets() {
    let mut facts = std::collections::BTreeMap::new();
    facts.insert(
        "member".to_owned(),
        super::UserAdminFacts {
            profile_id: Some("team".to_owned()),
            overrides: vec![("model-a".to_owned(), "deny".to_owned())],
            rules: vec![crate::user_budget::UserBudgetRule {
                id: 1,
                model_id: None,
                window: crate::user_budget::BudgetWindow::Month,
                max_requests: None,
                max_tokens: None,
                max_microdollars: Some(1_500_000),
                max_concurrent: None,
                enforcement: crate::user_budget::BudgetEnforcement::Estimated,
                source: crate::user_budget::BudgetRuleSource::Adhoc,
                version: 1,
            }],
            credentials: vec![crate::identity::CredentialSummary {
                id: "credential-id".to_owned(),
                label: "laptop".to_owned(),
                created_at: "2026-11-10T00:00:00Z".to_owned(),
                last_used_at: None,
                expires_at: None,
            }],
            upstream_grant: "inherit".to_owned(),
            upstreams: vec![(
                "opencode-go".to_owned(),
                "personal-go".to_owned(),
                "active".to_owned(),
            )],
            spend_preference: Some(crate::billing::ledger::SpendPreferenceState {
                preference: crate::billing::ledger::SpendPreference::PrepaidFirst,
                until: Some("2099-12-31 23:59:59".to_owned()),
                acknowledged_at: Some("2026-12-05 09:00:00".to_owned()),
                effective_order: crate::billing::ledger::SpendOrder::PrepaidFirst,
            }),
        },
    );
    facts.insert(
        "open".to_owned(),
        super::UserAdminFacts {
            profile_id: None,
            overrides: Vec::new(),
            rules: Vec::new(),
            credentials: Vec::new(),
            upstream_grant: "deny".to_owned(),
            upstreams: Vec::new(),
            spend_preference: Some(crate::billing::ledger::SpendPreferenceState {
                preference: crate::billing::ledger::SpendPreference::Auto,
                until: None,
                acknowledged_at: None,
                effective_order: crate::billing::ledger::SpendOrder::PlanFirst,
            }),
        },
    );
    facts.insert(
        "ended".to_owned(),
        super::UserAdminFacts {
            profile_id: None,
            overrides: Vec::new(),
            rules: Vec::new(),
            credentials: Vec::new(),
            upstream_grant: "deny".to_owned(),
            upstreams: Vec::new(),
            spend_preference: Some(crate::billing::ledger::SpendPreferenceState {
                preference: crate::billing::ledger::SpendPreference::PrepaidFirst,
                until: Some("2025-12-31 23:59:59".to_owned()),
                acknowledged_at: Some("2025-12-01 12:34:56".to_owned()),
                effective_order: crate::billing::ledger::SpendOrder::PlanFirst,
            }),
        },
    );
    facts.insert(
        "administrator".to_owned(),
        super::UserAdminFacts {
            profile_id: None,
            overrides: Vec::new(),
            rules: Vec::new(),
            credentials: Vec::new(),
            upstream_grant: "deny".to_owned(),
            upstreams: Vec::new(),
            spend_preference: None,
        },
    );
    let users = vec![
        crate::identity::UserSummary {
            id: "member".to_owned(),
            username: "member".to_owned(),
            role: "member".to_owned(),
            state: "active".to_owned(),
            must_change_password: false,
        },
        crate::identity::UserSummary {
            id: "open".to_owned(),
            username: "open".to_owned(),
            role: "member".to_owned(),
            state: "active".to_owned(),
            must_change_password: false,
        },
        crate::identity::UserSummary {
            id: "ended".to_owned(),
            username: "ended".to_owned(),
            role: "member".to_owned(),
            state: "active".to_owned(),
            must_change_password: false,
        },
        crate::identity::UserSummary {
            id: "administrator".to_owned(),
            username: "administrator".to_owned(),
            role: "admin".to_owned(),
            state: "active".to_owned(),
            must_change_password: false,
        },
    ];
    let profiles = vec![crate::model_policy::PolicyProfileSummary {
        id: "team".to_owned(),
        name: "Team".to_owned(),
        default_effect: "deny".to_owned(),
        preferred_model_id: None,
        rate_tier: Default::default(),
        version: 1,
        assigned_users: 1,
        model_rules: 0,
        is_default_member_profile: false,
    }];
    let providers = vec!["opencode-go".to_owned()];
    let html =
        super::render_users_admin(&users, &profiles, &[], &facts, &providers, "csrf", "deny");
    assert!(html.contains("Assigned profile: Team"));
    assert!(html.contains("<option value=\"team\" selected>Team</option>"));
    assert!(html.contains("model-a deny"));
    assert!(html.contains("1500000 (1.5 USD)"));
    assert!(html.contains("laptop"));
    assert!(html.contains("2026-11-10T00:00:00Z"));
    assert!(html.contains("Unassigned. Models are denied until a profile is assigned."));
    assert!(!html.contains("credential-id"));
    assert!(!html.contains("selector"));
    assert!(!html.contains("digest"));
    assert!(html.contains("action=\"/admin/users/budget\""));
    assert!(html.contains("name=\"max_microdollars\""));
    assert!(html.contains("action=\"/admin/users/upstream/grant\""));
    assert!(html.contains("action=\"/admin/users/upstream/default\""));
    assert!(html.contains("opencode-go personal-go active"));
    assert!(html.contains("action=\"/admin/users/upstream/add\""));
    assert!(html.contains(
        "<input type=\"password\" name=\"secret\" maxlength=\"4096\" required autocomplete=\"off\">"
    ));
    assert!(!html.contains("value=\"sk-"));

    let member_row = html
        .split("<tr><th scope=\"row\">member</th>")
        .nth(1)
        .expect("member row renders")
        .split("</tr>")
        .next()
        .expect("member row closes");
    assert!(member_row.contains(
        "Preference: prepaid_first; effective order: prepaid_first; expiry: 2099-12-31 23:59:59; acknowledged: 2026-12-05 09:00:00."
    ));

    let open_row = html
        .split("<tr><th scope=\"row\">open</th>")
        .nth(1)
        .expect("open member row renders")
        .split("</tr>")
        .next()
        .expect("open member row closes");
    assert!(open_row.contains(
        "Preference: auto; effective order: plan_first; expiry: none; acknowledged: none."
    ));
    assert!(!open_row.contains("prepaid_first"));
    assert!(!open_row.contains("2026-12-05 09:00:00"));

    let ended_row = html
        .split("<tr><th scope=\"row\">ended</th>")
        .nth(1)
        .expect("ended member row renders")
        .split("</tr>")
        .next()
        .expect("ended member row closes");
    assert!(ended_row.contains(
        "Preference: prepaid_first (ended); effective order: plan_first; expiry: ended at 2025-12-31 23:59:59; acknowledged: 2025-12-01 12:34:56."
    ));
    assert!(!ended_row.contains("effective order: prepaid_first"));

    let administrator_row = html
        .split("<tr><th scope=\"row\">administrator</th>")
        .nth(1)
        .expect("administrator row renders")
        .split("</tr>")
        .next()
        .expect("administrator row closes");
    assert!(administrator_row.contains("<h3>Member spend preference</h3><p>Not applicable.</p>"));
    assert!(!administrator_row.contains("Preference:"));
    assert!(!administrator_row.contains("effective order:"));
}

#[test]
fn member_upstream_form_hides_the_key_until_self_service_is_allowed() {
    let providers = vec!["opencode-go".to_owned()];
    let rows = vec![(
        "opencode-go".to_owned(),
        "personal-go".to_owned(),
        "active".to_owned(),
    )];
    let denied = super::render_member_upstream(false, &rows, &providers, "csrf");
    assert!(denied.contains("not granted"));
    assert!(denied.contains("opencode-go"));
    assert!(!denied.contains("name=\"secret\""));
    assert!(!denied.contains("action=\"/my-account/upstreams\""));
    let allowed = super::render_member_upstream(true, &rows, &providers, "csrf");
    assert!(allowed.contains("name=\"secret\""));
    assert!(allowed.contains("action=\"/my-account/upstreams\""));
    assert!(allowed.contains("value=\"opencode-go\""));
    assert!(!allowed.contains("amazon"));
}

#[test]
fn a_truncated_usage_table_says_so() {
    // The notice is derived from the same cap the query applies, so the page
    // cannot claim a complete table when the query truncated it.
    let below_cap = super::usage_truncation_notice(super::USAGE_ROW_CAP - 1);
    assert!(below_cap.is_empty());
    let at_cap = super::usage_truncation_notice(super::USAGE_ROW_CAP);
    assert!(at_cap.contains("truncated"));
    assert!(at_cap.contains(&super::USAGE_ROW_CAP.to_string()));
    assert!(
        !at_cap.contains("raise the limit"),
        "the notice names the applied cap without telling the reader to edit the query"
    );
}

fn empty_usage_snapshot() -> crate::user_budget::AdminUsageSnapshot {
    crate::user_budget::AdminUsageSnapshot {
        day_start: "2026-11-10".to_owned(),
        month_start: "2026-11-01".to_owned(),
        rows: Vec::new(),
    }
}

#[test]
fn member_usage_names_the_window_and_admin_windows_stay_separate() {
    let mut snapshot = empty_usage_snapshot();
    snapshot.rows.push(crate::user_budget::AdminUsageWindowRow {
        username: "ada".to_owned(),
        model_id: "model-a".to_owned(),
        window: crate::user_budget::BudgetWindow::Day,
        window_start: snapshot.day_start.clone(),
        request_count: 7,
        token_count: 11,
        cost_microdollars: 1_500_000,
    });
    snapshot.rows.push(crate::user_budget::AdminUsageWindowRow {
        username: "ada".to_owned(),
        model_id: "model-a".to_owned(),
        window: crate::user_budget::BudgetWindow::Month,
        window_start: snapshot.month_start.clone(),
        request_count: 7,
        token_count: 11,
        cost_microdollars: 1_500_000,
    });
    let admin = super::render_usage_admin(&snapshot, "", "Nord");
    assert!(admin.contains("Current UTC day"));
    assert!(admin.contains("Current UTC month"));
    assert!(!admin.contains(">14<"), "{admin}");
    assert!(admin.contains("1.5 USD"));
    let usage = crate::user_budget::UserBudgetUsage {
        model_id: "model-a".to_owned(),
        window: crate::user_budget::BudgetWindow::Day,
        window_start: "2026-11-10".to_owned(),
        request_count: 7,
        token_count: 11,
        cost_microdollars: 0,
        provider_reported_microdollars: 0,
        local_estimated_microdollars: 0,
        reservation_fallback_microdollars: 0,
        unknown_token_requests: 0,
        unknown_cost_requests: 0,
    };
    let member = super::render_my_usage("ada", &[], &[usage], &[], &[], "Nord");
    assert!(member.contains(">day<"), "{member}");
    assert!(member.contains("Other people's consumption is not shown"));
}

#[test]
fn the_dashboard_shell_carries_a_skip_link_and_live_regions() {
    let html = super::render::render_dashboard_layout(
        "Page",
        "overview",
        "24h",
        "Nord",
        15,
        "<p>body</p>".to_owned(),
        false,
        "",
    );
    let first_focusable = html.find("<a ").expect("the first anchor");
    assert!(
        html[first_focusable..].starts_with("<a class=\"skip-link\""),
        "the skip link is not the first focusable element"
    );
    assert!(
        first_focusable < html.find("<header").expect("the topbar"),
        "the skip link is not the first focusable element"
    );
    assert!(html.contains("href=\"#dashboard-content\""));
    assert!(html.contains("id=\"dashboard-updated\" role=\"status\" aria-live=\"polite\""));
}

#[test]
fn the_theme_picker_preserves_the_page_query_parameters() {
    let html = super::render::render_dashboard_layout(
        "Page",
        "models",
        "24h",
        "Nord",
        15,
        "<p>body</p>".to_owned(),
        false,
        &super::dashboard_query_inputs(&[("account", "vendor/model"), ("used", "1")]),
    );
    assert!(html.contains("<input type=\"hidden\" name=\"account\" value=\"vendor/model\">"));
    assert!(html.contains("<input type=\"hidden\" name=\"used\" value=\"1\">"));
    assert!(html.contains("<input type=\"hidden\" name=\"period\" value=\"24h\">"));
}

#[test]
fn every_chart_canvas_carries_an_accessible_name() {
    let html = super::render_timeseries_page(
        &crate::db::DashboardData::default(),
        "24h",
        "Nord",
        &serde_json::json!({
            "bucket": "hour",
            "group_by": "provider_model",
            "metric": "requests",
            "limit": 12,
            "source": "empty",
            "degraded_reason": "rollup_empty",
            "buckets": [],
            "series": [],
            "points": [],
            "bucket_totals": [],
        }),
        None,
        None,
    );
    assert!(html.contains("role=\"img\""));
    assert!(html.contains("aria-label=\"Usage breakdown grouped by"));
    // The chart loading shell is a live region: the operator has to learn
    // that the chart is loading, and that it failed.
    let overview = super::render_overview(
        &crate::db::DashboardSummary {
            total_requests: 0,
            successful_requests: 0,
            error_requests: 0,
            total_input_tokens: 0,
            total_output_tokens: 0,
            total_cost_microdollars: 0,
            avg_latency_ms: 0.0,
            total_cache_read_tokens: 0,
            total_cache_write_tokens: 0,
            total_reasoning_tokens: 0,
            streamed_requests: 0,
            non_streamed_requests: 0,
            exact_count: 0,
            derived_count: 0,
            partial_count: 0,
            estimated_count: 0,
            unknown_count: 0,
            provider_reported_count: 0,
            provider_reported_cost_microdollars: 0,
            estimated_cost_sum_microdollars: 0,
            reservation_fallback_rows: 0,
            reservation_fallback_excess_microdollars: 0,
            total_bytes_received: 0,
            total_bytes_emitted: 0,
            total_providers: 0,
            avg_ttft_ms: 0.0,
            tokens_per_second: 0.0,
            p50_ttft_ms: 0.0,
            p99_ttft_ms: 0.0,
        },
        super::OverviewPage {
            accounts: &[],
            page_data: &crate::db::DashboardData::default(),
            period: "24h",
            theme: "Nord",
            refresh_interval_s: 60,
            show_disabled: false,
            health_snapshots: &[],
        },
    );
    assert!(
        overview.contains("class=\"chart-loading-shell\" role=\"status\" aria-live=\"polite\"")
    );
    assert!(overview.contains("aria-label=\"Requests and errors over the selected period\""));
}

#[test]
fn every_stylesheet_variable_resolves_in_every_bundled_theme() {
    // The stylesheet declares no custom properties of its own, so every
    // `var()` it reads has to come from the theme. A variable the theme does
    // not publish leaves the declaration invalid, and the browser drops it.
    let rules = dashboard_css_rules();
    let mut required: Vec<String> = Vec::new();
    let mut rest = rules.as_str();
    while let Some(index) = rest.find("var(") {
        rest = &rest[index + 4..];
        let Some(close) = rest.find(')') else {
            break;
        };
        let argument = &rest[..close];
        // A fallback makes the declaration valid on its own.
        if argument.contains(',') {
            continue;
        }
        let name = argument.trim().to_owned();
        if !name.starts_with("--") {
            continue;
        }
        if !required.contains(&name) {
            required.push(name);
        }
        rest = &rest[close..];
    }
    assert!(!required.is_empty(), "no stylesheet variable was found");
    for theme in super::THEME_NAMES {
        let css = super::theme_variables(theme);
        for name in &required {
            assert!(
                css.contains(&format!("{name}: ")),
                "theme {theme:?} does not publish {name}, which the stylesheet reads"
            );
        }
    }
}

#[test]
fn the_stylesheet_declares_no_custom_property_of_its_own() {
    // A property the stylesheet declares would have to be published by every
    // theme as well; the themes are the only owner of the variable set.
    let rules = dashboard_css_rules();
    let mut rest = rules.as_str();
    while let Some(index) = rest.find("--") {
        rest = &rest[index..];
        let name: String = rest
            .chars()
            .take_while(|character| {
                character.is_ascii_alphanumeric() || *character == '-' || *character == '_'
            })
            .collect();
        let after = &rest[name.len()..];
        if let Some(tail) = after.strip_prefix(':') {
            assert!(
                tail.trim_start().starts_with("var("),
                "the stylesheet declares {name}, which the themes do not publish"
            );
        }
        rest = after;
    }
}

/// Every raw `<table` opening outside the two shared-constant declarations
/// must sit inside a `.table-scroll` region or be handed to `scroll_table`.
fn table_scroll_violation(source: &str) -> Option<String> {
    // The only raw table openings that are not emitted markup are the two
    // shared opening constants in `render/layout.rs`; every other source's
    // raw opening is rendered and must be wrapped.
    if source.contains("const DASHBOARD_TABLE_OPEN:") {
        assert_eq!(
            source.matches("<table").count(),
            2,
            "the layout source opens raw tables only in the two shared constants"
        );
        assert_eq!(
            source.matches("const DASHBOARD_TABLE_OPEN:").count(),
            1,
            "the layout source has one full table-opening declaration"
        );
        assert_eq!(
            source
                .matches("const DASHBOARD_TABLE_OPEN_COMPACT:")
                .count(),
            1,
            "the layout source has one compact table-opening declaration"
        );
        return None;
    }
    let mut offset = 0;
    while let Some(index) = source[offset..].find("<table") {
        let absolute = offset + index;
        let start = absolute.saturating_sub(200);
        let window = &source[start..absolute];
        let inline = window.contains("table-scroll");
        let helper = window.contains("scroll_table(");
        if !(inline || helper) {
            return Some(format!(
                "a table is opened outside a .table-scroll wrapper: {}",
                &source[absolute..(absolute + 120).min(source.len())]
            ));
        }
        if inline {
            let tail = &source[absolute..];
            let Some(close) = tail.find("</table>") else {
                return Some("a table opening has no close".to_owned());
            };
            if !tail[close..].starts_with("</table></div>") {
                return Some(format!(
                    "a table opened in its own scroll region is not closed inside it: {}",
                    &tail[..close.min(120)]
                ));
            }
        }
        offset = absolute + "<table".len();
    }
    None
}

/// Every table is wrapped in the shared scroll region: the renderers either
/// open the wrapper around the table in the same string, or hand the table to
/// `scroll_table`, which supplies the wrapper itself.
#[test]
fn every_emitted_table_sits_in_a_scroll_region() {
    let admin = include_str!("render/admin.rs");
    assert!(
        admin.contains("class=\\\"table-scroll\\\" tabindex=\\\"0\\\" role=\\\"region\\\" aria-label=\\\"{}\\\">{table}</div>"),
        "the scroll_table helper does not wrap the table it is given"
    );
    for source in DASHBOARD_MARKUP_SOURCES {
        if let Some(violation) = table_scroll_violation(source) {
            panic!("{violation}");
        }
        for marker in ["{DASHBOARD_TABLE_OPEN}", "{DASHBOARD_TABLE_OPEN_COMPACT}"] {
            let mut offset = 0;
            while let Some(index) = source[offset..].find(marker) {
                let absolute = offset + index;
                let start = absolute.saturating_sub(200);
                let window = &source[start..absolute];
                let inline = window.contains("table-scroll");
                let helper = window.contains("scroll_table(");
                assert!(
                    inline || helper,
                    "a table is opened outside a .table-scroll wrapper: {}",
                    &source[absolute..(absolute + 120).min(source.len())]
                );
                if inline {
                    let tail = &source[absolute..];
                    let close = tail.find("</table>").expect("a table opening has no close");
                    assert!(
                        tail[close..].starts_with("</table></div>"),
                        "a table opened in its own scroll region is not closed inside it: {}",
                        &tail[..close.min(120)]
                    );
                }
                offset = absolute + marker.len();
            }
        }
    }
}

#[test]
fn the_scroll_region_guard_rejects_a_bare_raw_table() {
    let bare = r#"let body = "<table class=\"data\"><tbody></tbody></table>";"#;
    assert!(
        table_scroll_violation(bare).is_some(),
        "a bare raw table must be rejected by the scroll-region guard"
    );
    let wrapped = r#"let body = "<div class=\"table-scroll\" tabindex=\"0\" role=\"region\" aria-label=\"Example\"><table class=\"data\"><tbody></tbody></table></div>";"#;
    assert!(
        table_scroll_violation(wrapped).is_none(),
        "a raw table inside its own scroll region must be accepted"
    );
}

#[test]
fn every_console_button_is_themed_and_fingertip_sized() {
    let rules = dashboard_css_rules();
    let generic = rules
        .find(":where(button) {")
        .expect("the stylesheet has no generic button rule");
    let block = &rules[generic..(generic + 420).min(rules.len())];
    assert!(block.contains("background: var(--button-bg)"), "{block}");
    assert!(
        block.contains("border: 1px solid var(--button-border)"),
        "{block}"
    );
    assert!(block.contains("color: var(--page-text)"), "{block}");
    assert!(block.contains("cursor: pointer"), "{block}");
    assert!(block.contains("min-height: 44px"), "{block}");
    assert!(rules.contains(":where(button):hover"));
    assert!(rules.contains(":where(button):focus-visible"));
    // Component rules keep their own treatment.
    assert!(rules.contains(".filter-form button"));
    assert!(rules.contains(".topnav-refresh"));
}

#[test]
fn console_form_fields_stack_labels_above_controls() {
    let rules = dashboard_css_rules();
    assert!(rules.contains(".form-stack {\n  display: flex;\n  flex-direction: column;"));
    assert!(rules.contains(".form-field {\n  display: flex;\n  flex-direction: column;"));
    assert!(rules.contains(".form-field > label {\n  display: block;"));
    assert!(rules.contains(".field-help {\n  margin: 0;\n  color: var(--text-muted);"));
    assert!(rules.contains(".form-field > input,"));
    assert!(rules.contains(".form-field > label > textarea {"));
}

#[test]
fn the_console_shell_omits_the_scanline_and_watermark() {
    let rules = dashboard_css_rules();
    assert!(!rules.contains("body::before"));
    assert!(!rules.contains(".egg-background"));
    let html = super::render::render_dashboard_layout(
        "Page",
        "overview",
        "24h",
        "Nord",
        15,
        "<p>body</p>".to_owned(),
        false,
        "",
    );
    assert!(!html.contains("egg-background"));
    let standalone = super::dashboard_standalone_page("Usage", "usage", "Nord", "<p>b</p>");
    assert!(!standalone.contains("egg-background"));
}

#[test]
fn the_phone_card_grid_is_two_columns_with_an_odd_last_span() {
    let rules = dashboard_css_rules();
    assert!(rules.contains(
        "  .cards,\n  .cards.system-health {\n    grid-template-columns: repeat(2, minmax(0, 1fr));\n  }"
    ));
    assert!(
        rules.contains(
            "  .cards > .card:last-child:nth-child(odd) {\n    grid-column: 1 / -1;\n  }"
        )
    );
}

#[test]
fn the_console_navigation_is_one_scrollable_row() {
    let rules = dashboard_css_rules();
    let row = rules
        .find(
            ".topnav-links {\n    display: flex;\n    flex-direction: row;\n    flex-wrap: nowrap;",
        )
        .expect("the desktop link row is not a non-wrapping flex row");
    let block = &rules[row..(row + 420).min(rules.len())];
    assert!(block.contains("overflow-x: auto"), "{block}");
    assert!(block.contains("overflow-y: hidden"), "{block}");
    assert!(
        block.contains("overscroll-behavior-inline: contain"),
        "{block}"
    );
    let cue = rules
        .find(".topnav-links::after {")
        .expect("the link row has no continuation cue");
    let cue_block = &rules[cue..(cue + 260).min(rules.len())];
    assert!(cue_block.contains("position: sticky"), "{cue_block}");
    assert!(cue_block.contains("var(--topbar-bg)"), "{cue_block}");
    let link = rules
        .find("nav.topnav a {")
        .expect("the navigation has no destination rule");
    let link_block = &rules[link..(link + 260).min(rules.len())];
    assert!(
        link_block.contains("min-height: 44px"),
        "a navigation destination is not a 44px target: {link_block}"
    );
    let html = super::render::render_dashboard_layout(
        "Page",
        "overview",
        "24h",
        "Nord",
        15,
        "<p>body</p>".to_owned(),
        false,
        "",
    );
    let start = html
        .find("<div class=\"topnav-links\">")
        .expect("the shell has no scrollable link group");
    let end = html
        .find("</div><form method=\"get\" class=\"theme-selector\"")
        .expect("the theme picker is inside the link row");
    let links = &html[start..end];
    assert_eq!(links.matches("<a class=").count(), 24);
    assert!(!links.contains("theme-selector"));
}

#[test]
fn wide_tables_keep_their_first_column_visible() {
    let rules = dashboard_css_rules();
    assert!(rules.contains(".table-scroll > table.data th:first-child,"));
    assert!(
        rules.contains(
            ".table-scroll > table.data td:first-child {\n  position: sticky;\n  left: 0;"
        )
    );
    assert!(rules.contains("background: var(--card-bg);\n  z-index: 1;"));
    assert!(rules.contains(".table-scroll > table.data th:first-child {\n  background: var(--table-header-bg);\n  z-index: 2;"));
}

#[test]
fn the_site_page_editors_are_disclosed_and_settings_stay_visible() {
    let state = crate::public_site_content::PublicSiteState {
        revision: 0,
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
    };
    let branding = crate::public_site::PublicSiteBranding {
        brand_name: "EggPool".to_owned(),
        tagline: String::new(),
        intro: String::new(),
        pricing_copy: String::new(),
        primary_color: "#112233".to_owned(),
        accent_color: "#445566".to_owned(),
        terms_url: String::new(),
        privacy_url: String::new(),
        logo: None,
        favicon: None,
        digest: String::new(),
        diagnostics: Vec::new(),
    };
    let palette = super::public_palette("Cyber Red", &super::PublicPaletteOverrides::default());
    let html = super::render_site_admin(&state, &[], &branding, &palette, "Cyber Red", "csrf");
    assert_eq!(crate::public_site_content::PAGE_SLUGS.len(), 8);
    assert_eq!(
        html.matches("<details class=\"advanced-details\">").count(),
        8
    );
    assert_eq!(html.matches("action=\"/admin/site/page\"").count(), 8);
    assert_eq!(html.matches("name=\"slug\"").count(), 8);
    assert_eq!(html.matches("Save page").count(), 8);
    assert!(html.contains("(unpublished)"));
    assert!(html.contains("action=\"/admin/site/state\""));
    assert!(html.contains("Save site settings"));
    // The settings fields are visible before the first disclosed editor.
    let settings = html
        .find("Save site settings")
        .expect("the settings form is missing");
    let first_editor = html
        .find("<details class=\"advanced-details\">")
        .expect("no editor is disclosed");
    assert!(settings < first_editor);
    // The settings fields are wrapped in the shared form stack.
    assert!(html.contains("<div class=\"form-stack\">"));
    assert!(html.contains("<div class=\"form-field\"><label>Currency label"));
}

#[test]
fn the_timeseries_grouped_detail_is_disclosed() {
    let html = super::render_timeseries_page(
        &crate::db::DashboardData::default(),
        "24h",
        "Nord",
        &serde_json::json!({
            "bucket": "hour",
            "group_by": "provider_model",
            "metric": "requests",
            "limit": 12,
            "source": "empty",
            "degraded_reason": "rollup_empty",
            "buckets": [],
            "series": [],
            "points": [],
            "bucket_totals": [],
        }),
        None,
        None,
    );
    assert!(html.contains("<details class=\"advanced-details\"><summary>Grouped detail: hour buckets grouped by provider_model</summary>"));
    assert!(html.contains("</details>"));
    let disclosed = html.find("</details>").expect("the grouped detail closes");
    let aggregate = html
        .find("<h3>Aggregate per bucket</h3>")
        .expect("the aggregate table is missing");
    assert!(
        disclosed < aggregate,
        "the aggregate table is inside the disclosure"
    );
    assert!(html.contains("<h3>Usage breakdown</h3>"));
}

#[test]
fn the_billing_tables_state_an_empty_body_and_render_populated_rows() {
    let payments = super::render::PaymentsAdminFacts::default();
    let fresh_zero = crate::billing::summary::BillingSummaryRead {
        snapshot: Some(crate::billing::summary::DiagnosticSnapshot {
            pass_id: 1,
            pending_count: 0,
            delivered_count: 0,
            failed_count: 0,
            unbillable_count: 0,
            reconciled_bucket_count: 0,
            mismatch_count: 0,
            mismatch_delta_microdollars: 0,
            findings_truncated: false,
            started_at: "2026-01-01 00:00:00".to_owned(),
            completed_at: "2026-01-01 00:00:00".to_owned(),
            fresh: true,
        }),
        refresh: None,
        findings: Vec::new(),
    };
    let empty = super::render::render_billing_admin(super::render::BillingAdminInputs {
        revision: 0,
        tariffs: &[],
        settlements: &[],
        summary: Some(&fresh_zero),
        balances: &[],
        topups: &[],
        accounting_enabled: false,
        payments: &payments,
        csrf: "csrf",
    });
    for message in [
        "No member balance is recorded yet.",
        "No top-up request is recorded yet.",
        "No tariff revision is recorded yet.",
        "No settlement is recorded yet.",
    ] {
        assert!(empty.contains(message), "missing empty state: {message}");
    }
    assert_eq!(empty.matches("class=\"empty-row\"").count(), 4);
    assert!(!empty.contains("<tbody></tbody>"));
    assert!(!empty.contains("<tbody></tbody></table>"));

    let balances = [crate::billing::ledger::AccountBalanceRow {
        account_id: "acct-1".to_owned(),
        username: "ada".to_owned(),
        plan_microdollars: 2_500_000,
        prepaid_microdollars: 0,
        period_end: None,
        overflow_enabled: true,
        cache_matches_postings: true,
    }];
    let topups = [crate::billing::payments::TopupAdminRow {
        topup_request_id: "topup-1".to_owned(),
        account_id: "acct-1".to_owned(),
        amount_microdollars: 5_000_000,
        state: "pending".to_owned(),
        attempts: 1,
        last_outcome: None,
    }];
    let tariffs = [crate::billing::tariff::TariffListingEntry {
        provider_id: "openai".to_owned(),
        model_id: "gpt-test".to_owned(),
        input_price: Some(1),
        output_price: Some(2),
        cache_read_price: None,
        cache_write_price: None,
        status: crate::billing::tariff::TariffPriceStatus::Priced,
    }];
    let settlements = [crate::billing::delivery::SettlementAdminRow {
        settlement_id: "settlement-1".to_owned(),
        request_id: "request-1".to_owned(),
        user_id: "acct-1".to_owned(),
        amount_microdollars: 1_000,
        free: false,
        created_at: "2026-01-01 00:00:00".to_owned(),
        state: "delivered".to_owned(),
        attempts: 1,
        last_outcome: None,
        reference: None,
        delivered_at: None,
    }];
    let populated = super::render::render_billing_admin(super::render::BillingAdminInputs {
        revision: 1,
        tariffs: &tariffs,
        settlements: &settlements,
        summary: Some(&fresh_zero),
        balances: &balances,
        topups: &topups,
        accounting_enabled: false,
        payments: &payments,
        csrf: "csrf",
    });
    assert_eq!(populated.matches("class=\"empty-row\"").count(), 0);
    assert!(populated.contains("gpt-test"));
    assert!(populated.contains("topup-1"));
    assert!(populated.contains("settlement-1"));
    assert!(populated.contains(">ada<"));
}

#[test]
fn billing_diagnostic_states_are_explicit_and_never_zero_substituted() {
    use crate::billing::summary::{
        BillingSummaryRead, DIAGNOSTIC_SCAN_COUNT, DiagnosticRefreshState, DiagnosticSnapshot,
    };
    use crate::db::domains::billing_ledger::ReconciliationRow;
    use crate::server::dashboard::render::{BillingAdminInputs, render_billing_admin};

    let payments = super::render::PaymentsAdminFacts::default();
    let render = |summary: Option<&BillingSummaryRead>| {
        render_billing_admin(BillingAdminInputs {
            revision: 0,
            tariffs: &[],
            settlements: &[],
            summary,
            balances: &[],
            topups: &[],
            accounting_enabled: false,
            payments: &payments,
            csrf: "csrf",
        })
    };

    let unavailable = render(None);
    assert!(unavailable.contains(
        "Billing diagnostic summary is unavailable; delivery and reconciliation counts are unknown, not zero."
    ));
    assert!(!unavailable.contains("Pending deliveries:"));
    assert!(!unavailable.contains("Every cached bucket equals the sum of its postings."));

    let unknown = BillingSummaryRead {
        snapshot: None,
        refresh: None,
        findings: Vec::new(),
    };
    let unknown_html = render(Some(&unknown));
    assert!(unknown_html.contains("not yet computed"));
    assert!(unknown_html.contains(
        "Billing diagnostic summary is not yet computed; delivery and unbillable counts are unknown, not zero."
    ));
    assert!(!unknown_html.contains("Pending deliveries:"));
    assert!(unknown_html.contains(
        "Reconciliation findings are unknown because no complete diagnostic snapshot exists."
    ));

    let in_progress = BillingSummaryRead {
        snapshot: None,
        refresh: Some(DiagnosticRefreshState {
            pass_id: 4,
            started_at: "2026-01-01 00:00:00".to_owned(),
            updated_at: "2026-01-01 00:00:00".to_owned(),
            stale: false,
            completed_scans: 1,
        }),
        findings: Vec::new(),
    };
    let in_progress_html = render(Some(&in_progress));
    assert_eq!(DIAGNOSTIC_SCAN_COUNT, 3);
    assert!(in_progress_html.contains(
        "Billing diagnostic summary refresh is in progress (1 of 3 scans complete); counts remain unknown until the refresh completes."
    ));
    assert!(in_progress_html.contains("Billing diagnostic summary is in progress;"));
    assert!(!in_progress_html.contains("Pending deliveries:"));
    assert!(!in_progress_html.contains("Failed:"));

    let stale = BillingSummaryRead {
        snapshot: Some(DiagnosticSnapshot {
            pass_id: 3,
            pending_count: 2,
            delivered_count: 7,
            failed_count: 1,
            unbillable_count: 4,
            reconciled_bucket_count: 9,
            mismatch_count: 0,
            mismatch_delta_microdollars: 0,
            findings_truncated: false,
            started_at: "2026-01-01 00:00:00".to_owned(),
            completed_at: "2026-01-01 00:05:00".to_owned(),
            fresh: false,
        }),
        refresh: None,
        findings: Vec::new(),
    };
    let stale_html = render(Some(&stale));
    assert!(stale_html.contains(
        "Billing diagnostic snapshot is stale (completed at 2026-01-01 00:05:00); delivery and unbillable counts are the last complete snapshot, not current zeros."
    ));
    assert!(stale_html.contains("Pending deliveries: 2"));
    assert!(stale_html.contains("Failed: 1"));
    assert!(stale_html.contains("Unbillable completed logical requests in the last seven days: 4"));
    assert!(stale_html.contains("Every cached bucket equals the sum of its postings."));

    let findings = (0..16)
        .map(|index| ReconciliationRow {
            account_id: format!("acct-{index:02}"),
            bucket: "prepaid".to_owned(),
            cached_microdollars: 1_050,
            posted_microdollars: 1_000,
            delta_microdollars: 50,
        })
        .collect::<Vec<_>>();
    let truncated = BillingSummaryRead {
        snapshot: Some(DiagnosticSnapshot {
            pass_id: 5,
            pending_count: 0,
            delivered_count: 12,
            failed_count: 0,
            unbillable_count: 0,
            reconciled_bucket_count: 20,
            mismatch_count: 20,
            mismatch_delta_microdollars: 1_000,
            findings_truncated: true,
            started_at: "2026-01-01 00:00:00".to_owned(),
            completed_at: "2026-01-01 00:06:00".to_owned(),
            fresh: true,
        }),
        refresh: None,
        findings,
    };
    let truncated_html = render(Some(&truncated));
    assert!(
        truncated_html
            .contains("Billing diagnostic snapshot completed at 2026-01-01 00:06:00 (fresh).")
    );
    assert!(truncated_html.contains("20 bucket(s) diverged with net delta"));
    assert!(
        truncated_html.contains("Findings are truncated: showing 16 of 20 mismatched bucket(s).")
    );
    assert_eq!(truncated_html.matches("<tr><td>acct-").count(), 16);
    assert!(!truncated_html.contains("Every cached bucket equals the sum of its postings."));
}

#[test]
fn billing_and_status_handlers_never_call_full_history_scan_helpers() {
    for source in [include_str!("billing.rs"), include_str!("../health.rs")] {
        for banned in [
            "delivery_counts",
            "unbillable_request_count",
            "billing_ledger::reconciliation",
            "ledger::reconciliation",
        ] {
            assert!(
                !source.contains(banned),
                "a request handler references the full-history helper {banned}"
            );
        }
    }
}

#[test]
fn the_console_theme_endpoint_serves_the_text_projection() {
    let assets = include_str!("assets.rs");
    assert!(assets.contains("console_theme_variables(selected_theme(requested))"));
    assert!(assets.contains("let css = console_theme_variables(selected_theme(requested));"));
    assert!(!assets.contains("let css = theme_variables("));
    for theme in super::THEME_NAMES {
        let raw = super::theme_variables(theme);
        let projected = super::console_theme_variables(theme);
        assert_eq!(raw.matches("--").count(), 52);
        assert_eq!(
            projected.matches("--").count(),
            raw.matches("--").count(),
            "theme {theme:?} changed the variable set"
        );
        if *theme == super::DEFAULT_THEME {
            assert_ne!(
                projected, raw,
                "the default theme's failing text roles are not projected"
            );
        }
    }
}

#[test]
fn the_console_standalone_page_is_exposed_only_to_the_server() {
    let layout = include_str!("render/layout.rs");
    assert!(layout.contains("pub(in crate::server) fn dashboard_standalone_page("));
    assert!(!layout.contains("pub fn dashboard_standalone_page("));
    assert!(layout.contains("pub(in crate::server::dashboard) fn member_standalone_page("));
    assert!(
        include_str!("render/mod.rs")
            .contains("pub(in crate::server) use layout::dashboard_standalone_page;")
    );
    assert!(
        include_str!("mod.rs")
            .contains("pub(in crate::server) use render::dashboard_standalone_page;")
    );
    // The narrow exposure reaches crate::server, which M025 consumes.
    let page =
        crate::server::dashboard::dashboard_standalone_page("Audit", "usage", "Nord", "<p>b</p>");
    assert!(page.contains("class=\"topnav-menu\""));
}

async fn admin_loader_test_database() -> (tempfile::TempDir, crate::db::Database) {
    let directory = tempfile::tempdir().expect("temporary admin loader database");
    let database = crate::db::Database::open(crate::db::DatabaseConfig {
        path: directory
            .path()
            .join("admin-loaders.sqlite3")
            .to_string_lossy()
            .into_owned(),
        ..crate::db::DatabaseConfig::default()
    })
    .await
    .expect("database opens");
    crate::db::MigrationRunner::new(&database)
        .run()
        .await
        .expect("migrations run");
    (directory, database)
}

async fn insert_loader_users(database: &crate::db::Database, start: usize, end: usize) {
    database
        .call(move |connection| {
            for index in start..end {
                let id = format!("user-{index:03}");
                let username = format!("user-{index:03}");
                connection.execute(
                    "INSERT INTO users(id, username, normalized_username, password_hash, role, state,
                                        must_change_password, auth_epoch, created_at, updated_at)
                     VALUES (?1, ?2, ?3, 'unused-test-hash', 'member', 'active', 0, 1,
                             datetime('now'), datetime('now'))",
                    (&id, &username, &username),
                )?;
            }
            Ok(())
        })
        .await
        .expect("users insert");
}

#[tokio::test]
async fn admin_user_facts_loader_keeps_a_constant_database_call_count() {
    let (_directory, database) = admin_loader_test_database().await;
    insert_loader_users(&database, 0, 1).await;
    database
        .call(|connection| {
            connection.execute(
                "INSERT INTO user_budget_rules(user_id, model_id, \"window\", max_requests,
                                               enforcement, source, version, created_at, updated_at)
                 VALUES ('user-000', NULL, 'day', 5, 'estimated', 'adhoc', 1,
                         datetime('now'), datetime('now'))",
                [],
            )?;
            connection.execute(
                "INSERT INTO user_credentials(id, user_id, selector, digest, scopes, label, created_at)
                 VALUES ('cred-old', 'user-000', 'sel-old', 'digest-old', 'inference', 'old',
                         '2026-01-01 00:00:00'),
                        ('cred-new', 'user-000', 'sel-new', 'digest-new', 'inference', 'new',
                         '2026-01-02 00:00:00')",
                [],
            )?;
            connection.execute(
                "INSERT INTO personal_upstream_grants(scope, user_id, effect, updated_by, updated_at)
                 VALUES ('user', 'user-000', 'deny', 'test', datetime('now'))",
                [],
            )?;
            connection.execute(
                "INSERT INTO personal_upstream_bindings(provider_id, account_name, user_id, state,
                                                        created_at, updated_at)
                 VALUES ('provider-a', 'acct-a', 'user-000', 'active',
                         datetime('now'), datetime('now'))",
                [],
            )?;
            Ok(())
        })
        .await
        .expect("user fact fixtures");

    let before_small = database.stats().calls;
    let small = super::admin::load_users_admin_data(&database)
        .await
        .expect("small roster loads");
    let small_calls = database.stats().calls - before_small;
    assert_eq!(small.users.len(), 1);
    let small_facts = small.facts.get("user-000").expect("facts for user");
    assert_eq!(small_facts.rules.len(), 1);
    assert_eq!(small_facts.rules[0].max_requests, Some(5));
    assert_eq!(
        small_facts
            .credentials
            .iter()
            .map(|credential| credential.id.as_str())
            .collect::<Vec<_>>(),
        vec!["cred-new", "cred-old"]
    );
    assert_eq!(small_facts.upstream_grant, "deny");
    assert_eq!(
        small_facts.upstreams,
        vec![(
            "provider-a".to_owned(),
            "acct-a".to_owned(),
            "active".to_owned()
        )]
    );
    let spend = small_facts
        .spend_preference
        .as_ref()
        .expect("member spend preference");
    assert_eq!(
        spend.preference,
        crate::billing::ledger::SpendPreference::Auto
    );

    insert_loader_users(&database, 1, 500).await;
    let before_large = database.stats().calls;
    let large = super::admin::load_users_admin_data(&database)
        .await
        .expect("maximum roster loads");
    let large_calls = database.stats().calls - before_large;
    assert_eq!(large.users.len(), 500);
    assert_eq!(large.users[0].id, "user-000");
    assert_eq!(large.users[499].id, "user-499");
    assert_eq!(
        small_calls, large_calls,
        "admin user facts must use a constant number of database calls"
    );
    let untouched = large.facts.get("user-499").expect("facts for last user");
    assert!(untouched.rules.is_empty());
    assert!(untouched.credentials.is_empty());
    assert_eq!(untouched.upstream_grant, "inherit");
    assert!(untouched.upstreams.is_empty());
    assert!(untouched.spend_preference.is_some());

    database.close().await.expect("database closes");
}

#[tokio::test]
async fn admin_plan_details_loader_keeps_a_constant_database_call_count() {
    let (_directory, database) = admin_loader_test_database().await;
    insert_loader_users(&database, 0, 1).await;
    database
        .call(|connection| {
            connection.execute(
                "INSERT INTO commercial_plans(id, name, description, price_microdollars, interval, version)
                 VALUES ('plan-000', 'Plan 0', 'plan fixture', 1000, 'month', 1)",
                [],
            )?;
            connection.execute(
                "INSERT INTO commercial_plan_limits(plan_id, model_id, \"window\", max_requests, enforcement)
                 VALUES ('plan-000', NULL, 'day', 10, 'estimated')",
                [],
            )?;
            Ok(())
        })
        .await
        .expect("plan fixture");

    let before_small = database.stats().calls;
    let small = super::admin::load_plans_admin_data(&database)
        .await
        .expect("small plan set loads");
    let small_calls = database.stats().calls - before_small;
    assert_eq!(small.details.len(), 1);
    assert_eq!(small.details[0].plan.id, "plan-000");
    assert_eq!(small.details[0].limits.len(), 1);
    assert_eq!(small.details[0].limits[0].max_requests, Some(10));
    assert_eq!(
        small.names.get("user-000").map(String::as_str),
        Some("user-000")
    );

    database
        .call(|connection| {
            for index in 1..50 {
                let id = format!("plan-{index:03}");
                let name = format!("Plan {index}");
                connection.execute(
                    "INSERT INTO commercial_plans(id, name, description, price_microdollars, interval, version)
                     VALUES (?1, ?2, 'plan fixture', 1000, 'month', 1)",
                    (&id, &name),
                )?;
                connection.execute(
                    "INSERT INTO commercial_plan_limits(plan_id, model_id, \"window\", max_requests, enforcement)
                     VALUES (?1, NULL, 'day', ?2, 'estimated')",
                    (&id, index as i64),
                )?;
            }
            Ok(())
        })
        .await
        .expect("large plan fixture");

    let before_large = database.stats().calls;
    let large = super::admin::load_plans_admin_data(&database)
        .await
        .expect("maximum plan set loads");
    let large_calls = database.stats().calls - before_large;
    assert_eq!(large.details.len(), 50);
    assert_eq!(large.details[0].plan.id, "plan-000");
    assert_eq!(large.details[49].plan.id, "plan-049");
    assert_eq!(
        large.details[49].limits[0].max_requests,
        Some(49),
        "limits stay grouped with their own plan"
    );
    assert_eq!(
        small_calls, large_calls,
        "admin plan details must use a constant number of database calls"
    );
    let service = crate::commercial_plan::CommercialPlanService::new(database.clone());
    let one = service.show("plan-000").await.expect("show plan");
    assert_eq!(large.details[0], one);

    database.close().await.expect("database closes");
}

#[test]
fn admin_handlers_do_not_await_per_user_or_per_plan_reads() {
    let source = include_str!("admin.rs");
    for forbidden in [
        "billing.spend_preference(&user.id).await",
        "budgets.rules(&user.id).await",
        "identity::list_user_credentials(&state.database, &user.id).await",
        "personal_upstream::stored_user_grant(&state.database, &user.id).await",
        "personal_upstream::list_bindings(&state.database, Some(&user.id)).await",
        "service.show(&plan.id).await",
        "for plan in plans",
    ] {
        assert!(
            !source.contains(forbidden),
            "admin handler contains a row-proportional await/read: {forbidden}"
        );
    }
    let loop_start = source
        .find("for user in &users {")
        .expect("the synchronous user fact loop is present");
    let loop_end = source[loop_start..]
        .find("facts.insert(")
        .expect("the fact map insertion follows the loop body")
        + loop_start;
    assert!(
        !source[loop_start..loop_end].contains(".await"),
        "the per-user fact loop must not await"
    );
    assert!(source.contains("service.details().await"));
    assert!(source.contains("billing.admin_spend_preferences().await"));
    assert!(source.contains("budgets.admin_rules().await"));
    assert!(source.contains("identity::admin_user_credentials(database)"));
    assert!(source.contains("personal_upstream::admin_stored_user_grants(database)"));
    assert!(source.contains("personal_upstream::admin_bindings(database)"));
}

#[test]
fn the_model_facts_form_clears_all_benchmarks_without_duplicating_benchmark_name() {
    let html = super::render::render_model_facts_form(
        "model-a",
        &super::render::ModelFactsDraft::default(),
        "csrf",
    );
    assert!(
        html.contains(
            r#"<button type="submit" name="clear_all" value="1">Clear every benchmark</button>"#
        ),
        "{html}"
    );
    assert!(!html.contains(r#"name="benchmark_name" value=""#), "{html}");
    assert!(
        html.contains(r#"<select name="hidden"><option value="">Unchanged</option>"#),
        "{html}"
    );
}

#[test]
fn the_offering_editor_reads_declared_state_from_the_full_published_set() {
    let declared = vec![
        "model-a".to_owned(),
        "model-b".to_owned(),
        "model-z".to_owned(),
    ];
    let published = vec!["model-a".to_owned(), "model-z".to_owned()];
    let models = vec![
        super::render::OfferingModel {
            model_id: "model-a".to_owned(),
            display_name: "Model A".to_owned(),
            declared: true,
        },
        super::render::OfferingModel {
            model_id: "model-b".to_owned(),
            display_name: "Model B".to_owned(),
            declared: true,
        },
    ];
    let html = super::render::render_offering_admin(
        &declared,
        &published,
        &models,
        &["model-b".to_owned()],
        501,
        "csrf",
    );
    assert!(
        html.contains("3 declared, 2 published, 1 withheld."),
        "{html}"
    );
    assert!(
        html.contains("<code>model-z</code></td><td>Published</td>"),
        "a declared model past the display cap is still published: {html}"
    );
    assert!(
        html.contains("<code>model-b</code></td><td>Withheld</td>"),
        "{html}"
    );
    assert!(
        html.contains("This instance serves 501 models; the list below names the first 2."),
        "{html}"
    );
}
