use std::future::Future;
use std::pin::Pin;

use axum::Json;
use axum::extract::State;
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Response};
use lorebay_core::{
    ACHIEVEMENT_REQUESTS_SURFACE, CallTarget, Caller, CallerError, ConfirmGoalOutcome, Goal,
    GoalAccept, GoalAcknowledgement, GoalAnswer, GoalApproval, GoalBlock, GoalChanges,
    GoalCheckChange, GoalCheckKind, GoalConfirm, GoalDecline, GoalDrop, GoalError, GoalGateChanges,
    GoalGateEdit, GoalNotYetAnswer, GoalOffer, GoalStandingInput, OnceOutcome, PursuedGoal,
    PursuitTarget, RemovalConfirmation, StepUpWait, TargetKind, Write, WriteCall, WriteOperation,
    Written, write_once, write_once_or_release_or_refuse,
};
use lorebay_http::{IdempotencyKey, RecordedOutcome, WriteResult, present};
use lorebay_problem::ProblemDocument;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use typed_builder::TypedBuilder;
use utoipa::ToSchema;
use uuid::Uuid;

use super::{BudgetRequest, GateRequest, GoalPath, TargetRequest, write_goal_once};
use crate::WebApiState;
use crate::extract::{ApiJson, ApiPath, NamespaceCaller};
use crate::idempotency::{
    keep_refusal, keyed_write, recorded_refusal_code_status, recorded_refusal_status,
};
use crate::person_requests::{WaitingApprovalResponse, is_step_up_channel};
use crate::problems::ApiProblem;
use crate::tasks::read_repeated_suggestion;

const GOAL_ROUTE: &str = "/namespaces/{namespace}/spaces/{space}/goals/{goal}";
const GATES_ROUTE: &str = "/namespaces/{namespace}/spaces/{space}/goals/{goal}/gates";
const DROP_ROUTE: &str = "/namespaces/{namespace}/spaces/{space}/goals/{goal}/drop";
const REOPEN_ROUTE: &str = "/namespaces/{namespace}/spaces/{space}/goals/{goal}/reopen";
const CONFIRM_ROUTE: &str = "/namespaces/{namespace}/spaces/{space}/goals/{goal}/confirm";
const NOT_YET_ROUTE: &str = "/namespaces/{namespace}/spaces/{space}/goals/{goal}/not-yet";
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
    /// The new title, at most 200 characters by default; a server may set another; cannot be null.
    #[serde(default, deserialize_with = "present")]
    #[schema(nullable = false)]
    title: Option<String>,
    /// The new outcome, at most 2,000 characters by default; a server may set another; cannot be null.
    #[serde(default, deserialize_with = "present")]
    #[schema(nullable = false)]
    outcome: Option<String>,
    /// Omission preserves constraints; null or empty text clears them.
    #[serde(default, deserialize_with = "present")]
    constraints: Option<Option<String>>,
    /// The deadline in YYYY-MM-DD, today or later in UTC; cannot be null.
    #[serde(default, deserialize_with = "present")]
    #[schema(nullable = false)]
    due: Option<String>,
    /// Daily, weekly, two_weeks or monthly; cannot be null.
    #[serde(default, deserialize_with = "present")]
    #[schema(nullable = false)]
    cadence: Option<String>,
    /// Omission preserves the budget; null clears it.
    #[serde(default, deserialize_with = "present")]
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
    /// New check words, at most 2,000 characters by default; a server may set another.
    wording: Option<String>,
    /// Omission preserves the evidence requirement; null or empty text clears it.
    #[serde(default, deserialize_with = "present")]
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
    /// New gate wording, at most 2,000 characters by default; a server may set another.
    wording: Option<String>,
    /// The new deciding person's ID or username.
    person: Option<String>,
}

#[derive(Clone, Debug, Deserialize, Serialize, ToSchema, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
#[serde(deny_unknown_fields)]
pub(crate) struct DropRequest {
    /// A nonempty, one-line reason of at most 2,000 characters by default; a server may set another. Optional when confirm is false.
    #[serde(default)]
    reason: String,
    /// True confirms dropping; omission returns the impact preview without changes.
    #[serde(default)]
    confirm: bool,
    /// The confirmation value from the preview response.
    #[serde(default)]
    #[builder(default = None)]
    confirmation: Option<String>,
    /// The goal revision the caller read; a goal changed since is refused.
    #[builder(default = None)]
    revision: Option<i64>,
}

#[derive(Clone, Debug, Deserialize, Serialize, ToSchema, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
#[serde(deny_unknown_fields)]
pub(crate) struct GoalConfirmRequest {
    /// The Achievement request that carries the decision, by ID or key.
    request: Option<String>,
    /// The revision the preview gave; a confirmation needs it.
    revision: Option<i64>,
    /// Every check only an agent says passes, by key.
    #[serde(default)]
    passes: Vec<String>,
    /// True confirms; omission returns the preview without changes.
    #[serde(default)]
    confirm: bool,
    /// The owner's own words, when an agent relays a confirmation.
    quote: Option<String>,
}

#[derive(Clone, Debug, Deserialize, Serialize, ToSchema, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
#[serde(deny_unknown_fields)]
pub(crate) struct GoalNotYetRequest {
    /// The Achievement request that carries the answer, by ID or key.
    request: Option<String>,
    /// The goal revision the caller read; a goal changed since is refused.
    #[builder(default = None)]
    revision: Option<i64>,
    /// The check this Not yet concerns, by key or ID.
    #[builder(default = None)]
    check: Option<String>,
    /// A nonempty, one-line reason of at most 2,000 characters by default; a server may set another.
    reason: String,
    /// The owner's own words, when an agent relays a Not yet answer.
    quote: Option<String>,
}

#[derive(Clone, Debug, Deserialize, Serialize, ToSchema, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
#[serde(deny_unknown_fields)]
pub(crate) struct ReleaseRequest {
    /// Why the agent stops: a nonempty, one-line reason of at most 2,000 characters by default; a server may set another.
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
    Accept(GoalAccept),
    Ack(GoalAcknowledgement),
    Answer(GoalAnswer),
    Approve(GoalApproval),
    Block(GoalBlock),
    Change(GoalChanges),
    Confirm(GoalConfirm),
    Decline(GoalDecline),
    Drop(GoalDrop),
    Gates(GoalGateChanges),
    Join,
    MakeStanding(GoalStandingInput),
    NotYet(GoalNotYetAnswer),
    Offer(GoalOffer),
    ProposeChange(lorebay_core::ProposedGoalChange),
    Release(ReleaseRequest),
    Reopen,
}

impl GoalAction {
    fn edits(&self) -> Option<lorebay_core::GoalApproval> {
        match self {
            Self::Approve(input) if input.edit.has_edits() => Some(input.clone()),
            _ => None,
        }
    }

    /// What a keyed write remembers as sent; some routes take no body.
    fn body(&self) -> Result<Option<Value>, ApiProblem> {
        if matches!(self, Self::Join | Self::Reopen) {
            return Ok(None);
        }
        Ok(Some(
            serde_json::to_value(self).map_err(anyhow::Error::from)?,
        ))
    }

