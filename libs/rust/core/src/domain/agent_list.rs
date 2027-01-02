use std::collections::{HashMap, HashSet};
use std::num::NonZeroU32;
use std::time::Duration;

use chrono::{DateTime, Utc};
use lorebay_messages::{Message, message};
use lorebay_types::{KeysetPosition, Reference, is_id_shaped};
use sea_orm::prelude::DateTimeWithTimeZone;
use sea_orm::{DatabaseTransaction, DbErr};
use serde::Serialize;
use thiserror::Error;
use typed_builder::TypedBuilder;
use utoipa::ToSchema;
use uuid::Uuid;

use super::TaskState;
use super::id::encode_task_id;
use super::key::{KeyKind, format_key};
use super::live::readable_live_tasks;
use super::person_request_input::PersonRequestError;
use super::person_request_list::{
    PersonRequestListItem, PersonRequestPerson, RequestAsker, RequestProjectionMode,
    RequestResolution, RequestWords, project_requests_at,
};
use super::reject_nul;
use super::request_decide::live_database_now;
use super::space_access::SpaceRole;
use super::spaces::SpaceVisibility;
use super::stored::{require_stored_id, stored_time, wire_time};
use super::task_links::open_blockers;
use crate::entity::{member, space_person_request, space_task, space_task_blocker};
use crate::messages;
use crate::operation::LibrarySettings;
use crate::repository::{
    MemberRepository, PersonRepository, PersonRequestRepository, SpaceRepository,
    SpaceSlugRepository, TaskRepository, WaitingRequestRepository, active_space_holds,
};
use crate::{CallTarget, Caller, CallerError, LibraryState, OperationHandle, TenantError};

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
    #[error("{}", .detail.english())]
    InvalidFilter {
        field: &'static str,
        detail: Message,
    },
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
    #[builder(default = false)]
    pub include_resolved_requests: bool,
    #[builder(default = None)]
    pub resolved_requests_after: Option<KeysetPosition>,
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

/// Reader-visible details of a task an agent's row names.
#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct AgentTaskFacts {
    pub task_id: String,
    pub key: String,
    pub title: String,
    pub short_link: Option<String>,
    pub space_id: String,
    pub space_slug: String,
    pub space_name: String,
}

/// One finished task in an agent's recent track record.
#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct AgentFinishedTaskFacts {
    pub task: AgentTaskFacts,
    pub ended_at: i64,
}

/// Per-agent space visibility and `reads_only` facts.
#[derive(Clone, Debug, Default, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct AgentSpacesSummary {
    pub visible: Vec<AgentSpaceMembership>,
    pub visible_ids: Vec<Uuid>,
    /// Spaces the reader can't find: Private ones they aren't in, and Open ones closed to them.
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
    /// The readable task behind an agent's active roster status, if that status names one.
    pub current: Option<AgentTaskFacts>,
    pub active: bool,
    pub quiet: bool,
    /// Every `working` task has a blocker that is neither done nor canceled.
    pub blocked: bool,
    /// The lowest-numbered such blocker the reader can read, of the latest active `working` task.
    pub blocked_by: Option<AgentTaskFacts>,
    /// The latest ended task, while it failed, the agent has claimed nothing since and its
    /// sponsor, who is the reader and can open it, hasn't.
    pub failed_task: Option<AgentTaskFacts>,
    /// Up to three recent `done` tasks in spaces the reader belongs to, newest first.
    pub finished: Vec<AgentFinishedTaskFacts>,
    pub last_write_at: Option<i64>,
    pub last_ended_at: Option<i64>,
}

/// Core facts derived for one candidate agent.
#[derive(Clone, Debug, Default, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
#[expect(
    clippy::struct_excessive_bools,
    reason = "admission, first-space progress and wait ownership are independent facts"
)]
pub struct AgentListItemFacts {
    pub spaces: AgentSpacesSummary,
    pub tasks: AgentTaskSummary,
    pub pending_join_approval: bool,
    pub awaiting_first_space: bool,
    pub waiting_on_you: bool,
    pub waiting_on: bool,
    pub waiting_on_id: Option<String>,
    pub waiting_on_name: Option<String>,
}

/// Space identity on a resolved agent request.
#[derive(Clone, Debug, Serialize, ToSchema, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct ResolvedRequestSpace {
    pub id: String,
    pub slug: String,
}

/// Caller that opened a resolved agent request.
#[derive(Clone, Debug, Serialize, ToSchema)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum ResolvedRequestAsker {
    Agent {
        id: String,
        name: String,
        sponsor: PersonRequestPerson,
    },
    Person {
        id: String,
        name: String,
    },
}

/// Target record on a resolved agent request.
#[derive(Clone, Debug, Serialize, ToSchema, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct ResolvedRequestTarget {
    pub kind: String,
    pub id: String,
    #[schema(required = true)]
    pub key: Option<String>,
    #[schema(required = true)]
    pub short_link: Option<String>,
    pub title: String,
    #[builder(default = None)]
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schema(nullable = false)]
    pub title_code: Option<String>,
    #[builder(default = None)]
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schema(nullable = false)]
    pub title_values: Option<serde_json::Map<String, serde_json::Value>>,
    pub version: i64,
}

