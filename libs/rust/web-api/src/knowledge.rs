use axum::extract::{FromRequest, FromRequestParts, Request, State};
use axum::http::{HeaderValue, Method, StatusCode, header};
use axum::response::{IntoResponse, Response};
use axum::routing::{any, get};
use axum::{Json, Router};
use lorebay_core::{
    CallOperation, CallerError, KNOWLEDGE_FIELDS_MAX_JSON_BYTES, KNOWLEDGE_NAME_MAX_CHARACTERS,
    KnowledgeChanges, KnowledgeEntry, KnowledgeError, KnowledgeFilters, KnowledgeListItem,
    KnowledgeTarget, KnowledgeVersion, KnowledgeVersionKind, NewKnowledgeEntry,
    VersionedKnowledgeTarget, WriteOperation, change_knowledge_entry, create_knowledge_entry,
    delete_knowledge_entry, list_knowledge, list_knowledge_versions, move_knowledge_entry,
    read_knowledge_entry, read_knowledge_version, resolve_knowledge_target,
    roll_back_knowledge_entry,
};
use lorebay_http::{ApiTime, Page, PageQuery};
use lorebay_problem::ProblemDocument;
use serde::{Deserialize, Deserializer, Serialize};
use typed_builder::TypedBuilder;
use utoipa::{IntoParams, ToSchema};

use crate::WebApiState;
use crate::extract::{ApiJson, ApiPath, ApiQuery, NamespaceCaller};
use crate::pagination::{api_page, page_options};
use crate::problems::ApiProblem;
use crate::spaces::SpacePath;
use crate::times::{api_time, optional_time};

// Requests also name a target entry; the envelope allowance covers field names and metadata.
pub(crate) const KNOWLEDGE_BODY_MAX_BYTES: usize =
    KNOWLEDGE_FIELDS_MAX_JSON_BYTES + KNOWLEDGE_NAME_MAX_CHARACTERS * 12 + 1024;

#[derive(Clone, Debug, Deserialize, ToSchema, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
#[serde(deny_unknown_fields)]
pub(crate) struct CreateRequest {
    path: String,
    name: Option<String>,
    summary: String,
    content: String,
}

#[derive(Clone, Debug, Deserialize, ToSchema, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
#[serde(deny_unknown_fields)]
pub(crate) struct ChangeRequest {
    version: i64,
    #[serde(default, deserialize_with = "present_nullable_string")]
    name: Option<Option<String>>,
    #[serde(default, deserialize_with = "present_string")]
    #[schema(nullable = false)]
    summary: Option<String>,
    #[serde(default, deserialize_with = "present_string")]
    #[schema(nullable = false)]
    content: Option<String>,
}

#[derive(Clone, Debug, Deserialize, ToSchema, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
#[serde(deny_unknown_fields)]
pub(crate) struct RestoreRequest {
    from: i64,
    version: i64,
}

#[derive(Clone, Debug, Deserialize, ToSchema, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
#[serde(deny_unknown_fields)]
pub(crate) struct MoveRequest {
    version: i64,
    to: String,
}

#[derive(Clone, Debug, Deserialize, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct EntryPath {
    space: String,
    entry: String,
}

#[derive(Clone, Debug, Deserialize, IntoParams, TypedBuilder)]
#[into_params(parameter_in = Query)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct KnowledgeListQuery {
    prefix: Option<String>,
    keyword: Option<String>,
}

#[derive(Clone, Debug, Deserialize, IntoParams, TypedBuilder)]
#[into_params(parameter_in = Query)]
#[builder(field_defaults(setter(into)))]
#[serde(deny_unknown_fields)]
pub(crate) struct ReadQuery {
    r: Option<i64>,
}

#[derive(Clone, Debug, Deserialize, IntoParams, TypedBuilder)]
#[into_params(parameter_in = Query)]
#[builder(field_defaults(setter(into)))]
#[serde(deny_unknown_fields)]
pub(crate) struct RemoveQuery {
    version: i64,
}

#[derive(Clone, Copy, Debug, Serialize, ToSchema)]
#[serde(rename_all = "lowercase")]
pub(crate) enum ApiKnowledgeVersionKind {
    Content,
    Deletion,
}

#[derive(Clone, Debug, Serialize, ToSchema, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct KnowledgeListItemResponse {
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schema(nullable = false)]
    id: Option<String>,
    path: String,
    name: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schema(nullable = false)]
    key: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schema(nullable = false)]
    summary: Option<String>,
}

#[derive(Clone, Debug, Serialize, ToSchema, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct KnowledgeEntryResponse {
    id: String,
    key: String,
    path: String,
    name: String,
    #[schema(required = true)]
    version: Option<i64>,
    #[schema(required = true)]
    kind: Option<ApiKnowledgeVersionKind>,
    state: String,
    #[schema(required = true)]
    summary: Option<String>,
    #[schema(required = true)]
    content: Option<String>,
    #[schema(required = true)]
    applied_by: Option<String>,
    #[schema(required = true)]
    applied_at: Option<ApiTime>,
}

