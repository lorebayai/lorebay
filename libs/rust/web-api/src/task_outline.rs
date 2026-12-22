use lorebay_core::{
    TaskOutline, TaskOutlineChapter, TaskOutlineChapterState, TaskOutlineContent,
    TaskOutlineHeader, TaskOutlineObject,
};
use lorebay_http::ApiTime;
use serde::Serialize;
use utoipa::ToSchema;

use crate::files::SpaceFileResponse;
use crate::person_requests::PersonRequestResponse;
use crate::problems::ApiProblem;
use crate::tasks::{
    CheckpointResponse, DecisionResponse, OpenNoteResponse, SpaceTaskSummaryResponse,
    TaskResultResponse, TaskResultVersionResponse, TaskVerdictResponse, VerifiedItemResponse,
    VerifiedOutcomeResponse,
};
use crate::times::{api_time, optional_time};

#[derive(Serialize, ToSchema)]
pub(crate) struct TaskOutlineResponse {
    kind: OutlineKind,
    task_id: String,
    key: String,
    revision: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    header: Option<OutlineHeader>,
    chapters: Vec<OutlineChapter>,
    objects: Vec<OutlineObject>,
    /// A walk can miss a concurrent insert until a change read from its original revision.
    #[schema(required = true)]
    next_cursor: Option<String>,
}

#[derive(Serialize, ToSchema)]
#[serde(rename_all = "snake_case")]
enum OutlineKind {
    Task,
}

#[derive(Serialize, ToSchema)]
struct OutlineHeader {
    summary: SpaceTaskSummaryResponse,
    started_at: Option<ApiTime>,
    ended_at: Option<ApiTime>,
    latest_chapter: Option<i64>,
    draft: Option<TaskResultResponse>,
    waits: Vec<PersonRequestResponse>,
    proposals: Vec<PersonRequestResponse>,
    request_links: Vec<String>,
    files: Vec<SpaceFileResponse>,
    children: Vec<SpaceTaskSummaryResponse>,
}

#[derive(Serialize, ToSchema)]
struct OutlineChapter {
    number: i64,
    headline: String,
    at: ApiTime,
    closed_at: Option<ApiTime>,
    state: OutlineChapterState,
    count: usize,
}

#[derive(Serialize, ToSchema)]
#[serde(rename_all = "snake_case")]
enum OutlineChapterState {
    Closed,
    Live,
}

#[derive(Serialize, ToSchema)]
struct OutlineObject {
    id: String,
    chapter: i64,
    at: ApiTime,
    #[serde(skip_serializing_if = "Option::is_none")]
    result_version: Option<i64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    item_key: Option<String>,
    #[serde(flatten)]
    content: OutlineContent,
}

#[derive(Serialize, ToSchema)]
#[serde(tag = "kind", content = "record", rename_all = "snake_case")]
enum OutlineContent {
    Checkpoint(Box<CheckpointResponse>),
    Child(Box<SpaceTaskSummaryResponse>),
    Decision(Box<DecisionResponse>),
    File(Box<SpaceFileResponse>),
    LinkStatus(Box<SpaceFileResponse>),
    OpenNote(Box<OpenNoteResponse>),
    Outcome(Box<PersonRequestResponse>),
    Request(Box<PersonRequestResponse>),
    RequestLink(String),
    Result(Box<TaskResultVersionResponse>),
    Verdict(Box<TaskVerdictResponse>),
    Verification(Box<VerifiedItemResponse>),
    VerificationOutcome(Box<VerifiedOutcomeResponse>),
}

impl TryFrom<TaskOutline> for TaskOutlineResponse {
    type Error = ApiProblem;

    fn try_from(outline: TaskOutline) -> Result<Self, Self::Error> {
        Ok(Self {
            kind: OutlineKind::Task,
            task_id: outline.task_id,
            key: outline.key,
            revision: outline.revision,
            header: outline.header.map(TryInto::try_into).transpose()?,
            chapters: convert(outline.chapters)?,
            objects: convert(outline.objects)?,
            next_cursor: outline.next_cursor,
        })
    }
}

