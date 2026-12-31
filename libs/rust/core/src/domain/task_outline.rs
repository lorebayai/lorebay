use std::collections::{BTreeMap, BTreeSet, HashMap};

use sea_orm::DatabaseTransaction;
use serde::Serialize;
use typed_builder::TypedBuilder;
use uuid::Uuid;

use self::records::Records;
use super::agent_names::agent_names_for_caller;
use super::key::{KeyKind, format_key};
use super::live::can_read_live_task;
use super::stored::wire_time;
use super::task_marks::{add_agent_marks, outline_slots};
use super::tasks::{named_checkpoint, readable_task, task_in_space};
use super::{
    Checkpoint, PageArgument, PersonRequest, TaskError, TaskSummary, TaskTarget, encode_task_id,
};
use crate::entity::space_task;
use crate::repository::TaskOutlineRepository;
use crate::{
    CallTarget, Caller, DecisionItem, LibraryState, OpenNote, OperationHandle, SpaceFileSummary,
    TaskResult, TaskResultVersion, TaskReviewState, TaskState, TaskVerdict, VerifiedAgentOutcome,
    VerifiedItem, VerifiedItemState, VerifiedOutcome,
};

pub(in crate::domain) mod changes;
pub(in crate::domain) mod cursor;
pub(in crate::domain) mod records;
pub(super) use self::text::ordinal;
mod text;

pub use text::{
    TaskOutlineText, TaskOutlineTextChapter, TaskOutlineTextInput, read_task_outline_text,
};

#[derive(Clone, Debug, TypedBuilder)]
#[non_exhaustive]
#[builder(field_defaults(default = None, setter(into)))]
pub struct TaskOutlineInput {
    pub since: Option<PageArgument>,
    pub chapter: Option<PageArgument>,
    pub order: Option<PageArgument>,
    pub limit: Option<PageArgument>,
    pub cursor: Option<PageArgument>,
}

#[derive(Clone, Debug, TypedBuilder)]
#[non_exhaustive]
#[builder(field_defaults(setter(into)))]
pub struct TaskOutline {
    pub task_id: String,
    pub key: String,
    pub revision: String,
    pub header: Option<TaskOutlineHeader>,
    /// A change page includes only these replacements from its header.
    #[builder(default = None)]
    pub header_fields: Option<Vec<TaskOutlineHeaderField>>,
    pub chapters: Vec<TaskOutlineChapter>,
    pub objects: Vec<TaskOutlineObject>,
    /// A walk can miss concurrent inserts before the cursor until the next `since` read.
    pub next_cursor: Option<String>,
}

#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd)]
pub enum TaskOutlineHeaderField {
    Children,
    Draft,
    Files,
    Requests,
    Summary,
    Timing,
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
    pub has_failure: bool,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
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

/// Reads the current outline, one chapter, or changes since a saved revision.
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
                let query = cursor::Query::parse(&input, state.settings().core.pages)?;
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

    pub(super) fn chapter_at(chapters: &[Chapter], at: i64) -> i64 {
        STARTING_CHAPTER
            + chapters
                .get(STARTING_CHAPTER as usize..)
                .unwrap_or_default()
                .partition_point(|chapter| chapter.heading.at < at) as i64
    }

    pub(super) async fn load_checkpoints(
        &self,
        ids: Vec<Uuid>,
    ) -> Result<HashMap<Uuid, Checkpoint>, TaskError> {
        if ids.is_empty() {
            return Ok(HashMap::new());
        }
        let names = agent_names_for_caller(
            self.handle.transaction(),
            &[self.task.space_id],
            self.caller,
        )
        .await?;
        self.repo()
            .checkpoints(ids)
            .await?
            .into_iter()
            .map(|row| Ok((row.id, named_checkpoint(&names, row)?)))
            .collect()
    }

    async fn chapters(&self) -> Result<Vec<Chapter>, TaskError> {
        let Some(started) = self.task.started_at else {
            return self
                .chapter
                .map_or(Ok(Vec::new()), |_| Err(cursor::invalid("chapter")));
        };
        let mut rows = vec![(self.task.id, STARTING_CHAPTER, STARTING.into(), started)];
        rows.extend(self.repo().headings().await?);
        let mut chapters = rows
            .into_iter()
            .map(|(id, number, headline, at)| Chapter {
                id,
                heading: TaskOutlineChapter {
                    number,
                    headline,
                    at: wire_time(at),
                    closed_at: None,
                    state: TaskOutlineChapterState::Closed,
                    count: 0,
                    has_failure: false,
                },
            })
            .collect::<Vec<_>>();
        assign_chapter_states(
            &mut chapters,
            matches!(self.task.state.as_str(), "working" | "waiting"),
            self.task.ended_at.map(wire_time),
        );
        if self
            .chapter
            .is_some_and(|number| !chapters.iter().any(|c| c.heading.number == number))
        {
            return Err(cursor::invalid("chapter"));
        }
        Ok(chapters)
    }
}

