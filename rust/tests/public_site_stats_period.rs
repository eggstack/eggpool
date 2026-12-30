//! M035-M043 public statistics period rendering and disclosure contracts.

use std::{
    collections::{BTreeMap, BTreeSet},
    net::SocketAddr,
    sync::Arc,
};

use axum::{
    body::Body,
    http::{HeaderMap, Request, header},
};
use eggpool::{
    Config,
    accounts::{AccountRegistry, CredentialStore},
    catalog::ModelCatalogCache,
    coordinator::{
        AttemptBuilder, DurableFinalizer, FinalizationSupervisor, FiniteCoordinator,
        InferenceState, PublicationService, RetryPolicy, StreamingCoordinator, WireResolver,
        WireResolverConfig,
    },
    db::{Database, DatabaseConfig, MigrationRunner, UsageRollupRepository},
    providers::ProviderClientPool,
    public_site,
    public_site_content::{StateUpdate, write_state},
    public_stats::{PublicPeriod, PublicPeriodModel, cached_for_period},
    quota::QuotaEstimator,
    routing::{EligibilityPolicy, RoutingRouter},
    runtime_lifecycle::{RuntimeGeneration, RuntimeManager},
    server::{AppState, build_router},
    wire::WireRuntime,
};
use serde_json::json;
use tempfile::TempDir;
use tokio_rusqlite::rusqlite::params;
use tower::ServiceExt;

const PUBLIC_CSP: &str = "default-src 'none'; style-src 'unsafe-inline'; img-src 'self'; base-uri 'none'; form-action 'self'; frame-ancestors 'none'";

async fn database() -> (TempDir, Database) {
    let directory = tempfile::tempdir().expect("temporary directory");
    let database = Database::open(DatabaseConfig {
        path: directory
            .path()
            .join("public-period.sqlite3")
            .to_string_lossy()
            .into_owned(),
        ..DatabaseConfig::default()
    })
    .await
    .expect("database opens");
    MigrationRunner::new(&database)
        .run()
        .await
        .expect("schema migrates");
    (directory, database)
}

fn public_config() -> Config {
    let mut config = Config::default();
    config.deployment.profile = "public-invited".to_owned();
    config.server.api_key = Some("test-server-key-12345678".into());
    config.dashboard.enabled = true;
    config.public_site.brand_name = "Period Fixture".to_owned();
    config
}

fn inference_state(database: &Database, config: &Config) -> Arc<InferenceState> {
    let registry =
        AccountRegistry::from_config(config, &[], &CredentialStore::default()).expect("registry");
    let router = RoutingRouter::new(
        registry,
        ModelCatalogCache::default(),
        QuotaEstimator::new(Vec::<eggpool::quota::AccountQuota>::new()),
        None,
        EligibilityPolicy::default(),
    );
    let clients = ProviderClientPool::from_config(config).expect("client pool");
    let wire = WireRuntime::embedded().expect("wire runtime");
    let attempts = AttemptBuilder::new(clients, wire.clone());
    let publication = PublicationService::new(database.clone());
    let supervisor = FinalizationSupervisor::new(DurableFinalizer::new(database.clone()));
    let providers = config.providers.clone();
    let retry_policy = RetryPolicy::default();
    let finite = FiniteCoordinator::new(
        router.clone(),
        publication.clone(),
        attempts.clone(),
        wire.clone(),
        WireResolver::new(WireResolverConfig::default()),
        BTreeMap::new(),
        providers.clone(),
        CredentialStore::default(),
        supervisor.clone(),
        retry_policy,
    );
    let streaming = StreamingCoordinator::new(
        router.clone(),
        publication,
        attempts,
        wire,
        WireResolver::new(WireResolverConfig::default()),
        BTreeMap::new(),
        providers,
        CredentialStore::default(),
        supervisor,
        retry_policy,
    );
    Arc::new(InferenceState::from_parts(
        finite,
        streaming,
        config
            .compile_model_router_registry()
            .expect("router registry"),
        Arc::new(eggpool::model_router::ModelRouterAffinity::default()),
        BTreeSet::new(),
        10 * 1024 * 1024,
        router,
    ))
}

async fn app_state(config: Config, database: Database) -> AppState {
    let inference = inference_state(&database, &config);
    let branding =
        public_site::resolve(&config, config.deployment_profile()).expect("branding resolves");
    let clients = ProviderClientPool::from_config(&config).expect("client pool");
    let generation = RuntimeGeneration::from_inference(
        1,
        config.clone(),
        "public-period-test".to_owned(),
        inference,
        clients,
        Arc::new(branding),
    );
    let manager = Arc::new(RuntimeManager::new(generation));
    AppState::from_runtime(config, database, manager)
}

fn stats_state() -> StateUpdate {
    StateUpdate {
        support_contact: None,
        stats_enabled: true,
        currency_label: None,
        brand_name: None,
        tagline: None,
        intro: None,
        pricing_copy: None,
        primary_color: None,
        accent_color: None,
        terms_url: None,
        privacy_url: None,
        theme: None,
        page_color: None,
        surface_color: None,
        surface_alt_color: None,
        text_color: None,
        muted_color: None,
        border_color: None,
    }
}

