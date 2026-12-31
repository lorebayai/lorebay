use std::time::Duration;

use chrono::{DateTime, FixedOffset, Utc};
use jiff::tz::TimeZone;
use lorebay_core::{ActorChannel, TenantError, namespace_name, person_by_id, tenants_by_id};
use lorebay_messages::{Locale, TimeStyle, Value, agent_time};
use sea_orm::{DatabaseTransaction, DbErr};
use typed_builder::TypedBuilder;
use uuid::Uuid;

use super::access::{AccessError, tenant_kind};
use crate::entity::{agent, agent_sign_in};
use crate::repository::account::AccountRepository;
use crate::repository::agent::AgentRepository;
use crate::repository::agent_sign_in::AgentSignInRepository;
use crate::repository::agent_sign_in_agent::AgentSignInAgentRepository;
use crate::repository::hand_off::HandOffRepository;
use crate::repository::oauth_code::OauthCodeRepository;
use crate::repository::refresh_token_history::RefreshTokenHistoryRepository;

pub(super) const ORG_DELETED_SENTENCE: &str =
    "This tool's connection ended because its org was deleted. It can't work there now.";

#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct AgentEnding {
    pub at: i64,
    pub reason: String,
    pub actor: Option<Uuid>,
    pub channel: ActorChannel,
    #[builder(default = None)]
    pub operator_act: Option<Uuid>,
}

impl AgentEnding {
    pub(crate) fn new(at: i64, reason: &str, actor: Option<Uuid>) -> Self {
        Self {
            at,
            reason: reason.into(),
            actor,
            channel: ActorChannel::WebApi,
            operator_act: None,
        }
    }
    pub(crate) fn with_channel(mut self, channel: Option<ActorChannel>) -> Self {
        self.channel = channel.unwrap_or(ActorChannel::WebApi);
        self
    }
    pub(crate) fn with_operator_act(mut self, operator_act: Option<Uuid>) -> Self {
        self.operator_act = operator_act;
        self
    }
}

pub(crate) async fn end_connections(
    transaction: &DatabaseTransaction,
    ids: &[Uuid],
    ending: AgentEnding,
) -> Result<u64, DbErr> {
    if ids.is_empty() {
        return Ok(0);
    }
    OauthCodeRepository::builder()
        .connection(transaction)
        .build()
        .delete_by_agent_sign_ins(ids)
        .await?;
    RefreshTokenHistoryRepository::builder()
        .connection(transaction)
        .build()
        .delete_by_agent_sign_ins(ids)
        .await?;
    HandOffRepository::builder()
        .connection(transaction)
        .build()
        .cancel_connections(ids, ending.at)
        .await?;
    AgentSignInRepository::builder()
        .connection(transaction)
        .build()
        .end_by_ids(ids, ending)
        .await
}

pub(super) async fn person_name(
    transaction: &DatabaseTransaction,
    tenant: &str,
    id: Option<Uuid>,
    fallback: &str,
) -> Result<String, AccessError> {
    let Some(id) = id else {
        return Ok(fallback.to_owned());
    };
    match person_by_id(transaction, tenant, &id.to_string()).await {
        Ok(Some(person)) => Ok(person.name),
        Ok(None) | Err(TenantError::NotFound) => Ok(fallback.to_owned()),
        Err(error) => Err(error.into()),
    }
}

pub(super) async fn sign_in_ended_sentence(
    transaction: &DatabaseTransaction,
    sign_in: &agent_sign_in::Model,
    disconnect_after: Duration,
) -> Result<String, AccessError> {
    let tenant = sign_in.tenant_id.to_string();
    let sponsor = person_name(
        transaction,
        &tenant,
        Some(sign_in.sponsor_person_id),
        "your sponsor",
    )
    .await?;
    let reconnect =
        format!("Ask {sponsor} to reconnect it; nothing you do is recorded in Lorebay until then.");
    let reason = sign_in.end_reason.as_deref();
    match reason {
        Some("restored") => Ok(format!(
            "Lorebay was put back to an earlier time. Ask {sponsor} to reconnect this tool; nothing you do is recorded in Lorebay until then."
        )),
        Some("disconnected" | "agent_disconnected") => {
            disconnected_sentence(transaction, sign_in, (&tenant, &sponsor, &reconnect)).await
        }
        Some("unused") => {
            let unused = Value::Duration(disconnect_after)
                .render(&Locale::ENGLISH)
                .ok_or_else(|| anyhow::anyhow!("Could not word the unused limit"))?;
            Ok(format!(
                "This tool went unused for {unused}, so Lorebay disconnected it. {reconnect}"
            ))
        }
        Some("refresh_reused" | "code_replayed") => Ok(format!(
            "Lorebay disconnected this tool because its credentials were used again after being replaced. {reconnect}"
        )),
        _ => Err(DbErr::Type("Invalid stored agent sign-in end reason".into()).into()),
    }
}

