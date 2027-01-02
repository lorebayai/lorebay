use lorebay_messages::Catalogs;
use sea_orm::DatabaseTransaction;
use uuid::Uuid;

use super::key::{KeyKind, format_key};
use super::person_request_list::effective_requests;
use super::request_decide::live_database_now;
use super::request_reads::conceals_request_details;
use super::space_access::{
    READ_ROLES, check_space_unlocked, read_operation_allowed, require_active_person,
    token_outside_space,
};
use super::stored::require_stored_id;
use crate::entity::space_person_request;
use crate::repository::PersonRequestRepository;
use crate::{
    CallTarget, Caller, LibraryState, OperationAccess, OperationHandle, PersonRequestError,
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
            let catalogs = write.handle().catalogs();
            let result = claim_locked(
                state,
                (write.transaction(), catalogs),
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
    (tx, catalogs): (&DatabaseTransaction, &Catalogs),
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
    let concealed = conceals_request_details(state, tx, caller).await?;
    let read_handle = OperationHandle::Read(tx, catalogs);
    let mut sentences = Vec::new();
    let mut clear_ids = Vec::new();
    for row in effective {
        if !row.words_removed_notice_pending
            || row.tenant_id != tenant_id
            || row.requester_agent_id != Some(agent_id)
        {
            continue;
        }
        let Some(number) = open_removed_question_number(&row) else {
            clear_ids.push(row.id);
            continue;
        };
        if !concealed && can_read_notice(state, read_handle, caller, &row).await? {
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

async fn can_read_notice(
    state: &LibraryState,
    read_handle: OperationHandle<'_>,
    caller: &Caller,
    row: &space_person_request::Model,
) -> Result<bool, PersonRequestError> {
    let tx = read_handle.transaction();
    if let Some(space_id) = row.space_id {
        let space = space_id.to_string();
        match check_space_unlocked(
            OperationAccess::Read(read_handle),
            caller,
            &space,
            READ_ROLES,
        )
        .await
        {
            Ok(_) => {}
            Err(SpaceAccessError::Database(error)) => return Err(error.into()),
            Err(SpaceAccessError::Internal(error)) => return Err(error.into()),
            Err(SpaceAccessError::Tenant(TenantError::Database(error))) => {
                return Err(error.into());
            }
            Err(SpaceAccessError::Tenant(TenantError::Internal(error))) => {
                return Err(error.into());
            }
            Err(_) => return Ok(false),
        }
        if !read_operation_allowed(tx, state, caller, CallTarget::Space(&space), "get_request")
            .await?
        {
            return Ok(false);
        }
    } else if token_outside_space(tx, caller, None).await?.is_some() {
        return Ok(false);
    }
    let request_id = row.id.to_string();
    Ok(read_operation_allowed(
        tx,
        state,
        caller,
        CallTarget::Object(TargetKind::Request, &request_id),
        "get_request",
    )
    .await?)
}

fn removed_question_sentence(number: i64) -> String {
    let key = format_key(KeyKind::Request, number);
    format!("{key}'s words were removed by the server's operator. Withdraw {key} and ask again.")
}
