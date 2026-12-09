use axum::extract::rejection::{PathRejection, QueryRejection};
use axum::extract::{Path, Query, State};
use lorebay_http::{Envelope, ListQuery, Meta};
use lorebay_problem::FieldError;
use serde::Serialize;
use typed_builder::TypedBuilder;

use crate::AuthState;
use crate::domain::agents::{self, Agent, AgentError};
use crate::domain::caller::VerifiedCaller;
use crate::pagination::invalid_query;
use crate::{AuthError, list_options};

#[derive(Clone, Debug, Serialize, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct AgentResponse {
    name: String,
    client_id: String,
    created_at: i64,
}

impl From<Agent> for AgentResponse {
    fn from(agent: Agent) -> Self {
        Self::builder()
            .name(agent.name)
            .client_id(agent.client_id)
            .created_at(agent.created_at)
            .build()
    }
}

impl From<AgentError> for AuthError {
    fn from(error: AgentError) -> Self {
        match error {
            AgentError::AccountDeleted => Self::AccountDeleted,
            AgentError::Tenant(error) => error.into(),
            AgentError::Caller(error) => error.into(),
            AgentError::InvalidCursor => invalid_query("cursor"),
            AgentError::NotFound(name) => Self::AgentNotFound(vec![
                FieldError::builder()
                    .field("name")
                    .code("not_found")
                    .message(format!(
                        "No agent named '{name}'. Run `lorebay agent list` to see your agents."
                    ))
                    .build(),
            ]),
            error @ AgentError::Database(_) => Self::internal(&error, "agent operation failed"),
        }
    }
}

pub(crate) async fn list(
    State(state): State<AuthState>,
    caller: VerifiedCaller,
    query: Result<Query<ListQuery>, QueryRejection>,
) -> Result<Envelope<Vec<AgentResponse>>, AuthError> {
    let Query(query) = query.map_err(|_| invalid_query("query"))?;
    let page = agents::list(state.database.connection(), &caller, list_options(query)?).await?;
    Ok(Envelope::builder()
        .data(
            page.items
                .into_iter()
                .map(AgentResponse::from)
                .collect::<Vec<_>>(),
        )
        .meta(Meta::builder().next_cursor(page.next_cursor).build())
        .build())
}

pub(crate) async fn revoke(
    State(state): State<AuthState>,
    caller: VerifiedCaller,
    name: Result<Path<String>, PathRejection>,
) -> Result<Envelope<()>, AuthError> {
    let Path(name) = name.map_err(invalid_name_path)?;
    agents::revoke(&state.database, &caller, &name).await?;
    Ok(Envelope::builder().data(()).build())
}

fn invalid_name_path(_error: PathRejection) -> AuthError {
    AuthError::InvalidPath(vec![
        FieldError::builder()
            .field("name")
            .code("invalid")
            .message("Expected a valid UTF-8 agent name.")
            .build(),
    ])
}
