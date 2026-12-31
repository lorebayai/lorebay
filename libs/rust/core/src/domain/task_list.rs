use super::request_decide::live_database_now;
use super::space_hold::HoldEpisodes;
use super::task_leases::{TaskFlag, task_episodes};
use super::task_links::blocked_flags;
use super::task_marks::{add_agent_marks, summary_slots};
use crate::{TaskFilterError, TaskKeyword};
use std::collections::{HashMap, HashSet};

use chrono::Utc;
use lorebay_types::{CursorBinding, SortKey};
use sea_orm::prelude::DateTimeWithTimeZone;
use sea_orm::{ConnectionTrait, DatabaseTransaction};
use serde::Serialize;
use typed_builder::TypedBuilder;
use uuid::Uuid;

use super::pagination::{cursor_binding, decode_keyset, encode_keyset};
use super::request_reads::task_request_words;
use super::short_links::{LinkKind, short_link_address};
use super::space_access::{AuthorizedSpace, SpaceRole};
use super::spaces::{SpaceIdentity, space_address, space_identity, space_namespace};
use super::stored::{require_stored_id, stored_micros, stored_time, valid_wire_time};
use super::task_offers::claimable_exclusions;
use super::task_review::{TaskReviewContext, apply_task_review, used_by_name};
use super::task_snapshot;
use super::tasks::{
    LIST_TASKS, ParentTask, TaskGoal, conceal_task_request, filter_goal, filter_person_id,
    goals_for, listing_filter, listing_space, named_task, names_for_with_former,
    open_requests_for_web_tasks, parents_for, waiting_holding_for, waiting_request_record,
};
use super::{Page, PageOptions, TaskError, TaskFilters, TaskGroup, TaskSummary, WebTaskGroup};
use crate::entity::{
    space_person_request, space_task as task, space_task_result, space_task_verdict,
};
use crate::repository::{
    GoalFilter, MemberRepository, PersonRequestRepository, TaskListFilter, TaskRepository,
    TaskResultRepository, TaskVerdictRepository,
};
use crate::{
    CallTarget, Caller, LibrarySettings, LibraryState, OperationHandle, SHORT_LINKS_SURFACE,
    TaskSettings,
};

/// The sole eligible connected writing agent named by a copy prompt.
#[derive(Clone, Debug, Serialize, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct TaskListPromptAgent {
    pub id: String,
    pub name: String,
}

/// The action the Tasks list offers its reader for starting work in the space.
#[derive(Clone, Debug, Serialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum TaskListPrompt {
    /// Connect a tool while the reader sponsors no connected agent that may write here.
    Connect {
        connect_message: Option<String>,
        connect_step: Option<String>,
        connected_tool: Option<String>,
        join_prompt: Option<String>,
        label: String,
    },
    /// Copy the space's prompt for one or more connected agents that may write here.
    Copy {
        /// The sole eligible agent, or null when there are several.
        agent: Option<TaskListPromptAgent>,
        label: String,
        text: String,
    },
}

/// The first read gives every group's page and counts; a group read gives one page.
#[derive(Clone, Debug, Serialize, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct TaskGroups {
    #[builder(default = None)]
    pub space: Option<SpaceIdentity>,
    pub items: Vec<TaskSummary>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub groups: Option<Vec<TaskGroupPage>>,
    pub next_cursor: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[builder(default = None)]
    pub prompt: Option<TaskListPrompt>,
}

#[derive(Clone, Debug, Serialize, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct TaskGroupPage {
    pub group: TaskGroup,
    pub count: u64,
    pub next_cursor: Option<String>,
}

#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct TaskGroupQuery {
    pub filters: TaskFilters,
    pub group: Option<TaskGroup>,
    /// Leaves the answer's `prompt` out, for a reader that never shows it.
    #[builder(default = false)]
    pub without_prompt: bool,
}

#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct GroupPosition {
    pub group: TaskGroup,
    pub flag: i32,
    pub time: Option<DateTimeWithTimeZone>,
    pub agent: Option<Uuid>,
    pub number: i64,
}

#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct GroupQuery<'a> {
    pub space_id: Uuid,
    pub filter: &'a TaskListFilter<'a>,
    pub group: TaskGroup,
    pub after: Option<&'a GroupPosition>,
    pub limit: u64,
    pub reader: Uuid,
    pub done_after: i64,
}

