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
    let (revision, tariffs) = match crate::billing::tariff::list(&state.database).await {
        Ok(value) => value,
        Err(_) => return degraded("billing administration unavailable"),
    };
    let settlements = match crate::billing::delivery::list_settlements(&state.database, 200).await {
        Ok(value) => value,
        Err(_) => return degraded("billing administration unavailable"),
    };
    let counts = match crate::billing::delivery::delivery_counts(&state.database).await {
        Ok(value) => value,
        Err(_) => return degraded("billing administration unavailable"),
    };
    let unbillable = match crate::billing::delivery::unbillable_request_count(&state.database).await
    {
        Ok(value) => value,
        Err(_) => return degraded("billing administration unavailable"),
    };
    let body = render_billing_admin(revision, &tariffs, &settlements, counts, unbillable, &csrf);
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
