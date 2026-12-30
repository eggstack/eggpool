use super::*;

use axum::{
    Extension, Form,
    extract::{Path, State},
    http::HeaderMap,
    response::Redirect,
};
use serde::Deserialize;

#[derive(Debug, Deserialize)]
pub(in crate::server) struct BillingTariffForm {
    provider_id: String,
    model_id: String,
    input_price: String,
    output_price: String,
    cache_read_price: String,
    cache_write_price: String,
    free: Option<String>,
    csrf: String,
}

#[derive(Debug, Deserialize)]
pub(in crate::server) struct BillingRetryForm {
    csrf: String,
}

#[derive(Debug, Deserialize)]
pub(in crate::server) struct BillingGrantForm {
    account_id: String,
    plan_id: String,
    period_start: String,
    period_end: String,
    csrf: String,
}

#[derive(Debug, Deserialize)]
pub(in crate::server) struct BillingAdjustmentForm {
    account_id: String,
    bucket: String,
    amount_dollars: String,
    reason: Option<String>,
    csrf: String,
}

#[derive(Debug, Deserialize)]
pub(in crate::server) struct BillingTopupReenableForm {
    account_id: String,
    csrf: String,
}

#[derive(Debug, Deserialize)]
pub(in crate::server) struct MemberOverflowForm {
    enabled: Option<String>,
    csrf: String,
}

#[derive(Debug, Deserialize)]
pub(in crate::server) struct MemberSpendPreferenceForm {
    preference: String,
    minutes: Option<String>,
    custom_minutes: Option<String>,
    acknowledged: Option<String>,
    csrf: String,
}

#[derive(Debug, Deserialize)]
pub(in crate::server) struct MemberCheckoutForm {
    amount_dollars: Option<String>,
    plan_id: Option<String>,
    csrf: String,
}

#[derive(Debug, Deserialize)]
pub(in crate::server) struct MemberConsentForm {
    accepted: Option<String>,
    csrf: String,
}

#[derive(Debug, Deserialize)]
pub(in crate::server) struct MemberAutoTopupForm {
    enabled: Option<String>,
    amount_dollars: Option<String>,
    threshold_dollars: Option<String>,
    csrf: String,
}

/// The host component of a configured endpoint.
///
/// The operator sees which service is configured, not its path or query: a
/// rendered page is not an export, and an endpoint is never echoed whole. A
/// value that does not split into scheme and authority renders as configured
/// without a host rather than leaking the raw string.
fn endpoint_host(value: &str) -> String {
    let value = value.trim();
    let Some((_scheme, authority)) = value.split_once("://") else {
        return if value.is_empty() {
            "not configured".to_owned()
        } else {
            "configured".to_owned()
        };
    };
    let host = if let Some(ipv6) = authority.strip_prefix('[') {
        ipv6.split(']').next().unwrap_or_default()
    } else {
        authority
            .rsplit_once(':')
            .filter(|(_, port)| !port.is_empty() && port.bytes().all(|b| b.is_ascii_digit()))
            .map_or(authority, |(host, _)| host)
    };
    host.split('@').next_back().unwrap_or(host).to_owned()
}

fn payments_facts(config: &crate::config::PaymentsConfig) -> render::PaymentsAdminFacts {
    render::PaymentsAdminFacts {
        configured: config.is_configured(),
        checkout: config.checkout_configured(),
        grants: config.grants_configured(),
        topup: config.topup_configured(),
        default_amount_microdollars: config.default_amount_microdollars,
        max_amount_microdollars: config.max_amount_microdollars,
        auto_topup_threshold_microdollars: config.auto_topup_threshold_microdollars,
        checkout_host: endpoint_host(&config.checkout_base_url),
        topup_host: endpoint_host(&config.topup_url),
    }
}