/// One resolved Approval request about an agent.
#[derive(Clone, Debug, Serialize, ToSchema, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct ResolvedAgentRequest {
    pub id: String,
    #[schema(required = true)]
    pub key: Option<String>,
    #[schema(required = true)]
    pub short_link: Option<String>,
    pub kind: String,
    pub verb: String,
    #[schema(required = true)]
    pub space: Option<ResolvedRequestSpace>,
    pub state: String,
    pub asker: ResolvedRequestAsker,
    #[schema(required = true)]
    pub target: Option<ResolvedRequestTarget>,
    #[schema(required = true)]
    pub words: Option<RequestWords>,
    pub resolution: RequestResolution,
}

/// One page of resolved Approval requests about agents and the hidden Private-space count.
#[derive(Clone, Debug, Default, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct ResolvedAgentRequestsFacts {
    pub items: Vec<ResolvedAgentRequest>,
    pub next: Option<KeysetPosition>,
    pub private_spaces: Option<u64>,
}

/// Batched Core facts and resolved filters for `list_agents`.
#[derive(Clone, Debug, Default, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct AgentListFacts {
    pub agents: HashMap<Uuid, AgentListItemFacts>,
    pub sponsors: HashMap<Uuid, String>,
    pub resolved_sponsor: Option<Uuid>,
    pub resolved_space_ids: Vec<Uuid>,
    pub resolved_requests: Option<ResolvedAgentRequestsFacts>,
}

#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
struct SpaceCatalog {
    ids: Vec<Uuid>,
    active_ids: HashSet<Uuid>,
    meta: HashMap<Uuid, (String, String)>,
    reader_id: Uuid,
    reader_ids: HashSet<Uuid>,
    findable_ids: HashSet<Uuid>,
    settings: Option<LibrarySettings>,
}

/// What the open and ended tasks leave to decide once the reader's access is known.
#[derive(Clone, Debug, Default, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
struct TaskLeads {
    open: HashMap<Uuid, space_task::Model>,
    waiting: HashMap<Uuid, space_task::Model>,
    quiet: HashMap<Uuid, (i64, space_task::Model)>,
    /// Each agent's `working` tasks, as their last activity and ID.
    working: HashMap<Uuid, Vec<(DateTimeWithTimeZone, Uuid)>>,
    last_claimed: HashMap<Uuid, DateTimeWithTimeZone>,
    failed: Vec<(Uuid, space_task::Model)>,
    finished: HashMap<Uuid, Vec<space_task::Model>>,
}

#[derive(Clone, Debug, Default, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
struct WaitingLeads {
    reader: HashMap<Uuid, Option<Uuid>>,
    others: HashMap<Uuid, (Uuid, Uuid)>,
}

/// Runs `list_agents` caller policy once, prepares candidate inputs inside that read transaction, and loads Core facts.
pub async fn load_agent_list_facts<T, E>(
    state: &LibraryState,
    caller: &Caller,
    prepare: impl AsyncFnOnce(&DatabaseTransaction, bool) -> Result<(T, AgentListFactsRequest), E>,
) -> Result<(T, AgentListFacts), E>
where
    E: From<AgentListError> + From<CallerError> + From<anyhow::Error>,
{
    let now_ms = state.now_millis().map_err(AgentListError::from)?;
    let claim_lease = state.settings().core.tasks.claim_lease;
    state
        .run_read(caller, "list_agents", CallTarget::None, async |handle| {
            handle
                .check_live_tenant(&caller.tenant_id)
                .await
                .map_err(AgentListError::from)?;
            let tx = handle.transaction();
            let sees_open = state
                .sees_open_spaces(tx, caller)
                .await
                .map_err(AgentListError::from)?;
            let now = stored_time(now_ms)
                .map_err(AgentListError::from)?
                .with_timezone(&Utc);
            let (prepared, request) = prepare(tx, sees_open).await?;
            let db_now = live_database_now(tx).await.map_err(AgentListError::from)?;
            let facts = load_facts_in_tx(
                (handle, state),
                caller,
                request,
                (now, db_now, claim_lease),
                sees_open,
            )
            .await?;
            Ok((prepared, facts))
        })
        .await
}

/// The slug and name of each space in `ids` that is live and that the person can find.
pub async fn findable_space_names(
    transaction: &DatabaseTransaction,
    (tenant, person): (&str, Uuid),
    ids: &[Uuid],
    sees_open: bool,
    token_space: Option<Uuid>,
) -> Result<HashMap<Uuid, (String, String)>, DbErr> {
    if ids.is_empty() {
        return Ok(HashMap::new());
    }
    let mut catalog =
        load_space_catalog(transaction, tenant, (person, token_space), sees_open, None).await?;
    catalog
        .meta
        .retain(|id, _| ids.contains(id) && catalog.findable_ids.contains(id));
    Ok(catalog.meta)
}

