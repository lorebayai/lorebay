use axum::Json;
use axum::extract::State;
use axum::http::StatusCode;
use lorebay_core::{
    CallTarget, NewPlanItem, NewPlanMilestone, NewPlanRevision, PursuitTarget,
    RecordedPlanRevision, TargetKind, WriteCall, WriteOperation,
};
use lorebay_http::{IdempotencyKey, WriteResult};
use lorebay_problem::ProblemDocument;
use serde::{Deserialize, Serialize};
use typed_builder::TypedBuilder;
use utoipa::ToSchema;

use super::writes::goal_write_target;
use super::{GoalPath, write_goal_once};
use crate::WebApiState;
use crate::extract::{ApiJson, ApiPath, NamespaceCaller};
use crate::idempotency::keyed_write;
use crate::problems::ApiProblem;

pub(super) const PLANS_ROUTE: &str =
    "/namespaces/{namespace}/spaces/{space}/goals/{goal}/plan/revisions";
// A plan at every limit is about 5.5 MB as JSON whose Chinese is written in `\uXXXX` escapes.
const PLAN_BODY_LIMIT: usize = 6 * 1024 * 1024;

#[derive(Clone, Debug, Deserialize, Serialize, ToSchema, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
#[serde(deny_unknown_fields)]
pub(crate) struct PlanRevisionRequest {
    /// Current plan revision number, or 0 for the first plan.
    base: i64,
    /// One line explaining why this plan was made or changed.
    reason: String,
    /// Optional round cap, 1 or more.
    #[serde(default)]
    #[builder(default = None)]
    round_cap: Option<i64>,
    /// Optional suggestion key or ID this revision addresses.
    #[serde(default)]
    #[builder(default = None)]
    addresses: Option<String>,
    /// Ordered milestones, up to 50 unless the server sets a lower number.
    #[serde(default)]
    #[builder(default = Vec::new())]
    milestones: Vec<PlanMilestoneRequest>,
    /// Ordered plan items, up to 200 unless the server sets a lower number.
    #[serde(default)]
    #[builder(default = Vec::new())]
    items: Vec<PlanItemRequest>,
}

#[derive(Clone, Debug, Deserialize, Serialize, ToSchema, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
#[serde(deny_unknown_fields)]
pub(crate) struct PlanMilestoneRequest {
    /// Existing `M<n>` milestone key, or omit for a new milestone.
    #[serde(default)]
    #[builder(default = None)]
    key: Option<String>,
    /// One-line name of the milestone.
    name: String,
    /// Checks in the goal's current terms this milestone groups.
    #[serde(default)]
    #[builder(default = Vec::new())]
    serves: Vec<String>,
}

#[derive(Clone, Debug, Deserialize, Serialize, ToSchema, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
#[serde(deny_unknown_fields)]
pub(crate) struct PlanItemRequest {
    /// Existing task key or ID under this goal; omit to create a new Planned task.
    #[serde(default)]
    #[builder(default = None)]
    task: Option<String>,
    /// One-line title for a new task; refused on an existing task.
    #[serde(default)]
    #[builder(default = None)]
    title: Option<String>,
    /// One-line brief, at most 4,000 characters.
    #[serde(default)]
    #[builder(default = None)]
    brief: Option<String>,
    /// Blockers on a new item, by task key/ID or `#<n>` for an earlier item.
    #[serde(default)]
    #[builder(default = Vec::new())]
    blocked_by: Vec<String>,
    /// Checks in the goal's current terms this item serves.
    #[serde(default)]
    #[builder(default = Vec::new())]
    serves: Vec<String>,
    /// Checks in the goal's current terms this item verifies.
    #[serde(default)]
    #[builder(default = Vec::new())]
    verifies: Vec<String>,
    /// Earlier task in this space that a new repair item follows up.
    #[serde(default)]
    #[builder(default = None)]
    follows_up: Option<String>,
    /// Active space member this item is for.
    #[serde(default, rename = "for")]
    #[builder(default = None)]
    for_person: Option<String>,
    /// Milestone key `M<n>` or `#<n>` in this revision's milestones.
    #[serde(default)]
    #[builder(default = None)]
    milestone: Option<String>,
}

