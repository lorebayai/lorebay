use std::collections::{HashMap, HashSet};

use sea_orm::{DatabaseTransaction, DbErr};
use thiserror::Error;
use typed_builder::TypedBuilder;
use uuid::Uuid;

use super::id::encode_task_id;
use super::key::{KeyKind, format_key};
use super::reject_nul;
use super::space_access::SpaceRole;
use super::stored::{require_stored_id, stored_id, wire_time};
use crate::entity::{member, space_person_request, space_task};
use crate::repository::{
    MemberRepository, PersonRepository, PersonRequestRepository, SpaceRepository,
    SpaceSlugRepository, TaskRepository,
};
use crate::{CallTarget, Caller, CallerError, LibraryState, TenantError};

/// Failure while loading Core facts and resolving filters for `list_agents`.
#[derive(Debug, Error)]
#[non_exhaustive]
pub enum AgentListError {
    #[error(transparent)]
    Caller(#[from] CallerError),
    #[error(transparent)]
    Database(#[from] DbErr),
    #[error(transparent)]
    Internal(#[from] anyhow::Error),
    #[error("{detail}")]
    InvalidFilter { field: &'static str, detail: String },
    #[error(transparent)]
    Tenant(#[from] TenantError),
}

/// Inputs for Core's batched `list_agents` facts read.
#[derive(Clone, Debug, Default, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct AgentListFactsRequest {
    pub agent_ids: Vec<Uuid>,
    pub sponsor_ids: Vec<Uuid>,
    pub sponsor_filter: Option<String>,
    pub space_filters: Vec<String>,
}

/// One reader-visible active space membership of an agent.
#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct AgentSpaceMembership {
    pub id: String,
    pub slug: String,
    pub name: String,
    pub role: SpaceRole,
}

/// Reader-visible details of an agent's active `working` or `waiting` task.
#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct AgentCurrentTaskFacts {
    pub task_id: String,
    pub key: String,
    pub space_id: String,
    pub space_slug: String,
    pub space_name: String,
}

/// Per-agent space visibility and `reads_only` facts.
#[derive(Clone, Debug, Default, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct AgentSpacesSummary {
    pub visible: Vec<AgentSpaceMembership>,
    pub visible_ids: Vec<Uuid>,
    pub private_count: u64,
    pub reads_only: bool,
}

impl AgentSpacesSummary {
    pub fn has_active(&self) -> bool {
        !self.visible.is_empty() || self.private_count > 0
    }
}

/// Per-agent active and ended task facts.
#[derive(Clone, Debug, Default, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct AgentTaskSummary {
    pub current: Option<AgentCurrentTaskFacts>,
    pub active: bool,
    pub latest_failed: bool,
    pub last_ended_at: Option<i64>,
}

/// Core facts derived for one candidate agent.
#[derive(Clone, Debug, Default, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct AgentListItemFacts {
    pub spaces: AgentSpacesSummary,
    pub tasks: AgentTaskSummary,
    pub pending_join_approval: bool,
    pub waiting_on_you: bool,
    pub waiting_on: bool,
}

/// Batched Core facts and resolved filters for `list_agents`.
#[derive(Clone, Debug, Default, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct AgentListFacts {
    pub agents: HashMap<Uuid, AgentListItemFacts>,
    pub sponsors: HashMap<Uuid, String>,
    pub resolved_sponsor: Option<Uuid>,
    pub resolved_space_ids: Vec<Uuid>,
}

#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
struct SpaceCatalog {
    ids: Vec<Uuid>,
    meta: HashMap<Uuid, (String, String)>,
    reader_id: Uuid,
    reader_ids: HashSet<Uuid>,
}

/// Runs `list_agents` caller policy once, prepares candidate inputs inside that read transaction, and loads Core facts.
pub async fn load_agent_list_facts<T, E>(
    state: &LibraryState,
    caller: &Caller,
    prepare: impl AsyncFnOnce(&DatabaseTransaction) -> Result<(T, AgentListFactsRequest), E>,
) -> Result<(T, AgentListFacts), E>
where
    E: From<AgentListError> + From<CallerError> + From<anyhow::Error>,
{
    state
        .run_read(caller, "list_agents", CallTarget::None, async |handle| {
            handle
                .check_live_tenant(&caller.tenant_id)
                .await
                .map_err(AgentListError::from)?;
            let tx = handle.transaction();
            let (prepared, request) = prepare(tx).await?;
            let facts = load_facts_in_tx(tx, caller, request).await?;
            Ok((prepared, facts))
        })
        .await
}

