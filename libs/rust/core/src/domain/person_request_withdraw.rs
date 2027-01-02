use std::collections::{BTreeMap, BTreeSet};
use std::slice::from_ref;

use chrono::{DateTime, Utc};
use futures_util::FutureExt;
use futures_util::future::BoxFuture;
use lorebay_messages::{Message, TimeStyle, Value, message};
use sea_orm::prelude::DateTimeWithTimeZone;
use sea_orm::{ActiveModelTrait, DatabaseTransaction, IntoActiveModel, Set};
use serde_json::json;
use uuid::Uuid;

use super::key::{ItemRef, KeyKind};
use super::person_request_apply::keep_channel;
use super::person_request_events::request_event_metadata;
use super::person_requests::{
    is_asking_agent, is_party, person_request_result, unknown_request, withhold_change_words,
};
use super::request_arrivals::queue_withdrawal;
use super::request_arrivals_format::{request_name, withdrawal_reason};
use super::request_ask::invalid;
use super::request_decide::{
    HoldAction, close_sibling_join_requests, event_parts, lock_attached_join_spaces,
    lock_request_in_tenant, open_request_spaces, recheck_attached_join_spaces, settle_or_take_back,
};
use super::request_routing::lock_held_void_entries;
use super::space_access::{READ_ROLES, check_active_person, check_space_membership, tenant_space};
use super::stored::{require_stored_id, stored_id, stored_time};
use super::time::now_millis;
use super::{PersonRequest, PersonRequestError, SpaceAccessError, lock_tenant_for_write};
use crate::entity::{space_knowledge_proposal as proposal, space_person_request as request};
use crate::events::{REQUEST_RESOLVED, REQUEST_REVISED, REQUEST_WITHDRAWN};
use crate::messages;
use crate::operation::{OperationAccess, object_refs};
use crate::repository::sync_request_attachments;
use crate::repository::{
    AgentApprovalRepository, KnowledgeProposalRepository, KnowledgeRepository, MemberRepository,
    PersonRequestRepository,
};
use crate::{
    CallTarget, Caller, EventKind, LibraryState, OperationHandle, SpaceEntry, StoredReason,
    TargetKind, Write, WriteOperation, host_reason_values,
};

/// The member-removed cause of a join a Host held until its request was withdrawn.
pub(super) const JOIN_WITHDRAWN_CAUSE: &str = "join_withdrawn";

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct HostReason {
    pub code: &'static str,
    pub words: Message,
}

/// What a server does to a Host kind's request.
#[derive(Clone, Copy, Debug)]
pub(super) enum HostDecision {
    Approval,
    Withdrawal,
}

impl HostDecision {
    fn check(self, row: &request::Model) -> Result<(), PersonRequestError> {
        match self {
            Self::Approval if !row.opened_for_join => {
                let detail = message!(messages, "core-request-not-held-join");
                Err(invalid("request", detail))
            }
            Self::Withdrawal if row.host_kind.is_none() => Err(invalid(
                "request",
                message!(messages, "core-validation-failed-host-withdrawal"),
            )),
            Self::Approval | Self::Withdrawal => Ok(()),
        }
    }

    fn operation(self) -> WriteOperation {
        match self {
            Self::Approval => WriteOperation::ApproveRequest,
            Self::Withdrawal => WriteOperation::WithdrawRequest,
        }
    }
}

#[derive(Clone, Copy, Debug)]
pub enum PersonRequestTarget<'a> {
    Id(&'a str),
    Space { space: &'a str, request: &'a str },
}

