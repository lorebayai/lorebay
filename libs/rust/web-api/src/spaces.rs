use axum::Json;
use axum::Router;
use axum::extract::State;
use axum::http::StatusCode;
use axum::routing::get;
use lorebay_core::{
    NewSpace, Space, SpaceChanges, change_space, create_space_as_owner, list_spaces, read_space,
};
use lorebay_http::{Page, PageQuery};
use serde::{Deserialize, Deserializer};
use typed_builder::TypedBuilder;

use crate::WebApiState;
use crate::extract::{ApiJson, ApiPath, NamespaceCaller};
use crate::pagination::page_options;
use crate::problems::ApiProblem;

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

#[derive(Clone, Debug, Deserialize, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct SpacePath {
    pub(crate) space: String,
}

impl TryFrom<CreateSpaceRequest> for NewSpace {
    type Error = ApiProblem;

    fn try_from(request: CreateSpaceRequest) -> Result<Self, Self::Error> {
        Self::new(request.name, request.summary, request.slug).map_err(Into::into)
    }
}

impl TryFrom<ChangeSpaceRequest> for SpaceChanges {
    type Error = ApiProblem;

    fn try_from(request: ChangeSpaceRequest) -> Result<Self, Self::Error> {
        Self::new(request.name, request.summary, request.slug).map_err(Into::into)
    }
}

pub(crate) async fn create<S: WebApiState>(
    State(state): State<S>,
    NamespaceCaller(caller): NamespaceCaller,
    ApiJson(request): ApiJson<CreateSpaceRequest>,
) -> Result<(StatusCode, Json<Space>), ApiProblem> {
    let space = create_space_as_owner(state.library(), &caller, request.try_into()?).await?;
    Ok((StatusCode::CREATED, Json(space)))
}

pub(crate) async fn list<S: WebApiState>(
    State(state): State<S>,
    NamespaceCaller(caller): NamespaceCaller,
    page: PageQuery,
) -> Result<Json<Page<Space>>, ApiProblem> {
    let page = list_spaces(state.library(), &caller, page_options(&page)).await?;
    Ok(Json(
        Page::builder()
            .items(page.items)
            .next_cursor(page.next_cursor)
            .build(),
    ))
}

pub(crate) async fn read<S: WebApiState>(
    State(state): State<S>,
    NamespaceCaller(caller): NamespaceCaller,
    ApiPath(path): ApiPath<SpacePath>,
) -> Result<Json<Space>, ApiProblem> {
    Ok(Json(
        read_space(state.library(), &caller, &path.space).await?,
    ))
}

pub(crate) async fn change<S: WebApiState>(
    State(state): State<S>,
    NamespaceCaller(caller): NamespaceCaller,
    ApiPath(path): ApiPath<SpacePath>,
    ApiJson(request): ApiJson<ChangeSpaceRequest>,
) -> Result<Json<Space>, ApiProblem> {
    let changes = request.try_into()?;
    let space = state
        .library()
        .run_write(async |write| change_space(write, &caller, &path.space, changes).await)
        .await?;
    Ok(Json(space))
}

fn present_string<'de, D: Deserializer<'de>>(deserializer: D) -> Result<Option<String>, D::Error> {
    String::deserialize(deserializer).map(Some)
}

pub(crate) fn routes<S: WebApiState>() -> Router<S> {
    Router::new()
        .route(
            "/namespaces/{namespace}/spaces",
            get(list::<S>).post(create::<S>),
        )
        .route(
            "/namespaces/{namespace}/spaces/{space}",
            get(read::<S>).patch(change::<S>),
        )
}
