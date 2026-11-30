//! Routing-policy enforcement on every inference surface (M004).
//!
//! M001 tested the snapshot and the eligibility gate separately, so the paths
//! that build routing facts outside those two edited sites were never
//! exercised: the compact endpoint never captured a snapshot, and the selector
//! dispatch never carried one. These tests drive the real endpoint entry
//! points against a deterministic local upstream and assert three things per
//! surface: a disabled pair is refused before submission, an enabled pair
//! still routes, and an unreadable store fails closed with the typed 503.
//!
//! Every test uses deterministic local HTTP providers; no paid traffic.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

use bytes::Bytes;
use eggpool::config::{ProviderConfig, ProviderWireSurfaceConfig};
use eggpool::coordinator::{
    AttemptBuilder, DownstreamResult, DurableFinalizer, EndpointError, EndpointExecution,
    FinalizationSupervisor, FiniteCoordinator, InferenceState, PublicationService, RetryPolicy,
    SelectionSource, SelectorFallback, SemanticSelector, StreamingCoordinator, WireResolver,
    WireResolverConfig, execute_compact_finite, execute_endpoint, new_proxy_request_id,
};
use eggpool::health::HealthManager;
use eggpool::wire::ir::ClientSurface;
use eggpool::{
    Config,
    accounts::{AccountRegistry, CredentialStore},
    catalog::{ModelCatalogCache, ModelInput, ProtocolResolutionStatus},
    config::{AccountConfig, ModelRouteConfig, ModelRouterConfig, ProviderAuthConfig},
    db::{Account, Database, DatabaseConfig, MigrationRunner},
    model_router::ModelRouterAffinity,
    providers::ProviderClientPool,
    quota::{AccountQuota, QuotaEstimator},
    request::{AdmissionOptions, admit_request},
    routing::{EligibilityPolicy, RoutingRouter},
    routing_policy::RoutingPolicyService,
    wire::{ConfiguredWireProfile, WireCodecId, WireProfileDefinition, WireRuntime, WireSurface},
};
use http::HeaderMap;
use serde_json::json;
use tokio::io::{AsyncReadExt, AsyncWriteExt};

const MODEL: &str = "fixture-model";
const PROVIDER: &str = "provider-a";
const ACCOUNT: &str = "account-a";

// ---------------------------------------------------------------------------
// Deterministic local upstream
// ---------------------------------------------------------------------------

struct Upstream {
    port: u16,
    requests: Arc<AtomicUsize>,
    shutdown: Option<tokio::sync::oneshot::Sender<()>>,
}

impl Upstream {
    fn start(body: Vec<u8>) -> Self {
        let listener = std::net::TcpListener::bind(("127.0.0.1", 0)).expect("fixture listener");
        listener.set_nonblocking(true).expect("fixture nonblocking");
        let port = listener.local_addr().expect("fixture address").port();
        let listener = tokio::net::TcpListener::from_std(listener).expect("tokio fixture listener");
        let requests = Arc::new(AtomicUsize::new(0));
        let counted = Arc::clone(&requests);
        let (shutdown, mut stop) = tokio::sync::oneshot::channel();
        tokio::spawn(async move {
            loop {
                let accepted = tokio::select! {
                    biased;
                    _ = &mut stop => break,
                    accepted = listener.accept() => accepted,
                };
                let Ok((mut socket, _)) = accepted else {
                    continue;
                };
                counted.fetch_add(1, Ordering::SeqCst);
                let mut scratch = [0_u8; 4096];
                let _ = socket.read(&mut scratch).await;
                let head = format!(
                    "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                    body.len()
                );
                let _ = socket.write_all(head.as_bytes()).await;
                let _ = socket.write_all(&body).await;
                let _ = socket.flush().await;
            }
        });
        Self {
            port,
            requests,
            shutdown: Some(shutdown),
        }
    }

    fn base_url(&self) -> String {
        format!("http://127.0.0.1:{}", self.port)
    }

    fn count(&self) -> usize {
        self.requests.load(Ordering::SeqCst)
    }
}

impl Drop for Upstream {
    fn drop(&mut self) {
        if let Some(shutdown) = self.shutdown.take() {
            let _ = shutdown.send(());
        }
    }
}

