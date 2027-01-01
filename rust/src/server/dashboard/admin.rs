use super::*;
use std::collections::{BTreeMap, BTreeSet};

use axum::{
    Extension, Form,
    extract::{Query, State},
    http::HeaderMap,
    response::Redirect,
};
use serde::Deserialize;
#[derive(Deserialize)]
pub(in crate::server) struct CreateUserForm {
    username: String,
    password: String,
    profile_id: Option<String>,
    csrf: String,
}

#[derive(Deserialize)]
pub(in crate::server) struct UserStateForm {
    user_id: String,
    enabled: bool,
    csrf: String,
}

#[derive(Deserialize)]
pub(in crate::server) struct AdminPasswordForm {
    user_id: String,
    password: String,
    csrf: String,
}

#[derive(Deserialize)]
pub(in crate::server) struct UserProfileForm {
    user_id: String,
    profile_id: String,
    csrf: String,
}

#[derive(Deserialize)]
pub(in crate::server) struct ProfileCreateForm {
    profile_id: String,
    name: String,
    default_effect: String,
    /// Optional so an older posted form keeps working. Absent or empty inherits.
    max_concurrent: Option<String>,
    max_requests_per_minute: Option<String>,
    max_tokens_per_second: Option<String>,
    csrf: String,
}

#[derive(Deserialize)]
pub(in crate::server) struct ProfileUpdateForm {
    profile_id: String,
    name: String,
    default_effect: String,
    /// Optional so an older posted form keeps working. Absent or empty inherits.
    max_concurrent: Option<String>,
    max_requests_per_minute: Option<String>,
    max_tokens_per_second: Option<String>,
    version: i64,
    csrf: String,
}

#[derive(Deserialize)]
pub(in crate::server) struct ProfileRuleForm {
    profile_id: String,
    model_id: String,
    effect: String,
    csrf: String,
}

#[derive(Deserialize)]
pub(in crate::server) struct ProfilePreferForm {
    profile_id: String,
    model_id: String,
    csrf: String,
}

#[derive(Deserialize)]
pub(in crate::server) struct ProfileDeleteForm {
    profile_id: String,
    version: i64,
    csrf: String,
}

#[derive(Deserialize)]
pub(in crate::server) struct DefaultMemberProfileForm {
    profile_id: Option<String>,
    csrf: String,
}

#[derive(Deserialize)]
pub(in crate::server) struct ProfileRuleDeleteForm {
    profile_id: String,
    model_id: String,
    csrf: String,
}

#[derive(Deserialize)]
pub(in crate::server) struct UserOverrideForm {
    user_id: String,
    model_id: String,
    effect: String,
    csrf: String,
}

#[derive(Deserialize)]
pub(in crate::server) struct UserOverrideRemoveForm {
    user_id: String,
    model_id: String,
    csrf: String,
}

#[derive(Deserialize)]
pub(in crate::server) struct UserPlanForm {
    user_id: String,
    plan_id: String,
    /// Optional so an operator can guard against a concurrent assignment.
    expected_version: Option<String>,
    csrf: String,
}

#[derive(Deserialize)]
pub(in crate::server) struct UserPlanUnassignForm {
    user_id: String,
    csrf: String,
}

#[derive(Deserialize)]
pub(in crate::server) struct UserBudgetForm {
    user_id: String,
    model_id: String,
    window: String,
    max_requests: String,
    max_tokens: String,
    max_microdollars: String,
    max_concurrent: String,
    /// Optional so older posted forms keep working; absent means estimated.
    enforcement: Option<String>,
    csrf: String,
}

#[derive(Deserialize)]
pub(in crate::server) struct InstanceBudgetForm {
    model_id: String,
    window: String,
    max_requests: String,
    max_tokens: String,
    max_microdollars: String,
    max_concurrent: String,
    /// Optional so older posted forms keep working; absent means estimated.
    enforcement: Option<String>,
    csrf: String,
}

#[derive(Deserialize)]
pub(in crate::server) struct TokenCreateForm {
    label: String,
    csrf: String,
}

#[derive(Deserialize)]
pub(in crate::server) struct TokenRevokeForm {
    credential_id: String,
    csrf: String,
}

#[derive(Deserialize)]
pub(in crate::server) struct AdminTokenForm {
    user_id: String,
    label: String,
    csrf: String,
}

#[derive(Deserialize)]
pub(in crate::server) struct AdminRevokeTokensForm {
    user_id: String,
    csrf: String,
}

#[derive(Deserialize)]
pub(in crate::server) struct UpstreamDefaultForm {
    effect: String,
    csrf: String,
}

#[derive(Deserialize)]
pub(in crate::server) struct UpstreamGrantForm {
    user_id: String,
    effect: String,
    csrf: String,
}

#[derive(Deserialize)]
pub(in crate::server) struct UpstreamRemoveForm {
    user_id: String,
    provider: String,
    name: String,
    csrf: String,
}

#[derive(Deserialize)]
pub(in crate::server) struct UpstreamAddForm {
    user_id: String,
    provider: String,
    name: String,
    secret: String,
    csrf: String,
}

#[derive(Deserialize)]
pub(in crate::server) struct MemberUpstreamForm {
    provider: String,
    name: String,
    secret: String,
    csrf: String,
}

#[derive(Deserialize)]
pub(in crate::server) struct MemberUpstreamRemoveForm {
    provider: String,
    name: String,
    csrf: String,
}

#[derive(Deserialize)]
pub(in crate::server) struct RoutingModeForm {
    mode: String,
    csrf: String,
}

#[derive(Deserialize)]
pub(in crate::server) struct RoutingModelPolicyForm {
    provider: String,
    model: String,
    enabled: Option<String>,
    csrf: String,
}

#[derive(Deserialize)]
pub(in crate::server) struct RoutingModelPolicyRemoveForm {
    provider: String,
    model: String,
    csrf: String,
}

#[derive(Deserialize)]
pub(in crate::server) struct RoutingMetadataForm {
    model: String,
    provider: Option<String>,
    display_name: Option<String>,
    context_tokens: Option<String>,
    input_tokens: Option<String>,
    output_tokens: Option<String>,
    csrf: String,
}

#[derive(Deserialize)]
pub(in crate::server) struct RoutingMetadataRemoveForm {
    model: String,
    provider: Option<String>,
    csrf: String,
}

#[derive(Deserialize)]
pub(in crate::server) struct RoutingCapacityForm {
    key_kind: String,
    provider: Option<String>,
    model: Option<String>,
    account: Option<String>,
    max_concurrent: String,
    queue_depth: String,
    wait_budget_ms: String,
    enabled: Option<String>,
    csrf: String,
}

#[derive(Deserialize)]
pub(in crate::server) struct RoutingCapacityRemoveForm {
    key_kind: String,
    provider: Option<String>,
    model: Option<String>,
    account: Option<String>,
    csrf: String,
}

pub(super) fn csrf_valid(
    state: &AppState,
    session: &crate::web_session::Principal,
    headers: &HeaderMap,
    supplied: &str,
) -> bool {
    let valid = crate::web_session::verify_csrf(session, supplied)
        && crate::web_session::csrf_cookie_value(headers)
            .is_some_and(|cookie| crate::web_session::verify_csrf(session, &cookie));
    if !valid {
        state.record_security_event(
            crate::security_events::SecurityEventCode::CsrfRejected,
            crate::security_events::SecurityEventOutcome::Denied,
            crate::security_events::SecurityPrincipalKind::BrowserSession,
            Some(&session.user_id),
        );
    }
    valid
}

pub(super) fn admin_only(session: &crate::web_session::Principal) -> bool {
    session.role == "admin" && !session.must_change_password
}

pub(super) fn bad_request(message: &'static str) -> Response {
    (StatusCode::BAD_REQUEST, message).into_response()
}

pub(super) fn mutation_redirect(path: &'static str) -> Response {
    Redirect::to(path).into_response()
}

pub(super) fn mutation_error(error: impl std::fmt::Display, fallback: &'static str) -> Response {
    tracing::warn!(error = %error, "user administration mutation failed");
    (StatusCode::BAD_REQUEST, fallback).into_response()
}

/// Whether this principal's member page belongs to the public product.
///
/// The deployment profile decides whether a public surface exists, and the
/// principal's role decides whether the page is the member's. An
/// administrator keeps the console, because the console is the operator's
/// tool and the operator must not lose it.
fn member_public_surface(state: &AppState, session: &crate::web_session::Principal) -> bool {
    crate::server::member_surface::public_member_page(state, &session.role)
}

fn one_time_token_page(
    token: &str,
    return_path: &str,
    owner_message: &str,
    theme: &str,
) -> Response {
    // The one-shot token page keeps its bare shell — no navigation chrome, no
    // dashboard script — but it still resolves the theme, so the credential it
    // prints is not the only thing on the page rendered in an unstyled theme.
    let theme = selected_theme(theme);
    let mut response = html_response(format!(
        "<!doctype html><html lang=\"en\"><head><meta charset=\"utf-8\"><meta name=\"viewport\" content=\"width=device-width,initial-scale=1\"><title>Save personal token</title><link rel=\"stylesheet\" href=\"/static/dashboard.css\"><link rel=\"stylesheet\" href=\"/static/theme.css?theme={}\"></head><body><main id=\"dashboard-content\"><h1>Save this credential now</h1><p>It will not be shown again. {owner_message}</p><p>Store it in the environment that launches the client as EGGPOOL_API_KEY. The return screen will never contain the credential.</p><pre>{}</pre><p><a href=\"{}\">Return</a></p></main></body></html>",
        query_component(theme),
        html_escape(token),
        html_escape(return_path)
    ));
    response.headers_mut().insert(
        header::CACHE_CONTROL,
        HeaderValue::from_static("no-store, max-age=0"),
    );
    response
}

pub(in crate::server) fn account_page_for_role(
    role: &str,
    title: &str,
    active_nav: &str,
    theme: &str,
    body: &str,
) -> String {
    if role == "admin" {
        dashboard_standalone_page(title, active_nav, theme, body)
    } else {
        member_standalone_page(title, active_nav, theme, body)
    }
}

pub(in crate::server::dashboard) struct UsersAdminData {
    pub users: Vec<crate::identity::UserSummary>,
    pub profiles: Vec<crate::model_policy::PolicyProfileSummary>,
    pub instance_rules: Vec<crate::instance_budget::InstanceBudgetRule>,
    pub facts: BTreeMap<String, UserAdminFacts>,
    pub instance_grant: String,
}

