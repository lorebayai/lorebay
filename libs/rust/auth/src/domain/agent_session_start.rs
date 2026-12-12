use lorebay_core::{
    AgentIdentity, Caller, PageOptions, PersonRequestFilters, PersonRequestStatus, TaskFilters,
    TaskInclude, list_person_requests, list_spaces, list_tasks, person_by_id, read_task_by_id,
};
use sea_orm::TransactionTrait;
use serde_json::{Value, json};

use super::access::AgentCaller;
use super::caller::VerifiedCaller;
use super::named_agents::{
    JoinSpaceInput, NamedAgentError, NamedJoin, bind_agent_session, carried_agents, join_space,
    selected_agent,
};
use super::stored::require_stored_id;
use crate::AuthState;
use crate::repository::agent_sign_in::AgentSignInRepository;

pub async fn join_space_as_caller(
    state: &AuthState,
    caller: &Caller,
    input: JoinSpaceInput,
    keyed: Option<lorebay_http::KeyedWrite>,
) -> Result<NamedJoin, NamedAgentError> {
    let connection = connection_caller(state, caller).await?;
    join_space(state, &connection, input, keyed).await
}

pub async fn get_session_start(
    state: &AuthState,
    caller: &Caller,
    agent: Option<&str>,
    session: Option<&str>,
) -> Result<Value, NamedAgentError> {
    let mut connection = connection_caller(state, caller).await?;
    let selected = if let Some(agent) = agent {
        Some(bind_agent_session(state, &connection, agent, session).await?)
    } else {
        selected_agent(
            state.database.connection(),
            &connection.tenant_id,
            &connection.agent_sign_in_id,
            None,
            session,
        )
        .await?
    };
    if let Some(selected) = selected {
        connection.agent = Some(selected.clone());
        return named_start(state, &connection, selected, session).await;
    }
    let transaction = state.database.connection().begin().await?;
    let carried = carried_agents(
        &transaction,
        require_stored_id(&connection.tenant_id)?,
        require_stored_id(&connection.agent_sign_in_id)?,
    )
    .await?;
    transaction.commit().await?;
    if carried.is_empty() {
        return Ok(
            json!({"connection":connection.agent_sign_in_id,"next_step":"Call join_space with a space join code and your name."}),
        );
    }
    Ok(
        json!({"instruction":"Call get_session_start with agent_id to select an agent for this session.","agents":carried.into_iter().map(|agent|AgentIdentity {id:agent.id.to_string(),name:agent.name}).collect::<Vec<_>>()}),
    )
}

async fn connection_caller(
    state: &AuthState,
    caller: &Caller,
) -> Result<AgentCaller, NamedAgentError> {
    let id = caller
        .agent_sign_in_id
        .as_deref()
        .ok_or(lorebay_core::CallerError::AgentRequired)?;
    let row = AgentSignInRepository::builder()
        .connection(state.database.connection())
        .build()
        .read_by_id(require_stored_id(id)?)
        .await?
        .filter(|row| {
            row.tenant_id.to_string() == caller.tenant_id
                && row.sponsor_person_id.to_string() == caller.person_id
        })
        .ok_or(NamedAgentError::NotFound)?;
    if row.ended_at.is_some() {
        return Err(NamedAgentError::Ended);
    }
    Ok(AgentCaller::builder()
        .tenant_id(caller.tenant_id.clone())
        .account_id(row.account_id.to_string())
        .person_id(caller.person_id.clone())
        .tenant_kind(caller.tenant_kind)
        .org_role(caller.org_role)
        .agent_sign_in_id(id)
        .agent(caller.agent.clone())
        .build())
}

