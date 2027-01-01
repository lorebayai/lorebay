use std::collections::BTreeMap;

use crate::tasks::mark_fields;
use axum::{Json, extract::State};
use lorebay_core::{
    AgentFileRead, AttachmentCheck, AttachmentEntry, AttachmentGoal, EvidenceFor, FileAdder,
    FileAt, FileDetailBody, FileGroup, FileGroupHeading, FileTaskIdentity, FileVersion,
    FileVersionAuthor, KnowledgeProposalVendor, Limit, PageOptions, PersonRef, RankedSpaceFile,
    SpaceFileFilters, SpaceFileStorage, SpaceFileSummary, SpaceFileTasks, get_file_storage,
    list_space_file_tasks, list_space_files, list_space_files_ranked, read_space_file,
};
use lorebay_http::{ApiTime, Page, PageQuery};
use lorebay_messages::message;
use lorebay_problem::ProblemDocument;
use lorebay_types::parse_file_version;
use serde::{Deserialize, Serialize};
use typed_builder::TypedBuilder;
use utoipa::{IntoParams, ToSchema};

use super::link::LinkRecordResponse;
use super::search::{FileSearchResponse, search};
use super::upload::FilePath;
use crate::WebApiState;
use crate::extract::{ApiPath, ApiQuery, NamespaceCaller};
use crate::messages;
use crate::pagination::{api_page, page_options};
use crate::problems::ApiProblem;
use crate::spaces::SpacePath;
use crate::tasks::{ApiAgentFileRole, ApiFileVersionState, TaskSpaceResponse};
use crate::times::api_time;

#[derive(Clone, Debug, Deserialize, IntoParams, TypedBuilder)]
#[into_params(parameter_in = Query)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct FileFilters {
    /// File name selector: `<task-key-or-id>/<name>`, file UUID, or file key.
    pub(super) name: Option<String>,
    /// Task key or random ID.
    pub(super) task: Option<String>,
    /// Search the task files and links the reader can open.
    pub(super) q: Option<String>,
    /// For search, `best` (the default) or `newest`.
    pub(super) sort: Option<String>,
    /// Without `q`, `task` (default) returns groups, each under its task or the check or entry
    /// people attached its files to, and `none` returns a ranked flat list of task files
    /// (`to_review` first, then reported links, then newest, then stable ID). Search supports `task`.
    pub(super) group: Option<String>,
    #[param(ignore)]
    #[serde(flatten)]
    pub(super) extra: BTreeMap<String, String>,
}

#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct FileReadQuery {
    v: Option<String>,
}

impl FileReadQuery {
    pub fn version(&self) -> Option<i64> {
        // Keep invalid numbers distinct from an absent selection through the access check.
        self.v
            .as_deref()
            .map(|value| parse_file_version(value).unwrap_or_default())
    }
}

#[derive(Clone, Debug, Serialize, ToSchema, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct FileTaskResponse {
    task_id: String,
    key: String,
    #[schema(required = true)]
    short_link: Option<String>,
    title: String,
}

impl From<FileTaskIdentity> for FileTaskResponse {
    fn from(task: FileTaskIdentity) -> Self {
        Self {
            task_id: task.task_id,
            key: task.key,
            short_link: task.short_link,
            title: task.title,
        }
    }
}

#[derive(Clone, Debug, Serialize, ToSchema, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct SpaceFileResponse {
    #[serde(skip_serializing_if = "Option::is_none")]
    space: Option<TaskSpaceResponse>,
    id: String,
    key: String,
    #[schema(required = true)]
    short_link: Option<String>,
    name: String,
    title: String,
    kind: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    version: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    version_id: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    hash: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    state: Option<ApiFileVersionState>,
    #[serde(skip_serializing_if = "Option::is_none")]
    summary: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    role: Option<ApiAgentFileRole>,
    #[serde(skip_serializing_if = "Option::is_none")]
    text: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    agent_id: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    agent_name: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    added_by: Option<FileAdder>,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schema(nullable = false)]
    agent_vendor: Option<KnowledgeProposalVendor>,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schema(nullable = false)]
    agent_sponsor: Option<PersonRef>,
    #[serde(skip_serializing_if = "Option::is_none")]
    size: Option<i64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    scanned: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    link: Option<LinkRecordResponse>,
    created_at: ApiTime,
    completed_at: ApiTime,
    #[serde(skip_serializing_if = "Option::is_none")]
    restored_from: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    restored_from_version: Option<u64>,
}

