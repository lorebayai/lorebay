use axum::extract::rejection::QueryRejection;
use axum::extract::{Query, State};
use lorebay_core::PersonError;
use lorebay_http::{Envelope, ListQuery, Meta};
use serde::Serialize;
use typed_builder::TypedBuilder;

use crate::api::{ApiError, invalid_query, page_options};
use crate::domain::caller::VerifiedCaller;
use crate::domain::list_users;
use crate::server::ServerState;

#[derive(Clone, Debug, Serialize, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct UserResponse {
    username: String,
}

impl From<PersonError> for ApiError {
    fn from(error: PersonError) -> Self {
        match error {
            PersonError::Caller(error) => error.into(),
            PersonError::InvalidCursor => invalid_query("cursor"),
            PersonError::InvalidPageSize(_) => invalid_query("page_size"),
            error => {
                tracing::error!(%error, "user list failed");
                Self::Internal
            }
        }
    }
}

pub(crate) async fn list(
    State(state): State<ServerState>,
    caller: VerifiedCaller,
    query: Result<Query<ListQuery>, QueryRejection>,
) -> Result<Envelope<Vec<UserResponse>>, ApiError> {
    let Query(query) = query.map_err(|_| invalid_query("query"))?;
    let page = list_users(&state.library, &caller, page_options(query)?).await?;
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
