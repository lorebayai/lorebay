use axum::extract::DefaultBodyLimit;
use axum::extract::rejection::{JsonRejection, PathRejection, QueryRejection};
use axum::extract::{Path, Query, State};
use axum::http::StatusCode;
use axum::routing::{get, patch, post};
use axum::{Json, Router};
use lorebay_core::{
    DeletedKnowledgeEntry, KNOWLEDGE_FIELDS_MAX_JSON_BYTES, KNOWLEDGE_NAME_MAX_CHARACTERS,
    KnowledgeChanges, KnowledgeEntry, KnowledgeFilters, KnowledgeInputError, KnowledgeListItem,
    KnowledgeTarget, KnowledgeVersion, NewKnowledgeEntry, PageOptions, VersionedKnowledgeTarget,
    change_knowledge_entry, create_knowledge_entry, delete_knowledge_entry, list_deleted_knowledge,
    list_knowledge, list_knowledge_versions, read_knowledge_entry, read_knowledge_version,
    roll_back_knowledge_entry,
};
use lorebay_http::{Envelope, Meta};
use serde::{Deserialize, Deserializer};
use typed_builder::TypedBuilder;

use crate::{ApiCaller, WebApiError, WebApiState, invalid_json, invalid_query};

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
pub(crate) struct EntryPath {
    space: String,
    key: Option<String>,
}

#[derive(Clone, Debug, Deserialize, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
#[serde(deny_unknown_fields)]
pub(crate) struct TargetQuery {
    name: Option<String>,
    key: Option<String>,
}

#[derive(Clone, Debug, Deserialize, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
#[serde(deny_unknown_fields)]
pub(crate) struct DeleteQuery {
    name: Option<String>,
    key: Option<String>,
    version: i64,
}

#[derive(Clone, Debug, Deserialize, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
#[serde(deny_unknown_fields)]
pub(crate) struct KnowledgeQuery {
    prefix: Option<String>,
    keyword: Option<String>,
    page_size: Option<String>,
    cursor: Option<String>,
}

#[derive(Clone, Debug, Deserialize, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
#[serde(deny_unknown_fields)]
pub(crate) struct VersionsQuery {
    name: Option<String>,
    key: Option<String>,
    page_size: Option<String>,
    cursor: Option<String>,
}

#[derive(Clone, Debug, Deserialize, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct VersionPath {
    space: String,
    key: Option<String>,
    version: i64,
}

#[derive(Clone, Debug, Deserialize, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
#[serde(deny_unknown_fields)]
pub(crate) struct RollbackRequest {
    version: i64,
    replaced_version: i64,
}

#[derive(Clone, Debug, Deserialize, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
#[serde(deny_unknown_fields)]
pub(crate) struct DeletedQuery {
    page_size: Option<String>,
    cursor: Option<String>,
}

impl EntryPath {
    fn target(&self, query: TargetQuery) -> Result<KnowledgeTarget, WebApiError> {
        if self.key.is_some() && query.key.is_some() {
            return Err(KnowledgeInputError::InvalidTarget.into());
        }
        KnowledgeTarget::new(query.name, self.key.clone().or(query.key)).map_err(Into::into)
    }
}

impl TryFrom<CreateRequest> for NewKnowledgeEntry {
    type Error = WebApiError;

    fn try_from(request: CreateRequest) -> Result<Self, Self::Error> {
        Self::new(request.name, request.summary, request.content).map_err(Into::into)
    }
}

impl TryFrom<ChangeRequest> for KnowledgeChanges {
    type Error = WebApiError;

    fn try_from(request: ChangeRequest) -> Result<Self, Self::Error> {
        Self::new(request.name, request.summary, request.content).map_err(Into::into)
    }
}

pub(crate) async fn create<S: WebApiState>(
    State(state): State<S>,
    ApiCaller(caller): ApiCaller,
    path: Result<Path<String>, PathRejection>,
    request: Result<Json<CreateRequest>, JsonRejection>,
) -> Result<(StatusCode, Envelope<KnowledgeEntry>), WebApiError> {
    let Path(space) = path.map_err(|_| invalid_query("space"))?;
    let Json(request) = request.map_err(invalid_json)?;
    let input = request.try_into()?;
    let result = state
        .library()
        .run_write(async |write| create_knowledge_entry(write, &caller, &space, input).await)
        .await?;
    Ok((
        StatusCode::CREATED,
        Envelope::builder().data(result).build(),
    ))
}