impl TryFrom<SpaceFileSummary> for SpaceFileResponse {
    type Error = ApiProblem;
    fn try_from(file: SpaceFileSummary) -> Result<Self, Self::Error> {
        let (agent_vendor, agent_sponsor) = mark_fields(file.file.agent_mark);
        Ok(Self {
            space: file.space.map(Into::into),
            id: file.file.id,
            key: file.file.key,
            short_link: file.file.short_link,
            name: file.name,
            title: file.title,
            kind: file.kind,
            version: file.file.version,
            version_id: file.file.version_id,
            hash: file.file.hash,
            state: file.file.state.map(Into::into),
            summary: file.file.summary,
            role: file.file.role.map(Into::into),
            text: file.file.text,
            agent_id: file.file.agent_id,
            agent_name: file.file.agent_name,
            added_by: file.file.added_by,
            agent_vendor,
            agent_sponsor,
            size: file.file.size,
            scanned: file.file.scanned,
            link: file.file.link.map(TryInto::try_into).transpose()?,
            created_at: api_time(file.file.created_at)?,
            completed_at: api_time(file.file.completed_at)?,
            restored_from: file.file.restored_from,
            restored_from_version: file.file.restored_from_version,
        })
    }
}

#[derive(Clone, Debug, Serialize, ToSchema, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct FileGroupResponse {
    #[serde(flatten)]
    heading: FileGroupHeadingResponse,
    files: Vec<SpaceFileResponse>,
}

#[derive(Clone, Debug, Serialize, ToSchema)]
#[serde(untagged)]
pub(crate) enum FileGroupHeadingResponse {
    Check {
        goal: AttachmentGoal,
        check: AttachmentCheck,
    },
    Entry {
        entry: AttachmentEntry,
    },
    Task {
        task: FileTaskResponse,
    },
}

impl From<FileGroupHeading> for FileGroupHeadingResponse {
    fn from(heading: FileGroupHeading) -> Self {
        match heading {
            FileGroupHeading::Check { goal, check } => Self::Check { goal, check },
            FileGroupHeading::Entry { entry } => Self::Entry { entry },
            FileGroupHeading::Task { task } => Self::Task { task: task.into() },
        }
    }
}

#[derive(Clone, Debug, Serialize, ToSchema, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct RankedSpaceFileResponse {
    task: FileTaskResponse,
    to_review: bool,
    #[serde(flatten)]
    file: SpaceFileResponse,
}

impl TryFrom<RankedSpaceFile> for RankedSpaceFileResponse {
    type Error = ApiProblem;
    fn try_from(item: RankedSpaceFile) -> Result<Self, Self::Error> {
        Ok(Self {
            task: item.task.into(),
            to_review: item.to_review,
            file: item.file.try_into()?,
        })
    }
}

#[derive(Debug, Serialize, ToSchema)]
#[serde(untagged)]
pub(crate) enum FileListResponse {
    List(Page<FileGroupResponse>),
    Ranked(Page<RankedSpaceFileResponse>),
    Search(FileSearchResponse),
}

impl TryFrom<FileGroup> for FileGroupResponse {
    type Error = ApiProblem;
    fn try_from(group: FileGroup) -> Result<Self, Self::Error> {
        Ok(Self {
            heading: group.heading.into(),
            files: group
                .files
                .into_iter()
                .map(TryInto::try_into)
                .collect::<Result<_, _>>()?,
        })
    }
}