pub(super) async fn load_facts_in_tx(
    tx: &DatabaseTransaction,
    caller: &Caller,
    request: AgentListFactsRequest,
) -> Result<AgentListFacts, AgentListError> {
    let reader_person_id = require_stored_id(caller.person_id())?;
    let catalog = load_space_catalog(tx, caller, reader_person_id).await?;
    let resolved_sponsor =
        resolve_sponsor_filter(tx, &caller.tenant_id, request.sponsor_filter.as_deref()).await?;
    let resolved_space_ids = resolve_space_filters(
        tx,
        &caller.tenant_id,
        &catalog.reader_ids,
        &request.space_filters,
    )
    .await?;
    let sponsors = load_sponsor_names(tx, &caller.tenant_id, &request.sponsor_ids).await?;
    let agents = if request.agent_ids.is_empty() || catalog.ids.is_empty() {
        HashMap::new()
    } else {
        collect_agent_facts(tx, &catalog, &request.agent_ids).await?
    };
    Ok(AgentListFacts {
        agents,
        sponsors,
        resolved_sponsor,
        resolved_space_ids,
    })
}

async fn load_space_catalog(
    tx: &DatabaseTransaction,
    caller: &Caller,
    reader_id: Uuid,
) -> Result<SpaceCatalog, AgentListError> {
    let spaces = SpaceRepository::builder()
        .connection(tx)
        .build()
        .in_tenant(&caller.tenant_id)
        .await?;
    let ids: Vec<Uuid> = spaces.iter().map(|space| space.id).collect();
    let slugs = SpaceSlugRepository::builder()
        .connection(tx)
        .build()
        .current_of(&ids)
        .await?;
    let slug_by_space: HashMap<Uuid, String> = slugs
        .into_iter()
        .map(|row| (row.space_id, row.slug))
        .collect();
    let meta: HashMap<Uuid, (String, String)> = spaces
        .into_iter()
        .map(|space| {
            let slug = slug_by_space.get(&space.id).cloned().unwrap_or_default();
            (space.id, (slug, space.name))
        })
        .collect();
    let reader_members = MemberRepository::builder()
        .connection(tx)
        .build()
        .by_spaces_and_account(&ids, caller.person_id())
        .await?;
    let reader_ids = reader_members.into_iter().map(|row| row.space_id).collect();
    Ok(SpaceCatalog {
        ids,
        meta,
        reader_id,
        reader_ids,
    })
}

async fn resolve_sponsor_filter(
    tx: &DatabaseTransaction,
    tenant_id: &str,
    sponsor_filter: Option<&str>,
) -> Result<Option<Uuid>, AgentListError> {
    let Some(raw) = sponsor_filter else {
        return Ok(None);
    };
    reject_nul(raw, || {
        invalid_filter("sponsor", "Choose a person in this namespace.")
    })?;
    let repo = PersonRepository::builder().connection(tx).build();
    let person = match repo.by_id(tenant_id, raw).await? {
        Some(person) => Some(person),
        None => repo.by_username(tenant_id, raw).await?,
    };
    let person =
        person.ok_or_else(|| invalid_filter("sponsor", "Choose a person in this namespace."))?;
    Ok(Some(person.id))
}

async fn resolve_space_filters(
    tx: &DatabaseTransaction,
    tenant_id: &str,
    reader_ids: &HashSet<Uuid>,
    tokens: &[String],
) -> Result<Vec<Uuid>, AgentListError> {
    if tokens.is_empty() {
        return Ok(Vec::new());
    }
    for token in tokens {
        reject_nul(token, || {
            invalid_filter("space", "Choose a space you belong to.")
        })?;
    }
    let mut unique_tokens = tokens.to_vec();
    unique_tokens.sort_unstable();
    unique_tokens.dedup();
    let slug_rows = SpaceSlugRepository::builder()
        .connection(tx)
        .build()
        .by_slugs(tenant_id, &unique_tokens)
        .await?;
    let slug_map: HashMap<String, Uuid> = slug_rows
        .into_iter()
        .map(|row| (row.slug, row.space_id))
        .collect();
    let mut resolved = Vec::with_capacity(unique_tokens.len());
    for token in &unique_tokens {
        let space_id = stored_id(token)
            .filter(|id| reader_ids.contains(id))
            .or_else(|| {
                slug_map
                    .get(token)
                    .copied()
                    .filter(|id| reader_ids.contains(id))
            })
            .ok_or_else(|| invalid_filter("space", "Choose a space you belong to."))?;
        resolved.push(space_id);
    }
    resolved.sort_unstable();
    resolved.dedup();
    Ok(resolved)
}

