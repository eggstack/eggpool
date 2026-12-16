//! Integration evidence for the code-owned public admission defaults.
//!
//! A declared public capacity posture supplies the short-window admission
//! rates the operator left unset. These tests assert that the supplied rate
//! is the one the operator's own value never replaces, that the refusal is
//! the instance's existing admission refusal, and that an instance without a
//! declared posture refuses nothing.

use std::{
    collections::{BTreeMap, BTreeSet},
    sync::Arc,
};

use axum::{Router, body::Body};
use bytes::Bytes;
use eggpool::{
    Config,
    accounts::{AccountRegistry, CredentialStore},
    catalog::{ModelCatalogCache, ModelInput, ProtocolResolutionStatus},
    config::{AccountConfig, ProviderAuthConfig, ProviderConfig},
    coordinator::{
        AttemptBuilder, DurableFinalizer, FinalizationSupervisor, FiniteCoordinator,
        InferenceState, PublicationService, RetryPolicy, StreamingCoordinator, WireResolver,
        WireResolverConfig,
    },
    db::{Account, Database, DatabaseConfig, MigrationRunner},
    health::HealthManager,
    identity,
    model_policy::{ModelPolicyService, ProfileRateTier},
    model_router::{ModelRouterAffinity, ModelRouterRegistry},
    providers::ProviderClientPool,
    quota::{AccountQuota, QuotaEstimator},
    routing::{EligibilityPolicy, RoutingRouter},
    routing_policy::RoutingPolicyService,
    server::{AppState, build_router},
    wire::{ConfiguredWireProfile, WireCodecId, WireProfileDefinition, WireRuntime, WireSurface},
};
use http::{Request, StatusCode, header};
use serde_json::json;
use tower::ServiceExt;

const MEMBER_ID: &str = "public-default-member";
const PROFILE_ID: &str = "public-default-profile";
const ACCOUNT_NAME: &str = "public-default-account";
const SECOND_ACCOUNT_NAME: &str = "public-default-account-2";
const PROVIDER_ID: &str = "public-default-provider";
const MODEL_ID: &str = "public-default-model";

/// The scope header the existing admission refusal carries.
const SCOPE_HEADER: &str = "x-eggpool-admission-scope";

struct Fixture {
    app: Router,
    token: String,
}

