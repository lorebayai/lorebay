use axum::extract::rejection::{JsonRejection, PathRejection, QueryRejection};
use axum::extract::{Path, Query, State};
use axum::http::StatusCode;
use axum::routing::get;
use axum::{Json, Router};
use lorebay_core::{
    NewSpace, Space, SpaceChanges, change_space, create_space_as_owner, list_spaces, read_space,
};
use lorebay_http::{Envelope, ListQuery, Meta};
use lorebay_problem::FieldError;
use serde::{Deserialize, Deserializer};
use typed_builder::TypedBuilder;

use crate::{ApiCaller, WebApiError, WebApiState, invalid_json, invalid_query, list_options};

#[derive(Clone, Debug, Deserialize, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
#[serde(deny_unknown_fields)]
pub(crate) struct CreateSpaceRequest {
    name: String,
    summary: String,
    #[serde(default)]
    slug: Option<String>,
}

#[derive(Clone, Debug, Deserialize, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
#[serde(deny_unknown_fields)]
pub(crate) struct ChangeSpaceRequest {
    #[serde(default, deserialize_with = "present_string")]
    name: Option<String>,
    #[serde(default, deserialize_with = "present_string")]
    summary: Option<String>,
    #[serde(default, deserialize_with = "present_string")]
    slug: Option<String>,
}

impl TryFrom<CreateSpaceRequest> for NewSpace {
    type Error = WebApiError;

    fn try_from(request: CreateSpaceRequest) -> Result<Self, Self::Error> {
        Self::new(request.name, request.summary, request.slug).map_err(Into::into)
    }
}

impl TryFrom<ChangeSpaceRequest> for SpaceChanges {
    type Error = WebApiError;

    fn try_from(request: ChangeSpaceRequest) -> Result<Self, Self::Error> {
        Self::new(request.name, request.summary, request.slug).map_err(Into::into)
    }
}

pub(crate) async fn create<S: WebApiState>(
    State(state): State<S>,
    ApiCaller(caller): ApiCaller,
    request: Result<Json<CreateSpaceRequest>, JsonRejection>,
) -> Result<(StatusCode, Envelope<Space>), WebApiError> {
    let Json(request) = request.map_err(invalid_json)?;
    let space = create_space_as_owner(state.library(), &caller, request.try_into()?).await?;
    Ok((StatusCode::CREATED, Envelope::builder().data(space).build()))
}

pub(crate) async fn list<S: WebApiState>(
    State(state): State<S>,
    ApiCaller(caller): ApiCaller,
    query: Result<Query<ListQuery>, QueryRejection>,
) -> Result<Envelope<Vec<Space>>, WebApiError> {
    let Query(query) = query.map_err(|_| invalid_query("query"))?;
    let page = list_spaces(state.library(), &caller, list_options(query)?).await?;
    Ok(Envelope::builder()
        .data(page.items)
        .meta(Meta::builder().next_cursor(page.next_cursor).build())
        .build())
}

pub(crate) async fn read<S: WebApiState>(
    State(state): State<S>,
    ApiCaller(caller): ApiCaller,
    key: Result<Path<String>, PathRejection>,
) -> Result<Envelope<Space>, WebApiError> {
    let Path(key) = key.map_err(invalid_space_path)?;
    let space = read_space(state.library(), &caller, &key).await?;
    Ok(Envelope::builder().data(space).build())
}

pub(crate) async fn change<S: WebApiState>(
    State(state): State<S>,
    ApiCaller(caller): ApiCaller,
    key: Result<Path<String>, PathRejection>,
    request: Result<Json<ChangeSpaceRequest>, JsonRejection>,
) -> Result<Envelope<Space>, WebApiError> {
    let Path(key) = key.map_err(invalid_space_path)?;
    let Json(request) = request.map_err(invalid_json)?;
    let changes = request.try_into()?;
    let space = state
        .library()
        .run_write(async |write| change_space(write, &caller, &key, changes).await)
        .await?;
    Ok(Envelope::builder().data(space).build())
}

fn present_string<'de, D: Deserializer<'de>>(deserializer: D) -> Result<Option<String>, D::Error> {
    String::deserialize(deserializer).map(Some)
}

fn invalid_space_path(_error: PathRejection) -> WebApiError {
    WebApiError::InvalidPath(vec![
        FieldError::builder()
            .field("space")
            .code("invalid")
            .message("Expected a valid UTF-8 space slug.")
            .build(),
    ])
}

pub(crate) fn routes<S: WebApiState>() -> Router<S> {
    Router::new()
        .route("/spaces", get(list::<S>).post(create::<S>))
        .route("/spaces/{space}", get(read::<S>).patch(change::<S>))
}
