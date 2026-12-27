use axum::body::Body;
use axum::extract::rejection::{PathRejection, QueryRejection};
use axum::extract::{
    Extension, FromRef, FromRequestParts, OriginalUri, Path, Query, Request, State,
};
use axum::http::header::AUTHORIZATION;
use axum::http::{Extensions, Method};
use axum::response::{IntoResponse, Response};
use axum::routing::{any, get, patch, post};
use axum::{Json, Router};
use lorebay_auth::{AuthProblem, AuthState, PersonAccount, VerifiedCaller, no_store_headers};
use lorebay_core::{
    SpaceAccessError, SpaceError, TenantError, decode_task_id, inbox_scope,
    resolve_caller_namespace,
};
use lorebay_http::{
    HttpLimits, IdempotencyCaller, IdempotencyKey, KeyedWrite, NOT_FOUND_GENERIC, PageQuery,
    PageSizes, ProblemResponse, RequestDigest, RequestLanguage, RouteCall, WriteResult,
    idempotency_layer, malformed, method_not_allowed, validation_failed,
};
use lorebay_messages::{Message, Value as MessageValue, message};
use lorebay_problem::{InvalidField, Problem, ProblemDocument};
use serde::Serialize;
use serde_json::{Map, Value};
use tower::ServiceExt;
use typed_builder::TypedBuilder;
use utoipa::{IntoParams, ToSchema};
use uuid::Uuid;

use crate::inbox::{
    InboxListOptions, InboxMarkError, InboxMarkTarget, InboxOrder, InboxPageResponse,
    InboxReadError, InboxUpdateResponse, MarkInboxCall, inbox_counts, list_inbox_page,
    mark_inbox_read as mark_inbox_updates, parse_inbox_code, show_inbox_update,
};
use crate::settings::{
    ChangeNotificationSettingsRequest, NotificationSettingsResponse, UnsubscribeResponse,
    UnsubscribeTokenRequest, change_settings_keyed, field_problem, internal,
    not_found_generic_message, parse_signed_change, parse_unsubscribe_body, read_json_map,
    read_settings, require_email_support, settings_problem, unsubscribe_with_token,
};
use crate::{KindGroup, NotificationsState, messages};

pub fn inbox_routes<S>() -> Router<S>
where
    NotificationsState: FromRef<S>,
    AuthState: FromRef<S>,
    S: Clone + Send + Sync + 'static,
{
    Router::new()
        .route("/namespaces/{namespace}/inbox/counts", get(counts))
        .merge(
            Router::new()
                .route(
                    "/namespaces/{namespace}/inbox/mark-read",
                    post(mark_inbox_read),
                )
                .layer(idempotency_layer()),
        )
}

/// Notification settings and signed-out category unsubscribe routes.
pub fn settings_routes<S>() -> Router<S>
where
    NotificationsState: FromRef<S>,
    AuthState: FromRef<S>,
    S: Clone + Send + Sync + 'static,
{
    Router::new().route("/me/notification-settings", any(notification_settings))
}

pub fn routes<S>() -> Router<S>
where
    NotificationsState: FromRef<S>,
    AuthState: FromRef<S>,
    S: Clone + Send + Sync + 'static,
{
    Router::new()
        .route("/namespaces/{namespace}/inbox", get(list))
        .route("/namespaces/{namespace}/inbox/{update}", get(show))
}

#[derive(ToSchema)]
#[serde(untagged)]
#[expect(
    dead_code,
    reason = "documents both modes of PATCH /v1/me/notification-settings in OpenAPI"
)]
pub(crate) enum PatchNotificationSettingsBody {
    Signed(ChangeNotificationSettingsRequest),
    Unsubscribe(UnsubscribeTokenRequest),
}

#[derive(ToSchema)]
#[serde(untagged)]
#[expect(
    dead_code,
    reason = "documents both answers of PATCH /v1/me/notification-settings in OpenAPI"
)]
pub(crate) enum PatchNotificationSettingsResult {
    Signed(WriteResult<NotificationSettingsResponse>),
    Unsubscribe(WriteResult<UnsubscribeResponse>),
}

#[derive(Clone, Debug, Serialize, ToSchema, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct CountsResponse {
    /// The tasks New for you holds.
    new_work: u64,
    unread: u64,
}

