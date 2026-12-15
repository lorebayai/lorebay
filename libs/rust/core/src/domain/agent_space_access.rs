use sea_orm::DatabaseTransaction;

use crate::domain::stored::require_stored_id;
use crate::entity::member;
use crate::repository::{MemberRepository, PersonRepository, SpaceRepository};
use crate::{
    CallContext, CallOperation, CallTarget, Caller, CallerError, LibraryState, ServerWordPlace,
    ServerWordsInput, WriteOperation, space_of_target,
};

pub(crate) fn no_space_exempt(operation: CallOperation) -> bool {
    matches!(
        operation,
        CallOperation::Write(
            WriteOperation::BindAgentSession
                | WriteOperation::WithdrawRequest
                | WriteOperation::JoinSpace
                | WriteOperation::CreateSpace
        ) | CallOperation::Read(
            "get_session_start"
                | "get_request_arrivals"
                | "get_agent_admissions"
                | "resolve_caller_namespace"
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
    let spaces = SpaceRepository::builder()
        .connection(transaction)
        .build()
        .in_tenant(&caller.tenant_id)
        .await?;
    Ok(MemberRepository::builder()
        .connection(transaction)
        .build()
        .agent_memberships(
            require_stored_id(caller.agent()?)?,
            &spaces.into_iter().map(|space| space.id).collect::<Vec<_>>(),
        )
        .await?)
}

pub(crate) async fn check_agent_in_space(
    state: &LibraryState,
    transaction: &DatabaseTransaction,
    call: &CallContext<'_>,
) -> anyhow::Result<Result<(), CallerError>> {
    if call.caller.agent.is_none() || no_space_exempt(call.operation) {
        return Ok(Ok(()));
    }
    require_named_agent_space(state, transaction, call.caller, call.target).await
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
