use std::collections::HashSet;

use axum::body::Body;
use axum::extract::rejection::PathRejection;
use axum::extract::{FromRef, FromRequestParts, OriginalUri, Path, Request, State};
use axum::http::Method;
use axum::http::header::AUTHORIZATION;
use axum::response::{IntoResponse, Response};
use axum::routing::{any, get, patch};
use axum::{Json, Router};
use lorebay_auth::{AuthProblem, AuthState, PersonAccount, VerifiedCaller, no_store_headers};
use lorebay_core::{
    MAX_PAGE_SIZE, PageOptions, SpaceError, TenantError, list_spaces, read_namespace,
};
use lorebay_http::{
    IdempotencyKey, ProblemResponse, WriteResult, idempotency_layer, method_not_allowed,
};
use lorebay_problem::ProblemDocument;
use serde::Serialize;
use tower::ServiceExt;
use typed_builder::TypedBuilder;
use utoipa::ToSchema;
use uuid::Uuid;

use crate::settings::{
    ChangeNotificationSettingsRequest, NotificationSettingsResponse, UnsubscribeResponse,
    UnsubscribeTokenRequest, change_settings_keyed, internal, parse_signed_change,
    parse_unsubscribe_body, read_json_map, read_settings, require_email_support, settings_problem,
    unsubscribe_with_token,
};
use crate::{NotificationsState, unread_count};

pub fn inbox_routes<S>() -> Router<S>
where
    NotificationsState: FromRef<S>,
    AuthState: FromRef<S>,
    S: Clone + Send + Sync + 'static,
{
    Router::new().route("/namespaces/{namespace}/inbox/counts", get(counts))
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
    S: Clone + Send + Sync + 'static,
{
    // TODO(#597): serve the Inbox routes.
    Router::new()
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
    unread: u64,
}

#[utoipa::path(
    get,
    path = "/v1/me/notification-settings",
    operation_id = "get_notification_settings",
    responses(
        (status = 200, body = NotificationSettingsResponse),
        (status = 401, description = "auth.unauthorized; caller.account_deleted; cli_sign_in.ended; session.ended", body = ProblemDocument, content_type = "application/problem+json"),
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
        (status = 401, description = "auth.unauthorized; caller.account_deleted; cli_sign_in.ended; session.ended", body = ProblemDocument, content_type = "application/problem+json"),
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