pub(crate) async fn change<S: WebApiState>(
    State(state): State<S>,
    ApiCaller(caller): ApiCaller,
    path: Result<Path<EntryPath>, PathRejection>,
    query: Result<Query<TargetQuery>, QueryRejection>,
    request: Result<Json<ChangeRequest>, JsonRejection>,
) -> Result<Envelope<KnowledgeEntry>, WebApiError> {
    let Path(path) = path.map_err(|_| invalid_query("path"))?;
    let Query(query) = query.map_err(|_| invalid_query("query"))?;
    let Json(request) = request.map_err(invalid_json)?;
    let target = VersionedKnowledgeTarget::new(path.target(query)?, request.version)?;
    let changes = request.try_into()?;
    let result = state
        .library()
        .run_write(async |write| {
            change_knowledge_entry(write, &caller, &path.space, target, changes).await
        })
        .await?;
    Ok(Envelope::builder().data(result).build())
}

pub(crate) async fn delete<S: WebApiState>(
    State(state): State<S>,
    ApiCaller(caller): ApiCaller,
    path: Result<Path<EntryPath>, PathRejection>,
    query: Result<Query<DeleteQuery>, QueryRejection>,
) -> Result<Envelope<KnowledgeEntry>, WebApiError> {
    let Path(path) = path.map_err(|_| invalid_query("path"))?;
    let Query(query) = query.map_err(|_| invalid_query("query"))?;
    let target = VersionedKnowledgeTarget::new(
        path.target(TargetQuery {
            name: query.name,
            key: query.key,
        })?,
        query.version,
    )?;
    let result = state
        .library()
        .run_write(async |write| delete_knowledge_entry(write, &caller, &path.space, target).await)
        .await?;
    Ok(Envelope::builder().data(result).build())
}

pub(crate) async fn read<S: WebApiState>(
    State(state): State<S>,
    ApiCaller(caller): ApiCaller,
    path: Result<Path<EntryPath>, PathRejection>,
    query: Result<Query<TargetQuery>, QueryRejection>,
) -> Result<Envelope<KnowledgeEntry>, WebApiError> {
    let Path(path) = path.map_err(|_| invalid_query("path"))?;
    let Query(query) = query.map_err(|_| invalid_query("query"))?;
    let result =
        read_knowledge_entry(state.library(), &caller, &path.space, path.target(query)?).await?;
    Ok(Envelope::builder().data(result).build())
}

pub(crate) async fn list<S: WebApiState>(
    State(state): State<S>,
    ApiCaller(caller): ApiCaller,
    path: Result<Path<String>, PathRejection>,
    query: Result<Query<KnowledgeQuery>, QueryRejection>,
) -> Result<Envelope<Vec<KnowledgeListItem>>, WebApiError> {
    let Path(space) = path.map_err(|_| invalid_query("space"))?;
    let Query(query) = query.map_err(|_| invalid_query("query"))?;
    let options = PageOptions::from_text(query.page_size.as_deref(), query.cursor)
        .map_err(|_| invalid_query("page_size"))?;
    let filters = KnowledgeFilters::new(query.prefix, query.keyword)?;
    let page = list_knowledge(state.library(), &caller, &space, options, filters).await?;
    Ok(Envelope::builder()
        .data(page.items)
        .meta(Meta::builder().next_cursor(page.next_cursor).build())
        .build())
}

pub(crate) async fn versions<S: WebApiState>(
    State(state): State<S>,
    ApiCaller(caller): ApiCaller,
    path: Result<Path<EntryPath>, PathRejection>,
    query: Result<Query<VersionsQuery>, QueryRejection>,
) -> Result<Envelope<Vec<KnowledgeVersion>>, WebApiError> {
    let Path(path) = path.map_err(|_| invalid_query("path"))?;
    let Query(query) = query.map_err(|_| invalid_query("query"))?;
    let target = path.target(TargetQuery {
        name: query.name,
        key: query.key,
    })?;
    let options = PageOptions::from_text(query.page_size.as_deref(), query.cursor)
        .map_err(|_| invalid_query("page_size"))?;
    let page =
        list_knowledge_versions(state.library(), &caller, &path.space, target, options).await?;
    Ok(Envelope::builder()
        .data(page.items)
        .meta(Meta::builder().next_cursor(page.next_cursor).build())
        .build())
}