#[derive(Clone, Debug, Serialize, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct WebTaskGroups {
    #[builder(default = None)]
    pub space: Option<SpaceIdentity>,
    pub items: Vec<WebTaskItem>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub groups: Option<Vec<WebTaskGroupPage>>,
    pub next_cursor: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[builder(default = None)]
    pub prompt: Option<TaskListPrompt>,
}

#[derive(Clone, Debug, Serialize, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct WebTaskItem {
    pub group: WebTaskGroup,
    pub summary: TaskSummary,
}

#[derive(Clone, Debug, Serialize, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct WebTaskGroupPage {
    pub group: WebTaskGroup,
    pub count: u64,
    pub next_cursor: Option<String>,
    #[builder(default = None)]
    pub has_failed: Option<bool>,
}

#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct WebTaskGroupQuery {
    pub filters: TaskFilters,
    pub group: Option<WebTaskGroup>,
    #[builder(default = false)]
    pub without_prompt: bool,
}

pub async fn list_task_groups(
    state: &LibraryState,
    caller: &Caller,
    space: &str,
    options: PageOptions,
    query: TaskGroupQuery,
) -> Result<TaskGroups, TaskError> {
    validate_task_list_query(state, &query.filters, &options)?;
    state
        .run_read(
            caller,
            LIST_TASKS,
            CallTarget::Space(space),
            async |handle| {
                run_list_task_groups(state, handle, caller, space, (&options, &query)).await
            },
        )
        .await
}

pub async fn list_web_task_groups(
    state: &LibraryState,
    caller: &Caller,
    space: &str,
    options: PageOptions,
    query: WebTaskGroupQuery,
) -> Result<WebTaskGroups, TaskError> {
    validate_task_list_query(state, &query.filters, &options)?;
    state
        .run_read(
            caller,
            LIST_TASKS,
            CallTarget::Space(space),
            async |handle| {
                run_list_web_task_groups(state, handle, caller, space, (&options, &query)).await
            },
        )
        .await
}

fn validate_task_list_query(
    state: &LibraryState,
    filters: &TaskFilters,
    options: &PageOptions,
) -> Result<(), TaskError> {
    TaskKeyword::check_length(filters.keyword.as_ref(), state.settings().core.texts.search)
        .map_err(TaskFilterError::KeywordTooLong)?;
    filters.validate()?;
    options.validate(state.settings().core.pages.largest)?;
    Ok(())
}

#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct WebGroupPosition {
    pub group: WebTaskGroup,
    pub rank: i32,
    pub time: Option<DateTimeWithTimeZone>,
    pub agent: Option<Uuid>,
    pub number: i64,
}

#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct WebGroupQuery<'a> {
    pub tenant_id: Uuid,
    pub space_id: Uuid,
    pub filter: &'a TaskListFilter<'a>,
    pub group: WebTaskGroup,
    pub after: Option<&'a WebGroupPosition>,
    pub limit: u64,
    pub reader: Option<Uuid>,
    pub done_after: i64,
}

async fn run_list_web_task_groups(
    state: &LibraryState,
    handle: OperationHandle<'_>,
    caller: &Caller,
    space: &str,
    (options, query): (&PageOptions, &WebTaskGroupQuery),
) -> Result<WebTaskGroups, TaskError> {
    let filters = &query.filters;
    let authorized = listing_space(handle, caller, space, filters).await?;
    let space_id = authorized.space.id;
    let identity = space_identity(handle, &space_id.to_string()).await?;
    let now = state.now_millis()?;
    let Some(person_id) = filter_person_id(handle, caller, filters).await? else {
        if options.cursor.is_some() {
            return Err(TaskError::InvalidCursor);
        }
        let unwanted = query.group.is_some() || query.without_prompt;
        let prompt =
            task_list_prompt((state, handle), caller, &authorized, (unwanted, now)).await?;
        return Ok(WebTaskGroups::builder()
            .space(Some(identity))
            .items(Vec::new())
            .groups(query.group.is_none().then(empty_web_groups))
            .next_cursor(None)
            .prompt(prompt)
            .build());
    };
    let goal = filter_goal(handle, space_id, filters).await?;
    let list = filters
        .cursor_version_for_ids(&space_id.to_string(), person_id.as_deref(), goal)
        .map_err(anyhow::Error::from)?;
    let binding = cursor_binding(format!("web_task_groups:{list}"), 1, caller);
    let after = web_group_position(options, &binding)?;
    let group = resolve_group(query.group, after.as_ref().map(|pos| pos.group))?;
    let unwanted = group.is_some() || query.without_prompt;
    let prompt = task_list_prompt((state, handle), caller, &authorized, (unwanted, now)).await?;
    let (items, groups, next_cursor) = load_web_group_page(
        state,
        handle,
        caller,
        (&authorized, person_id.as_deref(), goal),
        (options, filters, binding, group, after.as_ref(), now),
    )
    .await?;
    Ok(WebTaskGroups::builder()
        .space(Some(identity))
        .items(items)
        .groups(groups)
        .next_cursor(next_cursor)
        .prompt(prompt)
        .build())
}

