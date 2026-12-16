use std::collections::BTreeMap;

use chrono::Utc;
use sea_orm::prelude::DateTimeWithTimeZone;
use sea_orm::{DatabaseTransaction, IntoActiveModel, Set};
use serde_json::json;
use uuid::Uuid;

use super::key::{ItemRef, KeyKind};
use super::person_request_events::request_event_metadata;
use super::person_requests::{person_request_result, unknown_request};
use super::request_decide::{
    HoldAction, database_now, settle_or_take_back, sync_task_waiting_state,
};
use super::space_access::{READ_ROLES, check_space, tenant_space};
use super::stored::{require_stored_id, stored_id, stored_time};
use super::time::now_millis;
use super::{PersonRequest, PersonRequestError, SpaceAccessError, lock_tenant_for_write};
use crate::entity::{space_knowledge_proposal as proposal, space_person_request as request};
use crate::events::{REQUEST_RESOLVED, REQUEST_REVISED, REQUEST_WITHDRAWN};
use crate::operation::{OperationAccess, object_refs};
use crate::repository::{
    KnowledgeProposalRepository, KnowledgeRepository, MemberRepository, PersonRequestRepository,
    TaskRepository,
};
use crate::{
    CallTarget, Caller, EventKind, LibraryState, OperationHandle, TargetKind, Write, WriteOperation,
};

#[derive(Clone, Copy, Debug)]
pub enum PersonRequestTarget<'a> {
    Id(&'a str),
    Space { space: &'a str, request: &'a str },
}

/// Resolves a withdrawal's identity and asker access before claiming a keyed write.
pub async fn prepare_person_request_withdrawal(
    state: &LibraryState,
    caller: &Caller,
    target: PersonRequestTarget<'_>,
) -> Result<PersonRequest, PersonRequestError> {
    let call = match target {
        PersonRequestTarget::Id(id) => CallTarget::Object(TargetKind::Request, id),
        PersonRequestTarget::Space { space, .. } => CallTarget::Space(space),
    };
    state
        .run_read(
            caller,
            WriteOperation::WithdrawRequest,
            call,
            async |handle| {
                let (space, item) = withdrawal_target(handle.transaction(), caller, target).await?;
                let parent = PersonRequestRepository::builder()
                    .connection(handle.transaction())
                    .build()
                    .read(&space, item)
                    .await?
                    .ok_or(PersonRequestError::NotFound)?;
                check_withdrawal_access(OperationAccess::Read(handle), caller, &parent).await?;
                person_request_result(
                    caller,
                    (handle, &state.settings().request_kinds),
                    &space,
                    item,
                )
                .await
            },
        )
        .await
        .map_err(unknown_request)
}

pub async fn withdraw_person_request(
    write: &mut Write<'_>,
    caller: &Caller,
    target: PersonRequestTarget<'_>,
    proposal_id: Option<&str>,
) -> Result<PersonRequest, PersonRequestError> {
    let kinds = write.state().settings().request_kinds.clone();
    let call = match target {
        PersonRequestTarget::Id(id) => CallTarget::Object(TargetKind::Request, id),
        PersonRequestTarget::Space { space, .. } => CallTarget::Space(space),
    };
    write
        .begin_operation(caller, WriteOperation::WithdrawRequest, call)
        .await??;
    let mut parent = withdrawal_parent(write, caller, target)
        .await
        .map_err(unknown_request)?;
    let request_id = parent.id.to_string();
    let space = parent.space_id.to_string();
    let item = ItemRef::Id(&request_id);
    if parent.status == "withdrawn" && proposal_id.is_none() {
        write.finish_without_record();
        return person_request_result(caller, (write.handle(), &kinds), &space, item).await;
    }
    if parent.status == "pending" {
        let now = database_now(write.transaction()).await?;
        settle_or_take_back(write, &mut parent, now, HoldAction::TakeBack).await?;
    }
    if parent.status == "resolved" {
        return Err(PersonRequestError::AlreadyDecided(
            "Request is already decided".into(),
        ));
    }
    let (kind, decision) = withdraw_open_proposals(write, caller, &parent, proposal_id).await?;
    if kind != REQUEST_REVISED
        && parent.blocking
        && let Some(task_id) = parent.from_task_id
    {
        sync_task_waiting_state(
            write.transaction(),
            task_id,
            require_stored_id(caller.person_id())?,
            caller.agent_id(),
            database_now(write.transaction()).await?,
        )
        .await?;
    }
    let metadata = if kind == REQUEST_RESOLVED {
        let mut metadata = request_event_metadata(&parent, kind, false);
        metadata.extend(decision.map(|id| ("decision".into(), json!(id))));
        metadata
    } else {
        BTreeMap::new()
    };
    let refs = vec![object_refs("request", parent.id, Some(parent.space_id))];
    write.record_kind_metadata(
        WriteOperation::WithdrawRequest,
        kind,
        &caller.tenant_id,
        (refs, metadata),
    );
    person_request_result(caller, (write.handle(), &kinds), &space, item).await
}

