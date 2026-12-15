use std::collections::HashSet;
use std::error::Error;

use axum::extract::rejection::PathRejection;
use axum::extract::{FromRef, Path, State};
use axum::routing::get;
use axum::{Json, Router};
use lorebay_auth::{AuthProblem, AuthState, VerifiedCaller};
use lorebay_core::{
    MAX_PAGE_SIZE, PageOptions, SpaceError, TenantError, list_spaces, read_namespace,
};
use lorebay_database::is_database_timeout;
use lorebay_http::{server_internal, server_timeout};
use lorebay_problem::ProblemDocument;
use serde::Serialize;
use typed_builder::TypedBuilder;
use utoipa::ToSchema;
use uuid::Uuid;

use crate::{NotificationsState, unread_count};

pub fn inbox_routes<S>() -> Router<S>
where
    NotificationsState: FromRef<S>,
    AuthState: FromRef<S>,
    S: Clone + Send + Sync + 'static,
{
    Router::new().route("/namespaces/{namespace}/inbox/counts", get(counts))
}

pub fn routes<S>() -> Router<S>
where
    NotificationsState: FromRef<S>,
    S: Clone + Send + Sync + 'static,
{
    // TODO(#597): serve the Inbox, notification and preference routes.
    Router::new()
}

#[derive(Clone, Debug, Serialize, ToSchema, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct CountsResponse {
    unread: u64,
}

#[utoipa::path(get, path = "/v1/namespaces/{namespace}/inbox/counts", operation_id = "get_inbox_counts",
    params(("namespace" = String, Path)),
    extensions(("x-internal" = json!(true))),
    responses(
        (status = 200, description = "Unread updates visible to the caller", body = CountsResponse),
        (status = 401, description = "auth.unauthorized, caller.account_deleted, session.ended", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 402, description = "A caller policy limit refuses the read", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 403, description = "caller.person_only, caller.browser_only, or a caller policy refusal", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 404, description = "not_found.generic", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 500, description = "server.internal", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 501, description = "server.feature_unsupported", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 503, description = "server.timeout", body = ProblemDocument, content_type = "application/problem+json")
    )
)]
pub(crate) async fn counts(
    State(auth): State<AuthState>,
    caller: VerifiedCaller,
    path: Result<Path<String>, PathRejection>,
) -> Result<Json<CountsResponse>, AuthProblem> {
    caller.person()?;
    caller.web_session(&auth.bases.web)?;
    let Path(namespace) = path.map_err(|_| AuthProblem::from(TenantError::NotFound))?;
    let library_caller = caller.library_caller();
    let namespace = read_namespace(&auth.library, &library_caller, &namespace).await?;
    let mut visible = HashSet::new();
    let mut cursor = None;
    loop {
        let page = list_spaces(
            &auth.library,
            &library_caller,
            PageOptions::builder()
                .page_size(MAX_PAGE_SIZE)
                .cursor(cursor)
                .build(),
            None,
        )
        .await
        .map_err(|error| match error {
            SpaceError::Tenant(error) => AuthProblem::from(error),
            SpaceError::Caller(error) => AuthProblem::from(error),
            error => internal(&error, "list Inbox spaces"),
        })?;
        for space in page.items {
            visible.insert(
                Uuid::parse_str(&space.id).map_err(|error| internal(&error, "read space ID"))?,
            );
        }
        cursor = page.next_cursor;
        if cursor.is_none() {
            break;
        }
    }
    let account = Uuid::parse_str(caller.account_id())
        .map_err(|error| internal(&error, "read account ID"))?;
    let tenant =
        Uuid::parse_str(&namespace.id).map_err(|error| internal(&error, "read namespace ID"))?;
    let unread = unread_count(auth.database.connection(), account, tenant, &visible)
        .await
        .map_err(|error| internal(&error, "count unread updates"))?;
    Ok(Json(CountsResponse { unread }))
}

fn internal(error: &(dyn Error + 'static), operation: &'static str) -> AuthProblem {
    if is_database_timeout(error) {
        tracing::warn!(%error, "{operation} timed out");
        server_timeout().into()
    } else {
        tracing::error!(%error, "{operation} failed");
        server_internal().into()
    }
}