async fn stats_router(database: Database, config: Config) -> axum::Router {
    write_state(&database, "public-period-test", &stats_state())
        .await
        .expect("the stats switch is enabled");
    build_router(app_state(config, database).await)
}

struct HttpResult {
    status: u16,
    headers: HeaderMap,
    body: String,
}

async fn get(app: &axum::Router, path: &str, peer: SocketAddr) -> HttpResult {
    let mut request = Request::builder()
        .uri(path)
        .body(Body::empty())
        .expect("request builds");
    request
        .extensions_mut()
        .insert(eggserve_server::interop::ConnectionInfoExt(
            eggserve_primitives::connection_info::ConnectionInfo::new(
                None,
                Some(peer),
                eggserve_primitives::connection_info::Scheme::Http,
                None,
            ),
        ));
    let response = app.clone().oneshot(request).await.expect("router responds");
    let status = response.status().as_u16();
    let headers = response.headers().clone();
    let body = axum::body::to_bytes(response.into_body(), 4 * 1024 * 1024)
        .await
        .expect("body reads");
    HttpResult {
        status,
        headers,
        body: String::from_utf8_lossy(&body).into_owned(),
    }
}

async fn insert_catalog(database: &Database) -> i64 {
    database
        .call(|connection| {
            connection.execute(
                "INSERT INTO accounts(name, api_key_env, provider_id)
                 VALUES ('period-fixture-account', 'PERIOD_FIXTURE_KEY', 'fixture-provider')",
                [],
            )?;
            let account_id = connection.query_row(
                "SELECT id FROM accounts WHERE name = 'period-fixture-account'",
                [],
                |row| row.get::<_, i64>(0),
            )?;
            for model in [
                "period-alpha",
                "period-beta",
                "period-gamma",
                "member-model",
            ] {
                connection.execute(
                    "INSERT INTO models(model_id, display_name, provider_id)
                     VALUES (?1, ?1, 'fixture-provider')",
                    params![model],
                )?;
            }
            Ok(account_id)
        })
        .await
        .expect("catalog fixture inserts")
}

async fn insert_projection_data(database: &Database) {
    let account_id = insert_catalog(database).await;
    database
        .call(move |connection| {
            let requests = [
                (
                    "period-alpha",
                    "-1 hour",
                    "completed",
                    100_i64,
                    50_i64,
                    20.0,
                    10.0,
                    "US",
                ),
                (
                    "period-alpha",
                    "-2 hours",
                    "error",
                    50,
                    25,
                    30.0,
                    30.0,
                    "US",
                ),
                (
                    "period-beta",
                    "-3 hours",
                    "completed",
                    75,
                    25,
                    10.0,
                    100.0,
                    "GB",
                ),
                (
                    "period-gamma",
                    "-4 hours",
                    "completed",
                    80,
                    40,
                    15.0,
                    50.0,
                    "GB",
                ),
            ];
            for (model, modifier, status, input, output, latency, ttft, country) in requests {
                connection.execute(
                    "INSERT INTO requests(
                        account_id, model_id, status, input_tokens, output_tokens,
                        upstream_latency_ms, started_at, streamed, first_byte_ms, client_country)
                     VALUES (?1, ?2, ?3, ?4, ?5, ?6, datetime('now', ?7), 1, ?8, ?9)",
                    params![
                        account_id, model, status, input, output, latency, modifier, ttft, country
                    ],
                )?;
            }
            let rollups = [
                (
                    "period-alpha",
                    "-2 days",
                    "fixture-provider",
                    4_i64,
                    1_i64,
                    400_i64,
                    200_i64,
                    20_i64,
                    5_i64,
                    1_000_i64,
                    2_i64,
                    2_i64,
                ),
                (
                    "period-beta",
                    "-1 day",
                    "fixture-provider",
                    3,
                    0,
                    300,
                    150,
                    10,
                    2,
                    600,
                    1,
                    0,
                ),
                (
                    "period-gamma",
                    "-1 day",
                    "fixture-provider",
                    1,
                    0,
                    80,
                    40,
                    0,
                    0,
                    200,
                    0,
                    0,
                ),
                (
                    "period-alpha",
                    "-10 days",
                    "fixture-provider",
                    2,
                    0,
                    100,
                    50,
                    5,
                    1,
                    400,
                    0,
                    0,
                ),
                (
                    "period-beta",
                    "-20 days",
                    "fixture-provider",
                    1,
                    1,
                    50,
                    25,
                    0,
                    0,
                    300,
                    0,
                    0,
                ),
            ];
            for (
                model,
                modifier,
                provider,
                requests,
                errors,
                input,
                output,
                cache_read,
                cache_write,
                latency_sum,
                bucket_0,
                bucket_1,
            ) in rollups
            {
                connection.execute(
                    "INSERT INTO usage_rollups(
                        bucket_start, bucket_size_s, provider_id, model_id, account_id,
                        protocol, streamed, status, request_count, error_count,
                        input_tokens, output_tokens, cache_read_tokens, cache_write_tokens,
                        latency_ms_sum, first_byte_ms_sum, first_byte_ms_count,
                        first_byte_ms_bucket_0, first_byte_ms_bucket_1)
                     VALUES (datetime('now', ?1), 300, ?2, ?3, ?4, 'openai', 1,
                        'completed', ?5, ?6, ?7, ?8, ?9, ?10, ?11, 0, ?12, ?13, ?14)",
                    params![
                        modifier,
                        provider,
                        model,
                        account_id,
                        requests,
                        errors,
                        input,
                        output,
                        cache_read,
                        cache_write,
                        latency_sum,
                        bucket_0 + bucket_1,
                        bucket_0,
                        bucket_1
                    ],
                )?;
            }
            Ok(())
        })
        .await
        .expect("request and rollup fixtures insert");
}