async fn load_sponsor_names(
    tx: &DatabaseTransaction,
    tenant_id: &str,
    sponsor_ids: &[Uuid],
) -> Result<HashMap<Uuid, String>, AgentListError> {
    if sponsor_ids.is_empty() {
        return Ok(HashMap::new());
    }
    let id_strings: Vec<String> = sponsor_ids.iter().map(Uuid::to_string).collect();
    let people = PersonRepository::builder()
        .connection(tx)
        .build()
        .by_ids(tenant_id, &id_strings)
        .await?;
    Ok(people
        .into_iter()
        .map(|person| (person.id, person.name))
        .collect())
}

async fn collect_agent_facts(
    tx: &DatabaseTransaction,
    catalog: &SpaceCatalog,
    agent_ids: &[Uuid],
) -> Result<HashMap<Uuid, AgentListItemFacts>, AgentListError> {
    let mut facts: HashMap<Uuid, AgentListItemFacts> = HashMap::new();
    apply_membership_facts(tx, catalog, agent_ids, &mut facts).await?;
    let waiting_request_ids = apply_task_facts(tx, catalog, agent_ids, &mut facts).await?;
    apply_request_facts(tx, catalog, agent_ids, &waiting_request_ids, &mut facts).await?;
    Ok(facts)
}

async fn apply_membership_facts(
    tx: &DatabaseTransaction,
    catalog: &SpaceCatalog,
    agent_ids: &[Uuid],
    facts: &mut HashMap<Uuid, AgentListItemFacts>,
) -> Result<(), AgentListError> {
    let member_repo = MemberRepository::builder().connection(tx).build();
    let agent_members = member_repo
        .active_for_agents(&catalog.ids, agent_ids)
        .await?;
    let mut sponsor_ids: Vec<Uuid> = agent_members.iter().map(|row| row.account_id).collect();
    sponsor_ids.sort_unstable();
    sponsor_ids.dedup();
    let sponsor_members = member_repo
        .active_sponsors_in_spaces(&catalog.ids, &sponsor_ids)
        .await?;
    let sponsor_roles: HashMap<(Uuid, Uuid), String> = sponsor_members
        .into_iter()
        .map(|row| ((row.space_id, row.account_id), row.role))
        .collect();
    for row in agent_members {
        let Some(agent_id) = row.agent_id else {
            continue;
        };
        let Some(sponsor_role) = sponsor_roles.get(&(row.space_id, row.account_id)) else {
            continue;
        };
        let role = effective_agent_role(&row, sponsor_role)?;
        let entry = facts.entry(agent_id).or_default();
        if catalog.reader_ids.contains(&row.space_id) {
            let (slug, name) = catalog.meta.get(&row.space_id).cloned().unwrap_or_default();
            entry.spaces.visible_ids.push(row.space_id);
            entry.spaces.visible.push(AgentSpaceMembership {
                id: row.space_id.to_string(),
                slug,
                name,
                role,
            });
        } else {
            entry.spaces.private_count += 1;
        }
    }
    for entry in facts.values_mut() {
        entry
            .spaces
            .visible
            .sort_by(|a, b| a.slug.cmp(&b.slug).then_with(|| a.id.cmp(&b.id)));
        entry.spaces.reads_only = !entry.spaces.visible.is_empty()
            && entry
                .spaces
                .visible
                .iter()
                .all(|space| space.role == SpaceRole::Viewer);
    }
    Ok(())
}

fn effective_agent_role(
    row: &member::Model,
    sponsor_role: &str,
) -> Result<SpaceRole, AgentListError> {
    let role = SpaceRole::try_from(row.role.as_str()).map_err(anyhow::Error::from)?;
    Ok(if sponsor_role == "viewer" {
        SpaceRole::Viewer
    } else {
        role.for_agent()
    })
}

async fn apply_task_facts(
    tx: &DatabaseTransaction,
    catalog: &SpaceCatalog,
    agent_ids: &[Uuid],
    facts: &mut HashMap<Uuid, AgentListItemFacts>,
) -> Result<Vec<(Uuid, Uuid)>, AgentListError> {
    let task_repo = TaskRepository::builder().connection(tx).build();
    let agent_set: HashSet<Uuid> = agent_ids.iter().copied().collect();
    let waiting_requests =
        apply_open_tasks(&task_repo, catalog, (agent_ids, &agent_set), facts).await?;
    apply_ended_tasks(&task_repo, catalog, agent_ids, facts).await?;
    Ok(waiting_requests)
}

