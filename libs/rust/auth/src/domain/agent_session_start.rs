use std::slice::from_ref;

use lorebay_core::{
    ActorChannel, AgentAdmission, AgentIdentity, ArrivalsList, CallTarget, Caller, CallerError,
    ConsumedDeparture, DeliveryAgentSource, DeliveryMode, DeliveryRequest, Page, PageOptions,
    Person, SessionDelivery, SessionNamespace, SessionStart, Space, TOLD_ARRIVALS_LIMIT, and_list,
    claim_words_removed_notices, deliver_session, person_by_id, read_agent_session_start_spaces,
    read_agent_session_start_tasks, read_agent_waiting, resolve_space,
    session_language_instruction, session_namespace,
};
use lorebay_messages::{Locale, message};
use lorebay_types::{Reference, is_id_shaped};
use sea_orm::TransactionTrait;
use serde_json::{Value, json};
use uuid::Uuid;

use super::access::{AgentCaller, ended_sign_in_error};
use super::account_deletion::{refuse_deleted_account, refuse_inactive_account};
use super::agents::is_unattended_run;
use super::caller::VerifiedCaller;
use super::named_agents::{
    JoinOrgInput, JoinSpaceInput, NamedAgentError, NamedJoin, bind_agent_session_for_space,
    carried_agents, departure_error, disconnected_refusal, identity, join_and_start, join_notice,
    join_space, selected_agent,
};
use super::personal_context::is_personal_tool;
use super::stored::require_stored_id;
use crate::AuthState;
use crate::entity::agent_sign_in;
use crate::messages;
use crate::repository::agent::AgentRepository;
use crate::repository::agent_sign_in::AgentSignInRepository;
use crate::repository::agent_sign_in_agent::AgentSignInAgentRepository;

pub async fn join_org_as_caller(
    state: &AuthState,
    caller: &Caller,
    input: JoinOrgInput,
    keyed: Option<lorebay_http::KeyedWrite>,
) -> Result<NamedJoin, NamedAgentError> {
    let (_, connection) = connection_caller(state, caller).await?;
    super::named_agents::join_org(state, &connection, input, keyed).await
}

pub async fn join_space_as_caller(
    state: &AuthState,
    caller: &Caller,
    input: JoinSpaceInput,
    keyed: Option<lorebay_http::KeyedWrite>,
) -> Result<NamedJoin, NamedAgentError> {
    let (_, connection) = connection_caller(state, caller).await?;
    join_space(state, &connection, input, keyed).await
}

/// `join_space_as_caller` with others' work in the join's session start, for the MCP tool.
pub async fn join_space_as_caller_with_news(
    state: &AuthState,
    caller: &Caller,
    input: JoinSpaceInput,
    keyed: Option<lorebay_http::KeyedWrite>,
) -> Result<NamedJoin, NamedAgentError> {
    let (_, connection) = connection_caller(state, caller).await?;
    join_and_start(state, &connection, input, (keyed, true)).await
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
    let start = read_space_session_start(state, &caller, space_id, session).await?;
    Ok(serde_json::to_value(start).map_err(anyhow::Error::from)?)
}

/// Assembles a response after the Host has recorded the final named-agent call.
pub async fn read_space_session_start(
    state: &AuthState,
    caller: &Caller,
    space_id: &str,
    session: Option<&str>,
) -> Result<SessionStart, NamedAgentError> {
    space_start(state, caller, space_id, (session, false)).await
}

/// `read_space_session_start` with others' work, for an MCP tool.
pub async fn read_space_session_start_with_news(
    state: &AuthState,
    caller: &Caller,
    space_id: &str,
    session: Option<&str>,
) -> Result<SessionStart, NamedAgentError> {
    space_start(state, caller, space_id, (session, true)).await
}

