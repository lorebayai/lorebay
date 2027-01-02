use chrono::{DateTime, Utc};
use std::collections::{HashMap, HashSet};
use std::sync::Arc;

use anyhow::{Context, Result};
use lorebay_messages::{Catalogs, Value as MsgValue, message};
use lorebay_storage::ScopeKind;
use sea_orm::prelude::DateTimeWithTimeZone;
use sea_orm::sea_query::Expr;
use sea_orm::{ColumnTrait, DatabaseTransaction, EntityTrait, QueryFilter, QueryOrder};
use serde_json::Value;
use typed_builder::TypedBuilder;
use uuid::Uuid;

use super::agent_names::former_person_name;
use super::export_build::{ExportPerson, build_export_people, exportable, load_export_people};
use super::key::{KeyKind, format_key};
use super::live_database_now;
use super::people::PeopleFlags;
use super::person_request_list::effective_requests;
use super::request_reads::RequestRead;
use super::space_hold::HoldEpisodes;
use super::stored_reason::decode_request_prompt;
use super::task_leases::{agent_silent_flag, task_episodes_since};
use super::task_links::load_task_links;
use super::task_results::{ResultVersionContext, hydrate_results_for_tasks, result_version};
use super::task_review::{TaskReviewContext, apply_task_review, used_by_name};
use super::task_verdicts::{VerdictResultMeta, build_verdicts_by_result};
use super::task_verified::VerifiedActorKind;
use super::tasks::{
    apply_returned_task_reason, current_result_versions, goals_for, name_task_state_changer,
    named_checkpoint, named_task, parents_for,
};
use crate::entity::{
    space_agent_file as file, space_checkpoint as checkpoint, space_person_request as request,
    space_task as task, space_task_result as result, space_task_verdict as verdict,
};
use crate::repository::{
    AgentActivityRepository, MemberRepository, PersonRequestRepository, TaskRepository,
    TaskVerdictRepository, held_void_scope, visible_files_query,
};
use crate::{
    Checkpoint, LibrarySettings, LibraryState, OperationHandle, ParentTask, ResultDeliverable,
    Task, TaskGoal, TaskResult, TaskResultVersion, TaskSettings, TaskState, TaskVerdict,
    TombstoneDeliverableRole, messages,
};

pub(super) struct ExportTask {
    pub db_id: Uuid,
    pub id: Uuid,
    pub link_token: String,
    pub result_ids: Vec<Uuid>,
    pub deliverable_scopes: Vec<(ScopeKind, Uuid)>,
    pub task: Task,
    pub agent_sponsor: Option<ExportPerson>,
    pub planner_agent_sponsor: Option<ExportPerson>,
    pub planner_person: Option<ExportPerson>,
    pub state_changed_person: Option<ExportPerson>,
    pub checkpoints: Vec<Checkpoint>,
    pub results: Vec<TaskResultVersion>,
    pub people: Vec<ExportPerson>,
    pub open_questions: Vec<String>,
    pub open_question_ids: Vec<Uuid>,
    pub links: Vec<(String, String)>,
}

pub(super) async fn read_tasks(
    handle: OperationHandle<'_>,
    state: &LibraryState,
    space: Uuid,
    after: Option<Uuid>,
    limit: u64,
) -> Result<(Vec<ExportTask>, Option<Uuid>)> {
    let tx = handle.transaction();
    let db_now = live_database_now(tx).await?;
    let snapshot = super::task_snapshot::for_spaces(
        tx,
        &[space],
        None,
        db_now,
        state.settings().core.tasks.claim_lease,
    )
    .await?;
    let rows = TaskRepository::builder()
        .connection(tx)
        .snapshot(Some(snapshot))
        .build()
        .export_page(space, after, limit)
        .await?;
    let Some(last) = rows.last() else {
        return Ok((Vec::new(), None));
    };
    let next = last.id;
    let tenant = last.tenant_id;
    project_tasks(handle, state, (tenant, space, db_now), rows, next).await
}