async fn load_web_group_page(
    state: &LibraryState,
    handle: OperationHandle<'_>,
    caller: &Caller,
    (authorized, person_id, goal): (&AuthorizedSpace, Option<&str>, Option<GoalFilter>),
    (options, filters, binding, group, after, now): (
        &PageOptions,
        &TaskFilters,
        CursorBinding,
        Option<WebTaskGroup>,
        Option<&WebGroupPosition>,
        i64,
    ),
) -> Result<
    (
        Vec<WebTaskItem>,
        Option<Vec<WebTaskGroupPage>>,
        Option<String>,
    ),
    TaskError,
> {
    let space_id = authorized.space.id;
    let tx = handle.transaction();
    let db_now = live_database_now(tx).await?;
    let tasks = &state.settings().core.tasks;
    let (tenant_id, reader) = (
        require_stored_id(&caller.tenant_id)?,
        require_stored_id(caller.person_id())?,
    );
    let prefer_reader = (authorized.role != SpaceRole::Viewer).then_some(reader);
    let excluded = if filters.claimable {
        Some(claimable_exclusions(tx, (tenant_id, space_id, reader), db_now).await?)
    } else {
        None
    };
    let snapshot =
        task_snapshot::for_spaces_all_requests(tx, &[space_id], db_now, tasks.claim_lease)
            .await?
            .with_wait_start();
    let done_after =
        now - i64::try_from(tasks.done_shown_for.as_millis()).map_err(anyhow::Error::from)?;
    let read = WebGroupRead {
        repository: TaskRepository::builder()
            .connection(tx)
            .snapshot(Some(snapshot))
            .build(),
        filter: listing_filter(filters, (person_id, goal), caller, excluded.as_ref())?,
        tenant_id,
        space_id,
        binding,
        reader: prefer_reader,
        done_after,
        page_size: options.page_size,
    };
    let (records, groups, next_cursor) = match group {
        Some(g) => {
            let page = read.page(g, after).await?;
            (
                page.items.into_iter().map(|r| (g, r)).collect(),
                None,
                page.next_cursor,
            )
        }
        None => {
            let (rows, gs) = read.first_pages().await?;
            (rows, Some(gs), None)
        }
    };
    let (task_groups, models): (Vec<_>, Vec<_>) = records.into_iter().unzip();
    let open = open_requests_for_web_tasks(handle, &models, db_now, prefer_reader).await?;
    let summaries = hydrate_summaries(handle, (state, caller), models, (now, tasks), open).await?;
    let items = task_groups
        .into_iter()
        .zip(summaries)
        .map(|(group, summary)| WebTaskItem::builder().group(group).summary(summary).build())
        .collect();
    Ok((items, groups, next_cursor))
}

struct WebGroupRead<'a, C> {
    repository: TaskRepository<'a, C>,
    filter: TaskListFilter<'a>,
    tenant_id: Uuid,
    space_id: Uuid,
    binding: CursorBinding,
    reader: Option<Uuid>,
    done_after: i64,
    page_size: u64,
}