#[derive(Clone, Debug, Serialize, ToSchema, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct LiveFileDetailResponse {
    #[serde(flatten)]
    file: SpaceFileResponse,
    space: TaskSpaceResponse,
    #[schema(required = true)]
    task: Option<FileTaskResponse>,
    #[schema(required = true)]
    attached_to: Option<lorebay_core::FileAttachment>,
    versions: Vec<FileVersionResponse>,
    #[serde(skip_serializing_if = "Option::is_none")]
    hidden_runs: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    text_cut: Option<String>,
    #[builder(default = Vec::new())]
    evidence_for: Vec<EvidenceFor>,
}

#[derive(Clone, Debug, Serialize, ToSchema)]
pub(super) struct FileVersionActorResponse {
    id: String,
    name: String,
    /// Present only when the person has left or was removed from the tenant.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    former: bool,
}

#[derive(Clone, Debug, Serialize, ToSchema)]
pub(super) struct FileVersionVendorResponse {
    #[serde(skip_serializing_if = "Option::is_none")]
    code: Option<String>,
    name: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    strength: Option<&'static str>,
}

#[derive(Clone, Debug, Serialize, ToSchema)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub(super) enum FileVersionAuthorResponse {
    Agent {
        id: String,
        name: String,
        #[serde(skip_serializing_if = "Option::is_none")]
        vendor: Option<FileVersionVendorResponse>,
        #[serde(rename = "for")]
        for_person: FileVersionActorResponse,
    },
    Person {
        id: String,
        name: String,
        #[serde(skip_serializing_if = "std::ops::Not::not")]
        former: bool,
    },
}

impl From<FileVersionAuthor> for FileVersionAuthorResponse {
    fn from(author: FileVersionAuthor) -> Self {
        match author {
            FileVersionAuthor::Agent {
                id,
                name,
                vendor,
                for_person,
            } => Self::Agent {
                id,
                name,
                vendor: vendor.map(|mark| FileVersionVendorResponse {
                    code: mark.code,
                    name: mark.name,
                    strength: mark.strength.map(|strength| strength.as_str()),
                }),
                for_person: FileVersionActorResponse {
                    id: for_person.id,
                    name: for_person.name,
                    former: for_person.former,
                },
            },
            FileVersionAuthor::Person { id, name, former } => Self::Person { id, name, former },
        }
    }
}

#[derive(Clone, Debug, Serialize, ToSchema)]
#[serde(untagged)]
pub(super) enum FileVersionResponse {
    Erased(ErasedVersionResponse),
    Live {
        id: String,
        number: u64,
        created_at: ApiTime,
        author: Box<FileVersionAuthorResponse>,
        size: i64,
        hash: String,
        scanned: bool,
        state: ApiFileVersionState,
        #[serde(skip_serializing_if = "Option::is_none")]
        restored_from: Option<String>,
        #[serde(skip_serializing_if = "Option::is_none")]
        restored_from_version: Option<u64>,
    },
}

impl TryFrom<FileVersion> for FileVersionResponse {
    type Error = ApiProblem;

    fn try_from(version: FileVersion) -> Result<Self, Self::Error> {
        match version {
            FileVersion::Erased(version) => Ok(Self::Erased(ErasedVersionResponse {
                id: None,
                number: version.number,
                tombstone: version.tombstone,
                tombstone_code: version.tombstone_code,
                tombstone_values: version.tombstone_values,
            })),
            FileVersion::Live {
                id,
                number,
                created_at,
                author,
                size,
                hash,
                scanned,
                state,
                restored_from,
                restored_from_version,
            } => Ok(Self::Live {
                id,
                number,
                created_at: api_time(created_at)?,
                size,
                hash,
                scanned,
                state: state.into(),
                restored_from,
                restored_from_version,
                author: Box::new(author.into()),
            }),
        }
    }
}

