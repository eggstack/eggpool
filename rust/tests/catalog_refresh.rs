use std::sync::{Arc, Mutex};

use eggpool::{
    Config,
    accounts::{AccountRegistry, CredentialStore},
    catalog::{
        CatalogModelEvent, CatalogService, EffectiveModelLimits, ModelCatalogCache, ModelInput,
        RefreshOutcome,
    },
    config::{
        AccountConfig as ConfigAccount, ModelOverrideConfig, ProviderAuthConfig, ProviderConfig,
    },
    db::{
        AccountConfig, AccountRepository, CatalogModelWrite, CatalogPersistenceBatch,
        CatalogRepository, Database, DatabaseConfig, MigrationRunner, ProviderModelWrite,
    },
    providers::ProviderClientPool,
    public_model_facts::{FactClass, ModelFactInput, model_facts},
};
use serde_json::json;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpListener;

struct FixtureServer {
    address: String,
    task: tokio::task::JoinHandle<()>,
}

impl FixtureServer {
    async fn start(status: u16, body: &'static str, requests: Arc<Mutex<Vec<String>>>) -> Self {
        Self::start_sequence(vec![(status, body)], requests).await
    }

    async fn start_sequence(
        responses: Vec<(u16, &'static str)>,
        requests: Arc<Mutex<Vec<String>>>,
    ) -> Self {
        let listener = TcpListener::bind((std::net::Ipv4Addr::LOCALHOST, 0))
            .await
            .expect("fixture listener");
        let address = format!("http://{}", listener.local_addr().expect("fixture address"));
        let observed_requests = Arc::clone(&requests);
        let task = tokio::spawn(async move {
            for (status, body) in responses {
                let Ok((mut stream, _)) = listener.accept().await else {
                    break;
                };
                let mut request = vec![0; 16 * 1024];
                let size = stream.read(&mut request).await.unwrap_or_default();
                observed_requests
                    .lock()
                    .expect("request mutex")
                    .push(String::from_utf8_lossy(&request[..size]).into_owned());
                let response = format!(
                    "HTTP/1.1 {status} Test\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                    body.len()
                );
                let _ = stream.write_all(response.as_bytes()).await;
            }
        });
        Self { address, task }
    }

    async fn finish(self) {
        self.task.await.expect("fixture task");
    }
}

async fn database() -> (Database, tempfile::TempDir) {
    let directory = tempfile::tempdir().expect("temporary directory");
    let database = Database::open(DatabaseConfig {
        path: directory
            .path()
            .join("state.sqlite3")
            .to_string_lossy()
            .into_owned(),
        ..DatabaseConfig::default()
    })
    .await
    .expect("database opens");
    MigrationRunner::new(&database)
        .run()
        .await
        .expect("migration");
    (database, directory)
}

async fn service(
    mut config: Config,
    database: &Database,
    credentials: CredentialStore,
) -> CatalogService {
    let db_account = ConfigAccount {
        name: "account-a".into(),
        api_key_env: "ACCOUNT_A_KEY".into(),
        ..Default::default()
    };
    config
        .providers
        .values_mut()
        .next()
        .expect("provider")
        .accounts = vec![db_account.clone()];
    config.validate().expect("fixture config");
    AccountRepository::new(database)
        .sync_from_config(vec![AccountConfig {
            name: db_account.name,
            api_key_env: db_account.api_key_env,
            enabled: true,
            weight: 1.0,
            provider_id: "fixture".into(),
        }])
        .await
        .expect("account sync");
    let accounts = AccountRepository::new(database)
        .list_all()
        .await
        .expect("accounts");
    let registry =
        AccountRegistry::from_config(&config, &accounts, &credentials).expect("registry");
    let pool = ProviderClientPool::from_config(&config).expect("client pool");
    CatalogService::with_credentials(config, registry, database.clone(), pool, credentials)
}

fn config(base_url: String) -> Config {
    let mut config = Config::default();
    config.models.catalog_withdrawal_policy = "confirmed_once".into();
    config.providers.insert(
        "fixture".into(),
        ProviderConfig {
            id: "fixture".into(),
            base_url,
            auth: ProviderAuthConfig {
                mode: "none".into(),
                ..Default::default()
            },
            ..Default::default()
        },
    );
    config
}

#[tokio::test(flavor = "current_thread")]
async fn disabled_endpoint_seeds_static_support_without_freshness() {
    let (database, _directory) = database().await;
    // No request is made for a disabled endpoint, so a live fixture listener
    // would have no accepted connection to join during teardown.
    let mut config = config("http://127.0.0.1:1".into());
    let provider = config.providers.get_mut("fixture").expect("provider");
    provider.models_endpoint = Some(eggpool::config::ProviderModelsEndpointConfig {
        method: "DISABLED".into(),
        required: false,
        ..Default::default()
    });
    provider
        .static_models
        .push(eggpool::config::ProviderStaticModelConfig {
            id: "static-model".into(),
            protocol: Some("openai".into()),
            max_context_tokens: Some(8192),
            ..Default::default()
        });
    let service = service(config, &database, CredentialStore::default()).await;
    let result = service.refresh().await.expect("refresh");
    assert_eq!(result.outcomes["account-a"], RefreshOutcome::Skipped);
    let snapshot = service.cache_snapshot().await;
    assert_eq!(snapshot.model_ids, vec!["static-model"]);
    assert!(snapshot.freshness.is_empty());
    let pings = eggpool::db::PingRepository::new(&database)
        .recent(None, 10)
        .await
        .expect("pings");
    assert_eq!(pings.len(), 1);
}

#[tokio::test(flavor = "current_thread")]
async fn post_contract_normalizes_and_persists_semantic_rows() {
    let requests = Arc::new(Mutex::new(Vec::new()));
    let server = FixtureServer::start(
        200,
        r#"{"data":[{"id":"gpt-fixture","name":"Fixture","context_window":8192}]}"#,
        requests.clone(),
    )
    .await;
    let (database, _directory) = database().await;
    let mut config = config(server.address.clone());
    let provider = config.providers.get_mut("fixture").expect("provider");
    provider.auth = ProviderAuthConfig {
        mode: "bearer".into(),
        ..Default::default()
    };
    provider.models_endpoint = Some(eggpool::config::ProviderModelsEndpointConfig {
        method: "POST".into(),
        path: "/models".into(),
        body: Some(toml::Value::String("fixture-body".into())),
        query: [("limit".into(), "a b".into())].into_iter().collect(),
        ..Default::default()
    });
    provider
        .headers
        .push(eggpool::config::ProviderStaticHeaderConfig {
            name: "X-Fixture".into(),
            value: Some("present".into()),
            value_env: None,
        });
    let mut credentials = CredentialStore::default();
    credentials.insert("account-a", "secret-value");
    let service = service(config, &database, credentials).await;
    let result = service.refresh().await.expect("refresh");
    assert_eq!(
        result.outcomes["account-a"],
        RefreshOutcome::SuccessAuthoritative
    );
    let snapshot = service.cache_snapshot().await;
    assert_eq!(snapshot.model_ids, vec!["gpt-fixture"]);
    let request = requests
        .lock()
        .expect("request mutex")
        .first()
        .cloned()
        .expect("request");
    assert!(request.starts_with("POST /models?limit=a%20b HTTP/1.1"));
    assert!(request.contains("authorization: Bearer secret-value"));
    // HTTP field names are case-insensitive; Hyper lowercases them when the
    // fixture records the raw request bytes.
    assert!(request.to_ascii_lowercase().contains("x-fixture: present"));
    assert!(
        !serde_json::to_string(&result)
            .expect("result json")
            .contains("secret-value")
    );
    let rows = eggpool::db::CatalogRepository::new(&database)
        .list_models()
        .await
        .expect("models");
    let live_rows: Vec<_> = rows
        .iter()
        .filter(|row| row.model_id != "__deprecated__")
        .collect();
    assert_eq!(live_rows.len(), 1);
    assert_eq!(live_rows[0].model_id, "gpt-fixture");
    server.finish().await;
}

#[tokio::test(flavor = "current_thread")]
async fn persistence_failure_retains_refresh_and_ping_facts_for_retry() {
    let requests = Arc::new(Mutex::new(Vec::new()));
    let server = FixtureServer::start_sequence(
        vec![
            (
                200,
                r#"{"data":[{"id":"retry-model","name":"Retry","context_window":8192}]}"#,
            ),
            (503, r#"{"error":"fixture retry failure"}"#),
        ],
        requests,
    )
    .await;
    let (database, _directory) = database().await;
    let service = service(
        config(server.address.clone()),
        &database,
        CredentialStore::default(),
    )
    .await;
    database
        .call(|connection| {
            connection.execute_batch(
                "CREATE TRIGGER reject_catalog_write BEFORE INSERT ON catalog_refresh_state BEGIN SELECT RAISE(ABORT, 'fixture failure'); END;",
            )
        })
        .await
        .expect("install failure trigger");

    assert!(service.refresh().await.is_err());
    assert_eq!(
        service.cache_snapshot().await.model_ids,
        vec!["retry-model"]
    );
    database
        .call(|connection| connection.execute_batch("DROP TRIGGER reject_catalog_write"))
        .await
        .expect("remove failure trigger");

    let retry = service.refresh().await.expect("retry persistence");
    assert_eq!(retry.live_model_ids, vec!["retry-model"]);
    assert_eq!(retry.outcomes["account-a"], RefreshOutcome::Failed);
    let models = eggpool::db::CatalogRepository::new(&database)
        .list_models()
        .await
        .expect("persisted models");
    assert_eq!(models.len(), 1);
    let refresh_state = eggpool::db::CatalogRepository::new(&database)
        .list_refresh_state()
        .await
        .expect("persisted refresh state");
    assert_eq!(refresh_state.len(), 1);
    assert_eq!(refresh_state[0].last_outcome, "success_partial");
    let pings = eggpool::db::PingRepository::new(&database)
        .recent(None, 10)
        .await
        .expect("persisted pings");
    assert_eq!(pings.len(), 2);
    server.finish().await;
}

#[tokio::test(flavor = "current_thread")]
async fn malformed_and_empty_responses_preserve_prior_support() {
    let requests = Arc::new(Mutex::new(Vec::new()));
    let server =
        FixtureServer::start(200, r#"{"data":[{"id":"gpt-one"}]}"#, requests.clone()).await;
    let (database, _directory) = database().await;
    let initial_service = service(
        config(server.address.clone()),
        &database,
        CredentialStore::default(),
    )
    .await;
    let first = initial_service.refresh().await.expect("first refresh");
    assert_eq!(
        first.outcomes["account-a"],
        RefreshOutcome::SuccessAuthoritative
    );
    let snapshot_before = initial_service.cache_snapshot().await;
    assert!(snapshot_before.account_support["gpt-one"].contains(&"account-a".into()));
    server.finish().await;

    // A transport failure has no destructive cache path. The same service is
    // pointed at a closed listener by using a fresh service with the old DB;
    // this also verifies hydration preserves the prior support.
    let closed = "http://127.0.0.1:1".to_owned();
    let recovered = service(config(closed), &database, CredentialStore::default()).await;
    let result = recovered
        .refresh()
        .await
        .expect("failed refresh is ordinary outcome");
    assert_eq!(result.outcomes["account-a"], RefreshOutcome::Failed);
    let snapshot_after = recovered.cache_snapshot().await;
    assert!(snapshot_after.account_support["gpt-one"].contains(&"account-a".into()));
}

#[tokio::test(flavor = "current_thread")]
async fn authoritative_withdrawal_emits_exact_event_and_updates_durable_state() {
    let requests = Arc::new(Mutex::new(Vec::new()));
    let server = FixtureServer::start_sequence(
        vec![
            (200, r#"{"data":[{"id":"gpt-old"}]}"#),
            (200, r#"{"data":[{"id":"gpt-replacement"}]}"#),
        ],
        requests.clone(),
    )
    .await;
    let (database, _directory) = database().await;
    let mut config = config(server.address.clone());
    config.models.catalog_withdrawal_policy = "confirmed_once".into();
    let service = service(config, &database, CredentialStore::default()).await;
    let result = service.refresh().await.expect("refresh");
    assert_eq!(
        result.outcomes["account-a"],
        RefreshOutcome::SuccessAuthoritative
    );
    let result = service.refresh().await.expect("withdrawal refresh");
    assert!(result.events.iter().any(|event| matches!(event, CatalogModelEvent::Reappeared(row) if row.canonical_model_id == "gpt-replacement")));
    assert!(result.events.iter().any(|event| matches!(event, CatalogModelEvent::Withdrawn(row) if row.canonical_model_id == "gpt-old" && row.upstream_protocol == "openai")));
    let snapshot = service.cache_snapshot().await;
    assert!(snapshot.account_support["gpt-replacement"].contains(&"account-a".into()));
    assert!(!snapshot.model_ids.contains(&"gpt-old".into()));
    let rows = eggpool::db::CatalogRepository::new(&database)
        .list_models()
        .await
        .expect("models");
    assert!(rows.iter().any(|row| row.model_id == "gpt-replacement"));
    assert!(!rows.iter().any(|row| row.model_id == "gpt-old"));
    server.finish().await;
}

#[tokio::test]
async fn withdrawal_deletes_price_snapshots_instead_of_failing_the_batch() {
    // `model_price_snapshots.model_id` is NO ACTION. A withdrawn model that
    // still has a price snapshot used to fail the whole `DELETE FROM models`
    // inside the persist batch, so the refresh could never apply a withdrawal
    // again for that account.
    let requests = Arc::new(Mutex::new(Vec::new()));
    let server = FixtureServer::start_sequence(
        vec![
            (200, r#"{"data":[{"id":"gpt-old"}]}"#),
            (200, r#"{"data":[{"id":"gpt-replacement"}]}"#),
        ],
        requests.clone(),
    )
    .await;
    let (database, _directory) = database().await;
    let mut config = config(server.address.clone());
    config.models.catalog_withdrawal_policy = "confirmed_once".into();
    let service = service(config, &database, CredentialStore::default()).await;
    service.refresh().await.expect("first refresh");
    database
        .call(|connection| {
            connection.execute(
                "INSERT INTO model_price_snapshots
                    (model_id, input_price_per_1k, output_price_per_1k)
                 VALUES ('gpt-old', 0.000_25, 0.000_75)",
                [],
            )?;
            Ok(())
        })
        .await
        .expect("price snapshot seeds");
    let result = service.refresh().await.expect("withdrawal refresh");
    assert_eq!(
        result.outcomes["account-a"],
        RefreshOutcome::SuccessAuthoritative
    );
    assert!(
        result
            .events
            .iter()
            .any(|event| matches!(event, CatalogModelEvent::Withdrawn(row) if row.canonical_model_id == "gpt-old")),
        "the withdrawal applies despite the price snapshot"
    );
    let rows = eggpool::db::CatalogRepository::new(&database)
        .list_models()
        .await
        .expect("models");
    assert!(!rows.iter().any(|row| row.model_id == "gpt-old"));
    let snapshots: i64 = database
        .call(|connection| {
            connection.query_row(
                "SELECT COUNT(*) FROM model_price_snapshots WHERE model_id = 'gpt-old'",
                [],
                |row| row.get(0),
            )
        })
        .await
        .expect("snapshot count");
    assert_eq!(
        snapshots, 0,
        "the price snapshot of a withdrawn model is deleted, not stranded"
    );
    server.finish().await;
}

#[test]
fn durable_model_rows_seed_additively_per_account() {
    // Generation build hydrates every durable `models` row into the shared
    // catalog. An authoritative single-model update is destructive by design,
    // so seeding the rows one at a time withdrew the account's other models
    // and the next persist tick deleted them from SQLite — rewriting
    // historical usage to `__deprecated__` on every start and reload. Durable
    // knowledge must seed additively and record no freshness.
    let mut cache = eggpool::catalog::ModelCatalogCache::default();
    cache.set_account_provider("account-a", "fixture");
    let models = ["durable-one", "durable-two", "durable-three"];
    for model_id in models {
        let mut input = eggpool::catalog::ModelInput::new(model_id.to_owned());
        input.protocol = Some("openai".into());
        input.protocol_source = Some("durable".into());
        input.resolution_status = eggpool::catalog::ProtocolResolutionStatus::Resolved;
        cache
            .seed_from_account("account-a", "fixture", std::slice::from_ref(&input))
            .expect("durable seed");
    }
    let snapshot = cache.snapshot();
    let mut model_ids = snapshot.model_ids.clone();
    model_ids.sort();
    let mut expected = models.to_vec();
    expected.sort();
    assert_eq!(
        model_ids, expected,
        "each durable row must survive the rows seeded after it"
    );
    for model_id in models {
        assert_eq!(
            snapshot.account_support[model_id],
            vec!["account-a".to_owned()],
            "{model_id} lost its account support"
        );
    }
    assert_eq!(
        snapshot.provider_model_keys.len(),
        models.len(),
        "no durable model pair was withdrawn"
    );
    assert!(
        snapshot.freshness.is_empty(),
        "stored rows are not freshness evidence"
    );
}

fn fixture_limits(
    context: Option<u64>,
    input: Option<u64>,
    output: Option<u64>,
    context_source: &str,
    input_source: &str,
    output_source: &str,
) -> EffectiveModelLimits {
    EffectiveModelLimits {
        context_tokens: context,
        input_tokens: input,
        output_tokens: output,
        enforce: true,
        context_source: context_source.to_owned(),
        input_source: input_source.to_owned(),
        output_source: output_source.to_owned(),
    }
}

#[tokio::test]
async fn parsed_catalog_limits_carry_their_catalog_source_and_missing_stays_unknown() {
    let (database, _directory) = database().await;
    let now = 1_700_000_000;
    let batch = CatalogPersistenceBatch {
        models: vec![
            CatalogModelWrite {
                model_id: "catalog-only".into(),
                display_name: None,
                protocol: "openai".into(),
                capabilities: json!({}),
                source_metadata: json!({
                    "max_context_tokens": 131_072,
                    "max_input_tokens": 65_536
                }),
                first_seen_at: now,
                last_seen_at: now,
                protocol_source: Some("fixture".into()),
            },
            CatalogModelWrite {
                model_id: "parsed-model".into(),
                display_name: None,
                protocol: "openai".into(),
                capabilities: json!({"max_context_tokens": 128_000}),
                source_metadata: json!({"max_input_tokens": 64_000}),
                first_seen_at: now,
                last_seen_at: now,
                protocol_source: Some("fixture".into()),
            },
        ],
        provider_models: vec![ProviderModelWrite {
            model_id: "parsed-model".into(),
            provider_id: "provider-a".into(),
            display_name: None,
            protocol: Some("openai".into()),
            capabilities: json!({"max_context_tokens": 64_000}),
            source_metadata: json!({"max_output_tokens": 8_192}),
            protocol_source: Some("fixture".into()),
            first_seen_at: now,
            last_seen_at: now,
            resolution_status: "resolved".into(),
        }],
        ..CatalogPersistenceBatch::default()
    };
    CatalogRepository::new(&database)
        .seed_static_persistence(batch)
        .await
        .expect("the persisted catalog rows seed");

    let mut cache = ModelCatalogCache::default();
    cache
        .hydrate_from_db(&database)
        .await
        .expect("the catalog hydrates from its durable rows");

    let provider_limits = cache
        .get_effective_limits("parsed-model", Some("provider-a"))
        .expect("the provider row parsed its limits");
    assert_eq!(provider_limits.context_tokens, Some(64_000));
    assert_eq!(provider_limits.context_source, "upstream_metadata");
    assert_eq!(provider_limits.input_tokens, None);
    assert_eq!(provider_limits.input_source, "unknown");
    assert_eq!(provider_limits.output_tokens, Some(8_192));
    assert_eq!(provider_limits.output_source, "upstream_metadata");

    let model_limits = cache
        .get_effective_limits("catalog-only", None)
        .expect("the model row parsed its limits");
    assert_eq!(model_limits.context_tokens, Some(131_072));
    assert_eq!(model_limits.context_source, "upstream_metadata");
    assert_eq!(model_limits.input_tokens, Some(65_536));
    assert_eq!(model_limits.input_source, "upstream_metadata");
    assert_eq!(model_limits.output_tokens, None);
    assert_eq!(model_limits.output_source, "unknown");

    let input = ModelFactInput {
        model_id: "catalog-only",
        limits: Some(&model_limits),
        ..ModelFactInput::default()
    };
    let facts = model_facts(&input);
    let context = facts
        .iter()
        .find(|fact| fact.key == "context")
        .expect("context fact");
    assert_eq!(context.source.as_deref(), Some("catalog"));
    assert_eq!(context.class, FactClass::UpstreamCatalog);
    let output = facts
        .iter()
        .find(|fact| fact.key == "output")
        .expect("output fact");
    assert_eq!(output.value, eggpool::public_model_facts::UNKNOWN);
    assert_eq!(output.source.as_deref(), Some("unknown"));
}

#[test]
fn multi_provider_minimum_records_the_winning_source_under_deterministic_order() {
    let mut cache = ModelCatalogCache::default();
    cache.set_account_provider("account-b", "provider-b");
    cache.set_account_provider("account-a", "provider-a");

    // provider-b is inserted first and supplies the lower input minimum; for
    // the equal context minimum, the stable provider order chooses provider-a.
    let mut provider_b = ModelInput::new("model-a");
    provider_b.limits = fixture_limits(
        Some(100_000),
        Some(64_000),
        None,
        "static_config",
        "static_config",
        "conservative",
    );
    let mut provider_a = ModelInput::new("model-a");
    provider_a.limits = fixture_limits(
        Some(100_000),
        Some(128_000),
        None,
        "provider_catalog",
        "upstream_metadata",
        "operator",
    );
    cache
        .seed_from_account("account-b", "provider-b", &[provider_b])
        .expect("provider-b seeds");
    cache
        .seed_from_account("account-a", "provider-a", &[provider_a])
        .expect("provider-a seeds");

    let merged = cache
        .get_effective_limits("model-a", None)
        .expect("the merged limits exist");
    assert_eq!(merged.context_tokens, Some(100_000));
    assert_eq!(
        merged.context_source, "provider_catalog",
        "the tie goes to the stable lower provider id"
    );
    assert_eq!(merged.input_tokens, Some(64_000));
    assert_eq!(
        merged.input_source, "static_config",
        "the lower input minimum carries its own provider source"
    );
    assert_eq!(merged.output_tokens, None);
    assert_eq!(
        merged.output_source, "unknown",
        "a figure no provider supplies stays unknown, never conservative"
    );

    let input = ModelFactInput {
        model_id: "model-a",
        limits: Some(&merged),
        ..ModelFactInput::default()
    };
    let facts = model_facts(&input);
    let context = facts
        .iter()
        .find(|fact| fact.key == "context")
        .expect("context fact");
    assert_eq!(context.source.as_deref(), Some("catalog"));
    assert_eq!(context.class, FactClass::UpstreamCatalog);
    let input_limit = facts
        .iter()
        .find(|fact| fact.key == "input_limit")
        .expect("input fact");
    assert_eq!(input_limit.source.as_deref(), Some("operator"));
    assert_eq!(input_limit.class, FactClass::OperatorDeclaration);
    let output = facts
        .iter()
        .find(|fact| fact.key == "output")
        .expect("output fact");
    assert_eq!(output.value, eggpool::public_model_facts::UNKNOWN);
    assert_eq!(output.source.as_deref(), Some("unknown"));
}

#[test]
fn catalog_limit_overrides_keep_their_operator_source() {
    let mut config = Config::default();
    config.model_overrides.insert(
        "model-a".into(),
        ModelOverrideConfig {
            max_context_tokens: Some(300_000),
            ..ModelOverrideConfig::default()
        },
    );
    config.providers.insert(
        "provider-a".into(),
        ProviderConfig {
            id: "provider-a".into(),
            ..ProviderConfig::default()
        },
    );
    config
        .providers
        .get_mut("provider-a")
        .expect("provider fixture")
        .model_overrides
        .insert(
            "model-a".into(),
            ModelOverrideConfig {
                max_output_tokens: Some(12_000),
                ..ModelOverrideConfig::default()
            },
        );

    let mut cache = ModelCatalogCache::default();
    cache.set_config(&config);
    cache.set_account_provider("account-a", "provider-a");
    let mut input = ModelInput::new("model-a");
    input.limits = fixture_limits(
        Some(100_000),
        Some(50_000),
        Some(4_000),
        "upstream_metadata",
        "upstream_metadata",
        "upstream_metadata",
    );
    cache
        .seed_from_account("account-a", "provider-a", &[input])
        .expect("provider-a seeds");

    let effective = cache
        .get_effective_limits("model-a", Some("provider-a"))
        .expect("the provider's effective limits exist");
    assert_eq!(effective.context_tokens, Some(300_000));
    assert_eq!(effective.context_source, "global_override");
    assert_eq!(effective.input_tokens, Some(50_000));
    assert_eq!(effective.input_source, "upstream_metadata");
    assert_eq!(effective.output_tokens, Some(12_000));
    assert_eq!(effective.output_source, "provider_override");

    let fact_input = ModelFactInput {
        model_id: "model-a",
        limits: Some(&effective),
        ..ModelFactInput::default()
    };
    let facts = model_facts(&fact_input);
    let context = facts
        .iter()
        .find(|fact| fact.key == "context")
        .expect("context fact");
    assert_eq!(context.source.as_deref(), Some("operator"));
    assert_eq!(context.class, FactClass::OperatorDeclaration);
    let input_limit = facts
        .iter()
        .find(|fact| fact.key == "input_limit")
        .expect("input fact");
    assert_eq!(input_limit.source.as_deref(), Some("catalog"));
    assert_eq!(input_limit.class, FactClass::UpstreamCatalog);
    let output = facts
        .iter()
        .find(|fact| fact.key == "output")
        .expect("output fact");
    assert_eq!(output.source.as_deref(), Some("operator"));
    assert_eq!(output.class, FactClass::OperatorDeclaration);
}