pub(super) async fn load_agents(
    tx: &DatabaseTransaction,
    space: Uuid,
) -> Result<(HashMap<Uuid, String>, HashMap<Uuid, Uuid>)> {
    let mut names = HashMap::new();
    let mut sponsors = HashMap::new();
    for row in MemberRepository::builder()
        .connection(tx)
        .build()
        .agents_in_spaces(&[space])
        .await?
    {
        if let (Some(id), Some(name)) = (row.agent_id, row.agent_name) {
            names.insert(id, name);
            sponsors.insert(id, row.account_id);
        }
    }
    Ok((names, sponsors))
}

async fn project_tasks(
    handle: OperationHandle<'_>,
    state: &LibraryState,
    (tenant, space, db_now): (Uuid, Uuid, DateTime<Utc>),
    rows: Vec<task::Model>,
    next: Uuid,
) -> Result<(Vec<ExportTask>, Option<Uuid>)> {
    let tx = handle.transaction();
    let now = state.now_millis()?;
    let (agents, agent_sponsors) = load_agents(tx, space).await?;
    let mut results = TaskResults::load(tx, state, (tenant, space, db_now), &rows, &agents).await?;
    let mut stepped_in = export_stepped_in(handle, state, &rows, db_now).await?;
    let people_map =
        load_people(tx, tenant, &rows, &results, (&agent_sponsors, &stepped_in)).await?;
    let (people, former) = split_people(&people_map);
    let mut names = people.clone();
    names.extend(
        agents
            .iter()
            .map(|(id, name)| (id.to_string(), name.clone())),
    );
    let parents = parents_for((state, None), handle, &rows).await?;
    let goals = goals_for(handle, &rows).await?;
    let last_calls = load_holder_activity(tx, tenant, &rows).await?;
    let episodes = task_episodes_since(tx, &rows, last_calls.values().copied().min())
        .await?
        .remove(&space)
        .unwrap_or_default();
    let context = TaskContext {
        names,
        former,
        agent_sponsors,
        parents,
        goals,
        now,
        episodes,
        timers: &state.settings().core.tasks,
        settings: state.settings(),
    };
    let mut checkpoints = load_checkpoints(tx, &rows, &agents).await?;
    let ids: Vec<_> = rows.iter().map(|row| row.id).collect();
    let lease = state.settings().core.tasks.claim_lease;
    let tenant = rows.first().map(|row| row.tenant_id).unwrap_or_default();
    let mut links = load_task_links((state, None), tx, (tenant, &ids), (db_now, lease)).await?;
    let entries = rows
        .into_iter()
        .map(|row| {
            let linked = links.remove(&row.id).unwrap_or_default();
            let history = checkpoints.remove(&row.id).unwrap_or_default();
            let task_stepped_in = stepped_in.remove(&row.id);
            let last_call = row.holder.and_then(|id| last_calls.get(&id).copied());
            let mut entry = results.project(
                row,
                (history, last_call, task_stepped_in),
                (&context, &people_map, &agents),
            )?;
            linked.apply(&mut entry.task);
            Ok(entry)
        })
        .collect::<Result<_>>()?;
    Ok((entries, Some(next)))
}

struct ExportSteppedIn {
    stepped_in: super::SteppedIn,
    deciders: Vec<Uuid>,
}

async fn export_stepped_in(
    handle: OperationHandle<'_>,
    state: &LibraryState,
    tasks: &[task::Model],
    now: DateTime<Utc>,
) -> Result<HashMap<Uuid, ExportSteppedIn>> {
    let Some(first) = tasks.first() else {
        return Ok(HashMap::new());
    };
    let ids: Vec<_> = tasks.iter().map(|task| task.id).collect();
    let mut answers =
        super::task_stepped_in::task_answers((handle, state), (first.tenant_id, &ids), None, now)
            .await?;
    let mut suggestions: HashMap<Uuid, Vec<_>> = HashMap::new();
    if state
        .settings()
        .released
        .contains(crate::SUGGESTIONS_SURFACE)
    {
        let rows = crate::repository::MemberSuggestionRepository::builder()
            .connection(handle.transaction())
            .build()
            .addressed_for_tasks(first.tenant_id, first.space_id, &ids)
            .await?;
        let refs: Vec<_> = tasks.iter().collect();
        for item in
            super::suggestions::hydrate_suggestions(state, handle.transaction(), (&refs, &[]), rows)
                .await?
        {
            if let Some(task) = item.task_id.as_ref().and_then(|id| {
                tasks
                    .iter()
                    .find(|task| super::encode_task_id(task.random_id) == *id)
            }) {
                suggestions
                    .entry(task.id)
                    .or_default()
                    .push(RequestRead::Full(item));
            }
        }
    }
    Ok(ids
        .into_iter()
        .map(|id| {
            let raw_answers = answers.remove(&id).unwrap_or_default();
            let deciders = raw_answers
                .iter()
                .filter_map(|(_, decider)| *decider)
                .collect();
            let answers = raw_answers.into_iter().map(|(answer, _)| answer).collect();
            (
                id,
                ExportSteppedIn {
                    stepped_in: super::SteppedIn {
                        suggestions: suggestions.remove(&id).unwrap_or_default(),
                        answers,
                    },
                    deciders,
                },
            )
        })
        .collect())
}

