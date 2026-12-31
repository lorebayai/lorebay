use std::collections::{BTreeMap, BTreeSet, HashMap};

use typed_builder::TypedBuilder;
use uuid::Uuid;

use super::{
    Chapter, GoalOutlineChapter, GoalOutlineContent as Content, Objects, Read, Records, from_task,
};
use crate::domain::goals::GoalError;
use crate::domain::goals::periods::StandingClock;
use crate::domain::person_request_list::project_picks;
use crate::domain::request_decide::live_database_now;
use crate::domain::task_outline::changes::{
    OUTSIDE_OUTLINE, event_task, has_knowledge_conflict, knowledge_events, load_events,
    request_count_reader, request_id, reset,
};
use crate::domain::task_outline::cursor::{Revision, Walk};
use crate::entity::{space_goal_period, space_task};
use crate::events::{Event, TASK_PLANNED};
use crate::repository::{
    PersonRequestRepository, RESULT_BATCH, TaskBlockerRepository, TaskRepository,
    TaskResultRepository,
};

#[derive(Clone, Debug, Default, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
struct Changes {
    ids: BTreeSet<Uuid>,
    events: BTreeSet<(String, Uuid)>,
    rounds_at: BTreeSet<i64>,
    boundaries: BTreeSet<i64>,
    tasks: BTreeSet<Uuid>,
    renamed_tasks: BTreeSet<Uuid>,
    planned: BTreeSet<Uuid>,
    standing_active: bool,
}

#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
struct Sources {
    tasks: HashMap<Uuid, Uuid>,
    requests: HashMap<Uuid, Uuid>,
    goal_requests: BTreeSet<Uuid>,
    blocked_tasks: BTreeSet<Uuid>,
}

impl Sources {
    async fn load(read: &Read<'_>, events: &[Event]) -> Result<Self, GoalError> {
        let tx = read.cursor.handle.transaction();
        let tasks = TaskRepository::builder()
            .connection(tx)
            .build()
            .under_goal(read.goal.id)
            .await?
            .into_iter()
            .map(|t| (t.id, t.random_id))
            .collect();
        let rows = PersonRequestRepository::builder()
            .connection(tx)
            .build()
            .by_ids(&events.iter().filter_map(request_id).collect::<Vec<_>>())
            .await?;
        let requests = rows
            .iter()
            .filter_map(|r| r.from_task_id.map(|task| (r.id, task)))
            .collect();
        let goal_requests = rows
            .iter()
            .filter(|r| r.goal_id == Some(read.goal.id))
            .map(|r| r.id)
            .collect();
        let blockers = events
            .iter()
            .filter(|e| {
                e.refs.space_id == Some(read.goal.space_id)
                    && !OUTSIDE_OUTLINE.contains(&e.kind.as_str())
            })
            .filter_map(|e| event_task(e, request_id(e), &requests))
            .collect::<BTreeSet<_>>();
        let blocked_tasks = TaskBlockerRepository::builder()
            .connection(tx)
            .tenant_id(read.goal.tenant_id)
            .build()
            .blocked_by(&blockers.into_iter().collect::<Vec<_>>())
            .await?
            .into_iter()
            .map(|r| r.task_id)
            .collect();
        Ok(Self {
            tasks,
            requests,
            goal_requests,
            blocked_tasks,
        })
    }
}

impl Changes {
    fn event(
        &mut self,
        event: &Event,
        goal: Uuid,
        sources: &Sources,
        (chapters, records, objects): (&[Chapter], &Records, &Objects),
    ) -> Result<(), GoalError> {
        if event.operation == "DeleteTask"
            || (event.operation == "ChangeTask"
                && ["previous_goal_id", "next_goal_id"]
                    .iter()
                    .any(|key| metadata_id(event, key) == Some(goal)))
            || matches!(
                event.kind.as_str(),
                "request.decision_voided" | "task.verdict_voided"
            )
        {
            return Err(from_task(reset()));
        }
        if event
            .refs
            .record
            .as_ref()
            .is_some_and(|r| r.kind == "goal" && r.id == goal)
        {
            return self.goal_record_event(event, sources, (chapters, records, objects));
        }
        let request = request_id(event);
        let task = event_task(event, request, &sources.requests);
        if !request.is_some_and(|id| sources.goal_requests.contains(&id))
            && !task.is_some_and(|id| sources.tasks.contains_key(&id))
        {
            return Ok(());
        }
        self.ids.extend(request);
        if let Some(task) = task {
            self.ids.insert(task);
            self.ids.extend(sources.tasks.get(&task));
            self.tasks.insert(task);
            if request.is_none() && matches!(event.operation.as_str(), "ChangeTask" | "FinishTask")
            {
                self.renamed_tasks.insert(task);
            }
            if event.kind == TASK_PLANNED.name {
                self.planned.insert(task);
            }
        }
        Ok(())
    }

