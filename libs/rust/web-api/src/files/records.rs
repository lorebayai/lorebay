use axum::{Json, extract::State};
use lorebay_core::{
    AgentFileDetail, FileDetailBody, FileTaskIdentity, SpaceFileFilters, SpaceFileSummary,
    TaskFileGroup, list_space_files, read_space_file,
};
use lorebay_http::{ApiTime, Page, PageQuery};
use lorebay_problem::ProblemDocument;
use serde::{Deserialize, Serialize};
use typed_builder::TypedBuilder;
use utoipa::{IntoParams, ToSchema};

use super::link::LinkRecordResponse;
use super::upload::FilePath;
use crate::WebApiState;
use crate::extract::{ApiPath, ApiQuery, NamespaceCaller};
use crate::pagination::{api_page, page_options};
use crate::problems::ApiProblem;
use crate::spaces::SpacePath;
use crate::tasks::{ApiAgentFileRole, ApiFileVersionState, TaskSpaceResponse};
use crate::times::api_time;

#[derive(Clone, Debug, Deserialize, IntoParams, TypedBuilder)]
#[into_params(parameter_in = Query)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct FileFilters {
    name: Option<String>,
    task: Option<String>,
}

#[derive(Clone, Debug, Serialize, ToSchema, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct FileTaskResponse {
    task_id: String,
    key: String,
    title: String,
}

impl From<FileTaskIdentity> for FileTaskResponse {
    fn from(task: FileTaskIdentity) -> Self {
        Self {
            task_id: task.task_id,
            key: task.key,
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
    name: String,
    title: String,
    kind: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    version: Option<u64>,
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
    agent_id: String,
    agent_name: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    size: Option<i64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    scanned: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    link: Option<LinkRecordResponse>,
    created_at: ApiTime,
    completed_at: ApiTime,
}

impl TryFrom<SpaceFileSummary> for SpaceFileResponse {
    type Error = ApiProblem;
    fn try_from(file: SpaceFileSummary) -> Result<Self, Self::Error> {
        Ok(Self {
            space: file.space.map(Into::into),
            id: file.file.id,
            key: file.file.key,
            name: file.name,
            title: file.title,
            kind: file.kind,
            version: file.file.version,
            hash: file.file.hash,
            state: file.file.state.map(Into::into),
            summary: file.file.summary,
            role: file.file.role.map(Into::into),
            text: file.file.text,
            agent_id: file.file.agent_id,
            agent_name: file.file.agent_name,
            size: file.file.size,
            scanned: file.file.scanned,
            link: file.file.link.map(TryInto::try_into).transpose()?,
            created_at: api_time(file.file.created_at)?,
            completed_at: api_time(file.file.completed_at)?,
        })
    }
}

#[derive(Clone, Debug, Serialize, ToSchema, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct FileGroupResponse {
    task: FileTaskResponse,
    files: Vec<SpaceFileResponse>,
}

impl TryFrom<TaskFileGroup> for FileGroupResponse {
    type Error = ApiProblem;
    fn try_from(group: TaskFileGroup) -> Result<Self, Self::Error> {
        Ok(Self {
            task: group.task.into(),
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
    attached_to: Option<serde_json::Value>,
}

impl TryFrom<AgentFileDetail> for LiveFileDetailResponse {
    type Error = ApiProblem;
    fn try_from(file: AgentFileDetail) -> Result<Self, Self::Error> {
        Ok(Self {
            file: file.file.try_into()?,
            space: file.space.into(),
            task: file.task.map(Into::into),
            attached_to: file.attached_to,
        })
    }
}

#[derive(Clone, Debug, Serialize, ToSchema, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct ErasedVersionResponse {
    number: u64,
    tombstone: String,
}

#[derive(Clone, Debug, Serialize, ToSchema)]
#[serde(untagged)]
pub(crate) enum FileDetailResponse {
    Erased(ErasedVersionResponse),
    Live(Box<LiveFileDetailResponse>),
}

impl TryFrom<FileDetailBody> for FileDetailResponse {
    type Error = ApiProblem;

    fn try_from(body: FileDetailBody) -> Result<Self, Self::Error> {
        match body {
            FileDetailBody::Erased(version) => Ok(Self::Erased(ErasedVersionResponse {
                number: version.number,
                tombstone: version.tombstone,
            })),
            FileDetailBody::Live(detail) => Ok(Self::Live(Box::new((*detail).try_into()?))),
        }
    }
}

#[utoipa::path(
    get,
    path = "/v1/namespaces/{namespace}/spaces/{space}/files",
    operation_id = "list_space_files",
    params(
        ("namespace" = String, Path, description = "The namespace's slug"),
        ("space" = String, Path, description = "The space's slug or ID"),
        PageQuery,
        FileFilters,
    ),
    responses(
        (status = 200, body = Page<FileGroupResponse>),
        (status = 400, description = "validation.malformed", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 401, description = "auth.unauthorized; caller.account_deleted; cli_sign_in.ended; session.ended", body = ProblemDocument, content_type = "application/problem+json",
            headers(("WWW-Authenticate" = String, description = "Bearer"))),
        (status = 402, description = "A refusal's own code, for a limit", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 403, description = "A refusal's own code, for a rule", body = ProblemDocument, content_type = "application/problem+json"),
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
) -> Result<Json<Page<FileGroupResponse>>, ApiProblem> {
    let page = list_space_files(
        state.library(),
        &caller,
        &path.space,
        page_options(&page),
        SpaceFileFilters {
            name: filters.name,
            task: filters.task,
        },
    )
    .await?;
    Ok(Json(api_page(page)?))
}

#[utoipa::path(
    get,
    path = "/v1/namespaces/{namespace}/spaces/{space}/files/{file}",
    operation_id = "get_space_file",
    params(
        ("namespace" = String, Path, description = "The namespace's slug"),
        ("space" = String, Path, description = "The space's slug or ID"),
        ("file" = String, Path, description = "The file's key or ID"),
    ),
    responses(
        (status = 200, body = FileDetailResponse),
        (status = 400, description = "validation.malformed", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 401, description = "auth.unauthorized; caller.account_deleted; cli_sign_in.ended; session.ended", body = ProblemDocument, content_type = "application/problem+json",
            headers(("WWW-Authenticate" = String, description = "Bearer"))),
        (status = 402, description = "A refusal's own code, for a limit", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 403, description = "A refusal's own code, for a rule", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 404, description = "not_found.generic", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 409, description = "file.version_deleted", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 500, description = "server.internal", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 501, description = "server.feature_unsupported", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 503, description = "server.timeout", body = ProblemDocument, content_type = "application/problem+json"),
    )
)]
pub(crate) async fn read<S: WebApiState>(
    State(state): State<S>,
    NamespaceCaller(caller): NamespaceCaller,
    ApiPath(path): ApiPath<FilePath>,
) -> Result<Json<FileDetailResponse>, ApiProblem> {
    Ok(Json(
        read_space_file(state.library(), &caller, &path.space, &path.file)
            .await?
            .try_into()?,
    ))
}
