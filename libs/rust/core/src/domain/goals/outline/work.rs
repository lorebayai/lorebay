use chrono::{DateTime, FixedOffset, Utc};
use lorebay_messages::{Value, message};
use std::collections::{BTreeSet, HashMap};
use typed_builder::TypedBuilder;
use uuid::Uuid;

use super::super::cache::GoalCache;
use super::records::push;
use super::{Chapter, GoalOutlineContent as Content, GoalOutlineHeader, Objects, Read, from_task};
use crate::domain::agent_names::{agent_names_for_caller, stored_agent_names};
use crate::domain::agent_waiting::generic_waiting_sentence;
use crate::domain::goals::requests::word_blocks;
use crate::domain::goals::{GoalChapterEvent, GoalError, GoalHealthValue};
use crate::domain::people::people_names;
use crate::domain::person_request_list::{
    PersonRequestListItem, RequestProjectionMode, RequestWords, effective_requests,
    project_requests_at,
};
use crate::domain::person_requests::decided;
use crate::domain::request_decide::{decision_outcome, live_database_now};
use crate::domain::request_reads::conceals_request_details;
use crate::domain::space_access::read_operation_allowed;
use crate::domain::spaces::space_namespace;
use crate::domain::stored::wire_time;
use crate::domain::stored_reason::decode_request_prompt;
use crate::domain::task_list::summaries;
use crate::domain::task_outline::records::{Target, linked_targets};
use crate::domain::task_results::{filter_task_files, hydrate_results_for_tasks};
use crate::domain::task_verdicts::{VerdictResultMeta, build_verdicts_by_result};
use crate::domain::task_verified::derive_state;
use crate::entity::{space_person_request, space_task, space_task_result};
use crate::repository::{
    GoalUpdateResultRepository, PersonRequestRepository, TaskResultRepository,
    TaskVerdictRepository,
};
use crate::{
    CallTarget, NewRoundUsed, PersonRequest, RequestAsker, RequestAudience, TaskResult,
    TaskVerdict, messages,
};

pub(super) async fn records_with_cache(
    read: &Read<'_>,
    chapters: &[Chapter],
    objects: &mut Objects,
    mut header: Option<&mut GoalOutlineHeader>,
    cache: &GoalCache,
) -> Result<Vec<space_task::Model>, GoalError> {
    let rows = cache
        .tasks
        .iter()
        .filter(|t| cache.readable_task_ids.contains(&t.id))
        .cloned()
        .collect::<Vec<_>>();
    if let Some(h) = header.as_deref_mut() {
        let visible = rows
            .iter()
            .map(|t| crate::encode_task_id(t.random_id))
            .collect::<BTreeSet<_>>();
        h.goal.work.results.retain(|r| visible.contains(&r.task_id));
        if let Some(update) = &mut h.goal.latest_update {
            update.results.retain(|r| visible.contains(&r.task));
        }
    }
    update_results(read, objects, &rows).await?;
    tasks_with_cache(read, (chapters, objects), &rows, None, Some(cache)).await?;
    results_with_cache(read, chapters, objects, &rows, Some(cache)).await?;
    requests_with_cache(read, (chapters, objects), header, &rows, Some(cache)).await?;
    Ok(rows)
}

pub(super) async fn tasks(
    read: &Read<'_>,
    chapters: &[Chapter],
    objects: &mut Objects,
    rows: &[space_task::Model],
    changed: Option<&BTreeSet<Uuid>>,
) -> Result<(), GoalError> {
    tasks_with_cache(read, (chapters, objects), rows, changed, None).await
}

async fn task_request_audience(
    read: &Read<'_>,
    cache: Option<&GoalCache>,
) -> Result<Option<RequestAudience>, GoalError> {
    if let Some(cache) = cache {
        return Ok(cache.can_get_request.then_some(cache.request_audience));
    }
    let c = &read.cursor;
    let tx = c.handle.transaction();
    if read_operation_allowed(
        tx,
        c.state,
        c.caller,
        CallTarget::Space(&read.goal.space_id.to_string()),
        "get_request",
    )
    .await?
    {
        Ok(Some(c.state.request_audience(tx, c.caller).await?))
    } else {
        Ok(None)
    }
}