async fn space_start(
    state: &AuthState,
    caller: &Caller,
    space_id: &str,
    (session, news): (Option<&str>, bool),
) -> Result<SessionStart, NamedAgentError> {
    super::named_agents::validate_session_key(session)?;
    let (_, mut connection) = connection_caller(state, caller).await?;
    let agent = caller.agent.clone().ok_or(CallerError::AgentNotNamed)?;
    connection.agent = Some(agent.clone());
    let mut selected_caller = VerifiedCaller::Agent(connection).library_caller();
    selected_caller.agent_session_key = session.map(str::to_owned);
    let delivery = deliver_session(
        &state.library,
        &selected_caller,
        CallTarget::Space(space_id),
        DeliveryRequest::builder()
            .mode(DeliveryMode::Direct)
            .selection(DeliveryAgentSource::Explicit(agent.id))
            .session(session.map(str::to_owned))
            .news(news)
            .build(),
    )
    .await?;
    match delivery {
        Some(SessionDelivery::Start(start)) => Ok(*start),
        Some(SessionDelivery::Context(_)) | None => Err(NamedAgentError::NotFound),
    }
}

pub async fn get_session_start(
    state: &AuthState,
    caller: &Caller,
    agent: Option<&str>,
    session: Option<&str>,
    space: Option<&str>,
) -> Result<Value, NamedAgentError> {
    start_session(state, caller, (agent, session, space), false).await
}

/// `get_session_start` with others' work, for an MCP tool or a Web API call that asks for it.
pub async fn get_session_start_with_news(
    state: &AuthState,
    caller: &Caller,
    agent: Option<&str>,
    session: Option<&str>,
    space: Option<&str>,
) -> Result<Value, NamedAgentError> {
    start_session(state, caller, (agent, session, space), true).await
}

