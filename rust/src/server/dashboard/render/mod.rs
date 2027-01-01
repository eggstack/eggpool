use super::*;

mod accounts;
mod admin;
mod billing;
mod cache;
mod diagnostics;
mod invitations;
mod layout;
mod models;
mod offering;
mod overview;
mod routing_policy;
mod runtime;
mod site;
mod telemetry;

pub(super) use accounts::*;
pub(super) use admin::*;
pub(super) use billing::*;
pub(super) use cache::*;
pub(super) use diagnostics::*;
pub(super) use invitations::*;
pub(in crate::server) use layout::dashboard_standalone_page;
pub(super) use layout::{
    DASHBOARD_TABLE_OPEN, DASHBOARD_TABLE_OPEN_COMPACT, body_requires_chart_runtime,
    dashboard_empty, dashboard_header, dashboard_page_with_body, dashboard_period_selector,
    dashboard_query_inputs, member_standalone_page, render_dashboard_layout,
};
pub(super) use models::*;
pub(super) use offering::*;
pub(super) use overview::*;
pub(super) use routing_policy::*;
pub(super) use runtime::*;
pub(super) use site::*;
pub(super) use telemetry::*;

#[allow(clippy::too_many_arguments)]
pub(in crate::server::dashboard) fn render_dashboard_page_body(
    title: &str,
    active_nav: &str,
    period: &str,
    theme: &str,
    data: &db::DashboardData,
    summary: &db::DashboardSummary,
    observability: &Value,
    runtime_diagnostics: Option<&crate::runtime_lifecycle::RuntimeDiagnosticsSnapshot>,
    runtime_uptime: std::time::Duration,
    model_info: &[Value],
    model_info_lifecycle: ModelInfoLifecycleView,
    show_disabled: bool,
    model_filters: &ModelFilters,
    health_snapshots: &[crate::health::AccountHealthSnapshot],
    provider_priorities: &std::collections::BTreeMap<String, u32>,
    timeseries_projection: Option<&Value>,
    routing_trace: &RoutingTraceSnapshot,
) -> String {
    let mut body = if matches!(
        active_nav,
        "accounts"
            | "models"
            | "latency"
            | "events"
            | "timeseries"
            | "bandwidth"
            | "pings"
            | "reliability"
            | "routing"
            | "traces"
            | "runtime"
            | "cache"
    ) {
        String::new()
    } else {
        dashboard_header(title, period, theme)
    };
    match active_nav {
        "accounts" => body.push_str(&render_accounts_page(
            data,
            period,
            theme,
            show_disabled,
            health_snapshots,
        )),
        "models" => body.push_str(&render_models_page(
            data,
            period,
            theme,
            model_info,
            model_info_lifecycle,
            model_filters,
            provider_priorities,
        )),
        "latency" => body.push_str(&render_latency_page(data, period, theme)),
        "events" => body.push_str(&render_events_page(
            data,
            period,
            theme,
            model_filters.event_type.as_deref().unwrap_or_default(),
        )),
        "timeseries" => {
            let timeseries_filters = model_filters.timeseries.as_ref();
            let active_account = timeseries_filters
                .and_then(|filters| filters.account.as_deref())
                .filter(|value| !value.is_empty());
            let active_model = timeseries_filters
                .and_then(|filters| filters.model.as_deref())
                .filter(|value| !value.is_empty());
            body.push_str(&render_timeseries_page(
                data,
                period,
                theme,
                timeseries_projection.unwrap_or(&Value::Null),
                active_account,
                active_model,
            ));
        }
        "bandwidth" => body.push_str(&render_bandwidth_page(
            data,
            period,
            theme,
            model_filters
                .bandwidth
                .as_ref()
                .and_then(|filters| filters.account.as_deref()),
        )),

        "pings" => body.push_str(&render_pings_page(data, period, theme)),
        "reliability" => body.push_str(&render_reliability_page(data, period, theme)),
        "routing" => body.push_str(&render_routing_page(data, period, theme, routing_trace)),
        "traces" => body.push_str(&render_traces_page(
            data,
            period,
            theme,
            model_filters.trace_limit.unwrap_or(50).clamp(10, 500),
        )),
        "runtime" => body.push_str(&render_runtime_page(
            data,
            summary,
            observability,
            runtime_diagnostics,
            runtime_uptime,
        )),
        "cache" => body.push_str(&render_cache_page(data, observability, period, theme)),
        _ => body.push_str(&dashboard_empty(title, "No data available.")),
    }
    body
}
