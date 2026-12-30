use std::collections::BTreeMap;
use std::slice::from_ref;

use chrono::DateTime;
use lorebay_core::{
    Actor, ActorChannel, ActorKind, AgentDeparture, Event, FactName, RecordRef, Refs, Write,
    person_by_id, tenants_by_id,
};
use lorebay_http::ApiTime;
use lorebay_storage::{Scope, ScopeKind};
use sea_orm::DatabaseTransaction;
use serde_json::{Map, json};
use uuid::Uuid;

use super::access::AgentCaller;
use super::agents::is_unattended_run;
use super::named_agents::NamedAgentError;
use super::operator::OPERATOR_ACT_METADATA_KEY;
use super::stored::require_stored_id;
use crate::entity::agent;
use crate::entity::agent_sign_in;
use crate::repository::agent_sign_in::AgentSignInRepository;

/// Auth-owned agent and connection moments consumed by audit and notification Hosts.
pub fn event_kinds() -> BTreeMap<String, Vec<i16>> {
    [
        "agent_sign_in.created",
        "agent_sign_in.unused",
        "agent_sign_in.credential_reused",
        "agent_sign_in.disconnected",
        "agent.disconnected",
    ]
    .into_iter()
    .map(|kind| (kind.into(), vec![1]))
    .collect()
}

pub(super) async fn new_connection(
    write: &Write<'_>,
    caller: &AgentCaller,
    agent: &agent::Model,
    now: i64,
) -> Result<(), NamedAgentError> {
    let connection = AgentSignInRepository::builder()
        .connection(write.transaction())
        .build()
        .read_by_id(require_stored_id(&caller.agent_sign_in_id)?)
        .await?
        .ok_or(NamedAgentError::NotFound)?;
    let channel = caller.channel.unwrap_or(ActorChannel::Mcp);
    let (event, names) =
        created_moment(write.transaction(), (&connection, agent), channel, now).await?;
    write.append_event(&event, &names).await?;
    Ok(())
}

/// The notice for a run, sent when its code is exchanged.
pub(super) async fn append_run_notice(
    library: &lorebay_core::LibraryState,
    transaction: &DatabaseTransaction,
    (run, agent): (&agent_sign_in::Model, &agent::Model),
    now: i64,
) -> Result<(), NamedAgentError> {
    let (event, names) = created_moment(transaction, (run, agent), ActorChannel::Mcp, now).await?;
    lorebay_core::keep_moment_facts(transaction, &event, &names).await?;
    library
        .events()
        .append(transaction, &[event])
        .await
        .map_err(anyhow::Error::from)?;
    Ok(())
}

async fn created_moment(
    transaction: &DatabaseTransaction,
    (connection, agent): (&agent_sign_in::Model, &agent::Model),
    channel: ActorChannel,
    now: i64,
) -> Result<(Event, BTreeMap<Uuid, FactName>), NamedAgentError> {
    let person_id = connection.sponsor_person_id;
    let tenant_id = connection.tenant_id.to_string();
    let person = person_by_id(transaction, &tenant_id, &person_id.to_string())
        .await
        .map_err(anyhow::Error::from)?
        .ok_or(NamedAgentError::NotFound)?;
    let tenant = tenants_by_id(transaction, from_ref(&tenant_id))
        .await
        .map_err(anyhow::Error::from)?
        .remove(&tenant_id)
        .ok_or(NamedAgentError::NotFound)?;
    let event = Event::builder()
        .id(Uuid::now_v7())
        .kind("agent_sign_in.created")
        .schema_version(1_i16)
        .operation("CreateAgentSignIn")
        .occurred_at(
            DateTime::from_timestamp_millis(now)
                .ok_or_else(|| anyhow::anyhow!("invalid connection event time"))?,
        )
        .tenant_id(Some(connection.tenant_id))
        .recipients(vec![person_id])
        .actor(Some(
            Actor::builder()
                .kind(ActorKind::Agent)
                .channel(channel)
                .person_id(person_id)
                .agent_id(Some(agent.id))
                .sign_in_id(Some(connection.id))
                .build(),
        ))
        .refs(connection_refs(connection.id, Some(agent.id)))
        .metadata(serde_json::Map::from_iter([(
            "verified".into(),
            json!(connection.vendor_strength == "verified"),
        )]))
        .build();
    let names = BTreeMap::from([
        (agent.id, agent.name.clone()),
        (person_id, person.name),
        (connection.tenant_id, tenant.name),
        (connection.id, connection_name(connection)),
    ]);
    Ok((event, notice_names(Some(connection.tenant_id), names)))
}