fn split_people(
    people_map: &HashMap<String, (String, bool)>,
) -> (HashMap<String, String>, HashSet<String>) {
    let mut names = HashMap::with_capacity(people_map.len());
    let mut former = HashSet::new();
    for (id, (name, is_former)) in people_map {
        names.insert(id.clone(), name.clone());
        if *is_former {
            former.insert(id.clone());
        }
    }
    (names, former)
}

fn parse_opt_uuid(value: Option<&str>) -> Option<Uuid> {
    Uuid::parse_str(value?).ok()
}

fn collect_verdict_person_ids(verdicts: &[TaskVerdict], ids: &mut Vec<Uuid>) {
    for verdict in verdicts {
        ids.extend(parse_opt_uuid(Some(&verdict.by.id)));
        ids.extend(
            verdict
                .voided_by
                .as_ref()
                .and_then(|p| parse_opt_uuid(Some(&p.id))),
        );
        ids.extend(
            verdict
                .relay
                .as_ref()
                .and_then(|r| parse_opt_uuid(Some(&r.sponsor.id))),
        );
    }
}

fn collect_result_person_ids(result: &TaskResult, ids: &mut Vec<Uuid>) {
    for deliverable in &result.deliverables {
        match deliverable {
            ResultDeliverable::File(f) => {
                ids.extend(
                    f.file
                        .added_by
                        .as_ref()
                        .and_then(|p| parse_opt_uuid(Some(&p.id))),
                );
                ids.extend(
                    f.file
                        .link
                        .as_ref()
                        .and_then(|l| parse_opt_uuid(Some(&l.recorded_for_person_id))),
                );
            }
            ResultDeliverable::Tombstone(t) => {
                ids.extend(parse_opt_uuid(
                    t.tombstone_values.get("by_id").and_then(Value::as_str),
                ));
            }
        }
    }
    for item in &result.verified {
        for outcome in &item.outcomes {
            if outcome.by.kind == VerifiedActorKind::Person {
                ids.extend(parse_opt_uuid(Some(&outcome.by.id)));
            }
        }
        let by = item
            .evidence_tombstone
            .as_ref()
            .and_then(|t| t.tombstone_values.get("by_id"))
            .and_then(Value::as_str);
        ids.extend(parse_opt_uuid(by));
    }
}

fn collect_loaded_person_ids(results: &TaskResults) -> Vec<Uuid> {
    let mut ids = Vec::new();
    for verdicts in results.verdicts.values() {
        collect_verdict_person_ids(verdicts, &mut ids);
    }
    for hydrated in results.hydrated.values() {
        collect_result_person_ids(hydrated, &mut ids);
    }
    ids
}

fn collect_stepped_in_person_ids(stepped_in: &super::SteppedIn, ids: &mut Vec<Uuid>) {
    for suggestion in &stepped_in.suggestions {
        if let RequestRead::Full(item) = suggestion {
            ids.push(item.author.id);
        }
    }
    for answer in &stepped_in.answers {
        if let RequestRead::Full(item) = answer {
            ids.extend(
                item.resolution
                    .as_ref()
                    .and_then(|r| r.by.as_ref())
                    .and_then(|by| parse_opt_uuid(Some(&by.id))),
            );
        }
    }
}