    fn goal_record_event(
        &mut self,
        event: &Event,
        sources: &Sources,
        (chapters, records, objects): (&[Chapter], &Records, &Objects),
    ) -> Result<(), GoalError> {
        goal_event(event, &mut self.ids)?;
        if event.kind == "goal.terms_changed" {
            self.tasks.extend(sources.tasks.keys());
            self.ids.extend(sources.tasks.values());
        }
        if event.operation == "MakeGoalStanding" {
            self.standing_active = true;
        }
        if event.kind == "round.added" {
            let round = metadata_id(event, "round_id");
            self.rounds_at.extend(
                objects
                    .keys()
                    .filter(|key| Some(key.3) == round)
                    .map(|key| key.2),
            );
        }
        chapter_boundaries(
            event,
            chapters,
            records.standing.as_ref().filter(|_| self.standing_active),
            objects,
            &mut self.boundaries,
        );
        select_events(event, objects, records, &mut self.events)
    }

    async fn refresh_requests(
        &mut self,
        read: &Read<'_>,
        sources: &Sources,
        events: &[Event],
    ) -> Result<(), GoalError> {
        let tx = read.cursor.handle.transaction();
        let rows = PersonRequestRepository::builder()
            .connection(tx)
            .build()
            .outline_for_goal(read.goal.id)
            .await?;
        let knowledge = knowledge_events(events, None)
            .into_iter()
            .filter(|e| e.refs.space_id == Some(read.goal.space_id))
            .collect::<Vec<_>>();
        if has_knowledge_conflict(&rows, &knowledge, None) {
            return Err(from_task(reset()));
        }
        let count_reader = request_count_reader(read.cursor.caller, events);
        self.ids.extend(
            rows.iter()
                .filter(|r| {
                    r.status == "pending"
                        && r.requester_agent_id.is_some()
                        && count_reader.is_some_and(|person| r.waits_on == Some(person))
                })
                .map(|r| r.id),
        );
        let ids = rows.iter().map(|r| r.id).collect::<Vec<_>>();
        let (holds, picks) = project_picks(tx, &ids, live_database_now(tx).await?).await?;
        let tasks = rows
            .iter()
            .filter_map(|r| Some((r.id, r.from_task_id?)))
            .collect::<HashMap<_, _>>();
        for hold in holds
            .iter()
            .filter(|h| picks.get(&h.id).is_some_and(|p| p.expired_at().is_some()))
        {
            if hold.kind == "not_me" {
                return Err(from_task(reset()));
            }
            self.ids.insert(hold.request_id);
            if let Some(task) = tasks.get(&hold.request_id) {
                self.tasks.insert(*task);
                self.ids.extend(sources.tasks.get(task));
            }
        }
        Ok(())
    }

    async fn refresh_related(
        &mut self,
        read: &Read<'_>,
        sources: &Sources,
        tasks: &[space_task::Model],
        since: i64,
    ) -> Result<BTreeSet<Uuid>, GoalError> {
        if !self.renamed_tasks.is_empty() {
            let task_ids = self.renamed_tasks.iter().copied().collect::<Vec<_>>();
            let requests = PersonRequestRepository::builder()
                .connection(read.cursor.handle.transaction())
                .build();
            for chunk in task_ids.chunks(RESULT_BATCH) {
                let rows = requests.for_tasks(read.goal.tenant_id, chunk).await?;
                self.ids.extend(
                    rows.into_iter()
                        .filter(|r| matches!(r.kind.as_str(), "question" | "approval" | "result"))
                        .map(|r| r.id),
                );
            }
        }
        for task in &sources.blocked_tasks {
            if let Some(random_id) = sources.tasks.get(task) {
                self.tasks.insert(*task);
                self.ids.insert(*random_id);
            }
        }
        // A lease-only renewal has no event and can share the revision's millisecond.
        for task in tasks.iter().filter(|t| {
            t.claim_lease_started_at
                .is_some_and(|at| at.timestamp_millis() >= since)
        }) {
            self.tasks.insert(task.id);
            self.ids.insert(task.random_id);
        }
        let mut summary_tasks = self.tasks.clone();
        for row in tasks.iter().filter(|row| self.planned.contains(&row.id)) {
            if let Some(parent) = row.parent_id
                && let Some(random_id) = sources.tasks.get(&parent)
            {
                self.ids.insert(parent);
                self.ids.insert(*random_id);
                summary_tasks.insert(parent);
            }
        }
        Ok(summary_tasks)
    }

