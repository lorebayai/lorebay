use sea_orm::{ConnectionTrait, DatabaseTransaction, DbErr};
use uuid::Uuid;

use crate::caller_policy::target_space_row;
use crate::domain::stored::require_stored_id;
use crate::entity::{member, space};
use crate::repository::{
    AgentApprovalRepository, MemberRepository, PersonRepository, SpaceRepository,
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
    Ok(memberships.iter().any(|row| row.admitted_at.is_some()))
}

/// Whether the sponsor's agent is in a space, as its rename prompt requires.
pub async fn agent_has_space<C: ConnectionTrait>(
    connection: &C,
    (tenant, sponsor): (Uuid, Uuid),
    agent: Uuid,
) -> Result<bool, DbErr> {
    let members = MemberRepository::builder().connection(connection).build();
    let space = members.latest_agent_space(tenant, sponsor, agent).await?;
    Ok(space.is_some())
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
            member.account_id.to_string() == caller.person_id() && member.state == "removed"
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
            sentence: SpaceAccessError::Archived { space: space.name }
                .to_string()
                .into(),
            members: Default::default(),
        })
    } else {
        CallerError::AgentDisconnected(
            SpaceAccessError::AgentDisconnected {
                agent: member.agent_name.unwrap_or_default(),
                space: space.name,
            }
            .to_string(),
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
        CallOperation::Write(WriteOperation::JoinSpace)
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
        CallOperation::Write(WriteOperation::JoinSpace)
            | CallOperation::Read("resolve_caller_namespace")
    ) && let Some(refusal) = declined_host_join_refusal(transaction, call.caller).await?
    {
        return Ok(Err(CallerError::Refused(refusal)));
    }
    if no_space_exempt(call.operation) {
        return Ok(Ok(()));
    }
    require_named_agent_space(state, transaction, call.caller, call.target).await
}

async fn declined_host_join_refusal(
    transaction: &DatabaseTransaction,
    caller: &Caller,
) -> anyhow::Result<Option<Refusal>> {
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
    let Some(space) = declined_host_space(transaction, &memberships).await? else {
        return Ok(None);
    };
    let agent = caller
        .agent
        .as_ref()
        .map(|agent| agent.name.as_str())
        .unwrap_or_default();
    Ok(Some(Refusal {
        kind: RefusalKind::Rule,
        code: "agent.declined",
        sentence: format!("{agent}'s join to {} was declined.", space.name).into(),
        members: Default::default(),
    }))
}

async fn declined_host_space(
    transaction: &DatabaseTransaction,
    memberships: &[member::Model],
) -> anyhow::Result<Option<space::Model>> {
    let declined_ids: Vec<_> = memberships
        .iter()
        .filter(|row| row.state == "declined")
        .map(|row| row.id)
        .collect();
    earliest_declined_host_space(transaction, &declined_ids).await
}

async fn earliest_declined_host_space(
    transaction: &DatabaseTransaction,
    declined_ids: &[uuid::Uuid],
) -> anyhow::Result<Option<space::Model>> {
    if declined_ids.is_empty() {
        return Ok(None);
    }
    let approval_repo = AgentApprovalRepository::builder()
        .connection(transaction)
        .build();
    let Some(declined) = approval_repo
        .for_members(declined_ids)
        .await?
        .into_iter()
        .find(|row| row.origin == "host" && row.state == "declined")
    else {
        return Ok(None);
    };
    let member_id = approval_repo
        .earliest_in_request(declined.request_id)
        .await?
        .map_or(declined.member_id, |row| row.member_id);
    let Some(member) = MemberRepository::builder()
        .connection(transaction)
        .build()
        .by_id(member_id)
        .await?
    else {
        return Ok(None);
    };
    Ok(SpaceRepository::builder()
        .connection(transaction)
        .build()
        .live_by_id(&member.space_id.to_string())
        .await?)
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
    let input = space_words_input(state, transaction, caller, &memberships).await?;
    Ok(Err(CallerError::AgentNoSpace(
        state
            .settings()
            .server_words
            .render(ServerWordPlace::AgentNoSpace, &input),
    )))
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
        .awaiting_first_space(memberships.is_empty())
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
            require_named_agent_space(state, handle.transaction(), caller, target).await
        })
        .await
}