    const fn operation(&self) -> WriteOperation {
        match self {
            Self::Ack(_) => WriteOperation::AckGoal,
            Self::Answer(_) => WriteOperation::AnswerGoal,
            Self::Accept(_) => WriteOperation::AcceptGoal,
            Self::Offer(_) => WriteOperation::OfferGoal,
            Self::Block(_) => WriteOperation::BlockGoal,
            Self::Approve(_) => WriteOperation::ApproveGoal,
            Self::Decline(_) => WriteOperation::DeclineGoal,
            Self::Change(_) => WriteOperation::ChangeGoal,
            Self::Confirm(_) => WriteOperation::ConfirmGoal,
            Self::Drop(_) => WriteOperation::DropGoal,
            Self::Gates(_) => WriteOperation::ChangeGoalGates,
            Self::Join => WriteOperation::JoinGoal,
            Self::MakeStanding(_) => WriteOperation::MakeGoalStanding,
            Self::NotYet(_) => WriteOperation::NotYetGoal,
            Self::Release(_) => WriteOperation::ReleaseGoal,
            Self::Reopen => WriteOperation::ReopenGoal,
            Self::ProposeChange(_) => WriteOperation::ProposeGoalChange,
        }
    }
    const fn route(&self) -> (&'static str, &'static str) {
        match self {
            Self::Approve(_) => (
                "POST",
                "/namespaces/{namespace}/spaces/{space}/goals/{goal}/approve",
            ),
            Self::Decline(_) => (
                "POST",
                "/namespaces/{namespace}/spaces/{space}/goals/{goal}/decline",
            ),
            Self::Ack(_) => (
                "POST",
                "/namespaces/{namespace}/spaces/{space}/goals/{goal}/ack",
            ),
            Self::Accept(_) => (
                "POST",
                "/namespaces/{namespace}/spaces/{space}/goals/{goal}/accept",
            ),
            Self::Offer(_) => (
                "POST",
                "/namespaces/{namespace}/spaces/{space}/goals/{goal}/offer",
            ),
            Self::Answer(_) => (
                "POST",
                "/namespaces/{namespace}/spaces/{space}/goals/{goal}/answer",
            ),
            Self::Block(_) => (
                "POST",
                "/namespaces/{namespace}/spaces/{space}/goals/{goal}/block",
            ),
            Self::Change(_) => ("PATCH", GOAL_ROUTE),
            Self::Confirm(_) => ("POST", CONFIRM_ROUTE),
            Self::Drop(_) => ("POST", DROP_ROUTE),
            Self::Gates(_) => ("PATCH", GATES_ROUTE),
            Self::Join => ("POST", JOIN_ROUTE),
            Self::MakeStanding(_) => (
                "POST",
                "/namespaces/{namespace}/spaces/{space}/goals/{goal}/make-standing",
            ),
            Self::NotYet(_) => ("POST", NOT_YET_ROUTE),
            Self::Release(_) => ("POST", RELEASE_ROUTE),
            Self::Reopen => ("POST", REOPEN_ROUTE),
            Self::ProposeChange(_) => (
                "POST",
                "/namespaces/{namespace}/spaces/{space}/goals/{goal}/changes",
            ),
        }
    }
}

