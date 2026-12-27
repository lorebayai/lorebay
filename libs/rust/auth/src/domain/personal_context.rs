use lorebay_core::{Caller, IneligibleReason, PersonalContextAccess, TenantError};
use lorebay_types::{Clock, unix_millis};
use sea_orm::DatabaseTransaction;
use uuid::Uuid;

use super::access::{AccessError, linked_person};
use super::account_deletion::refuse_inactive_account;
use super::agents::{is_live_connection, is_unattended_run};
use super::named_agents::{NamedAgentError, live_agent_in_connection};
use super::person_sign_in::cli_sign_in_is_live;
use super::session::session_idle_cutoff;
use super::stored::stored_id;
use crate::Settings;
use crate::entity::agent_sign_in;
use crate::repository::agent_sign_in::AgentSignInRepository;
use crate::repository::person_sign_in::PersonSignInRepository;
use crate::repository::session::SessionRepository;

/// A tool a person chats with alone: neither one that posts nor an unattended run.
pub(super) fn is_personal_tool(sign_in: &agent_sign_in::Model) -> bool {
    !is_unattended_run(sign_in) && !sign_in.posts
}

pub(crate) async fn personal_context_access_in_transaction(
    transaction: &DatabaseTransaction,
    caller: &Caller,
    settings: &Settings,
    clock: &dyn Clock,
) -> Result<PersonalContextAccess, AccessError> {
    let now = unix_millis(clock.now()).map_err(anyhow::Error::from)?;
    let Some(account) = live_account(transaction, caller).await? else {
        return Ok(UNVERIFIED);
    };
    if caller.is_agent() {
        return agent_access(transaction, caller, account, now).await;
    }
    if caller.token.is_some() {
        return Ok(PersonalContextAccess::Ineligible(
            IneligibleReason::PersonalToken,
        ));
    }
    let Some(sign_in) = caller.person_sign_in_id.as_deref().and_then(stored_id) else {
        return Ok(UNVERIFIED);
    };
    let live =
        person_sign_in_is_live(transaction, caller, (account, sign_in), (now, settings)).await?;
    Ok(if live {
        PersonalContextAccess::Person
    } else {
        UNVERIFIED
    })
}

const UNVERIFIED: PersonalContextAccess =
    PersonalContextAccess::Ineligible(IneligibleReason::Unverified);

async fn live_account(
    transaction: &DatabaseTransaction,
    caller: &Caller,
) -> Result<Option<Uuid>, AccessError> {
    let Some(account) = caller.account_id.as_deref().and_then(stored_id) else {
        return Ok(None);
    };
    match refuse_inactive_account(transaction, account).await {
        Ok(()) => {}
        Err(AccessError::AccountDeleted | AccessError::AccountStopped) => return Ok(None),
        Err(error) => return Err(error),
    }
    let person = match linked_person(transaction, account, &caller.tenant_id).await {
        Ok(person) => person,
        Err(TenantError::NotFound) => return Ok(None),
        Err(error) => return Err(error.into()),
    };
    Ok(person
        .filter(|person| person.id == caller.person_id)
        .map(|_| account))
}

async fn person_sign_in_is_live(
    transaction: &DatabaseTransaction,
    caller: &Caller,
    (account, sign_in): (Uuid, Uuid),
    (now, settings): (i64, &Settings),
) -> Result<bool, AccessError> {
    let session = SessionRepository::builder()
        .connection(transaction)
        .build()
        .live_session(sign_in, session_idle_cutoff(now, settings.browser_idle)?)
        .await?;
    if let Some(session) = session {
        return Ok(session.account_id == account);
    }
    let cli = PersonSignInRepository::builder()
        .connection(transaction)
        .build()
        .read_by_id(sign_in)
        .await?;
    Ok(cli.is_some_and(|row| {
        row.account_id == account
            && row.tenant_id.to_string() == caller.tenant_id
            && row.person_id.to_string() == caller.person_id
            && cli_sign_in_is_live(&row, now, settings.cli_idle)
    }))
}

async fn agent_access(
    transaction: &DatabaseTransaction,
    caller: &Caller,
    account: Uuid,
    now: i64,
) -> Result<PersonalContextAccess, AccessError> {
    let Some(id) = caller.agent_sign_in_id.as_deref().and_then(stored_id) else {
        return Ok(UNVERIFIED);
    };
    let sign_in = AgentSignInRepository::builder()
        .connection(transaction)
        .build()
        .read_by_id(id)
        .await?
        .filter(|row| {
            row.account_id == account
                && row.tenant_id.to_string() == caller.tenant_id
                && row.sponsor_person_id.to_string() == caller.person_id
                && is_live_connection(row, now)
        });
    let Some(sign_in) = sign_in else {
        return Ok(UNVERIFIED);
    };
    if let Some(agent) = &caller.agent
        && !carries_live_agent(transaction, &sign_in, &agent.id).await?
    {
        return Ok(UNVERIFIED);
    }
    Ok(if is_personal_tool(&sign_in) {
        PersonalContextAccess::PersonalTool
    } else {
        PersonalContextAccess::Ineligible(IneligibleReason::AgentAudience)
    })
}

async fn carries_live_agent(
    transaction: &DatabaseTransaction,
    sign_in: &agent_sign_in::Model,
    agent: &str,
) -> Result<bool, AccessError> {
    let Some(agent) = stored_id(agent) else {
        return Ok(false);
    };
    match live_agent_in_connection(transaction, sign_in.tenant_id, sign_in.id, agent).await {
        Ok(agent) => Ok(agent.account_id == sign_in.account_id
            && agent.sponsor_person_id == sign_in.sponsor_person_id),
        Err(NamedAgentError::Caller(_) | NamedAgentError::NotFound) => Ok(false),
        Err(NamedAgentError::Database(error)) => Err(error.into()),
        Err(error) => Err(AccessError::Internal(error.into())),
    }
}