#[derive(ToSchema)]
#[serde(untagged)]
#[expect(
    dead_code,
    reason = "documents both modes of POST /v1/namespaces/{namespace}/inbox/mark-read in OpenAPI"
)]
pub(crate) enum MarkInboxReadRequest {
    Single(MarkInboxUpdateRequest),
    Task(MarkInboxTaskRequest),
    Through(MarkInboxThroughRequest),
}

#[derive(Clone, Debug, ToSchema, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
#[expect(dead_code, reason = "OpenAPI request body schema")]
pub(crate) struct MarkInboxUpdateRequest {
    read: bool,
    update: String,
}

#[derive(Clone, Debug, ToSchema, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
#[expect(dead_code, reason = "OpenAPI request body schema")]
pub(crate) struct MarkInboxTaskRequest {
    /// A task's ID: marks read the updates for results delivered on it.
    task: String,
}

#[derive(Clone, Debug, ToSchema, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
#[expect(dead_code, reason = "OpenAPI request body schema")]
pub(crate) struct MarkInboxThroughRequest {
    through: String,
}

#[derive(Clone, Copy, Debug, Serialize, ToSchema, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct MarkInboxReadResponse {
    marked: usize,
}

#[utoipa::path(
    get,
    path = "/v1/me/notification-settings",
    operation_id = "get_notification_settings",
    responses(
        (status = 200, body = NotificationSettingsResponse),
        (status = 401, description = "auth.unauthorized; caller.account_deleted; caller.account_stopped; cli_sign_in.ended; session.ended", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 403, description = "caller.person_only", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 404, description = "not_found.generic", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 500, description = "server.internal", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 501, description = "server.feature_unsupported", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 503, description = "server.timeout", body = ProblemDocument, content_type = "application/problem+json"),
    ),
)]
pub(crate) async fn get_notification_settings(
    state: &NotificationsState,
    account_id: Uuid,
) -> Result<Response, AuthProblem> {
    let settings = read_settings(state, account_id)
        .await
        .map_err(settings_problem)?;
    Ok((no_store_headers(), Json(settings)).into_response())
}

#[utoipa::path(
    patch,
    path = "/v1/me/notification-settings",
    operation_id = "change_notification_settings",
    security((), ("bearer" = [])),
    request_body(
        content = inline(PatchNotificationSettingsBody),
        description = "Send signed notification settings fields with a bearer token, or send only unsubscribe_token without Authorization.",
    ),
    responses(
        (status = 200, body = inline(PatchNotificationSettingsResult)),
        (status = 400, description = "validation.malformed", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 401, description = "auth.unauthorized; caller.account_deleted; caller.account_stopped; cli_sign_in.ended; session.ended", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 402, description = "Host Entitlements refusal", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 403, description = "caller.person_only; Host caller policy refusal", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 404, description = "not_found.generic", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 413, description = "validation.payload_too_large", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 415, description = "validation.unsupported_media_type", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 422, description = "validation.failed; notifications.unsubscribe_token_invalid; idempotency.key_reused; idempotency.key_expired", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 500, description = "server.internal", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 501, description = "server.feature_unsupported", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 503, description = "server.timeout; idempotency.in_progress", body = ProblemDocument, content_type = "application/problem+json", headers(("Retry-After" = u64, description = "Seconds before retrying"))),
    ),
)]
pub(crate) async fn change_notification_settings(
    State(state): State<NotificationsState>,
    State(auth): State<AuthState>,
    mut request: Request,
) -> Result<Response, AuthProblem> {
    let caller = match request.extensions_mut().remove::<PersonAccount>() {
        Some(caller) => Some(caller),
        None if request.headers().contains_key(AUTHORIZATION) => {
            let (mut parts, body) = request.into_parts();
            let caller = PersonAccount::from_request_parts(&mut parts, &auth).await?;
            request = Request::from_parts(parts, body);
            Some(caller)
        }
        None => None,
    };
    require_email_support(&state)?;
    if let Some(caller) = caller {
        let key = request.extensions().get::<IdempotencyKey>().copied();
        let body = read_json_map(request).await?;
        let change = parse_signed_change(&body)?;
        let settings = change_settings_keyed(&state, &caller, &change, key)
            .await
            .map_err(settings_problem)?;
        return Ok((no_store_headers(), Json(WriteResult::done(settings))).into_response());
    }
    let body = read_json_map(request).await?;
    let token = parse_unsubscribe_body(&body)?;
    let category = unsubscribe_with_token(&state, &token)
        .await
        .map_err(settings_problem)?;
    Ok((
        no_store_headers(),
        Json(WriteResult::done(
            UnsubscribeResponse::builder().category(category).build(),
        )),
    )
        .into_response())
}