#[utoipa::path(post, path = "/v1/namespaces/{namespace}/spaces/{space}/goals/{goal}/make-standing", operation_id = "make_goal_standing", request_body = GoalStandingInput,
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
pub(crate) async fn make_standing<S: WebApiState>(
    State(state): State<S>,
    NamespaceCaller(caller): NamespaceCaller,
    ApiPath(path): ApiPath<GoalPath>,
    key: Option<IdempotencyKey>,
    ApiJson(input): ApiJson<GoalStandingInput>,
) -> Result<Response, ApiProblem> {
    write_goal(&state, caller, path, key, GoalAction::MakeStanding(input)).await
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
    ApiJson(request): ApiJson<ChangeRequest>,
) -> Result<Response, ApiProblem> {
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
    ApiJson(request): ApiJson<GateChangesRequest>,
) -> Result<Response, ApiProblem> {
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
        (status = 409, description = "goal.version_changed; goal.state_invalid; request.preview_changed; space.held; space.archived", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 413, description = "validation.payload_too_large", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 415, description = "validation.unsupported_media_type", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 422, description = "validation.failed; unconfirmed preview returns impact lines and structured effects; idempotency.key_reused; idempotency.key_expired", body = ProblemDocument, content_type = "application/problem+json"),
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
    ApiJson(request): ApiJson<DropRequest>,
) -> Result<Response, ApiProblem> {
    write_goal(
        &state,
        caller,
        path,
        key,
        GoalAction::Drop(GoalDrop {
            reason: request.reason,
            confirm: RemovalConfirmation::from_wire(Some(request.confirm), request.confirmation),
            revision: request.revision,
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
) -> Result<Response, ApiProblem> {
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
) -> Result<Response, ApiProblem> {
    write_goal(&state, caller, path, key, GoalAction::Join).await
}

#[utoipa::path(post, path = "/v1/namespaces/{namespace}/spaces/{space}/goals/{goal}/pursue", operation_id = "pursue_goal",
    params(("namespace" = String, Path, description = "The namespace's slug or ID"), ("space" = String, Path, description = "Space slug or ID"), ("goal" = String, Path, description = "Goal key or ID"), ("Idempotency-Key" = Option<String>, Header, description = "A unique key for safe retries")),
    responses(
        (status = 200, body = WriteResult<PursuedGoal>),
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
) -> Result<Json<WriteResult<PursuedGoal>>, ApiProblem> {
    let (space, goal, ids) = goal_write_target(&state, &caller, &path, key).await?;
    let keyed = keyed_write(&caller, key, ("POST", PURSUE_ROUTE, ids), None::<&Value>)?;
    let target = if key.is_some() {
        CallTarget::Object(TargetKind::Goal, &goal)
    } else {
        CallTarget::Space(&space)
    };
    let call = WriteCall {
        caller: &caller,
        keyed: keyed.as_ref(),
        operation: WriteOperation::PursueGoal,
        target,
    };
    let pursued = write_goal_once(
        state.library(),
        call,
        StatusCode::OK,
        async |write| {
            let pursuit = PursuitTarget {
                path_space: Some(&space),
                goal_id: &goal,
            };
            let pursued = lorebay_core::pursue_goal(write, &caller, pursuit).await?;
            let id = pursued.goal.id;
            Ok((pursued, id))
        },
        async |id| Ok(lorebay_core::read_pursuit(state.library(), &caller, &id.to_string()).await?),
    )
    .await?;
    Ok(Json(WriteResult::done(pursued)))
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
    ApiJson(request): ApiJson<ReleaseRequest>,
) -> Result<Response, ApiProblem> {
    write_goal(&state, caller, path, key, GoalAction::Release(request)).await
}

#[utoipa::path(post, path = "/v1/namespaces/{namespace}/spaces/{space}/goals/{goal}/confirm", operation_id = "confirm_goal", request_body = GoalConfirmRequest,
    params(("namespace" = String, Path, description = "The namespace's slug or ID"), ("space" = String, Path, description = "Space slug or ID"), ("goal" = String, Path, description = "Goal key or ID"), ("Idempotency-Key" = Option<String>, Header, description = "A unique key for safe retries")),
    responses(
        (status = 200, body = WriteResult<GoalDecisionResponse>),
        (status = 202, body = WaitingApprovalResponse),
        (status = 400, description = "validation.malformed", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 401, description = "auth.unauthorized; caller.account_deleted; caller.account_stopped; cli_sign_in.ended; session.ended", body = ProblemDocument, content_type = "application/problem+json", headers(("WWW-Authenticate" = String, description = "Bearer"))),
        (status = 402, description = "A refusal's own code for a limit", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 403, description = "caller.person_only; access.role_not_allowed; request.relay_not_allowed; a refusal's own code for a rule", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 404, description = "not_found.generic", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 409, description = "idempotency.not_recorded; goal.state_invalid; goal.not_ready; goal.check_changed; request.already_decided; request.already_stale; request.already_withdrawn; space.held; space.archived", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 413, description = "validation.payload_too_large", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 415, description = "validation.unsupported_media_type", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 422, description = "validation.failed; idempotency.key_reused; idempotency.key_expired", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 500, description = "server.internal", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 501, description = "server.feature_unsupported", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 503, description = "server.timeout; idempotency.in_progress", body = ProblemDocument, content_type = "application/problem+json", headers(("Retry-After" = u64, description = "Seconds before retrying")))
    )
)]
pub(crate) async fn confirm<S: WebApiState>(
    State(state): State<S>,
    NamespaceCaller(caller): NamespaceCaller,
    ApiPath(path): ApiPath<GoalPath>,
    key: Option<IdempotencyKey>,
    ApiJson(request): ApiJson<GoalConfirmRequest>,
) -> Result<Response, ApiProblem> {
    let action = GoalAction::Confirm(GoalConfirm {
        request: request.request,
        revision: request.revision,
        passes: request.passes,
        confirm: request.confirm,
        quote: request.quote,
    });
    write_goal(&state, caller, path, key, action).await
}

#[utoipa::path(post, path = "/v1/namespaces/{namespace}/spaces/{space}/goals/{goal}/not-yet", operation_id = "not_yet_goal", request_body = GoalNotYetRequest,
    params(("namespace" = String, Path, description = "The namespace's slug or ID"), ("space" = String, Path, description = "Space slug or ID"), ("goal" = String, Path, description = "Goal key or ID"), ("Idempotency-Key" = Option<String>, Header, description = "A unique key for safe retries")),
    responses(
        (status = 200, body = WriteResult<GoalDecisionResponse>),
        (status = 202, body = WaitingApprovalResponse),
        (status = 400, description = "validation.malformed", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 401, description = "auth.unauthorized; caller.account_deleted; caller.account_stopped; cli_sign_in.ended; session.ended", body = ProblemDocument, content_type = "application/problem+json", headers(("WWW-Authenticate" = String, description = "Bearer"))),
        (status = 402, description = "A refusal's own code for a limit", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 403, description = "caller.person_only; access.role_not_allowed; request.relay_not_allowed; a refusal's own code for a rule", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 404, description = "not_found.generic", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 409, description = "idempotency.not_recorded; goal.version_changed; goal.state_invalid; goal.not_ready; request.already_decided; request.already_stale; request.already_withdrawn; space.held; space.archived", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 413, description = "validation.payload_too_large", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 415, description = "validation.unsupported_media_type", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 422, description = "validation.failed; idempotency.key_reused; idempotency.key_expired", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 500, description = "server.internal", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 501, description = "server.feature_unsupported", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 503, description = "server.timeout; idempotency.in_progress", body = ProblemDocument, content_type = "application/problem+json", headers(("Retry-After" = u64, description = "Seconds before retrying")))
    )
)]
pub(crate) async fn not_yet<S: WebApiState>(
    State(state): State<S>,
    NamespaceCaller(caller): NamespaceCaller,
    ApiPath(path): ApiPath<GoalPath>,
    (key, headers): (Option<IdempotencyKey>, HeaderMap),
    ApiJson(request): ApiJson<GoalNotYetRequest>,
) -> Result<Response, ApiProblem> {
    let action = GoalAction::NotYet(GoalNotYetAnswer {
        from_step_up_page: is_step_up_channel(&headers),
        request: request.request,
        revision: request.revision,
        check: request.check,
        reason: request.reason,
        quote: request.quote,
    });
    write_goal(&state, caller, path, key, action).await
}

#[utoipa::path(post, path = "/v1/namespaces/{namespace}/spaces/{space}/goals/{goal}/ack", operation_id = "ack_goal", request_body = GoalAcknowledgement,
    params(("namespace" = String, Path, description = "The namespace's slug or ID"), ("space" = String, Path, description = "Space slug or ID"), ("goal" = String, Path, description = "Goal key or ID"), ("Idempotency-Key" = Option<String>, Header, description = "A unique key for safe retries")),
    responses(
        (status = 200, body = WriteResult<GoalDecisionResponse>),
        (status = 202, body = WaitingApprovalResponse),
        (status = 400, description = "validation.malformed", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 401, description = "auth.unauthorized; caller.account_deleted; caller.account_stopped; cli_sign_in.ended; session.ended", body = ProblemDocument, content_type = "application/problem+json", headers(("WWW-Authenticate" = String, description = "Bearer"))),
        (status = 402, description = "A refusal's own code for a limit", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 403, description = "caller.person_only; request.not_decider; access.role_not_allowed; request.relay_not_allowed; a refusal's own code for a rule", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 404, description = "not_found.generic", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 409, description = "goal.state_invalid; request.already_decided; request.already_stale; request.already_withdrawn; space.held; space.archived", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 413, description = "validation.payload_too_large", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 415, description = "validation.unsupported_media_type", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 422, description = "validation.failed; idempotency.key_reused; idempotency.key_expired", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 500, description = "server.internal", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 501, description = "server.feature_unsupported", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 503, description = "server.timeout; idempotency.in_progress", body = ProblemDocument, content_type = "application/problem+json", headers(("Retry-After" = u64, description = "Seconds before retrying")))
    )
)]
pub(crate) async fn ack<S: WebApiState>(
    State(state): State<S>,
    NamespaceCaller(caller): NamespaceCaller,
    ApiPath(path): ApiPath<GoalPath>,
    (key, _headers): (Option<IdempotencyKey>, HeaderMap),
    ApiJson(request): ApiJson<GoalAcknowledgement>,
) -> Result<Response, ApiProblem> {
    let action = GoalAction::Ack(request);
    write_goal(&state, caller, path, key, action).await
}