async fn named_start(
    state: &AuthState,
    connection: &AgentCaller,
    agent: AgentIdentity,
    session: Option<&str>,
) -> Result<Value, NamedAgentError> {
    let caller = VerifiedCaller::Agent(connection.clone()).library_caller();
    let binding = json!({"connection":connection.agent_sign_in_id,"session":session.unwrap_or(&connection.agent_sign_in_id),"agent":agent.id});
    let admissions =
        lorebay_core::read_agent_admissions(&state.library, &caller, &agent.id).await?;
    let pending = admissions
        .iter()
        .filter(|row| row.state == "pending")
        .cloned()
        .collect::<Vec<_>>();
    let transaction = state.database.connection().begin().await?;
    let sponsor = person_by_id(&transaction, &caller.tenant_id, caller.person_id())
        .await
        .map_err(anyhow::Error::from)?
        .ok_or(NamedAgentError::NotFound)?;
    transaction.commit().await?;
    let spaces = list_spaces(&state.library, &caller, page())
        .await
        .map_err(anyhow::Error::from)?;
    if spaces.items.is_empty() && !pending.is_empty() {
        return Ok(json!({"status":"pending","joins":pending}));
    }
    let waiting_count = lorebay_core::count_agent_waiting_requests(&state.library, &caller)
        .await
        .map_err(anyhow::Error::from)?;
    if spaces.items.is_empty() {
        return Ok(
            json!({"agent":agent,"sponsor":{"id":sponsor.id,"name":sponsor.name},"binding":binding,"waiting_count":waiting_count,"next_step":"Join a space with its current join code."}),
        );
    }
    let mut work = Vec::new();
    for space in &spaces.items {
        // Each public space read applies its own caller policy and current membership.
        let mut supported = supported_work(state, &caller, &space.id).await?;
        let pending = list_person_requests(
            &state.library,
            &caller,
            &space.id,
            page(),
            PersonRequestFilters::new(Some(PersonRequestStatus::Pending), None)
                .map_err(anyhow::Error::from)?,
        )
        .await
        .map_err(anyhow::Error::from)?;
        supported["requests"] = json!({
            "items":pending.items.into_iter().filter(|request| request.requester_agent_id.as_deref() == Some(agent.id.as_str())).collect::<Vec<_>>(),
            "next_cursor":pending.next_cursor,
        });
        work.push(supported);
    }
    Ok(
        json!({"agent":agent,"sponsor":{"id":sponsor.id,"name":sponsor.name},"binding":binding,"spaces":spaces.items,"spaces_next_cursor":spaces.next_cursor,"work":work}),
    )
}

async fn supported_work(
    state: &AuthState,
    caller: &Caller,
    space: &str,
) -> Result<Value, NamedAgentError> {
    let own = list_tasks(
        &state.library,
        caller,
        space,
        page(),
        TaskFilters::builder()
            .person(None)
            .agent(Some(caller.agent()?.into()))
            .state(None)
            .own_open(true)
            .keyword(None)
            .build(),
    )
    .await
    .map_err(anyhow::Error::from)?;
    let next_cursor = own.next_cursor;
    let mut tasks = Vec::new();
    for task in own.items {
        let read = read_task_by_id(
            &state.library,
            caller,
            task.task_id.expose(),
            Some(TaskInclude::Outline(page())),
        )
        .await
        .map_err(anyhow::Error::from)?;
        tasks.push(json!({"space":read.space,"task":read.task,"checkpoints":read.outline.map(|page|json!({"items":page.items,"next_cursor":page.next_cursor})),"files":read.files}));
    }
    let available = list_tasks(
        &state.library,
        caller,
        space,
        page(),
        TaskFilters::builder()
            .person(None)
            .agent(None)
            .state(None)
            .own_open(false)
            .claimable(true)
            .keyword(None)
            .build(),
    )
    .await;
    let mut supported = json!({"space":space,"tasks":{"items":tasks,"next_cursor":next_cursor}});
    match available {
        Ok(page) => {
            supported["claimable"] = json!({"items":page.items,"next_cursor":page.next_cursor})
        }
        Err(lorebay_core::TaskError::Access(lorebay_core::TaskAccessError::Space(
            lorebay_core::SpaceAccessError::PermissionRequired,
        ))) => {}
        Err(error) => return Err(anyhow::Error::from(error).into()),
    }
    Ok(supported)
}

fn page() -> PageOptions {
    PageOptions {
        page_size: 100,
        cursor: None,
    }
}
