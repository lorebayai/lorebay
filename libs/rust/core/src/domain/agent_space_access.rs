use std::slice::from_ref;

use lorebay_messages::Message;
use sea_orm::{ConnectionTrait, DatabaseTransaction, DbErr};
use uuid::Uuid;

use super::agent_departure_notice::departure_space_name;
use super::agent_members::pending_waiting_line;
use super::person_request_withdraw::JOIN_WITHDRAWN_CAUSE;
use super::request_arrivals_format::withdrawal_reason;
use crate::caller_policy::target_space_row;
use crate::domain::stored::require_stored_id;
use crate::entity::{agent_org_join, member, space, space_agent_approval};
use crate::repository::{
    AgentApprovalRepository, AgentOrgJoinRepository, MemberRepository, PersonRepository,
    PersonRequestRepository, SpaceRepository,
};
use crate::{
    CallContext, CallOperation, CallTarget, Caller, CallerError, LibraryState, Refusal,
    RefusalKind, ServerWordPlace, ServerWordsInput, SpaceAccessError, WriteOperation, read_role,
    space_of_target,
};

/// Reports whether an agent was ever admitted to a space in `tenant_id`; erased spaces don't count.
pub async fn is_admitted_agent(
    transaction: &DatabaseTransaction,
    tenant_id: &str,
    agent_id: uuid::Uuid,
) -> anyhow::Result<bool> {
    let memberships = agent_memberships_in_tenant(transaction, tenant_id, agent_id).await?;
    let org = AgentOrgJoinRepository::builder()
        .connection(transaction)
        .build()
        .for_agents(require_stored_id(tenant_id)?, &[agent_id])
        .await?;
    Ok(memberships.iter().any(|row| row.admitted_at.is_some())
        || org.iter().any(|row| row.state == "admitted"))
}

/// Whether the sponsor's agent is in a space, as its rename prompt requires.
pub async fn agent_has_space<C: ConnectionTrait>(
    connection: &C,
    (tenant, sponsor): (Uuid, Uuid),
    agent: Uuid,
) -> Result<bool, DbErr> {
    let members = MemberRepository::builder().connection(connection).build();
    let spaces = members
        .latest_agent_spaces(tenant, sponsor, agent, 1)
        .await?;
    Ok(!spaces.is_empty())
}

/// The ID and name of each active space the sponsor's agent is an active member of.
pub async fn agent_active_spaces<C: ConnectionTrait>(
    connection: &C,
    (tenant, sponsor): (Uuid, Uuid),
    agent: Uuid,
) -> Result<Vec<(Uuid, String)>, DbErr> {
    let spaces = SpaceRepository::builder()
        .connection(connection)
        .build()
        .in_tenant(&tenant.to_string())
        .await?
        .into_iter()
        .filter(|space| space.state == "active")
        .collect::<Vec<_>>();
    let ids = spaces.iter().map(|space| space.id).collect::<Vec<_>>();
    let members = MemberRepository::builder()
        .connection(connection)
        .build()
        .active_for_agents(&ids, &[agent])
        .await?;
    Ok(spaces
        .into_iter()
        .filter(|space| {
            members
                .iter()
                .any(|row| row.space_id == space.id && row.account_id == sponsor)
        })
        .map(|space| (space.id, space.name))
        .collect())
}

/// Checks a named agent's explicit space access before admission fallbacks run.
pub async fn archived_agent_refusal(
    transaction: &DatabaseTransaction,
    caller: &Caller,
    target: CallTarget<'_>,
) -> anyhow::Result<Option<CallerError>> {
    let Some(agent) = caller.agent_id() else {
        return Ok(None);
    };
    let Some(space) = target_space_row(transaction, caller, target)
        .await?
        .filter(|space| space.state == "archived")
    else {
        return Ok(None);
    };
    let Some(member) = MemberRepository::builder()
        .connection(transaction)
        .build()
        .by_agent(space.id, agent)
        .await?
        .filter(|member| {
            member.account_id.to_string() == caller.person_id()
                && member.state == "removed"
                // A withdrawn join never disconnected the agent; it keeps its own refusal.
                && member.removed_cause.as_deref() != Some(JOIN_WITHDRAWN_CAUSE)
        })
    else {
        return Ok(None);
    };
    if read_role(transaction, caller.person_id(), &space.id.to_string())
        .await?
        .is_none()
    {
        return Ok(Some(CallerError::AgentNotFound));
    }
    let error = if member.removed_cause.as_deref() == Some("space_archived") {
        CallerError::Refused(Refusal {
            kind: RefusalKind::Conflict,
            code: "space.archived",
            sentence: SpaceAccessError::Archived { space: space.name }.message(),
            members: Default::default(),
        })
    } else {
        let space = departure_space_name(transaction, &member)
            .await?
            .unwrap_or_default();
        CallerError::AgentDisconnected(
            SpaceAccessError::AgentDisconnected {
                agent: member.agent_name.unwrap_or_default(),
                space,
                removed_by: member.removed_actor_name.filter(|_| member.return_needs_ok),
            }
            .message(),
        )
    };
    Ok(Some(error))
}