/// Parse one whole-dollar amount typed by an operator or a member.
///
/// The surface collects dollars because a person thinks in them; the ledger
/// stores integer microdollars. The conversion refuses a fraction, a sign, or
/// a value outside the representable range instead of rounding one.
fn parse_dollars(value: &str) -> Option<i64> {
    let dollars = value.trim().parse::<i64>().ok()?;
    crate::billing::ledger::dollars_to_microdollars(dollars).ok()
}

/// Parse one non-negative whole-dollar threshold typed by a member.
///
/// Zero is accepted because the account setting and configuration allow it.
fn parse_threshold_dollars(value: &str) -> Option<i64> {
    let dollars = value.trim().parse::<i64>().ok()?;
    crate::billing::ledger::threshold_dollars_to_microdollars(dollars).ok()
}

/// Parse one signed whole-dollar adjustment typed by an operator.
fn parse_adjustment_dollars(value: &str) -> Option<i64> {
    let dollars = value.trim().parse::<i64>().ok()?;
    crate::billing::ledger::adjustment_dollars_to_microdollars(dollars).ok()
}

fn bad_form(message: &'static str) -> Response {
    (StatusCode::BAD_REQUEST, message).into_response()
}

fn refusal(error: crate::billing::BillingError, fallback: &'static str) -> Response {
    match error {
        crate::billing::BillingError::BalanceFloor => (
            StatusCode::CONFLICT,
            "That adjustment would take the bucket below zero; nothing was posted.",
        )
            .into_response(),
        crate::billing::BillingError::PeriodAlreadyOpen => (
            StatusCode::CONFLICT,
            "That account already has an open plan period; nothing was posted.",
        )
            .into_response(),
        crate::billing::BillingError::GrantConflict => (
            StatusCode::CONFLICT,
            "That payment reference is already credited for a different amount.",
        )
            .into_response(),
        crate::billing::BillingError::ConsentRequired => (
            StatusCode::CONFLICT,
            "Automatic top-up needs a recorded acceptance of the current terms.",
        )
            .into_response(),
        crate::billing::BillingError::PaymentsUnavailable => (
            StatusCode::CONFLICT,
            "The payment boundary is not configured on this instance.",
        )
            .into_response(),
        crate::billing::BillingError::UnknownAccountOrPlan => {
            (StatusCode::NOT_FOUND, "Unknown account or plan.").into_response()
        }
        _ => (StatusCode::BAD_REQUEST, fallback).into_response(),
    }
}

pub(in crate::server) async fn billing_page(
    State(state): State<AppState>,
    Extension(session): Extension<crate::web_session::Principal>,
    headers: HeaderMap,
) -> Response {
    if !admin::admin_only(&session) {
        return (StatusCode::FORBIDDEN, "Administrator access required.").into_response();
    }
    let csrf = crate::web_session::csrf_cookie_value(&headers)
        .filter(|token| crate::web_session::verify_csrf(&session, token))
        .unwrap_or_default();
    let (revision, stored_tariffs) = match crate::billing::tariff::list(&state.database).await {
        Ok(value) => value,
        Err(_) => return degraded("billing administration unavailable"),
    };
    let lease = match state.runtime.acquire().await {
        Ok(lease) => lease,
        Err(_) => return degraded("runtime unavailable"),
    };
    let catalog_pairs = lease
        .generation()
        .inference()
        .router_handle()
        .catalog_snapshot()
        .provider_model_keys;
    let tariffs = crate::billing::tariff::listing_rows(&stored_tariffs, &catalog_pairs);
    let settlements = match crate::billing::delivery::list_settlements(&state.database, 200).await {
        Ok(value) => value,
        Err(_) => return degraded("billing administration unavailable"),
    };
    let summary = crate::billing::summary::load_summary(&state.database)
        .await
        .ok();
    let balances = match crate::billing::ledger::balances(&state.database, 200).await {
        Ok(value) => value,
        Err(_) => return degraded("billing administration unavailable"),
    };
    let topups = match crate::billing::payments::topup_admin_rows(&state.database, 200).await {
        Ok(value) => value,
        Err(_) => return degraded("billing administration unavailable"),
    };
    let facts = payments_facts(state.server.payments());
    let body = render::render_billing_admin(render::BillingAdminInputs {
        revision,
        tariffs: &tariffs,
        settlements: &settlements,
        summary: summary.as_ref(),
        balances: &balances,
        topups: &topups,
        accounting_enabled: state.server.accounting_enabled(),
        payments: &facts,
        csrf: &csrf,
    });
    dashboard_page_with_body(
        &state.server.dashboard_theme,
        "Billing",
        "billing",
        Some("24h".to_owned()),
        None,
        state.server.dashboard_refresh_interval_s,
        body,
        "",
    )
}

