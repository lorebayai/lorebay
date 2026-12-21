use std::error::Error;
use std::sync::Arc;

use axum::extract::rejection::{PathRejection, QueryRejection};
use axum::extract::{FromRef, Path, Query, State};
use axum::response::{IntoResponse, Response};
use axum::routing::get;
use axum::{Json, Router};
use chrono::{DateTime, TimeDelta, Utc};
use lorebay_auth::{AuthProblem, AuthState, VerifiedCaller};
use lorebay_core::{
    TaskAccessError, TaskError, read_namespace, resolve_live_open, resolve_task_viewer,
    resolve_viewer_scopes,
};
use lorebay_database::is_database_timeout;
use lorebay_http::{
    NOT_FOUND_GENERIC, RouteLimits, apply_limits, malformed, server_internal, server_timeout,
    set_openapi_bearer_auth, validation_failed,
};
use lorebay_problem::{InvalidField, Problem, ProblemDocument};
use lorebay_types::Surface;
use serde::{Deserialize, Serialize};
use typed_builder::TypedBuilder;
use utoipa::openapi::OpenApi as Document;
use utoipa::{OpenApi, ToSchema};
use uuid::Uuid;

use crate::scope_check::LiveScopeCheck;
use crate::{LiveState, LiveViewScope, SWITCHER_LIMIT, StreamPresence, StreamScopes};

#[derive(Clone, Debug, Deserialize, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
struct WatchPath {
    namespace: String,
    #[serde(default)]
    space: Option<String>,
}

#[derive(Clone, Debug, Default, Deserialize, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
struct WatchQuery {
    live_view: Option<String>,
    switcher: Option<String>,
}

#[derive(Clone, Debug, Deserialize, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
struct ViewerPath {
    namespace: String,
    space: String,
    #[serde(default)]
    task: Option<String>,
}

#[derive(Clone, Debug, Default, Deserialize, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
struct ViewerQuery {
    ids: Option<String>,
}

#[derive(Clone, Debug, Serialize, ToSchema, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
struct Viewers {
    #[schema(value_type = Vec<String>)]
    people: Vec<Uuid>,
}

#[derive(Clone, Debug, Serialize, ToSchema, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
struct ViewerItem {
    id: String,
    #[schema(value_type = Vec<String>)]
    people: Vec<Uuid>,
}

#[derive(Clone, Debug, Serialize, ToSchema, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
struct ViewerItems {
    items: Vec<ViewerItem>,
}

#[derive(OpenApi)]
#[openapi(paths(namespace_changes, space_changes, task_viewers, space_viewers))]
struct LiveDocument;

pub fn routes<S>() -> Router<S>
where
    AuthState: FromRef<S>,
    LiveState: FromRef<S>,
    S: Clone + Send + Sync + 'static,
{
    apply_limits(
        Router::new()
            .route("/namespaces/{namespace}/changes", get(namespace_changes))
            .route(
                "/namespaces/{namespace}/spaces/{space}/changes",
                get(space_changes),
            ),
        RouteLimits::builder().build(),
    )
}

pub fn viewer_routes<S>() -> Router<S>
where
    AuthState: FromRef<S>,
    LiveState: FromRef<S>,
    S: Clone + Send + Sync + 'static,
{
    apply_limits(
        Router::new()
            .route(
                "/namespaces/{namespace}/spaces/{space}/tasks/{task}/viewers",
                get(task_viewers),
            )
            .route(
                "/namespaces/{namespace}/spaces/{space}/viewers",
                get(space_viewers),
            ),
        RouteLimits::builder().build(),
    )
}

pub fn openapi() -> Document {
    let mut document = LiveDocument::openapi();
    set_openapi_bearer_auth(&mut document);
    document
}

#[utoipa::path(get, path = "/v1/namespaces/{namespace}/changes", params(("namespace" = String, Path), ("switcher" = Option<String>, Query)), responses((status = 200, content_type = "text/event-stream"),(status = 401, description = "auth.unauthorized, caller.account_deleted, session.ended", body = ProblemDocument, content_type = "application/problem+json"),
(status = 402, description = "A caller policy limit refuses the read", body = ProblemDocument, content_type = "application/problem+json"),
(status = 403, description = "caller.person_only, caller.browser_only, or a caller policy refusal", body = ProblemDocument, content_type = "application/problem+json"),
(status = 404, description = "not_found.generic", body = ProblemDocument, content_type = "application/problem+json"),
(status = 500, description = "server.internal", body = ProblemDocument, content_type = "application/problem+json"),
(status = 501, description = "server.feature_unsupported", body = ProblemDocument, content_type = "application/problem+json"),
(status = 503, description = "server.timeout", body = ProblemDocument, content_type = "application/problem+json")), extensions(("x-internal" = json!(true))))]
async fn namespace_changes(
    State(auth): State<AuthState>,
    State(live): State<LiveState>,
    caller: VerifiedCaller,
    path: Result<Path<WatchPath>, PathRejection>,
    query: Result<Query<WatchQuery>, QueryRejection>,
) -> Result<Response, AuthProblem> {
    let Path(path) = path.map_err(|_| not_found())?;
    let Query(query) = query.map_err(|_| AuthProblem::from(malformed()))?;
    watch(auth, live, caller, path, query).await
}