async fn tasks_with_cache(
    read: &Read<'_>,
    (chapters, objects): (&[Chapter], &mut Objects),
    rows: &[space_task::Model],
    changed: Option<&BTreeSet<Uuid>>,
    cache: Option<&GoalCache>,
) -> Result<(), GoalError> {
    let Some(live) = chapters
        .iter()
        .find(|c| c.end.is_none())
        .or_else(|| changed.and_then(|_| chapters.first()))
    else {
        return Ok(());
    };
    let c = &read.cursor;
    let rows = rows
        .iter()
        .filter(|t| match changed {
            Some(ids) => ids.contains(&t.id),
            None => matches!(t.state.as_str(), "planned" | "working" | "waiting"),
        })
        .cloned()
        .collect::<Vec<_>>();
    let times = rows
        .iter()
        .map(|t| (t.random_id, wire_time(t.created_at)))
        .collect::<HashMap<_, _>>();
    let db_now = match cache {
        Some(cache) => cache.db_now,
        None => live_database_now(c.handle.transaction()).await?,
    };
    let mut summaries = summaries(
        c.handle,
        (c.state, c.caller),
        rows,
        (
            c.state.now_millis()?,
            db_now,
            &c.state.settings().core.tasks,
        ),
    )
    .await
    .map_err(from_task)?;
    let audience = task_request_audience(read, cache).await?;
    c.filter_summary_requests(&mut summaries, audience)
        .await
        .map_err(from_task)?;
    for task in summaries {
        let id = crate::decode_task_id(task.task_id.expose())
            .ok_or_else(|| anyhow::anyhow!("Invalid stored task ID"))?;
        let at = times.get(&id).copied().unwrap_or_default();
        push(objects, live, (at, id), Content::Task(Box::new(task)));
    }
    Ok(())
}

#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
struct Results {
    rows: Vec<space_task_result::Model>,
    hydrated: HashMap<Uuid, TaskResult>,
    verdicts: HashMap<Uuid, Vec<TaskVerdict>>,
    agents: HashMap<Uuid, String>,
    tasks: HashMap<Uuid, (String, String)>,
}

impl Results {
    async fn load(
        read: &Read<'_>,
        tasks: &[space_task::Model],
        cache: Option<&GoalCache>,
    ) -> Result<Self, GoalError> {
        let c = &read.cursor;
        let tx = c.handle.transaction();
        let task_ids = tasks.iter().map(|t| t.id).collect::<Vec<_>>();
        let rows = TaskResultRepository::builder()
            .connection(tx)
            .build()
            .for_tasks(&task_ids)
            .await?
            .into_iter()
            .filter(|r| r.version > 0)
            .collect::<Vec<_>>();
        let agents = load_result_agents(read, cache).await?;
        let numbers = tasks
            .iter()
            .map(|t| (t.id, t.number))
            .collect::<HashMap<_, _>>();
        let mut hydrated = hydrate_results_for_tasks(
            tx,
            (
                &c.caller.tenant_id,
                read.goal.space_id,
                (!read.text).then_some(c.caller),
            ),
            (&numbers, &agents, c.state.settings()),
            &rows,
            |_, _, _| {},
        )
        .await
        .map_err(from_task)?;
        filter_task_files(
            (c.state, c.caller),
            c.handle,
            &read.goal.space_id.to_string(),
            &mut Vec::new(),
            hydrated.values_mut(),
        )
        .await
        .map_err(from_task)?;
        let verdicts = result_verdicts(read, &rows, &numbers).await?;
        Ok(Self {
            rows,
            hydrated,
            verdicts,
            agents,
            tasks: task_refs(tasks),
        })
    }