async fn load_people(
    tx: &DatabaseTransaction,
    tenant: Uuid,
    tasks: &[task::Model],
    results: &TaskResults,
    (agent_sponsors, stepped_in): (&HashMap<Uuid, Uuid>, &HashMap<Uuid, ExportSteppedIn>),
) -> Result<HashMap<String, (String, bool)>> {
    let mut stepped_in_ids = Vec::new();
    for entry in stepped_in.values() {
        collect_stepped_in_person_ids(&entry.stepped_in, &mut stepped_in_ids);
        stepped_in_ids.extend(entry.deciders.iter().copied());
    }
    let ids: Vec<Uuid> = tasks
        .iter()
        .flat_map(|row| {
            [
                Some(row.person_id),
                row.planner_person_id,
                row.state_changed_by,
            ]
        })
        .flatten()
        .chain(agent_sponsors.values().copied())
        .chain(results.requests.values().filter_map(|r| r.waits_on))
        .chain(
            results
                .open
                .requests
                .values()
                .flatten()
                .filter_map(|r| r.waits_on),
        )
        .chain(results.rows.values().flatten().map(|row| row.person_id))
        .chain(collect_loaded_person_ids(results))
        .chain(stepped_in_ids)
        .collect();
    Ok(load_export_people(tx, &tenant.to_string(), ids).await?)
}

async fn load_holder_activity(
    tx: &DatabaseTransaction,
    tenant: Uuid,
    tasks: &[task::Model],
) -> Result<HashMap<Uuid, DateTimeWithTimeZone>> {
    let holders = tasks
        .iter()
        .filter(|row| row.state == "waiting")
        .filter_map(|row| row.holder);
    Ok(AgentActivityRepository::builder()
        .connection(tx)
        .build()
        .last_calls(tenant, holders.collect())
        .await?)
}

async fn load_checkpoints(
    tx: &DatabaseTransaction,
    tasks: &[task::Model],
    agents: &HashMap<Uuid, String>,
) -> Result<HashMap<Uuid, Vec<Checkpoint>>> {
    let rows = checkpoint::Entity::find()
        .filter(checkpoint::Column::TaskId.is_in(tasks.iter().map(|row| row.id)))
        .order_by_asc(checkpoint::Column::CreatedAt)
        .order_by_asc(checkpoint::Column::Id)
        .all(tx)
        .await?;
    let mut grouped = HashMap::<_, Vec<_>>::new();
    for row in rows {
        grouped
            .entry(row.task_id)
            .or_default()
            .push(named_checkpoint(agents, row)?);
    }
    Ok(grouped)
}

fn attach_export_stepped_in(
    task: &mut Task,
    task_stepped_in: Option<ExportSteppedIn>,
    former: &HashSet<String>,
) -> Vec<Uuid> {
    let Some(mut loaded) = task_stepped_in.filter(|_| task.result.is_some()) else {
        return Vec::new();
    };
    for suggestion in &mut loaded.stepped_in.suggestions {
        if let RequestRead::Full(item) = suggestion {
            item.author.former = former.contains(&item.author.id.to_string());
        }
    }
    task.stepped_in = Some(loaded.stepped_in);
    loaded.deciders
}

struct TaskContext<'a> {
    names: HashMap<String, String>,
    former: HashSet<String>,
    agent_sponsors: HashMap<Uuid, Uuid>,
    parents: HashMap<Uuid, ParentTask>,
    goals: HashMap<Uuid, TaskGoal>,
    now: i64,
    episodes: HoldEpisodes,
    timers: &'a TaskSettings,
    settings: &'a LibrarySettings,
}

struct TaskResults {
    rows: HashMap<Uuid, Vec<result::Model>>,
    hydrated: HashMap<Uuid, TaskResult>,
    deliverables: HashMap<Uuid, Vec<(Uuid, Option<Uuid>)>>,
    verdicts: HashMap<Uuid, Vec<TaskVerdict>>,
    latest_verdicts: HashMap<Uuid, verdict::Model>,
    requests: HashMap<Uuid, request::Model>,
    open: OpenExtras,
    catalogs: Arc<Catalogs>,
}

async fn open_review_requests(
    tx: &DatabaseTransaction,
    tasks: &[task::Model],
) -> Result<HashMap<Uuid, request::Model>> {
    let done_ids = tasks
        .iter()
        .filter(|row| row.state == "done")
        .map(|row| row.id)
        .collect::<Vec<_>>();
    Ok(PersonRequestRepository::builder()
        .connection(tx)
        .build()
        .open_results_for_tasks(&done_ids)
        .await?
        .into_iter()
        .filter_map(|row| row.from_task_id.map(|task_id| (task_id, row)))
        .collect())
}

