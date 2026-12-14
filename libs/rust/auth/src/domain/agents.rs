use std::cmp::Reverse;
use std::slice::from_ref;
use std::time::{Duration, SystemTime};

use lorebay_core::{Page, PageOptions};
use lorebay_http::ApiTime;
use lorebay_types::{
    CursorBinding, KeysetPosition, SortKey, decode_keyset_cursor, encode_keyset_cursor, unix_millis,
};
use sea_orm::{DatabaseTransaction, DbErr, TransactionTrait};
use serde::Serialize;
use thiserror::Error;
use typed_builder::TypedBuilder;
use utoipa::ToSchema;
use uuid::Uuid;

use super::caller::{PersonCallerError, VerifiedCaller};
use super::encode_random_id;
use super::stored::{require_stored_id, stored_id, wire_time};
use crate::AuthState;
use crate::entity::{agent, agent_sign_in, agent_sign_in_agent, oauth_client};
use crate::repository::agent::AgentRepository;
use crate::repository::agent_sign_in::AgentSignInRepository;
use crate::repository::agent_sign_in_agent::AgentSignInAgentRepository;

#[derive(Debug, Error)]
pub(crate) enum AgentError {
    #[error(transparent)]
    Caller(#[from] PersonCallerError),
    #[error(transparent)]
    Database(#[from] DbErr),
    #[error("Invalid cursor")]
    InvalidCursor,
    #[error("Not found")]
    NotFound,
}

#[derive(Clone, Debug, Serialize, ToSchema, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct Agent {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub notice: Option<String>,
    pub id: String,
    pub name: String,
    pub state: String,
    pub disconnected: Option<Ending>,
    pub sponsor: String,
    pub vendor: AgentVendor,
    pub refusal: Option<String>,
    pub sign_ins: Vec<AgentSignIn>,
}

#[derive(Clone, Debug, Serialize, ToSchema, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct AgentVendor {
    pub code: Option<String>,
    pub name: String,
}

#[derive(Clone, Debug, Serialize, ToSchema, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct CarriedAgent {
    pub id: String,
    pub name: String,
    pub ended_at: Option<ApiTime>,
}

#[derive(Clone, Debug, Serialize, ToSchema, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct AgentSignIn {
    pub id: String,
    pub sponsor: String,
    pub client_id: String,
    pub tool: Tool,
    pub vendor: Vendor,
    pub posts: bool,
    pub posts_set_by: Option<String>,
    pub agents: Vec<CarriedAgent>,
    pub created_at: ApiTime,
    pub first_used_at: Option<ApiTime>,
    pub last_used_at: Option<ApiTime>,
    pub state: String,
    pub ending: Option<Ending>,
}

#[derive(Clone, Debug, Serialize, ToSchema, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct Tool {
    pub name: String,
    pub software_id: Option<String>,
    pub version: Option<String>,
}

#[derive(Clone, Debug, Serialize, ToSchema, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct Vendor {
    pub code: Option<String>,
    pub name: String,
    pub strength: String,
}

#[derive(Clone, Debug, Serialize, ToSchema, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct Ending {
    pub at: ApiTime,
    pub reason: String,
    pub actor: Option<String>,
}

#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
struct AgentFacts {
    agents: Vec<agent::Model>,
    connections: Vec<(agent_sign_in::Model, Option<oauth_client::Model>)>,
    links: Vec<agent_sign_in_agent::Model>,
}

const MAX_AGENT_PAGE_LIMIT: u64 = 100;

async fn facts_for_connections(
    transaction: &DatabaseTransaction,
    tenant: Uuid,
    connections: Vec<(agent_sign_in::Model, Option<oauth_client::Model>)>,
) -> Result<AgentFacts, DbErr> {
    let connection_ids = connections
        .iter()
        .map(|(row, _)| row.id)
        .collect::<Vec<_>>();
    let links = AgentSignInAgentRepository::builder()
        .connection(transaction)
        .build()
        .for_connections(tenant, &connection_ids)
        .await?;
    let mut agent_ids = links.iter().map(|link| link.agent_id).collect::<Vec<_>>();
    agent_ids.sort_unstable();
    agent_ids.dedup();
    let agents = AgentRepository::builder()
        .connection(transaction)
        .build()
        .by_ids_by_name(tenant, &agent_ids)
        .await?;
    Ok(AgentFacts {
        agents,
        connections,
        links,
    })
}

