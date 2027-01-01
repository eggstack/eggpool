use super::*;

pub(in crate::server) async fn overview(
    State(state): State<AppState>,
    Query(query): Query<PeriodQuery>,
) -> Response {
    overview_page(state, query).await
}

/// The overview page without the query extractor.
///
/// The front door renders the console for a signed-in operator, so the page
/// body must be reachable from a handler that has already decided which
/// surface answers.
pub(in crate::server) async fn overview_page(state: AppState, query: PeriodQuery) -> Response {
    let period = match normalize_period(query.period.as_deref()) {
        Ok(period) => period,
        Err(response) => return *response,
    };
    let repository = db::domains::usage::UsageRollupRepository::new(&state.database);
    let summary = match repository.dashboard_summary_basic(period).await {
        Ok(summary) => summary,
        Err(_) => return degraded("dashboard data unavailable"),
    };
    let accounts = match db::AccountRepository::new(&state.database).list_all().await {
        Ok(accounts) => accounts,
        Err(_) => return degraded("dashboard data unavailable"),
    };
    let page_data = match db::domains::dashboard::DashboardRepository::new(&state.database)
        .load(period)
        .await
    {
        Ok(data) => data,
        Err(_) => return degraded("dashboard data unavailable"),
    };
    let theme_name = selected_theme(
        query
            .theme
            .as_deref()
            .unwrap_or(&state.server.dashboard_theme),
    );
    let show_disabled = query.show_disabled.as_deref() == Some("1");
    let health_snapshots = state
        .runtime
        .acquire()
        .await
        .ok()
        .map(|lease| {
            lease
                .generation()
                .inference()
                .router_handle()
                .health_snapshots()
        })
        .unwrap_or_default();
    let html = render_overview(
        &summary,
        OverviewPage {
            accounts: &accounts,
            page_data: &page_data,
            period,
            theme: theme_name,
            refresh_interval_s: state.server.dashboard_refresh_interval_s,
            show_disabled,
            health_snapshots: &health_snapshots,
        },
    );
    html_response(html)
}

pub(in crate::server) async fn accounts_page(
    State(state): State<AppState>,
    Query(query): Query<PeriodQuery>,
) -> Response {
    dashboard_data_page_with_options(
        &state,
        "Accounts",
        "accounts",
        query.period,
        query.theme,
        query.show_disabled.as_deref() == Some("1"),
        ModelFilters::default(),
    )
    .await
}

pub(in crate::server) async fn models_page(
    State(state): State<AppState>,
    Query(query): Query<PeriodQuery>,
) -> Response {
    dashboard_data_page_with_model_filters(
        &state,
        query.period,
        query.theme,
        ModelFilters {
            account: query.account,
            used: query.used,
            info_status: query.info_status,
            availability: query.availability,
            ..ModelFilters::default()
        },
    )
    .await
}

