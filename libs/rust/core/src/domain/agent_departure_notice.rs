use std::collections::{BTreeMap, BTreeSet};

use lorebay_messages::{Value, message};
use sea_orm::{DatabaseTransaction, DbErr, Set};
use typed_builder::TypedBuilder;
use uuid::Uuid;

use super::agent_space_access::agent_memberships;
use super::space_access::SpaceRole;
use super::space_state::space_hold_at;
use super::stored::{require_stored_id, stored_time};
use crate::entity::{agent_departure_notice, member, space};
use crate::members::{read_role, sponsor_may_join_open};
use crate::messages;
use crate::repository::{
    AgentDepartureNoticeRepository, MemberRepository, PersonRepository, SpaceRepository,
    TenantRepository,
};
use crate::{
    AgentDepartureInput, Caller, CallerError, LibraryState, Refusal, RefusalKind, SpaceAccessError,
    TenantError,
};

pub(super) const UNNAMED_SPACE: &str = "the space";

#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct ConsumedDeparture {
    pub code: &'static str,
    pub sentence: String,
    pub space_id: String,
    /// The departure was an archive, and the space takes agents again.
    pub archive_restored: bool,
}

impl ConsumedDeparture {
    pub fn into_refusal(self) -> CallerError {
        CallerError::Refused(
            Refusal::builder()
                .kind(if self.code == "space.archived" {
                    RefusalKind::Conflict
                } else {
                    RefusalKind::Rule
                })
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
    {
        return Ok(None);
    }
    let memberships = agent_memberships(transaction, caller).await?;
    if memberships.iter().any(|member| member.state == "active") {
        return Ok(None);
    }
    let space = departed_space_name(&row, &memberships);
    if row.cause == "space_archived" {
        return archive_notice(transaction, caller, &row, space).await;
    }
    let departed = match row.cause.as_str() {
        "sponsor_left" => Some("left"),
        "sponsor_removed" => Some("was removed from"),
        _ => None,
    };
    let way_back = match departed {
        Some(action) => {
            let (agent, sponsor) = (row.agent_name.as_str(), row.sponsor_name.as_str());
            let names = (agent, sponsor, action, space);
            let return_needs_ok = memberships
                .iter()
                .any(|member| member.space_id == row.space_id && member.return_needs_ok);
            let target = (row.space_id, return_needs_ok);
            Box::pin(way_back(transaction, caller, target, names)).await?
        }
        None => None,
    };
    Ok(Some(ConsumedDeparture {
        code: if matches!(row.cause.as_str(), "sponsor_left" | "sponsor_removed") {
            "space.sponsor_removed"
        } else {
            "agent.disconnected"
        },
        sentence: way_back.unwrap_or_else(|| departure_sentence(&row, space)),
        space_id: row.space_id.to_string(),
        archive_restored: false,
    }))
}

async fn archive_notice(
    transaction: &DatabaseTransaction,
    caller: &Caller,
    row: &agent_departure_notice::Model,
    departed_space: &str,
) -> anyhow::Result<Option<ConsumedDeparture>> {
    let id = row.space_id.to_string();
    if read_role(transaction, caller.person_id(), &id)
        .await?
        .is_none()
    {
        return Ok(None);
    }
    let Some(space) = SpaceRepository::builder()
        .connection(transaction)
        .build()
        .live_by_id(&id)
        .await?
    else {
        return Ok(None);
    };
    let (code, sentence, archive_restored) = match shut_state(transaction, &space).await? {
        Some("archived") => (
            "space.archived",
            if departed_space == UNNAMED_SPACE {
                SpaceAccessError::unnamed_archive().message().english()
            } else {
                message!(
                    messages,
                    "space-archived-session-start",
                    space = Value::Text(departed_space.to_owned())
                )
                .english()
            },
            false,
        ),
        None => (
            "agent.disconnected",
            departure_sentence(row, departed_space),
            true,
        ),
        Some(_) => return Ok(None),
    };
    Ok(Some(ConsumedDeparture {
        code,
        sentence,
        space_id: id,
        archive_restored,
    }))
}

fn departed_space_name<'a>(
    row: &'a agent_departure_notice::Model,
    memberships: &[member::Model],
) -> &'a str {
    let removed_returning = memberships.iter().any(|member| {
        member.space_id == row.space_id
            && member.updated_at == row.occurred_at
            && removed_during_return(member)
    });
    if removed_returning {
        UNNAMED_SPACE
    } else {
        &row.space_name
    }
}

