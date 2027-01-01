//! Public-deployment M068: the standard `/v1/models` discovery contract.
//!
//! `/v1/models` stays the standard OpenAI-compatible authorized model list:
//! every object carries exactly `id`, `object`, `owned_by`, and `name`, with
//! no extension object or rich field. Authorization still filters the list,
//! and rich metadata stays on the authenticated
//! `/api/integrations/v1/profile`.

use std::{collections::BTreeSet, sync::Arc};

use axum::{
    Router,
    body::Body,
    http::{Request, StatusCode},
};
use eggpool::{
    Config,
    config::{
        AccountConfig, ModelRouteConfig, ModelRouterConfig, ProviderAuthConfig, ProviderConfig,
        ProviderStaticModelConfig,
    },
    db::{
        AccountRepository, Database, DatabaseConfig, MigrationRunner, routing_policy::ExposureMode,
    },
    identity,
    model_policy::{ModelPolicyService, ProfileRateTier},
    routing_policy::RoutingPolicyService,
    runtime_lifecycle::{ProcessRuntime, RuntimeGenerationFactory, RuntimeManager},
    server::{AppState, build_router},
};
use serde_json::Value;
use tempfile::tempdir;
use tower::ServiceExt;

const ADMIN_PASSWORD: &str = "M068 strong admin password passphrase";
const MEMBER_PASSWORD: &str = "M068 member password passphrase";