#[utoipa::path(get, path = "/v1/namespaces/{namespace}/spaces/{space}/changes", params(("namespace" = String, Path), ("space" = String, Path), ("live_view" = Option<String>, Query), ("switcher" = Option<String>, Query)), responses((status = 200, content_type = "text/event-stream"),(status = 401, description = "auth.unauthorized, caller.account_deleted, session.ended", body = ProblemDocument, content_type = "application/problem+json"),
(status = 402, description = "A caller policy limit refuses the read", body = ProblemDocument, content_type = "application/problem+json"),
(status = 403, description = "caller.person_only, caller.browser_only, or a caller policy refusal", body = ProblemDocument, content_type = "application/problem+json"),
(status = 404, description = "not_found.generic", body = ProblemDocument, content_type = "application/problem+json"),
(status = 500, description = "server.internal", body = ProblemDocument, content_type = "application/problem+json"),
(status = 501, description = "server.feature_unsupported", body = ProblemDocument, content_type = "application/problem+json"),
(status = 503, description = "server.timeout", body = ProblemDocument, content_type = "application/problem+json")), extensions(("x-internal" = json!(true))))]
async fn space_changes(
    State(auth): State<AuthState>,
    State(live): State<LiveState>,
    caller: VerifiedCaller,
    path: Result<Path<WatchPath>, PathRejection>,
    query: Result<Query<WatchQuery>, QueryRejection>,
) -> Result<Response, AuthProblem> {
    let Path(path) = path.map_err(|_| not_found())?;
    let Query(query) = query.map_err(|_| AuthProblem::from(malformed()))?;
    watch(auth, live, caller, path, query).await
}

async fn watch(
    auth: AuthState,
    live: LiveState,
    caller: VerifiedCaller,
    path: WatchPath,
    query: WatchQuery,
) -> Result<Response, AuthProblem> {
    caller.person()?;
    let person = caller.web_session(&auth.bases.web)?;
    let core = caller.library_caller();
    let open = resolve_live_open(
        &auth.library,
        &core,
        &path.namespace,
        path.space.as_deref(),
        query.live_view.as_deref(),
    )
    .await
    .map_err(|error| task_problem(error, "open change stream"))?;
    let view = open
        .live_view_id
        .map(|object_id| {
            Ok::<_, AuthProblem>(
                LiveViewScope::builder()
                    .object_id(object_id)
                    .person_id(parse_id(&person.person_id)?)
                    .build(),
            )
        })
        .transpose()?;
    let ends_at = stream_expiry(&auth, person.expires_at);
    let account = parse_id(&person.account_id)?;
    let revisions = lorebay_auth::display_revisions_in(auth.database.connection(), &[account])
        .await
        .map_err(|error| internal(&error, "read display revision"))?;
    let scopes = StreamScopes::builder()
        .account_id(account)
        .initial_display_revision(revisions.get(&account).copied().unwrap_or_default())
        .tenant_id(Some(parse_id(&person.tenant_id)?))
        .space_id(open.space_id)
        .live_view(view)
        .switcher(
            query
                .switcher
                .map(|list| {
                    list.split(',')
                        .take(SWITCHER_LIMIT)
                        .map(|id| Uuid::parse_str(id).unwrap_or_else(|_| Uuid::nil()))
                        .collect::<Vec<_>>()
                })
                .unwrap_or_default(),
        )
        .presence(if live.released.contains(Surface("presence")) {
            StreamPresence::Announced
        } else {
            StreamPresence::Withheld
        })
        .build();
    let check = Arc::new(LiveScopeCheck { auth, caller: core });
    Ok(live
        .hub
        .open(scopes, check, ends_at)
        .into_sse()
        .into_response())
}