pub(in crate::server) async fn set_billing_tariff(
    State(state): State<AppState>,
    Extension(session): Extension<crate::web_session::Principal>,
    headers: HeaderMap,
    Form(form): Form<BillingTariffForm>,
) -> Response {
    if !admin::csrf_valid(&state, &session, &headers, &form.csrf) {
        return (StatusCode::FORBIDDEN, "Invalid request token.").into_response();
    }
    if !admin::admin_only(&session) {
        return (StatusCode::FORBIDDEN, "Administrator access required.").into_response();
    }
    let parse_price = |value: &str| value.trim().parse::<i64>().ok();
    let (Some(input_price), Some(output_price), Some(cache_read_price), Some(cache_write_price)) = (
        parse_price(&form.input_price),
        parse_price(&form.output_price),
        parse_price(&form.cache_read_price),
        parse_price(&form.cache_write_price),
    ) else {
        return (
            StatusCode::BAD_REQUEST,
            "Prices must be non-negative integers.",
        )
            .into_response();
    };
    let free = match form.free.as_deref() {
        None => false,
        Some("on" | "true" | "1") => true,
        Some("false" | "0") => false,
        Some(_) => return (StatusCode::BAD_REQUEST, "Invalid free marker.").into_response(),
    };
    let price = crate::billing::tariff::TariffPrice {
        provider_id: form.provider_id,
        model_id: form.model_id,
        input_price,
        output_price,
        cache_read_price,
        cache_write_price,
        free,
    };
    match crate::billing::tariff::set_path(&state.database, price, &session.user_id).await {
        Ok(_) => Redirect::to("/admin/billing").into_response(),
        Err(error) => {
            tracing::warn!(error = %error, "billing tariff update failed");
            (
                StatusCode::BAD_REQUEST,
                "Could not update the billing tariff.",
            )
                .into_response()
        }
    }
}

pub(in crate::server) async fn retry_billing_settlement(
    State(state): State<AppState>,
    Extension(session): Extension<crate::web_session::Principal>,
    headers: HeaderMap,
    Path(settlement_id): Path<String>,
    Form(form): Form<BillingRetryForm>,
) -> Response {
    if !admin::csrf_valid(&state, &session, &headers, &form.csrf) {
        return (StatusCode::FORBIDDEN, "Invalid request token.").into_response();
    }
    if !admin::admin_only(&session) {
        return (StatusCode::FORBIDDEN, "Administrator access required.").into_response();
    }
    match crate::billing::delivery::retry(&state.database, &settlement_id, &session.user_id).await {
        Ok(crate::billing::delivery::RetryOutcome::Reopened) => {
            Redirect::to("/admin/billing").into_response()
        }
        Ok(crate::billing::delivery::RetryOutcome::NotFound) => {
            (StatusCode::NOT_FOUND, "Settlement not found.").into_response()
        }
        Ok(crate::billing::delivery::RetryOutcome::NotFailed) => (
            StatusCode::CONFLICT,
            "That settlement is not in a failed state; nothing was re-sent.",
        )
            .into_response(),
        Err(_) => degraded("billing settlement retry unavailable"),
    }
}