#[derive(Clone, Debug, Serialize, ToSchema, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct KnowledgeVersionResponse {
    version: i64,
    kind: ApiKnowledgeVersionKind,
    applied_by: String,
    applied_at: ApiTime,
    #[schema(required = true)]
    request_key: Option<String>,
}

impl From<KnowledgeVersionKind> for ApiKnowledgeVersionKind {
    fn from(kind: KnowledgeVersionKind) -> Self {
        match kind {
            KnowledgeVersionKind::Content => Self::Content,
            KnowledgeVersionKind::Deletion => Self::Deletion,
        }
    }
}

impl From<KnowledgeListItem> for KnowledgeListItemResponse {
    fn from(item: KnowledgeListItem) -> Self {
        Self::builder()
            .id(item.id)
            .path(item.path)
            .name(item.name)
            .key(item.key)
            .summary(item.summary)
            .build()
    }
}

impl EntryPath {
    fn target(&self) -> Result<KnowledgeTarget, ApiProblem> {
        KnowledgeTarget::from_reference(self.entry.clone()).map_err(Into::into)
    }
}

impl TryFrom<CreateRequest> for NewKnowledgeEntry {
    type Error = ApiProblem;

    fn try_from(request: CreateRequest) -> Result<Self, Self::Error> {
        Self::new(request.path, request.name, request.summary, request.content).map_err(Into::into)
    }
}

impl TryFrom<ChangeRequest> for KnowledgeChanges {
    type Error = ApiProblem;

    fn try_from(request: ChangeRequest) -> Result<Self, Self::Error> {
        Self::new(None, request.name.into(), request.summary, request.content).map_err(Into::into)
    }
}

impl TryFrom<KnowledgeEntry> for KnowledgeEntryResponse {
    type Error = ApiProblem;

    fn try_from(entry: KnowledgeEntry) -> Result<Self, Self::Error> {
        Ok(Self::builder()
            .id(entry.id)
            .key(entry.key)
            .path(entry.path)
            .name(entry.name)
            .version(entry.version)
            .kind(entry.kind.map(Into::into))
            .state(match entry.state {
                lorebay_core::KnowledgeEntryState::Proposed => "proposed",
                lorebay_core::KnowledgeEntryState::InForce => "in_force",
            })
            .summary(entry.summary)
            .content(entry.content)
            .applied_by(entry.applied_by)
            .applied_at(optional_time(entry.applied_at)?)
            .build())
    }
}

impl TryFrom<KnowledgeVersion> for KnowledgeVersionResponse {
    type Error = ApiProblem;

    fn try_from(version: KnowledgeVersion) -> Result<Self, Self::Error> {
        Ok(Self::builder()
            .version(version.version)
            .kind(version.kind)
            .applied_by(version.applied_by)
            .applied_at(api_time(version.applied_at)?)
            .request_key(version.request_key)
            .build())
    }
}

#[utoipa::path(
    get,
    path = "/v1/namespaces/{namespace}/spaces/{space}/knowledge",
    operation_id = "list_knowledge",
    params(
        ("namespace" = String, Path, description = "The namespace's slug"),
        ("space" = String, Path, description = "The space's slug or ID"),
        PageQuery,
        KnowledgeListQuery,
    ),
    responses(
        (status = 200, body = Page<KnowledgeListItemResponse>),
        (status = 400, description = "validation.malformed", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 401, description = "auth.unauthorized; caller.account_deleted; cli_sign_in.ended; session.ended. Caller verification returns type, title, status, code, and errors.", body = Object, content_type = "application/problem+json"),
        (status = 402, description = "A refusal's own code, for a limit", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 403, description = "A refusal's own code, for a rule", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 404, description = "not_found.generic. Caller verification returns type, title, status, code, and errors. Typed problems from this server return type, title, status, code, detail, and exit_code. They include errors when there are field errors.", body = Object, content_type = "application/problem+json"),
        (status = 422, description = "validation.failed", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 500, description = "server.internal. Caller verification returns type, title, status, code, and errors. Typed problems from this server return type, title, status, code, detail, and exit_code. They include errors when there are field errors.", body = Object, content_type = "application/problem+json"),
        (status = 501, description = "server.feature_unsupported", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 503, description = "server.timeout. Caller verification returns type, title, status, code, and errors. Typed problems from this server return type, title, status, code, detail, and exit_code. They include errors when there are field errors.", body = Object, content_type = "application/problem+json"),
    )
)]
pub(crate) async fn list<S: WebApiState>(
    State(state): State<S>,
    NamespaceCaller(caller): NamespaceCaller,
    ApiPath(path): ApiPath<SpacePath>,
    page: PageQuery,
    ApiQuery(query): ApiQuery<KnowledgeListQuery>,
) -> Result<Json<Page<KnowledgeListItemResponse>>, ApiProblem> {
    let filters = KnowledgeFilters::new(query.prefix, query.keyword)?;
    let page = list_knowledge(
        state.library(),
        &caller,
        &path.space,
        page_options(&page),
        filters,
    )
    .await?;
    Ok(Json(
        Page::builder()
            .items(
                page.items
                    .into_iter()
                    .map(KnowledgeListItemResponse::from)
                    .collect::<Vec<_>>(),
            )
            .next_cursor(page.next_cursor)
            .build(),
    ))
}

