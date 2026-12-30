use lorebay_core::{
    TaskOutline, TaskOutlineChapter, TaskOutlineChapterState, TaskOutlineContent,
    TaskOutlineHeader, TaskOutlineHeaderField as Field, TaskOutlineObject, TaskOutlineText,
    TaskOutlineTextChapter,
};
use lorebay_http::ApiTime;
use serde::Serialize;
use typed_builder::TypedBuilder;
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

#[derive(Clone, Copy, Debug, Serialize, ToSchema)]
#[serde(rename_all = "snake_case")]
#[expect(dead_code, reason = "utoipa query parameter schema")]
pub(crate) enum OutlineOrderParam {
    Newest,
    Oldest,
}

#[derive(Clone, Debug, Serialize, ToSchema, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct TaskOutlineResponse {
    kind: OutlineKind,
    task_id: String,
    key: String,
    revision: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schema(nullable = false)]
    header: Option<OutlineHeader>,
    chapters: Vec<OutlineChapter>,
    objects: Vec<OutlineObject>,
    /// A walk can miss concurrent inserts before the cursor until the next `since` read.
    #[schema(required = true)]
    next_cursor: Option<String>,
}

#[derive(Clone, Copy, Debug, Serialize, ToSchema)]
#[serde(rename_all = "snake_case")]
enum OutlineKind {
    Task,
}

/// The typed records, or with `text=true` the text an agent reads.
#[derive(Clone, Debug, Serialize, ToSchema)]
#[serde(untagged)]
pub(crate) enum TaskOutlineAnswer {
    Records(Box<TaskOutlineResponse>),
    Text(TaskOutlineTextResponse),
}

#[derive(Clone, Debug, Serialize, ToSchema, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct TaskOutlineTextResponse {
    kind: OutlineKind,
    task_id: String,
    key: String,
    #[schema(required = true)]
    short_link: Option<String>,
    /// Send it with `part` to read that part. It isn't a `since` value.
    revision: String,
    part: usize,
    parts: usize,
    text: String,
    chapters: Vec<OutlineTextChapter>,
}

#[derive(Clone, Debug, Serialize, ToSchema, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
struct OutlineTextChapter {
    number: i64,
    /// As the text names it, with its counts.
    name: String,
    state: OutlineChapterState,
}

impl From<TaskOutlineText> for TaskOutlineTextResponse {
    fn from(outline: TaskOutlineText) -> Self {
        Self {
            kind: OutlineKind::Task,
            task_id: outline.task_id,
            key: outline.key,
            short_link: outline.short_link,
            revision: outline.revision,
            part: outline.part,
            parts: outline.parts,
            text: outline.text,
            chapters: outline.chapters.into_iter().map(Into::into).collect(),
        }
    }
}

impl From<TaskOutlineTextChapter> for OutlineTextChapter {
    fn from(chapter: TaskOutlineTextChapter) -> Self {
        Self {
            number: chapter.number,
            name: chapter.name,
            state: chapter.state.into(),
        }
    }
}

#[derive(Clone, Debug, Serialize, ToSchema, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
struct OutlineHeader {
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schema(nullable = false)]
    summary: Option<SpaceTaskSummaryResponse>,
    #[serde(skip_serializing_if = "Option::is_none")]
    started_at: Option<Option<ApiTime>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    ended_at: Option<Option<ApiTime>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    latest_chapter: Option<Option<i64>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    draft: Option<Option<TaskResultResponse>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schema(nullable = false)]
    waits: Option<Vec<PersonRequestResponse>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schema(nullable = false)]
    proposals: Option<Vec<PersonRequestResponse>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schema(nullable = false)]
    request_links: Option<Vec<String>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schema(nullable = false)]
    files: Option<Vec<SpaceFileResponse>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schema(nullable = false)]
    children: Option<Vec<SpaceTaskSummaryResponse>>,
}

#[derive(Clone, Debug, Serialize, ToSchema, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
struct OutlineChapter {
    number: i64,
    headline: String,
    at: ApiTime,
    #[schema(required = true)]
    closed_at: Option<ApiTime>,
    state: OutlineChapterState,
    count: usize,
    has_failure: bool,
}

#[derive(Clone, Copy, Debug, Serialize, ToSchema)]
#[serde(rename_all = "snake_case")]
enum OutlineChapterState {
    Closed,
    Live,
}

#[derive(Clone, Debug, Serialize, ToSchema, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
struct OutlineObject {
    id: String,
    chapter: i64,
    at: ApiTime,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schema(nullable = false)]
    result_version: Option<i64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schema(nullable = false)]
    item_key: Option<String>,
    #[serde(flatten)]
    content: OutlineContent,
}

#[derive(Clone, Debug, Serialize, ToSchema)]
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
            header: outline
                .header
                .map(|header| OutlineHeader::new(header, outline.header_fields.as_deref()))
                .transpose()?,
            chapters: convert(outline.chapters)?,
            objects: convert(outline.objects)?,
            next_cursor: outline.next_cursor,
        })
    }
}

impl OutlineHeader {
    fn new(header: TaskOutlineHeader, fields: Option<&[Field]>) -> Result<Self, ApiProblem> {
        let includes = |field| fields.is_none_or(|fields| fields.contains(&field));
        Ok(Self {
            summary: includes(Field::Summary)
                .then(|| header.summary.try_into())
                .transpose()?,
            started_at: includes(Field::Timing)
                .then(|| optional_time(header.started_at))
                .transpose()?,
            ended_at: includes(Field::Timing)
                .then(|| optional_time(header.ended_at))
                .transpose()?,
            latest_chapter: includes(Field::Timing).then_some(header.latest_chapter),
            draft: includes(Field::Draft)
                .then(|| header.draft.map(TryInto::try_into).transpose())
                .transpose()?,
            waits: includes(Field::Requests)
                .then(|| convert(header.waits))
                .transpose()?,
            proposals: includes(Field::Requests)
                .then(|| convert(header.proposals))
                .transpose()?,
            request_links: includes(Field::Requests).then_some(header.request_links),
            files: includes(Field::Files)
                .then(|| convert(header.files))
                .transpose()?,
            children: includes(Field::Children)
                .then(|| convert(header.children))
                .transpose()?,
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
            state: chapter.state.into(),
            count: chapter.count,
            has_failure: chapter.has_failure,
        })
    }
}

impl From<TaskOutlineChapterState> for OutlineChapterState {
    fn from(state: TaskOutlineChapterState) -> Self {
        match state {
            TaskOutlineChapterState::Live => Self::Live,
            TaskOutlineChapterState::Closed => Self::Closed,
        }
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
