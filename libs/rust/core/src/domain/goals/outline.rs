use std::collections::{BTreeMap, HashMap};

use chrono::{DateTime, Utc};
use lorebay_http::ApiTime;
use sea_orm::{DatabaseTransaction, Set};
use serde::Serialize;
use typed_builder::TypedBuilder;
use utoipa::ToSchema;
use uuid::Uuid;

use super::cache::GoalCache;
use super::chapters::Chapter;
use super::history::{self, Records};
use super::{
    GoalChapterEvent, GoalChapterHeading, GoalCheck, GoalError, GoalFinding, GoalPlan, GoalRead,
    NewGoalUpdate, NewRoundFound, PlanRevisionDiff, PursuitTarget, bearings, read,
};
use crate::domain::space_access::AuthorizedSpace;
use crate::domain::task_outline::cursor::{CursorRead, Query, Subject, Walk, invalid};
use crate::entity::{space_goal, space_goal_period};
use crate::repository::{GoalPeriodRepository, TaskGoalHistoryRepository, TaskRepository};
use crate::{
    Caller, DecisionItem, LibraryState, PersonRequest, TaskError, TaskOutlineInput, TaskResult,
    TaskSummary, TaskVerdict,
};

mod changes;
mod fit;
mod records;
mod render;
mod text;
mod work;
pub(in crate::domain::goals) use text::for_pursuit_cached;
pub use text::{
    GoalOutlineText, GoalOutlineTextChapter, GoalOutlineTextInput, read_goal_outline_text,
};

pub type GoalOutlineInput = TaskOutlineInput;

#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct GoalOutline {
    pub id: Uuid,
    pub key: String,
    pub revision: String,
    pub header: Option<GoalOutlineHeader>,
    pub chapters: Vec<GoalOutlineChapter>,
    pub objects: Vec<GoalOutlineObject>,
    /// A walk can miss concurrent inserts before the cursor until the next `since` read.
    pub next_cursor: Option<String>,
}

#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct GoalOutlineHeader {
    pub goal: GoalRead,
    pub plan: Option<GoalPlan>,
    pub requests: Vec<PersonRequest>,
    pub request_links: Vec<String>,
}

#[derive(Clone, Debug, Serialize, ToSchema, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct GoalOutlineChapter {
    #[serde(flatten)]
    pub heading: GoalChapterHeading,
    pub checks: Vec<GoalCheck>,
    pub tasks: GoalOutlineTasks,
    pub count: usize,
}

#[derive(Clone, Debug, Default, Serialize, ToSchema, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct GoalOutlineTasks {
    pub done: i64,
    pub failed: i64,
    pub open: i64,
}

#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct GoalOutlineObject {
    pub id: Uuid,
    pub chapter: i64,
    pub at: i64,
    pub content: GoalOutlineContent,
}

#[derive(Clone, Debug)]
pub enum GoalOutlineContent {
    Event(Box<GoalChapterEvent>),
    Finding(Box<GoalFinding>),
    Outcome(Box<PersonRequest>),
    PlanRevision {
        number: i64,
        base: i64,
        reason: String,
        round_cap: Option<i64>,
        diff: PlanRevisionDiff,
    },
    Request(Box<PersonRequest>),
    RequestLink(String),
    Result {
        task_id: String,
        task_key: String,
        by: String,
        version: i64,
        result: Box<TaskResult>,
        verdicts: Vec<TaskVerdict>,
        used_at: Option<ApiTime>,
    },
    Round(Box<GoalOutlineRound>),
    Task(Box<TaskSummary>),
    Update {
        report: Box<NewGoalUpdate>,
        spend_report_id: Option<Uuid>,
        by: String,
        added_after_close: bool,
    },
}

#[repr(u8)]
enum Order {
    Achieved = 13,
    ApprovedAgain = 17,
    Dropped = 14,
    Event = 19,
    Finding = 2,
    Heading = 0,
    Outcome = 6,
    PlanRevision = 3,
    PursuitEnded = 12,
    PursuitStarted = 11,
    Reopened = 16,
    Request = 5,
    Result = 7,
    ReturnedToProposed = 15,
    Round = 1,
    Task = 20,
    TermsVersion = 10,
    Update = 4,
}