#[utoipa::path(
    post,
    path = "/v1/namespaces/{namespace}/spaces/{space}/knowledge",
    operation_id = "write_knowledge",
    params(
        ("namespace" = String, Path, description = "The namespace's slug"),
        ("space" = String, Path, description = "The space's slug or ID"),
    ),
    request_body = CreateRequest,
    responses(
        (status = 201, body = KnowledgeEntryResponse),
        (status = 400, description = "validation.malformed", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 401, description = "auth.unauthorized; caller.account_deleted; cli_sign_in.ended; session.ended. Caller verification returns type, title, status, code, and errors.", body = Object, content_type = "application/problem+json"),
        (status = 402, description = "A refusal's own code, for a limit", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 403, description = "access.role_not_allowed; caller.person_only; a refusal's own code, for a rule", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 404, description = "not_found.generic. Caller verification returns type, title, status, code, and errors. Typed problems from this server return type, title, status, code, detail, and exit_code. They include errors when there are field errors.", body = Object, content_type = "application/problem+json"),
        (status = 409, description = "knowledge.path_taken", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 413, description = "validation.payload_too_large", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 415, description = "validation.unsupported_media_type", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 422, description = "validation.failed", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 500, description = "server.internal. Caller verification returns type, title, status, code, and errors. Typed problems from this server return type, title, status, code, detail, and exit_code. They include errors when there are field errors.", body = Object, content_type = "application/problem+json"),
        (status = 501, description = "server.feature_unsupported", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 503, description = "server.timeout. Caller verification returns type, title, status, code, and errors. Typed problems from this server return type, title, status, code, detail, and exit_code. They include errors when there are field errors.", body = Object, content_type = "application/problem+json"),
    )
)]
pub(crate) async fn create<S: WebApiState>(
    State(state): State<S>,
    NamespaceCaller(caller): NamespaceCaller,
    ApiPath(path): ApiPath<SpacePath>,
    ApiJson(request): ApiJson<CreateRequest, KNOWLEDGE_BODY_MAX_BYTES>,
) -> Result<(StatusCode, Json<KnowledgeEntryResponse>), ApiProblem> {
    let input = NewKnowledgeEntry::try_from(request)?;
    let entry = state
        .library()
        .run_write(async |write| create_knowledge_entry(write, &caller, &path.space, input).await)
        .await?;
    Ok((StatusCode::CREATED, Json(entry.try_into()?)))
}

#[utoipa::path(
    get,
    path = "/v1/namespaces/{namespace}/spaces/{space}/knowledge/{entry}",
    operation_id = "get_knowledge",
    params(
        ("namespace" = String, Path, description = "The namespace's slug"),
        ("space" = String, Path, description = "The space's slug or ID"),
        ("entry" = String, Path, description = "The entry's path, key, or ID"),
        ReadQuery,
    ),
    responses(
        (status = 200, body = KnowledgeEntryResponse),
        (status = 400, description = "validation.malformed", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 401, description = "auth.unauthorized; caller.account_deleted; cli_sign_in.ended; session.ended. Caller verification returns type, title, status, code, and errors.", body = Object, content_type = "application/problem+json"),
        (status = 402, description = "A refusal's own code, for a limit", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 403, description = "caller.person_only (reading a past version with r requires a person); a refusal's own code, for a rule", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 404, description = "not_found.generic. Caller verification returns type, title, status, code, and errors. Typed problems from this server return type, title, status, code, detail, and exit_code. They include errors when there are field errors.", body = Object, content_type = "application/problem+json"),
        (status = 500, description = "server.internal. Caller verification returns type, title, status, code, and errors. Typed problems from this server return type, title, status, code, detail, and exit_code. They include errors when there are field errors.", body = Object, content_type = "application/problem+json"),
        (status = 501, description = "server.feature_unsupported", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 503, description = "server.timeout. Caller verification returns type, title, status, code, and errors. Typed problems from this server return type, title, status, code, detail, and exit_code. They include errors when there are field errors.", body = Object, content_type = "application/problem+json"),
    )
)]
pub(crate) async fn read<S: WebApiState>(
    State(state): State<S>,
    NamespaceCaller(caller): NamespaceCaller,
    ApiPath(path): ApiPath<EntryPath>,
    ApiQuery(query): ApiQuery<ReadQuery>,
) -> Result<Json<KnowledgeEntryResponse>, ApiProblem> {
    let target = path.target()?;
    let entry = match query.r {
        Some(version) => {
            read_knowledge_version(state.library(), &caller, &path.space, target, version).await?
        }
        None => read_knowledge_entry(state.library(), &caller, &path.space, target).await?,
    };
    Ok(Json(entry.try_into()?))
}

