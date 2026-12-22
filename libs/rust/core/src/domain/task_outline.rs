use std::collections::{BTreeMap, HashMap};

use sea_orm::DatabaseTransaction;
use typed_builder::TypedBuilder;
use uuid::Uuid;

use self::records::Records;
use super::agent_names::agent_names;
use super::key::{KeyKind, format_key};
use super::live::can_read_live_task;
use super::stored::wire_time;
use super::tasks::{named_checkpoint, task_in_space};
use super::{Checkpoint, PageArgument, PersonRequest, TaskError, TaskSummary, encode_task_id};
use crate::entity::space_task;
use crate::repository::TaskOutlineRepository;
use crate::{
    CallTarget, Caller, DecisionItem, LibraryState, OpenNote, OperationHandle, SpaceFileSummary,
    TaskResult, TaskResultVersion, TaskVerdict, VerifiedItem, VerifiedOutcome,
};

mod cursor;
mod records;

#[derive(Clone, Debug, TypedBuilder)]
#[non_exhaustive]
#[builder(field_defaults(default = None, setter(into)))]
pub struct TaskOutlineInput {
    pub chapter: Option<PageArgument>,
    pub order: Option<PageArgument>,
    pub limit: Option<PageArgument>,
    pub cursor: Option<PageArgument>,
}

#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct TaskOutline {
    pub task_id: String,
    pub key: String,
    pub revision: String,
    pub header: Option<TaskOutlineHeader>,
    pub chapters: Vec<TaskOutlineChapter>,
    pub objects: Vec<TaskOutlineObject>,
    /// A walk can miss a concurrent insert until the next `since` read from its original revision.
    pub next_cursor: Option<String>,
}

#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct TaskOutlineHeader {
    pub summary: TaskSummary,
    pub started_at: Option<i64>,
    pub ended_at: Option<i64>,
    pub latest_chapter: Option<i64>,
    pub files: Vec<SpaceFileSummary>,
    pub draft: Option<TaskResult>,
    pub waits: Vec<PersonRequest>,
    pub proposals: Vec<PersonRequest>,
    /// Space-local request keys for shared-channel sign-ins.
    pub request_links: Vec<String>,
    pub children: Vec<TaskSummary>,
}

#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct TaskOutlineChapter {
    pub number: i64,
    pub headline: String,
    pub at: i64,
    pub closed_at: Option<i64>,
    pub state: TaskOutlineChapterState,
    pub count: usize,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum TaskOutlineChapterState {
    Closed,
    Live,
}

#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct TaskOutlineObject {
    pub id: String,
    pub chapter: i64,
    pub at: i64,
    pub content: TaskOutlineContent,
}

#[derive(Clone, Debug)]
#[non_exhaustive]
pub enum TaskOutlineContent {
    Checkpoint(Box<Checkpoint>),
    Child(Box<TaskSummary>),
    Decision(i64, Box<DecisionItem>),
    File(Box<SpaceFileSummary>),
    LinkStatus(Box<SpaceFileSummary>),
    OpenNote(i64, Box<OpenNote>),
    Outcome(Box<PersonRequest>),
    Request(Box<PersonRequest>),
    RequestLink(String),
    Result(Box<TaskResultVersion>),
    Verdict(Box<TaskVerdict>),
    Verification(i64, Box<VerifiedItem>),
    VerificationOutcome(i64, String, Box<VerifiedOutcome>),
}

/// Reads a task's current outline, with optional chapter selection and cursor paging.
pub async fn read_task_outline(
    state: &LibraryState,
    caller: &Caller,
    space: &str,
    task: &str,
    input: TaskOutlineInput,
) -> Result<TaskOutline, TaskError> {
    state
        .run_read(
            caller,
            "get_task_outline",
            CallTarget::Space(space),
            async |handle| {
                let task = task_in_space(handle, caller, space, task).await?;
                if !can_read_live_task(state, handle, caller, &task).await? {
                    return Err(TaskError::NotFound);
                }
                let query = cursor::Query::parse(&input)?;
                OutlineRead {
                    handle,
                    state,
                    caller,
                    chapter: query.chapter,
                    task: &task,
                }
                .page(query)
                .await
            },
        )
        .await
}

const STARTING: &str = "Starting";
const STARTING_CHAPTER: i64 = 1;

#[repr(u8)]
enum OutlineOrder {
    Checkpoint = 1,
    Child = 3,
    Decision = 5,
    File = 10,
    Heading = 0,
    LinkStatus = 11,
    OpenNote = 12,
    Outcome = 4,
    Request = 2,
    Result = 6,
    Verdict = 7,
    Verification = 8,
    VerificationOutcome = 9,
}

type Position = (i64, u8, i64, Uuid);

struct Chapter {
    id: Uuid,
    heading: TaskOutlineChapter,
}