async fn insert_benchmarks(database: &Database) {
    let observed_at: String = database
        .call(|connection| {
            connection.query_row("SELECT datetime('now', '-12 days')", [], |row| row.get(0))
        })
        .await
        .expect("observation time is available");
    let detail = json!({
        "benchmarks": [{
            "name": "Period benchmark",
            "score": 42.5,
            "source": "Period Lab",
            "observed_at": observed_at,
        }]
    })
    .to_string();
    database
        .call(move |connection| {
            connection.execute(
                "INSERT INTO model_info_canonical(model_id, status, detail_json)
                 VALUES ('period-alpha', 'known', ?1)",
                params![detail],
            )?;
            connection.execute(
                "INSERT INTO model_info_overrides(model_id, hide_benchmark_sources)
                 VALUES ('period-beta', 1)",
                [],
            )?;
            Ok(())
        })
        .await
        .expect("benchmark fixture inserts");
}

fn period_model_rows(models: &[PublicPeriodModel]) -> BTreeMap<String, (i64, i64, i64, i64)> {
    models
        .iter()
        .map(|model| {
            (
                model.model_id.clone(),
                (
                    model.requests,
                    model.errors,
                    model.input_tokens,
                    model.output_tokens,
                ),
            )
        })
        .collect()
}

fn week_model_rows(
    models: &[eggpool::public_stats::PublicWeekModel],
) -> BTreeMap<String, (i64, i64, i64, i64)> {
    models
        .iter()
        .map(|model| {
            (
                model.model_id.clone(),
                (
                    model.requests,
                    model.errors,
                    model.input_tokens,
                    model.output_tokens,
                ),
            )
        })
        .collect()
}

fn month_model_rows(
    models: &[eggpool::public_stats::PublicMonthModel],
) -> BTreeMap<String, (i64, i64, i64, i64)> {
    models
        .iter()
        .map(|model| {
            (
                model.model_id.clone(),
                (
                    model.requests,
                    model.errors,
                    model.input_tokens,
                    model.output_tokens,
                ),
            )
        })
        .collect()
}

#[tokio::test]
async fn request_period_cache_read_share_uses_canonical_prompt_tokens() {
    let (_directory, database) = database().await;
    let account_id = insert_catalog(&database).await;
    database
        .call(move |connection| {
            connection.execute(
                "INSERT INTO requests(
                    account_id, model_id, status, input_tokens, output_tokens,
                    cache_read_tokens, cache_counter_status, started_at)
                 VALUES (?1, 'period-alpha', 'completed', 7, 2, 3, 'reported',
                    datetime('now', '-30 minutes'))",
                params![account_id],
            )?;
            Ok(())
        })
        .await
        .expect("canonical request fixture inserts");

    let stats = UsageRollupRepository::new(&database)
        .public_stats_for_period(PublicPeriod::OneHour, &BTreeMap::new())
        .await
        .expect("request-backed period projection is available");
    assert_eq!(stats.totals.input_tokens, 7);
    assert_eq!(stats.totals.cache_read_tokens, 3);
    assert_eq!(stats.totals.cache_read_share_pct, 30.0);
    let model = stats
        .models
        .iter()
        .find(|model| model.model_id == "period-alpha")
        .expect("model projection exists");
    assert_eq!(model.cache_read_share_pct, 30.0);
}