#[utoipa::path(
    patch,
    path = "/v1/namespaces/{namespace}/spaces/{space}/knowledge/{entry}",
    operation_id = "edit_knowledge",
    params(
        ("namespace" = String, Path, description = "The namespace's slug"),
        ("space" = String, Path, description = "The space's slug or ID"),
        ("entry" = String, Path, description = "The entry's path, key, or ID"),
    ),
    request_body = ChangeRequest,
    responses(
        (status = 200, body = KnowledgeEntryResponse),
        (status = 400, description = "validation.malformed", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 401, description = "auth.unauthorized; caller.account_deleted; cli_sign_in.ended; session.ended. Caller verification returns type, title, status, code, and errors.", body = Object, content_type = "application/problem+json"),
        (status = 402, description = "A refusal's own code, for a limit", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 403, description = "access.role_not_allowed; caller.person_only; a refusal's own code, for a rule", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 404, description = "not_found.generic. Caller verification returns type, title, status, code, and errors. Typed problems from this server return type, title, status, code, detail, and exit_code. They include errors when there are field errors.", body = Object, content_type = "application/problem+json"),
        (status = 409, description = "knowledge.version_changed", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 413, description = "validation.payload_too_large", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 415, description = "validation.unsupported_media_type", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 422, description = "validation.failed", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 500, description = "server.internal. Caller verification returns type, title, status, code, and errors. Typed problems from this server return type, title, status, code, detail, and exit_code. They include errors when there are field errors.", body = Object, content_type = "application/problem+json"),
        (status = 501, description = "server.feature_unsupported", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 503, description = "server.timeout. Caller verification returns type, title, status, code, and errors. Typed problems from this server return type, title, status, code, detail, and exit_code. They include errors when there are field errors.", body = Object, content_type = "application/problem+json"),
    )
)]
pub(crate) async fn change<S: WebApiState>(
    State(state): State<S>,
    NamespaceCaller(caller): NamespaceCaller,
    ApiPath(path): ApiPath<EntryPath>,
    ApiJson(request): ApiJson<ChangeRequest, KNOWLEDGE_BODY_MAX_BYTES>,
) -> Result<Json<KnowledgeEntryResponse>, ApiProblem> {
    let target = VersionedKnowledgeTarget::new(path.target()?, request.version)?;
    let changes = KnowledgeChanges::try_from(request)?;
    let entry = state
        .library()
        .run_write(async |write| {
            change_knowledge_entry(write, &caller, &path.space, target, changes).await
        })
        .await?;
    Ok(Json(entry.try_into()?))
}

#[utoipa::path(
    delete,
    path = "/v1/namespaces/{namespace}/spaces/{space}/knowledge/{entry}",
    operation_id = "remove_knowledge",
    params(
        ("namespace" = String, Path, description = "The namespace's slug"),
        ("space" = String, Path, description = "The space's slug or ID"),
        ("entry" = String, Path, description = "The entry's path, key, or ID"),
        RemoveQuery,
    ),
    responses(
        (status = 200, description = "Removal version", body = KnowledgeEntryResponse),
        (status = 400, description = "validation.malformed", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 401, description = "auth.unauthorized; caller.account_deleted; cli_sign_in.ended; session.ended. Caller verification returns type, title, status, code, and errors.", body = Object, content_type = "application/problem+json"),
        (status = 402, description = "A refusal's own code, for a limit", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 403, description = "access.role_not_allowed; caller.person_only; a refusal's own code, for a rule", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 404, description = "not_found.generic. Caller verification returns type, title, status, code, and errors. Typed problems from this server return type, title, status, code, detail, and exit_code. They include errors when there are field errors.", body = Object, content_type = "application/problem+json"),
        (status = 409, description = "knowledge.version_changed", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 422, description = "validation.failed", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 500, description = "server.internal. Caller verification returns type, title, status, code, and errors. Typed problems from this server return type, title, status, code, detail, and exit_code. They include errors when there are field errors.", body = Object, content_type = "application/problem+json"),
        (status = 501, description = "server.feature_unsupported", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 503, description = "server.timeout. Caller verification returns type, title, status, code, and errors. Typed problems from this server return type, title, status, code, detail, and exit_code. They include errors when there are field errors.", body = Object, content_type = "application/problem+json"),
    )
)]
pub(crate) async fn remove<S: WebApiState>(
    State(state): State<S>,
    NamespaceCaller(caller): NamespaceCaller,
    ApiPath(path): ApiPath<EntryPath>,
    ApiQuery(query): ApiQuery<RemoveQuery>,
) -> Result<Json<KnowledgeEntryResponse>, ApiProblem> {
    let target = VersionedKnowledgeTarget::new(path.target()?, query.version)?;
    let entry = state
        .library()
        .run_write(async |write| delete_knowledge_entry(write, &caller, &path.space, target).await)
        .await?;
    Ok(Json(entry.try_into()?))
}

