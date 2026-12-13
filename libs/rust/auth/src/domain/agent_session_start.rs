use lorebay_core::{
    AgentIdentity, Caller, CallerError, PageOptions, PersonRequestFilters, PersonRequestStatus,
    TaskFilters, list_person_requests, list_tasks, person_by_id, read_agent_session_start_spaces,
    read_space, read_tasks_by_id,
};
use sea_orm::TransactionTrait;
use serde_json::{Value, json};

use super::access::{AgentCaller, ended_sign_in_error};
use super::account_deletion::refuse_deleted_account;
use super::caller::VerifiedCaller;
use super::named_agents::{
    JoinSpaceInput, NamedAgentError, NamedJoin, bind_agent_session, carried_agents,
    departure_error, join_space, selected_agent,
};
use super::stored::require_stored_id;
use crate::AuthState;
use crate::entity::agent_sign_in;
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

pub async fn get_space_session_start(
    state: &AuthState,
    caller: &Caller,
    space_id: &str,
    session: Option<&str>,
) -> Result<Value, NamedAgentError> {
    super::named_agents::validate_session_key(session)?;
    let mut connection = connection_caller(state, caller).await?;
    let agent = caller.agent.clone().ok_or(CallerError::AgentNotNamed)?;
    connection.agent = Some(agent.clone());
    let caller = VerifiedCaller::Agent(connection.clone()).library_caller();
    let binding = json!({"connection":connection.agent_sign_in_id,"session":session.unwrap_or(&connection.agent_sign_in_id),"agent":agent.id});
    let transaction = state.database.connection().begin().await?;
    let sponsor = person_by_id(&transaction, &caller.tenant_id, caller.person_id())
        .await?
        .ok_or(NamedAgentError::NotFound)?;
    transaction.commit().await?;
    let space = read_space(&state.library, &caller, space_id).await?;
    let work = vec![space_work(state, &caller, &space.id, &agent.id).await?];
    Ok(
        json!({"agent":agent,"sponsor":{"id":sponsor.id,"name":sponsor.name},"binding":binding,"spaces":[space],"pending":[],"work":work}),
    )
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
    } else if let Some(selected) = caller.agent.clone() {
        Some(selected)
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
        let selected_caller = VerifiedCaller::Agent(connection.clone()).library_caller();
        let notice =
            lorebay_core::consume_departure_notice(&state.library, &selected_caller).await?;
        let mut answer = named_start(state, &connection, selected, session)
            .await
            .map_err(|error| departure_error(error, notice.as_ref()))?;
        if let Some(notice) = notice {
            answer["notice"] = json!(notice.sentence);
        }
        return Ok(answer);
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
            json!({"connection":connection.agent_sign_in_id,"next_step":state.library.settings().server_words.render(lorebay_core::ServerWordPlace::FirstSpaceNextStep, &lorebay_core::agent_space_words(&state.library, caller).await?)}),
        );
    }
    Ok(
        json!({"instruction":"Call get_session_start with agent_id to select an agent for this session.","agents":carried.into_iter().map(|agent|AgentIdentity {id:agent.id.to_string(),name:agent.name}).collect::<Vec<_>>()}),
    )
}

pub(super) async fn discover_agent_caller(
    state: &AuthState,
    caller: &Caller,
) -> Result<(agent_sign_in::Model, AgentCaller), NamedAgentError> {
    discover_agent_caller_in(state.database.connection(), caller).await
}

async fn discover_agent_caller_in(
    connection: &impl sea_orm::ConnectionTrait,
    caller: &Caller,
) -> Result<(agent_sign_in::Model, AgentCaller), NamedAgentError> {
    let id = caller
        .agent_sign_in_id
        .as_deref()
        .ok_or(lorebay_core::CallerError::AgentRequired)?;
    let row = AgentSignInRepository::builder()
        .connection(connection)
        .build()
        .read_by_id(require_stored_id(id)?)
        .await?
        .filter(|row| {
            row.tenant_id.to_string() == caller.tenant_id
                && row.sponsor_person_id.to_string() == caller.person_id
        })
        .ok_or(NamedAgentError::NotFound)?;
    let agent_caller = AgentCaller::builder()
        .tenant_id(caller.tenant_id.clone())
        .account_id(row.account_id.to_string())
        .person_id(caller.person_id.clone())
        .tenant_kind(caller.tenant_kind)
        .org_role(caller.org_role)
        .agent_sign_in_id(id)
        .agent(caller.agent.clone())
        .channel(caller.channel)
        .build();
    Ok((row, agent_caller))
}

