use std::slice::from_ref;

use lorebay_core::{
    AgentAdmission, AgentIdentity, AgentWaiting, ArrivalsList, Caller, CallerError, Page,
    PageOptions, Person, Space, SpacePart5, and_list, person_by_id,
    read_agent_session_start_spaces, read_agent_session_start_tasks, read_agent_waiting,
    read_space, read_space_knowledge_part5, resolve_space,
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
    let (_, connection) = connection_caller(state, caller).await?;
    join_space(state, &connection, input, keyed).await
}

pub async fn get_space_session_start(
    state: &AuthState,
    caller: &Caller,
    space_id: &str,
    session: Option<&str>,
) -> Result<Value, NamedAgentError> {
    super::named_agents::validate_session_key(session)?;
    let mut caller = caller.clone();
    caller.agent_session_key = session.map(str::to_owned);
    lorebay_core::record_agent_call(&state.library, &caller).await?;
    read_space_session_start(state, &caller, space_id, session).await
}

/// Assembles a response after the Host has recorded the final named-agent call.
pub async fn read_space_session_start(
    state: &AuthState,
    caller: &Caller,
    space_id: &str,
    session: Option<&str>,
) -> Result<Value, NamedAgentError> {
    super::named_agents::validate_session_key(session)?;
    let (row, mut connection) = connection_caller(state, caller).await?;
    let agent = caller.agent.clone().ok_or(CallerError::AgentNotNamed)?;
    connection.agent = Some(agent.clone());
    let mut caller = VerifiedCaller::Agent(connection.clone()).library_caller();
    caller.agent_session_key = session.map(str::to_owned);
    let binding = json!({"connection":connection.agent_sign_in_id,"session":session.unwrap_or(&connection.agent_sign_in_id),"agent":agent.id});
    let transaction = state.database.connection().begin().await?;
    let sponsor = person_by_id(&transaction, &caller.tenant_id, caller.person_id())
        .await?
        .ok_or(NamedAgentError::NotFound)?;
    transaction.commit().await?;
    let space = read_space(&state.library, &caller, space_id).await?;
    let part2 = read_agent_session_start_tasks(&state.library, &caller).await?;
    let waiting = read_agent_waiting(&state.library, &caller, row.posts).await?;
    lorebay_core::record_session_start_floor(&state.library, &caller, waiting.arrival_floor_seq)
        .await?;
    let part5 = read_space_knowledge_part5(&state.library, &caller, &space.id).await?;
    record_session_space_receipt(state, &caller, session, &part5).await;
    let text = compose_session_text(&part2.text, Some(&part5.text));
    Ok(json!({
        "agent": agent,
        "sponsor": {"id": sponsor.id, "name": sponsor.name},
        "binding": binding,
        "spaces": [space],
        "pending": [],
        "tasks": part2.tasks,
        "more": part2.more,
        "waiting": waiting,
        "space": part5.space,
        "rules": part5.rules,
        "map": part5.map,
        "text": text,
    }))
}

pub async fn get_session_start(
    state: &AuthState,
    caller: &Caller,
    agent: Option<&str>,
    session: Option<&str>,
    space: Option<&str>,
) -> Result<Value, NamedAgentError> {
    let (row, mut connection) = connection_caller(state, caller).await?;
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
        let mut selected_caller = VerifiedCaller::Agent(connection.clone()).library_caller();
        selected_caller.agent_session_key = session.map(str::to_owned);
        if agent.is_none() {
            lorebay_core::record_agent_call(&state.library, &selected_caller).await?;
        }
        let notice =
            lorebay_core::consume_departure_notice(&state.library, &selected_caller).await?;
        let mut answer = named_start(state, &connection, selected, (session, space), row.posts)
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
) -> Result<(agent_sign_in::Model, AgentCaller), NamedAgentError> {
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
    Ok((row, agent_caller))
}