#[utoipa::path(
    get,
    path = "/v1/namespaces/{namespace}/spaces/{space}/knowledge/{entry}/history",
    operation_id = "get_knowledge_history",
    params(
        ("namespace" = String, Path, description = "The namespace's slug"),
        ("space" = String, Path, description = "The space's slug or ID"),
        ("entry" = String, Path, description = "The entry's path, key, or ID"),
        PageQuery,
    ),
    responses(
        (status = 200, body = Page<KnowledgeVersionResponse>),
        (status = 400, description = "validation.malformed", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 401, description = "auth.unauthorized; caller.account_deleted; cli_sign_in.ended; session.ended. Caller verification returns type, title, status, code, and errors.", body = Object, content_type = "application/problem+json"),
        (status = 402, description = "A refusal's own code, for a limit", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 403, description = "caller.person_only; a refusal's own code, for a rule", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 404, description = "not_found.generic. Caller verification returns type, title, status, code, and errors. Typed problems from this server return type, title, status, code, detail, and exit_code. They include errors when there are field errors.", body = Object, content_type = "application/problem+json"),
        (status = 422, description = "validation.failed", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 500, description = "server.internal. Caller verification returns type, title, status, code, and errors. Typed problems from this server return type, title, status, code, detail, and exit_code. They include errors when there are field errors.", body = Object, content_type = "application/problem+json"),
        (status = 501, description = "server.feature_unsupported", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 503, description = "server.timeout. Caller verification returns type, title, status, code, and errors. Typed problems from this server return type, title, status, code, detail, and exit_code. They include errors when there are field errors.", body = Object, content_type = "application/problem+json"),
    )
)]
pub(crate) async fn history<S: WebApiState>(
    State(state): State<S>,
    NamespaceCaller(caller): NamespaceCaller,
    ApiPath(path): ApiPath<EntryPath>,
    page: PageQuery,
) -> Result<Json<Page<KnowledgeVersionResponse>>, ApiProblem> {
    let page = list_knowledge_versions(
        state.library(),
        &caller,
        &path.space,
        path.target()?,
        page_options(&page),
    )
    .await?;
    Ok(Json(api_page(page)?))
}

#[utoipa::path(
    post,
    path = "/v1/namespaces/{namespace}/spaces/{space}/knowledge/{entry}/restore",
    operation_id = "restore_knowledge",
    params(
        ("namespace" = String, Path, description = "The namespace's slug"),
        ("space" = String, Path, description = "The space's slug or ID"),
        ("entry" = String, Path, description = "The entry's path, key, or ID"),
    ),
    request_body = RestoreRequest,
    responses(
        (status = 200, body = KnowledgeEntryResponse),
        (status = 400, description = "validation.malformed", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 401, description = "auth.unauthorized; caller.account_deleted; cli_sign_in.ended; session.ended. Caller verification returns type, title, status, code, and errors.", body = Object, content_type = "application/problem+json"),
        (status = 402, description = "A refusal's own code, for a limit", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 403, description = "access.role_not_allowed; caller.person_only; a refusal's own code, for a rule", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 404, description = "not_found.generic. Caller verification returns type, title, status, code, and errors. Typed problems from this server return type, title, status, code, detail, and exit_code. They include errors when there are field errors.", body = Object, content_type = "application/problem+json"),
        (status = 409, description = "knowledge.version_changed", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 413, description = "validation.payload_too_large", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 415, description = "validation.unsupported_media_type", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 422, description = "validation.failed", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 500, description = "server.internal. Caller verification returns type, title, status, code, and errors. Typed problems from this server return type, title, status, code, detail, and exit_code. They include errors when there are field errors.", body = Object, content_type = "application/problem+json"),
        (status = 501, description = "server.feature_unsupported", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 503, description = "server.timeout. Caller verification returns type, title, status, code, and errors. Typed problems from this server return type, title, status, code, detail, and exit_code. They include errors when there are field errors.", body = Object, content_type = "application/problem+json"),
    )
)]
pub(crate) async fn restore<S: WebApiState>(
    State(state): State<S>,
    NamespaceCaller(caller): NamespaceCaller,
    ApiPath(path): ApiPath<EntryPath>,
    ApiJson(request): ApiJson<RestoreRequest>,
) -> Result<Json<KnowledgeEntryResponse>, ApiProblem> {
    let target = VersionedKnowledgeTarget::new(path.target()?, request.version)?;
    let entry = state
        .library()
        .run_write(async |write| {
            roll_back_knowledge_entry(write, &caller, &path.space, target, request.from).await
        })
        .await?;
    Ok(Json(entry.try_into()?))
}