pub(crate) fn no_space_exempt(operation: CallOperation) -> bool {
    matches!(
        operation,
        CallOperation::Write(
            WriteOperation::BindAgentSession
                | WriteOperation::RecordSpaceContextDelivery
                | WriteOperation::WithdrawRequest
                | WriteOperation::JoinOrg
                | WriteOperation::JoinSpace
                | WriteOperation::CreateSpace
        ) | CallOperation::Read(
            "get_session_start"
                | "list_arrivals"
                | "get_agent_admissions"
                | "resolve_caller_namespace"
                | "get_link"
        )
    )
}

pub(crate) async fn agent_memberships(
    transaction: &DatabaseTransaction,
    caller: &Caller,
) -> anyhow::Result<Vec<member::Model>> {
    if caller.agent.is_none() {
        return Ok(Vec::new());
    }
    agent_memberships_in_tenant(
        transaction,
        &caller.tenant_id,
        require_stored_id(caller.agent()?)?,
    )
    .await
}

async fn agent_memberships_in_tenant(
    transaction: &DatabaseTransaction,
    tenant_id: &str,
    agent_id: uuid::Uuid,
) -> anyhow::Result<Vec<member::Model>> {
    let spaces = SpaceRepository::builder()
        .connection(transaction)
        .build()
        .in_tenant(tenant_id)
        .await?;
    Ok(MemberRepository::builder()
        .connection(transaction)
        .build()
        .agent_memberships(
            agent_id,
            &spaces.into_iter().map(|space| space.id).collect::<Vec<_>>(),
        )
        .await?)
}

pub(crate) async fn check_agent_in_space(
    state: &LibraryState,
    transaction: &DatabaseTransaction,
    call: &CallContext<'_>,
) -> anyhow::Result<Result<(), CallerError>> {
    if call.caller.agent.is_none() {
        return Ok(Ok(()));
    }
    if !matches!(
        call.operation,
        CallOperation::Write(WriteOperation::JoinSpace | WriteOperation::JoinOrg)
            | CallOperation::Read("resolve_caller_namespace")
    ) {
        let target = call
            .space
            .map_or(call.target, |space| CallTarget::Space(&space.id));
        if let Some(refusal) = archived_agent_refusal(transaction, call.caller, target).await? {
            return Ok(Err(refusal));
        }
    }
    if !matches!(
        call.operation,
        CallOperation::Write(WriteOperation::JoinSpace | WriteOperation::JoinOrg)
            | CallOperation::Read("resolve_caller_namespace")
    ) && let Some(error) = Box::pin(ended_host_join((transaction, &state.settings().catalogs), call.caller)).await?
        // The agent may repeat the withdrawal that ended its join.
        && !matches!(
            (&error, call.operation),
            (
                SpaceAccessError::AgentJoinWithdrawn { .. },
                CallOperation::Write(WriteOperation::WithdrawRequest)
            )
        )
    {
        return Ok(Err(membership_refusal(&error)));
    }
    if !matches!(
        call.operation,
        CallOperation::Write(
            WriteOperation::JoinSpace | WriteOperation::JoinOrg | WriteOperation::WithdrawRequest
        ) | CallOperation::Read("resolve_caller_namespace")
    ) && let Some(error) = pending_org_join(state, transaction, call.caller).await?
    {
        return Ok(Err(membership_refusal(&error)));
    }
    if no_space_exempt(call.operation) {
        return Ok(Ok(()));
    }
    require_named_agent_space(state, transaction, call.caller, call.target).await
}