impl<C: ConnectionTrait> WebGroupRead<'_, C> {
    async fn first_pages(
        &self,
    ) -> Result<(Vec<(WebTaskGroup, task::Model)>, Vec<WebTaskGroupPage>), TaskError> {
        let counts: HashMap<_, _> = self
            .repository
            .web_group_counts(
                (self.tenant_id, self.space_id),
                &self.filter,
                self.reader,
                self.done_after,
            )
            .await?
            .into_iter()
            .filter_map(|(g, count, failed)| g.map(|name| (name, (count, failed != 0))))
            .collect();
        let (mut items, mut groups) = (Vec::new(), empty_web_groups());
        for entry in &mut groups {
            let (count, has_failed) = counts
                .get(entry.group.as_str())
                .copied()
                .unwrap_or((0, false));
            entry.count = count as u64;
            if entry.group == WebTaskGroup::NeedsALook {
                entry.has_failed = Some(has_failed);
            }
            if entry.count > 0 {
                let page = self.page(entry.group, None).await?;
                items.extend(page.items.into_iter().map(|row| (entry.group, row)));
                entry.next_cursor = page.next_cursor;
            }
        }
        Ok((items, groups))
    }

    async fn page(
        &self,
        group: WebTaskGroup,
        after: Option<&WebGroupPosition>,
    ) -> Result<Page<task::Model>, TaskError> {
        let mut records = self
            .repository
            .list_web_group(
                WebGroupQuery::builder()
                    .tenant_id(self.tenant_id)
                    .space_id(self.space_id)
                    .filter(&self.filter)
                    .group(group)
                    .after(after)
                    .limit(self.page_size + 1)
                    .reader(self.reader)
                    .done_after(self.done_after)
                    .build(),
            )
            .await?;
        let has_more = records.len() as u64 > self.page_size;
        records.truncate(self.page_size as usize);
        let next_cursor = records.last().filter(|_| has_more).map(|row| {
            let key = web_group_sort_key(group, &row.task, row.rank, row.time);
            encode_keyset(&self.binding, SortKey::Text(key), row.task.id)
        });
        Ok(Page {
            items: records.into_iter().map(|row| row.task).collect(),
            next_cursor,
        })
    }
}

fn empty_web_groups() -> Vec<WebTaskGroupPage> {
    WebTaskGroup::ORDER
        .into_iter()
        .map(|group| {
            WebTaskGroupPage::builder()
                .group(group)
                .count(0u64)
                .next_cursor(None)
                .has_failed((group == WebTaskGroup::NeedsALook).then_some(false))
                .build()
        })
        .collect()
}

fn resolve_group<G: Copy + Eq>(
    requested: Option<G>,
    after: Option<G>,
) -> Result<Option<G>, TaskError> {
    let Some(after) = after else {
        return Ok(requested);
    };
    if requested.is_some_and(|group| group != after) {
        return Err(TaskError::InvalidCursor);
    }
    Ok(Some(after))
}

fn web_group_sort_key(
    group: WebTaskGroup,
    task: &task::Model,
    rank: i32,
    time: Option<i64>,
) -> String {
    let (w, n) = (group.as_str(), task.number);
    match group {
        WebTaskGroup::Planned => {
            let agent = task
                .planner_agent_id
                .or(task.agent_id)
                .map(|id| id.to_string())
                .unwrap_or_default();
            format!("{w}:{agent}:{n}")
        }
        WebTaskGroup::WaitingOnYou => format!("{w}:us{}:{n}", time.unwrap_or_default()),
        WebTaskGroup::NeedsALook => format!("{w}:{rank}:us{}:{n}", time.unwrap_or_default()),
        WebTaskGroup::Working => format!("{w}:us{}:{n}", task.last_activity_at.timestamp_micros()),
        WebTaskGroup::Done => format!("{w}:us{}:{n}", task.state_changed_at.timestamp_micros()),
    }
}

fn web_group_position(
    options: &PageOptions,
    binding: &CursorBinding,
) -> Result<Option<WebGroupPosition>, TaskError> {
    let Some(pos) = decode_keyset(binding, options.cursor.as_deref(), TaskError::InvalidCursor)?
    else {
        return Ok(None);
    };
    let SortKey::Text(value) = pos.sort_key else {
        return Err(TaskError::InvalidCursor);
    };
    parse_web_group_position(&value)
        .map(Some)
        .ok_or(TaskError::InvalidCursor)
}

fn parse_web_group_position(value: &str) -> Option<WebGroupPosition> {
    let (group, value) = value.split_once(':')?;
    let (key, number) = value.rsplit_once(':')?;
    let group = WebTaskGroup::try_from(group).ok()?;
    let number = number.parse::<i64>().ok().filter(|n| *n > 0)?;
    let (rank, time, agent) = match group {
        WebTaskGroup::Planned => (
            0,
            None,
            (!key.is_empty())
                .then(|| Uuid::parse_str(key).ok())
                .flatten(),
        ),
        WebTaskGroup::NeedsALook => {
            let (r, t) = key.split_once(':')?;
            (
                r.parse::<i32>().ok().filter(|r| (0..=4).contains(r))?,
                Some(parse_time(t)?),
                None,
            )
        }
        _ => (0, Some(parse_time(key)?), None),
    };
    if group == WebTaskGroup::Planned && !key.is_empty() && agent.is_none() {
        return None;
    }
    Some(
        WebGroupPosition::builder()
            .group(group)
            .rank(rank)
            .time(time)
            .agent(agent)
            .number(number)
            .build(),
    )
}