#[derive(Clone, Debug, Serialize, ToSchema, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct ErasedVersionResponse {
    /// The file ID, set only when the last version is deleted.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schema(nullable = false)]
    #[builder(default = None)]
    pub(super) id: Option<String>,
    number: u64,
    tombstone: String,
    tombstone_code: String,
    tombstone_values: serde_json::Map<String, serde_json::Value>,
}

#[derive(Clone, Debug, Serialize, ToSchema)]
#[serde(untagged)]
pub(crate) enum FileDetailResponse {
    Erased(ErasedVersionResponse),
    Live(Box<LiveFileDetailResponse>),
}

impl TryFrom<AgentFileRead> for FileDetailResponse {
    type Error = ApiProblem;

    fn try_from(read: AgentFileRead) -> Result<Self, Self::Error> {
        match read.detail {
            FileDetailBody::Erased(version) => Ok(Self::Erased(ErasedVersionResponse {
                id: None,
                number: version.number,
                tombstone: version.tombstone,
                tombstone_code: version.tombstone_code,
                tombstone_values: version.tombstone_values,
            })),
            FileDetailBody::Live(detail) => Ok(Self::Live(Box::new(LiveFileDetailResponse {
                file: detail.file.try_into()?,
                space: detail.space.into(),
                task: detail.task.map(Into::into),
                attached_to: detail.attached_to,
                versions: detail
                    .versions
                    .into_iter()
                    .map(TryInto::try_into)
                    .collect::<Result<_, _>>()?,
                hidden_runs: read.hidden_runs,
                text_cut: read.text_cut,
                evidence_for: detail.evidence_for,
            }))),
        }
    }
}

#[derive(Clone, Debug, Serialize, ToSchema, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct FileStorageResponse {
    space_id: String,
    current: u64,
    older: u64,
    evidence: u64,
    total: u64,
    #[serde(skip_serializing_if = "Option::is_none")]
    limits: Option<Vec<LimitResponse>>,
}

impl From<SpaceFileStorage> for FileStorageResponse {
    fn from(storage: SpaceFileStorage) -> Self {
        Self {
            space_id: storage.space_id,
            current: storage.current,
            older: storage.older,
            evidence: storage.evidence,
            total: storage.total,
            limits: storage
                .limits
                .map(|limits| limits.into_iter().map(Into::into).collect()),
        }
    }
}

#[derive(Clone, Debug, Serialize, ToSchema, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
struct LimitResponse {
    kind: String,
    used: u64,
    included: u64,
    stop: u64,
    set_by: String,
    #[schema(required = true)]
    set_by_code: Option<String>,
    set_by_values: serde_json::Map<String, serde_json::Value>,
}

impl From<Limit> for LimitResponse {
    fn from(limit: Limit) -> Self {
        Self {
            kind: limit.kind,
            used: limit.used,
            included: limit.included,
            stop: limit.stop,
            set_by: limit.set_by,
            set_by_code: limit.set_by_code,
            set_by_values: limit.set_by_values,
        }
    }
}

