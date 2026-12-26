use axum::{Json, extract::State};
use lorebay_core::{GoalBearings, GoalDeadEnds, GoalDoneCondition, PursuitTarget};
use lorebay_problem::ProblemDocument;
use serde::Deserialize;
use typed_builder::TypedBuilder;

use super::GoalPath;
use crate::WebApiState;
use crate::extract::{ApiPath, ApiQuery, NamespaceCaller};
use crate::problems::ApiProblem;

#[derive(Clone, Debug, Deserialize, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct PartQuery {
    part: Option<i64>,
}

/// Reads the goal's bearings in at most 4,000 characters.
#[utoipa::path(get, path = "/v1/namespaces/{namespace}/spaces/{space}/goals/{goal}/bearings", operation_id = "get_goal_bearings",
    params(("namespace" = String, Path), ("space" = String, Path), ("goal" = String, Path)),
    responses(
        (status = 200, body = GoalBearings),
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
pub(crate) async fn bearings<S: WebApiState>(
    State(state): State<S>,
    NamespaceCaller(caller): NamespaceCaller,
    ApiPath(path): ApiPath<GoalPath>,
) -> Result<Json<GoalBearings>, ApiProblem> {
    Ok(Json(
        lorebay_core::get_goal_bearings(
            state.library(),
            &caller,
            PursuitTarget {
                path_space: Some(&path.space),
                goal_id: &path.goal,
            },
        )
        .await?,
    ))
}

/// Reads the current terms as a bounded done condition.
#[utoipa::path(get, path = "/v1/namespaces/{namespace}/spaces/{space}/goals/{goal}/done-condition", operation_id = "get_goal_done_condition",
    params(("namespace" = String, Path), ("space" = String, Path), ("goal" = String, Path)),
    responses(
        (status = 200, body = GoalDoneCondition),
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
pub(crate) async fn done_condition<S: WebApiState>(
    State(state): State<S>,
    NamespaceCaller(caller): NamespaceCaller,
    ApiPath(path): ApiPath<GoalPath>,
) -> Result<Json<GoalDoneCondition>, ApiProblem> {
    Ok(Json(
        lorebay_core::get_goal_done_condition(
            state.library(),
            &caller,
            PursuitTarget {
                path_space: Some(&path.space),
                goal_id: &path.goal,
            },
        )
        .await?,
    ))
}

/// Reads current goal-round dead ends in 8,000-character parts.
#[utoipa::path(get, path = "/v1/namespaces/{namespace}/spaces/{space}/goals/{goal}/dead-ends", operation_id = "get_goal_dead_ends",
    params(("namespace" = String, Path), ("space" = String, Path), ("goal" = String, Path), ("part" = Option<i64>, Query, description = "The one-based part; omitted for part 1")),
    responses(
        (status = 200, body = GoalDeadEnds),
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
pub(crate) async fn dead_ends<S: WebApiState>(
    State(state): State<S>,
    NamespaceCaller(caller): NamespaceCaller,
    ApiPath(path): ApiPath<GoalPath>,
    ApiQuery(query): ApiQuery<PartQuery>,
) -> Result<Json<GoalDeadEnds>, ApiProblem> {
    Ok(Json(
        lorebay_core::get_goal_dead_ends(
            state.library(),
            &caller,
            PursuitTarget {
                path_space: Some(&path.space),
                goal_id: &path.goal,
            },
            query.part,
        )
        .await?,
    ))
}