async fn run_list_task_groups(
    state: &LibraryState,
    handle: OperationHandle<'_>,
    caller: &Caller,
    space: &str,
    (options, query): (&PageOptions, &TaskGroupQuery),
) -> Result<TaskGroups, TaskError> {
    let filters = &query.filters;
    let authorized = listing_space(handle, caller, space, filters).await?;
    let space_id = authorized.space.id;
    let identity = space_identity(handle, &space_id.to_string()).await?;
    let list = filters
        .cursor_version(&space_id.to_string())
        .map_err(anyhow::Error::from)?;
    let binding = cursor_binding(format!("task_groups:{list}"), 1, caller);
    let after = group_position(options, &binding)?;
    let group = resolve_group(query.group, after.as_ref().map(|pos| pos.group))?;
    let now = state.now_millis()?;
    let unwanted = group.is_some() || query.without_prompt;
    let prompt = task_list_prompt((state, handle), caller, &authorized, (unwanted, now)).await?;
    let Some(person_id) = filter_person_id(handle, caller, filters).await? else {
        return Ok(empty_task_groups(identity, group, prompt));
    };
    let goal = filter_goal(handle, space_id, filters).await?;
    let db_now = live_database_now(handle.transaction()).await?;
    let tasks = &state.settings().core.tasks;
    let tx = handle.transaction();
    let reader = require_stored_id(caller.person_id())?;
    let excluded = if filters.claimable {
        let tenant = require_stored_id(&caller.tenant_id)?;
        Some(claimable_exclusions(tx, (tenant, space_id, reader), db_now).await?)
    } else {
        None
    };
    let snapshot =
        task_snapshot::for_spaces(tx, &[space_id], None, db_now, tasks.claim_lease).await?;
    let read = GroupRead {
        repository: TaskRepository::builder()
            .connection(tx)
            .snapshot(Some(snapshot))
            .build(),
        filter: listing_filter(
            filters,
            (person_id.as_deref(), goal),
            caller,
            excluded.as_ref(),
        )?,
        space_id,
        binding,
        reader,
        done_after: now
            - i64::try_from(tasks.done_shown_for.as_millis()).map_err(anyhow::Error::from)?,
        page_size: options.page_size,
    };
    let (records, groups, next_cursor) = group_records(&read, group, after.as_ref()).await?;
    Ok(TaskGroups {
        space: Some(identity),
        items: summaries(handle, (state, caller), records, (now, db_now, tasks)).await?,
        groups,
        next_cursor,
        prompt,
    })
}

fn empty_task_groups(
    space: SpaceIdentity,
    group: Option<TaskGroup>,
    prompt: Option<TaskListPrompt>,
) -> TaskGroups {
    TaskGroups {
        space: Some(space),
        items: Vec::new(),
        groups: group.is_none().then(empty_groups),
        next_cursor: None,
        prompt,
    }
}

fn connect_prompt() -> TaskListPrompt {
    TaskListPrompt::Connect {
        connect_message: None,
        connect_step: None,
        connected_tool: None,
        join_prompt: None,
        label: "Connect your tool".into(),
    }
}