/// What a departed sponsor's agent is told once the sponsor needs no one's help to be there.
async fn way_back(
    transaction: &DatabaseTransaction,
    caller: &Caller,
    (space_id, return_needs_ok): (Uuid, bool),
    (agent, sponsor, departed, departed_space): (&str, &str, &str, &str),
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
    let role = read_role(transaction, caller.person_id(), &id).await?;
    if let Some(shut) = shut_state(transaction, &space).await? {
        // A sponsor who is out learns nothing of the space's state.
        return Ok(role.map(|_| {
            format!(
                "{sponsor} is back in {departed_space}. {agent} can't come back while it's {shut}."
            )
        }));
    }
    let ok = if space.agent_ok || return_needs_ok {
        " A lead may have to OK it first."
    } else {
        ""
    };
    // Never the current name: a private space's rename is not the departed agent's to learn.
    match role {
        Some(SpaceRole::Viewer) => Ok(Some(format!(
            "{sponsor} is back in {departed_space} as a Viewer, so {agent} can only read there. Pasting the space's join prompt again starts its return.{ok}"
        ))),
        Some(_) => Ok(Some(format!(
            "{sponsor} is back in {departed_space}. Pasting the space's join prompt again starts {agent}'s return.{ok}"
        ))),
        None => {
            let membership = MemberRepository::builder()
                .connection(transaction)
                .build()
                .any_by_space_and_account(&id, caller.person_id())
                .await?;
            match sponsor_may_join_open(transaction, caller, &space, membership.as_ref()).await {
                Ok(true) => Ok(Some(format!(
                    "{sponsor} {departed} {departed_space}. Pasting the space's join prompt again adds {sponsor} back and starts {agent}'s return.{ok}"
                ))),
                // A sponsor who left the org can't join by themself.
                Ok(false) | Err(SpaceAccessError::Tenant(TenantError::NotFound)) => Ok(None),
                Err(error) => Err(error),
            }
        }
    }
}

async fn shut_state(
    transaction: &DatabaseTransaction,
    space: &space::Model,
) -> Result<Option<&'static str>, DbErr> {
    if space.state == "archived" {
        return Ok(Some("archived"));
    }
    Ok(space_hold_at(transaction, space).await?.map(|_| "on hold"))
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
            let space = if member.state == "pending" && member.admitted_at.is_some() {
                UNNAMED_SPACE
            } else {
                spaces
                    .get(&member.space_id)
                    .ok_or_else(|| anyhow::anyhow!("Missing departure space"))?
                    .as_str()
            };
            Ok(agent_departure_notice::ActiveModel {
                agent_id: Set(agent),
                tenant_id: Set(tenant),
                space_id: Set(member.space_id),
                space_name: Set(space.to_owned()),
                agent_name: Set(member.agent_name.clone().unwrap_or_default()),
                sponsor_name: Set(sponsor.clone()),
                cause: Set(input.cause.clone()),
                actor_name: Set(actor.and_then(|id| names.get(&id)).cloned()),
                occurred_at: Set(stored_time(input.now)?),
            })
        })
        .collect()
}

pub(super) async fn departure_space_name(
    transaction: &DatabaseTransaction,
    member: &member::Model,
) -> Result<Option<String>, DbErr> {
    let Some(agent) = member.agent_id else {
        return Ok(None);
    };
    if removed_during_return(member) {
        return Ok(None);
    }
    let notices = AgentDepartureNoticeRepository::builder()
        .connection(transaction)
        .build();
    let notice = notices.by_agent(agent, member.tenant_id).await?;
    let departed_at = member.removed_at.unwrap_or(member.updated_at);
    Ok(notice
        .filter(|row| {
            row.space_id == member.space_id
                && row.occurred_at == departed_at
                && row.space_name != UNNAMED_SPACE
        })
        .map(|row| row.space_name))
}

fn removed_during_return(member: &member::Model) -> bool {
    member.state == "removed" && member.admitted_at.is_some() && member.removed_at.is_none()
}

pub(super) async fn removed_member_error(
    transaction: &DatabaseTransaction,
    caller: &Caller,
    member: &member::Model,
    (agent, space, sponsor): (String, Option<String>, String),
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
        let shown = space.as_deref().unwrap_or(UNNAMED_SPACE);
        let names = (agent.as_str(), sponsor.as_str(), action, shown);
        let target = (member.space_id, member.return_needs_ok);
        match Box::pin(way_back(transaction, caller, target, names)).await {
            Ok(Some(sentence)) => SpaceAccessError::SponsorRemoved(sentence),
            Ok(None) => SpaceAccessError::SponsorRemoved(ask_a_lead(names)),
            Err(error) => error,
        }
    } else {
        SpaceAccessError::AgentDisconnected {
            agent,
            space: space.unwrap_or_default(),
            removed_by: member
                .removed_actor_name
                .clone()
                .filter(|_| member.return_needs_ok),
        }
    }
}

// A held or archived space takes no one back, and a sponsor who is out learns neither.
fn ask_a_lead((agent, sponsor, departed, space): (&str, &str, &str, &str)) -> String {
    format!(
        "{sponsor} {departed} {space}. {agent} can't work there now; ask an owner or admin of {space} about adding {sponsor} back."
    )
}

fn departure_sentence(row: &agent_departure_notice::Model, space: &str) -> String {
    let (agent, sponsor) = (&row.agent_name, &row.sponsor_name);
    match row.cause.as_str() {
        "space_archived" => format!(
            "{agent} isn't in {space} since it was archived. To join, paste its join prompt again."
        ),
        "sponsor_left" => ask_a_lead((agent, sponsor, "left", space)),
        "sponsor_removed" => ask_a_lead((agent, sponsor, "was removed from", space)),
        "agent_removed" if row.actor_name.is_some() => SpaceAccessError::AgentDisconnected {
            agent: agent.clone(),
            space: space.to_owned(),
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
