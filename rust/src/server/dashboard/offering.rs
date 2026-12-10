use super::*;

use axum::{
    Extension, Form,
    extract::State,
    http::{HeaderMap, StatusCode},
    response::{IntoResponse, Response},
};
use serde::Deserialize;

/// The console's form for the declared public model offering.
///
/// One form shape carries every mutation, so the browser posts the same
/// fields whichever action it takes: the action names the mutation, the
/// model identifier names the model it applies to, and the order names the
/// whole declaration.
#[derive(Deserialize)]
pub(in crate::server) struct OfferingForm {
    action: String,
    model_id: Option<String>,
    order: Option<String>,
    csrf: String,
}

/// The number of served models the offering editor lists.
///
/// The offering itself is bounded far below this, so the bound only keeps a
/// very large instance from rendering an unbounded operator page. A truncated
/// list is stated on the page rather than silently shortened.
const OFFERING_EDITOR_MODEL_LIMIT: usize = 500;

/// The console's view of the declaration and the servable projection.
struct OfferingView {
    declared: Vec<String>,
    models: Vec<OfferingModel>,
    disagreements: Vec<String>,
    servable_total: usize,
}

/// Read the declaration, the servable projection, and the two together.
async fn offering_view(state: &AppState) -> Option<OfferingView> {
    let lease = state.runtime.acquire().await.ok()?;
    let inference = lease.generation().inference();
    let policy = inference.routing_policy_snapshot().await.ok()?;
    let servable = inference.servable_model_ids(&policy, None);
    let offering = crate::public_offering::read_published(&state.database, &servable)
        .await
        .ok()?;
    let catalog = crate::db::repositories::CatalogRepository::new(&state.database)
        .list_models()
        .await
        .ok()?;
    let names = catalog
        .iter()
        .map(|model| (model.model_id.as_str(), model.display_name.clone()))
        .collect::<std::collections::BTreeMap<_, _>>();
    let declared = offering
        .declared_model_ids
        .iter()
        .map(String::as_str)
        .collect::<std::collections::BTreeSet<_>>();
    let published = offering
        .published_model_ids
        .iter()
        .map(String::as_str)
        .collect::<std::collections::BTreeSet<_>>();
    let models = servable
        .iter()
        .take(OFFERING_EDITOR_MODEL_LIMIT)
        .map(|model_id| OfferingModel {
            model_id: model_id.clone(),
            display_name: names
                .get(model_id.as_str())
                .cloned()
                .flatten()
                .unwrap_or_default(),
            declared: declared.contains(model_id.as_str()),
            published: published.contains(model_id.as_str()),
        })
        .collect();
    Some(OfferingView {
        declared: offering.declared_model_ids,
        models,
        disagreements: offering.disagreements,
        servable_total: servable.len(),
    })
}

/// GET /admin/site/offering
pub(in crate::server) async fn offering_page(
    State(state): State<AppState>,
    Extension(session): Extension<crate::web_session::Principal>,
    headers: HeaderMap,
) -> Response {
    if !super::admin::admin_only(&session) {
        return (StatusCode::FORBIDDEN, "Administrator access required.").into_response();
    }
    let csrf = crate::web_session::csrf_cookie_value(&headers)
        .filter(|token| crate::web_session::verify_csrf(&session, token))
        .unwrap_or_default();
    let Some(view) = offering_view(&state).await else {
        return degraded("public model offering unavailable");
    };
    let body = render_offering_admin(
        &view.declared,
        &view.models,
        &view.disagreements,
        view.servable_total,
        &csrf,
    );
    dashboard_page_with_body(
        &state.server.dashboard_theme,
        "Public model offering",
        "site",
        Some("24h".to_owned()),
        None,
        state.server.dashboard_refresh_interval_s,
        body,
        "",
    )
}

/// POST /admin/site/offering
pub(in crate::server) async fn set_offering(
    State(state): State<AppState>,
    Extension(session): Extension<crate::web_session::Principal>,
    headers: HeaderMap,
    Form(form): Form<OfferingForm>,
) -> Response {
    if !super::admin::csrf_valid(&state, &session, &headers, &form.csrf) {
        return (StatusCode::FORBIDDEN, "Invalid request token.").into_response();
    }
    if !super::admin::admin_only(&session) {
        return (StatusCode::FORBIDDEN, "Administrator access required.").into_response();
    }
    let Some(servable) = servable_model_ids(&state).await else {
        return super::admin::mutation_error(
            "the routing policy snapshot is unavailable",
            "Could not read the models this instance serves.",
        );
    };
    let outcome = match form.action.as_str() {
        "add" => {
            let Some(model_id) = form
                .model_id
                .as_deref()
                .map(str::trim)
                .filter(|id| !id.is_empty())
            else {
                return super::admin::bad_request("No model was named.");
            };
            crate::public_offering::add_model(&state.database, &session.user_id, model_id).await
        }
        "remove" => {
            let Some(model_id) = form
                .model_id
                .as_deref()
                .map(str::trim)
                .filter(|id| !id.is_empty())
            else {
                return super::admin::bad_request("No model was named.");
            };
            crate::public_offering::remove_model(&state.database, &session.user_id, model_id).await
        }
        "order" => {
            let order = form
                .order
                .as_deref()
                .unwrap_or_default()
                .split(',')
                .map(str::trim)
                .filter(|id| !id.is_empty())
                .map(str::to_owned)
                .collect::<Vec<_>>();
            crate::public_offering::set_order(&state.database, &session.user_id, &order).await
        }
        "bootstrap" => {
            crate::public_offering::add_all_served(&state.database, &session.user_id, &servable)
                .await
        }
        _ => return super::admin::bad_request("Unknown offering action."),
    };
    match outcome {
        Ok(()) => super::admin::mutation_redirect("/admin/site/offering"),
        Err(error) => super::admin::mutation_error(error, "Could not save the public offering."),
    }
}

/// The models this instance can currently serve, as the routing owner sees them.
async fn servable_model_ids(state: &AppState) -> Option<Vec<String>> {
    let lease = state.runtime.acquire().await.ok()?;
    let inference = lease.generation().inference();
    let policy = inference.routing_policy_snapshot().await.ok()?;
    Some(inference.servable_model_ids(&policy, None))
}