async fn apply_open_tasks<C: sea_orm::ConnectionTrait>(
    task_repo: &TaskRepository<'_, C>,
    catalog: &SpaceCatalog,
    (agent_ids, agent_set): (&[Uuid], &HashSet<Uuid>),
    facts: &mut HashMap<Uuid, AgentListItemFacts>,
) -> Result<Vec<(Uuid, Uuid)>, AgentListError> {
    let open_tasks = task_repo.open_for_agents(agent_ids, &catalog.ids).await?;
    let mut best_open: HashMap<Uuid, (i64, Uuid, space_task::Model)> = HashMap::new();
    let mut waiting_requests = Vec::new();
    for task in open_tasks {
        if !matches!(task.state.as_str(), "working" | "waiting") {
            continue;
        }
        let Some(owner) = task
            .holder
            .filter(|id| agent_set.contains(id))
            .or_else(|| task.agent_id.filter(|id| agent_set.contains(id)))
        else {
            continue;
        };
        if task.state == "waiting"
            && let Some(request_id) = task.waiting_request_id
        {
            waiting_requests.push((owner, request_id));
        }
        let activity = wire_time(task.last_activity_at);
        let replace = best_open
            .get(&owner)
            .is_none_or(|(prev_at, prev_id, _)| (activity, task.id) > (*prev_at, *prev_id));
        if replace {
            best_open.insert(owner, (activity, task.id, task));
        }
    }
    for (agent_id, (_, _, task)) in best_open {
        let entry = facts.entry(agent_id).or_default();
        entry.tasks.active = true;
        if catalog.reader_ids.contains(&task.space_id) {
            let (slug, name) = catalog
                .meta
                .get(&task.space_id)
                .cloned()
                .unwrap_or_default();
            entry.tasks.current = Some(AgentCurrentTaskFacts {
                task_id: encode_task_id(task.random_id),
                key: format_key(KeyKind::Task, task.number),
                space_id: task.space_id.to_string(),
                space_slug: slug,
                space_name: name,
            });
        }
    }
    Ok(waiting_requests)
}

async fn apply_ended_tasks<C: sea_orm::ConnectionTrait>(
    task_repo: &TaskRepository<'_, C>,
    catalog: &SpaceCatalog,
    agent_ids: &[Uuid],
    facts: &mut HashMap<Uuid, AgentListItemFacts>,
) -> Result<(), AgentListError> {
    let ended_tasks = task_repo.ended_for_agents(agent_ids, &catalog.ids).await?;
    let mut best_ended: HashMap<Uuid, (i64, Uuid, String)> = HashMap::new();
    for (task_id, agent_id, state, ended_at) in ended_tasks {
        let (Some(agent_id), Some(ended_at)) = (agent_id, ended_at) else {
            continue;
        };
        let ended_ms = wire_time(ended_at);
        let replace = best_ended
            .get(&agent_id)
            .is_none_or(|(prev_at, prev_id, _)| (ended_ms, task_id) > (*prev_at, *prev_id));
        if replace {
            best_ended.insert(agent_id, (ended_ms, task_id, state));
        }
    }
    for (agent_id, (ended_ms, _, state)) in best_ended {
        let entry = facts.entry(agent_id).or_default();
        entry.tasks.last_ended_at = Some(ended_ms);
        entry.tasks.latest_failed = state == "failed";
    }
    Ok(())
}

async fn apply_request_facts(
    tx: &DatabaseTransaction,
    catalog: &SpaceCatalog,
    agent_ids: &[Uuid],
    task_waiting_requests: &[(Uuid, Uuid)],
    facts: &mut HashMap<Uuid, AgentListItemFacts>,
) -> Result<(), AgentListError> {
    let mut request_ids: Vec<Uuid> = task_waiting_requests.iter().map(|(_, id)| *id).collect();
    request_ids.sort_unstable();
    request_ids.dedup();
    let pending = PersonRequestRepository::builder()
        .connection(tx)
        .build()
        .pending_for_agents(&catalog.ids, agent_ids, &request_ids)
        .await?;
    let by_id: HashMap<Uuid, &space_person_request::Model> =
        pending.iter().map(|row| (row.id, row)).collect();
    for row in &pending {
        let Some(agent_id) = row.requester_agent_id else {
            continue;
        };
        let entry = facts.entry(agent_id).or_default();
        if row.kind == "agent_join" {
            entry.pending_join_approval = true;
        } else if row.kind == "knowledge"
            && row.waits_on == Some(catalog.reader_id)
            && catalog.reader_ids.contains(&row.space_id)
        {
            entry.waiting_on_you = true;
        }
    }
    for (agent_id, request_id) in task_waiting_requests {
        if let Some(row) = by_id.get(request_id) {
            let entry = facts.entry(*agent_id).or_default();
            if row.waits_on == Some(catalog.reader_id) && catalog.reader_ids.contains(&row.space_id)
            {
                entry.waiting_on_you = true;
            } else if row
                .waits_on
                .is_some_and(|person| person != catalog.reader_id)
            {
                entry.waiting_on = true;
            }
        }
    }
    Ok(())
}

fn invalid_filter(field: &'static str, detail: &str) -> AgentListError {
    AgentListError::InvalidFilter {
        field,
        detail: detail.to_owned(),
    }
}