/// The refusal of a withdrawn join, with the reason of the request that ended it.
pub(super) async fn join_withdrawn_error(
    (transaction, catalogs): (&DatabaseTransaction, &lorebay_messages::Catalogs),
    member: &member::Model,
    (agent, space): (String, String),
) -> Result<SpaceAccessError, DbErr> {
    let reason = match latest_host_ending(transaction, from_ref(member)).await? {
        Some(approval) => withdrawn_join_reason(transaction, catalogs, &approval).await?,
        None => None,
    };
    Ok(SpaceAccessError::AgentJoinWithdrawn {
        agent,
        space,
        reason,
    })
}

fn membership_refusal(error: &SpaceAccessError) -> CallerError {
    CallerError::Refused(Refusal {
        kind: RefusalKind::Rule,
        code: error.code(),
        sentence: error.message(),
        members: Default::default(),
    })
}

/// Why an agent in no space was kept out, when a Host's OK ended its latest join.
pub(super) async fn ended_host_join(
    (transaction, catalogs): (&DatabaseTransaction, &lorebay_messages::Catalogs),
    caller: &Caller,
) -> anyhow::Result<Option<SpaceAccessError>> {
    if PersonRepository::builder()
        .connection(transaction)
        .build()
        .by_id(&caller.tenant_id, caller.person_id())
        .await?
        .is_none()
    {
        return Ok(None);
    }
    let memberships = agent_memberships(transaction, caller).await?;
    if memberships
        .iter()
        .any(|row| matches!(row.state.as_str(), "active" | "pending"))
    {
        return Ok(None);
    }
    let latest = latest_host_ending(transaction, &memberships).await?;
    if let Some(org) = super::agent_org_join::org_join_for_caller(transaction, caller)
        .await?
        .filter(|row| row.state == "declined")
        && latest
            .as_ref()
            .is_none_or(|approval| approval.decided_at.is_none_or(|at| org.updated_at > at))
    {
        return ended_org_join(transaction, caller, catalogs, org).await;
    }
    let Some(approval) = latest else {
        return Ok(None);
    };
    let Some((member, space)) = first_joined_space(transaction, &approval).await? else {
        return Ok(None);
    };
    let agent = caller
        .agent
        .as_ref()
        .map(|agent| agent.name.clone())
        .unwrap_or_default();
    let space = join_refusal_space_name(transaction, &member, space.name).await?;
    if approval.state == "declined" {
        return Ok(Some(SpaceAccessError::AgentDeclined { agent, space }));
    }
    let reason = withdrawn_join_reason(transaction, catalogs, &approval).await?;
    Ok(Some(SpaceAccessError::AgentJoinWithdrawn {
        agent,
        space,
        reason,
    }))
}

/// The Host OK that ended a join last, among the joins a decline or a withdrawal ended.
async fn latest_host_ending(
    transaction: &DatabaseTransaction,
    memberships: &[member::Model],
) -> Result<Option<space_agent_approval::Model>, DbErr> {
    let ended: Vec<_> = memberships
        .iter()
        .filter_map(|row| {
            let state = match (row.state.as_str(), row.removed_cause.as_deref()) {
                ("declined", _) => "declined",
                ("removed", Some(JOIN_WITHDRAWN_CAUSE)) => "withdrawn",
                _ => return None,
            };
            Some((row.id, state))
        })
        .collect();
    let ids: Vec<_> = ended.iter().map(|(id, _)| *id).collect();
    Ok(AgentApprovalRepository::builder()
        .connection(transaction)
        .build()
        .for_members(&ids)
        .await?
        .into_iter()
        .filter(|row| row.origin == "host" && ended.contains(&(row.member_id, row.state.as_str())))
        .max_by_key(|row| (row.decided_at, row.id)))
}

pub(super) async fn join_refusal_space_name(
    transaction: &DatabaseTransaction,
    member: &member::Model,
    name: String,
) -> Result<String, SpaceAccessError> {
    let (sponsor, space) = (member.account_id.to_string(), member.space_id.to_string());
    if member.admitted_at.is_some() || read_role(transaction, &sponsor, &space).await?.is_none() {
        return Ok(String::new());
    }
    Ok(name)
}