    fn filter(
        &self,
        chapters: &[Chapter],
        objects: &mut Objects,
        headings: &mut BTreeMap<i64, GoalOutlineChapter>,
        since: i64,
    ) {
        let boundary = self.boundaries.first().copied();
        objects.retain(|key, content| {
            self.ids.contains(&key.3)
                || boundary.is_some_and(|n| key.0 >= n)
                || match content {
                    Content::Event(record) => self.events.contains(&(record.kind.clone(), key.3)),
                    Content::Task(task) => task
                        .claim
                        .as_ref()
                        .is_some_and(|claim| claim.lapsed && claim.lapses_at >= since),
                    _ => false,
                }
        });
        let changed = objects.keys().map(|key| key.0).collect::<BTreeSet<_>>();
        headings.retain(|number, _| {
            changed.contains(number)
                || self.boundaries.contains(number)
                || boundary.is_some_and(|n| *number > n)
                || chapters
                    .iter()
                    .any(|c| c.number == *number && c.end.is_none())
        });
    }
}

pub(super) async fn select(
    read: &Read<'_>,
    walk: &Walk,
    base: &Revision,
    (chapters, records, tasks): (&[Chapter], &Records, &[space_task::Model]),
    (objects, headings): (&mut Objects, &mut BTreeMap<i64, GoalOutlineChapter>),
) -> Result<(), GoalError> {
    base.validate(&read.cursor, walk.through)
        .await
        .map_err(from_task)?;
    let events = if base.position == walk.through {
        Vec::new()
    } else {
        load_events(&read.cursor, base.position, Some(walk.through), "since")
            .await
            .map_err(from_task)?
    };
    let sources = Sources::load(read, &events).await?;
    // Track standing conversion by log order rather than timestamps because event.occurred_at uses wall clock.
    let converted_in_window = events.iter().any(|e| {
        e.operation == "MakeGoalStanding"
            && e.refs.space_id == Some(read.goal.space_id)
            && !OUTSIDE_OUTLINE.contains(&e.kind.as_str())
            && e.refs
                .record
                .as_ref()
                .is_some_and(|r| r.kind == "goal" && r.id == read.goal.id)
    });
    let mut changes = Changes {
        standing_active: records.standing.is_some() && !converted_in_window,
        ..Default::default()
    };
    changes.boundaries.extend(chapters.iter().filter_map(|c| {
        c.end
            .filter(|end| end.timestamp_millis() > base.issued_at)
            .map(|_| c.number)
    }));
    for event in events.iter().filter(|e| {
        e.refs.space_id == Some(read.goal.space_id) && !OUTSIDE_OUTLINE.contains(&e.kind.as_str())
    }) {
        changes.event(event, read.goal.id, &sources, (chapters, records, objects))?;
    }
    changes.refresh_requests(read, &sources, &events).await?;
    changes.ids.extend(
        TaskResultRepository::builder()
            .connection(read.cursor.handle.transaction())
            .build()
            .for_tasks(&sources.tasks.keys().copied().collect::<Vec<_>>())
            .await?
            .into_iter()
            .filter(|r| {
                changes.tasks.contains(&r.task_id)
                    || r.used_at
                        .is_some_and(|at| changes.rounds_at.contains(&at.timestamp_millis()))
            })
            .map(|r| r.id),
    );
    let summary_tasks = changes
        .refresh_related(read, &sources, tasks, base.issued_at)
        .await?;
    super::work::tasks(read, chapters, objects, tasks, Some(&summary_tasks)).await?;
    changes.filter(chapters, objects, headings, base.issued_at);
    Ok(())
}

fn goal_event(event: &Event, ids: &mut BTreeSet<Uuid>) -> Result<(), GoalError> {
    let kind = event.kind.as_str();
    match kind {
        // A report can replace unsplit events across chapters, which a delta cannot remove.
        "spend_report.added" => return Err(from_task(reset())),
        "round.added" => {
            ids.extend(metadata_id(event, "round_id"));
        }
        "finding.added" => {
            ids.extend(metadata_id(event, "finding_id"));
        }
        "plan.revised" => {
            ids.extend(metadata_id(event, "plan_id"));
        }
        "goal_update.added" => {
            ids.extend(metadata_id(event, "update_id"));
        }
        "goal.terms_changed"
        | "goal.approved"
        | "goal.pursuit_started"
        | "goal.pursuit_released"
        | "goal.achieved"
        | "goal.dropped"
        | "goal.reopened" => {}
        "goal.update_missed" | "goal.period_ended" => {}
        "goal.not_yet"
        | "goal.offered"
        | "goal.offer_declined"
        | "goal.owner_changed"
        | "goal.verifier_joined"
        | "goal.health_changed"
        | "goal.goal_mode_bound"
        | "goal.ready_to_confirm"
        | "goal.blocked"
        | "goal.unblocked" => return Ok(()),
        _ => return Err(from_task(reset())),
    }
    Ok(())
}