/// Load the bounded user roster and every per-user admin fact with a
/// constant number of database operations independent of the row count.
pub(in crate::server::dashboard) async fn load_users_admin_data(
    database: &crate::db::Database,
) -> Result<UsersAdminData, ()> {
    let users = crate::identity::list_users(database)
        .await
        .map_err(|_| ())?;
    let policy = crate::model_policy::ModelPolicyService::new(database.clone());
    let profiles = policy.list_profiles().await.map_err(|_| ())?;
    let instance_rules = crate::instance_budget::InstanceBudgetService::new(database.clone())
        .rules()
        .await
        .map_err(|_| ())?;
    let assignments = policy.list_profile_assignments().await.map_err(|_| ())?;
    let overrides = policy.list_user_overrides().await.map_err(|_| ())?;
    let budgets = crate::user_budget::UserBudgetService::new(database.clone());
    let billing = crate::billing::ledger::BillingService::new(database.clone());
    let spend_preferences = billing.admin_spend_preferences().await.map_err(|_| ())?;
    let rules_by_user = budgets.admin_rules().await.map_err(|_| ())?;
    let credentials_by_user = crate::identity::admin_user_credentials(database)
        .await
        .map_err(|_| ())?;
    let upstream_grants = crate::personal_upstream::admin_stored_user_grants(database)
        .await
        .map_err(|_| ())?;
    let bindings_by_user = crate::personal_upstream::admin_bindings(database)
        .await
        .map_err(|_| ())?;
    let instance_grant = crate::personal_upstream::instance_grant(database)
        .await
        .map_err(|_| ())?;
    let assignment_map: BTreeMap<&str, &str> = assignments
        .iter()
        .map(|(user_id, profile_id)| (user_id.as_str(), profile_id.as_str()))
        .collect();
    let mut overrides_map: BTreeMap<&str, Vec<(String, String)>> = BTreeMap::new();
    for (user_id, model_id, effect) in &overrides {
        overrides_map
            .entry(user_id.as_str())
            .or_default()
            .push((model_id.clone(), effect.clone()));
    }
    let mut facts = BTreeMap::new();
    for user in &users {
        let spend_preference = if user.role == "member" {
            match spend_preferences.get(&user.id) {
                Some(preference) => Some(preference.clone()),
                None => return Err(()),
            }
        } else {
            None
        };
        let rules = rules_by_user.get(&user.id).cloned().unwrap_or_default();
        let credentials = credentials_by_user
            .get(&user.id)
            .cloned()
            .unwrap_or_default();
        let upstream_grant = upstream_grants
            .get(&user.id)
            .map_or("inherit", |effect| effect.as_str())
            .to_owned();
        let upstreams = bindings_by_user
            .get(&user.id)
            .map(|bindings| {
                bindings
                    .iter()
                    .map(|binding| {
                        (
                            binding.provider_id.clone(),
                            binding.account_name.clone(),
                            binding.state.clone(),
                        )
                    })
                    .collect()
            })
            .unwrap_or_default();
        facts.insert(
            user.id.clone(),
            UserAdminFacts {
                profile_id: assignment_map
                    .get(user.id.as_str())
                    .map(|profile_id| (*profile_id).to_owned()),
                overrides: overrides_map
                    .get(user.id.as_str())
                    .cloned()
                    .unwrap_or_default(),
                rules,
                credentials,
                upstream_grant,
                upstreams,
                spend_preference,
            },
        );
    }
    Ok(UsersAdminData {
        users,
        profiles,
        instance_rules,
        facts,
        instance_grant: instance_grant.as_str().to_owned(),
    })
}

pub(in crate::server) async fn users_page(
    State(state): State<AppState>,
    Extension(session): Extension<crate::web_session::Principal>,
    headers: HeaderMap,
) -> Response {
    let csrf = crate::web_session::csrf_cookie_value(&headers)
        .filter(|token| crate::web_session::verify_csrf(&session, token))
        .unwrap_or_default();
    let data = match load_users_admin_data(&state.database).await {
        Ok(data) => data,
        Err(()) => return degraded("user administration unavailable"),
    };
    let providers = crate::provider_profile::bundled_profiles()
        .map(|registry| registry.ids().map(str::to_owned).collect::<Vec<_>>())
        .unwrap_or_default();
    let body = render_users_admin(
        &data.users,
        &data.profiles,
        &data.instance_rules,
        &data.facts,
        &providers,
        &csrf,
        &data.instance_grant,
    );
    dashboard_page_with_body(
        &state.server.dashboard_theme,
        "Users",
        "users",
        Some("24h".to_owned()),
        None,
        state.server.dashboard_refresh_interval_s,
        body,
        "",
    )
}

pub(in crate::server) async fn routing_policy_page(
    State(state): State<AppState>,
    Extension(session): Extension<crate::web_session::Principal>,
    headers: HeaderMap,
) -> Response {
    if !admin_only(&session) {
        return (StatusCode::FORBIDDEN, "Administrator access required.").into_response();
    }
    let csrf = crate::web_session::csrf_cookie_value(&headers)
        .filter(|token| crate::web_session::verify_csrf(&session, token))
        .unwrap_or_default();
    let service = crate::routing_policy::RoutingPolicyService::new(state.database.clone());
    let snapshot = match service.snapshot().await {
        Ok(snapshot) => snapshot,
        Err(_) => return degraded("routing policy unavailable"),
    };
    let audit = match service.recent_audit(50).await {
        Ok(audit) => audit,
        Err(_) => return degraded("routing policy unavailable"),
    };
    let lease = match state.runtime.acquire().await {
        Ok(lease) => lease,
        Err(_) => return degraded("runtime unavailable"),
    };
    let router = lease.generation().inference().router_handle();
    let mut catalog_pairs = router.catalog_snapshot().provider_model_keys;
    catalog_pairs.sort();
    catalog_pairs.dedup();
    let model_policy_rows = snapshot.model_policy_rows();
    let metadata_rows = snapshot.metadata_rows();
    let capacity_rows = snapshot.capacity_rows();
    let identities = router.all_account_identities();
    let accounts = identities
        .iter()
        .map(|identity| identity.account_name.clone())
        .collect::<Vec<_>>();
    let mut known_providers = catalog_pairs
        .iter()
        .map(|(_, provider_id)| provider_id.clone())
        .collect::<BTreeSet<_>>();
    for identity in &identities {
        known_providers.insert(identity.provider_id.clone());
    }
    let known_providers = known_providers.into_iter().collect::<Vec<_>>();
    // Stored rows render beside the effective upstream fact they depart from.
    // A row whose pair is not in the catalog has no entry here and renders as
    // orphaned rather than as an invented value.
    let effective_limits = metadata_rows
        .iter()
        .filter_map(|(model_id, provider_id, _)| {
            router
                .effective_model_limits(model_id, provider_id.as_deref())
                .map(|limits| ((model_id.clone(), provider_id.clone()), limits))
        })
        .collect::<BTreeMap<_, _>>();
    let body = render_routing_policy(
        snapshot.exposure_mode(),
        &model_policy_rows,
        &metadata_rows,
        &capacity_rows,
        &catalog_pairs,
        &accounts,
        &known_providers,
        &effective_limits,
        &audit,
        &csrf,
    );
    dashboard_page_with_body(
        &state.server.dashboard_theme,
        "Routing policy",
        "routing-policy",
        Some("24h".to_owned()),
        None,
        state.server.dashboard_refresh_interval_s,
        body,
        "",
    )
}

pub(in crate::server) async fn set_routing_mode(
    State(state): State<AppState>,
    Extension(session): Extension<crate::web_session::Principal>,
    headers: HeaderMap,
    Form(form): Form<RoutingModeForm>,
) -> Response {
    if !csrf_valid(&state, &session, &headers, &form.csrf) {
        return (StatusCode::FORBIDDEN, "Invalid request token.").into_response();
    }
    if !admin_only(&session) {
        return (StatusCode::FORBIDDEN, "Administrator access required.").into_response();
    }
    // One owner for the exposure vocabulary: the stored mode's own parser.
    let mode = match crate::db::routing_policy::ExposureMode::parse(&form.mode) {
        Some(mode) => mode,
        None => return bad_request("Invalid exposure mode."),
    };
    match crate::routing_policy::RoutingPolicyService::new(state.database.clone())
        .set_exposure_mode(mode, &session.user_id)
        .await
    {
        Ok(()) => mutation_redirect("/routing/policy"),
        Err(error) => mutation_error(error, "Could not save the exposure mode."),
    }
}

pub(in crate::server) async fn set_routing_model_policy(
    State(state): State<AppState>,
    Extension(session): Extension<crate::web_session::Principal>,
    headers: HeaderMap,
    Form(form): Form<RoutingModelPolicyForm>,
) -> Response {
    if !csrf_valid(&state, &session, &headers, &form.csrf) {
        return (StatusCode::FORBIDDEN, "Invalid request token.").into_response();
    }
    if !admin_only(&session) {
        return (StatusCode::FORBIDDEN, "Administrator access required.").into_response();
    }
    let enabled = form.enabled.as_deref() == Some("1");
    match crate::routing_policy::RoutingPolicyService::new(state.database.clone())
        .set_model_policy(&form.provider, &form.model, enabled, &session.user_id)
        .await
    {
        Ok(()) => mutation_redirect("/routing/policy"),
        Err(error) => mutation_error(error, "Could not save the model decision."),
    }
}

pub(in crate::server) async fn remove_routing_model_policy(
    State(state): State<AppState>,
    Extension(session): Extension<crate::web_session::Principal>,
    headers: HeaderMap,
    Form(form): Form<RoutingModelPolicyRemoveForm>,
) -> Response {
    if !csrf_valid(&state, &session, &headers, &form.csrf) {
        return (StatusCode::FORBIDDEN, "Invalid request token.").into_response();
    }
    if !admin_only(&session) {
        return (StatusCode::FORBIDDEN, "Administrator access required.").into_response();
    }
    match crate::routing_policy::RoutingPolicyService::new(state.database.clone())
        .remove_model_policy(&form.provider, &form.model, &session.user_id)
        .await
    {
        Ok(_) => mutation_redirect("/routing/policy"),
        Err(error) => mutation_error(error, "Could not revert the model decision."),
    }
}

pub(in crate::server) async fn set_routing_metadata(
    State(state): State<AppState>,
    Extension(session): Extension<crate::web_session::Principal>,
    headers: HeaderMap,
    Form(form): Form<RoutingMetadataForm>,
) -> Response {
    if !csrf_valid(&state, &session, &headers, &form.csrf) {
        return (StatusCode::FORBIDDEN, "Invalid request token.").into_response();
    }
    if !admin_only(&session) {
        return (StatusCode::FORBIDDEN, "Administrator access required.").into_response();
    }
    let context_tokens = match parse_optional_token_limit(form.context_tokens.as_deref()) {
        Ok(value) => value,
        Err(message) => return bad_request(message),
    };
    let input_tokens = match parse_optional_token_limit(form.input_tokens.as_deref()) {
        Ok(value) => value,
        Err(message) => return bad_request(message),
    };
    let output_tokens = match parse_optional_token_limit(form.output_tokens.as_deref()) {
        Ok(value) => value,
        Err(message) => return bad_request(message),
    };
    let overlay = crate::routing_policy::ModelMetadataOverride {
        display_name: form
            .display_name
            .as_deref()
            .map(str::trim)
            .filter(|value| !value.is_empty())
            .map(str::to_owned),
        context_tokens,
        input_tokens,
        output_tokens,
    };
    let provider = form
        .provider
        .as_deref()
        .map(str::trim)
        .filter(|value| !value.is_empty());
    match crate::routing_policy::RoutingPolicyService::new(state.database.clone())
        .set_metadata(&form.model, provider, &overlay, &session.user_id)
        .await
    {
        Ok(()) => mutation_redirect("/routing/policy"),
        Err(error) => mutation_error(error, "Could not save the model metadata."),
    }
}

