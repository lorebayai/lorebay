use std::error::Error;

use axum::Json;
use axum::extract::rejection::PathRejection;
use axum::extract::{Path, State};
use lorebay_core::{
    CallerError, PageOptions, PersonError, Refusal, RefusalKind, TenantError, read_namespace,
};
use lorebay_database::is_database_timeout;
use lorebay_http::{
    NOT_FOUND_GENERIC, Page, PageQuery, ProblemResponse, invalid_cursor, invalid_limit,
    server_internal, server_timeout,
};
use lorebay_problem::{ErrorCode, Problem};
use serde::Serialize;
use typed_builder::TypedBuilder;

use crate::AuthState;
use crate::domain::caller::VerifiedCaller;
use crate::domain::list_users;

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

pub(super) const CALLER_PERSON_ONLY: ErrorCode = ErrorCode {
    code: "caller.person_only",
    status: 403,
    title: "People only",
    exit_code: 1,
};

pub(super) fn not_found() -> ProblemResponse {
    Problem::builder()
        .code(NOT_FOUND_GENERIC)
        .detail("It doesn't exist or you don't have access.")
        .build()
        .into()
}

pub(super) fn tenant_problem(error: TenantError) -> ProblemResponse {
    match error {
        TenantError::NotFound => not_found(),
        TenantError::Caller(CallerError::Refused(refusal)) => refused(refusal),
        error => internal(&error, "people namespace lookup"),
    }
}

pub(super) fn person_only() -> ProblemResponse {
    Problem::builder()
        .code(CALLER_PERSON_ONLY)
        .detail(CallerError::PersonRequired.to_string())
        .build()
        .into()
}

pub(super) fn person_problem(error: PersonError) -> ProblemResponse {
    match error {
        PersonError::Caller(CallerError::PersonRequired) => person_only(),
        PersonError::Caller(CallerError::Refused(refusal)) => refused(refusal),
        PersonError::Tenant(TenantError::NotFound) => not_found(),
        PersonError::InvalidCursor => invalid_cursor(),
        PersonError::InvalidPageSize(_) => invalid_limit(),
        error => internal(&error, "people list"),
    }
}

pub(super) fn internal(error: &(dyn Error + 'static), operation: &'static str) -> ProblemResponse {
    if is_database_timeout(error) {
        tracing::warn!(%error, "{operation} timed out");
        server_timeout().into()
    } else {
        tracing::error!(%error, "{operation} failed");
        server_internal().into()
    }
}

pub(super) fn refused(refusal: Refusal) -> ProblemResponse {
    let (status, title) = match refusal.kind {
        RefusalKind::Limit => (402, "Limit reached"),
        RefusalKind::Rule => (403, "Not allowed"),
    };
    Problem::builder()
        .code(ErrorCode {
            code: refusal.code,
            status,
            title,
            exit_code: 1,
        })
        .detail(refusal.sentence)
        .build()
        .into()
}
