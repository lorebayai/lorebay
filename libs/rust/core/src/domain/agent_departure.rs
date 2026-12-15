use lorebay_http::{Claim, KeyedWrite, RecordedOutcome, claim_write};
use std::collections::{BTreeMap, BTreeSet};
use std::slice::from_ref;

use sea_orm::{DatabaseTransaction, Set};
use serde::Serialize;
use typed_builder::TypedBuilder;

use super::agent_members::AgentMembershipError;
use super::space_access::tenant_space;
use super::stored::{require_stored_id, stored_id, stored_time};
use crate::entity::{member, space_person_request, space_task};
use crate::operation::{OperationAccess, object_refs};
use crate::repository::{
    KnowledgeProposalRepository, KnowledgeRepository, MemberRepository, PersonRepository,
    PersonRequestRepository, SpaceRepository, TaskRepository,
};
use crate::{Caller, SpaceAccessError, Write};

#[derive(Clone, Debug, Default, Serialize, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct AgentDeparture {
    pub spaces: u64,
    pub working_tasks: u64,
    pub planned_assignments: u64,
    pub requests: u64,
}

#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct AgentDepartureInput {
    pub agent_id: String,
    pub space_id: Option<String>,
    pub cause: String,
    pub actor_id: Option<String>,
    pub now: i64,
    pub membership: AgentMembershipEffect,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum AgentMembershipEffect {
    Keep,
    Remove,
}

#[derive(Clone, Debug, Serialize, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct AgentRemoval {
    pub outcome: String,
    pub agent: crate::AgentIdentity,
    pub space: super::SpaceIdentity,
    pub effects: AgentDeparture,
}

/// Resolves a person's removal space through membership or a matching sponsored agent.
pub async fn read_agent_removal_space(
    state: &crate::LibraryState,
    caller: &Caller,
    space: &str,
    agent: &str,
    sponsor: Option<&str>,
) -> Result<crate::SpaceReference, AgentMembershipError> {
    state
        .run_read(
            caller,
            crate::WriteOperation::RemoveAgent,
            crate::CallTarget::Space(space),
            async |handle| {
                caller.person()?;
                let access = super::space_access::check_space(
                    OperationAccess::Read(handle),
                    caller,
                    space,
                    super::space_access::READ_ROLES,
                )
                .await;
                match access {
                    Ok(authorized) => {
                        return Ok(crate::SpaceReference {
                            id: authorized.space.id.to_string(),
                        });
                    }
                    Err(SpaceAccessError::NotFound)
                        if sponsor.is_some()
                            && state
                                .permissions(handle.transaction(), caller)
                                .await?
                                .iter()
                                .any(|permission| permission == "manage_agents") => {}
                    Err(error) => return Err(error.into()),
                }
                let resolved = crate::resolve_space(handle.transaction(), caller, space).await?;
                let agent = stored_id(agent).ok_or(SpaceAccessError::NotFound)?;
                let member = MemberRepository::builder()
                    .connection(handle.transaction())
                    .build()
                    .by_agent(require_stored_id(&resolved.id)?, agent)
                    .await?
                    .ok_or(SpaceAccessError::NotFound)?;
                authorize_removal_replay(state, handle, caller, (&resolved.id, &member, sponsor))
                    .await?;
                Ok(resolved)
            },
        )
        .await
}

pub async fn preview_agent_departure(
    transaction: &DatabaseTransaction,
    tenant: &str,
    input: &AgentDepartureInput,
) -> Result<AgentDeparture, AgentMembershipError> {
    Ok(departure_rows(transaction, tenant, input).await?.counts())
}