#[utoipa::path(
    post,
    path = "/v1/namespaces/{namespace}/spaces/{space}/knowledge/{entry}/move",
    operation_id = "move_knowledge",
    params(
        ("namespace" = String, Path, description = "The namespace's slug"),
        ("space" = String, Path, description = "The space's slug or ID"),
        ("entry" = String, Path, description = "The entry's path, key, or ID"),
    ),
    request_body = MoveRequest,
    responses(
        (status = 200, body = KnowledgeEntryResponse),
        (status = 400, description = "validation.malformed", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 401, description = "auth.unauthorized; caller.account_deleted; cli_sign_in.ended; session.ended. Caller verification returns type, title, status, code, and errors.", body = Object, content_type = "application/problem+json"),
        (status = 402, description = "A refusal's own code, for a limit", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 403, description = "access.role_not_allowed; caller.person_only; a refusal's own code, for a rule", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 404, description = "not_found.generic. Caller verification returns type, title, status, code, and errors. Typed problems from this server return type, title, status, code, detail, and exit_code. They include errors when there are field errors.", body = Object, content_type = "application/problem+json"),
        (status = 409, description = "knowledge.path_taken; knowledge.version_changed", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 413, description = "validation.payload_too_large", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 415, description = "validation.unsupported_media_type", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 422, description = "validation.failed", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 500, description = "server.internal. Caller verification returns type, title, status, code, and errors. Typed problems from this server return type, title, status, code, detail, and exit_code. They include errors when there are field errors.", body = Object, content_type = "application/problem+json"),
        (status = 501, description = "server.feature_unsupported", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 503, description = "server.timeout. Caller verification returns type, title, status, code, and errors. Typed problems from this server return type, title, status, code, detail, and exit_code. They include errors when there are field errors.", body = Object, content_type = "application/problem+json"),
    )
)]
pub(crate) async fn move_entry<S: WebApiState>(
    State(state): State<S>,
    NamespaceCaller(caller): NamespaceCaller,
    ApiPath(path): ApiPath<EntryPath>,
    ApiJson(request): ApiJson<MoveRequest>,
) -> Result<Json<KnowledgeEntryResponse>, ApiProblem> {
    let target = VersionedKnowledgeTarget::new(path.target()?, request.version)?;
    let entry = state
        .library()
        .run_write(async |write| {
            move_knowledge_entry(write, &caller, &path.space, target, request.to).await
        })
        .await?;
    Ok(Json(entry.try_into()?))
}

pub(crate) fn routes<S: WebApiState>() -> Router<S> {
    Router::new()
        .route(
            "/namespaces/{namespace}/spaces/{space}/knowledge",
            get(list::<S>).post(create::<S>),
        )
        .route(
            "/namespaces/{namespace}/spaces/{space}/knowledge/{*rest}",
            any(dispatch::<S>),
        )
}

pub(super) fn method_refusal(path: &str, method: &Method, allow: &'static str) -> Response {
    let mut response =
        lorebay_http::ProblemResponse::from(lorebay_http::method_not_allowed(path, method))
            .into_response();
    response
        .headers_mut()
        .insert(header::ALLOW, HeaderValue::from_static(allow));
    response
}

pub(super) fn present_string<'de, D: Deserializer<'de>>(
    deserializer: D,
) -> Result<Option<String>, D::Error> {
    String::deserialize(deserializer).map(Some)
}

pub(super) fn present_nullable_string<'de, D: Deserializer<'de>>(
    deserializer: D,
) -> Result<Option<Option<String>>, D::Error> {
    Option::<String>::deserialize(deserializer).map(Some)
}

#[derive(Clone, Debug, Deserialize, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
struct RestPath {
    space: String,
    rest: String,
}

#[derive(Clone, Copy, Debug)]
enum EntryOperation {
    Entry,
    History,
    Move,
    Restore,
}

#[derive(Clone, Copy, Debug)]
enum EntryAction {
    Change,
    History,
    Move,
    Read,
    Remove,
    Restore,
}

impl EntryOperation {
    const fn allow(self) -> &'static str {
        match self {
            Self::Entry => "GET, HEAD, PATCH, DELETE",
            Self::History => "GET, HEAD",
            Self::Move | Self::Restore => "POST",
        }
    }
}

