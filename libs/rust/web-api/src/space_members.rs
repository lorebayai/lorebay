use axum::extract::State;
use axum::http::StatusCode;
use axum::routing::{get, patch};
use axum::{Json, Router};
use lorebay_core::{
    SpaceMember, SpaceRole, add_space_member, change_space_member_role, list_space_members,
    remove_space_member,
};
use lorebay_http::{Page, PageQuery};
use serde::{Deserialize, Serialize};
use typed_builder::TypedBuilder;

use crate::WebApiState;
use crate::extract::{ApiJson, ApiPath, NamespaceCaller};
use crate::pagination::page_options;
use crate::problems::ApiProblem;
use crate::spaces::SpacePath;

#[derive(Clone, Debug, Deserialize, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
#[serde(deny_unknown_fields)]
pub(crate) struct AddMemberRequest {
    person: String,
    role: String,
}

#[derive(Clone, Debug, Deserialize, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
#[serde(deny_unknown_fields)]
pub(crate) struct RoleRequest {
    role: String,
}

#[derive(Clone, Debug, Deserialize, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct MemberPath {
    space: String,
    member: String,
}

#[derive(Clone, Debug, Serialize, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct SpaceMemberResponse {
    #[serde(rename = "type")]
    kind: &'static str,
    username: String,
    role: &'static str,
    #[serde(skip_serializing_if = "Option::is_none")]
    agent_name: Option<String>,
}

impl From<SpaceMember> for SpaceMemberResponse {
    fn from(space_member: SpaceMember) -> Self {
        Self::builder()
            .kind(if space_member.agent_name.is_some() {
                "agent"
            } else {
                "human"
            })
            .username(space_member.username)
            .role(space_member.role.as_str())
            .agent_name(space_member.agent_name)
            .build()
    }
}

pub(crate) async fn list<S: WebApiState>(
    State(state): State<S>,
    NamespaceCaller(caller): NamespaceCaller,
    ApiPath(path): ApiPath<SpacePath>,
    page: PageQuery,
) -> Result<Json<Page<SpaceMemberResponse>>, ApiProblem> {
    let page =
        list_space_members(state.library(), &caller, &path.space, page_options(&page)).await?;
    Ok(Json(
        Page::builder()
            .items(
                page.items
                    .into_iter()
                    .map(SpaceMemberResponse::from)
                    .collect::<Vec<_>>(),
            )
            .next_cursor(page.next_cursor)
            .build(),
    ))
}

pub(crate) async fn add<S: WebApiState>(
    State(state): State<S>,
    NamespaceCaller(caller): NamespaceCaller,
    ApiPath(path): ApiPath<SpacePath>,
    ApiJson(request): ApiJson<AddMemberRequest>,
) -> Result<(StatusCode, Json<SpaceMemberResponse>), ApiProblem> {
    let role = parse_role(&request.role)?;
    let addition =
        add_space_member(state.library(), &caller, &path.space, &request.person, role).await?;
    let status = if addition.added {
        StatusCode::CREATED
    } else {
        StatusCode::OK
    };
    Ok((status, Json(SpaceMemberResponse::from(addition.member))))
}

pub(crate) async fn change<S: WebApiState>(
    State(state): State<S>,
    NamespaceCaller(caller): NamespaceCaller,
    ApiPath(path): ApiPath<MemberPath>,
    ApiJson(request): ApiJson<RoleRequest>,
) -> Result<Json<SpaceMemberResponse>, ApiProblem> {
    let role = parse_role(&request.role)?;
    let member =
        change_space_member_role(state.library(), &caller, &path.space, &path.member, role).await?;
    Ok(Json(member.into()))
}

pub(crate) async fn remove<S: WebApiState>(
    State(state): State<S>,
    NamespaceCaller(caller): NamespaceCaller,
    ApiPath(path): ApiPath<MemberPath>,
) -> Result<StatusCode, ApiProblem> {
    remove_space_member(state.library(), &caller, &path.space, &path.member).await?;
    Ok(StatusCode::NO_CONTENT)
}

pub(crate) fn routes<S: WebApiState>() -> Router<S> {
    Router::new()
        .route(
            "/namespaces/{namespace}/spaces/{space}/members",
            get(list::<S>).post(add::<S>),
        )
        .route(
            "/namespaces/{namespace}/spaces/{space}/members/{member}",
            patch(change::<S>).delete(remove::<S>),
        )
}

fn parse_role(role: &str) -> Result<SpaceRole, ApiProblem> {
    SpaceRole::try_from(role).map_err(|_| {
        ApiProblem::invalid(
            "role",
            "invalid",
            "Send `owner`, `admin`, `contributor` or `viewer`.",
        )
    })
}