/// The first join that waited on the request that asked for this OK.
async fn first_joined_space(
    transaction: &DatabaseTransaction,
    approval: &space_agent_approval::Model,
) -> Result<Option<(member::Model, space::Model)>, DbErr> {
    let member_id = AgentApprovalRepository::builder()
        .connection(transaction)
        .build()
        .earliest_in_request(approval.request_id)
        .await?
        .map_or(approval.member_id, |row| row.member_id);
    let Some(member) = MemberRepository::builder()
        .connection(transaction)
        .build()
        .by_id(member_id)
        .await?
    else {
        return Ok(None);
    };
    let space = SpaceRepository::builder()
        .connection(transaction)
        .build()
        .live_by_id(&member.space_id.to_string())
        .await?;
    Ok(space.map(|space| (member, space)))
}

async fn withdrawn_join_reason(
    transaction: &DatabaseTransaction,
    catalogs: &lorebay_messages::Catalogs,
    approval: &space_agent_approval::Model,
) -> Result<Option<Message>, DbErr> {
    let request = PersonRequestRepository::builder()
        .connection(transaction)
        .build()
        .by_ids(&[approval.request_id])
        .await?
        .pop();
    Ok(request
        // A request withdrawn after this OK had already ended gives its reason to other joins.
        .filter(|row| {
            (row.reason.is_some() || row.reason_code.is_some())
                && row.decided_at == approval.decided_at
        })
        .and_then(|row| withdrawal_reason(&row, catalogs)))
}

async fn require_named_agent_space(
    state: &LibraryState,
    transaction: &DatabaseTransaction,
    caller: &Caller,
    target: CallTarget<'_>,
) -> anyhow::Result<Result<(), CallerError>> {
    // Preserve the record's not-found refusal for a caller from another tenant.
    if PersonRepository::builder()
        .connection(transaction)
        .build()
        .by_id(&caller.tenant_id, caller.person_id())
        .await?
        .is_none()
    {
        return Ok(Ok(()));
    }
    let memberships = agent_memberships(transaction, caller).await?;
    if memberships.iter().any(|row| row.state == "active") {
        return Ok(Ok(()));
    }
    if target != CallTarget::None
        && let Some(space) = space_of_target(transaction, caller, target).await?
        && memberships.iter().any(|row| {
            row.space_id.to_string() == space.id
                && matches!(row.state.as_str(), "pending" | "declined")
        })
    {
        return Ok(Ok(()));
    }
    if let Some(detail) =
        inactive_agent_space_words(state, transaction, caller, &memberships).await?
    {
        return Ok(Err(CallerError::AgentNoSpace(detail)));
    }
    let input = space_words_input(state, transaction, caller, &memberships).await?;
    Ok(Err(CallerError::AgentNoSpace(super::agent_only(
        state
            .settings()
            .server_words
            .render(ServerWordPlace::AgentNoSpace, &input),
    ))))
}

async fn inactive_agent_space_words(
    state: &LibraryState,
    transaction: &DatabaseTransaction,
    caller: &Caller,
    memberships: &[member::Model],
) -> anyhow::Result<Option<Message>> {
    let spaces = SpaceRepository::builder().connection(transaction).build();
    if let Some(pending) = memberships.iter().find(|row| row.state == "pending")
        && let Some(space) = spaces.live_by_id(&pending.space_id.to_string()).await?
    {
        let space = join_refusal_space_name(transaction, pending, space.name).await?;
        let detail = pending_waiting_line(
            (transaction, &state.settings().catalogs),
            &caller.tenant_id,
            (pending.agent_name.as_deref().unwrap_or_default(), &space),
            pending.id,
        )
        .await?;
        return Ok(Some(detail));
    }
    let latest = memberships
        .iter()
        .filter(|row| row.state == "removed")
        .max_by_key(|row| row.removed_at);
    if let Some(removed) =
        latest.filter(|row| row.removed_cause.as_deref() == Some("space_archived"))
        && let Some(space) = spaces.live_by_id(&removed.space_id.to_string()).await?
        && space.state == "archived"
        && read_role(transaction, caller.person_id(), &space.id.to_string())
            .await?
            .is_some()
    {
        return Ok(Some(SpaceAccessError::unnamed_archive().message()));
    }
    Ok(None)
}

