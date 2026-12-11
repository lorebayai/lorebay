use axum::Json;
use axum::extract::rejection::PathRejection;
use axum::extract::{Path, State};
use lorebay_core::{PageOptions, read_namespace};
use lorebay_http::{Page, PageQuery, ProblemResponse};
use lorebay_problem::ProblemDocument;
use serde::Serialize;
use typed_builder::TypedBuilder;
use utoipa::ToSchema;

use crate::AuthState;
use crate::domain::caller::VerifiedCaller;
use crate::domain::list_users;
use crate::problem::{not_found, person_problem, tenant_problem};

#[derive(Clone, Debug, Serialize, ToSchema, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct UserResponse {
    id: String,
    username: String,
}

#[utoipa::path(
    get,
    path = "/v1/namespaces/{namespace}/people",
    operation_id = "list_people",
    params(
        ("namespace" = String, Path, description = "The namespace's slug"),
        PageQuery,
    ),
    responses(
        (status = 200, body = Page<UserResponse>),
        (status = 400, description = "validation.malformed", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 401, description = "auth.unauthorized; caller.account_deleted; cli_sign_in.ended; session.ended. The release gate's verifier returns type, title, status, code, and errors. Typed problems from this server return type, title, status, code, detail, and exit_code. They include errors when there are field errors.", body = Object, content_type = "application/problem+json"),
        (status = 402, description = "A refusal's own code, for a limit", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 403, description = "caller.person_only; a refusal's own code, for a rule", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 404, description = "not_found.generic", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 422, description = "validation.failed", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 500, description = "server.internal. The release gate's verifier returns type, title, status, code, and errors. Typed problems from this server return type, title, status, code, detail, and exit_code. They include errors when there are field errors.", body = Object, content_type = "application/problem+json"),
        (status = 501, description = "server.feature_unsupported", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 503, description = "server.timeout. The release gate's verifier returns type, title, status, code, and errors. Typed problems from this server return type, title, status, code, detail, and exit_code. They include errors when there are field errors.", body = Object, content_type = "application/problem+json"),
    ),
)]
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