async fn facts_for_agents(
    transaction: &DatabaseTransaction,
    tenant: Uuid,
    agents: &[agent::Model],
    cutoff: i64,
) -> Result<AgentFacts, DbErr> {
    let agent_ids = agents.iter().map(|agent| agent.id).collect::<Vec<_>>();
    let links = AgentSignInAgentRepository::builder()
        .connection(transaction)
        .build()
        .for_agents(tenant, &agent_ids)
        .await?;
    let mut connection_ids = links
        .iter()
        .map(|link| link.agent_sign_in_id)
        .collect::<Vec<_>>();
    connection_ids.sort_unstable();
    connection_ids.dedup();
    let mut connections = AgentSignInRepository::builder()
        .connection(transaction)
        .build()
        .by_ids_with_client(tenant, &connection_ids)
        .await?;
    connections.retain(|(row, _)| row.ended_at.is_none_or(|at| wire_time(at) >= cutoff));
    facts_for_connections(transaction, tenant, connections).await
}

fn retention_cutoff(state: &AuthState) -> Result<i64, DbErr> {
    state
        .agent_timers
        .retention_cutoff(state.clock.as_ref())
        .map_err(|error| DbErr::Custom(error.to_string()))
}

fn projection_time(state: &AuthState) -> Result<(i64, i64), DbErr> {
    Ok((
        unix_millis(state.clock.now()).map_err(|error| DbErr::Custom(error.to_string()))?,
        i64::try_from(state.agent_timers.unused.as_millis())
            .map_err(|error| DbErr::Custom(error.to_string()))?,
    ))
}

/// Reads live tool identities without updating activity or storing a tool preference.
pub async fn live_agent_tools(
    database: &lorebay_database::Database,
    tenant: &str,
    person: &str,
    now: SystemTime,
    unused: Duration,
) -> anyhow::Result<Vec<String>> {
    let now_ms = unix_millis(now)?;
    let unused_ms = i64::try_from(unused.as_millis())?;
    let mut rows = AgentSignInRepository::builder()
        .connection(database.connection())
        .build()
        .live_for_person(
            require_stored_id(tenant)?,
            require_stored_id(person)?,
            now_ms,
        )
        .await?;
    rows.retain(|row| {
        let last_used = wire_time(row.last_used_at.unwrap_or(row.created_at));
        now_ms.saturating_sub(last_used) < unused_ms
    });
    rows.sort_by_key(|row| Reverse((row.last_used_at.unwrap_or(row.created_at), row.id)));
    let mut tools = Vec::new();
    for row in rows {
        let code = row
            .tool_code
            .as_deref()
            .filter(|code| lorebay_core::JOIN_PROMPT_TOOLS.contains(code))
            .map(str::to_owned)
            .unwrap_or_else(|| match row.tool_name.to_ascii_lowercase().as_str() {
                "claude code" => "claude-code".into(),
                "claude" => "claude-app".into(),
                "chatgpt" => "chatgpt".into(),
                "codex" => "codex".into(),
                "cursor" => "cursor".into(),
                "copilot cli" => "copilot-cli".into(),
                "gemini cli" => "gemini-cli".into(),
                _ => "other".into(),
            });
        if !tools.contains(&code) {
            tools.push(code);
        }
    }
    Ok(tools)
}