    fn append(&self, chapters: &[Chapter], objects: &mut Objects, text: bool) {
        for row in &self.rows {
            let Some(result) = self.hydrated.get(&row.id) else {
                continue;
            };
            let Some((task_id, task_key)) = self.tasks.get(&row.task_id) else {
                continue;
            };
            for chapter in chapters.iter().filter(|ch| ch.contains(row.created_at)) {
                let end = chapter.end.map(wire_time);
                let mut result = result.clone();
                for check in &mut result.verified {
                    check.outcomes.retain(|o| end.is_none_or(|end| o.at <= end));
                    let agent = self.agents.get(&row.agent_id).map_or("", String::as_str);
                    (check.state, check.state_line) =
                        derive_state(check.outcome, agent, &check.outcomes);
                }
                if end.is_some() {
                    result.verified_count = None;
                }
                let verdicts = self
                    .verdicts
                    .get(&row.id)
                    .into_iter()
                    .flatten()
                    .filter(|v| end.is_none_or(|end| v.at <= end))
                    .cloned()
                    .collect();
                let used_at = row
                    .used_at
                    .filter(|at| chapter.end.is_none_or(|end| *at <= end))
                    .map(super::super::words::api_time);
                let at = row.created_at;
                push(
                    objects,
                    chapter,
                    (wire_time(at), row.id),
                    Content::Result {
                        task_id: task_id.clone(),
                        task_key: task_key.clone(),
                        by: self
                            .agents
                            .get(&if text {
                                row.used_by_agent_id.unwrap_or(row.agent_id)
                            } else {
                                row.agent_id
                            })
                            .cloned()
                            .unwrap_or_else(|| row.agent_id.to_string()),
                        version: row.version,
                        result: Box::new(result),
                        verdicts,
                        used_at,
                    },
                );
            }
        }
    }
}

async fn result_verdicts(
    read: &Read<'_>,
    rows: &[space_task_result::Model],
    numbers: &HashMap<Uuid, i64>,
) -> Result<HashMap<Uuid, Vec<TaskVerdict>>, GoalError> {
    let c = &read.cursor;
    let tx = c.handle.transaction();
    let meta = rows
        .iter()
        .map(|r| {
            (
                r.id,
                VerdictResultMeta {
                    task_id: r.task_id,
                    version: r.version,
                    agent_id: r.agent_id,
                    task_key: format!("T-{}", numbers.get(&r.task_id).copied().unwrap_or_default()),
                },
            )
        })
        .collect();
    let verdict_rows = TaskVerdictRepository::builder()
        .connection(tx)
        .build()
        .for_results(&rows.iter().map(|r| r.id).collect::<Vec<_>>())
        .await?;
    let verdicts = build_verdicts_by_result(
        (c.state, Some(c.caller)),
        (tx, &c.caller.tenant_id),
        &meta,
        &verdict_rows,
    )
    .await
    .map_err(from_task)?;
    Ok(verdicts)
}

async fn results_with_cache(
    read: &Read<'_>,
    chapters: &[Chapter],
    objects: &mut Objects,
    tasks: &[space_task::Model],
    cache: Option<&GoalCache>,
) -> Result<(), GoalError> {
    Results::load(read, tasks, cache)
        .await?
        .append(chapters, objects, read.text);
    Ok(())
}

async fn load_result_agents(
    read: &Read<'_>,
    cache: Option<&GoalCache>,
) -> Result<HashMap<Uuid, String>, GoalError> {
    let c = &read.cursor;
    let tx = c.handle.transaction();
    match cache {
        Some(cache) => Ok(if read.text {
            cache.agent_names_for("")
        } else {
            cache.agent_names_for_reader(Some(c.caller))
        }),
        None => Ok(if read.text {
            stored_agent_names(tx, &c.caller.tenant_id, &[read.goal.space_id]).await?
        } else {
            agent_names_for_caller(tx, &[read.goal.space_id], c.caller).await?
        }),
    }
}