impl GoalOutlineContent {
    fn order(&self) -> Order {
        match self {
            Self::Event(event) => match event.kind.as_str() {
                "achieved" => Order::Achieved,
                "approved_again" => Order::ApprovedAgain,
                "dropped" => Order::Dropped,
                "pursuit_ended" => Order::PursuitEnded,
                "pursuit_started" => Order::PursuitStarted,
                "reopened" => Order::Reopened,
                "request" => Order::Request,
                "outcome" => Order::Outcome,
                "returned_to_proposed" => Order::ReturnedToProposed,
                "terms_version" => Order::TermsVersion,
                _ => Order::Event,
            },
            Self::Finding(_) => Order::Finding,
            Self::Outcome(_) => Order::Outcome,
            Self::PlanRevision { .. } => Order::PlanRevision,
            Self::Request(_) | Self::RequestLink(_) => Order::Request,
            Self::Result { .. } => Order::Result,
            Self::Round(_) => Order::Round,
            Self::Task(_) => Order::Task,
            Self::Update { .. } => Order::Update,
        }
    }
}

#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct GoalOutlineRound {
    pub number: i64,
    pub headline: String,
    pub plan_read_back: Option<String>,
    pub by: String,
    pub decisions: BTreeMap<String, DecisionItem>,
    pub found: Vec<NewRoundFound>,
}

/// Refuses an unreadable goal before checking any outline argument.
pub async fn get_goal_outline(
    state: &LibraryState,
    caller: &Caller,
    target: PursuitTarget<'_>,
    input: GoalOutlineInput,
) -> Result<GoalOutline, GoalError> {
    state
        .run_read(caller, "get_goal_outline", target.into(), async |handle| {
            let (goal, space) = bearings::resolve(handle, caller, target).await?;
            let cursor = CursorRead {
                handle,
                state,
                caller,
                subject: Subject::Goal(&goal),
            };
            let query = Query::parse(&input, state.settings().core.pages).map_err(from_task)?;
            page(
                &Read {
                    cursor,
                    text: false,
                    goal: &goal,
                    space: &space,
                },
                query,
            )
            .await
        })
        .await
}

struct Read<'a> {
    text: bool,
    cursor: CursorRead<'a>,
    goal: &'a space_goal::Model,
    space: &'a AuthorizedSpace,
}

type Position = (i64, u8, i64, Uuid);
type Objects = BTreeMap<Position, GoalOutlineContent>;

async fn page(read: &Read<'_>, query: Query<'_>) -> Result<GoalOutline, GoalError> {
    let walk = Walk::new(&read.cursor, &query).await.map_err(from_task)?;
    let cache = GoalCache::load(
        (
            read.cursor.handle.transaction(),
            read.cursor.state,
            read.cursor.caller,
        ),
        read.goal,
    )
    .await?;
    let mut chapters = cache.chapters(read.goal)?;
    if query
        .chapter
        .is_some_and(|number| !chapters.iter().any(|c| c.number == number))
    {
        return Err(from_task(invalid("chapter")));
    }
    chapters.reverse();
    let records = Records::load_with_cache(
        read.cursor.handle.transaction(),
        read.goal,
        &chapters,
        &cache,
    )
    .await?;
    let (mut objects, mut headings) =
        records::load_with_cache(read, &chapters, &records, &cache).await?;
    let mut header = header(read, &cache, query.chapter).await?;
    let tasks =
        work::records_with_cache(read, &chapters, &mut objects, header.as_mut(), &cache).await?;
    for (number, heading) in &mut headings {
        heading.count = objects.keys().filter(|key| key.0 == *number).count();
    }
    if let Some(base) = &walk.base {
        changes::select(
            read,
            &walk,
            base,
            (&chapters, &records, &tasks),
            (&mut objects, &mut headings),
        )
        .await?;
    }
    assemble(read.goal, walk, &query, (header, headings, objects))
}

fn assemble(
    goal: &space_goal::Model,
    walk: Walk,
    query: &Query<'_>,
    (header, mut headings, mut objects): (
        Option<GoalOutlineHeader>,
        BTreeMap<i64, GoalOutlineChapter>,
        Objects,
    ),
) -> Result<GoalOutline, GoalError> {
    objects.retain(|key, _| query.chapter.is_none_or(|number| key.0 == number));
    headings.retain(|number, _| query.chapter.is_none_or(|n| *number == n));
    let keys = headings
        .keys()
        .map(|number| (*number, Order::Heading as u8, 0, goal.id))
        .chain(objects.keys().copied());
    let (keys, next_cursor) = walk.page(query, keys).map_err(from_task)?;
    let selected = keys
        .iter()
        .filter(|key| key.1 == Order::Heading as u8)
        .filter_map(|key| headings.remove(&key.0))
        .collect();
    let objects = keys
        .into_iter()
        .filter_map(|(chapter, kind, at, id)| {
            objects
                .remove(&(chapter, kind, at, id))
                .map(|content| GoalOutlineObject {
                    id,
                    chapter,
                    at,
                    content,
                })
        })
        .collect();
    Ok(GoalOutline {
        id: goal.id,
        key: format!("G-{}", goal.number),
        revision: walk.revision,
        header,
        chapters: selected,
        objects,
        next_cursor,
    })
}