impl TryFrom<TaskOutlineHeader> for OutlineHeader {
    type Error = ApiProblem;

    fn try_from(header: TaskOutlineHeader) -> Result<Self, Self::Error> {
        Ok(Self {
            summary: header.summary.try_into()?,
            started_at: optional_time(header.started_at)?,
            ended_at: optional_time(header.ended_at)?,
            latest_chapter: header.latest_chapter,
            draft: header.draft.map(TryInto::try_into).transpose()?,
            waits: convert(header.waits)?,
            proposals: convert(header.proposals)?,
            request_links: header.request_links,
            files: convert(header.files)?,
            children: convert(header.children)?,
        })
    }
}

impl TryFrom<TaskOutlineChapter> for OutlineChapter {
    type Error = ApiProblem;

    fn try_from(chapter: TaskOutlineChapter) -> Result<Self, Self::Error> {
        Ok(Self {
            number: chapter.number,
            headline: chapter.headline,
            at: api_time(chapter.at)?,
            closed_at: optional_time(chapter.closed_at)?,
            state: match chapter.state {
                TaskOutlineChapterState::Live => OutlineChapterState::Live,
                TaskOutlineChapterState::Closed => OutlineChapterState::Closed,
            },
            count: chapter.count,
        })
    }
}

impl TryFrom<TaskOutlineObject> for OutlineObject {
    type Error = ApiProblem;

    fn try_from(object: TaskOutlineObject) -> Result<Self, Self::Error> {
        let mut result_version = None;
        let mut item_key = None;
        let content = match object.content {
            TaskOutlineContent::Checkpoint(row) => {
                OutlineContent::Checkpoint(Box::new((*row).try_into()?))
            }
            TaskOutlineContent::Child(row) => OutlineContent::Child(Box::new((*row).try_into()?)),
            TaskOutlineContent::Decision(version, row) => {
                result_version = Some(version);
                OutlineContent::Decision(Box::new((*row).into()))
            }
            TaskOutlineContent::File(row) => OutlineContent::File(Box::new((*row).try_into()?)),
            TaskOutlineContent::LinkStatus(row) => {
                OutlineContent::LinkStatus(Box::new((*row).try_into()?))
            }
            TaskOutlineContent::OpenNote(version, row) => {
                result_version = Some(version);
                OutlineContent::OpenNote(Box::new((*row).into()))
            }
            TaskOutlineContent::Outcome(row) => {
                OutlineContent::Outcome(Box::new((*row).try_into()?))
            }
            TaskOutlineContent::Request(row) => {
                OutlineContent::Request(Box::new((*row).try_into()?))
            }
            TaskOutlineContent::RequestLink(key) => OutlineContent::RequestLink(key),
            TaskOutlineContent::Result(row) => OutlineContent::Result(Box::new((*row).try_into()?)),
            TaskOutlineContent::Verdict(row) => {
                OutlineContent::Verdict(Box::new((*row).try_into()?))
            }
            TaskOutlineContent::Verification(version, row) => {
                result_version = Some(version);
                OutlineContent::Verification(Box::new((*row).try_into()?))
            }
            TaskOutlineContent::VerificationOutcome(version, key, row) => {
                result_version = Some(version);
                item_key = Some(key);
                OutlineContent::VerificationOutcome(Box::new((*row).try_into()?))
            }
            _ => {
                return Err(ApiProblem::internal(
                    anyhow::anyhow!("Unknown outline record").as_ref(),
                ));
            }
        };
        Ok(Self {
            id: object.id,
            chapter: object.chapter,
            at: api_time(object.at)?,
            result_version,
            item_key,
            content,
        })
    }
}

fn convert<T, U: TryFrom<T, Error = ApiProblem>>(rows: Vec<T>) -> Result<Vec<U>, ApiProblem> {
    rows.into_iter().map(TryInto::try_into).collect()
}
