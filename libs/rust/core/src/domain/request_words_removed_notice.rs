use std::collections::{BTreeSet, HashMap, HashSet};

use sea_orm::DatabaseTransaction;
use uuid::Uuid;

use super::key::{KeyKind, format_key};
use super::person_request_list::effective_requests;
use super::request_decide::live_database_now;
use super::request_reads::conceals_request_details;
use super::space_access::{
    READ_ROLES, readable_space_roles, require_active_person, token_outside_space,
};
use super::stored::require_stored_id;
use crate::entity::space_person_request;
use crate::repository::{PersonRequestRepository, SpaceRepository};
use crate::{
    Allowance, CallContext, CallOperation, CallTarget, Caller, LibraryState, PersonRequestError,
    SpaceAccessError, TargetKind, TenantError, require_live_tenant,
};

/// Claims pending operator-removed-words notices for the asking agent's readable open Questions.
pub async fn claim_words_removed_notices(
    state: &LibraryState,
    caller: &Caller,
) -> Result<Option<String>, PersonRequestError> {
    if caller.agent.is_none() {
        return Ok(None);
    }
    let tenant_id = require_stored_id(&caller.tenant_id)?;
    let agent_id = require_stored_id(caller.agent()?)?;
    let mut candidate_ids = state
        .run_server_read(async |handle| {
            PersonRequestRepository::builder()
                .connection(handle.transaction())
                .build()
                .pending_words_removed_notice_ids(tenant_id, agent_id)
                .await
                .map_err(PersonRequestError::from)
        })
        .await?;
    candidate_ids.sort_unstable();
    candidate_ids.dedup();
    if candidate_ids.is_empty() {
        return Ok(None);
    }
    state
        .run_write(async |write| {
            write.begin_server_operation()?;
            let result = claim_locked(
                state,
                write.transaction(),
                caller,
                (tenant_id, agent_id),
                &candidate_ids,
            )
            .await;
            write.finish_without_record();
            result
        })
        .await
}

async fn claim_locked(
    state: &LibraryState,
    tx: &DatabaseTransaction,
    caller: &Caller,
    (tenant_id, agent_id): (Uuid, Uuid),
    candidate_ids: &[Uuid],
) -> Result<Option<String>, PersonRequestError> {
    let repo = PersonRequestRepository::builder().connection(tx).build();
    let locked = repo.locked_ids(candidate_ids).await?;
    if locked.is_empty() || !caller_is_live(tx, caller).await? {
        return Ok(None);
    }
    let now = live_database_now(tx).await?;
    let effective = effective_requests(tx, &locked, now).await?;
    let mut open_candidates = Vec::new();
    let mut clear_ids = Vec::new();
    for row in effective {
        if !row.words_removed_notice_pending
            || row.tenant_id != tenant_id
            || row.requester_agent_id != Some(agent_id)
        {
            continue;
        }
        match open_removed_question_number(&row) {
            Some(number) => open_candidates.push((row, number)),
            None => clear_ids.push(row.id),
        }
    }
    let mut sentences = Vec::new();
    if !open_candidates.is_empty() && !conceals_request_details(state, tx, caller).await? {
        for (row, number) in
            readable_candidates(state, tx, caller, tenant_id, open_candidates).await?
        {
            sentences.push(removed_question_sentence(number));
            clear_ids.push(row.id);
        }
    }
    repo.clear_words_removed_notice_pending(tenant_id, &clear_ids)
        .await?;
    Ok((!sentences.is_empty()).then(|| sentences.join(" ")))
}

async fn caller_is_live(
    tx: &DatabaseTransaction,
    caller: &Caller,
) -> Result<bool, PersonRequestError> {
    match require_live_tenant(tx, &caller.tenant_id).await {
        Ok(()) => {}
        Err(TenantError::NotFound) => return Ok(false),
        Err(error) => return Err(SpaceAccessError::from(error).into()),
    }
    match require_active_person(tx, caller).await {
        Ok(()) => Ok(true),
        Err(SpaceAccessError::Tenant(TenantError::NotFound)) => Ok(false),
        Err(error) => Err(error.into()),
    }
}