fn metadata_id(event: &Event, name: &str) -> Option<Uuid> {
    event.metadata.get(name)?.as_str()?.parse().ok()
}

fn chapter_boundaries(
    event: &Event,
    chapters: &[Chapter],
    standing: Option<&StandingClock>,
    objects: &Objects,
    boundaries: &mut BTreeSet<i64>,
) {
    match event.kind.as_str() {
        "goal.reopened" => {
            boundaries.extend(
                chapters
                    .iter()
                    .filter(|c| c.end.is_none())
                    .map(|c| c.number),
            );
        }
        "goal_update.added" => {
            if let Some(id) = metadata_id(event, "update_id") {
                boundaries.extend(closing_update_chapter(id, chapters, objects));
            }
        }
        "goal.update_missed" => {
            if let Some(number) = event
                .metadata
                .get("period")
                .and_then(serde_json::Value::as_i64)
            {
                boundaries.extend(
                    chapters
                        .iter()
                        .filter(|c| {
                            c.periods
                                .iter()
                                .any(|p| period_matches(p, number, standing))
                        })
                        .map(|c| c.number),
                );
            }
        }
        "goal.achieved" | "goal.dropped" => {
            let state = event.kind.trim_start_matches("goal.");
            boundaries.extend(
                chapters
                    .iter()
                    .filter(|c| {
                        c.periods.iter().any(|p| {
                            p.finish_state.as_deref() == Some(state)
                                && p.ended_at.is_some_and(|at| {
                                    at.timestamp_millis() >= event.occurred_at.timestamp_millis()
                                })
                        })
                    })
                    .map(|c| c.number),
            );
        }
        _ => {}
    }
}

fn period_matches(
    period: &space_goal_period::Model,
    number: i64,
    standing: Option<&StandingClock>,
) -> bool {
    if let Some(clock) = standing {
        return period.number >= clock.first_number && clock.number(period) == number;
    }
    period.number == number
}

fn closing_update_chapter(id: Uuid, chapters: &[Chapter], objects: &Objects) -> Option<i64> {
    let (key, _) = objects.iter().find(|(key, content)| {
        let closes = matches!(
            content,
            Content::Update {
                added_after_close: false,
                ..
            }
        );
        key.3 == id && closes
    })?;
    chapters
        .iter()
        .find(|c| {
            c.number == key.0
                && c.periods
                    .iter()
                    .any(|p| p.outcome.as_deref() == Some("closed"))
        })
        .map(|c| c.number)
}

fn select_events(
    event: &Event,
    objects: &Objects,
    records: &Records,
    selected: &mut BTreeSet<(String, Uuid)>,
) -> Result<(), GoalError> {
    let (kinds, ids): (&[&str], BTreeSet<Uuid>) = match event.kind.as_str() {
        "goal.terms_changed" | "goal.approved" | "goal.reopened" => {
            let version = event
                .metadata
                .get("to_version")
                .or_else(|| event.metadata.get("version"))
                .and_then(serde_json::Value::as_i64)
                .ok_or_else(|| from_task(reset()))?;
            let ids = records
                .terms
                .iter()
                .filter(|t| t.version == version)
                .map(|t| t.id)
                .collect();
            (&["terms_version", "approved_again", "reopened"], ids)
        }
        "goal.pursuit_started" => (
            &["pursuit_started"],
            [metadata_id(event, "pursuit_id").ok_or_else(|| from_task(reset()))?].into(),
        ),
        "goal.pursuit_released" => (
            &["pursuit_ended"],
            [metadata_id(event, "pursuit_id").ok_or_else(|| from_task(reset()))?].into(),
        ),
        "goal.period_ended" => {
            let number = event
                .metadata
                .get("period")
                .and_then(serde_json::Value::as_i64)
                .ok_or_else(|| from_task(reset()))?;
            let id = records
                .standing
                .as_ref()
                .and_then(|clock| clock.rows.iter().find(|p| clock.number(p) == number))
                .map(|p| p.id)
                .ok_or_else(|| from_task(reset()))?;
            (&["period_ended"], [id].into())
        }
        "goal.achieved" => (&["achieved"], BTreeSet::new()),
        "goal.dropped" => (&["dropped"], BTreeSet::new()),
        _ => return Ok(()),
    };
    if ids.is_empty() && !matches!(event.kind.as_str(), "goal.achieved" | "goal.dropped") {
        return Err(from_task(reset()));
    }
    for (key, content) in objects {
        if let Content::Event(record) = content
            && kinds.contains(&record.kind.as_str())
            && (ids.contains(&key.3)
                || (ids.is_empty() && key.2 >= event.occurred_at.timestamp_millis()))
        {
            selected.insert((record.kind.clone(), key.3));
        }
    }
    Ok(())
}
