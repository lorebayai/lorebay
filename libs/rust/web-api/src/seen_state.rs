use axum::extract::State;
use axum::http::header::CACHE_CONTROL;
use axum::response::IntoResponse;
use axum::{Json, Router, routing::get};
use lorebay_core::{SeenState, get_since_you_looked};
use lorebay_problem::ProblemDocument;

use crate::extract::{ApiPath, ApiQuery};
use crate::feed::{CatchUpQuery, feed_problem};
use crate::problems::ApiProblem;
use crate::{ApiCaller, WebApiState};

#[utoipa::path(
    get, path = "/v1/namespaces/{namespace}/since-you-looked", operation_id = "get_since_you_looked",
    extensions(("x-internal" = json!(true))),
    params(
        ("namespace" = String, Path), ("read" = String, Query,
            description = "unseen_cards, card_states, counts, changed_spaces, halos or live_view"),
        ("space" = Option<String>, Query), ("spaces" = Option<Vec<String>>, Query),
        ("goal" = Option<String>, Query), ("task" = Option<String>, Query),
        ("agent" = Option<String>, Query), ("person" = Option<String>, Query),
        ("kind" = Option<Vec<String>>, Query, style = Form, explode),
        ("cards" = Option<Vec<String>>, Query), ("ids" = Option<Vec<String>>, Query),
        ("mutes" = Option<String>, Query), ("bars" = Option<usize>, Query),
        ("limit" = Option<usize>, Query), ("cursor" = Option<String>, Query),
    ),
    responses(
        (status = 200, body = SeenState),
        (status = 401, description = "auth.unauthorized", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 403, description = "caller.browser_only", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 404, description = "not_found.generic", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 422, description = "validation.failed", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 501, description = "server.feature_unsupported", body = ProblemDocument, content_type = "application/problem+json"),
    )
)]
pub(crate) async fn read<S: WebApiState>(
    State(state): State<S>,
    ApiCaller(caller): ApiCaller,
    ApiPath(namespace): ApiPath<String>,
    ApiQuery(query): ApiQuery<CatchUpQuery>,
) -> Result<impl IntoResponse, ApiProblem> {
    let reply = get_since_you_looked(state.library(), &caller, &namespace, query.seen()?)
        .await
        .map_err(feed_problem)?;
    Ok(([(CACHE_CONTROL, "private, no-store")], Json(reply)))
}

/// Mounts browser seen-state reads under the host's internal API prefix.
pub fn seen_state_routes<S: WebApiState>() -> Router<S> {
    Router::new().route("/namespaces/{namespace}/since-you-looked", get(read::<S>))
}