/// Lists a space's files. Without `q`, `group=task` (default) groups files by task and
/// `group=none` returns a ranked flat list (`to_review` first, then reported links, then newest,
/// then stable ID).
/// With `q`, searches readable files and links and returns task-grouped matches.
#[utoipa::path(
    get,
    path = "/v1/namespaces/{namespace}/spaces/{space}/files",
    operation_id = "list_space_files",
    params(
        ("namespace" = String, Path, description = "The namespace's slug or ID"),
        ("space" = String, Path, description = "The space's slug or ID"),
        PageQuery,
        FileFilters,
    ),
    responses(
        (status = 200, body = FileListResponse),
        (status = 400, description = "validation.malformed", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 401, description = "auth.unauthorized; caller.account_deleted; caller.account_stopped; cli_sign_in.ended; session.ended", body = ProblemDocument, content_type = "application/problem+json",
            headers(("WWW-Authenticate" = String, description = "Bearer"))),
        (status = 402, description = "A refusal's own code, for a limit", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 403, description = "caller.person_only for search, or a refusal's own code", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 404, description = "not_found.generic", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 422, description = "validation.failed", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 500, description = "server.internal", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 501, description = "server.feature_unsupported", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 503, description = "server.timeout", body = ProblemDocument, content_type = "application/problem+json"),
    )
)]
pub(crate) async fn list<S: WebApiState>(
    State(state): State<S>,
    NamespaceCaller(caller): NamespaceCaller,
    ApiPath(path): ApiPath<SpacePath>,
    page: PageQuery,
    ApiQuery(filters): ApiQuery<FileFilters>,
) -> Result<Json<FileListResponse>, ApiProblem> {
    if filters.q.is_some() {
        let found = search(
            state.library(),
            &caller,
            &path.space,
            page_options(&page),
            filters,
        )
        .await?;
        return Ok(Json(FileListResponse::Search(found)));
    }
    let space_filters = SpaceFileFilters {
        name: filters.name,
        task: filters.task,
    };
    match filters.group.as_deref() {
        Some("none") => {
            let page = list_space_files_ranked(
                state.library(),
                &caller,
                &path.space,
                page_options(&page),
                space_filters,
            )
            .await?;
            Ok(Json(FileListResponse::Ranked(api_page(page)?)))
        }
        None | Some("task") => {
            let page = list_space_files(
                state.library(),
                &caller,
                &path.space,
                page_options(&page),
                space_filters,
            )
            .await?;
            Ok(Json(FileListResponse::List(api_page(page)?)))
        }
        Some(_) => Err(ApiProblem::invalid(
            "group",
            "invalid",
            message!(messages, "web-api-file-list-group"),
        )),
    }
}

#[utoipa::path(
    get,
    path = "/v1/namespaces/{namespace}/spaces/{space}/files/{file}",
    operation_id = "get_space_file",
    params(
        ("namespace" = String, Path, description = "The namespace's slug or ID"),
        ("space" = String, Path, description = "The space's slug or ID"),
        ("file" = String, Path, description = "The file's key or ID, its task key and name, or its address under a check, entry or proposal, in one encoded segment"),
        ("v" = Option<u64>, Query, description = "The version to read. Defaults to the latest version."),
    ),
    responses(
        (status = 200, body = FileDetailResponse),
        (status = 400, description = "validation.malformed", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 401, description = "auth.unauthorized; caller.account_deleted; caller.account_stopped; cli_sign_in.ended; session.ended", body = ProblemDocument, content_type = "application/problem+json",
            headers(("WWW-Authenticate" = String, description = "Bearer"))),
        (status = 402, description = "A refusal's own code, for a limit", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 403, description = "A refusal's own code, for a rule", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 404, description = "not_found.generic", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 409, description = "file.version_deleted", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 500, description = "server.internal", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 501, description = "server.feature_unsupported", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 503, description = "server.timeout; storage.keys_unavailable", body = ProblemDocument, content_type = "application/problem+json"),
    )
)]
pub(crate) async fn read<S: WebApiState>(
    State(state): State<S>,
    NamespaceCaller(caller): NamespaceCaller,
    ApiPath(path): ApiPath<FilePath>,
    ApiQuery(query): ApiQuery<FileReadQuery>,
) -> Result<Json<FileDetailResponse>, ApiProblem> {
    Ok(Json(
        read_space_file(
            state.library(),
            state.file_streams(),
            &caller,
            FileAt {
                space: &path.space,
                file: &path.file,
            },
            query.version(),
        )
        .await?
        .try_into()?,
    ))
}

#[derive(Clone, Debug, Deserialize, IntoParams, TypedBuilder)]
#[into_params(parameter_in = Query)]
#[serde(deny_unknown_fields)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct FileTasksQuery {
    /// Optional chosen task key or random ID to resolve even when outside the newest page.
    pub(super) task: Option<String>,
    /// Maximum number of readable tasks to return (defaults to the server's list page size).
    #[param(minimum = 1, maximum = 100)]
    pub(super) limit: Option<u16>,
}

