use axum::Json;
use axum::extract::State;
use axum::http::StatusCode;
use lorebay_core::{
    CallTarget, NewGoalUpdate, PursuitTarget, RecordedGoalUpdate, TargetKind, WriteCall,
    WriteOperation,
};
use lorebay_http::{IdempotencyKey, WriteResult};
use lorebay_problem::ProblemDocument;

use super::{GoalPath, keyed_goal_path, write_goal_once};
use crate::WebApiState;
use crate::extract::{ApiJson, ApiPath, NamespaceCaller};
use crate::idempotency::keyed_write;
use crate::problems::ApiProblem;

#[derive(
    Clone,
    Debug,
    serde::Deserialize,
    serde::Serialize,
    typed_builder::TypedBuilder,
    utoipa::ToSchema,
)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct GoalUpdateRequest {
    #[serde(flatten)]
    update: NewGoalUpdate,
}

pub(super) const UPDATES_ROUTE: &str =
    "/namespaces/{namespace}/spaces/{space}/goals/{goal}/updates";
#[utoipa::path(post, path = "/v1/namespaces/{namespace}/spaces/{space}/goals/{goal}/updates", operation_id = "add_goal_update", request_body = GoalUpdateRequest,
    params(("namespace" = String, Path, description = "The namespace's slug or ID"), ("space" = String, Path, description = "Space slug or ID"), ("goal" = String, Path, description = "Goal key or ID"), ("Idempotency-Key" = Option<String>, Header, description = "A unique key for safe retries")),
    responses(
        (status = 201, body = WriteResult<RecordedGoalUpdate>),
        (status = 400, description = "validation.malformed", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 401, description = "auth.unauthorized; caller.account_deleted; caller.account_stopped; cli_sign_in.ended; session.ended", body = ProblemDocument, content_type = "application/problem+json", headers(("WWW-Authenticate" = String, description = "Bearer"))),
        (status = 402, description = "A refusal's own code for a limit", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 403, description = "access.role_not_allowed; a refusal's own code for a rule", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 404, description = "not_found.generic", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 409, description = "goal.not_pursuer; goal.state_invalid; space.held; space.archived", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 413, description = "validation.payload_too_large", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 415, description = "validation.unsupported_media_type", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 422, description = "validation.failed; idempotency.key_reused; idempotency.key_expired", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 429, description = "agent.too_many_writes", body = ProblemDocument, content_type = "application/problem+json", headers(("Retry-After" = u64, description = "Seconds before retrying"))),
        (status = 500, description = "server.internal", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 501, description = "server.feature_unsupported", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 503, description = "server.timeout; idempotency.in_progress", body = ProblemDocument, content_type = "application/problem+json", headers(("Retry-After" = u64, description = "Seconds before retrying")))
    )
)]
pub(crate) async fn add<S: WebApiState>(
    State(state): State<S>,
    NamespaceCaller(caller): NamespaceCaller,
    ApiPath(path): ApiPath<GoalPath>,
    key: Option<IdempotencyKey>,
    ApiJson(request): ApiJson<GoalUpdateRequest>,
) -> Result<(StatusCode, Json<WriteResult<RecordedGoalUpdate>>), ApiProblem> {
    let (path, ids) = if key.is_some() {
        keyed_goal_path(&state, &caller, &path.space, &path.goal).await?
    } else {
        (path, Vec::new())
    };
    let keyed = keyed_write(&caller, key, ("POST", UPDATES_ROUTE, ids), Some(&request))?;
    let target = if keyed.is_some() {
        CallTarget::Object(TargetKind::Goal, &path.goal)
    } else {
        CallTarget::Space(&path.space)
    };
    let call = WriteCall {
        caller: &caller,
        keyed: keyed.as_ref(),
        operation: WriteOperation::AddGoalUpdate,
        target,
    };
    let input = request.update;
    let recorded = write_goal_once(
        state.library(),
        call,
        StatusCode::CREATED,
        async |write| {
            let goal = PursuitTarget {
                path_space: Some(&path.space),
                goal_id: &path.goal,
            };
            let recorded = Box::pin(lorebay_core::add_goal_update(
                write,
                &caller,
                goal,
                input.clone(),
            ))
            .await?;
            let id = recorded.id;
            Ok((recorded, id))
        },
        async |id| {
            Ok(lorebay_core::read_goal_update(state.library(), &caller, &path.goal, id).await?)
        },
    )
    .await?;
    Ok((StatusCode::CREATED, Json(WriteResult::done(recorded))))
}