// ---------------------------------------------------------------------------
// Inference fixture
// ---------------------------------------------------------------------------

fn profile(surface: WireSurface) -> ConfiguredWireProfile {
    let codec = match surface {
        WireSurface::OpenaiChatCompletions => WireCodecId::OpenaiChat,
        WireSurface::OpenaiResponses => WireCodecId::OpenaiResponses,
        WireSurface::AnthropicMessages => WireCodecId::AnthropicMessages,
        WireSurface::GeminiInteractions => WireCodecId::GeminiInteractions,
        WireSurface::GeminiGenerateContent => WireCodecId::GeminiGenerateContent,
    };
    let stream_codec = match codec {
        WireCodecId::OpenaiChat => WireCodecId::OpenaiChatSse,
        WireCodecId::OpenaiResponses => WireCodecId::OpenaiResponsesSse,
        WireCodecId::AnthropicMessages => WireCodecId::AnthropicMessagesSse,
        WireCodecId::GeminiInteractions => WireCodecId::GeminiInteractionsSse,
        WireCodecId::GeminiGenerateContent => WireCodecId::GeminiGenerateContentSse,
        other => other,
    };
    ConfiguredWireProfile {
        definition: WireProfileDefinition {
            surface,
            request_codec: codec,
            response_codec: codec,
            stream_codec,
        },
        path_template: match surface {
            WireSurface::OpenaiChatCompletions => "/chat/completions".into(),
            _ => "/responses".into(),
        },
        stream_path_template: None,
        priority: 0,
    }
}

struct Fixture {
    database: Database,
    state: InferenceState,
}

/// Build one installation from the given providers.
///
/// Every provider owns one account plus an OpenAI Chat and an OpenAI Responses
/// wire surface; the Responses surface advertises remote compaction v1.
async fn build_fixture(base_url: &str) -> Fixture {
    let database = Database::open(DatabaseConfig::default())
        .await
        .expect("database opens");
    MigrationRunner::new(&database)
        .run()
        .await
        .expect("migrations apply");
    let model = MODEL.to_owned();
    let provider = PROVIDER.to_owned();
    let account = ACCOUNT.to_owned();
    database
        .call(move |connection| {
            connection.execute(
                "INSERT INTO accounts (id, name, api_key_env, enabled, provider_id)
                 VALUES (1, ?1, 'UNUSED', 1, ?2)",
                tokio_rusqlite::rusqlite::params![account, provider],
            )?;
            connection.execute(
                "INSERT INTO models (model_id, protocol, provider_id, resolution_status)
                 VALUES (?1, 'openai', ?2, 'resolved')",
                tokio_rusqlite::rusqlite::params![model, provider],
            )?;
            Ok(())
        })
        .await
        .expect("fixture rows insert");

    let mut config = Config::default();
    let mut provider_config = ProviderConfig {
        id: PROVIDER.to_owned(),
        base_url: base_url.to_owned(),
        protocols: vec!["openai".to_owned()],
        auth: ProviderAuthConfig {
            mode: "none".to_owned(),
            ..Default::default()
        },
        ..Default::default()
    };
    provider_config.accounts.push(AccountConfig {
        name: ACCOUNT.to_owned(),
        ..Default::default()
    });
    provider_config.wire_surfaces.insert(
        "openai_chat_completions".to_owned(),
        ProviderWireSurfaceConfig {
            path_template: "/chat/completions".to_owned(),
            ..Default::default()
        },
    );
    provider_config.wire_surfaces.insert(
        "openai_responses".to_owned(),
        ProviderWireSurfaceConfig {
            path_template: "/responses".to_owned(),
            supports_remote_compaction_v1: true,
            compact_path_template: Some("/responses/compact".to_owned()),
            ..Default::default()
        },
    );
    config
        .providers
        .insert(PROVIDER.to_owned(), provider_config);
    config.validate().expect("fixture config validates");

    let accounts = vec![Account {
        id: 1,
        name: ACCOUNT.to_owned(),
        api_key_env: "UNUSED".to_owned(),
        enabled: true,
        weight: 1.0,
        provider_id: PROVIDER.to_owned(),
    }];
    let registry = AccountRegistry::from_config(&config, &accounts, &CredentialStore::default())
        .expect("registry builds");
    let mut catalog = ModelCatalogCache::default();
    catalog.set_account_provider(ACCOUNT, PROVIDER);
    let mut input = ModelInput::new(MODEL.to_owned());
    input.protocol = Some("openai".to_owned());
    input.protocol_source = Some("fixture".to_owned());
    input.resolution_status = ProtocolResolutionStatus::Resolved;
    catalog
        .update_from_account(ACCOUNT, PROVIDER, &[input], true, true)
        .expect("catalog models");
    let estimator = QuotaEstimator::new([AccountQuota::new(ACCOUNT)]);
    let health = HealthManager::new();
    for identity in registry.all() {
        health.register_account(identity.account_id, &identity.account_name);
    }
    let router = RoutingRouter::new(
        registry,
        catalog,
        estimator,
        Some(health),
        EligibilityPolicy::default(),
    );
    let provider_profiles: BTreeMap<String, Vec<ConfiguredWireProfile>> = BTreeMap::from([(
        PROVIDER.to_owned(),
        vec![
            profile(WireSurface::OpenaiChatCompletions),
            profile(WireSurface::OpenaiResponses),
        ],
    )]);
    let clients = ProviderClientPool::from_config(&config).expect("client pool");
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
        provider_profiles.clone(),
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
        provider_profiles,
        providers,
        CredentialStore::default(),
        supervisor,
        retry_policy,
    );
    let model_registry = config
        .compile_model_router_registry()
        .expect("router registry");
    let known_providers: BTreeSet<String> = config.providers.keys().cloned().collect();
    let state = InferenceState::from_parts(
        finite,
        streaming,
        model_registry,
        Arc::new(ModelRouterAffinity::new()),
        known_providers,
        10 * 1024 * 1024,
        router,
    );
    Fixture { database, state }
}