async fn header(
    read: &Read<'_>,
    cache: &GoalCache,
    chapter: Option<i64>,
) -> Result<Option<GoalOutlineHeader>, GoalError> {
    if chapter.is_some() {
        return Ok(None);
    }
    let c = &read.cursor;
    let goal = read::read_record_with_cache(
        (c.handle, c.state, c.caller),
        Some(cache),
        read.goal.clone(),
        read.space,
        None,
    )
    .await?;
    let plan = super::plan::outline_plan(
        (c.handle.transaction(), c.state, c.caller),
        Some(cache),
        read.goal,
    )
    .await?;
    Ok(Some(GoalOutlineHeader {
        goal,
        plan,
        requests: Vec::new(),
        request_links: Vec::new(),
    }))
}

pub(super) async fn work_counts_for_periods(
    tx: &DatabaseTransaction,
    tenant_id: Uuid,
    goal: Uuid,
    period_ids: &[Uuid],
) -> Result<HashMap<Uuid, GoalOutlineTasks>, GoalError> {
    let grouped = TaskGoalHistoryRepository::builder()
        .connection(tx)
        .tenant_id(tenant_id)
        .build()
        .goal_work_counts_for_periods(goal, period_ids)
        .await?;
    Ok(grouped
        .into_iter()
        .map(|(period_id, rows)| (period_id, map_work_counts(rows)))
        .collect())
}

pub(super) async fn work_counts(
    tx: &DatabaseTransaction,
    goal: Uuid,
) -> Result<GoalOutlineTasks, GoalError> {
    let rows = TaskRepository::builder()
        .connection(tx)
        .build()
        .goal_work_counts(goal)
        .await?;
    Ok(map_work_counts(rows))
}

pub(super) async fn work_counts_at(
    tx: &DatabaseTransaction,
    tenant_id: Uuid,
    goal: Uuid,
    at: DateTime<Utc>,
) -> Result<GoalOutlineTasks, GoalError> {
    let rows = TaskGoalHistoryRepository::builder()
        .connection(tx)
        .tenant_id(tenant_id)
        .build()
        .goal_work_counts_at(goal, at.fixed_offset())
        .await?;
    Ok(map_work_counts(rows))
}

fn map_work_counts(rows: Vec<(String, i64)>) -> GoalOutlineTasks {
    let mut counts = GoalOutlineTasks::default();
    for (state, total) in rows {
        match state.as_str() {
            "done" => counts.done = total,
            "failed" => counts.failed = total,
            "open" | "planned" | "working" | "waiting" => counts.open += total,
            _ => {}
        }
    }
    counts
}

pub(super) async fn capture_finished_counts(
    write: &crate::Write<'_>,
    goal: &space_goal::Model,
    now: DateTime<Utc>,
) -> Result<(), GoalError> {
    let counts = work_counts(write.transaction(), goal.id).await?;
    let repo = GoalPeriodRepository::builder()
        .connection(write.transaction())
        .build();
    let ids = repo
        .for_goals(&[goal.id])
        .await?
        .into_iter()
        .filter(|p| p.outcome.as_deref() == Some("ended") && p.ended_at == Some(now.fixed_offset()))
        .map(|p| p.id)
        .collect::<Vec<_>>();
    repo.update_many(
        &ids,
        space_goal_period::ActiveModel {
            tasks_done: Set(Some(counts.done)),
            tasks_failed: Set(Some(counts.failed)),
            tasks_open: Set(Some(counts.open)),
            ..Default::default()
        },
    )
    .await?;
    Ok(())
}

fn from_task(error: TaskError) -> GoalError {
    match error {
        TaskError::Validation { field, detail, .. } => GoalError::Validation {
            field: field.into(),
            detail,
        },
        TaskError::Caller(error) => GoalError::Caller(error),
        TaskError::NotFound => GoalError::NotFound,
        other => GoalError::Internal(anyhow::Error::new(other)),
    }
}