struct OutlineRead<'a> {
    handle: OperationHandle<'a>,
    state: &'a LibraryState,
    caller: &'a Caller,
    chapter: Option<i64>,
    task: &'a space_task::Model,
}

impl OutlineRead<'_> {
    fn repo(&self) -> TaskOutlineRepository<'_, DatabaseTransaction> {
        TaskOutlineRepository {
            connection: self.handle.transaction(),
            tenant_id: self.task.tenant_id,
            space_id: self.task.space_id,
            task_id: self.task.id,
        }
    }

    fn chapter_at(chapters: &[Chapter], at: i64) -> i64 {
        STARTING_CHAPTER
            + chapters
                .get(STARTING_CHAPTER as usize..)
                .unwrap_or_default()
                .partition_point(|chapter| chapter.heading.at < at) as i64
    }

    async fn chapters(&self) -> Result<Vec<Chapter>, TaskError> {
        let Some(started) = self.task.started_at else {
            return Ok(Vec::new());
        };
        let mut rows = vec![(self.task.id, STARTING_CHAPTER, STARTING.into(), started)];
        rows.extend(self.repo().headings().await?);
        let mut rows = rows.into_iter().peekable();
        let running = matches!(self.task.state.as_str(), "working" | "waiting");
        let mut chapters = Vec::new();
        while let Some((id, number, headline, at)) = rows.next() {
            let next = rows.peek().map(|row| row.3);
            let live = next.is_none() && running;
            let state = if live {
                TaskOutlineChapterState::Live
            } else {
                TaskOutlineChapterState::Closed
            };
            chapters.push(Chapter {
                id,
                heading: TaskOutlineChapter {
                    number,
                    headline,
                    at: wire_time(at),
                    closed_at: if live {
                        None
                    } else {
                        next.or(self.task.ended_at).map(wire_time)
                    },
                    state,
                    count: 0,
                },
            });
        }
        Ok(chapters)
    }
}

impl OutlineRead<'_> {
    async fn page(&self, query: cursor::Query<'_>) -> Result<TaskOutline, TaskError> {
        let chapters = self.chapters().await?;
        if self
            .chapter
            .is_some_and(|number| !chapters.iter().any(|c| c.heading.number == number))
        {
            return Err(cursor::invalid("chapter"));
        }
        let cursor = cursor::Walk::new(self, &query).await?;
        let (header, records) = self.records(&chapters).await?;
        let mut counts = HashMap::new();
        for key in records.keys() {
            *counts.entry(key.0).or_default() += 1;
        }
        let mut headings = chapters
            .into_iter()
            .filter(|c| self.chapter.is_none_or(|number| c.heading.number == number))
            .map(|c| {
                let mut heading = c.heading;
                heading.count = counts.remove(&heading.number).unwrap_or_default();
                let key = (
                    heading.number,
                    OutlineOrder::Heading as u8,
                    heading.at,
                    c.id,
                );
                (key, heading)
            })
            .collect::<BTreeMap<_, _>>();
        let checkpoint = self
            .chapter
            .filter(|number| *number > STARTING_CHAPTER)
            .and_then(|_| headings.keys().next())
            .map(|&(number, _, at, id)| (number, OutlineOrder::Checkpoint as u8, at, id));
        let keys = headings
            .keys()
            .chain(records.keys())
            .copied()
            .chain(checkpoint);
        let (keys, next_cursor) = cursor.page(&query, keys)?;
        let selected = keys.iter().filter_map(|key| headings.remove(key)).collect();
        let objects = self.objects(keys, records).await?;
        Ok(TaskOutline {
            task_id: encode_task_id(self.task.random_id),
            key: format_key(KeyKind::Task, self.task.number),
            revision: cursor.revision,
            header,
            chapters: selected,
            objects,
            next_cursor,
        })
    }

    async fn objects(
        &self,
        keys: Vec<Position>,
        mut records: Records,
    ) -> Result<Vec<TaskOutlineObject>, TaskError> {
        if let Some(key) = keys
            .iter()
            .find(|key| key.1 == OutlineOrder::Checkpoint as u8)
        {
            let names = agent_names(self.handle.transaction(), &[self.task.space_id]).await?;
            let row = self
                .repo()
                .checkpoints(vec![key.3])
                .await?
                .pop()
                .ok_or_else(|| anyhow::anyhow!("Missing outline checkpoint"))?;
            records.insert(
                *key,
                TaskOutlineContent::Checkpoint(Box::new(named_checkpoint(&names, row)?)),
            );
        }
        Ok(keys
            .into_iter()
            .filter_map(|key @ (chapter, _, at, id)| {
                let content = records.remove(&key)?;
                let id = match &content {
                    TaskOutlineContent::Child(task) => task.task_id.expose().to_owned(),
                    _ => id.to_string(),
                };
                Some(TaskOutlineObject {
                    id,
                    chapter,
                    at,
                    content,
                })
            })
            .collect())
    }
}