pub(super) fn asking_join(caller: &Caller, parent: &request::Model) -> bool {
    parent.kind == "agent_join"
        && caller.agent_id().is_some()
        && caller.agent_id() == parent.requester_agent_id
        && stored_id(caller.person_id()) == Some(parent.requested_by)
}

pub(super) async fn withdrawn_error(
    write: &Write<'_>,
    caller: &Caller,
    parent: &request::Model,
    at: Option<DateTimeWithTimeZone>,
) -> Result<PersonRequestError, PersonRequestError> {
    let request = person_request_result(
        caller,
        (write.handle(), &write.state().settings().request_kinds),
        &parent.space_id.to_string(),
        ItemRef::Id(&parent.id.to_string()),
    )
    .await?;
    let actor = request
        .details
        .requester_agent_name
        .as_ref()
        .unwrap_or(&request.details.requested_by);
    let at = at.ok_or_else(|| anyhow::anyhow!("Withdrawn request has no time"))?;
    let detail = if let Some(cause) = &parent.cause {
        let cause = if cause == "task_ended" {
            request
                .details
                .task
                .as_ref()
                .map_or_else(|| "task ended".into(), |task| format!("{} ended", task.key))
        } else {
            cause.replace('_', " ")
        };
        format!(
            "Nothing was recorded. {} was withdrawn: {}.",
            request.details.key, cause
        )
    } else {
        format!(
            "Nothing was recorded. {actor} withdrew {} at {}.",
            request.details.key,
            at.with_timezone(&Utc).format("%H:%M")
        )
    };
    Ok(PersonRequestError::Withdrawn(detail))
}

pub(super) async fn check_join_withdrawal_access(
    access: OperationAccess<'_>,
    caller: &Caller,
    parent: &request::Model,
) -> Result<(), SpaceAccessError> {
    if parent.cause.is_some() {
        return Err(SpaceAccessError::NotFound);
    }
    let member = MemberRepository::builder()
        .connection(access.handle().transaction())
        .build()
        .by_agent(
            parent.space_id,
            caller.agent_id().ok_or(SpaceAccessError::NotFound)?,
        )
        .await?
        .ok_or(SpaceAccessError::NotFound)?;
    if member.state == "removed" && member.removed_cause.is_some() {
        return Err(SpaceAccessError::NotFound);
    }
    let sponsor = Caller {
        agent: None,
        agent_sign_in_id: None,
        ..caller.clone()
    };
    check_space(access, &sponsor, &parent.space_id.to_string(), READ_ROLES).await?;
    Ok(())
}

pub(super) async fn authorize_withdrawal_repeat(
    handle: OperationHandle<'_>,
    caller: &Caller,
    id: &str,
) -> Result<(), SpaceAccessError> {
    let requests = PersonRequestRepository::builder()
        .connection(handle.transaction())
        .build();
    let space = requests
        .space_of(&caller.tenant_id, id)
        .await?
        .ok_or(SpaceAccessError::NotFound)?
        .to_string();
    let parent = requests
        .read(&space, ItemRef::Id(id))
        .await?
        .ok_or(SpaceAccessError::NotFound)?;
    check_withdrawal_access(OperationAccess::Read(handle), caller, &parent).await
}

async fn withdraw_open_proposals(
    write: &Write<'_>,
    caller: &Caller,
    parent: &request::Model,
    proposal_id: Option<&str>,
) -> Result<(EventKind, Option<Uuid>), PersonRequestError> {
    let children = KnowledgeProposalRepository::builder()
        .connection(write.transaction())
        .build()
        .children(&[parent.id])
        .await?
        .into_iter()
        .map(|(child, _)| child)
        .collect::<Vec<_>>();
    let selected = children
        .iter()
        .filter(|child| {
            child.status == "pending"
                && proposal_id.is_none_or(|id| stored_id(id) == Some(child.id))
        })
        .cloned()
        .collect::<Vec<_>>();
    if proposal_id.is_some() && selected.is_empty() {
        return Err(PersonRequestError::InvalidProposal);
    }
    let now = now_millis()?;
    withdraw_children(write, caller, parent, (&selected, proposal_id), now).await?;
    let open = children.iter().any(|child| {
        child.status == "pending" && !selected.iter().any(|selected| selected.id == child.id)
    });
    let (kind, decision) = if proposal_id.is_some() && open {
        (REQUEST_REVISED, None)
    } else {
        close_request(
            write,
            caller,
            (parent.clone(), &children),
            proposal_id.is_none(),
            now,
        )
        .await?
    };
    Ok((kind, decision))
}

async fn withdrawal_target<'a>(
    transaction: &DatabaseTransaction,
    caller: &Caller,
    target: PersonRequestTarget<'a>,
) -> Result<(String, ItemRef<'a>), PersonRequestError> {
    let requests = PersonRequestRepository::builder()
        .connection(transaction)
        .build();
    let (space, item) = match target {
        PersonRequestTarget::Id(id) => (
            requests
                .space_of(&caller.tenant_id, id)
                .await?
                .ok_or(PersonRequestError::NotFound)?
                .to_string(),
            ItemRef::Id(id),
        ),
        PersonRequestTarget::Space { space, request } => (
            tenant_space(transaction, caller, space)
                .await?
                .0
                .id
                .to_string(),
            ItemRef::parse(KeyKind::Request, request),
        ),
    };
    Ok((space, item))
}