#[tokio::test]
async fn period_totals_and_model_rows_match_legacy_24h_week_and_month_projections() {
    let (_directory, database) = database().await;
    insert_projection_data(&database).await;
    let repository = UsageRollupRepository::new(&database);
    let authors = BTreeMap::new();
    let legacy = repository
        .public_stats()
        .await
        .expect("legacy projections are available");
    let day = repository
        .public_stats_for_period(PublicPeriod::Day, &authors)
        .await
        .expect("24-hour period projection is available");
    let week = repository
        .public_stats_for_period(PublicPeriod::Week, &authors)
        .await
        .expect("week period projection is available");
    let month = repository
        .public_stats_for_period(PublicPeriod::Month, &authors)
        .await
        .expect("month period projection is available");

    assert_eq!(
        day.source,
        eggpool::public_stats::PublicPeriodSource::Requests
    );
    assert_eq!(day.totals.requests, legacy.totals.requests);
    assert_eq!(day.totals.successes, legacy.totals.successes);
    assert_eq!(day.totals.errors, legacy.totals.errors);
    assert_eq!(day.totals.input_tokens, legacy.totals.input_tokens);
    assert_eq!(day.totals.output_tokens, legacy.totals.output_tokens);
    assert_eq!(day.totals.distinct_models, legacy.totals.distinct_models);
    assert_eq!(
        day.totals.p50_ttft_ms,
        Some(legacy.totals.p50_ttft_ms),
        "24h retains exact request-backed TTFT"
    );
    assert_eq!(day.totals.p99_ttft_ms, Some(legacy.totals.p99_ttft_ms));
    let day_period_rows = day
        .models
        .iter()
        .map(|model| {
            (
                model.model_id.clone(),
                (
                    model.requests,
                    model.errors,
                    model.avg_latency_ms,
                    model.p50_ttft_ms,
                    model.p99_ttft_ms,
                ),
            )
        })
        .collect::<BTreeMap<_, _>>();
    let day_legacy_rows = legacy
        .models
        .iter()
        .map(|model| {
            (
                model.model_id.clone(),
                (
                    model.requests,
                    model.errors,
                    model.avg_latency_ms,
                    Some(model.p50_ttft_ms),
                    Some(model.p99_ttft_ms),
                ),
            )
        })
        .collect::<BTreeMap<_, _>>();
    assert_eq!(day_period_rows, day_legacy_rows);

    assert_eq!(week.totals.requests, legacy.week.totals.requests);
    assert_eq!(week.totals.errors, legacy.week.totals.errors);
    assert_eq!(week.totals.input_tokens, legacy.week.totals.input_tokens);
    assert_eq!(week.totals.output_tokens, legacy.week.totals.output_tokens);
    assert_eq!(
        week.totals.cache_read_tokens,
        legacy.week.totals.cache_read_tokens
    );
    assert_eq!(
        week.totals.cache_write_tokens,
        legacy.week.totals.cache_write_tokens
    );
    assert_eq!(
        week.totals.distinct_models,
        legacy.week.totals.distinct_models
    );
    assert_eq!(
        period_model_rows(&week.models),
        week_model_rows(&legacy.week.models)
    );

    assert_eq!(month.totals.requests, legacy.month.totals.requests);
    assert_eq!(month.totals.errors, legacy.month.totals.errors);
    assert_eq!(month.totals.input_tokens, legacy.month.totals.input_tokens);
    assert_eq!(
        month.totals.output_tokens,
        legacy.month.totals.output_tokens
    );
    assert_eq!(
        month.totals.cache_read_tokens,
        legacy.month.totals.cache_read_tokens
    );
    assert_eq!(
        month.totals.cache_write_tokens,
        legacy.month.totals.cache_write_tokens
    );
    assert_eq!(
        month.totals.distinct_models,
        legacy.month.totals.distinct_models
    );
    assert_eq!(
        period_model_rows(&month.models),
        month_model_rows(&legacy.month.models)
    );

    assert!(day.totals.p50_ttft_ms.is_some() && day.totals.p99_ttft_ms.is_some());
    assert_eq!(day.histogram_percentiles, None);
    assert_eq!(week.totals.p50_ttft_ms, None);
    assert_eq!(week.totals.p99_ttft_ms, None);
    assert_eq!(week.histogram_percentiles, None);
    assert_eq!(month.totals.p50_ttft_ms, None);
    assert_eq!(month.totals.p99_ttft_ms, None);
    assert!(month.histogram_percentiles.is_some());

    // The selected-period model API has no prior-week token-change field;
    // the legacy comparison below therefore covers only shared traffic facts.
    assert!(
        legacy
            .week
            .models
            .iter()
            .any(|model| model.token_change_pct.is_some())
    );
}

