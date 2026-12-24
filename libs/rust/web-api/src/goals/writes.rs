use axum::Json;
use axum::extract::State;
use lorebay_core::{
    CallTarget, Caller, Goal, GoalChanges, GoalCheckChange, GoalCheckKind, GoalDrop, GoalError,
    GoalGateChanges, GoalGateEdit, PursuitTarget, TargetKind, Write, WriteCall, WriteOperation,
    Written, write_once,
};
use lorebay_http::{IdempotencyKey, RecordedOutcome, WriteResult};
use lorebay_problem::ProblemDocument;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use typed_builder::TypedBuilder;
use utoipa::ToSchema;
use uuid::Uuid;

use super::{BudgetRequest, GOAL_BODY_LIMIT, GateRequest, GoalPath, TargetRequest};
use crate::WebApiState;
use crate::extract::{ApiJson, ApiPath, NamespaceCaller};
use crate::idempotency::keyed_write;
use crate::knowledge::present_string;
use crate::nullable::present_nullable;
use crate::problems::ApiProblem;

const GOAL_ROUTE: &str = "/namespaces/{namespace}/spaces/{space}/goals/{goal}";
const GATES_ROUTE: &str = "/namespaces/{namespace}/spaces/{space}/goals/{goal}/gates";
const DROP_ROUTE: &str = "/namespaces/{namespace}/spaces/{space}/goals/{goal}/drop";
const REOPEN_ROUTE: &str = "/namespaces/{namespace}/spaces/{space}/goals/{goal}/reopen";
const JOIN_ROUTE: &str = "/namespaces/{namespace}/spaces/{space}/goals/{goal}/join";
const PURSUE_ROUTE: &str = "/namespaces/{namespace}/spaces/{space}/goals/{goal}/pursue";
const RELEASE_ROUTE: &str = "/namespaces/{namespace}/spaces/{space}/goals/{goal}/release";

#[derive(Clone, Debug, Deserialize, Serialize, ToSchema, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
#[serde(deny_unknown_fields)]
#[schema(as = GoalChangeRequest)]
pub(crate) struct ChangeRequest {
    /// The current terms version against which this change was made.
    version: i64,
    /// The new title, at most 200 characters; cannot be null.
    #[serde(default, deserialize_with = "present_string")]
    #[schema(nullable = false)]
    title: Option<String>,
    /// The new outcome, at most 2,000 characters; cannot be null.
    #[serde(default, deserialize_with = "present_string")]
    #[schema(nullable = false)]
    outcome: Option<String>,
    /// Omission preserves constraints; null or empty text clears them.
    #[serde(default, deserialize_with = "present_nullable")]
    constraints: Option<Option<String>>,
    /// The deadline in YYYY-MM-DD, today or later in UTC; cannot be null.
    #[serde(default, deserialize_with = "present_string")]
    #[schema(nullable = false)]
    due: Option<String>,
    /// Daily, weekly, two_weeks or monthly; cannot be null.
    #[serde(default, deserialize_with = "present_string")]
    #[schema(nullable = false)]
    cadence: Option<String>,
    /// Omission preserves the budget; null clears it.
    #[serde(default, deserialize_with = "present_nullable")]
    budget: Option<Option<BudgetRequest>>,
    /// Checks to edit by key or ID, or add when check is omitted.
    #[serde(default)]
    checks: Vec<CheckChangeRequest>,
    /// Current check keys or IDs to remove.
    #[serde(default)]
    remove: Vec<String>,
}

#[derive(Clone, Debug, Deserialize, Serialize, ToSchema, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
#[serde(deny_unknown_fields)]
pub(crate) struct CheckChangeRequest {
    /// A current check key or ID; omission adds a new check.
    check: Option<String>,
    /// New check words, at most 2,000 characters.
    wording: Option<String>,
    /// Omission preserves the evidence requirement; null or empty text clears it.
    #[serde(default, deserialize_with = "present_nullable")]
    evidence_needed: Option<Option<String>>,
    /// The check's evaluation kind.
    kind: Option<GoalCheckKind>,
    /// The complete target, required when changing to target kind.
    target: Option<TargetRequest>,
    /// The new judgment decider by person ID or username.
    decider: Option<String>,
}