pub(crate) async fn list(
    state: &AuthState,
    caller: &VerifiedCaller,
    options: PageOptions,
) -> Result<Page<Agent>, AgentError> {
    let person = caller.person()?;
    let transaction = state.database.connection().begin().await?;
    let tenant = require_stored_id(&person.tenant_id)?;
    let sponsor = require_stored_id(&person.person_id)?;
    let binding = CursorBinding::builder()
        .list(format!("agents:{}", person.tenant_id))
        .caller(person.account_id.clone())
        .version(3_u16)
        .build();
    let after = decode_agent_cursor(&binding, options.cursor.as_deref())?;
    let time = projection_time(state)?;
    let cutoff = time.0.saturating_sub(30 * 24 * 60 * 60 * 1000);
    let limit = options.page_size.min(MAX_AGENT_PAGE_LIMIT);
    let mut agents = AgentRepository::builder()
        .connection(&transaction)
        .build()
        .in_sponsor(tenant, sponsor)
        .await?
        .into_iter()
        .filter(|agent| {
            agent
                .disconnected_at
                .is_none_or(|at| wire_time(at) >= cutoff)
        })
        .filter(|agent| {
            after.as_ref().is_none_or(|after| {
                (agent.disconnected_at.is_some(), &agent.name_key, agent.id)
                    > (after.0, &after.1, after.2)
            })
        })
        .collect::<Vec<_>>();
    agents.sort_by(|a, b| agent_sort_key(a).cmp(&agent_sort_key(b)));
    let more = agents.len() as u64 > limit;
    agents.truncate(limit as usize);
    let next_cursor = agents
        .last()
        .filter(|_| more)
        .map(|agent| encode_agent_cursor(&binding, agent))
        .transpose()?;
    let sign_in_cutoff = retention_cutoff(state)?;
    let facts = facts_for_agents(&transaction, tenant, &agents, sign_in_cutoff).await?;
    let items = agents
        .into_iter()
        .map(|agent| project_agent(agent, &facts, time))
        .collect::<Result<Vec<_>, DbErr>>()?;
    transaction.commit().await?;
    Ok(Page { items, next_cursor })
}

fn agent_sort_key(agent: &agent::Model) -> (bool, &str, Uuid) {
    (agent.disconnected_at.is_some(), &agent.name_key, agent.id)
}

fn decode_agent_cursor(
    binding: &CursorBinding,
    cursor: Option<&str>,
) -> Result<Option<(bool, String, Uuid)>, AgentError> {
    let Some(cursor) = cursor else {
        return Ok(None);
    };
    let position = decode_keyset_cursor(binding, cursor).map_err(|_| AgentError::InvalidCursor)?;
    let SortKey::Text(payload) = position.sort_key else {
        return Err(AgentError::InvalidCursor);
    };
    let (disconnected, name_key) =
        serde_json::from_str::<(bool, String)>(&payload).map_err(|_| AgentError::InvalidCursor)?;
    Ok(Some((disconnected, name_key, position.id)))
}

fn encode_agent_cursor(binding: &CursorBinding, agent: &agent::Model) -> Result<String, DbErr> {
    let payload = serde_json::to_string(&(agent.disconnected_at.is_some(), &agent.name_key))
        .map_err(|error| DbErr::Custom(error.to_string()))?;
    Ok(encode_keyset_cursor(
        binding,
        &KeysetPosition::builder()
            .sort_key(SortKey::Text(payload))
            .id(agent.id)
            .build(),
    ))
}

pub(crate) async fn read_agent(
    state: &AuthState,
    caller: &VerifiedCaller,
    id: &str,
    can_manage: bool,
) -> Result<Agent, AgentError> {
    let person = caller.library_caller();
    if let Some(agent) = person.agent.as_ref()
        && agent.id != id
    {
        return Err(AgentError::NotFound);
    }
    let transaction = state.database.connection().begin().await?;
    let row = AgentRepository::builder()
        .connection(&transaction)
        .build()
        .by_ids(
            require_stored_id(&person.tenant_id)?,
            &[stored_id(id).ok_or(AgentError::NotFound)?],
        )
        .await?
        .into_iter()
        .find(|row| can_manage || row.sponsor_person_id.to_string() == person.person_id)
        .ok_or(AgentError::NotFound)?;
    let sign_in_cutoff = retention_cutoff(state)?;
    let mut facts =
        facts_for_agents(&transaction, row.tenant_id, from_ref(&row), sign_in_cutoff).await?;
    if let VerifiedCaller::Agent(agent_caller) = caller {
        filter_facts_for_own_connection(&mut facts, row.id, &agent_caller.agent_sign_in_id);
    }
    let result = project_agent(row, &facts, projection_time(state)?)?;
    transaction.commit().await?;
    Ok(result)
}