pub async fn end_agent_work(
    write: &mut Write<'_>,
    tenant: &str,
    input: &AgentDepartureInput,
) -> Result<AgentDeparture, AgentMembershipError> {
    let mut rows = locked_departure_rows(write.transaction(), tenant, input).await?;
    let now = super::request_decide::database_now(write.transaction()).await?;
    for row in &mut rows.requests {
        super::request_decide::settle_or_take_back(
            write,
            row,
            now,
            super::request_decide::HoldAction::TakeBack,
        )
        .await
        .map_err(anyhow::Error::from)?;
    }
    rows.requests.retain(|row| row.status == "pending");
    let counts = rows.counts();
    end_tasks(write.transaction(), &rows.tasks, input).await?;
    let requests = rows.requests.iter().map(|row| row.id).collect::<Vec<_>>();
    let actor = input
        .actor_id
        .as_deref()
        .map(require_stored_id)
        .transpose()?;
    let proposals = KnowledgeProposalRepository::builder()
        .connection(write.transaction())
        .build()
        .children(&requests)
        .await?;
    let unpublished = proposals
        .into_iter()
        .filter(|(proposal, _)| proposal.status == "pending" && proposal.action == "create")
        .map(|(proposal, _)| proposal.knowledge_id)
        .collect::<BTreeSet<_>>();
    KnowledgeRepository::builder()
        .connection(write.transaction())
        .build()
        .release_unpublished(&unpublished.into_iter().collect::<Vec<_>>(), input.now)
        .await?;
    KnowledgeProposalRepository::builder()
        .connection(write.transaction())
        .build()
        .withdraw_requests(&requests, actor, input.now)
        .await?;
    PersonRequestRepository::builder()
        .connection(write.transaction())
        .build()
        .withdraw(&requests, actor, input.now, &input.cause)
        .await?;
    end_memberships(write, tenant, input, &rows.members).await?;
    Ok(counts)
}

pub(crate) async fn depart_sponsored_agents(
    write: &mut Write<'_>,
    tenant: &str,
    person: &str,
    (space, membership): (Option<uuid::Uuid>, AgentMembershipEffect),
    cause: &str,
) -> anyhow::Result<()> {
    let spaces = SpaceRepository::builder()
        .connection(write.transaction())
        .build()
        .in_tenant(tenant)
        .await?
        .into_iter()
        .map(|row| row.id)
        .filter(|id| space.is_none_or(|space| space == *id))
        .collect::<Vec<_>>();
    let mut members = MemberRepository::builder()
        .connection(write.transaction())
        .build()
        .agents_in_spaces(&spaces)
        .await?;
    members.retain(|row| row.account_id.to_string() == person);
    let agents = members
        .iter()
        .filter(|row| row.state != "removed")
        .filter_map(|row| row.agent_id)
        .collect::<BTreeSet<_>>()
        .into_iter()
        .collect::<Vec<_>>();
    MemberRepository::builder()
        .connection(write.transaction())
        .build()
        .lock_spaces(
            &members
                .iter()
                .map(|row| row.space_id)
                .collect::<BTreeSet<_>>()
                .into_iter()
                .collect::<Vec<_>>(),
        )
        .await?;
    let member_ids = if membership == AgentMembershipEffect::Remove {
        members.iter().map(|row| row.id).collect::<Vec<_>>()
    } else {
        Vec::new()
    };
    lock_sponsor_work(write.transaction(), &spaces, &agents, &member_ids, person).await?;
    let actor_id = write.caller().map(|caller| caller.person_id.clone());
    let now = super::time::now_millis()?;
    for agent in agents {
        end_agent_work(
            write,
            tenant,
            &AgentDepartureInput {
                agent_id: agent.to_string(),
                space_id: space.map(|id| id.to_string()),
                cause: cause.into(),
                actor_id: actor_id.clone(),
                now,
                membership,
            },
        )
        .await?;
    }
    Ok(())
}

pub async fn remove_agent(
    state: &crate::LibraryState,
    caller: &Caller,
    space: &str,
    agent: &str,
    confirm: bool,
) -> Result<AgentRemoval, AgentMembershipError> {
    remove_agent_for_sponsor(
        state,
        caller,
        space,
        RemoveAgentInput::builder()
            .agent(agent)
            .confirm(confirm)
            .build(),
    )
    .await
}

#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct RemoveAgentInput {
    pub agent: String,
    #[builder(default = None)]
    pub sponsor: Option<String>,
    pub confirm: bool,
}

enum RemoveAgentStep {
    Failed(AgentMembershipError),
    RefreshRole(Option<crate::OrgRole>),
    Repeated,
}

impl From<anyhow::Error> for RemoveAgentStep {
    fn from(error: anyhow::Error) -> Self {
        Self::Failed(error.into())
    }
}

impl From<sea_orm::DbErr> for RemoveAgentStep {
    fn from(error: sea_orm::DbErr) -> Self {
        Self::Failed(error.into())
    }
}