#[derive(Clone, Debug, Serialize, ToSchema)]
pub(crate) struct FileTasksResponse {
    items: Vec<FileTaskResponse>,
    #[serde(skip_serializing_if = "Option::is_none")]
    selected: Option<FileTaskResponse>,
}

impl From<SpaceFileTasks> for FileTasksResponse {
    fn from(tasks: SpaceFileTasks) -> Self {
        Self {
            items: tasks.items.into_iter().map(Into::into).collect(),
            selected: tasks.selected.map(Into::into),
        }
    }
}

#[utoipa::path(
    get,
    path = "/v1/namespaces/{namespace}/spaces/{space}/files/tasks",
    operation_id = "list_space_file_tasks",
    params(
        ("namespace" = String, Path, description = "The namespace's slug or ID"),
        ("space" = String, Path, description = "The space's slug or ID"),
        FileTasksQuery,
    ),
    responses(
        (status = 200, body = FileTasksResponse),
        (status = 400, description = "validation.malformed", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 401, description = "auth.unauthorized; caller.account_deleted; caller.account_stopped; cli_sign_in.ended; session.ended", body = ProblemDocument, content_type = "application/problem+json",
            headers(("WWW-Authenticate" = String, description = "Bearer"))),
        (status = 402, description = "A refusal's own code, for a limit", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 403, description = "A refusal's own code", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 404, description = "not_found.generic", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 422, description = "validation.failed", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 500, description = "server.internal", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 501, description = "server.feature_unsupported", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 503, description = "server.timeout", body = ProblemDocument, content_type = "application/problem+json"),
    )
)]
pub(crate) async fn tasks<S: WebApiState>(
    State(state): State<S>,
    NamespaceCaller(caller): NamespaceCaller,
    ApiPath(path): ApiPath<SpacePath>,
    ApiQuery(query): ApiQuery<FileTasksQuery>,
) -> Result<Json<FileTasksResponse>, ApiProblem> {
    let pages = state.library().settings().core.pages;
    let limit = u64::from(query.limit.unwrap_or(pages.list));
    let options = PageOptions::builder().page_size(limit).cursor(None).build();
    let found = list_space_file_tasks(
        state.library(),
        &caller,
        &path.space,
        options,
        query.task.as_deref(),
    )
    .await?;
    Ok(Json(found.into()))
}

#[utoipa::path(
    get,
    path = "/v1/namespaces/{namespace}/spaces/{space}/files/storage",
    operation_id = "get_file_storage",
    params(
        ("namespace" = String, Path, description = "The namespace's slug or ID"),
        ("space" = String, Path, description = "The space's slug or ID"),
    ),
    responses(
        (status = 200, body = FileStorageResponse),
        (status = 401, description = "auth.unauthorized; caller.account_deleted; caller.account_stopped; cli_sign_in.ended; session.ended", body = ProblemDocument, content_type = "application/problem+json",
            headers(("WWW-Authenticate" = String, description = "Bearer"))),
        (status = 402, description = "A refusal's own code, for a limit", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 403, description = "access.role_not_allowed; caller.person_only; a refusal's own code, for a rule", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 404, description = "not_found.generic", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 500, description = "server.internal", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 501, description = "server.feature_unsupported", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 503, description = "server.timeout", body = ProblemDocument, content_type = "application/problem+json"),
    )
)]
pub(crate) async fn storage<S: WebApiState>(
    State(state): State<S>,
    NamespaceCaller(caller): NamespaceCaller,
    ApiPath(path): ApiPath<SpacePath>,
) -> Result<Json<FileStorageResponse>, ApiProblem> {
    let storage = get_file_storage(state.library(), &caller, &path.space).await?;
    Ok(Json(storage.into()))
}
