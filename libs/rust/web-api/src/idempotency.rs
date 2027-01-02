use std::time::SystemTime;

use lorebay_core::{Caller, LibraryState, Space, record_write_refusal};
use lorebay_http::{IdempotencyCaller, IdempotencyKey, KeyedWrite, RequestDigest, RouteCall};
use serde::Serialize;
use uuid::Uuid;

use crate::problems::ApiProblem;

const RECORDED_REFUSALS: &[&str] = &[
    "agent.not_waiting",
    "goal.change_stale",
    "goal.check_changed",
    "goal.decider_not_allowed",
    "goal.not_pursuer",
    "goal.not_ready",
    "goal.offer_not_allowed",
    "goal.state_invalid",
    "goal.version_changed",
    "knowledge.path_taken",
    "knowledge.proposal_changed",
    "knowledge.proposal_out_of_date",
    "knowledge.proposal_stale",
    "knowledge.rules_limit_reached",
    "request.already_decided",
    "request.already_stale",
    "request.already_withdrawn",
    "request.held_changed",
    "request.not_decider",
    "request.version_changed",
    "request.words_removed",
    "task.state_invalid",
];

/// Returns the HTTP status to record if a decision refusal is terminal, or `None` if retryable.
pub(crate) fn recorded_refusal_status(problem: &ApiProblem) -> Option<u16> {
    let code = problem.problem().code;
    (problem.records_refusal() || RECORDED_REFUSALS.contains(&code.code)).then_some(code.status)
}

/// Returns the HTTP status to record for a refusal code when it is a terminal decision refusal.
pub(crate) fn recorded_refusal_code_status(code: &str, status: u16) -> Option<u16> {
    RECORDED_REFUSALS.contains(&code).then_some(status)
}

/// Records a decision refusal for a person's key so a later outcome ask reports `refused`.
/// Errors are logged and never replace the caller's original refusal.
pub(crate) async fn keep_refusal(
    state: &LibraryState,
    caller: &Caller,
    keyed: Option<&KeyedWrite>,
    problem: &ApiProblem,
) {
    if caller.is_agent() {
        return;
    }
    let Some(keyed) = keyed else {
        return;
    };
    let Some(status) = recorded_refusal_status(problem) else {
        return;
    };
    if let Err(error) = record_write_refusal(state, keyed, status).await {
        let code = problem.problem().code.code;
        tracing::warn!(%error, code, "could not record decision refusal");
    }
}

pub(crate) fn keyed_write(
    caller: &Caller,
    key: Option<IdempotencyKey>,
    (method, route, ids): (&str, &str, Vec<Uuid>),
    request: Option<&impl Serialize>,
) -> Result<Option<KeyedWrite>, ApiProblem> {
    key.map(|key| {
        let call = RouteCall::builder()
            .method(method)
            .route(route)
            .tenant_id(Uuid::parse_str(&caller.tenant_id).map_err(anyhow::Error::from)?)
            .object_ids(ids)
            .build();
        let identity = caller_identity(caller)?;
        let digest = request
            .map_or_else(
                || RequestDigest::route_only(&call),
                |request| RequestDigest::of(&call, request),
            )
            .map_err(|error| ApiProblem::internal(&error))?;
        Ok(KeyedWrite::builder()
            .caller(identity)
            .key(key)
            .call(call)
            .digest(digest)
            .received_at(SystemTime::now())
            .build())
    })
    .transpose()
}

fn caller_identity(caller: &Caller) -> Result<IdempotencyCaller, ApiProblem> {
    if let Some(agent) = &caller.agent {
        return Uuid::parse_str(&agent.id)
            .map(IdempotencyCaller::Agent)
            .map_err(|error| ApiProblem::internal(&error));
    }
    let account = caller.account_id.as_deref().ok_or_else(|| {
        ApiProblem::internal(anyhow::anyhow!("Missing caller account identity").as_ref())
    })?;
    Uuid::parse_str(account)
        .map(IdempotencyCaller::Account)
        .map_err(|error| ApiProblem::internal(&error))
}

pub(crate) async fn resolve_write_space(
    state: &lorebay_core::LibraryState,
    caller: &Caller,
    space: &str,
    operation: lorebay_core::WriteOperation,
) -> Result<String, ApiProblem> {
    Ok(
        resolve_write_space_with_role(state, caller, space, operation)
            .await?
            .id,
    )
}

pub(crate) async fn resolve_write_space_with_role(
    state: &lorebay_core::LibraryState,
    caller: &Caller,
    space: &str,
    operation: lorebay_core::WriteOperation,
) -> Result<Space, ApiProblem> {
    lorebay_core::authorize_repeat(
        state,
        caller,
        operation,
        lorebay_core::CallTarget::Space(space),
    )
    .await?;
    Ok(lorebay_core::read_space(state, caller, space).await?)
}