pub(in crate::server) async fn remove_routing_metadata(
    State(state): State<AppState>,
    Extension(session): Extension<crate::web_session::Principal>,
    headers: HeaderMap,
    Form(form): Form<RoutingMetadataRemoveForm>,
) -> Response {
    if !csrf_valid(&state, &session, &headers, &form.csrf) {
        return (StatusCode::FORBIDDEN, "Invalid request token.").into_response();
    }
    if !admin_only(&session) {
        return (StatusCode::FORBIDDEN, "Administrator access required.").into_response();
    }
    let provider = form
        .provider
        .as_deref()
        .map(str::trim)
        .filter(|value| !value.is_empty());
    match crate::routing_policy::RoutingPolicyService::new(state.database.clone())
        .remove_metadata(&form.model, provider, &session.user_id)
        .await
    {
        Ok(_) => mutation_redirect("/routing/policy"),
        Err(error) => mutation_error(error, "Could not revert the model metadata."),
    }
}

pub(in crate::server) async fn set_routing_capacity(
    State(state): State<AppState>,
    Extension(session): Extension<crate::web_session::Principal>,
    headers: HeaderMap,
    Form(form): Form<RoutingCapacityForm>,
) -> Response {
    if !csrf_valid(&state, &session, &headers, &form.csrf) {
        return (StatusCode::FORBIDDEN, "Invalid request token.").into_response();
    }
    if !admin_only(&session) {
        return (StatusCode::FORBIDDEN, "Administrator access required.").into_response();
    }
    let Some(key_kind) = crate::db::routing_policy::CapacityKeyKind::parse(&form.key_kind) else {
        return bad_request("Invalid capacity key kind.");
    };
    let max_concurrent =
        match parse_capacity_integer(&form.max_concurrent, "Max concurrency must be an integer.") {
            Ok(value) => value,
            Err(message) => return bad_request(message),
        };
    let queue_depth =
        match parse_capacity_integer(&form.queue_depth, "Queue depth must be an integer.") {
            Ok(value) => value,
            Err(message) => return bad_request(message),
        };
    let wait_budget_ms =
        match parse_capacity_integer(&form.wait_budget_ms, "Wait budget must be an integer.") {
            Ok(value) => value,
            Err(message) => return bad_request(message),
        };
    let input = crate::routing_policy::CapacityPolicyInput {
        key_kind,
        provider_id: form.provider,
        model_id: form.model,
        account_name: form.account,
        max_concurrent,
        queue_depth,
        wait_budget_ms,
        enabled: form.enabled.as_deref() == Some("1"),
    };
    match crate::routing_policy::RoutingPolicyService::new(state.database.clone())
        .set_capacity_policy(&input, &session.user_id)
        .await
    {
        Ok(()) => mutation_redirect("/routing/policy"),
        Err(error) => mutation_error(error, "Could not save the capacity override."),
    }
}

pub(in crate::server) async fn remove_routing_capacity(
    State(state): State<AppState>,
    Extension(session): Extension<crate::web_session::Principal>,
    headers: HeaderMap,
    Form(form): Form<RoutingCapacityRemoveForm>,
) -> Response {
    if !csrf_valid(&state, &session, &headers, &form.csrf) {
        return (StatusCode::FORBIDDEN, "Invalid request token.").into_response();
    }
    if !admin_only(&session) {
        return (StatusCode::FORBIDDEN, "Administrator access required.").into_response();
    }
    let Some(key_kind) = crate::db::routing_policy::CapacityKeyKind::parse(&form.key_kind) else {
        return bad_request("Invalid capacity key kind.");
    };
    match crate::routing_policy::RoutingPolicyService::new(state.database.clone())
        .remove_capacity_policy(
            key_kind,
            form.provider.as_deref(),
            form.model.as_deref(),
            form.account.as_deref(),
            &session.user_id,
        )
        .await
    {
        Ok(_) => mutation_redirect("/routing/policy"),
        Err(error) => mutation_error(error, "Could not revert the capacity override."),
    }
}

fn parse_capacity_integer(value: &str, message: &'static str) -> Result<i64, &'static str> {
    value.trim().parse::<i64>().map_err(|_| message)
}

fn parse_optional_token_limit(value: Option<&str>) -> Result<Option<u64>, &'static str> {
    match value.map(str::trim).filter(|value| !value.is_empty()) {
        None => Ok(None),
        Some(value) => value
            .parse::<u64>()
            .map(Some)
            .map_err(|_| "Token limits must be positive integers."),
    }
}

pub(in crate::server) async fn profiles_page(
    State(state): State<AppState>,
    Extension(session): Extension<crate::web_session::Principal>,
    headers: HeaderMap,
) -> Response {
    let csrf = crate::web_session::csrf_cookie_value(&headers)
        .filter(|token| crate::web_session::verify_csrf(&session, token))
        .unwrap_or_default();
    let policy = crate::model_policy::ModelPolicyService::new(state.database.clone());
    let profiles = match policy.list_profiles().await {
        Ok(profiles) => profiles,
        Err(_) => return degraded("profile administration unavailable"),
    };
    let rules = match policy.list_profile_rules().await {
        Ok(rules) => rules,
        Err(_) => return degraded("profile administration unavailable"),
    };
    let prepaid_profile_id = match policy.prepaid_profile().await {
        Ok(profile_id) => profile_id,
        Err(_) => return degraded("profile administration unavailable"),
    };
    let instance_budget_rules =
        match crate::instance_budget::InstanceBudgetService::new(state.database.clone())
            .rules()
            .await
        {
            Ok(rules) => rules,
            Err(_) => return degraded("profile administration unavailable"),
        };
    // The posture and the admission rates are read from the active
    // generation, so the console states the ceiling that is in force now: the
    // admission rates are live-reloadable and the posture is restart-required.
    let lease = match state.runtime.acquire().await {
        Ok(lease) => lease,
        Err(_) => return degraded("runtime unavailable"),
    };
    let admission = AdmissionCeiling {
        capacity: lease.generation().capacity(),
        fairness: lease.generation().config().admission_fairness.clone(),
    };
    drop(lease);
    let body = render_profiles_admin(
        &profiles,
        &rules,
        &csrf,
        prepaid_profile_id.as_deref(),
        state.server.deployment_profile,
        &admission,
        &instance_budget_rules,
    );
    dashboard_page_with_body(
        &state.server.dashboard_theme,
        "Profiles",
        "profiles",
        Some("24h".to_owned()),
        None,
        state.server.dashboard_refresh_interval_s,
        body,
        "",
    )
}

pub(in crate::server) async fn usage_page(
    State(state): State<AppState>,
    Extension(session): Extension<crate::web_session::Principal>,
    Extension(principal): Extension<crate::identity::AuthenticatedPrincipal>,
    headers: HeaderMap,
    Query(query): Query<ThemeQuery>,
) -> Response {
    let theme = selected_theme(
        query
            .theme
            .as_deref()
            .unwrap_or(&state.server.dashboard_theme),
    );
    let Some(user_id) = principal.user_id.as_deref() else {
        return (StatusCode::FORBIDDEN, "User account required.").into_response();
    };
    if session.role != "admin" {
        let rules = match crate::user_budget::UserBudgetService::new(state.database.clone())
            .rules(user_id)
            .await
        {
            Ok(rules) => rules,
            Err(_) => return degraded("usage unavailable"),
        };
        let budgets = crate::user_budget::UserBudgetService::new(state.database.clone());
        let rows = match budgets
            .usage(user_id, "0000-01-01", USAGE_ROW_CAP as u16)
            .await
        {
            Ok(rows) => rows,
            Err(_) => return degraded("usage unavailable"),
        };
        let allowance = match budgets.current_allowance(user_id).await {
            Ok(allowance) => allowance,
            Err(_) => return degraded("usage unavailable"),
        };
        let instance_rules =
            match crate::instance_budget::InstanceBudgetService::new(state.database.clone())
                .rules()
                .await
            {
                Ok(rules) => rules,
                Err(_) => return degraded("usage unavailable"),
            };
        if member_public_surface(&state, &session) {
            let csrf = crate::web_session::csrf_cookie_value(&headers)
                .filter(|token| crate::web_session::verify_csrf(&session, token))
                .unwrap_or_default();
            let body = crate::server::member_surface::usage_body(
                &rules,
                &rows,
                &allowance,
                &instance_rules,
            );
            let page = crate::server::member_surface::MemberPage {
                title: "My usage",
                description: "Your own requests, tokens, and remaining allowance.",
                body,
                active: "usage",
                csrf: &csrf,
                username: &session.username,
            };
            return crate::server::auth::public_session_html_response(
                StatusCode::OK,
                crate::server::member_surface::member_document(&state, &page).await,
            );
        }
        return html_response(render_my_usage(
            &session.username,
            &rules,
            &rows,
            &allowance,
            &instance_rules,
            theme,
        ));
    }
    let snapshot = match crate::user_budget::UserBudgetService::new(state.database)
        .admin_usage_by_window(USAGE_ROW_CAP as u16)
        .await
    {
        Ok(snapshot) => snapshot,
        Err(_) => return degraded("usage unavailable"),
    };
    html_response(render_usage_admin(&snapshot, "", theme))
}

#[derive(Debug, Default, serde::Deserialize)]
pub(in crate::server) struct AuditExportQuery {
    limit: Option<u32>,
}

pub(in crate::server) async fn audit_export(
    State(state): State<AppState>,
    Extension(principal): Extension<crate::identity::AuthenticatedPrincipal>,
    Query(query): Query<AuditExportQuery>,
) -> Response {
    if principal.kind != crate::identity::PrincipalKind::BrowserSession
        || principal.role.as_deref() != Some("admin")
    {
        return (
            StatusCode::FORBIDDEN,
            axum::Json(json!({ "detail": "Administrator access required" })),
        )
            .into_response();
    }
    let limit = query
        .limit
        .unwrap_or(crate::identity::GATEWAY_AUDIT_DEFAULT_LIMIT);
    if crate::identity::normalize_audit_limit(limit).is_err() {
        return (
            StatusCode::BAD_REQUEST,
            axum::Json(json!({ "detail": "audit export limit must be between 1 and 2000" })),
        )
            .into_response();
    }
    let export = match crate::identity::gateway_audit_export(&state.database, limit).await {
        Ok(export) => export,
        Err(_) => {
            return (
                StatusCode::SERVICE_UNAVAILABLE,
                axum::Json(json!({ "detail": "audit export unavailable" })),
            )
                .into_response();
        }
    };
    let body = export.to_json_lines();
    (
        StatusCode::OK,
        [(
            axum::http::header::CONTENT_TYPE,
            "application/x-ndjson; charset=utf-8",
        )],
        body,
    )
        .into_response()
}