pub(super) async fn load_facts_in_tx(
    (handle, state): (OperationHandle<'_>, &LibraryState),
    caller: &Caller,
    request: AgentListFactsRequest,
    snapshot: (DateTime<Utc>, DateTime<Utc>, Duration),
    sees_open: bool,
) -> Result<AgentListFacts, AgentListError> {
    let tx = handle.transaction();
    let db_now = snapshot.1;
    let reader_person_id = require_stored_id(caller.person_id())?;
    let catalog = load_space_catalog(
        tx,
        &caller.tenant_id,
        (reader_person_id, caller.token_space()),
        sees_open,
        Some(state.settings().clone()),
    )
    .await?;
    let resolved_sponsor =
        resolve_sponsor_filter(tx, &caller.tenant_id, request.sponsor_filter.as_deref()).await?;
    let resolved_space_ids = resolve_space_filters(
        tx,
        &caller.tenant_id,
        &catalog.reader_ids,
        &request.space_filters,
    )
    .await?;
    let sponsors = load_person_names(tx, &caller.tenant_id, &request.sponsor_ids).await?;
    let agents = load_named_agent_facts(
        (state, caller),
        tx,
        (&catalog, &request.agent_ids),
        snapshot,
    )
    .await?;
    let resolved_requests = if request.include_resolved_requests {
        Some(
            load_resolved_agent_requests(
                (handle, state),
                caller,
                (&catalog, db_now),
                request.resolved_requests_after.as_ref(),
            )
            .await?,
        )
    } else {
        None
    };
    Ok(AgentListFacts {
        agents,
        sponsors,
        resolved_sponsor,
        resolved_space_ids,
        resolved_requests,
    })
}

async fn load_named_agent_facts(
    (state, caller): (&LibraryState, &Caller),
    tx: &DatabaseTransaction,
    (catalog, agent_ids): (&SpaceCatalog, &[Uuid]),
    snapshot: (DateTime<Utc>, DateTime<Utc>, Duration),
) -> Result<HashMap<Uuid, AgentListItemFacts>, AgentListError> {
    if agent_ids.is_empty() {
        return Ok(HashMap::new());
    }
    let (mut facts, waiting_people) =
        collect_agent_facts((state, caller), tx, (catalog, agent_ids), snapshot).await?;
    let person_ids: Vec<Uuid> = waiting_people.values().copied().collect();
    let names = load_person_names(tx, &caller.tenant_id, &person_ids).await?;
    for (agent_id, person_id) in waiting_people {
        if let Some(entry) = facts.get_mut(&agent_id) {
            entry.waiting_on_id = Some(person_id.to_string());
            entry.waiting_on_name = names.get(&person_id).cloned();
        }
    }
    Ok(facts)
}

struct TenantSpaceMeta {
    ids: Vec<Uuid>,
    active_ids: HashSet<Uuid>,
    open_ids: HashSet<Uuid>,
    meta: HashMap<Uuid, (String, String)>,
}

async fn load_tenant_space_meta(
    tx: &DatabaseTransaction,
    tenant: &str,
    token_space: Option<Uuid>,
) -> Result<TenantSpaceMeta, DbErr> {
    let spaces: Vec<_> = SpaceRepository::builder()
        .connection(tx)
        .build()
        .in_tenant(tenant)
        .await?
        .into_iter()
        .filter(|s| token_space.is_none_or(|id| id == s.id))
        .collect();
    let ids: Vec<Uuid> = spaces.iter().map(|space| space.id).collect();
    let active_ids = spaces
        .iter()
        .filter(|space| space.state == "active")
        .map(|space| space.id)
        .collect();
    let slug_by_space: HashMap<Uuid, String> = SpaceSlugRepository::builder()
        .connection(tx)
        .build()
        .current_of(&ids)
        .await?
        .into_iter()
        .map(|row| (row.space_id, row.slug))
        .collect();
    let open_ids = spaces
        .iter()
        .filter(|space| space.visibility.as_deref() == Some(SpaceVisibility::Open.as_str()))
        .map(|space| space.id)
        .collect();
    let meta = spaces
        .into_iter()
        .map(|space| {
            let slug = slug_by_space.get(&space.id).cloned().unwrap_or_default();
            (space.id, (slug, space.name))
        })
        .collect();
    Ok(TenantSpaceMeta {
        ids,
        active_ids,
        open_ids,
        meta,
    })
}

async fn load_space_catalog(
    tx: &DatabaseTransaction,
    tenant: &str,
    (reader_id, token_space): (Uuid, Option<Uuid>),
    sees_open: bool,
    settings: Option<LibrarySettings>,
) -> Result<SpaceCatalog, DbErr> {
    let spaces = load_tenant_space_meta(tx, tenant, token_space).await?;
    let reader_ids: HashSet<Uuid> = MemberRepository::builder()
        .connection(tx)
        .build()
        .by_spaces_and_account(&spaces.ids, &reader_id.to_string())
        .await?
        .into_iter()
        .map(|row| row.space_id)
        .collect();
    let findable_ids = load_findable_ids(
        tx,
        tenant,
        (reader_id, &reader_ids, token_space),
        spaces.open_ids,
        sees_open,
    )
    .await?;
    Ok(SpaceCatalog {
        ids: spaces.ids,
        active_ids: spaces.active_ids,
        meta: spaces.meta,
        reader_id,
        reader_ids,
        findable_ids,
        settings,
    })
}

pub(crate) async fn load_findable_ids(
    tx: &DatabaseTransaction,
    tenant: &str,
    (reader_id, reader_ids, token_space): (Uuid, &HashSet<Uuid>, Option<Uuid>),
    open_ids: HashSet<Uuid>,
    sees_open: bool,
) -> Result<HashSet<Uuid>, DbErr> {
    if token_space.is_some() {
        return Ok(reader_ids.clone());
    }
    let reader = PersonRepository::builder()
        .connection(tx)
        .build()
        .by_id(tenant, &reader_id.to_string())
        .await?;
    // Reach finds every Open space, and never a Private one the reader isn't in.
    let mut findable = if reader.is_some_and(|person| person.reach) {
        open_ids
    } else if sees_open {
        SpaceRepository::builder()
            .connection(tx)
            .build()
            .joinable_ids(tenant, reader_id)
            .await?
            .into_iter()
            .collect()
    } else {
        HashSet::new()
    };
    findable.extend(reader_ids);
    Ok(findable)
}

async fn resolve_sponsor_filter(
    tx: &DatabaseTransaction,
    tenant_id: &str,
    sponsor_filter: Option<&str>,
) -> Result<Option<Uuid>, AgentListError> {
    let Some(raw) = sponsor_filter else {
        return Ok(None);
    };
    reject_nul(raw, unknown_sponsor)?;
    let repo = PersonRepository::builder().connection(tx).build();
    let person = match Reference::parse(raw) {
        Reference::Id(id) => repo.by_id(tenant_id, &id.to_string()).await?,
        Reference::Name(name) if is_id_shaped(name) => None,
        Reference::Name(name) => repo.by_username(tenant_id, name).await?,
    };
    let person = person.ok_or_else(unknown_sponsor)?;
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
        reject_nul(token, unknown_space)?;
    }
    let mut unique_tokens = tokens.to_vec();
    unique_tokens.sort_unstable();
    unique_tokens.dedup();
    let slug_tokens: Vec<String> = unique_tokens
        .iter()
        .filter(
            |token| matches!(Reference::parse(token), Reference::Name(name) if !is_id_shaped(name)),
        )
        .cloned()
        .collect();
    let slug_rows = SpaceSlugRepository::builder()
        .connection(tx)
        .build()
        .by_slugs(tenant_id, &slug_tokens)
        .await?;
    let slug_map: HashMap<String, Uuid> = slug_rows
        .into_iter()
        .map(|row| (row.slug, row.space_id))
        .collect();
    let mut resolved = Vec::with_capacity(unique_tokens.len());
    for token in &unique_tokens {
        let space_id = match Reference::parse(token) {
            Reference::Id(id) => reader_ids.contains(&id).then_some(id),
            Reference::Name(name) if is_id_shaped(name) => None,
            Reference::Name(name) => slug_map
                .get(name)
                .copied()
                .filter(|id| reader_ids.contains(id)),
        }
        .ok_or_else(unknown_space)?;
        resolved.push(space_id);
    }
    resolved.sort_unstable();
    resolved.dedup();
    Ok(resolved)
}

