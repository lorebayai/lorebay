use axum::extract::{Request, State};
use axum::response::{IntoResponse, Response};
use axum::{Extension, Json};
use lorebay_database::DatabaseTimeout;
use lorebay_http::{ClientIp, OutcomeResponse, check_idempotency_headers, feature_unsupported};
use lorebay_messages::message;
use lorebay_problem::ProblemDocument;
use lorebay_types::Surface;
use serde::Deserialize;
use tokio::time::{Instant, sleep_until, timeout_at};
use utoipa::ToSchema;

use crate::AuthState;
use crate::database_accounts::recovery_window as response_window;
use crate::domain::sign_up_email;
use crate::oauth::no_store_headers;
use crate::problem::{AuthProblem, field_problem, read_json};
use crate::{messages, normalized_address};

#[derive(Deserialize, ToSchema)]
#[serde(deny_unknown_fields)]
pub(crate) struct ConfirmationLinkRequest {
    email: String,
}

pub(super) fn require_confirmation(state: &AuthState) -> Result<(), AuthProblem> {
    let released = &state.library.settings().released;
    if !released.contains(Surface("sign_in")) && !released.contains(Surface("sign_up")) {
        return Err(feature_unsupported("sign_up").into());
    }
    require_confirmation_store(state)
}

pub(super) fn require_confirmation_store(state: &AuthState) -> Result<(), AuthProblem> {
    if state.identity.database_accounts.is_none()
        || !state.account_store().capabilities().confirmation_link
    {
        return Err(feature_unsupported("sign_up").into());
    }
    Ok(())
}

#[utoipa::path(
    post, path = "/v1/me/account/confirmation-links", operation_id = "resend_confirmation", security(()),
    params(
        ("Lorebay-Client-Address" = Option<String>, Header, description = "Client IP address forwarded by the web process"),
        ("Idempotency-Key" = Option<String>, Header, description = "UUIDv7 checked for format without recording an outcome"),
    ),
    request_body = ConfirmationLinkRequest,
    responses(
        (status = 200, description = "The request is done, whether or not an unconfirmed account uses the address.", body = OutcomeResponse, headers(("Cache-Control" = String, description = "no-store"))),
        (status = 400, description = "validation.malformed", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 413, description = "validation.payload_too_large", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 415, description = "validation.unsupported_media_type", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 422, description = "validation.failed", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 429, description = "sign_in.locked", body = ProblemDocument, content_type = "application/problem+json", headers(("Retry-After" = u64, description = "Seconds before retrying"))),
        (status = 500, description = "server.internal", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 501, description = "server.feature_unsupported", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 503, description = "server.timeout", body = ProblemDocument, content_type = "application/problem+json"),
    ), extensions(("x-internal" = json!(true))),
)]
pub(crate) async fn create(
    State(state): State<AuthState>,
    Extension(ClientIp(address)): Extension<ClientIp>,
    request: Request,
) -> Result<Response, AuthProblem> {
    require_confirmation(&state)?;
    check_idempotency_headers(
        request.headers(),
        state.library.settings().core.write_replay,
    )?;
    let request: ConfirmationLinkRequest = read_json(request, &state).await?;
    super::accounts::limit_sign_up(&state, address).await?;
    let email = normalized_address(&request.email).ok_or_else(|| {
        field_problem(
            "email",
            "invalid",
            message!(messages, "auth-validation-failed-email-required"),
        )
    })?;
    let deadline = Instant::now()
        + response_window(
            state.database.write_time(),
            state.settings.quick_request_timeout,
        );
    let task = tokio::spawn(async move { sign_up_email::resend(&state, &email, deadline).await });
    let outcome = timeout_at(deadline, task).await;
    sleep_until(deadline).await;
    outcome
        .map_err(|_| anyhow::Error::from(DatabaseTimeout))?
        .map_err(anyhow::Error::from)??;
    Ok((no_store_headers(), Json(OutcomeResponse::done())).into_response())
}