/// Open one plan period for a member and post its frozen grant.
///
/// The amount is not an operator field: it comes from the plan's stored quota,
/// so an operator grants what the plan promises rather than what they type.
pub(in crate::server) async fn grant_account_allowance(
    State(state): State<AppState>,
    Extension(session): Extension<crate::web_session::Principal>,
    headers: HeaderMap,
    Form(form): Form<BillingGrantForm>,
) -> Response {
    if !admin::csrf_valid(&state, &session, &headers, &form.csrf) {
        return (StatusCode::FORBIDDEN, "Invalid request token.").into_response();
    }
    if !admin::admin_only(&session) {
        return (StatusCode::FORBIDDEN, "Administrator access required.").into_response();
    }
    let account_id = form.account_id.trim().to_owned();
    let plan_id = form.plan_id.trim().to_owned();
    let period_start = form.period_start.trim().to_owned();
    let period_end = form.period_end.trim().to_owned();
    match crate::billing::ledger::open_plan_period(
        &state.database,
        crate::billing::ledger::PlanGrantRequest {
            account_id: &account_id,
            plan_id: &plan_id,
            actor: &session.user_id,
            period_start: &period_start,
            period_end: &period_end,
            rail_reference: None,
            rail_amount_microdollars: None,
        },
    )
    .await
    {
        Ok(_) => Redirect::to("/admin/billing").into_response(),
        Err(crate::billing::BillingError::InvalidAmount) => bad_form(
            "The plan has no resolvable allowance; set its allowance or multiplier on /admin/plans before opening a period.",
        ),
        Err(error) => refusal(error, "Could not open that plan period."),
    }
}

/// Post one audited manual adjustment. A negative amount may not take a bucket
/// below zero, and the refusal is typed so an operator learns why.
pub(in crate::server) async fn adjust_account_balance(
    State(state): State<AppState>,
    Extension(session): Extension<crate::web_session::Principal>,
    headers: HeaderMap,
    Form(form): Form<BillingAdjustmentForm>,
) -> Response {
    if !admin::csrf_valid(&state, &session, &headers, &form.csrf) {
        return (StatusCode::FORBIDDEN, "Invalid request token.").into_response();
    }
    if !admin::admin_only(&session) {
        return (StatusCode::FORBIDDEN, "Administrator access required.").into_response();
    }
    let bucket = match form.bucket.trim() {
        "prepaid" => crate::billing::ledger::Bucket::Prepaid,
        "plan_allowance" => crate::billing::ledger::Bucket::PlanAllowance,
        _ => return bad_form("Unknown bucket."),
    };
    let Some(amount) = parse_adjustment_dollars(&form.amount_dollars) else {
        return bad_form("The amount must be a nonzero whole dollar figure.");
    };
    let reason = form.reason.as_deref().unwrap_or_default();
    match crate::billing::ledger::apply_adjustment(
        &state.database,
        form.account_id.trim(),
        bucket,
        amount,
        &session.user_id,
        reason,
    )
    .await
    {
        Ok(()) => Redirect::to("/admin/billing").into_response(),
        Err(error) => refusal(error, "Could not post that adjustment."),
    }
}

/// Re-enable automatic top-up after an operator has addressed the failure.
///
/// The member's consent must still be current, so this cannot be used to
/// charge someone who never agreed to the current terms.
pub(in crate::server) async fn reenable_account_topup(
    State(state): State<AppState>,
    Extension(session): Extension<crate::web_session::Principal>,
    headers: HeaderMap,
    Form(form): Form<BillingTopupReenableForm>,
) -> Response {
    if !admin::csrf_valid(&state, &session, &headers, &form.csrf) {
        return (StatusCode::FORBIDDEN, "Invalid request token.").into_response();
    }
    if !admin::admin_only(&session) {
        return (StatusCode::FORBIDDEN, "Administrator access required.").into_response();
    }
    match crate::billing::payments::reenable_auto_topup(
        &state.database,
        form.account_id.trim(),
        &session.user_id,
    )
    .await
    {
        Ok(()) => Redirect::to("/admin/billing").into_response(),
        Err(error) => refusal(error, "Could not re-enable automatic top-up."),
    }
}