async fn load_person_names(
    tx: &DatabaseTransaction,
    tenant_id: &str,
    person_ids: &[Uuid],
) -> Result<HashMap<Uuid, String>, AgentListError> {
    if person_ids.is_empty() {
        return Ok(HashMap::new());
    }
    let id_strings: Vec<String> = person_ids.iter().map(Uuid::to_string).collect();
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
    reader: (&LibraryState, &Caller),
    tx: &DatabaseTransaction,
    (catalog, agent_ids): (&SpaceCatalog, &[Uuid]),
    snapshot: (DateTime<Utc>, DateTime<Utc>, Duration),
) -> Result<(HashMap<Uuid, AgentListItemFacts>, HashMap<Uuid, Uuid>), AgentListError> {
    let mut facts: HashMap<Uuid, AgentListItemFacts> = HashMap::new();
    apply_membership_facts(tx, catalog, agent_ids, &mut facts).await?;
    apply_org_join_facts(tx, reader.1, catalog, agent_ids, &mut facts).await?;
    let leads = apply_task_facts((reader.0, catalog), tx, agent_ids, snapshot, &mut facts).await?;
    let waiting = apply_request_facts(
        tx,
        (reader.1, catalog, snapshot.1),
        agent_ids,
        &leads.waiting,
        &mut facts,
    )
    .await?;
    let waiting_people =
        apply_status_tasks(reader, tx, catalog, (leads, waiting), &mut facts).await?;
    Ok((facts, waiting_people))
}