#[derive(Clone, Debug, Deserialize, Serialize, ToSchema, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
#[serde(deny_unknown_fields)]
pub(crate) struct GateChangesRequest {
    /// A gate to append after edits and removals.
    add: Option<GateRequest>,
    /// One current gate to edit in place.
    edit: Option<GateEditRequest>,
    /// A gate ID or its current one-based position to remove.
    remove: Option<String>,
}

#[derive(Clone, Debug, Deserialize, Serialize, ToSchema, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
#[serde(deny_unknown_fields)]
pub(crate) struct GateEditRequest {
    /// The current gate's UUID or one-based position.
    gate: String,
    /// New gate wording, at most 2,000 characters.
    wording: Option<String>,
    /// The new deciding person's ID or username.
    person: Option<String>,
}

#[derive(Clone, Debug, Deserialize, Serialize, ToSchema, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
#[serde(deny_unknown_fields)]
pub(crate) struct DropRequest {
    /// A nonempty, one-line reason of at most 2,000 characters.
    reason: String,
    /// True confirms dropping; omission returns an empty preview without changes.
    #[serde(default)]
    confirm: bool,
}

#[derive(Clone, Debug, Deserialize, Serialize, ToSchema, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
#[serde(deny_unknown_fields)]
pub(crate) struct ReleaseRequest {
    /// Why the agent stops: a nonempty, one-line reason of at most 2,000 characters.
    reason: String,
}

impl From<ChangeRequest> for GoalChanges {
    fn from(value: ChangeRequest) -> Self {
        Self {
            version: value.version,
            title: value.title,
            outcome: value.outcome,
            constraints: value.constraints,
            due: value.due,
            cadence: value.cadence,
            budget: value.budget.map(|budget| budget.map(Into::into)),
            checks: value.checks.into_iter().map(Into::into).collect(),
            remove: value.remove,
        }
    }
}
impl From<CheckChangeRequest> for GoalCheckChange {
    fn from(value: CheckChangeRequest) -> Self {
        Self {
            check: value.check,
            wording: value.wording,
            evidence_needed: value.evidence_needed,
            kind: value.kind,
            target: value.target.map(Into::into),
            decider: value.decider,
        }
    }
}
impl From<GateChangesRequest> for GoalGateChanges {
    fn from(value: GateChangesRequest) -> Self {
        Self {
            add: value.add.map(Into::into),
            edit: value.edit.map(|edit| GoalGateEdit {
                gate: edit.gate,
                wording: edit.wording,
                person: edit.person,
            }),
            remove: value.remove,
        }
    }
}

#[derive(Clone, Debug, Serialize)]
#[serde(untagged)]
enum GoalAction {
    Change(GoalChanges),
    Drop(GoalDrop),
    Gates(GoalGateChanges),
    Join,
    Pursue,
    Release(ReleaseRequest),
    Reopen,
}

impl GoalAction {
    const fn operation(&self) -> WriteOperation {
        match self {
            Self::Change(_) => WriteOperation::ChangeGoal,
            Self::Drop(_) => WriteOperation::DropGoal,
            Self::Gates(_) => WriteOperation::ChangeGoalGates,
            Self::Join => WriteOperation::JoinGoal,
            Self::Pursue => WriteOperation::PursueGoal,
            Self::Release(_) => WriteOperation::ReleaseGoal,
            Self::Reopen => WriteOperation::ReopenGoal,
        }
    }
    const fn route(&self) -> (&'static str, &'static str) {
        match self {
            Self::Change(_) => ("PATCH", GOAL_ROUTE),
            Self::Drop(_) => ("POST", DROP_ROUTE),
            Self::Gates(_) => ("PATCH", GATES_ROUTE),
            Self::Join => ("POST", JOIN_ROUTE),
            Self::Pursue => ("POST", PURSUE_ROUTE),
            Self::Release(_) => ("POST", RELEASE_ROUTE),
            Self::Reopen => ("POST", REOPEN_ROUTE),
        }
    }
}