async fn task_list_prompt(
    (state, handle): (&LibraryState, OperationHandle<'_>),
    caller: &Caller,
    authorized: &AuthorizedSpace,
    (unwanted, now): (bool, i64),
) -> Result<Option<TaskListPrompt>, TaskError> {
    if unwanted
        || caller.is_agent()
        || authorized.role == SpaceRole::Viewer
        || authorized.space.state == "archived"
    {
        return Ok(None);
    }
    let now = stored_time(now)?.with_timezone(&Utc);
    let tenant_id = require_stored_id(&caller.tenant_id)?;
    let reader_id = require_stored_id(&caller.person_id)?;
    let tx = handle.transaction();
    let writable_ids: HashSet<Uuid> = MemberRepository::builder()
        .connection(tx)
        .build()
        .active_agents_for_sponsor(authorized.space.id, reader_id)
        .await?
        .into_iter()
        .filter(|row| {
            SpaceRole::try_from(row.role.as_str())
                .is_ok_and(|role| role.for_agent() != SpaceRole::Viewer)
        })
        .filter_map(|row| row.agent_id)
        .collect();
    let eligible: Vec<(Uuid, String)> = if writable_ids.is_empty() {
        Vec::new()
    } else {
        state
            .connected_agents_for_sponsor(tx, tenant_id, reader_id, now)
            .await?
            .into_iter()
            .filter(|(id, _)| writable_ids.contains(id))
            .collect()
    };
    let (agent, label) = match eligible.as_slice() {
        [] => return Ok(Some(connect_prompt())),
        [(id, name)] => (
            Some(TaskListPromptAgent {
                id: id.to_string(),
                name: name.clone(),
            }),
            format!("Copy a prompt for {name}"),
        ),
        _ => (None, "Copy a prompt for your agent".into()),
    };
    let link = prompt_link(state.settings(), tx, &caller.tenant_id, authorized).await?;
    Ok(Some(TaskListPrompt::Copy {
        agent,
        label,
        text: format!("Start a task in {}: {link}", authorized.slug),
    }))
}

async fn prompt_link(
    settings: &LibrarySettings,
    tx: &DatabaseTransaction,
    tenant_id: &str,
    authorized: &AuthorizedSpace,
) -> Result<String, TaskError> {
    if settings.released.contains(SHORT_LINKS_SURFACE) {
        return Ok(short_link_address(
            &settings.web_base,
            LinkKind::Space,
            &authorized.space.link_token,
        ));
    }
    let namespace = space_namespace(tx, tenant_id)
        .await
        .map_err(anyhow::Error::from)?;
    Ok(space_address(
        &settings.web_base,
        &namespace.slug,
        &authorized.slug,
    ))
}

async fn group_records(
    read: &GroupRead<'_, impl ConnectionTrait>,
    group: Option<TaskGroup>,
    after: Option<&GroupPosition>,
) -> Result<(Vec<task::Model>, Option<Vec<TaskGroupPage>>, Option<String>), TaskError> {
    Ok(match group {
        Some(group) => {
            let page = read.page(group, after).await?;
            (page.items, None, page.next_cursor)
        }
        None => {
            let (records, groups) = read.first_pages().await?;
            (records, Some(groups), None)
        }
    })
}

pub(super) async fn summaries(
    handle: OperationHandle<'_>,
    (state, caller): (&LibraryState, &Caller),
    records: Vec<task::Model>,
    (now, db_now, timers): (i64, chrono::DateTime<chrono::Utc>, &TaskSettings),
) -> Result<Vec<TaskSummary>, TaskError> {
    let waiting_holding = waiting_holding_for(handle, &records, db_now).await?;
    hydrate_summaries(
        handle,
        (state, caller),
        records,
        (now, timers),
        waiting_holding,
    )
    .await
}

#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
struct SummaryLookups {
    parents: HashMap<Uuid, ParentTask>,
    goals: HashMap<Uuid, TaskGoal>,
    open_results: HashMap<Uuid, space_person_request::Model>,
    latest_results: HashMap<Uuid, space_task_result::Model>,
    last_accepted: HashMap<Uuid, i64>,
    latest_verdicts: HashMap<Uuid, space_task_verdict::Model>,
    waiting_holding: HashMap<Uuid, space_person_request::Model>,
    names: HashMap<String, String>,
    former: HashSet<String>,
    episodes: HashMap<Uuid, HoldEpisodes>,
    blocked: HashMap<Uuid, Vec<TaskFlag>>,
    empty: HoldEpisodes,
}

impl SummaryLookups {
    fn build_one(
        &mut self,
        record: task::Model,
        (now, timers, settings): (i64, &TaskSettings, &LibrarySettings),
    ) -> Result<TaskSummary, TaskError> {
        let id = record.id;
        let planner_person_id = record.planner_person_id;
        let pause = self.episodes.get(&record.space_id).unwrap_or(&self.empty);
        let (mut task, _) = named_task(
            record,
            &self.names,
            (now, pause, timers, settings),
            true,
            (&self.parents, &self.goals),
        )?;
        task.person_former = self.former.contains(&task.person_id);
        if let Some(request) = self.waiting_holding.remove(&id) {
            task.waiting_request = Some(waiting_request_record(
                request,
                (&self.names, &self.former),
                settings,
            )?);
        }
        let result_row = self.latest_results.get(&id);
        let latest_verdict = result_row.and_then(|row| self.latest_verdicts.get(&row.id));
        let context = TaskReviewContext {
            result_row,
            open_result: self.open_results.remove(&id),
            latest_verdict,
            last_accepted_version: self.last_accepted.get(&id).copied(),
            used_by: used_by_name(result_row.and_then(|row| row.used_by_agent_id), &self.names)?,
            settings,
            planner_person_id,
        };
        apply_task_review(&mut task, context, (&self.names, &self.former), true)?;
        task.flags
            .extend(self.blocked.remove(&id).into_iter().flatten());
        Ok(TaskSummary::from(task))
    }
}

async fn hydrate_summaries(
    handle: OperationHandle<'_>,
    (state, caller): (&LibraryState, &Caller),
    records: Vec<task::Model>,
    (now, timers): (i64, &TaskSettings),
    waiting_holding: HashMap<Uuid, space_person_request::Model>,
) -> Result<Vec<TaskSummary>, TaskError> {
    let space = records.first().map(|row| row.space_id);
    let parents = parents_for((state, Some(caller)), handle, &records).await?;
    let goals = goals_for(handle, &records).await?;
    let (open_results, latest_results, last_accepted, latest_verdicts) =
        summary_review_context(handle, &records).await?;
    let (names, former) = names_for_with_former(
        caller,
        handle,
        &records,
        open_results
            .values()
            .chain(waiting_holding.values())
            .filter_map(|row| row.waits_on.map(|id| id.to_string())),
    )
    .await?;
    let episodes = task_episodes(handle.transaction(), &records).await?;
    let blocked = blocked_flags((state, Some(caller)), handle.transaction(), &records).await?;
    let mut lookups = SummaryLookups::builder()
        .parents(parents)
        .goals(goals)
        .open_results(open_results)
        .latest_results(latest_results)
        .last_accepted(last_accepted)
        .latest_verdicts(latest_verdicts)
        .waiting_holding(waiting_holding)
        .names(names)
        .former(former)
        .episodes(episodes)
        .blocked(blocked)
        .empty(HoldEpisodes::default())
        .build();
    let mut tasks = records
        .into_iter()
        .map(|record| lookups.build_one(record, (now, timers, state.settings())))
        .collect::<Result<Vec<_>, TaskError>>()?;
    conceal_summaries((state, caller), handle, space, &mut tasks).await?;
    let slots = summary_slots(&mut tasks);
    add_agent_marks(state, handle.transaction(), &caller.tenant_id, slots).await?;
    Ok(tasks)
}

async fn conceal_summaries(
    (state, caller): (&LibraryState, &Caller),
    handle: OperationHandle<'_>,
    space: Option<Uuid>,
    tasks: &mut [TaskSummary],
) -> Result<(), TaskError> {
    let words = task_request_words((state, handle.transaction()), caller).await?;
    if let (Some(space), Some(words)) = (space, words) {
        let slug = space_identity(handle, &space.to_string()).await?.slug;
        for task in tasks {
            for request in task
                .waiting_request
                .iter_mut()
                .chain(&mut task.review_request)
            {
                conceal_task_request(request, &words, &slug);
            }
        }
    }
    Ok(())
}

type SummaryReviewMaps = (
    HashMap<Uuid, space_person_request::Model>,
    HashMap<Uuid, space_task_result::Model>,
    HashMap<Uuid, i64>,
    HashMap<Uuid, space_task_verdict::Model>,
);

async fn summary_review_context(
    handle: OperationHandle<'_>,
    records: &[task::Model],
) -> Result<SummaryReviewMaps, TaskError> {
    let done_ids: Vec<_> = records
        .iter()
        .filter(|row| row.state == "done")
        .map(|row| row.id)
        .collect();
    let open_results = PersonRequestRepository::builder()
        .connection(handle.transaction())
        .build()
        .open_results_for_tasks(&done_ids)
        .await?
        .into_iter()
        .filter_map(|row| row.from_task_id.map(|task_id| (task_id, row)))
        .collect();
    let latest_results = TaskResultRepository::builder()
        .connection(handle.transaction())
        .build()
        .latest_for_tasks(&done_ids)
        .await?;
    let last_accepted = TaskResultRepository::builder()
        .connection(handle.transaction())
        .build()
        .last_accepted_versions(&done_ids)
        .await?;
    let result_ids: Vec<_> = latest_results.values().map(|row| row.id).collect();
    let latest_verdicts = TaskVerdictRepository::builder()
        .connection(handle.transaction())
        .build()
        .latest_for_results(&result_ids)
        .await?;
    Ok((open_results, latest_results, last_accepted, latest_verdicts))
}

#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
struct GroupRead<'a, C> {
    repository: TaskRepository<'a, C>,
    filter: TaskListFilter<'a>,
    space_id: Uuid,
    binding: CursorBinding,
    reader: Uuid,
    done_after: i64,
    page_size: u64,
}