#[utoipa::path(post, path = "/v1/namespaces/{namespace}/spaces/{space}/goals/{goal}/answer", operation_id = "answer_goal", request_body = GoalAnswer,
    params(("namespace" = String, Path, description = "The namespace's slug or ID"), ("space" = String, Path, description = "Space slug or ID"), ("goal" = String, Path, description = "Goal key or ID"), ("Idempotency-Key" = Option<String>, Header, description = "A unique key for safe retries")),
    responses(
        (status = 200, body = WriteResult<GoalDecisionResponse>),
        (status = 202, body = WaitingApprovalResponse),
        (status = 400, description = "validation.malformed", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 401, description = "auth.unauthorized; caller.account_deleted; caller.account_stopped; cli_sign_in.ended; session.ended", body = ProblemDocument, content_type = "application/problem+json", headers(("WWW-Authenticate" = String, description = "Bearer"))),
        (status = 402, description = "A refusal's own code for a limit", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 403, description = "caller.person_only; request.not_decider; access.role_not_allowed; request.relay_not_allowed; a refusal's own code for a rule", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 404, description = "not_found.generic", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 409, description = "idempotency.not_recorded; goal.state_invalid; goal.not_pursuer; goal.not_ready; request.already_decided; request.already_stale; request.already_withdrawn; space.held; space.archived", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 413, description = "validation.payload_too_large", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 415, description = "validation.unsupported_media_type", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 422, description = "validation.failed; idempotency.key_reused; idempotency.key_expired", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 500, description = "server.internal", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 501, description = "server.feature_unsupported", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 503, description = "server.timeout; idempotency.in_progress", body = ProblemDocument, content_type = "application/problem+json", headers(("Retry-After" = u64, description = "Seconds before retrying")))
    )
)]
pub(crate) async fn answer<S: WebApiState>(
    State(state): State<S>,
    NamespaceCaller(caller): NamespaceCaller,
    ApiPath(path): ApiPath<GoalPath>,
    (key, _headers): (Option<IdempotencyKey>, HeaderMap),
    ApiJson(request): ApiJson<GoalAnswer>,
) -> Result<Response, ApiProblem> {
    let action = GoalAction::Answer(request);
    write_goal(&state, caller, path, key, action).await
}

#[utoipa::path(post, path = "/v1/namespaces/{namespace}/spaces/{space}/goals/{goal}/block", operation_id = "block_goal", request_body = GoalBlock,
    params(("namespace" = String, Path, description = "The namespace's slug or ID"), ("space" = String, Path, description = "Space slug or ID"), ("goal" = String, Path, description = "Goal key or ID"), ("Idempotency-Key" = Option<String>, Header, description = "A unique key for safe retries")),
    responses(
        (status = 200, body = WriteResult<Goal>),
        (status = 400, description = "validation.malformed", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 401, description = "auth.unauthorized; caller.account_deleted; caller.account_stopped; cli_sign_in.ended; session.ended", body = ProblemDocument, content_type = "application/problem+json", headers(("WWW-Authenticate" = String, description = "Bearer"))),
        (status = 402, description = "A refusal's own code for a limit", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 403, description = "access.role_not_allowed; a refusal's own code for a rule", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 404, description = "not_found.generic", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 409, description = "goal.state_invalid; goal.not_pursuer; space.held; space.archived", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 413, description = "validation.payload_too_large", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 415, description = "validation.unsupported_media_type", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 422, description = "validation.failed; idempotency.key_reused; idempotency.key_expired", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 500, description = "server.internal", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 501, description = "server.feature_unsupported", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 503, description = "server.timeout; idempotency.in_progress", body = ProblemDocument, content_type = "application/problem+json", headers(("Retry-After" = u64, description = "Seconds before retrying")))
    )
)]
pub(crate) async fn block<S: WebApiState>(
    State(state): State<S>,
    NamespaceCaller(caller): NamespaceCaller,
    ApiPath(path): ApiPath<GoalPath>,
    (key, _headers): (Option<IdempotencyKey>, HeaderMap),
    ApiJson(request): ApiJson<GoalBlock>,
) -> Result<Response, ApiProblem> {
    let action = GoalAction::Block(request);
    write_goal(&state, caller, path, key, action).await
}

/// What a goal write answers: the goal, or what its confirmation waits for.
enum Applied {
    Done(Box<Goal>),
    Waiting(StepUpWait),
}

pub(super) async fn goal_write_target<S: WebApiState>(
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

fn require_decision_caller<S: WebApiState>(
    state: &S,
    caller: &Caller,
    action: &GoalAction,
) -> Result<(), CallerError> {
    if matches!(action, GoalAction::Confirm(_) | GoalAction::NotYet(_))
        && caller.is_agent()
        && !state
            .library()
            .settings()
            .released
            .contains(ACHIEVEMENT_REQUESTS_SURFACE)
    {
        return Err(CallerError::PersonRequired);
    }
    Ok(())
}

async fn write_goal<S: WebApiState>(
    state: &S,
    caller: Caller,
    path: GoalPath,
    key: Option<IdempotencyKey>,
    action: GoalAction,
) -> Result<Response, ApiProblem> {
    require_decision_caller(state, &caller, &action)?;
    let (space, goal, ids) = goal_write_target(state, &caller, &path, key).await?;
    let (method, route) = action.route();
    let body = action.body()?;
    let keyed = keyed_write(&caller, key, (method, route, ids), body.as_ref())?;
    let target = if key.is_some() {
        CallTarget::Object(TargetKind::Goal, &goal)
    } else {
        CallTarget::Space(&space)
    };
    let edit = action.edits();
    let operation = action.operation();
    let call = WriteCall {
        caller: &caller,
        keyed: keyed.as_ref(),
        operation,
        target,
    };
    if key.is_some() {
        lorebay_core::authorize_repeat(state.library(), &caller, operation, target).await?;
    }
    let apply = async |write: &mut Write<'_>| {
        apply_goal_action(write, &caller, (&space, &goal), action).await
    };
    let records_refusal = is_goal_decision(operation) && !caller.is_agent();
    let refusal = |exit: &GoalWriteExit| {
        records_refusal
            .then(|| goal_write_refusal_status(exit))
            .flatten()
    };
    let written = match write_once_or_release_or_refuse(state.library(), call, refusal, apply).await
    {
        Err(GoalWriteExit::NeedsClick(wait)) => return Ok(needs_click_response(*wait)),
        Err(GoalWriteExit::Waiting(wait)) => {
            record_cli_opener(state, &caller, &wait, edit.as_ref()).await?;
            return applied_response(state, &caller, operation, Applied::Waiting(*wait)).await;
        }
        Ok(value) => value,
        Err(error) => {
            let problem = record_relay_opener(state, &caller, error).await;
            if records_refusal {
                keep_refusal(state.library(), &caller, keyed.as_ref(), &problem).await;
            }
            return Err(problem);
        }
    };
    let applied = match written {
        Written::First(applied) => applied,
        Written::Repeated(outcome) => recorded_goal(state, &caller, &space, outcome).await?,
    };
    if let Applied::Waiting(wait) = &applied {
        record_cli_opener(state, &caller, wait, edit.as_ref()).await?;
    }
    applied_response(state, &caller, operation, applied).await
}

fn is_goal_decision(operation: WriteOperation) -> bool {
    matches!(
        operation,
        WriteOperation::AcceptGoal
            | WriteOperation::ApproveGoal
            | WriteOperation::DeclineGoal
            | WriteOperation::ConfirmGoal
            | WriteOperation::NotYetGoal
            | WriteOperation::AnswerGoal
    )
}