pub(in crate::server) async fn audit_page(
    State(state): State<AppState>,
    Query(query): Query<ThemeQuery>,
) -> Response {
    let entries = match crate::identity::admin_audit(&state.database, 200).await {
        Ok(entries) => entries,
        Err(_) => return degraded("audit history unavailable"),
    };
    let security_events = match crate::identity::security_event_audit(&state.database, 200).await {
        Ok(entries) => entries,
        Err(_) => return degraded("security event history unavailable"),
    };
    let rows = entries
        .iter()
        .map(|entry| {
            format!(
                "<tr><td>{}</td><td>{}</td><td>{}</td><td>{}</td><td>{}</td></tr>",
                html_escape(&entry.created_at),
                html_escape(&entry.actor_id),
                html_escape(&entry.action),
                html_escape(&entry.target_kind),
                html_escape(&entry.target_id),
            )
        })
        .collect::<String>();
    let security_rows = security_events
        .iter()
        .map(|entry| {
            let username = entry
                .username
                .as_deref()
                .map(html_escape)
                .unwrap_or_else(|| "-".to_owned());
            format!(
                "<tr><td>{}</td><td>{}</td><td>{}</td><td>{}</td><td>{}</td><td>{username}</td></tr>",
                html_escape(&entry.window_start),
                html_escape(entry.event_code.as_str()),
                html_escape(entry.outcome.as_str()),
                html_escape(entry.principal_kind.as_str()),
                entry.event_count,
            )
        })
        .collect::<String>();
    let theme = selected_theme(
        query
            .theme
            .as_deref()
            .unwrap_or(&state.server.dashboard_theme),
    );
    html_response(dashboard_standalone_page(
        "Admin audit",
        "usage",
        theme,
        &format!(
            "<section class=\"panel\"><h1>Administrative audit</h1><div class=\"table-scroll\" tabindex=\"0\" role=\"region\" aria-label=\"Administrative audit\">{DASHBOARD_TABLE_OPEN}<thead><tr><th>UTC time</th><th>Actor ID</th><th>Action</th><th>Target type</th><th>Target ID</th></tr></thead><tbody>{rows}</tbody></table></div><p><a href=\"/api/admin/audit/export\">Export gateway audit</a></p><p><a href=\"/users\">Users</a></p></section><section class=\"panel\"><h2>Security events</h2><div class=\"table-scroll\" tabindex=\"0\" role=\"region\" aria-label=\"Security events\">{DASHBOARD_TABLE_OPEN}<thead><tr><th>UTC minute</th><th>Event</th><th>Outcome</th><th>Principal</th><th>Count</th><th>User</th></tr></thead><tbody>{security_rows}</tbody></table></div></section>"
        ),
    ))
}

pub(in crate::server) async fn my_account_page(
    State(state): State<AppState>,
    Extension(session): Extension<crate::web_session::Principal>,
    headers: HeaderMap,
    Query(query): Query<ThemeQuery>,
) -> Response {
    let csrf = crate::web_session::csrf_cookie_value(&headers)
        .filter(|token| crate::web_session::verify_csrf(&session, token))
        .unwrap_or_default();
    let credentials =
        match crate::identity::list_user_credentials(&state.database, &session.user_id).await {
            Ok(credentials) => credentials,
            Err(_) => return degraded("account details unavailable"),
        };
    let rows = credentials.iter().map(|credential| format!(
        "<tr><td>{}</td><td>{}</td><td>{}</td><td><form method=\"post\" action=\"/account/tokens/revoke\"><input type=\"hidden\" name=\"csrf\" value=\"{}\"><input type=\"hidden\" name=\"credential_id\" value=\"{}\"><button type=\"submit\">Revoke</button></form></td></tr>",
        html_escape(&credential.label), html_escape(&credential.created_at),
        html_escape(credential.last_used_at.as_deref().unwrap_or("Never")), html_escape(&csrf), html_escape(&credential.id)
    )).collect::<String>();
    // The one-time rule is a standing statement about the section, not a
    // message about a credential that was just issued. A credential is shown
    // once, when it is created; the account page never shows it again.
    let credential_note = "<p>New credentials are displayed only once when created. Store them in your client environment as EGGPOOL_API_KEY.</p>";
    let theme = selected_theme(
        query
            .theme
            .as_deref()
            .unwrap_or(&state.server.dashboard_theme),
    );
    let allowed =
        match crate::personal_upstream::effective_grant(&state.database, &session.user_id).await {
            Ok(crate::personal_upstream::GrantEffect::Allow) => true,
            Ok(_) => false,
            Err(_) => return degraded("account details unavailable"),
        };
    let upstreams = match crate::personal_upstream::list_bindings(
        &state.database,
        Some(&session.user_id),
    )
    .await
    {
        Ok(bindings) => bindings
            .into_iter()
            .map(|binding| (binding.provider_id, binding.account_name, binding.state))
            .collect::<Vec<_>>(),
        Err(_) => return degraded("account details unavailable"),
    };
    let providers = crate::provider_profile::bundled_profiles()
        .map(|registry| registry.ids().map(str::to_owned).collect::<Vec<_>>())
        .unwrap_or_default();
    let public = member_public_surface(&state, &session);
    let vocabulary = if public {
        MemberVocabulary::Public
    } else {
        MemberVocabulary::Console
    };
    let upstream = if public {
        crate::server::member_surface::upstream_body(allowed, &upstreams, &providers, &csrf)
    } else {
        render_member_upstream(allowed, &upstreams, &providers, &csrf)
    };
    // The balance section renders nothing when accounting is off, so an
    // instance without a ledger shows no control it cannot honour. It is
    // member self-service only: the spend-preference read filters the member
    // role, so an administrator keeps the console and skips the panel.
    let billing = if session.role == "member" {
        match super::billing::member_billing_panel(&state, &session.user_id, &csrf, vocabulary)
            .await
        {
            Ok(section) => section,
            Err(reason) => return degraded(reason),
        }
    } else {
        String::new()
    };
    if public {
        let body = crate::server::member_surface::account_body(
            &session.username,
            &credentials,
            &csrf,
            &upstream,
            &billing,
        );
        let page = crate::server::member_surface::MemberPage {
            title: "My account",
            description: "Your own client credentials, your own upstream account, and your own balance.",
            body,
            active: "account",
            csrf: &csrf,
            username: &session.username,
        };
        return crate::server::auth::public_session_html_response(
            StatusCode::OK,
            crate::server::member_surface::member_document(&state, &page).await,
        );
    }
    html_response(account_page_for_role(
        &session.role,
        "My account",
        "my-account",
        theme,
        &format!(
            "<section class=\"panel\"><h1>My account</h1><p>Signed in as {}</p><p><a href=\"/usage\">My usage</a> · <a href=\"/my-account/models\">My accessible models</a> · <a href=\"/account\">Change password</a></p><section><h2>Personal client credentials</h2>{credential_note}<form method=\"post\" action=\"/account/tokens\"><label>Credential label <input name=\"label\" minlength=\"1\" maxlength=\"80\" required></label><input type=\"hidden\" name=\"csrf\" value=\"{}\"><button type=\"submit\">Create credential</button></form><div class=\"table-scroll\" tabindex=\"0\" role=\"region\" aria-label=\"Personal client credentials\">{DASHBOARD_TABLE_OPEN}<thead><tr><th>Label</th><th>Created</th><th>Last used</th><th>Action</th></tr></thead><tbody>{rows}</tbody></table></div></section>{upstream}{billing}<form method=\"post\" action=\"/logout\"><input type=\"hidden\" name=\"csrf\" value=\"{}\"><button type=\"submit\">Log out</button></form></section>",
            html_escape(&session.username),
            html_escape(&csrf),
            html_escape(&csrf)
        ),
    ))
}

pub(in crate::server) async fn my_models_page(
    State(state): State<AppState>,
    Extension(session): Extension<crate::web_session::Principal>,
    headers: HeaderMap,
    Query(query): Query<ThemeQuery>,
) -> Response {
    let lease = match state.runtime.acquire().await {
        Ok(lease) => lease,
        Err(_) => return degraded("model list unavailable"),
    };
    let inference = lease.generation().inference();
    let Some(policy) = inference.model_policy_service() else {
        return degraded("model list unavailable");
    };
    let snapshot = match policy.snapshot(&session.user_id).await {
        Ok(snapshot) => snapshot,
        Err(_) => return degraded("model list unavailable"),
    };
    let routing_policy = match inference.routing_policy_snapshot().await {
        Ok(policy) => policy,
        Err(_) => return degraded("model list unavailable"),
    };
    let available_models =
        inference.authorized_discovery_model_ids_with(&routing_policy, &snapshot);
    let explanation = if available_models.is_empty() {
        if inference
            .discovery_model_ids_with(&routing_policy)
            .is_empty()
        {
            "No models are currently available on this instance; contact the admin about provider setup."
        } else if !snapshot.has_profile() {
            "You have no member model profile; ask an admin to assign a profile."
        } else {
            "Your profile currently permits no available models; ask an admin to review the profile."
        }
    } else {
        "This list is filtered by your current model policy."
    };
    let published = if available_models.is_empty() {
        None
    } else {
        crate::server::public_site::published_member_models(
            &state,
            &lease,
            routing_policy.as_ref(),
            &available_models,
        )
        .await
    };
    let entries =
        crate::server::member_surface::model_entries(&available_models, published.as_ref());
    let theme = selected_theme(
        query
            .theme
            .as_deref()
            .unwrap_or(&state.server.dashboard_theme),
    );
    if member_public_surface(&state, &session) {
        let csrf = crate::web_session::csrf_cookie_value(&headers)
            .filter(|token| crate::web_session::verify_csrf(&session, token))
            .unwrap_or_default();
        let body = crate::server::member_surface::models_body(&entries, explanation);
        let page = crate::server::member_surface::MemberPage {
            title: "My models",
            description: "The models your profile permits on this instance.",
            body,
            active: "models",
            csrf: &csrf,
            username: &session.username,
        };
        return crate::server::auth::public_session_html_response(
            StatusCode::OK,
            crate::server::member_surface::member_document(&state, &page).await,
        );
    }
    let models = entries
        .iter()
        .map(|entry| {
            format!(
                "<li>{}</li>",
                crate::server::member_surface::model_entry_html(entry)
            )
        })
        .collect::<String>();
    html_response(account_page_for_role(
        &session.role,
        "My models",
        if session.role == "admin" {
            "my-account"
        } else {
            "my-models"
        },
        theme,
        &format!(
            "<section class=\"panel\"><h1>My accessible models</h1><p>{explanation}</p><ul>{models}</ul><p><a href=\"/my-account\">My account</a></p></section>"
        ),
    ))
}

