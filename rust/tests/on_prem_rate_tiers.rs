//! Integration evidence for profile-specific admission rate tiers.

use std::{
    collections::{BTreeMap, BTreeSet},
    future::Future,
    pin::Pin,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    task::{Context, Poll},
};

use axum::{Router, body::Body};
use bytes::Bytes;
use eggpool::{
    Config,
    accounts::{AccountRegistry, CredentialStore},
    catalog::{ModelCatalogCache, ModelInput, ProtocolResolutionStatus},
    config::{AccountConfig, ProviderAuthConfig, ProviderConfig},
    coordinator::{
        AttemptBuilder, DurableFinalizer, FinalizationData, FinalizationSupervisor,
        FiniteCoordinator, InferenceState, PublicationInput, PublicationOutcome,
        PublicationService, RetryPolicy, StreamingCoordinator, WireResolver, WireResolverConfig,
    },
    db::{Account, Database, DatabaseConfig, MigrationRunner},
    health::HealthManager,
    identity::{self, AuthenticatedPrincipal, PrincipalKind},
    model_policy::{ModelPolicyService, ProfileRateTier},
    model_router::{ModelRouterAffinity, ModelRouterRegistry},
    providers::ProviderClientPool,
    quota::{AccountQuota, QuotaEstimator},
    routing::{EligibilityPolicy, RoutingRequestFacts, RoutingRouter},
    server::{AppState, build_router},
    wire::{ConfiguredWireProfile, WireCodecId, WireProfileDefinition, WireRuntime, WireSurface},
};
use http::{Request, StatusCode, header};
use http_body_util::BodyExt;
use serde_json::json;
use tokio_stream::Stream;
use tower::ServiceExt;

const ADMIN_ID: &str = "tier-admin";
const MEMBER_ID: &str = "tier-member";
const PROFILE_ID: &str = "rate-tier";
const ACCOUNT_NAME: &str = "tier-account";
const PROVIDER_ID: &str = "tier-provider";
const MODEL_ID: &str = "tier-model";

struct Fixture {
    database: Database,
    app: Router,
    router: RoutingRouter,
    publication: PublicationService,
    member_token: String,
}