fn goal_write_refusal_status(exit: &GoalWriteExit) -> Option<u16> {
    match exit {
        GoalWriteExit::Transport(problem) => recorded_refusal_status(problem),
        GoalWriteExit::Goal(GoalError::DeciderNotAllowed(_)) => Some(StatusCode::CONFLICT.as_u16()),
        GoalWriteExit::Goal(error) => error.problem().and_then(|problem| {
            recorded_refusal_code_status(problem.code.code, problem.code.status)
        }),
        _ => None,
    }
}

async fn apply_goal_action(
    write: &mut Write<'_>,
    caller: &Caller,
    target: (&str, &str),
    action: GoalAction,
) -> Result<OnceOutcome<Applied>, GoalWriteExit> {
    let operation = action.operation();
    let applied = apply_action(write, caller, target, action).await?;
    if operation == WriteOperation::ApproveGoal
        && let Applied::Waiting(wait) = applied
    {
        return Err(GoalWriteExit::Waiting(Box::new(wait)));
    }
    let outcome = match &applied {
        Applied::Done(goal) => RecordedOutcome::builder()
            .status(
                if operation == WriteOperation::ProposeGoalChange {
                    StatusCode::CREATED
                } else {
                    StatusCode::OK
                }
                .as_u16(),
            )
            .result_ids(vec![goal.id])
            .build(),
        Applied::Waiting(_) => return Ok(OnceOutcome::Release(applied)),
    };
    Ok(OnceOutcome::Record(applied, outcome))
}

#[derive(Clone, Debug, Serialize, ToSchema, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
struct GoalDecisionResponse {
    #[serde(flatten)]
    goal: Goal,
    /// Words the relaying agent tells its person about their emailed copy.
    #[serde(skip_serializing_if = "Option::is_none")]
    say: Option<String>,
}

fn waiting_response(wait: StepUpWait) -> Response {
    (
        StatusCode::ACCEPTED,
        Json(WaitingApprovalResponse::from(wait)),
    )
        .into_response()
}

fn needs_click_response(wait: StepUpWait) -> Response {
    (
        StatusCode::ACCEPTED,
        Json(WaitingApprovalResponse::needs_click(wait)),
    )
        .into_response()
}

async fn applied_response<S: WebApiState>(
    state: &S,
    caller: &Caller,
    operation: WriteOperation,
    applied: Applied,
) -> Result<Response, ApiProblem> {
    let goal = match applied {
        Applied::Done(goal) => goal,
        Applied::Waiting(wait) => return Ok(waiting_response(wait)),
    };
    if !matches!(
        operation,
        WriteOperation::AckGoal
            | WriteOperation::AnswerGoal
            | WriteOperation::AcceptGoal
            | WriteOperation::OfferGoal
            | WriteOperation::ApproveGoal
            | WriteOperation::DeclineGoal
            | WriteOperation::ConfirmGoal
            | WriteOperation::NotYetGoal
    ) {
        let status = if operation == WriteOperation::ProposeGoalChange {
            StatusCode::CREATED
        } else {
            StatusCode::OK
        };
        return Ok((status, Json(WriteResult::done(*goal))).into_response());
    }
    let say =
        lorebay_core::relay_copy_say(state.library(), caller, operation, &goal.id.to_string())
            .await?;
    Ok(Json(WriteResult::done(GoalDecisionResponse { goal: *goal, say })).into_response())
}

async fn record_cli_opener<S: WebApiState>(
    state: &S,
    caller: &Caller,
    wait: &StepUpWait,
    edit: Option<&GoalApproval>,
) -> Result<(), ApiProblem> {
    if caller.channel == Some(lorebay_core::ActorChannel::Cli)
        && wait.destination.is_some()
        && let Some(request_id) = &wait.request_id
    {
        lorebay_core::record_step_up_opener(
            state.library(),
            caller,
            Uuid::parse_str(request_id).map_err(anyhow::Error::from)?,
            None,
            edit,
        )
        .await?;
    }
    Ok(())
}

async fn record_relay_opener<S: WebApiState>(
    state: &S,
    caller: &Caller,
    error: GoalWriteExit,
) -> ApiProblem {
    let error = match error {
        GoalWriteExit::Goal(error) => error,
        GoalWriteExit::Transport(error) => return error,
        GoalWriteExit::NeedsClick(wait) | GoalWriteExit::Waiting(wait) => {
            return GoalError::NeedsClick(wait).into();
        }
    };
    if let GoalError::StepUpRelay {
        request_id,
        tool_name,
        ..
    } = &error
        && let Err(opener_error) = lorebay_core::record_step_up_opener(
            state.library(),
            caller,
            *request_id,
            Some(tool_name),
            None,
        )
        .await
    {
        return opener_error.into();
    }
    error.into()
}

/// Reads again the goal a keyed write already answered.
async fn recorded_goal<S: WebApiState>(
    state: &S,
    caller: &Caller,
    space: &str,
    outcome: RecordedOutcome,
) -> Result<Applied, ApiProblem> {
    let id = outcome
        .result_ids
        .first()
        .ok_or_else(|| anyhow::anyhow!("Missing recorded goal ID"))?;
    let read =
        lorebay_core::get_goal(state.library(), caller, space, &id.to_string(), None).await?;
    Ok(Applied::Done(Box::new(read.goal)))
}

type GoalFuture<'a> = Pin<Box<dyn Future<Output = Result<Applied, GoalError>> + Send + 'a>>;

fn confirm_applied(outcome: ConfirmGoalOutcome) -> Applied {
    match outcome {
        ConfirmGoalOutcome::Done(goal) => Applied::Done(goal),
        ConfirmGoalOutcome::Waiting(wait) => Applied::Waiting(wait),
    }
}

fn done_applied(goal: Goal) -> Applied {
    Applied::Done(Box::new(goal))
}

// Box each branch's future without constructing it on this dispatcher's stack.
macro_rules! box_action {
    (confirm: $f:ident($($arg:expr),+)) => {
        Box::pin(async move { lorebay_core::$f($($arg),+).await.map(confirm_applied) })
    };
    ($f:ident($($arg:expr),+)) => {
        Box::pin(async move { lorebay_core::$f($($arg),+).await.map(done_applied) })
    };
}

fn apply_action<'a>(
    write: &'a mut Write<'_>,
    caller: &'a Caller,
    (space, goal): (&'a str, &'a str),
    action: GoalAction,
) -> GoalFuture<'a> {
    let pursuit = PursuitTarget {
        path_space: Some(space),
        goal_id: goal,
    };
    match action {
        GoalAction::Approve(input) => {
            box_action!(confirm: approve_goal(write, caller, pursuit, input))
        }
        GoalAction::Decline(input) => box_action!(decline_goal(write, caller, pursuit, input)),
        GoalAction::Confirm(input) => {
            box_action!(confirm: confirm_goal(write, caller, pursuit, input))
        }
        GoalAction::NotYet(input) => {
            box_action!(confirm: not_yet_goal(write, caller, pursuit, input))
        }
        GoalAction::Ack(input) => box_action!(ack_goal(write, caller, pursuit, input)),
        GoalAction::Accept(input) => box_action!(accept_goal(write, caller, pursuit, input)),
        GoalAction::Offer(input) => box_action!(offer_goal(write, caller, pursuit, input)),
        GoalAction::Answer(input) => box_action!(answer_goal(write, caller, pursuit, input)),
        GoalAction::Block(input) => box_action!(block_goal(write, caller, pursuit, input)),
        GoalAction::Change(input) => box_action!(change_goal(write, caller, space, goal, input)),
        GoalAction::Drop(input) => box_action!(drop_goal(write, caller, space, goal, input)),
        GoalAction::Gates(input) => {
            box_action!(change_goal_gates(write, caller, space, goal, input))
        }
        GoalAction::Join => box_action!(join_goal(write, caller, pursuit)),
        GoalAction::Release(input) => {
            box_action!(release_goal(write, caller, pursuit, &input.reason))
        }
        GoalAction::Reopen => box_action!(reopen_goal(write, caller, space, goal)),
        GoalAction::MakeStanding(input) => {
            box_action!(make_goal_standing(write, caller, space, goal, input))
        }
        GoalAction::ProposeChange(input) => {
            box_action!(propose_goal_change(write, caller, pursuit, input))
        }
    }
}