async fn withdrawal_parent(
    write: &Write<'_>,
    caller: &Caller,
    target: PersonRequestTarget<'_>,
) -> Result<request::Model, PersonRequestError> {
    let (space, item) = withdrawal_target(write.transaction(), caller, target).await?;
    let requests = PersonRequestRepository::builder()
        .connection(write.transaction())
        .build();
    lock_tenant_for_write(write.transaction(), &caller.tenant_id)
        .await
        .map_err(SpaceAccessError::from)?;
    MemberRepository::builder()
        .connection(write.transaction())
        .build()
        .lock_space(&space)
        .await?;
    let observed = requests
        .read(&space, item)
        .await?
        .ok_or(PersonRequestError::NotFound)?;
    check_withdrawal_access(write.access(), caller, &observed).await?;
    if let Some(task) = observed.from_task_id {
        TaskRepository::builder()
            .connection(write.transaction())
            .build()
            .lock_by_id(&task.to_string())
            .await?;
    }
    requests
        .locked(&space, item)
        .await?
        .ok_or(PersonRequestError::NotFound)
}

async fn check_withdrawal_access(
    access: OperationAccess<'_>,
    caller: &Caller,
    parent: &request::Model,
) -> Result<(), SpaceAccessError> {
    let space = parent.space_id.to_string();
    if asking_join(caller, parent) {
        check_join_withdrawal_access(access, caller, parent).await?;
    } else {
        check_space(access, caller, &space, READ_ROLES)
            .await
            .map_err(|error| {
                if error.code().starts_with("agent.") {
                    SpaceAccessError::NotFound
                } else {
                    error
                }
            })?;
    }
    if parent.requester_agent_id != caller.agent_id()
        || stored_id(caller.person_id()) != Some(parent.requested_by)
    {
        return Err(SpaceAccessError::PermissionRequired);
    }
    Ok(())
}

async fn withdraw_children(
    write: &Write<'_>,
    caller: &Caller,
    parent: &request::Model,
    (selected, proposal_id): (&[proposal::Model], Option<&str>),
    now: i64,
) -> Result<(), PersonRequestError> {
    let proposals = KnowledgeProposalRepository::builder()
        .connection(write.transaction())
        .build();
    let actor = require_stored_id(caller.person_id())?;
    if proposal_id.is_none() {
        proposals
            .withdraw_requests(&[parent.id], Some(actor), now)
            .await?;
    } else if let Some(child) = selected.first() {
        let mut model = child.clone().into_active_model();
        model.status = Set("withdrawn".into());
        model.decided_by = Set(Some(actor));
        model.decided_at = Set(Some(stored_time(now)?));
        proposals.update(model).await?;
    }
    KnowledgeRepository::builder()
        .connection(write.transaction())
        .build()
        .release_unpublished(
            &selected
                .iter()
                .filter(|child| child.action == "create")
                .map(|child| child.knowledge_id)
                .collect::<Vec<_>>(),
            now,
        )
        .await?;
    if parent.kind == "agent_join" {
        let members = MemberRepository::builder()
            .connection(write.transaction())
            .build();
        let agent = parent
            .requester_agent_id
            .ok_or(PersonRequestError::NotFound)?;
        if let Some(member) = members
            .by_agent(parent.space_id, agent)
            .await?
            .filter(|row| row.state == "pending")
        {
            members.end_agents(&[member.id], now).await?;
        }
    }
    Ok(())
}

async fn close_request(
    write: &Write<'_>,
    caller: &Caller,
    (parent, children): (request::Model, &[proposal::Model]),
    whole: bool,
    now: i64,
) -> Result<(EventKind, Option<Uuid>), PersonRequestError> {
    let decision = children
        .iter()
        .filter(|child| matches!(child.status.as_str(), "approved" | "rejected"))
        .max_by_key(|child| (child.decided_at, child.id))
        .filter(|_| !whole);
    let mut model = parent.into_active_model();
    model.status = Set(if decision.is_some() {
        "resolved"
    } else {
        "withdrawn"
    }
    .into());
    model.open_task_id = Set(None);
    model.waits_on = Set(None);
    model.decided_by = Set(decision
        .and_then(|child| child.decided_by)
        .or(Some(require_stored_id(caller.person_id())?)));
    model.decided_at = Set(Some(
        decision
            .and_then(|child| child.decided_at)
            .unwrap_or(stored_time(now)?),
    ));
    PersonRequestRepository::builder()
        .connection(write.transaction())
        .build()
        .update(model)
        .await?;
    Ok((
        if decision.is_some() {
            REQUEST_RESOLVED
        } else {
            REQUEST_WITHDRAWN
        },
        decision.and_then(|child| child.decision_id),
    ))
}
