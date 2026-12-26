use std::time::{Duration, SystemTime};

use lorebay_core::{Caller, PluginSuggestion, has_plugin};
use lorebay_types::unix_millis;
use sea_orm::{DatabaseTransaction, DbErr};
use uuid::Uuid;

use super::access::AgentCaller;
use super::agent_session_start::discover_agent_caller;
use super::agents::{is_live_connection, live_sign_ins, retention_cutoff, sign_in_tool};
use super::named_agents::{NamedAgentError, NamedJoin};
use super::stored::{require_stored_id, wire_time};
use crate::AuthState;
use crate::entity::agent_sign_in;
use crate::repository::agent_sign_in::AgentSignInRepository;
use crate::repository::agent_sign_in_agent::AgentSignInAgentRepository;

/// Whether the join prompt offers the plugin's request: the person's latest live sign-in of that
/// tool in the tenant still awaits the plugin.
pub async fn plugin_suggested(
    database: &lorebay_database::Database,
    (tenant, person, tool): (&str, &str, &str),
    now: SystemTime,
    unused: Duration,
) -> anyhow::Result<bool> {
    if !has_plugin(tool) {
        return Ok(false);
    }
    let tenant = require_stored_id(tenant)?;
    let rows = live_sign_ins(database, (tenant, require_stored_id(person)?), now, unused).await?;
    let latest = rows.iter().find(|row| sign_in_tool(row) == Some(tool));
    let Some(latest) = latest.filter(|row| awaits_plugin(row)) else {
        return Ok(false);
    };
    let every = AgentSignInRepository::builder()
        .connection(database.connection())
        .build()
        .for_account(latest.account_id)
        .await?;
    Ok(!holds_second_organization(
        &every,
        tenant,
        tool,
        unix_millis(now)?,
    ))
}

/// Read before a create that names its agent: the tool whose plugin its answer suggests, should it
/// give this sign-in its first agent.
pub async fn plugin_suggestion_due(
    state: &AuthState,
    caller: &Caller,
) -> Result<Option<&'static str>, NamedAgentError> {
    let (_, connection) = discover_agent_caller(state, caller).await?;
    suggestion_due(state, &connection).await
}

/// Only the plugin asks for a renewal-only credential, so a sign-in without one hasn't heard from
/// it. A run connects no tool a person could add the plugin to.
pub(super) fn awaits_plugin(row: &agent_sign_in::Model) -> bool {
    sign_in_tool(row).is_some_and(has_plugin) && row.renewal_token_hash.is_none()
}

/// Claude Code is offered the plugin only while it is connected to one organization, runs aside.
pub(super) fn holds_second_organization(
    rows: &[agent_sign_in::Model],
    tenant: Uuid,
    tool: &str,
    now: i64,
) -> bool {
    tool == "claude-code"
        && rows.iter().any(|row| {
            row.tenant_id != tenant
                && is_live_connection(row, now)
                && sign_in_tool(row) == Some(tool)
        })
}

/// Read before a join: the tool whose plugin its answer suggests, should it give this sign-in its
/// first agent.
pub(super) async fn suggestion_due(
    state: &AuthState,
    caller: &AgentCaller,
) -> Result<Option<&'static str>, NamedAgentError> {
    let ids = (
        require_stored_id(&caller.tenant_id)?,
        require_stored_id(&caller.account_id)?,
        require_stored_id(&caller.agent_sign_in_id)?,
    );
    let now = unix_millis(state.clock.now()).map_err(anyhow::Error::from)?;
    let times = (now, retention_cutoff(state)?);
    let transaction = lorebay_database::begin_read(state.database.connection()).await?;
    let due = first_tool_due(&transaction, ids, times).await?;
    transaction.commit().await?;
    Ok(due)
}

/// The suggestion a join that was due one holds once the agent has joined.
pub(super) fn suggestion_for(
    state: &AuthState,
    answer: &NamedJoin,
    due: Option<&'static str>,
) -> Option<PluginSuggestion> {
    // The write says whether this was the first, so two calls at once can't both be.
    let tool = due.filter(|_| answer.first_agent && answer.join.as_deref() == Some("joined"))?;
    let space = answer.space.as_ref()?;
    let source_ref = &state.library.settings().source_ref;
    Some(lorebay_core::plugin_suggestion(
        tool,
        source_ref,
        &space.name,
    ))
}

async fn first_tool_due(
    transaction: &DatabaseTransaction,
    (tenant, account, connection): (Uuid, Uuid, Uuid),
    (now, cutoff): (i64, i64),
) -> Result<Option<&'static str>, DbErr> {
    let links = AgentSignInAgentRepository::builder()
        .connection(transaction)
        .build()
        .history_in_connection(tenant, connection)
        .await?;
    if !links.is_empty() {
        return Ok(None);
    }
    let rows = AgentSignInRepository::builder()
        .connection(transaction)
        .build()
        .for_account(account)
        .await?;
    let Some(current) = rows.iter().find(|row| row.id == connection) else {
        return Ok(None);
    };
    let Some(tool) = sign_in_tool(current).filter(|_| awaits_plugin(current)) else {
        return Ok(None);
    };
    // A sign-in disconnected longer ago than it is kept is gone, deleted yet or not.
    let connected_before = rows.iter().any(|row| {
        sign_in_tool(row) == Some(tool)
            && row.ended_at.is_none_or(|at| wire_time(at) >= cutoff)
            && (row.created_at, row.id) < (current.created_at, current.id)
    });
    let offered = !connected_before && !holds_second_organization(&rows, tenant, tool, now);
    Ok(offered.then_some(tool))
}