impl From<crate::CallerError> for RemoveAgentStep {
    fn from(error: crate::CallerError) -> Self {
        Self::Failed(AgentMembershipError::Caller(error))
    }
}

impl From<SpaceAccessError> for RemoveAgentStep {
    fn from(error: SpaceAccessError) -> Self {
        Self::Failed(AgentMembershipError::Space(error))
    }
}

impl From<AgentMembershipError> for RemoveAgentStep {
    fn from(error: AgentMembershipError) -> Self {
        Self::Failed(error)
    }
}

pub async fn remove_agent_for_sponsor(
    state: &crate::LibraryState,
    caller: &Caller,
    space: &str,
    input: RemoveAgentInput,
) -> Result<AgentRemoval, AgentMembershipError> {
    remove_agent_for_sponsor_keyed(state, caller, space, input, None).await
}

pub async fn remove_agent_for_sponsor_keyed(
    state: &crate::LibraryState,
    caller: &Caller,
    space: &str,
    input: RemoveAgentInput,
    keyed: Option<&KeyedWrite>,
) -> Result<AgentRemoval, AgentMembershipError> {
    let mut current_caller = caller.clone();
    loop {
        match try_remove_agent_for_sponsor(state, &current_caller, space, &input, keyed).await {
            Ok(removal) => return Ok(removal),
            Err(RemoveAgentStep::Repeated) => {
                return replay_agent_removal(state, &current_caller, space, &input).await;
            }
            Err(RemoveAgentStep::RefreshRole(role)) => current_caller.org_role = role,
            Err(RemoveAgentStep::Failed(error)) => return Err(error),
        }
    }
}

async fn try_remove_agent_for_sponsor(
    state: &crate::LibraryState,
    caller: &Caller,
    space: &str,
    input: &RemoveAgentInput,
    keyed: Option<&KeyedWrite>,
) -> Result<AgentRemoval, RemoveAgentStep> {
    state
        .run_write(async |write| {
            let run = match keyed {
                Some(keyed) => match claim_write(write.transaction(), keyed)
                    .await
                    .map_err(AgentMembershipError::from)?
                {
                    Claim::Fresh(run) => Some(run),
                    Claim::Recorded(_) => return Err(RemoveAgentStep::Repeated),
                },
                None => None,
            };
            let result = remove_agent_in(write, caller, space, input).await?;
            if let Some(run) = run {
                run.record(
                    write.transaction(),
                    &RecordedOutcome::builder()
                        .status(200_u16)
                        .result_ids([
                            require_stored_id(&result.space.id)?,
                            require_stored_id(&result.agent.id)?,
                        ])
                        .build(),
                )
                .await
                .map_err(AgentMembershipError::from)?;
            }
            Ok(result)
        })
        .await
}

async fn remove_agent_in(
    write: &mut Write<'_>,
    caller: &Caller,
    space: &str,
    input: &RemoveAgentInput,
) -> Result<AgentRemoval, RemoveAgentStep> {
    let agent = input.agent.as_str();
    let confirm = input.confirm;
    write
        .begin_operation(
            caller,
            crate::WriteOperation::RemoveAgent,
            crate::CallTarget::Space(space),
        )
        .await??;
    caller.person()?;
    let (space, member) =
        locked_removal_target(write, caller, space, agent, input.sponsor.as_deref()).await?;
    let departure = AgentDepartureInput {
        agent_id: agent.into(),
        space_id: Some(space.id.clone()),
        cause: "agent_removed".into(),
        membership: AgentMembershipEffect::Remove,
        actor_id: Some(caller.person_id.clone()),
        now: super::time::now_millis()?,
    };
    let effects = if confirm && member.state != "removed" {
        let effects = end_agent_work(write, &caller.tenant_id, &departure).await?;
        write.record_metadata(
            crate::WriteOperation::RemoveAgent,
            &caller.tenant_id,
            vec![object_refs(
                "agent",
                require_stored_id(agent)?,
                Some(require_stored_id(&space.id)?),
            )],
            BTreeMap::from([
                ("cause".into(), serde_json::json!(departure.cause)),
                (
                    "effects".into(),
                    serde_json::to_value(&effects).map_err(anyhow::Error::from)?,
                ),
            ]),
        );
        effects
    } else {
        write.finish_without_record();
        preview_agent_departure(write.transaction(), &caller.tenant_id, &departure).await?
    };
    Ok(AgentRemoval {
        outcome: if confirm { "done" } else { "preview" }.into(),
        agent: crate::AgentIdentity {
            id: agent.into(),
            name: member.agent_name.ok_or(AgentMembershipError::NotFound)?,
        },
        space,
        effects,
    })
}