async fn request_visibility(
    read: &Read<'_>,
    cache: Option<&GoalCache>,
) -> Result<Option<(bool, bool)>, GoalError> {
    let c = &read.cursor;
    let tx = c.handle.transaction();
    let allowed = match cache {
        Some(cache) => cache.can_get_request,
        None => {
            read_operation_allowed(
                tx,
                c.state,
                c.caller,
                CallTarget::Space(&read.goal.space_id.to_string()),
                "get_request",
            )
            .await?
        }
    };
    if !allowed {
        return Ok(None);
    }
    let shared = match cache {
        Some(cache) => cache.request_audience == RequestAudience::SharedChannel,
        None => c.state.request_audience(tx, c.caller).await? == RequestAudience::SharedChannel,
    };
    let concealed = shared
        && match cache {
            Some(cache) => cache.conceals_request_details,
            None => conceals_request_details(c.state, tx, c.caller).await?,
        };
    Ok(Some((shared, concealed)))
}

async fn requests_with_cache(
    read: &Read<'_>,
    (chapters, objects): (&[Chapter], &mut Objects),
    mut header: Option<&mut GoalOutlineHeader>,
    tasks: &[space_task::Model],
    cache: Option<&GoalCache>,
) -> Result<(), GoalError> {
    let c = &read.cursor;
    let tx = c.handle.transaction();
    let read_time = cache.map_or_else(|| c.state.read_time(), |c| c.read_time);
    let Some((shared, concealed)) = request_visibility(read, cache).await? else {
        redact_header_requests(header, &BTreeSet::new(), read_time);
        return Ok(());
    };
    let rows = request_rows(read, tasks, cache).await?;
    let items = request_details(read, &rows, cache).await?;
    let readable = items
        .iter()
        .filter_map(|(row, item)| (!shared && item.words.is_some()).then_some(row.id))
        .collect();
    redact_header_requests(header.as_deref_mut(), &readable, read_time);
    let namespace = if shared && read.text {
        Some(
            space_namespace(tx, &c.caller.tenant_id)
                .await
                .map_err(anyhow::Error::from)?,
        )
    } else {
        None
    };
    let namespace = namespace.as_ref().map(|n| n.slug.as_str());
    let task_refs = task_refs(tasks);
    for (row, details) in items {
        let mut request = projected_request(&row, details, &task_refs);
        if concealed {
            request.details.key = request.details.key.map(|_| row.id.to_string());
        }
        shared_notice(read, namespace, &row, &mut request);
        if row.status == "pending"
            && let Some(h) = header.as_deref_mut()
        {
            if shared {
                h.request_links.extend(request.details.key.clone());
            } else {
                h.requests.push(request.clone());
            }
        }
        if read.text && row.from_task_id.is_some() {
            continue;
        }
        for chapter in chapters {
            request_objects(
                objects,
                chapter,
                &row,
                &request,
                (shared, read.goal.number, &c.state.settings().catalogs),
            );
        }
    }
    Ok(())
}

async fn allowed_request_links(
    read: &Read<'_>,
    details: &[PersonRequestListItem],
) -> Result<(Vec<Vec<Target>>, BTreeSet<Target>), GoalError> {
    let c = &read.cursor;
    let tx = c.handle.transaction();
    let links = details
        .iter()
        .map(linked_targets)
        .collect::<Result<Vec<_>, _>>()
        .map_err(from_task)?;
    let live = c
        .unerased(links.iter().flatten().copied())
        .await
        .map_err(from_task)?;
    let allowed = if !live.is_empty()
        && read_operation_allowed(
            tx,
            c.state,
            c.caller,
            CallTarget::Space(&read.goal.space_id.to_string()),
            "get_knowledge",
        )
        .await?
    {
        c.policy_allowed(live).await.map_err(from_task)?
    } else {
        BTreeSet::new()
    };
    Ok((links, allowed))
}

