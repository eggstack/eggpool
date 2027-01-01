use std::io::IsTerminal;

use super::*;

#[derive(Debug, Deserialize)]
pub(super) struct PeriodQuery {
    period: Option<String>,
    theme: Option<String>,
    show_disabled: Option<String>,
    account: Option<String>,
    used: Option<String>,
    info_status: Option<String>,
    availability: Option<String>,
    #[serde(rename = "type")]
    event_type: Option<String>,
    limit: Option<usize>,
}

#[derive(Debug, Default)]
pub(super) struct ModelFilters {
    account: Option<String>,
    used: Option<String>,
    info_status: Option<String>,
    availability: Option<String>,
    event_type: Option<String>,
    trace_limit: Option<usize>,
    /// Grouped-timeseries controls from the `/timeseries` filter form. These
    /// were previously rendered but never read, so submitting the form
    /// produced a byte-identical page while the controls looked live. Nested
    /// rather than a separate parameter so the page helpers stay within the
    /// clippy argument budget.
    timeseries: Option<TimeseriesFilters>,
    /// Bandwidth-page account filter. The page rendered this select and read
    /// nothing, so submitting it produced a byte-identical page while the
    /// control looked live — the same defect the timeseries controls had.
    bandwidth: Option<BandwidthFilters>,
}

/// Grouped-timeseries controls from the `/timeseries` filter form. These were
/// previously rendered but never read, so submitting the form produced a
/// byte-identical page while the controls appeared to be live.
#[derive(Debug, Default, Clone)]
pub(super) struct TimeseriesFilters {
    bucket: Option<String>,
    group_by: Option<String>,
    metric: Option<String>,
    limit: Option<usize>,
    account: Option<String>,
    model: Option<String>,
}

/// Account filter from the `/bandwidth` filter form. The totals it scopes are
/// per-account byte counters; the 180-day heatmap is an all-account rollup and
/// says so on the page.
#[derive(Debug, Default, Clone)]
pub(super) struct BandwidthFilters {
    account: Option<String>,
}

#[derive(Debug, Clone)]
pub(super) struct RoutingTraceSnapshot {
    mode: String,
    sample_rate: f64,
    status: String,
    accepted: u64,
    written: u64,
    dropped: u64,
    queue_depth: u64,
    queue_capacity: u64,
}

impl Default for RoutingTraceSnapshot {
    fn default() -> Self {
        Self {
            mode: "off".to_owned(),
            sample_rate: 0.0,
            status: "Off".to_owned(),
            accepted: 0,
            written: 0,
            dropped: 0,
            queue_depth: 0,
            queue_capacity: 0,
        }
    }
}

/// The generation's automatic model-info lifecycle state used by the console
/// to describe empty stores and the Next refresh card truthfully.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct ModelInfoLifecycleView {
    read_error: bool,
    enabled: bool,
    provider_catalog_enabled: bool,
    max_models_per_cycle_positive: bool,
    automatic_work_possible: bool,
    automatic_cadence: bool,
}

impl Default for ModelInfoLifecycleView {
    fn default() -> Self {
        Self {
            read_error: false,
            enabled: true,
            provider_catalog_enabled: true,
            max_models_per_cycle_positive: true,
            automatic_work_possible: false,
            automatic_cadence: false,
        }
    }
}

impl ModelInfoLifecycleView {
    pub(super) fn from_config(read_error: bool, config: &Config) -> Self {
        let provider_catalog_enabled = config.model_info.sources.provider_catalog.enabled;
        let max_models_per_cycle_positive = config.model_info.max_models_per_cycle > 0;
        let materialization_possible =
            config.model_info.enabled && provider_catalog_enabled && max_models_per_cycle_positive;
        let automatic_work_possible = materialization_possible
            && ((config.models.startup_refresh && config.model_info.startup_refresh)
                || config.models.refresh_interval_s > 0);
        Self {
            read_error,
            enabled: config.model_info.enabled,
            provider_catalog_enabled,
            max_models_per_cycle_positive,
            automatic_work_possible,
            automatic_cadence: materialization_possible && config.models.refresh_interval_s > 0,
        }
    }

    pub(super) fn unavailable(read_error: bool) -> Self {
        Self {
            read_error,
            ..Self::default()
        }
    }

    fn materialization_enabled(self) -> bool {
        self.enabled && self.provider_catalog_enabled && self.max_models_per_cycle_positive
    }
}

#[derive(Debug, Deserialize)]
pub(super) struct TimeseriesQuery {
    period: Option<String>,
    bucket: Option<String>,
    account: Option<String>,
    model: Option<String>,
    group_by: Option<String>,
    metric: Option<String>,
    limit: Option<usize>,
    theme: Option<String>,
}