#[derive(Clone, Debug, IntoParams)]
#[into_params(parameter_in = Query)]
#[expect(
    dead_code,
    reason = "Used by utoipa::IntoParams to document Inbox list query parameters"
)]
pub(crate) struct InboxListQueryParams {
    /// Start strictly after this item position or update code (`up_...`).
    after: Option<String>,
    /// Filter to updates about one agent UUID.
    agent: Option<String>,
    /// Filter to one Inbox group: `requests`, `results_and_tasks`, `goals`, `people_and_spaces`, or `security`.
    kind: Option<String>,
    /// `true` lists New for you: each Done task's newest unread delivered result, one a task, unless its review waits on the caller. Browser session only.
    new_work: Option<bool>,
    /// Sort order (`newest` or `oldest`).
    order: Option<String>,
    /// Filter to one space by ID, current slug, or retained slug.
    space: Option<String>,
    /// Filter to unread updates (`true` or `false`). Browser session only.
    unread: Option<bool>,
}

#[utoipa::path(get, path = "/v1/namespaces/{namespace}/inbox", operation_id = "list_inbox",
    params(("namespace" = String, Path, description = "The namespace's slug or ID"), PageQuery, InboxListQueryParams),
    responses(
        (status = 200, description = "Inbox updates visible to the caller", body = InboxPageResponse),
        (status = 400, description = "validation.malformed", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 401, description = "auth.unauthorized, caller.account_deleted, caller.account_stopped, cli_sign_in.ended, session.ended", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 402, description = "A caller policy limit refuses the read", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 403, description = "caller.browser_only, or a caller policy refusal", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 404, description = "not_found.generic", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 422, description = "validation.failed", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 500, description = "server.internal", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 501, description = "server.feature_unsupported", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 503, description = "server.timeout", body = ProblemDocument, content_type = "application/problem+json")
    )
)]
pub(crate) async fn list(
    State(state): State<NotificationsState>,
    State(auth): State<AuthState>,
    (caller, language): (VerifiedCaller, Option<Extension<RequestLanguage>>),
    path: Result<Path<String>, PathRejection>,
    (query, extensions): ListQuery,
) -> Result<Response, AuthProblem> {
    let Query(pairs) = query.map_err(|_| malformed())?;
    caller.person()?;
    if pairs
        .iter()
        .any(|(name, _)| name == "new_work" || name == "unread")
    {
        caller.web_session(&auth.bases.web)?;
    }
    let Path(namespace) = path.map_err(|_| AuthProblem::from(TenantError::NotFound))?;
    let library_caller = caller.library_caller();
    let scope = inbox_scope(&auth.library, &library_caller, &namespace, "list_inbox")
        .await
        .map_err(scope_problem)?;
    let parsed = parse_list_query(pairs, HttpLimits::of(&extensions).pages)?;
    if library_caller.token_space().is_some()
        && let Some(space) = parsed.space.as_deref()
    {
        lorebay_core::read_space(&auth.library, &library_caller, space)
            .await
            .map_err(|error| match error {
                SpaceError::Caller(error) => error.into(),
                SpaceError::Access(error) => scope_problem(error),
                error => internal(&error, "read Inbox space"),
            })?;
    }

    let space = parsed
        .space
        .as_deref()
        .map(|raw| {
            scope
                .resolve_space(raw)
                .ok_or_else(|| AuthProblem::from(TenantError::NotFound))
        })
        .transpose()?;
    let account_id = Uuid::parse_str(caller.account_id())
        .map_err(|error| internal(&error, "read account ID"))?;
    let include_read = caller.web_session(&auth.bases.web).is_ok();
    let options = InboxListOptions {
        account_id,
        after: parsed.after,
        agent: parsed.agent,
        cursor: parsed.cursor,
        include_read,
        kind: parsed.kind,
        limit: parsed.limit,
        locale: asked(language).locale(),
        new_work: parsed.new_work,
        order: parsed.order,
        space,
        unread: parsed.unread,
    };
    let page = list_inbox_page(&state, &scope, &options, &library_caller)
        .await
        .map_err(|error| inbox_problem(error, "list Inbox updates"))?;
    Ok(worded_answer(asked(language), page))
}