pub(in crate::server) async fn create_user(
    State(state): State<AppState>,
    Extension(session): Extension<crate::web_session::Principal>,
    headers: HeaderMap,
    Form(form): Form<CreateUserForm>,
) -> Response {
    if !csrf_valid(&state, &session, &headers, &form.csrf) {
        return (StatusCode::FORBIDDEN, "Invalid request token.").into_response();
    }
    if !admin_only(&session) {
        return (StatusCode::FORBIDDEN, "Administrator access required.").into_response();
    }
    let profile_id = form.profile_id.as_deref().filter(|id| !id.is_empty());
    let created = if form.profile_id.as_deref() == Some("__none") {
        crate::identity::create_member_without_profile_from_browser(
            &state.database,
            &session,
            &form.username,
            &form.password,
        )
        .await
    } else if let Some(profile_id) = profile_id {
        crate::identity::create_member_with_profile_from_browser(
            &state.database,
            &session,
            &form.username,
            &form.password,
            profile_id,
        )
        .await
    } else {
        crate::identity::create_member_from_browser(
            &state.database,
            &session,
            &form.username,
            &form.password,
        )
        .await
    };
    let _user = match created {
        Ok(user) => user,
        Err(error) => return mutation_error(error, "Could not create user."),
    };
    mutation_redirect("/users")
}

pub(in crate::server) async fn set_default_member_profile(
    State(state): State<AppState>,
    Extension(session): Extension<crate::web_session::Principal>,
    headers: HeaderMap,
    Form(form): Form<DefaultMemberProfileForm>,
) -> Response {
    if !csrf_valid(&state, &session, &headers, &form.csrf) {
        return (StatusCode::FORBIDDEN, "Invalid request token.").into_response();
    }
    if !admin_only(&session) {
        return (StatusCode::FORBIDDEN, "Administrator access required.").into_response();
    }
    let result = crate::model_policy::ModelPolicyService::new(state.database.clone())
        .with_browser_admin_session(&session)
        .set_default_member_profile(
            form.profile_id.as_deref().filter(|id| !id.is_empty()),
            &session.user_id,
        )
        .await;
    if let Err(error) = result {
        return mutation_error(error, "Could not update the default member profile.");
    }
    mutation_redirect("/profiles")
}

pub(in crate::server) async fn set_prepaid_profile(
    State(state): State<AppState>,
    Extension(session): Extension<crate::web_session::Principal>,
    headers: HeaderMap,
    Form(form): Form<DefaultMemberProfileForm>,
) -> Response {
    if !csrf_valid(&state, &session, &headers, &form.csrf) {
        return (StatusCode::FORBIDDEN, "Invalid request token.").into_response();
    }
    if !admin_only(&session) {
        return (StatusCode::FORBIDDEN, "Administrator access required.").into_response();
    }
    let result = crate::model_policy::ModelPolicyService::new(state.database.clone())
        .with_browser_admin_session(&session)
        .set_prepaid_profile(
            form.profile_id.as_deref().filter(|id| !id.is_empty()),
            &session.user_id,
        )
        .await;
    if let Err(error) = result {
        return mutation_error(error, "Could not update the prepaid rate-tier profile.");
    }
    mutation_redirect("/profiles")
}

pub(in crate::server) async fn set_user_state(
    State(state): State<AppState>,
    Extension(session): Extension<crate::web_session::Principal>,
    headers: HeaderMap,
    Form(form): Form<UserStateForm>,
) -> Response {
    if !csrf_valid(&state, &session, &headers, &form.csrf) {
        return (StatusCode::FORBIDDEN, "Invalid request token.").into_response();
    }
    if !admin_only(&session) {
        return (StatusCode::FORBIDDEN, "Administrator access required.").into_response();
    }
    match crate::identity::set_user_enabled_from_browser(
        &state.database,
        &session,
        &form.user_id,
        form.enabled,
    )
    .await
    {
        Ok(()) => mutation_redirect("/users"),
        Err(error) => mutation_error(error, "Could not change user state."),
    }
}

pub(in crate::server) async fn reset_user_password(
    State(state): State<AppState>,
    Extension(session): Extension<crate::web_session::Principal>,
    headers: HeaderMap,
    Form(form): Form<AdminPasswordForm>,
) -> Response {
    if !csrf_valid(&state, &session, &headers, &form.csrf) {
        return (StatusCode::FORBIDDEN, "Invalid request token.").into_response();
    }
    if !admin_only(&session) {
        return (StatusCode::FORBIDDEN, "Administrator access required.").into_response();
    }
    match crate::identity::admin_reset_password_from_browser(
        &state.database,
        &session,
        &form.user_id,
        &form.password,
    )
    .await
    {
        Ok(()) => mutation_redirect("/users"),
        Err(error) => mutation_error(error, "Could not reset user password."),
    }
}

pub(in crate::server) async fn assign_user_profile(
    State(state): State<AppState>,
    Extension(session): Extension<crate::web_session::Principal>,
    headers: HeaderMap,
    Form(form): Form<UserProfileForm>,
) -> Response {
    if !csrf_valid(&state, &session, &headers, &form.csrf) {
        return (StatusCode::FORBIDDEN, "Invalid request token.").into_response();
    }
    if !admin_only(&session) {
        return (StatusCode::FORBIDDEN, "Administrator access required.").into_response();
    }
    match crate::model_policy::ModelPolicyService::new(state.database.clone())
        .with_browser_admin_session(&session)
        .assign_profile(&form.user_id, &form.profile_id, &session.user_id)
        .await
    {
        Ok(()) => mutation_redirect("/users"),
        Err(error) => mutation_error(error, "Could not assign profile."),
    }
}

fn parse_profile_rate_tier(
    max_concurrent: Option<&str>,
    max_requests_per_minute: Option<&str>,
    max_tokens_per_second: Option<&str>,
) -> Option<crate::model_policy::ProfileRateTier> {
    fn one(value: Option<&str>, maximum: u32) -> Option<Option<u32>> {
        let Some(text) = value.map(str::trim).filter(|text| !text.is_empty()) else {
            return Some(None);
        };
        text.parse::<u32>()
            .ok()
            .filter(|value| (1..=maximum).contains(value))
            .map(Some)
    }
    Some(crate::model_policy::ProfileRateTier {
        max_concurrent: one(max_concurrent, crate::model_policy::MAX_PROFILE_CONCURRENT)?,
        max_requests_per_minute: one(
            max_requests_per_minute,
            crate::model_policy::MAX_PROFILE_REQUESTS_PER_MINUTE,
        )?,
        max_tokens_per_second: one(
            max_tokens_per_second,
            crate::model_policy::MAX_PROFILE_TOKENS_PER_SECOND,
        )?,
    })
}

pub(in crate::server) async fn create_profile(
    State(state): State<AppState>,
    Extension(session): Extension<crate::web_session::Principal>,
    headers: HeaderMap,
    Form(form): Form<ProfileCreateForm>,
) -> Response {
    if !csrf_valid(&state, &session, &headers, &form.csrf) {
        return (StatusCode::FORBIDDEN, "Invalid request token.").into_response();
    }
    if !admin_only(&session) {
        return (StatusCode::FORBIDDEN, "Administrator access required.").into_response();
    }
    let Some(rate_tier) = parse_profile_rate_tier(
        form.max_concurrent.as_deref(),
        form.max_requests_per_minute.as_deref(),
        form.max_tokens_per_second.as_deref(),
    ) else {
        return (StatusCode::BAD_REQUEST, "Rate ceiling is invalid.").into_response();
    };
    match crate::model_policy::ModelPolicyService::new(state.database.clone())
        .with_browser_admin_session(&session)
        .create_profile(
            &form.profile_id,
            &form.name,
            &form.default_effect,
            rate_tier,
            &session.user_id,
        )
        .await
    {
        Ok(()) => mutation_redirect("/profiles"),
        Err(error) => mutation_error(error, "Could not create profile."),
    }
}

pub(in crate::server) async fn update_profile(
    State(state): State<AppState>,
    Extension(session): Extension<crate::web_session::Principal>,
    headers: HeaderMap,
    Form(form): Form<ProfileUpdateForm>,
) -> Response {
    if !csrf_valid(&state, &session, &headers, &form.csrf) {
        return (StatusCode::FORBIDDEN, "Invalid request token.").into_response();
    }
    if !admin_only(&session) {
        return (StatusCode::FORBIDDEN, "Administrator access required.").into_response();
    }
    let Some(rate_tier) = parse_profile_rate_tier(
        form.max_concurrent.as_deref(),
        form.max_requests_per_minute.as_deref(),
        form.max_tokens_per_second.as_deref(),
    ) else {
        return (StatusCode::BAD_REQUEST, "Rate ceiling is invalid.").into_response();
    };
    match crate::model_policy::ModelPolicyService::new(state.database.clone())
        .with_browser_admin_session(&session)
        .update_profile(
            &form.profile_id,
            &form.name,
            &form.default_effect,
            rate_tier,
            form.version,
            &session.user_id,
        )
        .await
    {
        Ok(true) => mutation_redirect("/profiles"),
        Ok(false) => (
            StatusCode::CONFLICT,
            "Profile changed since this page loaded.",
        )
            .into_response(),
        Err(error) => mutation_error(error, "Could not update profile."),
    }
}

pub(in crate::server) async fn delete_profile(
    State(state): State<AppState>,
    Extension(session): Extension<crate::web_session::Principal>,
    headers: HeaderMap,
    Form(form): Form<ProfileDeleteForm>,
) -> Response {
    if !csrf_valid(&state, &session, &headers, &form.csrf) {
        return (StatusCode::FORBIDDEN, "Invalid request token.").into_response();
    }
    if !admin_only(&session) {
        return (StatusCode::FORBIDDEN, "Administrator access required.").into_response();
    }
    match crate::model_policy::ModelPolicyService::new(state.database.clone())
        .with_browser_admin_session(&session)
        .delete_profile(&form.profile_id, form.version, &session.user_id)
        .await
    {
        Ok(true) => mutation_redirect("/profiles"),
        Ok(false) => (
            StatusCode::CONFLICT,
            "Profile is assigned or changed since this page loaded.",
        )
            .into_response(),
        Err(error) => mutation_error(error, "Could not delete profile."),
    }
}