async fn connection_caller(
    state: &AuthState,
    caller: &Caller,
) -> Result<AgentCaller, NamedAgentError> {
    // A concurrent tenant purge can make ending and departure reads disagree across snapshots.
    let transaction = lorebay_database::begin_read(state.database.connection()).await?;
    let (row, agent_caller) = discover_agent_caller_in(&transaction, caller).await?;
    if row.ended_at.is_some() {
        refuse_deleted_account(&transaction, row.account_id)
            .await
            .map_err(NamedAgentError::from)?;
        let classified = ended_sign_in_error(
            &transaction,
            &row,
            &state.agent_timers,
            &state.library.settings().server_words,
            state.clock.as_ref(),
        )
        .await;
        transaction.commit().await?;
        return Err(classified.map_or_else(NamedAgentError::from, NamedAgentError::from));
    }
    transaction.commit().await?;
    Ok(agent_caller)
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
        .await?
        .ok_or(NamedAgentError::NotFound)?;
    transaction.commit().await?;
    let spaces = read_agent_session_start_spaces(&state.library, &caller, page()).await?;
    if spaces.items.is_empty() && !pending.is_empty() {
        return Ok(
            json!({"status":pending.iter().filter_map(|row| row.status.as_deref()).collect::<Vec<_>>().join("\n"),"joins":pending}),
        );
    }
    let waiting_count = lorebay_core::count_agent_waiting_requests(&state.library, &caller).await?;
    if spaces.items.is_empty() {
        return Ok(
            json!({"agent":agent,"sponsor":{"id":sponsor.id,"name":sponsor.name},"binding":binding,"waiting_count":waiting_count,"next_step":state.library.settings().server_words.render(lorebay_core::ServerWordPlace::FirstSpaceNextStep, &lorebay_core::agent_space_words(&state.library, &caller).await?)}),
        );
    }
    let mut work = Vec::new();
    for space in &spaces.items {
        // Each public space read applies its own caller policy and current membership.
        work.push(space_work(state, &caller, &space.id, &agent.id).await?);
    }
    Ok(
        json!({"agent":agent,"sponsor":{"id":sponsor.id,"name":sponsor.name},"binding":binding,"spaces":spaces.items,"pending":pending,"work":work}),
    )
}

async fn space_work(
    state: &AuthState,
    caller: &Caller,
    space_id: &str,
    agent_id: &str,
) -> Result<Value, NamedAgentError> {
    let mut supported = supported_work(state, caller, space_id).await?;
    let pending = list_person_requests(
        &state.library,
        caller,
        space_id,
        page(),
        PersonRequestFilters::new(Some(PersonRequestStatus::Pending), None)
            .map_err(anyhow::Error::from)?,
    )
    .await?;
    supported["requests"] = json!({
        "items":pending.items.into_iter().filter(|request| request.requester_agent_id.as_deref() == Some(agent_id)).collect::<Vec<_>>(),
        "next_cursor":pending.next_cursor,
    });
    Ok(supported)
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
    .await?;
    let next_cursor = own.next_cursor;
    let ids = own
        .items
        .iter()
        .map(|task| task.task_id.expose().as_str())
        .collect::<Vec<_>>();
    let tasks = read_tasks_by_id(&state.library, caller, space, &ids, page().page_size)
        .await?
        .into_iter().map(|read| json!({"space":read.space,"task":read.task,"checkpoints":read.outline.map(|page|json!({"items":page.items,"next_cursor":page.next_cursor})),"files":read.files})).collect::<Vec<_>>();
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
        Err(error) => return Err(error.into()),
    }
    Ok(supported)
}

fn page() -> PageOptions {
    PageOptions {
        page_size: 100,
        cursor: None,
    }
}