#[derive(Clone, Debug, Default, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
struct OpenExtras {
    #[builder(default = HashMap::new())]
    requests: HashMap<Uuid, Vec<request::Model>>,
    #[builder(default = HashMap::new())]
    links: HashMap<Uuid, Vec<(Uuid, String, String)>>,
}

#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
struct TaskExtras {
    deliverable_scopes: Vec<(ScopeKind, Uuid)>,
    open_questions: Vec<String>,
    open_question_ids: Vec<Uuid>,
    links: Vec<(String, String)>,
    person_ids: Vec<Uuid>,
}

async fn load_open_extras(
    tx: &DatabaseTransaction,
    tasks: &[task::Model],
    db_now: DateTime<Utc>,
) -> Result<OpenExtras> {
    let mut open = OpenExtras::default();
    let open_ids: Vec<_> = tasks
        .iter()
        .filter(|r| r.state != "done")
        .map(|r| r.id)
        .collect();
    if open_ids.is_empty() {
        return Ok(open);
    }
    let candidates = request::Entity::find()
        .filter(request::Column::FromTaskId.is_in(open_ids.clone()))
        .filter(held_void_scope())
        .filter(request::Column::Kind.is_in(["question", "approval"]))
        .filter(exportable(
            ScopeKind::Record,
            Expr::col((request::Entity, request::Column::Id)),
        ))
        .order_by_asc(request::Column::CreatedAt)
        .all(tx)
        .await?;
    effective_requests(tx, &candidates, db_now)
        .await?
        .into_iter()
        .filter(|r| r.status == "pending")
        .filter_map(|r| Some((r.from_task_id?, r)))
        .for_each(|(id, r)| open.requests.entry(id).or_default().push(r));
    let file_rows = visible_files_query()
        .filter(file::Column::TaskId.is_in(open_ids))
        .filter(file::Column::LinkAddress.is_not_null())
        .order_by_asc(file::Column::CreatedAt)
        .all(tx)
        .await?;
    for row in file_rows {
        if let (Some(id), Some(url)) = (row.task_id, row.link_address) {
            let label = row
                .link_title
                .or(row.file_name)
                .unwrap_or_else(|| url.clone());
            open.links.entry(id).or_default().push((row.id, label, url));
        }
    }
    Ok(open)
}

impl TaskResults {
    async fn load(
        tx: &DatabaseTransaction,
        state: &LibraryState,
        (tenant, space, db_now): (Uuid, Uuid, DateTime<Utc>),
        tasks: &[task::Model],
        agents: &HashMap<Uuid, String>,
    ) -> Result<Self> {
        let task_numbers: HashMap<_, _> = tasks.iter().map(|row| (row.id, row.number)).collect();
        let rows = result::Entity::find()
            .filter(result::Column::TaskId.is_in(tasks.iter().map(|row| row.id)))
            .filter(result::Column::CheckpointId.is_null())
            .filter(exportable(
                ScopeKind::Version,
                Expr::col((result::Entity, result::Column::Id)),
            ))
            .order_by_asc(result::Column::Version)
            .all(tx)
            .await?;
        let tenant = tenant.to_string();
        let mut deliverables = HashMap::<_, Vec<_>>::new();
        let mut hydrated = hydrate_results_for_tasks(
            tx,
            (&tenant, space, None),
            (&task_numbers, agents, state.settings()),
            &rows,
            |result, file, version| {
                deliverables
                    .entry(result)
                    .or_default()
                    .push((file, version));
            },
        )
        .await?;
        name_deleted_links(&mut hydrated);
        let (verdicts, latest_verdicts) =
            load_export_verdicts(tx, state, &tenant, (&task_numbers, &rows)).await?;
        let mut grouped = HashMap::<_, Vec<_>>::new();
        for row in rows {
            grouped.entry(row.task_id).or_default().push(row);
        }
        let requests = open_review_requests(tx, tasks).await?;
        let open = load_open_extras(tx, tasks, db_now).await?;
        Ok(Self {
            rows: grouped,
            hydrated,
            deliverables,
            verdicts,
            latest_verdicts,
            requests,
            open,
            catalogs: state.settings().catalogs.clone(),
        })
    }