#[utoipa::path(patch, path = "/v1/namespaces/{namespace}/spaces/{space}/goals/{goal}", operation_id = "change_goal", request_body = ChangeRequest,
    params(("namespace" = String, Path, description = "The namespace's slug or ID"), ("space" = String, Path, description = "Space slug or ID"), ("goal" = String, Path, description = "Goal key or ID"), ("Idempotency-Key" = Option<String>, Header, description = "A unique key for safe retries")),
    responses(
        (status = 200, body = WriteResult<Goal>),
        (status = 400, description = "validation.malformed", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 401, description = "auth.unauthorized; caller.account_deleted; caller.account_stopped; cli_sign_in.ended; session.ended", body = ProblemDocument, content_type = "application/problem+json", headers(("WWW-Authenticate" = String, description = "Bearer"))),
        (status = 402, description = "A refusal's own code for a limit", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 403, description = "access.role_not_allowed; caller.person_only; a refusal's own code for a rule", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 404, description = "not_found.generic", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 409, description = "goal.version_changed; goal.state_invalid; goal.unit_mismatch; goal.decider_not_allowed; space.held; space.archived", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 413, description = "validation.payload_too_large", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 415, description = "validation.unsupported_media_type", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 422, description = "validation.failed; idempotency.key_reused; idempotency.key_expired", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 500, description = "server.internal", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 501, description = "server.feature_unsupported", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 503, description = "server.timeout; idempotency.in_progress", body = ProblemDocument, content_type = "application/problem+json", headers(("Retry-After" = u64, description = "Seconds before retrying")))
    )
)]
pub(crate) async fn change<S: WebApiState>(
    State(state): State<S>,
    NamespaceCaller(caller): NamespaceCaller,
    ApiPath(path): ApiPath<GoalPath>,
    key: Option<IdempotencyKey>,
    ApiJson(request): ApiJson<ChangeRequest, GOAL_BODY_LIMIT>,
) -> Result<Json<WriteResult<Goal>>, ApiProblem> {
    write_goal(
        &state,
        caller,
        path,
        key,
        GoalAction::Change(request.into()),
    )
    .await
}

#[utoipa::path(patch, path = "/v1/namespaces/{namespace}/spaces/{space}/goals/{goal}/gates", operation_id = "change_goal_gates", request_body = GateChangesRequest,
    params(("namespace" = String, Path, description = "The namespace's slug or ID"), ("space" = String, Path, description = "Space slug or ID"), ("goal" = String, Path, description = "Goal key or ID"), ("Idempotency-Key" = Option<String>, Header, description = "A unique key for safe retries")),
    responses(
        (status = 200, body = WriteResult<Goal>),
        (status = 400, description = "validation.malformed", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 401, description = "auth.unauthorized; caller.account_deleted; caller.account_stopped; cli_sign_in.ended; session.ended", body = ProblemDocument, content_type = "application/problem+json", headers(("WWW-Authenticate" = String, description = "Bearer"))),
        (status = 402, description = "A refusal's own code for a limit", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 403, description = "access.role_not_allowed; caller.person_only; a refusal's own code for a rule", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 404, description = "not_found.generic", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 409, description = "goal.state_invalid; space.held; space.archived", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 413, description = "validation.payload_too_large", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 415, description = "validation.unsupported_media_type", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 422, description = "validation.failed; idempotency.key_reused; idempotency.key_expired", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 500, description = "server.internal", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 501, description = "server.feature_unsupported", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 503, description = "server.timeout; idempotency.in_progress", body = ProblemDocument, content_type = "application/problem+json", headers(("Retry-After" = u64, description = "Seconds before retrying")))
    )
)]
pub(crate) async fn gates<S: WebApiState>(
    State(state): State<S>,
    NamespaceCaller(caller): NamespaceCaller,
    ApiPath(path): ApiPath<GoalPath>,
    key: Option<IdempotencyKey>,
    ApiJson(request): ApiJson<GateChangesRequest, GOAL_BODY_LIMIT>,
) -> Result<Json<WriteResult<Goal>>, ApiProblem> {
    write_goal(&state, caller, path, key, GoalAction::Gates(request.into())).await
}