#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
struct DepartureRows {
    members: Vec<member::Model>,
    tasks: Vec<space_task::Model>,
    requests: Vec<space_person_request::Model>,
}

impl DepartureRows {
    fn counts(&self) -> AgentDeparture {
        AgentDeparture {
            spaces: self
                .members
                .iter()
                .filter(|row| row.state != "removed")
                .count() as u64,
            working_tasks: self
                .tasks
                .iter()
                .filter(|row| row.state != "planned")
                .count() as u64,
            planned_assignments: self
                .tasks
                .iter()
                .filter(|row| row.state == "planned")
                .count() as u64,
            requests: self.requests.len() as u64,
        }
    }
}

async fn locked_departure_rows(
    transaction: &DatabaseTransaction,
    tenant: &str,
    input: &AgentDepartureInput,
) -> Result<DepartureRows, AgentMembershipError> {
    let discovered = departure_rows(transaction, tenant, input).await?;
    MemberRepository::builder()
        .connection(transaction)
        .build()
        .lock_spaces(
            &discovered
                .members
                .iter()
                .map(|row| row.space_id)
                .collect::<Vec<_>>(),
        )
        .await?;
    let after_members = departure_rows(transaction, tenant, input).await?;
    TaskRepository::builder()
        .connection(transaction)
        .build()
        .lock_ids(
            &after_members
                .tasks
                .iter()
                .map(|row| row.id)
                .collect::<Vec<_>>(),
        )
        .await?;
    let after_tasks = departure_rows(transaction, tenant, input).await?;
    PersonRequestRepository::builder()
        .connection(transaction)
        .build()
        .locked_ids(
            &after_tasks
                .requests
                .iter()
                .map(|row| row.id)
                .collect::<Vec<_>>(),
        )
        .await?;
    departure_rows(transaction, tenant, input).await
}

async fn end_tasks(
    transaction: &DatabaseTransaction,
    tasks: &[space_task::Model],
    input: &AgentDepartureInput,
) -> Result<(), AgentMembershipError> {
    let now = stored_time(input.now)?;
    for working in [false, true] {
        let ids = tasks
            .iter()
            .filter(|task| (task.state != "planned") == working)
            .map(|task| task.id)
            .collect::<Vec<_>>();
        if ids.is_empty() {
            continue;
        }
        let mut model = space_task::ActiveModel {
            holder: Set(None),
            waiting_request_id: Set(None),
            state_changed_by: Set(input
                .actor_id
                .as_deref()
                .map(require_stored_id)
                .transpose()?),
            state_changed_agent_id: Set(None),
            state_changed_at: Set(now),
            last_activity_at: Set(now),
            ..Default::default()
        };
        if working {
            model.state = Set("canceled".into());
            model.state_reason = Set(Some(input.cause.clone()));
            model.ended_at = Set(Some(now));
        } else {
            model.agent_id = Set(None);
        }
        TaskRepository::builder()
            .connection(transaction)
            .build()
            .update_ids(&ids, model)
            .await?;
    }
    Ok(())
}

async fn departure_rows(
    transaction: &DatabaseTransaction,
    tenant: &str,
    input: &AgentDepartureInput,
) -> Result<DepartureRows, AgentMembershipError> {
    let spaces = SpaceRepository::builder()
        .connection(transaction)
        .build()
        .in_tenant(tenant)
        .await?
        .into_iter()
        .map(|row| row.id)
        .filter(|id| {
            input
                .space_id
                .as_ref()
                .is_none_or(|space| id.to_string() == *space)
        })
        .collect::<Vec<_>>();
    let agent = require_stored_id(&input.agent_id)?;
    let members = MemberRepository::builder()
        .connection(transaction)
        .build()
        .agent_memberships(agent, &spaces)
        .await?;
    let tasks = TaskRepository::builder()
        .connection(transaction)
        .build()
        .open_for_agents(&[agent], &spaces)
        .await?;
    let member_ids = if input.membership == AgentMembershipEffect::Remove {
        members.iter().map(|row| row.id).collect::<Vec<_>>()
    } else {
        Vec::new()
    };
    let requests = PersonRequestRepository::builder()
        .connection(transaction)
        .build()
        .pending_for_departure(
            &tasks.iter().map(|row| row.id).collect::<Vec<_>>(),
            &member_ids,
            &[agent],
            &spaces,
        )
        .await?;
    Ok(DepartureRows {
        members,
        tasks,
        requests,
    })
}