pub(in crate::server) async fn set_profile_rule(
    State(state): State<AppState>,
    Extension(session): Extension<crate::web_session::Principal>,
    headers: HeaderMap,
    Form(form): Form<ProfileRuleForm>,
) -> Response {
    if !csrf_valid(&state, &session, &headers, &form.csrf) {
        return (StatusCode::FORBIDDEN, "Invalid request token.").into_response();
    }
    if !admin_only(&session) {
        return (StatusCode::FORBIDDEN, "Administrator access required.").into_response();
    }
    match crate::model_policy::ModelPolicyService::new(state.database.clone())
        .with_browser_admin_session(&session)
        .set_profile_rule(
            &form.profile_id,
            &form.model_id,
            &form.effect,
            &session.user_id,
        )
        .await
    {
        Ok(()) => mutation_redirect("/profiles"),
        Err(error) => mutation_error(error, "Could not save model rule."),
    }
}

pub(in crate::server) async fn remove_profile_rule(
    State(state): State<AppState>,
    Extension(session): Extension<crate::web_session::Principal>,
    headers: HeaderMap,
    Form(form): Form<ProfileRuleDeleteForm>,
) -> Response {
    if !csrf_valid(&state, &session, &headers, &form.csrf) {
        return (StatusCode::FORBIDDEN, "Invalid request token.").into_response();
    }
    if !admin_only(&session) {
        return (StatusCode::FORBIDDEN, "Administrator access required.").into_response();
    }
    match crate::model_policy::ModelPolicyService::new(state.database.clone())
        .with_browser_admin_session(&session)
        .remove_profile_rule(&form.profile_id, &form.model_id, &session.user_id)
        .await
    {
        Ok(_) => mutation_redirect("/profiles"),
        Err(error) => mutation_error(error, "Could not remove profile rule."),
    }
}

pub(in crate::server) async fn set_profile_preference(
    State(state): State<AppState>,
    Extension(session): Extension<crate::web_session::Principal>,
    headers: HeaderMap,
    Form(form): Form<ProfilePreferForm>,
) -> Response {
    if !csrf_valid(&state, &session, &headers, &form.csrf) {
        return (StatusCode::FORBIDDEN, "Invalid request token.").into_response();
    }
    if !admin_only(&session) {
        return (StatusCode::FORBIDDEN, "Administrator access required.").into_response();
    }
    let model = (!form.model_id.trim().is_empty()).then_some(form.model_id.as_str());
    match crate::model_policy::ModelPolicyService::new(state.database.clone())
        .with_browser_admin_session(&session)
        .set_profile_preference(&form.profile_id, model, &session.user_id)
        .await
    {
        Ok(()) => mutation_redirect("/profiles"),
        Err(error) => mutation_error(error, "Could not save model recommendation."),
    }
}

pub(in crate::server) async fn set_user_override(
    State(state): State<AppState>,
    Extension(session): Extension<crate::web_session::Principal>,
    headers: HeaderMap,
    Form(form): Form<UserOverrideForm>,
) -> Response {
    if !csrf_valid(&state, &session, &headers, &form.csrf) {
        return (StatusCode::FORBIDDEN, "Invalid request token.").into_response();
    }
    if !admin_only(&session) {
        return (StatusCode::FORBIDDEN, "Administrator access required.").into_response();
    }
    match crate::model_policy::ModelPolicyService::new(state.database.clone())
        .with_browser_admin_session(&session)
        .set_user_override(
            &form.user_id,
            &form.model_id,
            &form.effect,
            &session.user_id,
        )
        .await
    {
        Ok(()) => mutation_redirect("/users"),
        Err(error) => mutation_error(error, "Could not save user model override."),
    }
}

pub(in crate::server) async fn remove_user_override(
    State(state): State<AppState>,
    Extension(session): Extension<crate::web_session::Principal>,
    headers: HeaderMap,
    Form(form): Form<UserOverrideRemoveForm>,
) -> Response {
    if !csrf_valid(&state, &session, &headers, &form.csrf) {
        return (StatusCode::FORBIDDEN, "Invalid request token.").into_response();
    }
    if !admin_only(&session) {
        return (StatusCode::FORBIDDEN, "Administrator access required.").into_response();
    }
    match crate::model_policy::ModelPolicyService::new(state.database.clone())
        .with_browser_admin_session(&session)
        .remove_user_override(&form.user_id, &form.model_id, &session.user_id)
        .await
    {
        Ok(_) => mutation_redirect("/users"),
        Err(error) => mutation_error(error, "Could not remove user override."),
    }
}

fn parse_optional_limit(value: &str) -> Result<Option<i64>, ()> {
    if value.trim().is_empty() {
        Ok(None)
    } else {
        value.parse::<i64>().map(Some).map_err(|_| ())
    }
}

pub(in crate::server::dashboard) struct PlansAdminData {
    pub details: Vec<crate::commercial_plan::CommercialPlanDetail>,
    pub assignments: Vec<crate::commercial_plan::PlanAssignment>,
    pub names: BTreeMap<String, String>,
    pub listing_flags: Option<BTreeMap<String, bool>>,
}

/// Load every plan detail, assignment, user name, and listing flag with a
/// constant number of database operations independent of the plan count.
pub(in crate::server::dashboard) async fn load_plans_admin_data(
    database: &crate::db::Database,
) -> Result<PlansAdminData, ()> {
    let service = crate::commercial_plan::CommercialPlanService::new(database.clone());
    let details = service.details().await.map_err(|_| ())?;
    let assignments = service.assignments().await.map_err(|_| ())?;
    let users = crate::identity::list_users(database)
        .await
        .map_err(|_| ())?;
    let names: BTreeMap<String, String> = users
        .into_iter()
        .map(|user| (user.id, user.username))
        .collect();
    let listing_flags = crate::public_site_content::plan_listing_flags(database)
        .await
        .ok();
    Ok(PlansAdminData {
        details,
        assignments,
        names,
        listing_flags,
    })
}

pub(in crate::server) async fn plans_page(
    State(state): State<AppState>,
    Extension(session): Extension<crate::web_session::Principal>,
    headers: HeaderMap,
) -> Response {
    if !admin_only(&session) {
        return (StatusCode::FORBIDDEN, "Administrator access required.").into_response();
    }
    let csrf = crate::web_session::csrf_cookie_value(&headers)
        .filter(|token| crate::web_session::verify_csrf(&session, token))
        .unwrap_or_default();
    let data = match load_plans_admin_data(&state.database).await {
        Ok(data) => data,
        Err(()) => return degraded("plan administration unavailable"),
    };
    let body = render_plans_admin(
        &data.details,
        &data.assignments,
        &data.names,
        &csrf,
        data.listing_flags.as_ref(),
    );
    dashboard_page_with_body(
        &state.server.dashboard_theme,
        "Plans",
        "plans",
        Some("24h".to_owned()),
        None,
        state.server.dashboard_refresh_interval_s,
        body,
        "",
    )
}

pub(in crate::server) async fn assign_user_plan(
    State(state): State<AppState>,
    Extension(session): Extension<crate::web_session::Principal>,
    headers: HeaderMap,
    Form(form): Form<UserPlanForm>,
) -> Response {
    if !csrf_valid(&state, &session, &headers, &form.csrf) {
        return (StatusCode::FORBIDDEN, "Invalid request token.").into_response();
    }
    if !admin_only(&session) {
        return (StatusCode::FORBIDDEN, "Administrator access required.").into_response();
    }
    let expected_version = match form.expected_version.as_deref() {
        Some(value) if !value.trim().is_empty() => match value.trim().parse::<i64>() {
            Ok(version) => Some(version),
            Err(_) => return bad_request("The expected version must be an integer."),
        },
        _ => None,
    };
    match crate::commercial_plan::CommercialPlanService::new(state.database.clone())
        .with_browser_admin_session(&session)
        .assign(
            &session.user_id,
            &form.user_id,
            &form.plan_id,
            expected_version,
        )
        .await
    {
        Ok(_) => mutation_redirect("/admin/plans"),
        Err(error) => mutation_error(error, "Could not assign the plan."),
    }
}

pub(in crate::server) async fn unassign_user_plan(
    State(state): State<AppState>,
    Extension(session): Extension<crate::web_session::Principal>,
    headers: HeaderMap,
    Form(form): Form<UserPlanUnassignForm>,
) -> Response {
    if !csrf_valid(&state, &session, &headers, &form.csrf) {
        return (StatusCode::FORBIDDEN, "Invalid request token.").into_response();
    }
    if !admin_only(&session) {
        return (StatusCode::FORBIDDEN, "Administrator access required.").into_response();
    }
    match crate::commercial_plan::CommercialPlanService::new(state.database.clone())
        .with_browser_admin_session(&session)
        .unassign(&session.user_id, &form.user_id)
        .await
    {
        Ok(_) => mutation_redirect("/admin/plans"),
        Err(error) => mutation_error(error, "Could not clear the plan."),
    }
}

pub(in crate::server) async fn set_user_budget(
    State(state): State<AppState>,
    Extension(session): Extension<crate::web_session::Principal>,
    headers: HeaderMap,
    Form(form): Form<UserBudgetForm>,
) -> Response {
    if !csrf_valid(&state, &session, &headers, &form.csrf) {
        return (StatusCode::FORBIDDEN, "Invalid request token.").into_response();
    }
    if !admin_only(&session) {
        return (StatusCode::FORBIDDEN, "Administrator access required.").into_response();
    }
    let limits = match (
        parse_optional_limit(&form.max_requests),
        parse_optional_limit(&form.max_tokens),
        parse_optional_limit(&form.max_microdollars),
        parse_optional_limit(&form.max_concurrent),
    ) {
        (Ok(requests), Ok(tokens), Ok(microdollars), Ok(concurrent)) => {
            crate::user_budget::BudgetLimits {
                requests,
                tokens,
                microdollars,
                concurrent,
                enforcement: crate::user_budget::BudgetEnforcement::Estimated,
            }
        }
        _ => return bad_request("Budget limits must be positive integers."),
    };
    let enforcement = match form.enforcement.as_deref().map(str::trim) {
        None | Some("") | Some("estimated") => crate::user_budget::BudgetEnforcement::Estimated,
        Some("hard") => crate::user_budget::BudgetEnforcement::Hard,
        Some(_) => return bad_request("Invalid budget enforcement mode."),
    };
    let limits = crate::user_budget::BudgetLimits {
        enforcement,
        ..limits
    };
    let Some(window) = crate::user_budget::BudgetWindow::parse(&form.window) else {
        return bad_request("Invalid budget window.");
    };
    let model_id = (!form.model_id.trim().is_empty()).then_some(form.model_id.as_str());
    match crate::user_budget::UserBudgetService::new(state.database.clone())
        .with_browser_admin_session(&session)
        .set_rule(&session.user_id, &form.user_id, model_id, window, limits)
        .await
    {
        Ok(()) => mutation_redirect("/users"),
        Err(error) => mutation_error(error, "Could not save budget rule."),
    }
}