fn open_removed_question_number(row: &space_person_request::Model) -> Option<i64> {
    (row.kind == "question" && row.words_removed && row.status == "pending")
        .then_some(row.number)
        .flatten()
}

async fn readable_candidates(
    state: &LibraryState,
    tx: &DatabaseTransaction,
    caller: &Caller,
    tenant_id: Uuid,
    open_candidates: Vec<(space_person_request::Model, i64)>,
) -> Result<Vec<(space_person_request::Model, i64)>, PersonRequestError> {
    let space_ids: Vec<Uuid> = open_candidates
        .iter()
        .filter_map(|(row, _)| row.space_id)
        .collect::<BTreeSet<_>>()
        .into_iter()
        .collect();
    let live_space_ids: Vec<Uuid> = if space_ids.is_empty() {
        Vec::new()
    } else {
        SpaceRepository::builder()
            .connection(tx)
            .build()
            .live_by_ids_in_tenant(tenant_id, space_ids)
            .await?
            .into_iter()
            .map(|space| space.id)
            .collect()
    };
    let roles = if live_space_ids.is_empty() {
        HashMap::new()
    } else {
        readable_space_roles(tx, caller, &live_space_ids).await?
    };
    let outside_token_ok = if open_candidates
        .iter()
        .any(|(row, _)| row.space_id.is_none())
    {
        token_outside_space(tx, caller, None).await?.is_none()
    } else {
        false
    };
    let accessible: Vec<_> = open_candidates
        .into_iter()
        .filter(|(row, _)| match row.space_id {
            Some(space_id) => roles
                .get(&space_id)
                .is_some_and(|role| READ_ROLES.contains(role)),
            None => outside_token_ok,
        })
        .collect();
    if accessible.is_empty() {
        return Ok(Vec::new());
    }
    filter_by_policy_batch(state, tx, caller, accessible).await
}

async fn filter_by_policy_batch(
    state: &LibraryState,
    tx: &DatabaseTransaction,
    caller: &Caller,
    accessible: Vec<(space_person_request::Model, i64)>,
) -> Result<Vec<(space_person_request::Model, i64)>, PersonRequestError> {
    let space_strs: Vec<(Uuid, String)> = accessible
        .iter()
        .filter_map(|(row, _)| row.space_id)
        .collect::<BTreeSet<_>>()
        .into_iter()
        .map(|id| (id, id.to_string()))
        .collect();
    let request_strs: Vec<(Uuid, String)> = accessible
        .iter()
        .map(|(row, _)| (row.id, row.id.to_string()))
        .collect();
    let mut calls = Vec::with_capacity(space_strs.len() + request_strs.len());
    for (_, space) in &space_strs {
        calls.push(
            CallContext::builder()
                .caller(caller)
                .operation(CallOperation::Read("get_request"))
                .target(CallTarget::Space(space))
                .build(),
        );
    }
    for (_, request) in &request_strs {
        calls.push(
            CallContext::builder()
                .caller(caller)
                .operation(CallOperation::Read("get_request"))
                .target(CallTarget::Object(TargetKind::Request, request))
                .build(),
        );
    }
    let allowances = state.allow_caller_policy_batch(tx, &calls).await?;
    let (space_answers, request_answers) = allowances.split_at(space_strs.len());
    let allowed_spaces: HashSet<Uuid> = space_strs
        .iter()
        .zip(space_answers)
        .filter_map(|((id, _), answer)| matches!(answer, Allowance::Allowed).then_some(*id))
        .collect();
    let allowed_requests: HashSet<Uuid> = request_strs
        .iter()
        .zip(request_answers)
        .filter_map(|((id, _), answer)| matches!(answer, Allowance::Allowed).then_some(*id))
        .collect();
    Ok(accessible
        .into_iter()
        .filter(|(row, _)| {
            row.space_id
                .is_none_or(|space_id| allowed_spaces.contains(&space_id))
                && allowed_requests.contains(&row.id)
        })
        .collect())
}

fn removed_question_sentence(number: i64) -> String {
    let key = format_key(KeyKind::Request, number);
    format!("{key}'s words were removed by the server's operator. Withdraw {key} and ask again.")
}