fn unix_now() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|elapsed| i64::try_from(elapsed.as_secs()).unwrap_or(i64::MAX))
        .unwrap_or_default()
}

fn checkbox(value: Option<&str>) -> bool {
    matches!(value, Some("on" | "true" | "1"))
}

/// Build the member's own money section for the account page.
///
/// Returns an empty string when accounting is off, so an instance that does
/// not run a ledger renders no control it cannot honour. Every read is scoped
/// to the session's own account.
pub(super) async fn member_billing_panel(
    state: &AppState,
    user_id: &str,
    csrf: &str,
    vocabulary: MemberVocabulary,
) -> Result<String, &'static str> {
    if !state.server.accounting_enabled() {
        return Ok(String::new());
    }
    let balance = crate::billing::ledger::member_balance(&state.database, user_id)
        .await
        .map_err(|_| "balance unavailable")?;
    let preference = crate::billing::ledger::BillingService::new(state.database.clone())
        .spend_preference(user_id)
        .await
        .map_err(|_| "balance unavailable")?;
    let consent_current = crate::billing::payments::member_consent(&state.database, user_id)
        .await
        .map_err(|_| "balance unavailable")?;
    let history = crate::billing::ledger::posting_history(&state.database, user_id, 20)
        .await
        .map_err(|_| "balance unavailable")?;
    let plans = crate::commercial_plan::CommercialPlanService::new(state.database.clone())
        .list()
        .await
        .map_err(|_| "balance unavailable")?;
    let facts = payments_facts(state.server.payments());
    Ok(render::render_member_billing(
        render::MemberBillingInputs {
            balance: &balance,
            preference: &preference,
            consent_current,
            history: &history,
            plans: &plans,
            payments: &facts,
            csrf,
        },
        vocabulary,
    ))
}

/// The overflow toggle is the member's own decision (ADR-0015 decision 2).
///
/// The account always comes from the session: there is no account field on the
/// form, so a body cannot name another member's ledger.
pub(in crate::server) async fn set_member_overflow(
    State(state): State<AppState>,
    Extension(session): Extension<crate::web_session::Principal>,
    headers: HeaderMap,
    Form(form): Form<MemberOverflowForm>,
) -> Response {
    if !admin::csrf_valid(&state, &session, &headers, &form.csrf) {
        return (StatusCode::FORBIDDEN, "Invalid request token.").into_response();
    }
    if session.role != "member" {
        return (StatusCode::FORBIDDEN, "Member access required.").into_response();
    }
    let enabled = checkbox(form.enabled.as_deref());
    match crate::billing::ledger::set_overflow(
        &state.database,
        &session.user_id,
        enabled,
        &session.user_id,
    )
    .await
    {
        Ok(()) => Redirect::to("/my-account").into_response(),
        Err(_) => degraded("balance settings unavailable"),
    }
}