async fn database() -> (tempfile::TempDir, Database) {
    let directory = tempdir().expect("temporary discovery directory");
    let database = Database::open(DatabaseConfig {
        path: directory
            .path()
            .join("eggpool.sqlite3")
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

fn discovery_config(database_path: &str) -> Config {
    let mut config = Config::default();
    config.database.path = database_path.to_owned();
    config.server.host = "127.0.0.1".to_owned();
    config.server.api_key = None;
    config.integrations.advertise_base_url = Some("https://pool.example.internal/v1".to_owned());
    config.dashboard.enabled = true;
    config.dashboard.public = true;
    config.models.startup_refresh = false;
    config.providers.insert(
        "provider-a".to_owned(),
        ProviderConfig {
            id: "provider-a".to_owned(),
            base_url: "https://provider-a.invalid/v1".to_owned(),
            protocols: vec!["openai".to_owned()],
            auth: ProviderAuthConfig {
                mode: "none".to_owned(),
                ..ProviderAuthConfig::default()
            },
            accounts: vec![AccountConfig {
                name: "account-a".to_owned(),
                enabled: true,
                weight: 1.0,
                ..AccountConfig::default()
            }],
            static_models: vec![
                ProviderStaticModelConfig {
                    id: "model-a".to_owned(),
                    display_name: Some("Model A".to_owned()),
                    protocol: Some("openai".to_owned()),
                    max_context_tokens: Some(64_000),
                    ..ProviderStaticModelConfig::default()
                },
                ProviderStaticModelConfig {
                    id: "model-b".to_owned(),
                    display_name: Some("Model B".to_owned()),
                    protocol: Some("openai".to_owned()),
                    max_context_tokens: Some(32_000),
                    ..ProviderStaticModelConfig::default()
                },
            ],
            ..ProviderConfig::default()
        },
    );
    let mut router = ModelRouterConfig {
        selector_model: "model-a".to_owned(),
        default_model: "model-a".to_owned(),
        ..ModelRouterConfig::default()
    };
    router.routes.insert(
        "default".to_owned(),
        ModelRouteConfig {
            model: "model-a".to_owned(),
            description: "default route".to_owned(),
        },
    );
    config
        .model_routers
        .insert("virtual-route".to_owned(), router);
    config.validate().expect("test config validates");
    config
}

async fn discovery_app() -> (
    tempfile::TempDir,
    Database,
    Router,
    identity::UserSummary,
    String,
) {
    let (directory, database) = database().await;
    let config = discovery_config(&directory.path().join("eggpool.sqlite3").to_string_lossy());
    let durable: Vec<eggpool::db::AccountConfig> = config
        .providers
        .iter()
        .flat_map(|(provider_id, provider)| {
            provider
                .accounts
                .iter()
                .map(|account| eggpool::db::AccountConfig {
                    name: account.name.clone(),
                    api_key_env: account.api_key_env.clone(),
                    enabled: account.enabled,
                    weight: account.weight,
                    provider_id: provider_id.clone(),
                })
        })
        .collect();
    AccountRepository::new(&database)
        .sync_from_config(durable)
        .await
        .expect("accounts sync");

    identity::mark_fresh_uninitialized(&database)
        .await
        .expect("identity state initializes");
    let (admin, _) = identity::bootstrap_admin(&database, "admin", ADMIN_PASSWORD)
        .await
        .expect("administrator bootstraps");
    identity::enable_managed(&database, &admin.id)
        .await
        .expect("managed access enables");

    let policy = ModelPolicyService::new(database.clone());
    policy
        .create_profile(
            "member-allowed",
            "Member allowed",
            "deny",
            ProfileRateTier::default(),
            &admin.id,
        )
        .await
        .expect("profile is created");
    policy
        .set_profile_rule("member-allowed", "model-a", "allow", &admin.id)
        .await
        .expect("model-a rule saves");
    policy
        .set_profile_rule("member-allowed", "virtual-route", "allow", &admin.id)
        .await
        .expect("virtual alias rule saves");
    let member = identity::create_member_with_profile(
        &database,
        &admin.id,
        "member",
        MEMBER_PASSWORD,
        Some("member-allowed"),
    )
    .await
    .expect("member is created with the profile");
    let credential =
        identity::issue_personal_api_token(&database, &admin.id, &member.id, "discovery")
            .await
            .expect("discovery credential is issued");

    let process = ProcessRuntime::new(database.clone()).expect("process runtime");
    let candidate = RuntimeGenerationFactory::prepare(
        &process,
        config.clone(),
        "model-discovery-api".to_owned(),
        1,
    )
    .await
    .expect("generation prepares");
    let manager = Arc::new(RuntimeManager::new(
        candidate.transfer().expect("generation transfers"),
    ));
    let app = build_router(AppState::from_runtime(config, database.clone(), manager));
    (directory, database, app, admin, credential.token)
}

async fn get_json(app: &Router, path: &str, token: Option<&str>) -> (StatusCode, Value) {
    let mut builder = Request::builder().uri(path);
    if let Some(token) = token {
        builder = builder.header("authorization", format!("Bearer {token}"));
    }
    let response = app
        .clone()
        .oneshot(builder.body(Body::empty()).expect("request builds"))
        .await
        .expect("request completes");
    let status = response.status();
    let bytes = axum::body::to_bytes(response.into_body(), 1024 * 1024)
        .await
        .expect("body reads");
    let value = serde_json::from_slice(&bytes)
        .unwrap_or_else(|_| Value::String(String::from_utf8_lossy(&bytes).into_owned()));
    (status, value)
}

fn discovery_ids(payload: &Value) -> Vec<String> {
    payload["data"]
        .as_array()
        .expect("data array")
        .iter()
        .map(|entry| entry["id"].as_str().expect("model id").to_owned())
        .collect()
}

fn assert_only_standard_discovery_objects(payload: &Value) {
    let top_level: BTreeSet<&str> = payload
        .as_object()
        .expect("discovery payload object")
        .keys()
        .map(String::as_str)
        .collect();
    assert_eq!(
        top_level,
        BTreeSet::from(["data", "object"]),
        "the discovery envelope carries only the standard keys"
    );
    assert_eq!(payload["object"], "list");
    let data = payload["data"].as_array().expect("data array");
    assert!(!data.is_empty(), "discovery returns an authorized entry");
    for entry in data {
        let fields: BTreeSet<&str> = entry
            .as_object()
            .expect("model object")
            .keys()
            .map(String::as_str)
            .collect();
        assert_eq!(
            fields,
            BTreeSet::from(["id", "name", "object", "owned_by"]),
            "each /v1/models entry carries exactly the four standard fields: {entry}"
        );
        let id = entry["id"].as_str().expect("id string");
        assert_eq!(entry["object"], "model");
        assert_eq!(entry["owned_by"], "eggpool");
        assert_eq!(entry["name"], id);
        for extension in [
            "eggpool",
            "virtual",
            "model_router",
            "capabilities",
            "limits",
            "routing_priority",
        ] {
            assert!(
                entry.get(extension).is_none(),
                "the standard discovery object has no {extension} field: {entry}"
            );
        }
    }
}

#[tokio::test]
async fn standard_models_discovery_carries_only_the_four_standard_fields() {
    let (_directory, database, app, admin, token) = discovery_app().await;

    // Consolidated default exposure: canonical concrete ids and virtual alias.
    let (status, consolidated) = get_json(&app, "/v1/models", Some(&token)).await;
    assert_eq!(status, StatusCode::OK, "{consolidated}");
    let ids = discovery_ids(&consolidated);
    assert!(ids.iter().any(|id| id == "model-a"), "concrete id: {ids:?}");
    assert!(
        ids.iter().any(|id| id == "virtual-route"),
        "virtual alias: {ids:?}"
    );
    assert!(
        !ids.iter().any(|id| id == "model-b"),
        "the unauthorized model is absent: {ids:?}"
    );
    assert!(
        !ids.iter().any(|id| id == "ghost-model"),
        "the unknown model is absent: {ids:?}"
    );
    assert_only_standard_discovery_objects(&consolidated);

    // Separate exposure: provider-qualified ids and the virtual alias.
    RoutingPolicyService::new(database.clone())
        .set_exposure_mode(ExposureMode::Separate, &admin.id)
        .await
        .expect("separate exposure saves");
    let (status, separate) = get_json(&app, "/v1/models", Some(&token)).await;
    assert_eq!(status, StatusCode::OK, "{separate}");
    let ids = discovery_ids(&separate);
    assert!(
        ids.iter().any(|id| id == "model-a/provider-a"),
        "qualified id: {ids:?}"
    );
    assert!(
        ids.iter().any(|id| id == "virtual-route"),
        "virtual alias: {ids:?}"
    );
    assert!(
        !ids.iter().any(|id| id == "model-b/provider-a"),
        "the unauthorized qualified model is absent: {ids:?}"
    );
    assert!(
        !ids.iter().any(|id| id == "model-a"),
        "separate exposure advertises qualified ids: {ids:?}"
    );
    assert_only_standard_discovery_objects(&separate);

    // Rich metadata stays on the authenticated integration profile.
    let (unauth_status, _) = get_json(&app, "/api/integrations/v1/profile", None).await;
    assert_eq!(unauth_status, StatusCode::UNAUTHORIZED);
    let (profile_status, profile) =
        get_json(&app, "/api/integrations/v1/profile", Some(&token)).await;
    assert_eq!(profile_status, StatusCode::OK, "{profile}");
    assert_eq!(profile["schema_version"], 1);
    let profile_models = profile["models"].as_array().expect("profile models");
    assert!(!profile_models.is_empty());
    let model = profile_models
        .iter()
        .find(|model| model["public_id"] == "model-a/provider-a")
        .expect("the qualified model is in the rich profile");
    assert!(model.get("display_name").is_some());
    assert!(model.get("capabilities").is_some());
    for entry in profile_models {
        assert!(
            entry.get("capabilities").is_some(),
            "the rich profile entry still carries capabilities: {entry}"
        );
    }

    database.close().await.expect("database closes");
}