pub(super) async fn connection_ended(
    write: &Write<'_>,
    connection: &agent_sign_in::Model,
    agents: &[agent::Model],
    ending: &super::agent_ending::AgentEnding,
) -> Result<(), NamedAgentError> {
    let (event, names) = connection_moment(write.transaction(), connection, agents, ending).await?;
    write.append_event(&event, &names).await?;
    Ok(())
}

pub(super) async fn append_connection_notice(
    library: &lorebay_core::LibraryState,
    transaction: &sea_orm::DatabaseTransaction,
    connection: &agent_sign_in::Model,
    ending: &super::agent_ending::AgentEnding,
) -> Result<(), NamedAgentError> {
    let agents =
        super::named_agents::carried_agents(transaction, connection.tenant_id, connection.id)
            .await?;
    let (event, names) = connection_moment(transaction, connection, &agents, ending).await?;
    lorebay_core::keep_moment_facts(transaction, &event, &names).await?;
    library
        .events()
        .append(transaction, &[event])
        .await
        .map_err(anyhow::Error::from)?;
    Ok(())
}

pub(super) async fn append_unused_notice(
    library: &lorebay_core::LibraryState,
    transaction: &sea_orm::DatabaseTransaction,
    connection: &agent_sign_in::Model,
    now: i64,
    disconnects_at: i64,
) -> Result<(), NamedAgentError> {
    let agents =
        super::named_agents::carried_agents(transaction, connection.tenant_id, connection.id)
            .await?;
    let ending = super::agent_ending::AgentEnding::new(now, "unused_marked", None);
    let (mut event, names) = connection_moment(transaction, connection, &agents, &ending).await?;
    let tool = connection
        .tool_code
        .as_deref()
        .filter(|code| lorebay_core::JOIN_PROMPT_TOOLS.contains(code));
    event.metadata.insert("tool".into(), json!(tool));
    let deadline = DateTime::from_timestamp_millis(disconnects_at)
        .ok_or_else(|| anyhow::anyhow!("invalid disconnect deadline"))?;
    event.metadata.insert(
        "disconnects_at".into(),
        serde_json::to_value(ApiTime(deadline)).map_err(anyhow::Error::from)?,
    );
    lorebay_core::keep_moment_facts(transaction, &event, &names).await?;
    library
        .events()
        .append(transaction, &[event])
        .await
        .map_err(anyhow::Error::from)?;
    Ok(())
}

pub(super) async fn agent_disconnected(
    write: &Write<'_>,
    caller: &lorebay_core::Caller,
    agent: &agent::Model,
    now: i64,
    effects: &AgentDeparture,
) -> Result<(), NamedAgentError> {
    let actor = require_stored_id(caller.person_id())?;
    let ending = super::agent_ending::AgentEnding::new(now, "disconnected", Some(actor))
        .with_channel(caller.channel);
    let mut event = disconnected_moment(agent, &ending)?;
    event.recipients = vec![agent.sponsor_person_id];
    if actor == agent.sponsor_person_id {
        for (key, tasks) in [
            ("canceled_tasks", &effects.canceled_task_keys),
            ("returned_tasks", &effects.returned_task_keys),
            ("released_goals", &effects.released_goal_keys),
        ] {
            if !tasks.is_empty() {
                event.metadata.insert(
                    key.into(),
                    json!(tasks.iter().map(|task| &task.key).collect::<Vec<_>>()),
                );
            }
        }
        if effects.requests > 0 {
            event
                .metadata
                .insert("withdrawn_requests".into(), json!(effects.requests));
        }
    }
    let mut names = ending_names(write.transaction(), from_ref(agent), &ending).await?;
    let tenant_id = agent.tenant_id.to_string();
    let tenant = tenants_by_id(write.transaction(), from_ref(&tenant_id))
        .await
        .map_err(anyhow::Error::from)?
        .remove(&tenant_id)
        .ok_or(NamedAgentError::NotFound)?;
    names.insert(
        agent.tenant_id,
        FactName {
            name: tenant.name,
            scopes: Vec::new(),
        },
    );
    write.append_event(&event, &names).await?;
    Ok(())
}

