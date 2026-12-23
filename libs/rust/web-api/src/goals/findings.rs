use axum::Json;
use axum::extract::State;
use axum::http::StatusCode;
use lorebay_core::{
    CallTarget, Caller, GoalError, GoalVerdict, NewFinding, NewGoalReading, PursuitTarget,
    RecordedFinding, TargetKind, WriteCall, WriteOperation, Written, write_once,
};
use lorebay_http::{IdempotencyKey, RecordedOutcome, WriteResult};
use lorebay_problem::ProblemDocument;
use serde::{Deserialize, Serialize};
use typed_builder::TypedBuilder;
use utoipa::ToSchema;
use uuid::Uuid;

use super::GOAL_BODY_LIMIT;
use crate::WebApiState;
use crate::extract::{ApiJson, ApiPath, NamespaceCaller};
use crate::idempotency::keyed_write;
use crate::problems::ApiProblem;

pub(super) const FINDINGS_ROUTE: &str =
    "/namespaces/{namespace}/spaces/{space}/goals/{goal}/checks/{check}/findings";

#[derive(Clone, Debug, Deserialize, Serialize, ToSchema, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct CheckPath {
    /// The containing space, with its current slug.
    space: String,
    /// The goal's key or ID.
    goal: String,
    /// The check's key or ID.
    check: String,
}

#[derive(Clone, Debug, Deserialize, Serialize, ToSchema, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
#[serde(deny_unknown_fields)]
pub(crate) struct FindingRequest {
    /// A pass or a fail, on a pass/fail or judgment check.
    verdict: Option<GoalVerdict>,
    /// A measurement, on a target check, in place of a verdict.
    reading: Option<NewGoalReading>,
    /// An `http` or `https` link of at most 2,048 bytes.
    evidence: Option<String>,
    /// At most 2,000 characters, from a person only.
    note: Option<String>,
    /// The terms version the author read; required from a person.
    wording_version: Option<i64>,
}

impl From<FindingRequest> for NewFinding {
    fn from(value: FindingRequest) -> Self {
        Self {
            verdict: value.verdict,
            reading: value.reading,
            evidence: value.evidence,
            note: value.note,
            wording_version: value.wording_version,
        }
    }
}

#[utoipa::path(post, path = "/v1/namespaces/{namespace}/spaces/{space}/goals/{goal}/checks/{check}/findings", operation_id = "add_finding", request_body = FindingRequest,
    params(("namespace" = String, Path, description = "Namespace slug"), ("space" = String, Path, description = "Space slug or ID"), ("goal" = String, Path, description = "Goal key or ID"), ("check" = String, Path, description = "Check key or ID"), ("Idempotency-Key" = Option<String>, Header, description = "A unique key for safe retries")),
    responses(
        (status = 201, body = WriteResult<RecordedFinding>),
        (status = 400, description = "validation.malformed", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 401, description = "auth.unauthorized; caller.account_deleted; cli_sign_in.ended; session.ended", body = ProblemDocument, content_type = "application/problem+json", headers(("WWW-Authenticate" = String, description = "Bearer"))),
        (status = 402, description = "A refusal's own code for a limit", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 403, description = "access.role_not_allowed; a refusal's own code for a rule", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 404, description = "not_found.generic", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 409, description = "goal.check_changed; goal.not_joined; goal.not_target_check; goal.unit_mismatch; goal.state_invalid; space.held; space.archived", body = ProblemDocument, content_type = "application/problem+json"),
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
    ApiPath(path): ApiPath<CheckPath>,
    key: Option<IdempotencyKey>,
    ApiJson(request): ApiJson<FindingRequest, GOAL_BODY_LIMIT>,
) -> Result<(StatusCode, Json<WriteResult<RecordedFinding>>), ApiProblem> {
    let (path, ids) = if key.is_some() {
        keyed_path(&state, &caller, path).await?
    } else {
        (path, Vec::new())
    };
    let keyed = keyed_write(&caller, key, ("POST", FINDINGS_ROUTE, ids), Some(&request))?;
    let target = if keyed.is_some() {
        CallTarget::Object(TargetKind::Goal, &path.goal)
    } else {
        CallTarget::Space(&path.space)
    };
    let call = WriteCall {
        caller: &caller,
        keyed: keyed.as_ref(),
        operation: WriteOperation::AddFinding,
        target,
    };
    if keyed.is_some() {
        lorebay_core::authorize_repeat(state.library(), &caller, call.operation, target).await?;
    }
    let input = NewFinding::from(request);
    let result = write_once(state.library(), call, async |write| {
        let goal = PursuitTarget {
            path_space: Some(&path.space),
            goal_id: &path.goal,
        };
        let recorded =
            lorebay_core::add_finding(write, &caller, goal, &path.check, input.clone()).await?;
        let outcome = RecordedOutcome::builder()
            .status(201_u16)
            .result_ids(vec![recorded.finding.id])
            .build();
        Ok::<_, ApiProblem>((recorded, outcome))
    })
    .await?;
    let recorded = match result {
        Written::First(recorded) => recorded,
        Written::Repeated(outcome) => {
            let id = outcome
                .result_ids
                .first()
                .ok_or_else(|| anyhow::anyhow!("Missing recorded finding ID"))?;
            lorebay_core::read_finding(state.library(), &caller, &path.goal, *id).await?
        }
    };
    Ok((StatusCode::CREATED, Json(WriteResult::done(recorded))))
}

/// A keyed call names the space, goal and check by ID, so a repeat matches however they were named.
async fn keyed_path<S: WebApiState>(
    state: &S,
    caller: &Caller,
    path: CheckPath,
) -> Result<(CheckPath, Vec<Uuid>), ApiProblem> {
    let space = lorebay_core::read_space(state.library(), caller, &path.space)
        .await?
        .id;
    let goal = lorebay_core::get_goal(state.library(), caller, &space, &path.goal, None)
        .await?
        .goal;
    // An ID needs no lookup, so a repeat still answers after the check's removal.
    let check = match Uuid::parse_str(&path.check) {
        Ok(check) => check,
        Err(_) => {
            goal.terms
                .checks
                .iter()
                .find(|check| check.key == path.check)
                .ok_or(GoalError::NotFound)?
                .id
        }
    };
    let ids = vec![
        Uuid::parse_str(&space).map_err(anyhow::Error::from)?,
        goal.id,
        check,
    ];
    let path = CheckPath {
        space,
        goal: goal.id.to_string(),
        check: check.to_string(),
    };
    Ok((path, ids))
}