async fn request_details(
    read: &Read<'_>,
    rows: &[space_person_request::Model],
    cache: Option<&GoalCache>,
) -> Result<Vec<(space_person_request::Model, PersonRequestListItem)>, GoalError> {
    let c = &read.cursor;
    let tx = c.handle.transaction();
    let now = match cache {
        Some(cache) => cache.db_now,
        None => live_database_now(tx).await?,
    };
    let mut details = project_requests_at(
        (c.handle, c.state),
        &c.caller.tenant_id,
        Some(c.caller),
        rows,
        (RequestProjectionMode::Full, now),
    )
    .await
    .map_err(anyhow::Error::from)?;
    if read.text {
        let agents = match cache {
            Some(cache) => cache.agent_names_for(""),
            None => stored_agent_names(tx, &c.caller.tenant_id, &[read.goal.space_id]).await?,
        };
        for item in &mut details {
            if let RequestAsker::Agent { id, name, .. } = &mut item.asker
                && let Some(canonical) = Uuid::parse_str(id).ok().and_then(|id| agents.get(&id))
            {
                name.clone_from(canonical);
            }
        }
        replace_proposal_person_ids(tx, &c.caller.tenant_id, &mut details, cache).await?;
    }
    let (links, allowed) = allowed_request_links(read, &details).await?;
    let rows = match cache {
        Some(cache) => cache.effective_matching(rows),
        None => effective_requests(tx, rows, now).await?,
    };
    Ok(rows
        .into_iter()
        .zip(details)
        .zip(links)
        .filter_map(|(item, links)| {
            links
                .iter()
                .all(|target| allowed.contains(target))
                .then_some(item)
        })
        .collect())
}

async fn request_rows(
    read: &Read<'_>,
    tasks: &[space_task::Model],
    cache: Option<&GoalCache>,
) -> Result<Vec<space_person_request::Model>, GoalError> {
    let c = &read.cursor;
    let tx = c.handle.transaction();
    let tasks = tasks.iter().map(|t| t.id).collect::<BTreeSet<_>>();
    let owned_rows;
    let raw = match cache {
        Some(cache) => &cache.raw_requests,
        None => {
            owned_rows = PersonRequestRepository::builder()
                .connection(tx)
                .build()
                .outline_for_goal(read.goal.id)
                .await?;
            &owned_rows
        }
    };
    let rows = raw
        .iter()
        .filter(|r| r.from_task_id.is_none_or(|id| tasks.contains(&id)))
        .cloned()
        .collect::<Vec<_>>();
    let targets = rows.iter().map(|r| Target::Request(r.id));
    let visible = c
        .policy_allowed(c.unerased(targets).await.map_err(from_task)?)
        .await
        .map_err(from_task)?;
    let rows = rows
        .into_iter()
        .filter(|r| visible.contains(&Target::Request(r.id)))
        .collect::<Vec<_>>();
    Ok(rows)
}

fn request_objects(
    objects: &mut Objects,
    chapter: &Chapter,
    row: &space_person_request::Model,
    request: &PersonRequest,
    (shared, goal_number, catalogs): (bool, i64, &lorebay_messages::Catalogs),
) {
    if shared {
        if let Some(key) = &request.details.key {
            for at in [Some(row.created_at), row.decided_at]
                .into_iter()
                .flatten()
                .filter(|at| chapter.contains(*at))
            {
                push(
                    objects,
                    chapter,
                    (wire_time(at), row.id),
                    Content::RequestLink(key.clone()),
                );
            }
        }
        return;
    }
    if chapter.contains(row.created_at) {
        if chapter.end.is_some() {
            let event = asked_at_close(chapter, row, request, (goal_number, catalogs));
            push(
                objects,
                chapter,
                (wire_time(row.created_at), row.id),
                Content::Event(Box::new(event)),
            );
        } else {
            push(
                objects,
                chapter,
                (wire_time(row.created_at), row.id),
                Content::Request(Box::new(request.clone())),
            );
        }
    }
    if let Some(at) = row.decided_at.filter(|at| chapter.contains(*at)) {
        push(
            objects,
            chapter,
            (wire_time(at), row.id),
            if chapter.end.is_some() {
                Content::Event(Box::new(outcome_at_close(
                    chapter, row, request, at, catalogs,
                )))
            } else {
                Content::Outcome(Box::new(request.clone()))
            },
        );
    }
}