pub(super) async fn record_session_space_receipt(
    state: &AuthState,
    caller: &Caller,
    session: Option<&str>,
    part5: &SpacePart5,
) {
    let Some(admitted_at) = part5.admitted_at else {
        return;
    };
    match state
        .library
        .has_session_space_received(caller, session, &part5.space.id, admitted_at)
        .await
    {
        Ok(true) => return,
        Ok(false) => {}
        Err(error) => {
            tracing::warn!(%error, space_id = %part5.space.id, "Could not check session space receipt");
            return;
        }
    }
    if let Err(error) = state
        .library
        .mark_session_space_received(caller, session, &part5.space.id, admitted_at)
        .await
    {
        tracing::warn!(%error, space_id = %part5.space.id, "Could not record session space receipt");
    }
}

pub async fn list_agent_arrivals(
    state: &AuthState,
    caller: &Caller,
    agent: &str,
    session: Option<&str>,
    seen: Option<&str>,
) -> Result<ArrivalsList, NamedAgentError> {
    super::named_agents::validate_session_key(session)?;
    let (_, mut connection) = connection_caller(state, caller).await?;
    let selected = selected_agent(
        state.database.connection(),
        &connection.tenant_id,
        &connection.agent_sign_in_id,
        Some(agent),
        session,
    )
    .await?
    .ok_or(NamedAgentError::NotFound)?;
    connection.agent = Some(selected);
    let mut selected_caller = VerifiedCaller::Agent(connection).library_caller();
    selected_caller.agent_session_key = session.map(str::to_owned);
    lorebay_core::record_agent_call(&state.library, &selected_caller).await?;
    Ok(lorebay_core::list_arrivals(&state.library, &selected_caller, seen).await?)
}

async fn named_start(
    state: &AuthState,
    connection: &AgentCaller,
    agent: AgentIdentity,
    (session, space): (Option<&str>, Option<&str>),
    generic: bool,
) -> Result<Value, NamedAgentError> {
    let mut caller = VerifiedCaller::Agent(connection.clone()).library_caller();
    caller.agent_session_key = session.map(str::to_owned);
    let binding = json!({"connection":connection.agent_sign_in_id,"session":session.unwrap_or(&connection.agent_sign_in_id),"agent":agent.id});
    let admissions =
        lorebay_core::read_agent_admissions(&state.library, &caller, &agent.id).await?;
    let has_active_memberships = admissions.iter().any(|row| row.state == "active");
    let pending: Vec<_> = admissions
        .into_iter()
        .filter(|row| row.state == "pending")
        .collect();
    let (sponsor, target_space) = read_sponsor_and_target(state, &caller, space).await?;
    let selected_part5 = match target_space {
        Some(target) => match resolve_target_part5(state, &caller, &pending, &target.id).await? {
            TargetSpaceStart::Pending(pending_response) => {
                return Ok(pending_response);
            }
            TargetSpaceStart::Part5(part5) => Some(part5),
        },
        None => None,
    };
    let spaces = read_agent_session_start_spaces(&state.library, &caller, page()).await?;
    let without_active_memberships = spaces.items.is_empty() && !has_active_memberships;
    if selected_part5.is_none() && without_active_memberships && !pending.is_empty() {
        return Ok(pending_start_response(&pending));
    }
    let waiting = read_agent_waiting(&state.library, &caller, generic).await?;
    lorebay_core::record_session_start_floor(&state.library, &caller, waiting.arrival_floor_seq)
        .await?;
    if selected_part5.is_none() && without_active_memberships {
        return Ok(
            json!({"agent":agent,"sponsor":{"id":sponsor.id,"name":sponsor.name},"binding":binding,"waiting_count":waiting.elsewhere,"next_step":state.library.settings().server_words.render(lorebay_core::ServerWordPlace::FirstSpaceNextStep, &lorebay_core::agent_space_words(&state.library, &caller).await?)}),
        );
    }
    active_start_response(
        state,
        &caller,
        (&agent, &sponsor, &binding),
        (&spaces, &pending, &waiting, selected_part5),
    )
    .await
}