fn parse_instance_limits(
    form: &InstanceBudgetForm,
) -> Result<crate::user_budget::BudgetLimits, &'static str> {
    let limits = match (
        parse_optional_limit(&form.max_requests),
        parse_optional_limit(&form.max_tokens),
        parse_optional_limit(&form.max_microdollars),
        parse_optional_limit(&form.max_concurrent),
    ) {
        (Ok(requests), Ok(tokens), Ok(microdollars), Ok(concurrent)) => {
            crate::user_budget::BudgetLimits {
                requests,
                tokens,
                microdollars,
                concurrent,
                enforcement: crate::user_budget::BudgetEnforcement::Estimated,
            }
        }
        _ => return Err("Budget limits must be positive integers."),
    };
    let enforcement = match form.enforcement.as_deref().map(str::trim) {
        None | Some("") | Some("estimated") => crate::user_budget::BudgetEnforcement::Estimated,
        Some("hard") => crate::user_budget::BudgetEnforcement::Hard,
        Some(_) => return Err("Invalid budget enforcement mode."),
    };
    Ok(crate::user_budget::BudgetLimits {
        enforcement,
        ..limits
    })
}

fn parse_instance_window(window: &str) -> Result<crate::user_budget::BudgetWindow, &'static str> {
    crate::user_budget::BudgetWindow::parse(window).ok_or("Invalid budget window.")
}

pub(in crate::server) async fn set_instance_budget(
    State(state): State<AppState>,
    Extension(session): Extension<crate::web_session::Principal>,
    headers: HeaderMap,
    Form(form): Form<InstanceBudgetForm>,
) -> Response {
    if !csrf_valid(&state, &session, &headers, &form.csrf) {
        return (StatusCode::FORBIDDEN, "Invalid request token.").into_response();
    }
    if !admin_only(&session) {
        return (StatusCode::FORBIDDEN, "Administrator access required.").into_response();
    }
    let limits = match parse_instance_limits(&form) {
        Ok(limits) => limits,
        Err(message) => return bad_request(message),
    };
    let window = match parse_instance_window(form.window.as_str()) {
        Ok(window) => window,
        Err(message) => return bad_request(message),
    };
    let model_id = (!form.model_id.trim().is_empty()).then_some(form.model_id.as_str());
    match crate::instance_budget::InstanceBudgetService::new(state.database.clone())
        .with_browser_admin_session(&session)
        .set_rule(&session.user_id, model_id, window, limits)
        .await
    {
        Ok(()) => mutation_redirect("/users"),
        Err(error) => mutation_error(error, "Could not save instance budget rule."),
    }
}

pub(in crate::server) async fn remove_instance_budget(
    State(state): State<AppState>,
    Extension(session): Extension<crate::web_session::Principal>,
    headers: HeaderMap,
    Form(form): Form<InstanceBudgetForm>,
) -> Response {
    if !csrf_valid(&state, &session, &headers, &form.csrf) {
        return (StatusCode::FORBIDDEN, "Invalid request token.").into_response();
    }
    if !admin_only(&session) {
        return (StatusCode::FORBIDDEN, "Administrator access required.").into_response();
    }
    let window = match parse_instance_window(form.window.as_str()) {
        Ok(window) => window,
        Err(message) => return bad_request(message),
    };
    let model_id = (!form.model_id.trim().is_empty()).then_some(form.model_id.as_str());
    match crate::instance_budget::InstanceBudgetService::new(state.database.clone())
        .with_browser_admin_session(&session)
        .remove_rule(&session.user_id, model_id, window)
        .await
    {
        Ok(_) => mutation_redirect("/users"),
        Err(error) => mutation_error(error, "Could not remove instance budget rule."),
    }
}

pub(in crate::server) async fn create_personal_token(
    State(state): State<AppState>,
    Extension(session): Extension<crate::web_session::Principal>,
    headers: HeaderMap,
    Form(form): Form<TokenCreateForm>,
) -> Response {
    if !csrf_valid(&state, &session, &headers, &form.csrf) {
        return (StatusCode::FORBIDDEN, "Invalid request token.").into_response();
    }
    match crate::identity::issue_personal_api_token_from_browser(
        &state.database,
        &session,
        &session.user_id,
        &form.label,
    )
    .await
    {
        Ok(credential) => {
            if member_public_surface(&state, &session) {
                let csrf = crate::web_session::csrf_cookie_value(&headers)
                    .filter(|token| crate::web_session::verify_csrf(&session, token))
                    .unwrap_or_default();
                let page = crate::server::member_surface::MemberPage {
                    title: "Save this credential now",
                    description: "This is your personal credential.",
                    body: crate::server::member_surface::credential_body(
                        &credential.token,
                        "/my-account",
                    ),
                    active: "account",
                    csrf: &csrf,
                    username: &session.username,
                };
                return crate::server::auth::public_session_html_response(
                    StatusCode::OK,
                    crate::server::member_surface::member_document(&state, &page).await,
                );
            }
            one_time_token_page(
                &credential.token,
                "/my-account",
                "This is your personal credential.",
                &state.server.dashboard_theme,
            )
        }
        Err(error) => mutation_error(error, "Could not create credential."),
    }
}

pub(in crate::server) async fn revoke_personal_token(
    State(state): State<AppState>,
    Extension(session): Extension<crate::web_session::Principal>,
    headers: HeaderMap,
    Form(form): Form<TokenRevokeForm>,
) -> Response {
    if !csrf_valid(&state, &session, &headers, &form.csrf) {
        return (StatusCode::FORBIDDEN, "Invalid request token.").into_response();
    }
    match crate::identity::revoke_user_credential_from_browser(
        &state.database,
        &session,
        &session.user_id,
        &form.credential_id,
    )
    .await
    {
        Ok(()) => mutation_redirect("/my-account"),
        Err(error) => mutation_error(error, "Could not revoke credential."),
    }
}

pub(in crate::server) async fn issue_admin_token(
    State(state): State<AppState>,
    Extension(session): Extension<crate::web_session::Principal>,
    headers: HeaderMap,
    Form(form): Form<AdminTokenForm>,
) -> Response {
    if !csrf_valid(&state, &session, &headers, &form.csrf) {
        return (StatusCode::FORBIDDEN, "Invalid request token.").into_response();
    }
    if !admin_only(&session) {
        return (StatusCode::FORBIDDEN, "Administrator access required.").into_response();
    }
    match crate::identity::issue_personal_api_token_from_browser(
        &state.database,
        &session,
        &form.user_id,
        &form.label,
    )
    .await
    {
        Ok(credential) => one_time_token_page(
            &credential.token,
            "/users",
            "The administrator issued this for the selected user.",
            &state.server.dashboard_theme,
        ),
        Err(error) => mutation_error(error, "Could not create credential."),
    }
}

pub(in crate::server) async fn revoke_user_tokens(
    State(state): State<AppState>,
    Extension(session): Extension<crate::web_session::Principal>,
    headers: HeaderMap,
    Form(form): Form<AdminRevokeTokensForm>,
) -> Response {
    if !csrf_valid(&state, &session, &headers, &form.csrf) {
        return (StatusCode::FORBIDDEN, "Invalid request token.").into_response();
    }
    if !admin_only(&session) {
        return (StatusCode::FORBIDDEN, "Administrator access required.").into_response();
    }
    match crate::identity::revoke_user_api_tokens_from_browser(
        &state.database,
        &session,
        &form.user_id,
    )
    .await
    {
        Ok(_) => mutation_redirect("/users"),
        Err(error) => mutation_error(error, "Could not revoke credentials."),
    }
}

pub(in crate::server) async fn set_upstream_default(
    State(state): State<AppState>,
    Extension(session): Extension<crate::web_session::Principal>,
    headers: HeaderMap,
    Form(form): Form<UpstreamDefaultForm>,
) -> Response {
    if !csrf_valid(&state, &session, &headers, &form.csrf) {
        return (StatusCode::FORBIDDEN, "Invalid request token.").into_response();
    }
    if !admin_only(&session) {
        return (StatusCode::FORBIDDEN, "Administrator access required.").into_response();
    }
    let Some(effect) = grant_effect(&form.effect, false) else {
        return bad_request("Instance grant must be allow or deny.");
    };
    match crate::personal_upstream::set_instance_grant(&state.database, &session.user_id, effect)
        .await
    {
        Ok(()) => mutation_redirect("/users"),
        Err(error) => upstream_failure(error),
    }
}

pub(in crate::server) async fn set_upstream_grant(
    State(state): State<AppState>,
    Extension(session): Extension<crate::web_session::Principal>,
    headers: HeaderMap,
    Form(form): Form<UpstreamGrantForm>,
) -> Response {
    if !csrf_valid(&state, &session, &headers, &form.csrf) {
        return (StatusCode::FORBIDDEN, "Invalid request token.").into_response();
    }
    if !admin_only(&session) {
        return (StatusCode::FORBIDDEN, "Administrator access required.").into_response();
    }
    let Some(effect) = grant_effect(&form.effect, true) else {
        return bad_request("User grant must be allow, deny, or inherit.");
    };
    match crate::personal_upstream::set_user_grant(
        &state.database,
        &session.user_id,
        &form.user_id,
        effect,
    )
    .await
    {
        Ok(()) => mutation_redirect("/users"),
        Err(error) => upstream_failure(error),
    }
}

pub(in crate::server) async fn add_upstream_account(
    State(state): State<AppState>,
    Extension(session): Extension<crate::web_session::Principal>,
    headers: HeaderMap,
    Form(form): Form<UpstreamAddForm>,
) -> Response {
    if !csrf_valid(&state, &session, &headers, &form.csrf) {
        return (StatusCode::FORBIDDEN, "Invalid request token.").into_response();
    }
    if !admin_only(&session) {
        return (StatusCode::FORBIDDEN, "Administrator access required.").into_response();
    }
    let Ok((config_path, env_path)) = upstream_paths(&state) else {
        return (
            StatusCode::SERVICE_UNAVAILABLE,
            "Server configuration path is unavailable.",
        )
            .into_response();
    };
    match crate::personal_upstream::add_personal_account(
        &state.database,
        crate::personal_upstream::PersonalAccountWrite {
            actor_id: &session.user_id,
            user_id: &form.user_id,
            provider_id: &form.provider,
            account_name: &form.name,
            secret: &form.secret,
            config_path: &config_path,
            env_path: &env_path,
            cluster_mode: state.server.cluster_mode(),
            require_self_service: false,
        },
    )
    .await
    {
        Ok(()) => mutation_redirect("/users"),
        Err(error) => upstream_failure(error),
    }
}

