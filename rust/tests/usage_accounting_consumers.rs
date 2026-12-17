use std::collections::BTreeMap;

use eggpool::{
    billing::{
        settlement::{ReportedCounts, SettlementTokens, amount_microdollars, has_required_counts},
        tariff::TariffPrice,
    },
    db::{DashboardRepository, Database, DatabaseConfig, MigrationRunner, UsageRollupRepository},
    public_stats::{PublicPeriod, cache_read_share_pct},
    wire::{
        UsageProtocol,
        ir::{CacheCounterStatus, CanonicalUsage},
        normalize_usage,
    },
};
use serde_json::{Value, json};
use tempfile::TempDir;
use tokio_rusqlite::rusqlite::params;

fn protocol_usage_records() -> Vec<(&'static str, UsageProtocol, Value)> {
    vec![
        (
            "OpenAI",
            UsageProtocol::Openai,
            json!({
                "prompt_tokens": 10,
                "completion_tokens": 2,
                "total_tokens": 12,
                "prompt_tokens_details": {"cached_tokens": 3}
            }),
        ),
        (
            "Anthropic",
            UsageProtocol::Anthropic,
            json!({
                "input_tokens": 7,
                "output_tokens": 2,
                "cache_read_input_tokens": 3
            }),
        ),
        (
            "Gemini",
            UsageProtocol::Gemini,
            json!({
                "total_input_tokens": 10,
                "total_output_tokens": 2,
                "total_tokens": 12,
                "cachedContentTokenCount": 3
            }),
        ),
    ]
}

fn fixture_price() -> TariffPrice {
    TariffPrice {
        provider_id: "fixture-provider".into(),
        model_id: "fixture-model".into(),
        input_price: 3_000_000,
        output_price: 12_000_000,
        cache_read_price: 1_000_000,
        cache_write_price: 0,
        free: false,
    }
}

fn as_i64(value: Option<u64>, label: &str) -> i64 {
    i64::try_from(value.expect(label)).expect("fixture counter fits i64")
}

fn settlement_tokens(usage: &CanonicalUsage) -> SettlementTokens {
    SettlementTokens {
        input: as_i64(usage.input_tokens, "canonical input count exists"),
        output: as_i64(usage.output_tokens, "output count exists"),
        cache_read: as_i64(usage.cache_read_input_tokens, "cache read count exists"),
        cache_write: i64::try_from(usage.cache_write_input_tokens.unwrap_or_default())
            .expect("cache write count fits i64"),
        reasoning: i64::try_from(usage.reasoning_tokens.unwrap_or_default())
            .expect("reasoning count fits i64"),
    }
}

fn reported_counts(usage: &CanonicalUsage) -> ReportedCounts {
    ReportedCounts {
        input: usage.input_tokens_reported.is_some(),
        output: usage.output_tokens.is_some(),
        cache_read: usage.cache_counter_status == CacheCounterStatus::Reported
            && usage.cache_read_input_tokens.is_some(),
        cache_write: usage.cache_counter_status == CacheCounterStatus::Reported
            && usage.cache_write_input_tokens.is_some(),
    }
}

async fn open_fixture_database(directory: &TempDir, name: &str, model_id: &str) -> Database {
    let path = directory.path().join(format!("{name}.sqlite3"));
    let database = Database::open(DatabaseConfig {
        path: path.display().to_string(),
        ..DatabaseConfig::default()
    })
    .await
    .expect("database opens");
    MigrationRunner::new(&database)
        .run()
        .await
        .expect("schema migrates");
    let account_name = format!("{name}-account");
    let model_id = model_id.to_owned();
    database
        .call(move |connection| {
            connection.execute(
                "INSERT INTO accounts (id, name, api_key_env, provider_id)
                 VALUES (1, ?1, 'M011_FIXTURE_KEY', 'fixture-provider')",
                params![account_name],
            )?;
            connection.execute(
                "INSERT INTO models (model_id, display_name, provider_id)
                 VALUES (?1, ?1, 'fixture-provider')",
                params![model_id],
            )?;
            Ok(())
        })
        .await
        .expect("account and model fixtures insert");
    database
}

