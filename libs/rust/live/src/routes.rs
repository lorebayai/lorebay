use std::error::Error;
use std::sync::Arc;
use std::time::Duration;

use axum::extract::rejection::{PathRejection, QueryRejection};
use axum::extract::{FromRef, Path, Query, State};
use axum::http::Uri;
use axum::response::{IntoResponse, Response};
use axum::routing::get;
use axum::{Json, Router};
use chrono::{DateTime, TimeDelta, Utc};
use lorebay_auth::{AuthProblem, AuthState, VerifiedCaller};
use lorebay_core::{
    SpaceAccessError, SpaceRole, TaskAccessError, TaskError, TaskViewer, TenantError,
    resolve_live_open, resolve_task_viewer, resolve_viewer_scopes_in_namespace,
};
use lorebay_database::is_database_timeout;
use lorebay_http::{
    RouteLimits, apply_limits, malformed, server_internal, server_timeout, set_openapi_bearer_auth,
    validation_failed,
};
use lorebay_problem::{InvalidField, ProblemDocument};
use lorebay_types::Surface;
use percent_encoding::percent_decode_str;
use serde::{Deserialize, Serialize};
use tokio::time::Instant;
use typed_builder::TypedBuilder;
use utoipa::openapi::OpenApi as Document;
use utoipa::{OpenApi, ToSchema};
use uuid::Uuid;

use crate::scope_check::LiveScopeCheck;
use crate::{LiveState, LiveViewScope, StreamPresence, StreamScopes};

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
    read_ms_ago: Option<u32>,
}

#[derive(Clone, Debug, Deserialize, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
struct ViewerPath {
    namespace: String,
    space: String,
    #[serde(default)]
    task: Option<String>,
}

#[derive(Clone, Debug, Serialize, ToSchema, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
struct TaskViewers {
    people: Vec<PersonViewing>,
}

#[derive(Clone, Debug, Serialize, ToSchema, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
struct PersonViewing {
    #[schema(value_type = String)]
    id: Uuid,
    username: String,
    name: String,
    #[schema(value_type = String)]
    role: SpaceRole,
}