pub(in crate::server) async fn model_detail_page(
    State(state): State<AppState>,
    session: Option<Extension<crate::web_session::Principal>>,
    AxumPath(model_id): AxumPath<String>,
    Query(query): Query<PeriodQuery>,
    headers: HeaderMap,
) -> Response {
    let model_id = model_id.trim_start_matches('/');
    let period = match normalize_period(query.period.as_deref()) {
        Ok(period) => period,
        Err(response) => return *response,
    };
    let theme = selected_theme(
        query
            .theme
            .as_deref()
            .unwrap_or(&state.server.dashboard_theme),
    );
    let (model_info, model_info_read_error) =
        match crate::operations::operator::show_model_info(&state.database, model_id).await {
            Ok(info) => (info, false),
            Err(error) => {
                eprintln!("dashboard model info read failed: {error}");
                (None, true)
            }
        };
    let catalog_model_known = if model_info.is_none() {
        crate::operations::operator::catalog_model_exists(&state.database, model_id)
            .await
            .unwrap_or(false)
    } else {
        false
    };
    let observations =
        crate::operations::operator::list_compact_model_observations(&state.database, model_id)
            .await
            .unwrap_or_default();
    let model_info_lifecycle = match state.runtime.acquire().await {
        Ok(lease) => {
            ModelInfoLifecycleView::from_config(model_info_read_error, lease.generation().config())
        }
        Err(_) => ModelInfoLifecycleView::unavailable(model_info_read_error),
    };
    // The operator's facts form is offered to an administrator only, and it
    // carries the session's own request token. The page itself is part of the
    // dashboard the public read-only mode serves, so it renders without a
    // session rather than refusing: the session decides only whether the form
    // is offered. Extracting it mandatorily made the page answer
    // "missing request extension" on exactly the requests this mode allows.
    let facts_form = session.as_ref().and_then(|Extension(session)| {
        super::admin::admin_only(session).then(|| {
            crate::web_session::csrf_cookie_value(&headers)
                .filter(|token| crate::web_session::verify_csrf(session, token))
                .unwrap_or_default()
        })
    });
    let facts_draft = match (facts_form.as_ref(), model_info.as_ref()) {
        (Some(_), Some(info)) => Some(ModelFactsDraft::from_canonical(info)),
        (Some(_), None) if catalog_model_known => {
            let override_facts = crate::operations::operator::show_model_info_override_facts(
                &state.database,
                model_id,
            )
            .await
            .unwrap_or_default();
            let (family, display_name, operator_note) = match override_facts {
                Some(facts) => (
                    facts.family.unwrap_or_default(),
                    facts.display_name.unwrap_or_default(),
                    facts.notes.unwrap_or_default(),
                ),
                None => (String::new(), String::new(), String::new()),
            };
            Some(ModelFactsDraft {
                family,
                license: String::new(),
                display_name,
                operator_note,
            })
        }
        _ => None,
    };
    let facts_context = facts_form.as_deref().zip(facts_draft.as_ref());
    let body = render_model_detail(
        model_id,
        model_info.as_ref(),
        &observations,
        facts_context,
        catalog_model_known,
        model_info_lifecycle,
    );
    let title_model_id = model_info
        .as_ref()
        .and_then(|info| info["detail"]["display_name"].as_str())
        .filter(|value| !value.trim().is_empty())
        .unwrap_or(model_id);
    dashboard_page_with_body(
        &state.server.dashboard_theme,
        &format!("Model: {title_model_id}"),
        "models",
        Some(period.to_owned()),
        Some(theme.to_owned()),
        state.server.dashboard_refresh_interval_s,
        body,
        "",
    )
}

pub(in crate::server) async fn latency_page(
    State(state): State<AppState>,
    Query(query): Query<PeriodQuery>,
) -> Response {
    dashboard_data_page(&state, "Latency", "latency", query.period, query.theme).await
}

pub(in crate::server) async fn events_page(
    State(state): State<AppState>,
    Query(query): Query<PeriodQuery>,
) -> Response {
    dashboard_data_page_with_options(
        &state,
        "Events",
        "events",
        query.period,
        query.theme,
        false,
        ModelFilters {
            event_type: query.event_type,
            ..ModelFilters::default()
        },
    )
    .await
}

pub(in crate::server) async fn timeseries_page(
    State(state): State<AppState>,
    Query(query): Query<TimeseriesQuery>,
) -> Response {
    dashboard_data_page_with_options(
        &state,
        "Timeseries",
        "timeseries",
        query.period,
        query.theme,
        false,
        ModelFilters {
            timeseries: Some(TimeseriesFilters {
                bucket: query.bucket,
                group_by: query.group_by,
                metric: query.metric,
                limit: query.limit,
                account: query.account,
                model: query.model,
            }),
            ..ModelFilters::default()
        },
    )
    .await
}

pub(in crate::server) async fn bandwidth_page(
    State(state): State<AppState>,
    Query(query): Query<PeriodQuery>,
) -> Response {
    // The account select was rendered but never read, so submitting it
    // re-rendered the identical page. Scope the page to the submitted
    // account instead of pretending the control is live.
    dashboard_data_page_with_options(
        &state,
        "Bandwidth",
        "bandwidth",
        query.period,
        query.theme,
        false,
        ModelFilters {
            bandwidth: Some(BandwidthFilters {
                account: query.account,
            }),
            ..ModelFilters::default()
        },
    )
    .await
}

