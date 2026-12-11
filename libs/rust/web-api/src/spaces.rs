use axum::Json;
use axum::Router;
use axum::extract::State;
use axum::http::StatusCode;
use axum::routing::get;
use lorebay_core::{
    NewSpace, Space, SpaceChanges, change_space, create_space_as_owner, list_spaces, read_space,
};
use lorebay_http::{Page, PageQuery};
use lorebay_problem::ProblemDocument;
use serde::{Deserialize, Deserializer, Serialize};
use typed_builder::TypedBuilder;
use utoipa::ToSchema;

use crate::WebApiState;
use crate::extract::{ApiJson, ApiPath, NamespaceCaller};
use crate::pagination::page_options;
use crate::problems::ApiProblem;

#[derive(Clone, Debug, Deserialize, ToSchema, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
#[serde(deny_unknown_fields)]
pub(crate) struct CreateSpaceRequest {
    name: String,
    summary: String,
    #[serde(default)]
    slug: Option<String>,
}

#[derive(Clone, Debug, Deserialize, ToSchema, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
#[serde(deny_unknown_fields)]
pub(crate) struct ChangeSpaceRequest {
    #[serde(default, deserialize_with = "present_string")]
    #[schema(nullable = false)]
    name: Option<String>,
    #[serde(default, deserialize_with = "present_string")]
    #[schema(nullable = false)]
    summary: Option<String>,
    #[serde(default, deserialize_with = "present_string")]
    #[schema(nullable = false)]
    slug: Option<String>,
}

#[derive(Clone, Debug, Deserialize, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct SpacePath {
    pub(crate) space: String,
}

#[derive(Clone, Debug, Serialize, ToSchema, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct SpaceResponse {
    id: String,
    slug: String,
    name: String,
    summary: String,
    /// `owner`, `admin`, `contributor` or `viewer`.
    role: &'static str,
    caller_person: String,
}

impl From<Space> for SpaceResponse {
    fn from(space: Space) -> Self {
        Self::builder()
            .id(space.id)
            .slug(space.slug)
            .name(space.name)
            .summary(space.summary)
            .role(space.role.as_str())
            .caller_person(space.caller_person)
            .build()
    }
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

#[utoipa::path(
    post,
    path = "/v1/namespaces/{namespace}/spaces",
    operation_id = "create_space",
    params(
        ("namespace" = String, Path, description = "The namespace's slug"),
    ),
    request_body = CreateSpaceRequest,
    responses(
        (status = 201, body = SpaceResponse),
        (status = 400, description = "validation.malformed", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 401, description = "auth.unauthorized; caller.account_deleted; cli_sign_in.ended; session.ended. Caller verification returns type, title, status, code, and errors.", body = Object, content_type = "application/problem+json"),
        (status = 402, description = "A refusal's own code, for a limit", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 403, description = "caller.person_only; a refusal's own code, for a rule", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 404, description = "not_found.generic. Caller verification returns type, title, status, code, and errors. Typed problems from this server return type, title, status, code, detail, and exit_code. They include errors when there are field errors.", body = Object, content_type = "application/problem+json"),
        (status = 409, description = "space.slug_taken", body = ProblemDocument, content_type = "application/problem+json"),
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
    ApiJson(request): ApiJson<CreateSpaceRequest>,
) -> Result<(StatusCode, Json<SpaceResponse>), ApiProblem> {
    let space = create_space_as_owner(state.library(), &caller, request.try_into()?).await?;
    Ok((StatusCode::CREATED, Json(space.into())))
}

#[utoipa::path(
    get,
    path = "/v1/namespaces/{namespace}/spaces",
    operation_id = "list_spaces",
    params(
        ("namespace" = String, Path, description = "The namespace's slug"),
        PageQuery,
    ),
    responses(
        (status = 200, body = Page<SpaceResponse>),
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
    page: PageQuery,
) -> Result<Json<Page<SpaceResponse>>, ApiProblem> {
    let page = list_spaces(state.library(), &caller, page_options(&page)).await?;
    Ok(Json(
        Page::builder()
            .items(
                page.items
                    .into_iter()
                    .map(SpaceResponse::from)
                    .collect::<Vec<_>>(),
            )
            .next_cursor(page.next_cursor)
            .build(),
    ))
}

#[utoipa::path(
    get,
    path = "/v1/namespaces/{namespace}/spaces/{space}",
    operation_id = "get_space",
    params(
        ("namespace" = String, Path, description = "The namespace's slug"),
        ("space" = String, Path, description = "The space's slug or ID"),
    ),
    responses(
        (status = 200, body = SpaceResponse),
        (status = 401, description = "auth.unauthorized; caller.account_deleted; cli_sign_in.ended; session.ended. Caller verification returns type, title, status, code, and errors.", body = Object, content_type = "application/problem+json"),
        (status = 402, description = "A refusal's own code, for a limit", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 403, description = "A refusal's own code, for a rule", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 404, description = "not_found.generic. Caller verification returns type, title, status, code, and errors. Typed problems from this server return type, title, status, code, detail, and exit_code. They include errors when there are field errors.", body = Object, content_type = "application/problem+json"),
        (status = 500, description = "server.internal. Caller verification returns type, title, status, code, and errors. Typed problems from this server return type, title, status, code, detail, and exit_code. They include errors when there are field errors.", body = Object, content_type = "application/problem+json"),
        (status = 501, description = "server.feature_unsupported", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 503, description = "server.timeout. Caller verification returns type, title, status, code, and errors. Typed problems from this server return type, title, status, code, detail, and exit_code. They include errors when there are field errors.", body = Object, content_type = "application/problem+json"),
    )
)]
pub(crate) async fn read<S: WebApiState>(
    State(state): State<S>,
    NamespaceCaller(caller): NamespaceCaller,
    ApiPath(path): ApiPath<SpacePath>,
) -> Result<Json<SpaceResponse>, ApiProblem> {
    let space = read_space(state.library(), &caller, &path.space).await?;
    Ok(Json(space.into()))
}

#[utoipa::path(
    patch,
    path = "/v1/namespaces/{namespace}/spaces/{space}",
    operation_id = "change_space",
    params(
        ("namespace" = String, Path, description = "The namespace's slug"),
        ("space" = String, Path, description = "The space's slug or ID"),
    ),
    request_body = ChangeSpaceRequest,
    responses(
        (status = 200, body = SpaceResponse),
        (status = 400, description = "validation.malformed", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 401, description = "auth.unauthorized; caller.account_deleted; cli_sign_in.ended; session.ended. Caller verification returns type, title, status, code, and errors.", body = Object, content_type = "application/problem+json"),
        (status = 402, description = "A refusal's own code, for a limit", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 403, description = "access.role_not_allowed; caller.person_only; a refusal's own code, for a rule", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 404, description = "not_found.generic. Caller verification returns type, title, status, code, and errors. Typed problems from this server return type, title, status, code, detail, and exit_code. They include errors when there are field errors.", body = Object, content_type = "application/problem+json"),
        (status = 409, description = "space.slug_taken", body = ProblemDocument, content_type = "application/problem+json"),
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
    ApiPath(path): ApiPath<SpacePath>,
    ApiJson(request): ApiJson<ChangeSpaceRequest>,
) -> Result<Json<SpaceResponse>, ApiProblem> {
    let changes = request.try_into()?;
    let space = state
        .library()
        .run_write(async |write| change_space(write, &caller, &path.space, changes).await)
        .await?;
    Ok(Json(space.into()))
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
