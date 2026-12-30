//! The operator's inbound credit-grant route.
//!
//! This is the only route in the tree whose caller is an external billing
//! service rather than a browser session, an agent credential, or the shared
//! inference key. Its authorization is the configured operator credential,
//! compared in constant time by the handler, and the router mounts the path at
//! all only when that credential is configured.
//!
//! Nothing here treats a redirect, a browser callback, or a client claim as
//! evidence of payment. Money becomes balance only for a bounded, well-formed
//! confirmation that arrives over this authenticated route, and every accepted
//! confirmation is idempotent on the operator's own payment reference.

use axum::{
    body::Bytes,
    extract::State,
    http::{HeaderMap, StatusCode},
    response::Response,
};

use super::{AppState, dashboard};

/// The single path the operator's billing service calls.
pub(super) const GRANT_PATH: &str = "/payments/credit";

fn refusal(status: StatusCode, detail: &str) -> Response {
    dashboard::json_response(status, serde_json::json!({ "detail": detail }))
}

/// Apply one authenticated credit confirmation.
///
/// The body is bounded by the route's body limit before it reaches this
/// function, the payload is parsed with unknown fields denied, and the amount
/// is validated against the configured ceiling before any posting. A refusal
/// names the category and never echoes a field.
pub(super) async fn credit_grant(
    State(state): State<AppState>,
    headers: HeaderMap,
    body: Bytes,
) -> Response {
    let presented = super::middleware::provided_api_key(&headers);
    if !crate::billing::payments::credential_matches_near(
        state.server.payments(),
        presented,
        state.config_path(),
    ) {
        state.record_security_event(
            crate::security_events::SecurityEventCode::PaymentGrantRejected,
            crate::security_events::SecurityEventOutcome::Denied,
            crate::security_events::SecurityPrincipalKind::OperatorService,
            None,
        );
        return refusal(
            StatusCode::UNAUTHORIZED,
            "Invalid or missing operator credential",
        );
    }
    let Ok(payload) = serde_json::from_slice::<crate::billing::payments::CreditGrantPayload>(&body)
    else {
        return refusal(StatusCode::BAD_REQUEST, "Malformed credit confirmation");
    };
    let ceiling = state.server.payments().max_amount_microdollars;
    match crate::billing::payments::apply_credit_grant(&state.database, payload, ceiling).await {
        Ok(crate::billing::payments::GrantOutcome::Applied {
            period_id,
            credited_microdollars,
        }) => dashboard::json_response(
            StatusCode::OK,
            serde_json::json!({
                "status": "applied",
                "period_id": period_id,
                "credited_microdollars": credited_microdollars,
            }),
        ),
        Ok(crate::billing::payments::GrantOutcome::Replayed) => {
            dashboard::json_response(StatusCode::OK, serde_json::json!({ "status": "replayed" }))
        }
        Err(crate::billing::BillingError::GrantConflict) => refusal(
            StatusCode::CONFLICT,
            "That reference was already credited for a different amount",
        ),
        Err(_) => refusal(
            StatusCode::BAD_REQUEST,
            "The credit confirmation was refused",
        ),
    }
}

#[cfg(test)]
mod tests {
    use super::GRANT_PATH;

    /// The router registers the literal `"/payments/credit"` because the route
    /// topology census reads the `.route(` argument, and the middleware guard
    /// compares against this constant. Both are load-bearing, so this pins them
    /// together: editing one without the other fails here or in the census.
    #[test]
    fn the_guard_path_is_the_registered_path() {
        assert_eq!(GRANT_PATH, "/payments/credit");
    }
}