impl From<TaskViewer> for PersonViewing {
    fn from(viewer: TaskViewer) -> Self {
        Self::builder()
            .id(viewer.id)
            .username(viewer.username)
            .name(viewer.name)
            .role(viewer.role)
            .build()
    }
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

#[utoipa::path(get, path = "/v1/namespaces/{namespace}/changes", params(("namespace" = String, Path, description = "The namespace's slug or ID"), ("switcher" = Option<String>, Query), ("read_ms_ago" = Option<u32>, Query)), responses((status = 200, content_type = "text/event-stream"),(status = 400, description = "validation.malformed", body = ProblemDocument, content_type = "application/problem+json"),(status = 401, description = "auth.unauthorized, caller.account_deleted, caller.account_stopped, session.ended", body = ProblemDocument, content_type = "application/problem+json"),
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

#[utoipa::path(get, path = "/v1/namespaces/{namespace}/spaces/{space}/changes", params(("namespace" = String, Path, description = "The namespace's slug or ID"), ("space" = String, Path), ("live_view" = Option<String>, Query), ("switcher" = Option<String>, Query), ("read_ms_ago" = Option<u32>, Query)), responses((status = 200, content_type = "text/event-stream"),(status = 400, description = "validation.malformed", body = ProblemDocument, content_type = "application/problem+json"),(status = 401, description = "auth.unauthorized, caller.account_deleted, caller.account_stopped, session.ended", body = ProblemDocument, content_type = "application/problem+json"),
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
    let arrived = Instant::now();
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
        .switcher(switcher_ids(
            query.switcher.as_deref(),
            live.hub.spaces_followed(),
        ))
        // Resolving the page took time that the browser's number leaves out.
        .read_age(
            query
                .read_ms_ago
                .map(|ms| Duration::from_millis(ms.into()) + arrived.elapsed()),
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

#[utoipa::path(get, path = "/v1/namespaces/{namespace}/spaces/{space}/tasks/{task}/viewers", params(("namespace" = String, Path, description = "The namespace's slug or ID"), ("space" = String, Path), ("task" = String, Path)), responses((status = 200, body = TaskViewers),(status = 401, description = "auth.unauthorized, caller.account_deleted, caller.account_stopped, session.ended", body = ProblemDocument, content_type = "application/problem+json"),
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
) -> Result<Json<TaskViewers>, AuthProblem> {
    caller.person()?;
    caller.web_session(&auth.bases.web)?;
    let Path(path) = path.map_err(|_| not_found())?;
    let core = caller.library_caller();
    let task = path.task.as_deref().ok_or_else(not_found)?;
    let scope = (path.namespace.as_str(), path.space.as_str());
    let (_, people) =
        resolve_task_viewer(&auth.library, &core, scope, task, |id| live.hub.viewers(id))
            .await
            .map_err(|error| task_problem(error, "read task viewers"))?;
    let people = people
        .into_iter()
        .map(PersonViewing::from)
        .collect::<Vec<_>>();
    Ok(Json(TaskViewers { people }))
}

#[utoipa::path(get, path = "/v1/namespaces/{namespace}/spaces/{space}/viewers", params(("namespace" = String, Path, description = "The namespace's slug or ID"), ("space" = String, Path), ("ids" = String, Query)), responses((status = 200, body = ViewerItems),(status = 400, description = "validation.malformed", body = ProblemDocument, content_type = "application/problem+json"),(status = 422, description = "validation.failed", body = ProblemDocument, content_type = "application/problem+json"),(status = 401, description = "auth.unauthorized, caller.account_deleted, caller.account_stopped, session.ended", body = ProblemDocument, content_type = "application/problem+json"),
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
    uri: Uri,
) -> Result<Json<ViewerItems>, AuthProblem> {
    caller.person()?;
    caller.web_session(&auth.bases.web)?;
    let Path(path) = path.map_err(|_| not_found())?;
    let core = caller.library_caller();
    let raw_ids = viewer_ids(&uri);
    let ids = resolve_viewer_scopes_in_namespace(
        &auth.library,
        &core,
        &path.namespace,
        &path.space,
        raw_ids.as_deref(),
    )
    .await
    .map_err(|error| task_problem(error, "read space viewers"))?
    .ok_or_else(|| AuthProblem::from(malformed()))?;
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

fn viewer_ids(uri: &Uri) -> Option<String> {
    let raw = uri.query().unwrap_or_default();
    // Form decoding accepts invalid escapes and replaces invalid UTF-8.
    if raw.split('%').skip(1).any(|part| {
        !part
            .as_bytes()
            .get(..2)
            .is_some_and(|escape| escape.iter().all(u8::is_ascii_hexdigit))
    }) || percent_decode_str(raw).decode_utf8().is_err()
    {
        return None;
    }
    let Query(pairs) = Query::<Vec<(String, String)>>::try_from_uri(uri).ok()?;
    let mut ids = pairs
        .into_iter()
        .filter_map(|(name, value)| (name == "ids").then_some(value));
    let first = ids.next().unwrap_or_default();
    Some(if ids.next().is_some() {
        String::new()
    } else {
        first
    })
}

fn switcher_ids(list: Option<&str>, spaces_followed: usize) -> Vec<Uuid> {
    list.into_iter()
        .flat_map(|list| list.split(','))
        .take(spaces_followed)
        .map(|id| Uuid::parse_str(id).unwrap_or_else(|_| Uuid::nil()))
        .collect()
}

fn parse_id(id: &str) -> Result<Uuid, AuthProblem> {
    Uuid::parse_str(id).map_err(|_| server_internal().into())
}

fn not_found() -> AuthProblem {
    TenantError::NotFound.into()
}

fn task_problem(error: TaskError, operation: &'static str) -> AuthProblem {
    match error {
        TaskError::Caller(error) => error.into(),
        TaskError::NotFound | TaskError::Access(TaskAccessError::NotFound) => not_found(),
        TaskError::Access(TaskAccessError::Space(
            SpaceAccessError::NotFound
            | SpaceAccessError::PermissionRequired
            | SpaceAccessError::ViewerOnly { .. }
            | SpaceAccessError::Tenant(TenantError::NotFound),
        )) => not_found(),
        TaskError::Access(TaskAccessError::Space(error)) => error
            .problem()
            .map_or_else(|| internal(&error, operation), AuthProblem::from),
        TaskError::Validation {
            field,
            code,
            detail,
        } => validation_failed(vec![
            InvalidField::builder()
                .field(field)
                .code(code)
                .detail(detail)
                .build(),
        ])
        .into(),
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
        .unwrap_or(now + TimeDelta::seconds(auth.settings.access_token_lifetime.as_secs() as i64));
    Utc::now() + (expires_at - now)
}