#[utoipa::path(post, path = "/v1/namespaces/{namespace}/spaces/{space}/goals/{goal}/approve", operation_id = "approve_goal", request_body = GoalApproval,
    params(("namespace" = String, Path, description = "The namespace's slug or ID"), ("space" = String, Path, description = "Space slug or ID"), ("goal" = String, Path, description = "Goal key or ID"), ("Idempotency-Key" = Option<String>, Header, description = "A unique key for safe retries")),
    responses(
        (status = 200, body = WriteResult<GoalDecisionResponse>),
        (status = 202, body = WaitingApprovalResponse),
        (status = 400, description = "validation.malformed", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 401, description = "auth.unauthorized; caller.account_deleted; caller.account_stopped; cli_sign_in.ended; session.ended", body = ProblemDocument, content_type = "application/problem+json", headers(("WWW-Authenticate" = String, description = "Bearer"))),
        (status = 402, description = "A refusal's own code for a limit", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 403, description = "access.role_not_allowed; request.relay_not_allowed; a refusal's own code for a rule", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 404, description = "not_found.generic", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 409, description = "idempotency.not_recorded; goal.version_changed; goal.decider_not_allowed; goal.state_invalid; goal.not_ready; request.already_decided; request.already_stale; request.already_withdrawn; space.held; space.archived", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 413, description = "validation.payload_too_large", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 415, description = "validation.unsupported_media_type", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 422, description = "validation.failed; idempotency.key_reused; idempotency.key_expired", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 500, description = "server.internal", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 501, description = "server.feature_unsupported", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 503, description = "server.timeout; idempotency.in_progress", body = ProblemDocument, content_type = "application/problem+json", headers(("Retry-After" = u64, description = "Seconds before retrying")))
    )
)]
pub(crate) async fn approve<S: WebApiState>(
    State(state): State<S>,
    NamespaceCaller(caller): NamespaceCaller,
    ApiPath(path): ApiPath<GoalPath>,
    (key, headers): (Option<IdempotencyKey>, HeaderMap),
    ApiJson(mut input): ApiJson<GoalApproval>,
) -> Result<Response, ApiProblem> {
    input.from_step_up_page = is_step_up_channel(&headers);
    write_goal(&state, caller, path, key, GoalAction::Approve(input)).await
}

#[utoipa::path(post, path = "/v1/namespaces/{namespace}/spaces/{space}/goals/{goal}/decline", operation_id = "decline_goal", request_body = GoalDecline,
    params(("namespace" = String, Path, description = "The namespace's slug or ID"), ("space" = String, Path, description = "Space slug or ID"), ("goal" = String, Path, description = "Goal key or ID"), ("Idempotency-Key" = Option<String>, Header, description = "A unique key for safe retries")),
    responses(
        (status = 200, body = WriteResult<GoalDecisionResponse>),
        (status = 202, body = WaitingApprovalResponse),
        (status = 400, description = "validation.malformed", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 401, description = "auth.unauthorized; caller.account_deleted; caller.account_stopped; cli_sign_in.ended; session.ended", body = ProblemDocument, content_type = "application/problem+json", headers(("WWW-Authenticate" = String, description = "Bearer"))),
        (status = 402, description = "A refusal's own code for a limit", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 403, description = "access.role_not_allowed; request.relay_not_allowed; a refusal's own code for a rule", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 404, description = "not_found.generic", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 409, description = "idempotency.not_recorded; goal.version_changed; goal.decider_not_allowed; goal.state_invalid; goal.not_ready; request.already_decided; request.already_stale; request.already_withdrawn; space.held; space.archived", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 413, description = "validation.payload_too_large", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 415, description = "validation.unsupported_media_type", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 422, description = "validation.failed; idempotency.key_reused; idempotency.key_expired", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 500, description = "server.internal", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 501, description = "server.feature_unsupported", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 503, description = "server.timeout; idempotency.in_progress", body = ProblemDocument, content_type = "application/problem+json", headers(("Retry-After" = u64, description = "Seconds before retrying")))
    )
)]
pub(crate) async fn decline<S: WebApiState>(
    State(state): State<S>,
    NamespaceCaller(caller): NamespaceCaller,
    ApiPath(path): ApiPath<GoalPath>,
    (key, headers): (Option<IdempotencyKey>, HeaderMap),
    ApiJson(mut input): ApiJson<GoalDecline>,
) -> Result<Response, ApiProblem> {
    input.from_step_up_page = is_step_up_channel(&headers);
    write_goal(&state, caller, path, key, GoalAction::Decline(input)).await
}

enum GoalWriteExit {
    Goal(GoalError),
    NeedsClick(Box<StepUpWait>),
    Transport(ApiProblem),
    Waiting(Box<StepUpWait>),
}
impl From<GoalError> for GoalWriteExit {
    fn from(error: GoalError) -> Self {
        match error {
            GoalError::NeedsClick(wait) => Self::NeedsClick(wait),
            other => Self::Goal(other),
        }
    }
}

impl From<lorebay_http::IdempotencyError> for GoalWriteExit {
    fn from(error: lorebay_http::IdempotencyError) -> Self {
        Self::Transport(error.into())
    }
}
impl From<lorebay_core::SpaceError> for GoalWriteExit {
    fn from(error: lorebay_core::SpaceError) -> Self {
        Self::Transport(error.into())
    }
}
impl From<anyhow::Error> for GoalWriteExit {
    fn from(error: anyhow::Error) -> Self {
        Self::Transport(error.into())
    }
}

const BIND_ROUTE: &str = "/namespaces/{namespace}/spaces/{space}/goals/{goal}/bind";
#[derive(Clone, Debug, Deserialize, Serialize, ToSchema, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
#[serde(deny_unknown_fields)]
pub(crate) struct BindRequest {
    /// A nonblank goal mode on one line, at most 200 characters by default; a server may set another.
    #[schema(min_length = 1)]
    goal_mode: String,
}