async fn lock_sponsor_work(
    transaction: &DatabaseTransaction,
    spaces: &[uuid::Uuid],
    agents: &[uuid::Uuid],
    member_ids: &[uuid::Uuid],
    person: &str,
) -> anyhow::Result<()> {
    let tasks = TaskRepository::builder()
        .connection(transaction)
        .build()
        .open_for_agents(agents, spaces)
        .await?;
    let waiting = PersonRequestRepository::builder()
        .connection(transaction)
        .build()
        .pending_waiting_on(spaces, require_stored_id(person)?)
        .await?;
    let task_ids = tasks
        .iter()
        .map(|row| row.id)
        .chain(waiting.iter().filter_map(|row| row.from_task_id))
        .collect::<BTreeSet<_>>()
        .into_iter()
        .collect::<Vec<_>>();
    TaskRepository::builder()
        .connection(transaction)
        .build()
        .lock_ids(&task_ids)
        .await?;
    let requests = PersonRequestRepository::builder()
        .connection(transaction)
        .build()
        .pending_for_departure(
            &tasks.iter().map(|row| row.id).collect::<Vec<_>>(),
            member_ids,
            agents,
            spaces,
        )
        .await?;
    PersonRequestRepository::builder()
        .connection(transaction)
        .build()
        .locked_ids(
            &requests
                .iter()
                .chain(&waiting)
                .map(|row| row.id)
                .collect::<BTreeSet<_>>()
                .into_iter()
                .collect::<Vec<_>>(),
        )
        .await?;
    Ok(())
}

async fn locked_removal_target(
    write: &Write<'_>,
    caller: &Caller,
    space: &str,
    agent: &str,
    sponsor: Option<&str>,
) -> Result<(super::SpaceIdentity, member::Model), RemoveAgentStep> {
    if let Some(sponsor) = sponsor {
        return locked_sponsored_removal(write, caller, space, agent, sponsor).await;
    }
    let discovered = super::space_access::check_space(
        write.access(),
        caller,
        space,
        super::space_access::READ_ROLES,
    )
    .await?;
    let agent_id = stored_id(agent).ok_or(AgentMembershipError::NotFound)?;
    let member = lock_agent_space_member(
        write.transaction(),
        &caller.tenant_id,
        discovered.space.id,
        agent_id,
    )
    .await?;
    let locked_space_id = discovered.space.id.to_string();
    let authorized = super::space_access::check_space(
        write.access(),
        caller,
        &locked_space_id,
        super::space_access::READ_ROLES,
    )
    .await?;
    let member = member.ok_or(AgentMembershipError::NotFound)?;
    if member.account_id.to_string() != caller.person_id
        && !matches!(
            authorized.role,
            super::SpaceRole::Admin | super::SpaceRole::Owner
        )
    {
        return Err(AgentMembershipError::from(crate::SpaceAccessError::PermissionRequired).into());
    }
    Ok((authorized.into(), member))
}

async fn lock_agent_space_member(
    transaction: &DatabaseTransaction,
    tenant_id: &str,
    space_id: uuid::Uuid,
    agent_id: uuid::Uuid,
) -> Result<Option<member::Model>, AgentMembershipError> {
    let repo = MemberRepository::builder().connection(transaction).build();
    let Some(preview) = repo.by_agent(space_id, agent_id).await? else {
        return Ok(None);
    };
    PersonRepository::builder()
        .connection(transaction)
        .build()
        .lock_by_id(tenant_id, &preview.account_id.to_string())
        .await?;
    SpaceRepository::builder()
        .connection(transaction)
        .build()
        .lock_by_id(&space_id.to_string())
        .await?
        .ok_or(AgentMembershipError::NotFound)?;
    repo.lock_space(&space_id.to_string()).await?;
    Ok(repo
        .by_agent(space_id, agent_id)
        .await?
        .filter(|row| row.account_id == preview.account_id))
}