pub(in crate::server) async fn pings_page(
    State(state): State<AppState>,
    Query(query): Query<PeriodQuery>,
) -> Response {
    dashboard_data_page(&state, "Provider Pings", "pings", query.period, query.theme).await
}

pub(in crate::server) async fn reliability_page(
    State(state): State<AppState>,
    Query(query): Query<PeriodQuery>,
) -> Response {
    dashboard_data_page(
        &state,
        "Reliability",
        "reliability",
        query.period,
        query.theme,
    )
    .await
}

pub(in crate::server) async fn routing_page(
    State(state): State<AppState>,
    Query(query): Query<PeriodQuery>,
) -> Response {
    dashboard_data_page(&state, "Routing", "routing", query.period, query.theme).await
}

pub(in crate::server) async fn traces_page(
    State(state): State<AppState>,
    Query(query): Query<PeriodQuery>,
) -> Response {
    dashboard_data_page_with_options(
        &state,
        "Traces",
        "traces",
        query.period,
        query.theme,
        false,
        ModelFilters {
            trace_limit: query.limit,
            ..ModelFilters::default()
        },
    )
    .await
}

pub(in crate::server) async fn runtime_page(
    State(state): State<AppState>,
    Query(query): Query<PeriodQuery>,
) -> Response {
    dashboard_data_page(&state, "Runtime", "runtime", query.period, query.theme).await
}

pub(in crate::server) async fn cache_page(
    State(state): State<AppState>,
    Query(query): Query<PeriodQuery>,
) -> Response {
    dashboard_data_page(&state, "Cache", "cache", query.period, query.theme).await
}

pub(in crate::server) async fn sync_accounts(
    config: &Config,
    database: &db::Database,
) -> Result<(), ServerError> {
    let accounts = config
        .providers
        .iter()
        .flat_map(|(provider_id, provider)| {
            provider
                .accounts
                .iter()
                .map(move |account| db::AccountConfig {
                    name: account.name.clone(),
                    api_key_env: account.api_key_env.clone(),
                    enabled: account.enabled,
                    weight: account.weight,
                    provider_id: provider_id.clone(),
                })
        })
        .collect();
    db::AccountRepository::new(database)
        .sync_from_config(accounts)
        .await
        .map(|_| ())
        .map_err(ServerError::Database)
}

/// The query parameters a dashboard page carries besides `period` and `theme`.
///
/// The theme picker is a GET form with no action, so submitting it sends only
/// the form's own fields. Without these the operator's filters — the account
/// scope, the model filters, the timeseries controls — were silently dropped
/// the moment they switched the theme.
fn dashboard_filter_query(show_disabled: bool, filters: &ModelFilters) -> String {
    let mut owned: Vec<(String, String)> = Vec::new();
    let mut push = |name: &str, value: &str| {
        owned.push((name.to_owned(), value.to_owned()));
    };
    if show_disabled {
        push("show_disabled", "1");
    }
    if let Some(value) = filters.account.as_deref() {
        push("account", value);
    }
    if let Some(value) = filters.used.as_deref() {
        push("used", value);
    }
    if let Some(value) = filters.info_status.as_deref() {
        push("info_status", value);
    }
    if let Some(value) = filters.availability.as_deref() {
        push("availability", value);
    }
    if let Some(value) = filters.event_type.as_deref() {
        push("type", value);
    }
    if let Some(value) = filters.trace_limit {
        push("limit", &value.to_string());
    }
    if let Some(timeseries) = filters.timeseries.as_ref() {
        if let Some(value) = timeseries.bucket.as_deref() {
            push("bucket", value);
        }
        if let Some(value) = timeseries.group_by.as_deref() {
            push("group_by", value);
        }
        if let Some(value) = timeseries.metric.as_deref() {
            push("metric", value);
        }
        if let Some(value) = timeseries.limit {
            push("limit", &value.to_string());
        }
        if let Some(value) = timeseries.account.as_deref() {
            push("account", value);
        }
        if let Some(value) = timeseries.model.as_deref() {
            push("model", value);
        }
    }
    if let Some(bandwidth) = filters.bandwidth.as_ref()
        && let Some(value) = bandwidth.account.as_deref()
    {
        push("account", value);
    }
    let pairs = owned
        .iter()
        .map(|(name, value)| (name.as_str(), value.as_str()))
        .collect::<Vec<_>>();
    dashboard_query_inputs(&pairs)
}