async fn start_session(
    state: &AuthState,
    caller: &Caller,
    (agent, session, space): (Option<&str>, Option<&str>, Option<&str>),
    news: bool,
) -> Result<Value, NamedAgentError> {
    let (row, mut connection) = connection_caller(state, caller).await?;
    let (selected, selection) = if let Some(agent_arg) = agent {
        let selected =
            bind_agent_session_for_space(state, &connection, agent_arg, session, space).await?;
        let source = DeliveryAgentSource::Bound(selected.id.clone());
        (Some(selected), source)
    } else if let Some(selected) = caller.agent.clone() {
        let source = DeliveryAgentSource::Explicit(selected.id.clone());
        (Some(selected), source)
    } else {
        let selected = selected_agent(
            state.database.connection(),
            &connection.tenant_id,
            &connection.agent_sign_in_id,
            None,
            session,
        )
        .await?;
        (selected, DeliveryAgentSource::Implicit)
    };
    if let Some(selected) = selected {
        connection.agent = Some(selected.clone());
        let mut selected_caller = VerifiedCaller::Agent(connection.clone()).library_caller();
        selected_caller.agent_session_key = session.map(str::to_owned);
        if agent.is_none() {
            lorebay_core::record_agent_call(&state.library, &selected_caller).await?;
        }
        let notice = lorebay_core::read_departure_notice(&state.library, &selected_caller).await?;
        let mut answer = named_start(
            state,
            &connection,
            (selected, selection),
            (session, space, news),
            (&row, notice.as_ref()),
        )
        .await
        .map_err(|error| departure_error(error, notice.as_ref()))?;
        let removed = claim_words_removed_notices(&state.library, &selected_caller).await?;
        if let Some(composed) = compose_notices(notice.map(|n| n.sentence), removed) {
            answer["notice"] = json!(composed);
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
        return Ok(zero_start_response(&connection));
    }
    let agents = carried.into_iter().map(|row| identity(&row)).collect();
    selection_start_response(state, caller, agents).await
}

fn compose_notices(first: Option<String>, second: Option<String>) -> Option<String> {
    match (
        first.filter(|s| !s.is_empty()),
        second.filter(|s| !s.is_empty()),
    ) {
        (Some(a), Some(b)) if a == b || a.contains(&b) => Some(a),
        (Some(a), Some(b)) => Some(format!("{a} {b}")),
        (a, b) => a.or(b),
    }
}

/// Verifies a saved or chosen agent and space against the live sign-in without mutating state.
pub async fn check_session_start(
    state: &AuthState,
    caller: &Caller,
    agent: Option<&str>,
    space: Option<&str>,
) -> Result<Value, NamedAgentError> {
    let (row, mut connection) = connection_caller(state, caller).await?;
    let selected = match resolve_check_agent(state, &connection, agent).await? {
        CheckAgent::Selected(selected) => selected,
        CheckAgent::Selection(agents) => {
            return selection_start_response(state, caller, agents).await;
        }
        CheckAgent::Zero => return Ok(zero_start_response(&connection)),
    };
    connection.agent = Some(selected.clone());
    let selected_caller = VerifiedCaller::Agent(connection.clone()).library_caller();
    let (sponsor, namespace, _, locale) =
        read_sponsor_and_target(state, &selected_caller, None).await?;
    let admissions =
        lorebay_core::read_agent_admissions(&state.library, &selected_caller, &selected.id).await?;
    let spaces =
        read_agent_session_start_spaces(&state.library, &selected_caller, page(state)).await?;
    let checked_space = match space {
        Some(raw_space) => {
            match resolve_check_space(state, &selected_caller, &admissions, &spaces, raw_space)
                .await?
            {
                CheckedSpace::Pending(response) => return Ok(response),
                CheckedSpace::Active(found) => Some(*found),
            }
        }
        None => match row.space_id {
            Some(bound) => {
                let bound = bound.to_string();
                find_session_space(state, &selected_caller, &spaces, &bound).await?
            }
            None => None,
        },
    };
    let pending: Vec<_> = admissions
        .into_iter()
        .filter(|row| row.state == "pending")
        .collect();
    let mut answer = json!({
        "agent": selected,
        "namespace": namespace,
        "language": locale.as_str(),
        "sponsor": {"id": sponsor.id, "name": sponsor.name},
        "binding": {
            "connection": connection.agent_sign_in_id,
            "session": connection.agent_sign_in_id,
            "agent": selected.id,
        },
        "spaces": spaces.items,
        "pending": pending,
    });
    if let Some(found) = checked_space {
        answer["space"] = json!({"id": found.id, "slug": found.slug, "name": found.name});
    }
    Ok(answer)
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
    refuse_deleted_account(&transaction, row.account_id)
        .await
        .map_err(NamedAgentError::from)?;
    if !matches!(row.end_reason.as_deref(), Some("removed" | "left")) {
        refuse_inactive_account(&transaction, row.account_id)
            .await
            .map_err(NamedAgentError::from)?;
    }
    if row.ended_at.is_some() {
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

pub async fn list_agent_arrivals(
    state: &AuthState,
    caller: &Caller,
    agent: &str,
    session: Option<&str>,
    seen: Option<&str>,
) -> Result<ArrivalsList, NamedAgentError> {
    list_agent_arrivals_with_told(state, caller, (agent, session), (seen, false), None).await
}

/// `list_agent_arrivals` with others' work, for a Web API call that asks for it.
pub async fn list_agent_arrivals_with_news(
    state: &AuthState,
    caller: &Caller,
    agent: &str,
    session: Option<&str>,
    seen: Option<&str>,
) -> Result<ArrivalsList, NamedAgentError> {
    list_agent_arrivals_with_told(state, caller, (agent, session), (seen, true), None).await
}

pub(crate) async fn list_agent_arrivals_with_told(
    state: &AuthState,
    caller: &Caller,
    (agent, session): (&str, Option<&str>),
    (seen, news): (Option<&str>, bool),
    told: Option<&str>,
) -> Result<ArrivalsList, NamedAgentError> {
    let selected_caller = arrivals_caller(state, caller, (agent, session)).await?;
    let told = told.map(lorebay_core::parse_told_arrivals).transpose()?;
    lorebay_core::record_agent_call(&state.library, &selected_caller).await?;
    let library = &state.library;
    let mut arrivals = if news {
        lorebay_core::list_arrivals_with_news(library, &selected_caller, seen).await?
    } else {
        lorebay_core::list_arrivals(library, &selected_caller, seen).await?
    };
    if let Some(told) = told {
        lorebay_core::mark_arrivals_told(library, &selected_caller, &told).await;
    }
    arrivals.notice = lorebay_core::read_departure_notice(library, &selected_caller)
        .await?
        .map(|notice| notice.sentence);
    Ok(arrivals)
}

/// The caller as the named agent's Session, whose arrivals it reads.
async fn arrivals_caller(
    state: &AuthState,
    caller: &Caller,
    (agent, session): (&str, Option<&str>),
) -> Result<Caller, NamedAgentError> {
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
    Ok(selected_caller)
}

async fn named_start(
    state: &AuthState,
    connection: &AgentCaller,
    (agent, selection): (AgentIdentity, DeliveryAgentSource),
    (session, space, news): (Option<&str>, Option<&str>, bool),
    (row, departure): (&agent_sign_in::Model, Option<&ConsumedDeparture>),
) -> Result<Value, NamedAgentError> {
    let generic = !is_personal_tool(row);
    let mut caller = VerifiedCaller::Agent(connection.clone()).library_caller();
    caller.agent_session_key = session.map(str::to_owned);
    let admissions =
        lorebay_core::read_agent_admissions(&state.library, &caller, &agent.id).await?;
    let has_active_memberships = admissions.iter().any(|row| row.state == "active");
    let lost_space = lost_space(&admissions, departure.is_some());
    let bound = match space {
        None if is_unattended_run(row) => Some(run_space(row, &admissions)?),
        _ => None,
    };
    let space = space.or(bound.as_deref());
    let pending: Vec<_> = admissions
        .into_iter()
        .filter(|row| row.state == "pending")
        .collect();
    let (sponsor, namespace, target_space, locale) =
        read_sponsor_and_target(state, &caller, space).await?;
    if let Some(target) = target_space {
        if let Some(admission) = pending.iter().find(|row| row.space_id == target.id) {
            return Ok(pending_start_response(from_ref(admission)));
        }
        return deliver_direct_start(
            state,
            &caller,
            CallTarget::Space(&target.id),
            (selection, session, news),
        )
        .await?
        .ok_or(NamedAgentError::NotFound);
    }
    let spaces = read_agent_session_start_spaces(&state.library, &caller, page(state)).await?;
    let without_active_memberships = spaces.items.is_empty() && !has_active_memberships;
    if without_active_memberships && !pending.is_empty() {
        return Ok(pending_start_response(&pending));
    }
    let binding = json!({"connection":connection.agent_sign_in_id,"session":session.unwrap_or(&connection.agent_sign_in_id),"agent":agent.id});
    if without_active_memberships {
        let parts = (&agent, &sponsor, &namespace, &binding, locale);
        return no_space_start_response(state, &caller, parts, (generic, lost_space)).await;
    }
    if spaces.items.len() == 1
        && spaces.next_cursor.is_none()
        && let Some(start) =
            deliver_direct_start(state, &caller, CallTarget::None, (selection, session, news))
                .await?
    {
        return Ok(start);
    }
    let spaces = read_agent_session_start_spaces(&state.library, &caller, page(state)).await?;
    active_start_without_part5(
        state,
        &caller,
        (&agent, &sponsor, &namespace, &binding, locale),
        (&spaces, &pending, generic),
    )
    .await
}

/// The space a run's session starts in when none is named: its own, never another.
fn run_space(
    row: &agent_sign_in::Model,
    admissions: &[AgentAdmission],
) -> Result<String, NamedAgentError> {
    let bound = row.space_id.map(|id| id.to_string());
    // The agent must still be in it, which also keeps a gone space's ID from resolving as a slug.
    bound
        .filter(|bound| {
            let mut active = admissions.iter().filter(|held| held.state == "active");
            active.any(|held| &held.space_id == bound)
        })
        .ok_or(NamedAgentError::NotFound)
}

async fn no_space_start_response(
    state: &AuthState,
    caller: &Caller,
    (agent, sponsor, namespace, binding, locale): (
        &AgentIdentity,
        &Person,
        &SessionNamespace,
        &Value,
        Locale,
    ),
    (generic, lost_space): (bool, bool),
) -> Result<Value, NamedAgentError> {
    let waiting = read_agent_waiting(&state.library, caller, generic).await?;
    let floor = waiting.arrival_floor_seq;
    lorebay_core::record_session_start_floor(&state.library, caller, floor, &[]).await?;
    let next_step = no_space_next_step(state, caller, lost_space).await?;
    Ok(json!({
        "agent": agent,
        "namespace": namespace,
        "language": locale.as_str(),
        "sponsor": {"id": sponsor.id, "name": sponsor.name},
        "binding": binding,
        "waiting_count": waiting.elsewhere,
        "next_step": next_step,
        "text": session_language_instruction(&sponsor.name, locale),
    }))
}

fn lost_space(admissions: &[AgentAdmission], has_departure: bool) -> bool {
    has_departure || admissions.iter().any(|row| row.state == "removed")
}

async fn no_space_next_step(
    state: &AuthState,
    caller: &Caller,
    lost_space: bool,
) -> Result<String, NamedAgentError> {
    if lost_space {
        return Ok(message!(messages, "session-start-lost-space").english());
    }
    let words = lorebay_core::agent_space_words(&state.library, caller).await?;
    Ok(state
        .library
        .settings()
        .server_words
        .render(lorebay_core::ServerWordPlace::FirstSpaceNextStep, &words))
}

async fn deliver_direct_start(
    state: &AuthState,
    caller: &Caller,
    target: CallTarget<'_>,
    (selection, session, news): (DeliveryAgentSource, Option<&str>, bool),
) -> Result<Option<Value>, NamedAgentError> {
    let delivery = deliver_session(
        &state.library,
        caller,
        target,
        DeliveryRequest::builder()
            .mode(DeliveryMode::Direct)
            .selection(selection)
            .session(session.map(str::to_owned))
            .news(news)
            .build(),
    )
    .await?;
    match delivery {
        Some(SessionDelivery::Start(start)) => {
            let named = start.sent_back_arrivals.clone();
            let mut answer = serde_json::to_value(*start).map_err(anyhow::Error::from)?;
            hand_out_sent_back(&mut answer, caller, &named);
            Ok(Some(answer))
        }
        Some(SessionDelivery::Context(_)) | None => Ok(None),
    }
}

/// Gives a start outside MCP the arrivals it named, for its reader to send back as `told`.
fn hand_out_sent_back(answer: &mut Value, caller: &Caller, named: &[Uuid]) {
    if caller.channel != Some(ActorChannel::Mcp) && !named.is_empty() {
        let handed = &named[..named.len().min(TOLD_ARRIVALS_LIMIT)];
        answer["sent_back_arrivals"] = json!(handed);
    }
}

async fn active_start_without_part5(
    state: &AuthState,
    caller: &Caller,
    (agent, sponsor, namespace, binding, locale): (
        &AgentIdentity,
        &Person,
        &SessionNamespace,
        &Value,
        Locale,
    ),
    (spaces, pending, generic): (&Page<Space>, &[AgentAdmission], bool),
) -> Result<Value, NamedAgentError> {
    let waiting = read_agent_waiting(&state.library, caller, generic).await?;
    let part2 = read_agent_session_start_tasks(&state.library, caller).await?;
    let floor = waiting.arrival_floor_seq;
    lorebay_core::record_session_start_floor(
        &state.library,
        caller,
        floor,
        &part2.sent_back_arrivals,
    )
    .await?;
    let mut response = json!({
        "agent": agent,
        "namespace": namespace,
        "language": locale.as_str(),
        "sponsor": {"id": sponsor.id, "name": sponsor.name},
        "binding": binding,
        "spaces": spaces.items,
        "pending": pending,
        "tasks": part2.tasks,
        "more": part2.more,
        "waiting": waiting,
    });
    let language = session_language_instruction(&sponsor.name, locale);
    let prompt =
        (spaces.items.len() > 1).then(|| choose_session_space(agent, sponsor, &spaces.items));
    response["text"] = json!(
        [
            part2.text.as_str(),
            prompt.as_deref().unwrap_or_default(),
            &language
        ]
        .into_iter()
        .filter(|text| !text.is_empty())
        .collect::<Vec<_>>()
        .join("\n\n")
    );
    hand_out_sent_back(&mut response, caller, &part2.sent_back_arrivals);
    Ok(response)
}

fn choose_session_space(agent: &AgentIdentity, sponsor: &Person, spaces: &[Space]) -> String {
    let names: Vec<_> = spaces.iter().map(|space| space.name.clone()).collect();
    format!(
        "{} works in {}; ask {} which one this session is for.",
        agent.name,
        and_list(&names),
        sponsor.name
    )
}

async fn read_sponsor_and_target(
    state: &AuthState,
    caller: &Caller,
    space: Option<&str>,
) -> Result<
    (
        Person,
        SessionNamespace,
        Option<lorebay_core::SpaceReference>,
        Locale,
    ),
    NamedAgentError,
> {
    let locale = state.library.person_locale(caller).await?;
    let transaction = state.database.connection().begin().await?;
    let sponsor = person_by_id(&transaction, &caller.tenant_id, caller.person_id())
        .await?
        .ok_or(NamedAgentError::NotFound)?;
    let namespace = session_namespace(&transaction, caller, locale).await?;
    let target_space = match space {
        Some(target) => {
            let target = resolve_space(&transaction, caller, target).await?;
            if let Some(refusal) = lorebay_core::archived_agent_refusal(
                &transaction,
                caller,
                CallTarget::Space(&target.id),
            )
            .await?
            {
                return Err(refusal.into());
            }
            Some(target)
        }
        None => None,
    };
    transaction.commit().await?;
    Ok((sponsor, namespace, target_space, locale))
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

/// The largest page, as these reads need every space.
fn page(state: &AuthState) -> PageOptions {
    PageOptions {
        page_size: state.library.settings().core.pages.largest.into(),
        cursor: None,
    }
}

enum CheckAgent {
    Selected(AgentIdentity),
    Selection(Vec<AgentIdentity>),
    Zero,
}

enum CheckedSpace {
    Active(Box<Space>),
    Pending(Value),
}

async fn resolve_check_agent(
    state: &AuthState,
    connection: &AgentCaller,
    agent: Option<&str>,
) -> Result<CheckAgent, NamedAgentError> {
    let transaction = lorebay_database::begin_read(state.database.connection()).await?;
    let tenant = require_stored_id(&connection.tenant_id)?;
    let conn_id = require_stored_id(&connection.agent_sign_in_id)?;
    let links = AgentSignInAgentRepository::builder()
        .connection(&transaction)
        .build()
        .history_in_connection(tenant, conn_id)
        .await?;
    let carried = AgentRepository::builder()
        .connection(&transaction)
        .build()
        .by_ids(
            tenant,
            &links.iter().map(|link| link.agent_id).collect::<Vec<_>>(),
        )
        .await?;
    if let Some(raw) = agent.map(str::trim) {
        let matched = match Reference::parse(raw) {
            Reference::Id(id) => carried.iter().find(|row| row.id == id),
            Reference::Name(name) if is_id_shaped(name) => None,
            Reference::Name(name) => carried.iter().find(|row| row.name == name),
        }
        .ok_or(NamedAgentError::NotFound)?;
        let ended = matched.disconnected_at.is_some()
            || links
                .iter()
                .any(|link| link.agent_id == matched.id && link.ended_at.is_some());
        if ended {
            return Err(
                disconnected_refusal(&transaction, tenant, conn_id, matched.id)
                    .await?
                    .into(),
            );
        }
        let selected = identity(matched);
        transaction.commit().await?;
        return Ok(CheckAgent::Selected(selected));
    }
    let active: Vec<_> = links
        .iter()
        .filter(|link| link.ended_at.is_none())
        .filter_map(|link| {
            carried
                .iter()
                .find(|row| row.id == link.agent_id && row.disconnected_at.is_none())
        })
        .map(identity)
        .collect();
    transaction.commit().await?;
    match active.as_slice() {
        [] => Ok(CheckAgent::Zero),
        [sole] => Ok(CheckAgent::Selected(sole.clone())),
        _ => Ok(CheckAgent::Selection(active)),
    }
}

async fn resolve_check_space(
    state: &AuthState,
    caller: &Caller,
    admissions: &[AgentAdmission],
    first_page: &Page<Space>,
    raw_space: &str,
) -> Result<CheckedSpace, NamedAgentError> {
    let transaction = lorebay_database::begin_read(state.database.connection()).await?;
    let target = resolve_space(&transaction, caller, raw_space).await?;
    if let Some(refusal) =
        lorebay_core::archived_agent_refusal(&transaction, caller, CallTarget::Space(&target.id))
            .await?
    {
        return Err(refusal.into());
    }
    transaction.commit().await?;
    if let Some(admission) = admissions
        .iter()
        .find(|row| row.space_id == target.id && row.state == "pending")
    {
        return Ok(CheckedSpace::Pending(pending_start_response(from_ref(
            admission,
        ))));
    }
    if !admissions
        .iter()
        .any(|row| row.space_id == target.id && row.state == "active")
    {
        return Err(NamedAgentError::NotFound);
    }
    let found = find_session_space(state, caller, first_page, &target.id).await?;
    found
        .map(|space| CheckedSpace::Active(Box::new(space)))
        .ok_or(NamedAgentError::NotFound)
}

/// The space with this ID among the agent's, reading past the first page when needed.
async fn find_session_space(
    state: &AuthState,
    caller: &Caller,
    first_page: &Page<Space>,
    id: &str,
) -> Result<Option<Space>, NamedAgentError> {
    if let Some(found) = first_page.items.iter().find(|space| space.id == id) {
        return Ok(Some(found.clone()));
    }
    let mut cursor = first_page.next_cursor.clone();
    while let Some(next) = cursor {
        let next_page = read_agent_session_start_spaces(
            &state.library,
            caller,
            PageOptions {
                cursor: Some(next),
                ..page(state)
            },
        )
        .await?;
        if let Some(found) = next_page.items.iter().find(|space| space.id == id) {
            return Ok(Some(found.clone()));
        }
        cursor = next_page.next_cursor;
    }
    Ok(None)
}

async fn read_sponsor(state: &AuthState, caller: &Caller) -> Result<Person, NamedAgentError> {
    let transaction = lorebay_database::begin_read(state.database.connection()).await?;
    let sponsor = person_by_id(&transaction, &caller.tenant_id, caller.person_id())
        .await?
        .ok_or(NamedAgentError::NotFound)?;
    transaction.commit().await?;
    Ok(sponsor)
}

fn zero_start_response(connection: &AgentCaller) -> Value {
    json!({
        "connection": connection.agent_sign_in_id,
        "next_step": message!(messages, "session-start-join-first-space").english(),
    })
}

async fn selection_start_response(
    state: &AuthState,
    caller: &Caller,
    agents: Vec<AgentIdentity>,
) -> Result<Value, NamedAgentError> {
    let sponsor = read_sponsor(state, caller).await?;
    let names: Vec<_> = agents.iter().map(|agent| agent.name.clone()).collect();
    Ok(json!({
        "instruction": format!(
            "This tool is connected as {}; ask {} which one this chat is.",
            and_list(&names),
            sponsor.name
        ),
        "agents": agents,
    }))
}

pub(super) async fn attach_org_start(
    state: &AuthState,
    caller: &AgentCaller,
    org_role: Option<lorebay_core::OrgRole>,
    session: Option<&str>,
    answer: &mut NamedJoin,
) -> Result<(), NamedAgentError> {
    let agent = answer.agent.clone().ok_or(NamedAgentError::NotFound)?;
    let mut connection = caller.clone();
    connection.org_role = org_role;
    connection.agent = Some(agent.clone());
    let mut caller = VerifiedCaller::Agent(connection).library_caller();
    caller.agent_session_key = session.map(str::to_owned);
    lorebay_core::record_agent_call(&state.library, &caller).await?;
    let (sponsor, namespace, _, locale) = read_sponsor_and_target(state, &caller, None).await?;
    let waiting = read_agent_waiting(&state.library, &caller, true).await?;
    attach_org_space_state(state, &caller, answer).await?;
    answer.waiting_count = Some(waiting.elsewhere);
    answer.namespace = Some(namespace);
    answer.language = Some(locale.as_str().to_owned());
    answer.text = Some(session_language_instruction(&sponsor.name, locale).into());
    answer.sponsor = Some(lorebay_core::SessionSponsor {
        id: sponsor.id,
        name: sponsor.name,
    });
    let connection = caller
        .agent_sign_in_id
        .clone()
        .ok_or(NamedAgentError::NotFound)?;
    answer.binding = Some(lorebay_core::SessionBinding {
        session: session.unwrap_or(&connection).to_owned(),
        connection,
        agent: agent.id,
    });
    Ok(())
}

async fn attach_org_space_state(
    state: &AuthState,
    caller: &Caller,
    answer: &mut NamedJoin,
) -> Result<(), NamedAgentError> {
    let spaces = read_agent_session_start_spaces(&state.library, caller, page(state)).await?;
    let agent = caller.agent.as_ref().ok_or(NamedAgentError::NotFound)?;
    let admissions = lorebay_core::read_agent_admissions(&state.library, caller, &agent.id).await?;
    if spaces.items.is_empty() {
        let departure = lorebay_core::read_departure_notice(&state.library, caller).await?;
        let lost_space = lost_space(&admissions, departure.is_some());
        answer.next_step = Some(no_space_next_step(state, caller, lost_space).await?);
        answer.notice = join_notice(answer, departure);
    } else {
        answer.pending = Some(
            admissions
                .into_iter()
                .filter(|row| row.state == "pending")
                .collect(),
        );
        answer.spaces = Some(spaces.items);
    }
    Ok(())
}