#[utoipa::path(get, path = "/v1/namespaces/{namespace}/inbox/{update}", operation_id = "get_inbox_update",
    params(("namespace" = String, Path, description = "The namespace's slug or ID"), ("update" = String, Path)),
    responses(
        (status = 200, description = "One Inbox update with current record facts", body = InboxUpdateResponse),
        (status = 401, description = "auth.unauthorized, caller.account_deleted, caller.account_stopped, cli_sign_in.ended, session.ended", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 402, description = "A caller policy limit refuses the read", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 403, description = "caller.person_only or a caller policy refusal", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 404, description = "not_found.generic", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 422, description = "validation.failed", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 500, description = "server.internal", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 501, description = "server.feature_unsupported", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 503, description = "server.timeout", body = ProblemDocument, content_type = "application/problem+json")
    )
)]
pub(crate) async fn show(
    State(state): State<NotificationsState>,
    State(auth): State<AuthState>,
    caller: VerifiedCaller,
    path: Result<Path<(String, String)>, PathRejection>,
    language: Option<Extension<RequestLanguage>>,
) -> Result<Response, AuthProblem> {
    caller.person()?;
    let Path((namespace, update)) = path.map_err(|_| AuthProblem::from(TenantError::NotFound))?;
    let library_caller = caller.library_caller();
    let scope = inbox_scope(
        &auth.library,
        &library_caller,
        &namespace,
        "get_inbox_update",
    )
    .await
    .map_err(scope_problem)?;
    let account_id = Uuid::parse_str(caller.account_id())
        .map_err(|error| internal(&error, "read account ID"))?;
    let language = asked(language);
    let shown = (update.as_str(), language.locale());
    let detail = show_inbox_update(
        (&state, &auth.library),
        &scope,
        account_id,
        shown,
        &library_caller,
    )
    .await
    .map_err(|error| inbox_problem(error, "read Inbox update"))?;
    Ok(worded_answer(language, detail))
}

#[utoipa::path(get, path = "/v1/namespaces/{namespace}/inbox/counts", operation_id = "get_inbox_counts",
    params(("namespace" = String, Path, description = "The namespace's slug or ID")),
    extensions(("x-internal" = json!(true))),
    responses(
        (status = 200, description = "Unread updates visible to the caller, and the tasks New for you holds", body = CountsResponse),
        (status = 401, description = "auth.unauthorized, caller.account_deleted, caller.account_stopped, session.ended", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 402, description = "A caller policy limit refuses the read", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 403, description = "caller.browser_only, or a caller policy refusal", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 404, description = "not_found.generic", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 500, description = "server.internal", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 501, description = "server.feature_unsupported", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 503, description = "server.timeout", body = ProblemDocument, content_type = "application/problem+json")
    )
)]
pub(crate) async fn counts(
    State(state): State<NotificationsState>,
    State(auth): State<AuthState>,
    caller: VerifiedCaller,
    path: Result<Path<String>, PathRejection>,
) -> Result<Json<CountsResponse>, AuthProblem> {
    caller.person()?;
    caller.web_session(&auth.bases.web)?;
    let Path(namespace) = path.map_err(|_| AuthProblem::from(TenantError::NotFound))?;
    let library_caller = caller.library_caller();
    let scope = inbox_scope(
        &auth.library,
        &library_caller,
        &namespace,
        "get_inbox_counts",
    )
    .await
    .map_err(scope_problem)?;
    let account = Uuid::parse_str(caller.account_id())
        .map_err(|error| internal(&error, "read account ID"))?;
    let (unread, new_work) = inbox_counts(&state, &scope, account, &library_caller)
        .await
        .map_err(|error| inbox_problem(error, "count unread updates"))?;
    Ok(Json(CountsResponse { new_work, unread }))
}