async fn refresh_locked_caller(
    write: &Write<'_>,
    caller: &Caller,
) -> Result<Caller, AgentMembershipError> {
    write
        .state()
        .refresh_caller(write.transaction(), caller)
        .await
        .map_err(|error| match error.downcast::<crate::CallerError>() {
            Ok(caller_error) => AgentMembershipError::Caller(caller_error),
            Err(error) => match error.downcast::<crate::TenantError>() {
                Ok(tenant_error) => AgentMembershipError::Space(tenant_error.into()),
                Err(error) => AgentMembershipError::Internal(error),
            },
        })?
        .ok_or(AgentMembershipError::Space(
            SpaceAccessError::PermissionRequired,
        ))
}

async fn locked_sponsored_removal(
    write: &Write<'_>,
    caller: &Caller,
    space: &str,
    agent: &str,
    sponsor: &str,
) -> Result<(super::SpaceIdentity, member::Model), RemoveAgentStep> {
    let agent = stored_id(agent).ok_or(AgentMembershipError::NotFound)?;
    // Refresh and lock the actor's org link before space_person/space/member locks.
    let fresh_caller = refresh_locked_caller(write, caller).await?;
    if fresh_caller.org_role != caller.org_role {
        return Err(RemoveAgentStep::RefreshRole(fresh_caller.org_role));
    }
    write
        .access()
        .handle()
        .check_live_tenant(&fresh_caller.tenant_id)
        .await
        .map_err(SpaceAccessError::from)?;
    let (space, _) =
        super::space_access::tenant_space(write.transaction(), &fresh_caller, space).await?;
    write.access().check_space(&space.id.to_string())?;
    let member = lock_agent_space_member(
        write.transaction(),
        &fresh_caller.tenant_id,
        space.id,
        agent,
    )
    .await?
    .ok_or(AgentMembershipError::NotFound)?;
    let person = crate::person_by_id(
        write.transaction(),
        &fresh_caller.tenant_id,
        &member.account_id.to_string(),
    )
    .await
    .map_err(anyhow::Error::from)?
    .ok_or(AgentMembershipError::NotFound)?;
    if sponsor != person.id && sponsor != person.username {
        return Err(AgentMembershipError::NotFound.into());
    }
    require_sponsored_removal_permission(write, &fresh_caller, &member, person.name, &space.name)
        .await?;
    Ok((
        super::spaces::space_identity(write.transaction(), &space.id.to_string()).await?,
        member,
    ))
}

async fn require_sponsored_removal_permission(
    write: &Write<'_>,
    caller: &Caller,
    member: &member::Model,
    sponsor: String,
    space: &str,
) -> Result<(), AgentMembershipError> {
    if write
        .state()
        .permissions(write.transaction(), caller)
        .await?
        .iter()
        .any(|permission| permission == "manage_agents")
    {
        return Ok(());
    }
    let sentence =
        sponsored_removal_words(write, caller, member, sponsor, space.to_owned()).await?;
    Err(crate::CallerError::Refused(
        crate::Refusal::builder()
            .kind(crate::RefusalKind::Rule)
            .code("access.role_not_allowed")
            .sentence(sentence)
            .build(),
    )
    .into())
}

async fn sponsored_removal_words(
    write: &Write<'_>,
    caller: &Caller,
    member: &member::Model,
    sponsor: String,
    space: String,
) -> anyhow::Result<String> {
    let tenant = crate::tenants_by_id(write.transaction(), from_ref(&caller.tenant_id))
        .await?
        .remove(&caller.tenant_id)
        .ok_or_else(|| anyhow::anyhow!("Missing removal tenant"))?;
    Ok(write.state().settings().server_words.render(
        crate::ServerWordPlace::SponsorOnlyAgentControl,
        &crate::ServerWordsInput::builder()
            .agent(member.agent_name.clone().unwrap_or_default())
            .sponsor(sponsor)
            .tenant(tenant.name)
            .space(Some(space))
            .action("remove")
            .build(),
    ))
}