async fn insert_usage_request(database: &Database, model_id: &str, usage: &CanonicalUsage) {
    let input = i64::try_from(usage.input_tokens.unwrap_or_default()).expect("input fits i64");
    let output = i64::try_from(usage.output_tokens.unwrap_or_default()).expect("output fits i64");
    let cache_read = i64::try_from(usage.cache_read_input_tokens.unwrap_or_default())
        .expect("cache read fits i64");
    let cache_status = match usage.cache_counter_status {
        CacheCounterStatus::Reported => "reported",
        CacheCounterStatus::NotReported => "not_reported",
        CacheCounterStatus::UnknownFormat => "unknown_format",
    };
    let model_id = model_id.to_owned();
    database
        .call(move |connection| {
            connection.execute(
                "INSERT INTO requests(
                    account_id, model_id, status, started_at, input_tokens,
                    output_tokens, cache_read_tokens, cache_counter_status)
                 VALUES (1, ?1, 'completed', datetime('now', '-30 minutes'), ?2, ?3, ?4, ?5)",
                params![model_id, input, output, cache_read, cache_status],
            )?;
            Ok(())
        })
        .await
        .expect("canonical usage request inserts");
}

#[derive(Debug, Clone, Copy, PartialEq)]
struct ConsumerFigures {
    quota_tokens: u64,
    amount_microdollars: i64,
    public_share_pct: f64,
    console_eligible_input_tokens: i64,
    console_share_pct: f64,
}

#[tokio::test(flavor = "current_thread")]
async fn canonical_usage_agrees_across_quota_settlement_public_share_and_console() {
    let price = fixture_price();
    let mut observations = Vec::new();

    for (protocol_name, protocol, record) in protocol_usage_records() {
        let usage = normalize_usage(Some(&record), protocol).expect("usage normalizes");
        let accounting = usage.accounting();
        assert_eq!(
            usage.input_tokens,
            Some(7),
            "{protocol_name} uncached input"
        );
        assert_eq!(
            usage.cache_read_input_tokens,
            Some(3),
            "{protocol_name} cache read"
        );
        assert_eq!(usage.output_tokens, Some(2), "{protocol_name} output");
        assert_eq!(
            accounting.prompt_tokens,
            Some(10),
            "{protocol_name} prompt size"
        );
        assert_eq!(
            accounting.total_tokens,
            Some(12),
            "{protocol_name} canonical total"
        );

        let amount = amount_microdollars(&price, settlement_tokens(&usage))
            .expect("canonical settlement amount computes");
        let share = cache_read_share_pct(
            i64::try_from(usage.cache_read_input_tokens.expect("cache read exists"))
                .expect("cache read fits i64"),
            i64::try_from(usage.input_tokens.expect("input exists")).expect("input fits i64"),
        );

        let directory = tempfile::tempdir().expect("temporary consumer database");
        let database = open_fixture_database(&directory, protocol_name, "consumer-model").await;
        insert_usage_request(&database, "consumer-model", &usage).await;
        let console = DashboardRepository::new(&database)
            .observability_stats("24h")
            .await
            .expect("console cache projection reads");
        let cache = &console["cache_observability"];
        let figures = ConsumerFigures {
            quota_tokens: accounting.quota_tokens,
            amount_microdollars: amount,
            public_share_pct: share,
            console_eligible_input_tokens: cache["cache_eligible_input_tokens"]
                .as_i64()
                .expect("console eligible prompt count is present"),
            console_share_pct: cache["cache_read_share_pct"]
                .as_f64()
                .expect("console cache share is present"),
        };

        assert_eq!(figures.quota_tokens, 12, "{protocol_name} quota charge");
        assert_eq!(
            figures.amount_microdollars, 48,
            "{protocol_name} settlement"
        );
        assert_eq!(
            figures.public_share_pct, 30.0,
            "{protocol_name} public share"
        );
        assert_eq!(
            figures.console_eligible_input_tokens, 10,
            "{protocol_name} console prompt"
        );
        assert_eq!(
            figures.console_share_pct, 30.0,
            "{protocol_name} console share"
        );
        observations.push((protocol_name, figures));
        database.close().await.expect("database closes");
    }

    assert_eq!(observations.len(), 3);
    assert_eq!(
        observations[1].1, observations[0].1,
        "Anthropic matches OpenAI"
    );
    assert_eq!(
        observations[2].1, observations[0].1,
        "Gemini matches OpenAI"
    );
}

