//! Integration evidence for the one fused admission read.
//!
//! The managed inference hot path composes credential and admission facts in
//! one gate acquisition. These tests assert the count, denial paths, that the
//! legacy path still verifies no credential, and that policy revisions remain
//! per-request.

use std::{
    collections::{BTreeMap, BTreeSet},
    future::Future,
    sync::Arc,
    task::Poll,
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
    runtime_lifecycle::{ProcessRuntime, RuntimeGenerationFactory, RuntimeManager},
    server::{AppState, build_router},
    wire::{ConfiguredWireProfile, WireCodecId, WireProfileDefinition, WireRuntime, WireSurface},
};
use http::{Request, StatusCode, header};
use serde_json::json;
use tower::ServiceExt;

const ADMIN_ID: &str = "fused-admin";
const MEMBER_ID: &str = "fused-member";
const PROFILE_ID: &str = "fused-profile";
const ACCOUNT_NAME: &str = "fused-account";
const PROVIDER_ID: &str = "fused-provider";
const MODEL_ID: &str = "fused-model";

struct Fixture {
    database: Database,
    app: Router,
    policy: ModelPolicyService,
    member_token: String,
    runtime: Arc<RuntimeManager>,
    config: Config,
}

async fn fixture(access_state: &str) -> Fixture {
    fixture_with_rates(access_state, None, None).await
}