pub(in crate::server) async fn remove_upstream_account(
    State(state): State<AppState>,
    Extension(session): Extension<crate::web_session::Principal>,
    headers: HeaderMap,
    Form(form): Form<UpstreamRemoveForm>,
) -> Response {
    if !csrf_valid(&state, &session, &headers, &form.csrf) {
        return (StatusCode::FORBIDDEN, "Invalid request token.").into_response();
    }
    if !admin_only(&session) {
        return (StatusCode::FORBIDDEN, "Administrator access required.").into_response();
    }
    let Ok((config_path, env_path)) = upstream_paths(&state) else {
        return (
            StatusCode::SERVICE_UNAVAILABLE,
            "Server configuration path is unavailable.",
        )
            .into_response();
    };
    match crate::personal_upstream::remove_personal_account(
        &state.database,
        crate::personal_upstream::PersonalAccountWrite {
            actor_id: &session.user_id,
            user_id: &form.user_id,
            provider_id: &form.provider,
            account_name: &form.name,
            secret: "",
            config_path: &config_path,
            env_path: &env_path,
            cluster_mode: state.server.cluster_mode(),
            require_self_service: false,
        },
    )
    .await
    {
        Ok(()) => mutation_redirect("/users"),
        Err(error) => upstream_failure(error),
    }
}

pub(in crate::server) async fn add_member_upstream(
    State(state): State<AppState>,
    Extension(session): Extension<crate::web_session::Principal>,
    headers: HeaderMap,
    Form(form): Form<MemberUpstreamForm>,
) -> Response {
    if !csrf_valid(&state, &session, &headers, &form.csrf) {
        return (StatusCode::FORBIDDEN, "Invalid request token.").into_response();
    }
    let Ok((config_path, env_path)) = upstream_paths(&state) else {
        return (
            StatusCode::SERVICE_UNAVAILABLE,
            "Server configuration path is unavailable.",
        )
            .into_response();
    };
    match crate::personal_upstream::add_personal_account(
        &state.database,
        crate::personal_upstream::PersonalAccountWrite {
            actor_id: &session.user_id,
            user_id: &session.user_id,
            provider_id: &form.provider,
            account_name: &form.name,
            secret: &form.secret,
            config_path: &config_path,
            env_path: &env_path,
            cluster_mode: state.server.cluster_mode(),
            require_self_service: true,
        },
    )
    .await
    {
        Ok(()) => mutation_redirect("/my-account"),
        Err(error) => upstream_failure(error),
    }
}

pub(in crate::server) async fn remove_member_upstream(
    State(state): State<AppState>,
    Extension(session): Extension<crate::web_session::Principal>,
    headers: HeaderMap,
    Form(form): Form<MemberUpstreamRemoveForm>,
) -> Response {
    if !csrf_valid(&state, &session, &headers, &form.csrf) {
        return (StatusCode::FORBIDDEN, "Invalid request token.").into_response();
    }
    let Ok((config_path, env_path)) = upstream_paths(&state) else {
        return (
            StatusCode::SERVICE_UNAVAILABLE,
            "Server configuration path is unavailable.",
        )
            .into_response();
    };
    match crate::personal_upstream::remove_personal_account(
        &state.database,
        crate::personal_upstream::PersonalAccountWrite {
            actor_id: &session.user_id,
            user_id: &session.user_id,
            provider_id: &form.provider,
            account_name: &form.name,
            secret: "",
            config_path: &config_path,
            env_path: &env_path,
            cluster_mode: state.server.cluster_mode(),
            require_self_service: true,
        },
    )
    .await
    {
        Ok(()) => mutation_redirect("/my-account"),
        Err(error) => upstream_failure(error),
    }
}

fn grant_effect(value: &str, user_scope: bool) -> Option<crate::personal_upstream::GrantEffect> {
    let effect = crate::personal_upstream::GrantEffect::parse(value)?;
    if !user_scope && matches!(effect, crate::personal_upstream::GrantEffect::Inherit) {
        return None;
    }
    Some(effect)
}

fn upstream_paths(state: &AppState) -> Result<(std::path::PathBuf, std::path::PathBuf), ()> {
    let config_path = state
        .config_path()
        .map(std::path::Path::to_path_buf)
        .ok_or(())?;
    let env_path = crate::personal_upstream::personal_env_path(&config_path);
    Ok((config_path, env_path))
}

fn upstream_failure(error: crate::personal_upstream::PersonalUpstreamError) -> Response {
    use crate::personal_upstream::PersonalUpstreamError as Upstream;
    let (status, message) = match &error {
        Upstream::MultiInstanceMutationUnavailable => (
            StatusCode::CONFLICT,
            "Personal upstream mutation is unavailable in multi-instance mode; configuration is operator-owned.",
        ),
        Upstream::GrantDenied | Upstream::AdministratorRequired => (
            StatusCode::FORBIDDEN,
            "Personal upstream self-service is not granted.",
        ),
        Upstream::PublicationRestored => (
            StatusCode::BAD_REQUEST,
            "The personal account was not published.",
        ),
        Upstream::RepairRequired => (
            StatusCode::BAD_REQUEST,
            "The personal account needs operator repair.",
        ),
        Upstream::NameCollision => (
            StatusCode::BAD_REQUEST,
            "That account name is already in use.",
        ),
        Upstream::UnknownProvider => (StatusCode::BAD_REQUEST, "That provider is not available."),
        Upstream::SecretRejected => (StatusCode::BAD_REQUEST, "The upstream key was rejected."),
        Upstream::BindingNotFound => (
            StatusCode::BAD_REQUEST,
            "That personal account was not found.",
        ),
        Upstream::UserNotFound => (StatusCode::BAD_REQUEST, "That user was not found."),
        Upstream::Database(_) | Upstream::Configuration(_) => (
            StatusCode::BAD_REQUEST,
            "The personal upstream change was not saved.",
        ),
    };
    tracing::warn!(error = error.kind(), "personal upstream mutation failed");
    (status, message).into_response()
}

#[derive(Deserialize)]
pub(in crate::server) struct RegistrationSettingsForm {
    /// inherit, on, or off.
    verification: String,
    csrf: String,
}

/// GET /admin/registration
///
/// The page states the effective policy, what configuration decides it, and
/// what the operator owns. It renders no secret: the email summary carries a
/// host, a port, a TLS mode, and a sender, never the credential.
pub(in crate::server) async fn registration_page(
    State(state): State<AppState>,
    Extension(session): Extension<crate::web_session::Principal>,
    headers: HeaderMap,
) -> Response {
    if !admin_only(&session) {
        return (StatusCode::FORBIDDEN, "Administrator access required.").into_response();
    }
    let csrf = crate::web_session::csrf_cookie_value(&headers)
        .filter(|token| crate::web_session::verify_csrf(&session, token))
        .unwrap_or_default();
    let Some(service) = state.server.registration() else {
        let body = "<h2>Self-service registration</h2>\
                    <p>Registration is not mounted on this instance. It requires an \
                    operator-public deployment profile and <code>[registration].enabled = true</code> \
                    with a <code>registration.base_url</code>. Both are restart-required.</p>"
            .to_owned();
        return dashboard_page_with_body(
            &state.server.dashboard_theme,
            "Registration",
            "registration",
            Some("24h".to_owned()),
            None,
            state.server.dashboard_refresh_interval_s,
            body,
            "",
        );
    };
    let effective = service.effective_verification().await;
    let pending = service.pending_count().await.unwrap_or(0);
    let mail = service
        .email_summary()
        .map(str::to_owned)
        .unwrap_or_else(|| "not configured".to_owned());
    let body = format!(
        "<h2>Self-service registration</h2>\
         <p>Registration is mounted because the deployment profile is operator-public and \
         <code>[registration].enabled</code> is true. Links are built from \
         <code>{base}</code>, never from the request's Host header.</p>\
         <div class=\"table-scroll\" tabindex=\"0\" role=\"region\" aria-label=\"Self-service registration\">{DASHBOARD_TABLE_OPEN}<tbody>\
         <tr><th>Effective verification</th><td>{effective}</td></tr>\
         <tr><th>Configured baseline</th><td>{baseline}</td></tr>\
         <tr><th>Email</th><td>{mail}</td></tr>\
         <tr><th>Pending registrations</th><td>{pending}</td></tr>\
         </tbody></table></div>\
         <h3>Verification policy</h3>\
         <p>The stored override wins. Inherit uses the configured baseline \
         (<code>[registration].verification_required</code>). Turning verification on requires \
         a configured email section, because a link that cannot be sent would leave every \
         registration unfinished.</p>\
         <p class=\"status\">The stored override applies to the next registration: it is \
         read from the instance settings on every request. The configured baseline \
         (<code>[registration].verification_required</code>) is restart-required.</p>\
         <form method=\"post\" action=\"/admin/registration\">\
         <input type=\"hidden\" name=\"csrf\" value=\"{csrf}\">\
         <p><label>Mode \
         <select name=\"verification\">\
         <option value=\"inherit\">Inherit the configured baseline</option>\
         <option value=\"on\">Require verification</option>\
         <option value=\"off\">Create accounts immediately</option>\
         </select></label></p>\
         <p><button type=\"submit\">Save</button></p></form>",
        base = html_escape(service.base_url()),
        effective = if effective {
            "required"
        } else {
            "not required"
        },
        baseline = if service.configured_verification() {
            "required"
        } else {
            "not required"
        },
        mail = html_escape(&mail),
        pending = pending,
        csrf = html_escape(&csrf),
    );
    dashboard_page_with_body(
        &state.server.dashboard_theme,
        "Registration",
        "registration",
        Some("24h".to_owned()),
        None,
        state.server.dashboard_refresh_interval_s,
        body,
        "",
    )
}

/// POST /admin/registration
pub(in crate::server) async fn set_registration_settings(
    State(state): State<AppState>,
    Extension(session): Extension<crate::web_session::Principal>,
    headers: HeaderMap,
    Form(form): Form<RegistrationSettingsForm>,
) -> Response {
    if !csrf_valid(&state, &session, &headers, &form.csrf) {
        return (StatusCode::FORBIDDEN, "Invalid request token.").into_response();
    }
    if !admin_only(&session) {
        return (StatusCode::FORBIDDEN, "Administrator access required.").into_response();
    }
    let Some(service) = state.server.registration() else {
        return bad_request("Self-service registration is not mounted on this instance.");
    };
    let value = match form.verification.as_str() {
        "inherit" => None,
        "on" => Some(true),
        "off" => Some(false),
        _ => return bad_request("Invalid verification mode."),
    };
    if value == Some(true) && !service.mail_configured() {
        return bad_request(
            "Verification cannot be required while email is not configured: no link could be sent.",
        );
    }
    match service
        .set_verification_override(value, &session.user_id)
        .await
    {
        Ok(()) => mutation_redirect("/admin/registration"),
        Err(error) => mutation_error(error, "Could not save the registration setting."),
    }
}
