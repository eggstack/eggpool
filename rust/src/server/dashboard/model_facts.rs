use super::*;

use axum::{
    Extension, Form,
    extract::State,
    http::{HeaderMap, StatusCode},
    response::{IntoResponse, Response},
};
use serde::Deserialize;

/// The console's form for the facts an operator supplies about one model.
///
/// One form shape carries every write, so the browser posts the same fields
/// whichever action it takes: the action names the mutation, the model names
/// the model it applies to, and the benchmark fields are used only by the
/// benchmark actions.
#[derive(Deserialize)]
pub(in crate::server) struct ModelFactsForm {
    action: String,
    model_id: String,
    family: Option<String>,
    license: Option<String>,
    display_name: Option<String>,
    operator_note: Option<String>,
    hidden: Option<String>,
    clear_all: Option<String>,
    benchmark_name: Option<String>,
    benchmark_score: Option<String>,
    benchmark_source: Option<String>,
    benchmark_observed_at: Option<String>,
    csrf: String,
}

/// A trimmed form text field; a blank input means "leave unchanged".
fn non_empty_field(value: Option<&str>) -> Option<&str> {
    value.map(str::trim).filter(|value| !value.is_empty())
}

/// POST /admin/models/facts
pub(in crate::server) async fn set_model_facts(
    State(state): State<AppState>,
    Extension(session): Extension<crate::web_session::Principal>,
    headers: HeaderMap,
    Form(form): Form<ModelFactsForm>,
) -> Response {
    if !super::admin::csrf_valid(&state, &session, &headers, &form.csrf) {
        return (StatusCode::FORBIDDEN, "Invalid request token.").into_response();
    }
    if !super::admin::admin_only(&session) {
        return (StatusCode::FORBIDDEN, "Administrator access required.").into_response();
    }
    let model_id = form.model_id.trim().to_owned();
    if model_id.is_empty() {
        return super::admin::bad_request("No model was named.");
    }
    let outcome = match form.action.as_str() {
        "facts" => {
            let hidden = match non_empty_field(form.hidden.as_deref()) {
                Some("1") => Some(true),
                Some("0") => Some(false),
                Some(_) => return super::admin::bad_request("Unknown visibility setting."),
                None => None,
            };
            let update = crate::operations::model_info_facts::ModelFactsUpdate {
                family: non_empty_field(form.family.as_deref()).map(str::to_owned),
                license: non_empty_field(form.license.as_deref()).map(str::to_owned),
                display_name: non_empty_field(form.display_name.as_deref()).map(str::to_owned),
                operator_note: non_empty_field(form.operator_note.as_deref()).map(str::to_owned),
                hide_benchmark_sources: hidden,
            };
            crate::operations::model_info_facts::set_facts(
                &state.database,
                &session.user_id,
                &model_id,
                &update,
            )
            .await
        }
        "benchmark" => {
            let Some(name) = form
                .benchmark_name
                .as_deref()
                .map(str::trim)
                .filter(|v| !v.is_empty())
            else {
                return super::admin::bad_request("No benchmark name was given.");
            };
            let Some(source) = form
                .benchmark_source
                .as_deref()
                .map(str::trim)
                .filter(|v| !v.is_empty())
            else {
                return super::admin::bad_request("No benchmark source was given.");
            };
            let Some(score) = form
                .benchmark_score
                .as_deref()
                .map(str::trim)
                .filter(|v| !v.is_empty())
                .and_then(|value| value.parse::<f64>().ok())
            else {
                return super::admin::bad_request("The benchmark score must be a number.");
            };
            let observed_at = form
                .benchmark_observed_at
                .as_deref()
                .map(str::trim)
                .filter(|v| !v.is_empty())
                .unwrap_or("1970-01-01T00:00:00Z")
                .to_owned();
            crate::operations::model_info_facts::set_benchmark(
                &state.database,
                &session.user_id,
                &model_id,
                crate::operations::model_info_facts::BenchmarkInput {
                    name: name.to_owned(),
                    score,
                    source: source.to_owned(),
                    observed_at,
                },
            )
            .await
        }
        "clear-benchmark" => {
            let clear_all = non_empty_field(form.clear_all.as_deref()).is_some();
            let name = if clear_all {
                None
            } else {
                non_empty_field(form.benchmark_name.as_deref())
            };
            let source = if clear_all {
                None
            } else {
                non_empty_field(form.benchmark_source.as_deref())
            };
            crate::operations::model_info_facts::clear_benchmarks(
                &state.database,
                &session.user_id,
                &model_id,
                name,
                source,
            )
            .await
            .map(|_| ())
        }
        _ => return super::admin::bad_request("Unknown model fact action."),
    };
    match outcome {
        Ok(()) => super::admin::mutation_redirect("/models"),
        Err(error) => super::admin::mutation_error(error, "Could not save the model facts."),
    }
}