#[tokio::test]
async fn rollup_period_successes_count_only_success_and_completed_statuses() {
    let (_directory, database) = database().await;
    let account_id = insert_catalog(&database).await;
    database
        .call(move |connection| {
            // Request-backed day window: only completed is a success.
            for (index, status) in ["completed", "success", "client_error", "cancelled", "error"]
                .iter()
                .enumerate()
            {
                connection.execute(
                    "INSERT INTO requests(account_id, model_id, status, started_at)
                     VALUES (?1, 'period-alpha', ?2, datetime('now', ?3))",
                    params![account_id, status, format!("-{} minutes", index + 1)],
                )?;
            }
            let rollups = [
                ("success", "-2 days", 5_i64, 0_i64),
                ("completed", "-3 days", 4, 0),
                ("client_error", "-4 days", 3, 0),
                ("cancelled", "-5 days", 2, 0),
                ("error", "-6 days", 1, 1),
                ("success", "-20 days", 7, 0),
                ("completed", "-21 days", 6, 0),
                ("client_error", "-22 days", 1, 0),
            ];
            for (status, modifier, requests, errors) in rollups {
                connection.execute(
                    "INSERT INTO usage_rollups(
                        bucket_start, bucket_size_s, provider_id, model_id, account_id,
                        protocol, streamed, status, request_count, error_count,
                        input_tokens, output_tokens, cache_read_tokens, cache_write_tokens,
                        latency_ms_sum, first_byte_ms_sum, first_byte_ms_count,
                        first_byte_ms_bucket_0, first_byte_ms_bucket_1)
                     VALUES (datetime('now', ?1), 300, 'fixture-provider', 'period-alpha', ?2,
                        'openai', 1, ?3, ?4, ?5, 10, 5, 0, 0, 100, 0, ?4, 0, 0)",
                    params![modifier, account_id, status, requests, errors],
                )?;
            }
            Ok(())
        })
        .await
        .expect("status-variant fixture inserts");

    let repository = UsageRollupRepository::new(&database);
    let authors = BTreeMap::new();
    let day = repository
        .public_stats_for_period(PublicPeriod::Day, &authors)
        .await
        .expect("day projection is available");
    let week = repository
        .public_stats_for_period(PublicPeriod::Week, &authors)
        .await
        .expect("week projection is available");
    let month = repository
        .public_stats_for_period(PublicPeriod::Month, &authors)
        .await
        .expect("month projection is available");

    assert_eq!(day.totals.requests, 5);
    assert_eq!(
        day.totals.successes, 1,
        "request-backed successes count completed only"
    );
    assert_eq!(day.totals.errors, 1);

    assert_eq!(week.totals.requests, 15);
    assert_eq!(
        week.totals.successes, 9,
        "week successes count success and completed only"
    );
    assert_eq!(week.totals.errors, 1);

    assert_eq!(month.totals.requests, 29);
    assert_eq!(
        month.totals.successes, 22,
        "month successes count success and completed only"
    );
    assert_eq!(month.totals.errors, 1);
}