/// Build an instance with one provider, two enabled accounts, and the
/// named capacity posture and admission rates.
///
/// Two enabled accounts at thirty-two connections each reach the
/// sixty-four connection fan-in a declared public posture requires, so the
/// posture's own fail-closed prerequisites hold and the only thing under
/// test is the admission ceiling the posture supplies.
async fn fixture(
    capacity: &str,
    requests_per_minute_per_principal: Option<u32>,
    global_requests_per_minute: Option<u32>,
) -> Fixture {
    let database = Database::open(DatabaseConfig::default())
        .await
        .expect("database opens");
    MigrationRunner::new(&database)
        .run()
        .await
        .expect("database migrates");
    database
        .call(|connection| {
            connection.execute(
                "INSERT INTO users(id, username, normalized_username, role, password_hash) \
                 VALUES (?1, ?1, ?1, 'member', 'test-hash')",
                [MEMBER_ID],
            )?;
            connection.execute(
                "INSERT INTO accounts (id, name, api_key_env, enabled, provider_id) \
                 VALUES (1, ?1, 'UNUSED', 1, ?2)",
                (ACCOUNT_NAME, PROVIDER_ID),
            )?;
            connection.execute(
                "INSERT INTO accounts (id, name, api_key_env, enabled, provider_id) \
                 VALUES (2, ?1, 'UNUSED', 1, ?2)",
                (SECOND_ACCOUNT_NAME, PROVIDER_ID),
            )?;
            connection.execute(
                "INSERT INTO models (model_id, protocol, provider_id, resolution_status) \
                 VALUES (?1, 'openai', ?2, 'resolved')",
                (MODEL_ID, PROVIDER_ID),
            )?;
            Ok(())
        })
        .await
        .expect("identity and routing fixtures insert");

    let policy = ModelPolicyService::new(database.clone());
    policy
        .create_profile(
            PROFILE_ID,
            "Public default profile",
            "allow",
            ProfileRateTier::default(),
            MEMBER_ID,
        )
        .await
        .expect("profile is created");
    policy
        .assign_profile(MEMBER_ID, PROFILE_ID, MEMBER_ID)
        .await
        .expect("profile is assigned");
    let token = identity::issue_api_token(&database, MEMBER_ID, "public-admission-defaults")
        .await
        .expect("member token is issued")
        .token;

    let mut config = Config::default();
    config.deployment.capacity = capacity.to_owned();
    config.admission_fairness.requests_per_minute_per_principal = requests_per_minute_per_principal;
    config.admission_fairness.global_requests_per_minute = global_requests_per_minute;
    let mut provider = ProviderConfig {
        id: PROVIDER_ID.to_owned(),
        base_url: "http://127.0.0.1:1/v1".to_owned(),
        protocols: vec!["openai".to_owned()],
        auth: ProviderAuthConfig {
            mode: "none".to_owned(),
            ..Default::default()
        },
        // The two enabled direct-route accounts share one physical pool.
        max_connections: 64,
        pool_timeout_s: 10.0,
        ..Default::default()
    };
    provider.accounts.push(AccountConfig {
        name: ACCOUNT_NAME.to_owned(),
        enabled: true,
        ..Default::default()
    });
    provider.accounts.push(AccountConfig {
        name: SECOND_ACCOUNT_NAME.to_owned(),
        enabled: true,
        ..Default::default()
    });
    config
        .providers
        .insert(PROVIDER_ID.to_owned(), provider.clone());
    config.validate().expect("fixture config validates");

    let accounts = vec![
        Account {
            id: 1,
            name: ACCOUNT_NAME.to_owned(),
            api_key_env: "UNUSED".to_owned(),
            enabled: true,
            weight: 1.0,
            provider_id: PROVIDER_ID.to_owned(),
        },
        Account {
            id: 2,
            name: SECOND_ACCOUNT_NAME.to_owned(),
            api_key_env: "UNUSED".to_owned(),
            enabled: true,
            weight: 1.0,
            provider_id: PROVIDER_ID.to_owned(),
        },
    ];
    let registry = AccountRegistry::from_config(&config, &accounts, &CredentialStore::default())
        .expect("account registry builds");
    let mut catalog = ModelCatalogCache::default();
    catalog.set_account_provider(ACCOUNT_NAME, PROVIDER_ID);
    catalog.set_account_provider(SECOND_ACCOUNT_NAME, PROVIDER_ID);
    let mut model = ModelInput::new(MODEL_ID);
    model.protocol = Some("openai".to_owned());
    model.protocol_source = Some("fixture".to_owned());
    model.resolution_status = ProtocolResolutionStatus::Resolved;
    catalog
        .update_from_account(ACCOUNT_NAME, PROVIDER_ID, &[model], true, true)
        .expect("catalog model is seeded");
    let health = HealthManager::new();
    for account in registry.all() {
        health.register_account(account.account_id, &account.account_name);
    }
    let router = RoutingRouter::new(
        registry,
        catalog,
        QuotaEstimator::new([AccountQuota::new(ACCOUNT_NAME)]),
        Some(health),
        EligibilityPolicy::default(),
    );

    let provider_profiles = BTreeMap::from([(PROVIDER_ID.to_owned(), vec![openai_chat_profile()])]);
    let providers = BTreeMap::from([(PROVIDER_ID.to_owned(), provider)]);
    let clients = ProviderClientPool::from_config(&config).expect("client pool builds");
    let wire = WireRuntime::embedded().expect("wire runtime builds");
    let attempts = AttemptBuilder::new(clients.clone(), wire.clone());
    let publication = PublicationService::new(database.clone());
    let finalizer = DurableFinalizer::new(database.clone());
    let supervisor = FinalizationSupervisor::new(finalizer);
    let finite = FiniteCoordinator::new(
        router.clone(),
        publication.clone(),
        attempts.clone(),
        wire.clone(),
        WireResolver::new(WireResolverConfig::default()),
        provider_profiles.clone(),
        providers.clone(),
        CredentialStore::default(),
        supervisor.clone(),
        RetryPolicy::default(),
    );
    let streaming = StreamingCoordinator::new(
        router.clone(),
        publication.clone(),
        attempts,
        wire,
        WireResolver::new(WireResolverConfig::default()),
        provider_profiles,
        providers,
        CredentialStore::default(),
        supervisor,
        RetryPolicy::default(),
    );
    let known_providers = BTreeSet::from([PROVIDER_ID.to_owned()]);
    let model_router = ModelRouterRegistry::empty();
    let inference = InferenceState::from_parts_with_model_policy(
        finite,
        streaming,
        model_router,
        Arc::new(ModelRouterAffinity::new()),
        known_providers,
        10 * 1024 * 1024,
        router.clone(),
        None,
        Some(policy.clone()),
    )
    .with_routing_policy(RoutingPolicyService::new(database.clone()));
    let app = build_router(AppState::from_inference(
        config,
        database.clone(),
        clients,
        Arc::new(inference),
    ));

    Fixture { app, token }
}