#[utoipa::path(
    post,
    path = "/v1/namespaces/{namespace}/inbox/mark-read",
    operation_id = "mark_inbox_read",
    params(("namespace" = String, Path, description = "The namespace's slug or ID")),
    extensions(("x-internal" = json!(true))),
    request_body = MarkInboxReadRequest,
    responses(
        (status = 200, description = "Number of updates whose read state changed", body = WriteResult<MarkInboxReadResponse>),
        (status = 400, description = "validation.malformed", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 401, description = "auth.unauthorized, caller.account_deleted, caller.account_stopped, session.ended", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 402, description = "A caller policy limit refuses the write", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 403, description = "caller.browser_only, or a caller policy refusal", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 404, description = "not_found.generic", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 413, description = "validation.payload_too_large", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 415, description = "validation.unsupported_media_type", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 422, description = "validation.failed, idempotency.key_reused, idempotency.key_expired", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 500, description = "server.internal", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 501, description = "server.feature_unsupported", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 503, description = "server.timeout, idempotency.in_progress", body = ProblemDocument, content_type = "application/problem+json", headers(("Retry-After" = u64, description = "Seconds before retrying")))
    )
)]
pub(crate) async fn mark_inbox_read(
    State(state): State<NotificationsState>,
    State(auth): State<AuthState>,
    caller: VerifiedCaller,
    path: Result<Path<String>, PathRejection>,
    request: Request,
) -> Result<Response, AuthProblem> {
    caller.web_session(&auth.bases.web)?;
    let Path(namespace) = path.map_err(|_| AuthProblem::from(TenantError::NotFound))?;
    let library_caller = caller.library_caller();
    let resolved = resolve_caller_namespace(&auth.library, &library_caller, &namespace).await?;
    let key = request.extensions().get::<IdempotencyKey>().copied();
    let body = read_json_map(request).await?;
    let target = parse_mark_read_body(&body)?;
    let account_id = Uuid::parse_str(caller.account_id())
        .map_err(|error| internal(&error, "read account ID"))?;
    let tenant_id =
        Uuid::parse_str(&resolved.id).map_err(|error| internal(&error, "read tenant ID"))?;
    let keyed = mark_keyed_write(&state, key, (account_id, tenant_id), &target)
        .map_err(|error| internal(error.as_ref(), "prepare Inbox mark-read key"))?;
    let marked = mark_inbox_updates(
        &state,
        MarkInboxCall::builder()
            .account_id(account_id)
            .caller(&library_caller)
            .keyed(keyed.as_ref())
            .library(&auth.library)
            .namespace(namespace.as_str())
            .target(&target)
            .build(),
    )
    .await
    .map_err(mark_read_problem)?;
    Ok((
        no_store_headers(),
        Json(WriteResult::done(MarkInboxReadResponse { marked })),
    )
        .into_response())
}