#[utoipa::path(post, path = "/v1/namespaces/{namespace}/spaces/{space}/goals/{goal}/drop", operation_id = "drop_goal", request_body = DropRequest,
    params(("namespace" = String, Path, description = "The namespace's slug or ID"), ("space" = String, Path, description = "Space slug or ID"), ("goal" = String, Path, description = "Goal key or ID"), ("Idempotency-Key" = Option<String>, Header, description = "A unique key for safe retries")),
    responses(
        (status = 200, body = WriteResult<Goal>),
        (status = 400, description = "validation.malformed", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 401, description = "auth.unauthorized; caller.account_deleted; caller.account_stopped; cli_sign_in.ended; session.ended", body = ProblemDocument, content_type = "application/problem+json", headers(("WWW-Authenticate" = String, description = "Bearer"))),
        (status = 402, description = "A refusal's own code for a limit", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 403, description = "access.role_not_allowed; caller.person_only; a refusal's own code for a rule", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 404, description = "not_found.generic", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 409, description = "goal.state_invalid; space.held; space.archived", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 413, description = "validation.payload_too_large", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 415, description = "validation.unsupported_media_type", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 422, description = "validation.failed; unconfirmed preview is empty; idempotency.key_reused; idempotency.key_expired", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 500, description = "server.internal", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 501, description = "server.feature_unsupported", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 503, description = "server.timeout; idempotency.in_progress", body = ProblemDocument, content_type = "application/problem+json", headers(("Retry-After" = u64, description = "Seconds before retrying")))
    )
)]
pub(crate) async fn drop<S: WebApiState>(
    State(state): State<S>,
    NamespaceCaller(caller): NamespaceCaller,
    ApiPath(path): ApiPath<GoalPath>,
    key: Option<IdempotencyKey>,
    ApiJson(request): ApiJson<DropRequest, GOAL_BODY_LIMIT>,
) -> Result<Json<WriteResult<Goal>>, ApiProblem> {
    write_goal(
        &state,
        caller,
        path,
        key,
        GoalAction::Drop(GoalDrop {
            reason: request.reason,
            confirm: request.confirm,
        }),
    )
    .await
}

#[utoipa::path(post, path = "/v1/namespaces/{namespace}/spaces/{space}/goals/{goal}/reopen", operation_id = "reopen_goal",
    params(("namespace" = String, Path, description = "The namespace's slug or ID"), ("space" = String, Path, description = "Space slug or ID"), ("goal" = String, Path, description = "Goal key or ID"), ("Idempotency-Key" = Option<String>, Header, description = "A unique key for safe retries")),
    responses(
        (status = 200, body = WriteResult<Goal>),
        (status = 401, description = "auth.unauthorized; caller.account_deleted; caller.account_stopped; cli_sign_in.ended; session.ended", body = ProblemDocument, content_type = "application/problem+json", headers(("WWW-Authenticate" = String, description = "Bearer"))),
        (status = 402, description = "A refusal's own code for a limit", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 403, description = "access.role_not_allowed; caller.person_only; a refusal's own code for a rule", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 404, description = "not_found.generic", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 409, description = "goal.state_invalid; space.held; space.archived", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 422, description = "validation.failed; idempotency.key_reused; idempotency.key_expired", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 500, description = "server.internal", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 501, description = "server.feature_unsupported", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 503, description = "server.timeout; idempotency.in_progress", body = ProblemDocument, content_type = "application/problem+json", headers(("Retry-After" = u64, description = "Seconds before retrying")))
    )
)]
pub(crate) async fn reopen<S: WebApiState>(
    State(state): State<S>,
    NamespaceCaller(caller): NamespaceCaller,
    ApiPath(path): ApiPath<GoalPath>,
    key: Option<IdempotencyKey>,
) -> Result<Json<WriteResult<Goal>>, ApiProblem> {
    write_goal(&state, caller, path, key, GoalAction::Reopen).await
}

#[utoipa::path(post, path = "/v1/namespaces/{namespace}/spaces/{space}/goals/{goal}/join", operation_id = "join_goal",
    params(("namespace" = String, Path, description = "The namespace's slug or ID"), ("space" = String, Path, description = "Space slug or ID"), ("goal" = String, Path, description = "Goal key or ID"), ("Idempotency-Key" = Option<String>, Header, description = "A unique key for safe retries")),
    responses(
        (status = 200, body = WriteResult<Goal>),
        (status = 401, description = "auth.unauthorized; caller.account_deleted; caller.account_stopped; cli_sign_in.ended; session.ended", body = ProblemDocument, content_type = "application/problem+json", headers(("WWW-Authenticate" = String, description = "Bearer"))),
        (status = 402, description = "A refusal's own code for a limit", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 403, description = "access.role_not_allowed; a refusal's own code for a rule", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 404, description = "not_found.generic", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 409, description = "goal.role_held; goal.state_invalid; space.held; space.archived", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 422, description = "validation.failed; idempotency.key_reused; idempotency.key_expired", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 429, description = "agent.too_many_writes", body = ProblemDocument, content_type = "application/problem+json", headers(("Retry-After" = u64, description = "Seconds before retrying"))),
        (status = 500, description = "server.internal", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 501, description = "server.feature_unsupported", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 503, description = "server.timeout; idempotency.in_progress", body = ProblemDocument, content_type = "application/problem+json", headers(("Retry-After" = u64, description = "Seconds before retrying")))
    )
)]
pub(crate) async fn join<S: WebApiState>(
    State(state): State<S>,
    NamespaceCaller(caller): NamespaceCaller,
    ApiPath(path): ApiPath<GoalPath>,
    key: Option<IdempotencyKey>,
) -> Result<Json<WriteResult<Goal>>, ApiProblem> {
    write_goal(&state, caller, path, key, GoalAction::Join).await
}