    fn project(
        &mut self,
        row: task::Model,
        (checkpoints, last_call, task_stepped_in): (
            Vec<Checkpoint>,
            Option<DateTimeWithTimeZone>,
            Option<ExportSteppedIn>,
        ),
        (context, people_map, agents): (&TaskContext<'_>, &PeopleFlags, &HashMap<Uuid, String>),
    ) -> Result<ExportTask> {
        let rows = self.rows.remove(&row.id).unwrap_or_default();
        let open_result = self.requests.remove(&row.id);
        let last_accepted = rows
            .iter()
            .rev()
            .find(|row| row.review_state == "accepted")
            .map(|row| row.version);
        let id = row.random_id;
        let link_token = row.link_token.clone();
        let mut task = self.build_base_task(
            (&row, &rows),
            (open_result.as_ref(), last_accepted),
            (last_call, context),
        )?;
        let stepped_in_deciders =
            attach_export_stepped_in(&mut task, task_stepped_in, &context.former);
        let version_context = ResultVersionContext {
            names: &context.names,
            former: &context.former,
            agents,
            open_result: open_result.as_ref(),
            last_accepted,
        };
        let (agent_sponsor, planner_agent_sponsor, planner_person, state_changed_person) =
            task_export_actors(&row, &task, people_map, &context.agent_sponsors);
        let extras = self.take_task_extras(row.id, &rows, people_map);
        let result_ids = rows.iter().map(|row| row.id).collect();
        let results = self.project_versions(&row, rows, &version_context)?;
        let mut person_ids = collect_task_person_ids(&row, &task, &results);
        person_ids.extend(stepped_in_deciders);
        person_ids.extend(agent_sponsor.as_ref().map(|p| p.id));
        person_ids.extend(planner_agent_sponsor.as_ref().map(|p| p.id));
        person_ids.extend(extras.person_ids);
        let people = build_export_people(person_ids, people_map);
        Ok(ExportTask {
            db_id: row.id,
            id,
            link_token,
            result_ids,
            deliverable_scopes: extras.deliverable_scopes,
            task,
            agent_sponsor,
            planner_agent_sponsor,
            planner_person,
            state_changed_person,
            people,
            checkpoints,
            results,
            open_questions: extras.open_questions,
            open_question_ids: extras.open_question_ids,
            links: extras.links,
        })
    }

    fn build_base_task(
        &self,
        (row, rows): (&task::Model, &[result::Model]),
        (open_result, last_accepted): (Option<&request::Model>, Option<i64>),
        (last_call, context): (Option<DateTimeWithTimeZone>, &TaskContext<'_>),
    ) -> Result<Task> {
        let (mut task, _) = named_task(
            row.clone(),
            &context.names,
            (
                context.now,
                &context.episodes,
                context.timers,
                context.settings,
            ),
            true,
            (&context.parents, &context.goals),
        )?;
        task.person_former = context.former.contains(&task.person_id);
        self.apply_task_state(
            &mut task,
            (row, rows),
            (open_result, last_accepted),
            (last_call, context),
        )?;
        Ok(task)
    }

    fn apply_task_state(
        &self,
        task: &mut Task,
        (row, rows): (&task::Model, &[result::Model]),
        (open_result, last_accepted): (Option<&request::Model>, Option<i64>),
        (last_call, context): (Option<DateTimeWithTimeZone>, &TaskContext<'_>),
    ) -> Result<()> {
        task.result = current_result_versions(row)
            .find_map(|version| rows.iter().find(|result| result.version == version))
            .and_then(|row| self.hydrated.get(&row.id).cloned());
        let silence = (context.now, context.timers.stalled_after);
        if task.state == TaskState::Waiting
            && let Some(flag) = agent_silent_flag(last_call, silence, &context.episodes)
        {
            task.flags.push(flag);
        }
        self.apply_review(
            task,
            rows,
            context,
            (open_result, last_accepted, row.planner_person_id),
        )?;
        name_task_state_changer(task, &context.names)?;
        Ok(())
    }

    fn take_task_extras(
        &mut self,
        task_id: Uuid,
        rows: &[result::Model],
        people: &HashMap<String, (String, bool)>,
    ) -> TaskExtras {
        let mut deliverable_scopes = self.take_deliverable_scopes(rows);
        let links: Vec<_> = self
            .open
            .links
            .remove(&task_id)
            .unwrap_or_default()
            .into_iter()
            .map(|(file_id, label, address)| {
                deliverable_scopes.push((ScopeKind::File, file_id));
                (label, address)
            })
            .collect();
        let open_reqs = self.open.requests.remove(&task_id).unwrap_or_default();
        let person_ids: Vec<Uuid> = open_reqs.iter().filter_map(|req| req.waits_on).collect();
        let open_question_ids: Vec<Uuid> = open_reqs.iter().map(|req| req.id).collect();
        let open_questions: Vec<_> = open_reqs
            .into_iter()
            .map(|req| format_open_question(req, people, &self.catalogs))
            .collect();
        TaskExtras::builder()
            .deliverable_scopes(deliverable_scopes)
            .open_questions(open_questions)
            .open_question_ids(open_question_ids)
            .links(links)
            .person_ids(person_ids)
            .build()
    }

    fn take_deliverable_scopes(&mut self, rows: &[result::Model]) -> Vec<(ScopeKind, Uuid)> {
        rows.iter()
            .filter_map(|row| self.deliverables.remove(&row.id))
            .flatten()
            .flat_map(|(file, version)| {
                [(ScopeKind::File, file)]
                    .into_iter()
                    .chain(version.map(|id| (ScopeKind::Version, id)))
            })
            .collect()
    }

    fn project_versions(
        &mut self,
        task: &task::Model,
        rows: Vec<result::Model>,
        context: &ResultVersionContext<'_>,
    ) -> Result<Vec<TaskResultVersion>> {
        rows.into_iter()
            .map(|result_row| {
                let hydrated = self
                    .hydrated
                    .remove(&result_row.id)
                    .context("Missing hydrated task result")?;
                let verdicts = self.verdicts.remove(&result_row.id).unwrap_or_default();
                Ok(result_version(
                    task, result_row, hydrated, verdicts, context,
                )?)
            })
            .collect()
    }

    fn apply_review(
        &self,
        task: &mut Task,
        rows: &[result::Model],
        context: &TaskContext<'_>,
        (open_result, last_accepted, planner_person_id): (
            Option<&request::Model>,
            Option<i64>,
            Option<Uuid>,
        ),
    ) -> Result<()> {
        let Some(row) = rows
            .iter()
            .find(|row| row.version > 0 && row.version == task.result_version)
        else {
            return Ok(());
        };
        let latest = self.latest_verdicts.get(&row.id);
        if task.state == TaskState::Done {
            task.verdicts = self.verdicts.get(&row.id).cloned().unwrap_or_default();
            let used_by = used_by_name(row.used_by_agent_id, &context.names)?;
            apply_task_review(
                task,
                TaskReviewContext {
                    result_row: Some(row),
                    open_result: open_result.cloned(),
                    latest_verdict: latest,
                    last_accepted_version: last_accepted,
                    used_by,
                    settings: context.settings,
                    planner_person_id,
                },
                (&context.names, &context.former),
                true,
            )?;
        } else if matches!(task.state, TaskState::Working | TaskState::Waiting)
            && row.review_state == "changes_requested"
        {
            apply_returned_task_reason(task, latest)?;
        }
        Ok(())
    }
}

async fn load_export_verdicts(
    tx: &DatabaseTransaction,
    state: &LibraryState,
    tenant: &str,
    (task_numbers, rows): (&HashMap<Uuid, i64>, &[result::Model]),
) -> Result<(
    HashMap<Uuid, Vec<TaskVerdict>>,
    HashMap<Uuid, verdict::Model>,
)> {
    let result_meta: HashMap<_, _> = rows
        .iter()
        .filter_map(|row| {
            let task_number = task_numbers.get(&row.task_id)?;
            Some((
                row.id,
                VerdictResultMeta {
                    task_id: row.task_id,
                    version: row.version,
                    agent_id: row.agent_id,
                    task_key: format_key(KeyKind::Task, *task_number),
                },
            ))
        })
        .collect();
    let verdict_rows = TaskVerdictRepository::builder()
        .connection(tx)
        .build()
        .for_results(&result_meta.keys().copied().collect::<Vec<_>>())
        .await?;
    let verdicts =
        build_verdicts_by_result((state, None), (tx, tenant), &result_meta, &verdict_rows).await?;
    let mut latest = HashMap::new();
    for row in verdict_rows {
        let is_latest = verdicts
            .get(&row.task_result_id)
            .and_then(|list| list.iter().rfind(|verdict| verdict.voided_by.is_none()))
            .is_some_and(|standing| standing.sequence == row.sequence);
        if is_latest {
            latest.insert(row.task_result_id, row);
        }
    }
    Ok((verdicts, latest))
}

type TaskExportActors = (
    Option<ExportPerson>,
    Option<ExportPerson>,
    Option<ExportPerson>,
    Option<ExportPerson>,
);

fn task_export_actors(
    row: &task::Model,
    task: &Task,
    people_map: &HashMap<String, (String, bool)>,
    agent_sponsors: &HashMap<Uuid, Uuid>,
) -> TaskExportActors {
    let export_person = |id: Uuid| {
        let (name, former) = people_map.get(&id.to_string())?;
        Some(
            ExportPerson::builder()
                .id(id)
                .name(name.clone())
                .former(*former)
                .build(),
        )
    };
    let sponsor_of = |id: Option<&str>| {
        let id = Uuid::parse_str(id?).ok()?;
        let person = agent_sponsors.get(&id)?;
        export_person(*person)
    };
    (
        sponsor_of(task.agent_id.as_deref()),
        sponsor_of(task.planner_agent_id.as_deref()),
        row.planner_person_id.and_then(export_person),
        row.state_changed_by.and_then(export_person),
    )
}

fn collect_task_person_ids(
    row: &task::Model,
    task: &Task,
    results: &[TaskResultVersion],
) -> Vec<Uuid> {
    let mut ids: Vec<Uuid> = [
        Some(row.person_id),
        row.planner_person_id,
        row.state_changed_by,
    ]
    .into_iter()
    .flatten()
    .collect();
    if let Some(RequestRead::Full(req)) = &task.review_request {
        ids.extend(
            req.waits_on
                .as_ref()
                .and_then(|p| parse_opt_uuid(Some(&p.id))),
        );
    }
    for version in results {
        ids.extend(parse_opt_uuid(Some(&version.person_id)));
        collect_verdict_person_ids(&version.verdicts, &mut ids);
        collect_result_person_ids(&version.result, &mut ids);
    }
    if let Some(stepped_in) = &task.stepped_in {
        collect_stepped_in_person_ids(stepped_in, &mut ids);
    }
    ids
}

fn format_open_question(
    row: request::Model,
    people: &HashMap<String, (String, bool)>,
    catalogs: &lorebay_messages::Catalogs,
) -> String {
    let key = row
        .number
        .map_or_else(|| row.id.to_string(), |n| format_key(KeyKind::Request, n));
    let prompt = decode_request_prompt(&row, catalogs).map_or(row.kind, |decoded| decoded.text);
    match row.waits_on.and_then(|id| people.get(&id.to_string())) {
        Some((name, former)) => message!(
            messages,
            "export-task-open-question-waiting",
            key = MsgValue::Text(key),
            prompt = MsgValue::Text(prompt),
            name = MsgValue::Text(former_person_name(name, *former))
        ),
        None => message!(
            messages,
            "export-task-open-question",
            key = MsgValue::Text(key),
            prompt = MsgValue::Text(prompt)
        ),
    }
    .english()
}

fn name_deleted_links(hydrated: &mut HashMap<Uuid, TaskResult>) {
    for result in hydrated.values_mut() {
        for deliverable in &mut result.deliverables {
            if let ResultDeliverable::Tombstone(deleted) = deliverable
                && deleted.role == TombstoneDeliverableRole::Link
            {
                deleted.name = "Deleted link".to_owned();
            }
        }
        for item in &mut result.verified {
            if let Some(deleted) = item.evidence_tombstone.as_mut()
                && deleted.role == TombstoneDeliverableRole::Link
            {
                deleted.name = "Deleted link".to_owned();
            }
        }
    }
}