async fn fixture_with_rates(
    access_state: &str,
    per_principal_rate: Option<u32>,
    global_rate: Option<u32>,
) -> Fixture {
    let database = Database::open(DatabaseConfig::default())
        .await
        .expect("database opens");
    MigrationRunner::new(&database)
        .run()
        .await
        .expect("database migrates");
    let access_state_value = access_state.to_owned();
    database
        .call(move |connection| {
            connection.execute(
                "INSERT INTO users(id, username, normalized_username, role, password_hash) \
                 VALUES (?1, ?1, ?1, 'admin', 'test-hash')",
                [ADMIN_ID],
            )?;
            connection.execute(
                "INSERT INTO users(id, username, normalized_username, role, password_hash) \
                 VALUES (?1, ?1, ?1, 'member', 'test-hash')",
                [MEMBER_ID],
            )?;
            connection.execute(
                "UPDATE user_access_state SET state = ?1, updated_at = CURRENT_TIMESTAMP \
                 WHERE singleton = 1",
                [access_state_value],
            )?;
            connection.execute(
                "INSERT INTO accounts (id, name, api_key_env, enabled, provider_id) \
                 VALUES (1, ?1, 'UNUSED', 1, ?2)",
                (ACCOUNT_NAME, PROVIDER_ID),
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
    if access_state != "legacy_unmigrated" {
        policy
            .create_profile(
                PROFILE_ID,
                "Fused profile",
                "allow",
                ProfileRateTier::default(),
                ADMIN_ID,
            )
            .await
            .expect("profile is created");
        policy
            .assign_profile(MEMBER_ID, PROFILE_ID, ADMIN_ID)
            .await
            .expect("profile is assigned");
    }
    let member_token = identity::issue_api_token(&database, MEMBER_ID, "fused-admission-read")
        .await
        .expect("member token is issued")
        .token;

    let mut config = Config::default();
    config.admission_fairness.requests_per_minute_per_principal = per_principal_rate;
    config.admission_fairness.global_requests_per_minute = global_rate;
    let mut provider = ProviderConfig {
        id: PROVIDER_ID.to_owned(),
        base_url: "http://127.0.0.1:1/v1".to_owned(),
        protocols: vec!["openai".to_owned()],
        auth: ProviderAuthConfig {
            mode: "none".to_owned(),
            ..Default::default()
        },
        ..Default::default()
    };
    provider.accounts.push(AccountConfig {
        name: ACCOUNT_NAME.to_owned(),
        ..Default::default()
    });
    config
        .providers
        .insert(PROVIDER_ID.to_owned(), provider.clone());
    config.validate().expect("fixture config validates");

    let account = Account {
        id: 1,
        name: ACCOUNT_NAME.to_owned(),
        api_key_env: "UNUSED".to_owned(),
        enabled: true,
        weight: 1.0,
        provider_id: PROVIDER_ID.to_owned(),
    };
    let registry = AccountRegistry::from_config(&config, &[account], &CredentialStore::default())
        .expect("account registry builds");
    let mut catalog = ModelCatalogCache::default();
    catalog.set_account_provider(ACCOUNT_NAME, PROVIDER_ID);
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
    let app_state = AppState::from_inference(
        config.clone(),
        database.clone(),
        clients,
        Arc::new(inference),
    );
    let runtime = Arc::clone(&app_state.runtime);
    let app = build_router(app_state);

    Fixture {
        database,
        app,
        policy,
        member_token,
        runtime,
        config,
    }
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

fn inference_request_without_credential() -> Request<Body> {
    let mut request = inference_request("unused-test-credential");
    request.headers_mut().remove(header::AUTHORIZATION);
    request
}

async fn credential_last_used_at(database: &Database) -> Option<String> {
    database
        .call(|connection| {
            connection.query_row(
                "SELECT max(last_used_at) FROM user_credentials",
                [],
                |row| row.get::<_, Option<String>>(0),
            )
        })
        .await
        .expect("the credential row is readable")
}

#[tokio::test]
async fn a_managed_request_performs_one_combined_credential_admission_read() {
    let fixture = fixture("managed").await;
    // The first request warms the owner's caches, exactly as it does in
    // production. The counts below describe the steady state.
    let _warm = fixture
        .app
        .clone()
        .oneshot(inference_request(&fixture.member_token))
        .await
        .expect("the warm request completes");

    let before = fixture.database.read_counts();
    let _second = fixture
        .app
        .clone()
        .oneshot(inference_request(&fixture.member_token))
        .await
        .expect("the measured request completes");
    let after = fixture.database.read_counts();

    assert_eq!(
        after.credential_admission_reads - before.credential_admission_reads,
        1,
        "one combined acquisition carries credentials, policy revisions, and funding facts"
    );
    assert_eq!(
        after.credential_reads - before.credential_reads,
        0,
        "the credential acquisition is not counted a second time"
    );
    assert_eq!(
        after.admission_reads - before.admission_reads,
        0,
        "the admission acquisition is not counted a second time"
    );
    fixture.database.close().await.expect("database closes");
}

#[tokio::test]
async fn a_generation_change_after_authentication_reloads_admission_facts() {
    let fixture = fixture("managed").await;
    let before = fixture.database.read_counts();
    let mut request = Box::pin(
        fixture
            .app
            .clone()
            .oneshot(inference_request(&fixture.member_token)),
    );

    std::future::poll_fn(|context| match request.as_mut().poll(context) {
        Poll::Pending => Poll::Ready(()),
        Poll::Ready(_) => panic!("the request should suspend on its credential read"),
    })
    .await;
    let suspended = fixture.database.read_counts();
    assert_eq!(
        suspended.credential_admission_reads - before.credential_admission_reads,
        1,
        "authentication has acquired its old-generation seed before the reload"
    );

    let process = ProcessRuntime::new(fixture.database.clone()).expect("process runtime builds");
    let candidate = RuntimeGenerationFactory::prepare(
        &process,
        fixture.config.clone(),
        "fused-generation-two".to_owned(),
        2,
    )
    .await
    .expect("replacement generation prepares");
    let mut publication = fixture
        .runtime
        .stage(1, &candidate)
        .expect("replacement generation stages");
    publication
        .commit_pointer()
        .expect("replacement pointer commits");
    publication
        .accept()
        .expect("replacement generation publishes");

    let _response = request.await.expect("the request completes after reload");
    let after = fixture.database.read_counts();
    assert_eq!(fixture.runtime.active_slot().generation_id(), 2);
    assert_eq!(
        after.credential_admission_reads - before.credential_admission_reads,
        1,
        "credential and prepublication reads stay fused under the original lease"
    );
    assert_eq!(
        after.admission_reads - before.admission_reads,
        1,
        "the stale facts are discarded and re-read under the newly active generation"
    );
    fixture.database.close().await.expect("database closes");
}

#[tokio::test]
async fn an_unavailable_inference_lease_falls_back_to_credential_only_authentication() {
    let fixture = fixture("managed").await;
    fixture.runtime.shutdown();
    let before = fixture.database.read_counts();

    let invalid = fixture
        .app
        .clone()
        .oneshot(inference_request("invalid-fallback-credential"))
        .await
        .expect("invalid credential refusal completes");
    assert_eq!(invalid.status(), StatusCode::UNAUTHORIZED);

    let valid = fixture
        .app
        .clone()
        .oneshot(inference_request(&fixture.member_token))
        .await
        .expect("valid credential reaches the unavailable-generation response");
    let after = fixture.database.read_counts();
    assert_eq!(valid.status(), StatusCode::SERVICE_UNAVAILABLE);
    assert_eq!(
        after.credential_reads - before.credential_reads,
        2,
        "each lease-unavailable request still performs its credential-only read"
    );
    assert_eq!(
        after.credential_admission_reads - before.credential_admission_reads,
        0,
        "no combined read is possible without a generation lease"
    );
    assert_eq!(
        after.admission_reads - before.admission_reads,
        0,
        "an unavailable generation never reads admission facts"
    );
    fixture.database.close().await.expect("database closes");
}

#[tokio::test]
async fn a_non_inference_credential_request_uses_one_credential_only_read() {
    let fixture = fixture("managed").await;
    let before = fixture.database.read_counts();
    let response = fixture
        .app
        .clone()
        .oneshot(
            Request::builder()
                .method("GET")
                .uri("/v1/models")
                .header(
                    header::AUTHORIZATION,
                    format!("Bearer {}", fixture.member_token),
                )
                .body(Body::empty())
                .expect("model-list request builds"),
        )
        .await
        .expect("model-list request completes");
    let after = fixture.database.read_counts();

    assert_ne!(response.status(), StatusCode::UNAUTHORIZED);
    assert_eq!(after.credential_reads - before.credential_reads, 1);
    assert_eq!(
        after.credential_admission_reads - before.credential_admission_reads,
        0
    );
    assert_eq!(after.admission_reads - before.admission_reads, 0);
    fixture.database.close().await.expect("database closes");
}

#[tokio::test]
async fn authentication_and_scope_refusals_precede_a_certified_global_refusal() {
    let fixture = fixture_with_rates("managed", Some(4), Some(1)).await;
    let _first = fixture
        .app
        .clone()
        .oneshot(inference_request(&fixture.member_token))
        .await
        .expect("the first request reaches the normal admission path");

    let before = fixture.database.read_counts();
    let limited = fixture
        .app
        .clone()
        .oneshot(inference_request(&fixture.member_token))
        .await
        .expect("the global refusal completes");
    let after = fixture.database.read_counts();
    assert_eq!(limited.status(), StatusCode::TOO_MANY_REQUESTS);
    assert_eq!(
        limited
            .headers()
            .get("x-eggpool-admission-scope")
            .and_then(|value| value.to_str().ok()),
        Some("global")
    );
    let retry_after = limited
        .headers()
        .get(header::RETRY_AFTER)
        .and_then(|value| value.to_str().ok())
        .and_then(|value| value.parse::<u64>().ok())
        .expect("the certified refusal has a numeric retry value");
    assert!((1..=60).contains(&retry_after));
    assert_eq!(
        after.credential_admission_reads - before.credential_admission_reads,
        1,
        "credential verification still precedes certification"
    );
    assert_eq!(
        after.admission_reads - before.admission_reads,
        0,
        "a certified refusal skips the admission-fact read"
    );

    fixture
        .database
        .call(|connection| {
            connection.execute(
                "UPDATE user_credentials SET scopes = 'discovery' WHERE user_id = ?1",
                [MEMBER_ID],
            )?;
            Ok(())
        })
        .await
        .expect("the credential loses its inference scope");
    let scope_denied = fixture
        .app
        .clone()
        .oneshot(inference_request(&fixture.member_token))
        .await
        .expect("scope refusal completes before fairness");
    assert_eq!(scope_denied.status(), StatusCode::FORBIDDEN);
    assert_eq!(
        json_body(scope_denied).await,
        json!({ "detail": { "code": "required_scope_missing" } })
    );

    identity::revoke_user_api_tokens(&fixture.database, ADMIN_ID, MEMBER_ID)
        .await
        .expect("the member credential is revoked");
    let invalid = fixture
        .app
        .clone()
        .oneshot(inference_request(&fixture.member_token))
        .await
        .expect("invalid credential refusal completes before fairness");
    assert_eq!(invalid.status(), StatusCode::UNAUTHORIZED);
    assert_eq!(
        json_body(invalid).await,
        json!({ "detail": "Invalid or missing personal API credential" })
    );

    let missing = fixture
        .app
        .clone()
        .oneshot(inference_request_without_credential())
        .await
        .expect("missing credential refusal completes before fairness");
    assert_eq!(missing.status(), StatusCode::UNAUTHORIZED);
    assert_eq!(
        json_body(missing).await,
        json!({ "detail": "Invalid or missing personal API credential" })
    );
    fixture.database.close().await.expect("database closes");
}

#[tokio::test]
async fn a_certified_global_refusal_takes_precedence_when_the_admission_fact_store_fails() {
    let fixture = fixture_with_rates("managed", Some(4), Some(1)).await;
    let _first = fixture
        .app
        .clone()
        .oneshot(inference_request(&fixture.member_token))
        .await
        .expect("the first request reaches the normal admission path");

    // Break a table read only by the admission-fact statements. Credential
    // verification still succeeds, while a non-certified admission would fail
    // on the routing-policy revision statement.
    fixture
        .database
        .call(|connection| {
            connection.execute("DROP TABLE routing_policy_state", [])?;
            Ok(())
        })
        .await
        .expect("the routing-policy revision table is dropped");
    let broken = fixture
        .database
        .call(|connection| {
            connection.query_row(
                "SELECT revision FROM routing_policy_state WHERE singleton = 1",
                [],
                |row| row.get::<_, i64>(0),
            )
        })
        .await;
    assert!(
        broken.is_err(),
        "the admission-fact statement must fail on the broken store"
    );

    let before = fixture.database.read_counts();
    let refused = fixture
        .app
        .clone()
        .oneshot(inference_request(&fixture.member_token))
        .await
        .expect("the certified refusal completes despite the broken store");
    let after = fixture.database.read_counts();
    assert_eq!(
        refused.status(),
        StatusCode::TOO_MANY_REQUESTS,
        "the certified global refusal wins over the admission-fact store failure"
    );
    assert_eq!(
        refused
            .headers()
            .get("x-eggpool-admission-scope")
            .and_then(|value| value.to_str().ok()),
        Some("global")
    );
    let retry_after = refused
        .headers()
        .get(header::RETRY_AFTER)
        .and_then(|value| value.to_str().ok())
        .and_then(|value| value.parse::<u64>().ok())
        .expect("the certified refusal has a numeric retry value");
    assert!((1..=60).contains(&retry_after));
    assert_eq!(
        after.credential_admission_reads - before.credential_admission_reads,
        1,
        "credential verification still occurs in the combined acquisition"
    );
    assert_eq!(
        after.admission_reads - before.admission_reads,
        0,
        "no separate admission read occurs"
    );
    fixture.database.close().await.expect("database closes");
}

#[tokio::test]
async fn a_revoked_credential_is_refused_before_the_admission_read() {
    let fixture = fixture("managed").await;
    identity::revoke_user_api_tokens(&fixture.database, ADMIN_ID, MEMBER_ID)
        .await
        .expect("the member credentials are revoked");

    let before = fixture.database.read_counts();
    let refused = fixture
        .app
        .clone()
        .oneshot(inference_request(&fixture.member_token))
        .await
        .expect("the refusal completes");
    let after = fixture.database.read_counts();

    assert_eq!(refused.status(), StatusCode::UNAUTHORIZED);
    assert_eq!(
        after.credential_admission_reads - before.credential_admission_reads,
        1,
        "the combined acquisition authenticates before deciding whether to read facts"
    );
    assert_eq!(
        after.admission_reads - before.admission_reads,
        0,
        "a refused credential executes no separate admission acquisition"
    );
    fixture.database.close().await.expect("database closes");
}

#[tokio::test]
async fn a_policy_revision_committed_between_two_requests_is_observed_by_the_second() {
    let fixture = fixture("managed").await;
    let _first = fixture
        .app
        .clone()
        .oneshot(inference_request(&fixture.member_token))
        .await
        .expect("the first request completes");

    fixture
        .policy
        .set_instance_denial(MODEL_ID, ADMIN_ID, true)
        .await
        .expect("the instance denial is written");

    let refused = fixture
        .app
        .clone()
        .oneshot(inference_request(&fixture.member_token))
        .await
        .expect("the second request completes");
    assert_eq!(
        refused.status(),
        StatusCode::FORBIDDEN,
        "the second request observes the revision the operator committed"
    );
    fixture.database.close().await.expect("database closes");
}

#[tokio::test]
async fn a_legacy_instance_verifies_no_personal_credential() {
    let fixture = fixture("legacy_unmigrated").await;
    let answered = fixture
        .app
        .clone()
        .oneshot(inference_request(&fixture.member_token))
        .await
        .expect("the legacy request completes");
    assert_ne!(
        answered.status(),
        StatusCode::UNAUTHORIZED,
        "the legacy shared key still answers without a personal credential"
    );
    assert_eq!(
        credential_last_used_at(&fixture.database).await,
        None,
        "the legacy path verifies no credential, so it writes no last-used stamp"
    );
    fixture.database.close().await.expect("database closes");
}

#[tokio::test]
async fn a_managed_instance_verifies_the_personal_credential() {
    let fixture = fixture("managed").await;
    let _answered = fixture
        .app
        .clone()
        .oneshot(inference_request(&fixture.member_token))
        .await
        .expect("the managed request completes");
    assert!(
        credential_last_used_at(&fixture.database).await.is_some(),
        "the managed path verifies the credential and stamps it"
    );
    fixture.database.close().await.expect("database closes");
}
// The per-denial outcome matrix.
//
// Each refusal path is driven through the router and asserted against the
// status and body the owning handler already returns. The fused admission
// read changed no refusal path, so these assertions are the outcome
// equivalence evidence: a path that changed its status or its body fails
// here, and a path that stopped being reachable fails here too.

/// Read a refusal body as JSON so the assertion states the exact shape the
/// client receives.
async fn json_body(response: axum::response::Response) -> serde_json::Value {
    let bytes = axum::body::to_bytes(response.into_body(), 64 * 1024)
        .await
        .expect("the refusal body reads");
    serde_json::from_slice(&bytes).expect("the refusal body is JSON")
}

#[tokio::test]
async fn a_revoked_credential_keeps_its_own_status_and_body() {
    let fixture = fixture("managed").await;
    identity::revoke_user_api_tokens(&fixture.database, ADMIN_ID, MEMBER_ID)
        .await
        .expect("the member credentials are revoked");

    let refused = fixture
        .app
        .clone()
        .oneshot(inference_request(&fixture.member_token))
        .await
        .expect("the refusal completes");

    assert_eq!(
        refused.status(),
        StatusCode::UNAUTHORIZED,
        "the revoked credential keeps the credential refusal status"
    );
    assert_eq!(
        json_body(refused).await,
        json!({ "detail": "Invalid or missing personal API credential" }),
        "the revoked credential keeps the middleware's own body"
    );
    fixture.database.close().await.expect("database closes");
}

#[tokio::test]
async fn a_credential_without_the_inference_scope_keeps_its_own_status_and_body() {
    let fixture = fixture("managed").await;
    fixture
        .database
        .call(|connection| {
            connection.execute(
                "UPDATE user_credentials SET scopes = 'discovery' WHERE user_id = ?1",
                [MEMBER_ID],
            )?;
            Ok(())
        })
        .await
        .expect("the credential loses the inference scope");

    let refused = fixture
        .app
        .clone()
        .oneshot(inference_request(&fixture.member_token))
        .await
        .expect("the refusal completes");

    assert_eq!(
        refused.status(),
        StatusCode::FORBIDDEN,
        "a credential without the inference scope keeps the scope refusal status"
    );
    assert_eq!(
        json_body(refused).await,
        json!({ "detail": { "code": "required_scope_missing" } }),
        "the scope refusal keeps the middleware's own body"
    );
    fixture.database.close().await.expect("database closes");
}

#[tokio::test]
async fn an_auth_epoch_change_before_publication_keeps_its_own_status_and_body() {
    let fixture = fixture("managed").await;
    // A test-local trigger advances the member's auth epoch when the
    // credential verification stamps its last-used mark. The principal then
    // carries the epoch the verification read, and the publication's own
    // check finds a newer epoch. The mismatch is produced by the shipped
    // code; no production path is widened to make it reachable.
    fixture
        .database
        .call(|connection| {
            connection.execute_batch(
                "CREATE TRIGGER advance_member_auth_epoch
                 AFTER UPDATE OF last_used_at ON user_credentials
                 BEGIN
                   UPDATE users SET auth_epoch = auth_epoch + 1 WHERE id = NEW.user_id;
                 END;",
            )?;
            Ok(())
        })
        .await
        .expect("the epoch trigger is installed");

    let refused = fixture
        .app
        .clone()
        .oneshot(inference_request(&fixture.member_token))
        .await
        .expect("the refusal completes");

    assert_eq!(
        refused.status(),
        StatusCode::UNAUTHORIZED,
        "a stale auth epoch keeps the publication's own refusal status"
    );
    assert_eq!(
        json_body(refused).await,
        json!({
            "error": {
                "message": "Authentication changed",
                "type": "upstream_error"
            }
        }),
        "the epoch mismatch keeps the endpoint's own body"
    );
    fixture.database.close().await.expect("database closes");
}

#[tokio::test]
async fn an_exceeded_user_budget_keeps_its_own_status_and_body() {
    let fixture = fixture("managed").await;
    let budgets = eggpool::user_budget::UserBudgetService::new(fixture.database.clone());
    budgets
        .set_rule(
            ADMIN_ID,
            MEMBER_ID,
            None,
            eggpool::user_budget::BudgetWindow::Day,
            eggpool::user_budget::BudgetLimits {
                requests: Some(1),
                ..Default::default()
            },
        )
        .await
        .expect("the administrator sets the request ceiling");
    // One request is already accounted for today, so the request that
    // follows is the one that exceeds the ceiling.
    fixture
        .database
        .call(|connection| {
            connection.execute(
                "INSERT INTO user_budget_usage(user_id, model_id, window, window_start, request_count)
                 VALUES (?1, ?2, 'day', date('now'), 1)",
                (MEMBER_ID, MODEL_ID),
            )?;
            Ok(())
        })
        .await
        .expect("the day's usage is seeded");

    let refused = fixture
        .app
        .clone()
        .oneshot(inference_request(&fixture.member_token))
        .await
        .expect("the refusal completes");

    assert_eq!(
        refused.status(),
        StatusCode::TOO_MANY_REQUESTS,
        "the exceeded budget keeps the budget refusal status"
    );
    assert_eq!(
        json_body(refused).await,
        json!({
            "error": {
                "message": "User budget limit reached",
                "type": "upstream_error",
                "code": "budget_exceeded"
            }
        }),
        "the budget refusal keeps the endpoint's own body"
    );
    fixture.database.close().await.expect("database closes");
}

#[tokio::test]
async fn a_member_without_a_policy_profile_keeps_its_own_status_and_body() {
    let fixture = fixture("managed").await;
    // The member keeps no profile assignment, so the member default denies
    // the model the administrator would otherwise have allowed.
    fixture
        .database
        .call(|connection| {
            connection.execute(
                "DELETE FROM user_profile_assignments WHERE user_id = ?1",
                [MEMBER_ID],
            )?;
            Ok(())
        })
        .await
        .expect("the profile assignment is removed");

    let refused = fixture
        .app
        .clone()
        .oneshot(inference_request(&fixture.member_token))
        .await
        .expect("the refusal completes");

    assert_eq!(
        refused.status(),
        StatusCode::FORBIDDEN,
        "a member without a profile keeps the model refusal status"
    );
    assert_eq!(
        json_body(refused).await,
        json!({
            "error": {
                "message": "Model is not authorized",
                "type": "upstream_error"
            }
        }),
        "the model refusal keeps the endpoint's own body"
    );
    fixture.database.close().await.expect("database closes");
}
