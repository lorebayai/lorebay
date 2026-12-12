use std::collections::BTreeMap;
use std::slice::from_ref;

use chrono::DateTime;
use lorebay_core::{
    Actor, ActorChannel, ActorKind, Event, RecordRef, Refs, Write, person_by_id, tenants_by_id,
};
use serde_json::json;
use uuid::Uuid;

use super::access::AgentCaller;
use super::named_agents::NamedAgentError;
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
    let person = person_by_id(write.transaction(), &caller.tenant_id, &caller.person_id)
        .await
        .map_err(anyhow::Error::from)?
        .ok_or(NamedAgentError::NotFound)?;
    let tenant = tenants_by_id(write.transaction(), from_ref(&caller.tenant_id))
        .await
        .map_err(anyhow::Error::from)?
        .remove(&caller.tenant_id)
        .ok_or(NamedAgentError::NotFound)?;
    let person_id = require_stored_id(&caller.person_id)?;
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
                .channel(ActorChannel::Mcp)
                .person_id(person_id)
                .agent_id(Some(agent.id))
                .sign_in_id(Some(connection.id))
                .build(),
        ))
        .refs(connection_refs(connection.id, Some(agent.id)))
        .metadata(serde_json::Map::from_iter([
            ("tool".into(), json!(connection.tool_name)),
            (
                "verified".into(),
                json!(connection.vendor_strength == "verified"),
            ),
        ]))
        .build();
    let names = BTreeMap::from([
        (agent.id, agent.name.clone()),
        (person_id, person.name),
        (connection.tenant_id, tenant.name),
        (connection.id, connection.tool_name),
    ]);
    write.append_event(&event, &names).await?;
    Ok(())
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

pub(super) async fn connection_ended(
    write: &Write<'_>,
    _caller: &lorebay_core::Caller,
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

async fn connection_moment(
    transaction: &sea_orm::DatabaseTransaction,
    connection: &agent_sign_in::Model,
    agents: &[agent::Model],
    ending: &super::agent_ending::AgentEnding,
) -> Result<(Event, BTreeMap<Uuid, String>), NamedAgentError> {
    let kind = match ending.reason.as_str() {
        "unused_marked" => "agent_sign_in.unused",
        "refresh_reused" | "code_reused" => "agent_sign_in.credential_reused",
        _ => "agent_sign_in.disconnected",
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
        .recipients(if ending.actor == Some(connection.sponsor_person_id) {
            Vec::new()
        } else {
            vec![connection.sponsor_person_id]
        })
        .actor(ending.actor.map(|person| {
            Actor::builder()
                .kind(ActorKind::Person)
                .channel(ActorChannel::WebApi)
                .person_id(person)
                .build()
        }))
        .refs(connection_refs(connection.id, None))
        .metadata(serde_json::Map::from_iter([
            ("reason".into(), json!(ending.reason)),
            ("tool".into(), json!(connection.tool_name)),
            (
                "agents".into(),
                json!(agents.iter().map(|agent| agent.id).collect::<Vec<_>>()),
            ),
        ]))
        .build();
    let names = connection_names(transaction, connection, agents, ending.actor).await?;
    Ok((event, names))
}

async fn connection_names(
    transaction: &sea_orm::DatabaseTransaction,
    connection: &agent_sign_in::Model,
    agents: &[agent::Model],
    actor: Option<Uuid>,
) -> Result<BTreeMap<Uuid, String>, NamedAgentError> {
    let mut names = agents
        .iter()
        .map(|agent| (agent.id, agent.name.clone()))
        .collect::<BTreeMap<_, _>>();
    names.insert(connection.id, connection.tool_name.clone());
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
    Ok(names)
}

pub(super) async fn agent_disconnected(
    write: &Write<'_>,
    caller: &lorebay_core::Caller,
    agent: &agent::Model,
    now: i64,
) -> Result<(), NamedAgentError> {
    let person = require_stored_id(caller.person_id())?;
    let event = Event::builder()
        .id(Uuid::now_v7())
        .kind("agent.disconnected")
        .schema_version(1_i16)
        .operation("DisconnectAgent")
        .occurred_at(
            DateTime::from_timestamp_millis(now)
                .ok_or_else(|| anyhow::anyhow!("invalid ending time"))?,
        )
        .tenant_id(Some(agent.tenant_id))
        .recipients(if person == agent.sponsor_person_id {
            Vec::new()
        } else {
            vec![agent.sponsor_person_id]
        })
        .actor(Some(
            Actor::builder()
                .kind(ActorKind::Person)
                .channel(ActorChannel::WebApi)
                .person_id(person)
                .build(),
        ))
        .refs(
            Refs::builder()
                .record(Some(
                    RecordRef::builder().kind("agent").id(agent.id).build(),
                ))
                .build(),
        )
        .metadata(serde_json::Map::from_iter([(
            "reason".into(),
            json!("disconnected"),
        )]))
        .build();
    let mut names = BTreeMap::from([(agent.id, agent.name.clone())]);
    if let Some(person) = person_by_id(write.transaction(), &caller.tenant_id, caller.person_id())
        .await
        .map_err(anyhow::Error::from)?
    {
        names.insert(require_stored_id(&person.id)?, person.name);
    }
    write.append_event(&event, &names).await?;
    Ok(())
}