#[derive(Serialize)]
#[serde(untagged)]
enum CanonicalMarkTarget<'a> {
    Single { read: bool, update: &'a str },
    Task { task: &'a str },
    Through { through: &'a str },
}

fn parse_mark_read_body(body: &Map<String, Value>) -> Result<InboxMarkTarget, AuthProblem> {
    for field in body.keys() {
        if !matches!(field.as_str(), "read" | "task" | "through" | "update") {
            return Err(field_problem(
                field,
                "unknown",
                message!(
                    messages,
                    "notifications-validation-failed-unknown-mark-read"
                ),
            ));
        }
    }
    if body.contains_key("task") {
        return parse_task_mark(body);
    }
    if body.contains_key("through") {
        if body.contains_key("update") || body.contains_key("read") {
            return Err(field_problem(
                "through",
                "invalid",
                message!(messages, "notifications-validation-failed-through-conflict"),
            ));
        }
        let (code, raw) = parse_mark_code(body, "through")?;
        return Ok(InboxMarkTarget::Through { code, raw });
    }
    let (code, raw) = parse_mark_code(body, "update")?;
    let read = match body.get("read") {
        Some(Value::Bool(read)) => *read,
        None => {
            return Err(field_problem(
                "read",
                "required",
                message!(messages, "notifications-validation-failed-read-required"),
            ));
        }
        Some(_) => {
            return Err(field_problem(
                "read",
                "invalid",
                message!(messages, "notifications-validation-failed-read-bool"),
            ));
        }
    };
    Ok(InboxMarkTarget::Single { code, raw, read })
}

fn parse_task_mark(body: &Map<String, Value>) -> Result<InboxMarkTarget, AuthProblem> {
    if body.len() > 1 {
        return Err(field_problem(
            "task",
            "invalid",
            message!(messages, "notifications-validation-failed-task-conflict"),
        ));
    }
    match body.get("task") {
        Some(Value::String(id)) if decode_task_id(id).is_some() => {
            Ok(InboxMarkTarget::Task { id: id.clone() })
        }
        _ => Err(field_problem(
            "task",
            "invalid",
            message!(messages, "notifications-validation-failed-task-id"),
        )),
    }
}

fn parse_mark_code(
    body: &Map<String, Value>,
    field: &str,
) -> Result<(String, String), AuthProblem> {
    match body.get(field) {
        Some(Value::String(raw)) => parse_inbox_code(raw)
            .map(|code| (code, raw.clone()))
            .ok_or_else(|| field_problem(field, "invalid", update_id_message())),
        None => Err(field_problem(
            field,
            "required",
            message!(messages, "notifications-validation-failed-update-required"),
        )),
        Some(_) => Err(field_problem(
            field,
            "invalid",
            message!(messages, "notifications-validation-failed-update-text"),
        )),
    }
}

fn mark_keyed_write(
    state: &NotificationsState,
    key: Option<IdempotencyKey>,
    (account_id, tenant_id): (Uuid, Uuid),
    target: &InboxMarkTarget,
) -> anyhow::Result<Option<KeyedWrite>> {
    let Some(key) = key else {
        return Ok(None);
    };
    let call = RouteCall::builder()
        .method("POST")
        .route("/v1/namespaces/{namespace}/inbox/mark-read")
        .tenant_id(tenant_id)
        .build();
    let canonical = match target {
        InboxMarkTarget::Single { code, read, .. } => CanonicalMarkTarget::Single {
            read: *read,
            update: code.as_str(),
        },
        InboxMarkTarget::Task { id } => CanonicalMarkTarget::Task { task: id },
        InboxMarkTarget::Through { code, .. } => CanonicalMarkTarget::Through {
            through: code.as_str(),
        },
    };
    let digest = RequestDigest::of(&call, &canonical)?;
    Ok(Some(
        KeyedWrite::builder()
            .caller(IdempotencyCaller::Account(account_id))
            .key(key)
            .call(call)
            .digest(digest)
            .received_at(state.clock.now())
            .build(),
    ))
}

/// The list's query and the request's extensions, which hold the server's page sizes.
type ListQuery = (
    Result<Query<Vec<(String, String)>>, QueryRejection>,
    Extensions,
);

struct ParsedListQuery {
    after: Option<String>,
    agent: Option<Uuid>,
    cursor: Option<String>,
    kind: Option<KindGroup>,
    limit: u16,
    new_work: bool,
    order: InboxOrder,
    space: Option<String>,
    unread: Option<bool>,
}

#[derive(Default)]
struct RawListQuery {
    after: Option<String>,
    agent: Option<Uuid>,
    cursor: Option<String>,
    kind: Option<KindGroup>,
    limit: Option<u16>,
    new_work: Option<bool>,
    order: Option<InboxOrder>,
    space: Option<String>,
    unread: Option<bool>,
}

/// A request that asked for no offered language is answered in English.
fn asked(language: Option<Extension<RequestLanguage>>) -> RequestLanguage {
    language.map_or_else(
        || RequestLanguage { asked: None },
        |Extension(language)| language,
    )
}

fn worded_answer(language: RequestLanguage, answer: impl Serialize) -> Response {
    let mut response = (no_store_headers(), Json(answer)).into_response();
    language.apply(response.headers_mut());
    response
}

fn parse_list_query(
    pairs: Vec<(String, String)>,
    pages: PageSizes,
) -> Result<ParsedListQuery, AuthProblem> {
    let mut raw = RawListQuery::default();
    let mut errors = Vec::new();
    for (name, value) in pairs {
        apply_query_pair(&mut raw, &mut errors, (&name, pages.largest), value);
    }
    if raw.cursor.is_some() && raw.after.is_some() {
        errors.push(invalid_field(
            "after",
            "invalid",
            message!(messages, "notifications-validation-failed-cursor-or-after"),
        ));
    }
    if raw.new_work == Some(true) && raw.unread == Some(false) {
        errors.push(invalid_field(
            "unread",
            "invalid",
            message!(messages, "notifications-validation-failed-new-work-unread"),
        ));
    }
    if !errors.is_empty() {
        return Err(validation_failed(errors).into());
    }
    Ok(ParsedListQuery {
        after: raw.after,
        agent: raw.agent,
        cursor: raw.cursor,
        kind: raw.kind,
        limit: raw.limit.unwrap_or(pages.list),
        new_work: raw.new_work.unwrap_or(false),
        order: raw.order.unwrap_or_default(),
        space: raw.space,
        unread: raw.unread,
    })
}

fn apply_query_pair(
    raw: &mut RawListQuery,
    errors: &mut Vec<InvalidField>,
    (name, largest): (&str, u16),
    value: String,
) {
    match name {
        "after" => set_once(&mut raw.after, "after", Ok(value), errors),
        "agent" => set_once(
            &mut raw.agent,
            "agent",
            value.parse::<Uuid>().map_err(|_| {
                (
                    "invalid",
                    message!(messages, "notifications-validation-failed-agent-id"),
                )
            }),
            errors,
        ),
        "cursor" => set_once(&mut raw.cursor, "cursor", Ok(value), errors),
        "kind" => set_once(&mut raw.kind, "kind", parse_kind(&value), errors),
        "limit" => set_once(
            &mut raw.limit,
            "limit",
            value
                .parse::<u16>()
                .ok()
                .filter(|l| (1..=largest).contains(l))
                .ok_or_else(|| {
                    let largest = MessageValue::Count(largest.into());
                    (
                        "out_of_range",
                        message!(lorebay_http, "validation-failed-limit", largest = largest),
                    )
                }),
            errors,
        ),
        "new_work" => set_once(&mut raw.new_work, "new_work", parse_flag(&value), errors),
        "order" => set_once(
            &mut raw.order,
            "order",
            InboxOrder::parse(&value).ok_or_else(|| {
                (
                    "invalid",
                    message!(messages, "notifications-validation-failed-order"),
                )
            }),
            errors,
        ),
        "space" => set_once(&mut raw.space, "space", Ok(value), errors),
        "unread" => set_once(&mut raw.unread, "unread", parse_flag(&value), errors),
        _ => {}
    }
}

fn set_once<T>(
    slot: &mut Option<T>,
    field: &'static str,
    parsed: Result<T, (&'static str, Message)>,
    errors: &mut Vec<InvalidField>,
) {
    if slot.is_some() {
        errors.push(invalid_field(
            field,
            "duplicate",
            message!(
                messages,
                "notifications-validation-failed-duplicate",
                field = MessageValue::Text(field.to_owned())
            ),
        ));
        return;
    }
    match parsed {
        Ok(value) => *slot = Some(value),
        Err((code, detail)) => errors.push(invalid_field(field, code, detail)),
    }
}

fn parse_flag(value: &str) -> Result<bool, (&'static str, Message)> {
    match value {
        "true" => Ok(true),
        "false" => Ok(false),
        _ => Err((
            "invalid",
            message!(messages, "notifications-validation-failed-bool"),
        )),
    }
}

fn parse_kind(value: &str) -> Result<KindGroup, (&'static str, Message)> {
    match value {
        "requests" => Ok(KindGroup::Requests),
        "results_and_tasks" => Ok(KindGroup::ResultsAndTasks),
        "goals" => Ok(KindGroup::Goals),
        "people_and_spaces" => Ok(KindGroup::PeopleAndSpaces),
        "security" => Ok(KindGroup::Security),
        _ => Err((
            "invalid",
            message!(messages, "notifications-validation-failed-kind"),
        )),
    }
}

fn update_id_message() -> Message {
    message!(messages, "notifications-validation-failed-update-id")
}

fn invalid_field(
    field: &'static str,
    code: &'static str,
    detail: impl Into<Message>,
) -> InvalidField {
    InvalidField::builder()
        .field(field)
        .code(code)
        .detail(detail)
        .build()
}

fn scope_problem(error: SpaceAccessError) -> AuthProblem {
    match error {
        SpaceAccessError::Caller(error) => error.into(),
        SpaceAccessError::Database(error) => internal(&error, "read Inbox scope"),
        SpaceAccessError::Internal(error) => internal(error.as_ref(), "read Inbox scope"),
        SpaceAccessError::NotFound | SpaceAccessError::Tenant(TenantError::NotFound) => {
            Problem::builder()
                .code(NOT_FOUND_GENERIC)
                .detail(not_found_generic_message())
                .build()
                .into()
        }
        SpaceAccessError::Tenant(error) => error.into(),
        other => internal(&other, "read Inbox scope"),
    }
}

fn inbox_problem(error: InboxReadError, operation: &'static str) -> AuthProblem {
    match error {
        InboxReadError::Caller(error) => error.into(),
        InboxReadError::InvalidAfter => {
            validation_failed(vec![invalid_field("after", "invalid", update_id_message())]).into()
        }
        InboxReadError::InvalidCode => validation_failed(vec![invalid_field(
            "update",
            "invalid",
            update_id_message(),
        )])
        .into(),
        InboxReadError::InvalidCursor => validation_failed(vec![invalid_field(
            "cursor",
            "invalid",
            message!(lorebay_http, "validation-failed-cursor"),
        )])
        .into(),
        InboxReadError::NotFound(id) => not_found_update(&id),
        InboxReadError::Unavailable(error) => internal(error.as_ref(), operation),
    }
}

fn mark_read_problem(error: InboxMarkError) -> AuthProblem {
    match error {
        InboxMarkError::Caller(error) => error.into(),
        InboxMarkError::Database(error) => internal(&error, "mark Inbox updates read"),
        InboxMarkError::Idempotency(error) => error.into(),
        InboxMarkError::NotFound(id) => not_found_update(&id),
        InboxMarkError::Scope(error) => scope_problem(error),
        InboxMarkError::Space(error) => match error {
            SpaceError::Access(error) => scope_problem(error),
            SpaceError::Caller(error) => error.into(),
            SpaceError::Tenant(error) => error.into(),
            SpaceError::Database(error) => internal(&error, "mark Inbox updates read"),
            SpaceError::Internal(error) => internal(error.as_ref(), "mark Inbox updates read"),
            other => internal(&other, "mark Inbox updates read"),
        },
        InboxMarkError::Unavailable(error) => internal(error.as_ref(), "mark Inbox updates read"),
    }
}

fn not_found_update(id: &str) -> AuthProblem {
    Problem::builder()
        .code(NOT_FOUND_GENERIC)
        .detail(message!(
            messages,
            "notifications-not-found-update",
            id = MessageValue::Text(id.to_owned())
        ))
        .build()
        .into()
}

#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
struct SettingsApp {
    auth: AuthState,
    state: NotificationsState,
}

impl FromRef<SettingsApp> for NotificationsState {
    fn from_ref(app: &SettingsApp) -> Self {
        app.state.clone()
    }
}

impl FromRef<SettingsApp> for AuthState {
    fn from_ref(app: &SettingsApp) -> Self {
        app.auth.clone()
    }
}

async fn notification_settings(
    State(state): State<NotificationsState>,
    State(auth): State<AuthState>,
    OriginalUri(uri): OriginalUri,
    request: Request,
) -> Result<Response, AuthProblem> {
    let (mut parts, body) = request.into_parts();
    let caller = if parts.headers.contains_key(AUTHORIZATION) {
        Some(PersonAccount::from_request_parts(&mut parts, &auth).await?)
    } else {
        None
    };
    require_email_support(&state)?;
    let method = parts.method.clone();
    let mut request = Request::from_parts(parts, body);
    match method {
        Method::GET | Method::HEAD => {
            let caller = match caller {
                Some(caller) => caller,
                None => {
                    let (mut parts, _) = request.into_parts();
                    PersonAccount::from_request_parts(&mut parts, &auth).await?
                }
            };
            let mut response = get_notification_settings(&state, caller.account_id).await?;
            if method == Method::HEAD {
                *response.body_mut() = Body::empty();
            }
            Ok(response)
        }
        Method::PATCH => {
            if let Some(caller) = caller {
                request.extensions_mut().insert(caller);
            }
            let router = Router::new()
                .route(
                    "/me/notification-settings",
                    patch(change_notification_settings),
                )
                .layer(idempotency_layer())
                .with_state(SettingsApp { auth, state });
            let Ok(response) = router.oneshot(request).await;
            Ok(response)
        }
        method => {
            Ok(ProblemResponse::from(method_not_allowed(uri.path(), &method)).into_response())
        }
    }
}