/// Supplies the session-start and no-space places with the sponsor's current creation permissions.
pub async fn agent_space_words(
    state: &LibraryState,
    caller: &Caller,
) -> anyhow::Result<ServerWordsInput> {
    state
        .run_server_read(async |handle| {
            let memberships = agent_memberships(handle.transaction(), caller).await?;
            space_words_input(state, handle.transaction(), caller, &memberships).await
        })
        .await
}

async fn space_words_input(
    state: &LibraryState,
    transaction: &DatabaseTransaction,
    caller: &Caller,
    memberships: &[member::Model],
) -> anyhow::Result<ServerWordsInput> {
    let sponsor = PersonRepository::builder()
        .connection(transaction)
        .build()
        .by_id(&caller.tenant_id, caller.person_id())
        .await?
        .ok_or_else(|| anyhow::anyhow!("Missing agent sponsor"))?;
    Ok(ServerWordsInput::builder()
        .agent(
            caller
                .agent
                .as_ref()
                .map(|agent| agent.name.clone())
                .unwrap_or_default(),
        )
        .sponsor(sponsor.name)
        .awaiting_first_space(
            !memberships.iter().any(|row| row.admitted_at.is_some())
                && super::agent_org_join::org_join_for_caller(transaction, caller)
                    .await?
                    .is_some_and(|row| row.state == "admitted"),
        )
        .sponsor_can_create_spaces(state.sponsor_can_create_spaces(transaction, caller).await?)
        .build())
}

/// Applies the agent's space requirement for a transport operation that Auth owns.
pub async fn require_agent_space(
    state: &LibraryState,
    caller: &Caller,
    target: CallTarget<'_>,
) -> anyhow::Result<Result<(), CallerError>> {
    state
        .run_server_read(async |handle| {
            let transaction = handle.transaction();
            if let Some(error) = pending_org_join(state, transaction, caller).await? {
                return Ok(Err(membership_refusal(&error)));
            }
            let answer = require_named_agent_space(state, transaction, caller, target).await?;
            if matches!(answer, Err(CallerError::AgentNoSpace(_)))
                && let Some(error) = Box::pin(ended_host_join(
                    (transaction, &state.settings().catalogs),
                    caller,
                ))
                .await?
            {
                return Ok(Err(membership_refusal(&error)));
            }
            Ok(answer)
        })
        .await
}

async fn pending_org_join(
    state: &LibraryState,
    transaction: &DatabaseTransaction,
    caller: &Caller,
) -> anyhow::Result<Option<SpaceAccessError>> {
    let Some(row) = super::agent_org_join::org_join_for_caller(transaction, caller)
        .await?
        .filter(|row| row.state == "pending")
    else {
        return Ok(None);
    };
    if agent_memberships(transaction, caller)
        .await?
        .iter()
        .any(|row| row.state == "active")
    {
        return Ok(None);
    }
    let agent = caller
        .agent
        .as_ref()
        .map(|agent| agent.name.as_str())
        .unwrap_or_default();
    let detail = super::agent_org_join::org_waiting_line(
        transaction,
        &state.settings().catalogs,
        &row,
        agent,
    )
    .await?;
    Ok(Some(SpaceAccessError::AgentJoinWaiting { detail }))
}

async fn ended_org_join(
    transaction: &DatabaseTransaction,
    caller: &Caller,
    catalogs: &lorebay_messages::Catalogs,
    row: agent_org_join::Model,
) -> anyhow::Result<Option<SpaceAccessError>> {
    let namespace = crate::tenants_by_id(transaction, from_ref(&caller.tenant_id))
        .await?
        .remove(&caller.tenant_id)
        .ok_or_else(|| anyhow::anyhow!("Missing org join namespace"))?;
    let agent = caller
        .agent
        .as_ref()
        .map(|agent| agent.name.clone())
        .unwrap_or_default();
    let request = PersonRequestRepository::builder()
        .connection(transaction)
        .build()
        .by_ids(&row.request_id.into_iter().collect::<Vec<_>>())
        .await?
        .pop();
    let error = if let Some(request) = request.filter(|request| request.status == "withdrawn") {
        SpaceAccessError::AgentJoinWithdrawn {
            agent,
            space: namespace.name,
            reason: withdrawal_reason(&request, catalogs),
        }
    } else {
        SpaceAccessError::AgentDeclined {
            agent,
            space: namespace.name,
        }
    };
    Ok(Some(error))
}
