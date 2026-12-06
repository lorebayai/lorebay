use axum::extract::rejection::QueryRejection;
use axum::extract::{Query, State};
use axum::http::StatusCode;
use lorebay_core::{PersonError, TenantError};
use lorebay_http::{Envelope, ListQuery, Meta};
use serde::Serialize;
use typed_builder::TypedBuilder;

use crate::AuthState;
use crate::domain::caller::VerifiedCaller;
use crate::domain::list_users;
use crate::pagination::invalid_query;
use crate::{AuthError, list_options};

#[derive(Clone, Debug, Serialize, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct UserResponse {
    username: String,
}

impl From<PersonError> for AuthError {
    fn from(error: PersonError) -> Self {
        match error {
            PersonError::Caller(error) => error.into(),
            PersonError::Tenant(TenantError::NotFound) => Self::Library {
                code: "not_found.generic",
                message: "Not found".into(),
                status: StatusCode::NOT_FOUND,
            },
            PersonError::InvalidCursor => invalid_query("cursor"),
            PersonError::InvalidPageSize(_) => invalid_query("page_size"),
            error => Self::internal(&error, "user list failed"),
        }
    }
}

pub(crate) async fn list(
    State(state): State<AuthState>,
    caller: VerifiedCaller,
    query: Result<Query<ListQuery>, QueryRejection>,
) -> Result<Envelope<Vec<UserResponse>>, AuthError> {
    let Query(query) = query.map_err(|_| invalid_query("query"))?;
    let page = list_users(&state.library, &caller, list_options(query)?).await?;
    Ok(Envelope::builder()
        .data(
            page.items
                .into_iter()
                .map(|username| UserResponse::builder().username(username).build())
                .collect::<Vec<_>>(),
        )
        .meta(Meta::builder().next_cursor(page.next_cursor).build())
        .build())
}