pub(super) async fn dashboard_data_page(
    state: &AppState,
    title: &str,
    active_nav: &str,
    period: Option<String>,
    theme: Option<String>,
) -> Response {
    dashboard_data_page_with_options(
        state,
        title,
        active_nav,
        period,
        theme,
        false,
        ModelFilters::default(),
    )
    .await
}

pub(super) async fn dashboard_data_page_with_options(
    state: &AppState,
    title: &str,
    active_nav: &str,
    period: Option<String>,
    theme: Option<String>,
    show_disabled: bool,
    model_filters: ModelFilters,
) -> Response {
    let period = match normalize_period(period.as_deref()) {
        Ok(value) => value,
        Err(response) => return *response,
    };
    let theme = selected_theme(theme.as_deref().unwrap_or(&state.server.dashboard_theme));
    let data = match db::domains::dashboard::DashboardRepository::new(&state.database)
        .load(period)
        .await
    {
        Ok(data) => data,
        Err(error) => {
            eprintln!("dashboard data read failed: {error}");
            return degraded("dashboard data unavailable");
        }
    };
    let summary = match db::domains::usage::UsageRollupRepository::new(&state.database)
        .dashboard_summary_basic(period)
        .await
    {
        Ok(summary) => summary,
        Err(error) => {
            eprintln!("dashboard summary read failed: {error}");
            return degraded("dashboard data unavailable");
        }
    };
    let observability = if matches!(active_nav, "runtime" | "cache") {
        match db::domains::dashboard::DashboardRepository::new(&state.database)
            .observability_stats(period)
            .await
        {
            Ok(value) => value,
            Err(_) => return degraded("dashboard data unavailable"),
        }
    } else {
        Value::Null
    };
    let runtime_diagnostics = if active_nav == "runtime" {
        state
            .process
            .as_ref()
            .map(|process| process.diagnostics(&state.runtime))
    } else {
        None
    };
    let (model_info, model_info_read_error) = if active_nav == "models" {
        match crate::operations::operator::list_model_info(&state.database, None).await {
            Ok(rows) => (rows, false),
            Err(error) => {
                eprintln!("dashboard model info read failed: {error}");
                (Vec::new(), true)
            }
        }
    } else {
        (Vec::new(), false)
    };
    let health_snapshots = if active_nav == "accounts" {
        state
            .runtime
            .acquire()
            .await
            .ok()
            .map(|lease| {
                lease
                    .generation()
                    .inference()
                    .router_handle()
                    .health_snapshots()
            })
            .unwrap_or_default()
    } else {
        Vec::new()
    };
    let (provider_priorities, model_info_lifecycle) = if active_nav == "models" {
        match state.runtime.acquire().await {
            Ok(lease) => {
                let config = lease.generation().config();
                let provider_priorities = config
                    .providers
                    .iter()
                    .map(|(provider_id, provider)| (provider_id.clone(), provider.routing_priority))
                    .collect::<std::collections::BTreeMap<_, _>>();
                (
                    provider_priorities,
                    ModelInfoLifecycleView::from_config(model_info_read_error, config),
                )
            }
            Err(_) => (
                std::collections::BTreeMap::new(),
                ModelInfoLifecycleView::unavailable(model_info_read_error),
            ),
        }
    } else {
        (
            std::collections::BTreeMap::new(),
            ModelInfoLifecycleView::default(),
        )
    };
    // The `/timeseries` filter form was rendered with six controls but these
    // values were hardcoded, so submitting it re-rendered the identical page.
    // Normalize the submitted controls and drive the projection from them.
    let ts_filters = model_filters.timeseries.clone().unwrap_or_default();
    let ts_bucket = normalized_bucket(ts_filters.bucket.as_deref(), period);
    let ts_group_by =
        normalized_group_by(ts_filters.group_by.as_deref().unwrap_or("provider_model"));
    let ts_limit = ts_filters.limit.unwrap_or(12).clamp(1, 25);
    let ts_metric = ts_filters
        .metric
        .as_deref()
        .filter(|value| matches!(*value, "tokens" | "requests" | "cost" | "errors" | "bytes"))
        .unwrap_or("tokens");
    let timeseries_projection = if active_nav == "timeseries" {
        match db::domains::dashboard::DashboardRepository::new(&state.database)
            .grouped_timeseries_json(
                period.to_owned(),
                ts_bucket.to_owned(),
                ts_group_by.to_owned(),
                ts_filters.account,
                ts_filters.model,
            )
            .await
        {
            Ok((rows, _from_rollups)) if rows.is_empty() => Some(json!({
                "bucket": ts_bucket,
                "group_by": ts_group_by,
                "metric": ts_metric,
                "limit": ts_limit,
                "source": "empty",
                "degraded_reason": "rollup_empty",
                "buckets": [],
                "series": [],
                "points": [],
                "bucket_totals": [],
            })),
            Ok((rows, from_rollups)) => {
                let mut projection = grouped_timeseries_projection(
                    &rows,
                    ts_bucket,
                    ts_group_by,
                    ts_limit,
                    from_rollups,
                );
                if let Some(object) = projection.as_object_mut() {
                    object.insert("metric".to_owned(), Value::String(ts_metric.to_owned()));
                }
                Some(projection)
            }
            Err(error) => {
                eprintln!("dashboard timeseries read failed: {error}");
                return degraded("dashboard data unavailable");
            }
        }
    } else {
        None
    };
    let routing_trace = if active_nav == "routing" {
        state
            .runtime
            .acquire()
            .await
            .ok()
            .map(|lease| {
                let config = &lease.generation().config().routing.trace;
                RoutingTraceSnapshot {
                    mode: config.mode.clone(),
                    sample_rate: config.sample_rate,
                    status: if config.mode == "off" {
                        "Off".to_owned()
                    } else {
                        "Unavailable".to_owned()
                    },
                    queue_capacity: if config.mode == "off" {
                        0
                    } else {
                        u64::from(config.queue_capacity)
                    },
                    ..RoutingTraceSnapshot::default()
                }
            })
            .unwrap_or_default()
    } else {
        RoutingTraceSnapshot::default()
    };
    let mut body = render_dashboard_page_body(
        title,
        active_nav,
        period,
        theme,
        &data,
        &summary,
        &observability,
        runtime_diagnostics.as_ref(),
        state.server.started_at.elapsed(),
        &model_info,
        model_info_lifecycle,
        show_disabled,
        &model_filters,
        &health_snapshots,
        &provider_priorities,
        timeseries_projection.as_ref(),
        &routing_trace,
    );
    if active_nav == "timeseries" {
        body = body.replace(
            "class=\"period-selector\"",
            "class=\"period-selector timeseries-period-selector\"",
        );
    }
    dashboard_page_with_body(
        &state.server.dashboard_theme,
        title,
        active_nav,
        Some(period.to_owned()),
        Some(theme.to_owned()),
        state.server.dashboard_refresh_interval_s,
        body,
        &dashboard_filter_query(show_disabled, &model_filters),
    )
}

pub(super) async fn dashboard_data_page_with_model_filters(
    state: &AppState,
    period: Option<String>,
    theme: Option<String>,
    model_filters: ModelFilters,
) -> Response {
    dashboard_data_page_with_options(
        state,
        "Models",
        "models",
        period,
        theme,
        false,
        model_filters,
    )
    .await
}
