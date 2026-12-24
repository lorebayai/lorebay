use axum::Json;
use axum::extract::State;
use axum::http::StatusCode;
use lorebay_core::{
    CallTarget, Caller, DecisionInput, GoalVerdict, NewFinding, NewGoalReading, NewRound,
    NewRoundFinding, NewRoundFound, NewRoundUsed, PursuitTarget, RecordedRound, TargetKind,
    WriteCall, WriteOperation, Written, write_once,
};
use lorebay_http::{IdempotencyKey, RecordedOutcome, WriteResult};
use lorebay_problem::ProblemDocument;
use serde::{Deserialize, Serialize};
use typed_builder::TypedBuilder;
use utoipa::ToSchema;
use uuid::Uuid;

use super::{GOAL_BODY_LIMIT, GoalPath};
use crate::WebApiState;
use crate::extract::{ApiJson, ApiPath, NamespaceCaller};
use crate::idempotency::keyed_write;
use crate::problems::ApiProblem;

pub(super) const ROUNDS_ROUTE: &str = "/namespaces/{namespace}/spaces/{space}/goals/{goal}/rounds";

#[derive(Clone, Debug, Deserialize, Serialize, ToSchema, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
#[serde(deny_unknown_fields)]
pub(crate) struct RoundRequest {
    /// A short headline of at most 200 characters.
    headline: String,
    /// Decisions recorded in this round.
    #[serde(default)]
    #[builder(default = Vec::new())]
    decisions: Vec<RoundDecisionRequest>,
    /// Facts or evidence items found in this round.
    #[serde(default)]
    #[builder(default = Vec::new())]
    found: Vec<RoundFoundRequest>,
    /// Check findings recorded in this round.
    #[serde(default)]
    #[builder(default = Vec::new())]
    findings: Vec<RoundFindingRequest>,
    /// Existing task results marked as used in this round.
    #[serde(default)]
    #[builder(default = Vec::new())]
    used: Vec<RoundUsedRequest>,
}

#[derive(Clone, Debug, Deserialize, Serialize, ToSchema, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
#[serde(deny_unknown_fields)]
pub(crate) struct RoundDecisionRequest {
    /// What was chosen.
    choice: String,
    /// Why this choice was taken.
    reason: Option<String>,
    /// Alternatives that were ruled out.
    alternatives_ruled_out: Option<String>,
    /// Dead ends already explored.
    dead_ends: Option<String>,
}

#[derive(Clone, Debug, Deserialize, Serialize, ToSchema, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
#[serde(deny_unknown_fields)]
pub(crate) struct RoundFoundRequest {
    /// A short summary of what was found.
    words: String,
    /// An `http` or `https` link of at most 2,048 bytes.
    evidence_link: Option<String>,
}