#[utoipa::path(post, path = "/v1/namespaces/{namespace}/spaces/{space}/goals/{goal}/pursue", operation_id = "pursue_goal",
    params(("namespace" = String, Path, description = "The namespace's slug or ID"), ("space" = String, Path, description = "Space slug or ID"), ("goal" = String, Path, description = "Goal key or ID"), ("Idempotency-Key" = Option<String>, Header, description = "A unique key for safe retries")),
    responses(
        (status = 200, body = WriteResult<Goal>),
        (status = 401, description = "auth.unauthorized; caller.account_deleted; caller.account_stopped; cli_sign_in.ended; session.ended", body = ProblemDocument, content_type = "application/problem+json", headers(("WWW-Authenticate" = String, description = "Bearer"))),
        (status = 402, description = "A refusal's own code for a limit", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 403, description = "access.role_not_allowed; a refusal's own code for a rule", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 404, description = "not_found.generic", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 409, description = "goal.pursued; goal.role_held; goal.state_invalid; space.held; space.archived", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 422, description = "validation.failed; idempotency.key_reused; idempotency.key_expired", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 429, description = "agent.too_many_writes", body = ProblemDocument, content_type = "application/problem+json", headers(("Retry-After" = u64, description = "Seconds before retrying"))),
        (status = 500, description = "server.internal", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 501, description = "server.feature_unsupported", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 503, description = "server.timeout; idempotency.in_progress", body = ProblemDocument, content_type = "application/problem+json", headers(("Retry-After" = u64, description = "Seconds before retrying")))
    )
)]
pub(crate) async fn pursue<S: WebApiState>(
    State(state): State<S>,
    NamespaceCaller(caller): NamespaceCaller,
    ApiPath(path): ApiPath<GoalPath>,
    key: Option<IdempotencyKey>,
) -> Result<Json<WriteResult<Goal>>, ApiProblem> {
    write_goal(&state, caller, path, key, GoalAction::Pursue).await
}

#[utoipa::path(post, path = "/v1/namespaces/{namespace}/spaces/{space}/goals/{goal}/release", operation_id = "release_goal", request_body = ReleaseRequest,
    params(("namespace" = String, Path, description = "The namespace's slug or ID"), ("space" = String, Path, description = "Space slug or ID"), ("goal" = String, Path, description = "Goal key or ID"), ("Idempotency-Key" = Option<String>, Header, description = "A unique key for safe retries")),
    responses(
        (status = 200, body = WriteResult<Goal>),
        (status = 400, description = "validation.malformed", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 401, description = "auth.unauthorized; caller.account_deleted; caller.account_stopped; cli_sign_in.ended; session.ended", body = ProblemDocument, content_type = "application/problem+json", headers(("WWW-Authenticate" = String, description = "Bearer"))),
        (status = 402, description = "A refusal's own code for a limit", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 403, description = "access.role_not_allowed; a refusal's own code for a rule", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 404, description = "not_found.generic", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 409, description = "goal.not_pursuer; space.held; space.archived", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 413, description = "validation.payload_too_large", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 415, description = "validation.unsupported_media_type", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 422, description = "validation.failed; idempotency.key_reused; idempotency.key_expired", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 429, description = "agent.too_many_writes", body = ProblemDocument, content_type = "application/problem+json", headers(("Retry-After" = u64, description = "Seconds before retrying"))),
        (status = 500, description = "server.internal", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 501, description = "server.feature_unsupported", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 503, description = "server.timeout; idempotency.in_progress", body = ProblemDocument, content_type = "application/problem+json", headers(("Retry-After" = u64, description = "Seconds before retrying")))
    )
)]
pub(crate) async fn release<S: WebApiState>(
    State(state): State<S>,
    NamespaceCaller(caller): NamespaceCaller,
    ApiPath(path): ApiPath<GoalPath>,
    key: Option<IdempotencyKey>,
    ApiJson(request): ApiJson<ReleaseRequest, GOAL_BODY_LIMIT>,
) -> Result<Json<WriteResult<Goal>>, ApiProblem> {
    write_goal(&state, caller, path, key, GoalAction::Release(request)).await
}