/// Records the current pursuer's goal mode and returns fresh bearings.
#[utoipa::path(post, path = "/v1/namespaces/{namespace}/spaces/{space}/goals/{goal}/bind", operation_id = "bind_goal", request_body = BindRequest,
    params(("namespace" = String, Path, description = "The namespace's slug or ID"), ("space" = String, Path, description = "Space slug or ID"), ("goal" = String, Path, description = "Goal key or ID"), ("Idempotency-Key" = Option<String>, Header, description = "A unique key for safe retries")),
    responses(
        (status = 200, body = WriteResult<lorebay_core::BoundGoal>),
        (status = 400, description = "validation.malformed", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 413, description = "validation.payload_too_large", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 415, description = "validation.unsupported_media_type", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 401, description = "auth.unauthorized; caller.account_deleted; caller.account_stopped; cli_sign_in.ended; session.ended", body = ProblemDocument, content_type = "application/problem+json", headers(("WWW-Authenticate" = String, description = "Bearer"))),
        (status = 402, description = "A refusal's own code for a limit", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 403, description = "access.role_not_allowed; a refusal's own code for a rule", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 404, description = "not_found.generic", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 409, description = "goal.not_pursuer; goal.state_invalid; space.held; space.archived", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 422, description = "validation.failed; idempotency.key_reused; idempotency.key_expired", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 429, description = "agent.too_many_writes", body = ProblemDocument, content_type = "application/problem+json", headers(("Retry-After" = u64, description = "Seconds before retrying"))),
        (status = 500, description = "server.internal", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 501, description = "server.feature_unsupported", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 503, description = "server.timeout; idempotency.in_progress", body = ProblemDocument, content_type = "application/problem+json", headers(("Retry-After" = u64, description = "Seconds before retrying")))
    )
)]
pub(crate) async fn bind<S: WebApiState>(
    State(state): State<S>,
    NamespaceCaller(caller): NamespaceCaller,
    ApiPath(path): ApiPath<GoalPath>,
    key: Option<IdempotencyKey>,
    ApiJson(request): ApiJson<BindRequest>,
) -> Result<Json<WriteResult<lorebay_core::BoundGoal>>, ApiProblem> {
    let (space, goal, ids) = goal_write_target(&state, &caller, &path, key).await?;
    let keyed = keyed_write(&caller, key, ("POST", BIND_ROUTE, ids), Some(&request))?;
    let target = if key.is_some() {
        CallTarget::Object(TargetKind::Goal, &goal)
    } else {
        CallTarget::Space(&space)
    };
    let call = WriteCall {
        caller: &caller,
        keyed: keyed.as_ref(),
        operation: WriteOperation::BindGoal,
        target,
    };
    let pursued = write_goal_once(
        state.library(),
        call,
        StatusCode::OK,
        async |write| {
            let pursuit = PursuitTarget {
                path_space: Some(&space),
                goal_id: &goal,
            };
            Ok(lorebay_core::bind_goal(write, &caller, pursuit, &request.goal_mode).await?)
        },
        async |id| Ok(lorebay_core::read_bound_goal(state.library(), &caller, &goal, id).await?),
    )
    .await?;
    Ok(Json(WriteResult::done(pursued)))
}

#[utoipa::path(post, path = "/v1/namespaces/{namespace}/spaces/{space}/goals/{goal}/suggestions", operation_id = "suggest_goal", request_body = lorebay_core::SuggestTaskInput,
    params(("namespace" = String, Path, description = "The namespace's slug or ID"), ("space" = String, Path, description = "Space slug or ID"), ("goal" = String, Path, description = "Goal key or ID"), ("Idempotency-Key" = Option<String>, Header, description = "A unique key for safe retries")),
    responses((status = 201, body = WriteResult<lorebay_core::Suggestion>), (status = 403, description = "access.role_not_allowed; request.relay_not_allowed"), (status = 404, description = "not_found.generic"), (status = 409, description = "goal.state_invalid; space.held; space.archived"), (status = 422, description = "validation.failed"), (status = 429, description = "suggestion.too_many"), (status = 501, description = "server.feature_unsupported")))]
pub(crate) async fn suggest<S: WebApiState>(
    State(state): State<S>,
    NamespaceCaller(caller): NamespaceCaller,
    ApiPath(path): ApiPath<GoalPath>,
    key: Option<IdempotencyKey>,
    ApiJson(input): ApiJson<lorebay_core::SuggestTaskInput>,
) -> Result<(StatusCode, Json<WriteResult<lorebay_core::Suggestion>>), ApiProblem> {
    if !state
        .library()
        .settings()
        .released
        .contains(lorebay_core::SUGGESTIONS_SURFACE)
    {
        return Err(lorebay_core::SuggestionError::Unsupported.into());
    }
    let (space, goal, ids) = goal_write_target(&state, &caller, &path, key).await?;
    let keyed = keyed_write(
        &caller,
        key,
        (
            "POST",
            "/v1/namespaces/{namespace}/spaces/{space}/goals/{goal}/suggestions",
            ids,
        ),
        Some(&input),
    )?;
    let target = if keyed.is_some() {
        CallTarget::Object(TargetKind::Goal, &goal)
    } else {
        CallTarget::Space(&space)
    };
    let call = WriteCall {
        caller: &caller,
        keyed: keyed.as_ref(),
        operation: WriteOperation::SuggestGoal,
        target,
    };
    let suggestion = match write_once(state.library(), call, async |write| {
        let target = PursuitTarget {
            path_space: Some(&space),
            goal_id: &goal,
        };
        let sent = lorebay_core::suggest_goal(write, &caller, target, input).await?;
        let outcome = RecordedOutcome {
            status: 201,
            result_ids: vec![Uuid::parse_str(&sent.id).map_err(anyhow::Error::from)?],
            erasure_entry_id: None,
        };
        Ok::<_, ApiProblem>((sent, outcome))
    })
    .await?
    {
        Written::First(sent) => sent,
        Written::Repeated(outcome) => {
            read_repeated_suggestion(state.library(), &caller, &space, &outcome).await?
        }
    };
    Ok((StatusCode::CREATED, Json(WriteResult::done(suggestion))))
}

#[utoipa::path(post, path = "/v1/namespaces/{namespace}/spaces/{space}/goals/{goal}/changes", operation_id = "propose_goal_change", request_body = lorebay_core::ProposedGoalChange,
    params(("namespace" = String, Path, description = "The namespace's slug or ID"), ("space" = String, Path, description = "Space slug or ID"), ("goal" = String, Path, description = "Goal key or ID"), ("Idempotency-Key" = Option<String>, Header, description = "A unique key for safe retries")),
    responses(
        (status = 201, body = WriteResult<Goal>),
        (status = 400, description = "validation.malformed", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 401, description = "auth.unauthorized; caller.account_deleted; caller.account_stopped; cli_sign_in.ended; session.ended", body = ProblemDocument, content_type = "application/problem+json", headers(("WWW-Authenticate" = String, description = "Bearer"))),
        (status = 402, description = "A refusal's own code for a limit", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 403, description = "access.role_not_allowed; goal.gates_owner_only; a refusal's own code for a rule", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 404, description = "not_found.generic", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 409, description = "idempotency.not_recorded; goal.change_stale; goal.decider_not_allowed; goal.state_invalid; goal.not_ready; request.already_decided; request.already_stale; request.already_withdrawn; space.held; space.archived", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 413, description = "validation.payload_too_large", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 415, description = "validation.unsupported_media_type", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 422, description = "validation.failed; idempotency.key_reused; idempotency.key_expired", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 500, description = "server.internal", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 501, description = "server.feature_unsupported", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 503, description = "server.timeout; idempotency.in_progress", body = ProblemDocument, content_type = "application/problem+json", headers(("Retry-After" = u64, description = "Seconds before retrying")))
    )
)]
pub(crate) async fn propose_change<S: WebApiState>(
    State(state): State<S>,
    NamespaceCaller(caller): NamespaceCaller,
    ApiPath(path): ApiPath<GoalPath>,
    key: Option<IdempotencyKey>,
    ApiJson(input): ApiJson<lorebay_core::ProposedGoalChange>,
) -> Result<Response, ApiProblem> {
    write_goal(&state, caller, path, key, GoalAction::ProposeChange(input)).await
}