pub(super) async fn append_agent_notices(
    library: &lorebay_core::LibraryState,
    transaction: &sea_orm::DatabaseTransaction,
    agents: &[agent::Model],
    ending: &super::agent_ending::AgentEnding,
) -> Result<(), NamedAgentError> {
    if agents.is_empty() {
        return Ok(());
    }
    let names = ending_names(transaction, agents, ending).await?;
    let mut events = Vec::new();
    for agent in agents {
        let event = disconnected_moment(agent, ending)?;
        // Core owns facts storage; its public API retains one occurrence at a time.
        let own_names = [Some(agent.id), Some(agent.sponsor_person_id), ending.actor]
            .into_iter()
            .flatten()
            .filter_map(|id| names.get(&id).map(|name| (id, name.clone())))
            .collect::<BTreeMap<_, _>>();
        lorebay_core::keep_moment_facts(transaction, &event, &own_names).await?;
        events.push(event);
    }
    library
        .events()
        .append(transaction, &events)
        .await
        .map_err(anyhow::Error::from)?;
    Ok(())
}

fn disconnected_moment(
    agent: &agent::Model,
    ending: &super::agent_ending::AgentEnding,
) -> Result<Event, NamedAgentError> {
    Ok(Event::builder()
        .id(Uuid::now_v7())
        .kind("agent.disconnected")
        .schema_version(1_i16)
        .operation("DisconnectAgent")
        .occurred_at(
            DateTime::from_timestamp_millis(ending.at)
                .ok_or_else(|| anyhow::anyhow!("invalid ending time"))?,
        )
        .tenant_id(Some(agent.tenant_id))
        .recipients(
            (ending.actor != Some(agent.sponsor_person_id))
                .then_some(agent.sponsor_person_id)
                .into_iter()
                .collect::<Vec<_>>(),
        )
        .actor(ending.actor.map(|person| {
            Actor::builder()
                .kind(ActorKind::Person)
                .channel(ending.channel)
                .person_id(person)
                .build()
        }))
        .refs(
            Refs::builder()
                .record(Some(
                    RecordRef::builder().kind("agent").id(agent.id).build(),
                ))
                .build(),
        )
        .metadata({
            let mut metadata = Map::from_iter([("reason".into(), json!(ending.reason))]);
            if let Some(act_id) = ending.operator_act {
                metadata.insert(OPERATOR_ACT_METADATA_KEY.into(), json!(act_id));
            }
            metadata
        })
        .build())
}

async fn ending_names(
    transaction: &sea_orm::DatabaseTransaction,
    agents: &[agent::Model],
    ending: &super::agent_ending::AgentEnding,
) -> Result<BTreeMap<Uuid, FactName>, NamedAgentError> {
    let Some(first) = agents.first() else {
        return Ok(BTreeMap::new());
    };
    let mut ids = agents
        .iter()
        .map(|agent| agent.sponsor_person_id.to_string())
        .chain(ending.actor.map(|id| id.to_string()))
        .collect::<Vec<_>>();
    ids.sort_unstable();
    ids.dedup();
    let mut names = lorebay_core::people_names(transaction, &first.tenant_id.to_string(), &ids)
        .await?
        .into_iter()
        .map(|(id, name)| Ok((require_stored_id(&id)?, name)))
        .collect::<Result<BTreeMap<_, _>, NamedAgentError>>()?;
    names.extend(agents.iter().map(|agent| (agent.id, agent.name.clone())));
    Ok(notice_names(None, names))
}

fn connection_refs(connection: Uuid, agent: Option<Uuid>) -> Refs {
    Refs::builder()
        .record(Some(
            RecordRef::builder()
                .kind("agent_sign_in")
                .id(connection)
                .build(),
        ))
        .outermost(agent.map(|id| RecordRef::builder().kind("agent").id(id).build()))
        .build()
}