fn filter_facts_for_own_connection(facts: &mut AgentFacts, agent_id: Uuid, sign_in_id: &str) {
    facts
        .connections
        .retain(|(row, _)| row.id.to_string() == sign_in_id);
    facts.links.retain(|link| {
        link.agent_id == agent_id && link.agent_sign_in_id.to_string() == sign_in_id
    });
    facts.agents.retain(|agent| agent.id == agent_id);
}

pub(crate) async fn list_sign_ins(
    state: &AuthState,
    caller: &VerifiedCaller,
    options: PageOptions,
) -> Result<Page<AgentSignIn>, AgentError> {
    let person = caller.person()?;
    let transaction = state.database.connection().begin().await?;
    let tenant = require_stored_id(&person.tenant_id)?;
    let binding = CursorBinding::builder()
        .list(format!("agent-sign-ins:{}", person.tenant_id))
        .caller(person.account_id.clone())
        .version(1_u16)
        .build();
    let after = options
        .cursor
        .as_deref()
        .map(|cursor| {
            let position =
                decode_keyset_cursor(&binding, cursor).map_err(|_| AgentError::InvalidCursor)?;
            if position.sort_key != SortKey::Integer(0) {
                return Err(AgentError::InvalidCursor);
            }
            Ok(position.id.to_string())
        })
        .transpose()?;
    let limit = options.page_size.min(MAX_AGENT_PAGE_LIMIT);
    let cutoff = retention_cutoff(state)?;
    let mut rows = AgentSignInRepository::builder()
        .connection(&transaction)
        .build()
        .list(
            (&person.account_id, &person.tenant_id),
            after.as_deref(),
            cutoff,
            limit.saturating_add(1),
        )
        .await?;
    let more = rows.len() as u64 > limit;
    rows.truncate(limit as usize);
    let next_cursor = rows.last().filter(|_| more).map(|(row, _)| {
        encode_keyset_cursor(
            &binding,
            &KeysetPosition::builder()
                .sort_key(SortKey::Integer(0))
                .id(row.id)
                .build(),
        )
    });
    let facts = facts_for_connections(&transaction, tenant, rows).await?;
    let time = projection_time(state)?;
    let items = facts
        .connections
        .iter()
        .map(|(row, client)| {
            project_connection(row, client.as_ref(), carried_names(&facts, row.id), time)
        })
        .collect::<Result<Vec<_>, DbErr>>()?;
    transaction.commit().await?;
    Ok(Page { items, next_cursor })
}

pub(crate) async fn read_sign_in(
    state: &AuthState,
    caller: &VerifiedCaller,
    id: &str,
    can_manage: bool,
) -> Result<AgentSignIn, AgentError> {
    let person = caller.person()?;
    let tenant = require_stored_id(&person.tenant_id)?;
    let transaction = state.database.connection().begin().await?;
    let cutoff = retention_cutoff(state)?;
    let (row, client) = AgentSignInRepository::builder()
        .connection(&transaction)
        .build()
        .by_ids_with_client(tenant, &[stored_id(id).ok_or(AgentError::NotFound)?])
        .await?
        .into_iter()
        .find(|(row, _)| can_manage || row.account_id.to_string() == person.account_id)
        .filter(|(row, _)| row.ended_at.is_none_or(|at| wire_time(at) >= cutoff))
        .ok_or(AgentError::NotFound)?;
    let facts = facts_for_connections(&transaction, tenant, vec![(row, client)]).await?;
    let (row, client) = &facts.connections[0];
    let result = project_connection(
        row,
        client.as_ref(),
        carried_names(&facts, row.id),
        projection_time(state)?,
    )?;
    transaction.commit().await?;
    Ok(result)
}

