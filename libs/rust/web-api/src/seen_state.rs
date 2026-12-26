use axum::extract::{FromRequest, Request, State};
use axum::{
    Json, Router,
    routing::{get, post},
};
use lorebay_core::{
    SeenMark, SeenState, get_since_you_looked, mark_seen_and_drain, require_seen_state,
};
use lorebay_messages::message;
use lorebay_problem::ProblemDocument;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use utoipa::ToSchema;

use crate::extract::{ApiJson, ApiPath, ApiQuery};
use crate::feed::{CatchUpQuery, feed_problem};
use crate::problems::ApiProblem;
use crate::{ApiCaller, WebApiState, messages};

#[utoipa::path(
    get, path = "/v1/namespaces/{namespace}/since-you-looked", operation_id = "get_since_you_looked",
    extensions(("x-internal" = json!(true))),
    params(
        ("namespace" = String, Path, description = "The namespace's slug or ID"), ("read" = String, Query,
            description = "unseen_cards, card_states, counts, changed_spaces, halos or live_view"),
        ("space" = Option<String>, Query), ("spaces" = Option<Vec<String>>, Query),
        ("goal" = Option<String>, Query, description = "Goal key or ID within space; live_view requires exactly one of goal and task"), ("task" = Option<String>, Query),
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
) -> Result<Json<SeenState>, ApiProblem> {
    require_seen_state(state.library(), &caller).map_err(feed_problem)?;
    get_since_you_looked(state.library(), &caller, &namespace, query.seen()?)
        .await
        .map(Json)
        .map_err(feed_problem)
}

#[derive(Deserialize)]
pub(crate) struct MarkPath {
    namespace: String,
    space: Option<String>,
}

#[derive(Deserialize, ToSchema)]
#[serde(deny_unknown_fields)]
struct MarkBody {
    mark: SeenMark,
}

#[derive(Serialize, ToSchema)]
pub(crate) struct Marked {
    outcome: &'static str,
    marked: u64,
}

#[utoipa::path(
    post, path = "/v1/namespaces/{namespace}/mark-seen", operation_id = "mark_seen",
    extensions(("x-internal" = json!(true))),
    params(("namespace" = String, Path, description = "The namespace's slug or ID")),
    request_body = MarkBody,
    responses(
        (status = 200, body = Marked),
        (status = 403, description = "caller.browser_only", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 404, description = "not_found.generic", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 422, description = "validation.failed", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 501, description = "server.feature_unsupported", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 503, description = "server.timeout", body = ProblemDocument, content_type = "application/problem+json", headers(("Retry-After" = u64))),
    )
)]
pub(crate) async fn mark<S: WebApiState>(
    State(state): State<S>,
    ApiCaller(caller): ApiCaller,
    ApiPath(path): ApiPath<MarkPath>,
    request: Request,
) -> Result<Json<Marked>, ApiProblem> {
    require_seen_state(state.library(), &caller).map_err(feed_problem)?;
    let ApiJson(body) = ApiJson::<Value>::from_request(request, &state).await?;
    let body: MarkBody = serde_json::from_value(body).map_err(|_| {
        ApiProblem::invalid(
            "mark",
            "invalid",
            message!(messages, "web-api-validation-failed-seen-mark"),
        )
    })?;
    let marked = mark_seen_and_drain(
        state.library(),
        &caller,
        (&path.namespace, path.space.as_deref()),
        body.mark,
        state.drain_live_bus(),
    )
    .await
    .map_err(feed_problem)?;
    Ok(Json(Marked {
        outcome: "done",
        marked,
    }))
}

/// Mounts browser seen-state operations under the host's internal API prefix.
pub fn seen_state_routes<S: WebApiState>() -> Router<S> {
    Router::new()
        .route("/namespaces/{namespace}/since-you-looked", get(read::<S>))
        .route("/namespaces/{namespace}/mark-seen", post(mark::<S>))
        .route(
            "/namespaces/{namespace}/spaces/{space}/mark-seen",
            post(mark::<S>),
        )
}