async fn connection_moment(
    transaction: &sea_orm::DatabaseTransaction,
    connection: &agent_sign_in::Model,
    agents: &[agent::Model],
    ending: &super::agent_ending::AgentEnding,
) -> Result<(Event, BTreeMap<Uuid, FactName>), NamedAgentError> {
    let kind = match ending.reason.as_str() {
        "unused_marked" => "agent_sign_in.unused",
        "refresh_reused" | "code_replayed" => "agent_sign_in.credential_reused",
        _ => "agent_sign_in.disconnected",
    };
    let recipients = if matches!(
        kind,
        "agent_sign_in.unused" | "agent_sign_in.credential_reused"
    ) {
        vec![connection.sponsor_person_id]
    } else {
        Vec::new()
    };
    let event = Event::builder()
        .id(Uuid::now_v7())
        .kind(kind)
        .schema_version(1_i16)
        .operation(if kind == "agent_sign_in.unused" {
            "MarkUnusedAgentSignIn"
        } else {
            "DisconnectSignIn"
        })
        .occurred_at(
            DateTime::from_timestamp_millis(ending.at)
                .ok_or_else(|| anyhow::anyhow!("invalid connection event time"))?,
        )
        .tenant_id(Some(connection.tenant_id))
        .recipients(recipients)
        .actor(ending.actor.map(|person| {
            Actor::builder()
                .kind(ActorKind::Person)
                .channel(ending.channel)
                .person_id(person)
                .build()
        }))
        .refs(connection_refs(connection.id, None))
        .metadata({
            let mut metadata = Map::from_iter([
                ("reason".into(), json!(ending.reason)),
                (
                    "agents".into(),
                    json!(agents.iter().map(|agent| agent.id).collect::<Vec<_>>()),
                ),
            ]);
            if let Some(act_id) = ending.operator_act {
                metadata.insert(OPERATOR_ACT_METADATA_KEY.into(), json!(act_id));
            }
            metadata
        })
        .build();
    let names = connection_names(transaction, connection, agents, ending.actor).await?;
    Ok((event, names))
}

async fn connection_names(
    transaction: &sea_orm::DatabaseTransaction,
    connection: &agent_sign_in::Model,
    agents: &[agent::Model],
    actor: Option<Uuid>,
) -> Result<BTreeMap<Uuid, FactName>, NamedAgentError> {
    let mut names = agents
        .iter()
        .map(|agent| (agent.id, agent.name.clone()))
        .collect::<BTreeMap<_, _>>();
    names.insert(connection.id, connection_name(connection));
    for id in [Some(connection.sponsor_person_id), actor]
        .into_iter()
        .flatten()
    {
        if let Some(person) = person_by_id(
            transaction,
            &connection.tenant_id.to_string(),
            &id.to_string(),
        )
        .await
        .map_err(anyhow::Error::from)?
        {
            names.insert(id, person.name);
        }
    }
    if let Some(tenant) = tenants_by_id(transaction, &[connection.tenant_id.to_string()])
        .await
        .map_err(anyhow::Error::from)?
        .remove(&connection.tenant_id.to_string())
    {
        names.insert(connection.tenant_id, tenant.name);
    }
    Ok(notice_names(Some(connection.tenant_id), names))
}

// A run copies its tool's name, which alone would read as that tool's own sign-in.
fn connection_name(connection: &agent_sign_in::Model) -> String {
    if is_unattended_run(connection) {
        format!("{} (unattended run)", connection.tool_name)
    } else {
        connection.tool_name.clone()
    }
}

fn notice_names(
    tenant_id: Option<Uuid>,
    names: BTreeMap<Uuid, String>,
) -> BTreeMap<Uuid, FactName> {
    names
        .into_iter()
        .map(|(id, name)| {
            let scopes = if Some(id) == tenant_id {
                Vec::new()
            } else {
                vec![Scope {
                    kind: ScopeKind::Record,
                    id,
                }]
            };
            (id, FactName { name, scopes })
        })
        .collect()
}