#[utoipa::path(get, path = "/v1/namespaces/{namespace}/spaces/{space}/tasks/{task}/viewers", params(("namespace" = String, Path), ("space" = String, Path), ("task" = String, Path)), responses((status = 200, body = Viewers),(status = 401, description = "auth.unauthorized, caller.account_deleted, session.ended", body = ProblemDocument, content_type = "application/problem+json"),
(status = 402, description = "A caller policy limit refuses the read", body = ProblemDocument, content_type = "application/problem+json"),
(status = 403, description = "caller.person_only, caller.browser_only, or a caller policy refusal", body = ProblemDocument, content_type = "application/problem+json"),
(status = 404, description = "not_found.generic", body = ProblemDocument, content_type = "application/problem+json"),
(status = 500, description = "server.internal", body = ProblemDocument, content_type = "application/problem+json"),
(status = 501, description = "server.feature_unsupported", body = ProblemDocument, content_type = "application/problem+json"),
(status = 503, description = "server.timeout", body = ProblemDocument, content_type = "application/problem+json")), extensions(("x-internal" = json!(true))))]
async fn task_viewers(
    State(auth): State<AuthState>,
    State(live): State<LiveState>,
    caller: VerifiedCaller,
    path: Result<Path<ViewerPath>, PathRejection>,
) -> Result<Json<Viewers>, AuthProblem> {
    caller.person()?;
    caller.web_session(&auth.bases.web)?;
    let Path(path) = path.map_err(|_| not_found())?;
    let core = caller.library_caller();
    read_namespace(&auth.library, &core, &path.namespace).await?;
    let task = path.task.as_deref().ok_or_else(not_found)?;
    let id = resolve_task_viewer(&auth.library, &core, &path.space, task)
        .await
        .map_err(|error| task_problem(error, "read task viewers"))?;
    Ok(Json(Viewers {
        people: live.hub.viewers(id),
    }))
}

#[utoipa::path(get, path = "/v1/namespaces/{namespace}/spaces/{space}/viewers", params(("namespace" = String, Path), ("space" = String, Path), ("ids" = Option<String>, Query)), responses((status = 200, body = ViewerItems),(status = 422, description = "validation.failed", body = ProblemDocument, content_type = "application/problem+json"),(status = 401, description = "auth.unauthorized, caller.account_deleted, session.ended", body = ProblemDocument, content_type = "application/problem+json"),
(status = 402, description = "A caller policy limit refuses the read", body = ProblemDocument, content_type = "application/problem+json"),
(status = 403, description = "caller.person_only, caller.browser_only, or a caller policy refusal", body = ProblemDocument, content_type = "application/problem+json"),
(status = 404, description = "not_found.generic", body = ProblemDocument, content_type = "application/problem+json"),
(status = 500, description = "server.internal", body = ProblemDocument, content_type = "application/problem+json"),
(status = 501, description = "server.feature_unsupported", body = ProblemDocument, content_type = "application/problem+json"),
(status = 503, description = "server.timeout", body = ProblemDocument, content_type = "application/problem+json")), extensions(("x-internal" = json!(true))))]
async fn space_viewers(
    State(auth): State<AuthState>,
    State(live): State<LiveState>,
    caller: VerifiedCaller,
    path: Result<Path<ViewerPath>, PathRejection>,
    query: Result<Query<ViewerQuery>, QueryRejection>,
) -> Result<Json<ViewerItems>, AuthProblem> {
    caller.person()?;
    caller.web_session(&auth.bases.web)?;
    let Path(path) = path.map_err(|_| not_found())?;
    let Query(query) = query.map_err(|_| AuthProblem::from(malformed()))?;
    let core = caller.library_caller();
    read_namespace(&auth.library, &core, &path.namespace).await?;
    let ids = query
        .ids
        .filter(|ids| !ids.is_empty())
        .map(|ids| ids.split(',').map(str::to_owned).collect::<Vec<_>>())
        .unwrap_or_default();
    if ids.is_empty() || ids.len() > MAX_VIEWER_IDS {
        return Err(validation_failed(vec![
            InvalidField::builder()
                .field("ids")
                .code("invalid")
                .detail("Supply 1 to 20 task IDs.")
                .build(),
        ])
        .into());
    }
    let ids = resolve_viewer_scopes(&auth.library, &core, &path.space, &ids)
        .await
        .map_err(|error| task_problem(error, "read space viewers"))?;
    Ok(Json(ViewerItems {
        items: ids
            .into_iter()
            .map(|(id, scope)| ViewerItem {
                id,
                people: live.hub.viewers(scope),
            })
            .collect(),
    }))
}

const MAX_VIEWER_IDS: usize = 20;

fn parse_id(id: &str) -> Result<Uuid, AuthProblem> {
    Uuid::parse_str(id).map_err(|_| server_internal().into())
}

fn not_found() -> AuthProblem {
    Problem::builder()
        .code(NOT_FOUND_GENERIC)
        .detail("Not found.")
        .build()
        .into()
}

fn task_problem(error: TaskError, operation: &'static str) -> AuthProblem {
    match error {
        TaskError::Caller(error) => error.into(),
        TaskError::NotFound | TaskError::Access(TaskAccessError::NotFound) => not_found(),
        TaskError::Access(TaskAccessError::Space(error)) => error
            .problem()
            .map_or_else(|| internal(&error, operation), AuthProblem::from),
        error => internal(&error, operation),
    }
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

fn stream_expiry(auth: &AuthState, expires_at: Option<DateTime<Utc>>) -> DateTime<Utc> {
    let now = DateTime::<Utc>::from(auth.clock.now());
    let expires_at = expires_at
        .unwrap_or(now + TimeDelta::seconds(auth.config.access_token_lifetime_seconds as i64));
    Utc::now() + (expires_at - now)
}