struct PageData {
    header: Option<TaskOutlineHeader>,
    records: Records,
    headings: BTreeMap<Position, TaskOutlineChapter>,
    checkpoints: Vec<Position>,
    selected_checkpoint: Option<Position>,
}

impl OutlineRead<'_> {
    fn empty_page(&self, revision: String) -> TaskOutline {
        TaskOutline {
            task_id: encode_task_id(self.task.random_id),
            key: format_key(KeyKind::Task, self.task.number),
            revision,
            header: None,
            header_fields: None,
            chapters: Vec::new(),
            objects: Vec::new(),
            next_cursor: None,
        }
    }

    async fn walk(
        &self,
        query: &cursor::Query<'_>,
    ) -> Result<(cursor::Walk, Option<changes::Changes>), TaskError> {
        let read = cursor::CursorRead {
            handle: self.handle,
            state: self.state,
            caller: self.caller,
            subject: cursor::Subject::Task(self.task),
        };
        let cursor = cursor::Walk::new(&read, query).await?;
        let changes = match &cursor.base {
            Some(base) => Some(
                changes::Changes::read(self, base, cursor.through, cursor.after.is_some()).await?,
            ),
            None => None,
        };
        Ok((cursor, changes))
    }

    async fn load_page_data(
        &self,
        delta: Option<&changes::Changes>,
    ) -> Result<PageData, TaskError> {
        let chapters = self.chapters().await?;
        let checkpoints = delta
            .map(|delta| checkpoint_positions(&chapters, &delta.checkpoints))
            .unwrap_or_default();
        let first_new = checkpoints.first().map(|key| key.0);
        let mut changed_chapters = changed_headings(&chapters, &checkpoints, delta);
        let scope = delta
            .filter(|delta| delta.only_summary())
            .map(|_| record_scope(&chapters, &changed_chapters, first_new));
        let (header, mut records, extras) = self
            .records_with_extras(&chapters, scope.as_ref(), delta)
            .await?;
        let counts = counts(&records);
        let failed = failed_chapters(&records, &extras);
        if let Some(delta) = delta {
            changed_chapters.extend(dependent_failure_chapters(&records, &extras, delta));
            delta.filter_records(&mut records, first_new)?;
            changed_chapters.extend(records.keys().map(|key| key.0));
        }
        if chapters.is_empty() {
            records.retain(|_, content| !matches!(content, TaskOutlineContent::File(_)));
        }
        let headings = headings(
            chapters.into_iter().filter(|chapter| {
                self.chapter
                    .is_none_or(|number| chapter.heading.number == number)
                    && (delta.is_none() || changed_chapters.contains(&chapter.heading.number))
            }),
            counts,
            &failed,
        );
        let selected_checkpoint = self
            .chapter
            .filter(|number| *number > STARTING_CHAPTER)
            .and_then(|_| headings.keys().next())
            .map(|&(number, _, at, id)| (number, OutlineOrder::Checkpoint as u8, at, id));
        Ok(PageData {
            header,
            records,
            headings,
            checkpoints,
            selected_checkpoint,
        })
    }

    async fn page(&self, query: cursor::Query<'_>) -> Result<TaskOutline, TaskError> {
        let (cursor, changes) = self.walk(&query).await?;
        let delta = changes.as_ref();
        if delta.is_some_and(|delta| *delta == changes::Changes::default()) {
            return Ok(self.empty_page(cursor.revision));
        }
        let mut data = self.load_page_data(delta).await?;
        let keys = data
            .headings
            .keys()
            .chain(data.records.keys())
            .copied()
            .chain(data.selected_checkpoint)
            .chain(data.checkpoints);
        let (keys, next_cursor) = cursor.page(&query, keys)?;
        let selected = keys
            .iter()
            .filter_map(|key| data.headings.remove(key))
            .collect();
        let mut objects = self.objects(keys, data.records).await?;
        let slots = outline_slots(data.header.as_mut(), &mut objects);
        let tx = self.handle.transaction();
        add_agent_marks(self.state, tx, &self.caller.tenant_id, slots).await?;
        Ok(TaskOutline {
            header: data.header,
            header_fields: delta.map(changes::Changes::header_fields),
            chapters: selected,
            objects,
            next_cursor,
            ..self.empty_page(cursor.revision)
        })
    }

    async fn objects(
        &self,
        keys: Vec<Position>,
        mut records: Records,
    ) -> Result<Vec<TaskOutlineObject>, TaskError> {
        let checkpoints: Vec<Uuid> = keys
            .iter()
            .filter(|key| key.1 == OutlineOrder::Checkpoint as u8)
            .map(|key| key.3)
            .collect();
        let positions: HashMap<Uuid, Position> = keys
            .iter()
            .filter(|key| key.1 == OutlineOrder::Checkpoint as u8)
            .map(|key| (key.3, *key))
            .collect();
        for (id, checkpoint) in self.load_checkpoints(checkpoints).await? {
            records.insert(
                positions[&id],
                TaskOutlineContent::Checkpoint(Box::new(checkpoint)),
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

fn assign_chapter_states(chapters: &mut [Chapter], running: bool, ended_at: Option<i64>) {
    let len = chapters.len();
    for idx in 0..len {
        let next_at = chapters.get(idx + 1).map(|next| next.heading.at);
        let live = idx + 1 == len && running;
        chapters[idx].heading.state = if live {
            TaskOutlineChapterState::Live
        } else {
            TaskOutlineChapterState::Closed
        };
        chapters[idx].heading.closed_at = if live { None } else { next_at.or(ended_at) };
    }
}

fn changed_headings(
    chapters: &[Chapter],
    checkpoints: &[Position],
    delta: Option<&changes::Changes>,
) -> BTreeSet<i64> {
    let mut changed = checkpoints
        .iter()
        .flat_map(|key| [key.0 - 1, key.0])
        .collect::<BTreeSet<_>>();
    if delta.is_some_and(|delta| delta.fields.contains(&TaskOutlineHeaderField::Timing))
        && let Some(chapter) = chapters.last()
    {
        changed.insert(chapter.heading.number);
    }
    changed
}

fn record_scope(
    chapters: &[Chapter],
    changed: &BTreeSet<i64>,
    first_new: Option<i64>,
) -> BTreeSet<i64> {
    let mut scope = changed.clone();
    if let Some((first, last)) = first_new.zip(chapters.last()) {
        scope.extend(first..=last.heading.number);
    }
    scope
}

fn checkpoint_positions(chapters: &[Chapter], checkpoints: &BTreeSet<Uuid>) -> Vec<Position> {
    chapters
        .iter()
        .filter(|chapter| checkpoints.contains(&chapter.id))
        .map(|chapter| {
            (
                chapter.heading.number,
                OutlineOrder::Checkpoint as u8,
                chapter.heading.at,
                chapter.id,
            )
        })
        .collect()
}

fn counts(records: &Records) -> HashMap<i64, usize> {
    let mut counts = HashMap::new();
    for key in records.keys() {
        *counts.entry(key.0).or_default() += 1;
    }
    counts
}

fn is_returned_or_declined(state: TaskReviewState) -> bool {
    matches!(
        state,
        TaskReviewState::ChangesRequested | TaskReviewState::Declined
    )
}

fn unreplaced(version: i64, max_accepted: Option<i64>) -> bool {
    max_accepted.is_none_or(|accepted| accepted < version)
}

fn content_failed(content: &TaskOutlineContent, extras: &records::OutlineExtras) -> bool {
    let max_accepted = extras.max_accepted_version;
    match content {
        TaskOutlineContent::Verification(_, item) => {
            item.outcome == VerifiedAgentOutcome::Fail || item.state == VerifiedItemState::Failed
        }
        TaskOutlineContent::VerificationOutcome(_, _, outcome) => !outcome.pass,
        TaskOutlineContent::Child(child) => child.state == TaskState::Failed,
        TaskOutlineContent::Result(result) => {
            is_returned_or_declined(result.review) && unreplaced(result.version, max_accepted)
        }
        TaskOutlineContent::Verdict(verdict) => {
            verdict.voided_by.is_none()
                && is_returned_or_declined(verdict.verdict)
                && extras
                    .standing_review
                    .get(&verdict.version)
                    .is_some_and(|review| *review == verdict.verdict)
                && unreplaced(verdict.version, max_accepted)
        }
        _ => false,
    }
}

fn failed_chapters(records: &Records, extras: &records::OutlineExtras) -> BTreeSet<i64> {
    records
        .iter()
        .filter(|(_, content)| content_failed(content, extras))
        .map(|(key, _)| key.0)
        .collect()
}

fn dependent_failure_chapters(
    records: &Records,
    extras: &records::OutlineExtras,
    delta: &changes::Changes,
) -> BTreeSet<i64> {
    let Some(changed_version) = delta.results.iter().copied().max() else {
        return BTreeSet::new();
    };
    records
        .iter()
        .filter(|(_, content)| match content {
            TaskOutlineContent::Result(result) => {
                result.version < changed_version
                    && extras
                        .standing_review
                        .get(&result.version)
                        .copied()
                        .is_some_and(is_returned_or_declined)
            }
            TaskOutlineContent::Verdict(verdict) => {
                verdict.voided_by.is_none()
                    && verdict.version < changed_version
                    && is_returned_or_declined(verdict.verdict)
            }
            _ => false,
        })
        .map(|(key, _)| key.0)
        .collect()
}

fn headings(
    chapters: impl Iterator<Item = Chapter>,
    mut counts: HashMap<i64, usize>,
    failed: &BTreeSet<i64>,
) -> BTreeMap<Position, TaskOutlineChapter> {
    chapters
        .map(|chapter| {
            let mut heading = chapter.heading;
            heading.count = counts.remove(&heading.number).unwrap_or_default();
            heading.has_failure = failed.contains(&heading.number);
            (
                (
                    heading.number,
                    OutlineOrder::Heading as u8,
                    heading.at,
                    chapter.id,
                ),
                heading,
            )
        })
        .collect()
}