fn asked_at_close(
    chapter: &Chapter,
    row: &space_person_request::Model,
    request: &PersonRequest,
    (goal_number, catalogs): (i64, &lorebay_messages::Catalogs),
) -> GoalChapterEvent {
    let mut event = GoalChapterEvent {
        kind: "request".into(),
        id: row.id,
        chapter: chapter.number,
        at: super::super::words::api_time(row.created_at),
        by: match &request.details.asker {
            RequestAsker::Agent { name, .. } | RequestAsker::Person { name, .. } => name.clone(),
        },
        checks_passed: None,
        checks_total: None,
        words: decode_request_prompt(row, catalogs)
            .map(|decoded| decoded.text)
            .filter(|_| row.kind != "achievement")
            .unwrap_or_else(|| {
                message!(
                    messages,
                    "goal-outline-request-asked",
                    kind = Value::Text(row.kind.clone()),
                    key = Value::Text(request.details.key.clone().unwrap_or_default()),
                    goal = Value::Text(format!("G-{goal_number}"))
                )
                .english()
            }),
    };
    if row
        .decided_at
        .is_none_or(|at| chapter.end.is_some_and(|end| at > end))
    {
        event.words = message!(
            messages,
            "goal-outline-waiting-at-close",
            words = Value::Text(event.words)
        )
        .english();
    }
    event
}

fn outcome_at_close(
    chapter: &Chapter,
    row: &space_person_request::Model,
    request: &PersonRequest,
    at: DateTime<FixedOffset>,
    catalogs: &lorebay_messages::Catalogs,
) -> GoalChapterEvent {
    let outcome = request
        .details
        .resolution
        .as_ref()
        .map_or_else(|| decision_outcome(row, catalogs), |r| r.outcome.clone());
    GoalChapterEvent {
        id: row.id,
        chapter: chapter.number,
        kind: "outcome".into(),
        at: super::super::words::api_time(at),
        by: request.decided_by.clone().unwrap_or_default(),
        checks_passed: None,
        checks_total: None,
        words: message!(
            messages,
            "goal-outline-outcome",
            status = Value::Text(row.status.clone()),
            outcome = Value::Text(outcome)
        )
        .english(),
    }
}

pub(super) fn redact_header_requests(
    header: Option<&mut GoalOutlineHeader>,
    readable: &BTreeSet<Uuid>,
    now: DateTime<Utc>,
) {
    if let Some(h) = header {
        h.goal
            .work
            .questions
            .retain(|r| r.full().is_some_and(|r| readable.contains(&r.id)));
        h.goal
            .goal
            .waiting
            .retain(|w| w.full().is_some_and(|w| readable.contains(&w.request.id)));
        let waits = h
            .goal
            .goal
            .waiting
            .iter()
            .filter_map(|w| w.full().cloned())
            .collect::<Vec<_>>();
        let health = &mut h.goal.goal.health;
        if health.health == Some(GoalHealthValue::BlockedGoal) {
            health.reason.clear();
        }
        *health = word_blocks(health.clone(), &waits, now, (None, None));
        // Historical reasons have no request identity with which to check access.
        for period in &mut health.history {
            if period.health == Some(GoalHealthValue::BlockedGoal) {
                period.reason.clear();
            }
        }
        if h.goal
            .goal
            .proposed
            .as_ref()
            .and_then(|p| p.full())
            .is_some_and(|p| !readable.contains(&p.request.id))
        {
            h.goal.goal.proposed = None;
        }
    }
}