#[utoipa::path(post, path = "/v1/namespaces/{namespace}/spaces/{space}/goals/{goal}/edit-review", operation_id = "review_goal_edits",
    params(("namespace" = String, Path), ("space" = String, Path), ("goal" = String, Path)),
    request_body = lorebay_core::GoalEditReviewInput,
    responses(
        (status = 200, body = lorebay_core::EditReview),
        (status = 400, description = "validation.malformed", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 401, description = "auth.unauthorized; caller.account_deleted; caller.account_stopped; cli_sign_in.ended; session.ended", body = ProblemDocument, content_type = "application/problem+json", headers(("WWW-Authenticate" = String, description = "Bearer"))),
        (status = 402, description = "A refusal's own code for a limit", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 403, description = "caller.person_only; access.role_not_allowed; a refusal's own code for a rule", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 404, description = "not_found.generic", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 409, description = "goal.version_changed; goal.change_stale; goal.decider_not_allowed; request.already_decided; request.already_withdrawn; request.already_stale", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 413, description = "validation.payload_too_large", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 415, description = "validation.unsupported_media_type", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 422, description = "validation.failed", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 500, description = "server.internal", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 501, description = "server.feature_unsupported", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 503, description = "server.timeout", body = ProblemDocument, content_type = "application/problem+json", headers(("Retry-After" = u64, description = "Seconds before retrying")))
    ))]
pub(crate) async fn edit_review<S: WebApiState>(
    State(state): State<S>,
    NamespaceCaller(caller): NamespaceCaller,
    ApiPath(path): ApiPath<GoalPath>,
    ApiJson(input): ApiJson<lorebay_core::GoalEditReviewInput>,
) -> Result<Json<lorebay_core::EditReview>, ApiProblem> {
    Ok(Json(
        lorebay_core::review_goal_edits(state.library(), &caller, &path.space, &path.goal, input)
            .await?,
    ))
}

#[utoipa::path(post, path = "/v1/namespaces/{namespace}/spaces/{space}/goals/{goal}/offer", operation_id = "offer_goal", request_body = GoalOffer,
    params(("namespace" = String, Path, description = "The namespace's slug or ID"), ("space" = String, Path, description = "Space slug or ID"), ("goal" = String, Path, description = "Goal key or ID"), ("Idempotency-Key" = Option<String>, Header, description = "A unique key for safe retries")),
    responses(
        (status = 200, body = WriteResult<GoalDecisionResponse>),
        (status = 202, body = WaitingApprovalResponse),
        (status = 400, description = "validation.malformed", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 401, description = "auth.unauthorized; caller.account_deleted; caller.account_stopped; cli_sign_in.ended; session.ended", body = ProblemDocument, content_type = "application/problem+json", headers(("WWW-Authenticate" = String, description = "Bearer"))),
        (status = 402, description = "A refusal's own code for a limit", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 403, description = "caller.person_only; request.not_decider; access.role_not_allowed; request.relay_not_allowed; a refusal's own code for a rule", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 404, description = "not_found.generic", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 409, description = "idempotency.not_recorded; goal.offer_not_allowed; goal.state_invalid; request.already_decided; request.already_stale; request.already_withdrawn; space.held; space.archived", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 413, description = "validation.payload_too_large", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 415, description = "validation.unsupported_media_type", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 422, description = "validation.failed; idempotency.key_reused; idempotency.key_expired", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 500, description = "server.internal", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 501, description = "server.feature_unsupported", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 503, description = "server.timeout; idempotency.in_progress", body = ProblemDocument, content_type = "application/problem+json", headers(("Retry-After" = u64, description = "Seconds before retrying")))
    )
)]
pub(crate) async fn offer<S: WebApiState>(
    State(state): State<S>,
    NamespaceCaller(caller): NamespaceCaller,
    ApiPath(path): ApiPath<GoalPath>,
    (key, _headers): (Option<IdempotencyKey>, HeaderMap),
    ApiJson(request): ApiJson<GoalOffer>,
) -> Result<Response, ApiProblem> {
    let action = GoalAction::Offer(request);
    write_goal(&state, caller, path, key, action).await
}

#[utoipa::path(post, path = "/v1/namespaces/{namespace}/spaces/{space}/goals/{goal}/accept", operation_id = "accept_goal", request_body = GoalAccept,
    params(("namespace" = String, Path, description = "The namespace's slug or ID"), ("space" = String, Path, description = "Space slug or ID"), ("goal" = String, Path, description = "Goal key or ID"), ("Idempotency-Key" = Option<String>, Header, description = "A unique key for safe retries")),
    responses(
        (status = 200, body = WriteResult<GoalDecisionResponse>),
        (status = 202, body = WaitingApprovalResponse),
        (status = 400, description = "validation.malformed", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 401, description = "auth.unauthorized; caller.account_deleted; caller.account_stopped; cli_sign_in.ended; session.ended", body = ProblemDocument, content_type = "application/problem+json", headers(("WWW-Authenticate" = String, description = "Bearer"))),
        (status = 402, description = "A refusal's own code for a limit", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 403, description = "caller.person_only; request.not_decider; access.role_not_allowed; request.relay_not_allowed; a refusal's own code for a rule", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 404, description = "not_found.generic", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 409, description = "idempotency.not_recorded; goal.offer_not_allowed; goal.state_invalid; request.already_decided; request.already_stale; request.already_withdrawn; space.held; space.archived", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 413, description = "validation.payload_too_large", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 415, description = "validation.unsupported_media_type", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 422, description = "validation.failed; idempotency.key_reused; idempotency.key_expired", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 500, description = "server.internal", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 501, description = "server.feature_unsupported", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 503, description = "server.timeout; idempotency.in_progress", body = ProblemDocument, content_type = "application/problem+json", headers(("Retry-After" = u64, description = "Seconds before retrying")))
    )
)]
pub(crate) async fn accept<S: WebApiState>(
    State(state): State<S>,
    NamespaceCaller(caller): NamespaceCaller,
    ApiPath(path): ApiPath<GoalPath>,
    (key, _headers): (Option<IdempotencyKey>, HeaderMap),
    ApiJson(request): ApiJson<GoalAccept>,
) -> Result<Response, ApiProblem> {
    let action = GoalAction::Accept(request);
    write_goal(&state, caller, path, key, action).await
}