impl<C: ConnectionTrait> GroupRead<'_, C> {
    async fn first_pages(&self) -> Result<(Vec<task::Model>, Vec<TaskGroupPage>), TaskError> {
        let counts: HashMap<_, _> = self
            .repository
            .group_counts(self.space_id, &self.filter, self.done_after)
            .await?
            .into_iter()
            .collect();
        let mut items = Vec::new();
        let mut groups = empty_groups();
        for entry in &mut groups {
            entry.count = counts.get(entry.group.as_str()).copied().unwrap_or(0) as u64;
            if entry.count > 0 {
                let page = self.page(entry.group, None).await?;
                items.extend(page.items);
                entry.next_cursor = page.next_cursor;
            }
        }
        Ok((items, groups))
    }

    async fn page(
        &self,
        group: TaskGroup,
        after: Option<&GroupPosition>,
    ) -> Result<Page<task::Model>, TaskError> {
        let mut records = self
            .repository
            .list_group(GroupQuery {
                space_id: self.space_id,
                filter: &self.filter,
                group,
                after,
                limit: self.page_size + 1,
                reader: self.reader,
                done_after: self.done_after,
            })
            .await?;
        let has_more = records.len() as u64 > self.page_size;
        records.truncate(self.page_size as usize);
        let next_cursor = records.last().filter(|_| has_more).map(|row| {
            let key = group_sort_key(group, &row.task, row.flag, row.time);
            encode_keyset(&self.binding, SortKey::Text(key), row.task.id)
        });
        Ok(Page {
            items: records.into_iter().map(|row| row.task).collect(),
            next_cursor,
        })
    }
}

