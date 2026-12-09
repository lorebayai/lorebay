use axum::extract::State;
use axum::http::StatusCode;
use axum::routing::{get, post};
use axum::{Json, Router};
use lorebay_core::{
    KNOWLEDGE_FIELDS_MAX_JSON_BYTES, KNOWLEDGE_NAME_MAX_CHARACTERS, KnowledgeChanges,
    KnowledgeEntry, KnowledgeFilters, KnowledgeListItem, KnowledgeTarget, KnowledgeVersion,
    KnowledgeVersionKind, NewKnowledgeEntry, VersionedKnowledgeTarget, change_knowledge_entry,
    create_knowledge_entry, delete_knowledge_entry, list_knowledge, list_knowledge_versions,
    read_knowledge_entry, read_knowledge_version, roll_back_knowledge_entry,
};
use lorebay_http::{ApiTime, Page, PageQuery};
use serde::{Deserialize, Deserializer, Serialize};
use typed_builder::TypedBuilder;

use crate::WebApiState;
use crate::extract::{ApiJson, ApiPath, ApiQuery, NamespaceCaller};
use crate::pagination::{api_page, page_options};
use crate::problems::ApiProblem;
use crate::spaces::SpacePath;
use crate::times::api_time;

// Requests also name a target entry; the envelope allowance covers field names and metadata.
pub(crate) const KNOWLEDGE_BODY_MAX_BYTES: usize =
    KNOWLEDGE_FIELDS_MAX_JSON_BYTES + KNOWLEDGE_NAME_MAX_CHARACTERS * 12 + 1024;

#[derive(Clone, Debug, Deserialize, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
#[serde(deny_unknown_fields)]
pub(crate) struct CreateRequest {
    name: String,
    summary: String,
    content: String,
}

#[derive(Clone, Debug, Deserialize, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
#[serde(deny_unknown_fields)]
pub(crate) struct ChangeRequest {
    version: i64,
    #[serde(default, deserialize_with = "present_string")]
    name: Option<String>,
    #[serde(default, deserialize_with = "present_string")]
    summary: Option<String>,
    #[serde(default, deserialize_with = "present_string")]
    content: Option<String>,
}

#[derive(Clone, Debug, Deserialize, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
#[serde(deny_unknown_fields)]
pub(crate) struct RestoreRequest {
    from: i64,
    version: i64,
}

#[derive(Clone, Debug, Deserialize, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct EntryPath {
    space: String,
    entry: String,
}

#[derive(Clone, Debug, Deserialize, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct KnowledgeListQuery {
    prefix: Option<String>,
    keyword: Option<String>,
}

#[derive(Clone, Debug, Deserialize, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
#[serde(deny_unknown_fields)]
pub(crate) struct ReadQuery {
    r: Option<i64>,
}

#[derive(Clone, Debug, Deserialize, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
#[serde(deny_unknown_fields)]
pub(crate) struct RemoveQuery {
    version: i64,
}

#[derive(Clone, Debug, Serialize, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct KnowledgeEntryResponse {
    id: String,
    key: String,
    name: String,
    version: i64,
    kind: KnowledgeVersionKind,
    summary: Option<String>,
    content: Option<String>,
    applied_by: String,
    applied_at: ApiTime,
}

#[derive(Clone, Debug, Serialize, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct KnowledgeVersionResponse {
    version: i64,
    kind: KnowledgeVersionKind,
    applied_by: String,
    applied_at: ApiTime,
    request_key: Option<String>,
}

impl EntryPath {
    fn target(&self) -> Result<KnowledgeTarget, ApiProblem> {
        KnowledgeTarget::new(None, Some(self.entry.clone())).map_err(Into::into)
    }
}

impl TryFrom<CreateRequest> for NewKnowledgeEntry {
    type Error = ApiProblem;

    fn try_from(request: CreateRequest) -> Result<Self, Self::Error> {
        Self::new(request.name, request.summary, request.content).map_err(Into::into)
    }
}

impl TryFrom<ChangeRequest> for KnowledgeChanges {
    type Error = ApiProblem;

    fn try_from(request: ChangeRequest) -> Result<Self, Self::Error> {
        Self::new(request.name, request.summary, request.content).map_err(Into::into)
    }
}

impl TryFrom<KnowledgeEntry> for KnowledgeEntryResponse {
    type Error = ApiProblem;

    fn try_from(entry: KnowledgeEntry) -> Result<Self, Self::Error> {
        Ok(Self::builder()
            .id(entry.id)
            .key(entry.key)
            .name(entry.name)
            .version(entry.version)
            .kind(entry.kind)
            .summary(entry.summary)
            .content(entry.content)
            .applied_by(entry.applied_by)
            .applied_at(api_time(entry.applied_at)?)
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

pub(crate) async fn list<S: WebApiState>(
    State(state): State<S>,
    NamespaceCaller(caller): NamespaceCaller,
    ApiPath(path): ApiPath<SpacePath>,
    page: PageQuery,
    ApiQuery(query): ApiQuery<KnowledgeListQuery>,
) -> Result<Json<Page<KnowledgeListItem>>, ApiProblem> {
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
            .items(page.items)
            .next_cursor(page.next_cursor)
            .build(),
    ))
}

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

pub(super) fn present_string<'de, D: Deserializer<'de>>(
    deserializer: D,
) -> Result<Option<String>, D::Error> {
    String::deserialize(deserializer).map(Some)
}

pub(crate) fn routes<S: WebApiState>() -> Router<S> {
    Router::new()
        .route(
            "/namespaces/{namespace}/spaces/{space}/knowledge",
            get(list::<S>).post(create::<S>),
        )
        .route(
            "/namespaces/{namespace}/spaces/{space}/knowledge/{entry}",
            get(read::<S>).patch(change::<S>).delete(remove::<S>),
        )
        .route(
            "/namespaces/{namespace}/spaces/{space}/knowledge/{entry}/history",
            get(history::<S>),
        )
        .route(
            "/namespaces/{namespace}/spaces/{space}/knowledge/{entry}/restore",
            post(restore::<S>),
        )
}