impl EntryAction {
    fn resolve(operation: EntryOperation, method: &Method) -> Option<Self> {
        let verb = if *method == Method::HEAD {
            Method::GET
        } else {
            method.clone()
        };
        match (operation, verb) {
            (EntryOperation::Entry, Method::GET) => Some(Self::Read),
            (EntryOperation::Entry, Method::PATCH) => Some(Self::Change),
            (EntryOperation::Entry, Method::DELETE) => Some(Self::Remove),
            (EntryOperation::History, Method::GET) => Some(Self::History),
            (EntryOperation::Move, Method::POST) => Some(Self::Move),
            (EntryOperation::Restore, Method::POST) => Some(Self::Restore),
            _ => None,
        }
    }
}

enum PreparedInput {
    Change(ApiJson<ChangeRequest, KNOWLEDGE_BODY_MAX_BYTES>),
    Deferred(Request),
    Move(ApiJson<MoveRequest>),
    Read(ApiQuery<ReadQuery>),
    Remove(ApiQuery<RemoveQuery>),
    Restore(ApiJson<RestoreRequest>),
}

impl PreparedInput {
    async fn read_query<S: WebApiState>(
        self,
        state: &S,
    ) -> Result<ApiQuery<ReadQuery>, ApiProblem> {
        match self {
            Self::Read(query) => Ok(query),
            Self::Deferred(request) => {
                let (mut parts, _) = request.into_parts();
                Ok(ApiQuery::from_request_parts(&mut parts, state).await?)
            }
            _ => Err(ApiProblem::not_found()),
        }
    }

    async fn change_body<S: WebApiState>(
        self,
        state: &S,
    ) -> Result<ApiJson<ChangeRequest, KNOWLEDGE_BODY_MAX_BYTES>, ApiProblem> {
        match self {
            Self::Change(body) => Ok(body),
            Self::Deferred(request) => Ok(ApiJson::from_request(request, state).await?),
            _ => Err(ApiProblem::not_found()),
        }
    }

    async fn remove_query<S: WebApiState>(
        self,
        state: &S,
    ) -> Result<ApiQuery<RemoveQuery>, ApiProblem> {
        match self {
            Self::Remove(query) => Ok(query),
            Self::Deferred(request) => {
                let (mut parts, _) = request.into_parts();
                Ok(ApiQuery::from_request_parts(&mut parts, state).await?)
            }
            _ => Err(ApiProblem::not_found()),
        }
    }
}

fn suffix_pair(entry: &str) -> Option<(&str, EntryOperation)> {
    entry
        .rsplit_once('/')
        .and_then(|(prefix, suffix)| match suffix {
            "history" => Some((prefix, EntryOperation::History)),
            "restore" => Some((prefix, EntryOperation::Restore)),
            "move" => Some((prefix, EntryOperation::Move)),
            _ => None,
        })
}

fn call_operation(action: EntryAction, query: Option<&str>) -> CallOperation {
    match action {
        EntryAction::Read if has_version_query(query) => {
            CallOperation::Read("get_knowledge_history")
        }
        EntryAction::Read => CallOperation::Read("get_knowledge"),
        EntryAction::History => CallOperation::Read("get_knowledge_history"),
        EntryAction::Change | EntryAction::Move => {
            CallOperation::Write(WriteOperation::ChangeKnowledgeEntry)
        }
        EntryAction::Remove => CallOperation::Write(WriteOperation::DeleteKnowledgeEntry),
        EntryAction::Restore => CallOperation::Write(WriteOperation::RollBackKnowledgeEntry),
    }
}

async fn dispatch<S: WebApiState>(
    State(state): State<S>,
    NamespaceCaller(caller): NamespaceCaller,
    ApiPath(path): ApiPath<RestPath>,
    request: Request,
) -> Result<Response, ApiProblem> {
    let entry_path = EntryPath {
        space: path.space,
        entry: path.rest,
    };
    let method = request.method().clone();
    let query = request.uri().query().map(str::to_owned);
    let request_path = request.uri().path().to_owned();
    let primary_action = EntryAction::resolve(EntryOperation::Entry, &method);
    let suffix = suffix_pair(&entry_path.entry).map(|(_, op)| op);
    let secondary_action = suffix.and_then(|op| EntryAction::resolve(op, &method));
    if primary_action.is_none() && secondary_action.is_none() {
        return Ok(method_refusal(
            &request_path,
            &method,
            suffix.unwrap_or(EntryOperation::Entry).allow(),
        ));
    }
    let prepared = match (primary_action, secondary_action, suffix) {
        (_, Some(EntryAction::Move), _) => {
            PreparedInput::Move(ApiJson::from_request(request, &state).await?)
        }
        (_, Some(EntryAction::Restore), _) => {
            PreparedInput::Restore(ApiJson::from_request(request, &state).await?)
        }
        (Some(EntryAction::Change), _, None) => {
            PreparedInput::Change(ApiJson::from_request(request, &state).await?)
        }
        (Some(EntryAction::Remove), _, None) => {
            let (mut parts, _) = request.into_parts();
            PreparedInput::Remove(ApiQuery::from_request_parts(&mut parts, &state).await?)
        }
        (Some(EntryAction::Read), _, None) => {
            let (mut parts, _) = request.into_parts();
            PreparedInput::Read(ApiQuery::from_request_parts(&mut parts, &state).await?)
        }
        _ => PreparedInput::Deferred(request),
    };
    let (path, operation) =
        resolve_operation(&state, &caller, &method, query.as_deref(), entry_path).await?;
    let Some(action) = EntryAction::resolve(operation, &method) else {
        return Ok(method_refusal(&request_path, &method, operation.allow()));
    };
    execute_operation(state, caller, (path, action), prepared).await
}

