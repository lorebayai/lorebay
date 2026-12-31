use axum::extract::State;
use axum::routing::get;
use axum::{Json, Router};
use lorebay_core::{SearchQuery, SearchResults, search_records};
use lorebay_problem::ProblemDocument;
use serde::Deserialize;
use typed_builder::TypedBuilder;

use crate::WebApiState;
use crate::extract::{ApiQuery, NamespaceCaller};
use crate::problems::ApiProblem;

#[derive(Clone, Debug, Deserialize, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct SearchParams {
    q: String,
    space: Option<String>,
}

/// The search route under the Web API prefix, for people and agents.
pub fn search_routes<S: WebApiState>() -> Router<S> {
    Router::new().route("/namespaces/{namespace}/search", get(search::<S>))
}

#[utoipa::path(
    get, path = "/v1/namespaces/{namespace}/search",
    operation_id = "search_records",
    params(
        ("namespace" = String, Path, description = "The namespace's slug or ID"),
        ("q" = String, Query, description = "1 to 200 characters by default (a server may set another): words of a name, or a key such as T-41"),
        ("space" = Option<String>, Query, description = "The current space's slug or ID, whose hits come first"),
    ),
    responses(
        (status = 200, body = SearchResults),
        (status = 400, description = "validation.malformed", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 401, description = "auth.unauthorized", body = ProblemDocument, content_type = "application/problem+json", headers(("WWW-Authenticate" = String))),
        (status = 402, description = "A refusal's own code, for a limit", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 403, description = "agent.declined; agent.disconnected; agent.join_waiting; space.sponsor_removed; a refusal's own code, for a rule", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 404, description = "not_found.generic", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 422, description = "validation.failed", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 500, description = "server.internal", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 501, description = "server.feature_unsupported", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 503, description = "server.timeout", body = ProblemDocument, content_type = "application/problem+json",
            headers(("Retry-After" = u64, description = "Seconds before retrying"))),
    )
)]
pub(crate) async fn search<S: WebApiState>(
    State(state): State<S>,
    NamespaceCaller(caller): NamespaceCaller,
    ApiQuery(params): ApiQuery<SearchParams>,
) -> Result<Json<SearchResults>, ApiProblem> {
    let query = SearchQuery::builder()
        .q(params.q)
        .space(params.space)
        .build();
    Ok(Json(
        search_records(state.library(), &caller, &query).await?,
    ))
}