async fn goal_write_target<S: WebApiState>(
    state: &S,
    caller: &Caller,
    path: &GoalPath,
    key: Option<IdempotencyKey>,
) -> Result<(String, String, Vec<Uuid>), ApiProblem> {
    if key.is_none() {
        return Ok((path.space.clone(), path.goal.clone(), Vec::new()));
    }
    let space = lorebay_core::read_space(state.library(), caller, &path.space)
        .await?
        .id;
    let goal = lorebay_core::get_goal(state.library(), caller, &space, &path.goal, None)
        .await?
        .goal
        .id;
    Ok((
        space.clone(),
        goal.to_string(),
        vec![Uuid::parse_str(&space).map_err(anyhow::Error::from)?, goal],
    ))
}

async fn write_goal<S: WebApiState>(
    state: &S,
    caller: Caller,
    path: GoalPath,
    key: Option<IdempotencyKey>,
    action: GoalAction,
) -> Result<Json<WriteResult<Goal>>, ApiProblem> {
    let (space, goal, ids) = goal_write_target(state, &caller, &path, key).await?;
    let (method, route) = action.route();
    let body: Option<Value> = if matches!(
        action,
        GoalAction::Join | GoalAction::Pursue | GoalAction::Reopen
    ) {
        None
    } else {
        Some(serde_json::to_value(&action).map_err(anyhow::Error::from)?)
    };
    let keyed = keyed_write(&caller, key, (method, route, ids), body.as_ref())?;
    let target = if key.is_some() {
        CallTarget::Object(TargetKind::Goal, &goal)
    } else {
        CallTarget::Space(&space)
    };
    let call = WriteCall {
        caller: &caller,
        keyed: keyed.as_ref(),
        operation: action.operation(),
        target,
    };
    if key.is_some() {
        lorebay_core::authorize_repeat(state.library(), &caller, call.operation, target).await?;
    }
    let result = write_once(state.library(), call, async |write| {
        let result = apply_action(write, &caller, (&space, &goal), action).await?;
        let outcome = RecordedOutcome::builder()
            .status(200_u16)
            .result_ids(vec![result.id])
            .build();
        Ok::<_, ApiProblem>((result, outcome))
    })
    .await?;
    let goal = match result {
        Written::First(goal) => goal,
        Written::Repeated(outcome) => {
            let id = outcome
                .result_ids
                .first()
                .ok_or_else(|| anyhow::anyhow!("Missing recorded goal ID"))?;
            lorebay_core::get_goal(state.library(), &caller, &space, &id.to_string(), None)
                .await?
                .goal
        }
    };
    Ok(Json(WriteResult::done(goal)))
}

async fn apply_action(
    write: &mut Write<'_>,
    caller: &Caller,
    (space, goal): (&str, &str),
    action: GoalAction,
) -> Result<Goal, GoalError> {
    let pursuit = PursuitTarget {
        path_space: Some(space),
        goal_id: goal,
    };
    match action {
        GoalAction::Change(input) => {
            lorebay_core::change_goal(write, caller, space, goal, input).await
        }
        GoalAction::Drop(input) => lorebay_core::drop_goal(write, caller, space, goal, input).await,
        GoalAction::Gates(input) => {
            lorebay_core::change_goal_gates(write, caller, space, goal, input).await
        }
        GoalAction::Join => lorebay_core::join_goal(write, caller, pursuit).await,
        GoalAction::Pursue => lorebay_core::pursue_goal(write, caller, pursuit).await,
        GoalAction::Release(input) => {
            lorebay_core::release_goal(write, caller, pursuit, &input.reason).await
        }
        GoalAction::Reopen => lorebay_core::reopen_goal(write, caller, space, goal).await,
    }
}
