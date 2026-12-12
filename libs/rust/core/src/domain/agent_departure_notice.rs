use sea_orm::{DatabaseTransaction, Set};
use typed_builder::TypedBuilder;

use super::agent_space_access::agent_memberships;
use super::stored::{require_stored_id, stored_time};
use crate::entity::{agent_departure_notice, member};
use crate::repository::{
    AgentDepartureNoticeRepository, MemberRepository, PersonRepository, SpaceRepository,
    TenantRepository,
};
use crate::{
    AgentDepartureInput, Caller, CallerError, LibraryState, Refusal, RefusalKind, SpaceAccessError,
};

#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct ConsumedDeparture {
    pub code: &'static str,
    pub sentence: String,
}

impl ConsumedDeparture {
    pub fn into_refusal(self) -> CallerError {
        CallerError::Refused(
            Refusal::builder()
                .kind(RefusalKind::Rule)
                .code(self.code)
                .sentence(self.sentence)
                .build(),
        )
    }
}

/// Commits the once-only departure sentence before a subsequent operation can fail or roll back.
pub async fn consume_departure_notice(
    state: &LibraryState,
    caller: &Caller,
) -> anyhow::Result<Option<ConsumedDeparture>> {
    if caller.agent.is_none() {
        return Ok(None);
    }
    state.take_agent_departure(caller).await
}

pub(crate) async fn take_departure(
    transaction: &DatabaseTransaction,
    caller: &Caller,
) -> anyhow::Result<Option<ConsumedDeparture>> {
    if TenantRepository::builder()
        .connection(transaction)
        .build()
        .lock_for_write(&caller.tenant_id)
        .await?
        .is_none()
    {
        return Ok(None);
    }
    let spaces = SpaceRepository::builder()
        .connection(transaction)
        .build()
        .in_tenant(&caller.tenant_id)
        .await?;
    let mut ids = spaces.into_iter().map(|space| space.id).collect::<Vec<_>>();
    ids.sort_unstable();
    ids.dedup();
    SpaceRepository::builder()
        .connection(transaction)
        .build()
        .lock_by_ids(&ids)
        .await?;
    MemberRepository::builder()
        .connection(transaction)
        .build()
        .lock_spaces(&ids)
        .await?;
    if agent_memberships(transaction, caller)
        .await?
        .iter()
        .any(|row| row.state == "active")
    {
        return Ok(None);
    }
    let row = AgentDepartureNoticeRepository::builder()
        .connection(transaction)
        .build()
        .take_locked(
            require_stored_id(caller.agent()?)?,
            require_stored_id(&caller.tenant_id)?,
        )
        .await?;
    Ok(row.map(|row| ConsumedDeparture {
        code: if row.cause == "agent_removed" {
            "agent.disconnected"
        } else {
            "space.sponsor_removed"
        },
        sentence: departure_sentence(&row),
    }))
}

pub(crate) async fn remember_departure(
    transaction: &DatabaseTransaction,
    tenant: &str,
    input: &AgentDepartureInput,
    members: &[member::Model],
) -> anyhow::Result<()> {
    let Some(last) = members
        .iter()
        .filter(|row| matches!(row.state.as_str(), "active" | "pending"))
        .max_by_key(|row| row.space_id)
    else {
        return Ok(());
    };
    let spaces = SpaceRepository::builder()
        .connection(transaction)
        .build()
        .in_tenant(tenant)
        .await?;
    let active = MemberRepository::builder()
        .connection(transaction)
        .build()
        .agent_memberships(
            require_stored_id(&input.agent_id)?,
            &spaces.iter().map(|space| space.id).collect::<Vec<_>>(),
        )
        .await?;
    if active.iter().any(|row| row.state == "active") {
        return Ok(());
    }
    let sponsor = PersonRepository::builder()
        .connection(transaction)
        .build()
        .by_id(tenant, &last.account_id.to_string())
        .await?
        .ok_or_else(|| anyhow::anyhow!("Missing departure sponsor"))?;
    let actor = match &input.actor_id {
        Some(actor) => PersonRepository::builder()
            .connection(transaction)
            .build()
            .by_id(tenant, actor)
            .await?
            .map(|row| row.name),
        None => None,
    };
    let space = spaces
        .iter()
        .find(|space| space.id == last.space_id)
        .ok_or_else(|| anyhow::anyhow!("Missing departure space"))?;
    AgentDepartureNoticeRepository::builder()
        .connection(transaction)
        .build()
        .upsert(agent_departure_notice::ActiveModel {
            agent_id: Set(require_stored_id(&input.agent_id)?),
            tenant_id: Set(require_stored_id(tenant)?),
            space_id: Set(space.id),
            space_name: Set(space.name.clone()),
            agent_name: Set(last.agent_name.clone().unwrap_or_default()),
            sponsor_name: Set(sponsor.name),
            cause: Set(input.cause.clone()),
            actor_name: Set(actor),
            occurred_at: Set(stored_time(input.now)?),
        })
        .await?;
    Ok(())
}

pub(crate) fn removed_member_error(
    member: &member::Model,
    agent: String,
    space: String,
    sponsor: String,
) -> SpaceAccessError {
    if matches!(
        member.removed_cause.as_deref(),
        Some("sponsor_left" | "sponsor_removed")
    ) {
        let action = if member.removed_cause.as_deref() == Some("sponsor_left") {
            "left"
        } else {
            "was removed from"
        };
        SpaceAccessError::SponsorRemoved(format!(
            "{sponsor} {action} {space}. {agent} can't work there now; an owner or admin of {space} can add {sponsor} back."
        ))
    } else {
        SpaceAccessError::AgentDisconnected { agent, space }
    }
}

fn departure_sentence(row: &agent_departure_notice::Model) -> String {
    let (agent, sponsor, space) = (&row.agent_name, &row.sponsor_name, &row.space_name);
    match row.cause.as_str() {
        "sponsor_left" => format!(
            "{sponsor} left {space}. {agent} can't work there now; an owner or admin of {space} can add {sponsor} back."
        ),
        "sponsor_removed" => format!(
            "{sponsor} was removed from {space}. {agent} can't work there now; an owner or admin of {space} can add {sponsor} back."
        ),
        _ => format!(
            "{} disconnected {agent} from {space}. To come back, paste its join prompt again.",
            row.actor_name.as_deref().unwrap_or(sponsor)
        ),
    }
}
