use std::time::{Duration, SystemTime};

use lorebay_core::{Caller, PLUGIN_TOOL, PluginSuggestion};
use lorebay_types::unix_millis;
use sea_orm::{DatabaseTransaction, DbErr};
use uuid::Uuid;

use super::access::AgentCaller;
use super::agent_session_start::discover_agent_caller;
use super::agents::{
    is_live_connection, is_unattended_run, live_sign_ins, retention_cutoff, sign_in_tool,
};
use super::named_agents::{NamedAgentError, NamedJoin};
use super::stored::{require_stored_id, wire_time};
use crate::AuthState;
use crate::entity::agent_sign_in;
use crate::repository::agent_sign_in::AgentSignInRepository;
use crate::repository::agent_sign_in_agent::AgentSignInAgentRepository;

/// Whether the join prompt offers the plugin's request: the person's latest live Claude Code tool
/// sign-in in the tenant still awaits the plugin.
pub async fn plugin_suggested(
    database: &lorebay_database::Database,
    tenant: &str,
    person: &str,
    now: SystemTime,
    unused: Duration,
) -> anyhow::Result<bool> {
    let tenant = require_stored_id(tenant)?;
    let rows = live_sign_ins(database, (tenant, require_stored_id(person)?), now, unused).await?;
    let latest = rows.iter().find(|row| sign_in_tool(row) == PLUGIN_TOOL);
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
        unix_millis(now)?,
    ))
}

/// Read before a create that names its agent: whether its answer suggests the plugin, should it
/// give this sign-in its first agent.
pub async fn plugin_suggestion_due(
    state: &AuthState,
    caller: &Caller,
) -> Result<bool, NamedAgentError> {
    let (_, connection) = discover_agent_caller(state, caller).await?;
    suggestion_due(state, &connection).await
}

/// Only the plugin asks for a renewal-only credential, so a Claude Code sign-in without one hasn't
/// heard from it. A run connects no tool a person could add the plugin to.
pub(super) fn awaits_plugin(row: &agent_sign_in::Model) -> bool {
    !is_unattended_run(row) && sign_in_tool(row) == PLUGIN_TOOL && row.renewal_token_hash.is_none()
}

/// The plugin's hooks pause while Claude Code, runs aside, is connected to a second organization.
pub(super) fn holds_second_organization(
    rows: &[agent_sign_in::Model],
    tenant: Uuid,
    now: i64,
) -> bool {
    rows.iter().any(|row| {
        row.tenant_id != tenant
            && !is_unattended_run(row)
            && is_live_connection(row, now)
            && sign_in_tool(row) == PLUGIN_TOOL
    })
}

/// Read before a join: whether its answer suggests the plugin, should it give this sign-in its
/// first agent.
pub(super) async fn suggestion_due(
    state: &AuthState,
    caller: &AgentCaller,
) -> Result<bool, NamedAgentError> {
    let ids = (
        require_stored_id(&caller.tenant_id)?,
        require_stored_id(&caller.account_id)?,
        require_stored_id(&caller.agent_sign_in_id)?,
    );
    let now = unix_millis(state.clock.now()).map_err(anyhow::Error::from)?;
    let times = (now, retention_cutoff(state)?);
    let transaction = lorebay_database::begin_read(state.database.connection()).await?;
    let due = is_first_of_its_tool(&transaction, ids, times).await?;
    transaction.commit().await?;
    Ok(due)
}

/// The suggestion a join that was due one holds once the agent has joined.
pub(super) fn suggestion_for(
    state: &AuthState,
    answer: &NamedJoin,
    due: bool,
) -> Option<PluginSuggestion> {
    // The write says whether this was the first, so two calls at once can't both be.
    let joined = due && answer.first_agent && answer.join.as_deref() == Some("joined");
    let space = answer.space.as_ref().filter(|_| joined)?;
    let source_ref = &state.library.settings().source_ref;
    Some(lorebay_core::plugin_suggestion(source_ref, &space.name))
}

async fn is_first_of_its_tool(
    transaction: &DatabaseTransaction,
    (tenant, account, connection): (Uuid, Uuid, Uuid),
    (now, cutoff): (i64, i64),
) -> Result<bool, DbErr> {
    let links = AgentSignInAgentRepository::builder()
        .connection(transaction)
        .build()
        .history_in_connection(tenant, connection)
        .await?;
    if !links.is_empty() {
        return Ok(false);
    }
    let rows = AgentSignInRepository::builder()
        .connection(transaction)
        .build()
        .for_account(account)
        .await?;
    let Some(current) = rows.iter().find(|row| row.id == connection) else {
        return Ok(false);
    };
    // A sign-in disconnected longer ago than it is kept is gone, deleted yet or not.
    let connected_before = rows.iter().any(|row| {
        sign_in_tool(row) == PLUGIN_TOOL
            && row.ended_at.is_none_or(|at| wire_time(at) >= cutoff)
            && (row.created_at, row.id) < (current.created_at, current.id)
    });
    Ok(awaits_plugin(current)
        && !connected_before
        && !holds_second_organization(&rows, tenant, now))
}
