mod cursor;
mod records;

use std::collections::{BTreeMap, HashMap};

use typed_builder::TypedBuilder;
use uuid::Uuid;

use super::agent_names::agent_names;
use super::key::{KeyKind, format_key};
use super::live::can_read_live_task;
use super::stored::wire_time;
use super::tasks::{named_checkpoint, task_in_space};
use super::{Checkpoint, PageArgument, PersonRequest, TaskError, TaskSummary, encode_task_id};
use crate::entity::space_task;

use self::records::{Record, Records};
use crate::repository::TaskOutlineRepository;
use crate::{CallTarget, Caller, LibraryState, OperationHandle};

#[derive(Clone, Debug, TypedBuilder)]
#[non_exhaustive]
#[builder(field_defaults(default = None, setter(into)))]
pub struct TaskOutlineInput {
    pub chapter: Option<PageArgument>,
    pub order: Option<PageArgument>,
    pub limit: Option<PageArgument>,
    pub cursor: Option<PageArgument>,
}

#[derive(Clone, Debug)]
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

#[derive(Clone, Debug)]
pub struct TaskOutlineHeader {
    pub summary: TaskSummary,
    pub started_at: Option<i64>,
    pub ended_at: Option<i64>,
    pub latest_chapter: Option<i64>,
    pub waits: Vec<PersonRequest>,
    /// Space-local request keys for shared-channel sign-ins.
    pub request_links: Vec<String>,
    pub children: Vec<TaskSummary>,
}

#[derive(Clone, Debug)]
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

#[derive(Clone, Debug)]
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
    Outcome(Box<PersonRequest>),
    Request(Box<PersonRequest>),
    RequestLink(String),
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
    fn repo(&self) -> TaskOutlineRepository<'_> {
        TaskOutlineRepository {
            tx: self.handle.transaction(),
            task: self.task,
        }
    }

    fn chapter_at(chapters: &[Chapter], at: i64) -> i64 {
        1 + chapters
            .get(1..)
            .unwrap_or_default()
            .partition_point(|chapter| chapter.heading.at < at) as i64
    }

    async fn chapters(&self) -> Result<Vec<Chapter>, TaskError> {
        let Some(started) = self.task.started_at else {
            return Ok(Vec::new());
        };
        let mut rows = vec![(self.task.id, 1, "Starting".into(), started)];
        rows.extend(self.repo().headings().await?);
        Ok(rows
            .iter()
            .enumerate()
            .map(|(index, (id, number, headline, at))| {
                let next = rows.get(index + 1).map(|row| row.3);
                let live =
                    next.is_none() && matches!(self.task.state.as_str(), "working" | "waiting");
                Chapter {
                    id: *id,
                    heading: TaskOutlineChapter {
                        number: *number,
                        headline: headline.clone(),
                        at: wire_time(*at),
                        closed_at: next
                            .or(if live { None } else { self.task.ended_at })
                            .map(wire_time),
                        state: if live {
                            TaskOutlineChapterState::Live
                        } else {
                            TaskOutlineChapterState::Closed
                        },
                        count: 0,
                    },
                }
            })
            .collect())
    }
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

impl OutlineRead<'_> {
    async fn page(&self, query: cursor::Query<'_>) -> Result<TaskOutline, TaskError> {
        let mut chapters = self.chapters().await?;
        if self
            .chapter
            .is_some_and(|number| !chapters.iter().any(|c| c.heading.number == number))
        {
            return Err(cursor::invalid("chapter"));
        }
        let cursor = cursor::Walk::new(self, &query).await?;
        let (header, records) = self.records(&chapters).await?;
        let mut counts = HashMap::new();
        for (key, record) in &records {
            if matches!(record, Record::Content(_)) {
                *counts.entry(key.0).or_default() += 1;
            }
        }
        let mut headings = chapters
            .drain(..)
            .filter(|c| self.chapter.is_none_or(|number| c.heading.number == number))
            .map(|mut c| {
                c.heading.count = counts.remove(&c.heading.number).unwrap_or_default();
                ((c.heading.number, 0, c.heading.at, c.id), c.heading)
            })
            .collect::<BTreeMap<_, _>>();
        let mut keys: Vec<_> = headings.keys().chain(records.keys()).copied().collect();
        keys.sort_unstable_by(|a, b| query.compare(a, b));
        keys.retain(|key| {
            cursor
                .after
                .is_none_or(|after| query.compare(key, &after).is_gt())
        });
        let next_cursor = if keys.len() > query.limit {
            keys.truncate(query.limit);
            keys.last().map(|key| cursor.next(*key)).transpose()?
        } else {
            None
        };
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
        let ids = keys
            .iter()
            .filter(|key| matches!(records.get(key), Some(Record::Checkpoint)))
            .map(|key| key.3)
            .collect::<Vec<_>>();
        let mut checkpoints = HashMap::new();
        if !ids.is_empty() {
            let names = agent_names(self.handle.transaction(), &[self.task.space_id]).await?;
            for row in self.repo().checkpoints(ids).await? {
                checkpoints.insert(row.id, named_checkpoint(&names, row)?);
            }
        }
        let mut objects = Vec::new();
        for (chapter, kind, at, id) in keys {
            let Some(record) = records.remove(&(chapter, kind, at, id)) else {
                continue;
            };
            let content = match record {
                Record::Checkpoint => TaskOutlineContent::Checkpoint(Box::new(
                    checkpoints
                        .remove(&id)
                        .ok_or_else(|| anyhow::anyhow!("Missing outline checkpoint"))?,
                )),
                Record::Content(content) => content,
            };
            let id = match &content {
                TaskOutlineContent::Child(task) => task.task_id.expose().to_owned(),
                _ => id.to_string(),
            };
            objects.push(TaskOutlineObject {
                id,
                chapter,
                at,
                content,
            });
        }
        Ok(objects)
    }
}