pub(crate) async fn read_version<S: WebApiState>(
    State(state): State<S>,
    ApiCaller(caller): ApiCaller,
    path: Result<Path<VersionPath>, PathRejection>,
    query: Result<Query<TargetQuery>, QueryRejection>,
) -> Result<Envelope<KnowledgeEntry>, WebApiError> {
    let Path(path) = path.map_err(|_| invalid_query("path"))?;
    let Query(query) = query.map_err(|_| invalid_query("query"))?;
    let entry = EntryPath {
        space: path.space,
        key: path.key,
    };
    let result = read_knowledge_version(
        state.library(),
        &caller,
        &entry.space,
        entry.target(query)?,
        path.version,
    )
    .await?;
    Ok(Envelope::builder().data(result).build())
}

pub(crate) async fn deleted<S: WebApiState>(
    State(state): State<S>,
    ApiCaller(caller): ApiCaller,
    path: Result<Path<String>, PathRejection>,
    query: Result<Query<DeletedQuery>, QueryRejection>,
) -> Result<Envelope<Vec<DeletedKnowledgeEntry>>, WebApiError> {
    let Path(space) = path.map_err(|_| invalid_query("space"))?;
    let Query(query) = query.map_err(|_| invalid_query("query"))?;
    let options = PageOptions::from_text(query.page_size.as_deref(), query.cursor)
        .map_err(|_| invalid_query("page_size"))?;
    let page = list_deleted_knowledge(state.library(), &caller, &space, options).await?;
    Ok(Envelope::builder()
        .data(page.items)
        .meta(Meta::builder().next_cursor(page.next_cursor).build())
        .build())
}

pub(crate) async fn roll_back<S: WebApiState>(
    State(state): State<S>,
    ApiCaller(caller): ApiCaller,
    path: Result<Path<EntryPath>, PathRejection>,
    query: Result<Query<TargetQuery>, QueryRejection>,
    request: Result<Json<RollbackRequest>, JsonRejection>,
) -> Result<Envelope<KnowledgeEntry>, WebApiError> {
    let Path(path) = path.map_err(|_| invalid_query("path"))?;
    let Query(query) = query.map_err(|_| invalid_query("query"))?;
    let Json(request) = request.map_err(invalid_json)?;
    let target = VersionedKnowledgeTarget::new(path.target(query)?, request.replaced_version)?;
    let result = state
        .library()
        .run_write(async |write| {
            roll_back_knowledge_entry(write, &caller, &path.space, target, request.version).await
        })
        .await?;
    Ok(Envelope::builder().data(result).build())
}

pub(super) fn present_string<'de, D: Deserializer<'de>>(
    deserializer: D,
) -> Result<Option<String>, D::Error> {
    String::deserialize(deserializer).map(Some)
}

pub(crate) fn routes<S: WebApiState>() -> Router<S> {
    let by_entry = get(read::<S>)
        .delete(delete::<S>)
        .merge(patch(change::<S>).layer(DefaultBodyLimit::max(KNOWLEDGE_BODY_MAX_BYTES)));
    Router::new()
        .route(
            "/spaces/{space}/knowledge",
            get(list::<S>)
                .merge(post(create::<S>).layer(DefaultBodyLimit::max(KNOWLEDGE_BODY_MAX_BYTES))),
        )
        .route("/spaces/{space}/knowledge/entry", by_entry.clone())
        .route("/spaces/{space}/knowledge/by-key/{key}", by_entry)
        .route("/spaces/{space}/knowledge/deleted", get(deleted::<S>))
        .route(
            "/spaces/{space}/knowledge/by-key/{key}/versions",
            get(versions::<S>),
        )
        .route(
            "/spaces/{space}/knowledge/entry/versions",
            get(versions::<S>),
        )
        .route(
            "/spaces/{space}/knowledge/by-key/{key}/versions/{version}",
            get(read_version::<S>),
        )
        .route(
            "/spaces/{space}/knowledge/entry/versions/{version}",
            get(read_version::<S>),
        )
        .route(
            "/spaces/{space}/knowledge/by-key/{key}/rollback",
            post(roll_back::<S>),
        )
        .route(
            "/spaces/{space}/knowledge/entry/rollback",
            post(roll_back::<S>),
        )
}