fn chat_body(stream: bool) -> Bytes {
    serde_json::to_vec(&json!({
        "model": MODEL,
        "messages": [{"role": "user", "content": "hello"}],
        "stream": stream
    }))
    .expect("chat body serializes")
    .into()
}

fn compact_body() -> Bytes {
    serde_json::to_vec(&json!({
        "model": MODEL,
        "instructions": "Summarize the retained history.",
        "input": [
            {"type": "message", "role": "user", "content": [{"type": "input_text", "text": "first turn"}]},
            {"type": "message", "role": "assistant", "content": [{"type": "output_text", "text": "first answer"}]}
        ]
    }))
    .expect("compact body serializes")
    .into()
}

fn chat_completion_body() -> Vec<u8> {
    serde_json::to_vec(&json!({
        "id": "chat-1",
        "object": "chat.completion",
        "choices": [{"index": 0, "message": {"role": "assistant", "content": "hi"}, "finish_reason": "stop"}],
        "usage": {"prompt_tokens": 3, "completion_tokens": 1, "total_tokens": 4}
    }))
    .expect("chat completion serializes")
}

/// Attach a policy service over the fixture's own database.
fn attach(fixture: &mut Fixture, service: RoutingPolicyService) {
    let state = fixture.state.clone().with_routing_policy(service);
    fixture.state = state;
}

async fn disable_the_pair(fixture: &Fixture) {
    RoutingPolicyService::new(fixture.database.clone())
        .set_model_policy(PROVIDER, MODEL, false, "admin-1")
        .await
        .expect("the disable saves");
}

/// The endpoint result type carries execution guards, so its error case is
/// unwrapped by hand rather than through `expect_err`.
fn expect_endpoint_error(
    result: Result<EndpointExecution, EndpointError>,
    context: &str,
) -> EndpointError {
    match result {
        Ok(_) => panic!("{context}"),
        Err(error) => error,
    }
}

async fn complete(execution: eggpool::coordinator::FiniteExecution) {
    execution.mark_started();
    execution
        .complete(DownstreamResult::Delivered)
        .await
        .expect("the execution completes");
}

// ---------------------------------------------------------------------------
// Surface enforcement
// ---------------------------------------------------------------------------