async fn apply_membership_facts(
    tx: &DatabaseTransaction,
    catalog: &SpaceCatalog,
    agent_ids: &[Uuid],
    facts: &mut HashMap<Uuid, AgentListItemFacts>,
) -> Result<(), AgentListError> {
    let member_repo = MemberRepository::builder().connection(tx).build();
    // A join only a Host holds has a pending member and no pending `agent_join` request.
    for row in member_repo
        .pending_for_agents(&catalog.ids, agent_ids)
        .await?
    {
        if let Some(agent_id) = row.agent_id {
            facts.entry(agent_id).or_default().pending_join_approval = true;
        }
    }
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
        if catalog.findable_ids.contains(&row.space_id) {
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
    (state, catalog): (&LibraryState, &SpaceCatalog),
    tx: &DatabaseTransaction,
    agent_ids: &[Uuid],
    snapshot: (DateTime<Utc>, DateTime<Utc>, Duration),
    facts: &mut HashMap<Uuid, AgentListItemFacts>,
) -> Result<TaskLeads, AgentListError> {
    let open_repo = TaskRepository::builder()
        .connection(tx)
        .snapshot(Some(
            super::task_snapshot::for_spaces(
                tx,
                &catalog.ids,
                Some(agent_ids),
                snapshot.1,
                snapshot.2,
            )
            .await?
            .with_wait_start(),
        ))
        .build();
    let mut leads = TaskLeads::default();
    apply_open_tasks(
        &open_repo,
        (catalog, snapshot.0.timestamp_millis()),
        agent_ids,
        facts,
        &mut leads,
    )
    .await?;
    let ended_repo = TaskRepository::builder().connection(tx).build();
    apply_ended_tasks(&ended_repo, catalog, agent_ids, facts, &mut leads).await?;
    let finished_limit = state.settings().core.agents.finished_tasks_shown;
    apply_finished_tasks(&ended_repo, catalog, agent_ids, finished_limit, &mut leads).await?;
    Ok(leads)
}

fn note_claims(open_tasks: &[space_task::Model], leads: &mut TaskLeads) {
    for task in open_tasks {
        let Some(owner) = task.holder else {
            continue;
        };
        if let Some(claimed_at) = task.claimed_at {
            let latest = leads.last_claimed.entry(owner).or_insert(claimed_at);
            *latest = claimed_at.max(*latest);
        }
        if task.state == "working" {
            let working = leads.working.entry(owner).or_default();
            working.push((task.last_activity_at, task.id));
        }
    }
}

async fn apply_open_tasks<C: sea_orm::ConnectionTrait>(
    task_repo: &TaskRepository<'_, C>,
    (catalog, now): (&SpaceCatalog, i64),
    agent_ids: &[Uuid],
    facts: &mut HashMap<Uuid, AgentListItemFacts>,
    leads: &mut TaskLeads,
) -> Result<(), AgentListError> {
    let open_tasks = task_repo.open_for_agents(agent_ids, &catalog.ids).await?;
    note_claims(&open_tasks, leads);
    let episodes = super::task_leases::task_episodes(task_repo.connection, &open_tasks).await?;
    let mut best_open: HashMap<Uuid, (_, Uuid, space_task::Model)> = HashMap::new();
    for task in open_tasks {
        let Some(owner) = task.holder else {
            continue;
        };
        if task.state == "waiting" {
            leads.waiting.insert(task.id, task.clone());
        } else if task.state == "working" && task.quiet {
            facts.entry(owner).or_default().tasks.quiet = true;
            let recorded = wire_time(task.last_holder_write_at);
            let write_at = episodes
                .get(&task.space_id)
                .map_or(recorded, |pause| now - pause.active_elapsed(recorded, now));
            if leads
                .quiet
                .get(&owner)
                .is_none_or(|(at, prev)| (write_at, task.id) < (*at, prev.id))
            {
                leads.quiet.insert(owner, (write_at, task.clone()));
            }
        }
        let activity = task.last_activity_at;
        let replace = best_open
            .get(&owner)
            .is_none_or(|(prev_at, prev_id, _)| (activity, task.id) > (*prev_at, *prev_id));
        if replace {
            best_open.insert(owner, (activity, task.id, task));
        }
    }
    for (agent_id, (_, _, task)) in best_open {
        facts.entry(agent_id).or_default().tasks.active = true;
        leads.open.insert(agent_id, task);
    }
    Ok(())
}

fn task_facts(catalog: &SpaceCatalog, task: &space_task::Model) -> AgentTaskFacts {
    let (slug, name) = catalog
        .meta
        .get(&task.space_id)
        .cloned()
        .unwrap_or_default();
    AgentTaskFacts {
        task_id: encode_task_id(task.random_id),
        key: format_key(KeyKind::Task, task.number),
        title: task.title.clone(),
        short_link: catalog.settings.as_ref().and_then(|settings| {
            super::short_links::short_link(
                settings,
                super::short_links::LinkKind::Task,
                &task.link_token,
            )
        }),
        space_id: task.space_id.to_string(),
        space_slug: slug,
        space_name: name,
    }
}

async fn apply_finished_tasks<C: sea_orm::ConnectionTrait>(
    task_repo: &TaskRepository<'_, C>,
    catalog: &SpaceCatalog,
    agent_ids: &[Uuid],
    limit: NonZeroU32,
    leads: &mut TaskLeads,
) -> Result<(), AgentListError> {
    let reader_spaces: Vec<Uuid> = catalog.reader_ids.iter().copied().collect();
    for task in task_repo
        .latest_finished_for_agents(agent_ids, &reader_spaces, limit)
        .await?
    {
        if let Some(agent_id) = task.agent_id {
            leads.finished.entry(agent_id).or_default().push(task);
        }
    }
    Ok(())
}

async fn apply_ended_tasks<C: sea_orm::ConnectionTrait>(
    task_repo: &TaskRepository<'_, C>,
    catalog: &SpaceCatalog,
    agent_ids: &[Uuid],
    facts: &mut HashMap<Uuid, AgentListItemFacts>,
    leads: &mut TaskLeads,
) -> Result<(), AgentListError> {
    for task in task_repo.ended_for_agents(agent_ids, &catalog.ids).await? {
        let (Some(agent_id), Some(ended_at)) = (task.agent_id, task.ended_at) else {
            continue;
        };
        let entry = facts.entry(agent_id).or_default();
        entry.tasks.last_ended_at = Some(wire_time(ended_at));
        let claimed_since = leads
            .last_claimed
            .get(&agent_id)
            .is_some_and(|claimed_at| *claimed_at >= ended_at);
        if !claimed_since && awaits_sponsor(catalog, &task) {
            leads.failed.push((agent_id, task));
        }
    }
    Ok(())
}

// An archived space stores no opening, so a failure there could never clear; a held one is
// checked with the holds.
fn awaits_sponsor(catalog: &SpaceCatalog, task: &space_task::Model) -> bool {
    task.state == TaskState::Failed.as_str()
        && task.person_id == catalog.reader_id
        && task.sponsor_opened_at.is_none()
        && catalog.reader_ids.contains(&task.space_id)
        && catalog.active_ids.contains(&task.space_id)
}

async fn apply_status_tasks(
    (state, caller): (&LibraryState, &Caller),
    tx: &DatabaseTransaction,
    catalog: &SpaceCatalog,
    (leads, waiting): (TaskLeads, WaitingLeads),
    facts: &mut HashMap<Uuid, AgentListItemFacts>,
) -> Result<HashMap<Uuid, Uuid>, AgentListError> {
    let tenant = require_stored_id(&caller.tenant_id)?;
    let scopes = leads.failed.iter().map(|(_, task)| (tenant, task.space_id));
    let held = active_space_holds(tx, scopes).await?;
    let working: Vec<Uuid> = leads
        .working
        .values()
        .flatten()
        .map(|(_, id)| *id)
        .collect();
    let (links, blockers) = open_blockers(tx, tenant, &working).await?;
    let failed: Vec<_> = leads
        .failed
        .iter()
        .filter(|(_, task)| !held.contains_key(&task.space_id))
        .collect();
    let reader_ids: Vec<_> = waiting.reader.values().copied().flatten().collect();
    let reader_tasks = TaskRepository::builder()
        .connection(tx)
        .build()
        .by_ids(&reader_ids)
        .await?;
    let named = named_status_tasks(
        catalog,
        (&leads, &waiting),
        &blockers,
        &failed,
        &reader_tasks,
    );
    let readable = readable_live_tasks(state, tx, Some(caller), &named).await?;
    for (agent_id, task) in failed {
        if readable.contains(&task.id) {
            let entry = facts.entry(*agent_id).or_default();
            entry.tasks.failed_task = Some(task_facts(catalog, task));
        }
    }
    let people = project_status_tasks(catalog, &leads, waiting, &reader_tasks, (&readable, facts));
    apply_blocked(
        catalog,
        leads.working,
        (&links, &blockers),
        &readable,
        facts,
    );
    Ok(people)
}

fn named_status_tasks(
    catalog: &SpaceCatalog,
    (leads, waiting): (&TaskLeads, &WaitingLeads),
    blockers: &[space_task::Model],
    failed: &[&(Uuid, space_task::Model)],
    reader_tasks: &[space_task::Model],
) -> Vec<space_task::Model> {
    blockers
        .iter()
        .chain(failed.iter().map(|(_, task)| task))
        .chain(leads.open.values())
        .chain(leads.quiet.values().map(|(_, task)| task))
        .chain(
            waiting
                .others
                .values()
                .filter_map(|(id, _)| leads.waiting.get(id)),
        )
        .chain(leads.finished.values().flatten())
        .chain(reader_tasks)
        .filter(|task| catalog.reader_ids.contains(&task.space_id))
        .cloned()
        .collect()
}

fn project_status_tasks(
    catalog: &SpaceCatalog,
    leads: &TaskLeads,
    waiting: WaitingLeads,
    reader_tasks: &[space_task::Model],
    (readable, facts): (&HashSet<Uuid>, &mut HashMap<Uuid, AgentListItemFacts>),
) -> HashMap<Uuid, Uuid> {
    let reader_tasks: HashMap<_, _> = reader_tasks.iter().map(|task| (task.id, task)).collect();
    let visible = |task: Option<&space_task::Model>| {
        task.filter(|task| readable.contains(&task.id))
            .map(|task| task_facts(catalog, task))
    };
    for (agent, entry) in facts.iter_mut() {
        let quiet = leads.quiet.get(agent);
        entry.tasks.last_write_at = quiet
            .filter(|(_, task)| readable.contains(&task.id))
            .map(|(at, _)| *at);
        if entry.waiting_on_you {
            entry.tasks.current = visible(
                waiting
                    .reader
                    .get(agent)
                    .copied()
                    .flatten()
                    .and_then(|id| reader_tasks.get(&id).copied()),
            );
        } else if let Some((_, task)) = quiet {
            entry.tasks.current = visible(Some(task));
        } else if entry.waiting_on {
            entry.tasks.current = visible(
                waiting
                    .others
                    .get(agent)
                    .and_then(|(id, _)| leads.waiting.get(id)),
            );
        } else {
            entry.tasks.current = visible(leads.open.get(agent));
        }
    }
    project_finished_tasks(catalog, leads, readable, facts);
    waiting
        .others
        .into_iter()
        .filter(|(_, (id, _))| readable.contains(id))
        .map(|(agent, (_, person))| (agent, person))
        .collect()
}

fn project_finished_tasks(
    catalog: &SpaceCatalog,
    leads: &TaskLeads,
    readable: &HashSet<Uuid>,
    facts: &mut HashMap<Uuid, AgentListItemFacts>,
) {
    for (agent, finished) in &leads.finished {
        facts.entry(*agent).or_default().tasks.finished = finished
            .iter()
            .filter(|task| readable.contains(&task.id))
            .filter_map(|task| {
                task.ended_at.map(|ended_at| AgentFinishedTaskFacts {
                    task: task_facts(catalog, task),
                    ended_at: wire_time(ended_at),
                })
            })
            .collect();
    }
}

fn apply_blocked(
    catalog: &SpaceCatalog,
    working: HashMap<Uuid, Vec<(DateTimeWithTimeZone, Uuid)>>,
    (links, blockers): (&[space_task_blocker::Model], &[space_task::Model]),
    readable: &HashSet<Uuid>,
    facts: &mut HashMap<Uuid, AgentListItemFacts>,
) {
    let open: HashMap<Uuid, &space_task::Model> =
        blockers.iter().map(|task| (task.id, task)).collect();
    let mut blocking: HashMap<Uuid, Vec<&space_task::Model>> = HashMap::new();
    for link in links {
        if let Some(blocker) = open.get(&link.blocked_by_id) {
            blocking.entry(link.task_id).or_default().push(blocker);
        }
    }
    for (agent_id, tasks) in working {
        let Some((_, latest)) = tasks.iter().max() else {
            continue;
        };
        if !tasks.iter().all(|(_, id)| blocking.contains_key(id)) {
            continue;
        }
        let entry = facts.entry(agent_id).or_default();
        entry.tasks.blocked = true;
        entry.tasks.blocked_by = blocking
            .get(latest)
            .into_iter()
            .flatten()
            .filter(|task| readable.contains(&task.id))
            .min_by_key(|task| task.number)
            .map(|task| task_facts(catalog, task));
    }
}

async fn apply_request_facts(
    tx: &DatabaseTransaction,
    (caller, catalog, now): (&Caller, &SpaceCatalog, DateTime<Utc>),
    agent_ids: &[Uuid],
    waiting_tasks: &HashMap<Uuid, space_task::Model>,
    facts: &mut HashMap<Uuid, AgentListItemFacts>,
) -> Result<WaitingLeads, AgentListError> {
    let reopened = super::goals::reopened_gates(
        tx,
        super::goals::GateScope::Tenant(&caller.tenant_id, caller.token_space()),
        now,
    )
    .await?;
    let repo = PersonRequestRepository::builder().connection(tx).build();
    let task_ids: Vec<Uuid> = waiting_tasks.keys().copied().collect();
    let holding = repo
        .effective_holding_parties(&task_ids, now, &reopened)
        .await?;
    let waiting_on_you = WaitingRequestRepository::builder()
        .connection(tx)
        .tenant(caller.tenant_id.as_str())
        .person(caller.person_id())
        .token_space(caller.token_space())
        .now(now)
        .reopened_gates(reopened)
        .build()
        .waiting_for_agents(agent_ids)
        .await?;
    let mut reader = HashMap::new();
    for row in waiting_on_you {
        if let Some(agent) = row.requester_agent_id {
            facts.entry(agent).or_default().waiting_on_you = true;
            let task = row.from_task_id.filter(|_| !row.from_task_deleted);
            reader.entry(agent).or_insert(task);
        }
    }
    let mut waiting = HashMap::<Uuid, (&space_task::Model, Uuid)>::new();
    for (id, agent, person) in holding {
        let Some(task) = waiting_tasks
            .get(&id)
            .filter(|task| task.holder == Some(agent))
        else {
            continue;
        };
        if person == catalog.reader_id {
            continue;
        }
        facts.entry(agent).or_default().waiting_on = true;
        let oldest = waiting.entry(agent).or_insert((task, person));
        if task.state_changed_at < oldest.0.state_changed_at {
            *oldest = (task, person);
        }
    }
    let others = waiting
        .into_iter()
        .map(|(agent, (task, person))| (agent, (task.id, person)))
        .collect();
    Ok(WaitingLeads { reader, others })
}

async fn load_resolved_agent_requests(
    (handle, state): (OperationHandle<'_>, &LibraryState),
    caller: &Caller,
    (catalog, now): (&SpaceCatalog, DateTime<Utc>),
    after: Option<&KeysetPosition>,
) -> Result<ResolvedAgentRequestsFacts, AgentListError> {
    let tenant_id = require_stored_id(&caller.tenant_id)?;
    let repo = PersonRequestRepository::builder()
        .token_space(caller.token_space())
        .connection(handle.transaction())
        .build();
    let (rows, next) = repo
        .resolved_for_agents_page(
            (tenant_id, catalog.reader_id),
            after,
            state.settings().core.pages.largest.into(),
        )
        .await?;
    let private_spaces = if after.is_none() {
        if caller.token_space().is_some() {
            Some(0)
        } else {
            Some(
                repo.private_resolved_agent_spaces_count(tenant_id, &catalog.findable_ids)
                    .await?,
            )
        }
    } else {
        None
    };
    let projected = project_requests_at(
        (handle, state),
        &caller.tenant_id,
        None,
        &rows,
        (RequestProjectionMode::Summary, now),
    )
    .await
    .map_err(map_request_error)?;
    let items = rows
        .iter()
        .zip(projected)
        .map(|(row, item)| map_resolved_agent_request(row, item))
        .collect::<Result<Vec<_>, _>>()?;
    Ok(ResolvedAgentRequestsFacts {
        items,
        next,
        private_spaces,
    })
}

fn map_resolved_agent_request(
    row: &space_person_request::Model,
    item: PersonRequestListItem,
) -> Result<ResolvedAgentRequest, AgentListError> {
    let resolution = item
        .resolution
        .ok_or_else(|| anyhow::anyhow!("Resolved agent request has no resolution"))?;
    let space = item.space.map(|space| ResolvedRequestSpace {
        id: space.id,
        slug: space.slug,
    });
    let target = item.target.map(|target| ResolvedRequestTarget {
        kind: target.kind,
        id: target.id,
        key: target.key,
        short_link: target.short_link,
        title: target.title,
        title_code: target.title_code,
        title_values: target.title_values,
        version: target.version.unwrap_or(1),
    });
    let asker = match item.asker {
        RequestAsker::Agent { id, sponsor, .. } => ResolvedRequestAsker::Agent {
            id,
            name: item
                .requester_agent_name
                .or_else(|| target.as_ref().map(|target| target.title.clone()))
                .unwrap_or_default(),
            sponsor,
        },
        RequestAsker::Person { id, name, .. } => ResolvedRequestAsker::Person { id, name },
    };
    Ok(ResolvedAgentRequest {
        id: item.id,
        key: item.key,
        short_link: item.short_link,
        kind: super::person_request_list::request_wire_kind(row).to_owned(),
        verb: item.verb,
        space,
        state: item.status.as_str().to_owned(),
        asker,
        target,
        words: item.words,
        resolution,
    })
}

fn map_request_error(error: PersonRequestError) -> AgentListError {
    match error {
        PersonRequestError::Caller(error) => AgentListError::Caller(error),
        PersonRequestError::Database(error) => AgentListError::Database(error),
        PersonRequestError::Internal(error) => AgentListError::Internal(error),
        other => AgentListError::Internal(other.into()),
    }
}

fn invalid_filter(field: &'static str, detail: Message) -> AgentListError {
    AgentListError::InvalidFilter { field, detail }
}

fn unknown_sponsor() -> AgentListError {
    let detail = message!(messages, "core-validation-failed-agent-filter-sponsor");
    invalid_filter("sponsor", detail)
}

fn unknown_space() -> AgentListError {
    let detail = message!(messages, "core-validation-failed-agent-filter-space");
    invalid_filter("space", detail)
}

async fn apply_org_join_facts(
    tx: &DatabaseTransaction,
    caller: &Caller,
    catalog: &SpaceCatalog,
    agent_ids: &[Uuid],
    facts: &mut HashMap<Uuid, AgentListItemFacts>,
) -> Result<(), AgentListError> {
    if caller.token_space().is_some() {
        return Ok(());
    }
    let rows = crate::repository::AgentOrgJoinRepository::builder()
        .connection(tx)
        .build()
        .for_agents(require_stored_id(&caller.tenant_id)?, agent_ids)
        .await?;
    let memberships = MemberRepository::builder()
        .connection(tx)
        .build()
        .for_agents_in_spaces(&catalog.ids, agent_ids)
        .await?;
    for row in rows {
        let fact = facts.entry(row.agent_id).or_default();
        fact.pending_join_approval |= row.state == "pending";
        fact.awaiting_first_space = row.state == "admitted"
            && !memberships.iter().any(|member| {
                member.agent_id == Some(row.agent_id) && member.admitted_at.is_some()
            });
    }
    Ok(())
}
