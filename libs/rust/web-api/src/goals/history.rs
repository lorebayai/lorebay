use axum::{Json, extract::State};
use lorebay_core::{GoalHistory, GoalHistoryInput, PursuitTarget};
use lorebay_problem::ProblemDocument;

use super::GoalPath;
use crate::WebApiState;
use crate::extract::{ApiPath, ApiQuery, NamespaceCaller};
use crate::pagination::page_argument;
use crate::problems::ApiProblem;

/// Reads newest chapters first and the dated events inside each chapter oldest first.
#[utoipa::path(get, path = "/v1/namespaces/{namespace}/spaces/{space}/goals/{goal}/history", operation_id = "get_goal_history",
    params(("namespace" = String, Path), ("space" = String, Path), ("goal" = String, Path), ("chapter" = Option<i64>, Query, description = "Read one chapter; cannot be combined with cursor"), ("limit" = Option<u64>, Query, description = "Chapter page size, 25 by default and at most 100 unless configured"), ("cursor" = Option<String>, Query, description = "Continue an earlier page")),
    responses(
        (status = 200, body = GoalHistory),
        (status = 400, description = "validation.malformed", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 401, description = "auth.unauthorized; caller.account_deleted; caller.account_stopped; cli_sign_in.ended; session.ended; agent_sign_in.ended", body = ProblemDocument, content_type = "application/problem+json", headers(("WWW-Authenticate" = String, description = "Bearer"))),
        (status = 402, description = "A refusal's own code for a limit", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 403, description = "agent.no_space; agent.disconnected; agent.declined; agent.join_waiting; space.sponsor_removed; a refusal's own code for a rule", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 404, description = "not_found.generic", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 422, description = "validation.failed", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 500, description = "server.internal", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 501, description = "server.feature_unsupported", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 503, description = "server.timeout", body = ProblemDocument, content_type = "application/problem+json", headers(("Retry-After" = u64, description = "Seconds before retrying")))
    ))]
pub(crate) async fn history<S: WebApiState>(
    State(state): State<S>,
    NamespaceCaller(caller): NamespaceCaller,
    ApiPath(path): ApiPath<GoalPath>,
    ApiQuery(query): ApiQuery<Vec<(String, String)>>,
) -> Result<Json<GoalHistory>, ApiProblem> {
    let input = GoalHistoryInput {
        chapter: page_argument(&query, "chapter"),
        limit: page_argument(&query, "limit"),
        cursor: page_argument(&query, "cursor"),
    };
    Ok(Json(
        lorebay_core::get_goal_history(
            state.library(),
            &caller,
            PursuitTarget {
                path_space: Some(&path.space),
                goal_id: &path.goal,
            },
            input,
        )
        .await?,
    ))
}
