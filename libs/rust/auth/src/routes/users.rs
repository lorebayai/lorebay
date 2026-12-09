use axum::Json;
use axum::extract::rejection::PathRejection;
use axum::extract::{Path, State};
use lorebay_core::{PageOptions, read_namespace};
use lorebay_http::{Page, PageQuery, ProblemResponse};
use serde::Serialize;
use typed_builder::TypedBuilder;

use crate::AuthState;
use crate::domain::caller::VerifiedCaller;
use crate::domain::list_users;
use crate::problem::{not_found, person_problem, tenant_problem};

#[derive(Clone, Debug, Serialize, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct UserResponse {
    id: String,
    username: String,
}

pub(crate) async fn list(
    State(state): State<AuthState>,
    caller: VerifiedCaller,
    path: Result<Path<String>, PathRejection>,
    page: Result<PageQuery, ProblemResponse>,
) -> Result<Json<Page<UserResponse>>, ProblemResponse> {
    let Path(namespace) = path.map_err(|_| not_found())?;
    read_namespace(&state.library, &caller.library_caller(), &namespace)
        .await
        .map_err(tenant_problem)?;
    let page = page?;
    let options = PageOptions::builder()
        .page_size(u64::from(page.limit()))
        .cursor(page.cursor().map(str::to_owned))
        .build();
    let users = list_users(&state.library, &caller, options)
        .await
        .map_err(person_problem)?;
    Ok(Json(
        Page::builder()
            .items(
                users
                    .items
                    .into_iter()
                    .map(|person| {
                        UserResponse::builder()
                            .id(person.id)
                            .username(person.username)
                            .build()
                    })
                    .collect::<Vec<_>>(),
            )
            .next_cursor(users.next_cursor)
            .build(),
    ))
}