async fn fixture(rate_tier: ProfileRateTier) -> Fixture {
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
                 VALUES (?1, ?1, ?1, 'admin', 'test-hash')",
                [ADMIN_ID],
            )?;
            connection.execute(
                "INSERT INTO users(id, username, normalized_username, role, password_hash) \
                 VALUES (?1, ?1, ?1, 'member', 'test-hash')",
                [MEMBER_ID],
            )?;
            connection.execute(
                "UPDATE user_access_state SET state = 'admin_initialized', updated_at = CURRENT_TIMESTAMP \
                 WHERE singleton = 1",
                [],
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
    policy
        .create_profile(PROFILE_ID, "Rate tier", "allow", rate_tier, ADMIN_ID)
        .await
        .expect("profile is created");
    policy
        .assign_profile(MEMBER_ID, PROFILE_ID, ADMIN_ID)
        .await
        .expect("profile is assigned");
    let member_token = identity::issue_api_token(&database, MEMBER_ID, "rate-tier-test")
        .await
        .expect("member token is issued")
        .token;

    let mut config = Config::default();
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
        Some(policy),
    );
    let app = build_router(AppState::from_inference(
        config,
        database.clone(),
        clients,
        Arc::new(inference),
    ));

    Fixture {
        database,
        app,
        router,
        publication,
        member_token,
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

fn inference_request(token: &str, body: Body) -> Request<Body> {
    Request::builder()
        .method("POST")
        .uri("/v1/chat/completions")
        .header(header::AUTHORIZATION, format!("Bearer {token}"))
        .header(header::CONTENT_TYPE, "application/json")
        .body(body)
        .expect("inference request builds")
}

fn chat_body(max_tokens: u32) -> Body {
    Body::from(Bytes::from(
        json!({
            "model": MODEL_ID,
            "messages": [{"role": "user", "content": "a request with enough input bytes to exceed a one-token second bucket"}],
            "max_tokens": max_tokens
        })
        .to_string(),
    ))
}

async fn request_attempt_counts(database: &Database) -> (i64, i64) {
    database
        .call(|connection| {
            Ok((
                connection.query_row("SELECT count(*) FROM requests", [], |row| {
                    row.get::<_, i64>(0)
                })?,
                connection.query_row("SELECT count(*) FROM request_attempts", [], |row| {
                    row.get::<_, i64>(0)
                })?,
            ))
        })
        .await
        .expect("request and attempt counts are readable")
}

fn attribution() -> eggpool::identity::RequestAttribution {
    AuthenticatedPrincipal {
        user_id: Some(MEMBER_ID.to_owned()),
        credential_id: None,
        role: Some("member".to_owned()),
        scopes: vec!["inference".to_owned()],
        auth_epoch: Some(1),
        kind: PrincipalKind::AgentToken,
    }
    .request_attribution()
}

async fn claim(router: &RoutingRouter) -> eggpool::routing::SelectionClaim {
    let mut facts = RoutingRequestFacts::new(MODEL_ID);
    facts.requested_protocol = Some("openai".to_owned());
    facts.client_protocol = Some("openai".to_owned());
    facts.projected_tokens = 1;
    router
        .select_and_claim(&facts, &BTreeSet::new())
        .await
        .expect("routing selection succeeds")
        .expect("fixture account is eligible")
}

#[tokio::test]
async fn profile_requests_per_minute_burst_is_refused_before_claim_or_publication() {
    let fixture = fixture(ProfileRateTier {
        max_requests_per_minute: Some(1),
        ..ProfileRateTier::default()
    })
    .await;

    let first = fixture
        .app
        .clone()
        .oneshot(inference_request(
            &fixture.member_token,
            Body::from(Bytes::from_static(b"{")),
        ))
        .await
        .expect("first request completes");
    assert_eq!(first.status(), StatusCode::BAD_REQUEST);

    let refused = fixture
        .app
        .clone()
        .oneshot(inference_request(&fixture.member_token, chat_body(8)))
        .await
        .expect("profile rate refusal completes");
    assert_eq!(refused.status(), StatusCode::TOO_MANY_REQUESTS);
    assert_eq!(
        refused.headers().get("x-eggpool-admission-scope"),
        Some(&http::HeaderValue::from_static("principal"))
    );
    assert!(refused.headers().contains_key(header::RETRY_AFTER));
    let body = refused
        .into_body()
        .collect()
        .await
        .expect("refusal body collects")
        .to_bytes();
    let text = String::from_utf8(body.to_vec()).expect("refusal body is UTF-8");
    assert!(text.contains("short_window_rate_limited"));
    assert!(!text.contains(MEMBER_ID));
    assert_eq!(request_attempt_counts(&fixture.database).await, (0, 0));
    assert_eq!(fixture.router.active_request_count(ACCOUNT_NAME), 0);
    fixture.database.close().await.expect("database closes");
}

#[tokio::test]
async fn profile_requested_tokens_per_second_refusal_rolls_back_and_releases_claim() {
    let fixture = fixture(ProfileRateTier {
        max_tokens_per_second: Some(1),
        ..ProfileRateTier::default()
    })
    .await;

    let refused = fixture
        .app
        .clone()
        .oneshot(inference_request(&fixture.member_token, chat_body(8)))
        .await
        .expect("profile token-rate refusal completes");
    assert_eq!(refused.status(), StatusCode::TOO_MANY_REQUESTS);
    let body = refused
        .into_body()
        .collect()
        .await
        .expect("refusal body collects")
        .to_bytes();
    let text = String::from_utf8(body.to_vec()).expect("refusal body is UTF-8");
    assert!(!text.contains(MEMBER_ID));
    assert_eq!(request_attempt_counts(&fixture.database).await, (0, 0));
    assert_eq!(
        fixture.router.active_request_count(ACCOUNT_NAME),
        0,
        "publication refusal releases the routing claim"
    );
    fixture.database.close().await.expect("database closes");
}

#[tokio::test]
async fn profile_concurrency_ceiling_two_admits_two_and_rejects_the_third() {
    let rate_tier = ProfileRateTier {
        max_concurrent: Some(2),
        ..ProfileRateTier::default()
    };
    let fixture = fixture(rate_tier).await;
    let claims = [
        claim(&fixture.router).await,
        claim(&fixture.router).await,
        claim(&fixture.router).await,
    ];
    assert_eq!(fixture.router.active_request_count(ACCOUNT_NAME), 3);
    let inputs = [
        "profile-concurrent-a",
        "profile-concurrent-b",
        "profile-concurrent-c",
    ]
    .map(|request_id| {
        let mut input = PublicationInput::new(request_id, "openai", "openai", false, 1);
        input.plan_rate_tier = rate_tier;
        input
    });
    let [first, second, third] = claims;
    let [first_input, second_input, third_input] = inputs;
    let (first, second, third) = tokio::join!(
        fixture
            .publication
            .publish_attributed(first, first_input, Some(attribution())),
        fixture
            .publication
            .publish_attributed(second, second_input, Some(attribution())),
        fixture
            .publication
            .publish_attributed(third, third_input, Some(attribution())),
    );

    let mut published = Vec::new();
    let mut denied = 0;
    for result in [first, second, third] {
        match result {
            Ok(PublicationOutcome::Published(attempt)) => published.push(attempt),
            Err(eggpool::coordinator::PublicationError::BudgetExceeded) => denied += 1,
            other => panic!("unexpected concurrency result: {other:?}"),
        }
    }
    assert_eq!(published.len(), 2);
    assert_eq!(denied, 1);
    assert_eq!(request_attempt_counts(&fixture.database).await, (2, 2));
    assert_eq!(
        fixture.router.active_request_count(ACCOUNT_NAME),
        2,
        "the refused third admission releases its claim"
    );

    let finalizer = DurableFinalizer::new(fixture.database.clone());
    for attempt in published {
        finalizer
            .finalize_request(
                &attempt.identity,
                FinalizationData::default(),
                Some(attempt.claim),
            )
            .await
            .expect("successful reservation settles");
    }
    assert_eq!(fixture.router.active_request_count(ACCOUNT_NAME), 0);
    fixture.database.close().await.expect("database closes");
}

struct RestorePolicyProfilesOnPoll {
    database: Database,
    body: Option<Bytes>,
    restore: Option<tokio::sync::oneshot::Receiver<Result<(), String>>>,
    started: bool,
    restore_complete: bool,
    polled: Arc<AtomicBool>,
}

impl RestorePolicyProfilesOnPoll {
    fn new(database: Database, body: Bytes, polled: Arc<AtomicBool>) -> Self {
        Self {
            database,
            body: Some(body),
            restore: None,
            started: false,
            restore_complete: false,
            polled,
        }
    }
}

impl Stream for RestorePolicyProfilesOnPoll {
    type Item = Result<Bytes, std::io::Error>;

    fn poll_next(self: Pin<&mut Self>, context: &mut Context<'_>) -> Poll<Option<Self::Item>> {
        let this = self.get_mut();
        if !this.started {
            this.started = true;
            this.polled.store(true, Ordering::SeqCst);
            let database = this.database.clone();
            let (sender, receiver) = tokio::sync::oneshot::channel();
            this.restore = Some(receiver);
            tokio::spawn(async move {
                let result = database
                    .call(|connection| {
                        connection.execute_batch(
                            "ALTER TABLE policy_profiles_unavailable RENAME TO policy_profiles",
                        )?;
                        Ok(())
                    })
                    .await
                    .map(|_| ())
                    .map_err(|error| error.to_string());
                let _ = sender.send(result);
            });
        }
        if !this.restore_complete {
            let restore = this.restore.as_mut().expect("restore task was started");
            match Pin::new(restore).poll(context) {
                Poll::Pending => return Poll::Pending,
                Poll::Ready(Ok(Ok(()))) => {
                    this.restore_complete = true;
                    this.restore = None;
                }
                Poll::Ready(Ok(Err(_))) | Poll::Ready(Err(_)) => {
                    this.restore_complete = true;
                    this.restore = None;
                    return Poll::Ready(Some(Err(std::io::Error::other(
                        "fixture policy table restore failed",
                    ))));
                }
            }
        }
        match this.body.take() {
            Some(body) => Poll::Ready(Some(Ok(body))),
            None => Poll::Ready(None),
        }
    }
}

#[tokio::test]
async fn failed_policy_snapshot_is_terminal_and_cannot_skip_profile_rate_buckets() {
    let fixture = fixture(ProfileRateTier {
        max_requests_per_minute: Some(1),
        max_tokens_per_second: Some(1),
        ..ProfileRateTier::default()
    })
    .await;
    fixture
        .database
        .call(|connection| {
            connection.execute_batch(
                "ALTER TABLE policy_profiles RENAME TO policy_profiles_unavailable",
            )?;
            Ok(())
        })
        .await
        .expect("fixture injects a deterministic policy-store failure");

    let polled = Arc::new(AtomicBool::new(false));
    let request_body = Bytes::from(
        json!({
            "model": MODEL_ID,
            "messages": [{"role": "user", "content": "enough bytes to exceed the configured one token per second tier"}],
            "max_tokens": 8
        })
        .to_string(),
    );
    // The request declares its body length, the way an HTTP/1.1 client does.
    // Without a declaration the transport treats the request as bodyless and
    // drains the stream before admission, which is a different path and would
    // restore the renamed table before the policy snapshot is taken.
    let declared_length = request_body.len();
    let body = Body::from_stream(RestorePolicyProfilesOnPoll::new(
        fixture.database.clone(),
        request_body,
        Arc::clone(&polled),
    ));
    let mut request = inference_request(&fixture.member_token, body);
    request.headers_mut().insert(
        header::CONTENT_LENGTH,
        http::HeaderValue::from_str(&declared_length.to_string()).expect("content length"),
    );
    let response = fixture
        .app
        .clone()
        .oneshot(request)
        .await
        .expect("policy-store refusal completes");
    assert_eq!(response.status(), StatusCode::INTERNAL_SERVER_ERROR);
    assert!(
        !polled.load(Ordering::SeqCst),
        "middleware must reject before polling the body or allowing an endpoint retry"
    );
    let body = response
        .into_body()
        .collect()
        .await
        .expect("refusal body collects")
        .to_bytes();
    let text = String::from_utf8(body.to_vec()).expect("refusal body is UTF-8");
    for forbidden in [MEMBER_ID, "policy_profiles", "no such table", "UNUSED"] {
        assert!(
            !text.contains(forbidden),
            "secret-free body leaked {forbidden}"
        );
    }

    fixture
        .database
        .call(|connection| {
            connection.execute_batch(
                "ALTER TABLE policy_profiles_unavailable RENAME TO policy_profiles",
            )?;
            Ok(())
        })
        .await
        .expect("fixture restores the policy table");
    assert_eq!(request_attempt_counts(&fixture.database).await, (0, 0));
    assert_eq!(fixture.router.active_request_count(ACCOUNT_NAME), 0);
    fixture.database.close().await.expect("database closes");
}