fn projected_request(
    row: &space_person_request::Model,
    details: PersonRequestListItem,
    task_refs: &HashMap<Uuid, (String, String)>,
) -> PersonRequest {
    let decider = details
        .resolution
        .as_ref()
        .and_then(|r| r.by.as_ref())
        .map(|p| p.name.clone());
    let (decided_by, decided_at) = decided(row, &details, decider);
    PersonRequest {
        details: Box::new(details),
        from_task_id: row
            .from_task_id
            .and_then(|id| task_refs.get(&id))
            .map(|(id, _)| id.clone().into()),
        from_task_key: row
            .from_task_id
            .and_then(|id| task_refs.get(&id))
            .map(|(_, key)| key.clone()),
        decided_by,
        decided_at,
    }
}

fn task_refs(tasks: &[space_task::Model]) -> HashMap<Uuid, (String, String)> {
    tasks
        .iter()
        .map(|t| {
            (
                t.id,
                (
                    crate::encode_task_id(t.random_id),
                    format!("T-{}", t.number),
                ),
            )
        })
        .collect()
}

async fn update_results(
    read: &Read<'_>,
    objects: &mut Objects,
    tasks: &[space_task::Model],
) -> Result<(), GoalError> {
    let ids = objects
        .iter()
        .filter_map(|(key, content)| matches!(content, Content::Update { .. }).then_some(key.3))
        .collect::<Vec<_>>();
    let linked = GoalUpdateResultRepository::builder()
        .connection(read.cursor.handle.transaction())
        .build()
        .for_updates(&ids)
        .await?;
    let tasks = task_refs(tasks);
    for (key, content) in objects {
        if let Content::Update { report, .. } = content {
            report.results = linked
                .iter()
                .filter(|r| r.update_id == key.3)
                .filter_map(|r| {
                    tasks.get(&r.task_id).map(|(id, _)| NewRoundUsed {
                        task: id.clone(),
                        version: r.version,
                    })
                })
                .collect();
        }
    }
    Ok(())
}

fn shared_notice(
    read: &Read<'_>,
    namespace: Option<&str>,
    row: &space_person_request::Model,
    request: &mut PersonRequest,
) {
    if let Some(namespace) = namespace
        && request.details.key.is_some()
    {
        let id = row.id.to_string();
        let (_, notice) = generic_waiting_sentence(
            &read.cursor.state.settings().web_base,
            (namespace, &read.cursor.caller.tenant_id),
            Some(&read.space.slug),
            &id,
            Some(&id),
        );
        request.details.key = Some(notice);
    }
}

async fn replace_proposal_person_ids(
    tx: &sea_orm::DatabaseTransaction,
    tenant_id: &str,
    details: &mut [PersonRequestListItem],
    cache: Option<&GoalCache>,
) -> Result<(), GoalError> {
    let mut ids = details
        .iter()
        .filter_map(|item| match &item.words {
            Some(RequestWords::Proposal(words)) => Some(&words.proposals),
            _ => None,
        })
        .flatten()
        .filter(|p| p.target.kind == "goal")
        .flat_map(|p| &p.difference)
        .flat_map(|line| line.split(|c: char| !c.is_ascii_hexdigit() && c != '-'))
        .filter(|token| token.len() == 36 && Uuid::parse_str(token).is_ok())
        .map(str::to_owned)
        .collect::<Vec<_>>();
    if ids.is_empty() {
        return Ok(());
    }
    ids.sort_unstable();
    ids.dedup();
    let names = match cache {
        Some(cache) => cache.people_names(tx, tenant_id, &ids).await?,
        None => people_names(tx, tenant_id, &ids).await?,
    };
    if names.is_empty() {
        return Ok(());
    }
    for line in details
        .iter_mut()
        .filter_map(|item| match &mut item.words {
            Some(RequestWords::Proposal(words)) => Some(&mut words.proposals),
            _ => None,
        })
        .flatten()
        .filter(|p| p.target.kind == "goal")
        .flat_map(|p| &mut p.difference)
    {
        for (id, name) in &names {
            if line.contains(id) {
                *line = line.replace(id, name);
            }
        }
    }
    Ok(())
}