impl From<PlanRevisionRequest> for NewPlanRevision {
    fn from(value: PlanRevisionRequest) -> Self {
        Self {
            base: value.base,
            reason: value.reason,
            round_cap: value.round_cap,
            addresses: value.addresses,
            milestones: value.milestones.into_iter().map(Into::into).collect(),
            items: value.items.into_iter().map(Into::into).collect(),
        }
    }
}

impl From<PlanMilestoneRequest> for NewPlanMilestone {
    fn from(value: PlanMilestoneRequest) -> Self {
        Self {
            key: value.key,
            name: value.name,
            serves: value.serves,
        }
    }
}

impl From<PlanItemRequest> for NewPlanItem {
    fn from(value: PlanItemRequest) -> Self {
        Self {
            task: value.task,
            title: value.title,
            brief: value.brief,
            blocked_by: value.blocked_by,
            serves: value.serves,
            verifies: value.verifies,
            follows_up: value.follows_up,
            for_person: value.for_person,
            milestone: value.milestone,
        }
    }
}

#[utoipa::path(post, path = "/v1/namespaces/{namespace}/spaces/{space}/goals/{goal}/plan/revisions", operation_id = "revise_plan", request_body = PlanRevisionRequest,
    params(("namespace" = String, Path, description = "The namespace's slug or ID"), ("space" = String, Path, description = "Space slug or ID"), ("goal" = String, Path, description = "Goal key or ID"), ("Idempotency-Key" = Option<String>, Header, description = "A unique key for safe retries")),
    responses(
        (status = 201, body = WriteResult<RecordedPlanRevision>),
        (status = 400, description = "validation.malformed", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 401, description = "auth.unauthorized; caller.account_deleted; caller.account_stopped; cli_sign_in.ended; session.ended", body = ProblemDocument, content_type = "application/problem+json", headers(("WWW-Authenticate" = String, description = "Bearer"))),
        (status = 402, description = "A refusal's own code for a limit", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 403, description = "access.role_not_allowed; a refusal's own code for a rule", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 404, description = "not_found.generic", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 409, description = "goal.not_pursuer; goal.plan_changed; goal.state_invalid; space.held; space.archived", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 413, description = "validation.payload_too_large", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 415, description = "validation.unsupported_media_type", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 422, description = "validation.failed; idempotency.key_reused; idempotency.key_expired", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 429, description = "agent.too_many_writes", body = ProblemDocument, content_type = "application/problem+json", headers(("Retry-After" = u64, description = "Seconds before retrying"))),
        (status = 500, description = "server.internal", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 501, description = "server.feature_unsupported", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 503, description = "server.timeout; idempotency.in_progress", body = ProblemDocument, content_type = "application/problem+json", headers(("Retry-After" = u64, description = "Seconds before retrying")))
    )
)]
pub(crate) async fn revise<S: WebApiState>(
    State(state): State<S>,
    NamespaceCaller(caller): NamespaceCaller,
    ApiPath(path): ApiPath<GoalPath>,
    key: Option<IdempotencyKey>,
    ApiJson(request): ApiJson<PlanRevisionRequest, PLAN_BODY_LIMIT>,
) -> Result<(StatusCode, Json<WriteResult<RecordedPlanRevision>>), ApiProblem> {
    let (space, goal, ids) = goal_write_target(&state, &caller, &path, key).await?;
    let keyed = keyed_write(&caller, key, ("POST", PLANS_ROUTE, ids), Some(&request))?;
    let target = if keyed.is_some() {
        CallTarget::Object(TargetKind::Goal, &goal)
    } else {
        CallTarget::Space(&space)
    };
    let call = WriteCall {
        caller: &caller,
        keyed: keyed.as_ref(),
        operation: WriteOperation::RevisePlan,
        target,
    };
    let input = NewPlanRevision::from(request);
    let (goal_id, id) = write_goal_once(
        state.library(),
        call,
        StatusCode::CREATED,
        async |write| {
            let target = PursuitTarget {
                path_space: Some(&space),
                goal_id: &goal,
            };
            let (goal_id, id) = Box::pin(lorebay_core::revise_plan(
                write,
                &caller,
                target,
                input.clone(),
            ))
            .await?;
            Ok(((goal_id.to_string(), id), id))
        },
        // A keyed call's target goal is already its ID.
        async |id| Ok((goal.clone(), id)),
    )
    .await?;
    let recorded = lorebay_core::read_plan_revision(state.library(), &caller, &goal_id, id).await?;
    Ok((StatusCode::CREATED, Json(WriteResult::done(recorded))))
}