/// Withdraws a Host kind's request and ends any join it holds: the agent is not admitted.
pub async fn withdraw_host_request(
    write: &mut Write<'_>,
    tenant: &str,
    request: Uuid,
    reason: HostReason,
) -> Result<PersonRequest, PersonRequestError> {
    let decision = HostDecision::Withdrawal;
    let (words, mut row) = prepare_host_decision(write, tenant, request, &reason, decision).await?;
    let now = stored_time(write.now_millis()?)?.with_timezone(&chrono::Utc);
    if row.status == "pending" {
        settle_or_take_back(write, &mut row, now, HoldAction::Cancel("withdrawn")).await?;
        super::task_leases::reconcile_request(write, &row).await?;
    }
    let space = row.space_id.map(|id| id.to_string());
    let id = row.id.to_string();
    let item = ItemRef::Id(&id);
    if row.status == "withdrawn" {
        write.finish_without_record();
        return person_request_result(
            tenant,
            None,
            (write.handle(), write.state()),
            space.as_deref(),
            item,
        )
        .await;
    }
    if row.status == "resolved" {
        return Err(PersonRequestError::AlreadyDecided(message!(
            messages,
            "core-request-already-decided"
        )));
    }
    if row.status == "stale" {
        return Err(PersonRequestError::AlreadyStale(message!(
            messages,
            "core-request-already-stale"
        )));
    }
    let affected = row.clone();
    apply_withdrawal(write, tenant, row, (reason.code, &words, None), now).await?;
    super::goals::refresh_request_goals(write, from_ref(&affected)).await?;
    person_request_result(
        tenant,
        None,
        (write.handle(), write.state()),
        space.as_deref(),
        item,
    )
    .await
}

pub(super) async fn prepare_host_decision(
    write: &mut Write<'_>,
    tenant: &str,
    request: Uuid,
    reason: &HostReason,
    decision: HostDecision,
) -> Result<(StoredReason, request::Model), PersonRequestError> {
    write.begin_server_operation_as(decision.operation())?;
    if !valid_host_reason_code(reason.code) {
        return Err(invalid(
            "code",
            message!(messages, "core-validation-failed-host-reason-code"),
        ));
    }
    let values = host_reason_values(write.handle().catalogs(), reason.code, &reason.words)
        .ok_or_else(|| anyhow::anyhow!("Unregistered Host reason: {}", reason.code))?;
    let words = StoredReason::Coded {
        code: reason.code.into(),
        values,
    };
    lock_tenant_for_write(write.transaction(), tenant)
        .await
        .map_err(|err| unknown_request(SpaceAccessError::from(err).into()))?;
    let observed = PersonRequestRepository::builder()
        .connection(write.transaction())
        .build()
        .read_in_tenant(tenant, &request.to_string())
        .await?
        .ok_or(PersonRequestError::NotFound)?;
    decision.check(&observed)?;
    if let Some(space_id) = observed.space_id {
        MemberRepository::builder()
            .connection(write.transaction())
            .build()
            .lock_space(&space_id.to_string())
            .await?;
    }
    let row = lock_request_in_tenant(write, tenant, &observed.id.to_string()).await?;
    open_request_spaces(write, &row, SpaceEntry::Other, None).await?;
    Ok((words, row))
}

/// Withdraws a request Lorebay ends itself, and gives the stored row.
pub(super) fn apply_withdrawal<'a>(
    write: &'a mut Write<'_>,
    tenant: &'a str,
    row: request::Model,
    (code, words, actor): (&'a str, &'a StoredReason, Option<Uuid>),
    now: chrono::DateTime<Utc>,
) -> BoxFuture<'a, Result<request::Model, PersonRequestError>> {
    async move {
        let prior_waits_on = row.waits_on;
        let fixed_now = now.fixed_offset();
        let mut updated = row.clone().into_active_model();
        updated.status = Set("withdrawn".into());
        updated.cause = Set(Some(code.into()));
        let (words, reason_code, values) = words.columns();
        updated.reason = Set(words);
        updated.reason_code = Set(reason_code);
        updated.reason_values = Set(values);
        updated.open_task_id = Set(None);
        updated.waits_on = Set(None);
        updated.decided_by = Set(actor);
        updated.decided_at = Set(Some(fixed_now));
        let stored = PersonRequestRepository::builder()
            .connection(write.transaction())
            .build()
            .update(updated)
            .await?;
        let mut row = stored.clone();
        row.waits_on = prior_waits_on;
        let (refs, mut metadata) = event_parts(&row, "pending");
        metadata.insert("cause".into(), json!(code));
        metadata.insert(
            "recipients".into(),
            json!(
                row.requester_agent_id
                    .is_none()
                    .then_some(row.requested_by)
                    .into_iter()
                    .collect::<Vec<_>>()
            ),
        );
        write.record_kind_metadata(
            WriteOperation::WithdrawRequest,
            REQUEST_WITHDRAWN,
            tenant,
            (refs, metadata),
        );
        super::task_leases::reconcile_request(write, &row).await?;
        let org_attached =
            super::agent_org_join::withdraw_org_joins(write, row.id, fixed_now).await?;
        let attached_members = withdraw_request_approvals(write, row.id, None, fixed_now).await?;
        // A held join's agent hears through its join.
        if attached_members.is_empty() && !org_attached {
            queue_withdrawal(write, &row, fixed_now);
        }
        end_withdrawn_joins(write, (tenant, None), row.id, &attached_members, now).await?;
        Ok(stored)
    }
    .boxed()
}