#[tokio::test]
async fn member_geography_and_provider_thresholds_remain_disclosure_safe() {
    let (_directory, database) = database().await;
    let account_id = insert_catalog(&database).await;
    database
        .call(move |connection| {
            for index in 0..4 {
                let member_id = format!("period-member-{index}");
                connection.execute(
                    "INSERT INTO users(id, username, normalized_username, role, password_hash)
                     VALUES (?1, ?1, ?1, 'member', 'fixture-hash')",
                    params![member_id],
                )?;
                for (modifier, country) in [
                    ("-28 days", None),
                    ("-2 days", None),
                    ("-30 minutes", Some("US")),
                ] {
                    connection.execute(
                        "INSERT INTO requests(account_id, model_id, status, user_id, started_at, client_country)
                         VALUES (?1, 'member-model', 'completed', ?2, datetime('now', ?3), ?4)",
                        params![account_id, member_id, modifier, country],
                    )?;
                }
            }
            connection.execute(
                "INSERT INTO requests(account_id, model_id, status, started_at, client_country)
                 VALUES (?1, 'member-model', 'completed', datetime('now', '-30 minutes'), 'CA')",
                params![account_id],
            )?;
            Ok(())
        })
        .await
        .expect("below-threshold request fixture inserts");

    let repository = UsageRollupRepository::new(&database);
    let authors = BTreeMap::from([("member-model".to_owned(), "Fixture Author".to_owned())]);
    let below = repository
        .public_stats_for_period(PublicPeriod::OneHour, &authors)
        .await
        .expect("below-threshold request period is available");
    assert_eq!(below.distinct_members.distinct_members, None);
    assert!(below.distinct_members.withheld);
    assert_eq!(below.weekly_retention.cohort_members, None);
    assert!(below.weekly_retention.withheld);
    assert_eq!(below.geography_shares.len(), 1);
    assert_eq!(below.geography_shares[0].country, "Other countries");
    assert_eq!(below.geography_shares[0].requests, 5);
    assert_eq!(below.provider_shares.len(), 0);

    database
        .call(move |connection| {
            for (member_id, modifiers) in [
                ("period-member-4", vec!["-29 days", "-2 days", "-30 minutes"]),
                ("period-member-5", vec!["-25 days"]),
            ] {
                connection.execute(
                    "INSERT INTO users(id, username, normalized_username, role, password_hash)
                     VALUES (?1, ?1, ?1, 'member', 'fixture-hash')",
                    params![member_id],
                )?;
                for modifier in modifiers {
                    let country = if modifier == "-30 minutes" { Some("US") } else { None };
                    connection.execute(
                        "INSERT INTO requests(account_id, model_id, status, user_id, started_at, client_country)
                         VALUES (?1, 'member-model', 'completed', ?2, datetime('now', ?3), ?4)",
                        params![account_id, member_id, modifier, country],
                    )?;
                }
            }
            Ok(())
        })
        .await
        .expect("threshold-crossing member fixture inserts");
    let at_threshold = repository
        .public_stats_for_period(PublicPeriod::OneHour, &authors)
        .await
        .expect("threshold-crossing request period is available");
    assert_eq!(at_threshold.distinct_members.distinct_members, Some(5));
    assert!(!at_threshold.distinct_members.withheld);
    assert_eq!(at_threshold.weekly_retention.cohort_members, Some(6));
    assert_eq!(at_threshold.weekly_retention.retained_members, Some(5));
    assert_eq!(at_threshold.weekly_retention.retention_pct, Some(83.3));
    assert!(!at_threshold.weekly_retention.withheld);
    assert!(
        at_threshold
            .geography_shares
            .iter()
            .any(|share| share.country == "US" && share.requests == 5)
    );
    assert!(
        at_threshold
            .geography_shares
            .iter()
            .any(|share| share.country == "Other countries" && share.requests == 1)
    );

    database
        .call(move |connection| {
            let providers = [
                ("large-provider", "-1 day", 99_i64),
                ("threshold-provider", "-1 day", 1),
                ("small-provider", "-3 days", 1),
            ];
            for (provider, modifier, requests) in providers {
                connection.execute(
                    "INSERT INTO usage_rollups(
                        bucket_start, bucket_size_s, provider_id, model_id, account_id,
                        protocol, streamed, status, request_count, error_count,
                        input_tokens, output_tokens, latency_ms_sum)
                     VALUES (datetime('now', ?1), 300, ?2, 'member-model', ?3,
                        'openai', 1, 'completed', ?4, 0, 100, 50, 300)",
                    params![modifier, provider, account_id, requests],
                )?;
            }
            Ok(())
        })
        .await
        .expect("provider threshold fixture inserts");
    let exact_one_percent = repository
        .public_stats_for_period(PublicPeriod::TwoDays, &authors)
        .await
        .expect("provider shares at the one-percent boundary are available");
    assert!(
        exact_one_percent
            .provider_shares
            .iter()
            .any(|share| share.provider_id == "threshold-provider" && share.requests == 1)
    );
    assert!(
        !exact_one_percent
            .provider_shares
            .iter()
            .any(|share| share.provider_id == "Other providers")
    );
    let below_one_percent = repository
        .public_stats_for_period(PublicPeriod::Week, &authors)
        .await
        .expect("sub-one-percent providers are aggregated");
    assert!(
        below_one_percent
            .provider_shares
            .iter()
            .any(|share| share.provider_id == "Other providers" && share.requests == 2)
    );
    assert!(
        !below_one_percent
            .provider_shares
            .iter()
            .any(|share| share.provider_id == "threshold-provider"
                || share.provider_id == "small-provider")
    );

    let mut config = public_config();
    config.public_stats.model_authors = authors;
    let app = stats_router(database, config).await;
    let response = get(
        &app,
        "/site/stats?period=1h",
        SocketAddr::from(([198, 51, 100, 61], 8080)),
    )
    .await;
    assert_eq!(response.status, 200, "{}", response.body);
    assert!(
        response.body.contains("83.3% (5 of 6 members)"),
        "{}",
        response.body
    );
    assert!(!response.body.contains("83.3%%"), "{}", response.body);
}

#[tokio::test]
async fn unchanged_model_author_mapping_reuses_the_cached_period_projection() {
    let (_directory, database) = database().await;
    insert_projection_data(&database).await;
    let authors = BTreeMap::from([("period-alpha".to_owned(), "Stable Author".to_owned())]);

    let first = cached_for_period(&database, PublicPeriod::Week, &authors)
        .await
        .expect("the first weekly projection is available");
    let same = cached_for_period(&database, PublicPeriod::Week, &authors)
        .await
        .expect("the unchanged mapping reuses the weekly projection");

    assert!(Arc::ptr_eq(&first, &same));
    let author_share = first
        .author_shares
        .iter()
        .find(|share| share.author.as_deref() == Some("Stable Author"))
        .expect("the cached projection retains the mapped author");
    assert!(author_share.requests > 0);
}

#[tokio::test]
async fn changed_model_author_mapping_reaches_the_next_public_period_request() {
    let (_directory, database) = database().await;
    insert_projection_data(&database).await;
    let mut old_config = public_config();
    old_config
        .public_stats
        .model_authors
        .insert("period-alpha".to_owned(), "Original Map Author".to_owned());
    let old_app = stats_router(database.clone(), old_config.clone()).await;

    let old = get(
        &old_app,
        "/site/stats?period=7d",
        SocketAddr::from(([198, 51, 100, 81], 8080)),
    )
    .await;
    assert_eq!(old.status, 200, "{}", old.body);
    assert!(old.body.contains("Original Map Author"), "{}", old.body);

    let unchanged = get(
        &old_app,
        "/site/stats?period=7d",
        SocketAddr::from(([198, 51, 100, 82], 8080)),
    )
    .await;
    assert_eq!(unchanged.status, 200, "{}", unchanged.body);
    assert!(unchanged.body.contains("Original Map Author"));

    old_config
        .public_stats
        .model_authors
        .insert("period-alpha".to_owned(), "Corrected Map Author".to_owned());
    let new_app = stats_router(database, old_config).await;
    let corrected = get(
        &new_app,
        "/site/stats?period=7d",
        SocketAddr::from(([198, 51, 100, 83], 8080)),
    )
    .await;
    assert_eq!(corrected.status, 200, "{}", corrected.body);
    assert!(
        corrected.body.contains("Corrected Map Author"),
        "{}",
        corrected.body
    );
    assert!(
        !corrected.body.contains("Original Map Author"),
        "{}",
        corrected.body
    );
}