async fn disconnected_sentence(
    transaction: &DatabaseTransaction,
    sign_in: &agent_sign_in::Model,
    (tenant, sponsor, reconnect): (&str, &str, &str),
) -> Result<String, AccessError> {
    let at = sign_in
        .ended_at
        .ok_or_else(|| DbErr::Type("Missing stored agent sign-in end time".into()))?;
    let actor = person_name(transaction, tenant, sign_in.end_actor_id, "Lorebay").await?;
    let time = sponsor_time(transaction, sign_in.sponsor_person_id, at).await?;
    if sign_in.end_reason.as_deref() == Some("agent_disconnected")
        && let Some(link) = AgentSignInAgentRepository::builder()
            .connection(transaction)
            .build()
            .history_in_connection(sign_in.tenant_id, sign_in.id)
            .await?
            .into_iter()
            .find(|link| link.ended_at == Some(at))
    {
        let agent = AgentRepository::builder()
            .connection(transaction)
            .build()
            .by_ids(sign_in.tenant_id, &[link.agent_id])
            .await?
            .into_iter()
            .next()
            .ok_or_else(|| DbErr::Type("Missing agent for ended sign-in link".into()))?;
        let namespace = namespace_words(transaction, tenant).await?;
        return Ok(format!(
            "{actor} disconnected {} from {namespace} at {time}. To come back, {sponsor} reconnects Lorebay in this tool, then pastes a join prompt.",
            agent.name
        ));
    }
    Ok(format!(
        "{actor} disconnected this tool at {time}. {reconnect}"
    ))
}

pub(super) async fn agent_disconnected_sentence(
    transaction: &DatabaseTransaction,
    agent: &agent::Model,
    by: Option<Uuid>,
    at: DateTime<FixedOffset>,
) -> Result<String, AccessError> {
    let tenant = agent.tenant_id.to_string();
    let actor = person_name(transaction, &tenant, by, "Lorebay").await?;
    let sponsor = person_name(
        transaction,
        &tenant,
        Some(agent.sponsor_person_id),
        "your sponsor",
    )
    .await?;
    let namespace = namespace_words(transaction, &tenant).await?;
    let time = sponsor_time(transaction, agent.sponsor_person_id, at).await?;
    Ok(format!(
        "{actor} disconnected {} from {namespace} at {time}. To come back, {sponsor} pastes a join prompt into this chat.",
        agent.name
    ))
}

async fn sponsor_time(
    tx: &DatabaseTransaction,
    person: Uuid,
    at: DateTime<FixedOffset>,
) -> Result<String, DbErr> {
    let zone = AccountRepository::builder()
        .connection(tx)
        .build()
        .person_time_zone(&person.to_string())
        .await?
        .and_then(|name| TimeZone::get(&name).ok())
        .unwrap_or(TimeZone::UTC);
    Ok(agent_time(at.with_timezone(&Utc), &zone, TimeStyle::Offset))
}

async fn namespace_words(
    transaction: &DatabaseTransaction,
    tenant_id: &str,
) -> Result<String, AccessError> {
    let tenant = tenants_by_id(transaction, &[tenant_id.to_owned()])
        .await?
        .remove(tenant_id)
        .ok_or(AccessError::Unauthorized)?;
    Ok(namespace_name(tenant_kind(transaction, tenant_id).await?, tenant.name).name)
}