fn empty_groups() -> Vec<TaskGroupPage> {
    TaskGroup::ORDER
        .into_iter()
        .map(|group| TaskGroupPage {
            group,
            count: 0,
            next_cursor: None,
        })
        .collect()
}

fn group_sort_key(group: TaskGroup, task: &task::Model, flag: i32, time: Option<i64>) -> String {
    let group_word = group.as_str();
    let number = task.number;
    match group {
        TaskGroup::Planned => {
            let agent = task
                .planner_agent_id
                .or(task.agent_id)
                .map(|id| id.to_string())
                .unwrap_or_default();
            format!("{group_word}:{agent}:{number}")
        }
        TaskGroup::ToReview | TaskGroup::Returned => {
            format!(
                "{group_word}:{flag}:us{}:{number}",
                time.unwrap_or_default()
            )
        }
        TaskGroup::WaitingOnPeople => {
            format!(
                "{group_word}:{flag}:us{}:{number}",
                task.state_changed_at.timestamp_micros()
            )
        }
        TaskGroup::Working => {
            format!(
                "{group_word}:us{}:{number}",
                task.last_activity_at.timestamp_micros()
            )
        }
        _ => format!(
            "{group_word}:us{}:{number}",
            task.state_changed_at.timestamp_micros()
        ),
    }
}

fn group_position(
    options: &PageOptions,
    binding: &CursorBinding,
) -> Result<Option<GroupPosition>, TaskError> {
    let Some(position) =
        decode_keyset(binding, options.cursor.as_deref(), TaskError::InvalidCursor)?
    else {
        return Ok(None);
    };
    let SortKey::Text(value) = position.sort_key else {
        return Err(TaskError::InvalidCursor);
    };
    parse_group_position(&value)
        .map(Some)
        .ok_or(TaskError::InvalidCursor)
}

fn parse_group_position(value: &str) -> Option<GroupPosition> {
    let (group, value) = value.split_once(':')?;
    let (key, number) = value.rsplit_once(':')?;
    let group = TaskGroup::try_from(group).ok()?;
    let number = number.parse::<i64>().ok().filter(|number| *number > 0)?;
    let (flag, time, agent) = match group {
        TaskGroup::Planned => (
            0,
            None,
            if key.is_empty() {
                None
            } else {
                Some(Uuid::parse_str(key).ok()?)
            },
        ),
        TaskGroup::WaitingOnPeople | TaskGroup::ToReview | TaskGroup::Returned => {
            let (flag, time) = key.split_once(':')?;
            let flag = flag
                .parse::<i32>()
                .ok()
                .filter(|flag| matches!(flag, 0 | 1))?;
            (flag, Some(parse_time(time)?), None)
        }
        _ => (0, Some(parse_time(key)?), None),
    };
    Some(GroupPosition {
        group,
        flag,
        time,
        agent,
        number,
    })
}

fn parse_time(value: &str) -> Option<DateTimeWithTimeZone> {
    if let Some(micros) = value.strip_prefix("us") {
        return stored_micros(micros.parse().ok()?);
    }
    let millis = value.parse().ok().filter(|time| valid_wire_time(*time))?;
    stored_time(millis).ok()
}