fn carried_names(facts: &AgentFacts, connection: Uuid) -> Vec<CarriedAgent> {
    facts
        .agents
        .iter()
        .filter_map(|agent| {
            facts
                .links
                .iter()
                .find(|link| link.agent_id == agent.id && link.agent_sign_in_id == connection)
                .map(|link| CarriedAgent {
                    id: agent.id.to_string(),
                    name: agent.name.clone(),
                    ended_at: link
                        .ended_at
                        .map(|at| ApiTime(at.with_timezone(&chrono::Utc))),
                })
        })
        .collect()
}

fn project_agent(
    agent: agent::Model,
    facts: &AgentFacts,
    time: (i64, i64),
) -> Result<Agent, DbErr> {
    let sign_ins = facts
        .connections
        .iter()
        .filter(|(row, _)| {
            facts
                .links
                .iter()
                .any(|link| link.agent_id == agent.id && link.agent_sign_in_id == row.id)
        })
        .map(|(row, client)| {
            project_connection(row, client.as_ref(), carried_names(facts, row.id), time)
        })
        .collect::<Result<Vec<_>, DbErr>>()?;
    let usable = facts.connections.iter().any(|(row, _)| {
        row.ended_at.is_none()
            && wire_time(row.refresh_expires_at) > time.0
            && facts.links.iter().any(|link| {
                link.agent_id == agent.id
                    && link.agent_sign_in_id == row.id
                    && link.ended_at.is_none()
            })
    });
    let state = if agent.disconnected_at.is_some() {
        "disconnected"
    } else if agent.refusal_code.is_some() {
        "refused"
    } else if usable {
        "connected"
    } else {
        "needs-sign-in"
    };
    Ok(Agent {
        notice: None,
        id: agent.id.to_string(),
        name: agent.name,
        state: state.into(),
        disconnected: agent
            .disconnected_at
            .zip(agent.disconnect_cause)
            .map(|(at, reason)| Ending {
                at: ApiTime(at.with_timezone(&chrono::Utc)),
                reason,
                actor: agent.disconnected_by.map(|id| id.to_string()),
            }),
        sponsor: agent.sponsor_person_id.to_string(),
        vendor: AgentVendor {
            code: agent.vendor_code,
            name: agent.vendor_name,
        },
        refusal: agent.refusal_detail,
        sign_ins,
    })
}

fn project_connection(
    row: &agent_sign_in::Model,
    client: Option<&oauth_client::Model>,
    agents: Vec<CarriedAgent>,
    (now, unused): (i64, i64),
) -> Result<AgentSignIn, DbErr> {
    let client = client.ok_or_else(|| DbErr::Type("Missing retained OAuth client".into()))?;
    let ending = row
        .ended_at
        .zip(row.end_reason.as_ref())
        .map(|(at, reason)| Ending {
            at: ApiTime(at.with_timezone(&chrono::Utc)),
            reason: reason.clone(),
            actor: row.end_actor_id.map(|id| id.to_string()),
        });
    let last_used = wire_time(row.last_used_at.unwrap_or(row.created_at));
    let state = if row.ended_at.is_some() || wire_time(row.refresh_expires_at) <= now {
        "disconnected"
    } else if now.saturating_sub(last_used) >= unused {
        "unused"
    } else {
        "live"
    };
    Ok(AgentSignIn {
        id: row.id.to_string(),
        sponsor: row.sponsor_person_id.to_string(),
        client_id: encode_random_id(client.client_id),
        tool: Tool {
            name: row.tool_name.clone(),
            software_id: row.tool_code.clone(),
            version: row.software_version.clone(),
        },
        vendor: Vendor {
            code: row.vendor_code.clone(),
            name: row.vendor_name.clone(),
            strength: row.vendor_strength.clone(),
        },
        posts: row.posts,
        posts_set_by: row.posts_source.clone(),
        agents,
        created_at: ApiTime(row.created_at.with_timezone(&chrono::Utc)),
        first_used_at: row
            .first_used_at
            .map(|at| ApiTime(at.with_timezone(&chrono::Utc))),
        last_used_at: row
            .last_used_at
            .map(|at| ApiTime(at.with_timezone(&chrono::Utc))),
        state: state.into(),
        ending,
    })
}