/// Save the caller's own spend preference through the billing ledger's single writer.
pub(in crate::server) async fn set_member_spend_preference(
    State(state): State<AppState>,
    Extension(session): Extension<crate::web_session::Principal>,
    headers: HeaderMap,
    Form(form): Form<MemberSpendPreferenceForm>,
) -> Response {
    if !admin::csrf_valid(&state, &session, &headers, &form.csrf) {
        return (StatusCode::FORBIDDEN, "Invalid request token.").into_response();
    }
    if session.role != "member" {
        return (StatusCode::FORBIDDEN, "Member access required.").into_response();
    }
    let Some(preference) = crate::billing::ledger::SpendPreference::parse(&form.preference) else {
        return bad_form("Choose a valid spending preference.");
    };
    let custom_minutes = form
        .custom_minutes
        .as_deref()
        .map(str::trim)
        .filter(|value| !value.is_empty());
    let minutes = if let Some(value) = custom_minutes {
        let Ok(minutes) = value.parse::<u32>() else {
            return bad_form("Custom duration must be between 1 and 1440 minutes.");
        };
        if !(1..=1440).contains(&minutes) {
            return bad_form("Custom duration must be between 1 and 1440 minutes.");
        }
        Some(minutes)
    } else {
        match form
            .minutes
            .as_deref()
            .map(str::trim)
            .filter(|value| !value.is_empty())
        {
            None => None,
            Some("5") => Some(5),
            Some("15") => Some(15),
            Some("30") => Some(30),
            Some("60") => Some(60),
            Some(_) => return bad_form("Choose a preset or enter a custom duration."),
        }
    };
    let acknowledged = checkbox(form.acknowledged.as_deref());
    if preference == crate::billing::ledger::SpendPreference::PrepaidFirst && !acknowledged {
        return bad_form("Acknowledge the prepaid price warning before enabling prepaid-first.");
    }
    match crate::billing::ledger::BillingService::new(state.database.clone())
        .set_spend_preference(
            &session.user_id,
            &session.user_id,
            preference,
            minutes,
            acknowledged,
        )
        .await
    {
        Ok(_) => Redirect::to("/my-account").into_response(),
        Err(crate::billing::BillingError::ConsentRequired) => {
            bad_form("Acknowledge the prepaid price warning before enabling prepaid-first.")
        }
        Err(crate::billing::BillingError::InvalidAmount) => {
            bad_form("The preference or burst duration is invalid.")
        }
        Err(_) => degraded("balance settings unavailable"),
    }
}

/// Redirect the member's browser to the operator's checkout for a top-up.
///
/// Nothing is stored and no balance moves: the signed link carries the account,
/// the purpose, the amount, and a short expiry, and the money arrives only
/// through the authenticated credit confirmation.
pub(in crate::server) async fn member_topup_checkout(
    State(state): State<AppState>,
    Extension(session): Extension<crate::web_session::Principal>,
    headers: HeaderMap,
    Form(form): Form<MemberCheckoutForm>,
) -> Response {
    if !admin::csrf_valid(&state, &session, &headers, &form.csrf) {
        return (StatusCode::FORBIDDEN, "Invalid request token.").into_response();
    }
    if session.role != "member" {
        return (StatusCode::FORBIDDEN, "Member access required.").into_response();
    }
    let Some(amount) = form.amount_dollars.as_deref().and_then(parse_dollars) else {
        return bad_form("The amount must be a whole dollar figure.");
    };
    if amount <= 0 {
        return bad_form("The amount must be a whole dollar figure.");
    }
    match crate::billing::payments::checkout_url_near(
        state.server.payments(),
        &session.user_id,
        crate::billing::payments::CheckoutPurpose::Topup,
        "",
        amount,
        unix_now(),
        state.config_path(),
    ) {
        Ok(url) => Redirect::to(url.as_str()).into_response(),
        Err(error) => refusal(error, "Could not start a checkout."),
    }
}