async fn end_memberships(
    write: &Write<'_>,
    tenant: &str,
    input: &AgentDepartureInput,
    members: &[member::Model],
) -> Result<(), AgentMembershipError> {
    if input.membership == AgentMembershipEffect::Remove {
        let actor_name = if let Some(actor) = input.actor_id.as_deref() {
            crate::person_by_id(write.transaction(), tenant, actor)
                .await
                .map_err(anyhow::Error::from)?
                .map(|person| person.name)
        } else {
            None
        };
        let removed_cause = match input.cause.as_str() {
            "sponsor_left" => "sponsor_left",
            "sponsor_removed" => "sponsor_removed",
            _ => "agent_removed",
        };
        MemberRepository::builder()
            .connection(write.transaction())
            .build()
            .end_agents_with_cause(
                &members.iter().map(|row| row.id).collect::<Vec<_>>(),
                removed_cause,
                actor_name,
                input.now,
            )
            .await?;
        if matches!(
            input.cause.as_str(),
            "agent_removed" | "sponsor_left" | "sponsor_removed"
        ) {
            super::agent_departure_notice::remember_departure(
                write.transaction(),
                tenant,
                input,
                members,
            )
            .await?;
        }
    }
    Ok(())
}

async fn replay_agent_removal(
    state: &crate::LibraryState,
    caller: &Caller,
    space: &str,
    input: &RemoveAgentInput,
) -> Result<AgentRemoval, AgentMembershipError> {
    state
        .run_read(
            caller,
            crate::WriteOperation::RemoveAgent,
            crate::CallTarget::Space(space),
            async |handle| {
                caller.person()?;
                handle
                    .check_live_tenant(&caller.tenant_id)
                    .await
                    .map_err(SpaceAccessError::from)?;
                let (space, _) = tenant_space(handle.transaction(), caller, space).await?;
                let member = MemberRepository::builder()
                    .connection(handle.transaction())
                    .build()
                    .by_agent(space.id, require_stored_id(&input.agent)?)
                    .await?
                    .ok_or(AgentMembershipError::NotFound)?;
                authorize_removal_replay(
                    state,
                    handle,
                    caller,
                    (&space.id.to_string(), &member, input.sponsor.as_deref()),
                )
                .await?;
                let effects = if input.confirm {
                    AgentDeparture::default()
                } else {
                    preview_agent_departure(
                        handle.transaction(),
                        &caller.tenant_id,
                        &AgentDepartureInput::builder()
                            .agent_id(&input.agent)
                            .space_id(Some(space.id.to_string()))
                            .cause("agent_removed")
                            .actor_id(Some(caller.person_id.clone()))
                            .now(super::time::now_millis()?)
                            .membership(AgentMembershipEffect::Remove)
                            .build(),
                    )
                    .await?
                };
                Ok(AgentRemoval {
                    outcome: if input.confirm { "done" } else { "preview" }.into(),
                    agent: crate::AgentIdentity {
                        id: input.agent.clone(),
                        name: member.agent_name.ok_or(AgentMembershipError::NotFound)?,
                    },
                    space: super::spaces::space_identity(
                        handle.transaction(),
                        &space.id.to_string(),
                    )
                    .await?,
                    effects,
                })
            },
        )
        .await
}

async fn authorize_removal_replay(
    state: &crate::LibraryState,
    handle: crate::OperationHandle<'_>,
    caller: &Caller,
    (space, member, sponsor): (&str, &member::Model, Option<&str>),
) -> Result<(), AgentMembershipError> {
    if let Some(sponsor) = sponsor {
        let person = crate::person_by_id(
            handle.transaction(),
            &caller.tenant_id,
            &member.account_id.to_string(),
        )
        .await
        .map_err(anyhow::Error::from)?
        .ok_or(AgentMembershipError::NotFound)?;
        if sponsor != person.id && sponsor != person.username {
            return Err(AgentMembershipError::NotFound);
        }
        if !state
            .permissions(handle.transaction(), caller)
            .await?
            .iter()
            .any(|permission| permission == "manage_agents")
        {
            return Err(SpaceAccessError::PermissionRequired.into());
        }
    } else {
        let authorized = super::space_access::check_space(
            OperationAccess::Read(handle),
            caller,
            space,
            super::space_access::READ_ROLES,
        )
        .await?;
        if member.account_id.to_string() != caller.person_id
            && !matches!(
                authorized.role,
                super::SpaceRole::Owner | super::SpaceRole::Admin
            )
        {
            return Err(SpaceAccessError::PermissionRequired.into());
        }
    }
    Ok(())
}
