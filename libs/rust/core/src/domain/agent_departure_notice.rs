use std::collections::{BTreeMap, BTreeSet};

use sea_orm::{DatabaseTransaction, DbErr, Set};
use typed_builder::TypedBuilder;
use uuid::Uuid;

use super::agent_space_access::agent_memberships;
use super::space_access::SpaceRole;
use super::stored::{require_stored_id, stored_time};
use crate::entity::{agent_departure_notice, member, space};
use crate::members::{read_role, sponsor_may_join_open};
use crate::repository::{
    AgentDepartureNoticeRepository, MemberRepository, PersonRepository, SpaceRepository,
    TenantRepository,
};
use crate::{
    AgentDepartureInput, Caller, CallerError, LibraryState, Refusal, RefusalKind, SpaceAccessError,
    TenantError,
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

/// Reads the last-space departure reason without clearing it.
pub async fn read_departure_notice(
    state: &LibraryState,
    caller: &Caller,
) -> anyhow::Result<Option<ConsumedDeparture>> {
    if caller.agent.is_none() {
        return Ok(None);
    }
    state
        .run_server_read(async |handle| {
            read_departure_notice_in(handle.transaction(), caller).await
        })
        .await
}

/// Compatibility name for reading a departure notice.
pub use read_departure_notice as consume_departure_notice;

/// Reads the verified agent's departure reason in the caller's transaction.
pub async fn read_departure_notice_in(
    transaction: &DatabaseTransaction,
    caller: &Caller,
) -> anyhow::Result<Option<ConsumedDeparture>> {
    let row = AgentDepartureNoticeRepository::builder()
        .connection(transaction)
        .build()
        .by_agent(
            require_stored_id(caller.agent()?)?,
            require_stored_id(&caller.tenant_id)?,
        )
        .await?;
    let Some(row) = row else {
        return Ok(None);
    };
    if TenantRepository::builder()
        .connection(transaction)
        .build()
        .by_id(&caller.tenant_id)
        .await?
        .is_none()
        || agent_memberships(transaction, caller)
            .await?
            .iter()
            .any(|row| row.state == "active")
    {
        return Ok(None);
    }
    let departed = match row.cause.as_str() {
        "sponsor_left" => Some("left"),
        "sponsor_removed" => Some("was removed from"),
        _ => None,
    };
    let way_back = match departed {
        Some(action) => {
            let names = (row.agent_name.as_str(), row.sponsor_name.as_str(), action);
            Box::pin(way_back(transaction, caller, row.space_id, names)).await?
        }
        None => None,
    };
    Ok(Some(ConsumedDeparture {
        code: if row.cause == "agent_removed" {
            "agent.disconnected"
        } else {
            "space.sponsor_removed"
        },
        sentence: way_back.unwrap_or_else(|| departure_sentence(&row)),
        space_id: row.space_id.to_string(),
    }))
}

/// What a departed sponsor's agent is told once the sponsor needs no one's help to be there.
async fn way_back(
    transaction: &DatabaseTransaction,
    caller: &Caller,
    space_id: Uuid,
    (agent, sponsor, departed): (&str, &str, &str),
) -> Result<Option<String>, SpaceAccessError> {
    let id = space_id.to_string();
    let Some(space) = SpaceRepository::builder()
        .connection(transaction)
        .build()
        .live_by_id(&id)
        .await?
    else {
        return Ok(None);
    };
    let name = &space.name;
    match read_role(transaction, caller.person_id(), &id).await? {
        Some(SpaceRole::Viewer) => Ok(Some(format!(
            "{sponsor} is back in {name} as a Viewer, so {agent} can only read there. Pasting the space's join prompt again brings it back."
        ))),
        Some(_) => Ok(Some(format!(
            "{sponsor} is back in {name}. Pasting the space's join prompt again brings {agent} back."
        ))),
        None => {
            let membership = MemberRepository::builder()
                .connection(transaction)
                .build()
                .any_by_space_and_account(&id, caller.person_id())
                .await?;
            match sponsor_may_join_open(transaction, caller, &space, membership.as_ref()).await {
                Ok(true) => Ok(Some(format!(
                    "{sponsor} {departed} {name}. Pasting the space's join prompt again adds both {sponsor} and {agent} back."
                ))),
                // A sponsor who left the org can't join by themself.
                Ok(false) | Err(SpaceAccessError::Tenant(TenantError::NotFound)) => Ok(None),
                Err(error) => Err(error),
            }
        }
    }
}

pub(super) async fn clear_departure(
    transaction: &DatabaseTransaction,
    agent: Uuid,
) -> Result<(), DbErr> {
    AgentDepartureNoticeRepository::builder()
        .connection(transaction)
        .build()
        .delete_by_agent(agent)
        .await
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

pub(crate) async fn removed_member_error(
    transaction: &DatabaseTransaction,
    caller: &Caller,
    member: &member::Model,
    (agent, space, sponsor): (String, String, String),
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
        let names = (agent.as_str(), sponsor.as_str(), action);
        match Box::pin(way_back(transaction, caller, member.space_id, names)).await {
            Ok(Some(sentence)) => SpaceAccessError::SponsorRemoved(sentence),
            Ok(None) => SpaceAccessError::SponsorRemoved(format!(
                "{sponsor} {action} {space}. {agent} can't work there now; an owner or admin of {space} can add {sponsor} back."
            )),
            Err(error) => error,
        }
    } else {
        SpaceAccessError::AgentDisconnected {
            agent,
            space,
            removed_by: member
                .removed_actor_name
                .clone()
                .filter(|_| member.return_needs_ok),
        }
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
        "agent_removed" if row.actor_name.is_some() => SpaceAccessError::AgentDisconnected {
            agent: agent.clone(),
            space: space.clone(),
            removed_by: row.actor_name.clone(),
        }
        .message()
        .english(),
        _ => format!(
            "{} disconnected {agent} from {space}. To come back, paste its join prompt again.",
            row.actor_name.as_deref().unwrap_or(sponsor)
        ),
    }
}