/// Ends the pending joins a withdrawn Host request held, and closes each one's lead request.
async fn end_withdrawn_joins(
    write: &mut Write<'_>,
    (tenant, actor): (&str, Option<Uuid>),
    request_id: Uuid,
    member_ids: &[Uuid],
    now: chrono::DateTime<Utc>,
) -> Result<(), PersonRequestError> {
    if member_ids.is_empty() {
        return Ok(());
    }
    let members = MemberRepository::builder()
        .connection(write.transaction())
        .build();
    let pending: Vec<Uuid> = members
        .by_ids(member_ids)
        .await?
        .into_iter()
        .filter(|member| member.state == "pending")
        .map(|member| member.id)
        .collect();
    if pending.is_empty() {
        return Ok(());
    }
    let millis = now.timestamp_millis();
    members
        .end_agents_with_cause(&pending, (JOIN_WITHDRAWN_CAUSE, false), None, millis)
        .await?;
    close_sibling_join_requests(write, (tenant, actor, None), request_id, &pending, now).await
}

pub(crate) fn valid_host_reason_code(code: &str) -> bool {
    !code.is_empty()
        && code.len() <= 100
        && code.as_bytes()[0].is_ascii_lowercase()
        && code
            .bytes()
            .all(|byte| matches!(byte, b'a'..=b'z' | b'0'..=b'9' | b'_' | b'.' | b'-'))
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
                let repo = PersonRequestRepository::builder()
                    .connection(handle.transaction())
                    .build();
                let parent = match space.as_deref() {
                    Some(space) => repo.read(space, item).await?,
                    None => match item {
                        ItemRef::Id(id) => repo.read_in_tenant(&caller.tenant_id, id).await?,
                        ItemRef::Key(_) => None,
                    },
                }
                .ok_or(PersonRequestError::NotFound)?;
                check_withdrawal_access(OperationAccess::Read(handle), caller, &parent).await?;
                person_request_result(
                    &caller.tenant_id,
                    Some(caller),
                    (handle, state),
                    space.as_deref(),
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
    lorebay_http::record_write_target(Some(parent.id));
    check_withdrawable(&parent)?;
    let request_id = parent.id.to_string();
    let space = parent.space_id.map(|id| id.to_string());
    let item = ItemRef::Id(&request_id);
    if parent.status != "withdrawn" || proposal_id.is_some() {
        // A due Not me reopens a decided batch before it is judged decided.
        if matches!(parent.status.as_str(), "pending" | "resolved") {
            let now = stored_time(write.now_millis()?)?.with_timezone(&chrono::Utc);
            let action = if proposal_id.is_some() {
                HoldAction::Keep
            } else {
                HoldAction::End
            };
            settle_or_take_back(write, &mut parent, now, action).await?;
            super::task_leases::reconcile_request(write, &parent).await?;
        }
        if parent.status == "resolved" {
            return Err(PersonRequestError::AlreadyDecided(message!(
                messages,
                "request-already-decided"
            )));
        }
        if parent.status == "stale" && parent.kind == "goal_change" {
            return Err(PersonRequestError::AlreadyStale(message!(
                messages,
                "core-request-already-stale"
            )));
        }
        if parent.status != "withdrawn" || proposal_id.is_some() {
            finish_person_request_withdrawal(write, caller, &parent, proposal_id).await?;
        } else {
            write.finish_without_record();
        }
    } else {
        write.finish_without_record();
    }
    super::goals::refresh_request_goals(write, from_ref(&parent)).await?;
    person_request_result(
        &caller.tenant_id,
        Some(caller),
        (write.handle(), write.state()),
        space.as_deref(),
        item,
    )
    .await
}

async fn finish_person_request_withdrawal(
    write: &mut Write<'_>,
    caller: &Caller,
    parent: &request::Model,
    proposal_id: Option<&str>,
) -> Result<(), PersonRequestError> {
    let (kind, decision) = withdraw_open_proposals(write, caller, parent, proposal_id).await?;
    let mut refs = vec![object_refs("request", parent.id, parent.space_id)];
    if kind != REQUEST_REVISED {
        refs.extend(super::task_leases::reconcile_request(write, parent).await?);
    }
    let metadata = if kind == REQUEST_RESOLVED {
        let mut metadata = request_event_metadata(parent, kind, false);
        metadata.extend(decision.map(|id| ("decision".into(), json!(id))));
        metadata
    } else if kind == REQUEST_WITHDRAWN {
        let mut metadata = BTreeMap::new();
        metadata.insert("waits_on_before".into(), json!(parent.waits_on));
        metadata
    } else {
        BTreeMap::new()
    };
    write.record_kind_metadata(
        WriteOperation::WithdrawRequest,
        kind,
        &caller.tenant_id,
        (refs, metadata),
    );
    Ok(())
}

fn check_withdrawable(parent: &request::Model) -> Result<(), PersonRequestError> {
    let detail = match parent.kind.as_str() {
        "ownership" => message!(messages, "goal-offer-cannot-withdraw"),
        "achievement" | "goal_proposal" => {
            message!(messages, "core-validation-failed-withdraw-achievement")
        }
        "result" => message!(messages, "core-validation-failed-withdraw-result"),
        _ => return Ok(()),
    };
    Err(invalid("request", detail))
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
    withdrawn_error_in((write.handle(), write.state()), caller, parent, at).await
}

pub(super) async fn withdrawn_error_in(
    (handle, state): (crate::OperationHandle<'_>, &crate::LibraryState),
    caller: &Caller,
    parent: &request::Model,
    at: Option<DateTimeWithTimeZone>,
) -> Result<PersonRequestError, PersonRequestError> {
    let space = parent.space_id.map(|id| id.to_string());
    let request = person_request_result(
        &caller.tenant_id,
        Some(caller),
        (handle, state),
        space.as_deref(),
        ItemRef::Id(&parent.id.to_string()),
    )
    .await?;
    let actor = request
        .details
        .requester_agent_name
        .as_ref()
        .unwrap_or(&request.details.requested_by);
    let at = at.ok_or_else(|| anyhow::anyhow!("Withdrawn request has no time"))?;
    let mut read = parent.clone();
    withhold_change_words(&mut read, is_party(caller, parent));
    let detail = withdrawn_receipt(
        &read,
        (handle, state),
        caller,
        (actor, at.with_timezone(&Utc)),
    )
    .await?;
    Ok(PersonRequestError::Withdrawn(detail))
}

async fn withdrawn_receipt(
    parent: &request::Model,
    (handle, state): (OperationHandle<'_>, &LibraryState),
    caller: &Caller,
    (actor, at): (&str, DateTime<Utc>),
) -> anyhow::Result<Message> {
    let name = request_name(parent, &state.settings().catalogs);
    let label = |place: &str| {
        name.clone().map_or_else(
            || {
                let place = Value::Text(place.to_owned());
                Value::Message(message!(messages, "request-unnamed", place = place))
            },
            Value::Text,
        )
    };
    if let Some(reason) = withdrawal_reason(parent, handle.catalogs()) {
        return Ok(if reason.english().ends_with(['.', '!', '?']) {
            message!(
                messages,
                "request-already-withdrawn-reason",
                request = label("the-start"),
                reason = Value::Message(reason)
            )
        } else {
            message!(
                messages,
                "request-already-withdrawn-reason-period",
                request = label("the-start"),
                reason = Value::Message(reason)
            )
        });
    }
    if let Some(cause) = parent.cause.as_deref() {
        return Ok(message!(
            messages,
            "request-already-withdrawn-reason-period",
            request = label("the-start"),
            reason = Value::Text(cause.replace('_', " "))
        ));
    }
    let time = state
        .reader_time(handle.transaction(), caller, at, TimeStyle::Time)
        .await?;
    let detail = if parent.status == "withdrawn" && parent.decided_by.is_none() {
        // A server's withdrawal closes a sibling approval, so the asker didn't withdraw it.
        message!(
            messages,
            "core-request-withdrawn-without-actor",
            request = label("the-start"),
            time = time
        )
    } else {
        message!(
            messages,
            "request-already-withdrawn-by",
            actor = Value::Text(actor.to_owned()),
            request = label("the"),
            time = time
        )
    };
    Ok(detail)
}

pub(super) async fn check_join_withdrawal_access(
    access: OperationAccess<'_>,
    caller: &Caller,
    parent: &request::Model,
) -> Result<(), SpaceAccessError> {
    if parent.cause.is_some() {
        return Err(SpaceAccessError::NotFound);
    }
    let space_id = parent.space_id.ok_or(SpaceAccessError::NotFound)?;
    let member = MemberRepository::builder()
        .connection(access.handle().transaction())
        .build()
        .by_agent(
            space_id,
            caller.agent_id().ok_or(SpaceAccessError::NotFound)?,
        )
        .await?
        .ok_or(SpaceAccessError::NotFound)?;
    if member.state == "removed"
        && member
            .removed_cause
            .as_deref()
            .is_some_and(|cause| cause != JOIN_WITHDRAWN_CAUSE)
    {
        return Err(SpaceAccessError::NotFound);
    }
    let sponsor = Caller {
        agent: None,
        agent_sign_in_id: None,
        ..caller.clone()
    };
    check_space_membership(access, &sponsor, &space_id.to_string(), READ_ROLES, true).await?;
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
    let parent = requests
        .read_in_tenant(&caller.tenant_id, id)
        .await?
        .ok_or(SpaceAccessError::NotFound)?;
    check_withdrawal_access(OperationAccess::Read(handle), caller, &parent).await
}

async fn withdraw_open_proposals(
    write: &mut Write<'_>,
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
) -> Result<(Option<String>, ItemRef<'a>), PersonRequestError> {
    let requests = PersonRequestRepository::builder()
        .connection(transaction)
        .build();
    let (space, item) = match target {
        PersonRequestTarget::Id(id) => (
            requests
                .space_of(&caller.tenant_id, id)
                .await?
                .map(|id| id.to_string()),
            ItemRef::Id(id),
        ),
        PersonRequestTarget::Space { space, request } => (
            Some(
                tenant_space(transaction, caller, space)
                    .await?
                    .0
                    .id
                    .to_string(),
            ),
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
    lock_tenant_for_write(write.transaction(), &caller.tenant_id)
        .await
        .map_err(SpaceAccessError::from)?;
    let (space, item) = withdrawal_target(write.transaction(), caller, target).await?;
    let requests = PersonRequestRepository::builder()
        .connection(write.transaction())
        .build();
    if let Some(space) = space.as_deref() {
        MemberRepository::builder()
            .connection(write.transaction())
            .build()
            .lock_space(space)
            .await?;
    }
    let observed = match space.as_deref() {
        Some(space) => requests.read(space, item).await?,
        None => match item {
            ItemRef::Id(id) => requests.read_in_tenant(&caller.tenant_id, id).await?,
            ItemRef::Key(_) => None,
        },
    }
    .ok_or(PersonRequestError::NotFound)?;
    check_withdrawal_access(write.access(), caller, &observed).await?;
    let locked_spaces = lock_attached_join_spaces(write, &observed).await?;
    super::request_decide::lock_request_goals_and_task(write, &observed).await?;
    lock_held_void_entries(write.transaction(), &[observed.id]).await?;
    let parent = match space.as_deref() {
        Some(space) => requests.locked(space, item).await?,
        None => {
            requests
                .locked_in_tenant(&caller.tenant_id, &observed.id.to_string())
                .await?
        }
    }
    .ok_or(PersonRequestError::NotFound)?;
    if parent.goal_id != observed.goal_id || parent.from_task_id != observed.from_task_id {
        write.mark_stale_plan();
        return Err(PersonRequestError::StalePlan);
    }
    recheck_attached_join_spaces(write, &parent, &locked_spaces).await?;
    if let Some(space) = parent.space_id {
        write.check_planned_space(space)?;
    }
    open_request_spaces(write, &parent, SpaceEntry::Other, Some(caller)).await?;
    Ok(parent)
}

async fn check_withdrawal_access(
    access: OperationAccess<'_>,
    caller: &Caller,
    parent: &request::Model,
) -> Result<(), SpaceAccessError> {
    if asking_join(caller, parent) {
        check_join_withdrawal_access(access, caller, parent).await?;
    } else if let Some(space) = parent.space_id {
        check_space_membership(access, caller, &space.to_string(), READ_ROLES, true)
            .await
            .map_err(|error| {
                if error.code().starts_with("agent.") {
                    SpaceAccessError::NotFound
                } else {
                    error
                }
            })?;
    } else {
        check_active_person(access.handle(), caller)
            .await
            .map_err(|error| {
                if error.code().starts_with("agent.") {
                    SpaceAccessError::NotFound
                } else {
                    error
                }
            })?;
        if let Some(error) =
            super::space_access::token_outside_space(access.handle().transaction(), caller, None)
                .await?
        {
            return Err(error.into());
        }
        if caller.is_agent() && !is_asking_agent(caller, parent) {
            return Err(SpaceAccessError::NotFound);
        }
    }
    if parent.reverses_decision.is_some()
        || parent.requester_agent_id != caller.agent_id()
        || stored_id(caller.person_id()) != Some(parent.requested_by)
    {
        return Err(SpaceAccessError::PermissionRequired);
    }
    Ok(())
}

async fn withdraw_children(
    write: &mut Write<'_>,
    caller: &Caller,
    parent: &request::Model,
    (selected, proposal_id): (&[proposal::Model], Option<&str>),
    now: i64,
) -> Result<(), PersonRequestError> {
    let actor = require_stored_id(caller.person_id())?;
    withdraw_proposals_and_entries(write, parent.id, (selected, proposal_id), (actor, now)).await?;
    withdraw_join_approvals_on_withdraw(write, caller, parent, (actor, now)).await
}

async fn withdraw_proposals_and_entries(
    write: &mut Write<'_>,
    parent_id: Uuid,
    (selected, proposal_id): (&[proposal::Model], Option<&str>),
    (actor, now): (Uuid, i64),
) -> Result<(), PersonRequestError> {
    super::knowledge_files::end_proposal_files(write, selected, Some(actor))
        .await
        .map_err(crate::KnowledgeError::from)?;
    let proposals = KnowledgeProposalRepository::builder()
        .connection(write.transaction())
        .build();
    if proposal_id.is_none() {
        proposals
            .withdraw_requests(&[parent_id], Some(actor), now)
            .await?;
    } else if let Some(child) = selected.first() {
        let mut model = child.clone().into_active_model();
        model.status = Set("withdrawn".into());
        model.decided_by = Set(Some(actor));
        model.decided_at = Set(Some(stored_time(now)?));
        model.held_edit = Set(None);
        model.held_edit_by = Set(None);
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
    Ok(())
}

async fn withdraw_join_approvals_on_withdraw(
    write: &mut Write<'_>,
    caller: &Caller,
    parent: &request::Model,
    (actor, now): (Uuid, i64),
) -> Result<(), PersonRequestError> {
    if parent.kind == "agent_join" {
        let space_id = parent.space_id.ok_or(PersonRequestError::NotFound)?;
        let agent = parent
            .requester_agent_id
            .ok_or(PersonRequestError::NotFound)?;
        let members = MemberRepository::builder()
            .connection(write.transaction())
            .build();
        if let Some(member) = members
            .by_agent(space_id, agent)
            .await?
            .filter(|row| row.state == "pending")
        {
            let fixed_now = stored_time(now)?;
            withdraw_request_approvals(write, parent.id, Some(actor), fixed_now).await?;
            let held = withdraw_member_host_approvals(
                write,
                &caller.tenant_id,
                member.id,
                (Some(actor), None, fixed_now),
            )
            .await?;
            let members = MemberRepository::builder()
                .connection(write.transaction())
                .build();
            if held {
                members
                    .end_agents_with_cause(&[member.id], (JOIN_WITHDRAWN_CAUSE, false), None, now)
                    .await?;
            } else {
                members.end_agents(&[member.id], now).await?;
            }
        }
        return Ok(());
    }
    let fixed_now = stored_time(now)?;
    super::agent_org_join::withdraw_org_joins(write, parent.id, fixed_now).await?;
    let attached_members =
        withdraw_request_approvals(write, parent.id, Some(actor), fixed_now).await?;
    let now_utc = chrono::DateTime::from_timestamp_millis(now)
        .ok_or_else(|| anyhow::anyhow!("Invalid withdrawal timestamp"))?;
    let closer = (caller.tenant_id.as_str(), Some(actor));
    end_withdrawn_joins(write, closer, parent.id, &attached_members, now_utc).await
}

async fn withdraw_request_approvals(
    write: &mut Write<'_>,
    request_id: Uuid,
    decided_by: Option<Uuid>,
    fixed_now: DateTimeWithTimeZone,
) -> Result<Vec<Uuid>, PersonRequestError> {
    let approval_repo = AgentApprovalRepository::builder()
        .connection(write.transaction())
        .build();
    let approvals = approval_repo.live_in_request(request_id).await?;
    let mut attached_members = Vec::new();
    for approval in approvals {
        if approval.state == "pending" {
            let member_id = approval.member_id;
            let mut active = approval.clone().into_active_model();
            active.state = Set("withdrawn".into());
            active.decided_by = Set(decided_by);
            active.decided_at = Set(Some(fixed_now));
            active.updated_at = Set(fixed_now);
            approval_repo.update(active).await?;
            if !attached_members.contains(&member_id) {
                attached_members.push(member_id);
            }
        }
    }
    if !attached_members.is_empty() {
        sync_request_attachments(write, &[request_id]).await?;
    }
    Ok(attached_members)
}

pub(super) async fn withdraw_member_host_approvals(
    write: &mut Write<'_>,
    tenant: &str,
    member_id: Uuid,
    (actor, cause, now): (Option<Uuid>, Option<&str>, DateTimeWithTimeZone),
) -> Result<bool, PersonRequestError> {
    let rows = AgentApprovalRepository::builder()
        .connection(write.transaction())
        .build()
        .for_members(&[member_id])
        .await?;
    let pending: Vec<_> = rows
        .into_iter()
        .filter(|row| row.origin == "host" && row.state == "pending")
        .collect();
    if pending.is_empty() {
        return Ok(false);
    }
    let request_ids: Vec<_> = pending
        .iter()
        .map(|row| row.request_id)
        .collect::<BTreeSet<_>>()
        .into_iter()
        .collect();
    PersonRequestRepository::builder()
        .connection(write.transaction())
        .build()
        .locked_ids(&request_ids)
        .await?;
    for row in pending {
        let mut active = row.into_active_model();
        active.state = Set("withdrawn".into());
        active.decided_by = Set(actor);
        active.decided_at = Set(Some(now));
        active.updated_at = Set(now);
        AgentApprovalRepository::builder()
            .connection(write.transaction())
            .build()
            .update(active)
            .await?;
    }
    sync_request_attachments(write, &request_ids).await?;
    close_empty_host_requests(write, tenant, &request_ids, (actor, cause, now)).await?;
    Ok(true)
}

async fn close_empty_host_requests(
    write: &mut Write<'_>,
    tenant: &str,
    request_ids: &[Uuid],
    (actor, cause, now): (Option<Uuid>, Option<&str>, DateTimeWithTimeZone),
) -> Result<(), PersonRequestError> {
    let host_requests = PersonRequestRepository::builder()
        .connection(write.transaction())
        .build()
        .locked_ids(request_ids)
        .await?;
    let pending =
        super::agent_org_join::host_requests_with_pending_joins(write.transaction(), request_ids)
            .await?;
    for mut host_req in host_requests {
        if host_req.status != "pending" || host_req.space_id.is_some() {
            continue;
        }
        if pending.contains(&host_req.id) {
            continue;
        }
        let prior_waits_on = host_req.waits_on;
        host_req.status = "withdrawn".into();
        host_req.cause = cause.map(str::to_owned);
        host_req.open_task_id = None;
        host_req.waits_on = None;
        host_req.decided_by = actor;
        host_req.decided_at = Some(now);
        let mut saved = PersonRequestRepository::builder()
            .connection(write.transaction())
            .build()
            .update(host_req.into_active_model().reset_all())
            .await?;
        saved.waits_on = prior_waits_on;
        let (refs, mut metadata) = event_parts(&saved, "pending");
        if let Some(cause) = cause {
            metadata.insert("cause".into(), json!(cause));
        }
        metadata.insert("recipients".into(), json!([]));
        write.record_kind_metadata(
            WriteOperation::WithdrawRequest,
            REQUEST_WITHDRAWN,
            tenant,
            (refs, metadata),
        );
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
    model.decision_id = Set(decision.and_then(|child| child.decision_id));
    keep_channel(&mut model, decision);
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