#[tokio::test]
async fn page_uses_native_period_and_metric_controls_with_csp_and_benchmark_states() {
    let (_directory, database) = database().await;
    insert_projection_data(&database).await;
    insert_benchmarks(&database).await;
    let mut config = public_config();
    config
        .public_stats
        .model_authors
        .insert("period-alpha".to_owned(), "Fixture Author".to_owned());
    let app = stats_router(database, config).await;

    let default = get(
        &app,
        "/site/stats",
        SocketAddr::from(([198, 51, 100, 62], 8080)),
    )
    .await;
    assert_eq!(default.status, 200, "{}", default.body);
    assert!(
        default
            .body
            .contains(r#"<form class="site-period-control site-period-control-single" method="get" action="/site/stats">"#)
    );
    assert!(
        default
            .body
            .contains(r#"<option value="7d" selected>Last 7 days</option>"#)
    );
    for token in ["1h", "6h", "12h", "24h", "2d", "7d", "14d", "30d"] {
        assert!(
            default
                .body
                .contains(&format!(r#"<option value="{token}""#)),
            "missing period {token}"
        );
    }
    let control = default
        .body
        .split(r#"<form class="site-period-control"#)
        .nth(1)
        .and_then(|form| form.split("</form>").next())
        .expect("native period control is present");
    assert!(control.contains(r#"<select id="site-stats-period" name="period">"#));
    assert!(!control.contains(r#"type="radio""#));
    assert_eq!(
        default
            .headers
            .get(header::CONTENT_SECURITY_POLICY)
            .unwrap(),
        PUBLIC_CSP
    );

    for metric in ["requests", "errors", "input", "output"] {
        assert!(default.body.contains(&format!(
            r#"name="site-stats-metric" id="site-stats-metric-{metric}""#
        )));
        assert!(
            default
                .body
                .contains(&format!(r#"class="site-panel site-panel-{metric}""#))
        );
    }
    assert!(
        default.body.contains("<svg"),
        "the chart remains server-rendered SVG"
    );
    assert!(
        default.body.contains(r#"<caption class="site-caption">"#),
        "figures have a text table"
    );
    assert!(
        default
            .body
            .contains(".site-period-panel:has(.site-chart-col-30:is(:hover,:focus))")
    );
    assert!(!default.body.to_ascii_lowercase().contains("<script"));
    for forbidden in ["cost", "session"] {
        assert!(
            !default.body.to_ascii_lowercase().contains(forbidden),
            "forbidden figure {forbidden}"
        );
    }
    let no_preference = public_site::SITE_CSS
        .find("@media (prefers-reduced-motion: no-preference)")
        .expect("motion declarations have a no-preference block");
    assert!(!public_site::SITE_CSS[..no_preference].contains("transition:"));
    assert!(public_site::SITE_CSS[no_preference..].contains("transition:"));
    // The reduced-motion block carries the reset and nothing else: a visitor
    // who asked for reduced motion sees no transition, and the block
    // declares no motion of its own.
    let reduce = public_site::SITE_CSS
        .find("@media (prefers-reduced-motion: reduce)")
        .expect("the stylesheet carries a reduced-motion block");
    assert!(public_site::SITE_CSS[reduce..].contains("*{transition:none!important}"));
    assert!(!public_site::SITE_CSS[reduce..].contains("animation:"));

    let day = get(
        &app,
        "/site/stats?period=24h",
        SocketAddr::from(([198, 51, 100, 63], 8080)),
    )
    .await;
    assert_eq!(day.status, 200, "{}", day.body);
    assert!(day.body.contains("Exact p50 time to first token (ms)"));
    assert!(day.body.contains("Exact p99 time to first token (ms)"));
    assert!(!day.body.contains("Estimated p50 (ms)"));
    assert!(day.body.contains("Geography, the last 24 hours"));
    assert!(!day.body.contains("Provider share, the last 24 hours"));

    let month = get(
        &app,
        "/site/stats?period=30d",
        SocketAddr::from(([198, 51, 100, 64], 8080)),
    )
    .await;
    assert_eq!(month.status, 200, "{}", month.body);
    assert!(month.body.contains("Estimated p50 (ms)"));
    assert!(month.body.contains("Histogram resolution (ms)"));
    assert!(!month.body.contains("Exact p50 time to first token (ms)"));
    assert!(month.body.contains("Provider share, the last 30 days"));
    assert!(!month.body.contains("Geography, the last 30 days"));
    assert!(month.body.contains("Period benchmark"));
    assert!(
        month
            .body
            .contains("Benchmark sources are hidden by the operator.")
    );
    assert!(
        month
            .body
            .contains("No benchmark scores are available for this model.")
    );
}

#[tokio::test]
async fn an_open_ended_quantile_is_published_as_a_lower_bound() {
    let (_directory, database) = database().await;
    let account_id = insert_catalog(&database).await;
    // One month whose observations sit in a bounded band except for the last
    // few, so the p99's rank falls in the histogram's open-ended band while
    // the p50's rank stays inside the bounded one.
    database
        .call(move |connection| {
            connection.execute(
                "INSERT INTO usage_rollups(
                    bucket_start, bucket_size_s, provider_id, model_id, account_id,
                    protocol, streamed, status, request_count, error_count,
                    input_tokens, output_tokens, cache_read_tokens, cache_write_tokens,
                    latency_ms_sum, first_byte_ms_sum, first_byte_ms_count,
                    first_byte_ms_bucket_3, first_byte_ms_bucket_10)
                 VALUES (datetime('now', '-2 days'), 300, 'fixture-provider', 'period-alpha', ?1,
                    'openai', 1, 'completed', 100, 0, 1000, 1000, 0, 0, 10000, 0, 100,
                    95, 5)",
                params![account_id],
            )?;
            Ok(())
        })
        .await
        .expect("the open-tailed month fixture inserts");

    let app = stats_router(database, public_config()).await;
    let month = get(
        &app,
        "/site/stats?period=30d",
        SocketAddr::from(([198, 51, 100, 66], 8080)),
    )
    .await;
    assert_eq!(month.status, 200, "{}", month.body);
    assert!(
        month
            .body
            .contains(r#"<dt>Estimated p50 (ms)</dt><dd>100</dd>"#),
        "{}",
        month.body
    );
    assert!(
        month
            .body
            .contains(r#"<dt>Estimated p99 (ms, at least)</dt><dd>10000</dd>"#),
        "{}",
        month.body
    );
    assert!(
        month
            .body
            .contains("A figure marked at least is read from the histogram's open-ended band"),
        "{}",
        month.body
    );
    assert!(
        month
            .body
            .contains("the resolution does not bound that figure"),
        "{}",
        month.body
    );
}

#[tokio::test]
async fn invalid_period_queries_are_refused_without_publishing_figures() {
    let (_directory, database) = database().await;
    let app = stats_router(database, public_config()).await;
    for (index, query) in [
        "?",
        "?period=",
        "?period=7day",
        "?period=3d",
        "?period=31d",
        "?period=1h&period=2d",
        "?other=1",
    ]
    .iter()
    .enumerate()
    {
        let response = get(
            &app,
            &format!("/site/stats{query}"),
            SocketAddr::from(([198, 51, 100, 70 + index as u8], 8080)),
        )
        .await;
        assert_eq!(response.status, 400, "query {query}: {}", response.body);
        assert!(response.body.contains("The period was not understood"));
        assert!(!response.body.contains("Traffic totals for"));
    }
}

#[tokio::test]
async fn read_budget_precedes_period_parsing_and_failed_stats_reads_omit_figures() {
    let (_directory, stats_database) = database().await;
    let app = stats_router(stats_database, public_config()).await;
    let peer = SocketAddr::from(([203, 0, 113, 61], 8080));
    for _ in 0..eggpool::public_stats::PUBLIC_STATS_READ_LIMIT {
        let response = get(&app, "/site/stats?period=invalid", peer).await;
        assert_eq!(response.status, 400, "{}", response.body);
    }
    let limited = get(&app, "/site/stats?period=invalid", peer).await;
    assert_eq!(limited.status, 429, "{}", limited.body);
    assert!(
        limited
            .body
            .contains("Public statistics are temporarily limited")
    );

    // Use a new, un-cached period and remove its source to force a repository
    // failure after a valid period has been admitted.
    let (_failed_directory, failed_database) = database().await;
    failed_database
        .call(|connection| {
            connection.execute("DROP TABLE usage_rollups", [])?;
            Ok(())
        })
        .await
        .expect("the fixture rollup source is removed");
    let failed_app = stats_router(failed_database, public_config()).await;
    let failed = get(
        &failed_app,
        "/site/stats?period=14d",
        SocketAddr::from(([203, 0, 113, 62], 8080)),
    )
    .await;
    assert_eq!(failed.status, 200, "{}", failed.body);
    assert!(
        failed
            .body
            .contains("Statistics are temporarily unavailable; figures are not shown.")
    );
    assert!(
        failed
            .body
            .contains(r#"<option value="14d" selected>Last 14 days</option>"#)
    );
    assert!(!failed.body.contains("Traffic totals for"));
}