#[tokio::test]
async fn chat_refuses_a_disabled_pair_before_submission() {
    let upstream = Upstream::start(chat_completion_body());
    let mut fixture = build_fixture(&upstream.base_url()).await;
    let service = RoutingPolicyService::new(fixture.database.clone());
    attach(&mut fixture, service);

    let execution = execute_endpoint(
        &fixture.state,
        ClientSurface::ChatCompletions,
        chat_body(false),
        HeaderMap::new(),
        None,
        new_proxy_request_id(),
    )
    .await
    .expect("an enabled pair routes");
    let EndpointExecution::Finite(execution, _) = execution else {
        panic!("the fixture made a finite request");
    };
    complete(*execution).await;
    assert_eq!(upstream.count(), 1);

    disable_the_pair(&fixture).await;
    let error = expect_endpoint_error(
        execute_endpoint(
            &fixture.state,
            ClientSurface::ChatCompletions,
            chat_body(false),
            HeaderMap::new(),
            None,
            new_proxy_request_id(),
        )
        .await,
        "a disabled pair is refused",
    );
    assert!(
        matches!(error, EndpointError::NoEligibleRoute),
        "the operator disable removes the only candidate: {error:?}"
    );
    assert_eq!(
        upstream.count(),
        1,
        "a disabled pair is refused before any upstream submission"
    );
}

#[tokio::test]
async fn streaming_refuses_a_disabled_pair_before_submission() {
    let upstream = Upstream::start(chat_completion_body());
    let mut fixture = build_fixture(&upstream.base_url()).await;
    let service = RoutingPolicyService::new(fixture.database.clone());
    attach(&mut fixture, service);
    disable_the_pair(&fixture).await;

    let error = expect_endpoint_error(
        execute_endpoint(
            &fixture.state,
            ClientSurface::ChatCompletions,
            chat_body(true),
            HeaderMap::new(),
            None,
            new_proxy_request_id(),
        )
        .await,
        "a disabled pair is refused on the streaming surface too",
    );
    assert!(matches!(error, EndpointError::NoEligibleRoute), "{error:?}");
    assert_eq!(upstream.count(), 0);
}