async fn execute_operation<S: WebApiState>(
    state: S,
    caller: lorebay_core::Caller,
    (path, action): (EntryPath, EntryAction),
    prepared: PreparedInput,
) -> Result<Response, ApiProblem> {
    let state_extract = State(state.clone());
    let caller = NamespaceCaller(caller);
    let path = ApiPath(path);
    match action {
        EntryAction::Read => {
            let query = prepared.read_query(&state).await?;
            Ok(read(state_extract, caller, path, query)
                .await?
                .into_response())
        }
        EntryAction::Change => {
            let body = prepared.change_body(&state).await?;
            Ok(change(state_extract, caller, path, body)
                .await?
                .into_response())
        }
        EntryAction::Remove => {
            let query = prepared.remove_query(&state).await?;
            Ok(remove(state_extract, caller, path, query)
                .await?
                .into_response())
        }
        EntryAction::History => {
            let PreparedInput::Deferred(request) = prepared else {
                return Err(ApiProblem::not_found());
            };
            let (mut parts, _) = request.into_parts();
            let page = PageQuery::from_request_parts(&mut parts, &state)
                .await
                .map_err(ApiProblem::from)?;
            Ok(history(state_extract, caller, path, page)
                .await?
                .into_response())
        }
        EntryAction::Move => {
            let PreparedInput::Move(body) = prepared else {
                return Err(ApiProblem::not_found());
            };
            Ok(move_entry(state_extract, caller, path, body)
                .await?
                .into_response())
        }
        EntryAction::Restore => {
            let PreparedInput::Restore(body) = prepared else {
                return Err(ApiProblem::not_found());
            };
            Ok(restore(state_extract, caller, path, body)
                .await?
                .into_response())
        }
    }
}

async fn resolve_operation<S: WebApiState>(
    state: &S,
    caller: &lorebay_core::Caller,
    method: &Method,
    query: Option<&str>,
    mut path: EntryPath,
) -> Result<(EntryPath, EntryOperation), ApiProblem> {
    let primary_action = EntryAction::resolve(EntryOperation::Entry, method);
    let suffix = suffix_pair(&path.entry).map(|(prefix, op)| (prefix.to_owned(), op));
    let secondary_action = suffix
        .as_ref()
        .and_then(|(_, op)| EntryAction::resolve(*op, method));
    let primary = path.target().ok();
    let secondary = suffix
        .as_ref()
        .and_then(|(prefix, _)| KnowledgeTarget::from_reference(prefix.clone()).ok());
    let mut primary_refusal = None;
    if let (Some(action), Some(target)) = (primary_action, primary.as_ref()) {
        match resolve_knowledge_target(
            state.library(),
            caller,
            &path.space,
            call_operation(action, query),
            target,
        )
        .await
        {
            Ok(true) => return Ok((path, EntryOperation::Entry)),
            Ok(false) => {}
            Err(KnowledgeError::Caller(error @ CallerError::Refused(_)))
                if secondary_action.is_some() =>
            {
                primary_refusal = Some(KnowledgeError::Caller(error));
            }
            Err(error) => return Err(error.into()),
        }
    }
    if let (Some((prefix, operation)), Some(target)) = (suffix, secondary.as_ref())
        && let Some(action) = secondary_action.or(primary_action)
        && resolve_knowledge_target(
            state.library(),
            caller,
            &path.space,
            call_operation(action, query),
            target,
        )
        .await?
    {
        path.entry = prefix;
        return Ok((path, operation));
    }
    if let Some(refusal) = primary_refusal {
        return Err(refusal.into());
    }
    if caller.agent_name.is_some()
        && matches!(*method, Method::GET | Method::HEAD)
        && primary.is_some()
        && has_version_query(query)
    {
        return Ok((path, EntryOperation::Entry));
    }
    Err(ApiProblem::not_found())
}

fn has_version_query(query: Option<&str>) -> bool {
    query.is_some_and(|query| {
        query
            .split('&')
            .any(|pair| pair == "r" || pair.starts_with("r="))
    })
}
