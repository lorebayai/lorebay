use std::collections::{BTreeMap, BTreeSet};

use sea_orm::{DatabaseTransaction, Set};
use typed_builder::TypedBuilder;
use uuid::Uuid;

use super::agent_space_access::agent_memberships;
use super::stored::{require_stored_id, stored_time};
use crate::entity::{agent_departure_notice, member, space};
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
    pub space_id: String,
}

impl ConsumedDeparture {
    pub fn into_refusal(self) -> CallerError {
        CallerError::Refused(
            Refusal::builder()
                .kind(RefusalKind::Rule)
                .code(self.code)
                .sentence(super::agent_only(self.sentence))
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
    MemberRepository::builder()
        .connection(transaction)
        .build()
        .lock_spaces(&ids)
        .await?;
    SpaceRepository::builder()
        .connection(transaction)
        .build()
        .lock_by_ids(&ids)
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
        space_id: row.space_id.to_string(),
    }))
}

pub(crate) async fn remember_departures(
    transaction: &DatabaseTransaction,
    tenant: &str,
    input: &AgentDepartureInput,
    members: &[member::Model],
) -> anyhow::Result<()> {
    let mut last = BTreeMap::<Uuid, &member::Model>::new();
    for member in members
        .iter()
        .filter(|row| matches!(row.state.as_str(), "active" | "pending"))
    {
        if let Some(agent) = member.agent_id {
            let entry = last.entry(agent).or_insert(member);
            if member.space_id > entry.space_id {
                *entry = member;
            }
        }
    }
    if last.is_empty() {
        return Ok(());
    }
    let spaces = SpaceRepository::builder()
        .connection(transaction)
        .build()
        .in_tenant(tenant)
        .await?;
    let active = MemberRepository::builder()
        .connection(transaction)
        .build()
        .active_for_agents(
            &spaces.iter().map(|space| space.id).collect::<Vec<_>>(),
            &last.keys().copied().collect::<Vec<_>>(),
        )
        .await?;
    for agent in active.iter().filter_map(|row| row.agent_id) {
        last.remove(&agent);
    }
    let people = last
        .values()
        .map(|row| row.account_id.to_string())
        .chain(input.actor_id.iter().cloned())
        .collect::<BTreeSet<_>>();
    let names = PersonRepository::builder()
        .connection(transaction)
        .build()
        .by_ids(tenant, &people.into_iter().collect::<Vec<_>>())
        .await?
        .into_iter()
        .map(|person| (person.id, person.name))
        .collect();
    let notices = departure_notices(require_stored_id(tenant)?, input, last, &spaces, &names)?;
    AgentDepartureNoticeRepository::builder()
        .connection(transaction)
        .build()
        .upsert_many(notices)
        .await?;
    Ok(())
}

fn departure_notices(
    tenant: Uuid,
    input: &AgentDepartureInput,
    members: BTreeMap<Uuid, &member::Model>,
    spaces: &[space::Model],
    names: &BTreeMap<Uuid, String>,
) -> anyhow::Result<Vec<agent_departure_notice::ActiveModel>> {
    let actor = input
        .actor_id
        .as_deref()
        .map(require_stored_id)
        .transpose()?;
    let spaces = spaces
        .iter()
        .map(|space| (space.id, &space.name))
        .collect::<BTreeMap<_, _>>();
    members
        .into_iter()
        .map(|(agent, member)| {
            let sponsor = names
                .get(&member.account_id)
                .ok_or_else(|| anyhow::anyhow!("Missing departure sponsor"))?;
            let space = spaces
                .get(&member.space_id)
                .ok_or_else(|| anyhow::anyhow!("Missing departure space"))?;
            Ok(agent_departure_notice::ActiveModel {
                agent_id: Set(agent),
                tenant_id: Set(tenant),
                space_id: Set(member.space_id),
                space_name: Set((*space).clone()),
                agent_name: Set(member.agent_name.clone().unwrap_or_default()),
                sponsor_name: Set(sponsor.clone()),
                cause: Set(input.cause.clone()),
                actor_name: Set(actor.and_then(|id| names.get(&id)).cloned()),
                occurred_at: Set(stored_time(input.now)?),
            })
        })
        .collect()
}

pub(crate) fn removed_member_error(
    member: &member::Model,
    agent: String,
    space: String,
    sponsor: String,
) -> SpaceAccessError {
    if matches!(
        member.removed_cause.as_deref(),
        Some("lead_removed" | "sponsor_left" | "sponsor_removed")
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