#[derive(Debug, Deserialize)]
pub(super) struct ThemeQuery {
    theme: Option<String>,
}

pub(super) struct OverviewPage<'a> {
    accounts: &'a [db::Account],
    page_data: &'a db::DashboardData,
    period: &'a str,
    theme: &'a str,
    refresh_interval_s: u64,
    show_disabled: bool,
    health_snapshots: &'a [crate::health::AccountHealthSnapshot],
}

mod admin;
mod api;
mod assets;
mod billing;
mod format;
mod invitations;
mod model_facts;
mod offering;
mod render;
mod response;
mod routes;
mod site;
#[cfg(test)]
mod tests;

use api::{
    escape_script_end_tags, grouped_timeseries_json, grouped_timeseries_projection,
    normalize_period, normalized_bucket, normalized_group_by,
};
use format::*;
use render::OfferingModel;
// The public-site renderer reuses the dashboard's escaping and HTML response
// helpers instead of owning a second copy of either.
use crate::theme::*;
use crate::user_budget::USAGE_ROW_CAP;
pub(in crate::server) use format::{format_microdollar_usd, html_escape};
pub(in crate::server) use render::dashboard_standalone_page;
use render::{
    AdmissionCeiling, DASHBOARD_TABLE_OPEN, MemberVocabulary, ModelFactsDraft, UserAdminFacts,
    dashboard_page_with_body, dashboard_query_inputs, member_standalone_page,
    render_dashboard_page_body, render_invitations_admin, render_member_upstream,
    render_model_detail, render_my_usage, render_offering_admin, render_overview,
    render_plans_admin, render_profiles_admin, render_routing_policy, render_site_admin,
    render_site_page_editor, render_site_pages_admin, render_usage_admin, render_users_admin,
    summary_json,
};
#[cfg(test)]
use render::{DASHBOARD_TABLE_OPEN_COMPACT, usage_truncation_notice};
#[cfg(test)]
use render::{
    format_runtime_age, host_platform_label, load_average_summary, render_bandwidth_heatmap,
    render_bandwidth_page, render_models_page, render_reliability_page, render_timeseries_page,
    render_token_heatmap, render_traces_page,
};
pub(in crate::server) use response::apply_public_html_security_headers;
pub(in crate::server) use response::html_response;
pub(in crate::server) use response::public_html_response;
use response::static_response;

pub(super) use admin::{
    account_page_for_role, add_member_upstream, add_upstream_account, assign_user_plan,
    assign_user_profile, audit_export, audit_page, create_personal_token, create_profile,
    create_user, delete_profile, issue_admin_token, my_account_page, my_models_page, plans_page,
    profiles_page, registration_page, remove_instance_budget, remove_member_upstream,
    remove_profile_rule, remove_routing_capacity, remove_routing_metadata,
    remove_routing_model_policy, remove_upstream_account, remove_user_override,
    reset_user_password, revoke_personal_token, revoke_user_tokens, routing_policy_page,
    set_default_member_profile, set_instance_budget, set_prepaid_profile, set_profile_preference,
    set_profile_rule, set_registration_settings, set_routing_capacity, set_routing_metadata,
    set_routing_mode, set_routing_model_policy, set_upstream_default, set_upstream_grant,
    set_user_budget, set_user_override, set_user_state, unassign_user_plan, update_profile,
    usage_page, users_page,
};
pub(super) use api::{
    grouped_timeseries_api, stats_cache_observability, stats_cache_stability,
    stats_request_segmentation, stats_request_shaping, stats_transcoding, summary, timeseries_api,
};
pub(super) use assets::{static_chart_js, static_css, static_favicon, static_js, theme_css};
pub(super) use billing::{
    adjust_account_balance, billing_page, grant_account_allowance, member_auto_topup,
    member_consent_submit, member_plan_checkout, member_topup_checkout, reenable_account_topup,
    retry_billing_settlement, set_billing_tariff, set_member_overflow, set_member_spend_preference,
};
pub(super) use invitations::{create_invitation, invitations_page, revoke_invitation};
pub(super) use model_facts::set_model_facts;
pub(super) use offering::{offering_page, set_offering};
pub(super) use response::{apply_html_security_headers, degraded, json_response};
pub(super) use routes::{
    accounts_page, bandwidth_page, cache_page, events_page, latency_page, model_detail_page,
    models_page, overview, overview_page, pings_page, reliability_page, routing_page, runtime_page,
    sync_accounts, timeseries_page, traces_page,
};
pub(super) use site::{
    create_plan, preview_markdown_page, remove_markdown_page, save_markdown_page,
    set_plan_public_listing, set_public_site_page, set_public_site_state, site_editor_page,
    site_page_editor, site_pages_page, update_plan,
};