/// Redirect the member's browser to the operator's checkout for a plan.
///
/// The amount comes from the stored plan, never from the form, so a crafted
/// body cannot name a price the operator did not set.
pub(in crate::server) async fn member_plan_checkout(
    State(state): State<AppState>,
    Extension(session): Extension<crate::web_session::Principal>,
    headers: HeaderMap,
    Form(form): Form<MemberCheckoutForm>,
) -> Response {
    if !admin::csrf_valid(&state, &session, &headers, &form.csrf) {
        return (StatusCode::FORBIDDEN, "Invalid request token.").into_response();
    }
    if session.role != "member" {
        return (StatusCode::FORBIDDEN, "Member access required.").into_response();
    }
    let Some(plan_id) = form
        .plan_id
        .as_deref()
        .map(str::trim)
        .filter(|id| !id.is_empty())
    else {
        return bad_form("Choose a plan to purchase.");
    };
    let plans = match crate::commercial_plan::CommercialPlanService::new(state.database.clone())
        .list()
        .await
    {
        Ok(plans) => plans,
        Err(_) => return degraded("plan catalogue unavailable"),
    };
    let Some(plan) = plans.iter().find(|plan| plan.id == plan_id) else {
        return (StatusCode::NOT_FOUND, "Unknown plan.").into_response();
    };
    if plan.price_microdollars <= 0 {
        return bad_form("That plan has no price to purchase.");
    }
    match crate::billing::payments::checkout_url_near(
        state.server.payments(),
        &session.user_id,
        crate::billing::payments::CheckoutPurpose::Plan,
        &plan.id,
        plan.price_microdollars,
        unix_now(),
        state.config_path(),
    ) {
        Ok(url) => Redirect::to(url.as_str()).into_response(),
        Err(error) => refusal(error, "Could not start a checkout."),
    }
}

/// Record the member's acceptance of the rendered terms version.
pub(in crate::server) async fn member_consent_submit(
    State(state): State<AppState>,
    Extension(session): Extension<crate::web_session::Principal>,
    headers: HeaderMap,
    Form(form): Form<MemberConsentForm>,
) -> Response {
    if !admin::csrf_valid(&state, &session, &headers, &form.csrf) {
        return (StatusCode::FORBIDDEN, "Invalid request token.").into_response();
    }
    if session.role != "member" {
        return (StatusCode::FORBIDDEN, "Member access required.").into_response();
    }
    if !checkbox(form.accepted.as_deref()) {
        return bad_form("Accept the terms to record consent.");
    }
    match crate::billing::payments::record_consent(
        &state.database,
        &session.user_id,
        &session.user_id,
        "member accepted the payment terms",
    )
    .await
    {
        Ok(()) => Redirect::to("/my-account").into_response(),
        Err(_) => degraded("consent could not be recorded"),
    }
}

/// Save the member's automatic top-up preference.
///
/// Enabling is refused without a current consent row, and the amount and
/// threshold are bounded by the configured ceiling here and again in the
/// ledger, so neither a crafted form nor a stale page can set a charge outside
/// the operator's bounds.
pub(in crate::server) async fn member_auto_topup(
    State(state): State<AppState>,
    Extension(session): Extension<crate::web_session::Principal>,
    headers: HeaderMap,
    Form(form): Form<MemberAutoTopupForm>,
) -> Response {
    if !admin::csrf_valid(&state, &session, &headers, &form.csrf) {
        return (StatusCode::FORBIDDEN, "Invalid request token.").into_response();
    }
    if session.role != "member" {
        return (StatusCode::FORBIDDEN, "Member access required.").into_response();
    }
    let amount = match form
        .amount_dollars
        .as_deref()
        .map(str::trim)
        .filter(|value| !value.is_empty())
    {
        Some(value) => match parse_dollars(value) {
            Some(microdollars) => Some(microdollars),
            None => return bad_form("The top-up amount must be a whole dollar figure."),
        },
        None => None,
    };
    let threshold = match form
        .threshold_dollars
        .as_deref()
        .map(str::trim)
        .filter(|value| !value.is_empty())
    {
        Some(value) => match parse_threshold_dollars(value) {
            Some(microdollars) => Some(microdollars),
            None => return bad_form("The threshold must be a whole dollar figure."),
        },
        None => None,
    };
    let enabled = checkbox(form.enabled.as_deref());
    match crate::billing::payments::set_auto_topup(
        &state.database,
        &session.user_id,
        enabled,
        amount,
        threshold,
        state.server.payments().max_amount_microdollars,
        &session.user_id,
    )
    .await
    {
        Ok(()) => Redirect::to("/my-account").into_response(),
        Err(error) => refusal(error, "Could not save the automatic top-up setting."),
    }
}