async fn active_start_response(
    state: &AuthState,
    caller: &Caller,
    (agent, sponsor, binding): (&AgentIdentity, &Person, &Value),
    (spaces, pending, waiting, selected_part5): (
        &Page<Space>,
        &[AgentAdmission],
        &AgentWaiting,
        Option<SpacePart5>,
    ),
) -> Result<Value, NamedAgentError> {
    let part2 = read_agent_session_start_tasks(&state.library, caller).await?;
    let mut response = json!({
        "agent": agent,
        "sponsor": {"id": sponsor.id, "name": sponsor.name},
        "binding": binding,
        "spaces": spaces.items,
        "pending": pending,
        "tasks": part2.tasks,
        "more": part2.more,
        "waiting": waiting,
    });
    let part5 = match selected_part5 {
        Some(part5) => Some(part5),
        None if spaces.items.len() == 1 && spaces.next_cursor.is_none() => {
            Some(read_space_knowledge_part5(&state.library, caller, &spaces.items[0].id).await?)
        }
        None => None,
    };
    if let Some(part5) = part5.as_ref() {
        record_session_space_receipt(state, caller, caller.agent_session_key.as_deref(), part5)
            .await;
    }
    attach_part5_or_prompt(
        &mut response,
        part5,
        &part2.text,
        &spaces.items,
        (&agent.name, &sponsor.name),
    );
    Ok(response)
}

enum TargetSpaceStart {
    Part5(SpacePart5),
    Pending(Value),
}

async fn read_sponsor_and_target(
    state: &AuthState,
    caller: &Caller,
    space: Option<&str>,
) -> Result<(lorebay_core::Person, Option<lorebay_core::SpaceReference>), NamedAgentError> {
    let transaction = state.database.connection().begin().await?;
    let sponsor = person_by_id(&transaction, &caller.tenant_id, caller.person_id())
        .await?
        .ok_or(NamedAgentError::NotFound)?;
    let target_space = match space {
        Some(target) => Some(resolve_space(&transaction, caller, target).await?),
        None => None,
    };
    transaction.commit().await?;
    Ok((sponsor, target_space))
}

async fn resolve_target_part5(
    state: &AuthState,
    caller: &Caller,
    pending: &[lorebay_core::AgentAdmission],
    space_id: &str,
) -> Result<TargetSpaceStart, NamedAgentError> {
    if let Some(admission) = pending.iter().find(|row| row.space_id == space_id) {
        return Ok(TargetSpaceStart::Pending(pending_start_response(from_ref(
            admission,
        ))));
    }
    Ok(TargetSpaceStart::Part5(
        read_space_knowledge_part5(&state.library, caller, space_id).await?,
    ))
}

fn pending_start_response(pending: &[lorebay_core::AgentAdmission]) -> Value {
    json!({
        "status": pending
            .iter()
            .filter_map(|row| row.status.as_deref())
            .collect::<Vec<_>>()
            .join("\n"),
        "joins": pending,
    })
}

fn attach_part5_or_prompt(
    response: &mut Value,
    part5: Option<SpacePart5>,
    part2_text: &str,
    spaces: &[lorebay_core::Space],
    (agent_name, sponsor_name): (&str, &str),
) {
    if let Some(part5) = part5 {
        let text = compose_session_text(part2_text, Some(&part5.text));
        response["space"] = json!(part5.space);
        response["rules"] = json!(part5.rules);
        response["map"] = json!(part5.map);
        response["text"] = json!(text);
        return;
    }
    if spaces.len() > 1 {
        let names = spaces
            .iter()
            .map(|space| space.name.clone())
            .collect::<Vec<_>>();
        let prompt = format!(
            "{agent_name} works in {}; ask {sponsor_name} which one this session is for.",
            and_list(&names)
        );
        response["text"] = json!(compose_session_text(part2_text, Some(&prompt)));
    } else if !part2_text.is_empty() {
        response["text"] = json!(part2_text);
    }
}

fn compose_session_text(part2: &str, tail: Option<&str>) -> String {
    match (part2.is_empty(), tail.filter(|text| !text.is_empty())) {
        (true, None) => String::new(),
        (false, None) => part2.to_owned(),
        (true, Some(tail)) => tail.to_owned(),
        (false, Some(tail)) => format!("{part2}\n\n{tail}"),
    }
}

fn page() -> PageOptions {
    PageOptions {
        page_size: 100,
        cursor: None,
    }
}