#[derive(Clone, Debug, Deserialize, Serialize, ToSchema, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
#[serde(deny_unknown_fields)]
pub(crate) struct RoundFindingRequest {
    /// The check's key or ID.
    check: String,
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

#[derive(Clone, Debug, Deserialize, Serialize, ToSchema, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
#[serde(deny_unknown_fields)]
pub(crate) struct RoundUsedRequest {
    /// The task's key or ID.
    task: String,
    /// The task result version number, 1 or more.
    version: i64,
}

impl From<RoundRequest> for NewRound {
    fn from(value: RoundRequest) -> Self {
        Self {
            headline: value.headline,
            decisions: value.decisions.into_iter().map(Into::into).collect(),
            found: value.found.into_iter().map(Into::into).collect(),
            findings: value.findings.into_iter().map(Into::into).collect(),
            used: value.used.into_iter().map(Into::into).collect(),
        }
    }
}

impl From<RoundDecisionRequest> for DecisionInput {
    fn from(value: RoundDecisionRequest) -> Self {
        Self {
            choice: value.choice,
            reason: value.reason,
            alternatives_ruled_out: value.alternatives_ruled_out,
            dead_ends: value.dead_ends,
        }
    }
}

impl From<RoundFoundRequest> for NewRoundFound {
    fn from(value: RoundFoundRequest) -> Self {
        Self {
            words: value.words,
            evidence_link: value.evidence_link,
        }
    }
}

impl From<RoundFindingRequest> for NewRoundFinding {
    fn from(value: RoundFindingRequest) -> Self {
        Self {
            check: value.check,
            finding: NewFinding {
                verdict: value.verdict,
                reading: value.reading,
                evidence: value.evidence,
                note: value.note,
                wording_version: value.wording_version,
            },
        }
    }
}

impl From<RoundUsedRequest> for NewRoundUsed {
    fn from(value: RoundUsedRequest) -> Self {
        Self {
            task: value.task,
            version: value.version,
        }
    }
}

#[utoipa::path(post, path = "/v1/namespaces/{namespace}/spaces/{space}/goals/{goal}/rounds", operation_id = "add_round", request_body = RoundRequest,
    params(("namespace" = String, Path, description = "The namespace's slug or ID"), ("space" = String, Path, description = "Space slug or ID"), ("goal" = String, Path, description = "Goal key or ID"), ("Idempotency-Key" = Option<String>, Header, description = "A unique key for safe retries")),
    responses(
        (status = 201, body = WriteResult<RecordedRound>),
        (status = 400, description = "validation.malformed", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 401, description = "auth.unauthorized; caller.account_deleted; cli_sign_in.ended; session.ended", body = ProblemDocument, content_type = "application/problem+json", headers(("WWW-Authenticate" = String, description = "Bearer"))),
        (status = 402, description = "A refusal's own code for a limit", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 403, description = "access.role_not_allowed; a refusal's own code for a rule", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 404, description = "not_found.generic", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 409, description = "goal.check_changed; goal.not_joined; goal.not_pursued; goal.not_pursuer; goal.not_target_check; goal.unit_mismatch; goal.state_invalid; space.held; space.archived", body = ProblemDocument, content_type = "application/problem+json"),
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
    ApiJson(request): ApiJson<RoundRequest, GOAL_BODY_LIMIT>,
) -> Result<(StatusCode, Json<WriteResult<RecordedRound>>), ApiProblem> {
    let (path, ids) = if key.is_some() {
        keyed_path(&state, &caller, path).await?
    } else {
        (path, Vec::new())
    };
    let keyed = keyed_write(&caller, key, ("POST", ROUNDS_ROUTE, ids), Some(&request))?;
    let target = if keyed.is_some() {
        CallTarget::Object(TargetKind::Goal, &path.goal)
    } else {
        CallTarget::Space(&path.space)
    };
    let call = WriteCall {
        caller: &caller,
        keyed: keyed.as_ref(),
        operation: WriteOperation::AddRound,
        target,
    };
    if keyed.is_some() {
        lorebay_core::authorize_repeat(state.library(), &caller, call.operation, target).await?;
    }
    let input = NewRound::from(request);
    let result = write_once(state.library(), call, async |write| {
        let goal = PursuitTarget {
            path_space: Some(&path.space),
            goal_id: &path.goal,
        };
        let recorded =
            Box::pin(lorebay_core::add_round(write, &caller, goal, input.clone())).await?;
        let outcome = RecordedOutcome::builder()
            .status(201_u16)
            .result_ids(vec![recorded.id])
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
                .ok_or_else(|| anyhow::anyhow!("Missing recorded round ID"))?;
            lorebay_core::read_round(state.library(), &caller, &path.goal, *id).await?
        }
    };
    Ok((StatusCode::CREATED, Json(WriteResult::done(recorded))))
}

/// A keyed call names the space and goal by ID, so a repeat matches however they were named.
async fn keyed_path<S: WebApiState>(
    state: &S,
    caller: &Caller,
    path: GoalPath,
) -> Result<(GoalPath, Vec<Uuid>), ApiProblem> {
    let space = lorebay_core::read_space(state.library(), caller, &path.space)
        .await?
        .id;
    let goal = lorebay_core::get_goal(state.library(), caller, &space, &path.goal, None)
        .await?
        .goal;
    let ids = vec![
        Uuid::parse_str(&space).map_err(anyhow::Error::from)?,
        goal.id,
    ];
    let path = GoalPath {
        space,
        goal: goal.id.to_string(),
    };
    Ok((path, ids))
}