fn openai_chat_profile() -> ConfiguredWireProfile {
    ConfiguredWireProfile {
        definition: WireProfileDefinition {
            surface: WireSurface::OpenaiChatCompletions,
            request_codec: WireCodecId::OpenaiChat,
            response_codec: WireCodecId::OpenaiChat,
            stream_codec: WireCodecId::OpenaiChatSse,
        },
        path_template: "/v1/{model}/dispatch".to_owned(),
        stream_path_template: Some("/v1/{model}/stream".to_owned()),
        priority: 0,
    }
}

fn inference_request(token: &str) -> Request<Body> {
    Request::builder()
        .method("POST")
        .uri("/v1/chat/completions")
        .header(header::AUTHORIZATION, format!("Bearer {token}"))
        .header(header::CONTENT_TYPE, "application/json")
        .body(Body::from(Bytes::from(
            json!({
                "model": MODEL_ID,
                "messages": [{"role": "user", "content": "a request"}],
                "max_tokens": 8
            })
            .to_string(),
        )))
        .expect("inference request builds")
}

/// Send `count` requests and report the first refusal's scope, if any.
///
/// The refusal is the instance's existing admission refusal: the same
/// status, the same scope header, and a retry delay. The scope is read from
/// the header rather than assumed.
async fn drive(app: &Router, token: &str, count: usize) -> (usize, Option<String>) {
    let mut admitted = 0_usize;
    for index in 0..count {
        let response = app
            .clone()
            .oneshot(inference_request(token))
            .await
            .expect("the request completes");
        if response.status() == StatusCode::TOO_MANY_REQUESTS {
            let scope = response
                .headers()
                .get(SCOPE_HEADER)
                .and_then(|value| value.to_str().ok())
                .expect("the refusal carries a scope header")
                .to_owned();
            assert!(
                response.headers().contains_key(header::RETRY_AFTER),
                "the refusal carries a retry delay: request {index}"
            );
            return (admitted, Some(scope));
        }
        admitted += 1;
    }
    (admitted, None)
}

#[tokio::test]
async fn a_configured_rate_is_never_replaced_by_the_code_owned_default() {
    // The operator configured a per-principal rate of three. The code-owned
    // default is one hundred and twenty, so a refusal at the fourth request
    // proves the operator's own value is the one in force.
    let fixture = fixture("public", Some(3), Some(600_000)).await;
    let (admitted, scope) = drive(&fixture.app, &fixture.token, 10).await;
    assert_eq!(
        admitted, 3,
        "the operator's configured per-principal rate is the one in force"
    );
    assert_eq!(
        scope.as_deref(),
        Some("principal"),
        "the refusal is the instance's existing admission refusal"
    );
}

#[tokio::test]
async fn the_code_owned_global_default_never_replaces_a_configured_global_rate() {
    // The operator configured a global rate of one. The code-owned global
    // default is one hundred and eighty thousand, so a refusal at the
    // second request proves the operator's own value is the one in force.
    let fixture = fixture("public", None, Some(1)).await;
    let (admitted, scope) = drive(&fixture.app, &fixture.token, 10).await;
    assert_eq!(admitted, 1);
    assert_eq!(
        scope.as_deref(),
        Some("global"),
        "the global scope refuses before the per-principal scope"
    );
}

#[tokio::test]
async fn the_code_owned_per_principal_default_fills_the_rate_the_operator_left_unset() {
    // The operator configured only the global rate. The per-principal rate
    // is the half they left unset, so the code-owned default supplies it:
    // one hundred and twenty requests a minute for this one caller. The
    // refusal at the hundred and twenty-first request proves the default is
    // the rate in force, and the scope proves it is the per-principal rule.
    let fixture = fixture("public", None, Some(600_000)).await;
    let (admitted, scope) = drive(&fixture.app, &fixture.token, 200).await;
    assert_eq!(
        admitted, 120,
        "the code-owned per-principal default is the rate in force"
    );
    assert_eq!(
        scope.as_deref(),
        Some("principal"),
        "the refusal is the instance's existing per-principal admission refusal"
    );
}

#[tokio::test]
async fn an_instance_without_a_declared_posture_refuses_nothing() {
    // The same configuration without a declared public posture: the
    // per-principal rate stays unset, so the short-window limiter has no
    // per-principal rule and the operator's global rate is never reached.
    let fixture = fixture("local", None, Some(600_000)).await;
    let (admitted, scope) = drive(&fixture.app, &fixture.token, 150).await;
    assert_eq!(admitted, 150, "no request was refused");
    assert_eq!(scope, None);
}