#[tokio::test]
async fn compact_refuses_a_disabled_pair_before_submission() {
    let upstream = Upstream::start(br#"{"id":"compact-1","output":[]}"#.to_vec());
    let mut fixture = build_fixture(&upstream.base_url()).await;
    let service = RoutingPolicyService::new(fixture.database.clone());
    attach(&mut fixture, service);

    let (execution, _virtual) = execute_compact_finite(
        &fixture.state,
        compact_body(),
        HeaderMap::new(),
        None,
        new_proxy_request_id(),
    )
    .await
    .expect("an enabled pair compacts");
    complete(execution).await;
    assert_eq!(upstream.count(), 1);

    disable_the_pair(&fixture).await;
    let error = execute_compact_finite(
        &fixture.state,
        compact_body(),
        HeaderMap::new(),
        None,
        new_proxy_request_id(),
    )
    .await
    .expect_err("compact honours the disable");
    assert!(
        matches!(error, EndpointError::NoEligibleRoute),
        "compact must not silently ignore a configured disable: {error:?}"
    );
    assert_eq!(
        upstream.count(),
        1,
        "the compact refusal happens before submission"
    );
}

#[tokio::test]
async fn an_unreadable_store_fails_every_surface_closed() {
    let upstream = Upstream::start(chat_completion_body());
    let mut fixture = build_fixture(&upstream.base_url()).await;
    // A database that never applied v69 cannot resolve a policy, so every
    // inference surface must refuse instead of routing with an empty policy.
    let unmigrated = Database::open(DatabaseConfig::default())
        .await
        .expect("an empty database opens");
    attach(&mut fixture, RoutingPolicyService::new(unmigrated.clone()));

    let chat = expect_endpoint_error(
        execute_endpoint(
            &fixture.state,
            ClientSurface::ChatCompletions,
            chat_body(false),
            HeaderMap::new(),
            None,
            new_proxy_request_id(),
        )
        .await,
        "chat fails closed",
    );
    assert!(
        matches!(chat, EndpointError::RoutingPolicyUnavailable),
        "{chat:?}"
    );
    let streaming = expect_endpoint_error(
        execute_endpoint(
            &fixture.state,
            ClientSurface::ChatCompletions,
            chat_body(true),
            HeaderMap::new(),
            None,
            new_proxy_request_id(),
        )
        .await,
        "streaming fails closed",
    );
    assert!(
        matches!(streaming, EndpointError::RoutingPolicyUnavailable),
        "{streaming:?}"
    );
    let compact = execute_compact_finite(
        &fixture.state,
        compact_body(),
        HeaderMap::new(),
        None,
        new_proxy_request_id(),
    )
    .await
    .expect_err("compact fails closed");
    assert!(
        matches!(compact, EndpointError::RoutingPolicyUnavailable),
        "{compact:?}"
    );
    assert_eq!(
        EndpointError::RoutingPolicyUnavailable.status().as_u16(),
        503
    );
    assert_eq!(
        upstream.count(),
        0,
        "no surface routes with an unreadable policy store"
    );
    unmigrated.close().await.expect("database closes");
    fixture.database.close().await.expect("database closes");
}

// ---------------------------------------------------------------------------
// Selector dispatch
// ---------------------------------------------------------------------------

fn selector_router() -> eggpool::model_router::CompiledModelRouter {
    let mut config = ModelRouterConfig {
        selector_model: format!("{MODEL}/{PROVIDER}"),
        default_model: MODEL.to_owned(),
        ..ModelRouterConfig::default()
    };
    config.routes.insert(
        "0".to_owned(),
        ModelRouteConfig {
            model: MODEL.to_owned(),
            description: "the only route".to_owned(),
        },
    );
    config.repair_attempts = 0;
    eggpool::model_router::compile_model_router("virtual", &config)
        .expect("selector router compiles")
}

async fn selector_canonical() -> eggpool::wire::ir::CanonicalRequest {
    let raw: Bytes = serde_json::to_vec(&json!({
        "model": "virtual",
        "messages": [{"role": "user", "content": "choose the route"}]
    }))
    .expect("virtual body serializes")
    .into();
    admit_request(
        &raw,
        AdmissionOptions {
            client_surface: ClientSurface::ChatCompletions,
            ..Default::default()
        },
    )
    .expect("the virtual body admits")
    .canonical
}

#[tokio::test]
async fn the_selector_refuses_a_disabled_pin_without_dispatching() {
    let upstream = Upstream::start(
        serde_json::to_vec(&json!({"choices": [{"message": {"content": "0"}}]}))
            .expect("selector response serializes"),
    );
    let fixture = build_fixture(&upstream.base_url()).await;
    let router = selector_router();
    let canonical = selector_canonical().await;

    // With no policy the selector dispatches and the decision comes from it.
    let open = SemanticSelector::new(
        fixture.state.finite_coordinator(),
        fixture.state.known_providers().clone(),
    );
    let selection = open
        .select(&router, &canonical, ClientSurface::ChatCompletions)
        .await;
    assert_eq!(selection.source, SelectionSource::Selector);
    assert_eq!(selection.concrete_model, MODEL);
    assert_eq!(upstream.count(), 1, "the open selector dispatches once");

    // The pin is (provider-a, fixture-model); disabling that pair refuses the
    // internal call and follows the bounded fallback with no further I/O.
    let service = RoutingPolicyService::new(fixture.database.clone());
    service
        .set_model_policy(PROVIDER, MODEL, false, "admin-1")
        .await
        .expect("the disable saves");
    let snapshot = service.snapshot().await.expect("snapshot loads");
    let refusing = SemanticSelector::new(
        fixture.state.finite_coordinator(),
        fixture.state.known_providers().clone(),
    )
    .with_routing_policy(snapshot);
    let selection = refusing
        .select(&router, &canonical, ClientSurface::ChatCompletions)
        .await;
    assert_eq!(selection.source, SelectionSource::Default);
    assert_eq!(selection.concrete_model, MODEL);
    assert_eq!(
        selection.fallback_reason,
        Some(SelectorFallback::Unavailable)
    );
    assert_eq!(
        upstream.count(),
        1,
        "a disabled pin is refused before the internal call"
    );
    fixture.database.close().await.expect("database closes");
}