#[test]
fn settlement_prices_reported_cache_reads_once_for_each_protocol() {
    let price = fixture_price();
    for (protocol_name, protocol, record) in protocol_usage_records() {
        let usage = normalize_usage(Some(&record), protocol).expect("usage normalizes");
        assert_eq!(usage.cache_counter_status, CacheCounterStatus::Reported);
        assert!(has_required_counts(&price, reported_counts(&usage)));

        let amount = amount_microdollars(&price, settlement_tokens(&usage))
            .expect("canonical settlement amount computes");
        assert_eq!(amount, 48, "{protocol_name} cache read is priced once");
        assert!(
            amount < 424,
            "{protocol_name} must not double-bill cache reads"
        );
    }

    let unreported_gemini = json!({
        "total_input_tokens": 10,
        "total_output_tokens": 2,
        "total_tokens": 12
    });
    let usage = normalize_usage(Some(&unreported_gemini), UsageProtocol::Gemini)
        .expect("Gemini usage without cache detail normalizes");
    assert_eq!(usage.cache_counter_status, CacheCounterStatus::NotReported);
    assert_eq!(usage.cache_read_input_tokens, None);
    assert_eq!(usage.accounting().prompt_tokens, Some(10));
    assert_eq!(usage.total_tokens, Some(12));
    assert_eq!(usage.accounting().total_tokens, Some(12));
    assert!(!has_required_counts(&price, reported_counts(&usage)));
}

#[tokio::test(flavor = "current_thread")]
async fn fully_cached_openai_and_anthropic_publish_equal_cache_share() {
    let expected_share = cache_read_share_pct(100, 0);
    let fixtures = [
        (
            "fully-cached-openai",
            UsageProtocol::Openai,
            json!({
                "prompt_tokens": 100,
                "completion_tokens": 2,
                "total_tokens": 102,
                "prompt_tokens_details": {"cached_tokens": 100}
            }),
        ),
        (
            "fully-cached-anthropic",
            UsageProtocol::Anthropic,
            json!({
                "input_tokens": 0,
                "output_tokens": 2,
                "cache_read_input_tokens": 100
            }),
        ),
    ];
    let mut published_shares = Vec::new();

    for (model_id, protocol, record) in fixtures {
        let usage = normalize_usage(Some(&record), protocol).expect("usage normalizes");
        assert_eq!(usage.input_tokens, Some(0), "{model_id} uncached input");
        assert_eq!(
            usage.cache_read_input_tokens,
            Some(100),
            "{model_id} cache read"
        );
        assert_eq!(
            usage.accounting().prompt_tokens,
            Some(100),
            "{model_id} prompt size"
        );

        let directory = tempfile::tempdir().expect("temporary public-stats database");
        let database = open_fixture_database(&directory, model_id, model_id).await;
        insert_usage_request(&database, model_id, &usage).await;
        let projection = UsageRollupRepository::new(&database)
            .public_stats_for_period(PublicPeriod::OneHour, &BTreeMap::new())
            .await
            .expect("request-backed public period projection reads");
        let model = projection
            .models
            .iter()
            .find(|model| model.model_id == model_id)
            .expect("model public projection exists");
        published_shares.push(model.cache_read_share_pct);
        database.close().await.expect("database closes");
    }

    assert_eq!(published_shares, vec![expected_share, expected_share]);
    assert_eq!(published_shares[0], published_shares[1]);
    assert_eq!(published_shares[0], 100.0);
}
